//! Edits that generated shapes follow (Ext 5a): one step, undo and redo without regeneration, stale and cancelled plans.
use std::sync::atomic::AtomicBool;

use super::*;
use crate::generators::testgen::{member, project, square, Fault, Square};
use crate::generators::{CoordError, DynGenerator, Limits, Mode};
use crate::history::Scope;
use crate::model::ProjectFile;

fn squares_doc(groups: &[(i64, &str)]) -> Document {
    let mut f: ProjectFile = shapes::blank_project();
    f.data = project(groups);
    Document::new(f, String::new())
}

fn side(doc: &Document, gid: i64) -> Vec<i64> {
    let l = doc.data().loops.iter().find(|l| l.grp == Some(gid));
    l.map(|l| l.pts.to_vec()).unwrap_or_default()
}

#[test]
fn an_edit_and_what_follows_it_are_one_step_and_undo_redo_never_regenerate() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let reg: [&dyn DynGenerator; 1] = [&g];
    let mut doc = squares_doc(&[(5, "sq"), (6, "sq")]);
    let before = doc.data().clone();
    let o = crate::commands::regen::run_following(&mut doc, &reg, Some("Stock"), false, &[], |d| {
        d.stock.t = 7.0
    })
    .unwrap();
    let ((), report) = o.value.unwrap();
    assert_eq!(report.changed.len(), 2);
    assert_eq!(side(&doc, 5), square([0.0, 0.0], 7.0).pts);
    assert_eq!(
        doc.history().undo_len(),
        1,
        "the thickness and both squares are one step"
    );
    let after = doc.data().clone();
    let calls = g.calls();
    assert!(doc.undo(Scope::All).is_some_and(|c| c.any()));
    assert_eq!(*doc.data(), before, "stock and squares come back together");
    assert!(doc.redo(Scope::All).is_some_and(|c| c.any()));
    assert_eq!(*doc.data(), after, "redo gives the same result");
    assert_eq!(g.calls(), calls, "undo and redo replay what was recorded");
}

/// A linked fillet on a picked corner of a generated shape rounds that corner of the one that is made again, in the same step.
#[test]
fn a_picked_corner_of_a_generated_shape_is_the_same_one_after_regeneration() {
    use crate::shapes::linked::{put, Feature};
    let g = Square::new("sq", 1, Mode::Automatic);
    let reg: [&dyn DynGenerator; 1] = [&g];
    let mut doc = squares_doc(&[(5, "sq")]);
    let source = member(doc.data(), 5);
    let run = |doc: &mut Document, t: f64| {
        crate::commands::regen::run_following(doc, &reg, Some("Stock"), false, &[], |d| {
            d.stock.t = t
        })
        .expect("a step")
        .value
        .expect("regenerates");
    };
    run(&mut doc, 20.0);
    let f = Feature::Fillet {
        source,
        radius_mm: 2.0,
        corners: Some([2].into()),
        point_count: Some(4),
    };
    crate::commands::run(&mut doc, None, |d| put(d, None, f.clone(), None).map(drop))
        .expect("a step")
        .value
        .expect("puts");
    run(&mut doc, 30.0);
    let made = doc.data().groups.iter().find(|g| g.id != 5);
    let made = made.expect("the fillet");
    assert_eq!(made.linked.as_ref(), Some(&f));
    let has = |p: [i64; 2]| side(&doc, made.id).chunks(2).any(|q| q == p);
    let mm = 1000;
    assert!(has([0, 0]) && has([30 * mm, 0]) && has([0, 30 * mm]));
    assert!(!has([30 * mm, 30 * mm]), "the picked one is round");
}

#[test]
fn an_edit_that_touches_nothing_runs_no_generator_and_makes_no_step() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let reg: [&dyn DynGenerator; 1] = [&g];
    let mut doc = squares_doc(&[(5, "sq")]);
    let o = crate::commands::regen::run_following(&mut doc, &reg, None, false, &[], |d| {
        d.stock.w += 10.0
    })
    .unwrap();
    assert!(o.value.unwrap().1.ran.is_empty());
    assert_eq!((g.calls(), doc.history().undo_len()), (0, 1));
    let before = doc.data().clone();
    let o =
        crate::commands::regen::run_following(&mut doc, &reg, None, false, &[], |_| ()).unwrap();
    assert!(!o.changed.any());
    assert_eq!(
        (g.calls(), doc.history().undo_len(), doc.data()),
        (0, 1, &before)
    );
}

#[test]
fn a_refused_regeneration_refuses_the_edit_too() {
    let g = Square::faulty("sq", 1, Fault::Fail);
    let reg: [&dyn DynGenerator; 1] = [&g];
    let mut doc = squares_doc(&[(5, "sq")]);
    let before = doc.data().clone();
    let rev = doc.edit_ver();
    let o = crate::commands::regen::run_following(&mut doc, &reg, None, false, &[], |d| {
        d.stock.t = 7.0
    })
    .unwrap();
    assert!(matches!(o.value, Err(CoordError::Failed { .. })));
    assert!(!o.changed.any());
    assert_eq!(
        (doc.data(), doc.edit_ver(), doc.history().undo_len()),
        (&before, rev, 0)
    );
    // the dropped working copy does not leak into the next command
    let o = crate::commands::regen::run_following(&mut doc, &[], None, false, &[], |d| {
        d.stock.w += 1.0
    })
    .unwrap();
    assert!(o.changed.any());
    assert_eq!(doc.data().stock.t, before.stock.t);
}

#[test]
fn a_gesture_and_what_follows_it_stay_one_step() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let reg: [&dyn DynGenerator; 1] = [&g];
    let mut doc = squares_doc(&[(5, "sq")]);
    let before = doc.data().clone();
    for t in [2.0, 3.0, 4.0] {
        crate::commands::regen::run_following(&mut doc, &reg, None, true, &[], |d| d.stock.t = t)
            .unwrap();
    }
    doc.end_continuous();
    assert_eq!(side(&doc, 5), square([0.0, 0.0], 4.0).pts);
    assert_eq!(doc.history().undo_len(), 1);
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before);
}

#[test]
fn a_staged_plan_commits_once_and_only_at_its_revision() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let reg: [&dyn DynGenerator; 1] = [&g];
    let mut doc = squares_doc(&[(5, "sq"), (6, "sq")]);
    let snap = doc.edit_snapshot();
    let rev = doc.edit_ver();
    let never = AtomicBool::new(false);
    let plan = crate::commands::regen::plan_edit_with(
        &reg,
        &snap,
        rev,
        &[],
        &never,
        Limits::default(),
        |d| d.stock.t = 6.0,
    )
    .unwrap();
    assert!(!plan.is_empty());
    // the project moves on before the plan comes back: it is refused and changes nothing
    let stale = plan.clone();
    crate::commands::regen::run_following(&mut doc, &[], None, false, &[], |d| d.stock.w += 1.0)
        .unwrap();
    let now = doc.data().clone();
    let o = crate::commands::regen::commit_plan(&mut doc, None, stale).unwrap();
    assert!(matches!(o.value, Err(CoordError::Stale { planned, .. }) if planned == rev));
    assert_eq!((doc.data(), doc.history().undo_len()), (&now, 1));
    // staged again at the current revision it commits as one step
    let snap = doc.edit_snapshot();
    let plan = crate::commands::regen::plan_edit_with(
        &reg,
        &snap,
        doc.edit_ver(),
        &[],
        &never,
        Limits::default(),
        |d| d.stock.t = 6.0,
    )
    .unwrap();
    let o = crate::commands::regen::commit_plan(&mut doc, Some("Stock"), plan).unwrap();
    assert_eq!(o.value.unwrap().changed.len(), 2);
    assert_eq!(
        (side(&doc, 6), doc.history().undo_len()),
        (square([0.0, 0.0], 6.0).pts.to_vec(), 2)
    );
}

#[test]
fn a_cancelled_plan_stages_nothing() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let reg: [&dyn DynGenerator; 1] = [&g];
    let mut doc = squares_doc(&[(5, "sq")]);
    let snap = doc.edit_snapshot();
    let stop = AtomicBool::new(true);
    let r = crate::commands::regen::plan_edit_with(
        &reg,
        &snap,
        doc.edit_ver(),
        &[],
        &stop,
        Limits::default(),
        |d| d.stock.t = 6.0,
    );
    assert_eq!(r.unwrap_err(), CoordError::Cancelled);
    // cancelled with nothing to regenerate is cancelled too: a stopped job never commits
    let r = crate::commands::regen::plan_edit_with(
        &reg,
        &snap,
        doc.edit_ver(),
        &[],
        &stop,
        Limits::default(),
        |d| d.stock.w = 6.0,
    );
    assert_eq!(r.unwrap_err(), CoordError::Cancelled);
}

#[test]
fn explicit_regeneration_is_asked_for_by_key() {
    let g = Square::new("sq", 1, Mode::Explicit);
    let reg: [&dyn DynGenerator; 1] = [&g];
    let mut doc = squares_doc(&[(5, "sq:1")]);
    let src = member(doc.data(), 5);
    assert!(!src.is_none());
    crate::commands::regen::run_following(&mut doc, &reg, None, false, &[], |d| d.stock.t = 5.0)
        .unwrap();
    assert_eq!(
        (g.calls(), side(&doc, 5)),
        (0, square([0.0, 0.0], 1.0).pts.to_vec())
    );
    let key = crate::generators::InstanceKey::drawing(crate::generators::GeneratorId("sq"), 5);
    let o =
        crate::commands::regen::regenerate_with(&mut doc, &reg, Some("Regenerate"), &[key.into()])
            .unwrap();
    assert_eq!(o.value.unwrap().ran, [key]);
    assert_eq!(side(&doc, 5), square([30.0, 40.0], 5.0).pts);
    assert_eq!(doc.history().undo_len(), 2);
}
