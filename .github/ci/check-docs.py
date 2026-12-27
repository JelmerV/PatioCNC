#!/usr/bin/env python3
"""Documentation integrity without building Rust: python3 .github/ci/check-docs.py [repo root]

Checks, over the tracked Markdown and HTML files (git ls-files; a folder walk without git):
- every relative link and HTML src/href/srcset points at a file that exists;
- every #anchor into a Markdown file names a heading there (GitHub's heading ids);
- every agent skill in .agents/skills/<name>/SKILL.md has front matter with that name and a description,
  and .claude/skills, when present, is a link to ../.agents/skills (or Git's placeholder file for it);
- the navigation entry points exist: AGENTS.md links ROADMAP.md, docs/README.md, every skill and every scoped
  AGENTS.md; CLAUDE.md files import their AGENTS.md; every scoped AGENTS.md has such a CLAUDE.md.

The Rust test `docs_links::` checks relative links too (with `cargo test`); this script is the fast pre-check and adds the rest.
Prints one line per problem and exits 1 when there is any.
"""

import os
import re
import subprocess
import sys
import unicodedata
from pathlib import Path
from urllib.parse import unquote

SKIP = ("tests/golden/", "target/", ".git/")
ATTR = re.compile(r"""(?<![\w.-])(src|href|srcset)\s*=\s*(?:"([^"]+)"|'([^']+)')""", re.IGNORECASE)
REF_DEF = re.compile(
    r"""^ {0,3}\[(?!\^)[^\]\n]+\]:[ \t]*(?:<([^>\n]+)>|(\S+))(?:[ \t]+(?:"[^"]*"|'[^']*'|\([^)]*\)))?[ \t]*$""",
    re.MULTILINE,
)
SCHEME = re.compile(r"^[a-zA-Z][a-zA-Z0-9+.-]*:")


def _is_escaped(text, idx):
    backslashes = 0
    j = idx - 1
    while j >= 0 and text[j] == "\\":
        backslashes += 1
        j -= 1
    return (backslashes % 2) == 1


def _skip_optional_title(text, pos):
    n = len(text)
    ws_start = pos
    while pos < n and text[pos] in " \t\n":
        pos += 1
    if pos < n and pos > ws_start and text[pos] in "\"'(":
        close = ")" if text[pos] == "(" else text[pos]
        pos += 1
        while pos < n and text[pos] != close:
            if close == ")" and text[pos] == "(":
                return -1
            if text[pos] == "\\" and pos + 1 < n:
                pos += 2
            else:
                pos += 1
        if pos >= n or text[pos] != close:
            return -1
        pos += 1
        while pos < n and text[pos] in " \t\n":
            pos += 1
    return pos


def extract_markdown_links(text):
    """Extract targets from Markdown inline links and link reference definitions."""
    targets = []
    i, n = 0, len(text)
    while i < n:
        pos = text.find("](", i)
        if pos < 0:
            break
        if _is_escaped(text, pos):
            i = pos + 2
            continue
        p = pos + 2
        while p < n and text[p] in " \t\n":
            p += 1
        if p >= n:
            break
        if text[p] == "<":
            end = text.find(">", p + 1)
            if end < 0 or "\n" in text[p + 1 : end]:
                i = pos + 2
                continue
            target = text[p + 1 : end]
            after = _skip_optional_title(text, end + 1)
            if after >= 0 and after < n and text[after] == ")":
                targets.append(target)
                i = after + 1
                continue
            i = pos + 2
            continue
        start = p
        depth = 0
        while p < n and text[p] not in " \t\n":
            ch = text[p]
            if ch == "\\" and p + 1 < n:
                p += 2
                continue
            if ch == "(":
                depth += 1
            elif ch == ")":
                if depth == 0:
                    break
                depth -= 1
            p += 1
        target = text[start:p]
        after = _skip_optional_title(text, p)
        if target and after >= 0 and after < n and text[after] == ")":
            targets.append(target)
            i = after + 1
        else:
            i = pos + 2
    for angle, bare in REF_DEF.findall(text):
        targets.append(angle or bare)
    return targets


def extract_html_targets(text):
    """Extract relative/absolute URLs from HTML src, href, and srcset attributes."""
    targets = []
    for name, dq, sq in ATTR.findall(text):
        value = (dq or sq).strip()
        if name.lower() == "srcset":
            for part in value.split(","):
                tokens = part.strip().split()
                if tokens:
                    targets.append(tokens[0])
        elif value:
            targets.append(value)
    return targets


def _exists(path):
    try:
        return path.exists()
    except OSError:  # a name longer than the file system allows
        return False


def tracked(root):
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z"], check=True, capture_output=True
        ).stdout.decode()
        files = [f for f in out.split("\0") if f]
    except (OSError, subprocess.CalledProcessError):
        files = [
            str(p.relative_to(root)).replace(os.sep, "/")
            for p in root.rglob("*")
            if p.is_file() or p.is_symlink()
        ]
    return sorted(f for f in files if not f.startswith(SKIP))


FENCE_OPEN = re.compile(r"^((?:[ \t]*>)*)[ \t]*(`{3,}|~{3,})(.*)$")
FENCE_CLOSE = re.compile(r"^((?:[ \t]*>)*)[ \t]*(`{3,}|~{3,})[ \t]*$")
CODE_OR_COMMENT = re.compile(r"(?<!`)(`+)(?!`)[^\n]*?(?<!`)\1(?!`)|<!--")


def _strip_comments(text):
    """Text without HTML comments, keeping line count; a `<!--` inside a code span opens none."""
    out, last, pos = [], 0, 0
    while m := CODE_OR_COMMENT.search(text, pos):
        pos = m.end()
        if m.group(1):
            continue
        end = text.find("-->", pos)
        if end < 0:
            break
        out += [text[last : m.start()], "\n" * text.count("\n", m.start(), end)]
        last = pos = end + 3
    return "".join(out) + text[last:]


def _normalize_newlines(text):
    return text.replace("\r\n", "\n").replace("\r", "\n")


def _strip_fences(text):
    """Yield each line outside fenced code blocks, replacing fenced lines with ''."""
    fence = None
    for line in _normalize_newlines(text).split("\n"):
        if fence is not None:
            fence_depth, fence_char, fence_len = fence
            m_close = FENCE_CLOSE.match(line)
            if (
                m_close
                and m_close.group(1).count(">") == fence_depth
                and m_close.group(2)[0] == fence_char
                and len(m_close.group(2)) >= fence_len
            ):
                fence = None
                yield ""
                continue
            if fence_depth > 0:
                prefix = re.match(r"^((?:[ \t]*>)*)", line).group(1)
                if prefix.count(">") < fence_depth:
                    fence = None
                else:
                    yield ""
                    continue
            else:
                yield ""
                continue
        m_open = FENCE_OPEN.match(line)
        if m_open:
            prefix, seq, info = m_open.groups()
            if seq[0] == "~" or "`" not in info:
                fence = (prefix.count(">"), seq[0], len(seq))
                yield ""
                continue
        yield line


def _strip_inline_code(line):
    """Remove CommonMark inline code spans (exact matching backtick runs) from a line."""
    out = []
    i, n = 0, len(line)
    while i < n:
        if line[i] != "`":
            out.append(line[i])
            i += 1
            continue
        j = i
        while j < n and line[j] == "`":
            j += 1
        tick_len = j - i
        k = j
        found = -1
        while k < n:
            if line[k] == "`":
                end = k
                while end < n and line[end] == "`":
                    end += 1
                if end - k == tick_len:
                    found = end
                    break
                k = end
            else:
                k += 1
        if found >= 0:
            i = found
        else:
            out.append(line[i:j])
            i = j
    return "".join(out)


def strip_code(text):
    """Markdown without fenced blocks, inline code spans, and HTML comments, keeping line count."""
    cleaned = "\n".join(_strip_inline_code(line) for line in _strip_fences(text))
    return _strip_comments(cleaned)


HTML_TAG = re.compile(r"<([A-Za-z][A-Za-z0-9:-]*)(\s+[^>]*?)?>")
HTML_ID_ATTR = re.compile(r"""(?<![\w-])id\s*=\s*(?:"([^"]+)"|'([^']+)')""", re.IGNORECASE)
HTML_NAME_ATTR = re.compile(r"""(?<![\w-])name\s*=\s*(?:"([^"]+)"|'([^']+)')""", re.IGNORECASE)


def _normalize_anchor(value):
    return unicodedata.normalize("NFC", value)


def slug(heading):
    h = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", heading.strip())
    h = re.sub(r"<[^>]+>", "", h)
    h = _normalize_anchor(h).lower()
    h = "".join(
        ch for ch in h if ch in ("-", " ", "_") or unicodedata.category(ch)[0] in ("L", "N", "M")
    )
    return h.replace(" ", "-")


def anchors(text):
    seen, ids = {}, set()
    for line in strip_code_keep_headings(text):
        m = re.match(r"^ {0,3}#{1,6}[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*$", line)
        if not m:
            continue
        base = slug(m.group(1))
        if not base:
            continue
        n = seen.get(base, 0)
        candidate = base if n == 0 else f"{base}-{n}"
        while candidate in ids:
            n += 1
            candidate = f"{base}-{n}"
        seen[base] = n + 1
        ids.add(candidate)
    cleaned = strip_code(text)
    for tag, attrs in HTML_TAG.findall(cleaned):
        if not attrs:
            continue
        for dq, sq in HTML_ID_ATTR.findall(attrs):
            ids.add(_normalize_anchor(dq or sq))
        if tag.lower() == "a":
            for dq, sq in HTML_NAME_ATTR.findall(attrs):
                ids.add(_normalize_anchor(dq or sq))
    return ids


def strip_code_keep_headings(text):
    no_fences = "\n".join(_strip_fences(text))
    no_comments = _strip_comments(no_fences)
    yield from no_comments.split("\n")


def front_matter(text):
    text = _normalize_newlines(text)
    if not text.startswith("---\n"):
        return None
    end = text.find("\n---", 4)
    if end < 0:
        return None
    fields = {}
    for line in text[4:end].split("\n"):
        m = re.match(r"^([A-Za-z_-]+):\s*(.*)$", line)
        if m:
            fields[m.group(1)] = m.group(2).strip().strip("\"'")
    return fields


def check(root):
    root = Path(root).resolve()
    files = tracked(root)
    docs = [f for f in files if f.endswith((".md", ".html"))]
    problems = []
    cache = {}

    def anchors_of(rel):
        if rel not in cache:
            cache[rel] = anchors((root / rel).read_text(encoding="utf-8", errors="replace"))
        return cache[rel]

    for rel in docs:
        path = root / rel
        if path.is_symlink() or not path.is_file():
            continue
        raw = path.read_text(encoding="utf-8", errors="replace")
        text = strip_code(raw) if rel.endswith(".md") else _strip_comments(raw)
        targets = []
        if rel.endswith(".md"):
            targets += extract_markdown_links(text)
        targets += extract_html_targets(text)
        for target in targets:
            if not target or SCHEME.match(target) or target.startswith("//"):
                continue
            before_hash, _, anchor = target.partition("#")
            file_part = before_hash.split("?", 1)[0]
            if file_part:
                raw_dest = (root / file_part.lstrip("/")) if file_part.startswith("/") else (path.parent / file_part)
                dest = Path(os.path.normpath(raw_dest))
                if not _exists(dest) and "%" in file_part:
                    decoded_part = unquote(file_part)
                    alt_dest = (
                        (root / decoded_part.lstrip("/"))
                        if decoded_part.startswith("/")
                        else (path.parent / decoded_part)
                    )
                    alt_dest = Path(os.path.normpath(alt_dest))
                    if _exists(alt_dest):
                        dest = alt_dest
                try:
                    dest_rel = dest.relative_to(root).as_posix()
                except ValueError:
                    problems.append(f"{rel}: link to missing file {target}")
                    continue
                if not _exists(dest):
                    problems.append(f"{rel}: link to missing file {target}")
                    continue
            else:
                dest, dest_rel = path, rel
            if anchor and dest_rel and dest_rel.endswith(".md") and dest.is_file():
                if _normalize_anchor(unquote(anchor)) not in anchors_of(dest_rel):
                    problems.append(f"{rel}: no heading for #{anchor} in {dest_rel}")

    skills_dir = root / ".agents" / "skills"
    skills = sorted(p.name for p in skills_dir.iterdir() if p.is_dir()) if skills_dir.is_dir() else []
    for name in skills:
        skill = skills_dir / name / "SKILL.md"
        if not skill.is_file():
            problems.append(f".agents/skills/{name}: no SKILL.md")
            continue
        fm = front_matter(skill.read_text(encoding="utf-8"))
        if fm is None:
            problems.append(f".agents/skills/{name}/SKILL.md: no front matter")
            continue
        if fm.get("name") != name:
            problems.append(f".agents/skills/{name}/SKILL.md: name is {fm.get('name')!r}, not {name!r}")
        if not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", name) or len(name) > 64:
            problems.append(f".agents/skills/{name}: name must be lowercase words joined by hyphens")
        desc = fm.get("description", "")
        if not desc or len(desc) > 1024:
            problems.append(f".agents/skills/{name}/SKILL.md: description missing or longer than 1024 characters")
    claude_skills = root / ".claude" / "skills"
    if claude_skills.exists() or claude_skills.is_symlink():
        # Without symlink support (Windows without Developer Mode, core.symlinks=false) Git writes the link as a small file
        # holding the target path: accept that, so the check passes on such checkouts too. A copy of the skills is refused.
        if claude_skills.is_symlink():
            target = os.readlink(claude_skills)
        elif claude_skills.is_file():
            target = claude_skills.read_text(encoding="utf-8", errors="replace").strip()
        else:
            target = None
        if target != "../.agents/skills":
            problems.append(".claude/skills: must be a link to ../.agents/skills (never a copy of the skills)")

    agents = root / "AGENTS.md"
    if not agents.is_file():
        problems.append("AGENTS.md: missing")
        return problems
    root_text = agents.read_text(encoding="utf-8")
    links = {
        os.path.normpath(t.partition("#")[0].split("?", 1)[0]).replace(os.sep, "/")
        for t in extract_markdown_links(strip_code(root_text))
        if not SCHEME.match(t) and t.partition("#")[0].split("?", 1)[0]
    }
    for required in ("ROADMAP.md", "docs/README.md"):
        if not (root / required).is_file():
            problems.append(f"{required}: missing")
        elif required not in links:
            problems.append(f"AGENTS.md: does not link {required}")
    for name in skills:
        if f".agents/skills/{name}/SKILL.md" not in links:
            problems.append(f"AGENTS.md: does not link the {name} skill")
    scoped = [f for f in files if f.endswith("/AGENTS.md")]
    for rel in scoped:
        if rel not in links:
            problems.append(f"AGENTS.md: does not link {rel}")
    for rel in ["AGENTS.md"] + scoped:
        claude = rel[: -len("AGENTS.md")] + "CLAUDE.md"
        if not (root / claude).is_file():
            problems.append(f"{claude}: missing (one line: @AGENTS.md)")
        elif "@AGENTS.md" not in (root / claude).read_text(encoding="utf-8"):
            problems.append(f"{claude}: does not import @AGENTS.md")
    return problems


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    problems = check(root)
    for p in problems:
        print(p)
    print(f"check-docs: {len(problems)} problem(s)", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
