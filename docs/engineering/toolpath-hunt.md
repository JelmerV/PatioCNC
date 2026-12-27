# Toolpath hunt: unsafe or wrong toolpaths

What a systematic search of the generator found, ranked by danger at the machine, with the settings that trigger each finding.
The original measurements were taken on commit `6cac614` (after pull request 301); the audits started on `29a40fe`. Main has since changed nothing in the
generator but where a Flute's paths are worked out and that a relief skips the top of the stock (305). Everything here comes from replaying G-code on a
computer. Nothing was cut on a machine.

## How it was found

- **Harness** ([`tests/toolpath_hunt/`](../../tests/toolpath_hunt/mod.rs)): makes jobs from fixed seeds, generates the program, and replays the final G-code with
  its own reader, cutter shapes and height map. It takes the drawing, the settings and the tools from the project, and nothing from
  `toolpath`, `post` or `patio-verify`. What may be cut and what must be cut is worked out from the drawing.
- **Proof first**: 23 deliberately broken programs (a rapid through the wood, a pass left out, a cut 0.15 mm into the wall, a tab
  removed, an arc the wrong way round, no lift after a touch-off, ...) have to be caught, each for its own reason, and the unbroken
  programs accepted.
- **Six audits by area** (posts, profiles and tabs, pockets, holes and lines, V-carve, inlay with relief and photo) and one of the app's
  own checks. Every finding was shrunk to a small example, and a second agent, given only the claim, tried to refute it with a
  replay of its own. The ranks are the ones that were left after that.
- **Known before and left out**: G1 to G7 of the [CAM primitives plan](../plans/cam-primitives.md) (fixed by 299 and 301), accepted V-carve
  floor slivers up to 0.157 mm, and clamps the planner does not avoid.

| Run | Command |
|---|---|
| Proof and the short run (in CI) | `cargo test --test integration toolpath_hunt::` |
| Long run, off by default | `COUNT=1400 SEED=0 cargo test --release --test integration toolpath_hunt::long_run -- --ignored --nocapture` |
| One job, shrunk | `SEED=505 cargo test --release --test integration toolpath_hunt::one_job -- --ignored --nocapture` |

`VARIANTS=1` makes the long run also compare millimetres with inches, arcs on with arcs off, and cached with uncached output. What
the short run still finds is listed per seed in `tests/toolpath_hunt/known.txt` with a number from this page. A new line fails the
run, and so does a line that is no longer found: left in, it would hide the same fault when that comes back.

## SL1 load findings

The [load rule](../architecture/cam.md#load-per-pass) replaces the old pointwise pass check. With the generator at
`73824d09` (after #326), the CI scan replayed 41 programs from 42 seeds (0 through 41). It listed 13 tool uses outside
the rule (5 Drill, 3 Inlay, 3 Plug and 2 Photo). Only two seeds triggered load findings.
The [allowlist](../../tests/toolpath_hunt/known.txt) keeps the limits separate so a new kind of overload still fails CI.

| Seed | What the final program takes | Follow-up |
|---|---|---|
| 10 | The 6 mm relief ball at a 2 mm pass reaches ×1.59 over 6 mm and ×3.91 over 1 mm. Both first trip at line 3833, a 1 mm link between rows. | SL2 relief. The long limit also trips here. |
| 24 | The 3 mm relief ball plunges into up to 1.13 mm of material at a 1 mm pass. The first finding is on line 1287 of the inch program. | SL2 relief |

A finding from the short limit alone must be marked **waiting for the test cut** in the allowlist. No toolpath has
been changed for these results. The [study](../plans/stock-aware-planning.md) used different measures and an earlier
generator. Its counts are historical.

The [load replay](../../tests/toolpath_hunt/judge/load.rs) uses a separate grid with cell width the smaller of 0.2 mm
and a twelfth of the smallest operation tool's diameter. The grid follows the start of the first move below
the surface so translating a job within the stock preserves its sample positions relative to the cutter.
The stock edges stay fixed. Extra drawing probes have no area. Straight segments and
flattened arcs contribute 0.25 mm pieces plus their remainders. Each full sliding window trims the oldest piece in
proportion to the length outside the window. Rapid travel, a vertical move or a change of operation or tool ends a
section run. Repeating the current position leaves the run intact. The replay sums consecutive downward steps and
allows 0.01 mm for depth rounding.

A cone tip leaves a centre-line trace even where a shallow groove misses the cell centres. While the tip approaches
a sample, the replay remembers the surface before the leading flank cut it. A return pass or a new plunge at the
end of a groove uses the floor already cut. For engagement, 36 sectors sample the leading half just outside the
swept radius before each piece. Grid and angle resolution can affect the verdict near a limit. Peak depths are
particularly sensitive near a steep wall. For seed 24 the stock-aligned grid previously read 3.23 mm. Both grid
placements flag the plunge.

The short run with `-- --nocapture`, the long run and the single-job report list tools excluded from load judgement.
The [independent cases](../../tests/toolpath_hunt/load_cases.rs) include hand-written programs and two frozen inputs.
For [T3](#t3-the-finishing-pass-cuts-a-narrow-slot-at-full-depth) and [T8](#t8-ramp-in-and-tabs), the inputs are
`t3-hunt` and `t8-hunt` from `2a76567:prototypes/stock-ledger/mk.py`, posted once by the metric CLI at `98f874f0`
(the first parent of #316). The slot in T3 trips the plunge and both section limits. T8 trips the long
section limit and stays below the short limit. These are deliberately faulty historical programs. Never run them on a machine or
regenerate them with the current generator.

**Status** below: *fixed by* = the pull request that fixed it, with a test; *open* = left alone, because an open pull request owns the
file or the change is not a plain bug fix. The descriptions tell what happened before the fix.

## A. Can break a tool, throw a part or hit something

| No. | What happens | Danger | Status |
|---|---|---|---|
| T1 | A relief's finishing ball goes to full depth in solid wood | critical | fixed by 316 |
| T2 | After a manual tool change or a pause the tool is not lifted, and X or Y can be missing | critical | fixed by 316 |
| T3 | The finishing pass cuts a narrow slot at full depth in one go | high | fixed by 316 |
| T4 | Trochoidal clearing with Ramp in cuts the full slot width at the full pass depth | high | fixed by 316 |
| T5 | Neighbouring parts cut each other's tabs away | high | fixed by 326 |
| T6 | With *Cut through*, the loose-part checks look at the wrong depth | high | fixed by 302 |
| T7 | Adaptive clearing cuts its first ring in the full tool width | high | fixed by 326 |
| T8 | Ramp in with tabs: one pass cuts up to twice the pass depth | medium-high | fixed by 316 |
| T9 | Tabs placed by hand on one part silence the warning for all parts | medium-high | fixed by 316 |
| T10 | The last move to X0 Y0 is not checked against clamps | medium-high | open (277) |
| T11 | The cutting-length check looks only at the main tool | medium-high | open (277) |
| T12 | "One file per operation" says the same tool is still in when it is not | medium-high | fixed by 316 |
| T13 | Tabs on inside corners are narrow or missing | medium | fixed by 316 |
| T14 | Marlin takes a pause text as a waiting time and goes on by itself | medium | fixed by 316 |
| T15 | A relief as high as the stock cuts the model loose without a warning | medium | open (277) |
| T16 | Relief roughing goes down through several layers at once | medium, rare | open |
| T17 | Corner reliefs are cut at full depth in the finishing pass | medium-high | fixed by 326 |
| T18 | The holder is checked against clamps, not against the stock | medium to low | fixed by 326 |
| T19 | *Climb* and *Conventional* are swapped in profiles, pockets and chamfers | medium | fixed by 328 |

### T1. A relief's finishing ball goes to full depth in solid wood

- **Settings:** the Relief button with its defaults. Smallest example: a 40 mm dome 8 mm high in 18 mm stock, 6 mm flat end mill for roughing
  (pass 2 mm), the 1.5 mm ball of the starter set for finishing. The gallery's relief rosette does it too.
- **At the machine:** the finishing lines reach 1.3 to 1.5 mm further out than the roughing did. The first line plunges 8 mm straight into
  the wood (`G1 Z-8 F200`) and then runs 47 mm at that depth. The ball's own pass depth is 0.5 mm. Channels in the model that are
  narrower than the roughing tool are cut the same way, and so is the whole model with *Roughing* off.
- **App:** no warning.
- **Fix:** the stock is followed through the roughing and every line. Where more than a roughing layer stands in front of the middle of
  the tool, that line is first cut in steps of the tool's pass depth. In 2,800 jobs at most 0.41 mm over it remains in a relief, and
  machining takes 1 to 5 % longer. 305, merged since, skips the top of the stock; it did not change this.

### T2. No lift after a manual tool change or a pause

- **Settings:** any machine without a tool changer (GRBL, grblHAL, FluidNC, Marlin), two tools or an operation with *Pause after*. Worst
  when the second tool starts where the first one ended (two drills in the same hole), or with *Z zero at the stock bottom*.
- **At the machine:** the program stops for the change and the touch-off. The bit then stands on the wood, but the program believes
  it is still at the safe height. The next line is a sideways rapid, so the bit drags across the work. When the next operation
  starts at the same X or Y, that axis is left out as well, and the tool goes down where the operator left it.
- **App:** no warning; `docs/testing.md` says the lift is there.
- **Fix:** after every stop the program goes to the safe height first, and the next sideways move gives both X and Y.

### T3. The finishing pass cuts a narrow slot at full depth

- **Settings:** Profile inside or Pocket, *Leave on walls* 0.2 mm, *Finishing pass* on automatic and a cutting length of at least the depth (or
  *Finishing pass* full depth). Example: 18 mm stock, 6 mm end mill (pass 3 mm, cutting length 22), a 40 x 40 square and a 6.35 x 40 slot,
  18 mm deep. A single slot of that width is safe; it takes a wider shape in the same operation. Narrow necks and long points do it too,
  and so does a round hole that only just fits: 6.05 mm with a 6 mm end mill goes to full depth in one lap.
- **At the machine:** with 0.2 mm left on each wall the depth passes do not fit in the slot, so nothing is cut there. The finishing pass
  then takes all 18 mm in solid wood. The manual says a finishing pass only takes a thin layer.
- **App:** no warning.
- **Fix:** a slot, or an area with such a neck, is cut to size in the depth passes, with the note that already exists for one narrow shape.

### T4. Trochoidal clearing with *Ramp in*

- **Settings:** Pocket, *Clearing* trochoidal, *Ramp in* on (the default). Example: a 50 x 5 mm slot 9 mm deep, 3 mm end mill, pass depth raised
  to 9 mm, which the tooltip invites.
- **At the machine:** the way down is a ramp along the slot, in its full width, down to 9 mm. Below 45 % stepover the loops then follow in a slot that is already
  open; above it only the last pass has loops at all.
- **App:** no warning.
- **Fix:** the way down is a spiral round the first loop, and every pass has its loops.

### T5. Neighbouring parts cut each other's tabs away

- **Settings:** Profile outside with tabs, on parts 1 to 2 tool diameters apart. Example: three 100 x 20 slats 8 mm apart, 6 mm end mill, 4 tabs. The
  default gaps lead there: Nest 6 mm, Array 5 mm.
- **At the machine:** the cut round one part runs through the tabs of the next. The slat in the middle comes loose under a running tool.
- **Inside one shape too:** in a slot narrower than two tool widths the pass along one wall cuts the tab off that the other wall left. Example:
  a slot arm 5.1 mm wide, 1/8 inch end mill, one tab of 8 mm.
- **App:** no warning: the check only asks whether tabs are on.
- **Choice:** see [Choices](#choices-decided-by-the-maintainer).

### T6. *Cut through* and the checks

- **Settings:** *Cut through* on, where the depth stored in the operation differs from the stock (the usual case after changing the stock's thickness).
  Example: stored depth 3 mm, stock 12 mm, no tabs.
- **At the machine:** the program cuts through, correctly. The warning that the part comes loose stays away, and so does the one about cutting in
  a loose part. The other way round (stored 12 mm, stock 18 mm, a skin left) it warns for nothing.
- **Fix:** 302, merged since, reads the depth that is cut.

### T7. Adaptive clearing starts in the full width

- **Settings:** Pocket, *Clearing* adaptive, with the pass depth raised to the cutting length.
- **At the machine:** only the rings after the first take the light stepover. The first ring is cut in the full width of the tool, at that depth.
- **App:** `docs/features/operations.md` and the tooltip promise that the tool stays lightly loaded.

### T8. *Ramp in* and tabs

- **Settings:** Profile with *Ramp in* (default) and tabs. Example: 60 x 40 mm part, 6 mm stock, pass 3 mm, default tabs.
- **At the machine:** the last pass above the tabs ends as a ramp and is not levelled. The next pass lifts over the tabs and cuts what the ramp left
  as well: up to 6 mm instead of 3.
- **Fix:** the ramp's floor is levelled first.

### T9. Tabs placed by hand

- **Settings:** Profile outside, two parts in one operation, tabs placed by hand on one of them.
- **At the machine:** the other part comes loose. The check was satisfied by any tab anywhere.
- **Fix:** every separate part needs a tab of its own to be taken as held.

### T10. The last move is not checked

- **Settings:** a machine whose program ends with a move to X0 Y0, a clamp higher than the safe height between the last cut and X0 Y0. Example: clamp 15 mm
  high at the front-left, safe height 5 mm.
- **At the machine:** the tool runs into the clamp at rapid speed. The clamp check stops at the last operation.

### T11. Cutting length

- **Settings:** the Inlay button with the metric starter tools: it picks the 1 mm end mill and cuts the plug out through 18 mm. Also a relief's detail ball,
  a pocket's *Corners* tool and a V-carve's clearing mill.
- **App:** no warning, while the same cut as a Profile asks about the cutting length. The other way round, a plug's V-bit is said to cut 12 mm
  deep when it goes to 3 mm.

### T12. One file per operation

- **Settings:** export *one file per operation*; a Pocket with a *Corners* tool, then an operation with the Pocket's main tool.
- **At the machine:** the second file starts with "same tool, keep the same zero", but the small Corners tool is in the spindle.
- **Fix:** the file names the tool that the file before it ended with.

### T13. Tabs on inside corners

- **Settings:** Profile inside with tabs that fall in a corner. Example: an 80 x 80 opening with 2 tabs of 5 mm: 1.75 mm is left with a 6 mm tool, nothing with a
  12.7 mm tool.
- **Fix:** such a tab moves along the edge to the nearest place where its full width stands.

### T14. Marlin and pause texts

- **Settings:** Marlin post, a pause text with a capital P or S before a number, such as "STEP 2".
- **At the machine:** Marlin reads `P 2` after `M0` as "wait 2 milliseconds" (`S` seconds) and goes on without the operator. Also: a change from a cutter to a pen did not ask to
  stop a spindle that is started by hand.
- **Fix:** such a number is written as `STEP #2`; the pen change asks for the spindle.

### T15 to T19

- **T15.** A 12 mm dome in 12 mm stock: at the end no more than 0.02 mm joins the model to the board. The loose-part check only knows profiles.
- **T16.** Relief roughing, mostly with a stepover of 60 %: 3 of 45 random models; at the default 40 %, 1 of 125. The pass that follows the outer wall can go down
  next to a ledge of the layers above.
- **T17.** *Corner relief* (T-bone or dogbone) with *Leave on walls*, in a Profile or a Pocket: only the finishing pass cuts the notches, at its full
  depth. Example: a 50 x 40 opening 18 mm deep, 6 mm end mill, pass 3 mm, 0.2 mm on the walls: 18 mm at once in each corner. This is on
  purpose so far: a test (`corner_relief.rs`) says that the depth passes must not cut the notches. Opening them there as well, less the stock
  on the walls, is a small change; in very sharp corners a little more than the pass depth remains.
- **T18.** *Holder* sizes filled in: a deep narrow pocket in which the holder rubs on the stock gets no warning. The documentation says clamps only.
- **T19.** Found last, while reviewing the follow-up. With *Climb*, the default, a Profile outside goes counter-clockwise round the part, and a Profile inside
  or a Pocket goes clockwise. With a spindle that turns clockwise (M3) that is conventional milling. *Bore* has it right: *Climb* goes counter-clockwise
  in a hole. Seen in the G-code of a plain rectangle. Correcting it turns nearly every existing program round, and climb milling pulls a light machine
  into the wood, so it was a choice (below).

## B. Spoils the work

| No. | What happens | Settings | Status |
|---|---|---|---|
| W1 | A part nested in the hole of a part of **another** operation is cut on its inside: a 40 x 24 insert comes out 28 mm wide | two Profile outside operations; *Nest* with *Use the holes in parts* (default on) | open: one operation has to know the holes of another, and `checks.rs` (277) draws the same wrong picture |
| W2 | An outline drawn twice disappears; a copy 0.001 mm off is cut 3 mm **inside** the part | paste on top, or an import with double lines | fixed by 326 |
| W3 | Parts no further apart than the tool are not separated, without a word | gap 6.00 mm, 6 mm tool (6.01 is cut) | fixed by 326 |
| W4 | Surfacing leaves a strip 52.8 x 2.8 mm uncut | Pocket, *Surface* on, the default 200 x 150 stock, the 1 inch starter bit at 80 % (any stepover over 50 %) | fixed by 316 |
| W5 | The floor of a narrow inlay pocket keeps a ridge up to 2.6 mm high; the plug stands proud. The note says the V-bit cuts all of it | strokes 4 to 6.6 mm wide, 60° bit and 1/8 inch mill | fixed: the V-bit clears what the end mill cannot reach, and the plug wedges on its walls with room under it ([inlay fit](inlay-fit.md)) |
| W6 | An inlay does not close at square corners (0.8 mm proud, 1.3 mm at a triangle), nor where the plug has a hole narrower than the end mill (2.6 mm) | defaults, 60° bit and 1/8 inch mill | fixed: corner passes, and the plug's holes are cleared ([inlay fit](inlay-fit.md)) |
| W7 | Relief finishing cuts about 0.4 mm sideways into steep walls; up to one cell on a coarse model | cells of 0.25 mm; a 5 mm step on 0.8 mm cells is cut 4.8 mm too deep over that cell | open |
| W8 | An inlay's V-bit ignores the pass depth | 30° bit, pass 0.5 mm: 2.7 mm at once, 0.3 mm wide | fixed: it goes down in passes of the V-bit's own pass depth ([inlay fit](inlay-fit.md)) |
| W9 | Tipped V-bits leave ridges on a flat floor | bundled 20° bit with 0.1 mm tip, stepover 40 %: 0.32 mm of 0.5 mm | open for V-carve's flat floor; an inlay's floor rings are spaced by the bit's real profile ([inlay fit](inlay-fit.md)) |
| W10 | V-bits with a flat point are planned as if it were round | bundled SC54: up to 0.5 mm past the line; most others 0.1 mm | fixed by 326 |
| W11 | Holes too small for a Chamfer's tip are skipped, or the whole chamfer gets a smaller overrun, without a word | 90° bit, 2 mm hole next to a bigger shape | open |
| W12 | A drill larger than the drawn circle gives no note | 6 mm drill, 4 mm circle | open |
| W13 | Slots, necks and grooves that the tool only just does not fit are skipped silently when another shape is cut | slot 6.01 to 6.02 mm, 6 mm tool | open |
| W14 | Draw: shapes that share an edge lose their fill | *Fill* on, two boxes side by side | fixed by 316 |
| W15 | A corner relief at a sharp point cuts 2 to 3 mm outside the drawing | T-bone in a star, 3 mm tool: 2.43 mm past the wall | fixed by 326 |
| W16 | An inside Chamfer leaves places the tip does not fit in without its slope, and says nothing | 60° bit, a shape 2.4 mm wide | open |
| W17 | A ball nose leaves a ridge up to 0.4 mm high where the last rings of a pocket meet; a relief keeps 0.13 mm on its flat ground | Pocket, 6 mm ball, stepover 30 % | open |

## C. Messages that are wrong or missing

| No. | What | Status |
|---|---|---|
| M1 | False "cuts outside its shape" with leads and beside a neighbour's kerf (corner reliefs: fixed by 309) | open (277) |
| M2 | False "depth exceeds stock thickness" on a V-carve that stays shallow (depth limit 4 mm, 3 mm stock, real cut 1 mm) | open |
| M3 | "outside the machine's travel" when the stock is thinner than the V-carve | open |
| M4 | The header of every program with a manual tool change, or any other warning row, had nested brackets, `(At a tool change (!): ...)`: GRBL ends the comment at the first `)`, and takes `!` for a feed hold | fixed: a warning's label is in capitals, `(AT A TOOL CHANGE: ...)` |
| M5 | Marlin's header says "No tool change." and "the spindle starts again by itself" for a program that stops for both | the first half fixed by 316, the second open (277) |
| M6 | The simulation behind the rapid and shank checks is too coarse for small tools on sheets of 600 x 400 mm and more | open |
| M7 | A flute's way down is up to 14 % faster than the plunge rate (146 for 133 mm/min), from rounding very short moves | open, small |
| M8 | Chords and rounding put some ramps and spirals 2 to 7 % over the plunge rate | open, small |

## Choices, decided by the maintainer

Choices 1 to 12 are built in 326, choice 13 in 328.

1. **T5, tabs between neighbours.** Warn when a cut runs through another part's tab.
2. **T7, adaptive clearing.** Start each area with an opening that avoids a cut in the full width.
3. **W3, parts closer than the tool.** Warn that they cannot be separated.
4. **W2, double outlines.** Remove exact doubles and say so; warn about near doubles.
5. **T18, the holder.** Check it against the stock as well.
6. **Tool change text.** "Change tool to 6.35 mm" fits a 6.35 mm end mill and a 6.35 mm V-bit: add the tool's name.
7. **W10, flat points.** Say that the walls come out wider.
8. **Openings without tabs.** *Inside* and *On the line* through the stock free a piece as well: warn, as *Outside* does.
9. **Safe height 0.** Warn.
10. **Arcs.** With arcs on, a small regular hexagon can become a circle, 0.078 mm off, and a straight 13 mm edge between two gentle bends an
    arc that bows 0.1 mm. Never turn a polygon into a circle, and use a tighter tolerance.
11. **T17, corner reliefs with a finishing pass.** Let the depth passes open the notches too.
12. **W15, corner reliefs at sharp points.** Leave them out at very sharp points and say so.

13. **T19, the cutting direction.** *Climb* has to climb: swap the direction in the generator, keep *Bore*. Saved settings stay as they are, so the
    programs of existing projects turn round.

## What was checked and held

In 1,350 jobs (seeds 0 to 1399, 50 refused by the app), on GRBL, grblHAL, FluidNC, Mach and Marlin (all of them cut with *Climb*: the harness then
wrote *Conventional* with a word the app does not know, so the seeds give other jobs now):

- no rapid through material, no cut below the asked depth, no air cut that touches and no cutting with the spindle off;
- cached and uncached programs are the same;
- millimetres against inches and arcs on against off differ in 13 jobs. In the three with the largest difference the paths lie at most
  0.1 mm apart sideways, where an arc is fitted in one program and not in the other (choice 10).

What the same run found: no lift after a stop in 507 (pause) and 146 (tool change) jobs; more than the pass depth at once in 67 relief,
27 inside, 22 outside, 14 on-the-line and 3 pocket operations; missing tabs in 51; 23 loose parts and 26 gouges without a warning; 66 false
"cuts outside its shape" and 12 false clamp warnings.

## What the harness does not see

- It samples a grid of about 110,000 points with extra points a hair past every drawn line. Smaller errors pass.
- It judges a relief and a V-carve against its own idea of the ideal surface, within a grid cell.
- It does not check whether the tool climbs; `tests/cut_direction.rs` does.
- It judges the program of one file. Output split by operation or by tool is not judged, nor are the check messages of the app except where
  they concern a cut outside the shape, a loose part or a clamp.
- Of a post it knows the five it was written for. The TX-35's own post, and posts somebody else wrote, are not judged.
- It knows nothing of machine dynamics, chip load or how well work is held down.
- Where shapes overlap along a shared edge it takes that edge for a wall, and reports a gouge that is not there.
- Jobs the app refuses are not judged.
