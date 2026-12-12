"""Writes assets/brand/preview.png: every PatioCNC asset on light and dark, for review by eye.

Usage, from the repository root, after gen_logos.py and export_rasters.py (needs cairosvg and Pillow):

    python3 assets/brand/tools/preview_sheet.py

Rows: the primary and compact logos on Canvas and on Carbon; the README banners on GitHub's light (#ffffff) and dark
(#0d1117) page colours at the width the README shows them (480 px); the app icon at 256, 64, 48, 32, 24 and 16 px and the
three hinted sizes enlarged 8x (nearest neighbour, so every pixel shows); the icons on a dark and a light task bar; the
social preview at half size.
"""

import io

import cairosvg
from PIL import Image

B = "assets/brand/"


def svg(path, width):
    return Image.open(io.BytesIO(cairosvg.svg2png(url=path, output_width=width))).convert("RGBA")


def png(path):
    return Image.open(path).convert("RGBA")


def band(w, h, colour):
    return Image.new("RGBA", (w, h), colour)


W = 1500
sheet = band(W, 1420, "#ffffff")
y = 0
for bg, logo, compact in [
    ("#F6F8F7", "patiocnc-logo.svg", "patiocnc-logo-compact.svg"),
    ("#182321", "patiocnc-logo-reversed.svg", "patiocnc-logo-compact-reversed.svg"),
]:
    b = band(W, 200, bg)
    b.alpha_composite(svg(B + logo, 640), (30, 20))
    b.alpha_composite(svg(B + compact, 500), (780, 40))
    sheet.alpha_composite(b, (0, y))
    y += 200
for bg, banner in [("#ffffff", "website/banner-light.png"), ("#0d1117", "website/banner-dark.png")]:
    b = band(W // 2, 160, bg)
    b.alpha_composite(png(banner).resize((480, 120), Image.LANCZOS), (20, 20))
    sheet.alpha_composite(b, (0 if bg == "#ffffff" else W // 2, y))
y += 180
x = 20
for s in [256, 64, 48, 32, 24, 16]:
    sheet.alpha_composite(png(f"assets/icons/patiocnc-{s}.png"), (x, y))
    x += s + 20
for s in [32, 24, 16]:
    sheet.alpha_composite(png(f"assets/icons/patiocnc-{s}.png").resize((s * 8, s * 8), Image.NEAREST), (x, y))
    x += s * 8 + 20
y += 276
for bg in ["#202124", "#ececec"]:
    b = band(300, 64, bg)
    bx = 12
    for s in [48, 32, 24, 16]:
        b.alpha_composite(png(f"assets/icons/patiocnc-{s}.png"), (bx, (64 - s) // 2))
        bx += s + 24
    sheet.alpha_composite(b, (20, y))
    y += 80
sheet.alpha_composite(png("website/social-preview.png").resize((640, 320), Image.LANCZOS), (360, y - 160))
sheet.crop((0, 0, W, y + 180)).convert("RGB").save(B + "preview.png", optimize=True)
