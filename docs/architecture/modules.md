# Module map

Where to look, one line per module. A module's tests are in `<module>/tests.rs` or at the end of its file. Each module's own
doc comment (`//!` at the top of the file) is the authority on what it does; [document and geometry](document.md) and [CAM and machine safety](cam.md) hold the cross-module contracts.

## Independent verification crate (`crates/patio-verify/src/`)

Zero external or workspace dependencies, held by `tests/dependency_boundary.rs` (`cargo metadata --no-deps`: no dependency of any kind, no build script) and `tests/independence.rs` (source lint), with `compile_fail` doctests in `lib.rs` as examples. `patiocnc-core` re-exports these items at their existing paths ([independence rule](cam.md#from-a-project-to-a-file)).

| Module | Job |
|---|---|
| `units`, `unit_text`, `role` | Neutral `Units` enum (`Metric`/`Imperial`); the lengths of a message, which is in millimetres, in inches, all of them or none (`tests/unit_text.rs` puts the whole catalogue through it; the names of the cutters are given with the text and stay); `ToolRole` slot enum (`Main`/`Second`/`Detail`). |
| `moves`, `motion` | Plain move record (`Move`) and acceleration-aware retiming (`Motion`, `Rates`, `retime`, `retime_until`, `cap_speed`). |
| `program` | Neutral IR between generator and post (`Program`, `Event`, `Meta`, `Xyz`, `ArcTo`, `ToolRef`, `ToolUse`, `NumberFrom`, `CommentKind`, `DwellWhy`). |
| `text` | Minimal `Translator` trait and pure-`std` `English` default (`ENGLISH`), so reader diagnostics localize in `patiocnc-core` without coupling `patio-verify` to `i18n`. |
| `verify` | Independent final G-code parser, hazard detection, and ATC sequence verification (`read_with`, `read_until_with`, `trace_with`, `hazards_with`, `ReadBack`, `AtcCheck`, `Dwell`). |
| `crosscheck` | Order-based motion cross-check comparing `verify` facts against `Program` events (`Checker`, `Tol`, `ON_CIRCLE`), never using the post's source map. |
| `replay` | Independent 3D replay from final G-code text plus neutral `ReplayContext` (`StockFrame`, `OpTools`, `replay_with_context`, `Replay`, `Kind`). |
| `summary` | Pure read-side G-code text inspection (`TextSummary`, `inspect_text`, `inspect_text_until`, `stop_message`, `stock_comment_at`, `strip_number`, `duration`). |

## Core crate (`src/`)

**Project data and editing**

| Module | Job |
|---|---|
| `model` | Project data structures and their serde defaults ([data](document.md#data)); `model::generated`: the saved record of a generated set on its shape group (a box, a relief from shapes, a fitted set with its design as drawn), dropped when it no longer holds; `model::native`: a shape's native curve geometry (CV2a), its wire form (`cv` in place of `pts`), the points derived from it at 0.005 mm within a per-shape cap and a per-load budget, and the format version a project needs (3 with native geometry, otherwise 2). |
| `modes` | The closed string modes (`XyZero` for `zr`, `ZZero` for `zm`, `CutDir` for `dir`): exact wire strings and the policy for unknown values; the stored strings stay as written. |
| `ids` | Shape id normalization on load and fresh ids. |
| `document` | The open project and its only edit boundary: typed batches, undo/redo, selection, versions, save state, syncs, the refresh of linked features ([editing](document.md#editing-and-saved-state)). |
| `commands/` | The named application commands that build typed batches for `Document` (`groups`: group, ungroup, copies, resizing and arrays of groups, and importing a drawing as one; `curves`: adding and editing native curve shapes (CV2a); `linked`: placing and changing linked features; `panel`: what the project panel's cards ask for; `regen`: an edit and what generated shapes follow it as one step, explicit regeneration, and staged plans committed only at their edit version; `fit_joints`: make a fitted set from selected shapes, find the selected one, fit it again with new settings, and the Fit joints tool's reopen pair `selected_fit_values` and `edit_fit_set`). |
| `generators` | Dependency-driven generators (Ext 5): the registry (`DynGenerator`, `REGISTRY`), typed `Dependency`s, the `DependencyIndex` that finds what an edit touched and orders it (cycles refused), and the all-or-nothing coordinator (`follow`, `Limits`). A set lives in the drawing or a Part (`SetScope`), owns its shapes and may own operations, its group and the relief; explicit runs carry settings checked against the generator's form (`Request`); fonts come from `Fonts`; `fingers`: finger joints cut again for a new stock thickness, in the set's own frame when it was turned or mirrored (`joints::refit`; the stock commands run it); `boxes`: a Box tool box made again from its record for a new thickness or new settings, each plate where it stands (`joints::frame::locate`; "Edit box" is `commands::regen::edit_box`); `text`: a text along a shape set again when that shape changes, and Edit text by words and font (`text::relay_group`); `relief`: the relief from shapes rebuilt on request from its saved recipe, out of date when its shapes changed (`stale`; export waits, `why::relief_out_of_date`). `fit_joints`: a fitted set fitted again from its drawn design for a new stock thickness, where the whole set stands (moved, turned or mirrored), detached when a member was changed since (found by the last shapes its record keeps; `memo` keeps the last detections and fits, `seed` starts a new set of fitted shapes from their drawing). Ordinary edit commands let the sets that read shapes follow in the same step (`follow_ordinary_edit`). `Document` knows no generator. |
| `history`, `fingerprint` | Undo/redo scopes (Drawing / Project / Both) and the inverse journal of typed changes; per-part fingerprints. |
| `changes` | What changed between two project states, in words: history step names and the comparison with the saved file. |
| `selection` | Selection units, group and ungroup, `SelItem` from an id. |
| `locks` | What a lock holds in place: the one rule for loose shapes, placed Parts and the shapes in them, and what Delete leaves. |
| `pick` | What is under a point of the drawing: the nearest visible outline over loose shapes and placed Parts (`edge`), the inside of what is selected (`target`), everything there (`stack`), stepping through it by unit (`next_in_stack`), what a selection box takes (`in_box`), and the group a click takes whole (`whole_group`). |
| `expand` | The one expansion of arrays, Parts and layer operations: `for_cutting` for everything that cuts, `for_display` for the canvas. |
| `shapes/` | Shape construction, queries and hit-testing, edits/transforms/tabs, operation defaults and membership (`add_operation`). |
| `arrays`, `parts` | Live grid arrays; groups (Parts) and their instances, transforms and in-place edit session (`parts::features`: what the Operations step does with their shapes; `parts::breaking`: taking groups apart). |
| `nesting` | Groups inside groups: composed placements, the bounds of an expansion, and repair of broken references. |
| `deps` | What deleting shapes or instances takes from each operation. |
| `workflow` | The three steps (Design, Operations, Preview) and what each allows. |
| `opkind` | Operation kinds and the settings table the operation card reads; `opkind::fields` maps every project-file key of an operation to its owner and setting (a new `OpParams` field needs a row there) and gives each setting its field kind (`Setting::field_kind`); `opkind::edit` reads and writes one setting as a checked `FieldValue`, with the card's follow-ups; `opkind::section` places each setting in one section of the operation inspector; `opkind::depth` says when the depth set goes too far below the stock. |
| `settings`, `tools` | Typed settings fields (`FieldKind`, `FieldSpec` with `When` conditions, `When::Own` for a value the tool's own controls set, validated `Values`); the shape tool registry (`ShapeTool`, `REGISTRY`, pure plans that `commands::tools::commit` writes; `improve`: a search that goes on to better plans, for Nest): `tools/` holds Combine, Align, Fillet and chamfer (`corners`), Offset, Clean up (`clean`), Nest, Finger joint (`fingers`), Fit joints (`fit_joints`: makes a fitted set with `PlanEdit::Group`; per-feature overrides by key in its `FEATURES` value; `found` is what the joints overlay and its window show) and Box (`boxes`), each with its own notes. |
| `opsettings` | An operation's settings as a cut uses them: `resolve(&OpParams, &OpTools, &OpEnv)` gives a `ResolvedOp` (effective values, the operation's custom feeds applied to its tool) or the `Diag`s why it cannot be cut. Built once per operation by `toolpath::input::resolve` into `PrepInput::op` (part of its `OpInput`); every strategy reads only it and the prepare key hashes it in place of the parameters and tools. |
| `multiop`, `op_presets` | Editing several operations at once, through `opkind::edit` with the limits every selected kind allows; operation presets. |
| `objects`, `why`, `number`, `workspace` | Object list names and rows; why an action is unavailable; arithmetic in number fields; per-project window layout. |
| `alignment` | Smart alignment guides while moving shapes. |

**Geometry and import**

| Module | Job |
|---|---|
| `clip` | Polygon booleans and offsets on integer points (`i_overlay`). |
| `curve` | Native line, circular arc and cubic Bézier contours in millimetres: validation, evaluation, split, reverse, transforms (arcs become bounded cubics under a non-uniform scale), bounds, length and area; node, handle, segment kind and closure edits (`curve::edit`); the node editor's queries and edits (`curve::nodes`: nearest point, smooth handles read from the geometry, node deletion, segment kinds at nodes, arc radius, CV2d); the points object snap offers (`curve::snap`: nodes, arc centres, midpoints at half length, quadrant points, CV2d); certified lowering to a polyline and once to the µm grid (`Contour::lower`, `Contour::from_kernel`); where curves meet (`curve::intersect`: `seg_crossings`, `Contour::crossings`, `Contour::self_crossings`: crossings, touches and shared stretches as parameters on both curves, within 1e-9 mm; no caller yet, [curves everywhere](../plans/all-curves.md) AC1a). Stored on a shape by `model::native` and edited through `commands::curves` (CV2a); `curve::pen` turns the nodes the Path tool places into the one contour its preview shows and it commits (CV2d) ([native curves](../plans/native-curves.md)). |
| `shapes::linked` | Saved linked features (Tile Fill, Linked Offset, Fillet and Inlay): resolving, refreshing after edits, refusing outdated ones at generation. `scope`: features in Parts. |
| `shapes::tile_fill` | Repeats a preset or custom master tile across a boundary minus keep-outs. |
| `shapes::LinkedOffset` | Resolves an inset or outset from the current drawing by stable source ID. |
| `arcs` | Fits runs of short cuts as arcs, on the numbers as the post writes them. |
| `outlines` | Outlines drawn twice: the same ones whatever their start and direction, and those almost on top of each other. The generator and `checks` share it. |
| `trim`, `cleanup` | Trim and Extend; Clean up for imported drawings. |
| `imports`, `imports::passes` | Add a core decoder and one `FORMATS` entry for a new drawing, pixel image or mesh. Registration order breaks probe ties within a suffix. The first matching extension determines the dialog family. `PASSES` inspects immutable drawings in order and returns findings with optional previews; the joints pass runs only up to `MAX_JOINT_SHAPES` closed shapes, because the import waits for it. |
| `svg`, `dxf`, `imports::pdf`, `bitmap`, `text`, `linetext`, `backdrop` | Importers, font outlines, single-line text, the picture behind the drawing. `text/`: `outline` sets a text in a font, `along` bends it round a circle or along a shape, `affine` finds the move it has had since, `relay` sets a group's text again. `dxf::native` and `svg::native` build native contours for the curve-keeping DXF and SVG imports (CV2b, CV2c; `imports::Options::keep_curves`, on by default since CV4b; the app's Preferences store `import_curves`) with `curve::Builder`; `dxf::join` joins DXF pieces along with the points. |
| `drawing_export` | Export of the 2D contours in millimetres. |
| `joints`, `nest`, `surface` | Dogbones, finger joints and box plates; nesting on the stock; the Surface tool. |
| `fit_joints` | Fit joints, ported from slotfit ([plan](../plans/fit-joints.md)): closed shapes as parts of straight and rigid (flattened arc) segments, gap and step measures, the design thickness estimate, and segment keys that survive a move, a quarter turn and a copy (J1); the detectors (finger edges, slots, tabs, notches, mortises) with roles, status, confidence and feature keys, and mates between parts: cross-laps, tab rows, finger edges (J2); adjustment to a target thickness, fit and anchors by edge moves, a joint as a whole or not at all, untouched points kept exactly (J3; `adjust`, `moves`). The generator that keeps a fitted set following the stock is `generators::fit_joints` (J4); the tool is `tools::fit_joints` (J5). |
| `reliefshapes` | A relief height map built from closed shapes. |

**Generation, posts and checks** ([CAM contracts](cam.md))

| Module | Job |
|---|---|
| `toolpath/` | Generation pipeline, strategies, cache and dressups ([code layout](cam.md#code-layout)). |
| `program` | The IR between the generator and the text (`Program`, `Event`). Defined in the `patio-verify` crate, re-exported here. |
| `post/` | Post engine (`engine/`: `fit` the arcs, `events` each event to its handler, `handlers` the script or template, `words` the words of a line), packages, built-in dialects, checks and property forms ([code layout](cam.md#code-layout), [authoring](../posts/authoring.md)). |
| `toolnum` | Tool numbers and length offsets from the machine's rack. |
| `toolswap` | The tools a project brings that the library does not have, what to suggest in their place, and replacing them in every operation (`commands::project::replace_tools`). |
| `moves`, `role`, `motion`, `sim` | The move record and which of its operation's tools cuts it (`ToolRole`), and which tool id fills each role by kind (`ToolRoles`, `OpParams::roles`); acceleration-aware timing; material-removal simulation. `Move`, `ToolRole` and the timing live in `patio-verify` (re-exported here); `ToolRoles` and `impl Machine { rates, motion }` stay in core. |
| `relief`, `photo`, `flute`, `rest`, `feeds` | 3D relief passes (`relief/`: `mesh` and `picture` make the height map, `field` the surface under a tool, `rough` and `finish` the passes); photo V-carve; Flute math, with the flipped paths and what keeps them with their shapes in `flute/flip.rs`; pocket rest machining; feeds and speeds. |
| `pieces`, `split` | Inlay plug pieces; splitting a program into files. |
| `replay`, `verify`, `crosscheck`, `summary` | The final text read back independently: 3D replay, safety and ATC checks, motion cross-check, summary. The readers live in `patio-verify` and share no code with `toolpath` or `post`; the core modules of these names are facades that add the app's language (`verify::atc_check`, `crosscheck::checker`), the project adapter (`replay::context_from_project`) and, for `summary`, the setup-sheet rows and header, which do use the generator's output. |
| `checks` | Ordered drawing and CAM checks. `CHECKS` binds each stable ID to a typed stage. Drawing receives the document, CAM limits and contact replay share the expanded cutting view. `checks::job` makes the one list of warnings about a finished job from them, the generator's notes of every program and the drawing: the workspace, the setup sheet and the command line's export say that list; `patio-gcode validate` makes its report from the checks and the notes itself (`inspect`). The verifier stays a separate reader. |
| `stale`, `gcodelink`, `path_cues` | Which operations an edit made stale; G-code line ↔ preview step; direction cues for the canvas. |
| `opstate` | One state per operation (Updating, Refused, Error, Warning, Nothing to cut, Not made, Not checked, Up to date), first match wins, from `OpSignals`: the stale set and findings of the toolpath on screen (matched to the current operations by id), the drawing findings and what generation reported. |

**Machines, setup and translation**

| Module | Job |
|---|---|
| `machines/` | Machine library, folder and `.patiomachine` storage, machine-manager decisions; pre-0.8 machines need reselection. |
| `grblsettings`, `sha256` | Grbl `$$` import; dependency-free hashing of post packages and big goldens. |
| `toollib`, `setup`, `sample`, `setupsheet` | Tool libraries; first-run setup; sample projects; the printable setup sheet. |
| `backup` | Export and import of the whole app setup (`.patiobackup`); [setup recovery](../user/recovery.md). |
| `persist`, `legacy` | Atomic writes and unreadable-config protection; PutiaCNC name translation ([compatibility](../legacy.md)). |
| `persistence/` | The one project loader, `load_project_with_report` (`load_project` without its notes), with `compat`, its rules for the project shapes of PutiaCNC (`compat::groups`: its groups), and `validate_and_normalize`, the current-format stage `Document::new` shares; the save adapter `save_to`/`to_wire` (name from the file stem, unused tools dropped) ([compatibility](../legacy.md), [persistence plan](../plans/persistence.md)). |
| `usage/` | Usage and performance recording without content: the `Event` type (names are `Code`s, `&'static str` from the source), the preallocated `Ring`, buckets, the frame histogram, the `Summary`, the JSON-lines form (`wire`), the journal's rotation rule and the bundle zip (`bundle`: write and a size-limited read); no clock, files or network ([usage plan](../plans/usage.md)). |
| `i18n`, `i18n_tools` | Translated UI text (G-code comments stay English: the replay reads them); translator tooling. |
| `inspect` | A project's contents and problems as one versioned JSON document, for `patio-gcode inspect` and `validate` ([contract](../reference/cli-json.md)). Reuses the generator's notes and `checks`; decides nothing itself. |
| `bin/` | The CLIs: `patio-gcode` (project in, G-code out; `--check-post`; `inspect` and `validate`) and `patio-i18n`. |

## GUI crate (`gui/src/`)

`main.rs` runs the window and frame loop; `app/` holds the shared state (`App`) and what changes it. The GUI draws and calls
core; it decides nothing that changes the project.

| Module | Job |
|---|---|
| `app/` | `App` and its tests; session, files, background generation, edits; `actions.rs` is the one action list (`ACTIONS`) for menus, palette and shortcuts; `part_edit.rs` the in-place group editor; `curve_edit.rs` the commits of node editing on native curves and the curve actions. |
| `scenes.rs`, `scenes/` | Every `PATIOCNC_*` start-up and screenshot variable (kept in step with [testing](../testing.md) by a test). |
| `scenes/showcase.rs` | Plays a script of clicks on the app for the project page's [pictures and videos](../screenshots.md#pictures-and-videos-of-the-project-page): `script.rs` the steps, `names.rs` finding a control by its name. |
| `canvas/` | The 2D drawing: `tools/` is the canvas tool registry (`TOOLS`: id, step rule, typed `CanvasEvent`s, `CanvasKey`s and hooks, for every tool; `SESSIONS` take the pointer first: tab placement, point editing, which on a native curve edits its nodes and handles in `tools/curve_nodes.rs`), `overlays/` is the overlay registry (`OVERLAYS` in paint order: id, layer, steps, visibility, View menu switch and paint over an immutable `OverlayFrame`: grid, clamps and clamp hits, badges, tabs, toolpath, check markers, joints, loose ends, Simplify dots, snap, rulers and the rest), `interact.rs` routes the frame to the tools and opens the selection's right-click menu, `render.rs` paints the canvas's own layers (stock, shapes, selection, what the tool is making) and calls the overlays between them, `hint.rs` gives the active tool's hint to the status bar (nothing is written over the drawing), plus snap, handles, tabs, nodes, rulers. |
| `panels/` | Menu, bottom bar, the status bar (`status.rs`: three fixed zones; the left and middle zones are filled after the views by `status::fill`), dialogs, the project sidebar and its operation cards (`project/cards/`, read from `opkind`, every row on `fields::row`: drawn in the sections of `opkind::section` with a heading each (`cards/sections.rs`): the main rows in `cards/rows.rs`, the rows behind Advanced options in `cards/advanced.rs`, custom feeds in `cards/feeds.rs`, the photo and relief cards in `cards/picture_relief.rs`; the header's state and mode badges in `opstate.rs`, from `App::op_states` in `app/doc_memos.rs`), stock and clamps, and Preview's Job summary (`summary.rs`). |
| `view3d.rs`, `viewcube.rs`, `zoomcard.rs` | The 3D preview and its cards. `view3d/cutter.rs`: the tool at the play position; `view3d/skip_tiles.rs`: the tile heights that let the stock shader skip open space; `view3d/run_line.rs`: the toolpath's lines without the points that cannot be seen; `view3d/play_mesh.rs`: the toolpath while it plays. `view3d/keep_out.rs`: the camera stays outside the stock. |
| `jobs.rs`, `memo.rs` | Background jobs that wake the UI; single-entry memo cache for derived UI state. |
| `usage.rs` | The usage recorder: `record` into a thread-local ring on the UI thread, the hooks' helpers (actions with their surface, clicks and drags by part of the window, crashes) and the end-of-frame state sampler; only the plan's choke points call it (`lints/usage.rs`). `usage/journal.rs`: the day files in `usage/` of the config folder, the install id and *Save bundle…* ([usage plan](../plans/usage.md)). |
| `usageui.rs` | Help → *Usage data*: the journal line by line, newest first (read on a job), *Save bundle…* and *Delete…*. |
| `preview.rs` | Ghost previews: a tool runs on a scratch copy and applying does exactly what was shown. |
| `toolhost.rs`, `fields.rs` | The host of every registered shape tool (`patiocnc_core::tools`): `toolhost/panel.rs` draws the open tool in the inspector's place, before every other subject, with Apply and Close pinned at its bottom, and gives the inspector back as it was; `toolhost/search.rs` runs a tool's search for a better plan on a worker thread, round by round; values, status line, notes, preview, Apply, picked points; the `extras`, `lead`, `face` and `reopen` adapters (Clean up's loose ends in `cleanup.rs`, Align's buttons in `align.rs`, the Box tool editing a selected box, Fit joints' summary, joints one by one and fitted-set editing in `fitjoints.rs`); the one renderer for settings forms and the one control per field kind (`fields::value`) that the operation cards and the multi-operation card draw too; `fields::row::Section` lays a group of form rows out by one calculation (labels beside or above, unit, reset, help) and `fields::number` sizes a numeric control to its text (`need_width`, `need_plain` for a speed or feed; `length` for a panel that places its own fields). |
| Tool windows | Tools with a window of their own are registered adapters in `app/tool_windows.rs` (`WINDOWS`, each with why it stays): `tile_fill`, `array`, `surface`, `reliefgen`. Not tools, by design: `text` and `editpoints` (canvas modes, step 4c), `trace`, `imagechoice`, `model3d` and `picrelief` (importers, step 6). |
| Managers | `toolmgr` (`toolmgr/`: `config` the config folder and the libraries file, `library` the library row and its actions, `list`, `form`), `machmgr`, `toolpick`, `posttab`, `racktab`, `testpost`, `postask`, `toolask` (the project's tools that are not in the library), `machimport`. |
| Panels and cues | `objlist` (the Layers and Objects lists), `histui`, `multiopui`, `startpt`, `layers`, `usedby`, `opdrag`, `presetui`, `hoverlink`, `cutcues`, `checkui` (the markers; `checkui/`: `gate` the question before an export, `counts` the header button and the counts elsewhere, `list` the Checks list, `follow` from a finding to its field), `osnap`, `dynin`, `commands`. |
| Files | `app/file_work` reads and writes every file a person chooses on a worker thread, saves to one path in order, and shows a card when the disk is slow. `app/import` binds catalogue filters, dispatch, placement and preview actions. `backup` (app setup export/import), `clipboard` (pasting artwork and pictures). |
| Questions | `delask`, `compareui`, `wsui`, `setup`, `tour`, `exportui`, `timeui`, `units`. |
| Shell | `icons`, `theme`, `widgets`, `csd`, `notices` (the message and the crash report over the top of the views), `frame` (which panels dock or open on demand, the overlay and its dismissal), `about`, `update`, `prefs`, `prefwin`, `recent` (which recent projects are gone, looked up on a worker), `shortcuts`, `msg`, `colorpick`, `display_dpi`, `wmstate`, `recovery` (crash recovery copies). |
| Tests only | `audit` (every dialog in every size and unit, machine-manager walk-through), `fuzz`, `perf`, `walkthrough`, `tips`, `gallery` (component gallery page). |
| `lints/` | Source lints run as tests: `app` (`App` architecture, no `.unwrap()`/`.expect()` outside tests), `colour` and `style` (from the theme), `disabled` (a greyed-out control says why), `writers` (who may write a project). |
