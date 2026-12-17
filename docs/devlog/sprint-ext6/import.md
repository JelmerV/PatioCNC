# Ext 6 import session

Base 4ba180ac. Session 1A owns file import, offers and check registration. No changes to generation, persistence or workspace layout.

## Baseline audit

- File actions and finish_dialog in gui/src/app/files.rs remember dir_svg. Drawing offers SVG/SVGZ (usvg) and DXF (dxf::import), picture PNG/JPG/JPEG/BMP, model STL/OBJ (Mesh::parse), with All files fallbacks. Cancel delivers no path.
- main.rs takes the first drop, app/mod.rs handles startup (missing bitmap dispatch), scenes.rs handles scripted imports including direct trace. Unknown paths fall through to project open, with dirty confirmation on drop. The G-code CLI takes projects.
- Clipboard SVG and bitmap bypass path matching. SVG, DXF and traced outlines reach place_import. Explicit origin wins over centring and oversized lower-left alignment. Document places one selected group and reuses layers. Parser warnings, empty imports, marked open ends and oversized stock notes appear in the banner. Read and parse failures precede placement.
- ImageChoice previews before trace, centred backdrop or photo. ModelTool remembers orientation per format before centred, scaled relief placement. Cancellation leaves the document alone.
- checks::drawing feeds document memos. checks::run feeds output and plug checks. The final-text verifier reads independently.

## Review fixes (catalogue)

- A file whose suffix no importer claims (the dialogs' All files, scripted imports) decodes as the first entry of the kind the caller expects, as at baseline: `imports::decode_as`. A suffix of another kind is still refused.
- `.svgz` is unzipped in core under the 128 MiB limit; usvg would unzip without one.
