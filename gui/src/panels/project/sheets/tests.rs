//! What the rows of the list hold, and how the findings are counted per sheet.
use super::*;
use patiocnc_core::ids::{self, OperationId};
use patiocnc_core::model::{Operation, Points, Sheet};

/// Two sheets of 200 × 100 mm, 250 mm apart: two shapes on the first and one, without an operation, on the second.
fn project() -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (200.0, 100.0);
    let mut stock = d.stock.clone();
    stock.name = "Back".into();
    d.sheets.push(Sheet {
        id: ObjectId::NONE,
        x: 250.0,
        y: 0.0,
        stock,
        clamps: None,
    });
    let op = OperationId::from_wire(1);
    d.ops.push(Operation {
        id: op.unwrap(),
        name: String::new(),
        p: shapes::default_op_params(&d.tools[0].id),
    });
    for (a, b, op) in [
        ([10.0, 10.0], [20.0, 20.0], op),
        ([40.0, 10.0], [140.0, 90.0], op),
        ([270.0, 30.0], [300.0, 50.0], None),
        // beside both: on no picture
        ([10.0, 300.0], [40.0, 320.0], op),
    ] {
        d.loops.push(shapes::new_rect(a, b, 0.0, op));
    }
    ids::normalize(&mut d);
    d
}

fn extent(o: &[[f32; 2]]) -> [f32; 4] {
    let by = |axis: usize| {
        o.iter()
            .map(|q| q[axis])
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
    };
    let (x, y) = (by(0), by(1));
    [x.0, y.0, x.1, y.1].map(f32::round)
}

#[test]
fn a_row_pictures_what_lies_on_its_sheet() {
    let d = project();
    let rows = rows(&d);
    let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Sheet 1", "2 Back"]);
    // from the corner of each sheet, the largest first
    let on: Vec<Vec<_>> = (rows.iter())
        .map(|r| r.outlines.iter().map(|o| extent(o)).collect())
        .collect();
    assert_eq!(on[0], [[40.0, 10.0, 140.0, 90.0], [10.0, 10.0, 20.0, 20.0]]);
    assert_eq!(on[1], [[20.0, 30.0, 50.0, 50.0]]);
    assert!(rows[0].cut);
    assert!(!rows[1].cut, "its shape has no operation");
}

#[test]
fn a_picture_leaves_out_what_is_hidden_and_keeps_to_a_few_points() {
    let mut d = project();
    d.loops[0].hide = true;
    let round = |i: usize| {
        let t = i as f64 / 5000.0 * std::f64::consts::TAU;
        [(320.0 + 40.0 * t.cos()) * S, (50.0 + 40.0 * t.sin()) * S]
    };
    let pts = (0..5000).flat_map(round).map(|v| v.round() as i64);
    d.loops[2].pts = Points::new(pts.collect());
    let rows = rows(&d);
    assert_eq!(rows[0].outlines.len(), 1);
    assert!(rows[1].outlines[0].len() <= POINTS + 1);
}

#[test]
fn findings_are_counted_on_their_own_sheet() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        let mut m = d.machine.clone().unwrap();
        (m.x, m.y, m.z) = (1000.0, 1000.0, 100.0);
        *d = project();
        d.machine = Some(m);
    });
    let quiet = a.found_on_sheets();
    assert_eq!(quiet.len(), 2);
    let n = |f: &[Option<(Level, usize)>], k: usize| f[k].map_or(0, |f| f.1);
    // the second sheet no longer fits the machine
    a.edit(None, |d| d.sheets[0].stock.w = 5000.0);
    let found = a.found_on_sheets();
    assert_eq!(n(&found, 1), n(&quiet, 1) + 1, "{found:?}");
    assert_eq!(n(&found, 0), n(&quiet, 0), "{found:?}");
}
