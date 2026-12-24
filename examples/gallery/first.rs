//! First cuts: a trivet, a tray and a phone stand. One or two tools, three or four operations, and all on a 300 x 200 mm machine.
use super::draw::*;
use patiocnc_core::ids::OperationId;
use patiocnc_core::joints::{reliefs, Cut, Relief};
use patiocnc_core::model::{LoopData, ProjectFile};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};

/// A six-sided trivet with a honeycomb cut through it: one live Tile Fill, one tool.
pub fn honeycomb_trivet() -> ProjectFile {
    let mut s = Sheet::new(210.0, 186.0, 12.0, "wood", "hardwood");
    let cells = s.op("Honeycomb", OpKind::Pocket, 12.0, FLAT_6);
    let out = s.op("Cut out", OpKind::Outside, 12.0, FLAT_6);
    let corners: Vec<(Pt, f64)> = (0..6)
        .map(|k| {
            let a = f64::from(k) * std::f64::consts::FRAC_PI_3;
            ([105.0 + 96.0 * a.cos(), 93.0 + 96.0 * a.sin()], 14.0)
        })
        .collect();
    // only whole cells are kept: 37 of them, with about 8 mm of wood around them
    let boundary = s.add("Trivet", poly(&rounded(&corners)), &[out]);
    let fill = TileFill {
        boundary,
        keep_outs: vec![],
        pattern: Pattern::Preset {
            shape: Preset::Hexagon,
            size_mm: 28.0,
            coverage: 0.8,
        },
        offset_mm: [0.0; 2],
        rotation_deg: 30.0,
        edges: EdgeTreatment::WholeShapes,
    };
    let made = linked::put(&mut s.d, None, Feature::Tile { fill }, None).expect("cells fit");
    for l in s.d.loops.iter_mut().filter(|l| made.contains(&l.id)) {
        l.add_operation(cells);
    }
    s.done(
        "Honeycomb trivet",
        "HONEYCOMB TRIVET\nA trivet for a hot pan, 189 x 166 mm, from a 12 mm hardwood board. A good first project: one tool, two operations, nothing to assemble.\n\
\n\
Operations\n\
1. Pocket: the 37 cells, right through the board. Everything inside a cell becomes chips, so no loose pieces are left near the cutter.\n\
2. Profile (outside): cuts the trivet out and leaves 4 small holding tabs.\n\
\n\
Make it yours\n\
- The cells are a live Tile Fill: select one and press Edit Feature to change their size, the wood between them or the pattern.\n\
- Change the outline and the honeycomb fills the new shape with whole cells. Keep about 8 mm of wood around them.\n\
- Put a sacrificial board underneath: both operations go through.",
    )
}

/// A tray for a phone, a pen and what is in a pocket: three pockets with their edges broken.
pub fn desk_tray() -> ProjectFile {
    let mut s = Sheet::new(270.0, 160.0, 18.0, "wood", "hardwood");
    let pockets = s.op("Compartments", OpKind::Pocket, 9.0, FLAT_6);
    let out = s.op("Cut out", OpKind::Outside, 18.0, FLAT_6);
    let inner = s.chamfer("Edges of the compartments", 1.0, "inside");
    let outer = s.chamfer("Edge of the tray", 1.5, "outside");
    s.add(
        "Tray",
        rect([10.0, 10.0], [250.0, 140.0], 20.0),
        &[out, outer],
    );
    for (name, at, size) in [
        ("Phone", [22.0, 22.0], [168.0, 84.0]),
        ("Coins and keys", [198.0, 22.0], [50.0, 84.0]),
        ("Pens", [22.0, 114.0], [226.0, 24.0]),
    ] {
        s.add(name, rect(at, size, 8.0), &[pockets, inner]);
    }
    s.done(
        "Desk tray",
        "DESK TRAY\nA place for your phone, a pen and what is in your pockets: 250 x 140 mm, from an 18 mm board.\n\
\n\
Operations\n\
1. Pocket: three compartments, 9 mm deep, cleared from the wall inwards.\n\
2. Profile (outside): cuts the tray out and leaves 4 small holding tabs.\n\
3-4. Chamfer, 60° V-bit: breaks the edges of the compartments (1 mm) and of the tray (1.5 mm), so there is little left to sand.\n\
\n\
Make it yours\n\
- The phone compartment is 168 x 84 mm. Measure your phone in its case and drag the rectangle to fit. Keep at least 6 mm of wood between two compartments.\n\
- The tool is changed once, between operations 2 and 3. Set Z0 on the bed again after it, beside the stock.",
    )
}

/// The phone stand, drawn from the side as it stands on the desk: x to the front, y up. mm.
pub mod stand {
    use super::*;

    /// The plywood, and the play of a slot over it.
    pub const T: f64 = 9.0;
    pub const PLAY: f64 = 0.15;
    /// The phone leans back this far from upright.
    pub const LEAN: f64 = 18.0;
    /// The corner between the shelf and the rest, where the phone's lower back edge comes.
    pub const SEAT: Pt = [66.0, 36.0];
    pub const SHELF: f64 = 15.0;
    pub const REST: f64 = 80.0;
    /// How long the foot is.
    pub const FOOT: f64 = 112.0;
    /// The crossbars: length, height, and where the two side plates stand on them (the outer end of each slot).
    pub const BAR: Pt = [100.0, 30.0];
    pub const PLATES: [f64; 2] = [15.0, BAR[0] - 15.0 - T];
    /// Where the bars run under a side plate (their rear face).
    pub const BARS: [f64; 2] = [16.0, 90.0];
    /// Plates and bars are notched to half the bar's height, so all four stand on the desk.
    pub const NOTCH: f64 = BAR[1] / 2.0;

    /// Directions: up along the rest, and forward along the shelf.
    pub fn along() -> (Pt, Pt) {
        let (s, c) = LEAN.to_radians().sin_cos();
        ([-s, c], [c, s])
    }
    fn from_seat(forward: f64, up: f64) -> Pt {
        let (u, v) = along();
        [
            SEAT[0] + v[0] * forward + u[0] * up,
            SEAT[1] + v[1] * forward + u[1] * up,
        ]
    }

    /// A slot from the lower edge: as wide as the plywood and a little play, evenly on both sides.
    fn notch(x: f64, from: f64, to: f64) -> [Pt; 4] {
        let (a, b) = (x - PLAY / 2.0, x + T + PLAY / 2.0);
        [[a, from], [a, to], [b, to], [b, from]]
    }

    pub fn side_plate() -> Vec<Pt> {
        let mut p: Vec<(Pt, f64)> = vec![([0.0, 0.0], 3.0)];
        for x in BARS {
            p.extend(notch(x, 0.0, NOTCH + PLAY).map(|q| (q, 0.0)));
        }
        p.extend([
            ([FOOT, 0.0], 3.0),
            ([FOOT, 20.0], 10.0),
            (from_seat(SHELF + 10.0, 14.0), 5.0),
            (from_seat(SHELF, 14.0), 3.0),
            (from_seat(SHELF, 0.0), 0.0),
            (SEAT, 0.0),
            (from_seat(0.0, REST), 6.0),
            (from_seat(-14.0, REST), 6.0),
            ([0.0, 22.0], 14.0),
        ]);
        rounded(&p)
    }
    pub fn window() -> Vec<Pt> {
        rounded(&[
            ([20.0, 38.0], 6.0),
            ([51.0, 38.0], 6.0),
            ([33.0, 88.0], 6.0),
        ])
    }
    pub fn crossbar() -> Vec<Pt> {
        let top = BAR[1];
        let mut p: Vec<(Pt, f64)> = vec![
            ([0.0, 0.0], 2.0),
            ([BAR[0], 0.0], 2.0),
            ([BAR[0], top], 8.0),
        ];
        for x in [PLATES[1], PLATES[0]] {
            let [a, b, c, d] = notch(x, top, NOTCH - PLAY);
            p.extend([d, c, b, a].map(|q| (q, 0.0)));
        }
        p.push(([0.0, top], 8.0));
        rounded(&p)
    }
}

/// A stand of two side plates and two crossbars that slide into each other from above.
pub fn phone_stand() -> ProjectFile {
    let mut s = Sheet::new(262.0, 190.0, stand::T, "ply", "plywood");
    let out = s.op("Cut out", OpKind::Outside, stand::T, FLAT_3);
    let put = |s: &mut Sheet, name: &str, outlines: &[Vec<Pt>], at: Pt, out: OperationId| {
        let placed = outlines.iter().map(|o| {
            let moved: Vec<Pt> = o.iter().map(|p| [p[0] + at[0], p[1] + at[1]]).collect();
            poly(&moved)
        });
        let drawn: Vec<LoopData> = placed.collect();
        let refs: Vec<&LoopData> = drawn.iter().collect();
        // a round cutter leaves round corners in the slots: a small extra hole in each lets the square edge go all the way in
        let relieved = reliefs(&refs, 3.175, Cut::Outside, None, Relief::Dogbone);
        for (i, l) in relieved.map_or(drawn, |r| r.0).into_iter().enumerate() {
            let name = if i == 0 {
                name.into()
            } else {
                format!("{name}, window")
            };
            s.add(&name, l, &[out]);
        }
    };
    let side = [stand::side_plate(), stand::window()];
    put(&mut s, "Side plate, left", &side, [12.0, 56.0], out);
    put(&mut s, "Side plate, right", &side, [138.0, 56.0], out);
    put(
        &mut s,
        "Crossbar, rear",
        &[stand::crossbar()],
        [18.0, 12.0],
        out,
    );
    put(
        &mut s,
        "Crossbar, front",
        &[stand::crossbar()],
        [144.0, 12.0],
        out,
    );
    s.done(
        "Phone stand",
        "PHONE STAND\nA stand for a phone or a small tablet, from one piece of 9 mm plywood. Four parts slide together without glue or screws, and come apart to go flat in a bag.\n\
\n\
What is on the stock\n\
- Two side plates: a shelf 15 mm deep with a lip, and a rest that leans back 18°.\n\
- Two crossbars, 100 mm long, with two slots each.\n\
- One operation, Profile (outside), cuts everything out and leaves 4 small holding tabs on each part. It also cuts the round reliefs in the corners of the slots.\n\
\n\
Assembly\n\
1. Break the parts off their tabs and sand the tab marks.\n\
2. Stand the crossbars on the table 65 mm apart, their slots up.\n\
3. Push a side plate down into the left slots, and the other into the right ones. The plates' slots go over the bars, and all four parts end up standing on the table.\n\
The charging cable goes between the side plates, over the front bar.\n\
\n\
Make it yours\n\
- The slots are made for 9 mm plywood, with 0.15 mm of play. Measure yours: it is often thinner. Change the slot widths to match, or use Modify > Fit joints.\n\
- Cut one crossbar and try it in a scrap slot first.",
    )
}
