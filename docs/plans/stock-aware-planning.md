# Should the toolpath engine know what material is left?

Nothing here is implemented. The maintainer asked for this study on 23 December 2026: sort the
[toolpath hunt](#sources)'s findings by cause, compare real options with a throwaway prototype, and recommend one or say that
it is not worth it. Written against `main` at `6c8760d`.

Every number below is a simulation on a grid. Nothing was cut on a machine, and a clean result is not a machine validation.

## Answer

1. **No stock model that the strategies share and ask while they plan.** Not one of the hunt's findings needs it. Every
   finding about load lies inside one operation, where the strategy already has all the facts, and the hunt's own local
   fixes (#316) take the 41 tools that overload in 676 random jobs down to 8. A model shared between operations would cost
   the rule that a strategy reads only its own input, the plan cache as it is, and new G-code in every strategy. It would
   buy shorter programs where operations overlap, not safety.
2. **Yes to knowing the stock after planning: one load check on the finished moves**, in the app's own checks. The app
   already replays every move on a height grid for three other checks; the same walk can measure what each move takes.
   On 0.5 mm cells it costs about 15 % of a generation and finds what 0.2 mm cells find. It holds for every strategy, tool shape
   and order of operations, also for the ones nobody has thought of yet.
3. **One written load rule first.** The app has no definition of what a pass may take. Counted by depth of bite, 28 of 44
   relief jobs still break the ball's pass depth after the fix; counted by the section removed, 5 do. Most of what is left
   after #316 is the rule, not the model.
4. **Finish the local fixes**, each in its own strategy: the ones already decided (T7, T17) and the two this study adds
   ([new cases](#cases-the-hunt-did-not-list)).
5. **True constant-engagement clearing is a separate product decision.** It needs a cleared-area model inside one
   operation, not a project-wide one. Today's adaptive rings already hold their load everywhere except in the first ring and
   in necks ([measured](#how-far-todays-adaptive-clearing-is-from-constant-engagement)).

## Scope

- The root cause of each hunt finding, and what a stock model would and would not have prevented.
- Four options, measured: a check on the finished moves, a stock model asked while planning (inside one operation, or
  shared by all), limiting engagement directly, and separate fixes only.
- What true adaptive clearing needs on top.
- Build steps for the recommendation, with tests, risks, order and decisions.

## Exclusions

- No production code. The prototype is not in the tree ([where it is](#the-prototype)).
- Machine dynamics, chip load per tooth, deflection and spindle power. "Load" here is geometry: how much material a move
  removes, and where on the tool.
- The checks that are about holding the work (T5, T15) and about the holder (T18). They are sorted below and keep their own
  decisions in the hunt report.
- A design for adaptive clearing itself. This plan lists what it would need.

## Where the code stands

| Fact | Where |
|---|---|
| A strategy reads only its own `OpInput`. No operation's toolpath is made from another operation's result | [CAM contracts](../architecture/cam.md#code-layout) |
| Operations are prepared in parallel, without a position, cached under a hash of their input. Plans are made one after the other and kept under `(prepare key, plan key, start position)` | `toolpath/pipeline.rs`, `toolpath/cache.rs` |
| The prepare key holds the operation's place in the list (`PrepInput.k`), so putting an operation in front prepares every later one again. Measured on the oval sign: 1069 ms cold, 24 ms warm, 1030 to 1215 ms after a drilled hole is put in front | `toolpath/input.rs` |
| The checks replay every move on a height grid (`Sim`, with the real tool shapes from `ToolGeo::rise`) and ask it about rapids through material, a rubbing shank and clamps. The grid has at most 250,000 cells: 0.14 to 0.42 mm on the sample projects, 3.45 mm on a 2440 x 1220 mm sheet | `checks.rs`, `sim.rs` |
| The code already has four models of the stock, each private: the preview and checks grid; V-carve's swept evidence while it plans; the outline opened by a disc for a pocket's rest tool; the relief's leftover mask. #316 adds a fifth (a grid that follows the stock through a relief's lines) and the hunt's harness a sixth, in the tests | `sim.rs`, `strategy/vcarve/stock/`, `rest.rs`, `strategy/relief.rs`; `strategy/relief/steps.rs` and `tests/toolpath_hunt/` on their branches |
| The primitives inventory judged the rest-machining models "not interchangeable" and asked for a separate design before any universal stock simulator | [primitives](cam-primitives.md#rest-machining), [R4.4](cam.md#r44--reusable-machining-primitives-extract-only-proven-common-semantics) |
| A skipped operation counts as not cut in the preview and the checks | [skip an operation, SD6](skip-operation.md#decisions) |

## The hunt's findings by cause

| Cause | Findings | Where the knowledge is | Would a stock model help? |
|---|---|---|---|
| **A. A pass takes for granted what earlier passes of the same operation removed.** The finishing ball reaches past the roughing (T1); the depth passes skip a slot that the finishing pass then cuts (T3); a ramp's floor is not levelled before the next pass (T8); roughing follows a wall next to a ledge (T16); corner notches are left to the finishing pass (T17) | T1, T3, T8, T16, T17, and G1 of the primitives plan | Inside one operation | Yes, a model of that operation's own cuts. #316 fixed T1 with one, and T3 and T8 without |
| **B. A light sideways load is promised and not kept**, and the pass depth is raised because of the promise | T4, T7 | Inside one operation, at one depth | Only for necks. The first ring and the way down are known without a model |
| **C. The stock is also what holds the work** | T5, T15, choice 8 (openings without tabs) | The whole program | Only as a check on the finished program |
| **D. The stock is an obstacle for what does not cut** | T18 (holder) | The whole program | As a check; the grid already serves the shank check |
| **E. Not about stock** | T2, T6, T9 to T14; the W findings about messages, doubles and arcs; all M findings | | No. The leftover findings (W4 to W6, W17) compare the result with the drawing, which the harness's goal model does |

Two things follow.

- **Every finding in A and B is inside one operation.** None needed another operation's result, so none needs stock that is
  shared between operations. What they share is a habit: each strategy reasons from what it assumes its earlier passes did,
  where it could have looked.
- **C and D are checks by nature.** They ask about the finished program in its final order, and no single strategy can
  answer them.

## The prototype

About 1000 lines on top of the hunt's harness: a height grid (`f32` per cell, the tool as a table of heights by radius, as
`Sim` has it). For every cutting move it reports the volume, the deepest bite, how far in from the tool's rim that bite
reaches, the engagement angle of a flat tool, and the **section**: the volume per mm of path, over a stretch of at least the
tool's radius, against a slot of the tool's full diameter at the pass depth. It ran on the hunt's 676 random jobs (1,211
tools that cut), the 48 golden projects, 27 small hand-made projects and a full sheet of twelve cabinet panels.

- **Before** is `main` at `fb62792` (nothing under `src/` changed up to `6c8760d`) with the harness of #313.
- **After** is the fixes branch of #316 at `b6ed077`.
- The code, the small projects and how to run them are in commit `2a76567` of this branch (`prototypes/stock-ledger/`).
  The commit after it removes them again, so the pull request holds documents only.

## What was measured

### The fixes work, and what is left is mostly the rule

Two ways to count an overloaded tool in the 676 jobs, on 0.2 mm cells. **Bite:** somewhere it goes deeper than its pass
depth, further in than a thin rim (0.3 of the radius, at least 0.5 mm). **Section:** somewhere it removes more than 1.5 times
a full-width slot at its pass depth.

| Kind and tool | Tools | Bite, before | Bite, after | Section, before | Section, after |
|---|---:|---:|---:|---:|---:|
| Profile inside | 92 | 10 | 2 | 9 | 2 |
| Profile on the line | 114 | 5 | 0 | 6 | 0 |
| Profile outside | 115 | 7 | 1 | 7 | 0 |
| Pocket | 89 | 2 | 2 | 1 | 1 |
| Relief, finishing ball | 44 | 36 | 28 | 18 | 5 |
| Relief, roughing | 43 | 1 | 1 | 0 | 0 |
| Relief, detail ball | 7 | 2 | 2 | 0 | 0 |
| Bore, Chamfer, Drill, Flute, Inlay, Photo, Plug, V-carve, a pocket's rest tool | | 0 | 0 | 0 | 0 |
| **All** | **1,211** | **63** | **36** | **41** | **8** |

The hunt's own examples behave the same way. T3 (a 40 mm square and a 6.35 mm slot, 18 mm deep): 18 mm at once over 52 mm,
section ×6.0, gone after the fix. T8 (60 x 40 mm part, tabs, ramp): 5.9 mm where 3 was asked over 167 mm, ×2.0, gone.

The eight that remain by section: two corner-relief jobs (T17, decided; ×5.5 in a 50 x 40 mm opening 18 mm deep with a
6 mm end mill), a finishing pass that is too wide for its tool (N2 below), and five relief finishing balls at ×1.6 to ×3.2.

The two counts disagree most on reliefs, and the bite alone cannot say which is right:

| Job | Bite | Reaches in from the rim | Section against a slot at the pass depth |
|---|---|---|---|
| T3 before the fix, 6 mm end mill, pass 3 | 18 mm | all the way | ×6.0 |
| Seed 570, relief after the fix, 3 mm ball, pass 1.0 | 10.5 mm | 0.65 mm | ×2.2 |
| Seed 430, relief after the fix, 3 mm ball, pass 1.3 | 10.5 mm | 0.65 mm | ×2.0 |
| Seed 654, relief, 3 mm ball, pass 3.6 | 10.4 mm | 0.51 mm | ×0.4 |
| Sample relief, 6.35 mm ball, pass 2.0 | 5.2 mm | 1.09 mm | ×0.5 |
| A finishing pass, 0.2 mm on an 18 mm wall, 6 mm end mill, pass 3 (by arithmetic) | 18 mm | 0.2 mm | ×0.2 |

The fix for T1 uses a third rule: more than a roughing layer under the middle 60 % of the ball. A rule on depth and width
lets the second and third row through or stops the last three, depending on where the rim is drawn. A rule on the section
sorts all six the way a machinist would. That is [decision SLD1](#decisions-for-the-maintainer).

### Cases the hunt did not list

All are still there after #316. None is as severe as T1 or T3.

| | What happens | Small example, measured after the fixes |
|---|---|---|
| **N1** | **A neck in a trochoidal or adaptive pocket is cut in the full width at the raised pass depth.** The loops and the light rings need room that the neck does not have. The section rule does not see it, because the raised pass depth is what was asked: it takes the engagement angle | Two 30 x 40 mm rooms joined by a neck of 7 x 20 mm, 6 mm end mill, 9 mm deep in one pass. Trochoidal: 102 mm at 150° or more, about 60 mm of it at the neck. Adaptive: 232 mm, the first ring of each room (T7) and the neck |
| **N2** | **"Leave on walls" is not held against the tool's size.** With a small tool the finishing pass takes a large part of the tool's width at full depth | Seed 535: profile inside, 1 mm end mill, 6 mm deep, pass 0.5, 0.5 mm on the walls: section ×2.6 (0.05 mm cells) to ×3.3 (0.2 mm cells). The bite count misses it |
| **N3** | A ball nose's finishing pass takes more than "leave on walls": the depth passes leave a fillet at the foot of the wall. Mild: within the section rule | Pocket 50 x 34 mm, 6 mm deep, 3 mm ball, pass 1, 0.5 mm on the walls, finishing at full depth: a strip 5.75 mm high and 0.72 mm wide, ×1.1 of a slot, ×1.6 of what the ball's own pass takes |
| **N4** | A V-bit in a profile takes a growing section with every equal pass, 1 : 3 : 5. Within the section rule; whether it is a fault is [SLD3](#decisions-for-the-maintainer) | 40 x 30 mm outline, 90° V-bit of 12.7 mm, 6 mm deep in three passes of 2: 3.9, 12 and 20 mm² per pass, outside and on the line. The last is ×0.8 to ×1.0 of a slot |
| **N5** | An operation cuts air where an earlier one was. Not a safety matter | A pocket 9 mm deep, then a profile inside the same rectangle to 18 mm: half of the profile's 1266 mm is air. Two overlapping pockets: 14 % of the second |

Looked for and not found, after the fixes: an island that leaves a channel just wider than the tool (18 mm at once before
#316, gone after), a wedge-shaped notch in a finishing pass, a short open line with a ramp, a helix in a pocket that only
just fits it, a rest tool with stock left on the walls, tabs with a ramp and a finishing pass. No rapid took material in
any of the 48 golden projects or the 676 jobs.

### What the grid costs

Golden projects, single thread, a plain array. "Checks today" is the whole of `checks::run`.

| Project | Generation | Checks today | Grid at 0.25 mm | Grid at 1 mm |
|---|---:|---:|---:|---:|
| Oval sign, 260 x 170 mm, 39,041 moves | 1250 to 1290 ms | 66 ms | 610 ms, 3.4 MB | 53 ms |
| Diamond inlay sign, 250 x 160 mm | 270 to 320 ms | 130 ms | 1060 to 1270 ms, 3.2 MB | 62 ms |
| Relief sample, 90 x 90 mm | 110 to 140 ms | 297 ms | 316 ms, 0.8 MB | 20 ms |
| Box sample, 200 x 150 mm | 21 ms | 30 ms | 10 ms, 2.4 MB | |

A sheet of 2440 x 1220 mm with twelve panels (outlines with tabs, dados, shelf-pin holes: 11,705 moves, 482 m of cutting,
generated in 18 ms; `checks::run` takes 52 ms on it, on cells of 3.45 mm):

| Cell | Cells | One array | In tiles of 64 x 64, only where cut | Time |
|---:|---:|---:|---:|---:|
| 1 mm | 3.0 M | 12 MB | 9 MB | 45 ms |
| 0.5 mm | 12.1 M | 46 MB | 25 MB | 109 ms |
| 0.25 mm | 48.5 M | 185 MB | 62 MB | 516 ms |
| 0.1 mm | 302.5 M | 1154 MB | 232 MB | 3.7 s |

How the cell size changes what is found, on the 676 jobs:

| Cell | Bite, before | Bite, after | Section, before | Section, after | Grid time, all jobs | Against generation |
|---:|---:|---:|---:|---:|---:|---:|
| 0.2 mm | 63 | 36 | 41 | 8 | 30 s | 85 % |
| 0.5 mm | 60 | 27 | 46 | 9 | 5.0 s | 14 % |
| 1 mm | 58 | 19 | 72 | 47 | 1.5 s | 4 % |

The gross faults (T1, T3, T8, T17) are found at every cell size, T3 even at 2 mm. A coarse grid loses the thin strips in
the bite count and **gives false alarms in the section count**: a 2 mm tool on 1 mm cells removes too much volume. The
section needs at least six cells across the tool. The prototype's grid has hard edges; `Sim` blends the rim over a cell, so
the product may do better than this.

One question to the grid, as a planner would ask it, at 0.25 mm: the highest stock under a 6 mm tool 5 µs (24 µs for
12.7 mm), the engagement angle from 36 points 1.4 µs. A hash of the whole grid for a cache key: 18 ms for 3.4 MB.

### How far today's adaptive clearing is from constant engagement

A 70 x 46 mm pocket, 9 mm deep, 6 mm end mill. Path length by engagement angle:

| Clearing | 0 to 60° | 60 to 150° | 150 to 180° (full width) |
|---|---:|---:|---:|
| Plain rings, 40 %, three passes of 3 mm | 427 mm | 2376 mm | 593 mm |
| Adaptive, 12 %, one pass of 9 mm | 2884 mm | 5 mm | 198 mm |
| Trochoidal, one pass of 9 mm, before #316 | 795 mm | 860 mm | 197 mm |
| Trochoidal, after #316 | 795 mm | 1004 mm | 27 mm |

The adaptive rings do what they promise: after the first ring nothing is cut above 60°, where 12 % stepover means 41°. The
198 mm are exactly the first ring (T7, decided: an opening). What is then left is N1, the necks. The T4 example (a 50 x 5 mm
slot, 3 mm tool, 9 mm deep) went from 92 mm in the full width to none.

## Options

| | A. Check the finished moves | B1. Stock model inside one operation | B2. Stock model shared by all operations | C. Limit engagement directly | D. Separate fixes only |
|---|---|---|---|---|---|
| **What it is** | The checks' replay measures what every move takes; warn or refuse | A strategy follows its own cuts while it prepares and adds or reorders passes (the T1 fix) | One grid for the job; each plan asks it and writes to it | Lower the feed where a move takes too much, or steer the path by the engagement angle | What #316 does: a rule from the geometry per finding |
| **Safety** | Catches every strategy and every order, also faults nobody listed. Cannot repair: without the fixes it only says no | Repairs. As good as the strategy's own rule; blind to what the strategy does not model | Repairs, and sees other operations. A fault in the shared model reaches the planner and its plan alike, unless the check stays apart | Feed: lowers chip load, not depth of cut or deflection; a 3 mm ball 11 mm deep in a slot stays wrong at any feed | Repairs what was found: 41 to 8 here. Nothing guards the next strategy or setting |
| **Accuracy** | On 0.5 mm cells as on 0.2 mm (46 and 9 against 41 and 8). Needs six cells across the smallest tool | The fix's grid is an eighth of the tool's radius | The whole sheet at the finest tool's cell | As the model it reads | Exact where the rule is geometry (slots); a threshold elsewhere |
| **Time** | 14 % of generation on 0.5 mm cells; 109 ms on a full sheet | Inside prepare, so cached and parallel. The T1 fix makes machining 1 to 5 % longer | Every plan after an edit is made again; nothing behind an edit stays cached | Feed: one more replay. Paths: [below](#what-true-constant-engagement-clearing-needs) | None |
| **Memory, full sheet** | 25 to 46 MB at 0.5 mm | The operation's own area only | 62 to 185 MB at 0.25 mm, for as long as plans are cached | As B1 or B2 | None |
| **Repeatable output** | Changes no output. Its messages depend on the cell size | Output now depends on a grid: a shape moved by a fraction of a cell can add or drop a pass | The same, and on the order of the operations | Feed words or whole paths depend on the grid | Unchanged |
| **G-code change** | None | Only the strategy that uses it, each time explained (as #316 did for the relief goldens) | Every strategy that asks; every golden file of a job with overlapping operations | Every engaged move | Per fix |
| **Typed preparation and cache** | Untouched. Runs after generation, as today | Fits: the model is part of the operation's typed prepared state, keyed by its own input | Breaks "a strategy reads only its own input". The plan key needs the stock, and one edit re-plans all that follows | Feed: a dress-up after planning. Paths: inside prepare, as B1 | Untouched |
| **V-bits, ball noses** | The grid has the true tool shape. The section against a slot is fair to every shape, but lenient for a cone ([SLD3](#decisions-for-the-maintainer)) | Each strategy models its own tool | As A | The engagement angle is defined for a flat tool only | Per fix |
| **Tabs** | Seen as stock that stays; T8 is found | The profile knows its own tabs | Would also see a neighbour's tabs (T5) | No help | Per fix |
| **Curves and arcs** | Judges the flattened moves of the output, so arcs and curves are covered at the job's accuracy | Works on the strategy's own polylines | As A | Loops must stay arcs after any change | Per fix |

**Check and repair in one step** (make the plan, check it, cut the offending moves in steps) was also considered. It is B2
by another name: the repaired plan depends on the stock, with the same cache and output costs, and a general repair
("go down in steps here") is worse than what the strategy can do with its own geometry (cut the slot to size in the depth
passes). Not pursued.

## What true constant-engagement clearing needs

It needs neither B2 nor the check. On top of today's code:

1. **A cleared-area model per depth level, inside one operation** (B1): what the tool has swept so far at this level, as
   polygons from the existing offset kernel or as a grid finer than the stepover (12 % of 6 mm is 0.72 mm, so cells of
   0.1 mm or less: 20 to 40 µs for a look under the tool, 4 µs for an engagement angle).
2. **A path maker that is steered by the engagement angle**, not by offsets: from an opening, step along the cleared edge
   and correct each step until the angle is on target. With a step of 0.25 mm and about eight tries a step that is some
   32,000 questions per metre of path, about 0.13 s per metre on 0.1 mm cells. This is an estimate from the measured cost
   of one question, not a measured planner.
3. **An opening and a way down** that never slot: helix, then spiral out. T7's decided fix is this part.
4. **Links through cleared area** at a small lift, and arcs fitted afterwards so that the program stays short.
5. **Necks and leftover corners**: where the target cannot be held, a slower and shallower rule and a note.
6. **Bookkeeping that a full-depth pass makes critical**: cutting length (T11) and holder against stock (T18).
7. **Repeatability**: an integer or fixed-point grid, a fixed order of steps, only exact arithmetic in a decision (no
   `sin` or `cos`), and golden files for every clearing case.
8. **Stock from earlier operations** only as an option at the very end (start from what is left). Everything above works on
   fresh stock, which is the safe assumption.

That is a strategy of its own, several PRs, with new golden files for every adaptive job. Today's rings with the decided
opening and a neck rule give most of the benefit: on the plain pocket above, the 198 of 3087 mm in the full width become
none. Whether the rest is wanted is [SLD6](#decisions-for-the-maintainer).

## Recommendation

**A, with D finished, and B1 only where a strategy needs it. Not B2, not C.**

- **The check (A) is the part that is missing.** The fixes are right and they are local. What the hunt showed is that
  nothing in the product tells the user, or the next contributor, when a strategy breaks its own pass depth. The harness
  does, but only in tests, on the seeds someone ran.
- **The rule comes first**, because the check, the harness and every fix need the same one.
- **B1 is already there** (V-carve's evidence, the relief's steps in #316) and stays private to each strategy until a
  second strategy needs the same model. That is [R4.4](cam.md#r44--reusable-machining-primitives-extract-only-proven-common-semantics)'s
  own rule, and the neck case (N1) is the likely second caller.
- **B2 is not worth it now.** No safety finding needs it. It gives up a contract and the cache for N5 alone, and N5 is
  better served by a line in the checks ("half of operation 2 cuts air: operation 1 was already there").
- **The check does not share its grid code with any planner.** The verifier's independence rule exists because a shared
  fault is invisible to both sides. The rule's numbers are shared; the code that applies them is not.

### Increments

Each stands alone. None changes a file format.

#### SL0: the load rule (documents only)

- Write the approved rule ([SLD1](#decisions-for-the-maintainer), SLD3, SLD8) into [CAM contracts](../architecture/cam.md):
  what a pass may take, for each tool shape, what a finishing pass may take, and what trochoidal and adaptive clearing
  promise.
- Name the home of the rule's constants: core, outside `toolpath`.
- **Acceptance:** `check-docs.py`. No code path changes.

```text
Scope:       The load rule as a CAM contract. No behaviour change.
Owns:        docs/architecture/cam.md (one section), docs/plans/stock-aware-planning.md; overlap: none
Depends on:  SLD1, SLD3 and SLD8 answered
Plan:        docs/plans/stock-aware-planning.md#sl0-the-load-rule-documents-only
Acceptance:  docs checks
Verify:      docs
```

#### SL1: the load check

- In the replay that `checks::run` already does: before a cutting move is stamped, measure its section against the rule.
  One finding per operation and tool, with the place, the depth and the factor, reported as the other replay checks are.
- A grid that fits the tools: 0.5 mm cells, finer when the smallest tool is under 3 mm (six cells across it), stored in
  tiles, inside the budget of [SLD4](#decisions-for-the-maintainer). Where the budget does not allow six cells across a
  tool, that tool is not judged and the finding list says so. The preview keeps its own limits.
- A warning at first (SLD2). The export review, the setup sheet and the JSON report show it like any other finding.
- After T7's opening has merged: the second finding of SLD8, a flat tool in trochoidal or adaptive clearing that is
  engaged over more than 150° for longer than its diameter at a pass depth above the tool's own.
- A line of information: the share of an operation that cuts air (N5, SLD7).
- **Tests:** hand-made move lists, so that they depend on no strategy: a slot at full depth (found), a 0.2 mm finishing
  strip on a high wall (not found), a ball and a V-bit at the pass depth (not found), a ramp over tabs as in T8 (found),
  the same moves as arcs, a 2 mm tool on the coarsest grid allowed (no false alarm), a skipped operation (its material
  stays). The programs of T3 and T8 from before #316, saved as G-code, must be found.
- **Gates:** on the benchmark fixtures the check adds at most 20 % to a cold generation and 64 MB on a full-sheet fixture;
  a generated program is byte-identical; the golden projects show no finding, and the 700-seed scan shows only the cases
  listed for SL2 and for the hunt's follow-up.
- **Rollback:** the finding is one kind in the checks registry; turning it off removes it.

```text
Scope:       A load finding from the checks' replay, and the air-cutting line. No toolpath or output change.
Owns:        src/checks/load.rs (new), the replay loop of src/checks.rs, src/sim.rs (grid limits and tiles),
             the checks page of docs/features; overlap: #277 edits src/checks.rs (T10, T11, T15): after it
Depends on:  SL0; #316 and #313 merged; #277's checks changes merged
Plan:        docs/plans/stock-aware-planning.md#sl1-the-load-check
Acceptance:  the tests above; benchmark gates; golden drift: none
Verify:      shared contract
```

#### SL2: close what the check still finds

One PR per strategy file, each with a test that fails without it and its golden changes explained.

- Pocket clearing: N1. A neck narrower than the loops or the light rings need is cut as a slot at the tool's own pass
  depth, with a note.
- Profile and Pocket: N2. "Leave on walls" is held to a share of the tool's diameter, or the finishing pass steps down.
- Relief: the five finishing balls above the factor, in the terms of SL0.
- T7 and T17 are decided and belong to the hunt's follow-up PR, not to this plan. T16 stays open in the hunt report: by
  section it is within the rule (×1.0).
- **Acceptance:** after each PR the harness's short run and the 700-seed scan show no finding for that strategy.

```text
Scope:       One strategy's remaining load findings. Output changes only for the jobs named in the commit.
Owns:        one of src/toolpath/strategy/{profile,pocket,relief}.rs with its tests; overlap: R4.2b migrates the
             same files (one PR at a time per file)
Depends on:  SL1; for Relief and Profile their R4.2b migration, see the order below
Plan:        docs/plans/stock-aware-planning.md#sl2-close-what-the-check-still-finds
Acceptance:  a failing-first test per case; golden drift: explained per snapshot
Verify:      shared contract
```

#### SL3: refuse above the hard limit

- When SL2 has left the scan clean: a move above the hard factor of SLD2 stops the export, with a message that names the
  setting to change.
- **Acceptance:** all golden projects and 5,000 random jobs export; the saved T3 program is refused.

```text
Scope:       The load finding blocks export above the hard limit. No toolpath change.
Owns:        src/checks/load.rs, the export gate; overlap: none expected
Depends on:  SL2 for Profile, Pocket and Relief
Plan:        docs/plans/stock-aware-planning.md#sl3-refuse-above-the-hard-limit
Acceptance:  the scan above; golden drift: none
Verify:      shared contract
```

Not scheduled: a shared model for one operation's own cuts (with R4.4, when N1 or adaptive clearing gives it a second
caller), and adaptive clearing itself (its own plan, after SLD6).

### Order relative to R4.2b and R4.4

| Step | Relation |
|---|---|
| SL0, SL1 | Independent of R4.2b and R4.4: they touch no strategy. They can go as soon as #316, #313 and #277's checks changes are in |
| SL2 | Shares files with R4.2b. Per strategy: migrate first, then fix, so that the fix is written once against the typed state. None of SL2's cases is severe enough to jump the queue. Pocket is already migrated, so N1 can go first |
| SL3 | After SL2 |
| A shared one-operation model | An R4.4 row, after R4.2b for Relief and after N1 shows what a second caller needs. It answers the inventory's "separate design": no universal simulator |
| Skip an operation, several sheets | The check follows them: a skipped operation's material stays (SD6), one grid per sheet |

### Decisions for the maintainer

| | Decision | Recommendation |
|---|---|---|
| **SLD1** | **What may one pass take?** (a) A depth under the middle of the tool, as the T1 fix has it. (b) A section: no more than a factor times a full-width slot at the pass depth. (c) Both | **(b), with a factor of 1.5.** One number for every tool shape, and finishing strips pass by themselves. After #316 it finds 8 of 1,211 tools, each explained above. The fixes keep their own geometric rules as long as the check passes them |
| **SLD2** | **Warn or refuse?** | Warn from ×1.5. Refuse from ×3 once SL2 is in. Before #316, ×3 finds 8 tools in the scan (six reliefs, a corner relief and N2) and the T3 example (×6.0), and lets T8 (×2.0) through with a warning; after, 3 (a corner relief, N2 and one relief) |
| **SLD3** | **Cones.** A slot is a lenient measure for a V-bit: a 90° bit of 12.7 mm may take 6 mm at once at a pass depth of 2 (36 mm² against 25, ×1.4), and equal passes take 1 : 3 : 5 (N4). (a) Accept, and say so in the contract. (b) A rule of its own for cones: the tip's depth per pass, or equal sections, which changes every multi-pass V-bit profile and chamfer | (a) for SL1. Decide (b) on its own. V-carve has its own evidence and is not touched |
| **SLD4** | **The check's budget** | 0.5 mm cells, six across the smallest tool; at most 20 % of a cold generation and 64 MB. Beyond that the smallest tools are not judged, and the check says so |
| **SLD5** | **Confirm: no stock model shared between operations at planning time**; the contract "a strategy reads only its own input" stays | Confirm. Reopen when adaptive clearing or rest machining across operations becomes a goal |
| **SLD6** | **Is true constant-engagement clearing a goal?** | Not now. Do T7 and N1 first, measure again, then decide with [the list](#what-true-constant-engagement-clearing-needs) |
| **SLD7** | **The air-cutting line (N5)** | Yes, as information in SL1. No change to planning |
| **SLD8** | **Should the check hold trochoidal and adaptive clearing to their promise?** The section rule cannot: the raised pass depth is what the user asked | Yes, as the second finding of SL1, once T7's opening is in. After #316 a plain trochoidal pocket still has 27 mm above 150°, so the limit needs the opening first |

## Risks

- **False alarms make users ignore the check.** The section rule passes finishing strips, ball noses and cones by itself.
  SL1 starts as a warning, and the 700-seed scan and the golden projects are its acceptance.
- **The grid decides what the check sees.** Six cells across the tool is a measured need, not a taste; SL1 has a test for
  the coarsest grid it allows. Small tools on a full sheet cost the most, which is what the budget of SLD4 is for.
- **Two grids in the checks** (the preview's limits and the check's tiles). SL1 changes `Sim`'s storage only if the
  benchmark gate holds for the preview too; otherwise the check carries its own small grid.
- **SL2 changes output.** Each PR names its jobs and explains every snapshot, as #316 did.
- **The 676 jobs are the hunt's generator**, not real projects. They overstate rare settings and may miss real habits. Of the
  golden projects only the two relief samples break the bite count, and they pass the section rule (×0.5).
- **The cache cost of B2 was not measured.** The case against it rests on the contract and on what it would buy. The
  figures given (a hash of the grid, memory per sheet) are parts of that cost, not the whole.
- **The prototype's section is an average over a stretch of path.** A very short overload is diluted. The bite count sees
  those, which is why the tables give both.

## Sources

- The toolpath hunt: `docs/engineering/toolpath-hunt.md` and `tests/toolpath_hunt/` in #313; its fixes in #316.
- [CAM contracts](../architecture/cam.md), the [CAM plan](cam.md) and the [primitives inventory](cam-primitives.md).
- The prototype: see [above](#the-prototype).
