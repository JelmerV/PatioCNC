"""Regression cases for sprint trust boundaries and the GitHub adapter."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import test_sprint
from test_sprint import load_module, make_contract, make_review, sprint

HEAD = "a" * 40
BASE = "b" * 40
TARGET = "sprint/demo"
REPO = "owner/project"


class StabilizationTests(unittest.TestCase):
    def test_shared_login_needs_independently_authenticated_coordinator(self):
        pr = test_sprint.EligibilityTests().base_pr(HEAD, reviews=[])
        review = make_review(HEAD)["body"] + "\nReview-Context: fresh-review-7"
        own = {"author": {"login": "impl-agent"}, "body": review}
        forged = dict(own, body=review + "\nCoordinator-Attestation: independent")
        attested = dict(forged, author={"login": "coordinator"})
        for comment, accepted in [(own, False), (forged, False), (attested, True)]:
            with self.subTest(login=comment["author"]["login"], accepted=accepted):
                pr["comments"] = [comment]
                problems, _ = sprint.check_reviews(pr, HEAD, coordinator="coordinator", reviewers=["reviewer-bot"])
                self.assertEqual(not problems, accepted, problems)
        pr["comments"] = [own, forged, attested]
        problems, _ = sprint.check_reviews(pr, HEAD, coordinator="coordinator", reviewers=["reviewer-bot"])
        self.assertFalse(problems, problems)
        # Native approval uses GitHub's authenticated reviewer and actual review commit/state.
        pr["comments"] = []
        pr["reviews"] = [make_review(HEAD)]
        self.assertFalse(sprint.check_reviews(pr, HEAD, reviewers=["reviewer-bot"])[0])
        self.assertTrue(sprint.check_reviews(pr, HEAD, reviewers=["someone-else"])[0])
        pr["reviews"][0]["commit"]["oid"] = BASE
        self.assertTrue(sprint.check_reviews(pr, HEAD, reviewers=["reviewer-bot"])[0])

    def test_keywords_and_nonpassing_mandatory_results_are_blocking(self):
        self.assertTrue(sprint.validate_evidence(f"shared-process skipped; {HEAD}", "shared contract", HEAD))
        for status in ("skipped", "failed", None):
            checks = {"docs": "passed", "sizes": "passed", "ci-scripts": "passed", "fmt": "passed",
                      "clippy": "passed", "nextest": {"status": "passed", "tests": 27}}
            if status:
                checks["shared-process"] = status
            evidence = json.dumps({"sha": HEAD, "checks": checks})
            problems = sprint.validate_evidence(evidence, "shared contract", HEAD)
            self.assertEqual(problems, ["evidence: mandatory shared-process must pass"])
        checks["shared-process"] = {"status": "passed", "tests": 31}
        self.assertFalse(sprint.validate_evidence(
            json.dumps({"sha": HEAD, "checks": checks}), "shared contract", HEAD,
        ))
        self.assertTrue(sprint.validate_contract(
            make_contract(owns="src/toolpath/new.rs", verify="docs"), stage="claim",
            changed_files=["src/toolpath/new.rs"],
        ))
        self.assertTrue(sprint.validate_evidence(
            json.dumps({"sha": HEAD[:12], "checks": {"docs": "passed", "sizes": "passed"}}), "docs", HEAD,
        ))

    def test_unrelated_or_incomplete_ci_is_blocking(self):
        pr = {"statusCheckRollup": [{"name": "unrelated", "headSha": HEAD,
                                   "status": "COMPLETED", "conclusion": "SUCCESS"}]}
        self.assertTrue(sprint.check_ci_checks(pr, HEAD))

    def test_cross_branch_dependency_requires_real_target_ancestry(self):
        merged = [{"number": 44, "state": "MERGED", "baseRefName": "main", "mergeCommit": {"oid": BASE}}]
        with patch.object(sprint, "git_is_ancestor", return_value=True) as ancestry:
            self.assertFalse(sprint.check_dependencies("#44", TARGET, merged, repo=".", target_head=HEAD))
            ancestry.assert_called_with(".", BASE, HEAD)
            merged[0]["mergeCommit"] = None
            self.assertTrue(sprint.check_dependencies("#44", TARGET, merged, repo=".", target_head=HEAD))

    def test_overlap_acknowledgment_does_not_transfer_ownership(self):
        other = {"number": 2, "baseRefName": "main", "body": make_contract(owns="docs/**/p*.md"),
                 "files": ["docs/new/plan.md"]}
        mine = make_contract(owns="docs/new/*.md; overlap: #2")
        self.assertTrue(sprint.patterns_overlap("docs/**/p*.md", "docs/new/*.md"))
        self.assertFalse(sprint.patterns_overlap("src/**/p*.rs", "docs/new/*.md"))
        self.assertTrue(sprint.validate_contract(mine, stage="claim", open_prs=[other]))
        other["body"] = make_contract(owns="docs/old/")
        self.assertTrue(sprint.validate_contract(mine, stage="claim", open_prs=[other]))
        other["files"] = ["docs/old/plan.md"]
        self.assertFalse(sprint.validate_contract(mine, stage="claim", open_prs=[other]))

    def test_recovery_includes_unrelated_open_prs(self):
        task = {"id": "a", "branch": "demo/a", "owns": ["docs/a.md"], "depends_on": []}
        unrelated = {"number": 2, "baseRefName": "main", "files": ["docs/a.md"]}
        state = sprint.reconstruct_sprint([task], target=TARGET, open_prs=[unrelated])
        self.assertEqual(state[0]["status"], "blocked")

    def test_repeated_rejections_consume_one_cycle_and_dismissed_approval_blocks(self):
        rejection = make_review(HEAD, verdict="REQUEST_CHANGES", blocking="docs/a.md:1 — defect")
        pr = {"reviews": [rejection] * 4}
        _, meta = sprint.check_reviews(pr, HEAD, reviewers=["reviewer-bot"])
        self.assertEqual(meta["rejections"], 1)
        self.assertFalse(meta["budget_exhausted"])
        pr["reviews"] = [dict(make_review(HEAD), state="DISMISSED")]
        self.assertTrue(sprint.check_reviews(pr, HEAD, reviewers=["reviewer-bot"])[0])

    def test_body_edits_have_no_stale_contract_job(self):
        workflow = (Path(__file__).resolve().parents[1] / "workflows/ci.yml").read_text()
        self.assertNotIn("github.event.pull_request.body", workflow)
        self.assertIn("types: [opened, synchronize, reopened, ready_for_review]", workflow)

    def test_ci_run_selection_rejects_stale_base_and_uses_latest_attempt(self):
        adapter = load_module("sprint-github")
        pr = {"number": 7, "headRefOid": HEAD, "baseRefName": TARGET}
        latest = {"id": 13, "head_sha": HEAD, "event": "pull_request", "path": ".github/workflows/ci.yml",
                  "status": "in_progress", "conclusion": None, "run_attempt": 2,
                  "pull_requests": [{"number": 7, "head": {"sha": HEAD},
                                     "base": {"sha": BASE, "ref": TARGET}}]}
        wrong = dict(latest, id=14, pull_requests=[{"number": 7, "head": {"sha": HEAD},
                                                   "base": {"sha": "c" * 40, "ref": TARGET}}])
        previous = dict(latest, id=12, status="completed", conclusion="success", run_attempt=1)
        with patch.object(adapter, "api", side_effect=[
            [{"workflow_runs": [wrong, latest, previous]}], [{"jobs": []}],
        ]) as api:
            jobs, run = adapter.workflow_jobs(REPO, pr, BASE)
            self.assertEqual((jobs, run), ([], (13, 2, "in_progress", None)))
            self.assertEqual(api.call_args.args[1], "actions/runs/13/attempts/2/jobs?per_page=100")

    def test_authorization_is_recovered_only_from_trusted_comment(self):
        adapter = load_module("sprint-github")
        manifest = {"target": TARGET, "tasks": [{"id": "a", "branch": "demo/a", "owns": ["docs/a.md"],
                                                "depends_on": []}], "exclusions": ["src/"], "budgets": {
            "correction_cycles": 3, "task_limit": 1}, "reviewers": ["reviewer-bot"], "integration_branches": []}
        auth = {"author": {"login": "coordinator"}, "body": "Sprint-Authorization: " + json.dumps(manifest)}
        pr = {"state": "OPEN", "isDraft": True, "baseRefName": "main", "headRefName": TARGET,
              "headRefOid": BASE, "comments": [auth]}
        self.assertEqual(adapter.read_authorization(pr, TARGET, "coordinator"), manifest)
        pr["comments"][0] = dict(auth, author={"login": "impl-agent"})
        with self.assertRaises(ValueError):
            adapter.read_authorization(pr, TARGET, "coordinator")

    def test_branch_gate_requires_strict_protection_and_refuses_deferred_merge(self):
        adapter = load_module("sprint-github")
        rule = {"type": "required_status_checks", "parameters": {
            "strict_required_status_checks_policy": True, "required_status_checks": [{"context": "test", "integration_id": 15368}]}}
        pr = {"mergeStateStatus": "CLEAN", "autoMergeRequest": None}
        for rules, accepted in [([], False), ([rule], True), ([rule, {"type": "merge_queue"}], False)]:
            with patch.object(adapter, "api", side_effect=[rules, {"protected": bool(rules)}]):
                self.assertEqual(not adapter.protection(REPO, TARGET, pr), accepted)
        with patch.object(adapter, "api", side_effect=[[rule], {"protected": True}]):
            self.assertTrue(adapter.protection(REPO, TARGET, dict(pr, mergeStateStatus="BEHIND")))

    def test_parallel_integrators_share_a_lock_across_linked_worktrees(self):
        adapter = load_module("sprint-github")
        with tempfile.TemporaryDirectory() as tmp:
            checkout, linked = Path(tmp) / "main", Path(tmp) / "linked"
            subprocess.run(["git", "init", "-q", checkout], check=True)
            subprocess.run(["git", "-C", checkout, "-c", "user.name=Test", "-c", "user.email=t@example.org",
                            "commit", "-qm", "base", "--allow-empty"], check=True)
            subprocess.run(["git", "-C", checkout, "worktree", "add", "-q", "--detach", linked], check=True)
            child_code = (
                "import importlib, sys; sys.path.insert(0, sys.argv[1]); "
                "adapter = importlib.import_module('sprint-github'); "
                "print('waiting', flush=True); "
                "lock = adapter.integration_lock(sys.argv[2], sys.argv[3]); "
                "lock.__enter__(); print('acquired', flush=True); lock.__exit__(None, None, None)"
            )
            with patch.object(adapter, "run", return_value=str(checkout / ".git")):
                with adapter.integration_lock(REPO, TARGET):
                    child = subprocess.Popen([sys.executable, "-c", child_code, str(Path(__file__).parent),
                                              REPO, TARGET], cwd=linked, stdout=subprocess.PIPE, text=True)
                    try:
                        self.assertEqual(child.stdout.readline().strip(), "waiting")
                        with self.assertRaises(subprocess.TimeoutExpired):
                            child.wait(timeout=0.15)
                    except BaseException:
                        child.kill()
                        child.communicate()
                        raise
                out, _ = child.communicate(timeout=5)
                self.assertEqual(out.strip(), "acquired")
                self.assertEqual(child.returncode, 0)

    def test_fenced_merge_identity_cannot_bypass_other_destinations(self):
        adapter = load_module("sprint-github")
        entry = {"id": 13, "target": "branch", "enforcement": "active", "source_type": "Repository"}
        rule = {"conditions": {"ref_name": {"include": ["~ALL"], "exclude": [f"refs/heads/{TARGET}"]}},
                "rules": [{"type": "update"}], "bypass_actors": [{"actor_type": "Team", "actor_id": 17}]}
        identity = {"login": "merge-user", "type": "User"}
        with patch.object(adapter, "items", return_value=[entry]), patch.object(adapter, "api", return_value=rule):
            with patch.object(adapter, "github_api", side_effect=[identity, [[{"login": "maintainer"}]]]):
                self.assertFalse(adapter.destination_fence(REPO, TARGET))
            with patch.object(adapter, "github_api", side_effect=[identity, [[{"login": "merge-user"}]]]):
                self.assertTrue(adapter.destination_fence(REPO, TARGET))
            rule.pop("bypass_actors")
            with patch.object(adapter, "github_api", return_value=identity):
                self.assertTrue(adapter.destination_fence(REPO, TARGET))

    def test_fork_pr_with_matching_head_cannot_complete_approved_task(self):
        tasks = [{"id": "a", "branch": "demo/a", "owns": ["docs/a.md"], "depends_on": []},
                 {"id": "b", "branch": "demo/b", "owns": ["docs/b.md"], "depends_on": ["a"]}]
        merged = [{"number": 2, "state": "MERGED", "baseRefName": TARGET, "headRefName": "demo/a",
                   "isCrossRepository": True, "mergeCommit": {"oid": BASE}}]
        with patch.object(sprint, "git_is_ancestor", return_value=True):
            state = sprint.reconstruct_sprint(tasks, target=TARGET, merged_prs=merged, repo=".", target_head=HEAD)
        self.assertEqual([task["status"] for task in state], ["ready-to-start", "blocked"])

    def test_merge_rechecks_state_under_lock_and_matches_verified_head(self):
        adapter = load_module("sprint-github")
        for change in ("head", "base", None):
            with self.subTest(change=change):
                candidate = {key: None for key in adapter.PR_FIELDS.split(",")}
                candidate.update(headRefOid=HEAD, baseRefName=TARGET)
                first = {"target_head": BASE, "head": HEAD, "problems": [], "state": [None, candidate]}
                second = dict(first, head="c" * 40) if change == "head" else first
                current = dict(candidate, baseRefName="main") if change == "base" else candidate
                merge = Mock()
                with patch.object(adapter, "snapshot", side_effect=[first, second]), \
                     patch.object(adapter, "gh", merge), patch.object(adapter, "remote_head", return_value=BASE), \
                     patch.object(adapter, "pull", side_effect=[current, {"state": "MERGED", "baseRefName": TARGET,
                                                                         "mergeCommit": {"oid": HEAD}}]), \
                     patch.object(adapter, "fetch_candidate", return_value=(HEAD, HEAD)), \
                     patch.object(adapter.sprint, "git_is_ancestor", return_value=True):
                    result = adapter.integrate(REPO, TARGET, 7, 42, "coordinator", merge=True)
                if change:
                    self.assertTrue(result["problems"])
                    merge.assert_not_called()
                else:
                    merge.assert_called_once_with(REPO, "pr", "merge", "7", "--merge", "--match-head-commit", HEAD)
