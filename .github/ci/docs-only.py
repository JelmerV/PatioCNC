"""Classify the paths changed by a PR before allocating native runners."""

import subprocess
import sys

base, head = sys.argv[1:]
paths = subprocess.check_output(
    ["git", "diff", "--name-only", "--no-renames", "-z", base, head, "--"]
).split(b"\0")[:-1]

docs_only = bool(paths) and all(
    path in (b"README.md", b"ROADMAP.md", b"AGENTS.md", b"CLAUDE.md", b"CHANGELOG.md")
    or (path.startswith((b"docs/", b".agents/")) and path.endswith(b".md"))
    for path in paths
)
print("true" if docs_only else "false")
