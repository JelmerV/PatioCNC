use super::super::*;

fn project() -> ProjectData {
    crate::load_project(include_str!(
        "../../../tests/data/two_ops_toolchange.project.json"
    ))
    .unwrap()
    .data
}

fn kinds(d: &ProjectData) -> Vec<Kind> {
    drawing(d).into_iter().map(|f| f.kind).collect()
}

#[test]
fn a_tidy_drawing_has_no_findings() {
    assert!(drawing(&project()).is_empty(), "{:?}", drawing(&project()));
}

#[test]
fn each_kind_is_found() {
    let mut d = project();
    // a shape off the stock's right edge
    let w = (d.stock.w * S) as i64;
    for p in d.loops[0].pts.moving().chunks_exact_mut(2) {
        p[0] += w;
    }
    assert_eq!(kinds(&d), vec![Kind::OutsideStock]);

    let mut d = project();
    let mut m = d.machine.clone().unwrap_or_default();
    m.x = d.stock.w - 1.0;
    d.machine = Some(m);
    assert_eq!(
        kinds(&d),
        vec![Kind::StockExceedsMachine],
        "the generator's own test"
    );

    let mut d = project();
    d.loops[0].ops.clear();
    let f = drawing(&d);
    assert_eq!(
        f.iter().map(|f| f.kind).collect::<Vec<_>>(),
        vec![Kind::NoOperation, Kind::EmptyOperation]
    );
    assert_eq!(f[1].op, Some(0), "the pocket lost its only shape");

    let mut d = project();
    let pocket = d.ops[0].id;
    let k = d
        .loops
        .iter()
        .position(|l| l.uses_operation(pocket))
        .unwrap();
    d.loops[k].c = 0;
    let f = drawing(&d);
    assert_eq!(
        f.iter().map(|f| (f.kind, f.op)).collect::<Vec<_>>(),
        vec![(Kind::OpenContour, Some(0))]
    );
    assert!(f[0].msg.contains("Operation 1"), "{}", f[0].msg);
}

/// A line of text counts as one thing, as in the list of objects, not as the outlines of its letters.
#[test]
fn a_text_counts_once() {
    let mut d = project();
    let spec: crate::model::TextSpec = serde_json::from_value(serde_json::json!({
        "content": "WELCOME", "font": "Hack", "size": 10.0, "spacing": 0.0, "align": "Left",
    }))
    .unwrap();
    d.groups.push(crate::model::ShapeGroup {
        id: 9,
        name: "WELCOME".into(),
        locked: false,
        text: Some(spec),
        linked: None,
        generated: None,
    });
    let letter = crate::model::LoopData {
        grp: Some(9),
        ops: vec![],
        ..d.loops[0].clone()
    };
    d.loops.extend([letter.clone(), letter.clone(), letter]);
    let found = drawing(&d);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].kind, found[0].count), (Kind::NoOperation, 1));
}

/// A relief and a photo cut a model or a picture: they have no shapes to miss (the app said there was nothing to cut).
#[test]
fn an_operation_that_cuts_a_model_is_not_reported_empty() {
    for (kind, empty) in [
        (OpKind::Relief, false),
        (OpKind::Photo, false),
        (OpKind::Pocket, true),
    ] {
        let mut d = project();
        d.loops.clear();
        d.ops.truncate(1);
        d.ops[0].p.kind = kind;
        let want = if empty {
            vec![Kind::EmptyOperation]
        } else {
            vec![]
        };
        assert_eq!(kinds(&d), want, "{kind:?}");
    }
}

/// A plug on another sheet is held to that sheet.
#[test]
fn a_plug_on_another_sheet_is_held_to_that_sheet() {
    let mut d = crate::shapes::blank_project().data;
    d.loops.push(crate::shapes::new_rect(
        [30.0, 40.0],
        [50.0, 50.0],
        0.0,
        None,
    ));
    crate::ids::normalize(&mut d);
    let sel = [d.loops[0].id].into_iter().collect();
    crate::shapes::add_operation(&mut d, &sel, OpKind::Inlay);
    let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
    let board = crate::sheets::plug_stock(&d.stock);
    crate::shapes::put_plug_on_sheet(&mut d, pocket, plug, &crate::sheets::PlugPlace::New(board))
        .unwrap();
    let k = d.loops.iter().position(|l| l.uses_operation(plug)).unwrap();
    assert!(d.loops[k].pts[0] as f64 > d.stock.w * S, "beside the stock");
    assert_eq!(kinds(&d), []);

    // over the edge of the sheet it is reported; another shape on the sheet is cut from it, so it is not
    let mut off = d.clone();
    crate::shapes::translate(&mut off.loops[k], 0.0, -45.0);
    assert_eq!(kinds(&off), [Kind::OutsideStock]);
    // beside the sheets it is no longer cut, and that is what is said; without an operation it only waits there
    crate::shapes::translate(&mut off.loops[k], 0.0, -200.0);
    assert_eq!(kinds(&off), [Kind::BesideSheets]);
    assert!(drawing(&off)[0].msg.contains("not cut"));
    off.loops[k].set_operation(None);
    assert!(!kinds(&off).contains(&Kind::BesideSheets));
    d.loops[k].set_operation(Some(pocket));
    assert_eq!(shapes_outside_stock(&d), [0; 0]);
}

/// A flute and a pen follow an open line, so the drawing check does not call it skipped (it said a fluted open line was);
/// the same line in a pocket is skipped and reported.
#[test]
fn an_open_line_in_a_kind_that_follows_lines_is_not_reported_skipped() {
    for (kind, skipped) in [
        (OpKind::Flute, false),
        (OpKind::Draw, false),
        (OpKind::Online, false),
        (OpKind::Pocket, true),
    ] {
        let mut d = project();
        let pocket = d.ops[0].id;
        d.ops[0].p.kind = kind;
        let k = d
            .loops
            .iter()
            .position(|l| l.uses_operation(pocket))
            .unwrap();
        d.loops[k].c = 0;
        let open = drawing(&d).iter().any(|f| f.kind == Kind::OpenContour);
        assert_eq!(open, skipped, "{kind:?}");
    }
}

#[test]
fn the_generator_says_the_same_about_the_stock() {
    let mut d = project();
    let mut m = d.machine.clone().unwrap_or_default();
    m.y = d.stock.h - 1.0;
    d.machine = Some(m);
    let out = crate::toolpath::generate(&d, crate::model::Units::Metric).unwrap();
    assert!(out
        .notes
        .iter()
        .any(|n| n.code == crate::toolpath::NoteCode::StockExceedsMachine));
    assert!(kinds(&d).contains(&Kind::StockExceedsMachine));
}
