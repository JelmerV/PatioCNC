"""Writes every PatioCNC vector asset in assets/brand/ from one geometry.

Usage (needs `pip install fonttools` and two variable fonts from google/fonts, both OFL 1.1):

    python3 assets/brand/tools/gen_logos.py "Manrope[wght].ttf" "Inter[opsz,wght].ttf" assets/brand

    Manrope[wght].ttf         https://github.com/google/fonts/blob/main/ofl/manrope/Manrope%5Bwght%5D.ttf
    Inter[opsz,wght].ttf      https://github.com/google/fonts/blob/main/ofl/inter/Inter%5Bopsz,wght%5D.ttf

The output is byte-for-byte the same on every run for the same two font files (no dates, no random ids, fixed number
formatting); the SHA-256 of the fonts the committed SVGs were made with is in assets/brand/README.md.

The mark is a hand-measured, grid-aligned redraw of reference/logo-transparent.webp, with routed fillets (one tool radius,
TOOL_R) on its inside corners, as in reference/fillet-sketch.png. The 16 and 24 px icons are hinted redraws of the same
mark on the pixel grid. The wordmark and tagline are Manrope ExtraBold (800) and Medium (500), the social-preview line
Inter Regular (400), all turned into outlines so no SVG needs a font. Colours are the canonical palette (decision D4,
assets/brand/README.md).
"""

import math
import sys

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

MANROPE, INTER, OUT = sys.argv[1], sys.argv[2], sys.argv[3]

# ---------------------------------------------------------------------------------------------------------------------
# Palette (decision D4, revised 11 Dec 2026). Keep in step with assets/brand/patiocnc.css and assets/brand/README.md.
CARBON = "#182321"  # near-black green: wordmark on light, dark surfaces, social preview
PETROL = "#205C4E"  # identifying accent: the P on light, the icon tile, the tagline on light
JADE = "#45B892"  # identifying accent: the triangle; the tagline on dark only (never small text on light)
MIST = "#DCE7E3"  # pale neutral: secondary text on Carbon
CANVAS = "#F6F8F7"  # light neutral: the P and wordmark on dark

# ---------------------------------------------------------------------------------------------------------------------
# Mark geometry, unit grid: body 401 x 478, origin top-left.
# Routed-pocket fillets: every inside corner (the counter's five and the corner where the stem meets the bowl) is rounded
# with one radius, the radius a router bit leaves; outside corners and the triangle stay sharp, as a cutter leaves them.
TOOL_R = 20
MARK_W, MARK_H = 401, 478
TRI_W = 115  # the triangle's leg: the unit of clear space


def num(v):
    """Fixed, locale-free number formatting: at most two decimals, no trailing zeros."""
    s = f"{v:.2f}".rstrip("0").rstrip(".")
    return "0" if s in ("-0", "") else s


def filleted(points, radii):
    """Closed polygon path with a circular fillet of radii[i] at points[i] (0 = sharp)."""
    n = len(points)
    segs = []
    for i, (px, py) in enumerate(points):
        ax, ay = points[i - 1]
        bx, by = points[(i + 1) % n]
        r = radii[i]
        if r == 0:
            segs.append(((px, py), None))
            continue
        ux, uy = ax - px, ay - py
        lu = math.hypot(ux, uy)
        ux, uy = ux / lu, uy / lu
        vx, vy = bx - px, by - py
        lv = math.hypot(vx, vy)
        vx, vy = vx / lv, vy / lv
        th = math.acos(max(-1, min(1, ux * vx + uy * vy)))
        d = r / math.tan(th / 2)
        cross = (px - ax) * (by - py) - (py - ay) * (bx - px)
        segs.append(((px + ux * d, py + uy * d), ((px + vx * d, py + vy * d), r, 1 if cross > 0 else 0)))
    out = []
    for k, (start, arc) in enumerate(segs):
        out.append(("M" if k == 0 else "L") + f"{num(start[0])} {num(start[1])}")
        if arc:
            (ex, ey), r, sw = arc
            out.append(f"A{r} {r} 0 0 {sw} {num(ex)} {num(ey)}")
    return "".join(out) + "Z"


def polygon(points):
    return "M" + "L".join(f"{num(x)} {num(y)}" for x, y in points) + "Z"


# Body: sharp outside, one inside corner where the stem meets the bowl.
BODY_PTS = [(0, 0), (238, 0), (401, 163), (401, 255), (308, 348), (128, 348), (128, 478), (0, 478)]
BODY = filleted(BODY_PTS, [0, 0, 0, 0, 0, TOOL_R, 0, 0])
# Counter (the pocket): a rectangle with a 45-degree point to the right, every corner filleted.
COUNTER = filleted([(105, 127), (235, 127), (286.5, 178.5), (235, 230), (105, 230)], [TOOL_R] * 5)
# Triangle: its legs on the P's top and right edges, its hypotenuse parallel to the top chamfer, 34 units from it.
TRI = "M286 0H401V115Z"

# Hinted marks for the three smallest icons, drawn on the pixel grid of the tile they sit on (same outline, no fillets: at
# these sizes a fillet is under one pixel). The counter is opened up by about a pixel and the triangle moved off the
# chamfer so both survive at 16 px; every edge lands on a pixel boundary.
# The mark fills 75 % of the tile's height at 16 and 24 px and 62 % at 32 px (20 px; the master is 59 %), so it grows
# steadily from size to size while staying legible where pixels are scarce.
HINTED = {
    16: dict(
        rx=3.5,
        body=[(3, 2), (9, 2), (13, 6), (13, 9), (11, 11), (6, 11), (6, 14), (3, 14)],
        counter=[(6, 5), (9, 5), (10.5, 6.5), (9, 8), (6, 8)],
        tri=[(11, 2), (13, 2), (13, 4)],
    ),
    24: dict(
        rx=5,
        body=[(5, 3), (14, 3), (20, 9), (20, 13), (17, 16), (9, 16), (9, 21), (5, 21)],
        counter=[(9, 8), (14, 8), (16, 10), (14, 12), (9, 12)],
        tri=[(16, 3), (20, 3), (20, 7)],
    ),
    32: dict(
        rx=7,
        body=[(8, 6), (18, 6), (25, 13), (25, 17), (21, 21), (13, 21), (13, 26), (8, 26)],
        counter=[(13, 11), (18, 11), (20.5, 13.5), (18, 16), (13, 16)],
        tri=[(20, 6), (25, 6), (25, 11)],
    ),
}


def mark(fill, accent, tx=0, ty=0, sc=1.0):
    return (
        f'<g transform="translate({num(tx)} {num(ty)}) scale({num(sc) if sc != 1 else 1})">'
        f'<path fill="{fill}" fill-rule="evenodd" d="{BODY}{COUNTER}"/>'
        f'<path fill="{accent}" d="{TRI}"/></g>'
    )


def write(name, body, w, h):
    with open(f"{OUT}/{name}", "w", encoding="utf-8", newline="\n") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {num(w)} {num(h)}" width="{num(w)}" height="{num(h)}">\n{body}\n</svg>\n')


# ---------------------------------------------------------------------------------------------------------------------
# Type: outlined text.
def instance(path, axes):
    return instantiateVariableFont(TTFont(path), axes)


def text_path(font, text, size, x0, base, track=0.0):
    """Outline of `text` with its origin at (x0, base); returns the path and the advance end."""
    gs = font.getGlyphSet()
    cmap = font.getBestCmap()
    s = size / font["head"].unitsPerEm
    pen = SVGPathPen(gs, ntos=num)
    x = x0
    for ch in text:
        g = cmap[ord(ch)]
        gs[g].draw(TransformPen(pen, (s, 0, 0, -s, x, base)))
        x += gs[g].width * s + track * size
    return pen.getCommands(), x


def lsb(font, ch, size):
    """Left side bearing of a glyph at `size`: used to align stems optically, not advance boxes."""
    g = font.getBestCmap()[ord(ch)]
    return font["hmtx"][g][1] * size / font["head"].unitsPerEm


bold = instance(MANROPE, {"wght": 800})
medium = instance(MANROPE, {"wght": 500})
inter = instance(INTER, {"wght": 400, "opsz": 14})
CAP = bold["OS/2"].sCapHeight / bold["head"].unitsPerEm  # 0.72 for Manrope

# Wordmark and tagline sizes are the approved proportions of phase 0 (wordmark cap height 47 % of the mark).
WM_SIZE, TG_SIZE, TRACK = 310, 118, -0.02
WM_GAP = 90  # visible gap between the mark and the stem of the wordmark's P (about 0.8 of the triangle)
WM_X = MARK_W + WM_GAP - lsb(bold, "P", WM_SIZE)

# Primary lockup: the text block (wordmark cap top to tagline baseline) is centred on the mark's height, and the
# tagline's F stem lines up with the wordmark's P stem.
TG_GAP = 55  # wordmark baseline to tagline cap top
block = WM_SIZE * CAP + TG_GAP + TG_SIZE * CAP
top = (MARK_H - block) / 2
WM_BASE = round(top + WM_SIZE * CAP)
TG_BASE = round(WM_BASE + TG_GAP + TG_SIZE * CAP)
TG_X = MARK_W + WM_GAP - lsb(medium, "F", TG_SIZE)

wm, wm_end = text_path(bold, "PatioCNC", WM_SIZE, WM_X, WM_BASE, TRACK)
tg, tg_end = text_path(medium, "From design to machining", TG_SIZE, TG_X, TG_BASE)
LOGO_W = math.ceil(max(wm_end, tg_end))
LOGO_H = MARK_H

# Compact lockup: no tagline; the wordmark's baseline sits on the bowl's bottom edge (y 348), which also centres its
# cap height on the mark within a few units.
CWM_BASE = 348
cwm, cwm_end = text_path(bold, "PatioCNC", WM_SIZE, WM_X, CWM_BASE, TRACK)
COMPACT_W = math.ceil(cwm_end)


def logo(fg_mark, fg_text, tagline, tx=0, ty=0, sc=1.0):
    return (
        f'<g transform="translate({num(tx)} {num(ty)}) scale({num(sc) if sc != 1 else 1})">'
        + mark(fg_mark, JADE)
        + f'<path fill="{fg_text}" d="{wm}"/><path fill="{tagline}" d="{tg}"/></g>'
    )


def compact(fg_mark, fg_text):
    return mark(fg_mark, JADE) + f'<path fill="{fg_text}" d="{cwm}"/>'


# On light: the P in Petrol (accent), the wordmark in Carbon, the tagline in Petrol (Jade is too light for small text).
# On dark: the P and wordmark in Canvas, the tagline in Jade (6.5:1 on Carbon).
LIGHT = dict(fg_mark=PETROL, fg_text=CARBON, tagline=PETROL)
DARK = dict(fg_mark=CANVAS, fg_text=CANVAS, tagline=JADE)

# 1. The mark alone.
write("patiocnc-mark.svg", mark(PETROL, JADE), MARK_W, MARK_H)
write("patiocnc-mark-reversed.svg", mark(CANVAS, JADE), MARK_W, MARK_H)

# 2. App icon: a Petrol rounded tile (radius 112 of 512, 22 %), the mark 300 units high. The mark's area centroid lies
# 28 units left of and 34 above its box centre; it is moved a third of that (6 right, 7 down at this scale) so it looks
# centred without looking pushed.
ICON = 512
sc = 300 / MARK_H
tile = f'<rect width="{ICON}" height="{ICON}" rx="112" fill="{PETROL}"/>'
icon_mark = mark(CANVAS, JADE, (ICON - MARK_W * sc) / 2 + 6, (ICON - 300) / 2 + 7, sc)
write("patiocnc-icon.svg", tile + icon_mark, ICON, ICON)
# Full-bleed square for platforms that mask the icon themselves (apple-touch-icon, maskable web icons).
write("patiocnc-icon-square.svg", f'<rect width="{ICON}" height="{ICON}" fill="{PETROL}"/>' + icon_mark, ICON, ICON)

# 3. Hinted small icons.
for px, h in HINTED.items():
    body = (
        f'<rect width="{px}" height="{px}" rx="{num(h["rx"])}" fill="{PETROL}"/>'
        f'<path fill="{CANVAS}" fill-rule="evenodd" d="{polygon(h["body"])}{polygon(h["counter"])}"/>'
        f'<path fill="{JADE}" d="{polygon(h["tri"])}"/>'
    )
    write(f"patiocnc-icon-{px}.svg", body, px, px)

# 3b. Document icon for .patio project files (file browsers show it once PatioCNC is installed): a Canvas page with
# a 45-degree folded corner, like the mark's own chamfer, and the light mark (Petrol P, Jade triangle) below the fold. The
# page's edge is the light input border (#7D908A, 3.2:1 on Canvas), so the page reads on white and on dark backgrounds.
# Outside corners away from the fold are rounded a little, as a sheet's are; the fold and the mark stay sharp.
DOC_EDGE = "#7D908A"
DOC = dict(x0=72, y0=16, x1=440, y1=496, fold=120, r=28, stroke=16, mark_h=232)


def document(x0, y0, x1, y1, fold, r, stroke, mark_h):
    h = stroke / 2  # the stroke is centred on the outline: inset it so the page stays inside its box
    page = filleted(
        [(x0 + h, y0 + h), (x1 - fold, y0 + h), (x1 - h, y0 + fold), (x1 - h, y1 - h), (x0 + h, y1 - h)],
        [r, 0, 0, r, r],
    )
    flap = polygon([(x1 - fold, y0 + h), (x1 - fold, y0 + fold), (x1 - h, y0 + fold)])
    msc = mark_h / MARK_H
    mx = (x0 + x1 - MARK_W * msc) / 2 + 4  # nudged towards the mark's area centroid, as in the app icon
    my = (y0 + fold + y1 - mark_h) / 2 + 8
    line = f'stroke="{DOC_EDGE}" stroke-width="{num(stroke)}" stroke-linejoin="round"'
    return (
        f'<path fill="{CANVAS}" {line} d="{page}"/>'
        f'<path fill="{MIST}" {line} d="{flap}"/>' + mark(PETROL, JADE, mx, my, msc)
    )


write("patiocnc-document.svg", document(**DOC), ICON, ICON)

# Hinted document icons for 16, 24 and 32 px: the page on the pixel grid with a one-pixel edge, the fold a Mist
# triangle, and a pixel mark (the 16 px icon's mark at 24 px, the 24 px icon's at 32 px, a 7 x 8 px redraw at 16 px).
DOC_HINTED = {
    16: dict(page=(2, 0, 14, 16), fold=4, mark=dict(
        body=[(4, 6), (8, 6), (11, 9), (11, 10), (9, 12), (6, 12), (6, 14), (4, 14)],
        counter=[(6, 8), (8, 8), (9, 9), (8, 10), (6, 10)],
        tri=[(9, 6), (11, 6), (11, 8)],
    ), dx=0, dy=0),
    24: dict(page=(3, 0, 21, 24), fold=6, mark=HINTED[16], dx=4, dy=6),
    32: dict(page=(4, 0, 28, 32), fold=8, mark=HINTED[24], dx=4, dy=7),
}
for px, d in DOC_HINTED.items():
    x0, y0, x1, y1 = d["page"]
    f = d["fold"]
    outer = polygon([(x0, y0), (x1 - f, y0), (x1, y0 + f), (x1, y1), (x0, y1)])
    inner = polygon([(x0 + 1, y0 + 1), (x1 - f - 1, y0 + 1), (x1 - f - 1, y0 + f + 1), (x1 - 1, y0 + f + 1), (x1 - 1, y1 - 1), (x0 + 1, y1 - 1)])
    flap = polygon([(x1 - f, y0 + 1), (x1 - f, y0 + f), (x1 - 1, y0 + f)])
    m = d["mark"]
    sh = lambda pts: polygon([(x + d["dx"], y + d["dy"]) for x, y in pts])  # noqa: E731
    body = (
        f'<path fill="{DOC_EDGE}" d="{outer}"/>'
        f'<path fill="{CANVAS}" d="{inner}"/>'
        f'<path fill="{MIST}" d="{flap}"/>'
        f'<path fill="{PETROL}" fill-rule="evenodd" d="{sh(m["body"])}{sh(m["counter"])}"/>'
        f'<path fill="{JADE}" d="{sh(m["tri"])}"/>'
    )
    write(f"patiocnc-document-{px}.svg", body, px, px)

# 4. Lockups.
write("patiocnc-logo.svg", logo(**LIGHT), LOGO_W, LOGO_H)
write("patiocnc-logo-reversed.svg", logo(**DARK), LOGO_W, LOGO_H)
write("patiocnc-logo-compact.svg", compact(PETROL, CARBON), COMPACT_W, MARK_H)
write("patiocnc-logo-compact-reversed.svg", compact(CANVAS, CANVAS), COMPACT_W, MARK_H)

# 5. README / website banners, 960 x 240, transparent: the primary lockup 160 px high with at least the clear space
# (one triangle width, 38 px at this scale) on every side. Light for light pages, reversed for dark ones.
BW, BH, BLH = 960, 240, 160
bsc = BLH / LOGO_H
bpad = (BH - BLH) / 2
write("patiocnc-banner-light.svg", logo(**LIGHT, tx=bpad, ty=bpad, sc=bsc), BW, BH)
write("patiocnc-banner-dark.svg", logo(**DARK, tx=bpad, ty=bpad, sc=bsc), BW, BH)

# 6. Social preview (GitHub, Open Graph), 1280 x 640 on Carbon: the reversed lockup centred, the product line below in
# Inter Regular, Mist. Everything stays inside GitHub's 40 px safe border.
SW, SH = 1280, 640
SLH = 200
ssc = SLH / LOGO_H
line = "Modern, open-source design and CAM software for CNC routers"
LINE_SIZE = 34
_, line_end = text_path(inter, line, LINE_SIZE, 0, 0)
lx = (SW - line_end) / 2
sx = (SW - LOGO_W * ssc) / 2
sy = 190
lp, _ = text_path(inter, line, LINE_SIZE, lx, sy + SLH + 104)
social = f'<rect width="{SW}" height="{SH}" fill="{CARBON}"/>' + logo(**DARK, tx=sx, ty=sy, sc=ssc) + f'<path fill="{MIST}" d="{lp}"/>'
write("patiocnc-social-preview.svg", social, SW, SH)

print(f"logo {LOGO_W}x{LOGO_H}, compact {COMPACT_W}x{MARK_H}, wordmark baseline {WM_BASE}, tagline baseline {TG_BASE}")
