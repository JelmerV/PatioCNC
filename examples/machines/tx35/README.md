# TX-35 ATC: a machine folder with its own post

The TX-35 with its automatic tool changer, as a PatioCNC machine: `machine.json` (the machine, its tool rack and its post's settings)
and `post.toml` (the post: the machine's VCarve post-processor `tests/data/tx35/TX-35_ATC.pp` as a PatioCNC post package).

The work area (2100 × 3100 × 200 mm) and rapid rate (25000 mm/min) in `machine.json` are those of the maintainer's TX-35. The maker
sells other sizes too, and the top speed depends on the size: if yours differs, set its figures in File → Machines… before you rely on
the "larger than the work area" warning or the time estimate. See [Before the first cut](#before-the-first-cut) for what to check on the machine.

To install it in the app: pick **TX-35 ATC** in the setup assistant (it opens on the first start; later from Help → Setup assistant), or
File → Machines → New machine → From the catalogue. That is this folder with an empty tool rack; fill it in the Tool rack tab.

To install it from a file instead: make a `.patiomachine` of this folder (a zip of `machine.json` and `post.toml`, or File → Export machine… on a
computer that has it) and open it with File → Import machine…: the window shows the machine, its post, its settings and its tool rack
before anything is imported. Or put the folder in PatioCNC's machine folder (`~/.config/patiocnc/machines/tx35/` on Linux,
`%APPDATA%\PatioCNC\machines\tx35\` on Windows, `~/Library/Application Support/PatioCNC/machines/tx35/` on a Mac, or
`$PATIOCNC_CONFIG_DIR/machines/tx35/`), or give it on the command line:

```bash
patio-gcode job.project.json --machine examples/machines/tx35 -o job        # writes job.nc, CR LF line endings
patio-gcode --check-post examples/machines/tx35                             # lints the post, prints its test program
```

## Controller

What the post assumes, all taken from the VCarve post the machine came with (no other documentation of the controller is in this
repository, so check these against yours): metric (`G21`), work offset `G54`, `G28` and `G53` understood, the tool change done by the
controller's own `M06` macro with the tool number in the same line (`M06T11`), length offsets by `G43 H#` with `H` equal to the slot,
`M3`/`M03` with `S`, arcs `G2`/`G3` in the XY plane with `I`/`J` from the arc's start, modal `G1`, `F` and axis words, no dwell
(`G4`) needed after `M3`, files with the extension `.nc` and CR LF line endings, and no comments in the file.

## What it writes

```
G0 G28 G91 F5000           header, as VCarve writes it (plus a start feed): home, G54, safe modes, Z fully up in machine coordinates, mm
G54
G17 G80 G49 G0 G40 G90
G53 G0 Z0
G21
M06T11                     first tool: slot, length offset, spindle (no work Z move before the G43)
G43H11
S14000M03
G0X77.000Y23.000           across at the height the changer left the tool...
G0Z14.280                  ...then down on Z alone to the safe height
...
G0Z14.280                  before every later tool change: up to the safe height, to the park height, spindle stop
G0Z29.520
M5
M06T10
G43H10
S18000M03
G0X120.272Y26.503
G0Z14.280
...
G0Z14.280                  the end: spindle stop, up to the park height, X0 Y0
M5
G0Z29.520
G0X0.000Y0.000
M30
```

Differences from the VCarve files, all on purpose (checked by `tests/tx35.rs`):

- `M5` before every `M06` but the first, so the spindle stop does not rest on the tool-change macro. Setting
  `stop_spindle_before_tool_change` to `false` leaves it out (VCarve's form).
- The first tool is loaded before the first move, in the same order as every later tool change (`M06`, `G43`, spindle), and without
  VCarve's `G54 X0 Y0` between them.
- An `M5` before the park at the end (VCarve leaves the stop to `M30`).
- A feed on the first line (`F5000`, property `start_feed`), so the controller has a feed before the first move.

## Settings (the Post tab; `post_props` in `machine.json`)

| Property | Default | What it does |
|---|---|---|
| `stop_spindle_before_tool_change` | `true` | `M5` before every `M06` while the spindle runs. Off: no `M5` of the program's own before `M06`. The export checks the text either way. |
| `preselect_next_tool` | `false` | `T#` of the next tool right after `M06`, for a changer that fetches it while the job runs. |
| `arcs` | `true` | Circles and rounded corners as `G2`/`G3`. Off: short straight moves (trochoidal loops are always arcs). |
| `park_z` | `29.52` | The park height (mm, work Z): the last move goes up to it before going to X0 Y0, and so does the lift before every tool change (VCarve's home Z). Never lower than the job's safe height; the export notes it when it raises it. A *Parking height* set on the machine (Machine tab, mm above the stock) takes its place at the end of the program only. |
| `start_feed` | `5000` | The feed (mm/min) written on the first line, `G0 G28 G91 F5000`: the controller has a feed set before the first move. |
| `start_code` | empty | Your own lines after the header, before the first tool. |
| `end_code` | empty | Your own lines after the park, just before `M30`: the place for the codes that raise the spindle cylinder and the dust cover. They are not known yet, so none are written: do not guess them. |

## The tool rack: putting your own tools in

Every tool a job uses needs its slot: the export stops and names every tool without one. Set the slots in the app: File → Machines…,
the TX-35, the **Tool rack** tab. One row per slot: pick the tool from your tool library (by its name and size), type the slot number (`T`)
and, only when the offset register is not the slot number, the length offset (`H`). A slot two rows share, a tool in two slots, slot 0 or a
tool the library does not have is shown in red at its row. A row can carry a note, such as the slot's collet, and can be an empty slot. The rack is saved in this folder's `machine.json` (`toolTable`) and goes into
every project that uses the machine; the tool library window shows each tool's slot on the project's machine.

The settings of the post (`post_props` below) are on the **Post** tab of the same window, with **Test post** (the test program as this post
writes it, beside `post.toml`: what `patio-gcode --check-post` prints). After editing `post.toml` in the folder, press **Reload** there.

By hand, `machine.json` holds the rack as `"toolTable"`, with the tools' ids (from the tool library file `tool-libraries.json`, or the
project's `"tools"`); `length_offset` only when the offset register is not the slot number:

```json
"toolTable": [
  { "tool_id": "tmve317ucph7", "number": 11 },
  { "tool_id": "tmve317ucjjb", "number": 10, "length_offset": 20 }
]
```

The two entries shipped here are the tools of `tests/data/tx35_two_tools.project.json` (T11 at 14000 rpm, T10 at 18000 rpm, VCarve's
speeds). A tool can also carry its own number (`"number": 5` on the tool), used when the rack does not list it.

The safe Z (`"safe": 14.28`, the height the tool travels at between cuts) is the one VCarve's TX-35 jobs used; in PatioCNC the
machine decides it for every project.

## Figures to check

| Setting | In `machine.json` | Status |
|---|---|---|
| Work area | 2100 × 3100 × 200 mm | the maintainer's TX-35, a standard size in the maker's manual (X 1300, 1600 or 2100; Y 2500, 3100 or 4000; Z 200): set yours if it differs (it decides the "larger than the work area" warning) |
| Rapid rate | 25000 mm/min | the maintainer's TX-35 (the maker's manual says up to 40000, depending on the machine's size): set yours if it differs (it decides the time estimate, with the time correction `tsc` 1.2) |
| Safe Z | 14.28 mm | VCarve's TX-35 jobs |
| Park height (`park_z`) | 29.52 mm (the post's default) | VCarve's home Z; check that it clears the clamps and the changer |
| Tool rack | T11 6 mm, T10 3 mm | the comparison project's tools: replace them with your own (above) |

The time estimate also leaves out the changer's own moves: each `M06` takes as long as the macro does, which PatioCNC does not know.

## What was tested

- Against VCarve's output (`tests/data/tx35/vcarve/flower.nc`, `logo.nc`; there are no VCarve projects, so structurally): the header,
  each tool-change block and the footer are VCarve's, line for line, but the differences above; every move line keeps the word style of
  VCarve's move blocks (letters in the order G X Y Z I J F, three decimals with the zeros, one for F, `G1`, axes and `F` only when they
  change, `G0`/`G2`/`G3` on every line, `I`/`J` from the arc's start).
- The export's own checks on every program this post writes: the moves are the program's moves (the cross-check, the park height
  included), the `T` at each `M06` is the rack slot, a `G43` with its `H` after every `M06` before any Z move, no work Z move before the
  first `G43`, after every `M06` X and Y first and then Z alone, one `M5` per tool change (none with the setting off), one spindle start
  per tool, the spindle on for every cut.
- `tests/golden/tx35/`: the comparison project's file with the spindle stop on and off.

## Before the first cut

**Not tried on the TX-35 itself yet.** Everything above is checked against VCarve's files and by the export's checks, not on the
machine. Before cutting with it, in this order:

1. **Controller assumptions** (see [Controller](#controller)): `G28`, `G53 G0 Z0`, `M06T#` and `G43H#` behave on your controller as the
   VCarve post expects. In particular, the export trusts the changer's `M06` macro to lift the tool clear before it moves to the rack;
   nothing in the program checks that.
2. **Figures to check** (above): the work area and the rapid rate are your machine's; check the park height clears your clamps.
3. **Tool rack and length offsets**: the rack's slots match the tools really in the changer, and each `H` register holds that tool's
   measured length.
4. **Air cut**: the job's Z zero set 20 mm above the stock, length offsets active. After every `M06` watch that X and Y move first at the
   changer's height and Z then comes down on its own, that no Z move happens before the first `G43`, and that the spindle stops before
   each change (with `stop_spindle_before_tool_change` on).
5. **Two tools on scrap**: a two-tool job, measuring the depth of the second tool's cut against the first's.

For the Bore operation, [bore-check/](bore-check/README.md) holds two ready projects, their reference exports and a checklist that
cover steps 4 and 5 with a two-tool job. The machine reads only `machine.json` and `post.toml`, so that subfolder is ignored when
this folder is loaded, given to `--machine` or exported.

When the maintainer reports the outcome of these checks it goes here and in docs/testing.md.

## Known limits

- Millimetres only (a user post does not write inches: an inch job is refused).
- No comments in the file, so the summary PatioCNC writes at the top of other programs is left out; the "What this will do" panel
  still reads the program.
- A dwell the job asks for (a pen's rest) cannot be written (`dwell = "none"`): it is left out with a note.
- Helical ramps stay short straight moves (`arcs = "xy"`).
