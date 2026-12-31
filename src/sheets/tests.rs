//! What the layout moves together. The commands and the programs are tested in `tests/sheets.rs`.
use super::*;
use crate::commands::linked;
use crate::document::Document;
use crate::ids::OperationId;
use crate::model::Operation;
use crate::selection::Selection;
use crate::shapes;
use crate::shapes::linked::Feature;
use crate::shapes::tile_fill::{EdgeTreatment, Pattern, TileFill};

fn blank() -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (200.0, 100.0);
    d
}

fn rect(d: &mut ProjectData, x: f64, y: f64, w: f64, h: f64) -> ObjectId {
    d.loops
        .push(shapes::new_rect([x, y], [x + w, y + h], 0.0, None));
    crate::ids::normalize(d);
    d.loops[d.loops.len() - 1].id
}

#[test]
fn a_place_is_counted_in_whole_numbers() {
    let mut d = blank();
    d.sheets.push(Sheet {
        id: ObjectId::from_wire(50),
        x: 999_000.0,
        y: 0.0,
        stock: d.stock.clone(),
        clamps: None,
    });
    let p = Places::new(&d);
    // the largest box there can be does not overflow
    assert_eq!(p.of([f64::MIN, f64::MIN, f64::MAX, f64::MAX]), Some(0));
    assert_eq!(
        p.of([f64::NAN; 4]),
        Some(0),
        "counts as a point at the origin"
    );
    assert_eq!(p.of([999_010.0, 0.0, 999_010.0, 0.0]), Some(1));
}

#[test]
fn a_new_sheet_keeps_clear_of_what_is_not_cut_too() {
    let mut d = blank();
    d.relief = Some(crate::model::Relief {
        name: "Hill".into(),
        nx: 30,
        ny: 20,
        res: 1.0,
        zmax: 5.0,
        hm: "".into(),
        x: 250.0,
        y: 0.0,
        scale: 1.0,
        edge: false,
    });
    let (w, _) = d.relief.as_ref().unwrap().size();
    let at = layout::room_for(&d, 200.0, 100.0).unwrap();
    assert_eq!(at, [(250.0 + w + layout::GAP_MM).ceil(), 0.0]);
}

fn second(d: &mut ProjectData) {
    d.sheets.push(Sheet {
        id: ObjectId::from_wire(500),
        x: 250.0,
        y: 0.0,
        stock: d.stock.clone(),
        clamps: None,
    });
    d.sid = 500;
}

fn doc(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

fn boxes(d: &ProjectData) -> Vec<[f64; 4]> {
    d.loops.iter().map(|l| shapes::bbox(l).unwrap()).collect()
}

/// Makes sheet 1 30 mm wider, so what is on sheet 2 goes 30 mm to the right.
fn widen(doc: &mut Document) -> Effects {
    let mut wider = doc.data().stock.clone();
    wider.w += 30.0;
    let v = crate::commands::sheets::set_stock(doc, ObjectId::NONE, wider).unwrap();
    v.value.effects
}

/// How far each shape went, and that the linked features are as their settings make them.
fn went(doc: &Document, was: &[[f64; 4]]) -> Vec<f64> {
    shapes::linked::check_cutting(doc.data()).unwrap();
    let now = boxes(doc.data());
    assert_eq!(was.len(), now.len());
    (was.iter().zip(&now))
        .map(|(a, b)| {
            assert_eq!((b[1], b[3]), (a[1], a[3]));
            ((b[0] - a[0]) * 1000.0).round() / 1000.0
        })
        .collect()
}

/// A linked offset and its source move together, whichever sheet each would be taken to be on.
#[test]
fn an_offset_goes_with_its_source() {
    let mut d = blank();
    let a = rect(&mut d, 245.0, 20.0, 40.0, 40.0);
    second(&mut d);
    let mut doc = doc(d);
    let offset = Feature::Offset {
        offset: shapes::LinkedOffset {
            source: a,
            distance_mm: 10.0,
            side: shapes::OffsetSide::Outside,
        },
    };
    linked::put(&mut doc, None, offset, None)
        .unwrap()
        .value
        .unwrap();
    let was = boxes(doc.data());
    widen(&mut doc);
    assert_eq!(went(&doc, &was), [30.0; 2]);
}

/// A tile fill moves with its boundary; a motif drawn on another sheet stays there, and one on the same sheet comes along. Neither
/// changes the tiles.
#[test]
fn a_tile_fill_keeps_its_tiles() {
    for (x, motif) in [(20.0, 0.0), (400.0, 30.0)] {
        let mut d = blank();
        let boundary = rect(&mut d, 260.0, 20.0, 60.0, 60.0);
        let shape = rect(&mut d, x, 20.0, 8.0, 8.0);
        second(&mut d);
        let mut doc = doc(d);
        let fill = Feature::Tile {
            fill: TileFill {
                boundary,
                keep_outs: vec![],
                pattern: Pattern::Custom {
                    shapes: vec![shape],
                    origin_mm: [x, 20.0],
                    size_mm: [10.0, 10.0],
                },
                offset_mm: [0.0; 2],
                rotation_deg: 0.0,
                edges: EdgeTreatment::Trim { min_area_mm2: 0.0 },
            },
        };
        linked::put(&mut doc, None, fill, None)
            .unwrap()
            .value
            .unwrap();
        let was = boxes(doc.data());
        assert!(was.len() > 10);
        widen(&mut doc);
        let by = went(&doc, &was);
        assert_eq!((by[0], by[1]), (30.0, motif));
        assert!(by[2..].iter().all(|v| *v == 30.0), "{by:?}");
    }
}

/// A plug on another sheet than its pocket: each stays where it is on its own sheet.
#[test]
fn a_plug_and_its_pocket_on_two_sheets() {
    for swap in [false, true] {
        let mut d = blank();
        let x = if swap { 270.0 } else { 20.0 };
        let pocket = rect(&mut d, x, 20.0, 30.0, 40.0);
        second(&mut d);
        let mut doc = doc(d);
        let sel: Selection = [pocket].into();
        let plug = linked::add_inlay(&mut doc, &sel, None)
            .unwrap()
            .value
            .unwrap();
        // beside its pocket, over on the other sheet
        crate::commands::scripted::run(&mut doc, Some("Plug"), |d| {
            for o in &mut d.ops {
                o.p.sheet = None;
            }
            d.sheets.truncate(1);
            for g in &mut d.groups {
                if let Some(Feature::InlayPlug { center_mm, .. }) = &mut g.linked {
                    *center_mm = [if swap { -250.0 } else { 250.0 }, 0.0];
                }
            }
        })
        .unwrap();
        let on = |doc: &Document, id| of_shape(doc.data(), id).unwrap();
        let plug = *plug.first().unwrap();
        assert_ne!(on(&doc, pocket), on(&doc, plug));
        let was = boxes(doc.data());
        assert_eq!(widen(&mut doc), Effects::default());
        let want = if swap { [30.0, 0.0] } else { [0.0, 30.0] };
        assert_eq!(went(&doc, &was), want);
    }
}

/// A plug that was put on a sheet goes where the sheet goes.
#[test]
fn a_sheet_takes_its_plug_along() {
    let mut d = blank();
    let pocket = rect(&mut d, 20.0, 20.0, 30.0, 40.0);
    second(&mut d);
    let mut doc = doc(d);
    let sel: Selection = [pocket].into();
    linked::add_inlay(&mut doc, &sel, None)
        .unwrap()
        .value
        .unwrap();
    assert_eq!(doc.data().sheets.len(), 2);
    let board = |d: &ProjectData| d.sheets[1].x;
    let (was, x) = (boxes(doc.data()), board(doc.data()));
    widen(&mut doc);
    assert_eq!(board(doc.data()), x + 30.0);
    assert_eq!(went(&doc, &was), [0.0, 30.0]);
}

/// The same for an unlinked plug in a group with its pocket: the group stays on its sheet and the plug goes with its own.
#[test]
fn a_sheet_takes_a_plug_out_of_its_group_along() {
    let mut d = blank();
    let pocket = rect(&mut d, 20.0, 20.0, 30.0, 40.0);
    let sel: Selection = [pocket].into();
    assert!(shapes::add_operation(&mut d, &sel, crate::opkind::OpKind::Inlay).is_none());
    let (inlay, plug) = (d.ops[0].id, d.ops[1].id);
    let board = PlugPlace::New(plug_stock(&d.stock));
    shapes::put_plug_on_sheet(&mut d, inlay, plug, &board).unwrap();
    // the pocket is on sheet 1, so the group is; its plug lies on sheet 2
    let both: Selection = d.loops.iter().map(|l| l.id).collect();
    assert!(both.len() > 1);
    crate::parts::make_part(&mut d, &both, "Inlay").unwrap();
    let mut doc = doc(d);
    // each shape from the corner of its sheet
    let place = |doc: &Document| -> Vec<Option<[f64; 4]>> {
        (jobs(doc.data()).iter())
            .map(|j| shapes::bbox_many(j.data.loops.iter()))
            .collect()
    };
    let (was, at) = (place(&doc), doc.data().sheets[0].x);
    assert!(was.len() == 2 && was.iter().all(Option::is_some));
    let mut wide = doc.data().stock.clone();
    wide.w = 450.0;
    crate::commands::sheets::set_stock(&mut doc, ObjectId::NONE, wide).unwrap();
    assert!(doc.data().sheets[0].x > at);
    assert_eq!(place(&doc), was);
}

#[test]
fn a_point_and_a_selection_have_their_sheet() {
    let mut d = blank();
    let a = rect(&mut d, 10.0, 10.0, 20.0, 20.0);
    // with one sheet there is nothing to choose
    let one: Selection = [a].into();
    assert_eq!(under_point(&d, [20.0, 20.0]), None);
    assert!(holding(&d, &one).is_empty());
    second(&mut d);
    let sheet2 = ObjectId::from_wire(500);
    let (b, c) = (
        rect(&mut d, 260.0, 10.0, 20.0, 20.0),
        rect(&mut d, 300.0, 10.0, 20.0, 20.0),
    );
    let out = rect(&mut d, 10.0, 300.0, 20.0, 20.0);
    assert_eq!(under_point(&d, [200.0, 100.0]), Some(ObjectId::NONE));
    assert_eq!(under_point(&d, [250.0, 0.0]), Some(sheet2));
    assert_eq!(under_point(&d, [225.0, 50.0]), None);
    // the sheet with the most of it first; the active one stays while something of it is there
    let all: Selection = [a, b, c, out].into();
    assert_eq!(holding(&d, &all), [sheet2, ObjectId::NONE]);
    assert_eq!(of_selection(&d, &all, ObjectId::NONE), Some(ObjectId::NONE));
    assert_eq!(of_selection(&d, &[b].into(), ObjectId::NONE), Some(sheet2));
    assert_eq!(of_selection(&d, &[out].into(), sheet2), None);
    assert_eq!(of_selection(&d, &Selection::new(), sheet2), None);
}

#[test]
fn the_work_zero_of_a_sheet_is_at_its_own_corner() {
    let mut d = blank();
    second(&mut d);
    let s = &mut d.sheets[0];
    (s.x, s.y, s.stock.w, s.stock.zr) = (250.0, 40.0, 80.0, "ur".into());
    let all = all(&d);
    assert_eq!(all[0].work_zero(), (0.0, 0.0));
    assert_eq!(all[1].work_zero(), (330.0, 140.0));
}

/// A sheet offered under what lies beside the only one covers all of it and never the first sheet.
#[test]
fn a_sheet_fits_under_what_lies_beside_the_first() {
    let place = |x: f64, y: f64, w: f64, h: f64| {
        let mut d = blank();
        let op = OperationId::from_wire(1).unwrap();
        d.ops.push(Operation {
            id: op,
            name: String::new(),
            p: shapes::default_op_params(&d.tools[0].id),
        });
        for b in [[10.0, 10.0, 20.0, 20.0], [x, y, w, h]] {
            let id = rect(&mut d, b[0], b[1], b[2], b[3]);
            (d.loops.iter_mut().find(|l| l.id == id).unwrap()).ops = vec![op];
        }
        let at = room_here(&d)?;
        let r = [at[0], at[1], at[0] + 200.0, at[1] + 100.0];
        assert!(
            r[0] <= x && r[1] <= y && r[2] >= x + w && r[3] >= y + h,
            "{r:?}"
        );
        assert!(
            r[0] >= 200.0 || r[1] >= 100.0 || r[2] <= 0.0 || r[3] <= 0.0,
            "{r:?}"
        );
        assert_eq!(at.map(f64::fract), [0.0; 2]);
        Some(at)
    };
    // in the middle of it when there is room
    assert_eq!(place(500.0, 500.0, 60.0, 40.0), Some([430.0, 470.0]));
    // else against the first sheet or away from it
    assert!(place(210.0, 10.0, 60.0, 40.0).is_some());
    assert!(place(-80.5, 10.0, 60.0, 40.0).is_some());
    assert!(place(10.0, 101.5, 60.0, 40.0).is_some());
    assert!(place(10.0, -45.0, 60.0, 40.0).is_some());
    // too large for a sheet; only partly beside the first; on it
    assert_eq!(place(300.0, 0.0, 201.0, 40.0), None);
    assert_eq!(place(190.0, 0.0, 60.0, 40.0), None);
    assert_eq!(place(50.0, 50.0, 60.0, 40.0), None);
}

#[test]
fn a_sheet_in_a_list_has_its_number_and_its_name() {
    let mut d = blank();
    second(&mut d);
    d.sheets[0].stock.name = " Shelves ".into();
    assert_eq!(
        [0, 1].map(|k| listed(&d, k)),
        ["Sheet 1".to_owned(), "2 Shelves".into()]
    );
}

/// The relief goes with its sheet: what is said of it follows from where it is carved before and after.
#[test]
fn what_removing_a_sheet_does_to_the_relief_is_told() {
    let with = |x: f64| {
        let mut d = blank();
        second(&mut d);
        d.relief = Some(crate::model::Relief {
            name: "Hill".into(),
            nx: 30,
            ny: 20,
            res: 1.0,
            zmax: 5.0,
            hm: "".into(),
            x,
            y: 0.0,
            scale: 1.0,
            edge: false,
        });
        doc(d)
    };
    let second = ObjectId::from_wire(500);
    let told = |x: f64, id| {
        let e = crate::commands::sheets::remove(&mut with(x), id).unwrap();
        (e.value.relief_stopped, e.value.relief_shifted)
    };
    assert_eq!(told(10.0, second), (false, false), "stays where it is");
    assert_eq!(told(260.0, second), (false, true), "now of the first");
    assert_eq!(told(260.0, ObjectId::NONE), (false, false), "goes along");
    assert_eq!(told(500.0, second), (false, true), "was on neither");
}
