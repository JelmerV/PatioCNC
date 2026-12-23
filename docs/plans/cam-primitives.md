# R4.4 inventory: machining steps the strategies repeat

Proposed; nothing here is built. This is the inventory that [R4.4](cam.md#r44--reusable-machining-primitives-extract-only-proven-common-semantics)
asks for before anything is extracted. It was read at `2feb44b` (main, 23 December 2026), before R4.2 migrated any strategy. #284, merged since, changed V-carve's floor and sliver passes but none of the steps compared here.
Paths are under `src/toolpath/` unless they say otherwise.

**Short answer.** Most of what looks repeated is already shared (`plan.rs`, `runs.rs`, `order.rs`, `dressup/`, `geom.rs`), and most
of what is still separate is separate for a safety reason. Three small things are worth extracting, in this order:

1. [The even depth schedule](#1-even-depth-schedule): four copies that compute the same numbers. One refuses
   too many passes; the other three refuse since the fixes of G3 and G6.
2. [The feed of a move that goes down](#2-plunge-limited-feed): one safety rule, written three times.
3. [The crossing low over the stock](#3-low-crossing): one sequence of moves, written six times.

The inventory also found [behaviour that looks wrong](#behaviour-gaps-for-the-maintainer), which no extraction may change on the way. The first one there
is a diagonal move into uncut material and deserves a fix before any of this.

## What repeats

| Step | Already shared by | Written separately in | Share more? |
|---|---|---|---|
| [Depth passes](#depth-passes) | Profile, Pocket, Drill, Bore (`prepare_cut`) | Pocket's Corners tool, Inlay and Plug, Relief roughing; other rules in Chamfer, Flute, V-carve | **Yes**, the even schedule only |
| [Feed limits](#feed-limits) | corner slowdown; machine limits (`src/opsettings.rs`) | Bore, Flute, V-carve | **Yes**, the plunge limit |
| [Entry](#path-ordering-and-entry) | ramp, helix, lead-in and approach (`dressup/`) | Drill, Inlay, Photo, Relief (three times); Draw in its own way | **Yes**, the low crossing only |
| [Path ordering](#path-ordering-and-entry) | `order::visit_order` in most strategies | Draw, Photo, Relief, V-carve's V-bit | No |
| [Safe linking](#safe-linking) | `dressup::try_link` between pocket rings | Bore, Draw, Relief, V-carve's V-bit | No: the proofs differ |
| [Clearing](#clearing) | `mk_jobs_cancel` for every flat end mill in a flat pocket | V-bit rings, Bore rings, Relief rows | No; a small constructor, later |
| [Rest machining](#rest-machining) | nothing | Pocket (`src/rest.rs`), Relief, V-carve | No: three kinds of evidence |
| [Finishing](#finishing) | Profile and Pocket (`finish_depths`, `run_with_finish`) | Relief, V-carve, Inlay slopes | No |

## Depth passes

The common rule: take as few equal steps as keep each step within the pass depth, `n = ceil(total / step − 1e-9)`.

| Where | Level `i` of `n` | Too many passes |
|---|---|---|
| `strategy/mod.rs` `prepare_cut`: Profile, Pocket, Drill's pecks, and the base the other cutting kinds start from | `-(t / n) * i` | refuses above 5000 |
| `strategy/pocket.rs`, the Corners tool | the same | refuses above 5000 (`second_tool_passes`) |
| `strategy/inlay.rs` `mkzs`, the flat end mill | the same | refuses above 5000 (`second_tool_passes`) |
| `strategy/relief.rs`, roughing layers | the same | refuses above 5000 (`second_tool_passes`) |
| `strategy/chamfer.rs` | `-t * i / n` | none of its own |
| `strategy/vcarve.rs`, the flat clearing tool | `-t * (i / n)`, so the last is exactly `-t` | refuses above 5000, with its own note |
| `plan.rs` `finish_depths` | `-t * i / n`, the last exactly `-t`; limited by the flute length | `prepare_cut` refuses above 5000 |
| `strategy/flute.rs` | a cap per track; the path follows its own depth up to the cap | refuses above 5000, counted without the `− 1e-9` |
| `strategy/vcarve/depth.rs`, the V-bit | full pass-depth bands, then one pass over the full depth | refuses above its own limit |
| `strategy/vcarve/{depth,route}.rs`, caps where the bands do not apply | `-t * i / n` per path | none of their own |
| `strategy/bore.rs` `turns` | whole turns of a helix, not levels | refuses above 2000 |

**Real differences**

- The first four compute bit-identical numbers. The other forms do not: over 234,634 levels (depths 0.01–20 mm, ten pass depths) the
  three ways of writing the formula gave another 3-decimal number in 1,670, and the first form missed the exact bottom
  by a last bit in 1,219 of 20,000 schedules.
- That last bit matters. `plan::cut`, `try_link`, V-carve's layers and the arc and corner dressups compare levels with `==`. A schedule may not be recomputed or
  converted between forms.
- The V-bit's bands, Flute's caps and Bore's turns are other policies, not other spellings.

**Safety rules.** No step deeper than the pass depth that was resolved for that tool. Which one that is differs, and stays with the caller: the
operation's own when set, also above the tool's (main tool, Inlay's flat end mill, Relief's roughing tool); the smaller of the two (V-bit, V-carve's flat tool,
Corners tool). The bottom is reached. A count that is too large is refused, never reduced. The walls' finishing pass is the exception: it takes a thin
layer, so it may go as deep as the flute length.

**Worth it: yes**, for the first four. It also makes each caller state its limit, which is where they went wrong.

## Feed limits

- **Machine limits and own feeds** (`Limits::hold` in `src/model.rs`, `custom_feeds` in `src/opsettings.rs`) and **corner slowdown** (`dressup/corner_slow.rs`) are shared.
  `motion::cap_speed` feeds the time estimate and V-carve's choice of route, not the `F` that is written.
- **The plunge limit** slows a sloping move until its part straight down is no faster than the plunge rate:
  `min(feed, plunge * length / drop)`. Bore (`helix_feed`), Flute (`feed_to`) and V-carve (`route.rs` `cut_feed`) each have it.

**Real differences.** The length: Bore takes one helix turn, Flute the root of the squares, V-carve two `hypot`s. In 100,000 random
moves Flute's and V-carve's feeds differed in the last bit in 20 %, and the emitter compares feeds exactly to decide whether to write
`F`. Flute treats a drop of up to 1e-9 mm as level, V-carve does not.

The ramp and the helix in `dressup/entry.rs` and Relief's finishing and detail lines go through `plan::descent_feed`. **Not limited:** Photo's lines. See the [gaps](#behaviour-gaps-for-the-maintainer).

**Worth it: yes.** It is one safety rule, and the places that lack it can then use it once the maintainer decides they should.

## Path ordering and entry

**Ordering.** Everything that goes through `runs` (Profile, Pocket, Chamfer and the flat end mills of Inlay and V-carve), Drill, Bore, Flute and Inlay's rings
already use `order::visit_order`: holes before the part, then rows where that is about as short as the shortest route found. The others differ for a reason: Draw may start a closed path at any point and joins pen lines; Photo and Relief go line by
line so that neighbours follow each other; V-carve's V-bit orders by machine time and by which stock is gone. **Not worth it.**

**Entry into material.** `plan::cut` picks tabs, lead-in, helix, ramp or straight plunge from one precedence table in `dressup/`, for
everything that goes through `runs`. Relief's roughing tool plunges straight. Bore owns its helix: the axis is known, it is written as true arcs, and its feed is limited. Keep both.

**Getting to the start.** Two families:

- *Full safe height:* `emit_approach`, Bore, Flute and V-carve. How far the rapid then goes down (0.5 mm above the stock, 0.5 mm above a
  floor already cut, not at all) is each one's own.
- *Low crossing:* the first entry crosses at the safe height, later ones at `hop` above the stock (1 mm, or the safe height if that is lower;
  resolved in `src/opsettings.rs`). The same moves are written six times:

| Where | Rapid down to, before the plunge |
|---|---|
| Drill | 1 mm above the stock; between pecks 0.3 mm above the hole's bottom |
| Inlay's V-bit rings | none: feeds down from the crossing height |
| Photo | `min(hop, 0.5)` above the stock |
| Relief roughing | 0.3 mm above the stock left there, from the height map, at most `hop` |
| Relief finishing, first line of a direction | `hop` |
| Relief detail | none |

Draw has the same idea with its own numbers: it crosses at the operation's own lift (2 mm by default), lifts only when the pen is down, and skips the rapid
when it is already there. It is not a caller.

**Safety rules.** No XY rapid below the stock's top, which relies on a safe height above 0; the first crossing at the safe height; a rapid down stops above material that is known, not
assumed. Clamps are not part of it: outside V-carve, the planner does not avoid them, the [checks](../architecture/cam.md) on the finished
moves report them.

**Worth it: yes, for the crossing.** The approach height stays with the caller, because each has another reason for it.

## Safe linking

Staying down between two cuts is safe either because the material is gone, or because the link is itself a cut the tool may make there. Which
of the two is shown, and how, differs:

| Where | What the strategy relies on |
|---|---|
| Pocket rings, `dressup/entry.rs` `try_link` | same depth, one depth pass, no tabs; at most 2.5 step-overs + 0.1 mm away; samples within 1.25 step-overs + 0.05 mm of the ring just cut and inside the pocket |
| V-carve's flat clearing | the same, and the straight move keeps the clearance to the sloped wall (`Boundary::permits_flat`) |
| V-carve's V-bit, `stock/transition.rs` | clear of uncut walls, clamps, holder and travel; for a short link a depth within one pass, for a longer one the recorded stock; full retract on an unknown machine |
| Relief roughing | the tool can be at this height without cutting the model (`open_line`), within three diameters. The link cuts what is left there |
| Relief finishing | the end of a line and the start of the next are one line apart; the move between them is not checked |
| Bore | outwards: one ring step into the stock of the next ring. Back: through what this pass cleared |
| Draw | a pen. A join within the distance the user set is not checked; one between fill lines stays inside the shape |

These are different arguments over different records of the stock. A common `can_link(a, b)` would hide which one was made, which is what the plan
warns about ("never assume XY clearance alone implies safe 3D passage"). **Not worth it**, beyond the `LinkCheck` that pocket rings and
V-carve's flat clearing already share.

## Clearing

`plan::mk_jobs_cancel` makes the rings for Pocket, the Corners tool, Inlay's floor and V-carve's flat clearing tool. What stays separate cuts other shapes: Inlay
and V-carve V-bit rings change depth as they go inward, Bore's rings are exact circles, and Relief clears rows of a height map.

**Safety rules.** Rings stay the cutter's radius from the wall (for a V-bit: its radius at that depth). The whole floor is covered, or the
operation is refused. V-carve's floor refuses above 4000 rings and Bore above 2000. `mk_jobs_cancel` refuses above 4000,
for all four of its callers.

**Small repeat:** the Corners tool, Inlay and V-carve each write out a full `OpCtx` with every dressup off except the ramp, which follows the operation. They differ in where the job accuracy comes
from (`kern`: the main tool's, native shapes only, none) and in the cut direction. One constructor would remove some 40 lines and force a new
dressup to be off in one place. It guards no safety rule, so it comes fourth.

## Rest machining

| Where | How it knows what is left | Ignores |
|---|---|---|
| Pocket, `src/rest.rs` | the outline opened by a disc of the big cutter's radius | parts narrower than 0.2 mm |
| V-carve, floor and slivers | the sweep of the rings the flat end mill really cut | strips its cusp rule allows |
| Relief, `leftover_mask` | the ball's surface against the height map, per cell | less than 0.05 mm |

Outline, swept area and height map are not interchangeable, and each tolerance belongs to its method. **Not worth it.**

## Finishing

Profile and Pocket already share their finishing pass: `finish_depths` picks steps within the flute length, and `run_with_finish` finishes a piece before the next
one starts. Relief's finishing lines follow a surface, V-carve's final pass runs the skeleton at full depth, and Inlay's slopes are the joint itself.
**Not worth it:** they share only the name.

## Proposal

Ranked by safety value, then lines saved, then risk.

| Rank | Extract | Callers | Files | Must wait for |
|---:|---|---|---|---|
| 1 | Even depth schedule | `prepare_cut`, Corners tool, Inlay and Plug, Relief roughing | `plan.rs`, `strategy/{mod,pocket,inlay,relief}.rs` | R4.2a, and R4.2b for Inlay and Relief |
| 2 | Plunge-limited feed | Bore, Flute, V-carve | `plan.rs`, `strategy/{bore,flute}.rs`, `strategy/vcarve/route.rs` | R4.2b for Bore and Flute; #293 for Flute |
| 3 | Low crossing | Drill, Inlay, Photo, Relief (three) | `oppath.rs`, `strategy/{drill,inlay,photo,relief}.rs` | R4.2a for Drill, R4.2b for the rest |
| 4 | Flat end mill with only a ramp (`OpCtx`) | Corners tool, Inlay, V-carve | `plan.rs`, `strategy/{pocket,inlay,vcarve}.rs` | R4.2a, R4.2b for Inlay |

One reviewed PR each, with no change in output. The [gates](cam.md#roadmap-and-gates) put R4.4 after R4.3; these four do not depend on R4.3, so the maintainer may
move them forward once R4.2b is done. 1, 3 and 4 edit the same strategy files, so they go one after the other. 2 shares only `plan.rs` with 1 and 4.

### 1. Even depth schedule

```rust
/// The fewest equal steps, each at most `step`, that take `total` mm. At least one.
fn pass_count(total: f64, step: f64) -> usize;
/// The depths of `n` equal steps to `total` mm: negative, downwards, relative to the stock's top.
fn even_levels(total: f64, n: usize) -> Vec<f64>;
```

- **Before:** both arguments finite and above 0, in mm. The caller has already chosen the pass depth.
- **Guarantees:** strictly downwards; each step at most `step` (within `1e-9 * step`); the last level is `-total` to the last bit or so. It does not
  promise exactly `-total`, because the callers do not have that today.
- **Failure:** none of its own. Counting is separate from making the levels, so each caller compares the count with its limit first, before memory is spent. `strategy::second_tool_passes` does this for three of the four; the extraction can grow from it.
- **Cancellation:** none needed once the count is limited.
- **Watch:** `prepare_cut` has no "at least one". With a pass depth a billion times the depth (only a hand-edited project has that) it makes no pass at all and gives no
  note. The PR keeps that case; refusing it is a separate change.
- **Not included:** Chamfer, `finish_depths` and V-carve's flat tool keep their own formula. So do V-carve's caps per path. They may use `pass_count` only.
- **Proof:** a test against the four old expressions, bit for bit, over a grid of depths and steps.

### 2. Plunge-limited feed

```rust
/// `feed`, or less where a move of `len` mm that goes `drop` mm down would descend faster than `plunge` (mm/min).
fn descent_feed(feed: f64, plunge: f64, len: f64, drop: f64) -> f64;
```

- **Before:** `len >= drop`, both in mm along the same move; `drop <= 0` is level or up and returns `feed`.
- **Guarantees:** the vertical part is at most `plunge` (to rounding), and the result is never above `feed`.
- **The caller keeps** its way of measuring the length and what it counts as level. Otherwise the last bits, and with them the written `F` words, change.
- **Watch:** Bore returns `feed` when `plunge` is not above 0, the others do not. `src/opsettings.rs` refuses such a tool earlier; the PR points to that.
- `plan.rs` has this function, for Relief (G4), ramps and helical entries (G5). The extraction then moves Bore, Flute and V-carve on to it.

### 3. Low crossing

A step on `PathBuilder`: go to the crossing height, rapid to the point, then an optional rapid to an approach height. The plunge stays with the caller.

- **Before:** the crossing height is the safe height for the first entry and `z0 + hop` after it. The safe height is above the stock's top; nothing refuses a project where it is
  not (the checks warn). The caller gives the approach height and answers for it.
- **Guarantees:** no XY move below the crossing height; the same moves and kinds (`Retract`, `Approach`) as today, so clamp checks, replay and timing see no difference.
- **Failure and cancellation:** none; it adds at most three moves.
- **Watch:** the approach is not always down. Drill's is a fixed 1 mm, which is above `hop` when the safe height is lower. The step may not correct that.
- **The caller keeps** Drill's pecks, Relief's height from the stock left, and whether to approach at all. Adding an approach where there is none changes the output.

### What every extraction PR shows

- Golden files and notes byte-identical, `tests/data/tx35/` untouched; cold, warm and `PATIOCNC_NO_CACHE=1` output equal.
- The old and new arithmetic compared bit for bit. The golden files alone do not cover the last-bit cases.
- `patio-gcode` on a project per caller, the full gate, and an independent review.
- The other checks the [CAM plan](cam.md#roadmap-and-gates) asks for: independent replay and tool-changer tests, exports of a mixed-tool and a V-carve project, benchmarks and
  cancellation latency.
- No fix from the list below in the same PR.

## Behaviour gaps for the maintainer

Found while comparing the copies. "Run" means confirmed with the command line on the commit above, "read" means seen in the code only. `patio-gcode validate`
gave no error or warning for the runs of G1, G2, G3 and G5. The table describes the code of that commit. **All seven are fixed**, as the maintainer decided on 23 December 2026:

- G1 and G4 in #299. Photo's lines, which G4 only names, still run at the cutting feed.
- G2 and G7: up to 4000 rings are cut, more are refused (`plan::MAX_RINGS`, `vcarve::MAX_OFFSET_RINGS`).
- G3 and G6: more than 5000 passes are refused (`strategy::MAX_PASSES`), also in the steps of a wall's finishing pass.
- G5: `descent_feed` in the ramp and the helix of `dressup/entry.rs`.

| | What happens | Evidence | Suggestion |
|---|---|---|---|
| G1 | **A lead-in on a profile that starts inside a tab goes diagonally down into uncut material.** The lead runs at the tab's top, but `plan::cut` sends the way back to its start to the depth of the previous pass, at the cutting feed | Run: 9 mm deep, 6 mm tabs, 1.5 mm passes, one tab on the start. The last pass goes from Z-3 to Z-7.5 over 6 mm sideways, three pass depths at once; 480 mm/min down with a plunge rate of 250 | Fix first: remember the depth the lead really cut |
| G2 | A pocket stops after 500 rings and leaves the middle uncut without a note. The same loop serves the Corners tool, Inlay's floor and V-carve's flat clearing | Run: 100 mm square, 0.5 mm tool, 10 % step-over: about 49 × 49 mm left standing | Refuse with a note, as V-carve's floor and Bore do, or raise the limit |
| G3 | The Corners tool limits itself to 5000 passes and then cuts deeper than its own pass depth | Run: 10 mm deep, pass depth 0.0005 mm: 5000 passes of 0.002 mm, four times too deep | Refuse, as the main tool does. Only absurd pass depths reach it |
| G4 | Relief's finishing lines go down faster than the plunge rate | Golden files, plunge rate 600: up to 1439 (`sample-relief`) and 2203 (`sample-shaped-relief`) mm/min straight down. Photo: read | Decide whether a ball nose on a surface needs the limit; it makes the job slower |
| G5 | Ramps and helical entries are not held to the plunge rate | Run: inside cut round a 4 mm square, 3 mm tool, 3 mm deep: 480 mm/min down with a plunge rate of 250. Helix: read | Use `descent_feed` in `dressup/entry.rs`. Only short, steep ramps change |
| G6 | Relief roughing and Inlay's flat end mill have no limit on the number of passes | Run: Relief, pass depth 0.0008 mm: 5866 layers, 3.1 million lines. Inlay (the mill's own pass depth, a plug's cut-out): read | Refuse above 5000 |
| G7 | V-carve's offset rings (cutters without a sharp point) stop after 2999 without a note | Read: more than 150 mm from the wall at the smallest step | Refuse, like the floor's rings |

G1 and G4 can happen in ordinary jobs; the others need extreme settings or shapes.
