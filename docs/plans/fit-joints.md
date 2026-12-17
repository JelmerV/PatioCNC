# Fit joints: joint detection and re-fitting

Approved (2026-12-16): the maintainer accepted the defaults of the [decisions](#decisions). Named **Fit joints** in the app and in the code (`src/fit_joints/`, generator and tool id `fit_joints`).

Downloaded flat-pack designs (laser boxes, egg-crates, tab-and-slot furniture) are drawn for one sheet thickness. PatioCNC
cuts them from whatever the stock is, so their slots, fingers and tabs must follow the stock's thickness, the fit the person
wants and the cutter. The maintainer's [slotfit](https://github.com/JelmerV/slotfit) does exactly this as a standalone
Python program; this plan ports its detection and adjustment into PatioCNC's core, in Rust, as a generator ([generators that
remember their settings](generators.md)): the detected joints of a design become adjustable sets that follow the stock
thickness, and their design (fit, anchors, which features take part) can be changed afterwards. The algorithms below follow
slotfit's specification (`docs/SPEC.md`, §5 and §6) and its tests. slotfit is the maintainer's own code: it is ported as
PatioCNC code, with no separate licence entry.

## Scope

- **Detect** in closed shapes (drawn, imported, or in a Part): the design thickness, and the features that depend on it:
  `finger_edge`, `slot`, `tab`, `notch`, `mortise` (v1, as slotfit §5.3), with confidence, stable keys and mates between parts.
- **Adjust** them to a target (the stock's thickness by default), a fit (clearance) and anchors, by edge moves (slotfit §6.8):
  straight segments move along their normals, vertices are re-intersected, untouched segments stay exactly as drawn, a joint
  (mated features) adjusts as a whole or not at all.
- **Remember**: the detected features, the person's overrides (feature off, own clearance, anchor) and the settings are saved
  as the group's generator record, so the design follows later thickness changes and can be reopened and changed.
- **Show** the detected features on the drawing (an overlay) and let the person switch them, in a tool window ("Fit joints…").

## Exclusions (v1)

- Captive nuts, blind housings, position links (slotfit §5.4, §6.6, §6.7): later increments, each with its own tests.
- Kerf compensation: PatioCNC's operations already offset by the cutter; slotfit's kerf step is a laser concern.
- Slotfit's importers, repair, templates, coupon and online server: PatioCNC has its own import path (Ext 6) and Box tool.
- Corner reliefs are not re-implemented: PatioCNC's `joints::reliefs` (dogbone, T-bone) is reused; slotfit's corner
  allowance and `auto` placement (§7.4, §7.5) are an increment that extends it.
- Curved walls: a feature with a curved wall is `not_adjustable` with the reason (slotfit's rule), except rigid round slot
  bottoms and stadium ends, which move with their line.

## Where the code stands

| Fact | Where |
|---|---|
| Shapes are integer polylines (1/1000 mm), arcs flattened into short segments; rectangles and circles keep `rc`/`cr` | `model::LoopData` |
| Finger joints made by the Fingers tool carry `FingerSpec` and follow the thickness through the registry | `src/generators/fingers.rs` |
| Dogbone and T-bone reliefs for a cutter | `joints::reliefs`, `tools::corners` |
| Generator registry with explicit parameters, Part scope and saved records | [generators plan](generators.md) 5f, 5g |
| Import passes that offer a tool without applying it | [editing plan phase 6](editing.md#phase-6--importers-import-passes-and-checks-m) |
| Overlays in paint order with a View switch | `gui/src/canvas/overlays/` |

## Design

### Geometry (J1)

Detection works on **segments**, not points: each closed polyline is turned into straight runs (collinear points within
`parallel_tolerance` merged) and **rigid runs** (a chain of short segments that approximates an arc: a round slot bottom, a
stadium end, a lead-in). A segment id is (shape id, index of its first point from the canonical start: the point nearest the
loop's bounding-box lower-left corner, walking counter-clockwise), so ids are stable across moves and reopening. Shapes inside
another shape of the same part (holes, mortises) belong to it; a part is an outer shape with its holes.

### Measures and the design thickness (J1)

As slotfit §5.2: U patterns give gap measures (the width of a notch) and step measures (the depth of a notch or a
protrusion); closed rectangles and stadiums inside a part give gap measures. Measures from 0.8 to 30 mm are clustered by
`cluster_bandwidth`; a gap-only and a step-only cluster close together pair up (`design`, `design_gap`: a built-in fit);
clusters are scored (count, both kinds, near a stock thickness of the machine's material list) and the best becomes the
first thickness group, others above a ratio become groups too. The person can type the design thickness instead.

Done in J1 (`src/fit_joints.rs` and `src/fit_joints/`). Both samples give 3.0 mm with slotfit's part, segment and measure
counts (the samples are joined with the app's Clean up; one measure each reads 2.98 or 3.02 mm, where Clean up closes
slotfit's deliberate 0.02 mm gaps on one end only). Keys are taken in a canonical quarter-turn frame, so moves, quarter turns
and copies keep them (slotfit's do not survive a turn); mirrors and other angles give new keys. A circle is one rigid ring
(slotfit: two arcs). The DXF importer now keeps a line drawn twice once (`dxf::join`), which the egg-crate sample needs.
Found: slotfit's rule reads a notch deeper than wide as a slot, so a Box tool box with fingers narrower than the stock
(the default 10 mm fingers at 12 mm) gives the finger width as the design thickness, in slotfit as here; the box tests use
fingers twice the stock, and the default case is pinned.

### Features, keys, confidence, mates (J2)

Detectors in slotfit's order (`finger_edge`, `slot`, `tab`, `notch`, `mortise`); a segment claimed by one feature is not used
again. Each feature has the record of slotfit §5.6 (kind, group, roles of its segments, measure, confidence, status), and a
**key**: a hash of kind, the part's size and its segment end points relative to the part's lower-left corner (rounded), so a
moved or copied part keeps its keys and an override applies to every identical part. Confidence and **mates** as slotfit §5.7
(cross-lap slots, a tab edge and its row of mortises, complementary finger edges); mates are recorded only when unambiguous.

Done in J2 (`src/fit_joints/detect.rs`, `detect/runs.rs`, `mates.rs`; `fit_joints::detect`). Feature counts and enabled flags
equal slotfit's on both samples (box: 24 finger edges; egg-crate: 24 slots) and on Box tool boxes at 6, 12 and 18 mm.
Mates go further than slotfit, which records none on these samples because copies make every candidate ambiguous: a group
of candidates that splits into two equal, fully matching sides is one joint (`Mate`: cross-lap, tab row, fingers), and
candidates on a copy of the feature's own part are dropped when another kind of part offers one. Finger edges match by
step positions measured from the edge's middle (a box bottom's edge is shorter than its wall's). Statuses: slotfit's
ambiguous cases, plus not adjustable for a curved slot mouth, a curved slot bottom that is not a half circle, and a stadium
with other ends; J3 adjusts features that are enabled and Ok. Left out: slotfit's split-run merge (captive nuts) and
feature ids (keys and the order stand in). A tab and the notch it stands in on another part's edge are a joint too (`MateKind::TabNotch`, matched as finger edges are): the corners of a Box tool box whose edges hold one tab. A feature without a mate starts switched off whatever its confidence (S6); the person switches one on in the window ("Joints one by one"), kept as `on` in the record's override for its key. The two sides of a joint need not be of equal size, so part of a design selected keeps its joints. The confidence penalty applies to the sum clamped to 1, so a penalised feature is at most 0.4 and off (slotfit: 0.5 with every bonus, on).

### Adjustment (J3)

As slotfit §6.1–§6.3 and §6.8, per thickness group: `target` (default: the stock's thickness), `fit` (press, snug, slip,
loose or custom clearance; router values, since PatioCNC cuts with a router), `width_anchor` (centre, left, right),
`depth_anchor` (keep outside, keep inside), `depth_offset`. Width features get `w = target + clearance`; depth features
`d = target + depth_offset`; each feature becomes edge moves; regeneration moves lines, re-intersects vertices, refuses
conflicts and collapsing segments (the feature and its joint keep their geometry, with the reason); untouched segments are
unchanged. The result is deterministic: the same design and settings give the same points.

Done in J3 (`src/fit_joints/adjust.rs`, `adjust/regen.rs`, `moves.rs`; `fit_joints::adjust`). On the samples and a Box tool
box the points match slotfit within 0.005 mm with equal point counts (one contour per sample differs by up to 0.03 mm
where Clean up closed slotfit's 0.02 mm gaps differently). Press fit at the design thickness returns the shapes
bit-identical; a box refitted from 6 to 9 mm re-detects as 9 mm and refitting back gives the Box tool's shapes again.
Deviations: walls are squared only for features that move, so refused and unchanged features stay exactly as drawn;
features left out keep their segments in place; rounded corners beside a straight slot bottom translate; a moved line
meeting an untouched curve cuts into it; failures that touch no feature's move blame every feature moving that contour;
the round limit is n + 1 instead of 64. After the contours are rebuilt, each changed one is checked as a whole (`adjust/crossing.rs`): an outline that would cross or touch itself, or a hole that would leave its part or reach another hole, withdraws the features that moved there (slotfit has no such check). A refitted shape loses `cr`, `el` and `fj` (and `rc` unless it is still that
rectangle): J4 takes over shapes the Fingers tool made, so their finger record must give way to the fitted set.

### As a generator (J4)

A `fit_joints` generator (registry, [generators plan](generators.md)): one set per fitted group of shapes (a group or a Part
whose record is `Fitted`). The record keeps the **design as drawn** (the original outlines, so every refit starts from the
drawing and never from an earlier refit: no drift), the groups' settings, the detected features by key with their
overrides, and a fingerprint of the drawn design. It reads `StockThickness` (when `target` follows the stock) and its own
settings; a thickness change refits in the same step, ids kept; an explicit edit (the tool's OK) re-detects or re-fits with
new settings. A member changed by hand since (other than moved, turned or mirrored as a whole, found as for fingers) detaches
the set with a note, or with "Fit joints…" again detects afresh from the shapes as they are.

Done in J4 (`src/model/generated/fit.rs`, `src/generators/fit_joints.rs`, `src/commands/fit_joints.rs`). The record
(`{"kind": "fit_joints", "v": 1, ...}`) keeps the drawn design (id, points, and `rc`/`cr`/`el` where drawn), the typed
design thickness, one settings entry per thickness group (no `target_mm` means the stock), overrides by feature key, the
thickness it was last fitted at (`t`) and a fingerprint of that output. Detected features are not saved: they are detected
again from the drawn design, which is deterministic. The set's frame is found by a point-by-point least-squares fit of the
rebuilt last output (members and point order are known), so a whole-set move, any turn or a mirror keeps the set; a member
moved alone detaches it, as a hand edit does (boxes locate each plate on its own: per-part locating is a follow-up if
designs rearranged for nesting should keep following). The explicit refit (`commands::fit_joints::refit_set`) takes the
settings directly, not through a form. Copies are loose (as the box); a Part made from the whole set keeps its record.

Record version 2 (maintainer decisions, 2026-12-17). The record also keeps the shapes as last fitted (`last`: id and
points of each member, in the design's frame). A refit lays those onto the members to find the set, then fits the stored
design at the new thickness and stores the new output, so a later build whose fit moves a point differently still finds
the sets an earlier one made; the "fitted by another version" dead end is left only for version 1 records, which keep no
last shapes: their last fit is made again once, the old way, and the first refit that finds the set writes version 2. The
fingerprint `fp` and the override keys are written as 16 hex digits (`model::generated::hex64`; the numbers version 1
wrote are still read). An older build drops a record of a version it does not know, and with it the drawn design: accepted
([compatibility policy](../legacy.md)).

Follow-ups done after J5 (`src/generators/fit_joints/{memo,seed}.rs`). The last detections and fits are kept per thread
and found by comparing the whole design, the settings and the thickness, so the plan, the window and the overlay share
one detection and one fit per typed value, and moving the selected set fits nothing. A new set made of shapes that are
members of a fitted set starts from that set's drawn design, put where the set stands (`seed`), so adding a shape keeps
the drawing; a set changed since is taken as it is, with a warning in the plan. A whole plain group that is fitted stays
that group (`commands::fit_joints::regroup`). A member's point may lie 12 µm from where the frame puts it (the rounding of
about a hundred turns since the last fit). A set that cannot be found says why in the window and can be fitted afresh
from its shapes as they are (`commands::fit_joints::fit_afresh`).

### Interface (J5)

- **Fit joints…** (a registered shape tool on the selection, or on an imported group): shows what was found ("3.0 mm design,
  24 finger edges, 4 slots, 2 parts with tabs"), the design thickness (editable), the target (the stock, or a number), fit,
  anchors, and per feature on/off and own clearance (click a feature in the drawing while the window is open). OK writes the
  record and the fitted shapes as one undo step.
- **Overlay** `joints`: the detected features of the selected fitted set, coloured by kind, dimmed when off, red with the
  reason when not adjustable; hovering shows the measure and its mates.
- **Import pass** (Ext 6): an import whose shapes hold at least one thickness group with enabled features offers
  "Fit joints to the stock" (never applied automatically).

Done in J5 (`src/tools/fit_joints.rs`, `src/tools/fit_joints/found.rs`, `gui/src/fitjoints.rs`,
`gui/src/canvas/overlays/joints.rs`). OK on a selection commits the tool's plan (a new `PlanEdit::Group` with the record,
the same edit as `commands::fit_joints::fit_selection`), so preview and OK agree and a stale plan is refused; opened on a
fitted set it shows the saved settings and OK refits it (`refit_set`). One form for every thickness group. Per-feature
on/off and a preset fit are chosen in the window's "Joints one by one" list, by key (every copy follows), and are kept as
a form value the renderer leaves out (`settings::When::Own`). Not yet: clicking a feature in the drawing to switch it (a
canvas session would take clicks from selection) and a custom clearance per feature. The overlay colours kinds with the
operation hues; dashed and dimmed when left as drawn, the error colour when not adjustable or refused. The import offer opens this same tool from the import banner.

## Decisions

- **S1 Where it applies.** On any closed shapes, through the tool; plus the import offer through Ext 6 import passes.
- **S2 What a fitted set saves.** The drawn design (original outlines) in the record, so refits never drift. It
  doubles the saved points of a fitted design; the alternative (refit from the current shapes) drifts with rounding.
- **S3 Fit presets.** Slotfit's router values (press 0.00, snug +0.10, slip +0.20, loose +0.40 mm).
- **S4 Name.** "Fit joints" in the app; `fit_joints` in the code (`src/fit_joints/`, `tools::fit_joints`, the `fit_joints` generator, the `joints` overlay).
- **S5 Test corpus.** slotfit's sample designs (`box-3mm.svg`, `egg-crate-3mm.dxf`) and their expected counts
  in `tests/fixtures/fit_joints/`, plus designs made by PatioCNC's own Box and Fingers tools.
- **S6 Features without a mate.** A feature without a mate starts switched off (maintainer, 2026-12-17): a lone hole,
  step or boss about a sheet in size is more often a feature of its own than half a joint. slotfit goes by confidence
  alone. Features in a recognised joint keep the confidence rule.

## Increments

Each one PR, in order. J1–J3 are core only (no GUI, no file format); J4 needs the generators plan's 5f and 5g.

| Step | Needs | Files | Acceptance |
|---|---|---|---|
| J0 decisions | — | this page | S1–S5 answered (done) |
| J1 segments, measures, thickness | J0 | `src/fit_joints/{mod,segments,measures,thickness}.rs`, `tests/fixtures/fit_joints/` | design thickness of the corpus as slotfit finds it (3.0 mm for both samples); measures and clusters for a PatioCNC box at 6, 12, 18 mm; keys stable under move, turn and copy |
| J2 detectors, keys, confidence, mates | J1 | `src/fit_joints/{detect,mates}.rs` | feature counts of slotfit's expected files (box: 24 finger edges; egg-crate: 24 slots); enabled features; mates of a box's finger edges and an egg-crate's cross-laps |
| J3 adjustment | J2 | `src/fit_joints/{adjust,moves}.rs` | box sample refitted to 4 mm: every slot width `4 + clearance`, finger depth 4, untouched segments identical; anchors; a conflict rolls back its joint with the reason; deterministic output |
| J4 generator and record | J3, generators 5f and 5g | `src/generators/fit_joints.rs`, `src/model.rs` (record variant) | thickness change refits from the drawn design in one undo step, ids kept; round trip 3 → 4 → 3 mm gives the drawing back; hand edit detaches; record round-trips |
| J5 tool, overlay | J4 | `src/tools/fit_joints.rs`, `gui/src/canvas/overlays/joints.rs`, toolhost form | tool contract tests (E1, E2); overlay memo; screenshots of the window and overlay in both themes |
| J6 later | J5 | — | captive nuts, position links, blind housings, corner allowance and `auto` relief placement |

Rollback: J1–J3 add a module nothing else calls; J4 and J5 are one registry entry and one tool entry each.
