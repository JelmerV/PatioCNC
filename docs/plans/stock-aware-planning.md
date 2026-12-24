# Should the toolpath engine know what material is left?

Nothing here is implemented. The maintainer asked for this study on 23 December 2026: sort the
[toolpath hunt](#sources)'s findings by cause, compare real options with a throwaway prototype, and recommend one or say that
it is not worth it. Written against `main` at `6c8760d`. An [independent review](#independent-review) attacked the first
version; this version carries its corrections.

The maintainer approved [SLD1 to SLD8](#decisions-for-the-maintainer) on 24 December 2026, each as proposed, with one
condition: [a test cut](#the-test-cut) must confirm the short limit before any toolpath changes for it.

Since the measurements the hunt (#313), its fixes (#316) and its follow-up (#326, with T7's opening and T17's notches) have merged,
so SL1 can start. The numbers below are from before #326; SL1 measures again.

Every number below is a simulation on a grid. Nothing was cut on a machine, and a clean result is not a machine validation.

## Answer

1. **A stock model that the strategies share and ask while they plan is not worth it.** No finding of the hunt needs one.
   Every finding about load lies inside one operation, where the strategy already has all the facts, and for load fresh
   stock is the worst case, so not knowing what an earlier operation removed is never the unsafe side. A shared model would
   cost the rule that a strategy reads only its own input, re-made plans behind every edit, and new G-code in every strategy.
   It would buy shorter programs where operations overlap. The reviewer looked for a counter-example and found none.
2. **What is missing is a written load rule.** The app does not define what a pass may take. After the hunt's fixes (#316)
   8, 36 or 38 of 1,211 tools still overload in 676 random jobs, depending only on how "overload" is measured. A default
   finishing pass reads ×1.0 or ×1.4 of a full slot, one with 1 mm on the walls ×1.2 or ×4.6. SLD1 now sets it, and a test cut
   has to confirm its short limit.
3. **Enforce the rule in the hunt's harness first.** It judges the final G-code, it is independent of the generator, and
   it costs users nothing. Then close what it finds, each fix in its own strategy.
4. **A load check in the product is a later go or no-go.** It would warn about the user's own job, which no test sample
   covers. This study does not yet support it: the prototype costs a median 67 % of a job's generation time, 0.4 to 0.6 s on
   a full sheet that generates in 18 ms, and such a check cannot name a setting to change.
5. **True constant-engagement clearing is a separate product decision.** It needs a cleared-area model inside one
   operation, not a project-wide one. Today's adaptive rings already hold their load except in the first ring and in necks.

## Scope

- The root cause of each hunt finding, and what a stock model would and would not have prevented.
- Options, measured where a prototype was built: a check on the finished moves, a stock model asked while planning (inside
  one operation, or shared by all), limiting engagement directly, separate fixes only.
- What true adaptive clearing needs on top.
- Build steps, tests, risks, order and decisions.

## Exclusions

- No production code. The prototype is not in the tree ([where it is](#the-prototype)).
- Machine dynamics, chip load per tooth, deflection and spindle power. "Load" here is geometry: how much material a move
  removes and where on the tool. The rule checks a strategy against the pass depth the user asked for, not whether that
  pass depth is wise.
- The checks about holding the work (T5, T15) and about the holder (T18). They keep their decisions in the hunt report.
- A design for adaptive clearing itself.

## Where the code stands

| Fact | Where |
|---|---|
| A strategy reads only its own `OpInput`. No operation's toolpath is made from another operation's result | [CAM contracts](../architecture/cam.md#code-layout) |
| Operations are prepared in parallel, without a position, cached under a hash of their input. Plans are made one after the other and kept under `(prepare key, plan key, start position)`, so plans are already chained by where the previous one ends | `toolpath/pipeline.rs`, `toolpath/cache.rs` |
| The prepare key holds the operation's place in the list, so putting an operation in front prepares every later one again: oval sign 1069 ms cold, 24 ms warm, 1030 to 1215 ms after a drilled hole is put in front | `PrepInput.k` in `toolpath/input.rs` |
| The checks replay the generator's moves on a height grid (`Sim`, tool shapes from `ToolGeo::rise`) for rapids through material, a rubbing shank and clamps. At most 250,000 cells: 0.14 to 0.42 mm on the samples, 3.45 mm on a 2440 x 1220 mm sheet (the hunt's M6). The job cannot be cancelled, runs again after every regeneration, and Export waits for it | `checks.rs`, `sim.rs`, `gui/src/app/generate.rs` |
| No check finding blocks an export today, in the app or in `patio-gcode` | `App::export_blocked`, `src/bin/patio-gcode.rs` |
| The code has four private models of the stock: the preview and checks grid; V-carve's swept evidence while it plans; the outline opened by a disc for a pocket's rest tool; the relief's leftover mask. #316 adds a fifth (a grid that follows the stock through a relief's lines) and the hunt's harness a sixth, in the tests | `sim.rs`, `strategy/vcarve/stock/`, `rest.rs`, `strategy/relief.rs`; `strategy/relief/steps.rs`, `tests/toolpath_hunt/` |
| The primitives inventory judged the rest-machining models "not interchangeable" and asked for a separate design before any universal stock simulator | [primitives](cam-primitives.md#rest-machining), [R4.4](cam.md#r44--reusable-machining-primitives-extract-only-proven-common-semantics) |
| `checks.rs` has 39,353 bytes of the 40,000 allowed and is a serial file of #277, the drill head (DH2), skip an operation (SK2) and several sheets (MS3) | `check-sizes.py`; those plans |

## The hunt's findings by cause

| Cause | Findings | Where the knowledge is | Would a stock model help? |
|---|---|---|---|
| **A. A pass takes for granted what earlier passes of the same operation removed.** The finishing ball reaches past the roughing (T1); the depth passes skip a slot that the finishing pass then cuts (T3); a ramp's floor is not levelled before the next pass (T8); roughing follows a wall next to a ledge (T16); corner notches are left to the finishing pass (T17) | T1, T3, T8, T16, T17, and G1 of the primitives plan | Inside one operation | Yes, a model of that operation's own cuts. #316 fixed T1 with one, and T3 and T8 without |
| **B. A light sideways load is promised and not kept**, and the pass depth is raised because of the promise | T4, T7 | Inside one operation, at one depth | Only for necks. The first ring and the way down are known without a model |
| **C. The stock is also what holds the work** | T5, T15, choice 8 (openings without tabs) | The whole program | Only as a check on the finished program |
| **D. The stock is an obstacle for what does not cut** | T18 (holder) | The whole program | As a check; the grid already serves the shank check |
| **E. No pass depth is applied at all** | W8 (an inlay's V-bit: 2.7 mm at a pass of 0.5) | Inside one operation | No: a missing depth schedule |
| **F. Not about stock** | T2, T6, T9 to T14; W2, W3, W7, W9 to W16; all M findings. W1 needs another operation's *drawing* (the holes of its parts), not its stock. W4 to W6 and W17 compare the result with the drawing, which the harness's goal model does | | No |

Two things follow.

- **Every finding in A, B and E is inside one operation.** None needed another operation's result. What they share is a
  habit: each strategy reasons from what it assumes its earlier passes did, where it could have looked.
- **C and D are checks by nature.** They ask about the finished program in its final order.

The hunt's generator puts a second operation on the same place in about a third of its jobs, so "no finding needs it" is a
statement about that sample and about the reasoning above, not a proof.

## The prototype

About 1000 lines on top of the hunt's harness: a height grid (`f32` per cell, the tool as a table of heights by radius). For
every cutting move it reports the volume, the deepest bite, how far in from the tool's rim that bite reaches, and the
engagement angle of a flat tool. It ran on the 676 random jobs (1,211 tools that cut), the 45 golden projects, some 30 small
hand-made projects and one made-up sheet of twelve cabinet panels.

- **Before** is `main` at `fb62792` (nothing under `src/` changed up to `6c8760d`) with the harness of #313. **After** is
  the fixes branch of #316 at `b6ed077`.
- The code, the small projects and how to run them are in commit `2a76567` of this branch (`prototypes/stock-ledger/`).
  The commit after it removes them again, so the pull request holds documents only. The reviewer's extended copy, its raw results
  and the last few small cases (the finishing strips of N2, the shifted and scaled relief) are not in the repository.

Three ways to call a tool overloaded, all against the pass depth asked for:

| Measure | What it is | What it cannot see |
|---|---|---|
| **Bite** | Somewhere it goes deeper than its pass depth, further in than a thin rim (0.3 of the radius, at least 0.5 mm) | Moves shorter than the rim: 94 % of a bore's cutting, 19 to 22 % of a pocket's or a profile's. Its counts are lower bounds |
| **Section, averaged** | Volume per mm of path over a stretch of at least the tool's radius, more than 1.5 times a full-width slot at the pass depth. A short move beside a long one is averaged over both | Short overloads; plunges and moves steeper than 1 in 5 (22 % of a relief ball's volume, all of a drill's) |
| **Section, local** (the reviewer's) | The same, cut in pieces of 0.5 mm, over 1 mm | Plunges and steep moves; it also counts the corner of every finishing pass |

Not judged by any of them: drills, and the main tools of Inlay, Plug and Photo, which have no pass depth in the harness (249
of the 1,211). Against a full slot a cone can hardly fail: against a groove of its own shape, 146 V-bit, engraving and ball
tools are over ×1.5 after the fixes (Chamfer 57 of 110).

## What was measured

### The fixes work; how much is left depends on the measure

676 jobs, 0.2 mm cells, tools over the limit before → after #316:

| Kind and tool | Tools | Bite | Section ×1.5, averaged | Section ×1.5, local |
|---|---:|---:|---:|---:|
| Profile inside | 92 | 10 → 2 | 9 → 2 | 11 → 3 |
| Profile on the line | 114 | 5 → 0 | 6 → 0 | 17 → 13 |
| Profile outside | 115 | 7 → 1 | 7 → 0 | 7 → 0 |
| Pocket | 89 | 2 → 2 | 1 → 1 | 2 → 2 |
| Relief, finishing ball | 44 | 36 → 28 | 18 → 5 | 27 → 20 |
| Relief, roughing and detail | 50 | 3 → 3 | 0 → 0 | 0 → 0 |
| Bore, Chamfer, Flute, V-carve, rest tools | | 0 | 0 | 0 |
| **All** | **1,211** | **63 → 36** | **41 → 8** | **64 → 38** |
| **Over ×3** | | | 8 → 3 | 22 → 8 |

The hunt's own examples: T3 (a 40 mm square and a 6.35 mm slot, 18 mm deep) takes 18 mm at once over 52 mm, ×6.0, gone
after the fix. T8 (60 x 40 mm part, tabs, ramp) takes 5.9 mm where 3 was asked, ×2.0, gone. T17 (a 50 x 40 mm opening, 18 mm
deep, T-bones) is ×5.5 and decided. T4 and T7 pass every section measure, because the raised pass depth is what was asked;
they show in the [engagement angle](#how-far-todays-adaptive-clearing-is-from-constant-engagement). T16 was not reproduced
on its own: the one job that has it (seed 654) reads ×1.0 to ×1.1 over 1 mm.

What the measures disagree about:

| Case, after #316 | Bite | Averaged | Local |
|---|---|---|---|
| Finishing pass, 0.2 mm on an 18 mm wall, 6 mm end mill, pass 3 | not found | ×1.0 | ×1.4, at each inside corner |
| The same with 1.0 mm on the walls | 18 mm, 0.95 mm in | ×1.2 | ×4.6, at each inside corner |
| Relief, 3 mm ball, pass 1.0 (seed 570) | 10.5 mm, 0.65 mm in | ×2.2 | ×2.8 |
| Sample relief, 6.35 mm ball, pass 2.0 | 5.2 mm, 1.09 mm in | ×0.5 | ×1.7 |
| Relief, 6 mm ball, pass 2.1 (seed 10): 1 mm links at the bottom | not found | ×1.0 | ×3.7 |

The corner figures are real geometry: where a full-depth finishing pass meets the next wall, it faces that wall's strip over
its whole width for as long as the strip is thick. Whether 1 mm of that is an overload is a machining judgement that a
simulation cannot make. [SLD1](#decisions-for-the-maintainer) sets the limit and [a test cut](#the-test-cut) has to confirm it.

### Cases the hunt did not list

All are still there after #316. None is as severe as T1 or T3.

| | What happens | Small example, after the fixes |
|---|---|---|
| **N1** | **A neck in a trochoidal or adaptive pocket is cut in the full width at the raised pass depth.** The loops and the light rings need room that the neck does not have. Only the engagement angle shows it | Two 30 x 40 mm rooms joined by a neck of 7 x 20 mm, 6 mm end mill, 9 mm deep in one pass. Trochoidal: 102 mm at 150° or more. Adaptive: 232 mm, the first ring of each room (T7) and the neck |
| **N2** | **"Leave on walls" is not held against the tool's size**, and a full-depth finishing pass meets it head-on in every inside corner | 40 x 30 mm opening, 1 mm end mill, 3 mm deep, pass 0.5, finishing at full depth. With 0.5 mm on the walls: ×3.1 averaged, ×4.5 local. With 0.2 mm: ×1.2 and ×2.2. The bite count sees neither |
| **N3** | A ball nose's finishing pass takes more than "leave on walls": the depth passes leave a fillet at the foot of the wall | Pocket 50 x 34 mm, 6 mm deep, 3 mm ball, pass 1, 0.5 mm on the walls: a strip 5.75 mm high and 0.72 mm wide; ×1.1 averaged, ×3.3 local at the corner |
| **N4** | A V-bit in a profile takes a growing section with every equal pass, 1 : 3 : 5 | 40 x 30 mm outline, 90° V-bit of 12.7 mm, 6 mm deep in three passes of 2: 3.9, 12 and 20 mm² per pass. The last is ×0.8 to ×1.0 of a slot |
| **N5** | An operation cuts air where an earlier one was. Not a safety matter | A pocket 9 mm deep, then a profile inside the same rectangle to 18 mm: half of the profile's 1266 mm is air. Two overlapping pockets: 14 % of the second |

Looked for and not found after the fixes: an island that leaves a channel just wider than the tool (18 mm at once before
#316), a wedge-shaped notch in a finishing pass, a short open line with a ramp, a helix in a pocket that only just fits, a
rest tool with stock left on the walls, tabs with a ramp and a finishing pass, a chamfer before its profile (about three
times the section of one after it, within limits, and the app has a finding for the order). No rapid took material in any
golden project or random job.

### What a grid costs

The prototype is a plain single-thread array. "Grid only" keeps the stock; "measuring" adds the bite, the section and the
engagement angle, which is what a check would run.

| | Generation | `checks::run` today | Grid only | Measuring |
|---|---:|---:|---:|---:|
| Oval sign, 39,041 moves, 0.25 mm | 1250 to 1290 ms | 66 ms | 610 ms, 3.4 MB | 740 ms |
| Diamond inlay sign, 0.25 mm | 270 to 320 ms | 130 ms | 1060 to 1270 ms | the same |
| Diamond inlay sign, 0.5 mm | 338 ms | | | 276 ms |
| Relief sample, 0.5 mm | 122 ms | 297 ms | | 85 ms |
| Sheet 2440 x 1220 mm, 482 m of cutting, 1 mm | 12 to 18 ms | 39 to 52 ms | 28 to 46 ms, 12 MB | 307 to 586 ms |
| The same, 0.5 mm | | | 109 to 165 ms, 46 MB (25 MB in tiles) | 414 to 609 ms |
| The same, 0.25 mm | | | 516 ms, 185 MB (62 MB in tiles) | 0.9 to 1.2 s |

- Over the 676 jobs at 0.5 mm the grid costs 14 % of all generation time, but per job the median is 67 %: 546 jobs are
  over 20 % and 267 over 100 %. Slow reliefs and V-carves hide that in the total.
- `Sim` keeps at least four copies of its grid while it runs on threads, so 12 million cells would be four times 46 MB.
  Nothing was measured inside `Sim`.
- **Cell size.** The bite count finds 63, 60 and 58 tools before the fixes at 0.2, 0.5 and 1 mm. The averaged section
  finds 41, 46 and 72 before and 8, 9 and 47 after: on 1 mm cells a 2 mm tool removes too much volume. A section needs at
  least six cells across the tool. T3 is found even at 2 mm.
- One question to the grid, as a planner would ask it, at 0.25 mm: the highest stock under a 6 mm tool 5 µs (24 µs for
  12.7 mm), an engagement angle from 36 points 1.4 µs. A hash of the whole grid for a cache key: 18 ms for 3.4 MB.

### What a model inside one operation costs (the T1 fix)

#316's relief grid is the one measured instance of a strategy that follows its own cuts.

- **Calculation:** the relief sample generates in 93 to 126 ms where it took 18 to 19 ms; the shaped relief in 559 to
  784 ms where it took 104 to 114 ms. Its grid may hold 12 million cells.
- **Machining time:** 1 to 5 % longer by the hunt's figure. One small relief (seed 570 as the harness shrinks it) went
  from 431 to 2,538 moves.
- **G-code:** the 40 golden files of the two relief samples changed.
- **Repeatability:** the same input gives the same output. Moving the model by 0.02 to 0.13 mm changes nothing: the grid
  moves with the operation. Scaling it by 0.05 % changes the number of moves from 2,538 to 2,487 (2 %); without the grid
  the number does not change up to 1 %. Small edits now make uneven steps in the program's length.

### What re-made plans cost (the price of a shared model)

A shared model makes every plan behind an edit depend on the stock. The reviewer measured the floor of that: every plan
made again, every preparation still cached.

| Project | Cold | Warm | Every plan re-made |
|---|---:|---:|---:|
| Oval sign | 1160 to 1192 ms | 33 ms | 349 to 455 ms |
| Diamond inlay sign | 270 ms | 31 ms | 204 ms |
| Relief sample | 127 ms | 3.2 ms | 3.3 ms |
| Panel sheet | 16 ms | 10 ms | 14 ms |

Real for V-carve routes, nothing elsewhere. It is a lower bound: a planner that asks the stock would move work from
prepare to plan. No shared model was built, so its own time, its memory while plans are cached and its output changes are
not measured.

### How far today's adaptive clearing is from constant engagement

A 70 x 46 mm pocket, 9 mm deep, 6 mm end mill. Path length by engagement angle:

| Clearing | 0 to 60° | 60 to 150° | 150 to 180° (full width) |
|---|---:|---:|---:|
| Plain rings, 40 %, three passes of 3 mm | 427 mm | 2376 mm | 593 mm |
| Adaptive, 12 %, one pass of 9 mm | 2884 mm | 5 mm | 198 mm |
| Trochoidal, one pass of 9 mm, before #316 | 795 mm | 860 mm | 197 mm |
| Trochoidal, after #316 | 795 mm | 1004 mm | 27 mm |

The adaptive rings do what they promise: after the first ring nothing is cut above 60°, where 12 % stepover means 41°. The
198 mm are exactly the first ring (T7, decided: an opening). What is then left is N1. The T4 example (a 50 x 5 mm slot, 3 mm
tool, 9 mm deep) went from 92 mm in the full width to none.

## Options

| | A. Check the finished moves | B1. Stock model inside one operation | B2. Stock model shared by all operations | C. Limit engagement directly | D. Separate fixes only |
|---|---|---|---|---|---|
| **What it is** | Replay the moves and measure what each takes. **A1:** in the hunt's harness, on the final G-code, in CI. **A2:** in the product, warn or refuse | A strategy follows its own cuts while it prepares and adds or reorders passes (the T1 fix) | One grid for the job; each plan asks it and writes to it | Lower the feed where a move takes too much, or steer the path by the engagement angle | What #316 mostly does: a rule from the geometry per finding |
| **Built here?** | A1's measure, yes. A2 not inside `Sim` | No; #316's is measured | No | No | #316 is measured |
| **Safety** | Catches every strategy and order that it judges, on the jobs it sees: A1 the sampled ones, A2 the user's own. Cannot repair. Not for plunges, drills, cones or tools without a pass depth until the rule covers them | Repairs. As good as the strategy's own rule | Repairs, and sees other operations; no finding needs that | Feed lowers chip load, not depth of cut or deflection. Not measured | Repairs what was found: 20 to 59 % of the cases remain, by the measure |
| **Accuracy** | Six cells across the smallest tool, or the section gives false alarms | The fix's grid is an eighth of the tool's radius | The whole sheet at the finest tool's cell | As the model it reads | Exact where the rule is geometry (slots); a threshold elsewhere |
| **Time** | A1: CI time only. A2: median 67 % of a job's generation at 0.5 mm; 0.4 to 0.6 s on a full sheet | Relief generation 5 to 7 times slower, inside a cached prepare | At least all plans behind an edit: 0.2 to 0.45 s on the signs | Not measured | None |
| **Memory, full sheet** | A2: 25 to 46 MB at 0.5 mm, times `Sim`'s copies | The operation's own area, up to 12 million cells | 62 to 185 MB at 0.25 mm, for as long as plans are cached | Not measured | None |
| **Repeatable output** | Changes no output. A finding near the limit can flip with the cell (jobs at ×1.48 exist); not measured | Same input, same output; moving the job changes nothing; a 0.05 % change in size changes 2 % of the moves | The same, and on the order of the operations; a grid fixed to the stock also reacts to moving a shape | Depends on the grid | Unchanged |
| **G-code change** | None | The strategy that uses it: 40 golden files for reliefs | Every strategy that asks; not measured | Every engaged move | Per fix. #316 as a whole changes 498 golden and snapshot files, most for other fixes |
| **Typed preparation and cache** | Untouched | Fits: the model is part of the operation's typed prepared state, keyed by its own input | Breaks "a strategy reads only its own input"; the plan key needs the stock | Feed: a dress-up after planning. Paths: inside prepare, as B1 | Untouched |
| **V-bits, ball noses** | The grid has the true shape; the reference decides. A full slot is fair to balls and lenient for cones | Each strategy models its own tool | As A | The engagement angle is defined for a flat tool only | Per fix |
| **Tabs** | Seen as stock that stays; T8 is found at ×2.0 | The profile knows its own tabs | Would also see a neighbour's tabs (T5) | No help | Per fix |
| **Curves and arcs** | The moves are straight chords of the flattened output. Short chords are where the bite count is blind and the section needs its averaging length. No curve case was measured | Works on the strategy's own polylines | As A | Loops must stay arcs | Per fix |

**Check and repair in one step** (make the plan, check it, cut the offending moves in steps) is B2 by another name: the
repaired plan depends on the stock, and a general repair is worse than what a strategy can do with its own geometry.

## What true constant-engagement clearing needs

Neither B2 nor a check. On top of today's code:

1. **A cleared-area model per depth level, inside one operation** (B1): what the tool has swept at this level, as polygons
   from the offset kernel or as a grid finer than the stepover (12 % of 6 mm is 0.72 mm, so cells of 0.1 mm or less: 20 to
   40 µs for a look under the tool, 4 µs for an engagement angle).
2. **A path maker steered by the engagement angle**, not by offsets. With a step of 0.25 mm and about eight tries a step
   that is some 32,000 questions per metre of path, about 0.13 s per metre. An estimate from the cost of one question, not a
   measured planner.
3. **An opening and a way down** that never slot: helix, then spiral out. T7's decided fix is this part.
4. **Links through cleared area** at a small lift, and arcs fitted afterwards.
5. **Necks and leftover corners**: where the target cannot be held, a slower and shallower rule and a note.
6. **Bookkeeping that a full-depth pass makes critical**: cutting length (T11) and holder against stock (T18).
7. **Repeatability**: an integer grid, a fixed order of steps, only exact arithmetic in a decision, golden files for every
   clearing case. The relief grid shows what to expect otherwise.
8. **Stock from earlier operations** only as an option at the end. Everything above works on fresh stock.

That is a strategy of its own. Today's rings with the decided opening and a neck rule give most of it: on the pocket above,
the 198 of 3087 mm in the full width become none. Whether the rest is wanted is [SLD6](#decisions-for-the-maintainer).

## Recommendation

**The rule, then A1, then D. B1 where a strategy needs it. Not B2. A2 and C are not decided by this study.**

- **B2 is not worth it.** No finding needs it, fresh stock is the safe assumption for load, and it gives up a contract for
  N5, which a line of information would serve.
- **The rule comes first.** Three reasonable measures give 8, 36 and 38. Any check or fix built before the rule is built on
  one of them by accident.
- **A1 before A2.** The harness is the independent judge: it reads the final G-code. A product check would read the
  generator's own moves with the generator's own tool shapes, so it is a consistency check, not verification. A1 turns the
  hunt from a one-time search into a standing gate at no cost to users.
- **D with the rule as its target.** The fixes are right and local. B1 stays private to a strategy until a second one needs
  the same model ([R4.4](cam.md#r44--reusable-machining-primitives-extract-only-proven-common-semantics)'s own rule); N1 is
  the likely second caller.
- **A2 has one real argument**: it sees the user's job, not a sample. Against it: the cost above, a warning the user cannot
  resolve with a setting, and false alarms near the limit. SL3 is where that is settled, with measurements inside `Sim`.

### Increments

Three steps; SL2 is two or three PRs. None changes a file format.

#### SL1: the rule, written and enforced in the harness

- The approved rule ([SLD1](#decisions-for-the-maintainer), SLD3) as a section of [CAM contracts](../architecture/cam.md):
  what a pass may take, over what length of path, for level moves, ramps and plunges, for each tool shape, for a finishing
  pass, and what trochoidal and adaptive clearing promise (SLD8).
- The harness's judge measures exactly that: pieces of fixed length, a fixed cell relative to the tool, every cutting move,
  every tool with a pass depth. Tools without one are listed as not judged.
- The short run in CI fails on a new finding; `known.txt` holds the open ones with their plan step.
- **Tests:** hand-made G-code, independent of any strategy: a slot at full depth (found), the default finishing strip (as
  the rule says), a ball and a V-bit at their pass depth, a ramp over tabs as in T8 (found), a plunge, the same cut as
  short chords, a 2 mm tool on the coarsest grid allowed (no false alarm), a job moved by a third of a cell (same verdict).
  The programs of T3 and T8 from before #316, saved as G-code, must be found.
- **Rollback:** tests and documents only.

```text
Scope:       The load rule as a CAM contract and as the hunt harness's judge. No product code, no output change.
Owns:        docs/architecture/cam.md (one section), tests/toolpath_hunt/, docs/engineering/toolpath-hunt.md; overlap: #313 (after it)
Depends on:  nothing open: #313 and #316 have merged (SLD1, SLD3 and SLD8 are approved)
Plan:        docs/plans/stock-aware-planning.md#sl1-the-rule-written-and-enforced-in-the-harness
Acceptance:  the tests above; the scan's findings listed in known.txt; golden drift: none
Verify:      leaf
```

#### SL2: close what the rule finds

Each PR has a test that fails without it and explains every changed snapshot.

- **Clearing** (`toolpath/plan.rs`, `dressup/`): N1. A neck narrower than the loops or the light rings need is cut as a
  slot at the tool's own pass depth, with a note. T7's opening is in (#326); in
  turn with the R4.4 extractions that edit `plan.rs`.
- **Walls** (`strategy/profile.rs`, `plan.rs`): N2 and N3, as far as the rule calls them faults: hold "leave on walls" to a
  share of the tool, or let the finishing pass step down.
- **Relief** (`strategy/relief/`): the finishing balls the rule still finds; `relief.rs` is near the size limit.
- **Not before [the test cut](#the-test-cut):** any fix for a case that only the short limit finds. That is the corner
  part of N2 and N3 and the relief's short links.
- T7 and T17 are fixed in the hunt's follow-up (#326). W8 and T16 stay with the hunt report.

```text
Scope:       One area's remaining load findings. Output changes only for the jobs named in the commit.
Owns:        one of: src/toolpath/plan.rs + dressup/ (clearing); strategy/profile.rs (walls); strategy/relief/ (relief);
             overlap: R4.2b and R4.4 edit the same files, one PR at a time per file
Depends on:  SL1; the R4.2b migration of the strategy touched; the test cut, for a case that only the short limit finds
Plan:        docs/plans/stock-aware-planning.md#sl2-close-what-the-rule-finds
Acceptance:  a failing-first test per case; known.txt shrinks; golden drift: explained per snapshot
Verify:      shared contract
```

#### SL3: a load check in the product (only after SLD2 says go)

- First a measurement inside `Sim`, on the benchmark fixtures and a full sheet with a 2 mm tool: time, memory with its
  copies, and findings on every golden project. The numbers go to the maintainer before anything is built.
- If it goes ahead: at export only, not after every regeneration; a warning with the place, the depth and the factor; in
  the app and in `patio-gcode validate`. `checks.rs` is split first, in a commit of its own.
- Refusing an export on a finding is not part of this step. No finding blocks an export today, so that needs a gate in the
  app and the CLI and a decision of its own.

```text
Scope:       A load warning at export from a replay of the moves. No toolpath or output change.
Owns:        src/checks/ (a new file and the split), src/sim.rs (limits), the export review, patio-gcode validate;
             overlap: src/checks.rs is serial with #277, DH2, SK2 and MS3: after whichever is open
Depends on:  SL1, SL2; SLD2 and SLD4 answered with the measurement
Plan:        docs/plans/stock-aware-planning.md#sl3-a-load-check-in-the-product-only-after-sld2-says-go
Acceptance:  no finding on any golden project; the saved T3 program is found; the budget of SLD4; golden drift: none
Verify:      shared contract
```

**Serial files:** `toolpath/plan.rs` (SL2, R4.4's extractions 1 and 4), `checks.rs` (SL3 and four other
plans), `docs/architecture/cam.md`. **Parallel:** SL1 with anything in `src/`; SL2's three areas with each other.

### Order relative to R4.2b and R4.4

| Step | Relation |
|---|---|
| SL1 | Independent of both: tests and documents. Can start: #313 and #316 are in. It gives R4.2b's later migrations a second net beside the byte-identical goldens |
| SL2, clearing | `plan.rs` is not a strategy file, so R4.2b does not block it; it takes its turn with R4.4's extractions 1 and 4 |
| SL2, walls and relief | After the R4.2b migration of Profile and of Relief, so that each fix is written once against the typed state. None is severe enough to jump the queue |
| SL3 | After SL2, and behind the plans that own `checks.rs` |
| A shared one-operation model | An R4.4 row, when N1 or adaptive clearing gives the relief grid a second caller. This is the inventory's "separate design": no universal simulator |
| Skip an operation, several sheets | A product check follows them: a skipped operation's material stays ([SD6](skip-operation.md#decisions)), one grid per sheet |

### Decisions for the maintainer

All eight were approved as proposed by the maintainer on 24 December 2026, with the condition in SLD1.

| | Decision | Approved |
|---|---|---|
| **SLD1** | **What may one pass take, and over what length?** The reference (a full-width slot at the pass depth, or the tool's own groove), the factor, and the length of path it is averaged over. A short length finds the corner of every finishing pass (×1.4 at the default 0.2 mm) | A full-width slot; ×1.5 over one tool diameter of path and ×3 over 1 mm; straight down, no deeper than the pass depth into more than a rim. That passes the default finishing pass and finds N2 and the 1 mm strip. **Condition:** the short limit comes from geometry, so [a test cut](#the-test-cut) must confirm it before any toolpath changes for it |
| **SLD2** | **A load check in the product?** | Not yet. Decide with SL3's measurement, after SL1 and SL2. If yes: warn, at export |
| **SLD3** | **Cones, and tools without a pass depth.** A slot is lenient for a V-bit (a 90° bit of 12.7 mm may take 6 mm at once at a pass of 2: ×1.4), equal passes take 1 : 3 : 5 (N4), and the inlay's V-bit has no pass depth at all (W8) | For SL1: judge cones by the depth of the tip per pass, and list Inlay, Plug, Photo and Drill as not judged. Equal-section passes for V-bits change every multi-pass V-bit program: decide on its own |
| **SLD4** | **The budget of a product check**, if SLD2 says go | At export only; no more than the generation itself or 1 s, whichever is larger; 64 MB. Otherwise the smallest tools are not judged, and the check says so |
| **SLD5** | **Confirm: no stock model shared between operations at planning time**; "a strategy reads only its own input" stays | Confirm. Reopen when adaptive clearing or rest machining across operations becomes a goal |
| **SLD6** | **Is true constant-engagement clearing a goal?** | Not now. Do T7 and N1, measure again, then decide with [the list](#what-true-constant-engagement-clearing-needs) |
| **SLD7** | **A line of information about air cutting (N5)** | Only with SL3 |
| **SLD8** | **Hold trochoidal and adaptive clearing to their promise?** The section rule cannot: the raised pass depth is what was asked | Yes, in the harness: a flat tool engaged over more than 150° for longer than its diameter at a pass depth above the tool's own. After #316 a plain trochoidal pocket still has 27 mm of that, so it starts on `known.txt` until T7's opening and N1 are in |

### The test cut

The maintainer's condition on SLD1. The **short limit** is ×3 of a full-width slot over 1 mm of path.

- **What waits for it:** every change to a toolpath that is made because of the short limit alone.
- **What does not:** SL1, which changes no toolpath. The harness measures the short limit from the start and lists what
  only it finds in `known.txt` as waiting for the cut. Fixes for what the long limit (×1.5 over a tool diameter), the
  rule for going straight down or SLD8 finds do not wait either: N1, and N2 at its averaged ×3.1.
- **What to cut** is the maintainer's choice. The cases where only the short limit speaks are the inside corner of a
  full-depth finishing pass (×1.4 with 0.2 mm on an 18 mm wall, ×4.6 with 1.0 mm, 6 mm end mill) and the 1 mm links at the
  bottom of a relief (×3.7, 6 mm ball).
- **The result** is recorded here and in the rule's section of the CAM contracts, with the machine, the tool and the
  material. If the cut moves the limit, SL1's judge and `known.txt` follow before any fix does.

## Risks

- **The rule is set by geometry, not by broken tools.** The short limit of SLD1 decides whether N2, N3 and the relief links
  are faults. The test cut is the guard: no output changes for that limit before it.
- **The harness's sample is not the users' jobs.** It overstates rare settings and overlaps operations only by chance.
  That is the argument for SL3 and why it stays on the list.
- **A check that depends on a grid can flip near its limit.** SL1 tests a shifted job; findings report rounded values, and
  the limits leave a cell's margin.
- **SL2 changes output**, and a grid inside a strategy makes program length jump with small edits (2 % for 0.05 %).
- **`plan.rs` and `checks.rs` are crowded.** Both steps that touch them wait their turn.
- **Not judged is not safe.** Drills, cones and tools without a pass depth are outside the rule until SLD3.

## Independent review

A separate agent was asked to attack the first version. It re-ran the numbers (the tables reproduced; "48 golden projects"
was 45) and found, with measurements of its own:

| Objection | What changed here |
|---|---|
| The section was averaged over whole moves, so short overloads vanished: 41 → 8 becomes 64 → 38 when measured locally, and the golden reliefs go from ×0.5 to ×1.7 | The headline claim "what is left is the rule, not the model" is withdrawn. All three measures are shown, and the averaging length is part of SLD1 |
| "Holds for every strategy and tool" was false: plunges and steep moves are skipped, 249 tools are never judged, cones can hardly fail | Stated with the measures; SLD3 widened |
| The check's cost was the grid's time without the measuring, and a total that hid a per-job median of 67 % | Both columns are given; the product check moved from the first step to a later go or no-go |
| The cost of a model inside one operation was left out (relief generation 5 to 7 times slower), and "nothing behind an edit stays cached" was wrong | Both measured and added |
| The independence rule was misapplied: a product check reads the generator's moves | The harness is named as the independent judge and goes first |
| No finding blocks an export today; `checks.rs` is full and owned by four other plans; N1's code is in `plan.rs`, not `pocket.rs`; "the same moves as arcs" cannot be tested | The refusal step is dropped, owners and files corrected, six PRs became three steps |
| A warn-only check finds nothing once the fixes are in, and what it finds the user cannot fix; CI was not compared | A1 added as an option and recommended first |

It also tried to find a case where knowing an earlier operation's cuts changes a safe decision, and could not.

**Asked for and not done:** no prototype of limiting engagement (C) or of a shared model (B2); T1's own dome example and
T16 were not reproduced on their own; no dedicated curve or arc case; one made-up large sheet with a 3 mm smallest tool, no
V-carve or small tool on a large sheet; nothing measured inside `Sim`; how often a finding flips near the limit.

## Sources

- The [toolpath hunt](../engineering/toolpath-hunt.md) and its harness in `tests/toolpath_hunt/` (#313); its fixes in #316 and #326.
- [CAM contracts](../architecture/cam.md), the [CAM plan](cam.md) and the [primitives inventory](cam-primitives.md).
- The prototype: see [above](#the-prototype).
