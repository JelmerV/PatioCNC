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
    assert!(load("website/gallery/oval-sign.project.json", Some("stale")).is_err());
}
