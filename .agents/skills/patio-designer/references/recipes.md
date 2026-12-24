# Local project recipes

Use the [designer example](../../../../examples/designer/main.rs) from the repository root with a Rust toolchain. It calls the same Document, generation, checks and replay code as PatioCNC. Its commands are local exercises. They do not form a stable automation protocol or an exporter. No network service, AI provider or running GUI is needed.

## Run a review

Build once with `cargo build --locked --example designer`. Below, `designer` stands for the resulting executable, usually `target/debug/examples/designer` or `target/debug/examples/designer.exe`. Use a new output directory for each run. Paths with spaces need quoting.

| Command | Result |
|---|---|
| `designer inspect FILE` | Read-only JSON report on stdout. Copy its source `sha256` for an edit. |
| `designer preview FILE NEW_DIR` | Same review plus a layout SVG, a toolpath SVG and an oblique simulated stock PNG per piece. The final `report.json` records file names and hashes. |
| `designer verify FILE VIEW_DIR` | Compare the project bytes, piece identities and all three image hashes per piece with the saved report. Regenerate on mismatch. This checks freshness only. |
| `designer tray WIDTH NEW_DIR` | Create `design.patio` with the organizer geometry, starter tool and operations. |
| `designer resize FILE SHA256 WIDTH NEW_DIR` | Revise an original organizer. Refuse ambiguous, locked or modified contours. |
| `designer pass FILE SHA256 OP_ID MM NEW_DIR` | Reduce the depth per pass for one outside profile by stable operation ID. The final depth stays the same. |

Edits produce a new file and print its path and SHA-256. Use the exact hash of the source file, without quotes inside the value. Review the saved file again after every edit. Each edit is one transaction in memory. An undo journal does not travel in a saved file. The original remains available. Errors go to stderr with nonzero exit. Discard incomplete preview folders without a final report.

### Reading results

Start with setup, import notes and drawing findings. For each piece check the stock, zeros, clamps, operations, effective shape IDs, depth, tools, notes and findings. Dimensions use mm. Bounds are minimum X, minimum Y, maximum X and maximum Y in stock coordinates. Expanded IDs describe this snapshot only. Check `no_cut_moves` and individual skip notes even if the command succeeded. A missing machine uses the core's default for simulation. A null tool reach means unknown. Neither an empty findings list nor a successful image check establishes safe workholding.

The layout includes hidden shapes. Pale contours lack an operation. On the paths view, green shows feed motion and orange shows rapid motion in XY. Check numeric depths and vertical motion separately. The stock image renders the core height field from independent text replay. It cannot show clamps, the holder or geometry below an overhang. Review travel outside the stock in the findings and in the desktop app. These images are for inspection only.

For bounded local review use ordinary router stock with dimensions from 0.1 to 10,000 mm and XY aspect ratio at most 20. Stock images are limited to 4096 pixels per side. A failed generation or unplaceable replay line prevents a complete preview. Use trusted local files. Hash matches detect accidental changes and do not authenticate a report.

## Organizer

Start with the [measured brief](examples.md). Make a 240 mm organizer in a 300 × 180 × 18 mm blank. The finished lower left is at (15, 20) on the stock. Work zero is the blank's lower left and top. Use the preview to check an 8 mm divider between two 8 mm deep recesses and a tabbed outside profile last.

```sh
designer tray 240 study
designer preview study/design.patio study-views
designer verify study/design.patio study-views
```

Try `designer resize study/design.patio SHA256 250 wide` with the returned hash. Only the key recess and outer width grow, by 10 mm. The phone retains its position. Reject 230 mm because it removes required clearance. The supported range is 238–270 whole millimetres. Confirm stock allowance, cutter reach, settings and holding separately.

## Lettered sign

Inspect the [house sign](../../../../website/gallery/house-sign.project.json). Preserve the lettering, the two V-carves, the stems and the engraved border on 290 × 190 × 18 mm stock. Change only the last outside profile, operation ID 5.

```sh
designer inspect website/gallery/house-sign.project.json
designer pass website/gallery/house-sign.project.json SHA256 5 1.5 sign
designer preview sign/design.patio sign-views
```

Compare letter counters and the outside edge. Reducing the pass from the tool's 3 mm to 1.5 mm increases the number of passes. Expect the same 18 mm final depth. A request to change ID 1 with this command must fail because it is a V-carve. Read the notes about unknown machine travel.

## Finger-joint box

Inspect the [box](../../../../website/gallery/finger-joint-box.project.json). Keep all seven plates (bottom, front, back, two ends, two dividers) on the 400 × 360 × 6 mm sheet. Use `designer pass website/gallery/finger-joint-box.project.json SHA256 1 0.75 box` to halve the 1.5 mm tool default. Preview and check the same joints, footprint and final depth. Reject a 10 mm pass. More passes can nearly double the time. This is a comparison exercise, not a recommended setting. Confirm actual sheet thickness and joint fit with a test piece. To change the box itself, use Edit box in the program: it is a live box.

## Repeat the evaluation

Run `cargo test --locked --example designer`, then build as above and run `python3 examples/designer/replay.py target/debug/examples/designer`. The [exercise](../../../../examples/designer/replay.py) uses temporary folders, compares before and after results, and checks changed or missing views with a separate inlay plug. For same-size revisions compare the stock, contour bounds, tool transitions between cuts and estimated minutes. Treat changed stock, machine or tooling as a new baseline.
