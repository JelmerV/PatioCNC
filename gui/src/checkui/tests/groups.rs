//! The Checks are of the whole job while a group is open for editing, although the document is then that group alone.
use super::agree::{agree, load};
use super::list::{counts, Rig};
use crate::app::{actions::ActionId, App, Step};
use crate::checkui::{counts::Tally, list::Row};
use patiocnc_core::checks::Kind;
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::opstate::{Nothing, OpState};
use patiocnc_core::shapes::new_poly;
use std::sync::Arc;

/// Four linked copies of a group, two of them by a live array, on operations 1 to 3, with an open line on operation 1 beside them. The toolpath itself is clean.
fn job() -> App {
    let mut a = load("parts.project.json");
    open_line(&mut a, 0, [10., 10.]);
    a.edit(None, |d| d.ops.iter_mut().for_each(|o| o.p.depth = 1.));
    a.regenerate();
    a.finish_checks();
    assert!(a.tp.state.output.is_some() && a.tp.state.checks.is_empty());
    a
}

/// Adds an open line on operation `op` to the document: with a group open, to that group.
fn open_line(a: &mut App, op: usize, at: [f64; 2]) {
    a.edit(Some("Line"), |d| {
        let to = [at[0] + 6., at[1] + 4.];
        let line = new_poly(&[at, to], false, Some(d.ops[op].id));
        d.loops.push(line.unwrap());
        patiocnc_core::ids::normalize(d);
    });
}

fn first_copy(a: &App) -> ObjectId {
    a.doc.data().instances[0].id
}

/// What every place says: the state of each operation, the counts, the header, and the findings of the list in its order.
#[derive(Debug, PartialEq)]
struct Said {
    states: Vec<OpState>,
    all: Tally,
    header: Vec<String>,
    list: Vec<(Option<OperationId>, String)>,
    nothing: bool,
}

/// With the toolpath made and checked anew, as it is a moment after every edit.
fn said(rig: &mut Rig) -> Said {
    rig.app.regenerate();
    rig.app.finish_checks();
    rig.settle();
    let drawn = rig.app.drawing_checks();
    let rows: Vec<Row> = crate::checkui::list::order(&rig.app.tp, &drawn, false);
    let list: Vec<_> = (rows.iter())
        .map(|&row| {
            let f = match row {
                Row::Toolpath(i) => rig.app.tp.state.checks.get(i).unwrap(),
                Row::Drawing(i) => &drawn.findings[i],
            };
            (rig.app.found_in(&drawn, row), f.msg.clone())
        })
        .collect();
    for (op, msg) in &list {
        assert!(op.is_some() && rig.text(msg).is_some(), "{op:?} {msg}");
    }
    let said = Said {
        states: rig.app.op_states().to_vec(),
        all: counts(&mut rig.app).unwrap().all(),
        header: rig.counted().into_iter().map(|c| c.0).collect(),
        list,
        nothing: rig.text(tr(super::NOTHING_FOUND)).is_some(),
    };
    assert_eq!(said.all.total(), said.list.len());
    assert_eq!(said.nothing, said.list.is_empty());
    said
}

fn opened() -> (Rig, Said) {
    let mut rig = Rig::with(job());
    rig.app.ui.step = Step::Design;
    rig.open();
    let before = said(&mut rig);
    assert_eq!(before.states[0], OpState::Warning { count: 1 });
    assert_eq!(before.header, ["1"]);
    let copy = first_copy(&rig.app);
    rig.app.enter_part_edit(copy);
    assert!(rig.app.part_editing());
    (rig, before)
}

#[test]
fn opening_a_group_changes_nothing_that_the_checks_say() {
    let (mut rig, before) = opened();
    rig.settle();
    assert!(rig.app.ui.win.checks, "the list stays");
    assert_eq!(rig.counted().len(), 1, "before the toolpath is made again");
    assert_eq!(said(&mut rig), before);
    // the panel and the drawing are about the group alone
    let own = rig.app.drawing_findings();
    assert!(own.iter().all(|f| f.kind != Kind::OpenContour), "{own:?}");
    // worked out once per edit
    let (a, b) = (rig.app.drawing_checks(), rig.app.drawing_checks());
    assert!(Arc::ptr_eq(&a.findings, &b.findings));
    assert!(Arc::ptr_eq(&a.job.unwrap(), &b.job.unwrap()));
    assert!(rig.app.finish_part_edit());
    assert_eq!(said(&mut rig), before);
    assert!(rig.app.drawing_checks().job.is_none());
    agree(&mut rig, 1);
}

/// What is drawn in the open group counts as Done will write it back, in every copy, and no longer once it is undone.
#[test]
fn an_open_shape_drawn_in_the_group_counts_until_it_is_undone() {
    let (mut rig, before) = opened();
    open_line(&mut rig.app, 1, [45., 45.]);
    // known at once, without a new toolpath
    assert_eq!(counts(&mut rig.app).unwrap().drawing.warnings, 2);
    let inside = said(&mut rig);
    assert_eq!(inside.states[0], before.states[0]);
    assert_eq!(inside.states[1], OpState::Warning { count: 1 });
    assert_eq!(inside.header, ["2"]);
    let msg = &inside.list[1].1;
    assert!(msg.contains("Operation 2: 4 open shapes"), "{msg}");
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, ActionId::Undo);
    assert_eq!(said(&mut rig), before);
    rig.app.run_action(&ctx, ActionId::Redo);
    assert_eq!(said(&mut rig), inside);
    assert!(rig.app.finish_part_edit());
    assert_eq!(said(&mut rig), inside, "after Done");
}

/// There is no other way to leave a group without its edits than to undo them first.
#[test]
fn a_group_closed_with_its_edits_undone_says_what_it_said() {
    let (mut rig, before) = opened();
    open_line(&mut rig.app, 1, [45., 45.]);
    assert_ne!(said(&mut rig), before);
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, ActionId::Undo);
    assert!(rig.app.finish_part_edit());
    assert_eq!(said(&mut rig), before);
}

/// A group that is not cut anywhere is one warning. Its shapes are not skipped by an operation, and opening the group does not make
/// them so.
#[test]
fn a_group_that_is_not_cut_is_one_warning_also_when_it_is_open() {
    let mut a = load("parts.project.json");
    let copy = first_copy(&a);
    a.enter_part_edit(copy);
    open_line(&mut a, 1, [45., 45.]);
    assert!(a.finish_part_edit());
    a.edit(None, |d| d.instances.iter_mut().for_each(|i| i.skip = true));
    let mut rig = Rig::with(a);
    rig.app.ui.step = Step::Design;
    rig.open();
    let states = rig.app.op_states();
    let nothing = |s: &OpState| {
        let reason = Nothing::AllSkipped;
        assert_eq!(*s, OpState::NothingToCut { reason });
    };
    states.iter().for_each(nothing);
    let one = |rig: &mut Rig| {
        assert_eq!(counts(&mut rig.app).unwrap().all().total(), 1);
        let header: Vec<_> = rig.counted().into_iter().map(|c| c.0).collect();
        assert_eq!(header, ["1"]);
        let list = rig.at();
        let said = |rig: &Rig, what| {
            let texts = rig.texts(what);
            texts.iter().any(|(r, _)| list.contains_rect(*r))
        };
        assert!(said(rig, "is set not to be cut") && !said(rig, "left out"));
    };
    rig.settle();
    one(&mut rig);
    rig.app.enter_part_edit(copy);
    rig.settle();
    assert_eq!(rig.app.op_states(), states);
    one(&mut rig);
    // the group's own drawing still says it, as it does without the toolpath
    let own = rig.app.drawing_findings();
    assert!(own.iter().any(|f| f.kind == Kind::OpenContour));
}

#[test]
fn a_group_in_a_group_counts_in_the_whole_job() {
    let mut a = job();
    a.ui.step = Step::Design;
    // the first copy is one of a live array, which stays in the project
    let copy = a.doc.data().instances[1].id;
    let loose = a.doc.data().loops[0].id;
    a.doc.set_selection([copy, loose].into());
    a.run_action(&eframe::egui::Context::default(), ActionId::Group);
    let outer = a.selected_instance();
    let outer = outer.unwrap_or_else(|| panic!("no group: {:?}", a.ui.error));
    let mut rig = Rig::with(a);
    rig.app.ui.step = Step::Design;
    rig.open();
    let before = said(&mut rig);
    assert_eq!(before.states[0], OpState::Warning { count: 1 });
    rig.app.enter_part_edit(outer);
    assert_eq!(said(&mut rig), before, "the outer group");
    let inner = first_copy(&rig.app);
    rig.app.enter_part_edit(inner);
    assert_eq!(rig.app.open_groups().len(), 2);
    assert_eq!(said(&mut rig), before, "the inner group");
    open_line(&mut rig.app, 1, [145., 55.]);
    let inside = said(&mut rig);
    assert_eq!(inside.states[1], OpState::Warning { count: 1 });
    assert_eq!(inside.all.warnings, 2);
    assert!(rig.app.finish_part_edit());
    assert_eq!(said(&mut rig), inside, "one level up");
    assert!(rig.app.finish_part_edit());
    assert!(!rig.app.part_editing());
    assert_eq!(said(&mut rig), inside, "the project");
}

/// Go to operation leaves the group as Done does, with its edits, and shows the operation of the project.
#[test]
fn a_finding_leads_out_of_an_open_group() {
    for op in [0, 1] {
        let (mut rig, _) = opened();
        open_line(&mut rig.app, 1, [45., 45.]);
        let inside = said(&mut rig);
        let id = inside.list[op].0;
        assert_eq!(id, Some(rig.app.doc.data().ops[op].id));
        let button = rig.texts(tr("Go to operation"))[op].0.center();
        rig.click(button);
        assert!(!rig.app.part_editing());
        assert_eq!(rig.app.ui.step, Step::Operations);
        assert_eq!(rig.app.doc.data().act, id);
        assert_eq!(rig.app.doc.data().parts[0].loops.len(), 5, "kept");
        let (_, at) = rig.focus().expect("the way to its shapes has the focus");
        assert!(at.contains_rect(rig.text(tr("Edit shapes…")).unwrap()));
        assert_eq!(said(&mut rig), inside);
    }
}

/// A group that closes only once the tabs outside it are looked up is left then, and the finding followed.
#[test]
fn a_finding_is_followed_when_the_group_has_closed() {
    let mut a = job();
    a.edit(None, |d| {
        let op = d.ops[0].id;
        let loose = patiocnc_core::shapes::new_rect([5., 80.], [35., 95.], 0., Some(op));
        d.loops.push(loose);
        d.ops[0].p.tabs = true;
        d.ops[0].p.tab_pts = None;
        patiocnc_core::ids::normalize(d);
    });
    let mut rig = Rig::with(a);
    rig.app.ui.step = Step::Design;
    let copy = first_copy(&rig.app);
    rig.app.enter_part_edit(copy);
    let id = rig.app.doc.data().ops[0].id;
    let by_hand = patiocnc_core::shapes::auto_tabs(&rig.app.doc.data().loops, id, 4);
    rig.app.edit(None, |d| d.ops[0].p.tab_pts = Some(by_hand));
    let drawn = rig.app.drawing_checks();
    let row = crate::checkui::list::order(&rig.app.tp, &drawn, true)[0];
    assert_eq!(rig.app.found_in(&drawn, row), Some(id));
    let ctx = rig.ctx.clone();
    rig.app.go_to_finding(&ctx, &drawn, row);
    assert!(rig.app.part_editing(), "the tabs come first");
    for _ in 0..3000 {
        rig.app.part_edit_guard();
        if !rig.app.part_editing() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!rig.app.part_editing());
    assert_eq!(rig.app.ui.step, Step::Operations);
    assert_eq!(rig.app.doc.data().act, Some(id));
}
