//! Group, Ungroup and `make_part` in the open group editor, then Done: every shape is still there and cut as before, in each copy of the
//! open group, and what was grouped is a group in it.
use crate::app::{App, Step};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{GridArray, ProjectData, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::{commands, expand, parts, shapes};

/// The first loose shape, the two in the nested group, and the three of the open group itself.
const SHAPES: usize = 6;

/// A loose shape and a group placed twice, the first time turned (or not) and mirrored: it holds a group of two shapes and three
/// shapes of its own. All are cut, with a hand-placed tab on each. Returns the first placement of the group.
fn project(turned: f64, mirror: bool) -> (App, ObjectId) {
    let mut a = App::new(None);
    a.ui.step = Step::Design;
    a.edit(None, |d| {
        (d.stock.w, d.stock.h) = (600.0, 500.0);
        d.ops.clear();
        d.loops = (0..SHAPES)
            .map(|k| {
                let x = 60.0 + 40.0 * k as f64;
                shapes::new_rect([x, 60.0], [x + 20.0, 75.0 + k as f64], 0.0, None)
            })
            .collect();
        patiocnc_core::ids::normalize(d);
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(d, &all, OpKind::Outside);
        d.ops[0].p.tabs = true;
        let on = |s: &ObjectId| TabPt {
            s: *s,
            u: 0.5,
            v: 0.0,
        };
        d.ops[0].p.tab_pts = Some(all.iter().map(on).collect());
    });
    let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
    let inner = group(&mut a, &ids[1..3]);
    let outer = group(&mut a, &[inner, ids[3], ids[4], ids[5]]);
    a.edit(None, |d| {
        let i = d.instances.iter_mut().find(|i| i.id == outer).unwrap();
        (i.rot_deg, i.mirror) = (turned, mirror);
        parts::duplicate_instance(d, outer, 30.0, 200.0).unwrap();
    });
    (a, outer)
}

/// Edit > Group on `ids`; the group it makes.
fn group(a: &mut App, ids: &[ObjectId]) -> ObjectId {
    a.doc.set_selection(ids.iter().copied().collect());
    a.ui.error = None;
    a.group_selection();
    let made = a.selected_instance();
    made.unwrap_or_else(|| panic!("no group: {:?}", a.ui.error))
}

type Cut = (Vec<i64>, [f64; 4], usize);

/// What is cut: each outline's operations, its box and the tabs on it.
fn cut(d: &ProjectData) -> Vec<Cut> {
    let e = expand::cutting(d);
    let mut out: Vec<Cut> = (e.loops.iter())
        .map(|l| {
            let ops = e.ops.iter().filter(|o| e.op_cuts(o, l));
            let tabs = |o: &patiocnc_core::model::Operation| {
                (o.p.tab_pts.iter().flatten())
                    .filter(|t| t.s == l.id)
                    .filter(|t| shapes::tab_resolve(std::slice::from_ref(l), o.id, t).is_some())
                    .count()
            };
            let n = ops.clone().map(tabs).sum();
            (
                ops.map(|o| o.id.get()).collect(),
                shapes::bbox(l).unwrap(),
                n,
            )
        })
        .collect();
    out.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    out
}

#[track_caller]
fn same_cut(was: &[Cut], now: &[Cut], what: &str) {
    assert_eq!(now.len(), was.len(), "{what}: shapes");
    for w in was {
        let near = |n: &&Cut| (0..4).all(|k| (n.1[k] - w.1[k]).abs() < 0.003);
        let n = now.iter().find(near);
        let n = n.unwrap_or_else(|| panic!("{what}: {:?} is gone", w.1));
        assert_eq!((&n.0, n.2), (&w.0, w.2), "{what}: operations and tabs");
    }
}

/// How the shapes of the open group are held after Done: for the definition placed by `outer`, its own shapes and the number of shapes
/// in each group in it, at any depth.
fn held(d: &ProjectData, outer: ObjectId) -> (usize, Vec<usize>) {
    fn all(d: &ProjectData, part: ObjectId) -> usize {
        let p = d.parts.iter().find(|p| p.id == part).unwrap();
        p.loops.len() + p.children.iter().map(|c| all(d, c.part)).sum::<usize>()
    }
    let top = d.instances.iter().find(|i| i.id == outer).unwrap();
    let p = d.parts.iter().find(|p| p.id == top.part).unwrap();
    let mut groups: Vec<usize> = p.children.iter().map(|c| all(d, c.part)).collect();
    groups.sort_unstable();
    (p.loops.len(), groups)
}

/// Opens the group, runs `f` with the shapes that are in the editor, and presses Done: one step, which undo takes back, and the
/// saved project is the same. Returns how the shapes are held then.
fn done(what: &str, f: impl Fn(&mut App, &[ObjectId])) -> (usize, Vec<usize>) {
    let mut last = None;
    for (turned, mirror) in [(0.0, false), (90.0, true), (33.0, false), (33.0, true)] {
        let what = format!("{what}, turned {turned}, mirrored {mirror}");
        let (mut a, outer) = project(turned, mirror);
        let before = a.doc.data().clone();
        let was = cut(&before);
        assert_eq!(was.len(), 1 + 2 * (SHAPES - 1));
        assert!(was.iter().all(|c| c.0.len() == 1 && c.2 == 1), "{was:?}");
        let steps = a.doc.history().undo_len();
        a.enter_part_edit(outer);
        let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
        assert_eq!(ids.len(), 3);
        f(&mut a, &ids);
        assert!(a.part_editing());
        // the toolpath made meanwhile is of what Done writes
        let whole = a.whole_job().into_owned();
        assert!(a.finish_part_edit(), "{what}: {:?}", a.ui.error);
        same_cut(&was, &cut(a.doc.data()), &what);
        assert!(whole == *a.doc.data(), "{what}");
        assert_eq!(a.doc.history().undo_len(), steps + 1, "{what}");
        let text = patiocnc_core::save_project(a.doc.file()).unwrap();
        let again = patiocnc_core::load_project(&text).unwrap().data;
        same_cut(&was, &cut(&again), &what);
        let now = held(a.doc.data(), outer);
        if let Some(last) = last.replace(now.clone()) {
            assert_eq!(last, now, "{what}");
        }
        a.do_undo_drawing();
        same_cut(&was, &cut(a.doc.data()), &what);
        assert_eq!(a.doc.data().parts, before.parts, "{what}");
    }
    last.unwrap()
}

#[test]
fn group_in_the_editor() {
    let all = done("group all", |a, ids| {
        group(a, ids);
    });
    assert_eq!(all, (0, vec![2, 3]));
    let some = done("group two", |a, ids| {
        group(a, &ids[..2]);
    });
    assert_eq!(some, (1, vec![2, 2]));
    let nested = done("a group in a group", |a, ids| {
        let two = group(a, &ids[..2]);
        group(a, &[two, ids[2]]);
    });
    assert_eq!(nested, (0, vec![2, 3]));
}

#[test]
fn make_part_in_the_editor() {
    let make = |a: &mut App, ids: &[ObjectId]| {
        a.doc.set_selection(ids.iter().copied().collect());
        a.make_part_from_selection();
        assert!(a.selected_instance().is_some(), "{:?}", a.ui.error);
    };
    assert_eq!(done("a Part of all", make), (0, vec![2, 3]));
    assert_eq!(
        done("a Part of two", |a, ids| make(a, &ids[1..])),
        (1, vec![2, 2])
    );
    assert_eq!(
        done("a Part of one", |a, ids| make(a, &ids[1..2])),
        (2, vec![1, 2])
    );
}

/// Two groups in the editor are taken apart, one of them or both, and the group in a group by one level.
#[test]
fn ungroup_in_the_editor() {
    let one = done("ungroup one level", |a, ids| {
        let two = group(a, &ids[..2]);
        group(a, &[two, ids[2]]);
        a.ungroup_selection();
        assert_eq!(a.doc.selection().len(), 2);
    });
    assert_eq!(one, (1, vec![2, 2]));
    let all = done("ungroup all levels, and move", |a, ids| {
        let two = group(a, &ids[..2]);
        group(a, &[two, ids[2]]);
        a.ungroup_selection();
        a.doc.set_selection([two].into());
        a.ungroup_selection();
        assert_eq!(a.doc.data().instances.len(), 1, "the one that was there");
        // so that there is an edit to write back
        a.edit(None, |d| d.loops[0].name = "Edge".into());
    });
    assert_eq!(all, (3, vec![2]));
}

/// The lock of a shape locks its group, there as on the drawing: it stays locked in the group, and Ungroup says why it does nothing.
#[test]
fn a_locked_group_in_the_editor_stays_locked() {
    let held = done("group with a locked shape", |a, ids| {
        a.edit(None, |d| d.loops[0].lock = true);
        let g = group(a, &ids[..2]);
        let locked = |i: &&patiocnc_core::model::PartInstance| i.lock && i.id == g;
        assert_eq!(a.doc.data().instances.iter().filter(locked).count(), 1);
        assert!(a
            .ui
            .error
            .as_deref()
            .is_some_and(|e| e.contains("is locked")));
        a.ui.error = None;
        a.ungroup_selection();
        assert_eq!(a.selected_instance(), Some(g));
        assert!(a.ui.error.is_some(), "a reason");
        let whole = a.whole_job();
        let locked = whole
            .parts
            .iter()
            .flat_map(|p| &p.children)
            .filter(|c| c.lock);
        assert_eq!(locked.count(), 1);
    });
    assert_eq!(held, (1, vec![2, 2]));
}

/// A group made of shapes of a live array, or put in one, comes out with every copy of it.
#[test]
fn a_live_array_and_a_group_in_the_editor_keep_their_copies() {
    let grid = || GridArray {
        cols: 1,
        rows: 2,
        sy: 5.0,
        ..GridArray::default()
    };
    for array_first in [false, true] {
        let (mut a, outer) = project(0.0, false);
        a.enter_part_edit(outer);
        let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
        let array = |a: &mut App, sel: &[ObjectId]| {
            let sel: Selection = sel.iter().copied().collect();
            commands::arrays::create_for(&mut a.doc, &sel, grid(), false).unwrap();
        };
        if array_first {
            array(&mut a, &ids[..2]);
            group(&mut a, &ids[..2]);
        } else {
            let g = group(&mut a, &ids[..2]);
            array(&mut a, &[g]);
        }
        assert_eq!(a.doc.data().arrays.len(), 1);
        let shown = cut(a.doc.data());
        assert_eq!(
            shown.len(),
            2 + 5,
            "the group that was there, two shapes twice, and the third"
        );
        assert!(a.finish_part_edit());
        let now = cut(a.doc.data());
        // the loose shape, and in both copies what the editor showed
        assert_eq!(now.len(), 1 + 2 * (2 + 5), "array first: {array_first}");
        for s in &shown {
            let same = |n: &&Cut| (0..4).all(|k| (n.1[k] - s.1[k]).abs() < 0.003);
            assert!(now.iter().any(|n| same(&n) && n.0 == s.0), "{:?}", s.1);
        }
        assert_eq!(held(a.doc.data(), outer), (1, vec![2, 2, 2]));
        a.report_refusal();
        let said = a.ui.error.unwrap_or_default();
        assert!(said.contains("cannot hold a live array"), "{said}");
    }
}

/// Done says so when what was changed in the group gives the drawing another cutting order. Here nine squares in rows, a group of six
/// of them with a linked copy, and in that copy the link of an inner group is taken off: its shapes are then cut after the others.
#[test]
fn done_says_that_the_cutting_order_is_another_one() {
    let mut a = App::new(None);
    a.ui.step = Step::Design;
    a.edit(None, |d| {
        (d.stock.w, d.stock.h) = (400.0, 500.0);
        d.ops.clear();
        d.loops = (0..9)
            .map(|k| {
                let (x, y) = (30.0 + (k % 3) as f64 * 50.0, 30.0 + (k / 3) as f64 * 50.0);
                shapes::new_rect([x, y], [x + 20.0, y + 20.0], 0.0, None)
            })
            .collect();
        patiocnc_core::ids::normalize(d);
        let all = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(d, &all, OpKind::Outside);
    });
    let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
    let n = |k: usize| ids[k - 1];
    let group = |a: &mut App, of: &[ObjectId]| {
        a.doc.set_selection(of.iter().copied().collect());
        a.group_selection();
        a.selected_instance().unwrap()
    };
    let first = group(&mut a, &[n(1), n(3), n(4), n(7), n(8), n(9)]);
    let sel = Selection::from([first]);
    let by = [7.0, 160.0];
    let r = patiocnc_core::commands::groups::duplicate_linked(&mut a.doc, &sel, by);
    a.group_command(r);
    let copy = a.doc.data().instances.iter().find(|i| i.id != first);
    let copy = copy.unwrap().id;
    a.enter_part_edit(first);
    let four = group(&mut a, &[n(3), n(4), n(8), n(9)]);
    let held = group(&mut a, &[n(1), four]);
    assert!(a.close_part_editor());
    let around = group(&mut a, &[n(2), n(6), copy]);
    let outer = group(&mut a, &[n(5), around]);
    let order = |a: &App| -> Vec<Vec<i64>> {
        let cut = patiocnc_core::expand::cutting(a.doc.data());
        cut.loops.iter().map(|l| l.pts.clone()).collect()
    };
    let was = order(&a);
    let says = |a: &mut App| {
        a.report_refusal();
        (a.ui.error.iter()).any(|e| e.contains("cut in another order now"))
    };
    assert!(!says(&mut a), "{:?}", a.ui.error);
    for id in [outer, around, copy] {
        a.enter_part_edit(id);
    }
    a.doc.set_selection([held].into());
    a.unlink_selection();
    assert!(!says(&mut a), "{:?}", a.ui.error);
    assert!(a.close_part_editor());
    let now = order(&a);
    assert_ne!(was, now);
    let sorted = |mut v: Vec<Vec<i64>>| {
        v.sort();
        v
    };
    assert_eq!(sorted(was), sorted(now), "the same shapes");
    assert!(says(&mut a), "{:?}", a.ui.error);
}
