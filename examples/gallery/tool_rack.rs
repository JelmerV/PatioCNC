//! The router bit holder and the collet holder of the gallery: a shelf with bored holes, glued into a back board, that stands on a bench
//! or hangs on a tool wall. [`BITS`] and [`COLLETS`] list the holes, so another set of bits is a change of a table; [`build`] spreads
//! each group over its columns and refuses a set that does not fit. In the program every group is one hole with a live array.
//! All sizes are mm. The shelf's own coordinates start at its front left corner, the back board's at its lower left corner.
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{GridArray, LoopData, Operation, ProjectData, ShapeGroup, TextSpec};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::text::{text_loops, Align, TextStyle};
use patiocnc_core::{arrays, ids, shapes};
use std::f64::consts::{FRAC_PI_2, PI};

/// Equal holes in a row, with their label left of them.
#[derive(Clone, Copy)]
pub struct Group {
    pub label: &'static str,
    /// The diameter of the hole.
    pub hole: f64,
    /// The widest thing that stands in it: the cutter's head, or the collet's body.
    pub body: f64,
    pub count: u32,
    /// What each hole is for, carved in front of it (none, or one for each hole).
    pub sizes: &'static [&'static str],
}

/// Groups side by side, their holes `y` behind the shelf's front edge.
#[derive(Clone, Copy)]
pub struct Row {
    pub y: f64,
    pub groups: &'static [Group],
}

pub struct Rack {
    pub title: &'static str,
    pub icon: Icon,
    pub rows: &'static [Row],
    pub notes: &'static str,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Bits,
    Collet,
}

const fn bits(label: &'static str, hole: f64, body: f64, count: u32) -> Group {
    Group {
        label,
        hole,
        body,
        count,
        sizes: &[],
    }
}

/// Shank sizes with about 0.25 mm of play, small bits in front.
pub const BITS: Rack = Rack {
    title: "ROUTER BITS",
    icon: Icon::Bits,
    rows: &[
        Row {
            y: 12.0,
            groups: &[bits("1/8″", 3.4, 13.0, 12)],
        },
        Row {
            y: 29.0,
            groups: &[bits("6 mm", 6.25, 15.0, 5), bits("1/4″", 6.6, 15.0, 5)],
        },
        Row {
            y: 51.0,
            groups: &[bits("8 mm", 8.25, 20.0, 4), bits("1/2″", 13.0, 26.0, 3)],
        },
    ],
    notes: BIT_NOTES,
};

/// ER collets (DIN 6499) stand tail down. The hole is narrower than the collet, so its 8° taper rests on the rim before the tail
/// reaches the floor (`collets_rest_on_their_taper` in tests/gallery_racks.rs).
pub const COLLETS: Rack = Rack {
    title: "COLLETS",
    icon: Icon::Collet,
    rows: &[
        Row {
            y: 19.0,
            groups: &[Group {
                label: "ER11",
                hole: 9.5,
                body: 11.5,
                count: 9,
                sizes: &["1", "2", "3", "1/8″", "4", "5", "6", "1/4″", "7"],
            }],
        },
        Row {
            y: 47.0,
            groups: &[Group {
                label: "ER16",
                hole: 13.0,
                body: 17.0,
                count: 10,
                sizes: &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"],
            }],
        },
    ],
    notes: COLLET_NOTES,
};

const THICK: f64 = 18.0;
pub const HOLE_DEPTH: f64 = 14.0;
/// The lead-in around each hole.
pub const RIM: f64 = 0.8;
pub const WIDTH: f64 = 244.0;
/// The shelf in front of the back board, and the part of it that sits in the board's groove.
pub const SHELF: f64 = 70.0;
const GROOVE: f64 = 6.0;
const BACK: f64 = 94.0;
/// The lower left corners of the shelf and the back board on the stock: two cutters apart, so neither cut runs through the other's tabs.
const SHELF_AT: [f64; 2] = [12.0, 8.0];
const BACK_AT: [f64; 2] = [12.0, 96.5];
/// First and last hole of a row; a label takes `LABEL` left of the first hole of its group.
const FIRST: f64 = 38.0;
const LAST: f64 = 226.0;
const LABEL: f64 = 28.0;
/// How far the screws through the back reach into the shelf (4 x 25 mm).
const SCREW: f64 = 13.0;
/// The least wood between two holes or a hole and an edge, and the least room between two tools.
const WEB: f64 = 4.0;
const AIR: f64 = 1.5;

/// Where a group's holes are: the first X and the distance to the next one.
fn columns(row: &Row, i: usize) -> (f64, f64) {
    let n = row.groups.len() as f64;
    let span = (LAST - FIRST - (n - 1.0) * (LABEL + 20.0)) / n;
    let x = FIRST + i as f64 * (span + LABEL + 20.0);
    let gaps = row.groups[i].count.saturating_sub(1).max(1);
    (x, span / f64::from(gaps))
}

/// Every hole of the rack with its group: X and Y on the shelf.
pub fn holes(rack: &Rack) -> Vec<([f64; 2], Group)> {
    let mut all = Vec::new();
    for row in rack.rows {
        for (i, g) in row.groups.iter().enumerate() {
            let (x, pitch) = columns(row, i);
            all.extend((0..g.count).map(|k| ([x + f64::from(k) * pitch, row.y], *g)));
        }
    }
    all
}

/// What does not fit, if anything.
pub fn check(rack: &Rack) -> Result<(), String> {
    let all = holes(rack);
    for (i, (p, g)) in all.iter().enumerate() {
        let r = g.hole / 2.0;
        let edge = p[0].min(WIDTH - p[0]).min(p[1]) - r;
        if edge < WEB {
            return Err(format!("{}: a hole is {edge:.1} mm from the edge", g.label));
        }
        if p[1] + r > SHELF + GROOVE - SCREW - AIR {
            return Err(format!("{}: a hole meets the screws", g.label));
        }
        if p[1] + g.body / 2.0 > SHELF {
            return Err(format!("{}: a tool touches the back board", g.label));
        }
        for (q, h) in &all[i + 1..] {
            let far = (p[0] - q[0]).hypot(p[1] - q[1]);
            if far < r + h.hole / 2.0 + WEB || far < (g.body + h.body) / 2.0 + AIR {
                return Err(format!("{} and {}: {far:.1} mm apart", g.label, h.label));
            }
        }
    }
    for g in rack.rows.iter().flat_map(|r| r.groups) {
        if !g.sizes.is_empty() && g.sizes.len() != g.count as usize {
            return Err(format!("{}: {} holes need as many sizes", g.label, g.count));
        }
    }
    Ok(())
}

fn at(o: [f64; 2], x: f64, y: f64) -> [f64; 2] {
    [o[0] + x, o[1] + y]
}

/// Points on an arc, both ends included.
fn arc(c: [f64; 2], r: f64, from: f64, to: f64) -> Vec<[f64; 2]> {
    let n = ((to - from).abs() / (PI / 90.0)).ceil().max(1.0) as usize;
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

fn op(d: &mut ProjectData, name: &str, kind: OpKind, depth: f64, tool: &str) -> OperationId {
    let tool = d
        .tools
        .iter()
        .find(|t| t.name == tool)
        .unwrap_or_else(|| panic!("no tool {tool}"))
        .id
        .clone();
    let mut p = shapes::default_op_params(&tool);
    p.kind = kind;
    p.depth = depth;
    p.through = depth >= THICK;
    let id = d.new_operation_id();
    d.ops.push(Operation {
        name: name.into(),
        id,
        p,
    });
    id
}

fn add(d: &mut ProjectData, name: &str, mut l: LoopData, ops: &[OperationId]) -> ObjectId {
    l.id = ids::fresh(d);
    l.name = name.into();
    for &o in ops {
        l.add_operation(o);
    }
    let id = l.id;
    d.loops.push(l);
    id
}

fn poly(pts: &[[f64; 2]], closed: bool) -> LoopData {
    shapes::new_poly(pts, closed, None).expect("a drawn outline has points")
}

/// Text in the bundled Inter SemiBold, kept editable; `p` is the middle of its left edge, or of the whole word with `Center`.
fn text(d: &mut ProjectData, words: &str, cap: f64, align: Align, p: [f64; 2], o: OperationId) {
    let style = TextStyle {
        kerning: true,
        ..TextStyle::plain(cap, cap * 0.04, align)
    };
    let origin = [p[0], p[1] - cap / 2.0];
    let font = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
    let letters = text_loops(font, 0, words, style, origin, Some(o)).expect("the bundled font");
    let gid = d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
    d.groups.push(ShapeGroup {
        id: gid,
        name: format!("Text: {words}"),
        locked: false,
        linked: None,
        generated: None,
        text: Some(TextSpec {
            content: words.into(),
            font: "Inter SemiBold".into(),
            size: cap,
            spacing: style.spacing_mm,
            word_spacing: 0.0,
            kerning: true,
            align,
            flow: style.flow,
            radius: 0.0,
            arc_deg: 90.0,
            arc_in: false,
            fit_width: 0.0,
            shadow: [0.0, 0.0],
            path: vec![],
            outside: false,
            path_src: None,
        }),
    });
    for mut l in letters {
        l.id = ids::fresh(d);
        l.grp = Some(gid);
        d.loops.push(l);
    }
}

/// The shelf: round corners in front, square ones behind, where it goes into the groove.
fn shelf_outline() -> LoopData {
    let (r, o) = (14.0, SHELF_AT);
    let mut p = arc(at(o, r, r), r, PI, 1.5 * PI);
    p.extend(arc(at(o, WIDTH - r, r), r, -FRAC_PI_2, 0.0));
    p.push(at(o, WIDTH, SHELF + GROOVE));
    p.push(at(o, 0.0, SHELF + GROOVE));
    poly(&p, true)
}

/// The back board: square at the foot, a raised middle between two shoulders with the hanging slots.
fn back_outline() -> LoopData {
    let (o, r, cove, shoulder) = (BACK_AT, 8.0, 10.0, 34.0);
    let low = BACK - cove;
    let right = |x: f64| WIDTH - x;
    let mut p = vec![at(o, 0.0, 0.0), at(o, WIDTH, 0.0)];
    p.extend(arc(at(o, right(r), low - r), r, 0.0, FRAC_PI_2));
    p.extend(arc(at(o, right(shoulder), BACK), cove, -FRAC_PI_2, -PI));
    p.extend(arc(at(o, shoulder, BACK), cove, 0.0, -FRAC_PI_2));
    p.extend(arc(at(o, r, low - r), r, FRAC_PI_2, PI));
    poly(&p, true)
}

/// A hanging slot for a 4 mm screw: the head goes in at the foot, then the board drops until the neck is at the top.
fn hanger(c: [f64; 2]) -> (LoopData, LoopData) {
    let (entry, neck, rise) = (5.0_f64, 2.4_f64, 11.0);
    let top = [c[0], c[1] + rise];
    let half = (neck / entry).asin();
    let mut key = arc(top, neck, 0.0, PI);
    key.extend(arc(c, entry, FRAC_PI_2 + half, 2.5 * PI - half));
    let r = entry + 0.5;
    let mut recess = arc(top, r, 0.0, PI);
    recess.extend(arc(c, r, PI, 2.0 * PI));
    (poly(&recess, true), poly(&key, true))
}

/// The pictures beside the title: a straight bit and a V-bit, or a collet seen from its face.
fn icon(d: &mut ProjectData, kind: Icon, c: [f64; 2], left: bool, o: OperationId) {
    let mut lines: Vec<(Vec<[f64; 2]>, bool)> = Vec::new();
    match kind {
        Icon::Collet => {
            for k in 0..8 {
                let a = PI / 8.0 + PI / 4.0 * f64::from(k);
                let ray = |r: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
                lines.push((vec![ray(4.0), ray(8.2)], false));
            }
            for r in [4.0, 10.0] {
                add(d, "Collet", shapes::new_circle(c, r, None), &[o]);
            }
        }
        Icon::Bits if left => {
            lines.push((
                [(-3.5, -11.0), (3.5, -11.0), (3.5, 11.0), (-3.5, 11.0)]
                    .map(|(x, y)| at(c, x, y))
                    .to_vec(),
                true,
            ));
            for y in [-11.0, -5.5, 0.0] {
                lines.push((vec![at(c, -3.5, y), at(c, 3.5, y + 5.0)], false));
            }
        }
        Icon::Bits => {
            lines.push((
                [
                    (0.0, -11.0),
                    (7.0, -2.0),
                    (7.0, 1.0),
                    (3.0, 3.5),
                    (3.0, 11.0),
                    (-3.0, 11.0),
                    (-3.0, 3.5),
                    (-7.0, 1.0),
                    (-7.0, -2.0),
                ]
                .map(|(x, y)| at(c, x, y))
                .to_vec(),
                true,
            ));
            lines.push((vec![at(c, 0.0, -11.0), at(c, 0.0, 1.5)], false));
        }
    }
    for (pts, closed) in lines {
        add(d, "Picture", poly(&pts, closed), &[o]);
    }
}

/// Draws the rack and its operations into a new project with the starter tools.
pub fn build(d: &mut ProjectData, rack: &Rack) -> Result<(), String> {
    check(rack)?;
    const LARGE: &str = "6 mm flat end mill";
    const SMALL: &str = "1/8″ flat end mill";
    const VBIT: &str = "60° V-bit (1/4″)";
    (d.stock.w, d.stock.h, d.stock.t) = (268.0, 198.0, THICK);
    d.notes = rack.notes.into();

    let groove = op(d, "Groove for the shelf", OpKind::Pocket, GROOVE, LARGE);
    let recess = op(d, "Screw head recess", OpKind::Pocket, 10.0, LARGE);
    let slot = op(d, "Hanging slots", OpKind::Pocket, THICK, SMALL);
    let bore = op(d, "Tool holes", OpKind::Bore, HOLE_DEPTH, SMALL);
    let screws = op(d, "Screw holes", OpKind::Bore, THICK, SMALL);
    // the 1/8″ holes leave the cutter a circle of 0.2 mm: at the usual 3° that is hundreds of turns
    for id in [bore, screws] {
        let o = d.ops.iter_mut().find(|o| o.id == id).expect("just added");
        o.p.helix_a = Some(10.0);
    }
    let rims = op(d, "Hole rims", OpKind::Chamfer, RIM, VBIT);
    d.ops.last_mut().expect("just added").p.side = Some("inside".into());
    let letters = op(d, "Lettering", OpKind::VCarve, 3.0, VBIT);
    let picture = op(d, "Pictures", OpKind::Online, 0.9, VBIT);
    // run on the outline before it is cut out, the V-bit leaves a bevel on the part
    let bevel = op(d, "Bevelled edges", OpKind::Online, 2.0, VBIT);
    let out = op(d, "Cut out", OpKind::Outside, THICK, LARGE);
    d.ops.last_mut().expect("just added").p.tabs = true;
    d.act = Some(bore);

    add(d, "Shelf", shelf_outline(), &[bevel, out]);
    add(d, "Back board", back_outline(), &[bevel, out]);
    // the groove runs out past the board, so the round corners the cutter leaves are in the waste
    let past = 3.5;
    let strip = shapes::new_rect(
        at(BACK_AT, -past, -past),
        at(BACK_AT, WIDTH + past, THICK + 0.15),
        0.0,
        None,
    );
    add(d, "Shelf groove", strip, &[groove]);
    for x in [28.0, WIDTH / 2.0, WIDTH - 28.0] {
        let hole = shapes::new_circle(at(BACK_AT, x, THICK / 2.0), 2.25, None);
        add(d, "Screw hole", hole, &[screws]);
    }
    for x in [18.0, WIDTH - 18.0] {
        let (wide, key) = hanger(at(BACK_AT, x, 60.0));
        add(d, "Recess", wide, &[recess]);
        add(d, "Hanging slot", key, &[slot]);
    }
    let middle = 76.0;
    let title = at(BACK_AT, WIDTH / 2.0, middle);
    text(d, rack.title, 11.5, Align::Center, title, letters);
    for left in [true, false] {
        let x = if left { 54.0 } else { WIDTH - 54.0 };
        icon(d, rack.icon, at(BACK_AT, x, middle), left, picture);
    }

    for row in rack.rows {
        for (i, g) in row.groups.iter().enumerate() {
            let (x, pitch) = columns(row, i);
            let hole = shapes::new_circle(at(SHELF_AT, x, row.y), g.hole / 2.0, None);
            let id = add(d, &format!("{} hole", g.label), hole, &[bore, rims]);
            if g.count > 1 {
                let grid = GridArray {
                    cols: g.count,
                    sx: pitch,
                    centres: true,
                    ..GridArray::default()
                };
                arrays::create_for(d, &std::iter::once(id).collect(), grid);
            }
            let label = at(SHELF_AT, x - LABEL, row.y);
            text(d, g.label, 5.0, Align::Left, label, letters);
            for (k, size) in g.sizes.iter().enumerate() {
                let p = at(SHELF_AT, x + k as f64 * pitch, row.y - g.body / 2.0 - 5.25);
                text(d, size, 4.0, Align::Center, p, letters);
            }
        }
    }
    ids::normalize(d);
    Ok(())
}

const BIT_NOTES: &str = "ROUTER BIT HOLDER\n\
A rack for 29 router bits, 244 mm wide, cut from one 18 mm board. It stands on the bench, or hangs on two screws on a tool wall.\n\
\n\
What is on the stock\n\
- The shelf: holes 14 mm deep, with a bevelled rim, for 1/8″ (12), 6 mm (5), 1/4″ (5), 8 mm (4) and 1/2″ (3) shanks. The holes are about 0.25 mm wider than the shanks. The spacing leaves room for cutters of about 13, 15, 15, 20 and 26 mm.\n\
- The back board: a groove the shelf fits into, three screw holes, two hanging slots and the title.\n\
\n\
Make it yours\n\
- Number of holes: click the first hole of a size (the left one) and choose Modify > Array and copy. Change Columns, and Pitch X so the row still fits, then press Update.\n\
- Diameter: change the size of that first hole; the others follow. Bore a test hole first: wood and a worn cutter change the fit.\n\
- Lettering: select a label and press Edit text (Inter SemiBold).\n\
\n\
Operations\n\
1-2. Pocket, 6 mm end mill: the groove for the shelf and the recesses for the heads of the wall screws.\n\
3-5. Pocket and Bore, 1/8″ end mill: the hanging slots, the holes for the bits and the screw holes.\n\
6-9. 60° V-bit: the rims of the holes, the lettering, the pictures, and a line along both outlines that leaves a bevelled edge.\n\
10. Profile (outside), 6 mm end mill: cuts both parts out, leaving 4 small holding tabs on each.\n\
\n\
Assembly\n\
- Countersink the three screw holes from behind. Glue the shelf into the groove, its underside level with the foot of the back board, and drive in three 4 x 25 mm screws.\n\
- On a wall, put two 4 mm screws with heads up to 9 mm wide 208 mm apart, sticking out about 11 mm.\n\
\n\
Before cutting for real\n\
- The groove is made for an 18 mm board with 0.15 mm of play: measure yours and change the groove to match.\n\
- The 1/8″ end mill goes 14 mm deep in the bit holes, and to the bottom of the board in the slots and the screw holes, which the pockets have already lowered by 10 and 6 mm. Set its cutting length in the tool library so the program can check it.\n\
- Measure the stock and enter its thickness in Job setup. Z0 is on the bed under it, so every depth counts from that thickness.\n\
- Set X0 Y0 at the lower-left corner and Z0 on the bed, clamp the board at its left and right ends, and tick \"Air cut\" in each operation for a first run.";
const COLLET_NOTES: &str = "COLLET HOLDER\n\
A rack for 19 ER collets, 244 mm wide, cut from one 18 mm board. It stands on the bench, or hangs on two screws on a tool wall.\n\
\n\
What is on the stock\n\
- The shelf: 9 holes of 9.5 mm for ER11 and 10 of 13 mm for ER16 collets, 14 mm deep, each with the size it is for (mm, and 1/8″ and 1/4″).\n\
- A collet stands with its narrow end down. The hole is narrower than the collet, so the taper rests on the rim and about half of the collet stays above the shelf to pick it up by.\n\
- The back board: a groove the shelf fits into, three screw holes, two hanging slots and the title.\n\
\n\
Make it yours\n\
- Number of holes: click the first hole of a size (the left one) and choose Modify > Array and copy. Change Columns, and Pitch X so the row still fits, then press Update.\n\
- Another collet: change the size of that first hole; the others follow. About 16 mm suits ER20 and 20 mm ER25, with fewer holes further apart (at least 23 and 28 mm).\n\
- Sizes: the labels are separate texts. Select one and press Edit text (Inter SemiBold), or delete it.\n\
\n\
Operations\n\
1-2. Pocket, 6 mm end mill: the groove for the shelf and the recesses for the heads of the wall screws.\n\
3-5. Pocket and Bore, 1/8″ end mill: the hanging slots, the holes for the collets and the screw holes.\n\
6-9. 60° V-bit: the rims of the holes, the lettering, the pictures, and a line along both outlines that leaves a bevelled edge.\n\
10. Profile (outside), 6 mm end mill: cuts both parts out, leaving 4 small holding tabs on each.\n\
\n\
Assembly\n\
- Countersink the three screw holes from behind. Glue the shelf into the groove, its underside level with the foot of the back board, and drive in three 4 x 25 mm screws.\n\
- On a wall, put two 4 mm screws with heads up to 9 mm wide 208 mm apart, sticking out about 11 mm.\n\
\n\
Before cutting for real\n\
- The groove is made for an 18 mm board with 0.15 mm of play: measure yours and change the groove to match.\n\
- The 1/8″ end mill goes 14 mm deep in the collet holes, and to the bottom of the board in the slots and the screw holes, which the pockets have already lowered by 10 and 6 mm. Set its cutting length in the tool library so the program can check it.\n\
- Measure the stock and enter its thickness in Job setup. Z0 is on the bed under it, so every depth counts from that thickness.\n\
- Set X0 Y0 at the lower-left corner and Z0 on the bed, clamp the board at its left and right ends, and tick \"Air cut\" in each operation for a first run.";
