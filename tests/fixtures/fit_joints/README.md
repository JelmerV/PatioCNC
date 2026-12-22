# Sample designs for Fit joints

slotfit's two shipped samples (the maintainer's own program, `tests/corpus/` there), copied unchanged as the test corpus of
the [Fit joints plan](../../../docs/plans/fit-joints.md) (decision S5). Both are deliberately messy, as slotfit's
`tests/make_samples.py` writes them: every outline split into separate lines, three lines written twice (the second time
the other way round), and two lines shortened to leave gaps of 0.02 and 0.04 mm. Each comes with slotfit's expectation
file (`<name>.expect.yaml`: parts, design thickness of the first group, features per kind). Do not edit them: they are
what slotfit is measured against.

| File | What it is | Expected (slotfit) | Tested in |
|---|---|---|---|
| `box-3mm.svg` | a finger box 160 × 120 × 80 mm for 3 mm sheet, as SVG `<line>` elements | 6 parts, design 3.0 mm, 24 finger edges | `tests/fit_joints.rs`; closed as curves: `tests/curve_cleanup.rs` |
| `egg-crate-3mm.dxf` | an egg-crate 240 × 160 × 50 mm, 3 × 2 cells, for 3 mm sheet, as DXF `LINE` entities | 7 parts, design 3.0 mm, 24 slots | `tests/fit_joints.rs`; closed as curves: `tests/curve_cleanup.rs` |
| `*.expect.yaml` | slotfit's expectation files for the two samples | — | `tests/fit_joints.rs` reads `parts`, `design` and `features` |
