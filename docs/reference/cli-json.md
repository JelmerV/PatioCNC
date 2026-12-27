# Project reports as JSON

`patio-gcode inspect` and `patio-gcode validate` describe a project for scripts and agents, without the desktop app. They only read: the project is never changed and no file is written. The code is [`src/inspect.rs`](../../src/inspect.rs); `tests/cli_json.rs` pins this contract.

```text
patio-gcode inspect  <project> [--machine <folder>]
patio-gcode validate <project> [--machine <folder>] [--imperial]
```

- **`inspect`** lists what the project holds and the problems that show without a toolpath. It takes milliseconds. Some refusals only
  show when a toolpath is made, such as a V-carve with a flat end mill: only `validate` tells whether the project exports.
- **`validate`** gives the same report, then makes every program in memory as an export does, reads it back and runs the toolpath checks. It takes as long as an export plus the checks.
- `--machine` uses the machine in that folder instead of the project's copy, and `--imperial` makes the programs in inches, both as for an export.

A passing report is a check of the program, not of the machine, the workholding or the tool in the spindle.

## Exit status and streams

| Status | Meaning | stdout |
|---:|---|---|
| 0 | `inspect`: the project was read, whatever its problems. `validate`: it was read and has no problem of level `error` (warnings are possible: read them) | the report, `outcome` `ok` |
| 1 | The project or the machine folder cannot be read (missing, not a project, or saved in another PatioCNC format, older or newer) | the report, `outcome` `unreadable`, with the reason in `problems` |
| 2 | Wrong command line | nothing; the usage is on stderr |
| 3 | `validate` found a problem of level `error` | the report, `outcome` `errors` |

Status 1 without a report on stdout means that the report could not be written; stderr says why. The export command keeps its own statuses ([command line](../features/export.md#command-line)).

`validate` is stricter than the export in one case: a cutter or holder that runs into a clamp is an `error` here, as in the app, while `patio-gcode` without `validate` writes that program.

## Conventions

- One JSON object, UTF-8. `protocol` is `2` (`1` had `piece_stock` on an operation and `piece` on a program or problem in place of `sheet`). New fields and new codes can appear without a new number, so ignore what you do not know. Removing, renaming or redefining a field raises it.
- Lengths are millimetres whatever the units of the project or program; the unit is in the field's name (`_mm`, `_deg`, `_mm_min`, `_percent`). X and Y start at the lower-left corner of the stock and Z at its top, not at the work zero. Bounds are `[x0, y0, x1, y1]`.
- Shapes, Parts and instances share one id space. Operations, layers, groups and arrays each have their own. Ids survive edits and reordering; `op` is an operation's place in the list, from 1. Refer to things by `id`.
- `null` means not set, not known or not applicable. Every field is always written. Lists keep the project's order, and operations are in cutting order.
- The same file, options, machine folder and program version give the same report. Installed machines are not consulted, so the export's note about a different installed post is not here.
- Sentences (`text`) are English and can change wording. Decide on `code`, `level` and `stage`.

## The report

| Field | Content |
|---|---|
| `protocol`, `command`, `outcome` | See above |
| `errors`, `warnings` | How many problems have that level |
| `file`, `sha256` | The file as named on the command line, and the hash of its bytes: the revision the report is about |
| `project` | What the project holds; `null` when it could not be read |
| `programs` | The programs an export would write; `null` for `inspect`, and when none can be made |
| `problems` | Everything found, in the order of the stages below |

### `project`

| Field | Content |
|---|---|
| `name`, `format` | The saved name and the file's format version |
| `stock` | Size, `xy_zero` (`ll`, `lr`, `ul`, `ur` or `c`: the corner or centre of X0 Y0) and `z_zero_mm`, the height of Z0 above the bottom of the stock |
| `sheets` | Every sheet in order, the first included: its number `sheet` from 1, its `name` (empty when it has none), `corner_mm` (where its lower-left corner is in the drawing) and its `stock`. The top-level `stock` is the first sheet's |
| `safe_height_mm`, `clamps` | The safe height, and the clamps' bounds and height, above the top of the stock |
| `machine` | Name, post and travel. `default` is true when the project names no machine and these are the default machine's values |
| `layers`, `groups`, `arrays` | `groups` holds placed texts (`text`) and imported drawings; `linked` marks shapes that follow others. An array's copies are not listed |
| `shapes` | The shapes of the drawing: `kind` (`point`, `circle`, `ellipse`, `rectangle`, `polygon`, `star`, `line`, `open-path`, `curve` or `shape`), `closed`, `bounds_mm`, layer, group and array, and the `operations` that cut it, directly or through its layer |
| `parts`, `instances` | Each Part or group with its shapes in its own coordinates, and where it is placed. Resolve a shape’s `group` in the `groups` of its own Part or the top-level drawing. Group IDs can repeat across those scopes. The `instances` of a Part are the groups in it, placed in its coordinates. `skipped` instances are drawn but not cut |
| `relief` | The name of the height map that relief and photo operations carve |
| `operations` | `kind`, `depth_mm` (follows the stock for a through cut, the thickest of the sheets it cuts from; for a `chamfer` it is the chamfer's width), `pass_depth_mm` (`null`: the tool's), `tools` by `role` with `missing` when the project lacks that tool, the `shapes` and `layers` it cuts, and `sheet`, the number of the sheet an inlay's plug was put on (`null` beside its pocket, and for every other kind) |
| `tools` | Geometry, speeds and the `operations` that use each |

### `programs`

One program per sheet that has something to cut. `sheet` is its number, as in `sheets`. An export names the file with `file_suffix` before the `extension`. `lines`, `cut_mm` and `minutes` are what the export prints.

### `problems`

| Stage | What it says |
|---|---|
| `load` | The file or machine folder could not be read, or was converted on reading |
| `setup` | What an export would refuse, as far as it shows without a toolpath: the post, a linked shape, an out-of-date relief, and every operation whose main tool is missing or has values that cannot cut. A `generate` problem of level `error` is the first refusal of the generator; there can be more behind it |
| `drawing` | The drawing's checks: shapes beyond the stock, beside the sheets, on two sheets, without an operation (`info`), open where a closed shape is needed |
| `generate` | The generator's, the post's and the read-back's diagnostics, or the one that stopped them |
| `toolpath` | The checks on the finished toolpath: clamps, cutting length, work area, overcuts, parts cut loose |

Each problem has its `stage`, the `sheet` it is about (as in `programs`; `null` when it is about the project, and for the drawing's checks of a project with one sheet), how many shapes, moves or Parts it covers (`count`), and the fields of a [serialized diagnostic](../architecture/diagnostics.md#contract-for-consumers): `code`, `category`, `level` (`info`, `warning`, `error`), `op`, `operation`, `setting`, `role`, `tool`, `shapes`, `at`, `line`, `event`, `values`, `post_file`, `post_line` and `text`. `shapes` holds the ids of the drawn shapes; a copy or a placed Part's shape is reported as the shape it was made from. In a problem with a `sheet`, `at` is measured from that sheet's lower-left corner.

The codes are the generator's (`NoteCode`), `check.<kind>` for the findings of `checks` (such as `check.clamp` and `check.cut-loose`), and `project.unreadable`, `project.refused`, `project.converted`, `machine.unreadable`, `machine.folder` and `geometry.relief-out-of-date`. Two stages can report the same fact, such as shapes beyond the stock, under codes of their own. When the checks of the drawing or of a program stop on a fault of their own, the report says so as `check.unchecked`, at level `error`, with the `stage` and the `piece` nobody looked at.

## Example

```bash
patio-gcode validate job.patio | jq -r '.problems[] | select(.level != "info") | "\(.level) op \(.op): \(.text)"'
```
