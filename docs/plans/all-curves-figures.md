# Curves everywhere: measured figures

The baseline (AC0) and the text V-carve measurements of the [curves everywhere plan](all-curves.md).

## AC0 figures

Measured on `main` b163d2e by `tests/all_curves_baseline.rs`, which holds every row to these figures; every row is the same on `main` 29a40fe. Each drawing is built three ways: **polyline** (what the tools make today), **lifted** (the same points as a curve shape of lines, AD2) and **curve** (what AD1, AD4 and AD7 will make). Gouge and excess are read from the final GRBL text against the analytic drawing, the worst of mm and inch, arcs off and on; lines are the program's length in mm. The V-carve's wall is measured 0.1 mm clear of sharp corners, which no cone reaches exactly.

| Fixture | Shape | Nodes | Gouge mm | Excess mm | Lines, arcs off | Lines, arcs on |
|---|---|---|---|---|---|---|
| Rectangle 80 × 50, outside | polyline | 4 | 0.0103 | 0.0004 | 106 | 70 |
| | lifted, curve | 4 | 0.0032 | 0.0004 | 202 | 118 |
| Rounded rectangle r 8, outside | polyline | 256 | 0.0204 | 0.0004 | 164 | 99 |
| | lifted | 256 | 0.0033 | 0.0014 | 514 | 274 |
| | curve | 8 | 0.0063 | 0.0004 | 241 | 137 |
| Rounded rectangle r 8, pocket | polyline | 256 | 0.0015 | 0.0199 | 225 | 134 |
| | lifted | 256 | 0.0018 | 0.0035 | 405 | 224 |
| | curve | 8 | 0.0006 | 0.0073 | 302 | 208 |
| Hexagon r 30, outside | polyline | 6 | 0.0106 | 0.0020 | 114 | 80 |
| | lifted, curve | 6 | 0.0029 | 0.0020 | 211 | 128 |
| Ellipse 80 × 50, outside | polyline | 1035 | 0.0203 | 0.0012 | 272 | 170 |
| | lifted | 1035 | 0.0051 | 0.0019 | 798 | 432 |
| | curve | 8 | 0.0056 | 0.0015 | 550 | 309 |
| Ellipse 80 × 50, pocket | polyline | 1035 | 0.0058 | 0.0198 | 892 | 386 |
| | lifted | 1035 | 0.0051 | 0.0037 | 1414 | 647 |
| | curve | 8 | 0.0051 | 0.0042 | 1189 | 540 |
| "Patio", Inter SemiBold 20 mm, V-carve | polyline | 1775 | 0.0015 | 0.0171 | 539 | 539 |
| | lifted | 1775 | 0.0014 | 0.0104 | 999 (inch 640) | 999 (inch 640) |
| | curve | 110 | 0.0021 | 0.0105 | 878 (inch 754) | 878 (inch 754) |

Cold generation, the median of nine paired runs in release (the ignored test `latency`, three rounds on one host, the last on `main` 29a40fe):

| Fixture | Polyline ms | Lifted | Curve |
|---|---|---|---|
| Rounded rectangle, outside | 0.35–0.59 | +140 to +158 % | −3 to +4 % |
| Rounded rectangle, pocket | 31–46 | −1 to +6 % | −76 to −78 % |
| Ellipse, outside | 0.9–1.6 | +49 to +55 % | −32 to −35 % |
| Ellipse, pocket | 50–69 | −1 to +4 % | −72 to −75 % |
| Text V-carve | 91–99 | −10 to +5 % | +22 to +37 % |

What they say:

- **Accuracy improves everywhere.** A polyline is cut within about 0.02 mm of the drawing (0.01 mm for straight-sided shapes, from the chords of the corner arcs); a curve shape within 0.008 mm, and a lifted polyline within 0.011 mm. A lifted polyline needs no arc recognition to be cut well.
- **Programs get longer, in the ramp.** A curve shape's ramp into the cut follows its corner arcs in chords at the job accuracy: the rectangle's program is 202 lines against 106 (118 against 70 with arcs on), and the final lap is the same four lines and four arcs either way. A lifted rounded rectangle or ellipse is two to three times as long as today's; drawn as a curve it is 1.4 to 2 times. Arcs in the ramp (helical moves) would remove most of it: a CAM follow-up, not part of this plan.
- **Curve pockets are faster to generate**, by about three quarters; profiles cost under a millisecond more.
- **AD7, text:** outlines taken from the font as curves V-carve 22–37 % slower cold on this fixture (five of six measurements 35–37 %), against the approved 5 % per fixture. Text lifted from today's points stays within it (−10 to +5 %) with the same wall accuracy (0.0104 against 0.0105 mm). The repository's own V-carve fixture (the Oval sign) is set in a single-line font, which has no outlines to convert, so this harness makes its own. Answered on 24 December 2026: text becomes curves, after the speed-up [below](#text-v-carve-after-sparse-reading).

## Text V-carve after sparse reading

How it works:

- **Fewer points.** `Contour::lower_sparse` makes each chord of a cubic as long as the tolerance allows, where `lower` halves the curve until every half fits. `vcarve/native.rs` reads V-carve and inlay regions with it at `READ_MM` 0.0007 mm (was 0.0005).
- **Side by side.** `medial::graphs` builds the medial axis of each separate component (a letter with its holes) in parallel and keeps the region's order, so the program does not depend on the number of cores. Letters that touch are one component.

Tried and left out:

- **Computing a letter once and copying it.** It saved up to about 20 % more on a line with many repeated letters. A copy is rounded to the grid twice, so its margin grows, and the ring was then left 0.0101 mm from its wall in inch, over the approved 0.0095 mm; the 150° bit gouged 0.00102 mm against 0.001 mm.
- **Reading at 0.001 mm.** Faster, but the ring in inch was 0.0107 mm from its wall.
- **The 32-bit Voronoi builder.** No faster.

Measured on 24 December 2026 with the same `latency` test, `main` 2679e13 against this change, two rounds each on a 4-core host (release without LTO), mm and inch together:

| Text, as curves from the font | Today's points, `main` ms | Curves, `main` ms | Today's points, now ms | Curves, now ms |
|---|---|---|---|---|
| "Patio", 20 mm | 67–87 | 101–121 | 33–37 | 26–29 |
| "Patio", 6 mm | 17–27 | 34–58 | 12 | 14–16 |
| A line of 23 characters, 8 mm | 113–129 | 218–254 | 60–64 | 65–73 |

- Curves now take less time than today's points do on `main`, on every fixture. Against points that gain from the side-by-side work too, large text is 15–30 % faster and small text up to 38 % slower (about 4 ms). On one core small text is slower than on `main`: 27–33 ms against 17.
- AC0's one text fixture hid the worst case: small text and longer lines were 91–119 % slower.
- The accuracy limits of `tests/curve_vcarve.rs` and of this harness hold unchanged, and no golden file changes.
