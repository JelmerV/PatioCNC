//! The shape tools on grouped shapes (`parts::lift`): a tool does what it does on the same shapes loose, program included, and the
//! result stays in the groups. What it leaves alone keeps every bit.
use super::features_in_groups::features;
use super::group_commands::{document, done, ids, one, programs, same};
use super::group_cuts::{grid, same_work, shapes_cut, Rng};
use patiocnc_core::commands::{self, groups, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::parts;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};
use patiocnc_core::tools::{clean, combine, corners, offset, ShapeTool, ToolContext, Unavailable};
use patiocnc_core::{expand, nesting};

mod opened;
mod random;
mod shape_tools;

fn values(t: &dyn ShapeTool, set: &[(&str, FieldValue)]) -> Values {
    let mut v = Values::defaults(t.descriptor().fields);
    for (k, x) in set {
        v.set(k, x.clone(), &FieldContext::default()).unwrap();
    }
    v
}

fn fillet(mm: f64) -> (&'static dyn ShapeTool, Values) {
    let set = [(corners::RADIUS, FieldValue::Length(mm))];
    (&corners::CORNERS_TOOL, values(&corners::CORNERS_TOOL, &set))
}

fn chamfer(mm: f64) -> (&'static dyn ShapeTool, Values) {
    let set = [
        (corners::CORNER, FieldValue::Choice(corners::CHAMFER)),
        (corners::DISTANCE, FieldValue::Length(mm)),
    ];
    (&corners::CORNERS_TOOL, values(&corners::CORNERS_TOOL, &set))
}

fn dogbone() -> (&'static dyn ShapeTool, Values) {
    let set = [
        (corners::CORNER, FieldValue::Choice(corners::DOGBONE)),
        (corners::CUTTER, FieldValue::Choice(corners::FROM_SIZE)),
    ];
    (&corners::CORNERS_TOOL, values(&corners::CORNERS_TOOL, &set))
}

fn grow(mm: f64, inward: bool, keep: bool) -> (&'static dyn ShapeTool, Values) {
    let way = if inward {
        offset::INWARD
    } else {
        offset::OUTWARD
    };
    let set = [
        (offset::DISTANCE, FieldValue::Length(mm)),
        (offset::DIRECTION, FieldValue::Choice(way)),
        (offset::KEEP, FieldValue::Bool(keep)),
    ];
    (&offset::OFFSET, values(&offset::OFFSET, &set))
}

fn combined(how: &'static str, keep: bool) -> (&'static dyn ShapeTool, Values) {
    let set = [
        (combine::OP, FieldValue::Choice(how)),
        (combine::KEEP, FieldValue::Bool(keep)),
    ];
    (&combine::COMBINE, values(&combine::COMBINE, &set))
}

fn cleaned(simplify: bool) -> (&'static dyn ShapeTool, Values) {
    let set = [(clean::SIMPLIFY, FieldValue::Bool(simplify))];
    (&clean::CLEAN, values(&clean::CLEAN, &set))
}

/// Runs a tool on the selection as the window does. Returns its notes.
fn apply(doc: &mut Document, (t, v): &(&'static dyn ShapeTool, Values)) -> Vec<String> {
    let ctx = ToolContext::of(doc);
    let plan = t.plan(&ctx, v).unwrap();
    let (shown, sel) = plan.preview(doc.data());
    let steps = doc.history().undo_len();
    commands::tools::commit(doc, &plan).unwrap();
    // in any order: a preview shows none
    let drawn = |d: &ProjectData| {
        let mut v = shapes_cut(d);
        v.sort_by(|a, b| (&*a.pts, &a.name).cmp(&(&*b.pts, &b.name)));
        v
    };
    let (a, b) = (drawn(&shown), drawn(doc.data()));
    let other = a.iter().zip(&b).find(|(a, b)| a != b);
    assert!(
        a.len() == b.len() && other.is_none(),
        "the preview shows the result: {other:#?}"
    );
    assert_eq!(*doc.selection(), sel);
    assert!(doc.history().undo_len() <= steps + 1, "one step");
    assert!(nesting::check(doc.data()).is_ok());
    plan.notes.into_iter().map(|n| n.text).collect()
}

fn refusal(doc: &Document, (t, v): &(&'static dyn ShapeTool, Values)) -> &'static str {
    let ctx = ToolContext::of(doc);
    assert!(t.plan(&ctx, v).is_err());
    match t.available(&ctx) {
        Err(Unavailable::Refused(why)) => why,
        r => panic!("{r:?}"),
    }
}

fn select(doc: &mut Document, v: &[ObjectId]) {
    doc.set_selection(v.iter().copied().collect());
}

/// Makes a group of `v`, its shapes and groups given by id.
fn group(doc: &mut Document, v: &[ObjectId]) -> ObjectId {
    one(&done(groups::group(doc, &v.iter().copied().collect())))
}

fn n(i: u64) -> ObjectId {
    ObjectId::from_wire(i)
}

fn squares() -> ProjectData {
    let mut d = grid(OpKind::Outside);
    let op = d.ops[0].id;
    for (i, l) in d.loops.iter_mut().enumerate() {
        let (x, y) = (30.0 + (i % 3) as f64 * 50.0, 30.0 + (i / 3) as f64 * 50.0);
        let id = l.id;
        *l = shapes::new_poly(
            &[[x, y], [x + 21.0, y], [x + 21.0, y + 15.0], [x, y + 15.0]],
            true,
            Some(op),
        )
        .unwrap();
        l.id = id;
    }
    d
}

/// The definition group `id` places.
fn part(d: &ProjectData, id: ObjectId) -> &PartDef {
    let inst = nested(d, id);
    d.parts.iter().find(|p| p.id == inst.part).unwrap()
}

fn nested(d: &ProjectData, id: ObjectId) -> &PartInstance {
    let mut all = (d.instances.iter()).chain(d.parts.iter().flat_map(|p| &p.children));
    all.find(|i| i.id == id).unwrap()
}

/// Turns and mirrors group `id`, wherever it is.
fn place(doc: &mut Document, id: ObjectId, to: ([f64; 2], f64, bool)) {
    scripted::run(doc, None, |d| {
        let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
        let i = d.instances.iter_mut().chain(nested).find(|i| i.id == id);
        let i = i.unwrap();
        ([i.x, i.y], i.rot_deg, i.mirror) = to;
    })
    .unwrap();
}

#[test]
fn a_shape_changed_in_a_group_stays_there_and_the_others_keep_every_bit() {
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2), n(3)]);
    place(&mut doc, g, ([133.3337, 41.0], 33.0, true));
    let before = doc.data().clone();
    // one shape of it, as picked in Operations
    select(&mut doc, &[n(2)]);
    apply(&mut doc, &fillet(3.0));
    let (was, now) = (part(&before, g), part(doc.data(), g));
    assert_eq!(was.loops[0], now.loops[0]);
    assert_eq!(was.loops[2], now.loops[2]);
    assert!(now.loops[1].pts.len() > was.loops[1].pts.len());
    assert_eq!(now.loops[1].id, n(2));
    assert_eq!(before.loops, doc.data().loops);
    assert_eq!(before.instances, doc.data().instances);
    assert_eq!(*doc.selection(), ids(&[2]));
    // one undo step brings all of it back
    doc.undo(Scope::All).unwrap();
    assert!(same(&before, doc.data()));
}

/// Drawings with linked features, texts and generated sets in groups: what a tool adds beside them leaves them alone, though all of the
/// group was lifted and put back.
#[test]
fn features_texts_and_sets_keep_every_bit() {
    let mut tried = 0;
    // on a layer that an inlay cuts, an offset is one more pocket: the plug follows, as it does on loose shapes
    let all = features()
        .into_iter()
        .filter(|(name, _)| !name.contains("by layer"));
    let sets = super::features_in_groups::sets::sets();
    for (name, d) in all.chain([("text and box", sets)]) {
        let mut doc = document(d);
        let all: Vec<ObjectId> = doc.data().loops.iter().map(|l| l.id).collect();
        let g = group(&mut doc, &all);
        place(&mut doc, g, ([12.0, 13.0], 90.0, true));
        let closed = part(doc.data(), g).loops.clone().into_iter();
        for l in closed.filter(|l| l.closed() && l.pt.is_none()) {
            let before = doc.data().clone();
            select(&mut doc, &[l.id]);
            let t = grow(0.5, false, true);
            if let Err(why) = t.0.available(&ToolContext::of(&doc)) {
                assert!(matches!(why, Unavailable::Refused(_)), "{name}: {why:?}");
                continue;
            }
            apply(&mut doc, &t);
            tried += 1;
            for was in &before.parts {
                let now = doc.data().parts.iter().find(|q| q.id == was.id).unwrap();
                let there = |l: &LoopData| now.loops.contains(l);
                assert!(was.loops.iter().all(there), "{name}: a shape changed");
                assert_eq!(was.groups, now.groups, "{name}");
                assert_eq!((&was.tabs, &was.children), (&now.tabs, &now.children));
            }
            assert_eq!(before.groups, doc.data().groups, "{name}");
            assert_eq!(before.loops, doc.data().loops, "{name}");
            assert_eq!(before.ops, doc.data().ops, "{name}");
            doc.undo(Scope::All).unwrap();
        }
    }
    assert!(tried > 9, "{tried}");
}

#[test]
fn new_shapes_go_where_their_sources_are() {
    let mut doc = document(squares());
    let inner = group(&mut doc, &[n(1), n(2)]);
    let outer = group(&mut doc, &[inner, n(3)]);
    let other = group(&mut doc, &[n(4), n(5)]);
    place(&mut doc, inner, ([10.0, 3.0], 90.0, false));
    place(&mut doc, outer, ([5.0, 7.0], 0.0, true));
    // each offset beside its source, on every level and on the drawing
    select(&mut doc, &[outer, other, n(6)]);
    apply(&mut doc, &grow(2.0, false, true));
    let d = doc.data();
    assert_eq!(part(d, inner).loops.len(), 4);
    assert_eq!(part(d, outer).loops.len(), 2);
    assert_eq!(part(d, other).loops.len(), 4);
    assert_eq!(d.loops.len(), 5);
    let new = d.loops.last().unwrap().id;
    let want: Selection = [outer, other, new].into();
    assert_eq!(*doc.selection(), want);
}

#[test]
fn shapes_of_several_groups_make_one_in_the_group_around_them() {
    let mut d = squares();
    // 1 and 2 overlap, so their dogbones are cut as one outline
    let at = d.loops[1].pts.to_vec();
    d.loops[1].pts =
        Points::new((at.chunks(2).flat_map(|p| [p[0] - 40_000, p[1] + 5_000])).collect());
    let mut doc = document(d);
    let a = group(&mut doc, &[n(1), n(7)]);
    let b = group(&mut doc, &[n(2), n(8)]);
    let outer = group(&mut doc, &[a, b, n(3)]);
    let around = dogbone();
    let mut set = around.1.clone();
    set.set(
        corners::CUT,
        FieldValue::Choice(corners::INSIDE),
        &FieldContext::default(),
    )
    .unwrap();
    select(&mut doc, &[n(1), n(2)]);
    apply(&mut doc, &(around.0, set));
    let d = doc.data();
    assert_eq!(part(d, a).loops.len(), 1, "what it was made from is gone");
    assert_eq!(part(d, b).loops.len(), 1);
    assert!(
        part(d, outer).loops.len() > 1,
        "the result is in the outer group"
    );
    assert_eq!(d.loops.len(), 4);
}

#[test]
fn a_group_left_empty_goes_and_is_named() {
    let mut d = squares();
    let at = d.loops[1].pts.to_vec();
    d.loops[1].pts =
        Points::new((at.chunks(2).flat_map(|p| [p[0] - 40_000, p[1] + 5_000])).collect());
    let mut doc = document(d);
    let a = group(&mut doc, &[n(1), n(7)]);
    select(&mut doc, &[a, n(2), n(8)]);
    let g2 = group(&mut doc, &[n(2), n(8)]);
    // take the other shapes out, so each holds one
    groups::remove_from_group(&mut doc, &ids(&[7])).unwrap();
    groups::remove_from_group(&mut doc, &ids(&[8])).unwrap();
    let names: Vec<String> = doc.data().parts.iter().map(|p| p.name.clone()).collect();
    select(&mut doc, &[a, g2]);
    let said = apply(&mut doc, &dogbone()).join(" ");
    let d = doc.data();
    assert!(d.parts.is_empty() && d.instances.is_empty());
    assert!(names.iter().all(|n| said.contains(n)), "{said}");
    assert!(doc
        .selection()
        .iter()
        .all(|id| d.loops.iter().any(|l| l.id == *id)));
}

#[test]
fn linked_copies_and_arrays_are_refused_with_what_to_do() {
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2)]);
    let before = doc.data().clone();
    done(groups::duplicate_linked(&mut doc, &[g].into(), [0.0, 90.0]));
    for sel in [vec![g], vec![g, n(3)], vec![n(1)]] {
        select(&mut doc, &sel);
        for t in [fillet(2.0), grow(2.0, false, true)] {
            let why = refusal(&doc, &t);
            assert!(
                why.contains("linked copies") && why.contains("open"),
                "{why}"
            );
        }
    }
    // the command that the window does not use says nothing, and does nothing
    let was = doc.data().clone();
    commands::modify::offset(&mut doc, &[g].into(), 2.0, true).unwrap();
    assert!(*doc.data() == was);
    let mut doc = document(before);
    let array = GridArray {
        cols: 2,
        rows: 1,
        sx: 100.0,
        sy: 0.0,
        ..GridArray::default()
    };
    done(groups::array(&mut doc, &[g].into(), array));
    select(&mut doc, &[g]);
    assert!(refusal(&doc, &fillet(2.0)).contains("live array"));
}

#[test]
fn a_locked_shape_or_group_is_refused_and_a_hidden_one_stays_hidden() {
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2)]);
    let flag = |doc: &mut Document, f: fn(&mut PartInstance)| {
        scripted::run(doc, None, |d| f(&mut d.instances[0])).unwrap();
    };
    flag(&mut doc, |i| i.lock = true);
    select(&mut doc, &[g]);
    assert!(refusal(&doc, &fillet(2.0)).contains("locked"));
    flag(&mut doc, |i| (i.lock, i.hide) = (false, true));
    scripted::run(&mut doc, None, |d| d.parts[0].loops[1].hide = true).unwrap();
    apply(&mut doc, &grow(2.0, false, true));
    let hidden: Vec<bool> = part(doc.data(), g).loops.iter().map(|l| l.hide).collect();
    assert_eq!(hidden[..2], [false, true], "by itself, not by its group");
}

#[test]
fn a_group_that_is_not_cut_stays_so() {
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2)]);
    scripted::run(&mut doc, None, |d| d.instances[0].skip = true).unwrap();
    select(&mut doc, &[g]);
    apply(&mut doc, &grow(2.0, false, true));
    assert!(doc.data().instances[0].skip);
    assert_eq!(shapes_cut(doc.data()).len(), 7);
}

#[test]
fn a_curve_in_a_group_stays_a_curve_or_is_named() {
    let mut d = squares();
    let circle = patiocnc_core::curve::Contour::circle_of([40.0, 40.0], 9.0).unwrap();
    d.loops[0].set_native(circle, None).unwrap();
    d.loops[0].name = "Ring".into();
    let mut doc = document(d);
    let g = group(&mut doc, &[n(1), n(2)]);
    place(&mut doc, g, ([10.0, 20.0], 30.0, true));
    select(&mut doc, &[n(1)]);
    apply(&mut doc, &grow(2.0, false, false));
    let now = part(doc.data(), g).loops.iter().filter(|l| l.is_native());
    assert_eq!(now.count(), 1);
    assert_eq!(doc.take_follow_note(), None);
    // one that becomes a polyline is named as a loose one is
    let leaf = patiocnc_core::curve::Contour::new([5.0, 5.0])
        .cubic([5.0, 15.0], [12.0, 12.0], [15.0, 5.0])
        .line([10.0, 2.0])
        .line([5.0, 5.0])
        .close()
        .unwrap();
    scripted::run(&mut doc, None, |d| {
        let l = d.parts[0].loops.iter_mut().find(|l| l.id == n(2)).unwrap();
        l.set_native(leaf, None).unwrap();
        l.name = "Leaf".into();
    })
    .unwrap();
    doc.take_follow_note();
    select(&mut doc, &[n(2)]);
    apply(&mut doc, &chamfer(0.5));
    assert_eq!(doc.take_follow_note(), None, "a chamfer keeps it");
    apply(&mut doc, &grow(0.5, false, false));
    assert_eq!(doc.take_follow_note(), None, "an offset too");
    // (past bends tighter than the distance a bevelled one can't be made)
    let wave = patiocnc_core::curve::Contour::new([0.0, 0.0])
        .cubic([5.0, 3.0], [5.0, -3.0], [10.0, 0.0])
        .cubic([15.0, 3.0], [15.0, -3.0], [20.0, 0.0])
        .line([20.0, 20.0])
        .line([0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    scripted::run(&mut doc, None, |d| {
        let l = d.parts[0].loops.iter_mut().find(|l| l.id == n(2)).unwrap();
        l.set_native(wave, None).unwrap();
    })
    .unwrap();
    doc.take_follow_note();
    let (tool, mut bevel) = grow(5.0, false, false);
    let style = FieldValue::Choice(offset::BEVEL);
    bevel
        .set(offset::CORNERS, style, &FieldContext::default())
        .unwrap();
    apply(&mut doc, &(tool, bevel));
    let note = doc.take_follow_note().unwrap();
    assert!(note.contains("Leaf"), "{note}");
}

pub(crate) fn linked_offset(source: ObjectId) -> Feature {
    Feature::Offset {
        offset: LinkedOffset {
            source,
            distance_mm: 2.0,
            side: OffsetSide::Outside,
        },
    }
}

#[test]
fn a_linked_offset_lies_beside_its_source_and_follows_it() {
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2)]);
    place(&mut doc, g, ([90.0, 20.0], 30.0, true));
    let before = doc.data().clone();
    select(&mut doc, &[g]);
    let made = commands::linked::put(&mut doc, None, linked_offset(n(1)), None).unwrap();
    assert_eq!(made.value.unwrap(), [g].into(), "the group stays selected");
    let p = part(doc.data(), g);
    assert_eq!((p.loops.len(), p.groups.len()), (3, 1));
    assert!(doc.data().groups.is_empty() && doc.data().loops.len() == 7);
    let size = |d: &ProjectData| {
        let p = part(d, g);
        shapes::bbox(p.loops.last().unwrap()).map(|b| b[2] - b[0])
    };
    let was = size(doc.data()).unwrap();
    assert!((was - 25.0).abs() < 0.01, "{was}");
    doc.undo(Scope::All).unwrap();
    assert!(same(&before, doc.data()));
    doc.redo(Scope::All).unwrap();
    // its source changes in the group, and it follows
    select(&mut doc, &[n(1)]);
    apply(&mut doc, &grow(1.0, false, true));
    let sources = part(doc.data(), g).groups[0].linked.as_ref().unwrap();
    assert_eq!(sources.sources().collect::<Vec<_>>(), [n(1)]);
    // Fillet does not change a result by itself, in a group either
    let result = part(doc.data(), g).loops[2].id;
    select(&mut doc, &[result]);
    assert!(refusal(&doc, &grow(1.0, false, true)).contains("linked result"));
}

#[test]
fn start_points_and_tabs_stay_where_they_are() {
    for turn in [([0.0; 2], 0.0, false), ([12.3457, 80.0], 90.0, true)] {
        let mut d = super::group_commands::with_points(OpKind::Outside, 3);
        (d.stock.w, d.stock.h) = (900.0, 900.0);
        let mut doc = document(d);
        let g = group(&mut doc, &[n(1), n(2), n(3)]);
        place(&mut doc, g, turn);
        let before = doc.data().clone();
        select(&mut doc, &[n(3)]);
        apply(&mut doc, &grow(2.0, false, true));
        let (was, now) = (part(&before, g), part(doc.data(), g));
        assert_eq!(was.tabs, now.tabs);
        assert_eq!(was.loops[..], now.loops[..3]);
        select(&mut doc, &[g]);
        apply(&mut doc, &fillet(1.0));
        // one that is rounded keeps them at the same share of its outline and box, as loose
        assert_eq!(part(doc.data(), g).tabs.len(), was.tabs.len());
        assert!(expand::cutting(doc.data()).loops.len() >= 9);
        let starts = part(doc.data(), g)
            .loops
            .iter()
            .filter(|l| l.start.is_some());
        assert_eq!(starts.count(), 3);
    }
}
