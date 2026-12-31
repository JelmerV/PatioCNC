//! Ext 5i: a text along a shape follows that shape when it moves or is edited (one step, ids kept, undo exact); a source
//! that is gone detaches the text; a font that is not there keeps the letters and the edit; Edit text through the registry
//! gives what `relay_group` gives; in a Part, the text follows its source there.
use super::*;
use crate::commands::{delete_selection, edit_shapes, translate_selection};
use crate::document::Document;
use crate::generators::{follow_edit, Assets, InstanceKey, Limits, Request, REGISTRY};
use crate::history::Scope;
use crate::ids::ObjectId;
use crate::model::{ProjectFile, TextSpec};
use crate::selection::Selection;
use crate::settings::FieldValue;
use crate::shapes::{self, S};
use crate::text::Align;

const GID: i64 = 1;

fn futural() -> (&'static str, &'static str) {
    crate::linetext::fonts()[0]
}

/// A 100 × 60 rectangle and the text "HELLO" set along its inside in `font` (a single-line font, or the bundled Inter).
fn project(font: &str) -> (ProjectFile, ObjectId) {
    let mut f = shapes::blank_project();
    f.data.loops = vec![
        shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
        LoopData {
            grp: Some(GID),
            ..shapes::new_rect([0.0, 0.0], [1.0, 1.0], 0.0, None)
        },
    ];
    crate::ids::normalize(&mut f.data);
    let src = f.data.loops[0].id;
    let path = shape_path(&f.data.loops, &[], src).unwrap();
    f.data.groups = vec![ShapeGroup {
        id: GID,
        name: "Text: HELLO".into(),
        locked: false,
        text: Some(TextSpec {
            content: "HELLO".into(),
            font: font.into(),
            size: 8.0,
            spacing: 0.0,
            word_spacing: 0.0,
            kerning: false,
            align: Align::Left,
            flow: Flow::Shape,
            radius: 3.0,
            arc_deg: 90.0,
            arc_in: false,
            fit_width: 0.0,
            shadow: [0.0, 0.0],
            path,
            outside: false,
            path_src: Some(src),
        }),
        linked: None,
        generated: None,
    }];
    let data = crate::generators::Fonts.font(font).unwrap();
    relay_group(&mut f.data, GID, relay_font(&data, font), "HELLO", None).unwrap();
    (f, src)
}

fn letters(d: &ProjectData) -> Vec<&LoopData> {
    d.loops.iter().filter(|l| l.grp == Some(GID)).collect()
}

fn spec(d: &ProjectData) -> &TextSpec {
    d.groups[0].text.as_ref().unwrap()
}

/// The letters `d`'s text gets when set again along its source as it is now, by the Text tool's own rules.
fn expected(d: &ProjectData) -> Vec<LoopData> {
    let mut e = d.clone();
    let s = spec(d);
    let src = s.path_src.unwrap();
    let path = shape_path(&e.loops, &e.groups, src).unwrap();
    e.groups[0].text.as_mut().unwrap().path = path;
    let font = crate::generators::Fonts.font(&s.font).unwrap();
    relay_group(&mut e, GID, relay_font(&font, &s.font), &s.content, None).unwrap();
    letters(&e).into_iter().cloned().collect()
}

fn same_letters(a: &[&LoopData], b: &[LoopData]) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert_eq!(*x.pts, *y.pts);
    }
}

fn one(id: ObjectId) -> Selection {
    std::iter::once(id).collect()
}

#[test]
fn a_text_along_a_shape_follows_it_when_it_moves_in_one_step() {
    for font in [futural().1, "Inter"] {
        let (f, src) = project(font);
        let mut doc = Document::new(f, String::new());
        let before = doc.data().clone();
        let ids: Vec<ObjectId> = letters(&before).iter().map(|l| l.id).collect();
        let steps = doc.history().undo_len();
        translate_selection(&mut doc, &one(src), 10.0, 5.0).unwrap();
        assert_eq!(doc.history().undo_len(), steps + 1, "{font}: one step");
        let d = doc.data();
        let now: Vec<ObjectId> = letters(d).iter().map(|l| l.id).collect();
        assert_eq!(now, ids, "{font}: the letters keep their ids");
        for (a, b) in letters(d).iter().zip(letters(&before)) {
            for (p, q) in a.pts.chunks_exact(2).zip(b.pts.chunks_exact(2)) {
                assert!((p[0] - q[0] - (10.0 * S) as i64).abs() <= 2, "{font}");
                assert!((p[1] - q[1] - (5.0 * S) as i64).abs() <= 2, "{font}");
            }
        }
        assert_eq!(
            spec(d).path[0],
            [10.0, 5.0],
            "{font}: the path is the shape's now"
        );
        doc.undo(Scope::All);
        let back = ProjectData {
            sid: before.sid,
            ..doc.data().clone()
        };
        assert_eq!(
            back, before,
            "{font}: undo puts the shape and the text back together"
        );
    }
}

#[test]
fn a_text_follows_its_shape_edited_point_by_point() {
    let (f, src) = project(futural().1);
    let mut doc = Document::new(f, String::new());
    // the rectangle made twice as wide
    edit_shapes(&mut doc, None, &one(src), false, |l| {
        for p in l.pts.moving().chunks_exact_mut(2) {
            p[0] *= 2;
        }
    })
    .unwrap();
    let d = doc.data();
    assert_eq!(spec(d).path, shape_path(&d.loops, &d.groups, src).unwrap());
    same_letters(&letters(d), &expected(d));
}

#[test]
fn a_text_whose_shape_is_deleted_keeps_its_letters_and_no_longer_follows() {
    let (f, src) = project(futural().1);
    let mut doc = Document::new(f, String::new());
    let before: Vec<LoopData> = letters(doc.data()).into_iter().cloned().collect();
    delete_selection(&mut doc, &one(src)).unwrap();
    let d = doc.data();
    assert_eq!(spec(d).path_src, None, "detached");
    same_letters(&letters(d), &before);
}

#[test]
fn a_font_that_is_not_here_keeps_the_letters_and_the_edit() {
    let (mut f, src) = project(futural().1);
    f.data.groups[0].text.as_mut().unwrap().font = "No Such Font 5i".into();
    let mut doc = Document::new(f, String::new());
    let before: Vec<LoopData> = letters(doc.data()).into_iter().cloned().collect();
    translate_selection(&mut doc, &one(src), 10.0, 0.0).unwrap();
    let d = doc.data();
    assert_eq!(d.loops[0].pts[0], (10.0 * S) as i64, "the shape moved");
    same_letters(&letters(d), &before);
    // asked for explicitly, the note says why
    let key = InstanceKey::drawing(TEXTS.descriptor().id, GID);
    let o = crate::commands::regen::regenerate(&mut doc, None, &[key.into()]).unwrap();
    let note = o.value.unwrap().note().unwrap_or_default();
    assert!(note.contains("No Such Font 5i"), "{note}");
}

#[test]
fn edit_text_through_the_registry_is_what_relay_group_gives() {
    let (f, _) = project(futural().1);
    let mut doc = Document::new(f, String::new());
    let mut want = doc.data().clone();
    let (line, label) = futural();
    relay_group(
        &mut want,
        GID,
        RelayFont::Line { id: line },
        "HI THERE",
        Some(RelayFont::Line { id: line }),
    )
    .unwrap();
    let mut v = Values::defaults(FIELDS);
    let ctx = crate::settings::FieldContext::default();
    v.set(CONTENT, FieldValue::Text("HI THERE".into()), &ctx)
        .unwrap();
    v.set(FONT, FieldValue::Text(label.into()), &ctx).unwrap();
    let request = Request {
        key: InstanceKey::drawing(TEXTS.descriptor().id, GID),
        params: Some(v),
    };
    let steps = doc.history().undo_len();
    crate::commands::regen::regenerate(&mut doc, None, &[request])
        .unwrap()
        .value
        .unwrap();
    assert_eq!(doc.history().undo_len(), steps + 1);
    let d = doc.data();
    same_letters(
        &letters(d),
        &letters(&want).into_iter().cloned().collect::<Vec<_>>(),
    );
    assert_eq!(spec(d).content, "HI THERE");
    assert_eq!(d.groups[0].name, want.groups[0].name);
}

#[test]
fn in_a_part_the_text_follows_its_shape_there() {
    let (f, _) = project(futural().1);
    let mut d = f.data;
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    crate::parts::make_part(&mut d, &all, "Sign").unwrap();
    let def = d.parts.last().unwrap().id;
    let mut staged = d.clone();
    let part = staged.parts.iter_mut().find(|p| p.id == def).unwrap();
    let src = part
        .loops
        .iter()
        .find(|l| l.grp.is_none())
        .map(|l| l.id)
        .unwrap();
    for l in part.loops.iter_mut().filter(|l| l.id == src) {
        for p in l.pts.moving().chunks_exact_mut(2) {
            p[1] *= 2;
        }
    }
    let never = std::sync::atomic::AtomicBool::new(false);
    let r = follow_edit(REGISTRY, &d, &mut staged, &[], &never, Limits::default()).unwrap();
    assert_eq!(r.changed.len(), 1, "{r:?}");
    let part = staged.parts.iter().find(|p| p.id == def).unwrap();
    let text = part.groups.iter().find_map(|g| g.text.as_ref()).unwrap();
    assert_eq!(
        text.path,
        shape_path(&part.loops, &part.groups, src).unwrap(),
        "the text's path is its source's in the Part"
    );
}

#[test]
fn a_text_that_follows_keeps_what_the_person_set_on_its_letters() {
    let (f, src) = project(futural().1);
    let mut doc = Document::new(f, String::new());
    let ids: Vec<ObjectId> = letters(doc.data()).iter().map(|l| l.id).collect();
    crate::commands::scripted::run(&mut doc, None, |d| {
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(GID)) {
            if l.id == ids[0] {
                l.name = "Greeting".into();
            }
            if l.id == ids[1] {
                (l.start, l.hide) = (shapes::places::round(l, 0.5), true);
            }
        }
    })
    .unwrap();
    let before = doc.data().clone();
    translate_selection(&mut doc, &one(src), 10.0, 5.0).unwrap();
    let d = doc.data();
    assert_ne!(letters(d)[0].pts, letters(&before)[0].pts, "it followed");
    let set =
        |d: &ProjectData| -> Vec<(ObjectId, String, Option<crate::model::Place>, bool, bool)> {
            letters(d)
                .iter()
                .map(|l| (l.id, l.name.clone(), l.start, l.hide, l.lock))
                .collect()
        };
    assert_eq!(set(d), set(&before));
    assert_eq!(letters(d)[0].name, "Greeting");
}

#[test]
fn letters_moved_or_edited_by_hand_stay_and_the_text_follows_no_longer() {
    for edit in ["moved", "edited"] {
        let (f, src) = project(futural().1);
        let mut doc = Document::new(f, String::new());
        let first = letters(doc.data())[0].id;
        crate::commands::scripted::run(&mut doc, None, |d| {
            for l in d.loops.iter_mut().filter(|l| l.grp == Some(GID)) {
                match edit {
                    "moved" => shapes::translate(l, 0.0, 3.0),
                    _ if l.id == first => l.pts.moving()[1] += S as i64,
                    _ => {}
                }
            }
        })
        .unwrap();
        let before: Vec<LoopData> = letters(doc.data()).into_iter().cloned().collect();
        let steps = doc.history().undo_len();
        translate_selection(&mut doc, &one(src), 10.0, 5.0).unwrap();
        let d = doc.data();
        assert_eq!(doc.history().undo_len(), steps + 1, "{edit}");
        same_letters(&letters(d), &before);
        assert_eq!(spec(d).path_src, None, "{edit}: it follows no longer");
        // and stays so: the next move of the shape is the shape's alone
        translate_selection(&mut doc, &one(src), 10.0, 5.0).unwrap();
        same_letters(&letters(doc.data()), &before);
    }
}

#[test]
fn a_text_moved_together_with_its_shape_goes_on_following() {
    let (f, src) = project(futural().1);
    let mut doc = Document::new(f, String::new());
    let all: Selection = doc.data().loops.iter().map(|l| l.id).collect();
    translate_selection(&mut doc, &all, 20.0, 0.0).unwrap();
    assert_eq!(spec(doc.data()).path_src, Some(src));
    same_letters(&letters(doc.data()), &expected(doc.data()));
    translate_selection(&mut doc, &one(src), 0.0, 7.0).unwrap();
    assert_eq!(spec(doc.data()).path_src, Some(src));
    same_letters(&letters(doc.data()), &expected(doc.data()));
}

#[test]
fn what_a_following_text_has_to_say_reaches_the_document_once_per_step() {
    // letters moved by hand: the next move of the shape says the text follows no longer, once
    let (f, src) = project(futural().1);
    let mut doc = Document::new(f, String::new());
    crate::commands::scripted::run(&mut doc, None, |d| {
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(GID)) {
            shapes::translate(l, 0.0, 3.0);
        }
    })
    .unwrap();
    assert_eq!(doc.take_follow_note(), None, "nothing to say yet");
    translate_selection(&mut doc, &one(src), 10.0, 5.0).unwrap();
    let note = doc.take_follow_note().unwrap_or_default();
    assert!(note.contains("no longer follows the shape"), "{note}");
    assert_eq!(doc.take_follow_note(), None, "said once");
    translate_selection(&mut doc, &one(src), 10.0, 5.0).unwrap();
    assert_eq!(doc.take_follow_note(), None, "it no longer follows");

    // a font that is not here, through each kind of command that edits a shape
    let (mut f, src) = project(futural().1);
    f.data.groups[0].text.as_mut().unwrap().font = "No Such Font 5i".into();
    let mut doc = Document::new(f, String::new());
    translate_selection(&mut doc, &one(src), 10.0, 0.0).unwrap();
    let note = doc.take_follow_note().unwrap_or_default();
    assert!(note.contains("No Such Font 5i"), "{note}");
    edit_shapes(&mut doc, None, &one(src), false, |l| {
        l.pts.moving()[0] += 500
    })
    .unwrap();
    assert!(doc.take_follow_note().is_some(), "a point edit");
    crate::commands::scripted::run(&mut doc, None, |d| d.loops[0].pts.moving()[0] += 500).unwrap();
    assert!(
        doc.take_follow_note().is_some(),
        "a command on a working copy"
    );
    // a drag says it when it ends, not every frame
    for _ in 0..3 {
        crate::commands::drag_selection(&mut doc, &one(src), 1.0, 0.0).unwrap();
        assert_eq!(doc.take_follow_note(), None, "the gesture is open");
    }
    doc.end_continuous();
    let note = doc.take_follow_note().unwrap_or_default();
    assert!(note.contains("No Such Font 5i"), "{note}");
    assert_eq!(doc.take_follow_note(), None);
    // a drag taken back has nothing to say
    crate::commands::drag_selection(&mut doc, &one(src), 1.0, 0.0).unwrap();
    doc.cancel_continuous();
    assert_eq!(doc.take_follow_note(), None);
}

#[test]
fn a_drag_of_the_shape_keeps_the_text_following_and_is_one_step() {
    for font in [futural().1, "Inter"] {
        let (f, src) = project(font);
        let mut doc = Document::new(f, String::new());
        let before = doc.data().clone();
        let steps = doc.history().undo_len();
        for _ in 0..4 {
            crate::commands::drag_selection(&mut doc, &one(src), 2.5, 1.0).unwrap();
            same_letters(&letters(doc.data()), &expected(doc.data()));
        }
        doc.end_continuous();
        assert_eq!(doc.take_follow_note(), None, "{font}");
        assert_eq!(doc.history().undo_len(), steps + 1, "{font}: one step");
        let d = doc.data();
        assert_eq!(spec(d).path_src, Some(src));
        assert_eq!(spec(d).path[0], [10.0, 4.0], "{font}");
        doc.undo(Scope::All);
        let back = ProjectData {
            sid: before.sid,
            ..doc.data().clone()
        };
        assert_eq!(back, before, "{font}: one undo takes the whole drag back");
    }
}
