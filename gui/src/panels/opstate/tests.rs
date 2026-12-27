//! The card header's state and mode badges: every state from its signals, the memo that works them out, and the header drawing
//! them.
use super::{drawn, modes, of_state, Badge, Sign};
use crate::app::App;
use patiocnc_core::checks::{Finding, Kind};
use patiocnc_core::opstate::{Nothing, OpSignals, OpState};
use std::sync::Arc;

#[test]
fn every_state_has_a_sign_and_a_word_and_up_to_date_a_quiet_tick() {
    let s = |f: fn(&mut OpSignals)| {
        let mut x = OpSignals::default();
        f(&mut x);
        of_state(x.state())
    };
    let cases: [(Badge, Sign, &str); 8] = [
        (s(|x| x.stale = true), Sign::Updating, "Updating…"),
        (s(|x| x.refused = true), Sign::Error, "Error"),
        (s(|x| x.errors = 2), Sign::Error, "Error 2"),
        (s(|x| x.warnings = 3), Sign::Warning, "Warning 3"),
        (
            s(|x| x.nothing = Some(Nothing::NoShapes)),
            Sign::Nothing,
            "Nothing to cut · No shapes",
        ),
        (s(|x| x.unmade = true), Sign::Nothing, "Not made"),
        (s(|x| x.unchecked = true), Sign::Warning, "Not checked"),
        (s(|_| {}), Sign::Done, ""),
    ];
    for (b, sign, word) in cases {
        assert_eq!((b.sign, b.word.as_str()), (sign, word));
        assert!(!b.tip.is_empty(), "{sign:?} explains itself on hover");
    }
    // the first that applies wins: out of date hides the old findings
    let mut x = OpSignals {
        stale: true,
        warnings: 2,
        ..Default::default()
    };
    assert_eq!(of_state(x.state()).sign, Sign::Updating);
    x.stale = false;
    assert_eq!(of_state(x.state()).word, "Warning 2");
    assert_eq!(
        of_state(OpState::NothingToCut {
            reason: Nothing::AllSkipped
        })
        .word,
        "Nothing to cut · Every shape is skipped"
    );
    // the Updating tip assumes no settings change: it also stands for the first toolpath and for warnings still on their way
    assert!(!of_state(OpState::Updating).tip.contains("settings"));
}

#[test]
fn a_refusal_has_no_count_and_a_blocking_finding_has() {
    // it is this operation's, and the status bar has the reason
    let refused = of_state(OpState::Refused);
    let other = of_state(OpState::NotMade);
    assert_eq!(refused.word, "Error");
    assert!(refused.tip.contains("this operation") && !other.tip.contains("this operation"));
    for b in [&refused, &other] {
        assert!(b.tip.contains("status bar"), "{}", b.tip);
    }
    // a finding that is an error (a collision with a clamp) is counted, and the tip says what it is without claiming it stops
    // the export (the export dialog only asks)
    let found = of_state(OpState::Error { count: 2 });
    assert_eq!(found.word, "Error 2");
    assert!(
        found.tip.starts_with("2 errors") && found.tip.contains("clamp"),
        "{}",
        found.tip
    );
    assert!(!found.tip.contains("export"), "{}", found.tip);
    assert!(of_state(OpState::Error { count: 1 })
        .tip
        .starts_with("1 error about"));
}

#[test]
fn an_air_cut_and_a_pause_show_as_modes_when_on() {
    let mut p = patiocnc_core::shapes::default_op_params("f6");
    p.kind = patiocnc_core::opkind::OpKind::Pocket;
    assert!(modes(&p).is_empty());
    p.air = true;
    p.pause = Some("Flip the stock".into());
    let m = modes(&p);
    let words: Vec<(Sign, &str)> = m.iter().map(|b| (b.sign, b.word.as_str())).collect();
    assert_eq!(words, [(Sign::Air, "Air"), (Sign::Pause, "Pause")]);
}

/// The test project with its toolpath and the warnings about it in.
fn settled() -> App {
    let mut a = crate::audit::project_for_tests();
    a.finish_checks();
    a
}

#[test]
fn the_states_follow_the_toolpath_and_are_worked_out_once_per_version() {
    let mut a = settled();
    assert!(a.tp.state.output.is_some(), "{:?}", a.tp.state.gen_error);
    let first = a.op_states();
    assert_eq!(*first, [OpState::UpToDate]);
    assert!(
        Arc::ptr_eq(&first, &a.op_states()),
        "nothing changed: the same answer"
    );
    // an edit: out of date until the new toolpath is there
    a.edit(None, |d| d.ops[0].p.depth += 0.5);
    a.after_doc_edit();
    let after = a.op_states();
    assert!(
        !Arc::ptr_eq(&first, &after),
        "a new edit version works it out again"
    );
    assert_eq!(*after, [OpState::Updating]);
    let _ = crate::fuzz::settle(&mut a);
    a.finish_checks();
    assert_eq!(*a.op_states(), [OpState::UpToDate]);
    // warnings about it, once they were worked out for the toolpath on screen
    a.tp.state.checks.push(
        0,
        Finding {
            sheet: None,
            remedy: None,
            kind: Kind::TooDeep,
            op: Some(0),
            mv: None,
            at: [0.0; 3],
            count: 1,
            msg: "deep".into(),
            clamps: vec![],
        },
    );
    a.tp.state.checks_ver = a.tp.state.out_ver.wrapping_add(1);
    // a worker is still on the warnings of the toolpath on screen
    let (_tx, job) = crate::jobs::Job::pending();
    a.tp.jobs.checks_job = Some(job);
    assert_eq!(
        *a.op_states(),
        [OpState::Updating],
        "warnings of another toolpath are not counted, and no tick before they are in"
    );
    a.tp.state.checks_ver = a.tp.state.out_ver;
    a.tp.jobs.checks_job = None;
    assert_eq!(*a.op_states(), [OpState::Warning { count: 1 }]);
    // making the toolpath failed: no toolpath, an error rather than out of date
    a.tp.state.output = None;
    a.tp.state.gen_error = Some(patiocnc_core::toolpath::Note::error(
        patiocnc_core::toolpath::NoteCode::Internal,
        "no",
    ));
    assert!(a.job_failed());
    assert_eq!(*a.op_states(), [OpState::NotMade], "it names no operation");
}

#[test]
fn an_operation_is_updating_until_the_warnings_of_its_toolpath_are_in() {
    let mut a = settled();
    a.edit(None, |d| d.ops[0].p.depth += 0.5);
    a.after_doc_edit();
    let _ = crate::fuzz::settle(&mut a);
    // the new toolpath is on screen, its warnings are still being worked out: no "no warnings" tick yet
    assert!(a.tp.state.output.is_some());
    assert_ne!(a.tp.state.checks_ver, a.tp.state.out_ver);
    assert!(!a.job_failed());
    assert_eq!(*a.op_states(), [OpState::Updating]);
    a.finish_checks();
    assert_eq!(a.tp.state.checks_ver, a.tp.state.out_ver);
    assert_eq!(*a.op_states(), [OpState::UpToDate]);
}

#[test]
fn a_warning_on_another_sheet_counts_on_its_operation() {
    let mut a = settled();
    // the job of every sheet keeps each operation in its place (`sheets::jobs`)
    a.tp.state.checks.push(
        1,
        Finding {
            sheet: None,
            remedy: None,
            kind: Kind::TooDeep,
            op: Some(0),
            mv: None,
            at: [0.0; 3],
            count: 1,
            msg: "deep".into(),
            clamps: vec![],
        },
    );
    assert_eq!(*a.op_states(), [OpState::Warning { count: 1 }]);
}

#[test]
fn a_collision_with_a_clamp_is_an_error_as_in_the_warnings_list() {
    let mut a = settled();
    let finding = |kind| Finding {
        sheet: None,
        remedy: None,
        kind,
        op: Some(0),
        mv: None,
        at: [0.0; 3],
        count: 1,
        msg: "hit".into(),
        clamps: vec![],
    };
    a.tp.state.checks.push(0, finding(Kind::TooDeep));
    a.tp.state.checks.push(0, finding(Kind::Clamp));
    assert_eq!(*a.op_states(), [OpState::Error { count: 1 }]);
}

/// A generation that fails for one operation marks that one: the others only have no toolpath.
#[test]
fn a_failed_generation_marks_the_operation_it_names() {
    let mut a = App::new(None);
    a.open(&format!(
        "{}/../tests/data/two_ops_toolchange.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    let tool = a.doc.data().ops[1].p.tool.clone();
    a.edit(None, |d| {
        let cutter = d.tools.iter_mut().find(|t| t.id == tool);
        cutter.unwrap().feed = 0.;
    });
    a.regenerate();
    let why = a.tp.state.gen_error.clone().expect("it is refused");
    assert_eq!(why.context().operation, Some(a.doc.data().ops[1].id));
    assert!(why.starts_with("Operation 2: "), "{why}");
    assert_eq!(*a.op_states(), [OpState::NotMade, OpState::Refused]);
}

#[test]
fn a_check_worker_that_dies_leaves_no_operation_up_to_date_or_updating() {
    let mut a = settled();
    a.edit(None, |d| d.ops[0].p.depth += 0.5);
    a.after_doc_edit();
    let _ = crate::fuzz::settle(&mut a);
    assert!(
        a.tp.jobs.checks_job.is_some(),
        "the warnings are being worked out"
    );
    assert_eq!(*a.op_states(), [OpState::Updating]);
    a.tp.jobs.checks_job = Some(crate::jobs::Job::lost());
    assert!(!a.poll_checks(), "nothing more is coming");
    assert!(a.tp.jobs.checks_job.is_none() && a.tp.checks_failed());
    assert_eq!(*a.op_states(), [OpState::NotChecked]);
    // the next change is checked again
    a.edit(None, |d| d.ops[0].p.depth += 0.5);
    a.regenerate();
    a.finish_checks();
    assert_eq!(*a.op_states(), [OpState::UpToDate]);
}

#[test]
fn an_operation_without_shapes_cuts_nothing() {
    let mut a = settled();
    a.edit(None, |d| {
        for l in &mut d.loops {
            l.set_operation(None);
        }
    });
    a.after_doc_edit();
    let _ = crate::fuzz::settle(&mut a);
    // the generator refuses a job with nothing to cut: the operation says why rather than showing an error
    assert!(a.tp.state.gen_error.is_some());
    assert_eq!(
        *a.op_states(),
        [OpState::NothingToCut {
            reason: Nothing::NoShapes
        }]
    );
}

#[test]
fn the_card_header_shows_the_state_and_the_modes() {
    let mut a = settled();
    a.edit(None, |d| {
        d.ops[0].p.air = true;
        d.ops[0].p.pause = Some(String::new());
    });
    a.after_doc_edit();
    let _ = crate::fuzz::settle(&mut a);
    a.finish_checks();
    let ctx = crate::fields::number::tests::styled(11.0 * 96.0 / 72.0);
    let _ = crate::fields::number::tests::frames_app(&ctx, &mut a);
    // the state, then the modes, on the second line, with their words
    let seen = drawn::take(&ctx);
    let (badges, words) = seen.last().expect("the header drew its badges");
    let signs: Vec<Sign> = badges.iter().map(|b| b.sign).collect();
    assert_eq!(signs, [Sign::Done, Sign::Air, Sign::Pause]);
    assert_eq!(*words, 3, "the words fit a 2400-point window");
}
