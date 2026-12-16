# Drill head beside the routing spindle

A proposal, pending maintainer approval of the [open decisions](#open-decisions). Nothing here is implemented.

Some routers carry a block of drill bits beside the routing spindle. A drill bit is not loaded from the tool changer: the controller lowers the bit and its own macros apply the bit's X, Y and Z offsets. The program therefore writes hole centres in work coordinates, as it does for any tool, but selecting a drill bit is not a tool change, and the code around it (the `M6`, the length offset, the spindle start and stop) differs from a routing tool's. PatioCNC has one kind of tool today: everything is in the routing spindle.

## Scope

- A tool's place on a machine: the tool changer (today's meaning) or the drill head.
- The generator carries that place to the post and refuses what a drill-head bit cannot do.
- A post can write different code for the two places and declares how its text is read back, so the export checks stay independent.
- The machine manager's rack tab edits the place; the setup sheet and the summary show it.
- One reference machine package with its own post, built from a program the machine is known to run.

## Exclusions

- **Several bits in one plunge** (a 32 mm row drilled at once) and matching hole patterns to the bit layout. Each hole is drilled by one bit; see [later](#later-not-scheduled).
- **Bit offsets in the program.** The controller's macros apply them. PatioCNC stores no X/Y/Z offset per bit and never shifts coordinates.
- **Horizontal drills, saw aggregates**, or any head that needs another axis.
- **Canned cycles** (`G81`, `G83`). Drill stays pecked `G0`/`G1` moves, which the cross-check reads.
- A new "drill bit" tool shape. Drill already takes any tool that is not a pen.
- The built-in posts: none of them gains drill-head support.

## Where the code stands

| Fact | Where |
|---|---|
| A tool's number and `H` register come from the machine's rack, then the tool, then first use | `toolnum::resolve`, `model::ToolSlot` |
| A tool selection is one event carrying a `ToolRef` (id, name, number, offset, diameter, shape) | `program::Event::ToolChange` |
| At a change the generator lifts, parks, stops the spindle, selects the tool, starts the spindle and waits | `toolpath/emit.rs`: `select_tool`, `leave_for_change`, `stop_for_change`, `tool_change` |
| With `length_offset` the next move goes across first, then down | `Em::rearm` in `tool_change` |
| `on_section_tool` knows the tool (`first`, `has_next`, `tool.*`, `next_tool.*`); `on_command` does not | `post/engine.rs`, `post/template.rs` (`FLAGS`), [authoring](../posts/authoring.md#handlers) |
| The read-back expects one `T` and `M6` per `ToolChange`, one `M5` rule and a `G43 H` after each | `verify::AtcCheck`, `AtcExpect`, wired in `toolpath::read_back` |
| A pen is exempt from "cutting with the spindle off" by its tool number | `ReadBack::pens` |
| An operation's tool is checked against its kind by shape only | `OpKind::tool_fits` |

Two things follow. A post cannot tell a drill bit from a routing tool except by hard-coding number ranges in a Rhai script, and it cannot do even that for the spindle start and stop. And if it did write different code for a drill bit, the read-back would refuse the export, because every `ToolChange` must read back as a `T`, an `M6` and a `G43`.

## Design

### The place belongs to the rack slot

The slot already belongs to the machine and not to the tool (`toolnum`): the same 5 mm bit can be in the changer of one machine and in the drill head of another. So the place is a field of `ToolSlot`:

```rust
pub enum Station { Changer, DrillHead }   // model.rs, serde "changer" | "drill_head"

pub struct ToolSlot {
    pub tool_id: String,
    pub number: u16,                       // T#, or the bit's number on the head
    pub length_offset: Option<u16>,
    #[serde(default, skip_serializing_if = "Station::is_changer")]
    pub station: Station,                  // absent in every file written today
}
```

A tool with no rack slot is on the changer, as today. The number space stays one: two used tools on one number remain an error, whatever their place, because the reference controllers select a bit by `T` number (decision D2 if a machine does not).

`toolnum::Resolved` and `program::ToolRef` gain `station`. `ToolRef` is boxed inside the event, so the event keeps its 48 bytes.

### What the post declares

```toml
[caps]
drill_head = true            # this post knows the drill head; default false

[drill_head]                 # how a drill bit's selection differs; every key optional
select = "m6"                # "m6": T# M6 like any tool | "t": a T word alone, no M6
length_offset = false        # G43 H# after selecting a bit (default: the caps value)
spindle = "main"             # "main": M3/M5 as for a routing tool | "own": the head runs its bits, the program writes no start or stop
stop_main_spindle = true     # going from a routing tool to a bit: M5 first, when it runs
```

`drill_head = false` (every built-in, every existing package) and a used tool on the drill head: the export stops, naming the tool and the post. A drill-head slot is never silently treated as a changer slot.

### What the generator does

`emit.rs` reads the caps as it does today (`Em::atc`, `Em::length_offset`) and branches on the tool's place, never on a dialect:

| Step at a selection | Changer (unchanged) | Drill head |
|---|---|---|
| Lift to safe Z, then the park height | yes | lift to safe Z; the park height only when leaving a changer tool |
| Spindle stop before | `stop_for_change` | `stop_main_spindle` when the routing spindle runs |
| `Event::ToolChange` | yes | yes, with `station = DrillHead` |
| `rearm` (across, then down) | with `caps.length_offset` | with `drill_head.length_offset` |
| `SpindleOn`, spin-up dwell | yes | only with `spindle = "main"` |
| `tool_change_halts` (start from rest, time estimate) | yes | yes |

Refusals, each a note that names the operation and the tool, in `checks` beside the existing tool checks:

- a drill-head tool in an operation that is not Drill (a drill bit cannot cut sideways);
- a drill-head tool as an operation's second tool;
- a hole wider than the bit keeps today's Drill warning: no change.

The place does not change a strategy's geometry, so `OpInput` and the preparation cache keys are untouched; it reaches the plan through the emitter state only. If an increment finds that it changes planned motion (the `rearm` row above), it joins the plan key in `cache.rs` in the same PR.

### What the post can write

- `on_section_tool` gains the flags `drill_head` (the tool being selected is on the head) and `from_drill_head` (the one being left was), and the variable `tool.station`. Rhai: `event.tool.station`, `event.prev_station`.
- `on_command` gains the flag `drill_head` for `spindle_on` and `spindle_off`: the active tool is on the head. This is the piece a script cannot work out today.
- `on_close` gains `drill_head`: the program ends with a bit selected (a post may need to raise it).
- `has_next` and `next_tool.*` skip drill-head tools: a changer must never pre-select a bit.

The default `on_section_tool` for a post with `drill_head = true` is unchanged for changer tools and follows `select` and `length_offset` for bits. The source map stays the engine's ([post package boundaries](../architecture/cam.md#post-package-boundaries)).

### What the read-back checks

`verify` still reads only the text. `AtcExpect.tools` becomes a list of `(number, offset, station)` and gains the four `[drill_head]` values as plain data, filled in by `toolpath::read_back` from the post, as `stop_before_change` and `length_offset` are today. `ReadBack` gains `drill_bits: Vec<u16>` beside `pens`. Per selection of a bit, `AtcCheck` requires:

- `select = "m6"`: a `T` with the bit's number and an `M6`, as for any tool. `select = "t"`: the `T` word, and no `M6` before the next move;
- with `length_offset = false`, no `G43` and no across-then-down rule; with `true`, both, as today;
- with `spindle = "own"`, no `M3` while a bit is selected, and cutting moves with the spindle off are not a hazard for the numbers in `drill_bits`; with `"main"`, today's rules;
- with `stop_main_spindle`, one `M5` when the routing spindle runs, none when it does not;
- every cutting move while a bit is selected goes straight down or up (X and Y unchanged). This holds whatever the post declares.

Changer tools keep every rule they have. `tests/independence.rs` keeps passing: no new import in `verify`, `replay`, `crosscheck` or `moves`.

### The app

- **Rack tab** (`gui/src/racktab.rs`): a "Where" choice per row (Tool changer, Drill head), shown only when the machine's post declares `drill_head`. The decisions stay in core: `toolnum::rack_problems` gains a problem for a drill-head row on a post without the capability.
- **Post tab**: the one-line description (`post/describe.rs`) says "drill head" when declared.
- **Operation card**: the tool picker marks a tool on the drill head, and the existing warnings bar carries the refusals above.
- **Setup sheet and "What this will do"**: the tools list says "drill head, bit 3" where it says "slot 3" today (`NumberFrom` gives the pattern).
- Texts through `patio-i18n extract`, translations by hand.

### The reference machine

A machine folder under `examples/machines/<name>/` like the TX-35's: `machine.json`, `post.toml`, a README with "before the first cut". Its post is written against a program the machine is known to run, kept as an immutable reference under `tests/data/<name>/` and compared line for line by `tests/<name>.rs`, as `tests/tx35.rs` does. Until someone reports an air cut and a scrap cut, the package says "untested on a machine" ([product follow-ups](product.md#safety-and-machine-validation)).

## Open decisions

| | Decision | Needed for | Default if not decided |
|---|---|---|---|
| D1 | The field is `ToolSlot.station` with two values, not a list of named heads per machine | DH1 | as written; a second kind of head later adds a value |
| D2 | How the reference controller selects a bit: `T# M6`, a `T` word, or an M-code per bit. The last needs a third `select` value and a declared code list in `ReadBack` | DH3, DH5 | blocked: needs the reference program |
| D3 | Whether the routing tool must be unloaded (or may stay in the spindle) while drilling, and who guarantees the bit reaches below it | DH2, DH5 | stays in; the README lists it as a machine assumption to check |
| D4 | Whether the drill motor starts with the program's `M3` and speed, with another code, or with the bit | DH3 | blocked: needs the reference program |
| D5 | Whether the peck retract (to safe Z between pecks and holes) suits a pneumatic bit, or the head needs a dwell after selection | DH2 | no change to Drill; a dwell is a post matter |
| D6 | Which machine is the reference, and who runs the air cut | DH5 | none: DH1 to DH4 can land without it |

D2 to D5 are answered by one thing: a short program from the machine's present CAM that routes one outline, then drills holes with two different bits, then routes again, with the controller's make and model.

## Increments

Serial files: `src/model.rs`, `src/program.rs`, `src/toolpath/emit.rs`, `src/post/{mod,manifest,engine,template}.rs`, `src/verify.rs`. These are shared contracts (model, toolpath root, post engine): one open contract at a time, so DH1 to DH3 run in order. DH4 touches only `gui/` and `locales/` and can run beside DH3 once DH1 has merged. DH5 is last.

| Step | What | Depends on |
|---|---|---|
| DH1 | `Station` on `ToolSlot`, `Resolved` and `ToolRef`; persistence; `rack_problems`; setup sheet and summary wording. No output change | D1 |
| DH2 | `caps.drill_head` and `[drill_head]` in the manifest; the generator's selection sequence and refusals | DH1, D3, D5 |
| DH3 | Post flags and variables; `AtcExpect`, `ReadBack::drill_bits` and the `AtcCheck` rules; authoring page | DH2, D2, D4 |
| DH4 | Rack tab, Post tab line, operation card mark, translations | DH1 |
| DH5 | Reference machine package, its reference program and test, README | DH3, D6 |

### DH1: the place of a tool

Acceptance: a machine file and a project without `station` load and save byte for byte (`arch_persistence`); a slot with `"station": "drill_head"` round-trips through `machine.json`, the project's machine copy and a `.patiomachine`; `toolnum` tests for the resolved place and the new rack problem; every golden unchanged.

```text
Base:        <origin/main SHA>
Scope:       Station on ToolSlot, toolnum::Resolved and ToolRef, saved only when not the changer; no generator or post behaviour changes.
Owns:        src/model.rs, src/toolnum.rs, src/program.rs, src/setupsheet.rs, src/summary.rs, src/history/journal/memory.rs; overlap: check open model-plan PRs
Depends on:  D1 approved
Plan:        docs/plans/drill-head.md#dh1-the-place-of-a-tool
Acceptance:  toolnum::, arch_persistence::, setupsheet tests added; golden drift: none
Verify:      shared contract
Evidence:
```

### DH2: the generator

Acceptance: with a test post declaring `drill_head`, a program of route, drill (two bits), route emits the event sequence of the table above for each `[drill_head]` combination (`toolpath/plan/tests.rs` style, on events, not text); each refusal has a test that fails without it; a drill-head tool on a built-in post stops the export with the note; cold, warm and `PATIOCNC_NO_CACHE=1` output agree; every golden unchanged.

```text
Base:        <origin/main SHA after DH1>
Scope:       caps.drill_head and the [drill_head] table; emit.rs selection sequence by station; refusals in checks. Changer tools and all existing posts write what they wrote.
Owns:        src/post/mod.rs, src/post/manifest.rs, src/toolpath/emit.rs, src/toolpath/pipeline.rs, src/checks.rs, src/why.rs
Depends on:  DH1; D3, D5
Plan:        docs/plans/drill-head.md#dh2-the-generator
Acceptance:  toolpath:: event-sequence tests, checks:: refusals, cache:: comparison; golden drift: none
Verify:      shared contract
Evidence:
```

### DH3: the post and the read-back

Acceptance: template and Rhai tests for each new flag and variable (`post/tests/templates.rs`, `scripts.rs`); `has_next` skips bits; `AtcCheck` unit tests with a negative control for every rule (an `M6` under `select = "t"`, a `G43` when not declared, an `M3` under `spindle = "own"`, a sideways cut with a bit, a missing `M5`); `--check-post` renders a test program with a bit when the post declares the capability; `independence::` passes; TX-35 and every golden unchanged.

```text
Base:        <origin/main SHA after DH2>
Scope:       Handler flags and variables for the station; AtcExpect and ReadBack carry the declared drill-head form; AtcCheck rules. No built-in post changes.
Owns:        src/post/engine.rs, src/post/template.rs, src/post/script.rs, src/post/check.rs, src/post/describe.rs, src/verify.rs, src/toolpath/mod.rs (read_back), docs/posts/authoring.md, docs/architecture/cam.md
Depends on:  DH2; D2, D4
Plan:        docs/plans/drill-head.md#dh3-the-post-and-the-read-back
Acceptance:  post::tests, verify:: negative controls, independence::, tx35::; golden drift: none
Verify:      shared contract
Evidence:
```

### DH4: the app

Acceptance: a GUI test that the "Where" choice appears only for a post with the capability and edits the slot through the machine manager; the operation-card overflow tests (`operation_cards_do_not_run_out_of_the_panel_*`) pass in every language; the dialog audit draws the rack tab with a drill-head row.

```text
Base:        <origin/main SHA after DH1>
Scope:       Rack tab choice, Post tab line, tool picker mark, texts. No decision in gui/.
Owns:        gui/src/racktab.rs, gui/src/machmgr.rs, gui/src/panels/project/operations.rs, locales/
Depends on:  DH1
Plan:        docs/plans/drill-head.md#dh4-the-app
Acceptance:  patiocnc-gui rack and audit tests; golden drift: none
Verify:      leaf
Evidence:
```

### DH5: the reference machine

Acceptance: `tests/<name>.rs` compares header, each selection and footer with the reference program and lists every intended difference in its doc comment; `patio-gcode --check-post` passes on the folder; the README's "before the first cut" covers the bit offsets in the controller, the routing tool's stick-out against the bits (D3) and an air cut 20 mm above the stock; [machines and tools](../features/machines-and-tools.md) and the changelog say "untested on a machine".

```text
Base:        <origin/main SHA after DH3>
Scope:       examples/machines/<name>/, its immutable reference program and test, feature docs. No core change.
Owns:        examples/machines/<name>/, tests/data/<name>/, tests/<name>.rs, tests/main.rs (one line), docs/features/machines-and-tools.md, CHANGELOG.md
Depends on:  DH3; D6 and the reference program
Plan:        docs/plans/drill-head.md#dh5-the-reference-machine
Acceptance:  <name>::, cli:: --check-post; golden drift: none (new files only)
Verify:      integration
Evidence:
```

## Rollback and risks

- **Persistence.** `station` is written only when it is the drill head, so nothing changes for existing files. A version before DH1 opening a machine with a drill-head slot must not read it as a changer slot: check how the loader treats an unknown field in DH1 and, if it drops it, raise the machine file's format version so the old version refuses the file.
- **A weaker read-back.** Every `[drill_head]` value relaxes a check for bits. Each relaxation is tied to the tool numbers on the head, has a negative control, and the straight-down rule is added in exchange. Changer tools lose nothing.
- **Macro motion.** The read-back cannot see what the controller's macro does when it lowers a bit, exactly as with `M6` today ([hardware assumptions](../architecture/cam.md#hardware-assumptions)). The simulation shows the bit at the programmed X and Y; it does not show the head, the other bits or the routing tool beside it. Never represent it as machine validation.
- **Reverting.** DH2 and DH3 are behind `caps.drill_head`, which no shipped post sets until DH5; reverting DH5 removes the only user.

## Later (not scheduled)

- **Several bits at once.** Needs the bit layout in the machine (pitch, positions), a matcher from hole patterns to bit sets, an event that selects a set, and a cross-check that understands one plunge making several holes. A separate plan.
- **Time for a bit selection** in the estimate, as for the changer's `M6` ([product follow-ups](product.md#safety-and-machine-validation)).
- **A drill bit tool shape** with a point angle, for through-hole depth and the 3D preview.
