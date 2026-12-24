use super::*;
use patiocnc_core::{history::Scope, shapes};

#[test]
fn one_step_per_edit_even_after_reopening() {
    let mut first = tray::create(240).unwrap();
    let wire = persistence::to_wire(first.file(), "study").unwrap();
    first.undo(Scope::All).unwrap();
    assert!(first.data().loops.is_empty() && first.data().ops.is_empty());
    let mut doc = Document::new(patiocnc_core::load_project(&wire).unwrap(), String::new());
    let original = doc.data().loops.clone();
    tray::resize(&mut doc, 250).unwrap();
    assert_eq!(
        shapes::bbox(&doc.data().loops[2]),
        Some([199., 30., 255., 150.])
    );
    assert_eq!(doc.data().loops[1], original[1]);
    for (before, after) in original.iter().zip(&doc.data().loops) {
        assert_eq!((before.id, &before.ops), (after.id, &after.ops));
    }
    doc.undo(Scope::All).unwrap();
    assert_eq!(doc.data().loops, original);
}

#[test]
fn invalid_or_ambiguous_edits_do_not_commit() {
    assert!(tray::create(237).is_err());
    let mut doc = tray::create(238).unwrap();
    let mut draft = patiocnc_core::document::Draft::new(doc.data());
    draft.loops_mut()[2].name = "Phone".into();
    doc.apply(None, draft.finish()).unwrap();
    let before = doc.edit_ver();
    assert!(tray::resize(&mut doc, 246).is_err());
    assert!(reduce_pass(&mut doc, 1, 1.).is_err());
    assert!(reduce_pass(&mut doc, 2, f64::NAN).is_err());
    assert_eq!(before, doc.edit_ver());
    assert!(load("website/gallery/house-sign.project.json", Some("stale")).is_err());
}

#[test]
fn report_separates_the_plug_and_keeps_operation_ids() {
    let (file, hash, notes) =
        load("website/gallery/diamond-inlay-sign.project.json", None).unwrap();
    let report = report::inspect(&file.data, &hash, &notes, None).unwrap();
    assert_eq!(report["sha256"], hash);
    let pieces = report["pieces"].as_array().unwrap();
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0]["stock_mm"][2], 12.);
    assert_eq!(pieces[1]["stock_mm"][2], 6.);
    assert_eq!(pieces[1]["operations"][0]["id"], 4);
    assert_eq!(pieces[1]["operations"].as_array().unwrap().len(), 1);
    assert!(pieces[0]["operations"]
        .as_array()
        .unwrap()
        .iter()
        .all(|op| op["id"] != 4));
}

#[test]
fn missing_tool_and_no_cut_are_distinct() {
    let doc = tray::create(240).unwrap();
    let mut f = doc.file().clone();
    f.data.tools.clear();
    assert!(report::inspect(&f.data, "test", &[], None)
        .unwrap_err()
        .contains("tool"));
    let mut f = doc.file().clone();
    f.data.loops.truncate(1);
    let r = report::inspect(&f.data, "test", &[], None).unwrap();
    assert!(r["machine"].is_null());
    assert_eq!(r["pieces"][0]["operations"][0]["no_cut_moves"], true);
    assert_eq!(r["pieces"][0]["operations"][1]["no_cut_moves"], false);
}

#[test]
fn hidden_contours_remain_in_the_cut_and_are_not_silently_resized() {
    let mut doc = tray::create(240).unwrap();
    let mut draft = patiocnc_core::document::Draft::new(doc.data());
    draft.loops_mut()[1].hide = true;
    doc.apply(None, draft.finish()).unwrap();
    let r = report::inspect(doc.data(), "test", &[], None).unwrap();
    let piece = &r["pieces"][0];
    assert_eq!(piece["contours"][1]["hidden"], true);
    assert_eq!(piece["operations"][0]["shape_ids"], json!([2, 3]));
    assert!(tray::resize(&mut doc, 250).is_err());
}

#[test]
fn changing_pass_depth_does_not_change_the_part() {
    let mut doc = tray::create(240).unwrap();
    let before = doc.file().clone();
    reduce_pass(&mut doc, 2, 1.5).unwrap();
    assert_eq!(doc.data().loops, before.data.loops);
    assert_eq!(doc.data().ops[1].p.depth, 18.);
    assert_eq!(doc.data().ops[1].p.pass_depth, Some(1.5));
    doc.undo(Scope::All).unwrap();
    assert_eq!(doc.data().ops, before.data.ops);
}
