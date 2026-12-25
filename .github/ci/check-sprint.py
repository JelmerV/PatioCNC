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

from importlib import import_module

is_docs = import_module("docs-only").is_docs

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

# Written by `patio-i18n` or by the sprint's one translation PR, and regenerated on a conflict, so never an ownership overlap
# (docs/engineering/sprint.md#leftovers-and-translations).
REGENERATED = "locales/"

# GUI code that only shows things: a leaf change. Everything else in gui/ keeps the shared-contract floor, and so do the
# operation cards and Job setup, which set what is cut.
GUI_LEAF = tuple(f"gui/src/{name}" for name in (
    "panels/", "widgets/", "widgets.rs", "fields/", "fields.rs", "theme/", "notices/", "notices.rs", "canvas/overlays/",
    "view3d/", "view3d.rs", "about.rs", "tips.rs", "tour.rs", "viewcube.rs", "zoomcard.rs",
))
GUI_NOT_LEAF = ("gui/src/panels/project/cards/", "gui/src/panels/stock.rs")

MAX_CORRECTION_CYCLES = 3

KEY_LINE = re.compile(
    r"^\s*(?:[-*]\s*)?(?:\*\*)?(Target|Base|Scope|Owns|Depends on|Plan|Acceptance|Verify|Evidence)(?:\*\*)?\s*:\s*(.*)$",
    re.IGNORECASE,
)
PLACEHOLDER = re.compile(r"<[^>\n]{2,}>")
HEX_SHA = re.compile(r"\b[0-9a-fA-F]{7,40}\b")
PR_REF = re.compile(r"#([1-9]\d*)")
FULL_SHA = re.compile(r"[0-9a-f]{40}")
VERIFY_ORDER = ("docs", "ci", "leaf", "shared contract", "integration")
LOCAL_CHECKS = {
    "docs": {"docs", "sizes"},
    "ci": {"docs", "sizes", "ci-scripts"},
    "leaf": {"focused-tests", "fmt", "clippy"},
    "shared contract": {"fmt", "clippy", "nextest", "shared-process"},
    "integration": {"fmt", "clippy", "nextest", "shared-process"},
}
COUNTED_CHECKS = {"focused-tests", "nextest", "shared-process"}
# The job names of .github/workflows/ci.yml (test_ci_scripts.py compares the Linux ones with the workflow's matrix).
CI_JOBS = {
    "Classify PR changes", "Docs and file sizes", "Rust formatting", "Linux core-unit", "Linux core-heavy",
    "Linux core-rest", "Linux gui-heavy", "Linux gui-rest", "Linux clippy", "test",
}
WINDOWS_JOB = "Build and smoke (windows-latest)"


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
    if not any(ch in pattern for ch in "*?["):
        return path == pattern.rstrip("/") or path.startswith(pattern.rstrip("/") + "/")

    def matches(parts, globs):
        if not globs:
            return not parts
        if globs[0] == "**":
            return any(matches(parts[index:], globs[1:]) for index in range(len(parts) + 1))
        return bool(parts and fnmatch.fnmatchcase(parts[0], globs[0]) and matches(parts[1:], globs[1:]))

    return matches(path.split("/"), pattern.split("/"))


def patterns_overlap(a, b):
    """Prove disjointness where possible, otherwise serialize the claims."""
    a, b = (normalize_path(pattern).rstrip("/") for pattern in (a, b))
    a_glob, b_glob = (any(ch in pattern for ch in "*?[") for pattern in (a, b))
    if not a_glob and not b_glob:
        return path_matches_own(a, b) or path_matches_own(b, a)
    if a_glob and b_glob and "**" not in a.split("/") + b.split("/"):
        if len(a.split("/")) != len(b.split("/")):
            return False
    for left, right in zip(a.split("/"), b.split("/")):
        if "**" in (left, right):
            break
        left_glob, right_glob = (any(ch in part for ch in "*?[") for part in (left, right))
        if not left_glob and not fnmatch.fnmatchcase(left, right):
            return False
        if not right_glob and not fnmatch.fnmatchcase(right, left):
            return False
        if left_glob and right_glob:
            # Literal suffixes provide a cheap disjointness proof for common extension globs.
            suffix_a, suffix_b = (re.split(r"[*?\[\]]", part)[-1] for part in (left, right))
            if not (suffix_a.endswith(suffix_b) or suffix_b.endswith(suffix_a)):
                return False
    return True


def ownership_paths(pr):
    owns, _ = parse_owns(parse_contract(pr.get("body") or "").get("Owns", ""))
    return owns + pr_files_list(pr)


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
                    or patterns_overlap(prefix, p)
                    or patterns_overlap(prefix + ".rs", p)
                ):
                    families.add(family)
    return families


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
        reference = PR_REF.fullmatch(item)
        if reference:
            prs.append(int(reference[1]))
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

    rows = verification_rows(changed_files or [], verify.lower())
    if verify.lower() in VALID_VERIFY_ROWS and rows:
        minimum = max(rows, key=VERIFY_ORDER.index)
        if VERIFY_ORDER.index(verify.lower()) < VERIFY_ORDER.index(minimum):
            problems.append(f"evidence: changed files require at least Verify: {minimum}")

    owns_patterns, _ = parse_owns(fields.get("Owns", ""))
    if fields.get("Owns", "").strip() and not has_placeholder(fields["Owns"]) and not owns_patterns:
        problems.append("contract: Owns must name at least one repo-relative path or pattern")

    if changed_files is not None and owns_patterns:
        for path in changed_files:
            norm = normalize_path(path)
            if not any(path_matches_own(norm, pat) for pat in owns_patterns):
                problems.append(f"ownership: changed file {norm!r} is outside contract Owns ({', '.join(owns_patterns)})")

    if open_prs and owns_patterns:
        mine = owns_patterns + list(changed_files or [])
        for other in open_prs:
            other_num = other.get("number")
            if other_num == pr_number and pr_number is not None:
                continue
            problems.extend(ownership_conflicts(mine, other))

    evidence = fields.get("Evidence", "").strip()
    if stage == "ready":
        if not evidence or has_placeholder(evidence):
            problems.append("evidence: Evidence is missing or still a placeholder")
        else:
            problems.extend(validate_evidence(evidence, verify.lower(), head_sha, rows=rows))

    return problems


def ownership_conflicts(mine, other):
    theirs = ownership_paths(other)
    number = other.get("number")
    problems = []
    claims = [[p for p in paths if not normalize_path(p).startswith(REGENERATED)] for paths in (mine, theirs)]
    overlap = next(((a, b) for a in claims[0] for b in claims[1] if patterns_overlap(a, b)), None)
    if overlap:
        problems.append(f"ownership: {overlap[0]!r} overlaps open PR #{number} ({overlap[1]!r}); serialize or transfer the claim")
    families = sorted(shared_families_for(mine) & shared_families_for(theirs))
    if families:
        problems.append(f"ownership: shared contract {', '.join(families)} already open in PR #{number}")
    return problems


def verification_rows(paths, declared):
    """Conservative path floor. Semantic risks can raise the declared row."""
    rows = set()
    for path in paths:
        if is_docs(path.encode()):
            rows.add("docs")
        elif path.startswith(".github/"):
            rows.add("ci")
        elif path.startswith(REGENERATED):
            rows.add("leaf")
        elif path.startswith(("tests/", "examples/", "src/import/") + GUI_LEAF) and path.endswith(".rs")                 and not path.startswith(GUI_NOT_LEAF):
            if Path(path).name in {"main.rs", "mod.rs", "lib.rs"} or path.startswith("tests/support/"):
                rows.add("shared contract")
            else:
                rows.add("leaf")
        elif path.endswith(".rs") or Path(path).name in {"Cargo.toml", "Cargo.lock"}:
            rows.add("shared contract")
        else:
            rows.add("integration")
    if declared in VALID_VERIFY_ROWS:
        rows.add(declared)
    return rows


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def validate_evidence(evidence, verify_row, head_sha=None, *, rows=()):
    """Require one explicit passing result per mandatory check on the full SHA."""
    try:
        record = json.loads(evidence, object_pairs_hook=unique_object)
    except ValueError:
        return ["evidence: expected JSON with sha and checks"]
    if not isinstance(record, dict) or not isinstance(record.get("checks"), dict):
        return ["evidence: expected JSON with sha and checks"]
    sha = record.get("sha")
    if not isinstance(sha, str) or not FULL_SHA.fullmatch(sha) or (head_sha and sha != head_sha):
        return ["evidence: stale verification evidence; sha must equal the full candidate SHA"]
    required = set().union(*(LOCAL_CHECKS[row] for row in set(rows) | {verify_row} if row in LOCAL_CHECKS))
    problems = []
    for name in sorted(required):
        result = record["checks"].get(name)
        if name in COUNTED_CHECKS:
            if not isinstance(result, dict) or result.get("status") != "passed":
                problems.append(f"evidence: mandatory {name} must pass")
            elif type(result.get("tests")) is not int or result["tests"] < 1:
                problems.append(f"evidence: mandatory {name} reports 0 passed or lacks a positive test count")
        elif result != "passed":
            problems.append(f"evidence: mandatory {name} must pass")
    return problems


def review_fields(text):
    fields = {}
    allowed = {"reviewer-role", "review-sha", "verdict", "blocking", "optional", "residual gaps",
               "escalation", "review-context", "coordinator-attestation"}
    for line in (text or "").splitlines():
        key, sep, value = line.partition(":")
        if sep and key.lower() in allowed:
            if key.lower() in fields:
                return {}
            fields[key.lower()] = value.strip()
    return fields


def check_reviews(pr, head_sha, *, coordinator="", reviewers=(), budget=MAX_CORRECTION_CYCLES):
    """Accept an allowlisted GitHub review or an isolated coordinator's attestation."""
    problems = []
    author = (pr.get("author") or {}).get("login", "").lower()
    coordinator = coordinator.lower()
    reviewers = {login.lower() for login in reviewers}
    records = []
    escalations = []
    body_escalation = review_fields(pr.get("body")).get("escalation")
    if body_escalation and body_escalation.lower() != "none":
        escalations.append(body_escalation)
    for source, entries in (("review", pr.get("reviews", [])), ("comment", pr.get("comments", []))):
        for entry in entries:
            login = (entry.get("author") or {}).get("login", "").lower()
            fields = review_fields(entry.get("body"))
            if not login or login == author:
                continue
            state = (entry.get("state") or "").upper()
            if source == "review":
                if login not in reviewers:
                    continue
                if state not in {"APPROVED", "CHANGES_REQUESTED", "DISMISSED"}:
                    continue
                sha = (entry.get("commit") or {}).get("oid", "")
                expected = {"APPROVED": "APPROVE", "CHANGES_REQUESTED": "REQUEST_CHANGES"}.get(state)
                if fields.get("review-sha") != sha or (expected and fields.get("verdict") != expected):
                    problems.append("review: native review commit or verdict disagrees with GitHub")
                    continue
            else:
                if login != coordinator or not coordinator:
                    continue
                sha = fields.get("review-sha", "")
                if fields.get("verdict") and (fields.get("coordinator-attestation") != "independent"
                                              or not fields.get("review-context")):
                    problems.append("review: coordinator attestation requires an independent review context")
                    continue

            escalation = fields.get("escalation")
            if escalation and escalation.lower() != "none":
                escalations.append(escalation)
            verdict = fields.get("verdict")
            if verdict not in {"APPROVE", "REQUEST_CHANGES"}:
                continue
            if fields.get("reviewer-role") != "independent-review" or not FULL_SHA.fullmatch(sha):
                problems.append("review: record lacks a full SHA or is not an independent reviewer")
                continue
            blocking = fields.get("blocking", "")
            if verdict == "REQUEST_CHANGES" and blocking.lower() in {"", "none", "0", "n/a", "-"}:
                problems.append("review: REQUEST_CHANGES without concrete blocking findings")
                continue
            if verdict == "APPROVE" and blocking.lower() != "none":
                problems.append("review: APPROVE verdict still lists unresolved blocking findings or lacks Blocking: none")
                continue
            timestamp = entry.get("submittedAt") or entry.get("createdAt") or ""
            records.append((timestamp, verdict, sha, state))

    rejected_shas = {sha for _, verdict, sha, _ in records if verdict == "REQUEST_CHANGES"}
    rejections = len(rejected_shas)
    exhausted = rejections > budget
    if exhausted:
        problems.append(f"escalation: correction cycle budget ({budget}) exhausted ({rejections} rejected candidates)")
    problems.extend(f"escalation: {note}" for note in escalations)
    records.sort(key=lambda record: (record[0], record[1] == "REQUEST_CHANGES"))
    verdict, sha, state = records[-1][1:] if records else (None, "", "")
    stale = bool(verdict and sha != head_sha)
    if not verdict:
        problems.append("review: missing independent review approval on current candidate SHA")
    elif verdict != "APPROVE":
        problems.append(f"review: latest verdict is {verdict} (cycle {rejections}/{budget})")
    elif sha in rejected_shas:
        problems.append("review: this SHA received blocking findings; submit a corrected candidate")
    elif state == "DISMISSED":
        problems.append("review: latest approval was dismissed")
    elif stale:
        problems.append(f"review: stale review approval (approved {sha}, current head is {head_sha})")
    return problems, {"rejections": rejections, "latest_verdict": verdict, "stale": stale,
                      "budget_exhausted": exhausted, "escalated": bool(escalations) or exhausted}


def check_ci_checks(pr, head_sha=None, *, paths=()):
    """Check all expected jobs from one trusted Actions run and attempt."""
    required = CI_JOBS | ({WINDOWS_JOB} if not paths or not all(is_docs(path.encode()) for path in paths) else set())
    problems = []
    jobs = {}
    for item in pr.get("ciJobs") or []:
        name = item.get("name")
        if name not in required:
            continue
        if name in jobs:
            problems.append(f"ci: duplicate check {name!r}")
        jobs[name] = item
    for name in sorted(required):
        item = jobs.get(name)
        if item is None:
            problems.append(f"ci: missing mandatory check {name!r}")
        elif item.get("head_sha") != head_sha:
            problems.append(f"ci: mandatory check {name!r} has a stale SHA")
        elif item.get("status") != "completed" or item.get("conclusion") != "success":
            problems.append(f"ci: check {name!r} concluded with {(item.get('conclusion') or item.get('status') or 'UNKNOWN').upper()}")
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


def dependency_present(pr, target, branches, repo, target_head):
    merge = (pr.get("mergeCommit") or {}).get("oid")
    return bool(pr.get("state") == "MERGED" and pr.get("baseRefName") in {target, "main", *branches}
                and merge and FULL_SHA.fullmatch(merge) and repo and target_head
                and git_is_ancestor(repo, merge, target_head))


def check_dependencies(depends_on_raw, target, merged_prs, repo=None, head_sha=None, *,
                       target_head=None, branches=()):
    """Prove each merged prerequisite is in the refreshed target and candidate."""
    numbers, tokens = parse_depends_on(depends_on_raw)
    problems = [f"dependency: use an exact PR reference for prerequisite {token!r}" for token in tokens]
    by_number = {pr.get("number"): pr for pr in merged_prs or []}
    for number in numbers:
        pr = by_number.get(number, {})
        if not dependency_present(pr, target, branches, repo, target_head):
            problems.append(f"dependency: target does not include authorized merged PR #{number}")
        elif head_sha and not git_is_ancestor(repo, pr["mergeCommit"]["oid"], head_sha):
            problems.append(f"dependency: head does not include merged PR #{number}")
    return problems


def check_eligible(
    pr,
    *,
    authorized_target,
    open_prs=None,
    merged_prs=None,
    repo=None,
    target_head=None,
    coordinator="",
    reviewers=(),
    branches=(),
    budget=MAX_CORRECTION_CYCLES,
):
    """Full deterministic integration eligibility check for autonomous sprint merge."""
    problems = []
    if not authorized_target or not authorized_target.startswith("sprint/"):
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
    if not FULL_SHA.fullmatch(head_sha):
        problems.append("state: PR is missing a full headRefOid")
    if pr.get("state", "OPEN") != "OPEN":
        problems.append("state: PR must be open")

    changed = pr_files_list(pr)
    if repo and target_head and FULL_SHA.fullmatch(head_sha):
        changed = git_changed_files(repo, target_head, head_sha)
    if not changed:
        problems.append("ownership: no changed files available")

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
            target_head=target_head,
            branches=branches,
        )
    )

    if repo and target_head and FULL_SHA.fullmatch(head_sha) and not git_is_ancestor(repo, target_head, head_sha):
        problems.append(
            f"branch: head {head_sha[:12]} is behind current {authorized_target} head {target_head[:12]}; rebase or merge target first"
        )

    review_problems, review_meta = check_reviews(pr, head_sha, coordinator=coordinator, reviewers=reviewers, budget=budget)
    problems.extend(review_problems)
    problems.extend(check_ci_checks(pr, head_sha=head_sha or None, paths=changed))

    return problems, review_meta


def match_pr_for_task(task, prs):
    """Match only the approved branch (and PR number when supplied)."""
    return next((pr for pr in prs if not pr.get("isCrossRepository")
                 and pr.get("headRefName") == task["branch"] and (task.get("pr") is None or pr.get("number") == task["pr"])), None)


def reconstruct_sprint(tasks, *, target, open_prs=None, merged_prs=None, repo=None, target_head=None,
                       coordinator="", reviewers=(), branches=(), budget=MAX_CORRECTION_CYCLES, ownership_prs=None):
    """Reconstruct stateless sprint task statuses purely from task specs, Git, and GitHub PRs."""
    claims = open_prs if ownership_prs is None else ownership_prs
    open_on_target = [p for p in (open_prs or []) if (p.get("baseRefName") or target) == target]
    present = [pr for pr in merged_prs or [] if dependency_present(pr, target, branches, repo, target_head)]

    statuses = {}
    details = {}

    # Pass 1: classify tasks that already have a merged or open PR.
    for task in tasks:
        tid = task["id"]
        merged = match_pr_for_task(task, present)
        if merged:
            statuses[tid] = "merged"
            details[tid] = {"pr": merged.get("number"), "reasons": []}
            continue
        opened = match_pr_for_task(task, open_on_target)
        if opened:
            problems, meta = check_eligible(
                opened,
                authorized_target=target,
                open_prs=claims,
                merged_prs=merged_prs,
                repo=repo,
                target_head=target_head,
                coordinator=coordinator,
                reviewers=reviewers,
                branches=branches,
                budget=budget,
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
            task_owns = [pattern for path in task["owns"] for pattern in expand_braces(path)]
            reasons.extend(problem for other in claims or [] for problem in ownership_conflicts(task_owns, other))
            statuses[tid] = "blocked" if reasons else "ready-to-start"
        details[tid] = {"pr": None, "reasons": reasons}

    for _ in tasks:
        for task in tasks:
            tid = task["id"]
            if statuses[tid] in {"merged", "escalated", "blocked-by-escalation"}:
                continue
            paused = [dep for dep in task.get("depends_on", [])
                      if statuses.get(dep) in {"escalated", "blocked-by-escalation"}]
            if paused:
                statuses[tid] = "blocked-by-escalation"
                details[tid]["reasons"].append(f"waiting on escalated dependency: {', '.join(paused)}")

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
    p_elig.add_argument("--reviewer", action="append", default=[], help="Trusted native reviewer login; repeatable.")
    p_elig.add_argument("--coordinator", default="", help="Trusted login for coordinator attestations.")
    p_elig.add_argument("--json", action="store_true", dest="as_json", help="Emit structured JSON.")

    p_rec = sub.add_parser("reconstruct", help="Reconstruct sprint task state from Git + plans + PR JSON.")
    p_rec.add_argument("--tasks", required=True, help="JSON file of sprint task definitions.")
    p_rec.add_argument("--target", required=True, help="Sprint integration branch name.")
    p_rec.add_argument("--open-prs", help="JSON file of open PRs.")
    p_rec.add_argument("--merged-prs", help="JSON file of merged PRs.")
    p_rec.add_argument("--repo", help="Optional git repo root.")
    p_rec.add_argument("--target-head", help="Optional current SHA of the sprint branch.")
    p_rec.add_argument("--reviewer", action="append", default=[], help="Trusted native reviewer login; repeatable.")
    p_rec.add_argument("--coordinator", default="", help="Trusted login for coordinator attestations.")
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
            coordinator=args.coordinator,
            reviewers=args.reviewer,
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
            coordinator=args.coordinator,
            reviewers=args.reviewer,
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
