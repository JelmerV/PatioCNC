"""Focused regression tests for check-docs.py.

Covers repeated headings, Unicode anchors, explicit HTML anchors, relative links,
and fenced code blocks, including false-positive and false-negative edge cases.
Run with: python3 -m unittest discover -s .github/ci -p 'test_*.py'
"""

import importlib.util
import shutil
import subprocess
import sys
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

    def test_repeated_heading_skips_id_already_taken_by_numbered_heading(self):
        doc = "# Section\n\n## Section 1\n\n## Section\n"
        links = "[a](guide.md#section) [b](guide.md#section-1) [c](guide.md#section-2)\n"
        self.assertEqual(self.problems(**{"docs/guide.md": doc, "docs/README.md": links}), [])

    def test_numbered_heading_colliding_with_earlier_duplicate_gets_deduped(self):
        doc = "# Section\n\n## Section\n\n## Section 1\n"
        links = "[a](guide.md#section) [b](guide.md#section-1) [c](guide.md#section-1-1)\n"
        self.assertEqual(self.problems(**{"docs/guide.md": doc, "docs/README.md": links}), [])

    def test_up_to_three_leading_spaces_are_headings_and_four_are_not(self):
        doc = "   ## Indented Heading\n\n    ## Indented Code Block\n"
        self.assertEqual(
            self.problems(**{"docs/guide.md": doc, "docs/README.md": "[ok](guide.md#indented-heading)\n"}),
            [],
        )
        found = self.problems(**{"docs/guide.md": doc, "docs/README.md": "[bad](guide.md#indented-code-block)\n"})
        self.assertIn("docs/README.md: no heading for #indented-code-block in docs/guide.md", found)

    def test_punctuation_only_headings_do_not_create_empty_or_dash_one_anchors(self):
        doc = "## ???\n\n## ???\n"
        found = self.problems(**{"docs/guide.md": doc, "docs/README.md": "[x](guide.md#-1)\n"})
        self.assertIn("docs/README.md: no heading for #-1 in docs/guide.md", found)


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

    def test_percent_encoded_unicode_anchors_match_and_missing_fail(self):
        doc = "# Café & Übersicht\n\n## 日本語\n"
        links = "[a](uni.md#caf%C3%A9--%C3%BCbersicht) [b](uni.md#%e6%97%a5%e6%9c%ac%e8%aa%9e)\n"
        self.assertEqual(self.problems(**{"docs/uni.md": doc, "docs/README.md": links}), [])
        found = self.problems(**{"docs/uni.md": doc, "docs/README.md": "[bad](uni.md#caf%C3%A9-missing)\n"})
        self.assertIn("docs/README.md: no heading for #caf%C3%A9-missing in docs/uni.md", found)

    def test_nfc_and_nfd_unicode_anchors_normalize_equivalently(self):
        nfd_heading = "# Cafe\u0301\n"
        self.assertEqual(
            self.problems(**{"docs/uni.md": nfd_heading, "docs/README.md": "[nfc](uni.md#café) [pct](uni.md#cafe%CC%81)\n"}),
            [],
        )
        # Stripping the combining accent must not falsely match "#cafe".
        found = self.problems(**{"docs/uni.md": nfd_heading, "docs/README.md": "[stripped](uni.md#cafe)\n"})
        self.assertIn("docs/README.md: no heading for #cafe in docs/uni.md", found)

    def test_non_precomposable_combining_marks_are_preserved_in_slugs(self):
        doc = "## हिन्दी अनुभाग\n"
        self.assertEqual(
            self.problems(**{"docs/uni.md": doc, "docs/README.md": "[ok](uni.md#हिन्दी-अनुभाग)\n"}),
            [],
        )


class ExplicitHtmlAnchorsTests(CheckDocsCase):
    def test_double_quoted_anchor_id_and_name_are_accepted(self):
        doc = '# Doc\n\n<a id="custom-id"></a>\n<a name="legacy-name"></a>\n'
        links = "[a](doc.md#custom-id) [b](doc.md#legacy-name)\n"
        self.assertEqual(self.problems(**{"docs/doc.md": doc, "docs/README.md": links}), [])

    def test_unknown_explicit_anchor_is_reported(self):
        doc = '# Doc\n\n<a id="custom-id"></a>\n'
        found = self.problems(**{"docs/doc.md": doc, "docs/README.md": "[x](doc.md#other-id)\n"})
        self.assertIn("docs/README.md: no heading for #other-id in docs/doc.md", found)

    def test_single_quoted_extra_attr_uppercase_and_non_anchor_id_tags_are_accepted(self):
        doc = (
            "# Doc\n\n"
            "<a id='single-id'></a>\n"
            '<a class="pin" id="with-class"></a>\n'
            "<A NAME = 'upper-name'></A>\n"
            '<h2 id="heading-id">Custom Heading</h2>\n'
            '<div id="section-box">Box</div>\n'
            '<span id="café-pin"></span>\n'
        )
        links = (
            "[a](doc.md#single-id) "
            "[b](doc.md#with-class) "
            "[c](doc.md#upper-name) "
            "[d](doc.md#heading-id) "
            "[e](doc.md#section-box) "
            "[f](doc.md#caf%C3%A9-pin)\n"
        )
        self.assertEqual(self.problems(**{"docs/doc.md": doc, "docs/README.md": links}), [])

    def test_html_anchors_inside_code_and_non_anchor_name_attributes_are_ignored(self):
        doc = (
            "# Doc\n\n"
            '`<a id="inline-fake"></a>`\n\n'
            "```html\n"
            '<a id="fenced-fake"></a>\n'
            '<div id="fenced-div"></div>\n'
            "```\n\n"
            '<input name="form-field">\n'
        )
        links = (
            "[a](doc.md#inline-fake) "
            "[b](doc.md#fenced-fake) "
            "[c](doc.md#fenced-div) "
            "[d](doc.md#form-field)\n"
        )
        found = self.problems(**{"docs/doc.md": doc, "docs/README.md": links})
        self.assertIn("docs/README.md: no heading for #inline-fake in docs/doc.md", found)
        self.assertIn("docs/README.md: no heading for #fenced-fake in docs/doc.md", found)
        self.assertIn("docs/README.md: no heading for #fenced-div in docs/doc.md", found)
        self.assertIn("docs/README.md: no heading for #form-field in docs/doc.md", found)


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

    def test_query_string_before_anchor_still_validates_anchor(self):
        files = {
            "docs/target.md": "# Target\n\n## Known\n",
            "docs/README.md": "[ok](target.md?plain=1#known) [bad](target.md?plain=1#missing)\n",
        }
        self.assertEqual(
            self.problems(**files),
            ["docs/README.md: no heading for #missing in docs/target.md"],
        )

    def test_relative_links_escaping_repo_root_and_prefix_siblings_are_reported(self):
        root = self.repo()
        outside = root.parent / "outside.md"
        outside.write_text("# Outside\n", encoding="utf-8")
        sibling_prefix = root.parent / f"{root.name}-sibling"
        sibling_prefix.mkdir()
        (sibling_prefix / "leak.md").write_text("# Leak\n", encoding="utf-8")
        (root / "docs" / "README.md").write_text(
            f"[out](../../outside.md) [sib](../../{sibling_prefix.name}/leak.md)\n",
            encoding="utf-8",
        )
        found = check_docs.check(root)
        self.assertIn("docs/README.md: link to missing file ../../outside.md", found)
        self.assertIn(f"docs/README.md: link to missing file ../../{sibling_prefix.name}/leak.md", found)

    def test_single_quoted_and_parenthesized_titles_are_checked(self):
        files = {
            "docs/target.md": "# Target\n",
            "docs/README.md": (
                "[ok1](target.md 'Single title') "
                "[ok2](target.md (Paren title)) "
                "[bad1](missing-single.md 'Single') "
                "[bad2](missing-paren.md (Paren))\n"
            ),
        }
        found = self.problems(**files)
        self.assertEqual(
            found,
            [
                "docs/README.md: link to missing file missing-single.md",
                "docs/README.md: link to missing file missing-paren.md",
            ],
        )

    def test_spaces_in_angle_brackets_percent_encoded_paths_and_balanced_parens(self):
        files = {
            "docs/my guide.md": "## Part One\n",
            "docs/part_(1).md": "## Section\n",
            "docs/README.md": (
                "[angle](<my guide.md#part-one>) "
                "[pct](my%20guide.md#part-one) "
                "[parens](part_(1).md#section) "
                "[bad-angle](<missing file.md>) "
                "[bad-parens](missing_(1).md)\n"
            ),
        }
        found = self.problems(**files)
        self.assertEqual(
            found,
            [
                "docs/README.md: link to missing file missing file.md",
                "docs/README.md: link to missing file missing_(1).md",
            ],
        )

    def test_reference_style_link_definitions_are_checked(self):
        files = {
            "docs/target.md": "## Known\n",
            "docs/README.md": (
                "See [ok][ok-ref], [bad-file][bad-file], and [bad-anchor][bad-anchor].\n\n"
                "[ok-ref]: target.md#known \"Ok\"\n"
                "[bad-file]: missing-ref.md\n"
                "[bad-anchor]: target.md#nope\n"
            ),
        }
        found = self.problems(**files)
        self.assertEqual(
            found,
            [
                "docs/README.md: link to missing file missing-ref.md",
                "docs/README.md: no heading for #nope in docs/target.md",
            ],
        )

    def test_html_single_quoted_attrs_and_single_entry_srcset(self):
        files = {
            "docs/img.png": "png",
            "docs/page.html": (
                "<img srcset=\"img.png 2x\">"
                "<img srcset='missing-2x.png 2x'>"
                "<a href='README.md#docs'>ok</a>"
                "<a href='missing.html'>bad</a>\n"
            ),
        }
        found = self.problems(**files)
        self.assertEqual(
            found,
            [
                "docs/page.html: link to missing file missing-2x.png",
                "docs/page.html: link to missing file missing.html",
            ],
        )

    def test_escaped_closing_bracket_is_not_treated_as_a_link(self):
        self.assertEqual(self.problems(**{"docs/README.md": r"Literal \[text\](missing.md)" + "\n"}), [])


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


class HonestAndHostileInputTests(CheckDocsCase):
    def test_comment_marker_in_inline_code_opens_no_comment(self):
        doc = "Write `<!--` first.\n\n## Setup\n\nClose it with `-->`. <!-- [x](gone.md) -->\n"
        self.assertEqual(self.problems(**{"docs/guide.md": doc, "docs/README.md": "[a](guide.md#setup)\n"}), [])

    def test_footnotes_are_not_link_definitions(self):
        doc = "Old[^1] and new[^2].\n\n[^1]: Deprecated.\n[^2]: See [the plan](gone.md).\n"
        self.assertEqual(
            self.problems(**{"docs/README.md": doc}), ["docs/README.md: link to missing file gone.md"]
        )

    def test_data_attributes_are_neither_anchors_nor_links(self):
        doc = '<div data-id="foo" data-src="gone.png"></div>\n<a data-name="bar"></a>\n'
        found = self.problems(**{"docs/guide.md": doc, "docs/README.md": "[a](guide.md#foo) [b](guide.md#bar)\n"})
        self.assertEqual(
            found,
            [
                "docs/README.md: no heading for #foo in docs/guide.md",
                "docs/README.md: no heading for #bar in docs/guide.md",
            ],
        )

    def test_a_script_that_sets_src_is_not_a_link(self):
        page = "<script>img.src = 'frame-' + n + '.png'</script>\n<img src='gone.png'>\n"
        self.assertEqual(self.problems(**{"site/index.html": page}), ["site/index.html: link to missing file gone.png"])

    def test_a_name_too_long_for_the_file_system_is_a_missing_file(self):
        name = "a" * 300 + ".md"
        self.assertEqual(
            self.problems(**{"docs/README.md": f"[a]({name})\n"}), [f"docs/README.md: link to missing file {name}"]
        )

    def test_hostile_lines_finish_quickly(self):
        # in a process of its own: a pattern that explodes cannot be interrupted in this one
        code = (
            "import importlib.util, sys\n"
            "spec = importlib.util.spec_from_file_location('c', sys.argv[1])\n"
            "c = importlib.util.module_from_spec(spec); spec.loader.exec_module(c)\n"
            "for text in ('> ' * 5000 + 'x', '<!--' * 5000, '](a (' * 2000):\n"
            "    c.anchors(text); c.extract_markdown_links(c.strip_code(text))\n"
        )
        subprocess.run([sys.executable, "-c", code, str(HERE / "check-docs.py")], check=True, timeout=60)


if __name__ == "__main__":
    unittest.main()
