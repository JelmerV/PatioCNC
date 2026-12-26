# Project page (`website/`)

Static files that Pages publishes as https://jelmerv.github.io/PatioCNC/ (this file and `CLAUDE.md` are left out of the upload). Follow [publishing the website](../docs/engineering/website.md).

- Icons, banners, favicons, social preview and web fonts are generated from [`assets/brand/`](../assets/brand/README.md): edit the source and rerun its scripts, never the files here.
- Gallery projects come from `examples/gallery.rs`, the renders on their cards from `scripts/gallery-cards.py`, the holders' assembled pictures from `scripts/gallery-assembled/render.cjs`: see [publishing the website](../docs/engineering/website.md).
- Screenshots, thumbnails and videos of the app come from [`scripts/site-captures.py`](../docs/screenshots.md#pictures-and-videos-of-the-project-page): one run after interface changes, never a picture taken by hand.
- A showpiece has its own page, `gallery/<id>.html`. The [star map](gallery/star-map.html), the [iris box](gallery/iris-box.html) and the [clamp rack](gallery/clamp-rack.html) and their projects come from the scripts in `gallery/star-map/`, `gallery/iris-box/` and `gallery/clamp-rack/` (browser and Node); the project of the [robin feeder](gallery/robin-feeder.html) comes from `examples/robin_feeder/`: see [publishing the website](../docs/engineering/website.md#project-pages).
- Keep the site self-contained and without analytics (the homepage's release lookup at api.github.com is the one exception); relative links only (`cargo test --test integration docs_links::` or `python3 .github/ci/check-docs.py`).
- Deploying is the maintainer's decision: never dispatch the Pages workflow yourself.
