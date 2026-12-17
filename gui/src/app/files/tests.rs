use super::*;
use patiocnc_core::history::Scope;
fn temp_file(name: &str, bytes: &[u8]) -> String {
    let dir = std::env::temp_dir().join(format!("patio-gui-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p.display().to_string()
}
const SVG: &[u8] = include_bytes!("../../../../tests/fixtures/fit_joints/box-3mm.svg");
const STL: &[u8] = b"solid x\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 1\nendsolid";
/// A 2 × 3 black RGB PNG.
fn png() -> Vec<u8> {
    vec![
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 3, 8, 2,
        0, 0, 0, 54, 136, 73, 214, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 96, 192, 2, 0, 0, 21,
        0, 1, 170, 101, 151, 196, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ]
}

/// The startup argument goes through the catalogue: a picture opens the picture chooser, a model the 3D import window,
/// a drawing is placed, and anything else is opened as a project.
#[test]
fn startup_argument_dispatches_by_kind() {
    let a = App::new(Some(temp_file("start.PNG", &png())));
    assert!(a.tools.pic.is_open() && a.ui.error.is_none());
    let a = App::new(Some(temp_file("start.stl", STL)));
    assert!(a.tools.model3d.open && a.tools.model3d.error.is_none());
    let before = App::new(None).doc.data().loops.len();
    let a = App::new(Some(temp_file("start.svg", SVG)));
    assert!(a.doc.data().loops.len() > before);
    let a = App::new(Some(temp_file("start.unknown", b"not a project")));
    assert!(a.ui.error.is_some());
    assert_eq!(a.doc.data().loops.len(), before);
}

/// "All files" in the dialogs: a file whose suffix no importer claims still imports as the kind the dialog was for.
#[test]
fn files_without_a_known_suffix_import_as_the_dialogs_kind() {
    let mut a = App::new(None);
    let before = a.doc.data().loops.len();
    a.import_file(&temp_file("drawing-no-suffix", SVG));
    assert!(a.doc.data().loops.len() > before, "{:?}", a.ui.error);
    a.import_model(&temp_file("model-no-suffix", STL));
    assert!(a.tools.model3d.open, "{:?}", a.tools.model3d.error);
    a.import_bitmap(&temp_file("picture.jfif", &png()));
    assert!(a.tools.pic.is_open(), "{:?}", a.ui.error);
    let mut a = App::new(None);
    a.import_model(&temp_file("picture-as-model.png", &png()));
    assert!(!a.tools.model3d.open && a.tools.model3d.error.is_some());
}

#[test]
fn import_open_path_is_one_reversible_group() {
    let mut a = App::new(None);
    let before = a.doc.data().loops.len();
    let drawing=patiocnc_core::svg::import(br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path stroke="black" d="M0 0 L50 50"/></svg>"#).unwrap();
    a.place_import(drawing, "line".into());
    let d = a.doc.data();
    assert_eq!(d.loops.len(), before + 1);
    let b = shapes::bbox_many(d.loops[before..].iter()).unwrap();
    assert!((b[0] + b[2] - d.stock.w).abs() < 0.01);
    assert!(d.loops[before].grp.is_some());
    assert!(a.canvas.overlays.open_ends && a.ui.error.is_some());
    assert!(a.doc.undo(Scope::All).is_some());
    assert_eq!(a.doc.data().loops.len(), before);
    assert!(a.doc.redo(Scope::All).is_some());
    assert_eq!(a.doc.data().loops.len(), before + 1);
}
