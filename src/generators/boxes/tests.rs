//! Ext 5h: a box follows the thickness plate by plate, wherever each plate stands; a plate changed by hand is detached; new
//! settings remake the box (plates added or removed) and are saved; a box kept as made does not follow; undo is one step.
use super::*;
use crate::commands::project::set_stock;
use crate::commands::regen::regenerate;
use crate::document::Document;
use crate::generators::{InstanceKey, Request};
use crate::history::Scope;
use crate::settings::FieldValue;
use crate::tools::{ShapeTool, ToolContext};

/// A box 120 × 80 × 100 for 12 mm stock, with its outside cut.
fn doc() -> (Document, i64) {
    doc_with(&[])
}

/// [`doc`] with more of the Box form set.
fn doc_with(more: &[(&str, FieldValue)]) -> (Document, i64) {
    let mut f = crate::shapes::blank_project();
    f.data.loops.clear();
    f.data.stock.t = 12.0;
    f.data.stock.w = 600.0;
    let mut doc = Document::new(f, String::new());
    let mut v = Values::defaults(tool::FIELDS);
    let ctx = FieldContext::default();
    v.set(tool::WIDTH, FieldValue::Length(120.0), &ctx).unwrap();
    v.set(tool::DEPTH, FieldValue::Length(80.0), &ctx).unwrap();
    v.set(tool::HEIGHT, FieldValue::Length(100.0), &ctx)
        .unwrap();
    for (k, x) in more {
        v.set(k, x.clone(), &ctx).unwrap();
    }
    let plan = tool::BOX.plan(&ToolContext::of(&doc), &v).unwrap();
    crate::commands::tools::commit(&mut doc, &plan).unwrap();
    let key = doc.data().groups.last().map(|g| g.id).unwrap();
    (doc, key)
}

fn record(d: &ProjectData, key: i64) -> Option<BoxRecord> {
    match &d.groups.iter().find(|g| g.id == key)?.generated {
        Some(Generated::Box(b)) => Some(b.clone()),
        _ => None,
    }
}

fn thickness(doc: &mut Document, t: f64) -> Option<String> {
    let mut s = doc.data().stock.clone();
    s.t = t;
    set_stock(doc, s, false).unwrap().value
}

/// Each plate of the record is the box's plate for its settings and thickness, wherever it stands.
fn plates_fit(d: &ProjectData, key: i64) -> bool {
    let Some(rec) = record(d, key) else {
        return false;
    };
    let v = Values::from_saved(tool::FIELDS, &rec.settings, &FieldContext::default());
    let p = tool::Boxes::params(&v).unwrap();
    let panels = crate::joints::box_panels(tool::spec_of(&p, rec.t)).unwrap();
    let (up, _) = tool::plates(&panels, None, &[]);
    rec.plates.iter().all(|pr| {
        let set: Vec<&LoopData> = std::iter::once(pr.outline)
            .chain(pr.holes.iter().copied())
            .filter_map(|id| d.loops.iter().find(|l| l.id == id))
            .collect();
        locate(&up[pr.panel], &set).is_some()
    })
}

fn members(d: &ProjectData, key: i64) -> Vec<ObjectId> {
    d.loops
        .iter()
        .filter(|l| l.grp == Some(key))
        .map(|l| l.id)
        .collect()
}

#[test]
fn the_box_tool_saves_a_record_and_the_box_follows_the_thickness() {
    let (mut doc, key) = doc();
    let before = doc.data().clone();
    let rec = record(&before, key).unwrap();
    assert_eq!((rec.t, rec.plates.len(), rec.follow), (12.0, 5, true));
    assert!(plates_fit(&before, key));
    let steps = doc.history().undo_len();
    assert_eq!(thickness(&mut doc, 9.0), None);
    let d = doc.data();
    assert_eq!(doc.history().undo_len(), steps + 1, "one step");
    assert_eq!(
        members(d, key),
        members(&before, key),
        "every plate keeps its ids"
    );
    assert_eq!(record(d, key).map(|r| r.t), Some(9.0));
    assert!(plates_fit(d, key), "made again for 9 mm");
    let cut = rec.cut.and_then(|c| d.ops.iter().find(|o| o.id == c));
    assert!(cut.is_some_and(|o| (o.p.depth - (9.0 + CUT_BELOW)).abs() < 1e-9));
    doc.undo(Scope::All);
    assert_eq!(
        *doc.data(),
        before,
        "stock, plates, cut and record come back together"
    );
}

#[test]
fn a_plate_moved_and_turned_on_its_own_is_made_again_where_it_stands() {
    let (mut doc, key) = doc();
    let rec = record(doc.data(), key).unwrap();
    let plate = rec.plates[1].outline;
    let sel = crate::selection::Selection::from([plate]);
    crate::commands::modify::rotate(&mut doc, &sel, [10.0, 10.0], 37.0).unwrap();
    let centre = |d: &ProjectData| {
        let b = crate::shapes::bbox(d.loops.iter().find(|l| l.id == plate).unwrap()).unwrap();
        [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
    };
    let was = centre(doc.data());
    assert_eq!(thickness(&mut doc, 9.0), None);
    let d = doc.data();
    assert!(plates_fit(d, key));
    let now = centre(d);
    assert!(
        (now[0] - was[0]).hypot(now[1] - was[1]) < 5.0,
        "{was:?} {now:?}"
    );
    // and back: where it was
    thickness(&mut doc, 12.0);
    let back = centre(doc.data());
    assert!(
        (back[0] - was[0]).hypot(back[1] - was[1]) < 0.01,
        "{was:?} {back:?}"
    );
}

#[test]
fn a_plate_changed_by_hand_leaves_the_box_and_the_rest_follows() {
    let (mut doc, key) = doc();
    let rec = record(doc.data(), key).unwrap();
    let plate = rec.plates[0].outline;
    crate::commands::edit_shapes(
        &mut doc,
        None,
        &crate::selection::Selection::from([plate]),
        false,
        |l| l.pts[0] += 3000,
    )
    .unwrap();
    let edited = doc.data().loops.iter().find(|l| l.id == plate).cloned();
    let note = thickness(&mut doc, 9.0);
    assert_eq!(
        note.as_deref(),
        Some("1 plate of the box was changed by hand and was not made again.")
    );
    let d = doc.data();
    let l = d.loops.iter().find(|l| l.id == plate).unwrap();
    assert_eq!((l.grp, &l.pts), (None, &edited.unwrap().pts));
    let rec = record(d, key).unwrap();
    assert_eq!(rec.plates.len(), 4);
    assert!(plates_fit(d, key));
}

#[test]
fn new_settings_remake_the_box_add_plates_and_are_saved() {
    let (mut doc, key) = doc();
    let rec = record(doc.data(), key).unwrap();
    let mut v = Values::from_saved(tool::FIELDS, &rec.settings, &FieldContext::default());
    let ctx = FieldContext::default();
    v.set(tool::DIV_W, FieldValue::Count(1), &ctx).unwrap();
    v.set(tool::LID, FieldValue::Bool(true), &ctx).unwrap();
    let ask = [Request {
        key: InstanceKey::drawing(GeneratorId("box"), key),
        params: Some(v.clone()),
    }];
    let steps = doc.history().undo_len();
    let o = regenerate(&mut doc, Some("Edit box"), &ask).unwrap();
    assert!(o.value.is_ok(), "{:?}", o.value);
    assert_eq!(doc.history().undo_len(), steps + 1);
    let d = doc.data();
    let rec = record(d, key).unwrap();
    assert_eq!(rec.plates.len(), 7, "a lid and a divider");
    assert_eq!(rec.settings, v.saved());
    assert!(plates_fit(d, key));
    assert_eq!(
        Generated::Box(rec.clone()).shapes().len(),
        members(d, key).len(),
        "the record names every plate's shapes"
    );
    // fewer: back to the plain box
    let mut plain = Values::from_saved(tool::FIELDS, &rec.settings, &ctx);
    plain.set(tool::DIV_W, FieldValue::Count(0), &ctx).unwrap();
    plain.set(tool::LID, FieldValue::Bool(false), &ctx).unwrap();
    let ask = [Request {
        key: InstanceKey::drawing(GeneratorId("box"), key),
        params: Some(plain),
    }];
    regenerate(&mut doc, None, &ask).unwrap();
    let d = doc.data();
    assert_eq!(record(d, key).map(|r| r.plates.len()), Some(5));
    assert!(plates_fit(d, key));
}

#[test]
fn a_box_kept_as_made_does_not_follow_until_it_is_set_to() {
    let (mut doc, key) = doc_with(&[(tool::FOLLOW, FieldValue::Bool(false))]);
    assert_eq!(record(doc.data(), key).map(|r| r.follow), Some(false));
    let before = doc.data().loops.clone();
    thickness(&mut doc, 9.0);
    assert_eq!(doc.data().loops, before, "kept as made");
    assert_eq!(record(doc.data(), key).map(|r| r.t), Some(12.0));
    // Edit box with Follow on: made for 9 mm now, and from then on it follows
    let sel = members(doc.data(), key).into_iter().collect();
    let (_, mut v) = crate::commands::regen::selected_box(doc.data(), &sel).unwrap();
    v.set(
        tool::FOLLOW,
        FieldValue::Bool(true),
        &FieldContext::default(),
    )
    .unwrap();
    crate::commands::regen::edit_box(&mut doc, key, &v).unwrap();
    assert_eq!(
        record(doc.data(), key).map(|r| (r.t, r.follow)),
        Some((9.0, true))
    );
    assert!(plates_fit(doc.data(), key));
    thickness(&mut doc, 6.0);
    assert_eq!(record(doc.data(), key).map(|r| r.t), Some(6.0));
    assert!(plates_fit(doc.data(), key));
}

#[test]
fn a_box_with_dogbones_follows_with_its_reliefs() {
    let (mut doc, key) = doc_with(&[
        (tool::DOGBONE, FieldValue::Bool(true)),
        (
            tool::CUTTER,
            FieldValue::Choice(crate::tools::corners::FROM_SIZE),
        ),
        (tool::DIAMETER, FieldValue::Length(4.0)),
    ]);
    let before = doc.data().clone();
    assert_eq!(record(&before, key).and_then(|r| r.dia), Some(4.0));
    assert_eq!(
        thickness(&mut doc, 9.0),
        None,
        "every plate is found with its reliefs"
    );
    let d = doc.data();
    assert_eq!(record(d, key).map(|r| r.t), Some(9.0));
    assert_ne!(d.loops, before.loops);
    thickness(&mut doc, 12.0);
    let back = doc.data();
    for (a, b) in back.loops.iter().zip(&before.loops) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.pts.len(), b.pts.len());
        let off = a.pts.iter().zip(&b.pts).map(|(x, y)| (x - y).abs()).max();
        assert!(off.is_some_and(|o| o <= 2), "{off:?}");
    }
}

#[test]
fn edit_box_opens_on_a_selected_box_and_remakes_it_in_one_step() {
    use crate::commands::regen::{edit_box, selected_box};
    let (mut doc, key) = doc();
    let d = doc.data();
    let mut sel: crate::selection::Selection = members(d, key).into_iter().take(2).collect();
    let (k, mut v) = selected_box(d, &sel).expect("two plates of the box are the box");
    assert_eq!(k, key);
    assert_eq!(
        v.saved(),
        record(d, key).map(|r| r.settings).unwrap_or_default()
    );
    let ctx = FieldContext::default();
    v.set(tool::DIV_W, FieldValue::Count(1), &ctx).unwrap();
    let before = d.clone();
    let steps = doc.history().undo_len();
    assert_eq!(edit_box(&mut doc, key, &v).unwrap().value, None);
    assert_eq!(doc.history().undo_len(), steps + 1);
    let after = doc.data();
    assert_eq!(record(after, key).map(|r| r.plates.len()), Some(6));
    assert_eq!(record(after, key).map(|r| r.settings), Some(v.saved()));
    assert!(plates_fit(after, key));
    doc.undo(Scope::All);
    // fresh ids are never handed out twice: the counter stays
    let back = ProjectData {
        sid: before.sid,
        ..doc.data().clone()
    };
    assert_eq!(back, before);
    // a loose shape, or none, is not a box
    sel.clear();
    assert_eq!(selected_box(doc.data(), &sel), None);
}
