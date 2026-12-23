# Looking at the window without a screen

Moved out of [testing](testing.md) to keep it under the size limit.

`scripts/shot.sh` starts a virtual screen (once), opens the app in a given state in a throwaway config folder, waits,
takes the picture and closes the app. If the app dies first, or the whole screen is one colour, it exits 1, writes
no picture and prints the app's last output. It needs `xvfb` and `imagemagick`, and a built `patiocnc`
(`cargo build -p patiocnc-gui`).

```
scripts/shot.sh -o 2d.png tests/data/outside_holes.project.json
scripts/shot.sh -t dark -e PATIOCNC_STEP=export -e PATIOCNC_PLAY=0.6 -c 396,44,1084,300 -o 3d.png my.project.json
scripts/shot.sh -w 680x360 -e PATIOCNC_SHOW_OFFSET=1 -o smallest.png my.project.json
scripts/shot.sh -h          # all the options
```

`-c X,Y,W,H` keeps one part of the screen (the canvas starts at x = 394, below the tab strip at y = 44); `-e` sets the
variables below, and can be repeated. The same variables work when you start the program by hand:
`PATIOCNC_WIN=1920x985 PATIOCNC_THEME=dark cargo run -p patiocnc-gui -- project.json`.

| Variable | Effect |
|---|---|
| `PATIOCNC_CONFIG_DIR` | Where preferences and libraries are read and written. `shot.sh` uses a throwaway folder; set it in the environment (not with `-e`) to start from a prepared one, e.g. with `machines/tx35` copied from `examples/machines/tx35` (a folder of its own per picture: the app saves its preferences there, the right panel's tab included). |
| `PATIOCNC_WIN=WxH` | Window size in points. The minimum is 680 × 360. |
| `PATIOCNC_THEME=light\|dark` | Overrides the desktop theme. |
| `PATIOCNC_COLOURS=patiocnc\|desktop`, `PATIOCNC_FONTS=bundled\|desktop` | Overrides Preferences → Colours and *Use desktop fonts* (the PatioCNC palette or the desktop's accent on grey; Inter and IBM Plex Mono or the desktop's fonts). |
| `PATIOCNC_COMPONENT_GALLERY=1` | Covers the window with the component gallery (`gui/src/gallery.rs`, development only): every shared control in each state, the type and colour roles and the semantic variants, in the current theme. |
| `PATIOCNC_FONT_SIZE=px` | Overrides the desktop's UI font size, in logical pixels (the default is 14.7; try 18 or 22 for large text). |
| `PATIOCNC_LANG=code` | Overrides the UI language (`en`, `it`, `pseudo`, …). |
| `PATIOCNC_UNITS=in\|mm`, `PATIOCNC_FRACTIONS=1\|0` | Overrides display units and fractional inches. |
| `PATIOCNC_STEP=design\|operations\|export` | The step of the workflow (`export` shows the 3D preview). `PATIOCNC_OPS_SPLIT` opens `Operations` with the 2D + 3D split. |
| `PATIOCNC_PLAY=0..1` (or `-n`: at the n-th stop for the operator), `PATIOCNC_SPEED=n` | Playback position, speed index. |
| `PATIOCNC_SHOWCASE=script.json`, `PATIOCNC_SHOWCASE_OUT=folder` | Plays a [script of clicks](#pictures-and-videos-of-the-project-page) and leaves its pictures, frames and captions in the folder; the app ends when the script does. |
| `PATIOCNC_PART=n`, `PATIOCNC_GCODE_PART=n` | The 3D view or the G-code tab shows program n of a project with several sheets (0 = the first that is cut). |
| `PATIOCNC_ZOOM=f` | Scales the 3D camera distance. |
| `PATIOCNC_PANEL=left\|right` | Opens the requested panel in the chosen step, over the drawing when it cannot dock. |
| `PATIOCNC_HIDE=left,right,machine,toolpaths,step,checks` | Hides the side panels, the machine area outline, the toolpath lines, the highlight of the step the 3D preview is at, or the bar and markers of the toolpath checks (any mix). |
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
| `PATIOCNC_TEXT_FONT=label` (with `PATIOCNC_SHOW_TEXT`: picks the font, e.g. `Single line · Roman`), `PATIOCNC_TEXT_SHAPE=inside\|outside` (with `PATIOCNC_TEXT_DEG=deg`, `PATIOCNC_TEXT_IN`, `PATIOCNC_TEXT_PLACE`: text on a shape), `PATIOCNC_PLACE_TEXT=..` (with `PATIOCNC_PLACE_AT=x,y`), `PATIOCNC_EDIT_TEXT` (with `PATIOCNC_EDIT_SIZE=mm`: the height changes as editing starts, so the preview differs from the text and the faded original shows), `PATIOCNC_FONT_LIST[=text]` (the font list stays open), `PATIOCNC_POLYGON=ring\|point`, `PATIOCNC_MEASURE=x1,y1,x2,y2` (a finished measurement), `PATIOCNC_LINE=x1,y1,x2,y2,x3,y3` (a line of three points, not ended), `PATIOCNC_PATH=x,y,hx,hy,…[;mx,my]` (Path nodes, the last one dragged; with `;mx,my` an arc with its through-point there instead), `PATIOCNC_POINTER_MM=x,y` (the pointer there), `PATIOCNC_DYN=..`, `PATIOCNC_IMPORT2=file`, `PATIOCNC_RELIEF`, `PATIOCNC_TOOL_QUERY=..`, `PATIOCNC_TOOL_SEL=text` (selects the first tool of the current library whose name contains it) | Sets up a tool mid-use. |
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

## Pictures and videos of the project page

`scripts/site-captures.py` makes every picture and video of the app that the project page, the README and the AppStream entry
show again, so a batch of interface changes needs one run and not a session of screenshots. It needs `xvfb`, `ffmpeg` and
`python3-pil`.

```
cargo build --profile fast -p patiocnc-gui
scripts/site-captures.py -b target/fast/patiocnc            # all of them, into captures/ (not in git)
scripts/site-captures.py -b target/fast/patiocnc showcase   # only the names that contain one of these words (--list names them)
scripts/site-captures.py --apply                            # after a look at captures/review.html: publish what changed
```

Without a local build: start the `Screenshots` workflow by hand with the mode `site`, unpack its `site-captures` artifact as
`captures/` and run `--apply`.

[`captures/captures.json`](captures/captures.json) lists the captures: the project, the switches above and the published
file. Each project in `website/gallery/` that has a thumbnail gets a new one, without an entry of its own. A video also names a
script of clicks, `captures/*.steps.json`, which the app plays on itself (`gui/src/scenes/showcase.rs`): every frame is 1/30 s
of app time however long it takes to draw, so a slow machine makes the same video.

| Step | What it does |
|---|---|
| `{ "click": "Fillet" }`, `{ "hover": … }` | Moves the pointer there and clicks. The name is a button's text or its hover tip, whole or its start; `{ "name": "Close", "nth": 2 }` picks one of several. |
| `{ "click_mm": [120, 15] }`, `{ "drag_mm": [[20, 15], [220, 145]] }` | A click or drag on the drawing, in mm. |
| `{ "drag": [[0.3, 0.6], [0.4, 0.7]] }` | A drag from one place in the window to another, as fractions of its size (orbits the 3D view). |
| `{ "type": "24" }`, `{ "key": "Ctrl+A" }`, `{ "modifiers": "Shift" }` | Types, presses a key, or holds modifiers down until `{ "modifiers": "" }`. |
| `{ "hold": 1.5 }`, `"until_stopped"` | Waits so many seconds, or until the 3D replay stops (at its end or at a tool change). |
| `{ "say": "Draw the outline" }` | The caption from here on (written as WebVTT). |
| `{ "shot": "poster" }` | A picture, `poster.png`. |

When a redesign renames or moves a control, the script stops at that step, says which names are on screen and leaves
`captures/<name>-failed.png`: correct the name in the script and run that capture again. A warning or an error in the app's message bar
fails a picture too.

## Sweeping every state, size and theme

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

The `Screenshots` workflow (started by hand from the Actions tab) runs the sweep on Linux (`quick`, `full`), takes a picture of the sample sign on
Linux and macOS (`sign`), or makes the project page's pictures and videos (`site`).

`tests/verify_programs.rs` reads the generated G-code back with `verify::trace` (see `crates/patio-verify/src/verify.rs`) for every sample project in many variants and fails on any warning or when the cutting length or depth read from the text differs from the generator's own figures. Add a variant there when a new option changes the text.

