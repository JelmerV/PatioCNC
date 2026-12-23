//! What the layout moves together. The commands and the programs are tested in `tests/sheets.rs`.
use super::*;
use crate::commands::linked;
use crate::document::Document;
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
        // on the main stock, over on the other sheet
        crate::commands::scripted::run(&mut doc, Some("Plug"), |d| {
            for o in &mut d.ops {
                o.p.piece = None;
            }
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

/// A plug with a blank of its own goes where the blank goes.
#[test]
fn a_blank_takes_its_plug_along() {
    let mut d = blank();
    let pocket = rect(&mut d, 20.0, 20.0, 30.0, 40.0);
    second(&mut d);
    let mut doc = doc(d);
    let sel: Selection = [pocket].into();
    linked::add_inlay(&mut doc, &sel, None)
        .unwrap()
        .value
        .unwrap();
    crate::commands::scripted::run(&mut doc, Some("Blank"), |d| {
        for p in d.ops.iter_mut().filter_map(|o| o.p.piece.as_mut()) {
            p.same = false;
            (p.x, p.y) = (500.0, 0.0);
        }
    })
    .unwrap();
    let blank = |d: &ProjectData| d.ops.iter().find_map(|o| o.p.piece.clone()).unwrap().x;
    let (was, x) = (boxes(doc.data()), blank(doc.data()));
    widen(&mut doc);
    assert_eq!(blank(doc.data()), x + 30.0);
    assert_eq!(went(&doc, &was), [0.0, 30.0]);
}

/// The same for an unlinked plug in a group with its pocket: neither moves without the other.
#[test]
fn a_blank_takes_a_group_with_its_plug_along() {
    let mut d = blank();
    let pocket = rect(&mut d, 20.0, 20.0, 30.0, 40.0);
    let sel: Selection = [pocket].into();
    assert!(shapes::add_operation(&mut d, &sel, crate::opkind::OpKind::Inlay).is_none());
    let (inlay, plug) = (d.ops[0].id, d.ops[1].id);
    let blank = crate::pieces::default_piece(&d.stock);
    shapes::put_plug_on_piece(&mut d, inlay, plug, Some(blank));
    // the pocket is on the sheet, so the group is; its plug lies on the blank beside it
    let both: Selection = d.loops.iter().map(|l| l.id).collect();
    assert!(both.len() > 1);
    crate::parts::make_part(&mut d, &both, "Inlay").unwrap();
    let mut doc = doc(d);
    crate::commands::sheets::add(&mut doc, ObjectId::NONE).unwrap();
    let place = |doc: &Document| {
        let d = doc.data();
        let p = d.ops.iter().find_map(|o| o.p.piece.clone()).unwrap();
        d.instances[0].x - p.x
    };
    let was = place(&doc);
    let mut wide = doc.data().stock.clone();
    wide.w = 450.0;
    crate::commands::sheets::set_stock(&mut doc, ObjectId::NONE, wide).unwrap();
    assert_eq!(place(&doc), was);
}
