"""Tests for .github/ci/check-sprint.py, sprint CI coverage, and a representative bounded sprint scenario.

Discovered automatically by CI's `python3 -m unittest discover -s .github/ci -p 'test_*.py'`.
"""

import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[1]


def load_module(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), HERE / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


sprint = load_module("check-sprint")


def make_contract(
    *,
    target="sprint/demo",
    base="1111111111111111111111111111111111111111",
    scope="Implement bounded change; no unrelated edits.",
    owns="docs/a.md; overlap with open PRs: none",
    depends_on="none",
    plan="docs/plans/model.md#owners-and-order",
    acceptance="check-docs clean; golden drift: none",
    verify="docs",
    evidence="python3 .github/ci/check-docs.py (0 problems) on aaaaaaa; skipped: native",
    omit_target=False,
):
    lines = []
    if not omit_target:
        lines.append(f"Target:      {target}")
    lines.extend(
        [
            f"Base:        {base}",
            f"Scope:       {scope}",
            f"Owns:        {owns}",
            f"Depends on:  {depends_on}",
            f"Plan:        {plan}",
            f"Acceptance:  {acceptance}",
            f"Verify:      {verify}",
            f"Evidence:    {evidence}",
        ]
    )
    return "```text\n" + "\n".join(lines) + "\n```\n"


def make_review(
    sha,
    *,
    verdict="APPROVE",
    role="independent-review",
    blocking="none",
    optional="none",
    residual="Windows smoke left to CI.",
    escalation="none",
    author="reviewer-bot",
    submitted_at=None,
):
    body = "\n".join(
        [
            f"Reviewer-Role: {role}",
            f"Review-SHA: {sha}",
            f"Verdict: {verdict}",
            f"Blocking: {blocking}",
            f"Optional: {optional}",
            f"Residual gaps: {residual}",
            f"Escalation: {escalation}",
        ]
    )
    return {
        "submittedAt": submitted_at or "2026-01-01T10:00:00Z",
        "author": {"login": author},
        "state": "APPROVED" if verdict == "APPROVE" else "CHANGES_REQUESTED",
        "commit": {"oid": sha},
        "body": body,
    }


def make_evidence(sha, *, row="docs", **overrides):
    names = sprint.LOCAL_CHECKS[row] | {"docs", "sizes"}
    checks = {name: {"status": "passed", "tests": 1} if name in sprint.COUNTED_CHECKS else "passed"
              for name in names}
    checks.update(overrides)
    return json.dumps({"sha": sha, "checks": checks})


def make_ci(sha, *, conclusion="SUCCESS", status="COMPLETED"):
    return [{"name": name, "status": status.lower(), "conclusion": conclusion.lower(), "head_sha": sha}
            for name in sorted(sprint.CI_JOBS | {sprint.WINDOWS_JOB})]


class ContractTests(unittest.TestCase):
    def test_standalone_contract_defaults_target_to_main(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        body = make_contract(omit_target=True, evidence=make_evidence(sha))
        self.assertEqual(
            sprint.validate_contract(body, expected_target="main", head_sha=sha, changed_files=["docs/a.md"]),
            [],
        )

    def test_missing_fields_and_placeholders_fail(self):
        body = make_contract(scope="<one sentence>", verify="unknown-row", evidence="<pending>")
        problems = sprint.validate_contract(body, stage="ready", expected_target="sprint/demo")
        self.assertTrue(any("Scope" in p for p in problems), problems)
        self.assertTrue(any("Verify" in p for p in problems), problems)
        self.assertTrue(any("Evidence" in p for p in problems), problems)

    def test_claim_stage_allows_placeholder_evidence_but_enforces_owns(self):
        body = make_contract(owns="gui/src/app/{edit,actions}.rs, docs/engineering/", verify="shared contract", evidence="<pending>")
        self.assertEqual(
            sprint.validate_contract(
                body,
                stage="claim",
                expected_target="sprint/demo",
                changed_files=["gui/src/app/edit.rs", "docs/engineering/sprint.md"],
            ),
            [],
        )
        out_of_scope = sprint.validate_contract(
            body,
            stage="claim",
            expected_target="sprint/demo",
            changed_files=["gui/src/app/edit.rs", "src/lib.rs"],
        )
        self.assertTrue(any("src/lib.rs" in p and "outside contract Owns" in p for p in out_of_scope), out_of_scope)

    def test_locale_files_never_serialize_two_tasks(self):
        other = {"number": 7, "body": make_contract(owns="gui/src/tour.rs, locales/"), "files": ["locales/nl.json"]}
        self.assertEqual(sprint.ownership_conflicts(["gui/src/about.rs", "locales/", "locales/nl.json"], other), [])
        self.assertTrue(sprint.ownership_conflicts(["gui/src/tour.rs", "locales/"], other))

    def test_only_display_code_and_translations_get_the_leaf_floor(self):
        for path in ("locales/nl.json", "gui/src/panels/status.rs", "gui/src/theme/style.rs", "gui/src/tour.rs"):
            self.assertEqual(sprint.verification_rows([path], ""), {"leaf"}, path)
        for path in ("gui/src/panels/project/cards/rows.rs", "gui/src/panels/stock.rs", "gui/src/app/files.rs",
                     "gui/src/exportui.rs", "gui/src/canvas/tools/node.rs", "gui/src/main.rs", "src/toolpath/tabs.rs"):
            self.assertEqual(sprint.verification_rows([path], ""), {"shared contract"}, path)

    def test_overlap_and_shared_contract_conflicts_against_open_prs(self):
        open_prs = [
            {
                "number": 55,
                "baseRefName": "sprint/demo",
                "body": make_contract(owns="src/document/mod.rs"),
                "files": [{"path": "src/document/mod.rs"}],
            }
        ]
        # Disjoint file in the same shared-contract family (`document`) must fail without resolution.
        body = make_contract(
            owns="src/document/edit.rs; overlap with open PRs: none",
            verify="shared contract",
            evidence="cargo test --locked --workspace --no-fail-fast passed on aaaaaaa",
        )
        problems = sprint.validate_contract(
            body,
            stage="ready",
            expected_target="sprint/demo",
            head_sha="aaaaaaa111111111111111111111111111111111",
            changed_files=["src/document/edit.rs"],
            open_prs=open_prs,
        )
        self.assertTrue(any("shared contract document" in p for p in problems), problems)

        # The previous owner must relinquish the claim and remove overlapping changes.
        same = make_contract(owns="src/document/mod.rs", evidence="ok on aaaaaaa")
        overlap = sprint.validate_contract(same, stage="claim", expected_target="sprint/demo", open_prs=open_prs)
        self.assertTrue(any("overlaps open PR #55" in p for p in overlap), overlap)

        resolved = make_contract(owns="src/document/mod.rs; overlap with open PRs: #55 (handed over)")
        self.assertTrue(sprint.validate_contract(resolved, stage="claim", open_prs=open_prs))
        self.assertFalse(sprint.validate_contract(resolved, stage="claim", open_prs=[]))


class EligibilityTests(unittest.TestCase):
    def base_pr(self, sha="aaaaaaa111111111111111111111111111111111", **overrides):
        pr = {
            "number": 101,
            "author": {"login": "impl-agent"},
            "baseRefName": "sprint/demo",
            "headRefName": "sprint-demo/task-a",
            "headRefOid": sha,
            "isDraft": False,
            "body": make_contract(evidence=make_evidence(sha)),
            "files": [{"path": "docs/a.md"}],
            "reviews": [make_review(sha)],
            "comments": [],
            "ciJobs": make_ci(sha),
        }
        pr.update(overrides)
        return pr

    def test_autonomous_merge_into_main_is_unconditionally_refused(self):
        pr = self.base_pr(baseRefName="main", body=make_contract(target="main", evidence="ok on aaaaaaa111"))
        problems, _ = sprint.check_eligible(pr, authorized_target="main")
        self.assertTrue(any("never allowed" in p for p in problems), problems)

    def test_optional_suggestions_do_not_block_merge(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        pr = self.base_pr(
            sha,
            reviews=[make_review(sha, optional="Consider shorter phrasing in paragraph 2.")],
        )
        problems, _ = sprint.check_eligible(pr, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertEqual(problems, [])

    def test_stale_review_and_stale_evidence_are_rejected(self):
        old_sha = "aaaaaaa111111111111111111111111111111111"
        new_sha = "bbbbbbb222222222222222222222222222222222"
        pr = self.base_pr(
            new_sha,
            body=make_contract(evidence=make_evidence(old_sha)),
            reviews=[make_review(old_sha)],
            ciJobs=make_ci(new_sha),
        )
        problems, meta = sprint.check_eligible(pr, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(meta["stale"])
        self.assertTrue(any("stale verification evidence" in p for p in problems), problems)
        self.assertTrue(any("stale review approval" in p for p in problems), problems)

    def test_self_review_and_same_context_review_are_rejected(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        for role in ("self", "same-context", "implementer"):
            pr = self.base_pr(sha, reviews=[make_review(sha, role=role)])
            problems, _ = sprint.check_eligible(pr, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
            self.assertTrue(any("not an independent reviewer" in p for p in problems), problems)

    def test_verification_failures_zero_tests_and_missing_shared_process(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        # Zero tests passed in filtered run
        pr_zero = self.base_pr(
            sha,
            body=make_contract(verify="leaf", evidence=make_evidence(sha, row="leaf", **{"focused-tests": {"status": "passed", "tests": 0}})),
        )
        probs_zero, _ = sprint.check_eligible(pr_zero, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(any("0 passed" in p for p in probs_zero), probs_zero)

        # Shared contract without local shared-process cargo test
        pr_shared = self.base_pr(
            sha,
            body=make_contract(
                owns="src/history/mod.rs",
                verify="shared contract",
                evidence=make_evidence(sha, row="shared contract", **{"shared-process": "skipped"}),
            ),
            files=[{"path": "src/history/mod.rs"}],
        )
        probs_shared, _ = sprint.check_eligible(pr_shared, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(any("shared-process" in p for p in probs_shared), probs_shared)

        # Failing CI check
        pr_ci = self.base_pr(sha, ciJobs=make_ci(sha, conclusion="FAILURE"))
        probs_ci, _ = sprint.check_eligible(pr_ci, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(any("concluded with FAILURE" in p for p in probs_ci), probs_ci)

    def test_three_correction_cycles_allowed_and_fourth_rejection_escalates(self):
        shas = [
            "1111111aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "2222222bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "3333333ccccccccccccccccccccccccccccccccc",
            "4444444ddddddddddddddddddddddddddddddddd",
        ]
        # 3 rejections followed by approval on the 3rd fix (shas[3]) succeeds.
        reviews_ok = [
            make_review(shas[0], verdict="REQUEST_CHANGES", blocking="docs/a.md:1 — issue 1"),
            make_review(shas[1], verdict="REQUEST_CHANGES", blocking="docs/a.md:2 — issue 2"),
            make_review(shas[2], verdict="REQUEST_CHANGES", blocking="docs/a.md:3 — issue 3"),
            make_review(shas[3], verdict="APPROVE", submitted_at="2026-01-01T11:00:00Z"),
        ]
        pr_ok = self.base_pr(shas[3], reviews=reviews_ok)
        problems_ok, meta_ok = sprint.check_eligible(pr_ok, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertEqual(problems_ok, [])
        self.assertFalse(meta_ok["budget_exhausted"])

        # A 4th rejection exhausts the 3-cycle correction budget and forces escalation.
        reviews_exhausted = reviews_ok[:-1] + [
            make_review(shas[3], verdict="REQUEST_CHANGES", blocking="docs/a.md:4 — still broken")
        ]
        pr_bad = self.base_pr(shas[3], reviews=reviews_exhausted)
        problems_bad, meta_bad = sprint.check_eligible(pr_bad, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(meta_bad["budget_exhausted"])
        self.assertTrue(meta_bad["escalated"])
        self.assertTrue(any("budget (3) exhausted" in p for p in problems_bad), problems_bad)

    def test_verdict_in_pr_body_is_not_a_review(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        body = make_contract(evidence=make_evidence(sha)) + make_review(sha)["body"]
        pr = self.base_pr(sha, body=body, reviews=[])
        problems, _ = sprint.check_eligible(pr, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(any("missing independent review" in p for p in problems), problems)

    def test_pr_author_claiming_independent_role_is_rejected(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        pr = self.base_pr(sha, reviews=[], comments=[{"author": {"login": "impl-agent"}, "body": make_review(sha)["body"]}])
        problems, _ = sprint.check_eligible(pr, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(any("missing independent review" in p for p in problems), problems)

    def test_latest_verdict_follows_submission_time(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        approve = dict(make_review(sha), submittedAt="2026-01-01T10:00:00Z")
        reject = dict(make_review(sha, verdict="REQUEST_CHANGES", blocking="docs/a.md:1 — x"), submittedAt="2026-01-01T11:00:00Z")
        # Approval listed last but submitted first: the later rejection wins.
        pr = self.base_pr(sha, reviews=[reject, approve])
        problems, meta = sprint.check_eligible(pr, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertEqual(meta["latest_verdict"], "REQUEST_CHANGES", problems)

    def test_explicit_escalation_marker_blocks_merge(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        pr = self.base_pr(
            sha,
            comments=[{"author": {"login": "coordinator"}, "body": "Escalation: machining-safety: retract Z changed"}],
        )
        problems, meta = sprint.check_eligible(pr, authorized_target="sprint/demo", reviewers=["reviewer-bot"],
                                                coordinator="coordinator")
        self.assertTrue(meta["escalated"])
        self.assertTrue(any("machining-safety" in p for p in problems), problems)

    def test_reject_without_blocking_findings_or_approve_with_blockers_fails(self):
        sha = "aaaaaaa111111111111111111111111111111111"
        pr_empty_rej = self.base_pr(sha, reviews=[make_review(sha, verdict="REQUEST_CHANGES", blocking="none")])
        p1, _ = sprint.check_eligible(pr_empty_rej, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(any("without concrete blocking findings" in p for p in p1), p1)

        pr_bad_app = self.base_pr(sha, reviews=[make_review(sha, verdict="APPROVE", blocking="src/a.rs:9 — crash")])
        p2, _ = sprint.check_eligible(pr_bad_app, authorized_target="sprint/demo", reviewers=["reviewer-bot"])
        self.assertTrue(any("still lists unresolved blocking findings" in p for p in p2), p2)


class CiWorkflowSprintTests(unittest.TestCase):
    def test_ci_workflow_covers_sprint_prs_and_sprint_pushes(self):
        ci_text = (REPO_ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
        self.assertIn("branches: [main, 'sprint/**']", ci_text)
        # Unfiltered `pull_request:` ensures PRs targeting sprint/** run CI.
        self.assertRegex(ci_text, r"(?m)^  pull_request:\s*$")

    @unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "needs bash on POSIX")
    def test_report_goldens_handles_initial_push_of_new_sprint_branch(self):
        tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, tmp)
        repo = tmp / "repo"
        repo.mkdir()
        git = lambda *a: subprocess.run(["git", "-C", str(repo), *a], check=True, capture_output=True, text=True)
        git("init", "-q")
        git("config", "user.email", "ci@example.invalid")
        git("config", "user.name", "ci")
        (repo / "tests" / "data").mkdir(parents=True)
        (repo / "tests" / "data" / "sample.snapshot.nc").write_text("G0 X0\n", encoding="utf-8")
        git("add", "-A")
        git("commit", "-qm", "base with snapshot")
        (repo / "README.md").write_text("sprint init\n", encoding="utf-8")
        git("add", "-A")
        git("commit", "-qm", "docs commit")
        head = git("rev-parse", "HEAD").stdout.strip()
        out = tmp / "out"
        summary = tmp / "summary.md"
        env = dict(os.environ, GITHUB_STEP_SUMMARY=str(summary))
        subprocess.run(
            ["bash", str(HERE / "report-goldens.sh"), "0" * 40, head, str(out)],
            cwd=repo,
            env=env,
            check=True,
            capture_output=True,
            text=True,
        )
        self.assertFalse((out / "golden-files.txt").exists())
        self.assertIn("No tracked G-code snapshots", summary.read_text(encoding="utf-8"))


class RepresentativeSprintScenarioTests(unittest.TestCase):
    """End-to-end bounded sprint scenario on a real temporary Git repository with remote and worktrees.

    Exercises: dependency ordering, parallel worktrees and ownership enforcement, review rejection with concrete
    blockers vs optional suggestions, correction + verification failure, stale review & evidence detection,
    3-cycle budget exhaustion & escalation fault isolation, stateless interruption recovery, and consolidated PR to main.
    """

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)
        self.remote = self.tmp / "origin.git"
        self.coord = self.tmp / "coordinator"
        subprocess.run(["git", "init", "--bare", "-q", str(self.remote)], check=True)
        subprocess.run(["git", "clone", "-q", str(self.remote), str(self.coord)], check=True)
        self.git(self.coord, "config", "user.email", "sprint@example.invalid")
        self.git(self.coord, "config", "user.name", "Sprint Bot")
        self.git(self.coord, "checkout", "-q", "-b", "main")
        (self.coord / "ROADMAP.md").write_text("# Roadmap\n- task-a\n- task-b\n- task-c\n- task-d\n", encoding="utf-8")
        (self.coord / "docs").mkdir()
        (self.coord / "docs" / "README.md").write_text("# Docs\n", encoding="utf-8")
        self.git(self.coord, "add", "-A")
        self.git(self.coord, "commit", "-qm", "initial main")
        self.git(self.coord, "push", "-q", "-u", "origin", "main")
        self.main_sha = self.rev(self.coord, "HEAD")

        # Create and push sprint integration branch sprint/demo from origin/main.
        self.target = "sprint/demo"
        self.git(self.coord, "checkout", "-q", "-b", self.target, "origin/main")
        self.git(self.coord, "push", "-q", "-u", "origin", self.target)

        self.tasks = [
            {"id": "task-a", "branch": "sprint-demo/task-a", "owns": ["docs/a.md"], "depends_on": []},
            {"id": "task-b", "branch": "sprint-demo/task-b", "owns": ["docs/b.md"], "depends_on": []},
            {"id": "task-c", "branch": "sprint-demo/task-c", "owns": ["docs/c.md"], "depends_on": ["task-a"]},
            {"id": "task-d", "branch": "sprint-demo/task-d", "owns": ["docs/d.md"], "depends_on": ["task-b"]},
        ]

    @staticmethod
    def git(cwd, *args):
        return subprocess.run(["git", "-C", str(cwd), *args], check=True, capture_output=True, text=True)

    def rev(self, cwd, ref="HEAD"):
        return self.git(cwd, "rev-parse", ref).stdout.strip()

    def run_cli(self, *args, stdin_text=None):
        return subprocess.run(
            [sys.executable, str(HERE / "check-sprint.py"), *args],
            input=stdin_text,
            capture_output=True,
            text=True,
        )

    def write_json(self, name, payload):
        p = self.tmp / name
        p.write_text(json.dumps(payload, indent=2), encoding="utf-8")
        return str(p)

    def test_full_bounded_sprint_lifecycle_and_recovery(self):
        sprint_head_0 = self.rev(self.coord, f"origin/{self.target}")

        # 1. Dependency ordering: independent tasks A & B are ready-to-start; dependents C & D are blocked.
        state0 = sprint.reconstruct_sprint(
            self.tasks, target=self.target, reviewers=["reviewer-bot"], open_prs=[], merged_prs=[], repo=self.coord, target_head=sprint_head_0
        )
        by_id = {row["id"]: row["status"] for row in state0}
        self.assertEqual(
            by_id,
            {"task-a": "ready-to-start", "task-b": "ready-to-start", "task-c": "blocked", "task-d": "blocked"},
        )

        # 2. Independent tasks A and B execute concurrently in separate worktrees.
        wt_a = self.tmp / "wt-a"
        wt_b = self.tmp / "wt-b"
        self.git(self.coord, "worktree", "add", "-q", str(wt_a), "-b", "sprint-demo/task-a", f"origin/{self.target}")
        self.git(self.coord, "worktree", "add", "-q", str(wt_b), "-b", "sprint-demo/task-b", f"origin/{self.target}")

        # Out-of-scope edit in task-a fails contract ownership check.
        (wt_a / "docs" / "a.md").write_text("Task A draft\n", encoding="utf-8")
        (wt_a / "docs" / "b.md").write_text("oops out of scope\n", encoding="utf-8")
        self.git(wt_a, "add", "-A")
        self.git(wt_a, "commit", "-qm", "task-a accidental overlap")
        bad_body = make_contract(target=self.target, base=sprint_head_0, owns="docs/a.md", evidence="<pending>")
        res_scope = self.run_cli(
            "contract",
            "--body-file", "-",
            "--stage", "claim",
            "--target", self.target,
            "--repo", str(wt_a),
            "--base-ref", sprint_head_0,
            "--head-ref", "HEAD",
            stdin_text=bad_body,
        )
        self.assertEqual(res_scope.returncode, 1)
        self.assertIn("outside contract Owns", res_scope.stdout)

        # Revert accidental file so task-a owns only docs/a.md.
        self.git(wt_a, "rm", "-q", "docs/b.md")
        self.git(wt_a, "commit", "--amend", "-qm", "task-a initial")
        self.git(wt_a, "push", "-q", "-u", "origin", "sprint-demo/task-a")
        sha_a1 = self.rev(wt_a)

        # Task B commits independently in its own worktree.
        (wt_b / "docs" / "b.md").write_text("Task B draft\n", encoding="utf-8")
        self.git(wt_b, "add", "-A")
        self.git(wt_b, "commit", "-qm", "task-b initial")
        self.git(wt_b, "push", "-q", "-u", "origin", "sprint-demo/task-b")
        sha_b1 = self.rev(wt_b)

        # 3. Review rejection on Task A (cycle 1/3) with concrete blocking finding + optional suggestion.
        pr_a = {
            "number": 101,
            "title": "task-a: add docs/a.md",
            "author": {"login": "impl-a"},
            "baseRefName": self.target,
            "headRefName": "sprint-demo/task-a",
            "headRefOid": sha_a1,
            "isDraft": False,
            "body": make_contract(
                target=self.target,
                base=sprint_head_0,
                owns="docs/a.md",
                evidence=make_evidence(sha_a1),
            ),
            "files": [{"path": "docs/a.md"}],
            "reviews": [
                make_review(
                    sha_a1,
                    verdict="REQUEST_CHANGES",
                    blocking="docs/a.md:1 — missing acceptance summary",
                    optional="Consider adding a heading.",
                )
            ],
            "comments": [],
            "ciJobs": make_ci(sha_a1),
        }
        pr_b = {
            "number": 102,
            "title": "task-b: add docs/b.md",
            "author": {"login": "impl-b"},
            "baseRefName": self.target,
            "headRefName": "sprint-demo/task-b",
            "headRefOid": sha_b1,
            "isDraft": True,
            "body": make_contract(target=self.target, base=sprint_head_0, owns="docs/b.md", evidence="<pending>"),
            "files": [{"path": "docs/b.md"}],
            "reviews": [],
            "comments": [],
            "ciJobs": make_ci(sha_b1),
        }

        state1 = sprint.reconstruct_sprint(
            self.tasks,
            target=self.target,
            reviewers=["reviewer-bot"],
            open_prs=[pr_a, pr_b],
            merged_prs=[],
            repo=self.coord,
            target_head=sprint_head_0,
        )
        self.assertEqual({r["id"]: r["status"] for r in state1}["task-a"], "needs-fix")

        # 4. Correction pass on Task A + simulated CI verification failure.
        (wt_a / "docs" / "a.md").write_text("# Task A\nAcceptance summary included.\n", encoding="utf-8")
        self.git(wt_a, "add", "docs/a.md")
        self.git(wt_a, "commit", "-qm", "task-a address blocking review finding")
        self.git(wt_a, "push", "-q", "origin", "sprint-demo/task-a")
        sha_a2 = self.rev(wt_a)
        pr_a["headRefOid"] = sha_a2
        pr_a["body"] = make_contract(
            target=self.target,
            base=sprint_head_0,
            owns="docs/a.md",
            evidence=make_evidence(sha_a2),
        )
        pr_a["ciJobs"] = make_ci(sha_a2, conclusion="FAILURE")
        self.git(self.coord, "fetch", "-q", "origin")

        probs_fail, _ = sprint.check_eligible(
            pr_a, authorized_target=self.target, reviewers=["reviewer-bot"], open_prs=[pr_a, pr_b], merged_prs=[], repo=self.coord, target_head=sprint_head_0
        )
        self.assertTrue(any("concluded with FAILURE" in p for p in probs_fail), probs_fail)

        # 5. CI passes and reviewer approves A2, then a new commit A3 makes A2 approval & evidence stale.
        pr_a["ciJobs"] = make_ci(sha_a2, conclusion="SUCCESS")
        pr_a["reviews"].append(make_review(sha_a2, verdict="APPROVE", submitted_at="2026-01-01T11:00:00Z"))

        (wt_a / "docs" / "a.md").write_text("# Task A\nAcceptance summary included.\nPolished wording.\n", encoding="utf-8")
        self.git(wt_a, "add", "docs/a.md")
        self.git(wt_a, "commit", "-qm", "task-a post-approval edit")
        self.git(wt_a, "push", "-q", "origin", "sprint-demo/task-a")
        sha_a3 = self.rev(wt_a)
        self.git(self.coord, "fetch", "-q", "origin")
        pr_a["headRefOid"] = sha_a3
        pr_a["ciJobs"] = make_ci(sha_a3, conclusion="SUCCESS")

        probs_stale, meta_stale = sprint.check_eligible(
            pr_a, authorized_target=self.target, reviewers=["reviewer-bot"], open_prs=[pr_a, pr_b], merged_prs=[], repo=self.coord, target_head=sprint_head_0
        )
        self.assertTrue(meta_stale["stale"])
        self.assertTrue(any("stale review approval" in p for p in probs_stale), probs_stale)
        self.assertTrue(any("stale verification evidence" in p for p in probs_stale), probs_stale)

        # 6. Refresh verification evidence and obtain fresh independent review on A3 -> eligible -> merge to sprint/demo.
        pr_a["body"] = make_contract(
            target=self.target,
            base=sprint_head_0,
            owns="docs/a.md",
            evidence=make_evidence(sha_a3),
        )
        pr_a["reviews"].append(make_review(sha_a3, verdict="APPROVE", optional="Nice polish.", submitted_at="2026-01-01T12:00:00Z"))
        res_elig = self.run_cli(
            "eligible",
            "--pr", self.write_json("pr_a.json", pr_a),
            "--authorized-target", self.target,
            "--open-prs", self.write_json("open_ab.json", [pr_a, pr_b]),
            "--merged-prs", self.write_json("merged_0.json", []),
            "--repo", str(self.coord),
            "--target-head", sprint_head_0,
            "--reviewer", "reviewer-bot",
            "--json",
        )
        self.assertEqual(res_elig.returncode, 0, res_elig.stdout + res_elig.stderr)
        self.assertTrue(json.loads(res_elig.stdout)["eligible"])

        # Integrate PR #101 into sprint/demo preserving task-level merge commit traceability.
        self.git(self.coord, "checkout", "-q", self.target)
        self.git(self.coord, "merge", "--no-ff", "-q", f"origin/sprint-demo/task-a", "-m", "Merge PR #101 (task-a)")
        self.git(self.coord, "push", "-q", "origin", self.target)
        merge_a_sha = self.rev(self.coord)
        merged_prs = [
            {
                "number": 101,
                "title": "task-a: add docs/a.md",
                "state": "MERGED",
                "baseRefName": self.target,
                "headRefName": "sprint-demo/task-a",
                "mergeCommit": {"oid": merge_a_sha},
            }
        ]

        # 7. Task B exhausts its 3 correction cycles (4th rejection) -> escalated; dependent task-d paused, unrelated task-c ready!
        pr_b["isDraft"] = False
        pr_b["body"] = make_contract(
            target=self.target,
            base=sprint_head_0,
            owns="docs/b.md",
            evidence=make_evidence(sha_b1),
        )
        pr_b["reviews"] = [
            make_review(sha, verdict="REQUEST_CHANGES", blocking=f"docs/b.md:{i} — unresolved defect {i}")
            for i, sha in enumerate(["4" * 40, "5" * 40, "6" * 40, sha_b1], 1)
        ]

        # 8. Interruption recovery: stateless CLI reconstruct from Git + PR JSON + task list (no sidecar files).
        self.git(self.coord, "fetch", "-q", "origin")
        res_rec = self.run_cli(
            "reconstruct",
            "--tasks", self.write_json("tasks.json", self.tasks),
            "--target", self.target,
            "--open-prs", self.write_json("open_b.json", [pr_b]),
            "--merged-prs", self.write_json("merged_a.json", merged_prs),
            "--repo", str(self.coord),
            "--target-head", merge_a_sha,
            "--reviewer", "reviewer-bot",
            "--json",
        )
        self.assertEqual(res_rec.returncode, 0, res_rec.stderr)
        recovered = {row["id"]: row["status"] for row in json.loads(res_rec.stdout)}
        self.assertEqual(
            recovered,
            {
                "task-a": "merged",
                "task-b": "escalated",
                "task-c": "ready-to-start",
                "task-d": "blocked-by-escalation",
            },
        )

        # 9. Dependent task-c must branch from the updated sprint head (containing task-a).
        # Prove a stale task-c branched from sprint_head_0 fails ancestry/dependency check.
        wt_c_stale = self.tmp / "wt-c-stale"
        self.git(self.coord, "worktree", "add", "-q", str(wt_c_stale), "-b", "sprint-demo/task-c-stale", sprint_head_0)
        (wt_c_stale / "docs" / "c.md").write_text("stale base\n", encoding="utf-8")
        self.git(wt_c_stale, "add", "docs/c.md")
        self.git(wt_c_stale, "commit", "-qm", "task-c on stale base")
        sha_c_stale = self.rev(wt_c_stale)
        pr_c_stale = {
            "number": 103,
            "title": "task-c: add docs/c.md",
            "author": {"login": "impl-c"},
            "baseRefName": self.target,
            "headRefName": "sprint-demo/task-c-stale",
            "headRefOid": sha_c_stale,
            "isDraft": False,
            "body": make_contract(
                target=self.target,
                base=sprint_head_0,
                owns="docs/c.md",
                depends_on="#101",
                evidence=make_evidence(sha_c_stale),
            ),
            "files": [{"path": "docs/c.md"}],
            "reviews": [make_review(sha_c_stale)],
            "comments": [],
            "ciJobs": make_ci(sha_c_stale),
        }
        probs_behind, _ = sprint.check_eligible(
            pr_c_stale,
            authorized_target=self.target, reviewers=["reviewer-bot"],
            open_prs=[pr_b, pr_c_stale],
            merged_prs=merged_prs,
            repo=self.coord,
            target_head=merge_a_sha,
        )
        self.assertTrue(any("does not include merged PR #101" in p for p in probs_behind), probs_behind)
        self.assertTrue(any("is behind current sprint/demo head" in p for p in probs_behind), probs_behind)

        # Now branch task-c properly from updated origin/sprint/demo, verify, approve, and merge.
        wt_c = self.tmp / "wt-c"
        self.git(self.coord, "worktree", "add", "-q", str(wt_c), "-b", "sprint-demo/task-c", f"origin/{self.target}")
        self.assertTrue((wt_c / "docs" / "a.md").is_file())
        (wt_c / "docs" / "c.md").write_text("# Task C\nBuilds on Task A.\n", encoding="utf-8")
        self.git(wt_c, "add", "docs/c.md")
        self.git(wt_c, "commit", "-qm", "task-c on latest sprint head")
        self.git(wt_c, "push", "-q", "-u", "origin", "sprint-demo/task-c")
        sha_c = self.rev(wt_c)
        self.git(self.coord, "fetch", "-q", "origin")

        pr_c = {
            "number": 104,
            "title": "task-c: add docs/c.md",
            "author": {"login": "impl-c"},
            "baseRefName": self.target,
            "headRefName": "sprint-demo/task-c",
            "headRefOid": sha_c,
            "isDraft": False,
            "body": make_contract(
                target=self.target,
                base=merge_a_sha,
                owns="docs/c.md",
                depends_on="#101",
                evidence=make_evidence(sha_c),
            ),
            "files": [{"path": "docs/c.md"}],
            "reviews": [make_review(sha_c)],
            "comments": [],
            "ciJobs": make_ci(sha_c),
        }
        probs_c, _ = sprint.check_eligible(
            pr_c,
            authorized_target=self.target, reviewers=["reviewer-bot"],
            open_prs=[pr_b, pr_c],
            merged_prs=merged_prs,
            repo=self.coord,
            target_head=merge_a_sha,
        )
        self.assertEqual(probs_c, [])

        self.git(self.coord, "checkout", "-q", self.target)
        self.git(self.coord, "merge", "--no-ff", "-q", "origin/sprint-demo/task-c", "-m", "Merge PR #104 (task-c)")
        self.git(self.coord, "push", "-q", "origin", self.target)
        final_sprint_sha = self.rev(self.coord)

        # 10. Sprint closeout: validate consolidated PR contract against main, and confirm autonomous merge to main is refused.
        consolidated_body = make_contract(
            target="main",
            base=self.main_sha,
            scope="Consolidated sprint/demo (PRs #101, #104; #102 escalated).",
            owns="docs/a.md, docs/c.md; overlap with open PRs: none",
            depends_on="none",
            verify="docs",
            evidence=make_evidence(final_sprint_sha),
        )
        res_consol = self.run_cli(
            "contract",
            "--body-file", "-",
            "--stage", "ready",
            "--target", "main",
            "--head-sha", final_sprint_sha,
            "--repo", str(self.coord),
            "--base-ref", self.main_sha,
            "--head-ref", final_sprint_sha,
            stdin_text=consolidated_body,
        )
        self.assertEqual(res_consol.returncode, 0, res_consol.stdout + res_consol.stderr)

        pr_main = {
            "number": 105,
            "author": {"login": "coordinator"},
            "baseRefName": "main",
            "headRefName": self.target,
            "headRefOid": final_sprint_sha,
            "isDraft": False,
            "body": consolidated_body,
            "files": [{"path": "docs/a.md"}, {"path": "docs/c.md"}],
            "reviews": [make_review(final_sprint_sha)],
            "comments": [],
            "ciJobs": make_ci(final_sprint_sha),
        }
        probs_main, _ = sprint.check_eligible(pr_main, authorized_target="main", repo=self.coord, target_head=self.main_sha)
        self.assertTrue(any("never allowed" in p for p in probs_main), probs_main)


if __name__ == "__main__":
    unittest.main()
