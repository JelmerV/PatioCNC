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
    for p in d.loops[0].pts.chunks_exact_mut(2) {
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
