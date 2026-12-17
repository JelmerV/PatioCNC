use super::*;
use patiocnc_core::history::Scope;
#[test]
fn import_suffixes() {
    for p in ["a.SvG", "x.svgZ", "a.DXF"] {
        assert_eq!(imports::kind(p), Some(Kind::Drawing));
    }
    for p in ["a.PNG", "x.jpg", "a.JpEg", "a.bmp"] {
        assert_eq!(imports::kind(p), Some(Kind::Bitmap));
    }
    for p in ["a.OBJ", "x.stl"] {
        assert_eq!(imports::kind(p), Some(Kind::Model));
    }
    assert_eq!(imports::kind("a.svg.tmp"), None);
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
