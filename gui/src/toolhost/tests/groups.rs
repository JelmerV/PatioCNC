//! The design tools' windows on the shapes of groups.
use super::*;
use patiocnc_core::commands::groups;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::selection::Selection;

/// The rectangle and circle of [`app`], with the rectangle alone or both in a group, which is selected.
fn grouped(both: bool) -> (App, ObjectId) {
    let mut a = app();
    let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
    let sel: Selection = ids.iter().copied().collect();
    let made = groups::group(&mut a.doc, &sel).unwrap();
    let g = *made.value.selection.first().unwrap();
    if !both {
        groups::remove_from_group(&mut a.doc, &[ids[1]].into()).unwrap();
    }
    a.doc.set_selection([g].into());
    (a, g)
}

fn shown(a: &App) -> String {
    let d = &offset::DESCRIPTOR;
    let avail = offset::OFFSET.available(&a.tool_ctx(d));
    status(a, d, &avail)
}

#[test]
fn the_window_shows_and_changes_the_shapes_of_a_group() {
    let (mut a, g) = grouped(true);
    set(&mut a, offset::KEEP, FieldValue::Bool(true));
    frame(&mut a);
    assert_eq!(shown(&a), "2 shapes selected.");
    let ghost = a.canvas.ghost.loops.clone();
    assert_eq!(ghost.len(), 2, "one result per shape");
    assert!(a.canvas.ghost.hide_placed.is_empty(), "both stay");
    let steps = a.doc.history().undo_len();
    let before = a.doc.data().clone();
    assert!(a.apply_shape_tool(offset::ID));
    let d = a.doc.data();
    assert!(d.loops.is_empty());
    let new: Vec<_> = d.parts[0].loops[2..].iter().map(|l| &l.pts).collect();
    assert_eq!(new, ghost.iter().map(|l| &l.pts).collect::<Vec<_>>());
    assert_eq!(*a.doc.selection(), [g].into(), "the group stays selected");
    assert_eq!(a.doc.history().undo_len(), steps + 1);
    a.do_undo();
    assert_eq!(a.doc.data().parts, before.parts);
}

#[test]
fn a_preview_fades_the_shapes_of_a_group_it_replaces() {
    let (mut a, _) = grouped(false);
    set(&mut a, offset::KEEP, FieldValue::Bool(false));
    frame(&mut a);
    let source = a.doc.data().parts[0].loops[0].id;
    assert_eq!(a.canvas.ghost.hide_placed, [source].into());
    assert!(a.canvas.ghost.hide.is_empty(), "the loose circle stays");
}

#[test]
fn a_linked_group_is_refused_in_the_window_with_what_to_do() {
    let (mut a, g) = grouped(true);
    groups::duplicate_linked(&mut a.doc, &[g].into(), [0.0, 50.0]).unwrap();
    a.doc.set_selection([g].into());
    frame(&mut a);
    assert!(a.canvas.ghost.loops.is_empty());
    let before = a.doc.data().clone();
    assert!(!a.apply_shape_tool(offset::ID));
    assert!(*a.doc.data() == before);
    let why = a.tools.note_for("offset").unwrap();
    assert!(why.contains("linked copies"), "{why}");
    let why = (action(ActionId::LinkedOffset).why)(&a).unwrap();
    assert!(why.contains("linked copies"), "{why}");
}

#[test]
fn a_linked_offset_of_the_shape_of_a_group_goes_into_it() {
    let (mut a, _) = grouped(false);
    let source = a.doc.data().parts[0].loops[0].id;
    assert_eq!(a.linked_outline_source(), Ok(source));
    a.run_action(&egui::Context::default(), ActionId::LinkedOffset);
    let feature = a.tools.tile_fill.feature();
    patiocnc_core::commands::linked::put(&mut a.doc, None, feature, None)
        .unwrap()
        .value
        .unwrap();
    let p = &a.doc.data().parts[0];
    assert_eq!((p.loops.len(), p.groups.len()), (2, 1));
    // two shapes are no single outline
    let (a, _) = grouped(true);
    assert!((action(ActionId::LinkedOffset).why)(&a).is_some());
}

#[test]
fn a_group_with_too_many_shapes_gets_no_preview() {
    let (mut a, _) = grouped(true);
    a.edit(None, |d| {
        let one = d.parts[0].loops[0].clone();
        for _ in 0..crate::preview::MAX_SHAPES {
            let mut l = one.clone();
            l.id = patiocnc_core::ids::fresh(d);
            d.parts[0].loops.push(l);
        }
    });
    frame(&mut a);
    assert!(a.canvas.ghost.loops.is_empty() && a.canvas.ghost.note.is_some());
}
