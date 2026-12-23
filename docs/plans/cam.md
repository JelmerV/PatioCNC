# CAM engineering

V-carve optimization (#95), explicit computational inputs with the staged pipeline (#98) and the V-carve clamp and collision refusals (#102) are integrated. Preserve [current safety contracts](../architecture/cam.md). R4 owns diagnostics, cancellation, typed preparation and orchestration. Its input restriction and pipeline split are already in place. Measure remaining stage costs and determinism. The old strategy skeleton and parallel plugin implementation are superseded. The private V-carve graph seam (`strategy/vcarve/graph.rs`) exists; extend it instead of adding a second medial provider.

Sections: R4.0–R4.5 restructure generation; [A1](#a1--analytical-v-carve-tests-sm) adds analytical V-carve tests; [Bore](#bore-a-new-strategy-through-the-registry) is a new strategy; CV1–CV4 are the [curve work](#curve-proposal). The [verification matrix](#verification-matrix) says which checks each needs. R0 is the [benchmark baseline](../reference/benchmarks/README.md). Stronger continuous floor coverage, post-simplification engagement proof and an audit of emitter-added motion remain open questions, not certified properties.

## R4.0 — Contracts and safety characterization

Inspect `src/toolpath/{mod,cache,oppath,plan,geom,emit,strategy,dressup}` and `program.rs`, `post/`, `verify.rs`, `replay.rs`, `crosscheck.rs`, `toolnum.rs`. Map each stage's inputs/outputs, machine-limit resolution, coordinate systems, safe Z, linking, passes, feed caps, tool roles, source map, timing, note ordering, cancellation and failure behavior. Inventory strategy reads against `OpKey`/plan start position and stale marks; missing dependencies are separate bug fixes with regression tests. Add analytical assertions for toolpath geometry, cut/rapid safety under modeled constraints, depth limit, invalid inputs, machine switching, ATC, cached/uncached and deterministic order. Use actual replayed text where applicable. The analytical V-carve tests in `tests/vcarve_optimization.rs` are mandatory. Characterize rounding (`to_fixed`, `to_fixed_exact`, decimal inputs and extreme values) before touching code; don't alter tie behavior. Golden equality remains necessary, not sufficient. Characterization and the A1 tests landed in [#200](https://github.com/JelmerV/PatioCNC/pull/200); the gaps it found are in the [session log](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-cam-foundations/cam.md).

## R4.1 — Structured diagnostics and cancellation

Extend existing `GenError` and `Note`/`NoteCode` rather than adding duplicate diagnostic systems. Introduce stable internal categories and contextual fields (operation ID/index, tool, invalid input, geometry, post, verification, cancelled), with source errors where meaningful. Keep public string wrappers for callers until migrated; localize at presentation boundary, and preserve existing visible text/ordering for structural PRs. Strategy descriptors and typed notes extend the existing `Strategy` registry and `opkind` settings table (Drill and V-carve pilot): geometry and tool requirements, stable note codes with units, one query shared by UI and validation; no second registry. Thread cancellation through planning as well as preparation; evaluate loops in path ordering, linking, clearing, relief, dressups, rendering and verification. Use cooperative checks at bounded useful intervals, check before cache publication and final output, distinguish cancellation from failure/empty result. Cache only complete valid prepared/planned values; never commit partial geometry. Preserve existing stale-job semantics and parallel ordering. Where an external geometry/post call cannot be interrupted, document max observed latency and bounded-work alternative. Test cancel before/during each expensive stage, no cache poisoning, subsequent valid regeneration, no stale export, exact output when not cancelled. Remove blanket toolpath `unwrap_used` allowance incrementally; for truly infallible operations document local invariants, otherwise return error. Validate public rounding precision domain without changing valid output. Test hostile numeric cases, indexing and empty paths; do not replace errors with silent default cuts. Start from the [R4.0 handoff](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-cam-foundations/cam.md#r41-handoff).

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

**R4.2a: option A, piloted on Drill and Pocket** (Pocket with its Corners tool is the multi-tool pilot). The contract the remaining strategies build on, in `strategy/mod.rs` and `input.rs`:

- `TypedStrategy` has an associated `Prepared` type. A blanket implementation adapts every `TypedStrategy` to the registry's `Strategy`, so migrating a kind edits only its own strategy file: no registry, pipeline or cache change.
- `prepare` returns `PreparedState { notes, state, bytes }`. The adapter stores the state marked with its strategy (`Prepared::of`) and `Prepared::state_of::<S>` is the only downcast. State made by another strategy is refused with an internal error naming the operation, even when both strategies use the same Rust type.
- `prepare` gets a `PrepInput`, which has no `PlanEnv`; `plan` gets the whole `OpInput` (a `PrepInput` and the `PlanEnv`). The prepare key is the serialization of `PrepInput`, so what a typed `prepare` can read and what its key is made from are one type.

**R4.2b, one strategy per PR:** Bore, Chamfer, Draw, Flute, Inlay (with Plug), Photo, Profile, Relief, V-carve. V-carve's arc guard, move audit and post-emission check also read its prepared state and use `Prepared::state_of` too. The last PR removes `Prepared::new`, makes `Prepared::inner` private and drops the source check `no_prepare_reads_the_planning_inputs`, which the types then replace.

## R4.3 — Generation orchestration (exclusive toolpath root lane)

Preserve the staged split in `pipeline.rs` introduced by #98: (1) expand/validate/resolved machine and inputs; (2) resolve keys/strategies and prepare misses in parallel; (3) plan sequentially from actual previous tool position, emit with existing emitter; (4) finish program/tool-number resolution/timing; (5) post-render and independent readback/crosscheck. Stage interfaces expose only needed context. Where still applicable, replace parallel vectors (`inputs`, `keys`, `strats`, `preps`) with per-operation work records or a typed equivalent that maintains operation order and error behavior. Do not reorder operations, cache miss behavior, notes, machine limits or post calls. Preserve machine capabilities, modal rules, safe retract/park, tool rack, work zero and output source mapping. No new IR, no duplicate emitter; use current `OpPath` and `Program`. Add tests for empty/failed/mixed operations, cache disabled/enabled, deterministic output across thread counts, source map length and line references, tool changes and independent readback. Keep root orchestration small enough to read as a pipeline; measure allocations and stage times against R0.

## R4.4 — Reusable machining primitives (extract only proven common semantics)

The [inventory](cam-primitives.md) says which steps repeat and ranks what to extract first. The [stock study](stock-aware-planning.md) is the separate design the inventory asks for before any universal stock simulator: it recommends against one (proposed, decisions open).

Inventory `plan.rs` job/ordering/cut routines, `geom`, `dressup`, pocket/profile/V-carve/relief and `rest.rs`. Identify repeated responsibilities, not merely identical syntax: depth schedule, path ordering and entry choice, safe linking/clearance, clearing regions/stock allowance, rest machining, finishing and feed caps. Document mathematical contracts, tolerances, coordinate frames, preconditions, returned guarantees, cancellation and failure. Extract one primitive at a time after two compatible callers or a clear tested need. Keep operation-specific safety decisions local; a V-bit variable radius is not a flat endmill radius. A shared depth scheduler must preserve operation-specific final pass and pass-depth policy. Linking must distinguish known cleared volume from fresh material; never assume XY clearance alone implies safe 3D passage. Preserve `dressup` roles and precedence. Do not introduce a universal DAG/stock simulator unless justified by a separate design. For depth-aware V-carve, align shared interfaces after its approved feature behavior (shallow roughing then full-depth finishing) is tested; do not rewrite or duplicate the algorithm here. Compare G-code and independent analytical properties; no optimization changes in extraction commits. Later intentional optimizations require explicit feature specs and approved fixture changes.

## R4.5 — Curve/kernel coordination and closeout

The [curve work](#curve-proposal) (CV1–CV4: one authoritative curve model with native Béziers, bounded flattening, design/import, and verified CAM accuracy) is independent feature work with its own correctness gates; do not block the R4 refactor on a complete curve kernel. [Bore](#bore-a-new-strategy-through-the-registry) is specified separately. Verify post capability and reader independence after any IR extension. Document new generation stages, cancellation boundaries, cache-key semantics and diagnostics contract; remove migration shims only after consumer audit.

## Roadmap and gates

| Phase | Gate | Parallel work |
|---|---|---|
| R4.0 | Analytical tests and fixture baseline (with [A1](#a1--analytical-v-carve-tests-sm)) | tests only; can run beside anything |
| R4.1a | Structured diagnostics/rounding tests and localized errors | serial over `GenError`/`Note` |
| R4.1b | Cancellable planning and no partial cache/export | serial first, then disjoint strategy loops |
| R4.2a (done) | Typed adapter pilot + restricted input/cache contract | coordinate with [R2.3 resolved operations](model.md#r23-settings-and-resolved-operations) |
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

**Status: implemented** (decisions C1 and C2 approved by the maintainer on 18 December 2026, below). **Size:** M. **Owns:** `src/toolpath/strategy/chamfer.rs`, its line in `STRATEGIES`, the kind `"chamfer"` in `src/opkind.rs` and the other places the [code layout](../architecture/cam.md#code-layout) lists for a new operation kind, the order and reach checks in `src/checks/sequence.rs`, `locales/`, the `opt-chamfer` golden case, `tests/chamfer.rs`. Same boundaries as [Bore](#bore-a-new-strategy-through-the-registry): not the pipeline root, not `toolpath/input.rs` or the cache keys; the strategy reads only its `OpInput` (the stock's thickness through its `ChamferSettings`). Older versions refuse the new kind (CHANGELOG entry). **Owed:** an air cut and a scrap-piece test with the maintainer before anything claims a clean edge on a machine.

Breaks the edge of a shape with a V-bit: the outside of a part, or the inside of a cut-out or pocket. It is the profile of that edge, offset away from the material and deeper, so the flank of the bit cuts the chamfer and the tip stays clear of it.

- **Settings:** the width of the chamfer on the top face, stored in `depth` (its height follows from the bit's angle; the card labels the row *Width*), the side (`side`: `"inside"`, none is the outside) and the overrun (`overrun`, mm deeper than the chamfer, 0 to 2; none is automatic). Model decision [M22](model.md#maintainer-decisions).
- **Tool:** a cone tool, `vbit`, `engrave` or `taper` (`toollib::has_angle`). Any other tool is refused (`tool.chamfer-needs-cone`). A new Chamfer takes the widest-angled cone tool there is.
- **Geometry.** With the overrun `e` as a depth and `r(y)` the tool's radius `y` above its tip (`ToolGeo::r_at`, the tip radius included), the tip runs on the edge offset `p = r(e)` away from the material, `D = h + e` deep, with `h` such that `r(e + h) − r(e) = w` (`w / tan α` for a sharp cone; a round tip is corrected through `r`). At the top face the bit reaches `2p + w` beyond the edge. `e = 0` puts the tip on the chamfer's lower edge, where a V-bit cuts worst (note `operation.chamfer-tip-edge`).
- **"Deeper if possible".** The automatic overrun is 1 mm (`opkind::AUTO_OVERRUN`); the maintainer asked for 1 to 2 mm where the bit allows, so a set overrun may go to 2 mm (`MAX_OVERRUN`). Either is lowered in 0.05 mm steps until the cone (`D` within `z_full`), the cutting length, the stock and, on the inside, the shape (its region shrunk by `p` is not empty, so the tip has a path; every point of that path is at least `p` from every edge, so no flank cuts past its own chamfer and the chamfer's width plays no part) allow it, with a note naming the first cause (`operation.chamfer-overrun-reduced`). A chamfer wider than the cone is refused (`tool.chamfer-too-wide`), not narrowed. Every Chamfer notes its tip offset, depth and reach (`operation.chamfer-reach`).
- **Clearance (C1, approved with a safety condition).** The overrun falls on the side away from the material, which the cut that clears that side (an outside or inside profile, a pocket, a bore) removes anyway. The strategy still reads only its `OpInput`; the reach is checked after generation (`checks::sequence`, finding *Chamfer cuts past the cleared side*): the band `reach` wide beyond the edge, within the stock (an edge on the stock's own edge reaches into air), must be inside what earlier operations clear at least `D` deep (a profile's band its tool's width beside its shapes, a pocket's or a bore's shape), within 0.1 mm. Clamps are covered as for every operation by the clamp findings on the moves.
- **Order (C2, approved).** A Chamfer added by hand goes last, as every kind. The maintainer's order is: the clearing cut first, then the Chamfer, and never a part cut loose before it is chamfered. `checks::sequence` warns (*Chamfer out of order*) when a Chamfer runs after an outside profile that cuts its part loose (through the stock, no holding tabs; the same shape or an outline containing it), or before an operation that clears the side it reaches into. A profile that holds the part with tabs or a skin may come first. Before a profile that cuts the part loose the Chamfer comes first and only the cut-loose warning remains.
- **Cut loose (maintainer, 18 December 2026).** An outside profile through the stock with no holding tabs (or tabs no lower than the cut, no wider than nothing, or placed by hand with none on its shapes) is always a warning (*Part cut loose*): leave tabs or a thin skin.
- **Acceptance (met):** analytic tests of tip offset, depth and reach for a sharp 90° and 60° bit and a round tip, and for each cause that lowers the overrun (`strategy::chamfer::tests`); the replayed G-code cut into a 0.05 mm height field has the chamfer's upper edge at the set width, its lower edge at the edge at `h`, outside and inside, and passes the independent read-back (`tests/chamfer.rs`); refusals for a flat tool and a too-wide chamfer; warm, cold and changed-overrun generation; the order, cut-loose and reach findings in nine arrangements; the `opt-chamfer` golden case on every post.

```text
Base:        origin/main 3d57ef2d (#223)
Scope:       The Chamfer operation kind and its strategy, card, order, reach and cut-loose checks and golden case; no change to toolpath/input.rs, the cache keys or the pipeline root.
Owns:        as the Owns line above; overlap with open PRs: U2a inspector (ai/workspace-editor-inspector) shares locales/ and the kind count in gui/src/main.rs only
Depends on:  C1 and C2 approved (18 December 2026)
Plan:        docs/plans/cam.md#chamfer-a-new-strategy-through-the-registry
Acceptance:  as the Acceptance bullet above; golden drift: one new case (opt-chamfer, 30 files), no existing snapshot changed
Verify:      shared contract (opkind.rs): full gate
Evidence:    [archived sprint-chamfer/chamfer.md](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-chamfer/chamfer.md)
```

**Decisions of the maintainer** (18 December 2026).

| | Decision | Answer |
|---|---|---|
| C1 | Clearance of the automatic overrun | **Keep it, and make it safe.** About 1 to 2 mm deeper where the bit allows, so the cut is cleaner; the tip then ends deeper and further out, so the clearance checks must account for that reach, and it should land on the side a pocket, outline or bore clears anyway. Implemented as above: the strategy stays on its own input, `checks::sequence` checks the reach against the earlier clearing cuts. |
| C2 | Where a Chamfer added by hand goes | **Last, with the order warning, as recommended.** The clearing cut first, then the Chamfer; a part is never freed and then chamfered: a cut-loose profile gets the Chamfer first, or a warning. Cutting loose always gets a warning: leave a skin or use tabs. |

[STEP import](step-import.md#chamfers-and-countersinks-s6) suggests this operation for the chamfers it detects.

## Curve proposal

The maintainer requested editable native Béziers and arcs together with measurable machining-accuracy improvements on 17 December 2026. The [native curves sprint](native-curves.md) supersedes this arc-only proposal. Its geometry/persistence, [package contracts](native-curves-work.md) and [accuracy specification](native-curves-accuracy.md) now own CV0–CV4. It preserves the R2.2, Document, polygon-kernel and existing Bore/native-arc contracts; no competing curve model or second toolpath pipeline. The headings below retain existing links. The sprint is proposed, not authorized to start.

### Curve model: one source of truth

See [geometry, persistence and editing](native-curves.md#geometry-persistence-and-editing-contract). The new model supports lines, exact circular arcs and cubic Béziers, with one authority per contour and approved versioned persistence.

### Kernel and native arc emission are incremental

See [curve-aware CAM and accuracy](native-curves-accuracy.md#cam-accuracy-is-a-release-gate-not-a-follow-up). Keep the existing polygon kernel and Bore arc IR; prove bounded lowering and independent readback. General curved kernel adoption remains conditional, but machining accuracy is mandatory.

### CV1 — Curve geometry foundation (M)

See [CV1a and CV1b](native-curves-work.md#cv1a--native-contour-math), after CV0 characterization.

### CV2 — Curve-aware import and design integration (L, split by source)

See [CV2a–CV2d](native-curves-work.md#cv2a--store-and-edit-native-contours): persistent geometry, curve-aware DXF/SVG import and actual curve authoring/interaction.

### CV3 — Native arc pilot through existing CAM pipeline (L)

See [CV3a–CV3d](native-curves-work.md#cv3a--cam-curve-input-and-accuracy-propagation). Native on-line arcs are a pilot, not the sprint endpoint; compensated profiles/pockets, V-carve/inlay and final-text accuracy must pass the new verification specification.

### CV4 — Geometry-kernel evaluation and closeout (optional M)

See [CV4a and CV4b](native-curves-work.md#cv4a--kernel-evaluation-and-design-tool-closeout). A separate kernel adoption is optional; the evaluation, implementation closeout, accuracy evidence and integration gate are required.

## Verification matrix

| ID | Verification | Required in phases | Acceptance |
|---|---|---|---|
| V1 | Existing golden matrix and fixtures | All | Byte-identical existing G-code and notes unless explicitly approved for a feature. |
| V2 | Analytical geometry oracle | A1, Bore, CV0–CV4 | Independent depth, wall clearance, arc area/length, sagitta and full-curve/chord deviation as appropriate. Native curve work also follows its [accuracy gates](native-curves-accuracy.md#verification-and-measurable-improvement). |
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
