//! Native curves CV4b, end to end: a DXF of lines, arcs and two circles drawn as polylines of half-circle bulges, and an
//! SVG of a cubic and a circle, are imported with their curves kept (through `imports`, the app's importer registry), placed
//! with the import command, edited with the curve tools' commands (nodes moved, a handle moved), saved and opened again,
//! and cut by a Profile, a Pocket and a V-carve. A `circle` element (as a DXF `CIRCLE`) becomes the exact circle with
//! curves kept (CV4b; before, it stayed the app's drawn circle), so the Pocket cuts a native circle beside a curve shape.
//! Each cut is read from the final GRBL text by the independent reader of `curve_vcarve` (a disc of the cutter's radius at
//! the stock top for every cutting move, lines sampled every 0.1 mm) and measured against the drawing as edited, computed here from its own formulas,
//! never from the generator's geometry: gouge (how far a cut reaches past the drawing) and excess (how far a wall point is
//! from the nearest cut) stay within the default job accuracy, 0.02 mm, in mm and inch, arcs off and on.
use crate::curve_vcarve::{decode_sampled, Disc, Grid, Pt, DIA, SHARP, VBIT};
use patiocnc_core::commands::{self, curves};
use patiocnc_core::curve::{Contour, Handle, Seg};
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::imports::{self, Options};
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::{generate, machines, persistence, post, shapes, Units};
use std::collections::BTreeSet;

/// A slot of two LINEs and two ARCs (centres (30, 50) and (70, 50), radius 15), and circles of radius 12 and 9 about
/// (150, 40), each a closed LWPOLYLINE of two half circles (bulge 1), in mm.
const DXF: &str =
    "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\n0\n10\n30\n20\n35\n11\n70\n21\n35\n\
0\nARC\n8\n0\n10\n70\n20\n50\n40\n15\n50\n-90\n51\n90\n\
0\nLINE\n8\n0\n10\n70\n20\n65\n11\n30\n21\n65\n\
0\nARC\n8\n0\n10\n30\n20\n50\n40\n15\n50\n90\n51\n270\n\
0\nLWPOLYLINE\n8\n0\n90\n2\n70\n1\n10\n162\n20\n40\n42\n1\n10\n138\n20\n40\n42\n1\n\
0\nLWPOLYLINE\n8\n0\n90\n2\n70\n1\n10\n159\n20\n40\n42\n1\n10\n141\n20\n40\n42\n1\n\
0\nENDSEC\n0\nEOF\n";

/// A cubic from (10, 60) to (90, 60) closed by three lines, and a circle of radius 6 at (50, 10), on a 100 mm page (the
/// importer turns y up: y = 100 - y_svg). Placed 100 mm right and 50 mm up, inside the 200 × 150 mm stock.
const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
    <path d="M 10 60 C 40 0 60 120 90 60 L 90 20 L 10 20 Z"/><circle cx="50" cy="10" r="6"/></svg>"#;
const SVG_AT: Pt = [100.0, 50.0];

/// The handle the edit moves (the cubic's first, at (40, 100) once placed less the offset) and where it goes.
const HANDLE_FROM: Pt = [40.0, 100.0];
const HANDLE_TO: Pt = [35.0, 95.0];

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

/// Within 0.001 mm: the SVG reader maps f32 numbers.
fn close(a: Pt, b: Pt) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3
}

fn seg_dist(q: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (q[0] - a[0] - dx * t).hypot(q[1] - a[1] - dy * t)
}

fn bez(p: &[Pt; 4], t: f64) -> Pt {
    let u = 1.0 - t;
    let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        a * p[0][0] + b * p[1][0] + c * p[2][0] + e * p[3][0],
        a * p[0][1] + b * p[1][1] + c * p[2][1] + e * p[3][1],
    ]
}

fn circle_wall(c: Pt, r: f64) -> Vec<Pt> {
    let n = (std::f64::consts::TAU * r / 0.02) as usize;
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// What may be cut: its signed distance (negative inside) and the wall points that must be reached.
struct Allowed {
    signed: Box<dyn Fn(Pt) -> f64>,
    wall: Vec<Pt>,
}

/// Outside the slot from (30, 50) to (80, 50), radius 15: the slot after its right end moved 10 mm right.
fn outside_slot() -> Allowed {
    let (a, b, r) = ([30.0, 50.0], [80.0, 50.0], 15.0);
    let mut wall = Vec::new();
    for (c, a0) in [(b, -90.0_f64), (a, 90.0)] {
        let n = (std::f64::consts::PI * r / 0.02) as usize;
        wall.extend((0..n).map(|i| {
            let t = (a0 + 180.0 * i as f64 / n as f64).to_radians();
            [c[0] + r * t.cos(), c[1] + r * t.sin()]
        }));
    }
    for y in [35.0, 65.0] {
        wall.extend((0..=2500).map(|i| [30.0 + 0.02 * i as f64, y]));
    }
    Allowed {
        signed: Box::new(move |q| r - seg_dist(q, a, b)),
        wall,
    }
}

/// Inside the edited SVG shape (the cubic with its handle moved, closed by lines through (90, 80) and (10, 80)) or inside
/// its circle, both placed at `SVG_AT`. The pocket's wall is the middle of the cubic (t 0.15–0.85: a 6 mm cutter cannot
/// reach the acute corners at its ends) and the whole circle.
fn inside_svg() -> Allowed {
    let p = [[10.0, 40.0], HANDLE_TO, [60.0, -20.0], [90.0, 40.0]].map(|q| add(q, SVG_AT));
    let n = 50_000;
    let curve: Vec<Pt> = (0..=n).map(|i| bez(&p, i as f64 / n as f64)).collect();
    let grid = Grid::new(curve, 0.5);
    let (tr, tl) = (add([90.0, 80.0], SVG_AT), add([10.0, 80.0], SVG_AT));
    let (c, rc) = (add([50.0, 90.0], SVG_AT), 6.0);
    let shape = move |q: Pt| {
        // only distances under 7 mm matter (no cutter reaches farther): beyond that, 7
        let mut near = 7.0_f64;
        grid.around(q, 14, |s| near = near.min((s[0] - q[0]).hypot(s[1] - q[1])));
        let d = near
            .min(seg_dist(q, p[3], tr))
            .min(seg_dist(q, tr, tl))
            .min(seg_dist(q, tl, p[0]));
        // the cubic's x rises with t: inside is between its x range, below the top and above the curve
        let inside = q[0] > p[0][0] && q[0] < p[3][0] && q[1] < tr[1] && {
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..60 {
                let m = (lo + hi) / 2.0;
                if bez(&p, m)[0] < q[0] {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            q[1] > bez(&p, lo)[1]
        };
        if inside {
            -d
        } else {
            d
        }
    };
    let mut wall: Vec<Pt> = (150..=850).map(|i| bez(&p, i as f64 / 1000.0)).collect();
    wall.extend(circle_wall(c, rc));
    Allowed {
        signed: Box::new(move |q| shape(q).min((q[0] - c[0]).hypot(q[1] - c[1]) - rc)),
        wall,
    }
}

/// Inside the ring between the circles of radius 12 and 9 about (150, 40).
fn inside_ring() -> Allowed {
    let c = [150.0, 40.0];
    let mut wall = circle_wall(c, 12.0);
    wall.extend(circle_wall(c, 9.0));
    Allowed {
        signed: Box::new(move |q| ((q[0] - c[0]).hypot(q[1] - c[1]) - 10.5).abs() - 1.5),
        wall,
    }
}

/// Imports a drawing as the app does, as a group, and takes the group apart: the curve tools edit loose shapes.
fn place(doc: &mut Document, imp: patiocnc_core::svg::Imported, name: &str, at: [f64; 2]) {
    let group = commands::groups::import(doc, imp, name, at).expect("placed");
    commands::groups::ungroup(doc, &group.value.selection).expect("loose again");
    assert!(doc.data().instances.is_empty());
}

/// The DXF and the SVG imported as the app imports them, curves kept, placed by the import command (the DXF where
/// drawn, the SVG at `SVG_AT`) and edited with the curve tools' commands: the slot's right end moved 10 mm right (its arc
/// keeps its bulge) and the cubic's first handle moved. The ids of the slot, the SVG's two shapes and the two circles.
fn design() -> (Document, ObjectId, [ObjectId; 2], [ObjectId; 2]) {
    let keep = Options { keep_curves: true };
    let mut doc = Document::new(shapes::blank_project(), String::new());
    for (name, bytes, at) in [
        ("design.dxf", DXF.as_bytes(), [0.0, 0.0]),
        ("design.svg", SVG.as_bytes(), SVG_AT),
    ] {
        let imp = imports::decode_with(imports::FORMATS, name, bytes.to_vec(), &keep)
            .and_then(imports::drawing)
            .expect("imports");
        // every shape a curve, the SVG's circle element the exact circle
        assert!(imp.loops.iter().all(|l| l.is_native()), "{name}");
        place(&mut doc, imp, name, at);
    }
    let loops = doc.data().loops.clone();
    assert_eq!(loops.len(), 5);
    let native = |i: usize| loops[i].native().is_some();
    let contour = |i: usize| loops[i].native().expect("a curve").contour().clone();
    // the DXF: the slot (two lines, two arcs) and the two circles (arcs only), by their size
    let span = |c: &Contour| {
        let xs = (0..c.node_count()).filter_map(|n| c.node(n)).map(|p| p[0]);
        xs.clone().fold(f64::MIN, f64::max) - xs.fold(f64::MAX, f64::min)
    };
    let slot = (0..3)
        .find(|&i| {
            contour(i)
                .segs
                .iter()
                .any(|s| matches!(s, Seg::Line { .. }))
        })
        .expect("the slot");
    let mut circles: Vec<usize> = (0..3).filter(|&i| i != slot).collect();
    circles.sort_by(|&a, &b| span(&contour(b)).total_cmp(&span(&contour(a))));
    assert!(contour(slot)
        .segs
        .iter()
        .any(|s| matches!(s, Seg::Arc { .. })));
    assert!(circles
        .iter()
        .all(|&i| contour(i).segs.iter().all(|s| matches!(s, Seg::Arc { .. }))));
    let (svg_shape, svg_circle) = if shapes::is_circle(&loops[4]) {
        (3, 4)
    } else {
        (4, 3)
    };
    assert!(
        native(svg_circle) && contour(svg_circle).circle().is_some(),
        "the circle element is the exact circle"
    );
    // the slot's right end, both nodes, 10 mm right: lines and the arc keep their kinds
    let c = contour(slot);
    let right: BTreeSet<usize> = (0..c.node_count())
        .filter(|&n| c.node(n).is_some_and(|p| p[0] > 69.0))
        .collect();
    assert_eq!(right.len(), 2);
    let moved = c.with_nodes_moved(&right, [10.0, 0.0]).expect("moves");
    curves::set_contour(&mut doc, loops[slot].id, moved, false).expect("edits");
    // the cubic's handle at (40, 100)
    let c = contour(svg_shape);
    let from = add(HANDLE_FROM, SVG_AT);
    let (i, h) = c
        .segs
        .iter()
        .enumerate()
        .find_map(|(i, s)| match s {
            Seg::Cubic { c1, .. } if close(*c1, from) => Some((i, Handle::Start)),
            Seg::Cubic { c2, .. } if close(*c2, from) => Some((i, Handle::End)),
            _ => None,
        })
        .expect("the handle");
    let edited = c.with_handle(i, h, add(HANDLE_TO, SVG_AT)).expect("moves");
    curves::set_contour(&mut doc, loops[svg_shape].id, edited, false).expect("edits");
    let ids = |i: usize| loops[i].id;
    (
        doc,
        ids(slot),
        [ids(svg_shape), ids(svg_circle)],
        [ids(circles[0]), ids(circles[1])],
    )
}

/// The project saved as a file and opened again: the curves still curves.
fn reopened(d: &ProjectData) -> ProjectData {
    let file = patiocnc_core::model::ProjectFile {
        data: d.clone(),
        ..shapes::blank_project()
    };
    let text = persistence::to_wire(&file, "design").expect("saves");
    let (back, _) = persistence::load_project_with_report(&text).expect("opens");
    let curves = |d: &ProjectData| d.loops.iter().filter(|l| l.is_native()).count();
    assert_eq!(curves(&back.data), 5);
    assert_eq!(curves(&back.data), curves(d));
    back.data
}

/// A V-bit of 90°, sharp, named as the reader expects.
fn with_vbit(d: &mut ProjectData) -> String {
    if d.tools.iter().any(|t| t.id == "vbit-90") {
        return "vbit-90".into();
    }
    let mut vbit = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .expect("a flat tool")
        .clone();
    vbit.id = "vbit-90".into();
    vbit.name = VBIT.into();
    vbit.shape = "vbit".into();
    vbit.angle = SHARP.angle;
    vbit.dia = DIA;
    vbit.tip = SHARP.tip;
    vbit.pd = 10.0;
    d.tools.push(vbit);
    "vbit-90".into()
}

/// `d` with an operation of `kind` added for `ids`, 3 mm deep in one pass with the 6 mm end mill (a V-carve: the V-bit, as
/// deep as the stroke needs).
fn with_operation(d: &ProjectData, ids: &[ObjectId], kind: OpKind) -> ProjectData {
    let mut doc = Document::new(
        patiocnc_core::model::ProjectFile {
            data: d.clone(),
            ..shapes::blank_project()
        },
        String::new(),
    );
    let sel: Selection = ids.iter().copied().collect();
    commands::add_operation(&mut doc, &sel, kind).expect("adds");
    let mut d = doc.data().clone();
    d.stock.zm = "top".into(); // the depths below are read from the program as Z
    let vbit = with_vbit(&mut d);
    let flat = d
        .tools
        .iter()
        .find(|t| (t.dia - 6.0).abs() < 0.01)
        .expect("a 6 mm tool")
        .id
        .clone();
    let p = &mut d.ops.last_mut().expect("the operation").p;
    p.kind = kind;
    p.tabs = false;
    if kind == OpKind::VCarve {
        p.tool = vbit;
        p.depth = 6.0;
    } else {
        p.tool = flat;
        p.depth = 3.0;
        p.pass_depth = Some(3.0);
    }
    d
}

/// Gouge and excess (mm) of the program's cuts against `a`.
fn measure(g: &str, a: &Allowed) -> (f64, f64) {
    let discs: Vec<Disc> = decode_sampled(g, 3.0, SHARP, Some(0.1));
    assert!(!discs.is_empty(), "no cutting moves");
    let gouge = discs
        .iter()
        .map(|s| s.r + (a.signed)(s.p))
        .fold(f64::MIN, f64::max);
    let grid = Grid::new(discs, 0.5);
    let reach = (DIA / 2.0 / 0.5).ceil() as i64 + 1;
    let excess = a
        .wall
        .iter()
        .map(|&b| {
            let mut best = f64::INFINITY;
            grid.around(b, reach, |s| {
                best = best.min((s.p[0] - b[0]).hypot(s.p[1] - b[1]) - s.r)
            });
            best
        })
        .fold(f64::MIN, f64::max);
    (gouge, excess)
}

#[test]
fn imported_curves_edited_and_cut_stay_within_the_job_accuracy() {
    let (doc, slot, svg, ring) = design();
    let d = doc.data().clone();
    let d = with_operation(&d, &[slot], OpKind::Outside);
    let d = with_operation(&d, &svg, OpKind::Pocket);
    let d = with_operation(&d, &ring, OpKind::VCarve);
    let d = reopened(&d);
    assert_eq!(d.ops.len(), 3);
    // the whole job generates and passes the generator's own read-back
    generate(&d, Units::Metric).expect("the whole job generates");
    let cases: [(&str, Allowed); 3] = [
        ("Profile outside, slot", outside_slot()),
        ("Pocket, cubic shape and circle", inside_svg()),
        ("V-carve, ring of arcs", inside_ring()),
    ];
    for (i, (name, allowed)) in cases.into_iter().enumerate() {
        for units in [Units::Metric, Units::Imperial] {
            for arcs in [false, true] {
                let mut job = d.clone();
                job.ops = vec![d.ops[i].clone()];
                machines::set_prop(
                    job.machine.get_or_insert_with(Default::default),
                    "arcs",
                    post::PropValue::Bool(arcs),
                );
                let g = generate(&job, units).expect("generates").gcode();
                let (gouge, excess) = measure(&g, &allowed);
                println!(
                    "| {name} | {} | {} | {gouge:.6} | {excess:.6} | {} |",
                    if units == Units::Metric { "mm" } else { "inch" },
                    if arcs { "on" } else { "off" },
                    g.lines().count()
                );
                assert!(
                    gouge <= 0.02,
                    "{name} {units:?} arcs {arcs}: gouge {gouge:.6} mm"
                );
                assert!(
                    excess <= 0.02,
                    "{name} {units:?} arcs {arcs}: excess {excess:.6} mm"
                );
            }
        }
    }
}

/// `tests/data/sample.svg` (a heart of cubics, a circle, a rounded square and text, with no element ids) imported as the
/// app imports it, curves kept by default, and cut along its outlines: every shape a curve, none known less well than
/// the source share, so CAM has no curve-accuracy warning (with CV2c's reader bound the heart and the letters had 0.2 mm
/// and warned).
#[test]
fn the_sample_drawing_imports_as_curves_and_cuts_without_a_warning() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/sample.svg");
    let imp = imports::load(path, imports::Kind::Drawing)
        .and_then(imports::drawing)
        .expect("imports");
    assert!(imp.loops.iter().all(|l| l.is_native()));
    let mut doc = Document::new(shapes::blank_project(), String::new());
    place(&mut doc, imp, "sample.svg", [0.0, 0.0]);
    let ids: Vec<ObjectId> = doc.data().loops.iter().map(|l| l.id).collect();
    let d = with_operation(doc.data(), &ids, OpKind::Online);
    let out = generate(&d, Units::Metric).expect("generates");
    let worst = d
        .loops
        .iter()
        .filter_map(|l| l.native()?.error_bound())
        .fold(0.0, f64::max);
    println!("worst bound {worst:.6} mm");
    assert!(worst <= 0.005, "{worst}");
    assert!(
        !out.notes
            .iter()
            .any(|n| n.text.contains("only known within")),
        "{:?}",
        out.notes.iter().map(|n| &n.text).collect::<Vec<_>>()
    );
}
