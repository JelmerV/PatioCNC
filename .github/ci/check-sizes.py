#!/usr/bin/env python3
"""File-size ratchet for source and docs: python3 .github/ci/check-sizes.py [--update] [repo root]

Large files cost agents context and make edits imprecise. Aim for files under 25 KB; this check enforces a ceiling:
- a Rust, Markdown or Python file may not exceed LIMIT bytes unless it is listed in LIST;
- a listed file may not grow more than GROWTH over the size recorded there.
Splitting a listed file below the limit removes it from the list (`--update` rewrites the list: listed files keep their
recorded size or shrink to their current size, files now under the limit are dropped). Raising a recorded size by hand is
a reviewed decision. Prints one line per problem and exits 1 when there is any. Tested in test_ci_scripts.py.
"""

import subprocess
import sys
from pathlib import Path

LIMIT = 40_000
GROWTH = 0.10
LIST = ".github/ci/large-files.txt"
SUFFIXES = (".rs", ".md", ".py")


def files(root):
    out = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        check=True,
        capture_output=True,
    ).stdout.decode()
    return sorted(f for f in out.split("\0") if f.endswith(SUFFIXES) and (root / f).is_file())


def read_list(path):
    recorded = {}
    if path.is_file():
        for line in path.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if line and not line.startswith("#"):
                size, name = line.split(None, 1)
                recorded[name] = int(size)
    return recorded


def write_list(path, recorded):
    lines = [
        "# Files above the size ceiling of check-sizes.py, with the size each may not outgrow by more than 10 %.",
        "# Split a file to remove it; run `python3 .github/ci/check-sizes.py --update` after shrinking one.",
    ]
    lines += [f"{size} {name}" for name, size in sorted(recorded.items())]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def check(root, update=False):
    root = Path(root).resolve()
    listed = read_list(root / LIST)
    sizes = {f: (root / f).stat().st_size for f in files(root)}
    problems = []
    for name, size in sizes.items():
        if name in listed:
            allowed = int(listed[name] * (1 + GROWTH))
            if size > allowed:
                problems.append(
                    f"{name}: {size} bytes, grew past {allowed} (10 % over its recorded {listed[name]}); split it instead"
                )
        elif size > LIMIT:
            problems.append(f"{name}: {size} bytes, over the {LIMIT}-byte ceiling; split it into smaller modules or pages")
    for name in listed:
        if name not in sizes:
            problems.append(f"{LIST}: {name} no longer exists; run --update")
    if update:
        new = {n: min(s, listed[n]) for n, s in sizes.items() if n in listed and s > LIMIT}
        write_list(root / LIST, new)
        problems = [p for p in problems if not p.startswith(LIST)]
    return problems


def main(argv):
    args = [a for a in argv[1:] if a != "--update"]
    problems = check(args[0] if args else ".", update="--update" in argv)
    for p in problems:
        print(p)
    print(f"check-sizes: {len(problems)} problem(s)", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
