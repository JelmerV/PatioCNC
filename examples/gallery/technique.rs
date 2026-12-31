//! One technique each: V-carving, stroke carving, inlay, 3D relief and photo V-carve.
use super::draw::*;
use patiocnc_core::curve::Contour;
use patiocnc_core::flute::{Curve, Flute, Profile};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{LoopData, ProjectFile, Relief, Stock};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::shapes::{
    self,
    linked::{self, Feature},
};
use patiocnc_core::sheets::{plug_stock, PlugPlace};
use std::f64::consts::{FRAC_PI_2, PI};

/// A leaf from its root to its tip: two curves, widest nearer the root.
fn leaf(a: Pt, b: Pt) -> LoopData {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let q = |s: f64, o: f64| [a[0] + s * dx - o * dy, a[1] + s * dy + o * dx];
    let c = Contour::new(a)
        .cubic(q(0.2, 0.27), q(0.65, 0.22), b)
        .cubic(q(0.65, -0.22), q(0.2, -0.27), a)
        .close()
        .expect("a leaf is closed");
    let mut l = LoopData::default();
    l.set_native(c, None).expect("a closed curve is a shape");
    l
}

fn tapered(inl: f64, out: f64) -> Option<Flute> {
    Some(Flute {
        profile: Profile::Taper {
            inl,
            out,
            curve: Curve::Smooth,
        },
        ..Flute::default()
    })
}

/// A house number in a wreath: large numerals with a flat floor, small letters and leaves that end in a point.
pub fn house_sign() -> ProjectFile {
    let mut s = Sheet::new(290.0, 190.0, 18.0, "darkwood", "hardwood");
    let number = s.op("House number", OpKind::VCarve, 3.5, VBIT);
    let small = s.op("Street name and leaves", OpKind::VCarve, 3.0, VBIT);
    let stem = s.op("Stems", OpKind::Flute, 1.4, VBIT);
    let border = s.op("Border", OpKind::Online, 1.0, VBIT);
    let out = s.op("Cut out", OpKind::Outside, 18.0, FLAT_6);
    let flat = s.tool(FLAT_3);
    s.set(number, |p| {
        p.flat = Some(3.5);
        p.tool2 = Some(flat);
    });
    s.set(stem, |p| p.flute = tapered(8.0, 30.0));

    // a plate with hollow corners
    let (x0, y0, x1, y1, r) = (10.0, 10.0, 280.0, 180.0, 18.0);
    let mut plate = arc([x0, y0], r, FRAC_PI_2, 0.0);
    plate.extend(arc([x1, y0], r, PI, FRAC_PI_2));
    plate.extend(arc([x1, y1], r, -FRAC_PI_2, -PI));
    plate.extend(arc([x0, y1], r, 0.0, -FRAC_PI_2));
    let plate = s.add("Plate", poly(&plate), &[out]);
    s.inset(plate, 7.0, &[border]);

    let c = [145.0, 106.0];
    s.text("24", 56.0, 1.0, [c[0], c[1] - 28.0], number);
    s.text("MAPLE LANE", 11.0, 2.2, [c[0], 29.0], small);
    // a sprig on each side, its leaves in pairs along the stem
    for side in [-1.0, 1.0] {
        let on = |r: f64, deg: f64| {
            let a = deg.to_radians();
            [c[0] + side * r * a.cos(), c[1] + r * a.sin()]
        };
        let along: Vec<Pt> = (0..=48)
            .map(|i| on(70.0, -58.0 + f64::from(i) * 2.0))
            .collect();
        let l = patiocnc_core::shapes::new_poly(&along, false, None).expect("a stem");
        s.add("Stem", l, &[stem]);
        for i in 0..6 {
            let at = -46.0 + 16.0 * f64::from(i);
            let long = 1.0 - 0.07 * f64::from(i);
            for (r, lean) in [(70.0 + 15.0 * long, 11.0), (70.0 - 13.0 * long, 15.0)] {
                let root = on(70.0 + if r > 70.0 { 1.8 } else { -1.8 }, at);
                s.add("Leaf", leaf(root, on(r, at + lean * long)), &[small]);
            }
        }
        s.add("Leaf", leaf(on(70.0, 40.0), on(70.0, 53.0)), &[small]);
    }
    s.done(
        "House sign",
        "HOUSE SIGN\nA house number in a wreath, on a plate of 270 x 170 mm from an 18 mm board. Change the number and the street, and it is yours.\n\
\n\
Operations\n\
1. V-carve with a flat floor: the number. The 1/8″ end mill clears the wide strokes 3.5 mm deep, and the 60° V-bit cuts the sloped walls and the sharp corners.\n\
2. V-carve: the street name and the leaves. The V-bit goes deeper where a shape is wider, so every leaf runs out to a point.\n\
3. Stroke carving: the stems, which start thin and run out to nothing.\n\
4. On the line: a fine border, 7 mm inside the edge. It is a linked offset and follows the plate.\n\
5. Profile (outside): cuts the plate out and leaves 4 small holding tabs.\n\
\n\
Make it yours\n\
- Select the number or the street name and press Edit text (Inter SemiBold; pick another font if it is not on your computer).\n\
- Paint the carving before you sand the face, and only the carving keeps its colour. Outdoors, use a durable wood such as oak or larch and an exterior finish.",
    )
}

/// Half a sun with its rays: grooves that come in from nothing and get wider and deeper outwards.
pub fn sunburst_panel() -> ProjectFile {
    let mut s = Sheet::new(290.0, 190.0, 12.0, "wood", "hardwood");
    let rays = s.op("Rays", OpKind::Flute, 3.0, BALL_6);
    let sun = s.op("Sun and horizon", OpKind::Flute, 2.0, BALL_6);
    let out = s.op("Cut out", OpKind::Outside, 12.0, FLAT_6);
    s.set(rays, |p| p.flute = tapered(70.0, 5.0));
    s.set(sun, |p| {
        p.flute = Some(Flute {
            profile: Profile::Constant,
            ..Flute::default()
        });
    });
    s.add("Panel", rect([10.0, 10.0], [270.0, 170.0], 6.0), &[out]);
    let (c, x, y) = ([145.0, 24.0], 121.0, 142.0);
    let rim = arc(c, 34.0, PI, 0.0);
    let rim = patiocnc_core::shapes::new_poly(&rim, false, None).expect("half a circle");
    s.add("Sun", rim, &[sun]);
    s.add("Horizon", line([c[0] - x, c[1]], [c[0] + x, c[1]]), &[sun]);
    // every second ray starts further out, where there is room for it
    for k in 1..32 {
        let a = PI * f64::from(k) / 32.0;
        let (cos, sin) = (a.cos(), a.sin());
        let from = if k % 2 == 0 { 44.0 } else { 70.0 };
        let to = (x / cos.abs().max(1e-9)).min(y / sin);
        let at = |r: f64| [c[0] + r * cos, c[1] + r * sin];
        s.add("Ray", line(at(from), at(to)), &[rays]);
    }
    s.done(
        "Sunburst panel",
        "SUNBURST PANEL\nHalf a sun with 31 rays, carved in a panel of 270 x 170 mm from a 12 mm board. For a wall, a cabinet door or the lid of a box.\n\
\n\
Operations\n\
1. Stroke carving: the 6 mm ball nose follows one line for each ray. It starts at the surface and goes down to 3 mm over 70 mm, so the groove grows from nothing to its full width.\n\
2. Stroke carving: the rim of the sun and the horizon, 2 mm deep all along.\n\
3. Profile (outside): cuts the panel out and leaves 4 small holding tabs.\n\
\n\
Make it yours\n\
- The drawing is only 32 straight lines and half a circle: move them, or draw your own.\n\
- Open Rays and change In, Out and Depth to change the shape of all the rays at once. Under Advanced options a pattern makes them wave.\n\
- Straight-grained walnut, cherry or oak shows the light in the grooves best.",
    )
}

/// A round coaster with a compass star of another wood in it.
pub fn inlay_coaster() -> ProjectFile {
    let mut s = Sheet::new(116.0, 116.0, 9.0, "darkwood", "hardwood");
    let c = [58.0, 58.0];
    let star: Vec<Pt> = (0..16)
        .map(|k| {
            let r = [39.0, 12.5, 27.0, 12.5][k % 4];
            let a = FRAC_PI_2 + PI / 8.0 * k as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect();
    let star = s.add("Star", poly(&star), &[]);
    let sel = std::iter::once(star).collect();
    linked::add_inlay(&mut s.d, &sel, None).expect("the star is closed");
    let (pocket, plug): (OperationId, OperationId) = (s.d.ops[0].id, s.d.ops[1].id);
    let (vbit, flat) = (s.tool(VBIT), s.tool(FLAT_3));
    for (id, name) in [
        (pocket, "Pocket for the star"),
        (plug, "The star, from light wood"),
    ] {
        s.d.ops.iter_mut().find(|o| o.id == id).expect("made").name = name.into();
        s.set(id, |p| {
            p.depth = 3.0;
            p.tool.clone_from(&vbit);
            p.tool2 = Some(flat.clone());
        });
    }
    let board = Stock {
        w: 100.0,
        h: 100.0,
        t: 6.0,
        mat: "wood".into(),
        ..plug_stock(&s.d.stock)
    };
    let center_mm = [board.w / 2.0, board.h / 2.0];
    shapes::put_plug_on_sheet(&mut s.d, pocket, plug, &PlugPlace::New(board))
        .expect("there is room");
    let feature = Feature::InlayPlug {
        pocket,
        plug,
        sources: vec![star],
        center_mm,
        turn_deg: None,
    };
    let group = s.d.groups[0].id;
    linked::put(&mut s.d, Some(group), feature, None).expect("the sheet holds it");
    let out = s.op("Cut out", OpKind::Outside, 9.0, FLAT_3);
    let edge = s.chamfer("Edge of the coaster", 1.2, "outside");
    s.add("Coaster", circle(c, 48.0), &[out, edge]);
    s.done(
        "Inlay coaster",
        "INLAY COASTER\nA round coaster of 96 mm in dark wood with a compass star of light wood in it: the smallest project to learn V-carved inlay with.\n\
\n\
Operations\n\
1. Inlay pocket: the star, 3 mm deep. The 1/8″ end mill clears the middle and the 60° V-bit cuts the sloped walls right into the points.\n\
2. Inlay plug: the same star mirrored, from its own 6 mm blank of light wood. Export writes a second file for it.\n\
3. Profile (outside): cuts the coaster out and leaves 4 small holding tabs.\n\
4. Chamfer, 60° V-bit: breaks the edge.\n\
\n\
Assembly\n\
1. In Export G-code, choose One file per operation: the star goes in before the coaster is cut out.\n\
2. Run the file of operation 1 and leave the board clamped. Cut the plug from its blank.\n\
3. Turn the plug over and try it: it stops when its sloped walls bind, with room for glue under it. Glue it in, tap it home and let it dry. Its back stands proud on purpose: plane or sand it flush.\n\
4. Measure the sanded board. If it is thinner now, enter its thickness in Job setup and export operations 3 and 4 again. Run their files, with Z0 on the bed as before.\n\
\n\
Make it yours\n\
- The plug is linked to the star: change the star, or put your own closed shape in its place, and the plug follows.\n\
- Any two woods of different colours work. Finish with something that stands up to water.",
    )
}

/// A real landscape as a 3D relief (`scripts/crater-lake-data.py` made the height map).
pub fn landscape_relief() -> ProjectFile {
    let mut s = Sheet::new(180.0, 180.0, 22.0, "wood", "hardwood");
    let carve = s.op("Landscape", OpKind::Relief, 14.3, BALL_3);
    let out = s.op("Cut out", OpKind::Outside, 22.0, FLAT_6);
    let rough = s.tool(FLAT_6);
    s.set(carve, |p| {
        p.d_man = true;
        p.tool2 = Some(rough);
        p.pass_depth = Some(3.0);
        p.f_so = Some(20.0);
    });
    let n = 256;
    s.d.relief = Some(Relief {
        name: "Crater Lake".into(),
        nx: n,
        ny: n,
        res: 160.0 / n as f64,
        zmax: 14.3,
        hm: b64(include_bytes!("../projects/crater-lake.hm")).into(),
        x: 10.0,
        y: 10.0,
        scale: 1.0,
        edge: true,
    });
    s.add("Block", rect([10.0, 10.0], [160.0, 160.0], 0.0), &[out]);
    s.done(
        "Landscape relief",
        "LANDSCAPE RELIEF\nCrater Lake in Oregon, 12.8 x 12.8 km, carved in a block of 160 x 160 mm: 1 : 80 000, with the heights 1.5 times larger. North is at the top.\n\
\n\
Operations\n\
1. 3D relief: the 6 mm end mill takes most of the wood away in layers of 3 mm, then the 1/8″ ball nose follows the ground line by line.\n\
2. Profile (outside): cuts the block out and leaves 4 holding tabs.\n\
\n\
The lake\n\
- The lake lies 3 mm lower than its real surface, to be filled with blue resin. Level the block, pour in two thin layers and let it cure. The depth is the same everywhere: it is not the shape of the lake's bed.\n\
\n\
Make it yours\n\
- Carve your own mountain: File > Import 3D model takes an STL or OBJ file of any landscape.\n\
- No model? Generate > Relief from shapes makes a relief from closed shapes that you draw.\n\
- A smaller Stepover in the finishing step gives a smoother surface and takes longer.\n\
- The 1/8″ ball nose needs 20 mm of cutting length, and the 6 mm end mill 22 mm: the block is 22 mm thick.\n\
\n\
Elevation: U.S. Geological Survey, 3D Elevation Program (public domain).",
    )
}

/// A photo portrait: Photo V-carve of a detail of a photograph of Michelangelo's David. The tone map (examples/projects/portrait-photo.hm,
/// 400 x 600 cells of 16-bit tones, row by row from the bottom, light = high) is the photograph as it is; the wall behind the statue is
/// etched as a darker tone.
pub fn photo_portrait() -> ProjectFile {
    let mut s = Sheet::new(110.0, 155.0, 12.0, "wood", "hardwood");
    let (nx, ny, res) = (400, 600, 0.2335);
    s.d.relief = Some(Relief {
        name: "David".into(),
        nx,
        ny,
        res,
        zmax: 1.0,
        hm: b64(include_bytes!("../projects/portrait-photo.hm")).into(),
        x: (s.d.stock.w - nx as f64 * res) / 2.0,
        y: (s.d.stock.h - ny as f64 * res) / 2.0,
        scale: 1.0,
        edge: true,
    });
    s.op("Portrait", OpKind::Photo, 1.5, ENGRAVER);
    s.done(
        "Photo portrait",
        "PHOTO PORTRAIT\nThe head of Michelangelo's David (1501-04) etched into a flat board with a V-bit, 93 x 140 mm, in the manner of Photo V-Carve: parallel lines that are wider and deeper where the picture is darker, so the eye sees the shading of the marble.\n\
\n\
The picture is a detail of a photograph of the statue by Jörg Bittner Unna (Wikimedia Commons, CC BY 3.0, https://creativecommons.org/licenses/by/3.0), brought in with File > Import picture, V-carve as photo. The picture is used as it is, with the dialog's default settings: the wall behind the statue is etched too, as a darker tone. Pictures with a clear subject and good contrast work best; Lighten background makes a plain backdrop lighter or not etched at all.\n\
\n\
Operation\n\
1. Photo V-carve: the 30° engraving bit etches lines 0.8 mm apart along X, up to 1.5 mm deep where the picture is black and not at all where it is white.\n\
\n\
Make it yours\n\
- Use a pale, fine-grained wood (maple, birch or poplar): the lines show best as dark on light.\n\
- Check the Estimated time: closer lines (a smaller Spacing) or a shallower Depth make a finer or a faster picture.",
    )
}
