"""Summarize the workspace tests for the run summary, and fail when the results cannot be trusted.

    summarize-tests.py --junit target/nextest/ci/junit.xml [--junit ...] [--doc-log doc-tests.log] [--title TEXT]

The JUnit files (nextest's, one per test job) give the counts per crate and the slowest tests; the doc-test log (Cargo's
output) gives the doc-test counts. The summary goes to stdout. The exit status is 1 when a given file is missing, a JUnit
file does not parse or holds no test case, a doc-test log has no "test result:" line, any test failed, or two JUnit files
list the same test (the test jobs' filters overlap), so a run whose results went missing cannot pass with an empty
summary. Tested by test_ci_scripts.py.
"""

import argparse
import os
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

SLOWEST = 15
DOC_RESULT = re.compile(
    r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored; .*finished in ([\d.]+)s"
)


def read_junit(path, counts, times, problems, seen):
    """Add a nextest JUnit file's test cases to counts (Core or GUI) and times; seen maps each test to its file."""
    try:
        root = ET.parse(path).getroot()
    except (ET.ParseError, OSError) as error:
        problems.append(f"`{path}` is not a readable JUnit file: {error}")
        return
    cases = 0
    for suite in root.iter("testsuite"):
        name = suite.get("name", "")
        totals = counts["GUI" if name.startswith("patiocnc-gui") else "Core"]
        for case in suite.iter("testcase"):
            cases += 1
            other = seen.setdefault((name, case.get("name", "")), path)
            if other != path:
                problems.append(f"`{name}` `{case.get('name', '')}` ran twice: in `{other}` and in `{path}`")
            seconds = float(case.get("time") or 0)
            if case.find("skipped") is not None:
                totals[2] += 1
                continue
            failed = case.find("failure") is not None or case.find("error") is not None
            totals[1 if failed else 0] += 1
            totals[3] += seconds
            times.append((seconds, name, case.get("name", ""), failed))
    if cases == 0:
        problems.append(f"`{path}` lists no test case: the filter selected nothing, or the run stopped before writing it")


def read_doc_log(path, counts, problems):
    """Add the doc-test counts of a Cargo log to counts."""
    results = 0
    with open(path, encoding="utf-8", errors="replace") as lines:
        for line in lines:
            if match := DOC_RESULT.match(line):
                results += 1
                passed, failed, ignored, duration = match.groups()
                totals = counts["Doc tests"]
                totals[0] += int(passed)
                totals[1] += int(failed)
                totals[2] += int(ignored)
                totals[3] += float(duration)
    if results == 0:
        problems.append(f"`{path}` has no `test result:` line: the doc tests did not build or did not run")


def summarize(junit, doc_logs, environ, title="Workspace checks"):
    """The summary's Markdown and whether the results can be trusted (files there, readable, no failure)."""
    # Suite: [passed, failed, skipped, seconds]
    counts = {"Core": [0, 0, 0, 0.0], "GUI": [0, 0, 0, 0.0], "Doc tests": [0, 0, 0, 0.0]}
    times = []
    problems = []
    seen = {}
    for path in junit:
        if Path(path).is_file():
            read_junit(path, counts, times, problems, seen)
        else:
            problems.append(f"`{path}` is missing: the tests did not run to the end (see the job log)")
    for path in doc_logs:
        if Path(path).is_file():
            read_doc_log(path, counts, problems)
        else:
            problems.append(f"`{path}` is missing: the doc tests did not run (see the job log)")

    out = [f"## {title}\n"]
    for label, variable in (("Workspace tests", "TESTS_OUTCOME"), ("Doc tests", "DOCTESTS_OUTCOME")):
        if outcome := environ.get(variable):
            out.append(f"- {label} — **{outcome}**")
    out.append("")
    if problems:
        out.append("### Results missing\n")
        out.extend(f"- :x: {p}" for p in problems)
        out.append("")
    out.append("| Suite | Passed | Failed | Skipped | Test time |")
    out.append("| --- | ---: | ---: | ---: | ---: |")
    for name, (passed, failed, skipped, seconds) in counts.items():
        out.append(f"| {name} | {passed} | {failed} | {skipped} | {seconds:.1f}s |")
    failed = [t for t in times if t[3]]
    if failed:
        out.append("\n### Failed\n")
        out.extend(f"- `{binary}` `{test}`" for _, binary, test, _ in failed[:30])
        if len(failed) > 30:
            out.append(f"- … and {len(failed) - 30} more (see the job log)")
    if times:
        out.append(f"\n### Slowest {SLOWEST} tests\n")
        out.append("| Seconds | Binary | Test |")
        out.append("| ---: | --- | --- |")
        for seconds, binary, test, _ in sorted(times, reverse=True)[:SLOWEST]:
            out.append(f"| {seconds:.1f} | `{binary}` | `{test}` |")
    out.append(
        "\nTest time adds up each test's own time; nextest runs them in parallel. "
        "Output of failed tests is in the job log and workspace-diagnostics."
    )
    ok = not problems and not failed and counts["Doc tests"][1] == 0
    return "\n".join(out) + "\n", ok


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--junit", action="append", default=[], required=True, help="nextest JUnit file (repeatable)")
    parser.add_argument("--doc-log", action="append", default=[], help="Cargo log of the doc tests (repeatable)")
    parser.add_argument("--title", default="Workspace checks", help="heading of the summary")
    args = parser.parse_args(argv)
    text, ok = summarize(args.junit, args.doc_log, os.environ, args.title)
    sys.stdout.write(text)
    if not ok:
        print("::error::test results are missing, unreadable or failing; see the run summary", file=sys.stderr)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
