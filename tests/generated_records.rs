//! Ext 5g: the saved record of a generated set through the commands. It round-trips through a saved file; a project without
//! records saves as before; deleting part of a set detaches it (and undo brings the record back); a copy of a plate is loose
//! and leaves the original set alone; a Part keeps the record of the set it was made from; a copied text does not follow the
//! original's shape.
use patiocnc_core::commands::{delete_selection, modify, parts};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{
    BoxRecord, Generated, PlateRef, ProjectData, ProjectFile, SavedSettings, SavedValue, ShapeGroup,
};
use patiocnc_core::selection::Selection;
use patiocnc_core::{load_project, save_project, shapes};

/// Three plates of group 3 with a box record naming them, and a loose square.
fn file() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.loops.clear();
    for k in 0..3 {
        let x = 40.0 * k as f64;
        let mut l = shapes::new_rect([x, 0.0], [x + 30.0, 20.0], 0.0, None);
        l.grp = Some(3);
        d.loops.push(l);
    }
    d.loops
        .push(shapes::new_rect([200.0, 0.0], [210.0, 10.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let mut settings = SavedSettings::new();
    settings.insert("width".into(), SavedValue::Number(100.0));
    let plates = d.loops[..3]
        .iter()
        .enumerate()
        .map(|(panel, l)| PlateRef {
            panel,
            outline: l.id,
            holes: Vec::new(),
        })
        .collect();
    d.groups.push(ShapeGroup {
        id: 3,
        name: "Box".into(),
        locked: false,
        text: None,
        linked: None,
        generated: Some(Generated::Box(BoxRecord {
            v: 1,
            settings,
            plates,
            cut: None,
            follow: true,
            t: 12.0,
            dia: None,
        })),
    });
    f
}

fn record(d: &ProjectData) -> Option<&Generated> {
    d.groups.iter().find(|g| g.id == 3)?.generated.as_ref()
}

fn plates(d: &ProjectData) -> Vec<ObjectId> {
    d.loops
        .iter()
        .filter(|l| l.grp == Some(3))
        .map(|l| l.id)
        .collect()
}

#[test]
fn a_record_round_trips_through_a_saved_file() {
    let f = file();
    let s = save_project(&f).unwrap();
    assert!(
        s.contains("\"kind\": \"box\"") || s.contains("\"kind\":\"box\""),
        "{s}"
    );
    let back = load_project(&s).unwrap();
    assert_eq!(record(&back.data), record(&f.data));
    assert_eq!(
        save_project(&back).unwrap(),
        s,
        "a second save is byte-identical"
    );
    // without records nothing new is written
    let mut plain = file();
    plain.data.groups[0].generated = None;
    let s = save_project(&plain).unwrap();
    assert!(!s.contains("generated") && !s.contains("path_src"), "{s}");
}

#[test]
fn deleting_a_plate_detaches_the_set_and_undo_brings_the_record_back() {
    let mut doc = Document::new(file(), String::new());
    let before = doc.data().clone();
    let first = plates(&before)[0];
    delete_selection(&mut doc, &Selection::from([first])).unwrap();
    assert_eq!(plates(doc.data()).len(), 2);
    assert_eq!(record(doc.data()), None, "the set lost a plate: detached");
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before);
    assert!(record(doc.data()).is_some());
}

#[test]
fn a_copy_of_a_plate_is_loose_and_the_set_keeps_its_record() {
    let mut doc = Document::new(file(), String::new());
    let first = plates(doc.data())[0];
    let copy = modify::duplicate(&mut doc, &Selection::from([first]))
        .unwrap()
        .value;
    let d = doc.data();
    let copy_id = copy.iter().next().copied().unwrap();
    let c = d.loops.iter().find(|l| l.id == copy_id).unwrap();
    assert_eq!(c.grp, None, "the copy is a loose shape");
    assert_eq!(plates(d).len(), 3);
    assert!(record(d).is_some(), "the original set still holds");
}

#[test]
fn a_part_made_from_the_whole_set_keeps_its_record() {
    let mut doc = Document::new(file(), String::new());
    let all: Selection = plates(doc.data()).into_iter().collect();
    parts::make_part(&mut doc, &all).unwrap();
    let d = doc.data();
    assert!(plates(d).is_empty());
    let part = &d.parts[0];
    let g = part.groups.iter().find(|g| g.generated.is_some());
    let named = g.and_then(|g| g.generated.as_ref()).map(Generated::shapes);
    let own: Vec<ObjectId> = part.loops.iter().map(|l| l.id).collect();
    assert_eq!(named, Some(own), "the record names the Part's own shapes");
}

#[test]
fn some_plates_of_a_set_do_not_become_a_part() {
    let mut doc = Document::new(file(), String::new());
    let before = doc.data().clone();
    let first = Selection::from([plates(doc.data())[0]]);
    assert!(patiocnc_core::why::make_part(doc.data(), &first).is_some());
    let made = parts::make_part(&mut doc, &first).unwrap().value;
    assert_eq!(made, None, "the set stays whole (G13)");
    assert_eq!(*doc.data(), before);
}

#[test]
fn a_copied_text_does_not_follow_the_originals_shape() {
    let mut f = file();
    let src = f.data.loops[3].id;
    let mut letter = shapes::new_rect([0.0, 50.0], [5.0, 58.0], 0.0, None);
    letter.grp = Some(9);
    f.data.loops.push(letter);
    patiocnc_core::ids::normalize(&mut f.data);
    let letter = f.data.loops.last().map(|l| l.id).unwrap();
    let spec = serde_json::from_value(serde_json::json!({
        "content": "A", "font": "Hack", "size": 8.0, "spacing": 0.0, "align": "Left",
        "flow": "Shape", "path_src": src.get()
    }))
    .unwrap();
    f.data.groups.push(ShapeGroup {
        id: 9,
        name: "Text: A".into(),
        locked: false,
        text: Some(spec),
        linked: None,
        generated: None,
    });
    let mut doc = Document::new(f, String::new());
    modify::duplicate(&mut doc, &Selection::from([letter])).unwrap();
    let d = doc.data();
    let srcs: Vec<Option<ObjectId>> = d
        .groups
        .iter()
        .filter_map(|g| g.text.as_ref())
        .map(|t| t.path_src)
        .collect();
    assert_eq!(
        srcs,
        [Some(src), None],
        "the original follows, the copy does not"
    );
}
