"""Rasterizes the PatioCNC SVGs into every PNG and ICO the app, the packaging and the website use.

Usage, from the repository root, after gen_logos.py (needs `pip install cairosvg==2.9.1 pillow`):

    python3 assets/brand/tools/export_rasters.py

Writes:
    assets/patiocnc.svg                 copy of assets/brand/patiocnc-icon.svg (the app icon's master)
    assets/icons/patiocnc-<n>.png       16, 24, 32, 48, 64, 128, 256, 512 px (16, 24 and 32 from the hinted SVGs)
    assets/patiocnc.ico                 16, 24, 32, 48, 64, 128, 256 px, embedded in the Windows exe and MSI
    assets/icons/patiocnc-document-<n>.png   the .patio document icon, same sizes (16, 24 and 32 hinted), for the Linux
                                        packages (hicolor mimetypes) and the macOS .icns
    assets/patiocnc-document.ico        the .patio document icon, 16 to 256 px, which the MSI registers for .patio files
    website/banner-light.png          960 x 240 (README and site header, light pages), transparent
    website/banner-dark.png           960 x 240 (dark pages), transparent
    website/favicon.ico               16, 32, 48 px
    website/favicon-48.png, icon-192.png, apple-touch-icon.png (180 px, full-bleed square)
    website/social-preview.png        1280 x 640 (GitHub social preview, Open Graph image)
    assets/icons/patiocnc-mark-mask-<h>.png   the P of the mark without its Jade corner, white on transparent, 64 and 256 px
                                        high: the app tints it with a theme colour and draws the corner itself (theme/mark.rs)

Deterministic: the PNGs carry no time or text chunks, so the same SVGs and the same cairosvg/cairo and Pillow versions
give the same bytes (rerun it and `git status` shows nothing). Another cairo version may anti-alias edge pixels
differently; regenerate everything with one setup rather than mixing.
"""

import io
import re
import shutil
import tempfile
from pathlib import Path

import cairosvg
from PIL import Image

BRAND = Path("assets/brand")
ICON_SIZES = [16, 24, 32, 48, 64, 128, 256, 512]
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]


def render(svg, width, height=None):
    """RGBA image of `svg` at width x height px."""
    png = cairosvg.svg2png(url=str(svg), output_width=width, output_height=height or width)
    img = Image.open(io.BytesIO(png))
    img.load()
    return img.convert("RGBA")


def icon(size, name="patiocnc-icon"):
    """The app icon (or another icon master) at `size` px: the hinted drawing where there is one, the master otherwise."""
    hinted = BRAND / f"{name}-{size}.svg"
    return render(hinted if hinted.exists() else BRAND / f"{name}.svg", size)


def mark_mask(height):
    """The mark's P without the Jade corner, as a white silhouette (alpha only) `height` px high."""
    svg = (BRAND / "patiocnc-mark.svg").read_text()
    body, n = re.subn(r'<path fill="#45B892"[^>]*/>', "", svg)
    assert n == 1, "the mark's Jade corner is no longer one path"
    with tempfile.NamedTemporaryFile("w", suffix=".svg", delete=False) as f:
        f.write(body)
    img = render(Path(f.name), round(height * 401 / 478), height)
    Path(f.name).unlink()
    white = Image.new("RGBA", img.size, (255, 255, 255, 0))
    white.putalpha(img.getchannel("A"))
    return white


def save_png(img, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    img.save(path, format="PNG", optimize=True)  # Pillow writes no tIME/tEXt chunk unless asked


def save_ico(images, path):
    # Pillow takes the largest image and the list of sizes; append_images supplies the exact (hinted) bitmaps.
    largest = images[-1]
    largest.save(path, format="ICO", sizes=[im.size for im in images], append_images=images[:-1])


def main():
    shutil.copyfile(BRAND / "patiocnc-icon.svg", "assets/patiocnc.svg")
    icons = {s: icon(s) for s in ICON_SIZES}
    for s, img in icons.items():
        save_png(img, Path(f"assets/icons/patiocnc-{s}.png"))
    save_ico([icons[s] for s in ICO_SIZES], Path("assets/patiocnc.ico"))
    docs = {s: icon(s, "patiocnc-document") for s in ICON_SIZES}
    for s, img in docs.items():
        save_png(img, Path(f"assets/icons/patiocnc-document-{s}.png"))
    save_ico([docs[s] for s in ICO_SIZES], Path("assets/patiocnc-document.ico"))
    for h in (64, 256):
        save_png(mark_mask(h), Path(f"assets/icons/patiocnc-mark-mask-{h}.png"))

    site = Path("website")
    save_png(render(BRAND / "patiocnc-banner-light.svg", 960, 240), site / "banner-light.png")
    save_png(render(BRAND / "patiocnc-banner-dark.svg", 960, 240), site / "banner-dark.png")
    save_ico([icons[16], icons[32], icons[48]], site / "favicon.ico")
    save_png(icons[48], site / "favicon-48.png")
    save_png(render(BRAND / "patiocnc-icon.svg", 192), site / "icon-192.png")
    save_png(render(BRAND / "patiocnc-icon-square.svg", 180), site / "apple-touch-icon.png")
    save_png(render(BRAND / "patiocnc-social-preview.svg", 1280, 640).convert("RGB"), site / "social-preview.png")


if __name__ == "__main__":
    main()
