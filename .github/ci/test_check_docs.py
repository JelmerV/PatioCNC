"""Focused regression tests for check-docs.py.

Covers repeated headings, Unicode anchors, explicit HTML anchors, relative links,
and fenced code blocks, including false-positive and false-negative edge cases.
Run with: python3 -m unittest discover -s .github/ci -p 'test_*.py'
"""

import importlib.util
import shutil
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def _load_check_docs():
    spec = importlib.util.spec_from_file_location("check_docs", HERE / "check-docs.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


check_docs = _load_check_docs()


class CheckDocsCase(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())

    def tearDown(self):
        shutil.rmtree(self.dir)

    def repo(self, **overrides):
        files = {
            "AGENTS.md": "[r](ROADMAP.md) [d](docs/README.md) [p](.agents/skills/plan/SKILL.md)\n",
            "CLAUDE.md": "@AGENTS.md\n",
            "ROADMAP.md": "# Roadmap\n",
            "docs/README.md": "# Docs\n",
            ".agents/skills/plan/SKILL.md": "---\nname: plan\ndescription: Plan things.\n---\n# Plan\n",
        }
        files.update(overrides)
        root = Path(tempfile.mkdtemp(dir=self.dir))
        for name, text in files.items():
            if text is None:
                continue
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return root

    def problems(self, **overrides):
        return check_docs.check(self.repo(**overrides))


class RepeatedHeadingsTests(CheckDocsCase):
    def test_repeated_headings_get_incremental_suffixes(self):
        doc = "# Title\n\n## Setup\n\n### Setup\n\n## Setup\n"
        links = "[a](guide.md#setup) [b](guide.md#setup-1) [c](guide.md#setup-2)\n"
        self.assertEqual(self.problems(**{"docs/guide.md": doc, "docs/README.md": links}), [])

    def test_out_of_range_repeated_heading_suffix_is_reported(self):
        doc = "## Setup\n\n## Setup\n"
        found = self.problems(**{"docs/guide.md": doc, "docs/README.md": "[x](guide.md#setup-2)\n"})
        self.assertIn("docs/README.md: no heading for #setup-2 in docs/guide.md", found)


class UnicodeAnchorsTests(CheckDocsCase):
    def test_unicode_headings_match_direct_links(self):
        doc = "# Café & Übersicht\n\n## Straße\n\n## 日本語の見出し\n\n## Café & Übersicht\n"
        links = (
            "[a](uni.md#café--übersicht) "
            "[b](uni.md#straße) "
            "[c](uni.md#日本語の見出し) "
            "[d](uni.md#café--übersicht-1)\n"
        )
        self.assertEqual(self.problems(**{"docs/uni.md": doc, "docs/README.md": links}), [])

    def test_missing_unicode_anchor_is_reported(self):
        doc = "# Café\n"
        found = self.problems(**{"docs/uni.md": doc, "docs/README.md": "[x](uni.md#übung)\n"})
        self.assertIn("docs/README.md: no heading for #übung in docs/uni.md", found)


class ExplicitHtmlAnchorsTests(CheckDocsCase):
    def test_double_quoted_anchor_id_and_name_are_accepted(self):
        doc = '# Doc\n\n<a id="custom-id"></a>\n<a name="legacy-name"></a>\n'
        links = "[a](doc.md#custom-id) [b](doc.md#legacy-name)\n"
        self.assertEqual(self.problems(**{"docs/doc.md": doc, "docs/README.md": links}), [])

    def test_unknown_explicit_anchor_is_reported(self):
        doc = '# Doc\n\n<a id="custom-id"></a>\n'
        found = self.problems(**{"docs/doc.md": doc, "docs/README.md": "[x](doc.md#other-id)\n"})
        self.assertIn("docs/README.md: no heading for #other-id in docs/doc.md", found)


class RelativeLinksTests(CheckDocsCase):
    def test_relative_dot_parent_root_and_same_file_links_pass(self):
        files = {
            "docs/sub/page.md": (
                "# Sub Page\n\n"
                "[same](#sub-page) "
                "[sibling](./sibling.md#sec) "
                "[parent](../README.md) "
                "[root](/ROADMAP.md#roadmap) "
                '[titled](./sibling.md "Sibling") '
                "[angle](<./sibling.md>)\n"
            ),
            "docs/sub/sibling.md": "## Sec\n",
        }
        self.assertEqual(self.problems(**files), [])

    def test_missing_parent_relative_target_is_reported(self):
        found = self.problems(**{"docs/sub/page.md": "[x](../missing.md)\n"})
        self.assertIn("docs/sub/page.md: link to missing file ../missing.md", found)


class FencedCodeBlocksTests(CheckDocsCase):
    def test_backtick_and_tilde_fences_ignore_links_and_headings(self):
        doc = (
            "# Real\n\n"
            "```markdown\n"
            "## Fake Backtick Heading\n"
            "[broken](missing-a.md)\n"
            "```\n\n"
            "~~~markdown\n"
            "## Fake Tilde Heading\n"
            "[broken](missing-b.md)\n"
            "~~~\n\n"
            "````markdown\n"
            "```\n"
            "[broken](missing-c.md)\n"
            "```\n"
            "````\n"
        )
        self.assertEqual(self.problems(**{"docs/fences.md": doc}), [])
        found = self.problems(
            **{
                "docs/fences.md": doc,
                "docs/README.md": "[a](fences.md#fake-backtick-heading) [b](fences.md#fake-tilde-heading)\n",
            }
        )
        self.assertIn("docs/README.md: no heading for #fake-backtick-heading in docs/fences.md", found)
        self.assertIn("docs/README.md: no heading for #fake-tilde-heading in docs/fences.md", found)

    def test_fence_like_line_with_info_string_does_not_close_active_fence(self):
        doc = (
            "```markdown\n"
            "```python\n"
            "## Still Inside Fence\n"
            "[not a link](missing.md)\n"
            "```\n"
            "[after fence](still-missing.md)\n"
        )
        found = self.problems(
            **{
                "docs/fences.md": doc,
                "docs/README.md": "[h](fences.md#still-inside-fence)\n",
            }
        )
        self.assertNotIn("docs/fences.md: link to missing file missing.md", found)
        self.assertIn("docs/fences.md: link to missing file still-missing.md", found)
        self.assertIn("docs/README.md: no heading for #still-inside-fence in docs/fences.md", found)

    def test_triple_backtick_inline_span_at_line_start_does_not_open_fence(self):
        doc = (
            "```inline``` followed by [broken](missing.md)\n\n"
            "## Real Heading After Inline\n"
        )
        found = self.problems(
            **{
                "docs/fences.md": doc,
                "docs/README.md": "[ok](fences.md#real-heading-after-inline)\n",
            }
        )
        self.assertEqual(found, ["docs/fences.md: link to missing file missing.md"])

    def test_blockquoted_and_list_indented_fences_ignore_inner_links(self):
        doc = (
            "> ```markdown\n"
            "> [quoted-fake](missing-quoted.md)\n"
            "> ```\n\n"
            "- item:\n"
            "    ```markdown\n"
            "    [indented-fake](missing-indented.md)\n"
            "    ```\n\n"
            "[real-broken](missing-real.md)\n"
        )
        self.assertEqual(
            self.problems(**{"docs/fences.md": doc}),
            ["docs/fences.md: link to missing file missing-real.md"],
        )

    def test_unmatched_multi_backtick_span_does_not_swallow_following_broken_link(self):
        doc = (
            "Use ``foo``` and [broken](missing.md) and `tail`\n"
            "Also `a``b` hides nothing outside [broken2](missing2.md)\n"
        )
        found = self.problems(**{"docs/fences.md": doc})
        self.assertIn("docs/fences.md: link to missing file missing.md", found)
        self.assertIn("docs/fences.md: link to missing file missing2.md", found)

    def test_html_comments_do_not_produce_links_or_headings_or_anchors(self):
        doc = (
            "# Real\n\n"
            "<!--\n"
            "## Commented Heading\n"
            "<a id=\"commented-id\"></a>\n"
            "[commented](missing.md)\n"
            "-->\n"
        )
        html = '<!-- <a href="missing.html">old</a> -->\n<a href="README.md">ok</a>\n'
        self.assertEqual(self.problems(**{"docs/doc.md": doc, "docs/page.html": html}), [])
        found = self.problems(
            **{
                "docs/doc.md": doc,
                "docs/README.md": "[a](doc.md#commented-heading) [b](doc.md#commented-id)\n",
            }
        )
        self.assertIn("docs/README.md: no heading for #commented-heading in docs/doc.md", found)
        self.assertIn("docs/README.md: no heading for #commented-id in docs/doc.md", found)

    def test_crlf_fences_and_headings_behave_like_lf(self):
        doc = "# Title\r\n\r\n```markdown\r\n[fake](missing.md)\r\n```\r\n\r\n## Real Section\r\n"
        found = self.problems(
            **{
                "docs/crlf.md": doc,
                "docs/README.md": "[ok](crlf.md#real-section)\n",
            }
        )
        self.assertEqual(found, [])


if __name__ == "__main__":
    unittest.main()
