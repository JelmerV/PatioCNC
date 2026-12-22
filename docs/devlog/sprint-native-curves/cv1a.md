# Native curves, CV1a: native contour math

[Package contract](../../plans/native-curves-work.md#cv1a--native-contour-math).

New module `curve` (`src/curve/`), PR #229.

- **First review** (fresh read-only context, `8ed9b10`): request changes. Blocking: `Contour::length` had no total work
  bound (depth 40 per cubic, tolerance split by count). Fixed in `4bff629` with a global budget of 2^20 pieces, refining the
  widest bracket first; `split` and `transformed` now validate their output; accessors return `None` past the end.
- **Second review** (fresh context, `4bff629`): approve, no blocking findings. Carried to CV1b: `length` converges as
  O(h²) and refuses ordinary long contours at fine tolerances (use a Gauss-Legendre error estimate), its peak memory
  (~84 MB) before refusing, `length` and `arc_to_cubics` accept non-finite input unvalidated, arc `deriv` is not clamped
  like `eval`, the non-uniform transform tests' dense oracle is looser than the bound it checks, `CurveError` has no
  `Display`, and certified lowering must add a floating-point rounding term. Plan items outside the CV1a contract
  (projection, intersection, join, handle rules) remain owed.
- **Evidence on `4bff629`:** `cargo test --lib curve::` 20 passed; `cargo clippy --lib --tests -- -D warnings` clean;
  `cargo test --test integration arch` 115 passed (on `8ed9b10`); docs and size checks clean. Not run: the full workspace
  gate (nextest, workspace clippy, goldens); CI runs on the PR. No golden or existing code path changed.
- **Exact-head review** (fresh context, `0ce6c99`): request changes. Blocking: `bounds` looped without end on an
  unvalidated arc with a zero or non-finite bulge (`arc_axis_params` was bounded by its output count only). Fixed with a
  fixed iteration count and a finiteness guard; `length` now refuses a non-finite result instead of returning `Ok(NaN)`.
