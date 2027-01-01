use super::*;
use patiocnc_core::model::{Operation, Sheet};
use patiocnc_core::{ids, shapes};

fn project(parts: &[[f64; 4]]) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (200.0, 100.0);
    d.sheets.push(Sheet {
        id: ObjectId::NONE,
        x: 250.0,
        y: 0.0,
        stock: d.stock.clone(),
        clamps: None,
    });
    let op = ids::OperationId::from_wire(1).unwrap();
    d.ops.push(Operation {
        id: op,
        name: String::new(),
        p: shapes::default_op_params(&d.tools[0].id),
    });
    for [x, y, w, h] in parts {
        (d.loops).push(shapes::new_rect([*x, *y], [x + w, y + h], 0.0, Some(op)));
    }
    ids::normalize(&mut d);
    d
}

#[test]
fn parts_beside_the_sheets_are_framed_together() {
    let d = project(&[
        [10.0, 10.0, 20.0, 20.0],
        // two near each other and one between them that joins both
        [0.0, 300.0, 20.0, 20.0],
        [130.0, 300.0, 20.0, 20.0],
        [65.0, 300.0, 20.0, 20.0],
        [900.0, 300.0, 20.0, 20.0],
    ]);
    let w = Waiting::of(&d);
    assert_eq!(w.objects, 4);
    let mut boxes = w.boxes.clone();
    boxes.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(
        boxes,
        [[0.0, 300.0, 150.0, 320.0], [900.0, 300.0, 920.0, 320.0]]
    );
    assert_eq!(w.text(), "4 objects lie on no sheet: they are not cut");
}

/// The relief is framed as the shapes are, when something carves it.
#[test]
fn a_relief_beside_the_sheets_is_framed() {
    let mut d = project(&[[10.0, 10.0, 20.0, 20.0]]);
    d.relief = Some(patiocnc_core::model::Relief {
        name: "Hill".into(),
        nx: 30,
        ny: 20,
        res: 1.0,
        zmax: 5.0,
        hm: "".into(),
        x: 40.0,
        y: 400.0,
        scale: 1.0,
        edge: false,
    });
    assert_eq!(Waiting::of(&d), Waiting::default());
    let mut carve = d.ops[0].clone();
    carve.id = patiocnc_core::ids::OperationId::from_wire(9).unwrap();
    carve.p.kind = patiocnc_core::opkind::OpKind::Relief;
    d.ops.push(carve);
    let w = Waiting::of(&d);
    assert_eq!(w.advice(), "Drag it onto a sheet in Design");
    assert_eq!((w.objects, w.boxes), (1, vec![[40.0, 400.0, 70.0, 420.0]]));
}

#[test]
fn many_places_are_framed_as_one() {
    let parts: Vec<_> = (0..60)
        .map(|i| [f64::from(i) * 200.0, 300.0, 20.0, 20.0])
        .collect();
    let w = Waiting::of(&project(&parts));
    assert_eq!(w.objects, 60);
    assert_eq!(w.boxes, [[0.0, 300.0, 59.0 * 200.0 + 20.0, 320.0]]);
}

#[test]
fn with_one_sheet_nothing_waits() {
    let mut d = project(&[[0.0, 300.0, 20.0, 20.0]]);
    d.sheets.clear();
    assert_eq!(Waiting::of(&d), Waiting::default());
}
