"""Tests for the CI support scripts: python3 -m unittest discover -s .github/ci -p 'test_*.py'

Run by the `test` job of .github/workflows/ci.yml, so a broken summarizer or guard fails the required check.
"""

import importlib.util
import os
import re
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), HERE / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


summarize_tests = load("summarize-tests")
expect_tests = load("expect-tests")

JUNIT_OK = """<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="3" failures="0" errors="0">
  <testsuite name="patiocnc-core::integration" tests="2">
    <testcase name="golden::golden_matrix" time="12.5"/>
    <testcase name="cli::exports" time="0.4"><skipped/></testcase>
  </testsuite>
  <testsuite name="patiocnc-gui::bin/patiocnc" tests="1">
    <testcase name="panels::bottom::bar_tests::the_bottom_bars_fit_in_every_step" time="2.0"/>
  </testsuite>
</testsuites>
"""

JUNIT_FAIL = JUNIT_OK.replace(
    '<testcase name="golden::golden_matrix" time="12.5"/>',
    '<testcase name="golden::golden_matrix" time="12.5"><failure message="diff"/></testcase>',
)

DOC_LOG_OK = "running 4 tests\ntest result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.52s\n"
DOC_LOG_FAIL = "test result: FAILED. 3 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.52s\n"


class Files(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())

    def tearDown(self):
        shutil.rmtree(self.dir)

    def write(self, name, text):
        path = self.dir / name
        path.write_text(text, encoding="utf-8")
        return str(path)


class SummarizeTests(Files):
    def run_summary(self, junit, docs=()):
        return summarize_tests.summarize(junit, list(docs), {"TESTS_OUTCOME": "success"})

    def test_good_results_pass_and_are_counted(self):
        text, ok = self.run_summary([self.write("j.xml", JUNIT_OK)], [self.write("d.log", DOC_LOG_OK)])
        self.assertTrue(ok, text)
        self.assertIn("| Core | 1 | 0 | 1 | 12.5s |", text)
        self.assertIn("| GUI | 1 | 0 | 0 | 2.0s |", text)
        self.assertIn("| Doc tests | 4 | 0 | 0 | 0.5s |", text)
        self.assertIn("Workspace tests — **success**", text)

    def test_a_failed_test_fails_and_is_named(self):
        text, ok = self.run_summary([self.write("j.xml", JUNIT_FAIL)])
        self.assertFalse(ok)
        self.assertIn("`patiocnc-core::integration` `golden::golden_matrix`", text)

    def test_a_missing_junit_file_fails(self):
        text, ok = self.run_summary([str(self.dir / "absent.xml")])
        self.assertFalse(ok)
        self.assertIn("is missing", text)

    def test_a_malformed_junit_file_fails(self):
        text, ok = self.run_summary([self.write("j.xml", "<testsuites><testsuite")])
        self.assertFalse(ok)
        self.assertIn("not a readable JUnit file", text)

    def test_an_empty_junit_file_fails(self):
        text, ok = self.run_summary([self.write("j.xml", "<testsuites/>")])
        self.assertFalse(ok)
        self.assertIn("lists no test case", text)

    def test_doc_tests_missing_empty_or_failing_fail(self):
        junit = self.write("j.xml", JUNIT_OK)
        for docs, words in (
            ([str(self.dir / "absent.log")], "doc tests did not run"),
            ([self.write("d-empty.log", "error[E0425]: cannot find value\n")], "no `test result:` line"),
            ([self.write("d-fail.log", DOC_LOG_FAIL)], "| Doc tests | 3 | 1 |"),
        ):
            text, ok = self.run_summary([junit], docs)
            self.assertFalse(ok, docs)
            self.assertIn(words, text)

    def test_the_files_of_several_jobs_add_up_under_a_title(self):
        other = JUNIT_OK.replace("golden::golden_matrix", "cache::lru").replace("cli::exports", "cache::sweep").replace("panels::bottom::bar_tests::", "audit::")
        text, ok = summarize_tests.summarize([self.write("a.xml", JUNIT_OK), self.write("b.xml", other)], [], {}, "All test jobs")
        self.assertTrue(ok, text)
        self.assertIn("## All test jobs", text)
        self.assertIn("| Core | 2 | 0 | 2 | 25.0s |", text)
        self.assertIn("| GUI | 2 | 0 | 0 | 4.0s |", text)

    def test_a_test_that_ran_in_two_jobs_fails(self):
        text, ok = self.run_summary([self.write("a.xml", JUNIT_OK), self.write("b.xml", JUNIT_OK)])
        self.assertFalse(ok)
        self.assertIn("`patiocnc-core::integration` `golden::golden_matrix` ran twice", text)

    def test_the_command_line_exit_status(self):
        script = HERE / "summarize-tests.py"
        good = subprocess.run(["python3" if shutil.which("python3") else "python", str(script), "--junit", self.write("j.xml", JUNIT_OK)], capture_output=True, text=True)
        self.assertEqual(good.returncode, 0, good.stderr)
        bad = subprocess.run(["python3" if shutil.which("python3") else "python", str(script), "--junit", str(self.dir / "absent.xml")], capture_output=True, text=True)
        self.assertEqual(bad.returncode, 1)
        self.assertIn("::error::", bad.stderr)


class TestJobSplit(unittest.TestCase):
    """The Linux test jobs of ci.yml run every test target, and a crate's two jobs split its tests without a gap."""

    @classmethod
    def setUpClass(cls):
        root = HERE.parent.parent
        cls.workflow = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        block = cls.workflow.split("  linux:\n", 1)[1].split("        include:\n", 1)[1].split("    defaults:\n", 1)[0]
        cls.jobs = []
        for line in block.splitlines():
            if line.strip().startswith("#") or not line.strip():
                continue
            key, _, value = line.strip().removeprefix("- ").partition(": ")
            if line.strip().startswith("- "):
                cls.jobs.append({})
            cls.jobs[-1][key] = value
        cls.manifests = "".join((root / path).read_text(encoding="utf-8")
                                for path in ("Cargo.toml", "gui/Cargo.toml", "crates/patio-verify/Cargo.toml"))
        cls.tests_step = cls.workflow.split("      - name: Tests\n", 1)[1].split("      - name: ", 1)[0]

    def test_every_test_target_is_in_a_job(self):
        targets = " ".join(job.get("targets", "") for job in self.jobs)
        self.assertIn("--lib", targets)
        tables = re.findall(r"^\[\[(bin|test)\]\]\nname = \"([^\"]+)\"", self.manifests, re.M)
        self.assertGreaterEqual(len(tables), 5, tables)
        for kind, name in tables:
            self.assertIn(f"--{kind} {name}", targets, "a test target of Cargo.toml that no Linux test job builds and runs")
        for job in self.jobs:
            if "targets" in job:
                self.assertIn("--workspace", job["targets"], job)

    def test_a_split_is_an_expression_and_its_negation_over_the_same_targets(self):
        split = {}
        for job in self.jobs:
            self.assertEqual("heavy" in job, "select" in job, job)
            if "heavy" in job:
                self.assertIn("targets", job, job)
                split.setdefault(job["heavy"], []).append(job)
        self.assertGreaterEqual(len(split), 2, "the core's and the GUI's tests are each split over two jobs")
        for variable, jobs in split.items():
            self.assertRegex(self.workflow, rf"(?m)^  {variable}: \S", f"{variable} is not defined in the workflow's env")
            self.assertEqual(sorted(job["select"] for job in jobs), ["heavy", "rest"], variable)
            self.assertEqual(jobs[0]["targets"], jobs[1]["targets"], variable)
        # The step that turns `select` into the filter: the expression itself, its negation, or every test.
        for line in ('heavy) filter=${!HEAVY} ;;', 'rest) filter="not (${!HEAVY})" ;;', '*) filter="all()" ;;'):
            self.assertIn(line, self.tests_step)

    def test_the_tests_step_applies_the_filter_and_refuses_an_empty_selection(self):
        runs = [line for line in self.tests_step.splitlines() if "cargo nextest run" in line]
        self.assertEqual(len(runs), 1, runs)
        self.assertIn(' -E "$filter" ', runs[0], "without it both jobs of a split run every test")
        self.assertIn(" --no-tests=fail ", runs[0], "without it a filter that selects nothing passes")
        self.assertIn("${{ matrix.targets }}", runs[0])

    def test_the_combined_summary_adds_up_every_test_job(self):
        step = self.workflow.split("      - name: Summarize all test jobs together\n", 1)[1].split("      - name: ", 1)[0]
        listed = re.search(r"for suite in ([a-z -]+); do", step).group(1).split()
        self.assertEqual(sorted(listed), sorted(job["suite"] for job in self.jobs if "targets" in job))

    def test_the_sprint_checker_expects_these_jobs(self):
        sprint = load("check-sprint")
        self.assertEqual({f"Linux {job['suite']}" for job in self.jobs}, {name for name in sprint.CI_JOBS if name.startswith("Linux ")})


class ExpectTests(Files):
    def status(self, text, *extra):
        return expect_tests.main([self.write("run.log", text), *extra])

    def test_passed_tests_pass(self):
        log = "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n" + DOC_LOG_OK
        self.assertEqual(self.status(log), 0)

    def test_a_filter_that_selects_nothing_fails(self):
        log = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 600 filtered out; finished in 0.00s\n"
        self.assertEqual(self.status(log), 1)

    def test_a_log_without_results_fails(self):
        self.assertEqual(self.status("error: could not compile `patiocnc-core`\n"), 1)
        self.assertEqual(expect_tests.main([str(self.dir / "absent.log")]), 1)

    def test_a_minimum(self):
        self.assertEqual(self.status(DOC_LOG_OK, "--min", "5"), 1)
        self.assertEqual(self.status(DOC_LOG_OK, "--min", "4"), 0)


# POSIX only: on Windows `bash` may be WSL's, which cannot read the Windows temp paths. CI runs these on Linux.
@unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "needs bash on a POSIX system")
class LinuxDepsBackground(Files):
    script = str(HERE / "linux-deps-background.sh")

    def run_script(self, *args, installer=None):
        env = dict(os.environ)
        if installer is not None:
            # A file of its own for each start: the background job may read it after this returns.
            env["LINUX_DEPS_INSTALLER"] = self.write(f"installer-{len(os.listdir(self.dir))}.sh", textwrap.dedent(installer))
        return subprocess.run(["bash", self.script, *args], env=env, capture_output=True, text=True, timeout=60)

    def test_a_successful_install_passes(self):
        state = str(self.dir / "state")
        self.assertEqual(self.run_script("start", state, installer="echo installed\n").returncode, 0)
        done = self.run_script("wait", state, "20")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertIn("installed", Path(state, "apt.log").read_text())

    def test_a_failed_install_fails_with_its_log(self):
        state = str(self.dir / "state")
        self.run_script("start", state, installer="echo 'E: Unable to locate package'\nexit 100\n")
        done = self.run_script("wait", state, "20")
        self.assertEqual(done.returncode, 1)
        self.assertIn("exit status 100", done.stdout)
        self.assertIn("Unable to locate package", done.stdout)

    def test_a_hanging_install_times_out(self):
        state = str(self.dir / "state")
        self.run_script("start", state, installer="sleep 4\n")
        done = self.run_script("wait", state, "1")
        self.assertEqual(done.returncode, 1)
        self.assertIn("did not finish in 1s", done.stdout)


class DocsOnly(Files):
    """docs-only.py on a throwaway repository: a base commit, then a commit that applies the given change."""

    def classify(self, change):
        repo = Path(tempfile.mkdtemp(dir=self.dir))
        git = lambda *a: subprocess.run(["git", "-C", str(repo), *a], check=True, capture_output=True, text=True)
        git("init", "-q")
        git("config", "user.email", "ci@example.invalid")
        git("config", "user.name", "ci")
        (repo / "src").mkdir()
        (repo / "src" / "lib.rs").write_text("pub fn f() {}\n")
        (repo / "README.md").write_text("x\n")
        git("add", "-A")
        git("commit", "-qm", "base")
        change(repo)
        git("add", "-A")
        git("commit", "-qm", "head")
        out = subprocess.run(
            ["python3", str(HERE / "docs-only.py"), "HEAD~1", "HEAD"],
            cwd=repo, check=True, capture_output=True, text=True,
        )
        return out.stdout.strip()

    @staticmethod
    def write(*paths):
        def change(repo):
            for p in paths:
                f = repo / p
                f.parent.mkdir(parents=True, exist_ok=True)
                f.write_text("changed\n")
        return change

    def test_markdown_for_people_and_agents_is_docs_only(self):
        self.assertEqual(
            self.classify(self.write("README.md", "ROADMAP.md", "AGENTS.md", "CLAUDE.md", "CHANGELOG.md",
                                     "docs/plans/model.md", ".agents/skills/plan/SKILL.md",
                                     "src/AGENTS.md", "src/toolpath/CLAUDE.md", "website/AGENTS.md")),
            "true",
        )

    def test_mixed_documentation_and_production_changes_are_not_docs_only(self):
        self.assertEqual(self.classify(self.write("docs/plans/model.md", "src/lib.rs")), "false")
        self.assertEqual(self.classify(self.write("AGENTS.md", "Cargo.toml")), "false")
        self.assertEqual(self.classify(self.write(".agents/skills/plan/SKILL.md", ".github/workflows/ci.yml")), "false")

    def test_other_files_in_documentation_folders_are_not_docs_only(self):
        self.assertEqual(self.classify(self.write("website/index.html")), "false")
        self.assertEqual(self.classify(self.write("tests/data/README.md")), "false")
        self.assertEqual(self.classify(self.write("src/notes.md")), "false")
        self.assertEqual(self.classify(self.write(".agents/skills/plan/run.sh")), "false")
        self.assertEqual(self.classify(self.write("docs/images/shot.png")), "false")

    def test_moving_source_into_docs_is_not_docs_only(self):
        def move(repo):
            (repo / "docs").mkdir()
            (repo / "src" / "lib.rs").rename(repo / "docs" / "lib.md")
        self.assertEqual(self.classify(move), "false")

    def test_a_symlink_is_not_docs_only(self):
        def link(repo):
            (repo / ".claude").mkdir()
            os.symlink("../.agents/skills", repo / ".claude" / "skills")
        self.assertEqual(self.classify(link), "false")


class CheckDocs(Files):
    """check-docs.py on a small repository built in a temporary folder."""

    check_docs = load("check-docs")

    def repo(self, **overrides):
        files = {
            "AGENTS.md": "[r](ROADMAP.md) [d](docs/README.md) [p](.agents/skills/plan/SKILL.md) [s](src/AGENTS.md)\n",
            "CLAUDE.md": "@AGENTS.md\n",
            "ROADMAP.md": "# Roadmap\n\nSee [the step](docs/plan.md#step-one-first).\n",
            "docs/README.md": "# Docs\n",
            "docs/plan.md": "# Plan\n\n## Step one: first\n\n```\n## not a heading\n```\n",
            ".agents/skills/plan/SKILL.md": "---\nname: plan\ndescription: Plan things.\n---\n# Plan\n",
            "src/AGENTS.md": "# Core\n\nSee [root](../AGENTS.md).\n",
            "src/CLAUDE.md": "@AGENTS.md\n",
        }
        files.update(overrides)
        root = Path(tempfile.mkdtemp(dir=self.dir))
        for name, text in files.items():
            if text is None:
                continue
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        return root

    def problems(self, **overrides):
        return self.check_docs.check(self.repo(**overrides))

    def test_a_consistent_repository_passes(self):
        self.assertEqual(self.problems(), [])

    def test_a_missing_file_is_reported(self):
        self.assertIn("docs/README.md: link to missing file gone.md", self.problems(**{"docs/README.md": "[x](gone.md)\n"}))

    def test_a_missing_heading_is_reported(self):
        found = self.problems(**{"ROADMAP.md": "[x](docs/plan.md#step-two)\n"})
        self.assertIn("ROADMAP.md: no heading for #step-two in docs/plan.md", found)

    def test_links_inside_code_are_ignored(self):
        self.assertEqual(self.problems(**{"docs/README.md": "`[x](gone.md)`\n\n```\n[y](gone.md)\n```\n"}), [])

    def test_a_skill_whose_name_differs_from_its_folder_is_reported(self):
        found = self.problems(**{".agents/skills/plan/SKILL.md": "---\nname: planning\ndescription: x\n---\n"})
        self.assertTrue(any("name is 'planning'" in p for p in found), found)

    def test_a_skill_without_description_is_reported(self):
        found = self.problems(**{".agents/skills/plan/SKILL.md": "---\nname: plan\n---\n"})
        self.assertTrue(any("description missing" in p for p in found), found)

    def test_an_unlinked_skill_or_folder_guide_is_reported(self):
        found = self.problems(**{"AGENTS.md": "[r](ROADMAP.md) [d](docs/README.md)\n"})
        self.assertIn("AGENTS.md: does not link the plan skill", found)
        self.assertIn("AGENTS.md: does not link src/AGENTS.md", found)

    def test_a_folder_guide_without_claude_import_is_reported(self):
        found = self.problems(**{"src/CLAUDE.md": None})
        self.assertIn("src/CLAUDE.md: missing (one line: @AGENTS.md)", found)

    def test_the_claude_skills_link_must_point_at_the_agent_skills(self):
        root = self.repo()
        (root / ".claude").mkdir()
        os.symlink("../elsewhere", root / ".claude" / "skills")
        self.assertTrue(any(p.startswith(".claude/skills: must be a link") for p in self.check_docs.check(root)))

    def test_the_placeholder_git_writes_without_symlinks_is_accepted(self):
        root = self.repo()
        (root / ".claude").mkdir()
        (root / ".claude" / "skills").write_text("../.agents/skills")
        self.assertEqual(self.check_docs.check(root), [])

    def test_a_copied_skills_folder_is_refused(self):
        root = self.repo()
        (root / ".claude" / "skills" / "plan").mkdir(parents=True)
        (root / ".claude" / "skills" / "plan" / "SKILL.md").write_text("---\nname: plan\ndescription: copy\n---\n")
        self.assertTrue(any(p.startswith(".claude/skills: must be a link") for p in self.check_docs.check(root)))


class CheckSizes(Files):
    """check-sizes.py on a throwaway git repository."""

    check_sizes = load("check-sizes")

    def repo(self, files, listed=None):
        root = Path(tempfile.mkdtemp(dir=self.dir))
        subprocess.run(["git", "-C", str(root), "init", "-q"], check=True)
        for name, size in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("x" * size)
        if listed is not None:
            self.check_sizes.write_list(root / self.check_sizes.LIST, listed)
        return root

    def test_small_files_pass(self):
        self.assertEqual(self.check_sizes.check(self.repo({"src/a.rs": 1000, "docs/a.md": 2000})), [])

    def test_a_new_large_file_fails(self):
        found = self.check_sizes.check(self.repo({"src/big.rs": self.check_sizes.LIMIT + 1}))
        self.assertTrue(found and found[0].startswith("src/big.rs:"), found)

    def test_large_data_files_are_not_checked(self):
        self.assertEqual(self.check_sizes.check(self.repo({"tests/golden/x.nc": 10 * self.check_sizes.LIMIT})), [])

    def test_a_listed_file_may_grow_a_little_but_not_more(self):
        limit = self.check_sizes.LIMIT
        self.assertEqual(self.check_sizes.check(self.repo({"src/big.rs": limit + 5000}, {"src/big.rs": limit + 4000})), [])
        found = self.check_sizes.check(self.repo({"src/big.rs": 2 * limit}, {"src/big.rs": limit + 1}))
        self.assertTrue(any("grew past" in p for p in found), found)

    def test_update_drops_split_files_and_keeps_shrunk_sizes(self):
        limit = self.check_sizes.LIMIT
        root = self.repo({"src/split.rs": 100, "src/shrunk.rs": limit + 10}, {"src/split.rs": limit + 50, "src/shrunk.rs": limit + 900, "src/gone.rs": limit + 1})
        self.assertEqual(self.check_sizes.check(root, update=True), [])
        self.assertEqual(self.check_sizes.read_list(root / self.check_sizes.LIST), {"src/shrunk.rs": limit + 10})

    def test_a_listed_file_that_was_deleted_is_reported(self):
        found = self.check_sizes.check(self.repo({}, {"src/gone.rs": 50_000}))
        self.assertTrue(any("no longer exists" in p for p in found), found)


if __name__ == "__main__":
    unittest.main()
