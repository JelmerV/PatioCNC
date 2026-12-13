#!/usr/bin/env python3
"""Deterministic validation for PatioCNC work contracts, sprint integration eligibility, and stateless resumability.

Subcommands:
    check-sprint.py contract    Validate a work contract and optional changed-file / open-PR ownership.
    check-sprint.py eligible    Check whether a PR targeting an authorized sprint branch may merge autonomously.
    check-sprint.py reconstruct Reconstruct sprint task states purely from Git, task specs, and GitHub PR JSON.

Pure Python standard library; tested by .github/ci/test_sprint.py (run in CI's `test` job).
"""

import argparse
import fnmatch
import json
import re
import subprocess
import sys
from pathlib import Path

REQUIRED_FIELDS = ("Base", "Scope", "Owns", "Depends on", "Plan", "Acceptance", "Verify")
ALL_FIELDS = ("Target",) + REQUIRED_FIELDS + ("Evidence",)
FIELD_ALIASES = {name.lower(): name for name in ALL_FIELDS}

VALID_VERIFY_ROWS = {
    "docs",
    "ci",
    "leaf",
    "shared contract",
    "integration",
}

# Shared contracts that allow only one open PR at a time (docs/engineering/development.md#work-contract).
SHARED_CONTRACT_FAMILIES = {
    "model": ("src/model",),
    "ids": ("src/ids",),
    "document": ("src/document",),
    "history": ("src/history",),
    "toolpath-root": ("src/toolpath/mod.rs",),
    "post": ("src/post",),
}

MAX_CORRECTION_CYCLES = 3

KEY_LINE = re.compile(
    r"^\s*(?:[-*]\s*)?(?:\*\*)?(Target|Base|Scope|Owns|Depends on|Plan|Acceptance|Verify|Evidence)(?:\*\*)?\s*:\s*(.*)$",
    re.IGNORECASE,
)
REVIEW_KEY_LINE = re.compile(
    r"^\s*(?:[-*]\s*)?(?:\*\*)?(Reviewer-Role|Review-SHA|Verdict|Blocking|Optional|Residual gaps|Escalation)(?:\*\*)?\s*:\s*(.*)$",
    re.IGNORECASE,
)
PLACEHOLDER = re.compile(r"<[^>\n]{2,}>")
HEX_SHA = re.compile(r"\b[0-9a-fA-F]{7,40}\b")
PR_REF = re.compile(r"#(\d+)")
ZERO_PASSED = re.compile(r"\b0\s+passed\b", re.IGNORECASE)
FAILED_COUNT = re.compile(r"\b([1-9]\d*)\s+failed\b", re.IGNORECASE)


def parse_contract(text):
    """Extract canonical work contract fields from a PR body or contract snippet."""
    fields = {}
    current = None
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if line.startswith("```") or line.startswith("~~~"):
            current = None
            continue
        match = KEY_LINE.match(raw_line)
        if match:
            key = FIELD_ALIASES[match.group(1).lower()]
            if key not in fields:
                fields[key] = match.group(2).strip()
                current = key
            else:
                current = None
            continue
        if current and raw_line[:1].isspace() and line and not line.startswith("#"):
            fields[current] = f"{fields[current]} {line}".strip()
        elif not line or line.startswith("#"):
            current = None
    return fields


def has_placeholder(value):
    return bool(PLACEHOLDER.search(value or ""))


def expand_braces(pattern):
    """Expand a single level of `{a,b}` brace syntax used in PatioCNC plan contracts."""
    match = re.search(r"\{([^{}]+)\}", pattern)
    if not match:
        return [pattern]
    prefix = pattern[: match.start()]
    suffix = pattern[match.end() :]
    out = []
    for part in match.group(1).split(","):
        out.extend(expand_braces(prefix + part.strip() + suffix))
    return out


def normalize_path(path):
    p = path.strip().strip("`\"'")
    while p.startswith("./"):
        p = p[2:]
    return p.replace("\\", "/")


def parse_owns(value):
    """Parse an Owns value into (expanded path patterns, acknowledged overlap PR numbers)."""
    if not value:
        return [], set()
    parts = re.split(r";\s*overlap(?:\s+with\s+open\s+prs?)?\s*:", value, maxsplit=1, flags=re.IGNORECASE)
    owns_raw = parts[0].strip()
    overlap_raw = parts[1].strip() if len(parts) > 1 else ""
    declared_overlaps = {int(m) for m in PR_REF.findall(overlap_raw)}

    patterns = []
    # Split on commas outside `{...}` braces.
    buf, depth = [], 0
    for ch in owns_raw:
        if ch == "{":
            depth += 1
        elif ch == "}" and depth > 0:
            depth -= 1
        if ch == "," and depth == 0:
            token = "".join(buf).strip()
            if token:
                patterns.append(token)
            buf = []
        else:
            buf.append(ch)
    tail = "".join(buf).strip()
    if tail:
        patterns.append(tail)

    expanded = []
    for token in patterns:
        cleaned = normalize_path(token)
        if not cleaned or cleaned.lower() == "none":
            continue
        expanded.extend(normalize_path(p) for p in expand_braces(cleaned))
    return expanded, declared_overlaps


def path_matches_own(path, pattern):
    """True when repo-relative `path` falls within owned file, folder, or glob `pattern`."""
    path = normalize_path(path)
    pattern = normalize_path(pattern)
    if not pattern:
        return False
    if pattern.endswith("/"):
        return path.startswith(pattern)
    if any(ch in pattern for ch in "*?["):
        if "**/" in pattern:
            # Handle `dir/**/*.ext` matching zero or more intermediate directories.
            alt = pattern.replace("**/", "")
            if fnmatch.fnmatch(path, alt):
                return True
        return fnmatch.fnmatch(path, pattern)
    return path == pattern or path.startswith(pattern + "/")


def patterns_overlap(a, b):
    """Conservative overlap check between two Owns patterns."""
    a, b = normalize_path(a), normalize_path(b)
    if a == b:
        return True
    if path_matches_own(a.rstrip("/"), b) or path_matches_own(b.rstrip("/"), a):
        return True
    a_dir = a.rstrip("/") + "/"
    b_dir = b.rstrip("/") + "/"
    return a_dir.startswith(b_dir) or b_dir.startswith(a_dir)


def shared_families_for(paths):
    """Return shared-contract family names touched by any path or Owns pattern."""
    families = set()
    for raw in paths:
        p = normalize_path(raw)
        for family, prefixes in SHARED_CONTRACT_FAMILIES.items():
            for prefix in prefixes:
                if (
                    p == prefix
                    or p == prefix + ".rs"
                    or p.startswith(prefix + "/")
                    or path_matches_own(prefix, p)
                    or path_matches_own(prefix + ".rs", p)
                ):
                    families.add(family)
    return families


def sha_matches(candidate, reference):
    """True when `candidate` is an exact or >=7-char prefix match of `reference` (or vice versa)."""
    c = (candidate or "").strip().lower()
    r = (reference or "").strip().lower()
    if not c or not r or not re.fullmatch(r"[0-9a-f]{7,40}", c) or not re.fullmatch(r"[0-9a-f]{7,40}", r):
        return False
    return r.startswith(c) or c.startswith(r)


def text_cites_sha(text, head_sha):
    """True when `text` contains a hex token matching `head_sha` (>=7 chars)."""
    return any(sha_matches(tok, head_sha) for tok in HEX_SHA.findall(text or ""))


def parse_depends_on(value):
    """Parse Depends on into (pr_numbers: list[int], tokens: list[str])."""
    cleaned = (value or "").strip()
    if not cleaned or cleaned.lower() == "none":
        return [], []
    prs = []
    tokens = []
    for part in re.split(r"[,;]", cleaned):
        item = part.strip()
        if not item or item.lower() == "none":
            continue
        found = [int(m) for m in PR_REF.findall(item)]
        if found:
            prs.extend(found)
        else:
            tokens.append(item)
    return prs, tokens


def pr_files_list(pr):
    """Extract normalized changed file paths from a GitHub PR JSON object."""
    out = []
    for entry in pr.get("files") or []:
        if isinstance(entry, str):
            out.append(normalize_path(entry))
        elif isinstance(entry, dict) and entry.get("path"):
            out.append(normalize_path(entry["path"]))
    return out


def validate_contract(
    body,
    *,
    stage="ready",
    expected_target=None,
    head_sha=None,
    changed_files=None,
    open_prs=None,
    pr_number=None,
):
    """Validate a work contract and optional changed-file / open-PR ownership. Returns list of problems."""
    problems = []
    fields = parse_contract(body or "")

    for key in REQUIRED_FIELDS:
        val = fields.get(key, "").strip()
        if not val:
            problems.append(f"contract: missing required field '{key}'")
        elif has_placeholder(val):
            problems.append(f"contract: field '{key}' still contains an unreplaced placeholder")

    target = fields.get("Target", "main").strip() or "main"
    if has_placeholder(target):
        problems.append("contract: field 'Target' still contains an unreplaced placeholder")
    if expected_target and target != expected_target:
        problems.append(f"contract: Target is {target!r}, expected {expected_target!r}")

    base = fields.get("Base", "").strip()
    if base and not has_placeholder(base):
        if not HEX_SHA.search(base):
            problems.append(f"contract: Base {base!r} does not contain a commit SHA")

    verify = fields.get("Verify", "").strip()
    if verify and not has_placeholder(verify):
        verify_norm = verify.lower()
        if verify_norm not in VALID_VERIFY_ROWS:
            allowed = ", ".join(sorted(VALID_VERIFY_ROWS))
            problems.append(f"contract: Verify row {verify!r} is not one of: {allowed}")

    owns_patterns, declared_overlaps = parse_owns(fields.get("Owns", ""))
    if fields.get("Owns", "").strip() and not has_placeholder(fields["Owns"]) and not owns_patterns:
        problems.append("contract: Owns must name at least one repo-relative path or pattern")

    if changed_files is not None and owns_patterns:
        for path in changed_files:
            norm = normalize_path(path)
            if not any(path_matches_own(norm, pat) for pat in owns_patterns):
                problems.append(f"ownership: changed file {norm!r} is outside contract Owns ({', '.join(owns_patterns)})")

    if open_prs and owns_patterns:
        my_shared = shared_families_for(owns_patterns + list(changed_files or []))
        for other in open_prs:
            other_num = other.get("number")
            if pr_number is not None and other_num == pr_number:
                continue
            other_base = other.get("baseRefName") or "main"
            if other_base != target:
                continue
            other_contract = parse_contract(other.get("body") or "")
            other_owns, _ = parse_owns(other_contract.get("Owns", ""))
            other_files = pr_files_list(other)
            other_paths = other_owns or other_files
            if other_num not in declared_overlaps:
                for mine in owns_patterns:
                    for theirs in other_paths:
                        if patterns_overlap(mine, theirs):
                            problems.append(
                                f"ownership: {mine!r} overlaps open PR #{other_num} ({theirs!r}); serialize or record resolution"
                            )
                            break
            other_shared = shared_families_for(other_owns + other_files)
            shared_conflict = sorted(my_shared & other_shared)
            if shared_conflict and other_num not in declared_overlaps:
                problems.append(
                    f"ownership: shared contract {', '.join(shared_conflict)} already open in PR #{other_num}"
                )

    evidence = fields.get("Evidence", "").strip()
    if stage == "ready":
        if not evidence or has_placeholder(evidence):
            problems.append("evidence: Evidence is missing or still a placeholder")
        else:
            problems.extend(validate_evidence(evidence, verify.lower(), head_sha))

    return problems


def validate_evidence(evidence, verify_row, head_sha=None):
    """Check verification evidence for exact candidate SHA, zero-test/failure traps, and shared-process gate."""
    problems = []
    if head_sha:
        if not text_cites_sha(evidence, head_sha):
            found = HEX_SHA.findall(evidence)
            if found:
                problems.append(
                    f"evidence: stale verification evidence (cites {', '.join(found)}, current head is {head_sha[:12]})"
                )
            else:
                problems.append(f"evidence: must cite exact candidate SHA {head_sha[:12]}")

    if FAILED_COUNT.search(evidence) or re.search(r"\btest result:\s*FAILED\b", evidence):
        problems.append("evidence: verification evidence reports test failures")

    if ZERO_PASSED.search(evidence):
        problems.append("evidence: verification evidence reports '0 passed' (a filtered run with 0 tests is a failure)")

    if verify_row in ("shared contract", "integration"):
        has_shared = bool(
            re.search(r"cargo\s+test\b[^\n;]*--workspace", evidence)
            or re.search(r"shared[- ]process", evidence, re.IGNORECASE)
        )
        if not has_shared:
            problems.append(
                f"evidence: Verify row '{verify_row}' requires local shared-process `cargo test --locked --workspace --no-fail-fast`"
            )
    return problems


def parse_review_records(pr):
    """Parse structured review records and escalation markers from PR reviews and comments."""
    records = []
    escalations = []

    def scan_text(text, source, author_login="", github_state="", commit_oid="", timestamp=""):
        parsed = {}
        for line in (text or "").splitlines():
            m = REVIEW_KEY_LINE.match(line)
            if m:
                parsed[m.group(1).lower()] = m.group(2).strip()
        esc = parsed.get("escalation", "").strip()
        if esc and esc.lower() != "none":
            escalations.append(f"{source}: {esc}")

        verdict = parsed.get("verdict", "").upper()
        if not verdict and github_state in ("APPROVED", "CHANGES_REQUESTED"):
            verdict = "APPROVE" if github_state == "APPROVED" else "REQUEST_CHANGES"
        if not verdict:
            return

        review_sha = parsed.get("review-sha", "").strip() or commit_oid or ""
        role = parsed.get("reviewer-role", "").strip().lower()
        blocking = parsed.get("blocking", "").strip()
        optional = parsed.get("optional", "").strip()
        records.append(
            {
                "source": source,
                "author": author_login,
                "role": role,
                "sha": review_sha,
                "verdict": verdict,
                "blocking": blocking,
                "optional": optional,
                "timestamp": timestamp,
            }
        )

    # The PR body belongs to the implementer: it may carry an escalation, never a review verdict.
    body_records_before = len(records)
    scan_text(pr.get("body") or "", "pr-body")
    del records[body_records_before:]
    for idx, rev in enumerate(pr.get("reviews") or []):
        author = (rev.get("author") or {}).get("login") or ""
        commit = (rev.get("commit") or {}).get("oid") or rev.get("commit_id") or ""
        scan_text(
            rev.get("body") or "",
            f"review[{idx}]",
            author_login=author,
            github_state=(rev.get("state") or "").upper(),
            commit_oid=commit,
            timestamp=rev.get("submittedAt") or "",
        )
    for idx, com in enumerate(pr.get("comments") or []):
        author = (com.get("author") or {}).get("login") or ""
        scan_text(
            com.get("body") or "",
            f"comment[{idx}]",
            author_login=author,
            timestamp=com.get("createdAt") or "",
        )
    return records, escalations


def has_blocking_findings(blocking_value):
    val = (blocking_value or "").strip()
    return bool(val) and val.lower() not in ("none", "0", "n/a", "-")


def check_reviews(pr, head_sha):
    """Evaluate independent review status, staleness, and 3-cycle correction budget."""
    problems = []
    records, escalations = parse_review_records(pr)
    for esc in escalations:
        problems.append(f"escalation: {esc}")

    pr_author = ((pr.get("author") or {}).get("login") or "").strip().lower()

    # Keep only structured review verdicts.
    verdicts = [r for r in records if r["verdict"] in ("APPROVE", "REQUEST_CHANGES")]
    # Order by submission time when GitHub provides it (ISO 8601 sorts lexically); stable for ties/missing.
    if all(r["timestamp"] for r in verdicts):
        verdicts.sort(key=lambda r: r["timestamp"])
    rejections = [r for r in verdicts if r["verdict"] == "REQUEST_CHANGES"]

    for rej in rejections:
        if not has_blocking_findings(rej["blocking"]):
            problems.append(f"review: {rej['source']} issued REQUEST_CHANGES without concrete blocking findings")

    if not verdicts:
        problems.append("review: missing independent review approval on current candidate SHA")
        return problems, {
            "rejections": 0,
            "latest_verdict": None,
            "stale": False,
            "budget_exhausted": False,
            "escalated": bool(escalations),
        }

    latest = verdicts[-1]
    stale = bool(head_sha and not sha_matches(latest["sha"], head_sha))
    # Rejections 1..3 start correction cycles 1..3; a 4th rejection means all 3 correction cycles failed.
    budget_exhausted = len(rejections) > MAX_CORRECTION_CYCLES

    if budget_exhausted:
        problems.append(
            f"escalation: correction cycle budget ({MAX_CORRECTION_CYCLES}) exhausted ({len(rejections)} rejections)"
        )

    if latest["role"] in ("self", "implementer", "author", "same-context"):
        problems.append(f"review: Reviewer-Role {latest['role']!r} is not an independent reviewer")
    elif latest["role"] != "independent-review":
        problems.append("review: latest review missing 'Reviewer-Role: independent-review'")
    if pr_author and latest["author"].strip().lower() == pr_author:
        # GitHub itself refuses self-approval; a comment from the PR author is never independent either.
        problems.append("review: the PR author cannot review their own PR")

    if latest["verdict"] != "APPROVE":
        problems.append(f"review: latest verdict is {latest['verdict']} (cycle {len(rejections)}/{MAX_CORRECTION_CYCLES})")
    else:
        if has_blocking_findings(latest["blocking"]):
            problems.append("review: APPROVE verdict still lists unresolved blocking findings")
        if stale:
            problems.append(
                f"review: stale review approval (approved {latest['sha'] or 'unspecified'}, current head is {head_sha[:12]})"
            )

    return problems, {
        "rejections": len(rejections),
        "latest_verdict": latest["verdict"],
        "stale": stale,
        "budget_exhausted": budget_exhausted,
        "escalated": bool(escalations) or budget_exhausted,
    }


def check_ci_checks(pr, head_sha=None):
    """Verify CI statusCheckRollup on the candidate head."""
    rollup = pr.get("statusCheckRollup") or []
    if not rollup:
        return ["ci: no CI checks reported for candidate head"]
    problems = []
    passed = 0
    for item in rollup:
        name = item.get("name") or item.get("context") or "unnamed-check"
        check_sha = item.get("headSha") or (item.get("commit") or {}).get("oid") or ""
        if head_sha and check_sha and not sha_matches(check_sha, head_sha):
            problems.append(f"ci: check {name!r} is for stale SHA {check_sha[:12]} (head is {head_sha[:12]})")
            continue
        if "conclusion" in item or "status" in item:
            status = (item.get("status") or "").upper()
            conclusion = (item.get("conclusion") or "").upper()
            if status != "COMPLETED":
                problems.append(f"ci: check {name!r} is still {status or 'PENDING'}")
            elif conclusion in ("SUCCESS",):
                passed += 1
            elif conclusion in ("NEUTRAL", "SKIPPED"):
                continue
            else:
                problems.append(f"ci: check {name!r} concluded with {conclusion or 'UNKNOWN'}")
        else:
            state = (item.get("state") or "").upper()
            if state == "SUCCESS":
                passed += 1
            else:
                problems.append(f"ci: status {name!r} is {state or 'PENDING'}")
    if passed == 0 and not problems:
        problems.append("ci: no passing CI checks recorded")
    return problems


def git_is_ancestor(repo, ancestor, descendant):
    res = subprocess.run(
        ["git", "-C", str(repo), "merge-base", "--is-ancestor", ancestor, descendant],
        capture_output=True,
    )
    return res.returncode == 0


def git_changed_files(repo, base, head, two_dot=False):
    diff_spec = [base, head] if two_dot else [f"{base}...{head}"]
    out = subprocess.check_output(
        ["git", "-C", str(repo), "diff", "--name-only", "--no-renames", "-z", *diff_spec, "--"]
    ).decode("utf-8", errors="replace")
    return [p for p in out.split("\0") if p]


def check_dependencies(depends_on_raw, target, merged_prs, repo=None, head_sha=None):
    """Verify every listed prerequisite is merged into `target` (and in git ancestry if repo provided)."""
    pr_refs, tokens = parse_depends_on(depends_on_raw)
    if not pr_refs and not tokens:
        return []
    merged_on_target = [m for m in (merged_prs or []) if (m.get("baseRefName") or target) == target]
    merged_by_num = {m.get("number"): m for m in merged_on_target if m.get("number") is not None}

    problems = []
    for num in pr_refs:
        if num not in merged_by_num:
            problems.append(f"dependency: prerequisite PR #{num} is not merged into {target!r}")
            continue
        merge_sha = (merged_by_num[num].get("mergeCommit") or {}).get("oid") or merged_by_num[num].get("mergeCommitOid")
        if repo and head_sha and merge_sha and not git_is_ancestor(repo, merge_sha, head_sha):
            problems.append(f"dependency: head {head_sha[:12]} does not include merged PR #{num} ({merge_sha[:12]})")

    for tok in tokens:
        tok_low = tok.lower()
        matched = None
        for m in merged_on_target:
            haystack = " ".join(
                str(m.get(k) or "") for k in ("task_id", "headRefName", "title")
            ).lower()
            if re.search(rf"(?<![a-z0-9]){re.escape(tok_low)}(?![a-z0-9])", haystack):
                matched = m
                break
        if matched is None:
            problems.append(f"dependency: prerequisite {tok!r} is not merged into {target!r}")
        else:
            merge_sha = (matched.get("mergeCommit") or {}).get("oid") or matched.get("mergeCommitOid")
            if repo and head_sha and merge_sha and not git_is_ancestor(repo, merge_sha, head_sha):
                problems.append(
                    f"dependency: head {head_sha[:12]} does not include merged prerequisite {tok!r} ({merge_sha[:12]})"
                )
    return problems


def check_eligible(
    pr,
    *,
    authorized_target,
    open_prs=None,
    merged_prs=None,
    repo=None,
    target_head=None,
):
    """Full deterministic integration eligibility check for autonomous sprint merge."""
    problems = []
    if not authorized_target or authorized_target == "main":
        problems.append("policy: autonomous merge into 'main' is never allowed; open a consolidated PR for maintainer merge")
        return problems, {"escalated": False, "rejections": 0, "latest_verdict": None, "stale": False}

    base_ref = pr.get("baseRefName") or ""
    if base_ref == "main":
        problems.append("policy: PR targets 'main'; autonomous merge is only allowed into an approved sprint branch")
    elif base_ref != authorized_target:
        problems.append(f"policy: PR base is {base_ref!r}, expected authorized sprint target {authorized_target!r}")

    if pr.get("isDraft"):
        problems.append("state: draft PR is not eligible for merge")

    head_sha = pr.get("headRefOid") or ""
    if not head_sha:
        problems.append("state: PR is missing headRefOid")

    changed = pr_files_list(pr)
    if not changed and repo and target_head and head_sha:
        changed = git_changed_files(repo, target_head, head_sha)

    problems.extend(
        validate_contract(
            pr.get("body") or "",
            stage="ready",
            expected_target=authorized_target,
            head_sha=head_sha or None,
            changed_files=changed if changed else None,
            open_prs=open_prs,
            pr_number=pr.get("number"),
        )
    )

    fields = parse_contract(pr.get("body") or "")
    problems.extend(
        check_dependencies(
            fields.get("Depends on", ""),
            authorized_target,
            merged_prs,
            repo=repo,
            head_sha=head_sha or None,
        )
    )

    if repo and target_head and head_sha and not git_is_ancestor(repo, target_head, head_sha):
        problems.append(
            f"branch: head {head_sha[:12]} is behind current {authorized_target} head {target_head[:12]}; rebase or merge target first"
        )

    review_problems, review_meta = check_reviews(pr, head_sha)
    problems.extend(review_problems)
    problems.extend(check_ci_checks(pr, head_sha=head_sha or None))

    return problems, review_meta


def match_pr_for_task(task, prs):
    """Find a PR matching a sprint task by branch name, PR number, or task id in title/headRefName."""
    branch = task.get("branch") or ""
    task_id = (task.get("id") or "").lower()
    pr_num = task.get("pr")
    for pr in prs:
        if pr_num is not None and pr.get("number") == pr_num:
            return pr
        if branch and pr.get("headRefName") == branch:
            return pr
        if task_id:
            head = (pr.get("headRefName") or "").lower()
            title = (pr.get("title") or "").lower()
            if re.search(rf"(?<![a-z0-9]){re.escape(task_id)}(?![a-z0-9])", f"{head} {title}"):
                return pr
    return None


def reconstruct_sprint(tasks, *, target, open_prs=None, merged_prs=None, repo=None, target_head=None):
    """Reconstruct stateless sprint task statuses purely from task specs, Git, and GitHub PRs."""
    open_on_target = [p for p in (open_prs or []) if (p.get("baseRefName") or target) == target]
    merged_on_target = [p for p in (merged_prs or []) if (p.get("baseRefName") or target) == target]

    statuses = {}
    details = {}

    # Pass 1: classify tasks that already have a merged or open PR.
    active_owns = []
    for task in tasks:
        tid = task["id"]
        merged = match_pr_for_task(task, merged_on_target)
        if merged:
            statuses[tid] = "merged"
            details[tid] = {"pr": merged.get("number"), "reasons": []}
            continue
        opened = match_pr_for_task(task, open_on_target)
        if opened:
            contract = parse_contract(opened.get("body") or "")
            owns, _ = parse_owns(contract.get("Owns", ""))
            active_owns.append((tid, opened.get("number"), owns or pr_files_list(opened)))

            problems, meta = check_eligible(
                opened,
                authorized_target=target,
                open_prs=open_on_target,
                merged_prs=merged_on_target,
                repo=repo,
                target_head=target_head,
            )
            if not problems:
                statuses[tid] = "ready-to-merge"
            elif meta["escalated"]:
                statuses[tid] = "escalated"
            elif opened.get("isDraft"):
                statuses[tid] = "in-progress"
            elif meta["latest_verdict"] == "REQUEST_CHANGES" and not meta["stale"]:
                statuses[tid] = "needs-fix"
            elif any(p.startswith(("ci:", "evidence:", "branch:", "dependency:", "ownership:")) for p in problems):
                statuses[tid] = "in-progress"
            else:
                statuses[tid] = "needs-review"
            details[tid] = {"pr": opened.get("number"), "reasons": problems}

    # Pass 2: classify tasks without a PR yet, respecting dependency and ownership isolation.
    for task in tasks:
        tid = task["id"]
        if tid in statuses:
            continue
        deps = task.get("depends_on") or []
        reasons = []
        escalated_dep = [d for d in deps if statuses.get(d) == "escalated"]
        unmerged_dep = [d for d in deps if statuses.get(d) != "merged"]
        if escalated_dep:
            statuses[tid] = "blocked-by-escalation"
            reasons.append(f"waiting on escalated dependency: {', '.join(escalated_dep)}")
        elif unmerged_dep:
            statuses[tid] = "blocked"
            reasons.append(f"waiting on unmerged dependency: {', '.join(unmerged_dep)}")
        else:
            task_owns = [normalize_path(p) for p in (task.get("owns") or [])]
            task_shared = shared_families_for(task_owns)
            conflict = None
            for other_tid, other_pr, other_owns in active_owns:
                if any(patterns_overlap(a, b) for a in task_owns for b in other_owns):
                    conflict = f"ownership overlaps active task {other_tid} (PR #{other_pr})"
                    break
                shared_both = sorted(task_shared & shared_families_for(other_owns))
                if shared_both:
                    conflict = f"shared contract {', '.join(shared_both)} busy in task {other_tid} (PR #{other_pr})"
                    break
            if conflict:
                statuses[tid] = "blocked"
                reasons.append(conflict)
            else:
                statuses[tid] = "ready-to-start"
        details[tid] = {"pr": None, "reasons": reasons}

    return [
        {"id": task["id"], "status": statuses[task["id"]], **details[task["id"]]}
        for task in tasks
    ]


def load_json(path):
    if not path:
        return None
    if path == "-":
        return json.load(sys.stdin)
    return json.loads(Path(path).read_text(encoding="utf-8"))


def main(argv=None):
    parser = argparse.ArgumentParser(description="Validate PatioCNC sprint contracts, eligibility, and state.")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_contract = sub.add_parser("contract", help="Validate a work contract and optional changed files / open PRs.")
    p_contract.add_argument("--body-file", help="File holding PR body/contract text ('-' for stdin).")
    p_contract.add_argument("--stage", choices=("claim", "ready"), default="ready")
    p_contract.add_argument("--target", help="Expected integration target branch.")
    p_contract.add_argument("--head-sha", help="Current candidate head SHA.")
    p_contract.add_argument("--changed-files", nargs="*", help="Explicit changed file paths.")
    p_contract.add_argument("--repo", help="Git repo root to compute changed files from --base-ref and --head-ref.")
    p_contract.add_argument("--base-ref", help="Base ref/SHA for git diff.")
    p_contract.add_argument("--head-ref", help="Head ref/SHA for git diff.")
    p_contract.add_argument("--two-dot", action="store_true", help="Use two-arg git diff (for CI PR merge commits).")
    p_contract.add_argument("--open-prs", help="JSON file of open PRs (gh pr list --json ...).")
    p_contract.add_argument("--pr-number", type=int, help="Current PR number (excluded from overlap check).")

    p_elig = sub.add_parser("eligible", help="Check whether a sprint PR is eligible for autonomous merge.")
    p_elig.add_argument("--pr", required=True, help="JSON file of the candidate PR (gh pr view --json ...).")
    p_elig.add_argument("--authorized-target", required=True, help="Maintainer-authorized sprint branch (never main).")
    p_elig.add_argument("--open-prs", help="JSON file of open PRs.")
    p_elig.add_argument("--merged-prs", help="JSON file of merged PRs.")
    p_elig.add_argument("--repo", help="Optional git repo root for ancestry and diff checks.")
    p_elig.add_argument("--target-head", help="Optional current SHA of the authorized sprint branch.")
    p_elig.add_argument("--json", action="store_true", dest="as_json", help="Emit structured JSON.")

    p_rec = sub.add_parser("reconstruct", help="Reconstruct sprint task state from Git + plans + PR JSON.")
    p_rec.add_argument("--tasks", required=True, help="JSON file of sprint task definitions.")
    p_rec.add_argument("--target", required=True, help="Sprint integration branch name.")
    p_rec.add_argument("--open-prs", help="JSON file of open PRs.")
    p_rec.add_argument("--merged-prs", help="JSON file of merged PRs.")
    p_rec.add_argument("--repo", help="Optional git repo root.")
    p_rec.add_argument("--target-head", help="Optional current SHA of the sprint branch.")
    p_rec.add_argument("--json", action="store_true", dest="as_json", help="Emit structured JSON.")

    args = parser.parse_args(argv)

    if args.cmd == "contract":
        if args.body_file == "-" or args.body_file is None:
            body = sys.stdin.read()
        else:
            body = Path(args.body_file).read_text(encoding="utf-8")
        changed = args.changed_files
        if changed is None and args.repo and args.base_ref and args.head_ref:
            changed = git_changed_files(args.repo, args.base_ref, args.head_ref, two_dot=args.two_dot)
        problems = validate_contract(
            body,
            stage=args.stage,
            expected_target=args.target,
            head_sha=args.head_sha,
            changed_files=changed,
            open_prs=load_json(args.open_prs),
            pr_number=args.pr_number,
        )
        for p in problems:
            print(p)
        print(f"check-sprint contract: {len(problems)} problem(s)", file=sys.stderr)
        return 1 if problems else 0

    if args.cmd == "eligible":
        pr = load_json(args.pr)
        problems, meta = check_eligible(
            pr,
            authorized_target=args.authorized_target,
            open_prs=load_json(args.open_prs),
            merged_prs=load_json(args.merged_prs),
            repo=args.repo,
            target_head=args.target_head,
        )
        if args.as_json:
            print(json.dumps({"eligible": not problems, "problems": problems, **meta}, indent=2))
        else:
            for p in problems:
                print(p)
            print(f"check-sprint eligible: {len(problems)} problem(s)", file=sys.stderr)
        return 1 if problems else 0

    if args.cmd == "reconstruct":
        tasks = load_json(args.tasks)
        result = reconstruct_sprint(
            tasks,
            target=args.target,
            open_prs=load_json(args.open_prs),
            merged_prs=load_json(args.merged_prs),
            repo=args.repo,
            target_head=args.target_head,
        )
        if args.as_json:
            print(json.dumps(result, indent=2))
        else:
            for item in result:
                pr_str = f" (PR #{item['pr']})" if item["pr"] is not None else ""
                note = f" — {'; '.join(item['reasons'])}" if item["reasons"] else ""
                print(f"{item['id']}: {item['status']}{pr_str}{note}")
        return 0

    return 2


if __name__ == "__main__":
    sys.exit(main())
