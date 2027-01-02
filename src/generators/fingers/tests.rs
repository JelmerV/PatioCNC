//! Ext 5b gate: the finger generator gives what `commands::generate::refit_fingers` gave (and, since Ext 5e, says when it
//! detaches a set), a stock-thickness edit refits in the same step, undo puts stock and fingers back together, redo is the same and cuts nothing again.
use std::sync::atomic::AtomicBool;

use super::*;
use crate::commands::project::set_stock;
use crate::document::Document;
use crate::generators::{follow, Limits, Touched, REGISTRY};
use crate::history::Scope;
use crate::model::{FingerSpec, ProjectFile, TabPt};

fn runs() -> usize {
    RUNS.with(std::cell::Cell::get)
}

fn spec(id: i64, edges: [u8; 4], depth: f64) -> FingerSpec {
    FingerSpec {
        id,
        edges,
        width: 10.0,
        clearance: 0.1,
        depth,
        dog: None,
        undercut: None,
    }
}

/// Three finger cuts for 12 mm: set 1 (slots at the bottom, a plate with an operation and a manual tab), set 2 (tabs on
/// two sides, moved after it was cut), set 3 (whose plate was stretched since: stale), and a plain rectangle.
fn project() -> ProjectFile {
    let mut f = crate::shapes::blank_project();
    let d = &mut f.data;
    d.loops.clear();
    d.stock.t = 12.0;
    let tool = d.tools[0].id.clone();
    let op = crate::ids::OperationId::from_wire(1).unwrap();
    let mut p = crate::shapes::default_op_params(&tool);
    p.tab_pts = Some(Vec::new());
    d.ops.push(crate::model::Operation {
        id: op,
        name: String::new(),
        p,
    });
    let (mut a, _) = joints::make_fingers(
        [0.0, 0.0, 100.0, 50.0],
        &spec(1, [2, 0, 0, 0], 12.0),
        Some(op),
    )
    .unwrap();
    for l in &mut a {
        l.ops = vec![op];
    }
    let (mut b, _) = joints::make_fingers(
        [150.0, 0.0, 230.0, 60.0],
        &spec(2, [1, 0, 1, 0], 12.0),
        None,
    )
    .unwrap();
    for l in &mut b {
        crate::shapes::translate(l, 5.0, 7.0);
    }
    let (mut c, _) = joints::make_fingers(
        [0.0, 100.0, 60.0, 160.0],
        &spec(3, [0, 2, 0, 2], 12.0),
        None,
    )
    .unwrap();
    for l in &mut c {
        for p in l.pts.moving().chunks_mut(2) {
            p[0] += p[0] / 10;
        }
    }
    d.loops.extend(a);
    d.loops.extend(b);
    d.loops.extend(c);
    d.loops.push(crate::shapes::new_rect(
        [300.0, 0.0],
        [320.0, 20.0],
        0.0,
        None,
    ));
    crate::ids::normalize(d);
    let first = d.loops[0].id;
    if let Some(v) = d.ops[0].p.tab_pts.as_mut() {
        v.push(TabPt {
            s: first,
            place: crate::model::Place::new(3, 0.5),
        });
    }
    f
}

/// `commands::generate::refit_fingers` as it was before Ext 5b, the reference the generator must match.
fn old_refit(d: &mut ProjectData, t: f64) -> Option<String> {
    let mut ids: Vec<i64> = d
        .loops
        .iter()
        .filter_map(|l| {
            l.fj.as_ref()
                .filter(|s| (s.depth - t).abs() > 1e-9)
                .map(|s| s.id)
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut msg = None;
    for id in ids {
        let idx: Vec<usize> = (0..d.loops.len())
            .filter(|&i| d.loops[i].fj.as_ref().is_some_and(|s| s.id == id))
            .collect();
        let group: Vec<&LoopData> = idx.iter().map(|&i| &d.loops[i]).collect();
        match joints::refit(&group, t) {
            Refit::Done(ls) if ls.len() == idx.len() => {
                for (&i, l) in idx.iter().zip(ls) {
                    let (sid, ops) = (d.loops[i].id, d.loops[i].ops.clone());
                    d.loops[i] = LoopData { id: sid, ops, ..l };
                }
            }
            Refit::Done(_) | Refit::Stale => {
                for &i in &idx {
                    d.loops[i].fj = None;
                }
            }
            Refit::Unfit => {
                msg = Some(crate::i18n::tr_f(
                    "The fingers do not fit a material {t} mm thick: they stay as they were.",
                    &[("t", &t)],
                ));
            }
        }
    }
    msg
}

#[test]
fn the_generator_gives_what_the_old_refit_gave() {
    let never = AtomicBool::new(false);
    for t in [12.0, 9.0, 15.5, 3.0, 80.0] {
        let base = project().data;
        let mut want = base.clone();
        want.stock.t = t;
        let want_msg = old_refit(&mut want, t);
        let mut got = base.clone();
        got.stock.t = t;
        let touched = Touched::of([Dependency::StockThickness]);
        let done = follow(REGISTRY, &mut got, &touched, &[], &never, Limits::default()).unwrap();
        assert_eq!(got, want, "thickness {t}");
        // the note says what the old one said, and (Ext 5e) that set 3 was detached
        let detached = (t != 12.0)
            .then_some("The fingers of 1 shape were changed by hand and were not cut again.");
        let want_note = [want_msg.as_deref(), detached]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(done.note().unwrap_or_default(), want_note, "thickness {t}");
    }
}

#[test]
fn each_cut_is_a_set_that_reads_only_the_thickness() {
    let d = project().data;
    let sets = FINGERS.instances(&d, SetScope::Drawing);
    assert_eq!(sets.iter().map(|i| i.key).collect::<Vec<_>>(), [1, 2, 3]);
    for i in &sets {
        assert_eq!(i.dependencies, [Dependency::StockThickness]);
        assert!(!i.members.is_empty());
    }
    let plate = sets.iter().flat_map(|i| &i.members).count();
    assert_eq!(plate, d.loops.iter().filter(|l| l.fj.is_some()).count());
}

#[test]
fn a_thickness_edit_refits_in_one_step_and_undo_redo_never_cut_again() {
    let mut doc = Document::new(project(), String::new());
    let before = doc.data().clone();
    let ids: Vec<_> = before.loops.iter().map(|l| l.id).collect();
    let mut stock = before.stock.clone();
    stock.t = 9.0;
    let n = runs();
    let o = set_stock(&mut doc, stock.clone(), false).unwrap();
    assert_eq!(
        o.value.as_deref(),
        Some("The fingers of 1 shape were changed by hand and were not cut again.")
    );
    assert_eq!(runs() - n, 3, "each cut ran once");
    let after = doc.data().clone();
    assert_eq!(after.stock.t, 9.0);
    let mut want = before.clone();
    want.stock = stock;
    old_refit(&mut want, 9.0);
    assert_eq!(after, want, "set 1 and 2 cut for 9 mm, set 3 detached");
    assert_eq!(
        after.loops.iter().map(|l| l.id).collect::<Vec<_>>(),
        ids,
        "every shape kept its id"
    );
    assert_eq!(
        after.ops[0].p.tab_pts.as_ref().map(Vec::len),
        Some(1),
        "the tab stays on its plate"
    );
    let depth = |id| {
        after
            .loops
            .iter()
            .find_map(|l| l.fj.as_ref().filter(|s| s.id == id).map(|s| s.depth))
    };
    assert_eq!((depth(1), depth(2)), (Some(9.0), Some(9.0)));
    assert_ne!(
        after.loops[0].pts, before.loops[0].pts,
        "the slots are cut again"
    );
    assert!(
        after
            .loops
            .iter()
            .filter(|l| l.fj.as_ref().is_some_and(|s| s.id == 3))
            .count()
            == 0
    );
    assert_eq!(doc.history().undo_len(), 1);
    let n = runs();
    assert!(doc.undo(Scope::All).is_some_and(|c| c.any()));
    assert_eq!(*doc.data(), before, "stock and fingers come back together");
    assert!(doc.redo(Scope::All).is_some_and(|c| c.any()));
    assert_eq!(*doc.data(), after, "redo is the same");
    assert!(doc.undo(Scope::All).is_some() && doc.redo(Scope::All).is_some());
    assert_eq!(*doc.data(), after);
    assert_eq!(runs(), n, "undo and redo replay the recorded fingers");
}

#[test]
fn a_dragged_thickness_is_one_step() {
    let mut doc = Document::new(project(), String::new());
    let before = doc.data().clone();
    let mut stock = before.stock.clone();
    for t in [11.0, 10.0, 9.0] {
        stock.t = t;
        set_stock(&mut doc, stock.clone(), true).unwrap();
    }
    doc.end_continuous();
    let mut want = before.clone();
    want.stock = stock;
    // each frame refits what the last left: the result is the one a single change gives
    old_refit(&mut want, 9.0);
    let fj = |d: &ProjectData| -> Vec<Option<f64>> {
        d.loops
            .iter()
            .map(|l| l.fj.as_ref().map(|s| s.depth))
            .collect()
    };
    assert_eq!(fj(doc.data()), fj(&want));
    assert_eq!(doc.history().undo_len(), 1);
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before);
}

#[test]
fn fingers_that_do_not_fit_stay_and_the_note_says_so() {
    let mut doc = Document::new(project(), String::new());
    let before = doc.data().clone();
    let mut stock = before.stock.clone();
    stock.t = 80.0;
    let o = set_stock(&mut doc, stock, false).unwrap();
    assert!(o.value.is_some_and(|m| m.contains("80")));
    assert_eq!(doc.data().stock.t, 80.0);
    let fingers = |d: &ProjectData| -> Vec<LoopData> {
        d.loops
            .iter()
            .filter(|l| l.fj.as_ref().is_some_and(|s| s.id != 3))
            .cloned()
            .collect()
    };
    assert_eq!(
        fingers(doc.data()),
        fingers(&before),
        "the sets that do not fit keep their shapes"
    );
}

#[test]
fn a_project_without_fingers_changes_only_its_stock() {
    let mut f = project();
    f.data.loops.retain(|l| l.fj.is_none());
    let mut doc = Document::new(f, String::new());
    let before = doc.data().clone();
    let mut stock = before.stock.clone();
    stock.t = 4.0;
    let n = runs();
    set_stock(&mut doc, stock.clone(), false).unwrap();
    assert_eq!(runs(), n);
    let mut want = before;
    want.stock = stock;
    assert_eq!(*doc.data(), want);
}

#[test]
fn a_refit_keeps_what_the_person_set_on_a_plate() {
    // an upright plate (set 1) and a moved one (set 2), each named, locked, hidden, with a start point and in a live array
    let mut f = project();
    let d = &mut f.data;
    let marked: Vec<usize> = [1, 2]
        .iter()
        .filter_map(|id| {
            d.loops
                .iter()
                .position(|l| l.fj.as_ref().is_some_and(|s| s.id == *id))
        })
        .collect();
    assert_eq!(marked.len(), 2);
    for &i in &marked {
        let l = &mut d.loops[i];
        l.name = "Side".into();
        l.lock = true;
        l.hide = true;
        l.start = crate::shapes::places::round(l, 0.25);
        l.arr = Some(4);
    }
    let before = d.clone();
    d.stock.t = 9.0;
    let touched = Touched::of([Dependency::StockThickness]);
    follow(
        REGISTRY,
        d,
        &touched,
        &[],
        &AtomicBool::new(false),
        Limits::default(),
    )
    .unwrap();
    for &i in &marked {
        let (l, old) = (&d.loops[i], &before.loops[i]);
        assert_eq!(l.fj.as_ref().map(|s| s.depth), Some(9.0), "cut again");
        assert_ne!(l.pts, old.pts);
        assert_eq!(
            (&l.name, l.lock, l.hide, l.start, l.arr),
            (&old.name, old.lock, old.hide, old.start, old.arr),
            "only the outline and the finger settings change"
        );
        assert_eq!(
            (l.id, &l.ops, l.grp, l.lay),
            (old.id, &old.ops, old.grp, old.lay)
        );
    }
}

/// Plates with tabs of two operations and a start get finger joints and then another thickness, loose or in a group in a group that was
/// mirrored and turned first: where everything is on the stock.
fn cut_with_tabs(grouped: bool, turn: f64) -> (Vec<[f64; 2]>, Option<String>) {
    use crate::commands::{self, groups, modify};
    use crate::settings::FieldValue;
    use crate::shapes::{self, places};
    use crate::tools::{fingers, ShapeTool, ToolContext};
    let mut f = shapes::blank_project();
    f.data.stock.t = 12.0;
    let tool = f.data.tools[0].id.clone();
    for id in [1, 2] {
        let mut p = shapes::default_op_params(&tool);
        (p.tabs, p.tab_pts) = (true, Some(vec![]));
        f.data.ops.push(crate::model::Operation {
            id: crate::ids::OperationId::from_wire(id).unwrap(),
            name: String::new(),
            p,
        });
    }
    let mut doc = Document::new(f, String::new());
    let rects = [[0.0, 0.0, 100.0, 50.0], [120.0, 10.0, 190.0, 90.0]].map(|b| {
        let (a, b, radius) = ([b[0], b[1]], [b[2], b[3]], 0.0);
        let drawn = shapes::Drawing::Rect { a, b, radius };
        drawn.shape().expect("a rectangle")
    });
    let ids = commands::add_shapes(&mut doc, None, rects.into())
        .unwrap()
        .value;
    commands::scripted::run(&mut doc, None, |d| {
        let ProjectData { ops, loops, .. } = d;
        for l in loops.iter_mut() {
            l.start = places::round(l, 0.9);
            for (o, shares) in ops.iter_mut().zip([[0.05, 0.4, 0.7], [0.2, 0.55, 0.97]]) {
                l.add_operation(o.id);
                let at = shares.map(|s| TabPt {
                    s: l.id,
                    place: places::round(l, s).unwrap(),
                });
                o.p.tab_pts.get_or_insert_default().extend(at);
            }
        }
    })
    .unwrap();
    let mut sel: crate::selection::Selection = ids.into_iter().collect();
    if grouped {
        groups::group(&mut doc, &sel).unwrap();
        let other = shapes::new_ellipse([300.0, 0.0], [320.0, 20.0], None);
        sel = doc.selection().clone();
        sel.extend(
            commands::add_shapes(&mut doc, None, vec![other])
                .unwrap()
                .value,
        );
        groups::group(&mut doc, &sel).unwrap();
        sel = doc.selection().clone();
    }
    let at = |deg, doc: &mut Document| {
        modify::rotate(doc, &sel, [80.0, 40.0], deg).unwrap();
    };
    let flip = |doc: &mut Document| {
        // (about a line of its own, wherever the middle of the selection is)
        commands::scripted::run(doc, None, |d| {
            if grouped {
                crate::parts::mirror_instances_about(d, &sel, true, [80.0, 40.0]);
            } else {
                shapes::mirror_selection_about(&mut d.loops, &mut d.ops, &sel, true, [80.0, 40.0]);
            }
        })
        .unwrap();
    };
    flip(&mut doc);
    at(turn, &mut doc);
    doc.set_selection(sel.clone());
    assert_eq!(doc.take_follow_note(), None);
    let mut v = crate::settings::Values::defaults(fingers::FIELDS);
    for (k, x) in [
        (fingers::RIGHT, fingers::SLOTS),
        (fingers::TOP, fingers::TABS),
    ] {
        v.set(k, FieldValue::Choice(x), &Default::default())
            .unwrap();
    }
    let plan = fingers::FINGERS.plan(&ToolContext::of(&doc), &v).unwrap();
    commands::tools::commit(&mut doc, &plan).unwrap();
    for t in [9.0, 7.0] {
        let mut s = doc.data().stock.clone();
        s.t = t;
        assert_eq!(set_stock(&mut doc, s, false).unwrap().value, None);
    }
    let e = crate::expand::for_cutting(doc.data());
    let d = &e.data;
    let mut out: Vec<[f64; 2]> = vec![];
    for l in d.loops.iter().filter(|l| l.start.is_some()) {
        out.extend(places::start_point(l));
        for o in &d.ops {
            let own = o.p.tab_pts.iter().flatten().filter(|t| t.s == l.id);
            out.extend(own.map(|t| places::point_at(l, &t.place).unwrap().0));
        }
    }
    out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    (out, doc.take_follow_note())
}

#[test]
fn tabs_of_finger_joints_in_a_mirrored_group_are_where_those_of_loose_ones_are() {
    for turn in [0.0, 90.0, 180.0] {
        let (loose, said) = cut_with_tabs(false, turn);
        let (grouped, also) = cut_with_tabs(true, turn);
        assert_eq!((said, also), (None, None));
        assert_eq!((loose.len(), grouped.len()), (14, 14), "{turn}");
        for p in &loose {
            let near = |q: &&[f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.01;
            assert!(
                grouped.iter().any(|q| near(&q)),
                "{turn}: {p:?} of {loose:?} in {grouped:?}"
            );
        }
    }
}
