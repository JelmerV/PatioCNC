#!/usr/bin/env python3
"""Times ways to have several pull-request branches built side by side on one machine (reviewing, comparing).

    python3 scripts/measure-switch.py --root /tmp/switch --base origin/main \\
        --prs a=origin/branch-a,b=origin/branch-b,c=origin/branch-c --stages base,cold,copy,slots,canary

Everything happens in worktrees under --root, a folder this script creates; it never deletes anything. Afterwards remove
them with `git worktree remove --force <folder>` (see `git worktree list`) and delete the folder. All stages in one go
need about 80 GiB; with less, run a stage at a time and remove its worktrees before the next (keep `base` throughout and
`slot2` until `pair` has run).

Stages (each appends its rows to <root>/results.jsonl, so a later run can add stages):
  base     a worktree of --base with a cold build: the prepared checkout the other stages start from, and one "cold" sample
  cold     a new worktree with an empty target/ for the first PR
  copy     a new worktree per PR with a copy of the base's target/ (cp -a, which keeps the times Cargo compares)
  slots    two fixed worktrees that switch branches: the base worktree and a second one made by copying it
  sccache  a new worktree per PR with an empty target/ and sccache as the compiler wrapper, sharing one cache between
           worktrees (--basedirs), with incremental builds and without, and the base once more in another worktree;
           needs --sccache <binary>; uses a server of its own on port 4379
  pair     two slots switched at the same time and then one after the other (needs the slots stage's worktrees)
  canary   stale-build checks for copy and slots: two commits that differ in one constant, which a unit test, an
           integration test and a GUI test compare with a file read at run time; a build that reuses the other commit's
           code fails them. Also the one known hazard: a copy that does not keep the files' times.
  canary-restore  a target/ built for another commit, put back at the same path after the checkout, once with new file
           times (cp -r; Cargo compares times, so this is the copy most likely to go wrong) and once with the old (cp -a)
  canary-sccache  the same for sccache without incremental builds (with them it does not cache the workspace's crates)

After each switch it times a focused test (`cargo test --lib sha256::`), then the build of every test target, and checks
that a second build has nothing left to do. Run it with nothing else building. The build settings come from the work
trees and the environment, as with scripts/measure-build.py.
"""

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
MARKER = ".measure-switch"
FOCUSED = ["cargo", "test", "--locked", "--lib", "sha256::"]
EVERYTHING = ["cargo", "test", "--locked", "--workspace", "--no-run"]
CANARY_TESTS = [
    ["cargo", "test", "--locked", "--lib", "build_canary"],
    ["cargo", "test", "--locked", "--test", "integration", "build_canary"],
    ["cargo", "test", "--locked", "-p", "patiocnc-gui", "build_canary"],
]
# Appended to src/lib.rs, tests/cli.rs and gui/src/main.rs of a canary commit; {n} is the commit's number.
CANARY_LIB = """
pub const BUILD_CANARY: u32 = {n};
/// The number in canary.txt of the checkout the test runs in (read at run time, not compiled in).
pub fn build_canary_on_disk() -> u32 {{
    let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let here = dir.join("canary.txt");
    let file = if here.exists() {{ here }} else {{ dir.parent().unwrap().join("canary.txt") }};
    std::fs::read_to_string(file).unwrap().trim().parse().unwrap()
}}
#[cfg(test)]
mod build_canary {{
    #[test]
    fn the_library_under_test_is_this_checkout() {{
        assert_eq!(super::BUILD_CANARY, super::build_canary_on_disk());
    }}
}}
"""
CANARY_USER = """
#[cfg(test)]
mod build_canary {{
    #[test]
    fn the_core_linked_here_is_this_checkout() {{
        assert_eq!(patiocnc_core::BUILD_CANARY, patiocnc_core::build_canary_on_disk());
        assert_eq!(patiocnc_core::BUILD_CANARY, {n});
    }}
}}
"""


class Run:
    def __init__(self, root, env):
        self.root = root
        self.env = env
        self.out = root / "results.jsonl"

    def sh(self, cmd, cwd, env=None, check=True):
        """Wall seconds and output of one command."""
        start = time.monotonic()
        done = subprocess.run(cmd, cwd=cwd, env=env or self.env, capture_output=True, text=True)
        wall = time.monotonic() - start
        if check and done.returncode != 0:
            sys.exit(f"measure-switch: {' '.join(map(str, cmd))} failed in {cwd} ({done.returncode}):\n{done.stderr[-3000:]}")
        return wall, done

    def row(self, **fields):
        fields = {k: (round(v, 1) if isinstance(v, float) else v) for k, v in fields.items()}
        print("  ".join(f"{k}={v}" for k, v in fields.items()), flush=True)
        with open(self.out, "a", encoding="utf-8") as f:
            f.write(json.dumps(fields) + "\n")

    def worktree(self, name, rev):
        path = self.root / name
        if path.exists():
            sys.exit(f"measure-switch: {path} exists already; use a new --root or remove that worktree")
        wall, _ = self.sh(["git", "worktree", "add", "--detach", str(path), rev], REPO)
        return path, wall

    def checkout(self, path, rev):
        return self.sh(["git", "checkout", "--detach", rev], path)[0]

    def gib(self, path):
        _, done = self.sh(["du", "-sb", str(path)], self.root)
        return int(done.stdout.split()[0]) / 2**30

    def build(self, path, env=None):
        """Seconds for a focused test, then for every test target; fails when a third build still finds work."""
        focused, _ = self.sh(FOCUSED, path, env)
        rest, _ = self.sh(EVERYTHING, path, env)
        _, again = self.sh(EVERYTHING + ["-v"], path, env)
        if "Compiling" in again.stderr or "Dirty" in again.stderr:
            sys.exit(f"measure-switch: a build right after a build still compiled something in {path}")
        return focused, rest

    def canary(self, path, env=None):
        """Whether the three canary tests each ran one test and passed; False means a test saw the other commit's code."""
        fresh = True
        for cmd in CANARY_TESTS:
            _, done = self.sh(cmd, path, env, check=False)
            if "test result: FAILED. 0 passed; 1 failed" in done.stdout:
                fresh = False
            elif done.returncode != 0 or "test result: ok. 1 passed" not in done.stdout:
                sys.exit(f"measure-switch: {' '.join(cmd)} neither passed nor failed its one test in {path}:\n"
                         f"{done.stdout[-1500:]}\n{done.stderr[-1500:]}")
        return fresh


def canary_commits(run, base):
    """Two commits on top of the base that differ only in the canary's number; returns their ids."""
    path, _ = run.worktree(f"canary-src-{int(time.time())}", base)
    ids = []
    for n in (1, 2):
        run.sh(["git", "checkout", "--", "."], path)
        (path / "canary.txt").write_text(f"{n}\n", encoding="utf-8")
        for file, text in (("src/lib.rs", CANARY_LIB), ("tests/cli.rs", CANARY_USER), ("gui/src/main.rs", CANARY_USER)):
            with open(path / file, "a", encoding="utf-8") as f:
                f.write(text.format(n=n))
        run.sh(["git", "add", "canary.txt", "src/lib.rs", "tests/cli.rs", "gui/src/main.rs"], path)
        tree = run.sh(["git", "write-tree"], path)[1].stdout.strip()
        commit = run.sh(["git", "-c", "user.name=measure-switch", "-c", "user.email=measure-switch@localhost",
                         "commit-tree", tree, "-p", "HEAD", "-m", f"measure-switch canary {n}"], path)[1].stdout.strip()
        ids.append(commit)
        run.sh(["git", "reset", "-q"], path)
    run.sh(["git", "checkout", "--", "."], path)
    (path / "canary.txt").unlink()
    return ids


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--root", required=True, help="a new folder for the worktrees (or one an earlier run made)")
    parser.add_argument("--base", default="origin/main", help="the revision the prepared checkout is at")
    parser.add_argument("--prs", required=True, help="name=revision pairs, comma-separated; three for every stage")
    parser.add_argument("--stages", default="base,cold,copy,slots,canary")
    parser.add_argument("--sccache", help="path of an sccache binary, for the sccache stages")
    parser.add_argument("--basedirs", choices=["worktree", "git-root"], default="worktree",
                        help="how sccache shares between worktrees: SCCACHE_BASEDIRS set to the worktree of each build, "
                             "or SCCACHE_BASEDIRS_GIT_ROOT=true (which gave no hit across worktrees with sccache 0.22.0)")
    parser.add_argument("--incremental", choices=["both", "on", "off"], default="both",
                        help="which variants the sccache stage measures (one at a time when disk space is short)")
    args = parser.parse_args()
    stages = args.stages.split(",")
    unknown = set(stages) - {"base", "cold", "copy", "slots", "sccache", "pair", "canary", "canary-restore", "canary-sccache"}
    if unknown:
        parser.error(f"unknown stage: {', '.join(sorted(unknown))}")
    prs = [tuple(p.split("=", 1)) for p in args.prs.split(",")]
    if len(prs) < 3 or any(len(p) != 2 or not all(p) for p in prs):
        parser.error("--prs needs three name=revision pairs")
    root = Path(args.root).resolve()
    if root.exists() and not (root / MARKER).is_file():
        parser.error(f"{root} exists and is not a folder of this script")
    root.mkdir(parents=True, exist_ok=True)
    (root / MARKER).write_text("worktrees of scripts/measure-switch.py\n", encoding="utf-8")
    env = dict(os.environ)
    env.pop("CARGO_TARGET_DIR", None)  # every worktree builds in its own target/
    run = Run(root, env)
    base = root / "base"
    sc_env = None
    if args.sccache:
        cache = root / "sccache-cache"
        # A server of its own, so that one the user has running keeps its cache and its statistics.
        sc_env = dict(env, RUSTC_WRAPPER=str(Path(args.sccache).resolve()), SCCACHE_DIR=str(cache),
                      SCCACHE_SERVER_PORT="4379", SCCACHE_ALLOW_INCREMENTAL="1", SCCACHE_CACHE_SIZE="40G")
        for name in ("SCCACHE_BASEDIRS", "SCCACHE_BASEDIRS_GIT_ROOT", "CARGO_INCREMENTAL"):
            sc_env.pop(name, None)
        if any(stage in ("sccache", "canary-sccache") for stage in stages):
            run.sh([sc_env["RUSTC_WRAPPER"], "--stop-server"], root, sc_env, check=False)
            run.sh([sc_env["RUSTC_WRAPPER"], "--start-server"], root, sc_env)

    def shared(path, **extra):
        """The environment of a build in this worktree that shares sccache's cache with the other worktrees."""
        if args.basedirs == "worktree":
            return dict(sc_env, SCCACHE_BASEDIRS=str(path), **extra)
        return dict(sc_env, SCCACHE_BASEDIRS_GIT_ROOT="true", **extra)

    def stats(note):
        _, done = run.sh([sc_env["RUSTC_WRAPPER"], "--show-stats"], root, sc_env)
        keep = [line.strip() for line in done.stdout.splitlines()
                if line.strip().startswith(("Compile requests executed", "Cache hits ", "Cache misses ", "Non-cacheable calls"))]
        run.row(stage="sccache", what=f"stats {note}", stats="; ".join(" ".join(k.split()) for k in keep))
        run.sh([sc_env["RUSTC_WRAPPER"], "--zero-stats"], root, sc_env)

    for stage in stages:
        if stage == "base":
            _, add = run.worktree("base", args.base)
            focused, rest = run.build(base)
            run.row(stage="base", what="new worktree, cold build", checkout=add, focused=focused, rest=rest,
                    total=add + focused + rest, target_gib=run.gib(base / "target"))
        elif stage == "cold":
            name, rev = prs[0]
            path, add = run.worktree(f"cold-{name}", rev)
            focused, rest = run.build(path)
            run.row(stage="cold", what=name, checkout=add, focused=focused, rest=rest, total=add + focused + rest,
                    target_gib=run.gib(path / "target"))
        elif stage == "copy":
            for name, rev in prs:
                path, add = run.worktree(f"copy-{name}", rev)
                copy, _ = run.sh(["cp", "-a", str(base / "target"), str(path / "target")], root)
                focused, rest = run.build(path)
                run.row(stage="copy", what=name, checkout=add, copy=copy, focused=focused, rest=rest,
                        total=add + copy + focused + rest, target_gib=run.gib(path / "target"))
        elif stage == "slots":
            slot2, add = run.worktree("slot2", args.base)
            copy, _ = run.sh(["cp", "-a", str(base / "target"), str(slot2 / "target")], root)
            focused, rest = run.build(slot2)
            run.row(stage="slots", what="second slot: worktree of the base with a copied target/", checkout=add, copy=copy,
                    focused=focused, rest=rest, total=add + copy + focused + rest)
            order = [(base, "slot1", prs[0]), (slot2, "slot2", prs[1]), (base, "slot1", prs[2]), (slot2, "slot2", prs[0]),
                     (base, "slot1", prs[0]), (slot2, "slot2", ("base", args.base)), (base, "slot1", ("base", args.base))]
            for path, slot, (name, rev) in order:
                switch = run.checkout(path, rev)
                focused, rest = run.build(path)
                run.row(stage="slots", what=f"{slot} to {name}", checkout=switch, focused=focused, rest=rest,
                        total=switch + focused + rest, target_gib=run.gib(path / "target"))
        elif stage == "pair":
            slot2 = root / "slot2"
            targets = [(base, prs[1][1]), (slot2, prs[2][1])]
            for mode in ("at the same time", "one after the other"):
                for path, rev in targets:
                    run.checkout(path, rev)
                start = time.monotonic()
                if mode == "at the same time":
                    jobs = [subprocess.Popen(EVERYTHING, cwd=path, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                            for path, _ in targets]
                    if any(job.wait() != 0 for job in jobs):
                        sys.exit("measure-switch: a build of the pair failed")
                else:
                    for path, _ in targets:
                        run.sh(EVERYTHING, path)
                run.row(stage="pair", what=f"slot1 to {prs[1][0]} and slot2 to {prs[2][0]}, {mode}", total=time.monotonic() - start)
                for path, _ in targets:  # back to the base, built, for the next round
                    run.checkout(path, args.base)
                    run.sh(EVERYTHING, path)
        elif stage == "sccache":
            if not sc_env:
                parser.error("the sccache stage needs --sccache")
            variants = [v for v in (("incremental", {}), ("not incremental", {"CARGO_INCREMENTAL": "0"}))
                        if args.incremental == "both" or (args.incremental == "on") == (not v[1])]
            for label, extra in variants:
                tag = "inc" if not extra else "ni"
                turns = [("base, filling the cache", "base", args.base), (prs[0][0], prs[0][0], prs[0][1]),
                         (prs[2][0], prs[2][0], prs[2][1]), ("the base again, in another worktree", "same", args.base)]
                for what, name, rev in turns:
                    path, add = run.worktree(f"sc-{tag}-{name}", rev)
                    focused, rest = run.build(path, shared(path, **extra))
                    run.row(stage="sccache", what=f"{label}: {what}", checkout=add, focused=focused, rest=rest,
                            total=add + focused + rest, target_gib=run.gib(path / "target"), cache_gib=run.gib(root / "sccache-cache"))
                    stats(f"{label} {name}")
        elif stage == "canary":
            one, two = canary_commits(run, args.base)
            # Slots: forward, and back to the older commit.
            path, _ = run.worktree("canary-slot", one)
            run.sh(["cp", "-a", str(base / "target"), str(path / "target")], root)
            results = [run.canary(path)]
            for rev in (two, one, two):
                run.checkout(path, rev)
                results.append(run.canary(path))
            run.row(stage="canary", what="one worktree switching 1, 2, 1, 2", fresh=all(results), runs=results)
            # A copy that keeps the times, of a target/ built for the other commit.
            keep, _ = run.worktree("canary-copy-a", one)
            run.sh(["cp", "-a", str(path / "target"), str(keep / "target")], root)
            run.row(stage="canary", what="new worktree of 1 with cp -a of a target/ built for 2", fresh=run.canary(keep))
            # The hazard: a copy made after the checkout that gives every file the time of the copy.
            lose, _ = run.worktree("canary-copy-r", one)
            run.sh(["cp", "-r", str(path / "target"), str(lose / "target")], root)
            run.row(stage="canary", what="new worktree of 1 with cp -r (new file times) of a target/ built for 2",
                    fresh=run.canary(lose))
        elif stage == "canary-restore":
            one, two = canary_commits(run, args.base)
            path, _ = run.worktree("canary-restore", two)
            run.sh(["cp", "-a", str(base / "target"), str(path / "target")], root)
            built = run.canary(path)
            aside = root / "canary-restore-target"
            run.sh(["mv", str(path / "target"), str(aside)], root)
            run.checkout(path, one)
            run.sh(["cp", "-r", str(aside), str(path / "target")], root)
            stale = not run.canary(path)
            run.sh(["mv", str(path / "target"), str(root / "canary-restore-target-r")], root)
            run.sh(["cp", "-a", str(aside), str(path / "target")], root)
            run.row(stage="canary", what="same worktree: target/ built for 2 put back after the checkout of 1",
                    built_fresh=built, cp_r_is_stale=stale, cp_a_is_fresh=run.canary(path))
        elif stage == "canary-sccache":
            if not sc_env:
                parser.error("the canary-sccache stage needs --sccache")
            one, two = canary_commits(run, args.base)
            # Without incremental builds only: with them sccache does not cache the workspace's own crates at all.
            # The third worktree is the one that can go wrong: it gets the first commit's libraries from the cache.
            results = []
            for i, rev in enumerate((one, two, one)):
                wt, _ = run.worktree(f"canary-sc-{i}", rev)
                results.append(run.canary(wt, shared(wt, CARGO_INCREMENTAL="0")))
                stats(f"canary worktree {i + 1}")
            run.row(stage="canary", what="sccache, not incremental: new worktrees of 1, 2, 1", fresh=all(results), runs=results)
    if sc_env and any(stage in ("sccache", "canary-sccache") for stage in stages):
        run.sh([sc_env["RUSTC_WRAPPER"], "--stop-server"], root, sc_env, check=False)
    return 0


if __name__ == "__main__":
    sys.exit(main())
