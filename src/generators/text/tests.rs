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
        assert_eq!(x.pts, y.pts);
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
        for p in l.pts.chunks_exact_mut(2) {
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
        for p in l.pts.chunks_exact_mut(2) {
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
