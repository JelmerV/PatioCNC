# Static website

Serve the repository root with `python3 -m http.server 8000 --bind 127.0.0.1` and inspect /website/, /website/gallery.html and /website/features.html. Check relative media, fonts, downloads and both banner themes. Verify canonical and social URLs and sitemap against https://jelmerv.github.io/PatioCNC/ including case. Keep the site self-contained and analytics-free. features.html summarizes [docs/features](../features.md) for visitors: update it when a claim there changes.

Edit [brand sources](../../assets/brand/README.md) first. Run assets/brand/tools/export_rasters.py for icons and banners and export_webfonts.py for licensed fonts and CSS from the repository root. Gallery projects come from examples/gallery.rs and thumbnails from scripts/site-captures.py (below). The assembled pictures of the two holders come from scripts/gallery-assembled/render.cjs (its first lines say how): run it again after a change to those projects.

## Pictures and videos of the app

After interface changes land, make them all again with one command and look at what changed before you publish it: [scripts/site-captures.py](../screenshots.md#pictures-and-videos-of-the-project-page). It covers the screenshots, the showcase and replay videos, the gallery thumbnails, star-map-app.png and docs/images/appstream-2d.png. Then check that the captions and alt texts in index.html, features.html, the [README](../../README.md) and packaging/io.github.jelmerv.patiocnc.metainfo.xml still describe them.

It does not make docs/images/relief-lines.png and website/gallery/photo-portrait.png (toolpaths drawn as they will be cut, put together by hand) or the renders of the star map, the iris box, the clamp rack and the robin feeder (their own scripts, below; they do not show the interface).

## Project pages

A showpiece has a page of its own, website/gallery/<id>.html, styled by gallery/project.css and linked from the top of gallery.html. Say on the page whether a picture is a render, the 3D preview or a photograph, and whether the piece has been machined.

The star map's scripts in website/gallery/star-map/ are plain JavaScript modules without dependencies. The page and the command line (star-map.mjs) run the same code, so change it once. After a change that alters the example, from website/gallery/:

```bash
node star-map/star-map.mjs --out /tmp/star-map
cp /tmp/star-map.patio star-map.project.json && cp /tmp/star-map.svg star-map.svg
node --test ../../tests/star-map.test.mjs                 # the sky, the layout, and that the example is up to date
cargo test --test integration star_map::                  # PatioCNC opens it, cuts it without findings, can edit its text
```

The project brings no machine, so the program uses the person's own. star-map-app.png is a [capture](#pictures-and-videos-of-the-app) of a copy given a 400 × 400 mm machine; on the default 300 × 200 mm machine nothing is cut. The renders (star-map-finished.jpg, star-map-close.jpg) come from [scripts/gallery-render.py](../../scripts/gallery-render.py), which shades the simulated cut. The star and font data come from [scripts/star-map-data.py](../../scripts/star-map-data.py).

The iris box works the same way from website/gallery/iris-box/. Its box.mjs holds the mechanism: the sheets, the drawings, the moving lid and the renders all come from it. After a change:

```bash
node iris-box/iris-box.mjs --out /tmp/iris-box && cp /tmp/iris-box/*.patio iris-box/example/   # from website/gallery/
node --test ../../tests/iris-box.test.mjs                 # nothing collides from closed to open, and the example is up to date
cargo test --test integration iris_box::                  # PatioCNC opens every sheet and cuts it without findings
```

[scripts/iris-render.py](../../scripts/iris-render.py) makes its pictures (views trio, close and exploded) from the sheets' outlines and depths. The assembly steps on the page are a copy of `STEPS` in project.mjs, which a test compares. Sheet 0 is a fit test on a scrap with three plays; it is not one of `box.parts`.

The clamp rack works the same way from website/gallery/clamp-rack/. Its rack.mjs holds the construction and assembly.mjs puts the parts together for the drawings, the renders and the tests; nest.mjs lays them on the sheets. After a change:

```bash
node clamp-rack/clamp-rack.mjs --out /tmp/clamp-rack && cp /tmp/clamp-rack/*.patio clamp-rack/example/   # from website/gallery/
node --test ../../tests/clamp-rack.test.mjs               # joints, room around the clamps, balance, nesting, and that the example is up to date
cargo test --test integration clamp_rack::                # PatioCNC opens every sheet and cuts it without findings
```

[scripts/clamp-rack-render.py](../../scripts/clamp-rack-render.py) makes its pictures (views pair, close and exploded). The dogbones are drawn in the outlines for the chosen cutter; the operation setting for them would give an "overcut" warning on every sheet.

The robin feeder has no generator in the browser. Its projects in website/gallery/robin-feeder/example/ are written by the core, from the sizes in [design.rs](../../examples/robin_feeder/design.rs). After a change:

```bash
cargo run --example robin_feeder                         # writes the projects again
cargo test --test integration robin_feeder::             # they are up to date, cut without findings, and the parts fit in the simulated cuts
```

[scripts/robin-feeder-render.py](../../scripts/robin-feeder-render.py) makes its pictures (views front, back, open and parts) from the simulated cuts. The times and board sizes on the page are typed by hand.

## Publishing

Publishing requires maintainer authorization. Select GitHub Actions as Pages source and dispatch [Pages](../../.github/workflows/pages.yml) on the intended revision. It uploads website/ and serializes deployments. Verify the deployed URL before changing public homepage links. Local tests do not establish deployment.
