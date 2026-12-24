# Inlay fit

Why an inlay did not close, the shape the pocket and the plug get now, what the tools cannot do, and the test that measures it. The code is `src/toolpath/strategy/inlay.rs` with `inlay/axis.rs` and `inlay/passes.rs`; the test is `tests/inlay_fit/`. The findings this answers are W5, W6 and W8 of the [toolpath hunt](toolpath-hunt.md#b-spoils-the-work).

Everything here is worked out and simulated. Nothing has been cut in wood yet: the [scrap test](#a-scrap-test) is the first thing to do before trusting it.

## Words

| | |
|---|---|
| α, t | Half the V-bit's angle, and its tangent (0.577 for a 60° bit). A wall cut by the bit goes t sideways for every 1 down. |
| D | The pocket's depth: the operation's depth, or less if the bit's cutting edge is shorter. |
| R | The drawn shape. The plug's drawing is its mirror image. |
| g | The room under the plug (the plug's setting, 0.3 mm unless changed). |
| S | D − g: how far the plug goes into the pocket. |
| ρ | The bit's tip radius. |
| rf | The flat end mill's radius. |

## The measurement

`tests/inlay_fit/` reads the two finished programs the way a controller does, without using anything of the generator:

1. It replays every move of both programs into the wood each leaves, with the cutter's real profile (cone, rounded tip, flat end mill).
2. It turns the plug over and lowers it until wood meets wood.
3. It reports how far the plug stays above its designed seat (**proud**), where it touches first, the widest **gap** at the surface between the drawn line and the plug, the room left under the plug (**hollow**), how far the pocket is cut **outside the line** and whether the plug came free of its blank.

`by_hand` compares it with a case that can be worked out with a ruler: a square plug with straight sloped walls in a square pocket. `wrong_pairs_are_caught` gives it pairs that are wrong on purpose (a plug 0.1 mm too wide, one 0.1 mm too narrow, a floor 0.5 mm too shallow, a pocket without corner passes, pocket walls 0.15 mm outside the line, a cut 0.3 mm too deep along the plug's foot) and requires each to be reported with the size worked out on paper. Both agree with the paper values to 0.005 mm.

## Why the old inlay did not close

The old plug was meant to sit **on the pocket's floor**: its narrow end had to be the floor's shape, its wide end the drawn shape, and both the floor and the walls had to be right at once. The V-bit ran once round the foot of the wall at full depth, and the end mill cleared the floor where it fitted.

| Case (60° bit, 1/8 inch end mill, 3 mm deep) | Proud | Gap | Why |
|---|---|---|---|
| Stroke 5 mm wide | 1.33 | 1.08 | The floor left between the two walls is w − 2·D·t wide (1.5 mm here), less than the end mill. The V-bit only cut along its two edges, so a ridge stood in the middle, as high as half that width divided by t. The plug sat on it. |
| Stroke 6.6 mm wide | 2.72 | 2.21 | The same: 3.1 mm of floor, just under the end mill's 3.175 mm. The worst width. |
| Square, 20 mm | 0.81 | 0.65 | A cone going round the foot of an inside corner leaves the corner round, more so higher up: radius D·t at the surface. The plug's corner is sharp, because there the cone goes round the outside. A sharp corner in a round one stays up by D·(1 − sin(θ/2)) for a corner of θ: 0.88 mm at 90°. |
| Triangle | 1.38 | 1.43 | The same with θ = 60°: 1.5 mm. |
| Plug with a hole 2.5 mm wide | 2.22 | 1.35 | The hole in the plug is a post in the pocket. The end mill did not fit in the hole, nothing else cleared it, and the plug sat on top of the post. |
| Square, bit with a 0.25 mm tip | 0.56 | 0.74 | A rounded tip was placed as if it were sharp. Its flanks lie ρ·(1/sin α − 1)·t further out than a sharp cone's at the same depth, so the pocket was cut 0.14 mm **outside the line** and the plug as much too small. |
| Any, V-bit with a small pass depth | | | The V-bit went to full depth in one pass (W8). |

(Proud and gap in mm, measured with the test on the old generator.)

![Five of the cases seated, before and after: the plug stood on a ridge, on a corner or on a slug; now its walls meet the pocket's](../images/inlay-fit-before-after.png)

Cross-sections of the replayed programs, drawn by `inlay_fit::pictures`. They are a replay of G-code, not a cut in wood.

## The shape now

### Seat on the walls, not on the floor

The plug wedges on its sloped walls and its top stays g above the pocket's floor. The fit then depends on one thing only, the walls, and the same bit cuts them on both parts. The floor only has to be low enough: what is left on it may be up to 0.2 mm high (`FLOOR_RIDGE`) under the default 0.3 mm of room, which also holds the glue.

The pocket is, at a depth z under the surface, the drawing shrunk by z·t, down to D. Call that the wall surface. The plug is the same surface turned over: z under the top of its blank it is the drawing shrunk by (S − z)·t, it is exactly the drawing at z = S, and the slope goes on for another 1 mm of height (`ABOVE`) so that a pocket cut a little too wide, or a plug a little too small, can sink further and still bind. With a 60° bit, 0.05 mm of error on each wall lets the plug sink 0.17 mm; the room and the extra slope both allow more than that.

The back of the plug stands above the surface (the blank's thickness less S) and is planed or sanded off after gluing, as the plug's note says.

### One rule for where the cone goes

A cone with its point h deep cuts a wall that reaches the surface h·t away. So both parts are cut by letting the cone's point follow three kinds of line:

1. **The foot of the wall.** In the pocket the drawing shrunk by D·t, at depth D. Round the plug the drawing grown by 1 mm·t, at depth S + 1 mm. Going down in passes of the V-bit's own pass depth, or of the operation's *V-bit pass* when that is less.
2. **The creases**: where the shape is too narrow for the foot line, the point follows the middle of the shape (the medial axis, from the same code V-carve uses) at the depth where the cone just touches both walls. That is one rule for three cases:
   - an **inside corner** of the pocket (a corner of the drawing that points outwards): the point climbs from the foot's corner to the drawn corner at the surface, and the corner comes out sharp;
   - a **part that closes before the full depth** (narrower than 2·D·t): a V-groove along its middle, as deep as its width allows;
   - an **inside corner of the plug** (a corner of the drawing that points inwards): the same climb, cut in the waste beside the plug.
   The other corners need nothing: where the cone goes round the outside of a corner, the corner is sharp already.
3. **The flat that is left.** In the pocket the end mill clears the floor; what it cannot reach (a floor narrower than the end mill, the ends of a stroke, between a post and the wall) the V-bit clears in rings no further apart than leaves a 0.2 mm ridge, worked out from the bit's real profile. The outermost ring of each such patch goes down in passes of the V-bit's pass depth, because wood may still stand there to its full height (in a floor corner a wide end mill leaves, between the two walls); each ring after it takes a sliver beside the one before. The note about it says the V-bit does this and that a thinner end mill is faster. Round the plug the end mill pockets out the holes and the waste between neighbours, and the V-bit rings what the end mill cannot enter. The plug's own top needs no cutting: it is the top of the blank.

Then the end mill cuts the plug out through the blank, round the foot of its slope, last.

Nothing is cut outside the drawn line (the pocket's wall is the cone's flank, never its point) and the end mill stays a hair inside the foot the V-bit cuts. Moves that go down are held to the tool's plunge rate, and every V-bit pass takes at most its pass depth.

Each shape gets its walls, then its floor, then its creases. Of each kind the nearest line comes next, and a line is cut to its full depth before the next one. The rings over one patch of floor follow each other without a lift: every ring keeps a step clear of the edge of what the point may enter, so a way across of up to a step and a half does too.

### The tip

A real bit has a rounded point. Its flanks, drawn on, meet a = ρ·(1/sin α − 1) below the point, and the round part is b = ρ·(1 − sin α) high.

- **Walls**: the point runs a higher than a sharp one would, so the flank is on the wall. This is what stopped the cut outside the line.
- **Foot of the pocket's wall**: a fillet b high. The plug's sharp top edge clears it when g ≥ b; otherwise the app warns with the room that is needed.
- **Creases**: the round point cannot reach into a crease. A sharp plug edge in the rounded crease stays up by ρ·(1/sin α − 1/cos φ), with tan φ = sin(θ/2)/t for a corner of θ, and by a in a groove that closes. The gap at the surface is t times that. This is geometry, not a fault of the path: the app warns where, with both numbers, and names the tip radius that would close it. The same holds where a round part closes to a point.
- **Creases of the plug**: the same between the plug's own walls. In a slit of the plug (a corner of the drawing that points inwards) and in its groove for a thin wall between two parts of the pocket, the wood the round point leaves sits on the pocket's sharp top. A slit holds the plug up as a corner of the same angle does; a groove of half width c by a + ρ − √(ρ² − c²) − c/t, and by nothing once it is wider than the tip's round part. The plug's operation warns, with the place on the plug.
- **A flat point** is not modelled: the app knows a tip radius only. For an inlay, enter a flat of width f as a tip radius of f / (2·t·(1/sin α − 1)): 0.87·f for a 60° bit, 1.21·f for a 90° bit. The flanks are then where the app thinks they are. This is worked out, not measured: the test replays the tip the app models.

## Decisions

The maintainer decided these on 2026-12-24; they are not open questions.

| | Decision |
|---|---|
| Seat | The walls meet. The plug wedges on its sloped walls, with room under it and a slope that runs on above the surface. |
| The plug's setting | *Room under plug*, 0.3 mm, replaces the sideways glue gap of 0.05 mm. It stays in the project file as `fit` (M23 of the [model plan](../plans/model.md#maintainer-decisions)); a number saved by an older PatioCNC is read as room, and under 0.2 mm it gets the warning. This re-pins `arch_settings_literals::a_plugs_fit_falls_back_on_the_table_but_has_no_upper_limit`. |
| Holes in a plug | Pocketed out: the end mill where it fits, the V-bit elsewhere. No loose slugs. |
| An inlay the tools cannot close | Warn and export. |

## What was compared

| Idea | Verdict |
|---|---|
| Keep the seat on the floor and make the floor perfect | Rejected. Needs floor and walls right together; every error of either shows as a gap or a proud plug. |
| Room under the plug | Used. Takes the floor out of the fit, holds glue, and costs nothing to cut. |
| Corner passes with the V-bit | Used, as the creases. Without them an inside corner is round, and rounding the plug to match would change the drawn shape at the surface (radius D·t, 1.7 mm in the cases above). |
| The V-bit cleans the floor the end mill leaves | Used, only where the end mill cannot reach. It is the slow part: the 6.6 mm stroke takes 2.3 minutes against 1.7 for the 5 mm one. |
| A changed plug shape | Used in one way: the plug is larger than the old one (the drawing at depth S instead of at its base) and its slope runs on above the surface. Rounding or relieving its corners was not needed. |
| Choosing a thinner end mill for the person | Not done. The note says a thinner one is faster. |

## What the app says instead of closing

| Situation | What happens |
|---|---|
| Rounded tip in sharp corners, closing grooves or points | Warning with the place, how far the plug stays up, the gap, and the tip radius that closes it. Shown when the plug would stay up more than 0.1 mm or gap more than 0.05 mm (`PROUD_TARGET`, `GAP_TARGET`). |
| Tip fillet higher than the room | Warning with the room to give. |
| Room under 0.2 mm | Warning: the plug may sit on the floor's ridges. |
| Room that leaves less than 0.2 mm of plug in the pocket | Refused. |
| Depth beyond the bit's cutting edge | The depth is limited, with a note (as before). |
| Blank thinner than the plug is tall, or than the inlay is deep | Warning that the V-bit cuts into the table, with the height; the spoilboard check reports the cut below the blank. |
| Plug beside its pocket | The Inlay button puts the mirrored plug 10 mm from the pocket, and its cutting reaches 1 mm·t plus the end mill's diameter beyond its drawing (3.8 mm with a 1/8 inch end mill and a 60° bit). Where a wide end mill or V-bit leaves less than 0.5 mm of wood beside the pocket, *Plug too close to its pocket* says so (`src/checks/inlay.rs`). |
| Two halves that do not match | *Plug does not fit its pocket*, when the pocket of the plug's shape has a V-bit of another angle, or is not deep enough. A deeper pocket only has more room, and another tip radius is worked into each half's own path. A plug on its own piece is held to all the job's pockets: with several inlays, or several of one shape, it is said only when none of them fits. |
| A shape the creases or rings cannot be worked out for | Refused with a message, never cut wrong. |

### What it does not say

Found by the independent review, and left as they are:

- **A point sharper than about 10°** keeps a gap of up to 0.03 mm over its last tenth of a millimetre with a sharp bit: the crease starts 0.001 mm under the surface, the least a program can say, and the point's sharpness multiplies it.
- **A flat point**, as above, and the cutting length of the tools.

The old texts that promised more than the cut are gone: the pocket's note no longer says the V-bit "cuts all of it" where it only cut the edges, and the plug's setting is no longer a sideways "glue gap" that had to be guessed.

## Targets and the tests

The targets are a plug within **0.1 mm** of its seat and a gap at the surface under **0.05 mm** (`PROUD_TARGET`, `GAP_TARGET`); the app warns when the chosen tools cannot meet them, and the result must then be within 0.03 mm of what the warning says.

With a sharp bit the tests hold the generator to 0.02 mm for both (more height on a bit steeper than 30°, where 0.006 mm sideways is that much up). Measured in the seeded search of 120 inlays (seed 0, 63 of them with a sharp bit and no warning): the plug within 0.011 mm of its seat for bits of 30° to 90° and 0.020 mm for a 20° bit, and a gap of at most 0.011 mm. A rounded tip small enough to stay under the warning sat up to 0.093 mm off its seat with a gap of 0.048 mm. Two were refused (room that leaves no plug), 37 carried a warning, none was wrong. A job took 2.3 minutes of cutting at the median and 16 minutes at most (a 1 mm or 6 mm end mill that leaves most of the floor to a V-bit going down 0.5 mm a pass).

- `inlay_fit::the_fixed_set_closes` (normal run, half a minute): a 6.6 mm stroke, a triangle, a ring with a 2.5 mm hole, a notched shape, a stroke that closes at 2 mm, a star with a 30° bit, a 0.5 mm pass, in inches on its own blank, a spike of 5°, and the two cases of the independent review in which the V-bit took more than its pass depth. Besides the fit, every tool must take no more over any point than its depth per pass (plus 0.05 mm for the reading) and go down into wood no faster than its plunge rate, and the pocket must reach its line at the surface within 0.03 mm.
- `inlay_fit::the_load_on_a_tool_is_read_from_the_program` (normal run): that reading, on a groove written by hand. A descent is judged over the moves that follow each other down (at least 0.1 mm in all), because a move a few hundredths long is only as steep as its last digits say.
- `inlay_fit::what_a_rounded_tip_cannot_close_is_said` (normal run): a square, a square with a notch and two discs 0.05 mm apart, with a 0.25 mm tip. The app must warn, and the plug must sit within 0.03 mm of the height it says (said 0.105, 0.243 and 0.206; measured 0.104, 0.240 and 0.206).
- `inlay_fit::search` (ignored; `COUNT=300 SEED=0 cargo test --release --test integration inlay_fit::search -- --ignored --nocapture`): seeded inlays over letters, islands, necks, curves, sharp and blunt corners, bits of 20° to 90° with tips of 0 to 0.25 mm, pass depths, end mills of 1 to 6 mm, depths, rooms, mm and inch, the main stock and a separate blank. A pair fails when it is worse than the target and the app did not say so.
- `inlay_fit::known` and `inlay_fit::pictures` (ignored): the hunt's cases as a table and as cross-sections.
- The [toolpath hunt](toolpath-hunt.md) judges the same programs against its own ideal of the two parts, with the V-bit's pass depth and plunge rate.

What the measurement does not see: the plug is seated as one rigid piece and never pushed sideways; the cutters have no shank and no cutting length; an outline drawn twice, or two shapes that share an edge, read as wrong although the app cuts them once; with a warning, the gap may be as wide as the warning's figure over the sharpest corner of the whole job; and what the reader says a controller would trip over is printed by `known` only.

## A scrap test

One piece of each wood, both cut with the same two bits and the app's defaults:

- **Shapes**: a 25 mm square, a triangle with 30 mm sides, and a stroke 5 mm wide and 30 mm long, 10 mm apart. Select all three and press Inlay.
- **Wood**: 110 × 50 mm, at least 10 mm thick, for the pocket; a contrasting piece of the same size, 6 mm or thicker, for the plug (tick *Cut from a separate piece*).
- **Bits**: a 60° V-bit with a sharp point and a 1/8 inch (3.175 mm) flat end mill.
- **Depth** 3 mm, **room under the plug** 0.3 mm.

Turn the plugs over and tap them in dry. Each should stop with its walls tight all round and its back about 3.3 mm above the surface for a 6 mm blank (blank thickness less 2.7 mm). The corners of the square and the triangle and the ends of the stroke are where the old programs stayed open.
