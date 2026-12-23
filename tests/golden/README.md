# Golden G-code

These files freeze what PutiaCNC writes today, so a refactor (the post-processor work in
[original post specification](https://github.com/JelmerV/PatioCNC/blob/687b9fd7bc12af22955f4b18b79ab21db092ee7c/docs/devlog/post-processors-and-machines/spec.md)) can prove it changes nothing by accident. `tests/golden.rs` (module `matrix`)
regenerates every file and compares it **byte for byte**.

## What is here

One directory per project:

- every `*.project.json` under `examples/` (named after the file, e.g. `oval-sign/`);
- every built-in sample of Generate → Sample projects (`sample-name-plate/`, `sample-box/`, `sample-relief/`,
  `sample-shaped-relief/`, `sample-oval/`, `sample-diamond-inlay-sign/`, `sample-fluted-column/`).
- the option cases (`opt-*/`, `pause/`, `pen/`, `pen-tool-change/`, `rest-pocket/`, `trochoidal/`, `photo-vcarve/`,
  `plug-piece/`): emitter paths the matrix does not reach, see "Option cases" below.

Each project runs on a fixed machine (the app's default machine: 300 × 200 × 60 mm, rapid 2000 mm/min, safe Z 5 mm,
no line numbers, no machine limits), so nothing depends on the local setup. The machine is applied the way the app
applies a chosen machine: it sets the dialect, line numbers and safe Z of the job. A sample is made the way the app
makes it, in the units of the case (an imperial sample has inch-rounded sizes), with the bundled tool list; tool ids are
pinned (`t01`, `t02`, ...) because the real ones come from the clock.

File names: `<dialect>-<units>-<arcs>[-tool-<n>].nc`

| Part | Values |
|---|---|
| dialect | `grbl` (the empty dialect), `grblhal`, `fluidnc`, `mach`, `marlin` |
| units | `metric`, `imperial` |
| arcs | `noarcs`, `arcs` (`machine.arcs`) |
| split | none: the whole program as one file; `-tool-<n>`: file n of "a file per tool", only for projects where that makes more than one file |

The text is what `patio-gcode -o` and File → Export G-code write (`pieces::generate_parts`, `split::generate_files`,
including the summary header from `summary::add_header`), with no newline added at the end. A project with inlay plugs
on a separate piece also gets `-plug` files, as the export names them (the `plug-piece/` case below).

Next to each `.nc` is a `.notes.txt`: the generator's notes (`Output.notes`), one per line. Warnings are behaviour too;
an empty file means "no notes".

A G-code file over 1 MB would be stored as `<name>.nc.digest` instead (SHA-256, size, line count, the first and last
200 lines). None is that large today.

## Option cases

The matrix puts the same fixed machine on every project, and none of the projects above pauses, draws with a pen or
uses some of the other operations, so parts of the emitter never show in it. A short list of explicit cases in
`tests/golden.rs` (`cases()`) covers them, each in its own directory and with the same file names. Every case runs in
all 5 dialects, metric, arcs off, unless the table says otherwise; each also writes the per-tool files when it has more
than one tool.

| Directory | Project | What it covers |
|---|---|---|
| `opt-numbered/` | small two-tool job (below) | line numbers (`Machine.numbered`), arcs off and on: numbering runs after arc fitting, and again after the summary header and split comments |
| `opt-start-end-code/` | small two-tool job | the machine's own start and end lines (`start_code` / `end_code`), with a comment line Marlin rewrites to `;`, blank lines and spaces that are dropped |
| `opt-start-end-code-numbered/` | small two-tool job | both: numbering covers the inserted lines |
| `opt-wcs-g56-spin0/` | small two-tool job | `job.wcs` = 2 (G56) and a spin-up of 0 s (no `G4` after `M3`) |
| `opt-wcs-g59-1/` | small two-tool job | `job.wcs` = 6: G59.1 on Mach3 / LinuxCNC, G54 on the dialects that do not have it |
| `pause/` | `tests/data/hardware_m0_aircut.project.json` | an operation pause with the spindle running (`M5`, `M0` with the message), a pause that ends a per-tool file |
| `pen/` | `tests/data/hardware_pen_test.project.json`, with a pen-down dwell of 0.125 s on operation 2 | pen drawing (`select_pen`, `draw_op`, `G4 P0.13` with 2 decimals; `G4 P130` on Marlin, in milliseconds), a pause with no spindle running; metric **and imperial** (the draw comment gives the pen heights in the output units) |
| `pen-tool-change/` | small two-tool job with a pause (default message) after operation 1 and a pen drawing between the cutters | `select_pen` after a cutter, `select_tool` after the pen, the default pause message |
| `rest-pocket/` | a 60 x 40 mm pocket, 6 mm cutter with a 2 mm Corners tool (as `PATIOCNC_SHOW_REST` makes it) | the pocket rest pass (`rest_pass`, "corners and narrow parts") |
| `trochoidal/` | `tests/data/pocket_island.project.json` with trochoidal clearing, as `tests/trochoidal.rs` sets it | with arcs off, only the loops are fitted as G2/G3 (the per-range fitter) |
| `photo-vcarve/` | a gradient picture, as `tests/photo_vcarve.rs` makes it | photo V-carve |
| `plug-piece/` | an inlay with its plug on a separate 8 mm piece, as the tests in `src/pieces.rs` make it | the `-plug` file of `pieces::generate_parts` |
| `rack/` | `tests/data/rack_two_tools.project.json`: the two-tool job of `two_ops_toolchange` on a Mach3 / LinuxCNC machine whose tool rack (`toolTable`) has the 1/8" end mill in slot 5 and the 6 mm end mill in slot 7. **Mach3 / LinuxCNC only** (the one built-in that writes tool numbers) | `T5 M6` / `T7 M6` from the rack, also in each per-tool file |
| `rack-first-use/` | the same project without its rack, the 6 mm end mill numbered 1 on the tool itself. **Mach3 / LinuxCNC only** | The 1/8" end mill, used first, is numbered by first use and skips the taken 1 (`T2 M6`, then `T1 M6`); in its own per-tool file it is `T1` (each file is numbered on its own) |
| `arc-start-after-stop/` | two profiles round the same 16 mm circle (3 mm cutter, 1 mm deep, one pass, no ramp), a pause after the first with the message "move X10 Y2 away". **Arcs on only** | The second profile starts where the first ended, so no XY move stands between the stop line (`M0 ; move X10 Y2 away`, Mach3 `M0 (…)`) and its cuts; the arc fitter's position comes from the program, not from the X/Y words of the stop's text |
| `tx35/` | `tests/data/tx35_two_tools.project.json` on the machine folder `examples/machines/tx35` (its own post, not a built-in): `tx35-stop-on` (the post's `stop_spindle_before_tool_change` on, its default) and `tx35-stop-off`. **Not the matrix's form**: the file exactly as `patio-gcode --machine examples/machines/tx35 -o` writes it (`Output::program_text`, CR LF after every line, no summary because the post writes no comments) | The TX-35 package. No work Z before the first `G43`, X/Y then Z alone after every `M06`, one `M5` per change (none with the property off), one spindle start per tool, the lift to the park height before the second tool and at the end (`park_z` 29.52); the two files differ by that one `M5` |
| `opt-lead/` | outside & inside profiles with 2 mm lead-in/out arcs, plus a tight inside circle | `make_lead` on both sides (`waste_inside` false/true) and `lead_skipped` note |
| `opt-helix/` | outside profile (rectangle + circle), pocket with island, tight inside circle, all with helical entry | `make_helix`, `start_mid_edge` fallback on a corner start, pocket outer helix + inner ring linking, and `helix_skipped` note |
| `opt-corner-slow/` | `pocket_island` with 50% corner slowdown | `slow_moves` splitting flat runs near sharp corners |
| `opt-finish-pass/` | outside profile (`f_pass = None`) and pocket (`f_pass = Some(0.0)`) leaving 0.3 mm on walls | multi-step and full-depth wall finishing passes (`w_leave`, `finish_depths`, `finish_pass`) |
| `opt-adaptive/` | 55 × 38 mm pocket with a 14 × 12 mm island, 6 mm cutter, 18% adaptive clearing | light stepover and rounded inner rings (`adapt`) |
| `opt-manual-tabs/` | `outside_holes` with two anchored manual tabs | `assign_manual_tabs` and `tab_pass` |
| `opt-start-points/` | outside (`climb`) and inside (`conv`) rectangles with shape start points | `start_points`, `apply_starts`, `path_from` in both directions |
| `opt-open-line/` | open L-shaped polyline on the line, 3 depths | `at_end` back-and-forth cutting over multiple depths |
| `opt-drill-peck/` | 3 circles, a drill point, a wide circle and a square, 6 mm in 2 mm pecks | nearest-first hole order, peck retracts, drill points, and the wide/non-circle notes |
| `opt-bore/` | four circles on a 6 mm stock: a 4 mm cutter through a 7 mm and a 20 mm hole in 3 mm passes, a 6 mm cutter 3 mm into a 10 mm and a 24 mm hole (conventional, 10° helix). **Arcs off and on** | Bore: one helix for a hole under 1.9 cutter diameters, helix and rings for a wider one, both directions; with arcs on the rings and flat turns are the generator's own `G2`/`G3` (two a turn), the helix stays lines in every built-in (their arcs are XY only) |
| `opt-vcarve-flat/` | 90° 12 mm V-bit + 3 mm flat end mill on a 60 × 40 mm rectangle, 2 mm flat depth | V-carve flat floor clearing, `floor_left` + `floor_rings` corner cleanup |
| `opt-tabs-lead/` | outside rectangle with both auto tabs and 2 mm lead-in/out | precedence: lead-in/out arcs wrapping both plain and tabbed depth passes |
| `opt-tabs-helix/` | outside rectangle with both auto tabs and helical entry | precedence: helical entry above the tab top, straight plunge + tabs below it |
| `opt-ramp-so-45/` | `pocket_island` ramped at 45% stepover | `inner_plunge` (≤ 45%): outer rings ramp and level every depth, inner rings link at depth |
| `opt-ramp-so-50/` | `pocket_island` ramped at 50% stepover | stepover > 45%: inner rings ramp too, levelling lap on the last depth only |
| `opt-mirror-start/` | a 30 × 30 mm outside rectangle with a start point, mirrored left to right in place | the mirrored shape keeps its start point (`mirror_x` re-measures it), so the cut begins where the mirror puts it, not at the old fraction of the reversed outline |
| `live-array/` | a 2 × 2 live grid of a 40 × 30 mm rectangle with an outside profile (four evenly spaced tabs) and a pocket, the second column mirrored left to right, a start point on the rectangle | `arrays::expand` and `place`: the mirrored column's copies carry both the mirrored tabs and the mirrored start point |

The small two-tool job is made in code (`small_job`): a 60 x 40 x 6 mm stock, a 3 mm cutter round a 15 x 10 mm
rectangle, then a 6 mm cutter inside a 16 mm circle, 1 mm deep in one pass, no ramp. The relief detail pass (the
third tool of a relief, `tests/data/relief-ledges.project.json`) is not a case: `sample-relief/` already has it, and
that file alone would add 2 MB.

Three things about Marlin in these files. The pen's dwell is `G4 P` in **milliseconds** (`G4 P130` for 0.13 s), because
Marlin's `G4` reads `P` as milliseconds (`S` as seconds); the other dialects read `P` as seconds and write `G4 P0.13`.
Marlin has no spindle wait (the operator runs the spindle), so the pen's dwell is the only `G4` the post writes there; the
`G4 P1` in `opt-start-end-code*/` is the machine's own start code, written as given. Its comments are `; ` comments, also in
the summary and the split files' annotations, and the `-plug` file's header names the piece (`; Plug piece …`) as the other
dialects' do.

## Regenerating

```bash
UPDATE_GOLDEN=1 cargo test --test integration golden::
```

This rewrites every project directory (stale files are removed). Without it, a mismatch fails and prints the file, the
first differing line with two lines of context, the expected and the actual line. A file that no case makes any more,
or a directory with no project, fails too.

## The rule

**Every golden change needs a reason in the commit message.** Run `git diff --stat tests/golden`, read the diff, and
say for each changed group of files why the output changed (e.g. "mach-*: G40 G49 G80 moved after G54, intended").
A change nobody can explain is a bug. A refactor must not change any file at all.

## Platform notes

The files are made on Linux (CI). Number formatting is Rust's own and the same on every platform, and the polygon
geometry (`i_overlay`) works in integers, but `sin`, `cos`, `atan2`, `powf` and `exp` come from the platform's maths library and can differ in the last
bit between Linux, macOS and Windows. After rounding to 3 decimals (4 in inches) that very rarely flips a digit: if a
coordinate differs by exactly one unit in the last place on another platform, that is the cause, not a regression.
`tests/golden/** -text` in `.gitattributes` keeps the LF line endings on Windows checkouts.

## Comments in the summary and the split files

The summary header and the split files' annotations follow the post's `caps.comments`: `( … )` for most built-ins, `; ` for
Marlin, and none at all for a post with `comments = "none"`, such as the TX-35 (`tests/post_exports.rs`).
