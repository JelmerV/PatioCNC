"""Tests for the CI support scripts: python3 -m unittest discover -s .github/ci -p 'test_*.py'

Run by the `test` job of .github/workflows/ci.yml, so a broken summarizer or guard fails the required check.
"""

import importlib.util
import os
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

    def test_the_command_line_exit_status(self):
        script = HERE / "summarize-tests.py"
        good = subprocess.run(["python3" if shutil.which("python3") else "python", str(script), "--junit", self.write("j.xml", JUNIT_OK)], capture_output=True, text=True)
        self.assertEqual(good.returncode, 0, good.stderr)
        bad = subprocess.run(["python3" if shutil.which("python3") else "python", str(script), "--junit", str(self.dir / "absent.xml")], capture_output=True, text=True)
        self.assertEqual(bad.returncode, 1)
        self.assertIn("::error::", bad.stderr)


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
    """docs-only.py on a throwaway repository: two commits, the second changing the given paths."""

    def classify(self, *paths):
        repo = Path(tempfile.mkdtemp(dir=self.dir))
        git = lambda *a: subprocess.run(["git", "-C", str(repo), *a], check=True, capture_output=True, text=True)
        git("init", "-q")
        git("config", "user.email", "ci@example.invalid")
        git("config", "user.name", "ci")
        (repo / "seed").write_text("x\n")
        git("add", "-A")
        git("commit", "-qm", "base")
        for p in paths:
            f = repo / p
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_text("changed\n")
        git("add", "-A")
        git("commit", "-qm", "head")
        out = subprocess.run(
            ["python3", str(HERE / "docs-only.py"), "HEAD~1", "HEAD"],
            cwd=repo, check=True, capture_output=True, text=True,
        )
        return out.stdout.strip()

    def test_markdown_for_people_and_agents_is_docs_only(self):
        self.assertEqual(
            self.classify("README.md", "ROADMAP.md", "AGENTS.md", "CLAUDE.md", "CHANGELOG.md",
                          "docs/plans/model.md", ".agents/skills/plan/SKILL.md"),
            "true",
        )

    def test_code_or_other_files_are_not_docs_only(self):
        self.assertEqual(self.classify("docs/plans/model.md", "src/lib.rs"), "false")
        self.assertEqual(self.classify("website/index.html"), "false")
        self.assertEqual(self.classify("tests/data/README.md"), "false")


if __name__ == "__main__":
    unittest.main()
