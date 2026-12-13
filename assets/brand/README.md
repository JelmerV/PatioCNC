# PatioCNC brand

Canonical artwork, tokens and font sources for the app and website.

**PatioCNC — From design to machining.** Modern, professional and approachable design and CAM software for CNC routers.
The identity belongs with contemporary creative and engineering software, not with a woodworking business, an industrial
equipment maker or a hobby toolkit. Its principles: **precision, clarity, consistency, approachable professional capability.**

Product description (GitHub, stores, social cards): *Modern, open-source design and CAM software for CNC routers. Built with
Rust — from design to machining.*

## Files

Everything except `reference/` is written by the scripts in `tools/`; edit a script and rerun it, never an output by hand.

| File | What it is |
|---|---|
| [`reference/`](reference/) | The images the maintainer supplied: `brand-guidelines.webp`, `brand-overview.webp`, `logo-transparent.webp`, `fillet-sketch.png`. **Illustrative only**: the mark's shape was measured from `logo-transparent.webp`, but no colour is taken from them (see [Palette](#palette)). |
| [`patiocnc-mark.svg`](patiocnc-mark.svg), [`patiocnc-mark-reversed.svg`](patiocnc-mark-reversed.svg) | The mark: the P and the triangle, for light backgrounds (Petrol P) and dark ones (Canvas P). |
| [`patiocnc-logo.svg`](patiocnc-logo.svg), [`patiocnc-logo-reversed.svg`](patiocnc-logo-reversed.svg) | Primary lockup: mark, wordmark, tagline; light and dark. |
| [`patiocnc-logo-compact.svg`](patiocnc-logo-compact.svg), [`patiocnc-logo-compact-reversed.svg`](patiocnc-logo-compact-reversed.svg) | Mark and wordmark without the tagline, for headers and small sizes. |
| [`patiocnc-icon.svg`](patiocnc-icon.svg) | The app icon master: the reversed mark on a Petrol rounded tile, 512 × 512. Copied to `assets/patiocnc.svg`. |
| [`patiocnc-icon-16.svg`](patiocnc-icon-16.svg), [`-24`](patiocnc-icon-24.svg), [`-32`](patiocnc-icon-32.svg) | The icon hinted for 16, 24 and 32 px (see [Small sizes](#small-sizes)). |
| [`patiocnc-document.svg`](patiocnc-document.svg), [`-16`](patiocnc-document-16.svg), [`-24`](patiocnc-document-24.svg), [`-32`](patiocnc-document-32.svg) | The `.patio` document icon: the light mark on a Canvas page with a folded corner, edged `#7D908A`; hinted for 16, 24 and 32 px. Rasterized to `assets/icons/patiocnc-document-*.png` and `assets/patiocnc-document.ico`, which the installers register for project files. |
| [`patiocnc-icon-square.svg`](patiocnc-icon-square.svg) | Full-bleed square icon for platforms that round it themselves (`apple-touch-icon.png`). |
| [`patiocnc-banner-light.svg`](patiocnc-banner-light.svg), [`patiocnc-banner-dark.svg`](patiocnc-banner-dark.svg) | README and website banners, 960 × 240, transparent. |
| [`patiocnc-social-preview.svg`](patiocnc-social-preview.svg) | GitHub social preview and Open Graph image, 1280 × 640, on Carbon. |
| [`patiocnc.css`](patiocnc.css) | The palette, type, radii, spacing and light/dark semantic tokens as CSS custom properties. `website/patiocnc.css` is a copy. |
| [`preview.png`](preview.png) | Every asset on light and dark, the icons at every size with the hinted ones enlarged: the sheet to review by eye. |
| [`tools/gen_logos.py`](tools/gen_logos.py) | Writes every SVG above from one geometry. |
| [`tools/export_rasters.py`](tools/export_rasters.py) | Writes `assets/patiocnc.svg`, `assets/patiocnc.ico`, `assets/patiocnc-document.ico`, `assets/icons/patiocnc-*.png` and the PNG/ICO files of `website/`. |
| [`tools/preview_sheet.py`](tools/preview_sheet.py) | Writes `preview.png`. |
| [`tools/export_webfonts.py`](tools/export_webfonts.py) | Writes the website's fonts (`website/fonts/`: Inter, Manrope SemiBold and IBM Plex Mono as WOFF2, with their OFL texts) and `website/patiocnc.css`, the copy of `patiocnc.css`. `tools/Manrope-OFL.txt` is Manrope's licence, which it copies. |

### Regenerating

```bash
pip install fonttools cairosvg==2.9.1 pillow
python3 assets/brand/tools/gen_logos.py "Manrope[wght].ttf" "Inter[opsz,wght].ttf" assets/brand
python3 assets/brand/tools/export_rasters.py
python3 assets/brand/tools/preview_sheet.py
pip install fonttools==4.69.1 brotli==1.2.1
python3 assets/brand/tools/export_webfonts.py "Manrope[wght].ttf"   # --check compares instead of writing
git status   # nothing changes when nothing in the scripts or fonts changed
```

The fonts are the variable TTFs of [google/fonts](https://github.com/google/fonts) (`ofl/manrope/`, `ofl/inter/`). The committed
files were made with `Manrope[wght].ttf` SHA-256 `3ae11c49db0455a3cc33e37d380f20fdb8c7f8b41dc07625c177e3d87a9d6ae6` and
`Inter[opsz,wght].ttf` SHA-256 `29160a80ff49ddcab2c97711247e08b1fab27a484a329ce8b813d820dc559031`, with cairosvg 2.9.1 (cairo
1.18.0) and Pillow 13.0.0. The SVGs depend only on the fonts; the PNGs also on the cairo version (anti-aliased edge pixels), so
regenerate all rasters with one setup. The WOFF2 files depend on the fonts and on the fontTools and brotli versions (4.69.1 and
1.2.1 made the committed ones).

## The mark

A grid-aligned redraw of the delivered raster logo on a 401 × 478 grid: straight 45° chamfers on the outside, a separate
accent triangle whose legs lie on the P's top and right edges and whose long side runs parallel to the top chamfer, 34 units
from it, and outlined text.

**Routed fillets.** Every *inside* corner of the mark is rounded with one radius, the radius a router bit leaves in an inside
corner: all five corners of the counter (the pocket in the P) and the corner where the stem meets the bowl. Outside corners and
the triangle stay sharp, as a cutter leaves them. The radius is `TOOL_R = 20` on the grid (about 4.2 % of the mark's height);
keep it one value, never per corner.

**Lockups (phase 5 refinements).** The approved proportions stay: the wordmark is Manrope ExtraBold (800) at a cap height of
47 % of the mark, the tagline Manrope Medium (500). Phase 5 changed only alignment:

- The primary lockup's text block (wordmark cap top to tagline baseline) is centred on the mark's height; it sat 34 units low.
- The tagline's *F* stem lines up with the wordmark's *P* stem (glyph outlines, not advance boxes); it stood 5 units left.
- The compact lockup's baseline sits on the bowl's bottom edge, which centres the cap height on the mark; it sat 19 units low.
- In the app icon the mark is moved a third of the way from its box centre towards its area centroid (6 right, 7 down on the
  512 tile), so it looks centred without looking pushed.

**Clear space.** At least the triangle's width (115 grid units, 24 % of the mark's height) on every side of the mark or a
lockup. The banners keep it at their scale (38 px).

### Small sizes

Below 24 px use the icon, never a lockup; below about 120 px wide use the compact lockup, not the primary one.
The 16, 24 and 32 px icons are separate drawings on the pixel grid: every edge on a pixel boundary, no fillets (at those sizes a
fillet is less than a pixel), the counter opened by about a pixel and the triangle moved a little off the chamfer so the gap
between them stays visible. The mark fills 75 % of the tile's height at 16 and 24 px and 62 % at 32 px (the master: 59 %).

**Do not** recolour the mark outside the palette, rotate, outline, stretch or add effects. No badges, gradients, textures,
dashed toolpaths, crossed tools or vintage workshop styling, in the logo or around it.

## Palette

Decision D4, **revised 11 Dec 2026** by the maintainer: these five values are canonical and supersede the colours read from the
reference sheets in phase 0 (Deep Machine Green `#163F35`, Petrol Green `#1F5A4E`, Jade Accent `#58B79B`, Warm Light `#F4F2EC`,
Slate Gray `#6E7875`), which are no longer used.

| Name | Hex | Role |
|---|---|---|
| Carbon | `#182321` | Text on light; dark surfaces (the base of dark mode and the social preview) |
| Petrol | `#205C4E` | **Identifying accent.** The P on light, the icon tile, primary actions and links on light |
| Jade | `#45B892` | **Identifying accent.** The triangle; accents, links and focus on dark |
| Mist | `#DCE7E3` | Pale neutral: hairlines and quiet fills on light, secondary text on Carbon |
| Canvas | `#F6F8F7` | Light neutral: page and window background, the P and text on dark |

Petrol and Jade identify the brand and are used sparingly; Carbon, Canvas and the neutrals derived from them carry the app
and the website.

**Colour by background:**

| Element | On light (Canvas, white) | On dark (Carbon) |
|---|---|---|
| The P | Petrol | Canvas |
| The triangle | Jade | Jade |
| Wordmark | Carbon | Canvas |
| Tagline | Petrol | Jade |

**Contrast** (WCAG 2.x; body text needs 4.5:1, large text and UI parts 3:1):

| Pair | Ratio | Use |
|---|---:|---|
| Carbon on Canvas | 15.1 | text |
| Petrol on Canvas / white | 7.3 / 7.8 | text, links, buttons with Canvas text |
| Jade on Carbon | 6.5 | text on dark, Carbon text on Jade buttons |
| Mist on Carbon | 12.7 | secondary text on dark |
| Jade on Petrol | 3.2 | the triangle on the icon tile (graphic, not text) |
| Jade on Canvas / white | 2.3 / 2.5 | **never text**; the logo's triangle, fills and strokes only |
| Mist on Canvas | 1.2 | decorative hairlines only |

Derived neutrals for text and lines, in [`patiocnc.css`](patiocnc.css): light secondary text `#4E5D59` (6.5:1 on Canvas), light
input border `#7D908A` (3.2:1), dark raised surface `#1F2D2A`, dark secondary text `#A7B8B2` (7.8:1 on Carbon). When a darker
accent is needed for small text on light, use Petrol, not a darkened Jade.

## Typography

| Role | Typeface | Weights |
|---|---|---|
| Brand and marketing headings | Manrope | Semibold (600) |
| The wordmark (outlined, in the SVGs) | Manrope | ExtraBold (800), the approved weight; the tagline Medium (500) |
| UI and documentation | Inter | Regular (400), Medium (500), Semibold (600) |
| G-code, coordinates, numbers | IBM Plex Mono | Regular (400) |

All three are under the SIL Open Font License 1.1, which allows bundling with a GPL-3.0-or-later program as long as the
licence text goes with them and the fonts are not sold on their own. The logos need no font (their text is outlined). The app
bundles Inter (Regular, Medium, SemiBold) and IBM Plex Mono, with their OFL texts, in `assets/fonts/` (phase 7); its headings
are Inter SemiBold. The website hosts its own copies (`website/fonts/`, written by `tools/export_webfonts.py`, with the
`@font-face` rules in `patiocnc.css`), so every visitor sees the same type: Inter and Manrope SemiBold cut down to Latin,
IBM Plex Mono whole, because its licence reserves the name "Plex", which a cut-down copy could not keep.

## Visual language

Geometric. Clean negative space. Subtle routed-pocket fillets (the mark's inside corners). Flat colour. Calm, precise software
aesthetic.

## Use

- The name is written **PatioCNC** (one word, `CNC` in capitals). Upstream attribution keeps its own name: *PatioCNC began as a
  fork of PutiaCNC by tonyrh* (`github.com/tonyrh/putiacnc`).
- Put the light lockup on Canvas or white, the reversed one on Carbon. On a photo or a busy surface, put the icon instead.
