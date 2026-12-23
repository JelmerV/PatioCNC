//! What each project tells the maker: what is on the board, how to hold it, and what comes next.
use super::design::{Wing, LONG, T};

const FEEDER: &str = "A hanging bird feeder shaped like a robin, about 240 wide, 270 high and 245 mm deep. Its wings are the roof, its feet are the tenons of the tray and its beak is the end of the ridge pole. No screws.";

const BEFORE: &str = "Before cutting for real\n\
- Designed and simulated, not yet cut in wood. Cut 0-fit-test first.\n\
- PatioCNC uses your own machine for this project. It needs 300 x 200 mm of travel.\n\
- Speeds, feeds and passes are careful starting values for soft wood. The end mills must cut at least 13 mm deep: enter the cutting length of yours in the tool library.\n\
- Set X0 Y0 at the lower-left corner and Z0 on the top of the board. Hold it by its edges and corners, outside the outline, and tick \"Air cut\" in each operation for a first run.";

fn sheet(title: &str, body: &str) -> String {
    format!("ROBIN FEEDER: {title}\n{FEEDER}\n\n{body}\n\n{BEFORE}")
}

pub fn fit_test() -> String {
    sheet(
        "FIT TEST (cut this first)",
        "On a scrap of the same 12 mm board, 170 x 100 mm\n\
- A wide groove for the edge of a wing, a narrow one for a pane, a mortise, a tenon, a hole for the 12 mm pole and one for a 6 mm dowel.\n\
- The board and the pane should slide in their grooves without force, and the tenon should go in by hand.\n\
- Too tight or too loose: change WING_PLAY, PANE_PLAY or TENON_PLAY in examples/robin_feeder/design.rs and write the files again, or resize the grooves in 1-panel-inside.",
    )
}

pub fn inside() -> String {
    sheet(
        "INSIDE OF A PANEL (cut two)",
        "Two boards of 300 x 200 x 12 mm, grain along the length. The front and the back have the same inside, so run this twice.\n\
\n\
On the board\n\
- The two wide grooves cross and run out over the shoulders: the wings slide in from above. The narrow ones hold the panes, and the short ones at the sides let rain out.\n\
- Two mortises for the feet, the hole for the ridge pole and the one for the cord.\n\
- Four 6 mm holes in the corners. They hold the board when it is turned over.\n\
- The grey outline is only there to look at. It is cut from the other side.\n\
\n\
Turning it over\n\
1. When the program is done and the board still lies fixed, drill on by hand through the four corner holes, about 8 mm into the spoilboard.\n\
2. Take the board off and put 6 mm dowels in the spoilboard.\n\
3. Turn the board over about its length, so the edge at the back comes to the front, and push it on the dowels. X0 and Y0 stay where they were. Set Z0 again.\n\
4. Go on with 2-front-robin for one board and 3-back-wreath for the other.",
    )
}

pub fn front() -> String {
    sheet(
        "OUTSIDE OF THE FRONT",
        "A board from 1-panel-inside, turned over on its dowels, and a piece of red wood of 180 x 146 x 5 mm for the breast.\n\
\n\
In this order\n\
1. The breast is a linked inlay with its own blank, so the export gives two files. Cut the one ending in -plug first, from the red wood.\n\
2. Start the main file. It cuts the pocket and pauses.\n\
3. Glue the breast in with waterproof glue and let it dry. It stands about 2 mm proud: plane and sand it level with the board. You can take the board off for this, the dowels put it back. Set Z0 again if you did.\n\
4. Resume. The rest is the hole for the beak, a hollow for the knot of the cord, the eyes, the belly feathers, and the outline with a softened edge. (Or export one file per operation and start each yourself.)\n\
5. Paint the eyes black and leave the glint bare.\n\
\n\
Make it yours\n\
- Drag the nodes of the breast or the outline with Edit points: they are real curves, and the plug follows the pocket.\n\
- Padauk is bright red at first and turns brown in the sun. A pale piece painted red keeps its colour longer.",
    )
}

pub fn back() -> String {
    sheet(
        "OUTSIDE OF THE BACK",
        "The other board from 1-panel-inside, turned over on its dowels.\n\
\n\
Operations\n\
- V-carve: the lettering, then the leaves and berries. Stroke carving: the two stems, which fade out towards the top.\n\
- A hollow for the knot of the cord, then the outline with a softened edge.\n\
\n\
Make it yours\n\
- Double-click a line of the lettering to change the words (Inter SemiBold, letters 10 mm high). There is room for about 80 mm in the middle of the wreath.",
    )
}

pub fn wing(w: Wing) -> String {
    let (title, which) = if w.side > 0.0 {
        ("RIGHT WING", "The right wing, as you look the robin in the face. It is the wider one: its upper edge covers the edge of the left wing, and it is the one you slide up to fill the feeder.")
    } else {
        ("LEFT WING", "The left wing, as you look the robin in the face. Its upper edge butts squarely against the underside of the right wing.")
    };
    sheet(
        title,
        &format!(
            "{which}\nOne board of 260 x 200 x 12 mm, grain along the length.\n\
\n\
Operations\n\
- 3D relief: the feathers, up to 2.6 mm deep, with a 6 mm ball nose. Each row lies over the one below it like shingles, so the rain runs off. Most of the time goes into this one.\n\
- Stroke carving: the quills. Each gets deeper towards the ridge, as the feather dives under the next row.\n\
- Profile: the outline. The parts sticking out at the sides run in the grooves of the panels, and the dogbones under them let them go all the way down.\n\
\n\
Leave the tabs' stubs off the sides: they have to slide. Only brush the feathers, sanding takes the barbs away."
        ),
    )
}

pub fn tray() -> String {
    sheet(
        "TRAY",
        "One board of 300 x 200 x 12 mm, grain along the length.\n\
\n\
Operations\n\
- Pocket: two troughs, 5 mm deep, with a long rise between them that sends the seed outwards.\n\
- Bore: 24 drain holes. Each side is one hole with a live array: change the first and the others follow.\n\
- Pocket: the toes at the ends of the tenons.\n\
- A bevel along the two edges where the birds land, then the outline, with dogbones beside the tenons so that the panels sit tight.",
    )
}

pub fn panes() -> String {
    let pole = LONG + 2.0 * T + 23.0;
    sheet(
        "PANES, AND HOW IT GOES TOGETHER",
        &format!(
            "One sheet of 3 mm acrylic, 260 x 200 mm, for both panes. Leave the film on while you cut.\n\
\n\
Also needed\n\
- A 12 mm dowel of {pole:.0} mm, sharpened at one end like a pencil: the ridge pole with the beak. About 1.2 m of 4 mm cord. Waterproof wood glue (D4).\n\
\n\
Putting it together\n\
1. Try everything without glue. The feet of the tray go through both panels and the pole through both heads, beak in front, its other end level with the back.\n\
2. Glue the feet and the pole. Keep glue out of the grooves, and slide both wings in and out while it dries to be sure that they still run.\n\
3. Slide the panes in from the shoulders, notch up. They stop 14 mm above the tray, and the seed runs out under them.\n\
4. Slide the left wing in from above, then the right one over its edge. Nothing holds them but their weight.\n\
5. Put the ends of the cord through the heads from the inside, and tie knots that sink into the hollows.\n\
\n\
In use\n\
- Slide the right wing up to fill it: about 1.3 litres of sunflower seed. Take out both wings and the panes to clean it, which it needs often.\n\
- Cedar, larch or another wood that lasts outdoors, without a finish on the inside and the tray."
        ),
    )
}
