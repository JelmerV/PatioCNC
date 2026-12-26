# CAM and machine safety

## From a project to a file

```
ProjectData ──► toolpath::generate ──► Program (IR: events) ──► post (engine + package) ──► G-code text ──► file
                    │ asks post::for_machine          │                     │ source map: line → event
                    │ for the Caps first              │                     ▼
                    │                                 └──────► crosscheck ◄── verify::read (the text, read back)
                    ▼                                                          ▲
               moves, time estimate                                  ATC checks (verify::AtcCheck)
```

1. **Generator.** `toolpath::generate` walks the operations and pushes `Event`s (rapid, feed, tool change, spindle, dwell, stop,
   comments, program start and end) into a `Program` (`program.rs`). It asks the machine's post for its capabilities first
   (`post::for_machine` → `Caps`: who changes tools, who runs the spindle, work offsets, arcs) and holds no dialect branches. Tool
   numbers and length offsets come from the machine's rack (`toolnum`).
2. **Post.** The machine's post renders the program: one engine (`post/engine.rs`) runs a post package (a TOML manifest with templates,
   `post/manifest.rs`, `template.rs`), a built-in or the machine's own. It fits arcs on the numbers as written, applies the word modes
   and writes the start and end code; it returns the text and a source map (which event wrote each line).
3. **Read back.** Before anything is saved, the text is read back on its own: `verify::read` parses it with the post's description of
   its own words (`ReadBack`: comment style, dwell unit, tool-change form), `crosscheck` compares the moves it read with the program's
   motion events in order, and for a tool changer `verify::AtcCheck` checks every change (the spindle stopped by one `M5`, a `G43` with
   the tool's `H` before the first Z move, X and Y before Z after the change). A post that drops, swaps, mis-scales or bends a move, or changes a tool unsafely, stops the export.

**The independence rule:** `verify`, `replay` and `crosscheck`'s reader see only the final text. They share no code with `toolpath`
or the posts (not even a number parser), so a mistake in the generator or a post cannot hide itself in the check. `crosscheck` gets
the program's events from the generator, but pairs moves by order, never through the post's source map, which a broken post could
get wrong. What the replay needs from the project (where the work zero is, how a stop line carries its message, a tool's name as a
comment writes it) it works out itself; the move record it builds, like the generator, is plain data in `moves`. That plain data (the
IR, `moves`, `role`, `motion` timing) and the readers themselves (`verify`, `replay`, `crosscheck`, the text side of `summary`) live in the
`patio-verify` crate, which depends on nothing: neither core nor any external crate. Core keeps facades of the same names that add
the app's language and the project adapter. Two tests hold it:
`tests/dependency_boundary.rs` checks from `cargo metadata` that `patio-verify` has no dependency of any kind and no build script,
and that core depends on it by path; `tests/independence.rs` reads the crate's source and fails on any `patiocnc_core` path or any
`#[path]` / `include!` of another file, and reads core's facades and fails on any path into `toolpath` or `post`, naming the line.


## Code layout

**`toolpath`.** `generate(&ProjectData, Units) -> Output` and `generate_cached(&ProjectData, Units, &Cache, &Cancel)` (`src/toolpath/`: `mod.rs`, `pipeline.rs`, `input.rs`, `cache.rs`, `oppath.rs`, `emit.rs`, `geom.rs`, `plan.rs`, `order.rs` (the route over an operation's shapes), `runs.rs` (piece by piece: every stage of one shape, then the next), `dressup/`, `strategy/`): each operation kind is a `Strategy` registered in `STRATEGIES` (profile, pocket, V-carve, flute, drill, bore, chamfer, inlay, relief, photo, draw) that prepares position-free geometry in parallel (cached by `OpKey` in a bounded LRU). A strategy reads only its `OpInput`, resolved once per operation from the expanded project by `toolpath::input` out of minimal computational types (the operation's resolved settings, `Contour`s that show only a shape's outline, closed flag, circle and point marks and start point, resolved manual tabs, `OpEnv` with stock size, safe height, air flag and limits, and only for the kinds that read them a `HeightMap` without the model's name, the `ToolChoice`s the too-wide-tool advice names and, for V-carve, a `PlanEnv`: the machine copy's raw travel and holder before normalization (`None` with no machine selected), the effective travel and holder, the stock, the clamps and the motion model as `MotionEnv`), never `ProjectData`, `Machine`, `LoopData` or `Relief`. A native shape (CV2a) is read at the job accuracy's motion share (`toolpath::accuracy::Budget`, a quarter of the project's `job.acc`, 0.02 mm by default): at the default its derived points are used as they are, otherwise its contour is lowered again once, there, and an operation whose curve would need too many points is refused (`Diag::CurveTooFine`); its `Contour` also shows the curve, its bound `ce` and that tolerance, all three in the prepare key, while a legacy shape's serialization is unchanged. A job accuracy out of range refuses the generation; a native shape whose `ce` exceeds the source share is warned about. A native shape whose segments are all arcs of one circle is a circle (`Contour::circle`, within 0.001 mm): Drill drills its centre and Bore cuts it as drawn, while round-looking cubics are not taken for holes; the Circle tool draws such a circle (two half arcs, `Contour::circle_of`), and legacy circles keep their `cr` mark. Compensated Profile and Pocket walls offset through `geom::Kernel`: 0.01 mm round joins and 0.02 mm thinning for an operation of legacy shapes, as always; for one that cuts native shapes, joins and thinning that together stay within the kernel share (CV3c): every wall ring, a rest tool's first ring and the trochoidal loops that reach the wall (offset twice, so in the worst case a little over the share, within the job accuracy); rings inside the first keep the legacy thinning. A V-carve or Inlay whose closed shapes are all native reads them again at 0.0005 mm (`vcarve::native`): the V-carve cone keeps that reading's bound plus the final text's rounding from the walls instead of the fixed 0.006 mm margin, and the Inlay offsets at the kernel share (CV3d). A V-carve's wall paths, whose cone meets the wall at the stock top (the offset rings of a bit that is not a sharp cone, and a floor's perimeter), are offset and thinned at the kernel share: the job's for native shapes, the default job accuracy's (0.005 mm) for legacy ones; a native region's path is simplified within the motion share (CV4b); the raster candidate gets passes for what it leaves itself, the rings and the connected contours those of the rings. The medial axis leaves an edge inside a V-carve's floor to the floor passes, so those passes hold every point of the floor to its cusp, less a part narrower than 0.02 mm beyond their reach, which may stand up to 0.01 mm / tan(half angle) higher (0.157 mm on a 30° bit at the default 0.12 mm cusp; a sliver pass the walls leave no room for is skipped, and its part keeps what the floor passes leave): where the perimeter and the rings leave a part of the floor (a sliver narrower than two stepovers, a ring's corner) more than 0.02 mm wide outside their reach, a pass along it (`vcarve/sliver.rs`) is cut as a detour from the nearest floor pass (CV4b); the raster candidate gets passes for what it leaves itself, the rings and the connected contours those of the rings. Which tool fills each of an operation's roles by kind is `role::ToolRoles`. The resolution builds the operation's `opsettings::ResolvedOp` (`OpInput::op`, read through `OpInput::resolved`): its effective settings and tools, from its authored parameters, the tools of its roles held to the machine's limits and `OpEnv` alone; the parameters and tools themselves are not handed out. Every strategy reads its settings only from it, and `prepare_cut` reads no operation settings at all: the tool, heights, pass depth, ramp and direction every cutting kind shares come from its `CommonCutSettings`, the walls, tabs and clearing from a Profile's or Pocket's settings, and the V-carve passes its own flat depth (`opsettings::tests::strategies_read_only_resolved_settings`, `settings_are_resolved_once`). An `OpInput` is a `PrepInput` and, for V-carve, the `PlanEnv`. A strategy with prepared state of its own type is a `TypedStrategy` (Drill and Pocket so far, R4.2): its `prepare` gets only the `PrepInput`, and one adapter in `strategy/mod.rs` makes it a `Strategy`, stores its state for the cache and refuses state another strategy made. Three keys come from that input alone (`cache`): the prepare key hashes the `PrepInput`, whose serialization names every field, and the language (`prep_key`), in which the operation is its kind and `ResolvedOp`, so a setting its kind does not use keeps its cached operation; the plan key hashes the `PlanEnv` (`plan_key`), and the public `OpKey` fingerprint of `op_key`/`op_keys` is both. `toolpath::tests::strategies_read_only_their_resolved_inputs` refuses a path back and `no_prepare_reads_the_planning_inputs` keeps a `prepare` off the `PlanEnv`. `generate_cached_with` only runs the stages of `toolpath::pipeline` in order (resolve the job, start the program, prepare every operation, plan and emit, finish the program, render, verify the text independently, retime), each taking only what the stages before it made. Plan and emit also rebuilds each V-carve operation's arc-guard context from its prepared geometry and current `PlanEnv` (cached or not); render then goes through `Post::render_until` (which stops on cancellation and otherwise is `Post::render_guarded`) with the V-carve arc guard whenever one exists, so an arc the guard cannot prove stays linear. Every note and refusal is a typed, coded diagnostic, and a cancelled generation publishes nothing: [diagnostics and cancellation](diagnostics.md). Each strategy plans an `OpPath` (memoised by `(prep_key, plan_key, from)`) through fixed dressup slots (lead, entry, tabs, trochoids, corner relief, corner slowdown) driven by a `Role` precedence table; `Em::emit_op` alone turns `OpPath` into program `Event`s, the move list and a time estimate. An `OpPath` item is a straight move or an exact arc (`Item::Arc`: centre, end, direction, an end height for a helix, its own chord tolerance; Bore plans them, an on-line Profile or a Draw gets them from `native_arcs`, which turns a run of cuts (flat, or a ramp descending evenly) on an arc of the operation's native shapes back into that arc without fitting (circles looked up in a grid), and an Outside, Inside or Pocket wall into the concentric arc at its offset distances (`apply_walls`), and V-carve arcs stay the post fitter's): the emitter writes one as program `Event::Arc`s only when the post may (`caps.arcs` not `none`, its well-known `arcs` property on, a helix only with `arcs = "helical"`), split at `max_arc_sweep`, and only when the post's own rounding keeps both ends on one radius; otherwise as chords within the arc's tolerance (`oppath::ARC_CHORD_TOL`, 0.01 mm, for a legacy Bore; the job accuracy's motion share, capped at `ARC_CHORD_TOL`, for a native Bore or native arc). A job that asks for its accuracy (one set, or native shapes cut) is refused when the post's rounding of X/Y or Z exceeds the post share (`accuracy::post_refusal`). The move list and the time come from those chords either way, so a plan never depends on the post and the plan memo stays valid across posts. The post engine renders a program arc from the exact position (it is never refitted), and `crosscheck` pairs it one for one with the G2/G3 it reads. It writes with the post of the project's machine copy (`post::for_machine`) and its property values, reads the post's capabilities (manual or automatic tool change, who runs the spindle, work offsets) and holds no dialect or kind branches.

**`post`.** Post-processors: the `Post` trait and `Caps`, the engine that loads a post package (TOML manifest, `manifest.rs`; templates checked at load, `template.rs`) and renders a program with it (`engine.rs`: start/end code, line numbers, a source map; `engine/`: arc fitting, handlers, word modes), number formats and text filters (`text.rs`), and the five built-in dialects as embedded packages (`builtin/<name>/post.toml`). `machine.rs` picks a machine's post (its built-in, or its own package carried in the machine copy) and `check.rs` lints one (`patio-gcode --check-post`, and the machine manager's Test post: `check_machine`). `props.rs` holds the one check of a property value that the export and the machine manager's form share, reads a form field in the app's units and carries values over when a machine's post changes; `describe.rs` says what a post means in words (its capabilities in one line, the export window's warnings). How to write one: `docs/posts/authoring.md`.

**A new operation kind** is more than its strategy. Besides `strategy/<kind>.rs` and its `STRATEGIES` entry: `opkind` (the kind, its card rows, labels, tips, `tool_fits`), `shapes::new_op_params` and `tool_missing`, `checks::op_name`, `multiop::Field::applies`, `why::compatible_cutter`; in the app the card row, the button in `panels/project/operations.rs`, `icons::kind_icon` and the kind lists of `tips.rs` (the kind count in `gui/src/tests/layout.rs` is a fixed-size array); the card states in `tests/data/op_card_rows.json`; a golden case; the texts in `locales/` (`patio-i18n extract`, then the translations by hand: `sync` would also add every other untranslated text).

## Cache and geometry contracts

In src/toolpath/pipeline.rs resolve computational inputs once. Prepare independent misses in parallel, then plan in operation order. A preparation hit cannot certify motion. Key the plan by preparation, planning environment and exact incoming position. Include both tools, raw and effective machine constraints, clamps, holder, motion model and stock where they influence the result. Compare cold, warm and cache-disabled paths after edits. Rebuild render guards even on hits. See the [module map](modules.md) for the concrete types.

## Load per pass

The [toolpath hunt](../engineering/toolpath-hunt.md) checks the final program against the
[approved load rule](../plans/stock-aware-planning.md#decisions-for-the-maintainer) in program order. The reference
is the pass depth requested for that tool, defaulting to its own. In a relief the roughing setting applies to the
rougher only. The finishing and detail balls use their own depths. A finishing pass has the same limits as any other
pass, even when it runs at full depth along a thin strip.

- For flat, ball and shaped non-conical cutters, a full slot has section **diameter × pass depth**. On level cuts and
  ramps of any slope, divide the volume removed by the length of the tip path, including Z. The mean section may
  reach **1.5 times** a slot over one diameter and **3 times** a slot over 1 mm. Both limits apply across line and
  arc chord boundaries. Count only new material removed by the actual cutter shape, including material left at tabs.
- Straight down, the new depth taken beyond the rim must stay within one pass. The rim is the outer 30% of the
  radius or 0.5 mm, whichever is wider, leaving at least one cell at the centre.
- For V-bits, engraving cones and tapered tools, the tip may descend one pass into the remaining stock. This also
  applies along a groove. Equal increments of tip depth can remove unequal sections.
- With adaptive or trochoidal pocket clearing, a flat tool taking more than its own pass depth may engage over
  150° of its leading half for at most one diameter of continuous travel.
- The main tools of Inlay, Plug, Photo and Drill are **not judged** for load under SLD3. Their cuts still remove
  material in the replay. Secondary cutters with a pass depth are judged separately. Drawing uses a pen.

These geometric limits say nothing about whether the chosen pass depth suits a machine, tool or material.
**A toolpath change based only on the 1 mm limit must wait for the [test cut](../plans/stock-aware-planning.md#the-test-cut).**
Physical confirmation is pending. The harness changes neither generation nor export.

## V-carve regression boundaries

- Reject malformed clamps before planning and check cuts and flat clearing against the active tool envelope (V-carve export refusals, #102). Exercise invalid and blocking clamps together and GUI export after a previously successful generation. A general warning or successful readback cannot establish physical clearance.
- Validate even full retracts against known travel, stick-out and obstacles. Unknown setup information cannot justify a shortcut. Keep conservative fallback distinct from proven clearance.
- Bound swept-depth evidence by segment endpoints. A sloping cut cannot clear beyond its end. Credit only stock actually removed by the accepted trajectory, including fitted arcs. Recheck walls, depth, engagement and stock evidence in execution order. Fall back to linear motion when proof fails.
- Keep independent replay and negative controls for missing cuts, excessive depth and unsafe links. Sampled coverage is not a continuous proof. See tests/vcarve_optimization.rs, tests/common/vcarve_clamps.rs and [historical measurements](../reference/benchmarks/README.md).

## Post package boundaries

- **`post_issues` and the form assume a TOML package.** A `post.rhai` must give its properties (`PropDef`, with their place in the file for
  `properties_in_file_order`) and its load errors with file and line the same way, or the Post tab shows nothing useful.
- **The source map must stay the engine's.** `gcodelink`, the cross-check (the machine's own code) and `Output::insert_lines` rely on
  `Rendered.source` being one entry per line written by the engine; a Rhai handler must not be able to write lines past it or set it.
- **`props::check` is the only gate for property values**: a Rhai post reading `props` must go through `prop_values` too, or the form and the
  export disagree.
- **`check_machine` is the Test post**: whatever a Rhai post needs to render the test program (its scripts) must come from the machine's
  `PostPackage.files`, never from the folder at render time, or Test post and the export can differ.
- **Customise copies the built-in's TOML**; a built-in that becomes Rhai needs Customise to copy every file of the package.
- **The import window and `preview_import`** load the post to say whether it loads: loading a Rhai script must be safe on an untrusted file
  (no file or network access, a time limit) before it is shown in that window.

## Hardware assumptions

A successful readback cannot measure real travel, stock placement, holder dimensions or the motion inside a tool changer macro. Check the [TX-35 procedure](../../examples/machines/tx35/README.md) before first use. Treat unverified machine assumptions separately from errors that block export.
