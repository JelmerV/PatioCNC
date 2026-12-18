# Generation diagnostics and cancellation

What the toolpath generator reports, and how a generation stops. One typed model serves the workspace, the CLI and later
adapters (the Checks surface, external tools); none of them parses the translated sentence. Code: `src/toolpath/note.rs`
(the model), `src/toolpath/oppath.rs` (`GenError`, `Cancel`), `src/toolpath/readback.rs` (the independent read-back's
diagnostics). Read [CAM and machine safety](cam.md) first.

## The model

| Type | What it is |
|---|---|
| `Note` | One diagnostic: `level`, `code`, `op` (0-based operation index, `None` for the job), `text` (the translated sentence, with its `⚠ ` sign and `Op 3: ` prefix, exactly as the program has always written it), and an optional `Context`. `Output.notes` holds the notes of a finished generation in their fixed order. |
| `NoteLevel` | `Info` explains, `Warning` asks the user to look before cutting, `Error` stopped the generation. A note is a `Warning` exactly when its text starts with `⚠` (tested over every fixture, example and sample). |
| `NoteCode` | What the note is about. `NoteCode::id()` is a stable dotted name (`tool.holder-reach`, `verification.cut-spindle-off`); `NoteCode::category()` groups it (`operation`, `tool`, `geometry`, `stock`, `machine`, `post`, `verification`, `internal`, `general`), and the id starts with its category. `NoteCode::from_id` reads one back. |
| `Context` | Where the note points: the `OperationId` (stable across reordering, unlike `op`), the `opkind::Setting` the user changes to resolve it, the tool `role` and library tool id, shape ids, a point in stock millimetres, the G-code `line` (1-based) and program `event` index, named `values` with units (`Unit::Mm`, `MmPerMin`, `Degrees`, `Seconds`, `Count`), and the post file and line. Every field is optional. |
| `Remedy` | `Note::remedy()`: where the workspace takes the user, derived from code and context. `Setting{op, setting}`, `Tool{op, role}`, `Shapes{op}`, `Stock`, `Machine`, `Post`, `Report` (a generator fault: report it), `None` (read the sentence). |
| `GenError` | `Failed(Box<Note>)` (the note has level `Error` and a code) or `Cancelled`. Cancellation is not a failure: nothing is shown and nothing is published. `gen_err_string` and `Display` keep the old string form (`"Cancelled"`) for callers that still want one. |

## Contract for consumers

- **Key on `code`, never on `text`.** The text is translated at generation (the locale files are keyed by the English
  sentence) and may change wording; a released id never changes or disappears. New codes are appended; `ids_are_unique_and_stable`
  pins the released ones.
- **Navigate with the context.** `context().operation` finds the operation even after a reorder; `context().setting` names
  the row of its settings form (`opkind::Setting`, and `Setting::row()` for a field inside a row). A named setting is one the
  operation's form shows for its kind (tested). `role` says which of the operation's tools; `tool` is its library id when the
  generator knew it.
- **Serialized form** (`impl Serialize for Note`), for the CLI and external tools:

  ```json
  {"code": "tool.holder-reach", "category": "tool", "level": "error", "op": 2, "operation": 17,
   "setting": "Depth", "role": "main", "tool": "t3", "shapes": [], "at": [12.0, 30.5, -4.0],
   "line": null, "event": null, "values": [{"name": "stick", "value": 0.2, "unit": "mm"}],
   "post_file": null, "post_line": null, "text": "…"}
  ```

  `op` is 1-based like the sentence; absent context fields are `null` (or `[]`); `setting` is the `Setting` name, pinned by
  `setting_names_in_diagnostics_are_pinned`; `text` is the sentence without its `⚠ ` sign and `Op 3: ` prefix (`Note::plain`).

## Where diagnostics come from

| Stage | Codes |
|---|---|
| Job resolution (`pipeline::resolve_job`, `pieces`) | inlay placement, linked shapes, out-of-range values |
| Loading the post (`toolpath::generate_cached`) | post loading |
| Operation inputs (`input::diag_note`) | missing or unfit tool, pen speeds, cut values |
| Strategies (prepare and plan) | an unknown kind (`prepare_ops`, `plan_and_emit`); `operation.*`, `tool.*`, `geometry.*`, `stock.*`, `machine.*` per strategy; move-safety refusals (`tool.holder-reach`, `stock.clamp-collision`, `machine.outside-travel`, …) carry the move's start and target |
| Program end and render | no toolpath, park raised, tool numbers, length offsets, arcs written, post notes and render errors (with post file and line) |
| Independent read-back (`readback.rs`) | one code per hazard kind (`verification.not-a-number`, `cut-spindle-off`, `cut-without-feed`, `spindle-without-speed`, `no-first-lift`, `spindle-left-running`) with the first line and the number of lines; the cross-check and tool-changer refusals (`verification.crosscheck`, `verification.tool-change`) with the line their sentence names, and the program event where the checker knows it (never from the post's source map) |

### Adding a diagnostic

1. Append a code to `note_codes!` with its id and category; never rename or remove a released one.
2. Build the note with `Note::of_op`/`Note::signed` (level from the sign) or `Note::error` for a failure, set its code with
   `.code(NoteCode::…)` (a note left as `NoteCode::Other` fails `every_strategy_note_is_typed`), then `.setting(..)`,
   `.tool(role, id)`, `.value(..)`, `.at(..)` as known. The pipeline adds the operation id (`for_op`).
3. Keep the sentence: goldens (`.notes.txt`) and locales must not change unless the change is intended and explained.
4. `every_strategy_note_is_typed` and the focused tests in `tests/diagnostics.rs` cover the rest.

## Cancellation

`toolpath::Cancel` is a shared flag. The GUI makes one per generation and per export and sets it when the job is
replaced or abandoned.

- **Publication.** A generation that sees the flag returns `GenError::Cancelled` and publishes nothing: no prepare that saw the
  flag and no plan that ended after it enters the cache, and no `Output` is returned after the read-back or the retime once it
  is set. A prepare that completed without seeing the flag stays cached, also when the flag was set while it ran: each prepare
  checks through its own `Cancel::probe`, which records whether a check found the flag set, so the GUI (which cancels on every
  edit) does not make an unchanged long prepare again (`pipeline::tests::a_complete_prepare_the_cancellation_did_not_reach_stays_cached`).
  Code that reads the raw flag (`Cancel::flag`, the relief height map) returns `Cancelled` when it stops on it. Pieces and split jobs
  check once more before returning.
- **Checks.** Preparation, planning (job building, ring order, every cut, finishing passes, rest and floor clearing, drill
  and draw ordering, relief and photo rows, bore, flute), emission (every 8,192 moves), the post render (every 4,096 events and
  256 arc-guard steps), arc fitting, the read-back and the summary header check it at bounded intervals, the retime between runs of moves (a single
  run is timed whole)
  (`Cancel::check`, `Cancel::check_every`). `verify`, `arcs`, `motion`, `summary` and the post engine take a plain stop closure
  (`*_until`, `Post::render_until`), so the read-back still imports nothing from `toolpath` or `post`; their old entry points
  never stop and give the same output.
- **A failure after cancellation is a cancellation.** A plan that fails once the flag is set is reported as `Cancelled`: it
  may have failed because it stopped early. No current strategy fails because it stopped;
  `pipeline::tests::a_plan_that_ends_after_the_cancellation_is_not_kept` drives the rule with a strategy that fails, or
  finishes, after setting the flag, and requires `Cancelled` and no plan kept.
- **Tests and measurement.** `Cancel::after_checks(n)` sets the flag at its n-th check. `tests/cancellation.rs` cancels
  each fixture at its checks with one shared cache (every check for the profile and pocket fixtures and the prepared-plan
  sweep; for the larger fixtures, every check up to 64, then about every 4 % and past 4,096 about every 12 %) and requires every attempt to be `Cancelled`, the next complete one to
  equal a cold generation and a later warm one to prepare nothing; a second sweep with every operation already prepared
  covers the plan and tail checks alone. The relief height map and photo lines read the raw flag (`flag()`), which is not a
  counted check. `examples/cancel_latency.rs` measures the time from `cancel()` to the return.

### Responsiveness

Worst time from `cancel()` to the return, release build, cancelling at 11 points of each fixture's run, 3 times, cold and warm
(`cargo run --release --example cancel_latency -- --reps 3`; full tables in [benchmark evidence](../reference/benchmarks/README.md#cancellation-latency)):

| Fixture | Before R4.1b | After |
|---|---:|---:|
| busy pocket, about 1 M moves | 425 ms | 111 ms |
| busy pocket with arcs | 222 ms | 8 ms |
| 5,000-hole profile grid | 263 ms | 60 ms |
| 1,000-hole bore grid | 165 ms | 43 ms |
| 5,000-hole drill grid | 97 ms | 12 ms |
| 5,000-stroke draw grid | 46 ms | 4 ms |
| oval V-carve sample with arcs, warm | 70 ms | 4 ms |
| oval V-carve sample with arcs, cold | 27 ms | 10 ms |
| every other fixture (tests/data, samples) | ≤ 21 ms | ≤ 18 ms |

What is left is work between two checks, not a loop that ignores the flag:

| Uninterruptible work | Worst seen | Why | Bounded-work alternative |
|---|---:|---|---|
| `boostvoronoi::Builder::build` (V-carve medial axis) | 21 ms | one dependency call, no callback | build per region (already done); cap segments per build |
| `clip::offset` (i_overlay) | 17.5 ms; 15 ms for one offset of 5,000 rings | one overlay pass per call | offset disjoint ring groups separately, checking between groups, once shown output-identical |
| `clip::simplify_even_odd`, `clip::boolean` | 7 ms, 1.5 ms | same | same |
| the summary header after its last check (insert, renumber, drop the old lines) | 89 ms on the 1 M-move pocket | one pass over the program | write the header while rendering instead of inserting it afterwards |
| job grouping before the first cut (`component_of`, `group_by_component`) | 19 ms | one pass over all jobs | check inside the grouping |
| moving the rendered text and move list between stages | about 15 ms each | ownership hand-off | none needed at this size |

`flute::sample` (0.2 ms) and `rest::cleanup_region`, `shapes::fit_circle` (not measurable on the fixtures) are single calls too.
Times under about 3 ms are scheduler noise. A cancelled job is never shown or exported, whatever its latency; the latency only
decides how soon the next generation gets the processor.
