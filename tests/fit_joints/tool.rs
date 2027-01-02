//! Fit joints J5: the registered tool (E1, E2). Its plan is deterministic and makes the same fitted set as the command,
//! its preview is what OK writes, a stale plan is refused, one undo step takes it back; it says why it cannot run; opened on
//! a fitted set its form holds the set's settings and OK fits the set again in one step; single features switched off by
//! key stay as drawn; and what the overlay and the window show (`tools::fit_joints::found`) lies on the shapes where they
//! stand, after a move and a mirror too.
use patiocnc_core::commands::fit_joints::{
    edit_fit_set, fit_selection, selected_fit_set, selected_fit_values,
};
use patiocnc_core::commands::tools::{commit, CommitError};
use patiocnc_core::commands::{modify, translate_selection};
use patiocnc_core::document::Document;
use patiocnc_core::fit_joints::{FeatureKind, Fit};
use patiocnc_core::history::Scope;
use patiocnc_core::model::{Generated, LoopData, ProjectData};
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes;
use patiocnc_core::tools::fit_joints::{self as tool, found, State, FIT_JOINTS};
use patiocnc_core::tools::{ShapeTool, ToolContext, ToolError, ToolPlan, Unavailable};

use super::imported;

/// A project with `loops` and a loose open line beside them on stock `t` mm thick, the design selected.
fn doc_of(loops: Vec<LoopData>, t: f64) -> Document {
    let mut f = shapes::blank_project();
    f.data.loops = loops;
    f.data.loops.extend(shapes::new_poly(
        &[[-100.0, -100.0], [-90.0, -95.0]],
        false,
        None,
    ));
    f.data.stock.t = t;
    f.data.stock.w = 1200.0;
    f.data.stock.h = 1200.0;
    patiocnc_core::ids::normalize(&mut f.data);
    let mut doc = Document::new(f, String::new());
    let sel = design(doc.data());
    doc.set_selection(sel);
    doc
}

/// Every shape but the loose line (the last one).
fn design(d: &ProjectData) -> Selection {
    d.loops[..d.loops.len() - 1].iter().map(|l| l.id).collect()
}

fn values(set: &[(&str, FieldValue)]) -> Values {
    let mut v = Values::defaults(tool::DESCRIPTOR.fields);
    for (k, x) in set {
        v.set(k, x.clone(), &FieldContext::default()).unwrap();
    }
    v
}

/// A length as these tests write it.
fn mm(v: f64) -> String {
    format!("{v} mm")
}

fn plan(doc: &Document, v: &Values) -> ToolPlan {
    FIT_JOINTS.plan(&ToolContext::of(doc), v).unwrap()
}

/// Plans with `v` and commits the plan.
fn commit_plan(doc: &mut Document, v: &Values) -> Result<Selection, CommitError> {
    let p = plan(doc, v);
    commit(doc, &p).map(|o| o.value)
}

fn set_key(d: &ProjectData) -> Option<i64> {
    d.groups.iter().find_map(|g| match &g.generated {
        Some(Generated::FitJoints(_)) => Some(g.id),
        _ => None,
    })
}

#[test]
fn the_plan_is_the_commands_fitted_set_and_its_preview_is_what_ok_writes() {
    for (name, t) in [("box-3mm.svg", 4.0), ("egg-crate-3mm.dxf", 6.0)] {
        let mut doc = doc_of(imported(name), t);
        let v = values(&[(tool::FIT, FieldValue::Choice(tool::SLIP))]);
        let (a, b) = (plan(&doc, &v), plan(&doc, &v));
        assert_eq!(a, b, "{name}: deterministic");
        assert_eq!(a.note_ids(), [tool::FITTED], "{name}");
        let sid = doc.data().sid;
        let (after, sel) = a.preview(doc.data());
        assert_eq!(doc.data().sid, sid, "{name}: the preview took no id");
        let before = doc.data().clone();
        commit(&mut doc, &a).unwrap();
        assert_eq!(doc.data(), &after, "{name}");
        assert_eq!(doc.selection(), &sel, "{name}");
        assert_eq!(
            doc.selection(),
            &design(&before),
            "{name}: the set is selected"
        );
        assert_eq!(doc.history().undo_len(), 1, "{name}");
        assert_eq!(doc.history().undo_label(0), "Fit joints", "{name}");
        // the same set as the command makes with the same settings
        let mut other = doc_of(imported(name), t);
        let sel = design(other.data());
        let p = tool::params(&v).unwrap();
        let groups = p.groups_in(&imported(name));
        let report = fit_selection(&mut other, &sel, &p.fit_params(groups))
            .unwrap()
            .value
            .unwrap();
        assert_eq!(other.data().loops, doc.data().loops, "{name}");
        assert_eq!(other.data().groups, doc.data().groups, "{name}");
        assert_eq!(Some(report.key), set_key(doc.data()));
        assert!(report.adjusted > 0 && report.refused == 0, "{report:?}");
        doc.undo(Scope::All).unwrap();
        assert_eq!(doc.data().loops, before.loops, "{name}");
        assert_eq!(doc.data().groups, before.groups, "{name}");
        doc.redo(Scope::All).unwrap();
        assert_eq!(doc.data(), &after, "{name}");
    }
}

#[test]
fn a_stale_plan_is_refused_and_other_settings_make_another_key() {
    let v = values(&[]);
    let mut doc = doc_of(imported("box-3mm.svg"), 4.0);
    let p = plan(&doc, &v);
    let line = doc.data().loops.last().map(|l| l.id).unwrap();
    translate_selection(&mut doc, &Selection::from([line]), 1.0, 0.0).unwrap();
    let before = doc.data().clone();
    assert_eq!(commit(&mut doc, &p), Err(CommitError::Stale));
    assert_eq!(doc.data(), &before);
    let p = plan(&doc, &v);
    let one: Selection = design(doc.data()).into_iter().take(2).collect();
    doc.set_selection(one);
    assert_eq!(commit(&mut doc, &p), Err(CommitError::Stale));
    let loose = values(&[(tool::FIT, FieldValue::Choice(tool::LOOSE))]);
    assert_ne!(plan(&doc, &v).key, plan(&doc, &loose).key);
    assert!(commit_plan(&mut doc, &v).is_ok());
}

#[test]
fn it_says_why_it_cannot_run() {
    let mut doc = doc_of(imported("box-3mm.svg"), 4.0);
    let v = values(&[]);
    let why = |doc: &Document| FIT_JOINTS.available(&ToolContext::of(doc));
    doc.set_selection(Selection::new());
    assert_eq!(why(&doc), Err(Unavailable::NoSelection));
    assert_eq!(
        FIT_JOINTS.plan(&ToolContext::of(&doc), &v),
        Err(ToolError::Unavailable(Unavailable::NoSelection))
    );
    // the loose open line alone: nothing closed to fit
    let line = doc.data().loops.last().map(|l| l.id).unwrap();
    doc.set_selection(Selection::from([line]));
    assert_eq!(why(&doc), Err(Unavailable::Needs(tool::DESCRIPTOR.needs)));
    // a square has no joints: the plan says so and changes nothing
    let mut f = shapes::blank_project();
    f.data.loops = vec![shapes::new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None)];
    patiocnc_core::ids::normalize(&mut f.data);
    let mut sq = Document::new(f, String::new());
    sq.set_selection(sq.data().loops.iter().map(|l| l.id).collect());
    assert_eq!(why(&sq), Ok(()));
    let p = plan(&sq, &v);
    assert!(p.edits.is_empty() && p.note_ids() == [tool::NONE], "{p:?}");
    // a locked layer
    let mut f = doc.file().clone();
    f.data.layers = vec![patiocnc_core::model::Layer {
        id: patiocnc_core::ids::LayerId::FIRST,
        name: "Layer 1".into(),
        color: String::new(),
        hidden: false,
        locked: true,
    }];
    let mut locked = Document::new(f, String::new());
    let sel = design(locked.data());
    locked.set_selection(sel);
    assert!(
        matches!(why(&locked), Err(Unavailable::Refused(k)) if k.contains("locked")),
        "{:?}",
        why(&locked)
    );
}

#[test]
fn opened_on_a_set_the_form_holds_its_settings_and_ok_fits_it_again_in_one_step() {
    let mut doc = doc_of(imported("egg-crate-3mm.dxf"), 4.0);
    let v = values(&[(tool::FIT, FieldValue::Choice(tool::SLIP))]);
    commit_plan(&mut doc, &v).unwrap();
    let key = set_key(doc.data()).unwrap();
    let sel = doc.selection().clone();
    let (k, saved) = selected_fit_values(doc.data(), &sel).unwrap();
    assert_eq!(k, key);
    assert_eq!(saved, v, "the settings it was made with");
    let mut loose = saved.clone();
    loose
        .set(
            tool::FIT,
            FieldValue::Choice(tool::LOOSE),
            &FieldContext::default(),
        )
        .unwrap();
    let before = doc.data().clone();
    let steps = doc.history().undo_len();
    assert_eq!(edit_fit_set(&mut doc, key, &loose).unwrap().value, None);
    assert_eq!(doc.history().undo_len(), steps + 1, "one step");
    let (_, p) = selected_fit_set(doc.data(), &sel).unwrap();
    assert!(p.groups.iter().all(|g| g.fit == Fit::Loose), "{p:?}");
    assert_ne!(doc.data().loops, before.loops, "wider slots");
    // the slots are 4 + 0.4 mm wide now
    let f = found(doc.data(), &sel, None).unwrap();
    assert!(
        f.marks.iter().all(|m| m.state == State::Fitted(4.4)),
        "{:?}",
        f.marks[0].state
    );
    doc.undo(Scope::All).unwrap();
    assert_eq!(*doc.data(), before);
}

#[test]
fn a_feature_switched_off_by_key_stays_as_drawn_on_every_copy() {
    let mut doc = doc_of(imported("box-3mm.svg"), 4.0);
    let v = values(&[]);
    let first = found(doc.data(), doc.selection(), Some(&v)).unwrap();
    assert_eq!(first.set, None);
    assert_eq!(first.summary(&mm), "3 mm design: 24 finger edges.");
    assert_eq!(
        first.summary(&|v| format!("{:.3} in", v / 25.4)),
        "0.118 in design: 24 finger edges.",
        "the unit is the caller's"
    );
    let copies: usize = first.rows.iter().map(|r| r.copies).sum();
    assert_eq!(copies, 24);
    let row = first.rows.iter().max_by_key(|r| r.copies).cloned().unwrap();
    assert!(row.on && !row.starts_off && row.fit.is_none(), "{row:?}");
    let mut off = v.clone();
    let text = tool::with_feature(&v, row.key, false, None, false);
    off.set(
        tool::FEATURES,
        FieldValue::Text(text),
        &FieldContext::default(),
    )
    .unwrap();
    let f = found(doc.data(), doc.selection(), Some(&off)).unwrap();
    for m in f.marks.iter().filter(|m| m.key == row.key) {
        assert_eq!(m.state, State::Off);
    }
    assert!(!f.rows.iter().find(|r| r.key == row.key).unwrap().on);
    // its joint stays as drawn with it, the others are fitted
    assert!(f.marks.iter().any(|m| matches!(m.state, State::Left(_))));
    assert!(f.marks.iter().any(|m| matches!(m.state, State::Fitted(_))));
    commit_plan(&mut doc, &off).unwrap();
    let sel = doc.selection().clone();
    let (_, p) = selected_fit_set(doc.data(), &sel).unwrap();
    assert!(p.overrides.get(&row.key).is_some_and(|o| o.off));
    // the set shows the same
    let shown = found(doc.data(), &sel, None).unwrap();
    assert_eq!(shown.set, set_key(doc.data()));
    assert_eq!(
        shown.marks.iter().map(|m| m.state).collect::<Vec<_>>(),
        f.marks.iter().map(|m| m.state).collect::<Vec<_>>()
    );
}

/// Whether every point of every mark's lines is a point of one of the shapes `sel` of `d`.
fn on_the_shapes(d: &ProjectData, sel: &Selection, marks: &[tool::Mark]) -> bool {
    let pts: Vec<[i64; 2]> = d
        .loops
        .iter()
        .filter(|l| sel.contains(&l.id))
        .flat_map(|l| l.pts.chunks(2).map(|c| [c[0], c[1]]))
        .collect();
    marks.iter().all(|m| {
        !m.lines.is_empty()
            && m.lines.iter().flatten().all(|p| {
                let q = [
                    (p[0] * 1000.0).round() as i64,
                    (p[1] * 1000.0).round() as i64,
                ];
                pts.contains(&q)
            })
    })
}

#[test]
fn the_marks_lie_on_the_shapes_where_they_stand() {
    let mut doc = doc_of(imported("box-3mm.svg"), 4.0);
    let v = values(&[]);
    let sel = doc.selection().clone();
    let f = found(doc.data(), &sel, Some(&v)).unwrap();
    assert_eq!(f.marks.len(), 24);
    assert!(f.marks.iter().all(|m| m.kind == FeatureKind::FingerEdge));
    assert!(on_the_shapes(doc.data(), &sel, &f.marks), "before fitting");
    assert!(
        f.marks.iter().all(|m| !m.mates.is_empty()),
        "finger edges join"
    );
    let tip = f.marks[0].tip(&f.marks, &mm);
    assert!(
        tip.starts_with("Finger edge, 3 mm deep as drawn. Fitted: 4 mm deep. Joins "),
        "{tip}"
    );
    commit_plan(&mut doc, &v).unwrap();
    // nothing open: the set shows its own
    assert!(found(doc.data(), &Selection::new(), None).is_none());
    let set = found(doc.data(), &sel, None).unwrap();
    assert!(on_the_shapes(doc.data(), &sel, &set.marks), "fitted");
    translate_selection(&mut doc, &sel, 30.0, -12.5).unwrap();
    let moved = found(doc.data(), &sel, None).unwrap();
    assert!(on_the_shapes(doc.data(), &sel, &moved.marks), "moved");
    let (a, b) = (&set.marks[0].lines[0][0], &moved.marks[0].lines[0][0]);
    assert!((b[0] - a[0] - 30.0).abs() < 1e-6 && (b[1] - a[1] + 12.5).abs() < 1e-6);
    let b = shapes::bbox_many(doc.data().loops.iter().filter(|l| sel.contains(&l.id))).unwrap();
    modify::mirror(&mut doc, &sel, true).unwrap();
    let mirrored = found(doc.data(), &sel, None).unwrap();
    assert!(on_the_shapes(doc.data(), &sel, &mirrored.marks), "mirrored");
    // each feature on its own mirror image
    let um = |p: &[f64; 2]| {
        [
            (p[0] * 1000.0).round() as i64,
            (p[1] * 1000.0).round() as i64,
        ]
    };
    for (m, n) in moved.marks.iter().zip(&mirrored.marks) {
        let mut want: Vec<[i64; 2]> = m
            .lines
            .iter()
            .flatten()
            .map(|p| um(&[b[0] + b[2] - p[0], p[1]]))
            .collect();
        let mut got: Vec<[i64; 2]> = n.lines.iter().flatten().map(um).collect();
        want.sort_unstable();
        got.sort_unstable();
        want.dedup();
        got.dedup();
        assert!(
            want.iter()
                .zip(&got)
                .all(|(a, b)| (a[0] - b[0]).abs() <= 2 && (a[1] - b[1]).abs() <= 2)
                && want.len() == got.len()
        );
    }
    assert_eq!(mirrored.summary(&mm), set.summary(&mm));
    let inch = |v: f64| format!("{:.3} in", v / 25.4);
    let tip = f.marks[0].tip(&f.marks, &inch);
    assert!(
        tip.starts_with("Finger edge, 0.118 in deep as drawn. Fitted: 0.157 in deep. Joins "),
        "{tip}"
    );
}

#[test]
fn shapes_of_a_changed_fitted_set_are_taken_as_they_are_and_the_plan_warns_before_ok() {
    let mut doc = doc_of(imported("egg-crate-3mm.dxf"), 4.0);
    let v = values(&[]);
    let all = design(doc.data());
    let some: Selection = all.iter().copied().take(all.len() - 1).collect();
    doc.set_selection(some);
    commit_plan(&mut doc, &v).unwrap();
    // the set and one more shape: the drawing is kept, nothing to warn of
    doc.set_selection(all.clone());
    let p = plan(&doc, &v);
    assert_eq!(p.note_ids(), [tool::FITTED]);
    assert_eq!(p.warning(), None);
    // a member changed since: the plan says its shapes are taken as they are
    let one = doc.data().loops[0].id;
    patiocnc_core::commands::edit_shapes(&mut doc, None, &Selection::from([one]), false, |l| {
        l.pts.moving()[0] += 2000
    })
    .unwrap();
    doc.set_selection(all);
    let p = plan(&doc, &v);
    assert_eq!(p.note_ids(), [tool::FITTED, tool::CHANGED]);
    let n = doc.selection().len() - 1;
    assert_eq!(
        p.warning(),
        Some(format!(
            "{n} shapes were fitted before and changed since: they are taken as they are now, not as they were drawn."
        ))
    );
}

#[test]
fn a_changed_set_says_why_it_shows_nothing_and_is_fitted_afresh_from_its_shapes_in_one_step() {
    use patiocnc_core::commands::fit_joints::{afresh_fit_set, fit_afresh};
    use patiocnc_core::tools::fit_joints::Lost;
    let mut doc = doc_of(imported("egg-crate-3mm.dxf"), 4.0);
    let v = values(&[]);
    commit_plan(&mut doc, &v).unwrap();
    let key = set_key(doc.data()).unwrap();
    let sel = doc.selection().clone();
    assert_eq!(found(doc.data(), &sel, None).unwrap().lost, None);
    let one = doc.data().loops[0].id;
    patiocnc_core::commands::edit_shapes(&mut doc, None, &Selection::from([one]), false, |l| {
        l.pts.moving()[0] += 2000
    })
    .unwrap();
    // the overlay has nothing to draw, and the window can say why
    let f = found(doc.data(), &sel, Some(&v)).unwrap();
    assert_eq!(f.lost, Some(Lost::Changed));
    assert!(f.marks.iter().all(|m| m.lines.is_empty()));
    assert!(Lost::Changed.text().contains("changed since"));
    // fitted afresh: the shapes as they are become the drawing, the group stays, one step
    let before = doc.data().clone();
    let steps = doc.history().undo_len();
    assert_eq!(afresh_fit_set(&mut doc, key, &v).unwrap().value, None);
    assert_eq!(doc.history().undo_len(), steps + 1);
    assert_eq!(doc.history().undo_label(steps), "Fit joints afresh");
    let d = doc.data();
    assert_eq!(set_key(d), Some(key));
    assert_eq!(d.groups.len(), before.groups.len());
    let Some(Generated::FitJoints(rec)) = &d.groups[0].generated else {
        panic!("a fitted set")
    };
    let design: Vec<&[i64]> = rec.design.iter().map(|s| &s.pts[..]).collect();
    let were: Vec<&[i64]> = before
        .loops
        .iter()
        .filter(|l| l.grp == Some(key))
        .map(|l| &l.pts[..])
        .collect();
    assert_eq!(design, were);
    let f = found(d, &sel, None).unwrap();
    assert_eq!(f.lost, None);
    assert!(on_the_shapes(d, &sel, &f.marks));
    doc.undo(Scope::All).unwrap();
    assert_eq!(*doc.data(), before);
    // not a fitted set: nothing, and it says so
    let p = tool::params(&v).unwrap().fit_params(1);
    let o = fit_afresh(&mut doc, key + 100, &p).unwrap();
    assert!(o.value.is_err());
    assert_eq!(doc.history().undo_len(), steps);
}

#[test]
fn choices_for_features_the_design_does_not_have_stay_out_of_the_record() {
    // the form's choices outlive the selection they were made on: a key from another design is not this set's
    let mut doc = doc_of(imported("box-3mm.svg"), 4.0);
    let v = values(&[]);
    let row = found(doc.data(), doc.selection(), Some(&v)).unwrap().rows[0].clone();
    let text = format!(
        "{} 123456789abcdef:off,fit=loose",
        tool::with_feature(&v, row.key, false, None, false)
    );
    let stale = values(&[(tool::FEATURES, FieldValue::Text(text))]);
    assert_eq!(tool::params(&stale).unwrap().overrides.len(), 2);
    commit_plan(&mut doc, &stale).unwrap();
    let sel = doc.selection().clone();
    let (key, p) = selected_fit_set(doc.data(), &sel).unwrap();
    assert_eq!(p.overrides.keys().copied().collect::<Vec<_>>(), [row.key]);
    // and editing the set with such a choice in the form leaves it out too
    assert_eq!(edit_fit_set(&mut doc, key, &stale).unwrap().value, None);
    let (_, p) = selected_fit_set(doc.data(), &sel).unwrap();
    assert_eq!(p.overrides.keys().copied().collect::<Vec<_>>(), [row.key]);
}
