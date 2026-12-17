# Ext 6 import session

Base 4ba180ac. Session 1A owns file import, offers and check registration. No changes to generation, persistence or workspace layout.

## Baseline audit

- File actions and finish_dialog in gui/src/app/files.rs remember dir_svg. Drawing offers SVG/SVGZ (usvg) and DXF (dxf::import), picture PNG/JPG/JPEG/BMP, model STL/OBJ (Mesh::parse), with All files fallbacks. Cancel delivers no path.
- main.rs takes the first drop, app/mod.rs handles startup (missing bitmap dispatch), scenes.rs handles scripted imports including direct trace. Unknown paths fall through to project open, with dirty confirmation on drop. The G-code CLI takes projects.
- Clipboard SVG and bitmap bypass path matching. SVG, DXF and traced outlines reach place_import. Explicit origin wins over centring and oversized lower-left alignment. Document places one selected group and reuses layers. Parser warnings, empty imports, marked open ends and oversized stock notes appear in the banner. Read and parse failures precede placement.
- ImageChoice previews before trace, centred backdrop or photo. ModelTool remembers orientation per format before centred, scaled relief placement. Cancellation leaves the document alone.
- checks::drawing feeds document memos. checks::run feeds output and plug checks. The final-text verifier reads independently.

## Implementation and evidence

1. [Catalogue](https://github.com/JelmerV/PatioCNC/pull/197) at 9ba4cf5e. The two GUI characterization tests passed before replacement. Four core import tests and workspace Clippy passed during the increment. Startup now recognizes pictures. Path reads are limited to 128 MiB plus one sentinel byte. Model content still uses the mesh parser's sniffing and the suffix still selects orientation preferences.
2. [Checks](https://github.com/JelmerV/PatioCNC/pull/198) at c009262c. Workspace check passed. The two CAM registrations preserve limits before simulation and expand cutting instances once. Drawing checks still see unexpanded parts. R4.1 can consume these typed findings and separate verifier results without routing final text through CAM.
3. [Offers](https://github.com/JelmerV/PatioCNC/pull/199) at a4b04888. Offers use the existing action catalogue and tool host. The box sample contains open lines, so its original import gets cleanup only. Tests prepare a separate closed input to prove fitting, that a typed design thickness survives reopening the tool, cancellation and undo. No cleanup or fitting runs as an edit during import.

The image already had a working Cargo cache. The Linux setup script could not install missing system packages without sudo. GUI coverage uses headless egui.

## Review fixes (catalogue)

- A file whose suffix no importer claims (the dialogs' All files, scripted imports) decodes as the first entry of the kind the caller expects, as at baseline: `imports::decode_as`. A suffix of another kind is still refused.
- `.svgz` is unzipped in core under the 128 MiB limit; usvg would unzip without one.

## Review fixes (offers)

- Offers are tested through whole window frames and expire on an edit that keeps the selection.
- The picker's first filter is the kind's plural name with the catalogue's extensions ("Drawings (SVG, SVGZ, DXF)").
- The joints pass skips a feature without a thickness group instead of the whole pass. It detects with default settings; the tool applies the person's own.
- Start-up notes (unreadable settings, a legacy tool import, a rolled-back restore) are said after the startup import and replace its message and offers, as they replaced the message before.
