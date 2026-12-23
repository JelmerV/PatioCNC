//! A pause after an operation: lift, spindle off, `M0` with the message, then the next operation starts the spindle again.
use patiocnc_core::model::ProjectFile;
use patiocnc_core::{generate, load_project, summary, verify, Units};

fn project() -> ProjectFile {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/two_ops_toolchange.project.json");
    let mut f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
    // both operations with the same tool, so the only stop is the one asked for
    let first = f.data.ops[0].p.tool.clone();
    f.data.ops[1].p.tool = first;
    f
}

#[test]
fn a_pause_lifts_stops_the_spindle_waits_and_starts_again() {
    let mut f = project();
    f.data.ops[0].p.pause = Some("Flip the stock".into());
    let o = generate(&f.data, Units::Metric).unwrap();
    let l = &o.lines;
    let m0 = l
        .iter()
        .position(|x| x.starts_with("M0 "))
        .expect("a pause");
    assert_eq!(
        l[m0], "M0 ; Flip the stock",
        "GRBL: a ; comment, which gSender shows"
    );
    assert_eq!(l[m0 - 1], "M5");
    assert!(l[m0 - 2].starts_with("G0 Z"), "lifts first: {}", l[m0 - 2]);
    // before the next operation the spindle starts again, with the wait, and only then does it move
    let m3 = m0 + l[m0..].iter().position(|x| x.starts_with("M3 ")).unwrap();
    assert_eq!(l[m3 + 1], "G4 P2");
    assert!(
        l[m0..m3].iter().all(|x| !x.starts_with("G1")),
        "nothing cuts between the pause and the spindle start"
    );
    assert!(l[m3..].iter().any(|x| x.starts_with("(Operation 2")));
    assert_eq!(
        l.iter().filter(|x| x.starts_with("M0 ")).count(),
        1,
        "one pause"
    );
    assert!(verify::hazards(l).is_empty(), "{:?}", verify::hazards(l));
}

#[test]
fn without_a_pause_nothing_changes_and_an_empty_message_gets_a_standard_one() {
    let mut f = project();
    let plain = generate(&f.data, Units::Metric).unwrap();
    assert!(!plain.lines.iter().any(|x| x.starts_with("M0")));
    f.data.ops[0].p.pause = Some("  ".into());
    let o = generate(&f.data, Units::Metric).unwrap();
    assert!(o
        .lines
        .iter()
        .any(|x| x == "M0 ; Operation 1 done: resume when ready"));
    assert_eq!(
        o.lines.len(),
        plain.lines.len() + 5,
        "lift, M5, M0, the lift again (the operator may have moved the tool) and the new M3 with its wait"
    );
}

#[test]
fn the_message_is_plain_ascii_without_parentheses() {
    let mut f = project();
    f.data.ops[0].p.pause = Some("Flip (the) \"stock\" — côté B".into());
    let o = generate(&f.data, Units::Metric).unwrap();
    let m0 = o.lines.iter().find(|x| x.starts_with("M0 ")).unwrap();
    assert!(
        m0.is_ascii() && !m0.contains('(') && !m0.contains(')'),
        "{m0}"
    );
    assert!(m0.contains("Flip -the- instock"), "{m0}");
}

#[test]
fn the_summary_mentions_the_pause_and_every_variant_stays_clean() {
    let mut f = project();
    f.data.ops[0].p.pause = Some("Move the clamp".into());
    for (mach, arcs, numbered) in [
        (false, false, false),
        (true, false, false),
        (false, true, true),
    ] {
        let mut d = f.data.clone();
        d.machine.get_or_insert_with(Default::default).post = Some(
            (if mach {
                patiocnc_core::post::Dialect::Mach
            } else {
                patiocnc_core::post::Dialect::Grbl
            })
            .post_ref(),
        );
        patiocnc_core::machines::set_prop(
            d.machine.get_or_insert_with(Default::default),
            "line_numbers",
            patiocnc_core::post::PropValue::Bool(numbered),
        );
        patiocnc_core::machines::set_prop(
            d.machine.get_or_insert_with(Default::default),
            "arcs",
            patiocnc_core::post::PropValue::Bool(arcs),
        );
        for units in [Units::Metric, Units::Imperial] {
            let o = generate(&d, units).unwrap();
            assert!(
                verify::hazards(&o.lines).is_empty(),
                "{:?}",
                verify::hazards(&o.lines)
            );
            let rows = summary::describe(&d, &o, units, false);
            let r = rows
                .iter()
                .find(|r| r.label == "Pauses")
                .expect("a Pauses row");
            assert!(
                r.text.contains("Move the clamp") && r.text.contains("1 time"),
                "{}",
                r.text
            );
        }
    }
}

#[test]
fn a_new_operation_does_not_inherit_the_pause() {
    let mut f = project();
    f.data.ops[1].p.pause = Some("Flip".into());
    let sel: patiocnc_core::selection::Selection = [f.data.loops[0].id].into_iter().collect();
    patiocnc_core::shapes::add_operation(&mut f.data, &sel, patiocnc_core::opkind::OpKind::Pocket);
    assert!(f.data.ops.last().unwrap().p.pause.is_none());
}

#[test]
fn the_summary_reads_numbered_programs_too() {
    let mut f = project();
    patiocnc_core::machines::set_prop(
        f.data.machine.get_or_insert_with(Default::default),
        "line_numbers",
        patiocnc_core::post::PropValue::Bool(true),
    );
    let o = generate(&f.data, Units::Metric).unwrap();
    assert!(o.lines[0].starts_with("N10 "));
    let rows = summary::describe(&f.data, &o, Units::Metric, false);
    assert!(
        rows.iter()
            .any(|r| r.label == "Start" && r.text.contains("waits 2 s")),
        "{rows:?}"
    );
    assert!(rows.iter().any(|r| r.label == "End"), "{rows:?}");
}

#[test]
fn mach3_gets_a_bracketed_message_because_it_has_no_semicolon_comments() {
    let mut f = project();
    f.data.machine.get_or_insert_with(Default::default).post =
        Some(patiocnc_core::post::Dialect::Mach.post_ref());
    f.data.ops[0].p.pause = Some("Flip the stock".into());
    let o = generate(&f.data, Units::Metric).unwrap();
    assert!(o.lines.iter().any(|x| x == "M0 (Flip the stock)"));
    assert!(
        !o.lines
            .iter()
            .any(|x| !x.starts_with('(') && x.contains(';')),
        "no semicolon comments outside the bracketed header"
    );
}

/// The lines of the program that stop for the pause asked for, `M0 ; Check`, after checking that each one lifts and stops the
/// spindle first, as `PathBuilder::pause` and the emitter write it.
fn check_stops(l: &[String]) -> Vec<usize> {
    let at: Vec<usize> = (0..l.len()).filter(|&i| l[i] == "M0 ; Check").collect();
    for &i in &at {
        assert_eq!(l[i - 1], "M5", "the spindle stops before the pause");
        assert!(l[i - 2].starts_with("G0 Z"), "lifts first: {}", l[i - 2]);
    }
    assert!(verify::hazards(l).is_empty(), "{:?}", verify::hazards(l));
    at
}

#[test]
fn inlay_pocket_and_plug_stop_after_themselves_when_asked() {
    let mut d = patiocnc_core::shapes::blank_project().data;
    d.loops.push(patiocnc_core::shapes::new_rect(
        [30.0, 40.0],
        [50.0, 50.0],
        0.0,
        None,
    ));
    patiocnc_core::ids::normalize(&mut d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    assert!(patiocnc_core::shapes::add_operation(
        &mut d,
        &sel,
        patiocnc_core::opkind::OpKind::Inlay
    )
    .is_none());
    assert_eq!(
        d.ops.iter().map(|o| o.p.kind).collect::<Vec<_>>(),
        [
            patiocnc_core::opkind::OpKind::Inlay,
            patiocnc_core::opkind::OpKind::Plug
        ]
    );
    for o in &mut d.ops {
        o.p.pause = Some("Check".into());
    }
    let o = generate(&d, Units::Metric).unwrap();
    let l = &o.lines;
    let stops = check_stops(l);
    assert_eq!(
        stops.len(),
        2,
        "one pause after the pocket, one after the plug"
    );
    let second = l
        .iter()
        .position(|x| x.starts_with("(Operation 2"))
        .expect("the plug");
    assert!(
        l[..stops[0]].iter().any(|x| x.starts_with("G1")) && stops[0] < second,
        "the pocket stops before the plug starts"
    );
    assert!(
        l[stops[0]..second].iter().all(|x| !x.starts_with("G1")),
        "the pocket stops after its last cut, not between its two tools"
    );
    assert!(
        l[stops[1]..].iter().all(|x| !x.starts_with("G1")),
        "the plug stops after its last cut"
    );
    assert!(super::common::replay_problems(&d, &o, Units::Metric).is_empty());
}

#[test]
fn a_relief_stops_after_itself_when_asked() {
    let mut d = super::common::pyramid();
    let plain = generate(&d, Units::Metric).unwrap();
    assert!(check_stops(&plain.lines).is_empty());
    d.ops[0].p.pause = Some("Check".into());
    let o = generate(&d, Units::Metric).unwrap();
    let l = &o.lines;
    let stops = check_stops(l);
    assert_eq!(stops.len(), 1, "one pause");
    assert!(
        l[stops[0]..].iter().all(|x| !x.starts_with("G1")),
        "after the last cut"
    );
    assert_eq!(
        l.len(),
        plain.lines.len() + 3,
        "M5, M0 and the lift after it: the relief already ends at its safe height, so the lift before the pause adds no line: {:?}",
        &l[stops[0] - 3..]
    );
    assert!(super::common::replay_problems(&d, &o, Units::Metric).is_empty());
}
