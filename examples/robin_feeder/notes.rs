//! What the project tells the maker.
use super::design::{BEAK, BOARD, LONG, RIM, T, TRAY_HALF, TROUGH};

pub fn text() -> String {
    let (w, h) = (BOARD[0], BOARD[1]);
    let deep = LONG + 2.0 * T + BEAK + 12.0;
    let litres = 2.0 * (TRAY_HALF - RIM) * (LONG - 2.0 * RIM) * TROUGH / 1e6;
    format!(
        "ROBIN FEEDER\n\
A hanging bird feeder shaped like a robin, about 220 wide, 270 high and {deep:.0} mm deep. Its wings are the roof, its feet are the tenons of the tray and its beak is the end of the beam under the ridge. Six parts from one board, cut from one side. No screws.\n\
\n\
You need\n\
- One board of {w:.0} x {h:.0} x {T:.0} mm, grain along the length: cedar, larch or plywood for outdoors. Measure it and set its thickness in Job setup: the cuts that go through the board follow it. The mortises are {T:.0}.3 mm wide. For a thicker board, widen them too, those of the wings on their outer side.\n\
- A 60 degree V-bit and a 6 mm flat end mill that cuts at least 13 mm deep. The tool is changed twice: end mill, V-bit, end mill.\n\
- Waterproof wood glue (D4), black paint for outdoors, and 1.2 m of 4 mm cord.\n\
- For the breast: red wood of 180 x 130 x 5 mm (padauk is bright red at first and turns brown in the sun), or red paint.\n\
\n\
Operations\n\
1. The pocket for the breast, 2.5 mm deep: the end mill clears it and the V-bit cuts its sloped sides. The eyes and a collar round the beak stay standing in it.\n\
2. V-bit: the wing feathers, then the branch, the lettering and the glint in the eyes, and the feathers on the belly.\n\
3. End mill: the trough of the tray, the holes for the cord, the mortises, and last the outlines, with holding tabs.\n\
\n\
The breast: wood or paint\n\
- Red wood: the export gives a second file, ending in -plug. It cuts the breast from the red wood, grain along its length, with holes for the eyes and the collar. It cuts it completely free, without tabs, so hold the red wood down with double-sided tape over its whole back. Glue it into the pocket with its carved side down, before you put the feeder together. It stands about 2.5 mm out: plane most of that off when it is dry, and sand it level with the panel.\n\
- Paint: leave the -plug file alone and paint the floor and the sides of the pocket red. The eyes and the collar stand out from it.\n\
\n\
Putting it together\n\
1. Saw through the tabs and sand the edges. Round the beak with a knife.\n\
2. Finish the breast, and paint the eyes black. Leave the glint in them bare.\n\
3. Try everything without glue. The feet of the tray and the tenons of the wings go through both panels, and the beam goes in from the front, its other end level with the back. The right wing (as you look the robin in the face) is the wider one: its upper edge covers the edge of the left one.\n\
4. Glue the tenons, the beam, and the wings to the beam and to each other. Clamp the panels together until it is dry, and sand the tenons level.\n\
5. Run the cord through both heads and tie it above the roof.\n\
\n\
Make it yours\n\
- Lettering: double-click a line to change the words (Inter SemiBold, letters 10 mm high).\n\
- Feathers: both wings are a Tile Fill of the feathers drawn in the empty corner of the board. Change those and all of them follow. The rectangles over the tenons keep them bare.\n\
- Breast, robin and beak are real curves: drag their nodes with Edit points. The red wood follows its pocket.\n\
- A smaller machine: the largest part is 272 x 180 mm, so the parts also fit on two or three smaller boards.\n\
\n\
Before cutting for real\n\
- Designed and simulated, not yet cut in wood. Try the fit first: cut a mortise in the empty corner of the board and push an end of the same board through.\n\
- PatioCNC uses your own machine for this project. It needs {w:.0} x {h:.0} mm of travel: on a smaller one it makes no G-code and the 3D preview stays an uncut board.\n\
- Z0 is on the bed under the board, so every depth counts from the thickness you set. Measure the red wood too and set its thickness in the operation that cuts it.\n\
- Set X0 Y0 at the lower-left corner and Z0 on the bed, and the same for the red wood. Hold the board by its edges and in the empty corner, outside the outlines, and the red wood with tape. Tick \"Air cut\" in each operation for a first run.\n\
\n\
In use\n\
- Fill the tray from the side, about {litres:.2} litres of seed, level with the rim. The rain runs out through the four gaps in its rim. Clean it often."
    )
}
