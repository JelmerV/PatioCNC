//! What the project tells the maker.
use super::design::{way_in, BEAK, BOARD, LONG, RIM, T, TOE, TRAY_HALF, TROUGH};

pub fn text() -> String {
    let (w, h) = (BOARD[0], BOARD[1]);
    let deep = LONG + 2.0 * T + BEAK + TOE;
    let litres = 2.0 * (TRAY_HALF - RIM) * (LONG - 2.0 * RIM) * (TROUGH + T) / 1e6;
    let way_in = way_in();
    format!(
        "ROBIN FEEDER\n\
A hanging bird feeder shaped like a robin, about 250 wide, 300 high and {deep:.0} mm deep. Its wings are the roof, its feet are the tenons of the tray and its beak is the end of the beam under the ridge. Seven parts from one board, cut from one side. No screws.\n\
\n\
You need\n\
- One board of {w:.0} x {h:.0} x {T:.0} mm, grain along the length: cedar, larch or plywood for outdoors. Measure it and set its thickness in Job setup: the cuts that go through the board follow it. The mortises are {T:.0}.3 mm wide. For a thicker board, widen them too, those of the wings on their outer side, and make the wings longer at the ridge by the extra thickness.\n\
- A 90 degree V-bit, and flat end mills of 4, 6 and 8 mm, those of 4 and 6 mm able to cut at least 13 mm deep. The tool is changed three times: 8 mm, V-bit, 4 mm, 6 mm. The 6 mm one can do the work of the 8 mm one too, but slower. You may give the outlines another tool of up to 8 mm: the notches in the sides of the tenons follow it (Corner relief in that operation: T-bone, short wall). They end up inside the panels, out of sight. A thinner one leaves more of the tenon to glue.\n\
- Waterproof wood glue (D4), black paint for outdoors, and 1.2 m of 3 mm cord.\n\
- For the breast: red wood of 210 x 130 x 5 mm (padauk is bright red at first and turns brown in the sun), or red paint.\n\
\n\
Operations\n\
1. 8 mm end mill: the trough of the tray.\n\
2. The pocket for the breast, 2.5 mm deep: the 8 mm end mill clears it and the V-bit cuts its sloped sides. The eyes and a collar round the beak stay standing in it.\n\
3. V-bit: the wing feathers, then the branch, the lettering and the glint in the eyes, and the feathers on the belly.\n\
4. 4 mm end mill: the holes for the cord with room for the knots, the mortises, and the drains of the tray.\n\
5. 6 mm end mill: the inside of the ring, and last the outlines, with holding tabs.\n\
\n\
The breast: wood or paint\n\
- Red wood: the export gives a second file, ending in -plug. It cuts the breast from the red wood, grain along its length, with holes for the eyes and the collar. It cuts it completely free, without tabs, so hold the red wood down with double-sided tape over its whole back. Glue it into the pocket with its carved side down, before you put the feeder together. It stands about 2.5 mm out: plane most of that off when it is dry, and sand it level with the panel.\n\
- Paint: leave the -plug file alone and paint the floor and the sides of the pocket red. The eyes and the collar stand out from it.\n\
\n\
Putting it together\n\
1. Saw through the tabs and sand the edges. There are no tabs on the shoulders beside the tenons: leave those as they were cut. Round the beak with a knife.\n\
2. The two wings are the same. Along the straight upper edge of each, saw or plane 45 degrees off the underside and leave the carved side its full length: the slope starts {T:.0} mm from the edge on the underside and ends at the carved edge. The wings then meet in one line at the ridge.\n\
3. Glue the ring on the tray, its edge level with that of the tray. It is 0.3 mm short at both ends, so keep it clear of the shoulders beside the feet.\n\
4. Finish the breast, and paint the eyes black. Leave the glint in them bare.\n\
5. Try everything without glue. The feet of the tray and the tenons of the wings go through both panels, and the beam goes in from the front, its other end level with the back. Every shoulder must close on its panel.\n\
6. Glue the tenons, the beam, and the wings to the beam and to each other. Clamp the panels together until it is dry, and sand the tenons level.\n\
7. Run the cord through both heads from the outside, with a knot in each wide hole, and tie it above the roof.\n\
\n\
Make it yours\n\
- Lettering: double-click a line to change the words (Inter SemiBold, letters 10 mm high).\n\
- Feathers: both wings are a Tile Fill of the feathers drawn in the empty corner of the board. Change those and all of them follow. The rectangles over the tenons keep them bare.\n\
- Breast, robin and beak are real curves: drag their nodes with Edit points. The red wood follows its pocket.\n\
- A smaller machine: the largest part is 300 x 188 mm, so the parts also fit on two or three smaller boards.\n\
\n\
Before cutting for real\n\
- The first version was cut from 12 mm plywood, and its mortises fitted well. This one has tighter shoulders, a higher and wider roof, larger feet and a ring on the tray. It is simulated, not yet cut in wood. Try the fit first: cut a mortise in the empty corner of the board and push an end of the same board through.\n\
- PatioCNC uses your own machine for this project. It needs {w:.0} x {h:.0} mm of travel: on a smaller one it makes no G-code and the 3D preview stays an uncut board.\n\
- Z0 is on the bed under the board, so every depth counts from the thickness you set. Measure the red wood too and set its thickness in the operation that cuts it.\n\
- Set X0 Y0 at the lower-left corner and Z0 on the bed, and the same for the red wood. Hold the board by its edges and in the empty corner, outside the outlines, and the red wood with tape. Tick \"Air cut\" in each operation for a first run.\n\
\n\
In use\n\
- Fill the tray from the side, about {litres:.2} litres of seed, level with the ring. The birds have {way_in:.0} mm between the ring and the roof. The rain runs out through four narrow gaps under the ring. Clean it often."
    )
}
