//! Mirror-copy (three-step workflow, phase 6): the copy of a shape is cut as the mirror image of the original. The original and the
//! copy are each generated alone; the points the tool cuts through are compared across the mirror line, and the material each leaves
//! in the simulation is compared too.
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Operation, ProjectData, TabPt};
use patiocnc_core::{generate, shapes, sim::Sim, verify, Output, Units};
use std::collections::BTreeSet;

/// An L-shaped outline (a mirror is not the shape itself) cut out with a profile operation, two manual tabs and a start point.
fn project(left_right: bool) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = if left_right {
        (120.0, 60.0, 10.0)
    } else {
        (60.0, 120.0, 10.0)
    };
    let t6 = d
        .tools
        .iter()
        .find(|t| (t.dia - 6.0).abs() < 0.01 && t.shape == "flat")
        .expect("6 mm flat end mill")
        .id
        .clone();
    let mut p = shapes::default_op_params(&t6);
    p.kind = patiocnc_core::opkind::OpKind::Outside;
    p.depth = 4.0;
    p.pass_depth = Some(2.0);
    p.ramp = false;
    p.tabs = true;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 1;
    d.act = OperationId::from_wire(1);
    d.loops.push(
        shapes::new_poly(
            &[
                [10.0, 10.0],
                [40.0, 10.0],
                [40.0, 20.0],
                [22.0, 20.0],
                [22.0, 45.0],
                [10.0, 45.0],
            ],
            true,
            OperationId::from_wire(1),
        )
        .unwrap(),
    );
    patiocnc_core::ids::normalize(&mut d);
    d.loops[0].start = shapes::places::round(&d.loops[0], 0.35);
    let s = d.loops[0].id;
    d.ops[0].p.tab_pts = Some(vec![
        TabPt {
            s,
            place: patiocnc_core::model::Place::new(1, 0.5),
        },
        TabPt {
            s,
            place: patiocnc_core::model::Place::new(4, 0.3),
        },
    ]);
    d
}

fn run(d: &ProjectData) -> (Output, Sim) {
    let out = generate(d, Units::Metric).expect("generate");
    assert!(
        verify::hazards(&out.lines).is_empty(),
        "verify hazards: {:?}",
        verify::hazards(&out.lines)
    );
    let mut s = Sim::new(d, 1_000_000);
    s.advance(&out.moves, out.moves.len());
    (out, s)
}

/// The end points of the cutting moves below the stock top, in 1/100 mm, mirrored by `m`.
fn cut_points(out: &Output, m: impl Fn([f64; 3]) -> [f64; 3]) -> BTreeSet<[i64; 3]> {
    out.moves
        .iter()
        .filter(|mv| mv.cut && mv.to[2] < -1e-6)
        .flat_map(|mv| [mv.from, mv.to])
        .filter(|p| p[2] < -1e-6)
        .map(|p| {
            let q = m(p);
            [
                (q[0] * 100.0).round() as i64,
                (q[1] * 100.0).round() as i64,
                (q[2] * 100.0).round() as i64,
            ]
        })
        .collect()
}

fn z(s: &Sim, x: f64, y: f64) -> f32 {
    let ix = ((x / s.cell).round().max(0.0) as usize).min(s.nx - 1);
    let iy = ((y / s.cell).round().max(0.0) as usize).min(s.ny - 1);
    s.at(ix, iy)
}

#[test]
fn the_mirrored_copy_cuts_the_mirror_image_of_the_original() {
    for left_right in [true, false] {
        let mut d = project(left_right);
        let (out_a, sim_a) = run(&d);
        let id = d.loops[0].id;
        let ids = shapes::mirror_copy_selection(
            &mut d,
            &patiocnc_core::selection::Selection::from([id]),
            left_right,
            10.0,
        );
        assert_eq!(ids.len(), 1);
        // the copy alone: the original removed with its tabs
        shapes::delete_shapes(&mut d, &patiocnc_core::selection::Selection::from([id]));
        assert_eq!(
            d.ops[0].p.tab_pts.as_ref().unwrap().len(),
            2,
            "the copy carries the two tabs"
        );
        let (out_b, sim_b) = run(&d);
        // the mirror line is 5 mm beyond the right edge (x = 40) or the top edge (y = 45)
        let m = |p: [f64; 3]| {
            if left_right {
                [90.0 - p[0], p[1], p[2]]
            } else {
                [p[0], 100.0 - p[1], p[2]]
            }
        };
        let (a, b) = (cut_points(&out_a, m), cut_points(&out_b, |p| p));
        assert!(a.len() > 10, "the original cuts ({} points)", a.len());
        // the corner arcs are split into segments from the end the tool starts at, and climb milling runs the copy the other way
        // round, so their in-between points may sit a few hundredths apart (and, on the ramps beside the tabs, a little higher or lower)
        let unmatched = |x: &BTreeSet<[i64; 3]>, y: &BTreeSet<[i64; 3]>| -> Vec<[i64; 3]> {
            x.iter()
                .filter(|p| {
                    !y.iter().any(|q| {
                        (q[2] - p[2]).abs() <= 2
                            && (q[0] - p[0]).abs() <= 5
                            && (q[1] - p[1]).abs() <= 5
                    })
                })
                .copied()
                .collect()
        };
        let (only_a, only_b) = (unmatched(&a, &b), unmatched(&b, &a));
        assert!(only_a.is_empty() && only_b.is_empty(), "left_right={left_right}: cut points of the original with no mirror image {only_a:?}, of the copy {only_b:?}");
        // and the material left: every cut point of the original's simulation is as deep at its mirror image
        let c = sim_a.cell;
        let mut deep = 0;
        let mut y = 1.0;
        while y < 59.0 {
            let mut x = 1.0;
            while x < 50.0 {
                let (px, py) = if left_right { (x, y) } else { (y, x) };
                let [mx, my, _] = m([px, py, 0.0]);
                // well inside a groove (all neighbours at full depth) the two must agree
                let full = |s: &Sim, x: f64, y: f64| {
                    [(0.0, 0.0), (c, 0.0), (-c, 0.0), (0.0, c), (0.0, -c)]
                        .iter()
                        .all(|(dx, dy)| z(s, x + dx, y + dy) < -3.99)
                };
                if full(&sim_a, px, py) {
                    deep += 1;
                    assert!(z(&sim_b, mx, my) < -3.9, "left_right={left_right}: ({px}, {py}) is cut to depth, its mirror image is not");
                }
                x += 0.5;
            }
            y += 0.5;
        }
        assert!(deep > 100, "the simulation cut to depth ({deep} points)");
    }
}
