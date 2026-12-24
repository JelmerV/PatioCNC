# Drill head beside the routing spindle

Nothing here is implemented. The maintainer decided [D1, D3, D5, D6 and D7](#decisions) on 23 December 2026. **D2 and D4 are open**: they
need the [example program](#what-the-example-program-must-contain) from the TX-35. DH1 starts only after the
[layers sprint](groups-and-layers.md) (#277) has merged.

Some routers carry a block of drill bits beside the routing spindle. A bit is not loaded from the tool changer: a cylinder lowers it, and
someone, the control or the program, accounts for its distance to the spindle. PatioCNC has one kind of tool today: everything is in the
routing spindle. The target is the maintainer's TX-35. Other makers' machines are covered too, so that a second machine needs a post and no new
code: see the [research](drill-head-research.md), which links every source and says what is documented and what is inferred.

## Scope

- A post says which tool numbers are on the drill head. A tool with such a number is a drill-head tool, in the generator, the post and the read-back.
- The generator lifts, selects and travels safely for a bit, and refuses what a bit cannot do.
- A post can write different code for a bit and declares how that is read back, so the export checks stay independent.
- The rack tab, the setup sheet and the summary show what is on the head.
- The TX-35 package gets its drill head, built from a program that machine is known to run.

## Exclusions

- **Several bits in one plunge** (a 32 mm row at once) and matching hole patterns to the bit layout. See [later](#later-not-scheduled).
- **Bit offsets in the program.** The machine must apply them. PatioCNC stores no X/Y offset per bit and never shifts coordinates. If the example
  shows that the TX-35's program applies them, as one OSAI router's does, this exclusion comes back to the maintainer before DH3b.
- **Horizontal drills, saw aggregates**, or any head that needs another axis. The maintainer's head has vertical bits only.
- **Canned cycles** (`G81`, `G83`) and drills that a code fires without a Z move. Drill stays pecked `G0`/`G1` moves, which the cross-check reads.
- A new "drill bit" tool shape, and drill-head support in the built-in posts.

## Where the code stands

Checked against `main` at `2feb44b`.

| Fact | Where |
|---|---|
| A tool's number and `H` register come from the machine's rack, then the tool, then first use | `toolnum::resolve`, `model::ToolSlot` |
| The numbers are resolved after the walk that emits the program, so the walk itself does not know them | end of the program stage in `toolpath/pipeline.rs` |
| A tool selection is one event carrying a boxed `ToolRef`; an event is at most 48 bytes (asserted) | `crates/patio-verify/src/program.rs` |
| At a change the controller makes, the generator lifts to safe Z, then to the post's `park_z` if it has one, stops the spindle, selects, starts the spindle and waits. The first tool gets no lift: the post's opening lines must leave Z up | `toolpath/emit.rs`: `select_tool`, `leave_for_change`, `stop_for_change` |
| Only with `length_offset` does the next move go across first, then down | `rearm` in `tool_change`, `settle` |
| `on_section_tool` knows the tool and the next one; `on_command` (spindle start and stop) does not know the tool | `post/engine.rs`, `FLAGS` in `post/template.rs`, [authoring](../posts/authoring.md#handlers) |
| The read-back expects a `T` and an `M6` per `ToolChange`, judges `M5` by the post's `stop_spindle_before_tool_change`, and wants `G43 H` when the post writes offsets | `AtcCheck` and `AtcExpect` in `crates/patio-verify/src/verify.rs`, filled in by `toolpath/readback.rs` |
| The reader skips every G and M code it does not know, `G10`, `G52`, `G54` to `G59` and `G92` included | the word loop in `crates/patio-verify/src/verify.rs` |
| A pen is exempt from "cutting with the spindle off" by its tool number, from its `M6` on | `ReadBack::pens` |
| Drill pecks back to `z0 + 1.0`, moves between holes at `z0 + hop` (1 mm by default) and uses safe Z before the first hole and after the last | `toolpath/strategy/drill.rs` |
| A post package with an unknown section or key is refused | `deny_unknown_fields` in `post/manifest.rs` |

What follows from this:

1. A post cannot give a bit its own spindle codes today, and if it wrote anything but `T`, `M6` and `G43`, the export would be refused.
2. **The height after a selection.** Without `length_offset`, the generator assumes that Z is where it was. When a macro applies the bit's length, that is no
   longer true, and the next move can go down before it goes across, or leave Z out. The earlier version of this plan tied "across, then
   down" to `G43`. For a bit it must always apply.
3. **A shifted origin would go unnoticed.** A post that selects a second work offset for a bit would pass today's cross-check, because the reader skips the code.

## Design

### The number decides the place (D1)

The rack stays as it is: a tool and a number per row. The post says which numbers are bits:

```toml
[drill_head]
numbers = [21, 22, 23]     # an example, not the TX-35's numbers
```

- A used tool whose resolved number is in the list is on the drill head. Nothing is saved on the rack slot, and `src/model.rs` does not change.
- A tool's own number (`Tool.number`) counts too, because it is the number the machine receives.
- Numbers given by first use skip the head's numbers, so a routing tool never lands there by accident.
- Two used tools on one number stay an error. A machine whose changer slot 1 and bit 1 are both called 1 needs distinct numbers in PatioCNC (say 1 and 101), and its post writes the machine's own.
- `toolnum` answers the question in one place, `on_drill_head(tool, machine, post)`, and before the walk, because the generator needs it there. `ToolRef` gains `drill_head: bool` for the post and the read-back.
- A post with `[drill_head]` must be a tool-changer post (`tool_change = "atc"`) and have a `park_z` property (D5). Otherwise the manifest is refused.

Until DH2, a used drill-head tool stops the export, naming the tool: "not supported yet". A bit is never written as a changer tool at any step.

### What the generator does (D3, D5)

| Step at a selection | Changer tool (unchanged) | Bit |
|---|---|---|
| Lift | safe Z, then `park_z` if the post has it | safe Z, then `park_z`, never below safe Z; also before a bit is released. Not for the program's [first tool](#the-first-tool) |
| Stop the routing spindle | by `stop_spindle_before_tool_change` | always, when it runs, also with that property off: a changer macro may stop it, a bit's selection may not (confirm with D4) |
| `Event::ToolChange` | yes | yes, with `drill_head = true` |
| Next move across, then down on Z alone | with `length_offset` | always |
| Spindle start and spin-up wait | yes | D4 |

- <a id="the-first-tool"></a>**A program that starts with a bit** gets no lift before the selection, as with any first tool: a post with `length_offset` may not move Z in work
  coordinates before the first `G43`, and the read-back refuses it. The post's opening lines must leave Z up in machine coordinates, as the TX-35's
  `G53 G0 Z0` does. A post with `[drill_head]` documents this.
- **The `M5` before a bit** needs one change in the read-back in the same step. With `stop_spindle_before_tool_change` off, `AtcCheck` refuses an `M5`
  right before an `M6`. For a bit it must require that `M5` instead when the spindle runs, so `AtcExpect` learns the head's numbers in DH2.
- **Between holes** a bit travels at safe Z and the operation's hop is ignored, with a note on the operation: the routing tool stays in the
  spindle and passes beside the bit at a distance PatioCNC does not know (D3). This costs time per hole.
- **Pecks** stay as they are: they move straight up and down above the hole.
- **No wait** is added after a selection. A post can write one.
- **Refused**, each with a note naming the operation and the tool: a bit in an operation other than Drill, and a bit as an operation's second or detail tool.

Drill learns that its tool is a bit through a new field in the prepare input. The prepare key must contain it for Drill only (`Serialize` of
`OpInput` in `toolpath/input.rs`; #290 moves it to `PrepInput`). `cache.rs` needs no change. The table's other rows act in the emitter, outside the cached plans; a row that turns out
to change planned motion joins the plan key in the same PR.

### What the post can write

- `on_section_tool` gains the flags `drill_head` (the selected tool is a bit) and `from_drill_head` (the one before it was). Rhai: `event.tool.drill_head`, `event.from_drill_head`.
- `on_command` gains `drill_head` for `spindle_on` and `spindle_off`.
- `on_close` gains `drill_head`: the program ends with a bit selected, which the post may have to release.
- `has_next` and `next_tool` skip bits, because a changer must never pre-select one (the TX-35 post has `preselect_next_tool`). This only changes posts with a `[drill_head]`.

### What the post declares for the read-back (D2, D4: open)

The codes stay in the templates. The manifest declares them, so that `verify` can require them. The research found three ways to select a bit, so the
earlier choice between `"m6"` and `"t"` is not enough. The keys below are the **proposed shape**. No value is chosen for the TX-35:

| Key | Says | Settled by |
|---|---|---|
| `select` | what selects a bit: `T` and `M6`; `T` alone; `T` and a declared M-code; or a declared code per bit | D2 |
| `length_offset` | whether `G43 H` follows the selection | D2 |
| `release` | the code that raises the bit, if the machine has one; required before the next tool and at the end | D2 |
| `motor` | what starts and stops the drill motor: `M3`/`M5`, a declared code, or the selection itself; and whether `S` is written | D4 |

Until DH3b, `[drill_head]` accepts only `numbers`, and a bit is written and checked as today's tool-changer tool, apart from the `M5` before it: `T`, `M6`, the post's `G43`, `M3 S`.

### What the read-back checks

`verify` still reads only the text and gets plain data. `AtcExpect` learns the head's numbers in DH2, for the `M5` before a bit, and `ReadBack` in DH3a. For a selected bit, rules that hold on every machine (DH3a):

- every cutting move goes straight down or up;
- every sideways move is at or above the safe height, which `AtcExpect` gets as a number. A move before the first
  work Z is not judged, because the height is not known from the text then;
- after the selection, the first move that moves Z moves Z alone, with or without a `G43`;
- the program changes no work origin (`G10`, `G52`, `G54` to `G59` and their extensions, `G92`) after its opening lines.

Rules that depend on the declaration (DH3b):

- the declared selection, and no `M6` or `G43` that was not declared;
- the declared motor code before the first cut. The exemption from "cutting with the spindle off" ends at the next selection. With a motor code of its own, no `M3` while a bit is selected;
- the declared release before the next tool and before the program ends;
- `T` without `M6` counts as a tool change here. The "started twice" rule must know that too, since only `M5` or `M6` resets it today.

Changer tools keep every rule they have. `tests/independence.rs` keeps passing.

### The app

Setting up a machine must be plain to someone who does not write posts:

- **Rack tab**: two groups. *Tool changer* is today's list. *Drill head* shows one row per number the post declares, empty ones too, with a tool picker. Without `[drill_head]` the tab looks as it does today. A new changer row never gets a number of the head (`toolnum::free_slot`).
- **Post tab**: the description (`post::describe::caps_summary`) says "drill head T21 to T23".
- **Operation card**: the tool picker marks a bit; the refusals show in the warnings.
- **Setup sheet and "What this will do"**: "drill head" beside the number. Where the head runs at its own speed (D4), the tool's speed is not shown as if it were used.

### The TX-35 (D6)

The existing folder `examples/machines/tx35/` gets the drill head: one machine, one post. Programs with only routing tools stay byte for byte the same. The example
program is kept unchanged under a new `tests/data/tx35-drill/`; `tests/data/tx35/` is not touched. The maintainer runs the air cut and
the scrap cut. Until those are reported, the package says "untested on a machine" ([product follow-ups](product.md#safety-and-machine-validation)).

## Decisions

Approved by the maintainer on 23 December 2026, each as recommended:

| | Decision | Why |
|---|---|---|
| D1 | **By number only.** The post lists the head's numbers. No field on the rack slot. (Was: `ToolSlot.station`, checked against the post's list) | One source instead of two that must agree. Heads with their own number range are common: T21 up on a Syntec and an OSAI router |
| D3 | **The routing tool stays in the spindle, and a bit moves between holes at safe Z.** (Rejected: keeping the 1 mm hop; unloading first) | No source asks for unloading, which needs a free slot. At 1 mm above the stock, the routing tool or the head can hit a clamp unseen. The bit's reach below the routing tool is a machine check |
| D5 | **Lift to the park height before every selection and every release, then across, then down.** Pecks unchanged, no wait by default. (Was: the park height only when leaving a changer tool) | The bit drops on a cylinder. An OSAI router goes to Z home at every selection. No program read waits after one |
| D6 | **The TX-35 is the reference machine, in its existing folder, and the maintainer runs the air cut and the scrap cut** | One machine, one post |
| D7 | **Closed: no extra protection** | D1 saves nothing an older build could lose, and builds without this feature refuse a post with `[drill_head]` |
| | **DH1 waits for the layers sprint (#277)**, although it no longer edits `src/model.rs` | The sprint is close and edits `src/summary.rs` and `src/checks.rs` too |

Open:

| | Question | Blocks | Closed by |
|---|---|---|---|
| D2 | How the TX-35 selects a bit and releases it, with which numbers, and who applies its X, Y and length | DH3b, DH5 | the example program and the facts beside it |
| D4 | What starts and stops the drill motor, whether the program sets a speed, and whether the routing spindle must stand still | DH3b, DH5 | same |

By Open CNC's manual the control is an NC60A industrial PC with [Weihong's NcStudio](drill-head-research.md#the-tx-35); a photo of this machine's screen has to confirm it, because dealers list other TX-35 machines with an OSAI. That closes neither question, because the
machine's builder defines the drill head's codes. Until the example arrives, the software's version, the head's numbers and the bit positions are open too. The other machines' codes in the research are not a default for any of them.

## What the example program must contain

**One file that has run on this TX-35**, unedited, from the CAM and post used today, for a scrap panel with a few features at easy positions:

| In the program | Settles |
|---|---|
| 1. Route an outline with a routing tool | the normal tool change on this machine |
| 2. Two holes with one bit, at known positions, for example X100 Y100 and X300 Y200 | the selection; travel between holes |
| 3. Two holes with a **second bit** of another diameter, length and speed | the change from bit to bit, the release, whether `S` is used, how the length is applied |
| 4. Route again with the **same routing tool as in 1** | the way back when that tool never left the spindle |
| 5. One of the holes drilled in steps (pecks) | whether the machine's own drilling cycle is expected |
| The normal end of the program | what happens to a bit at the end |

**A second, short file that only drills** shows how a program starts and ends with a bit.

Beside the files:

- a dimensioned drawing or the CAM file, stock thickness and where Z0 is. **Without the drawn positions nobody can tell whether the offsets are in the program or in the machine**;
- the CAM's post file for the drill head. The present [`TX-35_ATC.pp`](../../tests/data/tx35/TX-35_ATC.pp) and the maintainer's Fusion post have no drill block, so another one probably exists. It answers more than any program;
- a photo of the control's screen with the software's name and version (NcStudio, by the manual), and the control's own code definitions: its `public.dat` file or a photo of its M-code table, if Open CNC allows it;
- the head: number of bits, the machine's number for each position, a photo from the front;
- where the bit offsets are entered in the control, and a photo of that page;
- how far a lowered bit reaches below the routing tool, and the longest routing tool in use;
- whether the motor has one fixed speed, and whether the control waits until the bit is down;
- permission to put the files in this repository, as with the VCarve files.

## Increments

Serial files: `src/toolnum.rs`, `src/toolpath/`, `src/post/`, `crates/patio-verify/`. DH1, DH2 and DH3 run in order.

Some of these files are almost at the 40 000 byte limit of `check-sizes.py`: on 23 December 2026 `toolpath/pipeline.rs` had 39 575 bytes (DH1, DH2),
`checks.rs` 39 054 (DH2) and `verify.rs` 37 362 (DH2, DH3a). Check them first, and split one in a commit of its own when the step does not fit.

| Step | What | Depends on | Without the example? |
|---|---|---|---|
| DH1 | `[drill_head] numbers`, `on_drill_head`, `ToolRef.drill_head`; a used bit is refused; texts | #277 merged | **yes** |
| DH2 | Lift, selection, travel at safe Z, across then down; the read-back's `M5` rule for a bit; refusals; `next_tool` skips bits; the refusal of DH1 lifted | DH1, #290 closed | **yes** |
| DH3a | Post flags; the read-back rules that hold on every machine | DH2 | **yes** |
| DH4 | Rack tab, tool picker, translations | DH2 | **yes**, beside DH3a |
| DH3b | Declared selection, release and motor, with their read-back rules | DH3a, **D2, D4** | no |
| DH5 | The TX-35's drill head, its example program and test, README | DH3b, DH4 | no |

The first four are safe without the example because no shipped post declares a `[drill_head]`, so no program anyone exports changes; DH1 and
DH2 prove that with unchanged goldens. They carry two risks. If D4 shows that the routing spindle must keep running, one row of DH2's table changes. If
D2 shows that the TX-35's program applies the offsets, the feature stops at DH4 until that exclusion is reconsidered. **Recommendation:** build DH1
and DH2 when the sprint has merged, and wait for the example before the rest if it is expected soon.

### DH1: which tools are on the head

```text
Base:        <origin/main SHA, with the layers sprint merged>
Scope:       [drill_head] numbers in the manifest; toolnum::on_drill_head; first-use numbers skip the head's; ToolRef.drill_head; every used bit stops the export; caps_summary, setup sheet and summary wording. No generator change, no saved-file change.
Owns:        src/post/mod.rs, src/post/manifest.rs, src/post/describe.rs, src/toolnum.rs, src/toolpath/pipeline.rs, crates/patio-verify/src/program.rs, src/setupsheet.rs, src/summary.rs
Depends on:  #277 merged
Plan:        docs/plans/drill-head.md#dh1-which-tools-are-on-the-head
Acceptance:  a bit from the rack and from the tool's own number is refused by name, in a test that fails without the refusal; first-use numbers skip the head's; a [drill_head] without atc or park_z, or with a number twice or 0, is a manifest error naming its line; the event size assertion holds; golden drift: none
Verify:      shared contract
Evidence:
```

### DH2: the generator

```text
Base:        <origin/main SHA after DH1>
Scope:       The bit column of the selection table; Drill's travel at safe Z with a bit; the refusals; next_tool skips bits; DH1's refusal lifted. A bit is written as T, M6, the post's G43 and M3 S. The read-back requires the M5 before a bit, whatever the post's property says. Changer tools and all existing posts write what they wrote.
Owns:        src/toolnum.rs, src/toolpath/emit.rs, src/toolpath/input.rs, src/toolpath/strategy/drill.rs, src/toolpath/pipeline.rs, src/toolpath/readback.rs, src/post/engine.rs, src/post/engine/, src/checks.rs, src/why.rs, crates/patio-verify/src/verify.rs, crates/patio-verify/src/verify/
Depends on:  DH1; #290 merged or closed (it rewrites drill.rs and input.rs)
Plan:        docs/plans/drill-head.md#dh2-the-generator
Acceptance:  with a test post, route, drill (two bits), route emits the table's events, with and without length_offset; drill only does too; each of these has a test that fails without it: the park lift before every selection and release but the program's first, a program that starts with a bit passes the read-back with length_offset, the M5 before a bit with stop_spindle_before_tool_change on and off (and a negative control without it), across then down without G43, safe-Z travel with a bit and the hop with a changer tool, each refusal, the next_tool skip; the prepare key changes for Drill only; cold, warm and PATIOCNC_NO_CACHE=1 agree; golden drift: none
Verify:      shared contract
Evidence:
```

### DH3a: post flags and general checks

```text
Base:        <origin/main SHA after DH2>
Scope:       The drill_head and from_drill_head flags in templates and Rhai; the read-back rules for a bit that hold on every machine. No new manifest key.
Owns:        src/post/engine.rs, src/post/engine/, src/post/template.rs, src/post/script.rs, src/post/check.rs, src/toolpath/readback.rs, crates/patio-verify/src/verify.rs, crates/patio-verify/src/verify/, docs/posts/authoring.md, docs/architecture/cam.md
Depends on:  DH2
Plan:        docs/plans/drill-head.md#dh3a-post-flags-and-general-checks
Acceptance:  template and Rhai tests per flag; a negative control per rule (a sideways cut, travel below the safe height, Z together with X, a G55 after a selection); --check-post renders a bit when the post declares one; independence::, tx35::; golden drift: none
Verify:      shared contract
Evidence:
```

### DH3b: the declared codes

```text
Base:        <origin/main SHA after DH3a>
Scope:       The select, length_offset, release and motor keys, in the shape D2 and D4 settle, with their read-back rules. No built-in post changes.
Owns:        src/post/manifest.rs, src/post/mod.rs, src/post/check.rs, src/toolpath/emit.rs, src/toolpath/readback.rs, crates/patio-verify/src/verify.rs, crates/patio-verify/src/verify/, docs/posts/authoring.md, docs/architecture/cam.md
Depends on:  DH3a; D2 and D4 approved
Plan:        docs/plans/drill-head.md#dh3b-the-declared-codes
Acceptance:  a negative control per rule: a missing or wrong selection, an undeclared M6 or G43, a cut before the motor code, an M3 under a motor of its own, a missing release before the next tool and at the end; golden drift: none
Verify:      shared contract
Evidence:
```

### DH4: the app

```text
Base:        <origin/main SHA after DH2>
Scope:       The rack tab's two groups, the tool picker's mark, texts. free_slot skips the head's numbers in core; no decision in gui/.
Owns:        gui/src/racktab.rs, gui/src/machmgr.rs, gui/src/audit.rs, gui/src/walkthrough.rs, gui/src/panels/project/operations.rs, src/toolnum.rs, locales/
Depends on:  DH2
Plan:        docs/plans/drill-head.md#dh4-the-app
Acceptance:  the drill head group appears only for a post that declares one, lists every number and edits the rack; operation_cards_do_not_run_out_of_the_panel_* in every language; the dialog audit draws the tab; golden drift: none
Verify:      integration
Evidence:
```

### DH5: the TX-35's drill head

```text
Base:        <origin/main SHA after DH3b and DH4>
Scope:       [drill_head] and its templates in the TX-35 post, the example program as an immutable reference, its test, the README and feature docs. No core change; tests/data/tx35/ untouched.
Owns:        examples/machines/tx35/, tests/data/tx35-drill/, tests/data/tx35_two_tools.project.json (its copy of the post only), tests/tx35_drill.rs, tests/main.rs, docs/features/machines-and-tools.md, CHANGELOG.md
Depends on:  DH3b, DH4; the example program
Plan:        docs/plans/drill-head.md#dh5-the-tx-35s-drill-head
Acceptance:  tx35_drill:: compares header, each selection, release and footer with the example and lists every intended difference; tx35:: and cli:: --check-post pass; "before the first cut" covers who applies the offsets, the bit's reach below the routing tool, holes near the table's edges and an air cut 20 mm above the stock; golden drift: none
Verify:      integration
Evidence:
```

## Risks

- **Offsets.** If neither the machine nor the program applies them, every hole is off by the head's distance to the spindle. The export cannot see that. The example settles it, and the air cut confirms it.
- **What the macro does.** The read-back cannot see how a bit comes down, as with `M6` today ([hardware assumptions](../architecture/cam.md#hardware-assumptions)). The simulation shows the bit, never the head or the routing tool beside it.
- **Reach.** With the head beside the spindle, holes near some edges of the table may be out of reach. PatioCNC does not know the offset, so it cannot warn.
- **The wrong post.** A rack made for a drill head, used with a post without one, turns T21 into a changer tool. That is already so for any rack and post that do not belong together; D7 accepts it.
- **A weaker read-back.** The motor declaration relaxes "cutting with the spindle off" for bits. It is tied to the head's numbers and has negative controls. Changer tools lose nothing.
- **Reverting.** Nothing is saved in projects or machines beyond the post package. Reverting DH5 leaves a TX-35 without a drill head; reverting DH2 brings back DH1's refusal. No revert writes a bit as a changer tool while the post still declares the head.

## Later (not scheduled)

- **Several bits at once.** Needs the bit layout in the machine, a matcher from hole patterns to bits, an event that selects a set, and a cross-check that understands one plunge making several holes. A separate plan.
- **Shorter travel between holes**, once the head's offsets and the clamps are known to PatioCNC.
- **Time for a bit selection** in the estimate, as for the changer's `M6` ([product follow-ups](product.md#safety-and-machine-validation)).
- **A drill bit tool shape** with a point angle, for through-hole depth and the 3D preview.
