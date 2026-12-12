"""Classify the paths changed by a PR before allocating native runners.

Prints true only when every changed path is Markdown that no build or native test reads: README.md, ROADMAP.md, CHANGELOG.md,
anything under docs/ or .agents/, and AGENTS.md or CLAUDE.md files in any folder. Renames count as a deletion plus an addition
(--no-renames), so moving a source file into docs/ is not docs-only. A docs-only PR still runs every Linux job; only the native
jobs are skipped. Tested in test_ci_scripts.py.
"""

import subprocess
import sys

ROOT_FILES = (b"README.md", b"ROADMAP.md", b"CHANGELOG.md")
AGENT_FILES = (b"AGENTS.md", b"CLAUDE.md")


def is_docs(path):
    if not path.endswith(b".md"):
        return False
    if path in ROOT_FILES or path.startswith((b"docs/", b".agents/")):
        return True
    return path.rsplit(b"/", 1)[-1] in AGENT_FILES


def main():
    base, head = sys.argv[1:]
    paths = subprocess.check_output(
        ["git", "diff", "--name-only", "--no-renames", "-z", base, head, "--"]
    ).split(b"\0")[:-1]
    docs_only = bool(paths) and all(is_docs(path) for path in paths)
    print("true" if docs_only else "false")


if __name__ == "__main__":
    main()
