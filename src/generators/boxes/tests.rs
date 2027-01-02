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

mod tabs;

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
        |l| l.pts.moving()[0] += 3000,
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

/// The outline of each wall, bottom and lid of the box, by the side it is (dividers left out).
fn outlines(d: &ProjectData, key: i64) -> Vec<(crate::joints::Side, ObjectId)> {
    let rec = record(d, key).unwrap();
    let v = Values::from_saved(tool::FIELDS, &rec.settings, &FieldContext::default());
    let p = tool::Boxes::params(&v).unwrap();
    let panels = crate::joints::box_panels(tool::spec_of(&p, rec.t)).unwrap();
    rec.plates
        .iter()
        .map(|pr| (panels[pr.panel].side, pr.outline))
        .filter(|(s, _)| *s != crate::joints::Side::Divider)
        .collect()
}

fn edit(doc: &mut Document, key: i64, set: &[(&str, FieldValue)]) {
    let rec = record(doc.data(), key).unwrap();
    let ctx = FieldContext::default();
    let mut v = Values::from_saved(tool::FIELDS, &rec.settings, &ctx);
    for (k, x) in set {
        v.set(k, x.clone(), &ctx).unwrap();
    }
    crate::commands::regen::edit_box(doc, key, &v).unwrap();
}

#[test]
fn a_lid_or_a_divider_more_leaves_every_other_plate_the_plate_it_was() {
    // the list of plates shifts when a lid or a divider comes (the lid is second, dividers across the width come before
    // those across the depth): each plate is still made again as the side it is, in its own place
    let (mut doc, key) = doc_with(&[
        (tool::DEPTH, FieldValue::Length(120.0)),
        (tool::DIV_D, FieldValue::Count(1)),
    ]);
    let before = outlines(doc.data(), key);
    let divider = record(doc.data(), key).unwrap().plates[5].clone();
    edit(
        &mut doc,
        key,
        &[
            (tool::LID, FieldValue::Bool(true)),
            (tool::DIV_W, FieldValue::Count(1)),
        ],
    );
    let d = doc.data();
    let after = outlines(d, key);
    for (side, id) in &before {
        assert!(after.contains(&(*side, *id)), "{side:?} keeps its shape");
    }
    assert_eq!(after.len(), before.len() + 1, "and the lid is new");
    let rec = record(d, key).unwrap();
    assert_eq!(rec.plates.len(), 8);
    assert_eq!(
        rec.plates.iter().find(|p| p.panel == 7).map(|p| p.outline),
        Some(divider.outline),
        "the divider across the depth is still that divider, now last of eight"
    );
    assert!(plates_fit(d, key));
    let boxes: Vec<[f64; 4]> = rec
        .plates
        .iter()
        .filter_map(|pr| d.loops.iter().find(|l| l.id == pr.outline))
        .filter_map(crate::shapes::bbox)
        .collect();
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            assert!(
                a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1],
                "no plate lies over another: {a:?} {b:?}"
            );
        }
    }
    // and without them again, the same plates are left
    edit(
        &mut doc,
        key,
        &[
            (tool::LID, FieldValue::Bool(false)),
            (tool::DIV_W, FieldValue::Count(0)),
        ],
    );
    assert_eq!(outlines(doc.data(), key), before);
    let rec = record(doc.data(), key).unwrap();
    assert_eq!(rec.plates.iter().find(|p| p.panel == 5), Some(&divider));
}

#[test]
fn a_plate_made_again_keeps_what_the_person_set_on_it() {
    let (mut doc, key) = doc();
    let id = members(doc.data(), key)[1];
    crate::commands::scripted::run(&mut doc, None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
        l.name = "Front".into();
        l.lock = true;
        l.hide = true;
        l.start = crate::shapes::places::round(l, 0.25);
    })
    .unwrap();
    thickness(&mut doc, 9.0);
    let l = doc.data().loops.iter().find(|l| l.id == id).unwrap();
    assert_eq!(
        (l.name.as_str(), l.lock, l.hide, l.start.is_some(), l.grp),
        ("Front", true, true, true, Some(key))
    );
    assert_eq!(record(doc.data(), key).map(|r| r.t), Some(9.0));
}

#[test]
fn a_cut_depth_set_by_hand_is_left_alone() {
    let (mut doc, key) = doc();
    let cut = record(doc.data(), key).unwrap().cut.unwrap();
    let depth = |d: &ProjectData| d.ops.iter().find(|o| o.id == cut).unwrap().p.depth;
    assert_eq!(depth(doc.data()), 12.0 + CUT_BELOW);
    crate::commands::scripted::run(&mut doc, None, |d| {
        d.ops.iter_mut().find(|o| o.id == cut).unwrap().p.depth = 12.5;
    })
    .unwrap();
    edit(&mut doc, key, &[(tool::DIV_W, FieldValue::Count(1))]);
    assert_eq!(depth(doc.data()), 12.5, "the thickness did not change");
    thickness(&mut doc, 9.0);
    assert_eq!(record(doc.data(), key).map(|r| r.t), Some(9.0));
    assert_eq!(
        depth(doc.data()),
        12.5,
        "nor is it the depth the box gave it"
    );
}

#[test]
fn copies_round_a_circle_or_along_a_path_are_loose_shapes_and_the_box_still_follows() {
    let (mut doc, key) = doc();
    let src: crate::selection::Selection = doc.data().loops.iter().map(|l| l.id).collect();
    let copies = crate::commands::arrays::copy_steps(
        &mut doc,
        &src,
        &[crate::commands::arrays::Step::Shift(0.0, 200.0)],
        [0.0, 0.0],
        [0.0, 0.0],
    )
    .unwrap()
    .value;
    let d = doc.data();
    assert_eq!(copies.len(), src.len());
    assert!(copies
        .iter()
        .all(|id| d.loops.iter().any(|l| l.id == *id && l.grp.is_none())));
    assert!(record(d, key).is_some(), "the box is still a box");
    thickness(&mut doc, 9.0);
    assert_eq!(record(doc.data(), key).map(|r| r.t), Some(9.0));
}

#[test]
fn a_plate_mirrored_on_its_own_is_made_again_where_and_as_it_stands() {
    // a wall of an open box has fingers along its bottom and a straight top: top to bottom it is not the plate it was
    let (mut doc, key) = doc();
    let rec = record(doc.data(), key).unwrap();
    let plate = rec.plates[1].outline;
    let made = doc.data().loops.iter().find(|l| l.id == plate).cloned();
    let sel = crate::selection::Selection::from([plate]);
    crate::commands::modify::mirror(&mut doc, &sel, false).unwrap();
    let mirrored = doc.data().loops.iter().find(|l| l.id == plate).cloned();
    let (made, mirrored) = (made.unwrap(), mirrored.unwrap());
    let points = |l: &LoopData| {
        let mut p: Vec<[i64; 2]> = l.pts.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        p.sort_unstable();
        p
    };
    assert_ne!(points(&mirrored), points(&made), "another outline");
    assert_eq!(
        thickness(&mut doc, 9.0),
        None,
        "it is found: no plate left the box"
    );
    let d = doc.data();
    assert_eq!(members(d, key).len(), rec.plates.len());
    assert!(plates_fit(d, key));
    let at_9 = d.loops.iter().find(|l| l.id == plate).unwrap();
    let (now, was) = (
        crate::shapes::bbox(at_9).unwrap(),
        crate::shapes::bbox(&mirrored).unwrap(),
    );
    assert!(
        now.iter().zip(&was).all(|(a, b)| (a - b).abs() < 5.0),
        "{was:?} {now:?}"
    );
    // and back: the mirrored plate, not the plate as the tool made it
    thickness(&mut doc, 12.0);
    let back = doc.data().loops.iter().find(|l| l.id == plate).unwrap();
    assert_eq!(back.pts.len(), mirrored.pts.len());
    let off =
        |a: &LoopData, b: &LoopData| a.pts.iter().zip(&b.pts).map(|(x, y)| (x - y).abs()).max();
    assert!(
        off(back, &mirrored).is_some_and(|o| o <= 2),
        "{:?}",
        off(back, &mirrored)
    );
}

fn overlap(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

#[test]
fn larger_plates_that_come_to_overlap_are_named_in_the_note() {
    let (mut doc, key) = doc();
    let ctx = FieldContext::default();
    let (_, mut v) = crate::commands::regen::selected_box(
        doc.data(),
        &members(doc.data(), key).into_iter().collect(),
    )
    .unwrap();
    // the same box again: nothing overlaps, nothing to say
    assert_eq!(
        crate::commands::regen::edit_box(&mut doc, key, &v)
            .unwrap()
            .value,
        None
    );
    v.set(tool::WIDTH, FieldValue::Length(200.0), &ctx).unwrap();
    let note = crate::commands::regen::edit_box(&mut doc, key, &v)
        .unwrap()
        .value;
    assert_eq!(
        note.as_deref(),
        Some("Plates of the box now lie over one another: move them apart before you cut.")
    );
    assert!(plates_fit(doc.data(), key), "the box is made all the same");
    // made again as it stands (thinner stock): they overlapped before, so it is not said again
    assert_eq!(thickness(&mut doc, 9.0), None);
}

#[test]
fn a_new_plate_goes_clear_of_the_shapes_that_are_there() {
    let (mut doc, key) = doc_with(&[
        (tool::DOGBONE, FieldValue::Bool(true)),
        (
            tool::CUTTER,
            FieldValue::Choice(crate::tools::corners::FROM_SIZE),
        ),
        (tool::DIAMETER, FieldValue::Length(6.0)),
    ]);
    let d = doc.data();
    let bb = crate::shapes::bbox_many(d.loops.iter()).unwrap();
    // a shape right where the lid used to go, and one further on
    let mut others = Vec::new();
    for x in [bb[2] + 5.0, bb[2] + 60.0] {
        let l = crate::shapes::new_rect([x, bb[1]], [x + 40.0, bb[1] + 30.0], 0.0, None);
        others.push(
            crate::commands::modify::add_shape(&mut doc, l)
                .unwrap()
                .value,
        );
    }
    let before = members(doc.data(), key);
    edit(&mut doc, key, &[(tool::LID, FieldValue::Bool(true))]);
    let d = doc.data();
    let new: Vec<&LoopData> = d
        .loops
        .iter()
        .filter(|l| l.grp == Some(key) && !before.contains(&l.id))
        .collect();
    assert!(!new.is_empty());
    let lid = crate::shapes::bbox_many(new.iter().copied()).unwrap();
    // the Box tool's gap with a 6 mm cutter's dogbones: 24 mm
    let gap = 24.0 - 1e-6;
    let grown = [lid[0] - gap, lid[1] - gap, lid[2] + gap, lid[3] + gap];
    for l in d.loops.iter().filter(|l| !new.iter().any(|n| n.id == l.id)) {
        let b = crate::shapes::bbox(l).unwrap();
        assert!(!overlap(&grown, &b), "{lid:?} is clear of {b:?}");
    }
    let last = crate::shapes::bbox(d.loops.iter().find(|l| l.id == others[1]).unwrap()).unwrap();
    assert!(
        (lid[0] - (last[2] + 24.0)).abs() < 1e-6,
        "right after the last shape in its way"
    );
    assert_eq!(record(d, key).map(|r| r.plates.len()), Some(6));
}
