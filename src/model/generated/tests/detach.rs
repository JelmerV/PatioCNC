//! Which structural commands take a box's record along and which leave it behind (generators plan, "Persisted contract": a whole
//! set keeps it, remapped to the ids its shapes get; a duplicate of loose shapes has none), and that undo brings a dropped
//! reference back.
use super::*;
use crate::commands;
use crate::document::Document;
use crate::history::Scope;
use crate::selection::Selection;

/// A box of two plates (shapes 7 and 8, group 3) with its record.
fn boxed_doc() -> Document {
    let mut f = crate::shapes::blank_project();
    f.data.loops = vec![plate(7, 3), plate(8, 3)];
    f.data.groups = vec![group(3, Some(boxed(&[7, 8], None)))];
    let doc = Document::new(f, String::new());
    assert_eq!(records(doc.data()), 1, "the record holds");
    doc
}

fn plates() -> Selection {
    [7, 8].into_iter().map(ObjectId::from_wire).collect()
}

/// The records in the drawing and in every Part.
fn records(d: &ProjectData) -> usize {
    d.groups
        .iter()
        .chain(d.parts.iter().flat_map(|p| &p.groups))
        .filter(|g| g.generated.is_some())
        .count()
}

/// [`boxed_doc`] made into a Part: the Part's id and its instance's. The record goes into the Part with its shapes.
fn boxed_part() -> (Document, ObjectId, ObjectId) {
    let mut doc = boxed_doc();
    let inst = commands::parts::make_part(&mut doc, &plates())
        .unwrap()
        .value
        .unwrap();
    let d = doc.data();
    assert_eq!(d.groups.iter().filter(|g| g.generated.is_some()).count(), 0);
    assert_eq!(d.parts[0].groups[0].generated, Some(boxed(&[7, 8], None)));
    let part = d.parts[0].id;
    (doc, part, inst)
}

#[test]
fn breaking_a_part_into_shapes_keeps_its_box() {
    let (mut doc, _, inst) = boxed_part();
    let sel: Selection = [inst].into_iter().collect();
    let made = commands::parts::break_into_shapes(&mut doc, &sel)
        .unwrap()
        .value;
    let d = doc.data();
    assert_eq!(made.len(), 2);
    assert!(
        made.is_disjoint(&plates()),
        "the shapes have ids of their own"
    );
    assert!(d.parts.is_empty());
    let ids: Vec<u64> = d.loops.iter().map(|l| l.id.get()).collect();
    assert_eq!(d.groups[0].generated, Some(boxed(&ids, None)));
    // the shapes are still one group
    let grp = d.loops[0].grp;
    assert!(grp.is_some() && d.loops.iter().all(|l| l.grp == grp));
    doc.undo(Scope::All).unwrap();
    assert_eq!(records(doc.data()), 1);
    assert_eq!(
        doc.data().parts[0].groups[0].generated,
        Some(boxed(&[7, 8], None))
    );
}

#[test]
fn making_a_part_unique_gives_the_copy_a_box_of_its_own() {
    let (mut doc, part, inst) = boxed_part();
    let second = commands::scripted::run(&mut doc, None, |d| {
        crate::parts::duplicate_instance(d, inst, 50.0, 0.0)
    })
    .unwrap()
    .value
    .unwrap();
    let sel: Selection = [second].into_iter().collect();
    let copy = commands::parts::make_unique(&mut doc, &sel)
        .unwrap()
        .value
        .unwrap();
    let d = doc.data();
    let groups = |id: ObjectId| &d.parts.iter().find(|p| p.id == id).unwrap().groups;
    assert_eq!(groups(part)[0].generated, Some(boxed(&[7, 8], None)));
    assert_eq!(groups(copy).len(), 1);
    let own = d.parts.iter().find(|p| p.id == copy).unwrap();
    let ids: Vec<u64> = own.loops.iter().map(|l| l.id.get()).collect();
    assert!(ids.iter().all(|id| ![7, 8].contains(id)));
    assert_eq!(groups(copy)[0].generated, Some(boxed(&ids, None)));
}

#[test]
fn a_duplicate_of_a_whole_box_is_loose_shapes() {
    let mut doc = boxed_doc();
    let copies = commands::modify::duplicate(&mut doc, &plates())
        .unwrap()
        .value;
    let d = doc.data();
    assert_eq!((copies.len(), d.loops.len()), (2, 4));
    assert_eq!(d.groups[0].generated, Some(boxed(&[7, 8], None)));
    assert_eq!(records(d), 1, "the copy has no record");
    assert!(d
        .loops
        .iter()
        .filter(|l| copies.contains(&l.id))
        .all(|l| l.grp != Some(3)));
}

#[test]
fn a_part_edit_session_keeps_the_box_until_a_plate_goes() {
    let (mut doc, _, inst) = boxed_part();
    // opened and closed with nothing changed: the shapes keep their ids, and the record
    let sub = crate::parts::edit_session(doc.data(), inst).unwrap();
    commands::parts::commit_session(&mut doc, inst, "Box", &sub).unwrap();
    assert_eq!(
        doc.data().parts[0].groups[0].generated,
        Some(boxed(&[7, 8], None))
    );
    // a plate deleted in the session: the record no longer names the group's shapes
    let mut sub = crate::parts::edit_session(doc.data(), inst).unwrap();
    sub.loops.retain(|l| l.id.get() != 8);
    commands::parts::commit_session(&mut doc, inst, "Box", &sub).unwrap();
    let d = doc.data();
    assert_eq!(d.parts[0].loops.len(), 1);
    assert_eq!(records(d), 0);
    doc.undo(Scope::All).unwrap();
    assert_eq!(records(doc.data()), 1);
}

#[test]
fn undo_after_deleting_a_texts_source_brings_the_link_back() {
    let mut g = group(9, None);
    g.text = Some(
        serde_json::from_value(serde_json::json!({
            "content": "Hi", "font": "No Such Font", "size": 5.0, "spacing": 0.0, "align": "Left",
            "flow": "Shape", "path_src": 42
        }))
        .unwrap(),
    );
    let mut f = crate::shapes::blank_project();
    f.data.loops = vec![plate(42, 1), plate(43, 9)];
    f.data.groups = vec![group(1, None), g];
    let mut doc = Document::new(f, String::new());
    let src = |doc: &Document| {
        let g = doc.data().groups.iter().find(|g| g.id == 9).unwrap();
        g.text.as_ref().unwrap().path_src
    };
    let source = ObjectId::from_wire(42);
    assert_eq!(src(&doc), Some(source));
    let sel: Selection = [source].into_iter().collect();
    commands::delete_selection(&mut doc, &sel).unwrap();
    assert_eq!(src(&doc), None, "the source is gone");
    doc.undo(Scope::All).unwrap();
    assert_eq!(src(&doc), Some(source));
    assert_eq!(doc.data().loops.len(), 2);
    doc.redo(Scope::All).unwrap();
    assert_eq!(src(&doc), None);
}
