# Testing

## Automated

```
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

CI (`.github/workflows/ci.yml`) runs both on every push to `main` and every pull request.

- **Unit tests** sit next to the code they test, in both crates.
- **Golden tests** (`tests/golden.rs`): nine projects in `tests/data` are turned into G-code and compared with
  snapshots of this generator's own reviewed output (coordinates within 0.0011 mm, same lines, same time estimate).
  They catch unintended changes. After a change you meant to make, run `UPDATE_SNAPSHOTS=1 cargo test --test integration golden::`,
  read `git diff tests/data` by eye, and commit what you accept. Whether the G-code is *right* is the job of
  `verify_programs.rs`, which re-reads the text with an independent checker.
- **Golden matrix** (also `tests/golden.rs`, files in `tests/golden/`): every `examples/**/*.project.json` and every
  built-in sample, on a fixed machine, in every dialect, mm and inches, arcs off and on, as one file and split per tool,
  compared byte for byte with the notes, plus option cases for what that cross product never reaches (line numbers, the
  machine's start/end code, work offsets, pauses, pen drawing, rest machining, trochoidal loops, photo V-carve, plug
  pieces). `UPDATE_GOLDEN=1 cargo test --test integration golden::` rewrites them; see
  `tests/golden/README.md`. It pins the output of every built-in post: a change to the generator or a built-in that changes
  G-code shows here, and each changed file needs its reason in the commit.
- **Posts** (`src/post/tests/`, `src/post/template.rs`, `src/post/text.rs`, `src/arcs.rs`): the post engine and the
  built-in packages: each handler, word mode, number format, the motion group, `?` lines, filters and comment styles, every
  load error with its line, the render errors, a lint of every built-in (loads, renders `post::test_program` in mm and
  inches), and the TX-35 manifest in `examples/machines/tx35/post.toml`. The arc fitter is tested on its own (`src/arcs.rs`) and
  through the engine, which takes the fitter's position from the program's moves only, never from the text of a stop or a tool
  line (the golden case `arc-start-after-stop`); the tests read text into the fitter's items with `arcs::text`. To try a package by hand:
  `cargo run --bin patio-gcode -- --check-post path/to/post.toml` (or a machine folder, or `builtin:grbl`), see `docs/posts/authoring.md`.
- **Machines and the CLI** (`src/machines/`, `src/post/machine.rs`, `tests/post_exports.rs`, `tests/cli.rs`): current machine
  folders, `.patiomachine` import/export, package selection and properties, and the real CLI's output and failure behavior. Regressions
  cover multiline inline defaults (including commands hidden after a comment), invalid portable extensions (exit 1, no file), switching
  an installed local post to a built-in while retaining the same package files, and whole/split/plug exports with semicolon or no
  comments, line numbers and CRLF. Pre-0.8 machine settings require reselection. an old project (the two files from history in
  `tests/fixtures/old-project/`; its hand-made `air_cut_job` opens with no note) opens with the note and cannot export until a
  machine is chosen (in the core, `src/machines/`; in the app, `gui/src/machmgr.rs`; on the command line, `tests/cli.rs`), a config
  folder with only an old `machines.json` starts with the default machine and one note and leaves the file as it is, and an old post
  value (`""`, `"mach"`, `"grblhal"`, none) is refused with its name wherever a machine is read, imported or exported
  (`src/post/machine.rs`).
- **The TX-35 package** (`tests/tx35.rs`): `examples/machines/tx35` on `tests/data/tx35_two_tools.project.json`, as the file is
  written (CR LF), compared structurally with the VCarve files in `tests/data/tx35/vcarve/` (header, tool changes, footer line for line,
  the word style of every move, three allowed differences listed in the test; it prints both texts on any other difference); the safety
  rules after every `M06` (no work Z before the first `G43`, X/Y then Z alone, one `M5`, one spindle start, the park height); an earlier
  program with the five faults those rules were made for (`tests/fixtures/tx35-phase4a/`) refused by the checks; `patio-gcode` and `--check-post` on the folder; the golden
  `tests/golden/tx35/` is in `tests/golden.rs`. After a change to the package: `cargo test --test integration
  tx35::write_the_comparison_project -- --ignored` puts the new post into the comparison project's machine copy.
- **Independence** (`tests/independence.rs`): reads the source of `verify`, `replay`, `crosscheck` and `moves` and fails on any path into
  `crate::toolpath` or `crate::post` (a `use` line, an item of a `use crate::{…}` group, a path written out in the code, or a name the crate
  root re-exports from either), naming the file and line; comments and strings are not read as code.
- **Replay** (`tests/replay.rs`, `tests/common`): the G-code text is played back the way the 3D preview does it (steps with their line, arcs cut into short pieces, stops, waits, tools) and held to what the generator says: cutting length, time, end point, the passes and their lowest Z, the second tool, the levelling lap. Every random project goes through the same check.
- **Random projects** (`tests/random_projects.rs`): projects built from a seed (stock, tools, one to three operations
  of every kind including inlay, shapes with holes, a random machine) go through the generator and the independent
  checker, in mm and inches, with arcs on and off. A project must not panic, must pass the checker, must agree with the
  generator on cutting length and depth, must end at safe Z over X0 Y0, and must not cut below the stock without a note.
  20 seeds run with the normal tests; `cargo test --release --test integration random_projects:: -- --ignored --nocapture`
  runs 5000 (`COUNT=n` to change). A failure prints its seed and writes the project to the temp folder; `SEED=n` with
  the `one_seed` test (ignored) shows it in detail.
- **Step-down** (`tests/step_down.rs`): one profile (outside, inside, on the line, open or closed) or pocket (plain,
  adaptive, trochoidal) per seeded project, with ramps, helices, leads, tabs, corner relief, a finishing pass and arcs at
  random, in mm and inches. Its own small reader of the text holds every feed move to at most one pass depth (`passD`, or
  the tool's) below the deepest Z reached before it, nothing below the depth, and a flat cut at the depth. It sees Z only:
  a ramp that spirals down along a closed path is held to its per-move drop and its levelling lap. Two fixed cases pin the
  levels (6 mm in 2 mm passes; 5 mm in three even passes of 1.667 mm, not 2 + 2 + 1), and a hand-written program shows
  the check can fail. 40 seeds run with the normal tests; `COUNT=n cargo test --release --test integration step_down:: --
  --ignored --nocapture` runs more (2000 by default).
- **Feature tests** in `tests/`: `air.rs` (air cuts), `arcs.rs`, `bore.rs` (bored holes measured on the replayed G-code: size at the top and the bottom, flat floor, no core; arcs by post capability), `checks_*.rs` (the toolpath checks), `lead.rs`,
  `limits.rs`, `relief.rs`, `tabs.rs`.
- Frame time of the 3D preview (`gui/src/perf.rs`): opens the preview of a pocket of many circles (a lot of short moves), and times each frame of the window on the CPU (building the interface, drawing every move, advancing the cut simulation, and egui's tessellation; the GPU drawing of the wood is recorded but not run, so a slow graphics card is not measured) while the simulation catches up, when nothing moves, and while playing at 200x. In a release build it checks limits about four times what a laptop-class CPU measured: no frame over 400 ms while catching up (it works in slices so the window keeps answering), idle median under 150 ms, playing 95th percentile under 120 ms. A debug build runs a small project and checks nothing about time. `cargo test --release frame_times_for -- --ignored --nocapture` prints four sizes; `PERF_COUNT=1` also prints how many paths and points egui gets per frame. Measured, per frame, idle: 44,000 moves 3 ms, 142,000 moves 31 to 38 ms, 384,000 moves 64 ms, 771,000 moves 115 ms. The cost is the length of line drawn (every pass of every ring is drawn, though they overlap in the top view), not the number of moves: thinning points shorter than a few pixels took 384,000 moves down to 236,000 points and changed the frame time by nothing worth keeping, so it was left out.
- Hover help on labels and controls (`gui/src/tips.rs`): a label shows the same help as the control right after it on its row (`widgets::Tip::tip`, used wherever a control has help; a greyed-out control keeps its help too). Test builds log every label and every control with help; the tests draw the Machines window (holder off and on), the tool window for every tool shape, the operation card for every kind with its options open, and the array, corners, clean-up, offset, text and trace windows, then put the pointer over each label and each control in turn: the whole help text has to appear on both, never another control's, and not with the pointer in a corner. A label with a field that has no help shows none. The words painted next to a checkbox, and the Time correction and Line numbers labels of the Machines window, are checked by position. Small cases check that a label in an earlier frame, or on another row, is never paired, and that two pairs on one row keep their own help. With the pairing switched off 10 of the 12 tests fail. `TIPS_REPORT=1 cargo test --release tips -- --nocapture` lists, for each window, the labels that have no help; `TIPS_DUMP=1` lists every pair.
- Time by operation (`tests/timing.rs`, one test in `gui/src/app/mod.rs`): the parts (cutting and moving per operation, plus the spindle wait that is left over) add up to the estimate and the cutting parts to the cutting time, for every sample project; a spindle wait of 0 leaves nothing, a wait of 2 s leaves 2 s for each `G4`; with a plug piece the window's rows add up to the status bar total and the plug's operation has the piece's time. The window itself is the picture `dialog-time` in the screenshot sweep.
- Tool holder (`src/checks.rs`, `tests/hostile.rs`): the contact rule is one function used by both the warnings and the 3D preview (`clamp_contact`, `clamp_contact_seg`), tested on single positions (cutter, holder, exactly touching, no holder known), on a project where a tall clamp is beside the pocket and only a wide holder reaches it (and not with a narrow holder, a long stick-out, or no stick-out given), and with absurd holder and stick-out values (0, negative, 1e300, 1e-300). The 3D drawing itself (holder cylinder, red clamp and banner) is checked by the picture `3d-holder-hit` in the screenshot sweep (`tests/data/holder_clamp.json`), not by a test.
- Hostile values (`tests/hostile.rs`): takes the sample projects and replaces numbers anywhere in them (zero, negative, tiny, 1e9, 1e300, a string, null), as a damaged or hand-edited file could. Whatever loads must never panic, abort, hang (30 s) or write NaN/inf into the G-code or the times, and the same project must give the same program twice and after save and load. 150 cases run with `cargo test`; `COUNT=3000 SEED=1000 cargo test --release --test integration hostile:: -- --ignored` runs more (3000 take about 35 s). The first runs found: a C++ exception from Clipper that aborted the whole program for points beyond 4.6e18, a 24 GB allocation from a pass depth of 1e-9, a 11 GB cutter table for a 1000 km tool, an integer overflow in number rounding, and infinite times from a machine speed of 0; each is a plain test in the same file.
- Random actions (`gui/src/fuzz.rs`): random sequences of what a person does in the window (draw, delete, duplicate, offset, combine, group, array, corners, clean up, align, add and remove operations, change the stock, undo, redo, toolbar undo) with checks after every step: no selection, tab, group or operation reference left pointing at something that is gone; the toolpath still generates with finite numbers; a frame of the whole window draws without a panic and without egui reporting two widgets with one ID; and undoing every step gives back the first project, redoing the same number gives back the last. A failing sequence is shrunk to the few steps needed. `cargo test fuzz` runs 6; `COUNT=500 SEED=1 cargo test --release fuzz -- --ignored` runs more (500 take about 2 minutes; a project that takes over 5 s to generate prints a `SLOW` line, and with `FUZZ_DUMP=/some/folder` also saves it there; this is how the 83-second offset below was found). It found: Clipper's offset taking 83 s on 19,000 points from many overlapping copies (the offset now cleans its input when it is big: 1 s), the union of the shapes of an operation taking 40 s on 134,000 points (156 overlapping shapes; it is now cleaned first when big, about 9 s, and a Drill operation, which works from the shapes' centres, no longer computes it at all; no test file for this one, it is 1.9 MB), Edit > Redo bringing a shape back into an operation that had been removed, and the toolbar undo taking back a whole step that changed both drawing and project (a later menu undo then put the removed operation back).
- Dialog audit (`gui/src/audit.rs`): draws 57 windows and states (the machine manager's are listed below; About, Array and circle, Box and dog-bones, Combine, Clean up, Corners, Export, Fingers, Machines, Offset, Shortcuts, Time, Tool library, the ready-made library over it, Import bitmap, Import 3D model, Check for updates in every state (up to date, a release with and without a download, downloading, installed, failed), the unsaved-changes prompt (also with a very long file name), Setup steps 1-5, Text, Warnings) in mm and inches at 1500×1000 and 1354×640 and checks: the title bar's close button sits at the right edge of the window, the window is fully on screen, no text is cut off or runs to the window edge, no two texts overlap, and fields of the same size in rows near each other (up to 70 points apart) have their left and right edges within 0.75 points of each other or more than 40 apart (a column drawn a few points off, like the unit column of the Setup assistant; the Shortcuts window is skipped, its key caps are not columns). With the old header bug put back the Box window fails in both units, and with the old unit-column bug put back the Setup assistant's second step does. The unsaved-changes prompt has no header, so only the on-screen, cut-off and overlap checks apply to it. Not covered: the windows that open on a file chosen in the system dialog.
- **Machine manager, tool rack, G-code link**: the core decides and is tested in `src/post/props.rs` (the one check of a property
  value the form and the export share, a field read in the app's units, the values kept when the post changes, the form's order),
  `src/post/describe.rs` (the capabilities in one line for the five built-ins and the TX-35, the export window's warnings),
  `src/post/check.rs` (Test post and `--check-post` are one function, `check_machine`), `src/toolnum.rs` (`rack_problems`, the rule
  `resolve` refuses by), `src/machines/manager.rs` (`tests_4c`: the safe Z of a machine loaded without one, Customise and its question, Reload,
  `post_issues`, `post_difference` and keeping the project's post, the import preview and replacing a machine) and `src/gcodelink.rs` (the
  source map after the summary, a split and a plug piece, numbered, and the line ↔ step link on the TX-35 program). In the app:
  `gui/src/machmgr.rs` (the question and its answers, keeping the project's post, the safe Z, the rack and the post tab reaching the project)
  and `gui/src/walkthrough.rs`: the walk-through a user would make, driving the `App` (import `examples/machines/tx35` from its
  `.patiomachine`, set the rack from the library, type `park_z`, open Test post, export `tests/data/tx35_two_tools.project.json`) and the
  file compared byte for byte (CR LF) with what `patio-gcode --machine <the installed folder>` writes (it builds `patio-gcode` when it is
  not there yet). The dialog audit draws the Post tab (GRBL with settings, the TX-35, a post that does not load, Customise's question), Test
  post (TX-35 and broken), the Tool rack tab (empty, the TX-35's, a slot twice and slot 0), the installed-post question, the export window
  of the TX-35 project and the import window (new and replacing); `tips.rs` checks the Post tab of GRBL and the TX-35, the Tool rack tab
  and the tool manager's slot row. Those tests keep the machines they add in memory (`Store::none()`), so they never write the machine
  folders the other tests of the process share.
- **Names, history, intent and feedback**: the core decides and is tested in `src/objects.rs`,
  `src/changes.rs` (step names, the diff behind the History preview and the comparison, shape alignment), `src/history.rs` (labels to redo and
  back), `src/multiop.rs`, `src/why.rs`, `src/workspace.rs`, `src/op_presets.rs` (match, reapply, update), `src/deps.rs`, `src/stale.rs`, and
  `tests/start_points.rs` (a profile enters beside its start point in both directions, the same cutting length, the independent reader finds
  nothing wrong). In the app: `gui/src/objlist.rs`, `histui.rs`, `multiopui.rs`, `startpt.rs`, `wsui.rs`, `delask.rs`, `compareui.rs`, and
  `lints/disabled.rs`, which reads the window code and fails on any `add_enabled` without `on_disabled_hover_text`, any `add_enabled_ui` without
  `widgets::why_ui` (egui never shows a disabled tip on a block), and any menu item or icon button that can be greyed out without a reason.
  Screenshot switches: `PATIOCNC_SHOW_HISTORY` (`=demo`), `PATIOCNC_HISTORY_HOVER=n`, `PATIOCNC_DEMO_EDITS`, `PATIOCNC_OP_SEL=1,2`,
  `PATIOCNC_DELETE_ASK`, `PATIOCNC_STALE_DEMO=k`, `PATIOCNC_SHOW_COMPARE`.
- **GUI tests** (`gui/src`) build an `App` without a window and drive it: undo scopes, groups, operations keeping
  their settings, the background generator.

Anything that decides something should be testable without a window. See [architecture](architecture/README.md).

## Looking at the window without a screen

`scripts/shot.sh` starts a virtual screen (once), opens the app in a given state in a throwaway config folder, waits,
takes the picture and closes the app. If the app dies first, or the whole screen is one colour, it exits 1, writes
no picture and prints the app's last output. It needs `xvfb` and `imagemagick`, and a built `patiocnc`
(`cargo build -p patiocnc-gui`).

```
scripts/shot.sh -o 2d.png tests/data/outside_holes.project.json
scripts/shot.sh -t dark -e PATIOCNC_STEP=export -e PATIOCNC_PLAY=0.6 -c 396,44,1084,300 -o 3d.png my.project.json
scripts/shot.sh -w 1354x800 -e PATIOCNC_SHOW_OFFSET=1 -o smallest.png my.project.json
scripts/shot.sh -h          # all the options
```

`-c X,Y,W,H` keeps one part of the screen (the canvas starts at x = 394, below the tab strip at y = 44); `-e` sets the
variables below, and can be repeated. The same variables work when you start the program by hand:
`PATIOCNC_WIN=1920x985 PATIOCNC_THEME=dark cargo run -p patiocnc-gui -- project.json`.

| Variable | Effect |
|---|---|
| `PATIOCNC_CONFIG_DIR` | Where preferences and libraries are read and written. `shot.sh` uses a throwaway folder; set it in the environment (not with `-e`) to start from a prepared one, e.g. with `machines/tx35` copied from `examples/machines/tx35` (a folder of its own per picture: the app saves its preferences there, the right panel's tab included). |
| `PATIOCNC_WIN=WxH` | Window size (the smallest allowed is about 1354 wide). |
| `PATIOCNC_THEME=light\|dark` | Overrides the desktop theme. |
| `PATIOCNC_COLOURS=patiocnc\|desktop`, `PATIOCNC_FONTS=bundled\|desktop` | Overrides Preferences → Colours and *Use desktop fonts* (the PatioCNC palette or the desktop's accent on grey; Inter and IBM Plex Mono or the desktop's fonts). |
| `PATIOCNC_COMPONENT_GALLERY=1` | Covers the window with the component gallery (`gui/src/gallery.rs`, development only): every shared control in each state, the type and colour roles and the semantic variants, in the current theme. |
| `PATIOCNC_FONT_SIZE=px` | Overrides the desktop's UI font size, in logical pixels (the default is 14.7; try 18 or 22 for large text). |
| `PATIOCNC_LANG=code` | Overrides the UI language (`en`, `it`, `pseudo`, …). |
| `PATIOCNC_UNITS=in\|mm`, `PATIOCNC_FRACTIONS=1\|0` | Overrides display units and fractional inches. |
| `PATIOCNC_STEP=design\|operations\|export` | The step of the workflow (`export` shows the 3D preview). `PATIOCNC_OPS_SPLIT` opens `Operations` with the 2D + 3D split. |
| `PATIOCNC_PLAY=0..1` (or `-n`: at the n-th stop for the operator), `PATIOCNC_SPEED=n`, `PATIOCNC_T_FILE=path` | Playback position, speed index, or a file whose number sets the time. |
| `PATIOCNC_PART=n`, `PATIOCNC_GCODE_PART=n` | The 3D view or the G-code tab shows plug piece n (1 = the first; 0 = the main stock). |
| `PATIOCNC_ZOOM=f` | Scales the 3D camera distance. |
| `PATIOCNC_PANEL=left\|right` | Opens the requested panel in the chosen step, over the drawing when it cannot dock. |
| `PATIOCNC_HIDE=left,right,machine,toolpaths,step` | Hides the side panels, the machine area outline, the toolpath lines, or the highlight of the step the 3D preview is at (any mix). |
| `PATIOCNC_OBJ_QUERY=text` | Sets the initial search query in the Objects panel. |
| `PATIOCNC_SELECT=1,4,7` / `PATIOCNC_SELECT_ALL` / `PATIOCNC_SELECT_ONE` | Selects shapes by index (no expansion to their group), all shapes, or only shape 0. |
| `PATIOCNC_EDIT_PART=1` | Opens the first placed Part instance in the Part editor (Design): the edit bar, the Part's shapes and the rest of the drawing dimmed. |
| `PATIOCNC_FEATURE=id` | Selects the Part shape with that id in Operations: the feature lit on every instance, its start marker on the first, and "Part feature · N instances" in the status bar. |
| `PATIOCNC_CTX_MENU=x,y` | Opens the canvas right-click menu at window position `(x, y)` (for screenshots). |
| `PATIOCNC_SHOW_*` (`ABOUT`, `ALIGN`, `ARRAY`, `CHECKS`, `CLEAN`, `COMBINE`, `CONFIRM`, `CORNERS`, `CRASH`, `ERR`, `EXPORT`, `FITJOINTS`, `MACHINES`, `NEST`, `OFFSET`, `PHOTO=picture`, `PICCHOICE=picture`, `PREFS`, `RELIEFGEN`, `SHORTCUTS`, `TEXT`, `TIME`, `TOOLS`, `TOUR=n`, `UPDATE`, `USAGE`) | Opens that dialog, banner, tour step, or popover (`PATIOCNC_ALIGN` opens Align without changing the selection; `PATIOCNC_ARRAY_PATH=i` puts Array into along-path mode on shape `i`). |
| `PATIOCNC_SPEED_UNIT=n` | The speed unit of the tool library window (and of the custom feeds block), with the lengths view it belongs to (0-2 mm, 3-5 inches): 0 mm/min, 1 mm/s, 2 m/min, 3 in/min, 4 in/s, 5 ft/min. |
| `PATIOCNC_TAB_GCODE`, `PATIOCNC_TAB_NOTES`, `PATIOCNC_COLLAPSE=1,2` | The tab of `Export`'s panel (opens `Export` unless `PATIOCNC_STEP` says otherwise); folds operations by number. |
| `PATIOCNC_IMPORT2=file`, `PATIOCNC_TRACE_MODE=outline\|centre` | Opens a bitmap in the Import picture dialog; with the second, straight in the Import bitmap (trace) dialog, tracing outlines or centre lines. |
| `PATIOCNC_OP=n` | Operation n (by position) is active with its shapes selected; all the others are folded. |
| `PATIOCNC_NODE_EDIT=i`, `PATIOCNC_TAB_EDIT`, `PATIOCNC_ROTATE` | Starts point editing, tab placing or rotate mode. |
| `PATIOCNC_TAB_EDIT=1` | The first operation gets manual tabs and is in tab placement (shows the Done button). |
| `PATIOCNC_EXPORT_SPLIT=tool\|operation` | The split chosen in the export window (use with `PATIOCNC_SHOW_EXPORT`). |
| `PATIOCNC_DESELECT` | Nothing is selected, after the `PATIOCNC_SHOW_*` tool windows are opened (to see their empty state). |
| `PATIOCNC_SHOW_ERR[=warning|info]` | Shows a sample message in the banner: an error by default, or a warning or information. |
| `PATIOCNC_DROPUP=snap_menu\|guides_menu` | Opens that drop-up menu of the bottom bar. |
| `PATIOCNC_APPLY_NOTHING=array\|combine\|corners` | Opens that tool on a case where Apply changes nothing and presses Apply once, to see where its message goes. |
| `PATIOCNC_TEXT_FONT=label` (with `PATIOCNC_SHOW_TEXT`: picks the font, e.g. `Single line · Roman`), `PATIOCNC_TEXT_SHAPE=inside\|outside` (with `PATIOCNC_TEXT_DEG=deg`, `PATIOCNC_TEXT_IN`, `PATIOCNC_TEXT_PLACE`: text on a shape), `PATIOCNC_PLACE_TEXT=..` (with `PATIOCNC_PLACE_AT=x,y`), `PATIOCNC_EDIT_TEXT` (with `PATIOCNC_EDIT_SIZE=mm`: the height changes as editing starts, so the preview differs from the text and the faded original shows), `PATIOCNC_FONT_LIST[=text]` (the font list stays open), `PATIOCNC_POLYGON=ring\|point`, `PATIOCNC_MEASURE=x1,y1,x2,y2` (a finished measurement), `PATIOCNC_LINE=x1,y1,x2,y2,x3,y3` (a line of three points, not ended), `PATIOCNC_DYN=..`, `PATIOCNC_IMPORT2=file`, `PATIOCNC_RELIEF`, `PATIOCNC_TOOL_QUERY=..`, `PATIOCNC_TOOL_SEL=text` (selects the first tool of the current library whose name contains it) | Sets up a tool mid-use. |
| `PATIOCNC_CHECK_SHOW=n`, `PATIOCNC_DEBUG_CHECKS` | Shows check result `n` in the 3D view; prints a summary of the checks. |
| `PATIOCNC_MACH_TAB=machine\|post\|rack` | The machine manager's tab (with `PATIOCNC_SHOW_MACHINES`). |
| `PATIOCNC_MACH_SEL=text` | The machine manager shows the first machine whose name contains it (e.g. `tx35`). |
| `PATIOCNC_TEST_POST` | Opens the machine manager on the Post tab with the Test post window of the selected machine. |
| `PATIOCNC_IMPORT_MACHINE=file.patiomachine` | Opens the import window (File → Import machine…) for that file. |
| `PATIOCNC_SHOW_SETUP_IMPORT=file.patiobackup` | Opens the import window (File → Import app setup…) for that setup backup. |
| `PATIOCNC_GCODE_LINE=n` | Line n of the G-code tab (1 = the first) is clicked once the program is there: the 3D preview goes to its step and draws it (amber). |
| `PATIOCNC_TOOL_SEL=id:<tool id>` | Selects that tool in the tool library window, also a tool the project opened brings (e.g. `id:tx35-6mm-flat`). |
| `PATIOCNC_PRINT_VERSION_INFO` | Prints the "Copy system info" text and carries on. |
| `PATIOCNC_UPDATE_URL` | Where the update check looks (point it at a local file to test). |

### Sweeping every state, size and theme

`scripts/shot-sweep.py` takes a picture of each state (an empty project, Design with and without a selection, rotation, History, folded operations, tabs, the 3D
preview in three moments, the G-code and Notes tabs, the banners, every dialog, the machine manager's Post and Tool rack tabs, Test post,
the import window, a TX-35 G-code line with its step, hidden panels) at 1354x640 and at
1500x900, in the light theme (`--full`: also 1920x985 and the dark theme, about 15 minutes), and checks each picture by itself: the
window is drawn, the panels and the canvas are not empty, nothing is drawn outside the window, and egui's red duplicate-ID marker is
not on screen. It also compares every picture with the baseline of an earlier run (`shot-sweep/baseline`, not in git) and lists the ones
where more than 0.3 % of the pixels changed, with a before | after | changes picture in `shot-sweep/diff/`. Run it with `--update` when
the program looks the way you want, and again after a change to the layout: only what moved shows up. The status bar is left out of the
comparison (it shows the pointer position). A difference is where to look, not a failure; a layout that looks wrong in a way the checks
cannot see still needs your eyes.

Run `scripts/shot-sweep.py --narrow` for tiled windows at 960×640 and 680×640. Add `--full` for both themes.
The narrow sweep opens each Operations panel and shows both Job setup and a single shape in Design. At 960 points the inspector docks first. At 680 points both panels open over the drawing. Check dismissal separately. In Operations open the project panel at 960, press Esc and check that the
operation settings stay visible. At 680 open each panel in turn, then click outside. Check that the drawing
selection stays put and that Checks and Export are reachable in every step.

Things to know:
- Shift and Ctrl clicks are hard to send through Xvfb, so use `PATIOCNC_SELECT` instead.
- The toolpath checks need up to a minute on a big project before their markers appear.
- Anything that needs a real GPU, a trackpad (pinch-zoom) or macOS cursors cannot be tested this way.

The `Screenshots` workflow (started by hand from the Actions tab) does the same on Linux, macOS and Windows.

`tests/verify_programs.rs` reads the generated G-code back with `verify::trace` (see `crates/patio-verify/src/verify.rs`) for every sample project in many variants and fails on any warning or when the cutting length or depth read from the text differs from the generator's own figures. Add a variant there when a new option changes the text.

## Before a release

1. Open a real project, generate the G-code, and look at the 3D preview from start to finish.
2. Cut something small with every operation type that changed since the last release, on the real machine.
3. For anything near clamps or tool changes, check the first move of each operation in a sender with the spindle off.

## Trying the pauses (`M0`) on a real machine

`tests/data/hardware_m0_aircut.project.json` (made by `cargo run --release --example m0check -- <out.json>`, checked by `tests/hardware_m0.rs`) is a small project for the first time a program with pauses runs on a real machine. Stock 100 x 80 x 12 mm, zero at the lower-left corner, top surface. Every operation is an air cut: it is lifted 10 mm, so its lowest cutting move stays 7 mm above the stock's top and nothing is cut and a crash is not possible as long as Z0 is set to the stock top or higher. About 2.6 minutes.

1. Operation 1, the small tool (1/8"): a rectangle outside. Then a **Pause afterwards**: `M5`, then `M0 ; TEST 1: spindle off, tool up. Press Resume`.
2. Operation 2, the same tool: a circular pocket. Starts again after the pause.
3. Operation 3, the 6 mm tool: a rectangle outside. Before it, the **tool change**: `M5`, then `M0 ; Change tool to 6 mm, then touch off Z0 and resume`.

On the machine (gSender): load the file, set X0 Y0 at the lower-left corner and Z0 at the top of the stock (or a few cm above it; then it is still an air cut), start. What to look at:
- At each `M0` the spindle stops, the tool is up (Z at the safe height plus the 10 mm of air), and gSender shows the message (it reads the `;` comment) and waits.
- Resume continues without a jump: the spindle starts, waits 2 s (`G4 P2`) and the next operation begins with a rapid at height, not a plunge.
- The first line of the file (the summary comments) is ignored.
- With the 6 mm tool nothing changes in how it behaves; touching Z0 again is the reminder only.
Write down what a pause looks like in your sender (does it show the message, does it ask for confirmation, does Resume need a second press) so the wording can be adjusted.

## Trying the pen on a real machine

`tests/data/hardware_pen_test.project.json` (made by `cargo run --release --example pencheck -- <out.json>`, checked by `tests/draw.rs`) draws a rectangle, a circle and a zigzag line with a 0.5 mm pen, twice:

1. Operation 1 is an **air run**: the pen travels 10 mm above where the paper will be. Then a pause (`M0 ; TEST 1 done in the air. Put paper under the pen, set Z0 on it. Resume`).
2. Operation 2 draws the same shapes for real: pen down at Z0, up 2 mm between strokes.

On the machine: put no paper under the pen for the first run, start, and watch that the pen lifts and lowers by Z alone and never touches anything. At the pause put the paper (about 100 x 80 mm) under the pen and set Z0 on its surface (a spring-loaded holder: set it so the spring is just compressed), then resume. If the line is faint or the pen skips, set "Pen down" to 0.5 to 1 mm; if it drags between strokes, raise "Pen up".

## Setup assistant

`PATIOCNC_SHOW_SAMPLE[=box]` loads a sample project (with `PATIOCNC_STEP=export`, `PATIOCNC_AIR`, `PATIOCNC_NO_PATHS`). `PATIOCNC_SHOW_SURFACE` opens the Surface window; `=add` adds the surfacing to the project. `PATIOCNC_SHOW_REST` makes a pocket with a 6 mm cutter and a 2 mm Corners cutter (`=narrow`: a 4 mm wide pocket with no Corners cutter, for the no-toolpath message). `PATIOCNC_SHOW_FINGERS=1` opens the Finger joint window with every shape selected. `PATIOCNC_SHOW_NEST=1` opens the Nest window (with `PATIOCNC_SELECT_ALL` to nest every shape). `PATIOCNC_SHOW_BOX=1` opens the Box window (`=dogbone` with the dogbone options on).

`PATIOCNC_SHOW_SETUP=1` opens the assistant as on a first run (`=again` as when run from the Help menu), `PATIOCNC_SETUP_STEP=n` starts at step n (0–3), `PATIOCNC_SETUP_INCHES=1` with inches chosen, `PATIOCNC_SETUP_PICK=n` with the n-th machine of the catalogue picked. `PATIOCNC_SKIP_SETUP=1` keeps it from opening on a fresh config folder; `scripts/shot.sh` sets it by default.

- Quick tour: Help → Quick tour; each of the 8 steps highlights the named area and the card stays on screen. Also try "Start with a quick tour" on the last setup page.

- Try a sample: Generate → Sample projects → Name plate, Finger-joint box and 3D relief, in mm and in inches, with a small and a large machine: it fits the stock, the Notes tab explains it, the toolpath generates. `PATIOCNC_SHOW_SAMPLE=1` loads it at start.

- Setup sheet: File → Setup sheet… on a project with two tools, a pause, an air cut and an inlay with a separate plug piece; open the page and print preview it (A4 and Letter): it should fit on one or two pages, with no table cut off. Try it in mm and in inches. Unit tests (`src/setupsheet.rs`) check the sections, the escaping of names and notes, inch units, and the air-cut and pause rows.

## Drawing and workspace regression walkthrough

After `cargo test --workspace`, build the GUI. Start at 1354×640 with an empty project.
Open Draw, Import and Sample projects in turn. Press Esc to dismiss each menu.
Choose Rectangle from Draw. The entry actions should disappear, the column should highlight Rectangle
and its corner radius should be accessible above the drawing. Drag on the stock, press V and select the rectangle.
Compare the inspector and handles with the selection count. Narrow the window to 680, open the context
overflow and try the remaining actions. Check that Fit and the zoom menu stay on the same row.
Edit points with N, leave with Esc, then check Edit → History… → Drawing and global Ctrl+Z separately.

Open `tests/data/two_ops_toolchange.project.json` for the rest of the walkthrough.

1. Drag a rectangle or ellipse while holding Alt: the start stays at its centre. Add Shift for a square/circle. Release in each drag direction and compare the finished shape with its preview.
2. In Preferences, set Length step to `0.1`. Click a length field's small up/down arrows; it changes by exactly 0.1 mm. Dragging or scrolling over the number must not change it. Click the number to type, and check Tab/Shift+Tab.
3. Select a shape and press Ctrl+D. The copy has identical X/Y/W/H and is the only selection. Coincident closed copies must keep the original toolpath (including holes), without repeated cuts. Drag it away or nudge it; the original stays in place.
4. Collapse and reopen Project, Machine, Stock, Clamps, Layers and Imported/Text. Restart and check that the collapsed state remains.
5. In 2D + 3D, switch between Side by side and Stacked; resize each divider and use both views.
6. Drag a selection box from left to right: only enclosed shapes are selected. Reverse the drag: touching shapes are selected, with a dashed green box. Check a diagonal line and a circle where the box overlaps only an empty corner of its bounding box.
7. Click the lock beside selection X/Y/W/H. Increase W and then H; the other dimension must follow proportionally. Unlock and verify independent editing.
8. In an operation's Edit shapes menu, select its shapes, Shift-click to adjust the selection, and try Add selected shapes, Remove selected shapes and Replace with selection. Adding keeps all existing links; Remove/Replace affect only the chosen operation. Undo each change.
9. Leave Display DPI on Auto and check that Preferences shows a detected monitor DPI, or explicitly reports a system estimate if physical dimensions are unavailable. Move the window between monitors and check that the automatic value follows the active monitor. Choose 100% from the 2D zoom menu and compare a known length with a physical ruler; manually adjust DPI only to calibrate inaccurate display metadata. Toggling the machine work area or changing the bed size must not change the meaning of 100%. Fit still frames the bed.
10. With enough operations to scroll, move a lower operation up/down. Its header must scroll into view at its new position.
11. Inspect the faded toolpaths against the solid design outlines. Change Toolpath opacity in Preferences and toggle Toolpaths off/on.
12. Save As to a `.patio` file, close and reopen it. Check shapes, operations and dimensions. Open `.project.json` files and the `.putia` and `.putiacnc` files of PutiaCNC as well.

## Precision editing and recovery walkthrough

1. Select a rectangle; choose the centre and each corner in the nine-point reference picker beside X/Y/W/H. Resize using W/H and check the chosen reference stays fixed. Change X/Y and check they locate that reference.
2. Duplicate a shape in place, then Alt-click its edge repeatedly. Selection cycles through overlapping objects, including rapid clicks, while grouped objects stay together. Ctrl-click is an alternative on desktops that reserve Alt-click for moving windows. Drag the selected copy away.
3. Set separate length, angle, feed and spindle steps in Preferences. Click arrows and press Up/Down in focused fields; Shift multiplies the step by ten. Check mm/inches and per-minute/per-second feed displays.
4. Type `(80-2*6)/3` into a dimension and commit it. Check typed units such as `(25+6) cm`, and invalid `1/0` leaves the value unchanged. Existing mixed fractions such as `1-3/16` retain their meaning; use parentheses for subtraction when ambiguous.
5. Give each operation a name; collapse it and check name, tool, depth and estimated time. Rename, undo and save/reopen; G-code remains unchanged.
6. In the combined view, Solo an operation: unrelated 2D geometry fades and unrelated 3D paths disappear. Exit Solo and verify previous visibility returns. Membership, export and time totals stay unchanged.
7. Leave automatic recovery enabled, modify a disposable project, and allow its interval to pass. Restart after a simulated crash: restore the offered recovery copy, which opens unsaved with no save target. Save it deliberately. Confirm the original file was untouched, active windows are excluded, Later retains copies, and successful Save/discard clears the corresponding recovery. Temporary/incomplete files must never be offered.

## Shared geometry across operations

1. Draw one outline, select it and add Pocket, then Profile. The drawing still contains one outline. Both cards show a shared-shape note and the drawing badge lists both operation numbers.
2. Change W/H or move a node once: both toolpaths update. Give the operations different depths/tools and check those settings remain independent. Solo each operation and check the shared outline stays visible.
3. In Edit shapes…, Remove selected shapes from one operation; the other still cuts it. Add it back. Replace with selection affects only that operation. Undo/redo each change.
4. Delete an operation: its geometry stays and other links remain. Delete the outline: it disappears from every operation; undo restores all links. Duplicate/array copies retain all links.
5. Place different manual tabs in two profiles using the same outline. Move/scale it and verify both sets follow their anchors independently. Remove membership from only one profile and check only its anchors are removed.
6. Save a `.patio` project and reopen it. Export per operation and per tool; each file must cut only its intended operation. Reorder the operations and repeat. Original single-operation JSON files keep their original toolpaths.

The file's legacy `op` value remains a number for zero/one operation and becomes an array of operation IDs for shared geometry. Geometry is stored once; operation references use stable IDs, independent of list order.
