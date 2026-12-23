#!/usr/bin/env python3
"""Times the build and test loop on this machine, for comparing build settings (docs/plans/structure.md, S4).

    python3 scripts/measure-build.py --phases warm,edits,tests --label baseline --json /tmp/baseline.json
    python3 scripts/measure-build.py --phases cold,warm --yes-delete-target          # a cold build: removes target/

Phases, in the order given:
  cold   removes target/ (needs --yes-delete-target; the crates must be fetched), then builds every test target, the check
         metadata and the Clippy metadata
  warm   the same three commands with nothing to do
  edits  adds one function at the end of a source file's code, then times one command; a fresh edit before every command,
         because each command builds other artifacts (see EDITS for the files and commands)
  shift  the same with the function above the file's first item, so every line below it moves, as with most real
         edits: each function below gets new panic locations and line tables and is compiled again (see SHIFTS)
  tests  runs the built tests: nextest, the shared-process `cargo test`, the doc tests

Run it with nothing else building on the machine and a clean work tree for the files it edits; it restores them at the
end (also after Ctrl-C). Settings under test come from the environment or the work tree (RUSTFLAGS, .cargo/config.toml,
Cargo.toml): the script only measures. `--repeat N` times every command N times and reports the median.
"""

import argparse
import json
import os
import platform
import resource
import shutil
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

CHECK = ["cargo", "check", "--locked"]
CLIPPY = ["cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings"]
BUILD_TESTS = ["cargo", "test", "--locked", "--workspace", "--no-run"]
# Focused tests that run for well under a second, so the time is the rebuild and the link.
LIB_TEST = ["cargo", "test", "--locked", "--lib", "sha256::"]
CLI_TEST = ["cargo", "test", "--locked", "--test", "integration", "cli::"]
GUI_TEST = ["cargo", "test", "--locked", "-p", "patiocnc-gui", "units::"]

COMMANDS = {"check": CHECK, "lib-test": LIB_TEST, "cli-test": CLI_TEST, "gui-test": GUI_TEST, "clippy": CLIPPY}
CORE = ["check", "lib-test", "cli-test", "gui-test", "clippy"]
GUI = ["check", "gui-test", "clippy"]
# One edit per (file, command). The core files are the ones S4 names, plus the reader crate everything depends on.
EDITS = [
    ("crates/patio-verify/src/lib.rs", CORE),
    ("src/model.rs", CORE),
    ("src/clip.rs", CORE),
    ("src/post/engine.rs", CORE),
    ("src/toolpath/strategy/pocket.rs", CORE),
    ("gui/src/widgets.rs", GUI),
    ("gui/src/view3d.rs", GUI),
    ("gui/src/panels/mod.rs", GUI),
    ("tests/cli.rs", ["cli-test"]),
]
# The line-shifting edits: fewer files, because each costs more.
SHIFTS = [
    ("src/model.rs", CORE),
    ("src/clip.rs", CORE),
    ("src/toolpath/strategy/pocket.rs", CORE),
    ("gui/src/widgets.rs", GUI),
]
TESTS = [
    ("nextest run (as CI)", ["cargo", "nextest", "run", "--profile", "ci", "--locked", "--workspace", "--no-fail-fast"]),
    ("cargo test (shared process)", ["cargo", "test", "--locked", "--workspace", "--no-fail-fast"]),
    ("doc tests", ["cargo", "test", "--locked", "--workspace", "--doc"]),
]


def run(cmd):
    """Wall seconds, child CPU seconds and exit status of one command, its output discarded."""
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    start = time.monotonic()
    status = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    wall = time.monotonic() - start
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu = (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)
    if status.returncode != 0:
        sys.stderr.write(f"measure-build: {' '.join(cmd)} failed ({status.returncode}):\n{status.stderr[-3000:]}\n")
    return wall, cpu, status.returncode


def host():
    def out(*cmd):
        try:
            return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True).stdout.strip()
        except OSError:
            return ""

    cpu = ""
    try:
        cpu = next(l.split(":", 1)[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name"))
    except (OSError, StopIteration):
        cpu = platform.processor()
    env = {k: v for k, v in os.environ.items() if k == "RUSTFLAGS" or k.startswith(("CARGO_PROFILE", "CARGO_INCREMENTAL", "CARGO_BUILD", "CARGO_TARGET_"))}
    return {
        "commit": out("git", "rev-parse", "--short", "HEAD"),
        "dirty": bool(out("git", "status", "--porcelain", "--untracked-files=no")),
        "rustc": out("rustc", "--version"),
        "cargo": out("cargo", "--version"),
        "os": platform.platform(),
        "cpu": cpu,
        "cores": os.cpu_count(),
        "env": env,
    }


class Measure:
    def __init__(self, repeat):
        self.repeat = repeat
        self.rows = []
        self.edit_no = int(time.time())  # a new function name on every run, so no edit repeats an earlier one
        self.failed = False

    def record(self, phase, name, cmd, prepare=None):
        walls, cpus = [], []
        for _ in range(self.repeat):
            if prepare:
                prepare()
            wall, cpu, status = run(cmd)
            self.failed |= status != 0
            walls.append(wall)
            cpus.append(cpu)
        row = {"phase": phase, "name": name, "command": " ".join(cmd), "wall_s": round(statistics.median(walls), 2),
               "cpu_s": round(statistics.median(cpus), 2), "runs": [round(w, 2) for w in walls]}
        self.rows.append(row)
        print(f"{phase:6} {name:48} {row['wall_s']:8.2f} s  (cpu {row['cpu_s']:.1f} s; runs {row['runs']})", flush=True)

    def edit(self, original, path, shift=False):
        self.edit_no += 1
        added = f"#[allow(dead_code)]\nfn measure_build_edit_{self.edit_no}() -> u64 {{\n    {self.edit_no}\n}}\n\n"
        if shift:
            # Above the first item that starts a line, with one line more every other time, so that the lines below
            # also move between two measured edits.
            starts = (original.find(k) for k in ("\npub ", "\nfn ", "\nconst ", "\nstatic ", "\n#["))
            at = min((i for i in starts if i >= 0), default=-1)
            added += "// measure-build\n" * (self.edit_no % 2)
        else:
            # Before the file's first test module (Clippy refuses items after one), else at the end.
            at = original.find("\n#[cfg(test)]\n")
        text = original + "\n" + added if at < 0 else original[: at + 1] + added + original[at + 1 :]
        (ROOT / path).write_text(text, encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--phases", default="warm,edits,tests", help="comma-separated: cold, warm, edits, shift, tests")
    parser.add_argument("--repeat", type=int, default=1, help="times each command is measured (median reported)")
    parser.add_argument("--files", help="only edit files whose path contains one of these comma-separated fragments")
    parser.add_argument("--commands", help="only these comma-separated edit commands: " + ", ".join(COMMANDS))
    parser.add_argument("--label", default="", help="a name for this configuration, stored in the JSON")
    parser.add_argument("--json", help="write the measurements to this file")
    parser.add_argument("--yes-delete-target", action="store_true", help="allow the cold phase to remove target/")
    args = parser.parse_args()
    phases = args.phases.split(",")
    unknown = set(phases) - {"cold", "warm", "edits", "shift", "tests"}
    if unknown:
        parser.error(f"unknown phase: {', '.join(sorted(unknown))}")
    only = args.commands.split(",") if args.commands else list(COMMANDS)
    if set(only) - set(COMMANDS):
        parser.error(f"unknown command: {', '.join(sorted(set(only) - set(COMMANDS)))}")

    def chosen(table):
        return [(p, [c for c in cmds if c in only]) for p, cmds in table
                if not args.files or any(f in p for f in args.files.split(","))]


    m = Measure(max(1, args.repeat))
    info = host()
    print(f"measure-build: {info['commit']} on {info['cores']} cores, {info['rustc']}, label {args.label or '-'}", flush=True)
    originals = {}
    try:
        for phase in phases:
            if phase == "cold":
                if not args.yes_delete_target:
                    parser.error("the cold phase removes target/: pass --yes-delete-target")
                target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))

                def clean():
                    shutil.rmtree(target, ignore_errors=True)

                m.record("cold", "build every test target", BUILD_TESTS, prepare=clean)
                m.record("cold", "check (after the test build)", CHECK + ["--workspace"])
                m.record("cold", "clippy (after check)", CLIPPY)
            elif phase == "warm":
                m.record("warm", "build every test target", BUILD_TESTS)
                m.record("warm", "check", CHECK + ["--workspace"])
                m.record("warm", "clippy", CLIPPY)
            elif phase in ("edits", "shift"):
                shift = phase == "shift"
                edits = chosen(SHIFTS if shift else EDITS)
                dirty = subprocess.run(["git", "status", "--porcelain", "--"] + [p for p, _ in edits], cwd=ROOT,
                                       capture_output=True, text=True).stdout.strip()
                if dirty:
                    sys.exit(f"measure-build: these files have uncommitted changes, commit or stash them first:\n{dirty}")
                for path, cmds in edits:
                    originals[path] = (ROOT / path).read_text(encoding="utf-8")
                    for name in cmds:
                        m.record(phase, f"{path}: {name}", COMMANDS[name],
                                 prepare=lambda p=path: m.edit(originals[p], p, shift))
                    (ROOT / path).write_text(originals.pop(path), encoding="utf-8")
                    # Putting the file back is an edit too: bring every artifact up to date, so the next file's
                    # commands only pay for their own edit.
                    for settle in (BUILD_TESTS, CHECK, CLIPPY):
                        run(settle)
            elif phase == "tests":
                for name, cmd in TESTS:
                    m.record("tests", name, cmd)
    finally:
        for path, text in originals.items():
            (ROOT / path).write_text(text, encoding="utf-8")
    if args.json:
        Path(args.json).write_text(json.dumps({"label": args.label, "host": info, "rows": m.rows}, indent=1) + "\n", encoding="utf-8")
    return 1 if m.failed else 0


if __name__ == "__main__":
    sys.exit(main())
