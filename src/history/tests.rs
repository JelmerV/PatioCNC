use super::*;
use crate::shapes;

fn project_with_a_circle() -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.loops.push(shapes::new_circle([20.0, 20.0], 5.0, None));
    d
}

#[test]
fn an_edit_of_any_one_compared_field_is_one_undo_step() {
    let mut d = project_with_a_circle();
    let old = d.clone();
    let mut h = History::default();
    let mut sel = journal::Selection::new();
    d.stock.w += 10.0;
    let new = d.clone();
    let changes = crate::document::delta::derive(&old, &new);
    let _ = h.record_changes(&mut d, &mut sel, "Widen stock", changes);
    assert_eq!(h.undo_len(), 1);
    assert!(h.can_undo(Scope::All));
    let changed = h.step(&mut d, &mut sel, Scope::All, true).unwrap();
    assert!(changed.is_some());
    assert_eq!(d.stock.w, old.stock.w);
    let changed = h.step(&mut d, &mut sel, Scope::All, false).unwrap();
    assert!(changed.is_some());
    assert_eq!(d.stock.w, new.stock.w);
}

#[test]
fn steps_carry_their_names_to_redo_and_back() {
    let mut d = project_with_a_circle();
    let mut h = History::default();
    let mut sel = journal::Selection::new();
    let before = d.clone();
    shapes::translate(&mut d.loops[0], 5.0, 0.0);
    let changes = crate::document::delta::derive(&before, &d);
    let _ = h.record_changes(&mut d, &mut sel, "Move circle", changes);
    assert_eq!(h.undo_label(0, &d), "Move circle");
    let _ = h.step(&mut d, &mut sel, Scope::All, true).unwrap();
    assert_eq!(h.redo_label(0), "Move circle");
}
