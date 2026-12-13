"""Regression cases for sprint trust boundaries and the GitHub adapter."""

import json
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
                      "clippy": "passed", "nextest": "passed"}
            if status:
                checks["shared-process"] = status
            evidence = json.dumps({"sha": HEAD, "checks": checks})
            self.assertTrue(sprint.validate_evidence(evidence, "shared contract", HEAD))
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
        self.assertIn("types: [opened, synchronize, reopened, ready_for_review, edited]", workflow)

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

    def test_merge_rechecks_state_under_lock_and_matches_verified_head(self):
        adapter = load_module("sprint-github")
        for changed in (True, False):
            with self.subTest(changed=changed):
                first = {"target_head": BASE, "head": HEAD, "problems": []}
                second = first if not changed else dict(first, head="c" * 40)
                merge = Mock()
                with patch.object(adapter, "snapshot", side_effect=[first, second]), \
                     patch.object(adapter, "gh", merge), patch.object(adapter, "remote_head", return_value=BASE), \
                     patch.object(adapter, "pull", return_value={"state": "MERGED", "baseRefName": TARGET,
                                                               "mergeCommit": {"oid": HEAD}}), \
                     patch.object(adapter, "fetch_candidate", return_value=(HEAD, HEAD)), \
                     patch.object(adapter.sprint, "git_is_ancestor", return_value=True):
                    result = adapter.integrate(REPO, TARGET, 7, 42, "coordinator", merge=True)
                if changed:
                    self.assertTrue(result["problems"])
                    merge.assert_not_called()
                else:
                    merge.assert_called_once_with(REPO, "pr", "merge", "7", "--merge", "--match-head-commit", HEAD)
