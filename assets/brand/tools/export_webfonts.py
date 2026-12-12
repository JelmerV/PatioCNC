"""Writes the website's self-hosted fonts and its copy of the brand CSS, so the site looks the same on every computer.

Usage, from the repository root (needs `pip install fonttools==4.69.1 brotli==1.2.1`):

    python3 assets/brand/tools/export_webfonts.py "Manrope[wght].ttf"            # write
    python3 assets/brand/tools/export_webfonts.py "Manrope[wght].ttf" --check    # compare, write nothing; exit 1 on a difference

`Manrope[wght].ttf` is the variable font of google/fonts (`ofl/manrope/`), the same file gen_logos.py takes (SHA-256 below). Inter
and IBM Plex Mono come from `assets/fonts/`, the files the app bundles.

Writes:
    website/fonts/Inter-Regular.woff2, Inter-Medium.woff2, Inter-SemiBold.woff2   400, 500, 600: body text, buttons, small headings
    website/fonts/IBMPlexMono-Regular.woff2                                       code
    website/fonts/Manrope-SemiBold.woff2                                          the page headings: the variable font at wght 600
    website/fonts/Inter-OFL.txt, IBMPlexMono-OFL.txt, Manrope-OFL.txt             their licences (SIL OFL 1.1)
    website/patiocnc.css                                                          assets/brand/patiocnc.css with a header line

Inter and Manrope are cut down to Latin (Basic Latin, Latin-1, Latin Extended-A) and the punctuation, arrows and symbols the pages
use; the `unicode-range` of their `@font-face` rules in patiocnc.css says the same, so a character outside it falls back to the
next family. They keep their kerning and ligatures and drop hinting (browsers ignore it on WOFF2 at text sizes). IBM Plex Mono is
only repackaged, every glyph and table as it is: its licence reserves the name "Plex", and a cut-down font would be a Modified
Version that could not carry it. Inter and Manrope reserve no name.

Deterministic: the subsetter keeps each font's own `head.modified` time, so the same inputs and the same fontTools and brotli
versions give the same bytes (rerun it and `git status` shows nothing). Another brotli version may compress differently; the
glyphs are the same.
"""

import hashlib
import io
import sys
from pathlib import Path

import brotli
import fontTools
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

FONTS = Path("assets/fonts")
OUT = Path("website/fonts")
BRAND_CSS = Path("assets/brand/patiocnc.css")
SITE_CSS = Path("website/patiocnc.css")
# The licence of Manrope as google/fonts ships it (ofl/manrope/OFL.txt), kept beside this script.
MANROPE_OFL = Path(__file__).resolve().parent / "Manrope-OFL.txt"
MANROPE_SHA256 = "3ae11c49db0455a3cc33e37d380f20fdb8c7f8b41dc07625c177e3d87a9d6ae6"
VERSIONS = {"fontTools": "4.69.1", "brotli": "1.2.1"}

# Keep in step with `unicode-range` in assets/brand/patiocnc.css.
UNICODES = (
    list(range(0x20, 0x7F))  # Basic Latin
    + list(range(0xA0, 0x180))  # Latin-1 Supplement, Latin Extended-A
    + [0x131, 0x152, 0x153, 0x2C6, 0x2DA, 0x2DC]  # dotless i, OE, modifier letters
    + list(range(0x2000, 0x2070))  # General Punctuation: dashes, quotes, prime ″, ellipsis
    + [0x20AC, 0x2122, 0x2212, 0x2215]  # euro, trade mark, minus, division slash
    + list(range(0x2190, 0x2200))  # arrows (→)
)

COPY_HEADER = (
    "/* Copy of assets/brand/patiocnc.css (the source; edit that and copy it here, website/ is what Pages publishes).\n"
    "   Written by assets/brand/tools/export_webfonts.py.\n"
)


def subset_woff2(font):
    """`font` cut down to UNICODES, as WOFF2 bytes."""
    opts = subset.Options()
    opts.flavor = "woff2"
    opts.hinting = False
    opts.desubroutinize = True
    opts.name_IDs = ["*"]  # keep the names, with the copyright and licence entries
    opts.name_languages = ["*"]
    opts.notdef_outline = True
    sub = subset.Subsetter(options=opts)
    sub.populate(unicodes=UNICODES)
    sub.subset(font)
    buf = io.BytesIO()
    font.flavor = "woff2"
    font.save(buf)
    return buf.getvalue()


def whole_woff2(font):
    """`font` as it is, every glyph and table, repackaged as WOFF2 (lossless)."""
    buf = io.BytesIO()
    font.flavor = "woff2"
    font.save(buf)
    return buf.getvalue()


def load(path):
    # recalcTimestamp=False: keep the font's own head.modified, so the output does not depend on the day it is made
    return TTFont(path, recalcTimestamp=False)


def site_css():
    """website/patiocnc.css: the brand CSS behind a header that says where it comes from."""
    src = BRAND_CSS.read_text(encoding="utf-8")
    if not src.startswith("/* "):
        sys.exit(f"{BRAND_CSS} must start with a comment")
    return COPY_HEADER + "   " + src[3:]


def outputs(manrope_path):
    manrope_bytes = Path(manrope_path).read_bytes()
    digest = hashlib.sha256(manrope_bytes).hexdigest()
    if digest != MANROPE_SHA256:
        print(f"warning: {manrope_path} has SHA-256 {digest}, not the {MANROPE_SHA256} the committed files were made with")
    out = {}
    for name in ["Inter-Regular", "Inter-Medium", "Inter-SemiBold"]:
        out[OUT / f"{name}.woff2"] = subset_woff2(load(FONTS / f"{name}.ttf"))
    out[OUT / "IBMPlexMono-Regular.woff2"] = whole_woff2(load(FONTS / "IBMPlexMono-Regular.ttf"))
    manrope = TTFont(io.BytesIO(manrope_bytes), recalcTimestamp=False)
    semibold = instancer.instantiateVariableFont(manrope, {"wght": 600}, updateFontNames=True)
    out[OUT / "Manrope-SemiBold.woff2"] = subset_woff2(semibold)
    for name in ["Inter", "IBMPlexMono"]:
        out[OUT / f"{name}-OFL.txt"] = (FONTS / f"{name}-OFL.txt").read_bytes()
    out[OUT / "Manrope-OFL.txt"] = MANROPE_OFL.read_bytes()
    out[SITE_CSS] = site_css().encode("utf-8")
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    check = "--check" in sys.argv[1:]
    if len(args) != 1:
        sys.exit(__doc__)
    have = {"fontTools": fontTools.version, "brotli": brotli.__version__}
    if have != VERSIONS:
        print(f"warning: made with {VERSIONS}, running {have}: the WOFF2 bytes may differ")
    changed = []
    for path, data in outputs(args[0]).items():
        if path.exists() and path.read_bytes() == data:
            continue
        changed.append(path)
        if not check:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    for path in changed:
        print(("differs: " if check else "wrote: ") + str(path))
    if check and changed:
        sys.exit(1)


if __name__ == "__main__":
    main()
