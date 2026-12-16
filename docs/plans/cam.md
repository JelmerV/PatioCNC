# CAM engineering

V-carve optimization (#95), explicit computational inputs with the staged pipeline (#98) and the V-carve clamp and collision refusals (#102) are integrated. Preserve [current safety contracts](../architecture/cam.md). R4 owns diagnostics, cancellation, typed preparation and orchestration. Its input restriction and pipeline split are already in place. Measure remaining stage costs and determinism. The old strategy skeleton and parallel plugin implementation are superseded. The private V-carve graph seam (`strategy/vcarve/graph.rs`) exists; extend it instead of adding a second medial provider.

Sections: R4.0–R4.5 restructure generation; [A1](#a1--analytical-v-carve-tests-sm) adds analytical V-carve tests; [Bore](#bore-a-new-strategy-through-the-registry) is a new strategy; CV1–CV4 are the [curve work](#curve-proposal). The [verification matrix](#verification-matrix) says which checks each needs. R0 is the [benchmark baseline](../reference/benchmarks/README.md). Stronger continuous floor coverage, post-simplification engagement proof and an audit of emitter-added motion remain open questions, not certified properties.

## R4.0 — Contracts and safety characterization

Inspect `src/toolpath/{mod,cache,oppath,plan,geom,emit,strategy,dressup}` and `program.rs`, `post/`, `verify.rs`, `replay.rs`, `crosscheck.rs`, `toolnum.rs`. Map each stage's inputs/outputs, machine-limit resolution, coordinate systems, safe Z, linking, passes, feed caps, tool roles, source map, timing, note ordering, cancellation and failure behavior. Inventory strategy reads against `OpKey`/plan start position and stale marks; missing dependencies are separate bug fixes with regression tests. Add analytical assertions for toolpath geometry, cut/rapid safety under modeled constraints, depth limit, invalid inputs, machine switching, ATC, cached/uncached and deterministic order. Use actual replayed text where applicable. The analytical V-carve tests in `tests/vcarve_optimization.rs` are mandatory. Characterize rounding (`to_fixed`, `to_fixed_exact`, decimal inputs and extreme values) before touching code; don't alter tie behavior. Golden equality remains necessary, not sufficient.

## R4.1 — Structured diagnostics and cancellation

Extend existing `GenError` and `Note`/`NoteCode` rather than adding duplicate diagnostic systems. Introduce stable internal categories and contextual fields (operation ID/index, tool, invalid input, geometry, post, verification, cancelled), with source errors where meaningful. Keep public string wrappers for callers until migrated; localize at presentation boundary, and preserve existing visible text/ordering for structural PRs. Strategy descriptors and typed notes extend the existing `Strategy` registry and `opkind` settings table (Drill and V-carve pilot): geometry and tool requirements, stable note codes with units, one query shared by UI and validation; no second registry. Thread cancellation through planning as well as preparation; evaluate loops in path ordering, linking, clearing, relief, dressups, rendering and verification. Use cooperative checks at bounded useful intervals, check before cache publication and final output, distinguish cancellation from failure/empty result. Cache only complete valid prepared/planned values; never commit partial geometry. Preserve existing stale-job semantics and parallel ordering. Where an external geometry/post call cannot be interrupted, document max observed latency and bounded-work alternative. Test cancel before/during each expensive stage, no cache poisoning, subsequent valid regeneration, no stale export, exact output when not cancelled. Remove blanket toolpath `unwrap_used` allowance incrementally; for truly infallible operations document local invariants, otherwise return error. Validate public rounding precision domain without changing valid output. Test hostile numeric cases, indexing and empty paths; do not replace errors with silent default cuts.

## R4.2 — Typed prepared state and cache context

Existing `Prepared.inner: Arc<dyn Any + Send + Sync>` requires per-strategy downcast. Choose at phase review between (A) associated-type `TypedStrategy` with one erased adapter at the registry/cache boundary, or (B) a closed prepared enum if strategies are intentionally closed and simpler. Default preference A for static extension ergonomics; no runtime native plugins implied. Illustrative contract:

```rust
trait TypedStrategy: Send + Sync {
    type Prepared: Send + Sync + 'static;
    fn prepare(&self, input: &ResolvedInput<'_>, cancel: &Cancel)
        -> Result<Self::Prepared, GenError>;
    fn plan(&self, prepared: &Self::Prepared, input: &ResolvedInput<'_>,
            from: [f64; 3], cancel: &Cancel) -> Result<Planned, GenError>;
}
```

Adapter owns any downcast, validates strategy identity and returns a structured invariant error if mismatched; it cannot make heterogeneous runtime cache pairing fully compile-time safe. Keep cache byte accounting, notes, shared `Arc` ownership, no duplicate prepare storage, plan memo keyed by relevant input plus exact start position. Bind resolved inputs from R2 and follow-up restricted context; declare or derive cache dependencies from what a strategy can read. No full ProjectData exposure in migrated strategy APIs unless justified; prefer narrow views. Keep one strategy descriptor/settings catalogue and exhaustive `OpKind` coverage. Pilot one simple strategy, then a multi-tool strategy, then migrate remaining strategies in disjoint leaf PRs after adapter contract freeze. Tests: wrong-state rejection at boundary, cached/uncached equality, per-field invalidation, memory budget and deterministic ordering.

## R4.3 — Generation orchestration (exclusive toolpath root lane)

Preserve the staged split in `pipeline.rs` introduced by #98: (1) expand/validate/resolved machine and inputs; (2) resolve keys/strategies and prepare misses in parallel; (3) plan sequentially from actual previous tool position, emit with existing emitter; (4) finish program/tool-number resolution/timing; (5) post-render and independent readback/crosscheck. Stage interfaces expose only needed context. Where still applicable, replace parallel vectors (`inputs`, `keys`, `strats`, `preps`) with per-operation work records or a typed equivalent that maintains operation order and error behavior. Do not reorder operations, cache miss behavior, notes, machine limits or post calls. Preserve machine capabilities, modal rules, safe retract/park, tool rack, work zero and output source mapping. No new IR, no duplicate emitter; use current `OpPath` and `Program`. Add tests for empty/failed/mixed operations, cache disabled/enabled, deterministic output across thread counts, source map length and line references, tool changes and independent readback. Keep root orchestration small enough to read as a pipeline; measure allocations and stage times against R0.

## R4.4 — Reusable machining primitives (extract only proven common semantics)

Inventory `plan.rs` job/ordering/cut routines, `geom`, `dressup`, pocket/profile/V-carve/relief and `rest.rs`. Identify repeated responsibilities, not merely identical syntax: depth schedule, path ordering and entry choice, safe linking/clearance, clearing regions/stock allowance, rest machining, finishing and feed caps. Document mathematical contracts, tolerances, coordinate frames, preconditions, returned guarantees, cancellation and failure. Extract one primitive at a time after two compatible callers or a clear tested need. Keep operation-specific safety decisions local; a V-bit variable radius is not a flat endmill radius. A shared depth scheduler must preserve operation-specific final pass and pass-depth policy. Linking must distinguish known cleared volume from fresh material; never assume XY clearance alone implies safe 3D passage. Preserve `dressup` roles and precedence. Do not introduce a universal DAG/stock simulator unless justified by a separate design. For depth-aware V-carve, align shared interfaces after its approved feature behavior (shallow roughing then full-depth finishing) is tested; do not rewrite or duplicate the algorithm here. Compare G-code and independent analytical properties; no optimization changes in extraction commits. Later intentional optimizations require explicit feature specs and approved fixture changes.

## R4.5 — Curve/kernel coordination and closeout

The [curve work](#curve-proposal) (CV1–CV4: one authoritative curve model, bounded flattening, imports, native arc pilot) is independent feature work with its own correctness gates; do not block the R4 refactor on a complete curve kernel. [Bore](#bore-a-new-strategy-through-the-registry) is specified separately. Verify post capability and reader independence after any IR extension. Document new generation stages, cancellation boundaries, cache-key semantics and diagnostics contract; remove migration shims only after consumer audit.

## Roadmap and gates

| Phase | Gate | Parallel work |
|---|---|---|
| R4.0 | Analytical tests and fixture baseline (with [A1](#a1--analytical-v-carve-tests-sm)) | tests only; can run beside anything |
| R4.1a | Structured diagnostics/rounding tests and localized errors | serial over `GenError`/`Note` |
| R4.1b | Cancellable planning and no partial cache/export | serial first, then disjoint strategy loops |
| R4.2a | Typed adapter pilot + restricted input/cache contract | coordinate with [R2.3 resolved operations](model.md#r23-settings-and-resolved-operations) |
| R4.2b | All strategies migrated, no per-kind downcasts | one strategy per PR after the adapter contract is frozen |
| R4.3 | Staged root pipeline + deterministic output | exclusive on `src/toolpath/mod.rs` and `pipeline.rs` |
| R4.4 | One shared primitive per reviewed slice, safety proof | disjoint where proven |
| R4.5 | Full gates and docs; update feature documentation | integration |

Full test suite, exact golden outputs for structural changes, TX-35 immutability, cached equivalence, independent replay/crosscheck and ATC tests, benchmark measurements and cancellation latency are mandatory. Run CLI export for mixed-tool and V-carve fixtures; inspect text and notes. No machining on real hardware required for purely structural changes; any actual safety/behavior feature requiring hardware must explicitly report whether validation occurred. No claims that simulation proves real machine safety.

## A1 — Analytical V-carve tests (S–M)

Reconcile against tests/vcarve_optimization.rs before adding cases. Keep only uncovered analytical and replay checks.

**Dependencies:** a recorded baseline (R4.0: starting SHA, release-binary output hashes and generation CPU for representative fixtures; existing focused V-carve, golden, replay, cache and independence suites pass unchanged). **Files:** `tests/vcarve_flat.rs`, `tests/vcarve_limits.rs`, suggested `tests/vcarve_geometry.rs`, `src/toolpath/strategy/vcarve/medial.rs` tests.

- Add independent rectangle and circle depth/coverage oracles; verify cap, clearance margin and actual replayed cutter path.
- Add missing cases for sharp corner/concavity, islands and disconnected geometry, rounded-tool fallback, air lift and work-zero transforms; reuse existing fixtures if their assertions are equivalent.
- Check each tool's axial increment, cutting radius and tool-switch ordering using independent replay facts. Test zero wall stock and clearing-first, no-room fallback and the floor-budget refusal with no incomplete output.
- Check no tool movement through unverified unsafe XY links; exercise clamps/safe height using established verifier conventions. Include controller output rounding and arc-fitting effects where enabled.
- Add deterministic and cancellation regressions: pre-cancelled and interrupted dense work; cancelled preparation must not populate a cache or replace a newer result. Avoid flaky strict wall-clock assertions in ordinary CI.

**Gate:** tests catch intentional local mutations that remove a cap/clearance or suppress a clearing pass (discard mutations). Existing goldens unchanged; no production rewrite to satisfy prototype-specific plunge counts.

## Bore (a new strategy through the registry)

**Size:** M. **Depends on:** nothing open; must land before CV3. **Owns:** `src/toolpath/strategy/bore.rs` (new), its line in `STRATEGIES` (`strategy/mod.rs`), the kind in `src/opkind.rs` (a shared contract: full gate), its operation card and `locales/`, the `opt-bore` golden case. It does not touch the pipeline root (`toolpath/mod.rs`, `pipeline.rs`), so it can run beside R4 work that stays out of those files and `opkind.rs`. Saved projects gain the kind value `"bore"`; older versions refuse it as an unknown type, which is expected for a new kind (CHANGELOG entry).

**Status.** Implemented as specified below (`strategy/bore.rs`, `tests/bore.rs`, golden `opt-bore`); what it does is described in the [operations reference](../features/operations.md) and the [code layout](../architecture/cam.md#code-layout). Still owed: the air and scrap check with the maintainer, so nothing claims physical validation; the TX-35 projects and checklist for it are in [examples/machines/tx35/bore-check](../../examples/machines/tx35/bore-check/README.md): six holes with a 3 mm and a 6 mm cutter, arcs on and off, at helix angles of 3°, 7° and 25°, each of which sets its helix's pitch (whole turns, so about 2–3°, 4–6° and 20° as cut). Three things differ from the text below. (1) The strategy plans exact arcs in `OpPath` (`Item::Arc`) and the emitter decides arcs or lines, so `oppath.rs`, `emit.rs` and one line of `pipeline.rs` changed too: a plan must not depend on the post, or the plan memo would be wrong across posts. (2) The chords come from `oppath::arc_steps` (0.01 mm, no lower limit on the step), not `helix_steps`, whose 0.1 rad floor is more than 0.01 mm off a ring wider than 16 mm. (3) The post engine counts program arcs in its "arcs written as G2/G3" note. The golden case reads "4 mm through and 6 mm blind" as two operations: a 4 mm cutter through a 7 mm and a 20 mm hole, a 6 mm cutter 3 mm into a 10 mm and a 24 mm hole.

**For the user.** A new operation kind `bore`, *Bore (helical)*, for circles: cutter, depth, pass depth, helix angle. The Drill
operation's note about holes wider than the cutter suggests it.

**Rules.**

- **Holes.** Closed shapes that are circles, by the Drill operation's circle test (`Contour::is_circle` in `toolpath/input.rs`); other shapes are skipped with a note. With hole
  diameter `D` and cutter diameter `d`: `D ≤ 1.02 d` → skipped with a note to use Drill. The tool centre runs on the radius
  `ρ = (D − d) / 2`.
- **Small holes** (`ρ ≤ 0.45 d`: the cutter covers the centre, so no core is left). One helix from 0.5 mm above the stock to full depth.
  The pitch per turn is `min(pass depth, 2πρ · tan(helix angle))` (helix angle by default 3°, as the helical entry). Then one flat turn
  at the bottom, a move to the centre at depth (off the wall), and up to the safe height.
- **Large holes** (`ρ > 0.45 d`). At each depth pass, a helix down at the radius `0.45 d` inside the part already cleared, then rings
  outwards at the cutter's stepover, the last one at `ρ`. No core is left at any depth, so nothing comes loose at breakthrough.
- **Arcs.** Rings and flat turns are XY arcs, split at the post's `max_arc_sweep` (180° for the built-ins, so two halves per turn).
  The helix is an arc with Z only for a post that declares `arcs = "helical"` (none of the built-ins does today); otherwise it is
  short lines at the helical entry's tolerance (`helix_steps` in `dressup/entry.rs`: make it `pub(crate)` or move it to `geom.rs`; calling it is not using a dressup). Arcs are written only when the post may write them (`caps.arcs` not
  `none`) **and** its well-known `arcs` property is on ("Arcs (G2/G3) for circles and rounded corners", off by default in the
  built-ins). A post without that property, or with it off, gets short lines, like the rest of its program.
- The strategy is one module (`strategy/bore.rs`), one registry entry and one operation card. It uses no dressup, so it shows that a
  strategy can own its entry.

**Tests.** Units (`ρ`, pitch, turns, the small/large rule); simulation: the bored hole's diameter within 0.05 mm of `D` at the top and
the bottom, flat floor, no core; `verify` and `crosscheck` accept the arcs; the golden case `opt-bore` (one small and one large hole,
4 mm through and 6 mm blind) in every dialect, arcs off and on. If `verify` or `replay` cannot read a helical arc, they learn it in
their own code, with a test.

Keep Drill separate. Add a translated operation card, check its screenshot and run air and scrap checks with the maintainer before claiming physical validation. Preserve existing goldens.

## Chamfer (a new strategy through the registry)

**Status: proposal.** **Size:** M. **Depends on:** nothing open; decisions C1 and C2 below approved. **Owns:** `src/toolpath/strategy/chamfer.rs` (new), its line in `STRATEGIES`, the kind `"chamfer"` in `src/opkind.rs` (a shared contract: full gate) and the other places the [code layout](../architecture/cam.md#code-layout) lists for a new operation kind, the order warning in `src/checks.rs`, `locales/`, the `opt-chamfer` golden case (`tests/golden.rs`, `tests/golden/opt-chamfer/`), `tests/chamfer.rs` and its line in `tests/main.rs`. Same boundaries as [Bore](#bore-a-new-strategy-through-the-registry): not the pipeline root, and not `toolpath/input.rs` or the cache keys (`prep_key`, `plan_key`): the strategy reads only its `OpInput` as it is today. Older versions refuse the new kind (CHANGELOG entry).

Breaks the edge of a shape with a V-bit: the outside of a part, or the inside of a cut-out or pocket. It is the profile of that edge, slightly offset and deeper, so the flank of the bit cuts the chamfer and the tip stays clear of it.

- **Settings:** width of the chamfer (its height follows from the bit's angle), side (outside or inside, as Profile), and overrun.
- **Tool:** a cone tool, `vbit`, `engrave` or `taper` (`toollib::has_angle`, the tools Photo takes): all three are a cone with a tip radius in `ToolGeo`, and only the flank cuts the chamfer. Any other tool is refused.
- **Geometry.** With half angle `α` from the axis and chamfer height `h` (width `w = h tan α`), the tip runs on the edge offset away from the material by the overrun `e`, at depth `h + e / tan α` below the surface the edge is on. A tip radius (an engraving bit's flat, a tapered ball nose's ball) is corrected as V-carve does. `e = 0` puts the sharp tip on the chamfer's lower edge, where a V-bit cuts worst. At the surface the bit reaches `w + 2e` beyond the edge, away from the material.
- **"Deeper if possible".** The overrun defaults to automatic: the largest value up to a limit (proposed 1 mm) that the operation's own input allows: the depth stays inside the stock and the bit's cutting length, the needed width stays inside the bit's diameter and, on the inside of a shape, the reach `w + 2e` fits inside that shape. When that is 0 the operation still cuts and a note says the tip forms the edge. A chamfer wider than the bit can cut is refused, not narrowed.
- **Clearance (C1).** The automatic overrun does not look at the clamps or at other cut shapes: a strategy reads only its `OpInput`, only V-carve's plan gets the clamps (through `PlanEnv`), and other operations' shapes reach no strategy (`strategies_read_only_their_resolved_inputs`, `no_prepare_reads_the_planning_inputs`). The clamps are covered as for every operation by the clamp findings on the generated moves (`checks::run`). A neighbouring part closer than `w + 2e` to an outside edge (a Nest gap smaller than that) is cut into; the operation card shows that reach.
- **Order (C2).** It must run before the profile that frees the part. A new operation is added last (`shapes::add_operation`), as every kind is, so a Chamfer added by hand after that profile runs after it. A check in `checks` warns when a Chamfer runs after a through profile of the same shape or of the outline that contains it, and the operation list's reorder (`shapes::reorder_operation`) fixes it. Only STEP's `place_panels` ([S6](step-import.md#chamfers-and-countersinks-s6)) puts a Chamfer before the outline.
- **Acceptance:** analytic tests of tip path and depth for a sharp and a round-tipped bit, outside and inside, and for each cause that reduces the overrun; the simulated stock has the chamfer's upper edge at the set width; the G-code read back independently passes `verify`; refusals for a tool that is not a cone and a too-wide chamfer; the order warning for a Chamfer after its outline's profile and none before it. An air and scrap check with the maintainer is owed before anything claims a clean edge on a machine.

**Decisions for the maintainer.**

| | Decision | Recommendation |
|---|---|---|
| C1 | Clearance in the automatic overrun | **From the operation's own input only**, as above. Clearing the clamps and other shapes inside the strategy would need them in its `OpInput`: `toolpath/input.rs`, both cache keys and the two tests named above change, and the work is no longer beside the pipeline root. Revisit if air cuts show the reach is a problem. |
| C2 | Where a Chamfer added by hand goes | **Last, as every operation, with the order warning.** Inserting it before the profile that frees its part would give `add_operation` a rule for one kind and a guess at which profile that is. |

```text
Base:        <origin/main SHA at claim>
Scope:       The Chamfer operation kind and its strategy, card, order warning and golden case; no change to toolpath/input.rs, the cache keys or the pipeline root.
Owns:        as the Owns line above; overlap with open PRs: check at claim
Depends on:  C1 and C2 approved
Plan:        docs/plans/cam.md#chamfer-a-new-strategy-through-the-registry
Acceptance:  as the Acceptance bullet above; golden drift: one new snapshot (opt-chamfer), explained in the commit
Verify:      shared contract (opkind.rs)
Evidence:    <at the end>
```

[STEP import](step-import.md#chamfers-and-countersinks-s6) suggests this operation for the chamfers it detects.

## Curve proposal

Requires the [R2.2 geometry vocabulary](model.md#r22--geometry-vocabulary-not-a-second-geometry-kernel). Coordinate import and editing with Document and Parts. Bore must land before CV3. Model and kernel decisions come first, then phases CV1–CV4. The kernel evaluation and any additional medial provider remain optional.

### Curve model: one source of truth

The useful new geometry proposal is a contour with straight segments and circular arcs. A bulge is `tan(sweep/4)` for the segment to the next vertex; positive is CCW in a right-handed Y-up frame. A full circle needs multiple non-degenerate arcs. Nonuniform scale/shear transforms a circle into an ellipse, so a circular-bulge representation must flatten or use an explicitly supported alternative, not pretend the transformed curve is still circular.

Proposed types (adapt to current IDs, units and document schema):

```rust
struct CurveVertex { xy_mm: [f64; 2], bulge: f64 }
struct CurveContour { vertices: Vec<CurveVertex>, closed: bool }
// Existing ShapeId / u64 is reused, including reserved expanded-ID policy.
```

Use a transient curve representation in the first phases, and only introduce persistence after review. Keep integer-micrometre `LoopData.pts` as the existing production input until the relevant strategy explicitly opts in. If both representations are persisted, designate one authoritative per shape: native contour when present, polyline otherwise. The polyline is a derived compatibility/rendering cache for native curves, never an independently editable second geometry. All edits, transforms and import paths must preserve this invariant. A destructive operation unable to preserve curves must explicitly output a polyline and clear curve metadata, not leave stale native arcs. Document undo/redo and Parts/array expansion must preserve or invalidate curves atomically; stable shape ID is not a substitute for geometry identity.

Implement validated finite input, bounded subdivisions, an explicit chord-error budget, endpoint continuity and deterministic quantization. No hardcoded minimum angular step may violate the requested tolerance. Reject nonfinite or invalid tolerances. Test positive/negative bulges, semicircles, arcs >180 degrees, very small/large radii, near-zero bulges, degenerate chords, reversing closed/open contours, mirrored transforms and full circles. Independent tests should measure maximum sagitta, not just check that points lie on the source circle. Include micrometre rounding in the error budget. Reuse existing curve math where sound; evaluate dependencies only after a gap is shown.

### Kernel and native arc emission are incremental

Keep `clip`/`i_overlay` and integer paths for polygon booleans, V-carve Voronoi and current offsets. A single `flatten_for_kernel(tolerance)` conversion should be shared once curve data is adopted. Do not import the old `clipper-sys` assumption or add an alternate geometry kernel merely for abstractness. `cavalier_contours` (arc-aware offsets/booleans) and `kurbo` (curve utilities) are evaluation candidates, not mandated dependencies. Benchmark robustness with islands, concave regions, tiny edges and realistic drawings before adoption.

`Program::Event::Arc` already exists. `OpPath::Seg` currently represents straight moves; if a native arc pilot needs it, introduce a compact arc variant compatible with current `PathBuilder`, shared emitter, source maps and replay. Respect the existing 48-byte `Item` size guard (e.g. boxed arc payload if justified), post capabilities, helical support restrictions, chord tolerance, rounding, direction and max sweep. Derive time/move representations through a shared and tested expansion, and prevent arc fitting from refitting already exact arcs. For unsupported posts, lower to bounded line segments once, never emit unsupported syntax. Do not claim V-carve parabolic branches can be exported as exact circular arcs.

### CV1 — Curve geometry foundation (M)

**Dependencies:** R4.0 baseline; independent of R4.1–R4.3 where interfaces do not overlap. **Files:** suggested `src/geometry/contour.rs`, `src/geometry/flatten.rs`, `tests/curve_geometry.rs`; use the geometry crate if extraction has landed.

- Implement validated line/arc contour types, segment iteration, length, signed area, reversal, rigid transforms, uniform scaling and reflection. Avoid duplicating existing ID and unit types.
- Implement bounded flattening with chord and quantization tolerances, a vertex budget, and explicit error reporting. Test major arcs and signed bulges, near-zero bulges, exact semicircles, closed seams and invalid input.
- Implement a polyline adapter from existing `LoopData.pts`; round-trip it without changing point order, duplicates policy or quantization. No persistence or CAM behavior change in this phase.
- Evaluate whether existing dependencies provide enough curve math. Document any proposed dependency, license, Rust minimum version, binary size and platform/Flatpak impact; do not introduce a dependency solely for architectural symmetry.

**Gate:** independent analytic area/length/sagitta tests; deterministic bounded flattening; existing import outputs and goldens unchanged. No new project schema.

### CV2 — Curve-aware import and design integration (L, split by source)

**Dependencies:** CV1 and stable Document/Parts edit contracts. Coordinate with the importer registry ([editing phase 6](editing.md#phase-6--importers-import-passes-and-checks-m)).

**6a: DXF pilot**

- Add transient curve output for DXF LINE, ARC, CIRCLE and polyline bulges. Preserve existing imported polyline output and metadata exactly while the feature is inactive.
- Handle INSERT, nested transforms, units, reflections and nonuniform scales; flatten unsupported transformed curves within an explicit tolerance. Preserve layers, path closure, shape assignment and document placement.
- Add fixture tests for both native contours and legacy-equivalent `pts`. Retain existing protections against malformed angles, unbounded allocation and pathological DXF input.

**6b: SVG pilot**

- Preserve supported circular segments when identifiable reliably; use bounded line approximations for general cubic/quadratic curves, or retain transient source curve data for future work. Do not claim arbitrary Béziers are exact circular arcs.
- Test transforms, viewBox, unit conversion, fill/closure semantics and existing imported-text behavior. Keep the existing flattening path as default until the integration gate is met.

**6c: document and persistence proposal**

- Write an explicit schema decision for native contours, authority and derived `pts`, including version policy and file-size impact. Obtain approval before changing saved files. Follow the current compatibility policy; do not restore obsolete readers.
- Route translate/rotate/scale/mirror, duplicate, arrays, Parts, node edits, trim, boolean and offsets through the authoritative geometry contract. Operations that cannot preserve a curve must deliberately replace it with a polyline. Prevent stale curve metadata after every edit.
- Integrate with stable IDs, command transactions, selection, start-point and tab anchoring, copy/paste, serialization, undo and redo. Use revisions/cache dependencies to invalidate native-curve changes.
- Audit hit testing, bounds, previews, geometry exports and operation membership. The user must see the actual contour being machined within the documented flattening tolerance.

**Gate:** unchanged default import and G-code output; native metadata retained through supported edits and save/load if persistence is approved; no dual-authority geometry. Existing project fixtures still load per current policy. Add an end-to-end mirrored DXF arc → document → undo/redo → save/reopen regression. Unsupported or lossy operations are explicit and tested.

### CV3 — Native arc pilot through existing CAM pipeline (L)

**Dependencies:** CV1/CV2 and [Bore](#bore-a-new-strategy-through-the-registry). Reuse Bore's native arc output if already available.

- Choose a small opt-in pilot: circular on-line operation or existing Bore output, not V-carve or general curved offsets. Establish a fixture and independent expected radii, endpoints, direction and depth.
- Extend existing `OpPath` only if necessary to represent an exact arc; retain compact item layout and current planner/emitter contracts. Lower to `Program::Event::Arc`; no new post engine.
- Test metric/imperial conversion, non-default work zero, full circles split according to capabilities, CW/CCW, max sweep, unsupported arcs/helix, machine limits, air lift and split source maps. For posts that cannot emit arcs, use bounded tessellation and verify endpoints and chord error.
- Keep generation, time estimation, simulation and replay aligned; independent text verification must not depend on generator or post internals. Compare tool-centre path and cutter swept area with reference geometry, not only G-code line counts.
- Benchmark line count, generation CPU time, memory, output size and estimated motion time. Preserve existing output for non-opt-in operations.

**Gate:** verified exact arcs on capable controllers, bounded fallback on others, correct replay and source mapping, unchanged existing goldens. Any new/changed opt-in goldens require documented rationale and review.

### CV4 — Geometry-kernel evaluation and closeout (optional M)

**Dependencies:** CV1–CV3. This is a decision gate, not permission for a wholesale kernel replacement.

- Compare current polygon kernel and one candidate arc-aware implementation on profile/pocket fixtures: lines/arcs, holes, acute corners, near-tangent and self-intersecting shapes, large coordinates, negative offsets and narrow channels.
- Record failure modes, Hausdorff/area error, determinism, time, memory, dependency footprint and licensing. Set per-operation acceptance limits before selecting a candidate.
- If a clear benefit exists, propose a separate scoped strategy pilot behind opt-in settings, with deliberate reviewed output changes. Otherwise keep `clip`/`i_overlay` and close the evaluation.
- Assess whether the curve representation reduces preprocessing cost on dense V-carve inputs. V-carve continues to consume validated polygon paths unless a future separate project proves equal or better safety and coverage. Do not weaken the radial margin or change graph pruning as a side effect of curve import.
- Update `docs/architecture/cam.md`, `docs/features.md`, `docs/testing.md`, roadmap and cross-links. Record the disposition of every historical proposal. The old `plugin-architecture` branch was archived by #55; deleting it is a maintainer decision.

**Gate:** documented adoption/no-adoption decision, no unfinished experimental runtime paths, accepted regression report and all current CI gates green.

## Verification matrix

| ID | Verification | Required in phases | Acceptance |
|---|---|---|---|
| V1 | Existing golden matrix and fixtures | All | Byte-identical existing G-code and notes unless explicitly approved for a feature. |
| V2 | Analytical geometry oracle | A1, Bore, CV1–CV4 | Independent depth, wall clearance, arc area/length and sagitta as appropriate. |
| V3 | Replayed G-code machining safety | A1, R4.2–R4.4, Bore, CV3–CV4 | Tool roles, pass increments, clearance, floor coverage and machine frame correct; no silent incomplete output. |
| V4 | Cancellation, caches and determinism | A1, R4.1–R4.3, Bore, CV2–CV4 | No stale/cancelled publication; every relevant input changes key; no unrelated invalidation. |
| V5 | Descriptors and note formatting | R4.1–R4.2 | One source of requirements; conditional fallback and unit/language formatting preserved. |
| V6 | Curve validity and bounded flattening | CV1–CV4 | Finite/valid input; maximum error and resource budgets proven; transformations preserve or explicitly flatten arcs. |
| V7 | Document and file round-trip | CV2–CV4 | Stable IDs, reference integrity, no stale metadata, undo/redo restores representation. |
| V8 | Native arc end-to-end | Bore (arcs on and off), CV3–CV4 | Controller-capability-aware emission, independent replay, source mapping and bounded fallback. |
| V9 | Architecture independence | All | No reader dependency on generator/post; GUI not in core geometry/strategy. |
| V10 | Packaging and CI | All, especially dependencies | Existing CI green; locked dependencies; Flatpak offline source list and platform packaging updated when required. |
| V11 | Performance | R4.0, R4.2, R4.4, CV1–CV4 | Same-host comparison; separate CPU time vs estimated machining time. Explain regressions rather than hiding safety costs. |

## Risks and explicit decisions

| Risk | Mitigation / decision |
|---|---|
| Regression from old V-carve skeleton | Do not merge algorithm; current implementation is authoritative. |
| Duplicate abstractions and parallel plans | Existing strategy/emitter/cache/Document/Note contracts are the single source. Link each task to the plan section that owns it. |
| Two persisted representations drift | Single authority; derived polyline invalidated or regenerated atomically; schema approval required. |
| False assumption that affine transforms preserve circular arcs | Only similarity transforms preserve circles; otherwise bounded approximation or supported alternative. |
| Unsafe provider or discretization | Independent full-segment clearance validation; preserve conservative bounds; fail closed on invalid/incomplete work. |
| V-carve output becomes faster at cost of unsafe increments or floor coverage | Compare safety and actual replayed coverage first; timing is secondary. |
| Cache key excludes native curve/tolerance or settings | Explicit read dependency audit and mutation tests. |
| Native arcs break post, simulation or replay | Capability-aware fallback; crosscheck with independent text reader; source-map tests. |
| Scope creep into CAD kernel | Pilot one operation and evaluate before adoption; keep general curved booleans optional. |
| Pending Document or model changes | Check open PRs touching `src/document/`, `src/model.rs` and `src/toolpath/`; rebase before implementation. |
