//! Flipped flute paths in groups: a flip follows its path into nested groups, a copy made unique, out again and out of an older
//! project's groups, and goes with the last copy that is deleted.
use super::flute_flip::{flute_mut, id, project, sel, turned};
use patiocnc_core::commands::{delete_selection, parts as part_cmds};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::Units;
use patiocnc_core::{generate, load_project, parts, project_for_save, save_project};

fn text(d: &Document) -> Vec<String> {
    generate(d.data(), Units::Metric).unwrap().lines.clone()
}

fn flips(d: &Document) -> Vec<ObjectId> {
    let flute = d.data().ops[0].p.flute.as_ref().unwrap();
    flute.flip.clone()
}

/// The three lines with the middle one flipped: lines 2 and 3 in a group, and that group with line 1 in an outer one.
fn nested() -> (Document, Vec<String>, ObjectId) {
    let mut f = project();
    flute_mut(&mut f.data).flip = vec![id(2)];
    let before = generate(&f.data, Units::Metric).unwrap().lines.clone();
    let d = &mut f.data;
    let inner = parts::make_part(d, &sel(&[id(2), id(3)]), "Inner").unwrap();
    let outer = parts::make_part(d, &sel(&[id(1)]), "Outer").unwrap();
    // the inner one goes into the other's Part, where it lies
    let at = d.instances.iter().position(|i| i.id == inner).unwrap();
    let mut child = d.instances.remove(at);
    child.x -= d.instances[0].x;
    child.y -= d.instances[0].y;
    let holder = d.instances[0].part;
    let part = d.parts.iter_mut().find(|p| p.id == holder).unwrap();
    part.children.push(child);
    let doc = Document::new(f, String::new());
    (doc, before, outer)
}

#[test]
fn a_flip_follows_its_path_into_nested_groups_and_out_again() {
    let (mut doc, before, outer) = nested();
    assert_eq!(turned(doc.data()), [false, true, false]);
    assert_eq!(text(&doc), before);

    // saved and opened
    let saved = save_project(&project_for_save(doc.file(), "x")).unwrap();
    let back = load_project(&saved).unwrap();
    assert_eq!(turned(&back.data), [false, true, false]);

    part_cmds::break_into_shapes(&mut doc, &sel(&[outer])).unwrap();
    assert!(doc.data().parts.is_empty() && doc.data().instances.is_empty());
    assert_eq!(turned(doc.data()), [false, true, false]);
    assert_eq!(text(&doc), before);
    let flipped = flips(&doc);
    assert_eq!(flipped.len(), 1, "the flip of the group's shape is gone");
    assert!(doc.data().loops.iter().any(|l| l.id == flipped[0]));

    doc.undo(Scope::All);
    assert_eq!(text(&doc), before);
    assert_eq!(flips(&doc), [id(2)]);
}

#[test]
fn deleting_an_outer_group_takes_the_flips_in_it_along_only_with_its_last_copy() {
    let (mut doc, before, outer) = nested();
    let copy = {
        let mut copied = ObjectId::NONE;
        let sel = sel(&[outer]);
        let out = patiocnc_core::commands::modify::duplicate(&mut doc, &sel).unwrap();
        if let Some(i) = out.value.iter().next() {
            copied = *i;
        }
        copied
    };
    assert_eq!(doc.data().instances.len(), 2);
    delete_selection(&mut doc, &sel(&[copy])).unwrap();
    assert_eq!(flips(&doc), [id(2)]);
    assert_eq!(text(&doc), before);
    delete_selection(&mut doc, &sel(&[outer])).unwrap();
    assert!(doc.data().parts.is_empty());
    assert!(flips(&doc).is_empty());
}

#[test]
fn a_group_of_an_older_project_keeps_its_flips_when_it_is_opened() {
    let mut f = project();
    flute_mut(&mut f.data).flip = vec![id(2)];
    let before = generate(&f.data, Units::Metric).unwrap().lines.clone();
    for l in &mut f.data.loops[1..] {
        l.ug = Some(1);
    }
    let back = load_project(&save_project(&f).unwrap()).unwrap();
    assert_eq!(back.data.parts.len(), 1);
    assert_eq!(turned(&back.data), [false, true, false]);
    assert_eq!(generate(&back.data, Units::Metric).unwrap().lines, before);
}
