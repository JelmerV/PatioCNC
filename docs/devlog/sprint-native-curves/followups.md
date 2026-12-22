# Native curves: follow-ups of the #226 review

What the review of [#226](https://github.com/JelmerV/PatioCNC/pull/226) left open and one batch of commits settled afterwards.
Parent: `main` at `01a5ea8`. The V-carve parts change the [floor slivers](cv4b.md#floor-slivers); this page has what changed and the
figures now. Every figure is a reading of the program text or a timing on one host, not a machine test.

## V-carve floors

- **Reach per run** (`vcarve/sliver.rs`). A pass's reach was set by its highest point, for the whole ring. It is now set for
  each run of points of equal reach, so one place a wall pinches up no longer adds passes beside floor that is held already.
- **Fine stepovers.** The 0.01 mm slack is at most half the reach, so a narrow bit's slivers are still found; a stepover under
  two of the narrowest bands (0.004 mm) gets none. The floor bound stays the cusp + 0.01 mm / tan(half angle).
- **Detours.** The places near a sliver pass are tried from the cheapest on, until the links there and back both clear the walls.
- **The raster's own passes** (`vcarve/floor.rs`). The passes made for the rings went into the raster candidate too, which
  runs elsewhere. It now has its own. The connected contours are the rings with bridges and keep the rings' passes. The two
  candidates are worked out side by side, which pays for the extra work in wall time (about 13 % more processor time on the
  Oval sign before that).
- **The floor at the kernel share** (`vcarve/clearing.rs`). `floor_area` and `floor_mill_fit` offset with the operation's
  kernel in place of the legacy 0.01 mm joins, as the perimeter's thinning already did.
- **Offset paths** (`vcarve.rs`) keep each ring once. Identical output. The gain is small: 0.5 to 0.7 MiB of 39 on the Oval sign
  with a 0.2 mm tip.

### Goldens

Only V-carves whose floor the V-bit clears change (`grbl-metric-noarcs`, parent → here; the other posts, units and arcs
alike). `opt-vcarve-flat` and everything else is byte-identical.

| Golden | Lines | Cutting length | Estimated time |
|---|---|---|---|
| `tests/data/vcarve_circle.snapshot` | 5857 → 5779 | 3964 → 3946 mm | 364.4 → 362.8 s |
| `oval-sign` | 41 984 → 39 851 | 20 206 → 19 537 mm | 46 min 58 s → 45 min 24 s |
| `sample-oval` | 42 367 → 40 203 | 22 406 → 21 692 mm | 26 min 21 s → 25 min 31 s |

- **Floor height**, the exact cone over every move on a 0.02 mm grid: worst 0.1363 mm on operation 1 (60°, bound 0.137), 0.1556 on
  operation 2 (30°, bound 0.157) and 0.1284 on the circle (90°, bound 0.13), and nothing below the floor. Some places the parent held
  to 0.12 mm now stand between that and the bound: the passes that are gone were cut beside floor within the bound.
- **Narrow bits** (the sign with 10°, 15° and 20° bits, not goldens): 10° gets longer (141 393 → 162 701 lines), since its
  slivers were missed before (worst place 0.228 → 0.173 mm); 15° and 20° get shorter. All three hold the bound to 0.001 mm.
- **Phase 6 bounds** (`tests/vcarve_optimization.rs`): unconfigured 33 997 → 33 127 commands, so that bound goes from 34 700
  to 33 800. Configured (32 967 → 33 095) and arcs (29 877 → 30 206) stay about level and keep theirs.

### Latency and memory

`bench_baseline --runs 5 --only <fixture>`, release, parent against here in alternation on one host. It was a noisy host (cold
rounds of one binary up to 20 % apart), so small differences mean nothing here. Medians of the rounds:

| Fixture | Rounds | Cold (ms) | Warm (ms) | Edit (ms) | Peak RSS (KiB) | Output |
|---|---|---|---|---|---|---|
| complex-vcarve | 10 | 1170.7 → 1124.2 | 26.1 → 26.9 | 30.2 → 29.1 | 60 366 → 60 622 | 40 974 → 38 842 moves |
| small-cli | 8 | 1.73 → 1.52 | 0.43 → 0.40 | — | 11 576 → 11 996 | same size |
| mixed-toolchange | 8 | 0.74 → 0.77 | 0.23 → 0.23 | 0.43 → 0.46 | 12 404 → 12 756 | same size |
| tx35-atc | 8 | 0.92 → 1.03 | 0.43 → 0.46 | 0.70 → 0.71 | 12 270 → 12 782 | same size |
| pocket-ellipse | 8 | 46.6 → 45.5 | 1.47 → 1.49 | — | 12 756 → 12 986 | same size |
| array-parts-expand | 8 | 298.0 → 307.7 | 12.3 → 13.7 | 299.8 → 308.1 | 45 140 → 45 328 | same size |
| large-relief | 3 | 119.0 → 117.2 | 4.65 → 3.79 | — | 16 900 → 17 268 | same size |
| adaptive-ellipse | 3 | 331.3 → 280.1 | 6.95 → 4.96 | — | 17 052 → 17 496 | same size |
| trochoidal-ellipse | 3 | 69.9 → 70.4 | 9.62 → 9.56 | — | 18 412 → 18 596 | same size |
| grid-5k-shapes | 2 | 535.5 → 463.3 | 499.0 → 414.2 | — | 317 092 → 305 422 | same size |

complex-vcarve, the only fixture this work reaches, is no slower. The others run code that did not change; their differences are
the host's (tx35-atc's +0.11 ms, array-parts-expand's warm +1.4 ms), apart from about 0.4 MiB of peak RSS at start-up.

## The rest

- **Canvas**: Open or close curve acts on the curve being edited, a refused typed position says why, point editing ends in one
  helper, the Path tool leaves arc mode when a drag closes the path, a tool's key drops a curve drag, the marks and previews
  cost less per frame, typed values are in the display unit, and Make smooth on several nodes is a core command.
- **`scripts/kernel-eval`** was removed ([CV4a](cv4a.md#reproduce) says how to get it back).
- **German and Dutch** have the curve texts.
- **Still owed**: the air and scrap checks of the native arcs and of Bore, with the maintainer ([list](../../plans/product.md#safety-and-machine-validation)).
