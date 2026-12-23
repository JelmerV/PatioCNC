# Native curves — package contracts

The [native curves sprint](native-curves.md) defines scope, readiness, decisions and geometry/interaction. The [accuracy specification](native-curves-accuracy.md) defines CAM and acceptance. Use these contracts on the authorized target branch; see the parent plan for the dependency graph and serial ownership policy. No package is claimed by this planning PR.

### CV0 — Baseline and contract audit

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Read-only inventory of every geometry reader/writer, importer, tolerance, operation and precision policy; capture comparable legacy exports, oracle fixtures, tolerances and performance; record current open-plan status and obtain decisions for CV1. No production changes.
Owns:        New curve fixture/benchmark/oracle files under tests/ and examples/ (registration coordinated); native curve plans for recorded decisions; no shared source. Overlap with open PRs: verify at claim.
Depends on:  Authorized CV0 claim; no implementation prerequisites.
Plan:        docs/plans/native-curves-work.md#cv0--baseline-and-contract-audit
Acceptance:  Baseline hashes, maximum signed/unsigned errors and per-stage budget proposal, coverage of every consumer (including actual document writers), baseline failures and agreed improvement/latency thresholds. Legacy goldens unchanged.
Verify:      docs for inventory; leaf for new fixture tests
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV1a — Native contour math

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Introduce validated line/arc/cubic contour vocabulary and exact evaluation, split/reverse, transforms, bounds/length and node address contract. No persistence or consumers changed.
Owns:        New src/geometry/ curve modules (or existing R2.2 geometry module), its module registration and isolated geometry tests. Overlap with open PRs: verify at claim.
Depends on:  CV0 and CVD1, R2.2 vocabulary; check existing geometry owner.
Plan:        docs/plans/native-curves-work.md#cv1a--native-contour-math
Acceptance:  Independent analytic length/area/extrema/arc and cubic evaluation, de Casteljau split equivalence, reflection, invalid/range tests; legacy goldens unchanged.
Verify:      shared contract
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV1b — Certified lowering and budgets

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Implement bounded deterministic adaptive curve lowering, checked integer conversion, topology/refusal diagnostics, budgets and cancellation; characterize independent reference errors. No native files or machining output yet.
Owns:        Geometry lowering submodule and tests; diagnostic types only if coordinated with R4 owner. Overlap with open PRs: verify at claim.
Depends on:  CV1a, CVD3, relevant R4.0/R4.1 contracts.
Plan:        docs/plans/native-curves-work.md#cv1b--certified-lowering-and-budgets
Acceptance:  Whole-segment deviation bound, cusps/backtracking and near-degeneracy, signed arcs >180°, extreme radii, projection quantization, cancellation/resource refusal and deterministic legacy adapter; no golden drift.
Verify:      shared contract
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV2a — Store and edit native contours

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Land schema, authority, validation, compatibility, typed document edits, transformation/expansion, geometry query and invalidation/consumer adapters. Keep native authoring hidden until shared contracts pass.
Owns:        src/model.rs, src/persistence/, src/legacy.rs where required, src/document/, src/commands/, src/history/, src/expand*, src/parts*, relevant core shape/legacy reader-writer adapters and persistence tests; one shared-model owner. Overlap with open PRs: verify at claim.
Depends on:  CV1a/b, CVD2/CVD4, stable Document/Parts/linked/generator editing contracts.
Plan:        docs/plans/native-curves-work.md#cv2a--store-and-edit-native-contours
Acceptance:  Old project fixtures stable; current native round trip, older version refuses, transforms, duplicate/undo/reverse, stable IDs, anchored tabs/start, Part expansion, linked refresh, locked geometry and explicit destructive conversion; no legacy golden drift.
Verify:      shared contract
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV2b — DXF native import

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Preserve DXF analytic curves and compatible spline spans; explicit bounded/refused unsupported geometry through current importer registry.
Owns:        src/dxf.rs and DXF importer leaf; fixtures/tests and translated import diagnostics coordinated with registry owner. Overlap with open PRs: verify at claim.
Depends on:  CV2a, Ext 6 importer contract.
Plan:        docs/plans/native-curves-work.md#cv2b--dxf-native-import
Acceptance:  LINE/ARC/CIRCLE/bulges/splines, knots/weights/INSERT nesting and transforms/units, invalid/unsupported diagnostics; new curve import oracle and legacy geometry regression. Any intentional new-import difference explained.
Verify:      leaf; shared contract if touching shared importer
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV2c — SVG native import

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Preserve supported SVG curve segments with exact or bounded source conversions, including transforms, text and circle semantics. No parallel importer.
Owns:        src/svg.rs and SVG importer leaf; fixtures/tests; import registry/strings serialized. Overlap with open PRs: verify at claim.
Depends on:  CV2a, Ext 6 importer contract.
Plan:        docs/plans/native-curves-work.md#cv2c--svg-native-import
Acceptance:  SVG cubic/quadratic/lines/arc transformed or explicitly bounded, viewBox/fill/closure/layer and text regression; invalid/hostile input; any intended new-import change reviewed.
Verify:      leaf; shared contract if touching shared importer
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV2d — Curve authoring and editing interaction

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Path and node tools, native segments and handles, snapping/typed values/measurements, integrated editing affordances; no layout redesign or solver.
Owns:        gui/src/canvas/ tools, sessions, rendering/memos and node tests; gui action/locale edits serialized; core named commands/query additions coordinated with CV2a. Overlap with open PRs: verify at claim.
Depends on:  CV2a and workspace integration merged, approved interface contract.
Plan:        docs/plans/native-curves-work.md#cv2d--curve-authoring-and-editing-interaction
Acceptance:  Create mixed open/closed shape, exact line/arc/cubic edit, click-drag and modifier tests, same preview and commit, keyboard/undo/cancel, locks, light/dark/min-width screenshots; native fixture saves/reopens; legacy goldens unchanged.
Verify:      shared contract if touching core; otherwise GUI leaf plus screenshots
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV3a — CAM curve input and accuracy propagation

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Resolve native curve + bounded kernel input for every contour consumer; include accuracy budget and validation/stale/cache contract; no exact arc strategy change yet.
Owns:        src/toolpath/input.rs, cache.rs, pipeline.rs or narrow geometry adapter, stale/diagnostics and consumer adapters; one coordinated root/cache owner. Overlap with open PRs: verify at claim.
Depends on:  CV1b, CV2a, relevant R4 diagnostics/input/cache contracts and approved CVD3.
Plan:        docs/plans/native-curves-work.md#cv3a--cam-curve-input-and-accuracy-propagation
Acceptance:  Cold/warm/no cache deterministic; curve-only and tolerance changes invalidate, unrelated edits do not; cancel/refuse invalid without partial output; all legacy goldens unchanged; every strategy sees validated projection or explicit refusal.
Verify:      shared contract
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV3b — Native motion and post gate

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Native arcs for on-line Profile and Draw, adaptive cubic lowering, verified final-text precision and capability fallback; establish reusable native-motion path for compensated lane.
Owns:        src/toolpath/strategy/profile.rs and draw.rs, oppath.rs, emit.rs, motion/plan seams, src/post/ only where necessary, independent reader/check tests; shared IR/post owners serialized. Overlap with open PRs: verify at claim.
Depends on:  CV3a, Bore native arc path, CVD5.
Plan:        docs/plans/native-curves-work.md#cv3b--native-motion-and-post-gate
Acceptance:  Independent replay endpoints/depth/sweep/clearance, exact capable arcs and verified fallback, G-code quantization/units, post too coarse refusal, source map/arc guard/legacy Bore and golden regressions. New on-line fixtures meet preregistered improvement. Thresholds: the approved on-line rows of the [CV0 record](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv0.md#improvement-thresholds-for-cv3), with paired-run latency evidence.
Verify:      shared contract
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV3c — Compensated profile and pocket accuracy

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Analytic circular compensation and eligible verified mixed segments; validated general polygon fallback; finishing and pocket accuracy without new kernel.
Owns:        Profile/Pocket strategy leaves and shared geometry/dressup only if explicitly claimed; compensated oracle fixtures/tests. Overlap with open PRs: verify at claim.
Depends on:  CV3a/b (shared motion frozen).
Plan:        docs/plans/native-curves-work.md#cv3c--compensated-profile-and-pocket-accuracy
Acceptance:  Circle/mixed profile inside/outside with allowance/tabs/pass/ramp, circular pocket finishing and islands/narrow channels; replayed cutter wall and topology, actual numeric improvement gate; no silent overcut or old golden drift. Thresholds: the approved compensated rows of the [CV0 record](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv0.md#improvement-thresholds-for-cv3), with paired-run latency evidence.
Verify:      shared contract
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

Carried from CV3a (its [devlog](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv3a.md#increment-2)): the kernel share. Compensated
toolpaths thin offsets at 0.02 mm and chord round joins at 0.01 mm (`toolpath/geom.rs`), which alone spends the default
budget (CV0). Tightening that for native input, measured against these thresholds and the paired-run latency limit, is
CV3c's to claim together with the shared offset helpers.

### CV3d — V-carve/inlay and remaining contour consumers

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Preserve guard/stock evidence, account for curve uncertainty in wall/depth/clearance and audit all other contour strategies, no V-carve algorithm rewrite.
Owns:        V-carve/inlay strategy leaves, arc guard and other audited consumers where required, shared math only by serialized claim, analytical fixtures/tests. Overlap with open PRs: verify at claim.
Depends on:  CV3a/b and reviewed accuracy contract; parallel with CV3c only if files/contracts disjoint. First, on the unchanged parent, measure the curved V-carve baseline that CV0 left owed and have its ≥ 25 % threshold approved ([CV0 record](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv0.md#still-owed-by-cv0)).
Plan:        docs/plans/native-curves-work.md#cv3d--v-carveinlay-and-remaining-contour-consumers
Acceptance:  Curved V-carve width/depth/wall improvement and floor coverage, inlay/plug gap, narrow/concave cases, independent replay/clamps/stock safety, guards and goldens; explicit refusal case.
Verify:      shared contract
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV4a — Kernel evaluation and design tool closeout

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Evaluate existing polygon kernel and at most one justified candidate for curved offsets/booleans, close unsupported design tools with safe conversion/refusals; document adoption or no-adoption. No wholesale dependency/kernel replacement.
Owns:        Benchmark/evaluation tests and design primitive leaves that need audited curve handling; coordinate with CV2a and any remaining CAM owners; no global kernel adoption in this package. Overlap with open PRs: verify at claim.
Depends on:  CV1–CV3, CV2 consumer audit.
Plan:        docs/plans/native-curves-work.md#cv4a--kernel-evaluation-and-design-tool-closeout
Acceptance:  Compare Hausdorff/signed wall/area errors, topology, degenerates, memory/time, licensing/MSRV/platform; make reviewed retain/adopt-separate-pilot decision; every design tool preserves native or explicitly converts/refuses with tested accuracy.
Verify:      leaf or shared contract according to actual code modified
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

### CV4b — Integration, evidence and release readiness

```text
Target:      <authorized sprint integration branch, or main for approved standalone work>
Base:        <origin/target SHA at claim>
Scope:       Integrate all approved packages, independent end-to-end software verification, performance/accuracy comparison, feature docs, sample/coupon and physical validation status. No unapproved release action.
Owns:        New end-to-end fixtures/sample project/coupon, docs/features/, architecture, compatibility and roadmap closeout; integration-only fixes claimed separately. Overlap with open PRs: verify at claim.
Depends on:  CV2b/c/d, CV3b/c/d, CV4a and all earlier gates.
Plan:        docs/plans/native-curves-work.md#cv4b--integration-evidence-and-release-readiness
Acceptance:  All accuracy/safety gates and full workspace/native smoke/checks pass on candidate SHA; cache/independent replay/golden diff and performance reports; verified feature docs; hardware evidence recorded or explicitly owed. No experimental parallel paths or unverified claim.
Verify:      integration
Evidence:    <commands, exact SHA, outputs, skips, accuracy and golden diff at completion>
```

CV4b also fixes the known items CV3d recorded (the maintainer, 19 December; [recorded decisions](native-curves.md#recorded-decisions), [CV3d record](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv3d.md#known-items)): some V-carve rows with a flat depth, native rows with a 150° V-bit in inch, and rows with a tipped V-bit leave their walls past 0.02 mm. CV4b brought them within the job accuracy, and `tests/curve_vcarve.rs` holds every row to 0.02 mm ([CV4b record](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv4b.md#v-carve-known-items)). The closeout review ([CV4b review record](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv4b-review.md)) found every accuracy threshold held and legacy output unchanged, but blocked the import default switch: Clean up drawing did not join curve shapes. The maintainer chose (21 December) to have Clean up join curve shapes and then switch; the last CV4b package did both, with imported circles made native and the SVG reader's bound on cubics replaced by each cubic's own ([review record](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv4b-review.md#import-default-blocked)).

