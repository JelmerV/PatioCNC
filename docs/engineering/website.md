# Static website

Serve the repository root with `python3 -m http.server 8000 --bind 127.0.0.1` and inspect /website/, /website/gallery.html and /website/features.html. Check relative media, fonts, downloads and both banner themes. Verify canonical and social URLs and sitemap against https://jelmerv.github.io/PatioCNC/ including case. Keep the site self-contained and analytics-free. features.html summarizes [docs/features](../features.md) for visitors: update it when a claim there changes.

Edit [brand sources](../../assets/brand/README.md) first. Run assets/brand/tools/export_rasters.py for icons and banners and export_webfonts.py for licensed fonts and CSS from the repository root. Gallery projects come from examples/gallery.rs and thumbnails from scripts/gallery-thumb.py. The assembled pictures of the two holders come from scripts/gallery-assembled/render.cjs (its first lines say how): run it again after a change to those projects. Check the [README](../../README.md), docs/images and packaging/io.github.jelmerv.patiocnc.metainfo.xml when replacing screenshots.

Publishing requires maintainer authorization. Select GitHub Actions as Pages source and dispatch [Pages](../../.github/workflows/pages.yml) on the intended revision. It uploads website/ and serializes deployments. Verify the deployed URL before changing public homepage links. Local tests do not establish deployment.
