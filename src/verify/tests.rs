use super::*;
fn l(s: &str) -> Vec<String> {
    s.lines().map(String::from).collect()
}

#[test]
fn a_good_program_has_nothing_to_report_and_is_measured() {
    let t = trace(&l("(demo)\nG21 G90 G17\nG0 Z5\nM3 S12000\nG4 P2\nG0 X10 Y10\nG0 Z0.5\nG1 Z-1 F250\nG1 X20 F800\nG1 Y20\nG0 Z5\nM5\nG0 X0 Y0\nM2"));
    assert!(t.hazards.is_empty(), "{:?}", t.hazards);
    assert_eq!(t.cut_moves, 3);
    // 1.5 down (0.5 -> -1), then 10 and 10 along
    assert!((t.cut_len_mm - 21.5).abs() < 1e-9, "{}", t.cut_len_mm);
    assert_eq!(t.deepest_cut_mm, Some(-1.0));
}

#[test]
fn numbered_lines_comments_and_inches_are_read() {
    let t = trace(&l("N10 G20 G90\nN20 G0 Z0.2\nN30 M3 S10000 (on)\nN40 G0 X1 Y1\nN50 G1 Z-0.1 F10 ; plunge\nN60 G1 X2\nN70 M5\nN80 M30"));
    assert!(t.hazards.is_empty(), "{:?}", t.hazards);
    assert!((t.deepest_cut_mm.unwrap() + 2.54).abs() < 1e-9);
    assert!(
        (t.cut_len_mm - (0.3 * 25.4 + 25.4)).abs() < 1e-9,
        "{}",
        t.cut_len_mm
    );
}

#[test]
fn arcs_are_measured() {
    // a half circle of radius 5 (centre 5 to the right of the start), counter-clockwise, then a full circle clockwise
    let t = trace(&l("G21 G90\nG0 Z5\nM3 S1000\nG0 X0 Y0\nG1 Z-1 F100\nG3 X10 Y0 I5 J0\nG2 X10 Y0 I-5 J0\nM5\nM2"));
    assert!(t.hazards.is_empty(), "{:?}", t.hazards);
    let want = 6.0 + std::f64::consts::PI * 5.0 + std::f64::consts::TAU * 5.0;
    assert!(
        (t.cut_len_mm - want).abs() < 1e-9,
        "{} vs {}",
        t.cut_len_mm,
        want
    );
}

#[test]
fn each_kind_of_problem_is_found() {
    let h = |s: &str| trace(&l(s)).hazards.join("\n");
    assert!(h("G21 G90\nG0 Z5\nG1 X5 F100\nM2").contains("spindle is off"));
    assert!(h("G21 G90\nG0 Z5\nM3 S1000\nG1 X5\nM5").contains("no feed"));
    assert!(h("G21 G90\nG0 Z5\nM3\nM5").contains("no speed"));
    assert!(h("G21 G90\nM3 S1000\nG0 X5 Y5\nM5")
        .contains("before the program has set the tool's height"));
    assert!(h("G21 G90\nG0 Z5\nM3 S1000\nG0 X5 Y5\n").contains("still running"));
    assert!(h("G21 G90\nG0 Z5\nM3 S1000\nG1 X5 Y NaN F100\nM5").contains("not a number"));
    // a G53 lift counts only as far as it goes: the work height is still not known
    assert!(h("G21 G90\nG53 G0 Z0\nM3 S1000\nG0 X5 Y5\nM5").contains("tool's height"));
}

#[test]
fn the_same_problem_on_many_lines_is_one_note() {
    let h = trace(&l("G21 G90\nG0 Z5\nG1 X5 F100\nG1 X6\nG1 X7\nM2")).hazards;
    assert_eq!(h.len(), 1);
    assert!(
        h[0].contains("line 3") && h[0].contains("2 more lines"),
        "{}",
        h[0]
    );
}

#[test]
fn each_problem_has_a_kind_a_line_and_a_count_beside_its_sentence() {
    let found = |s: &str| {
        let t = trace(&l(s));
        assert_eq!(t.hazards.len(), t.found.len(), "{:?}", t.hazards);
        t.found
    };
    let one = |kind, line, count| vec![Hazard { kind, line, count }];
    use HazardKind::*;
    assert_eq!(
        found("G21 G90\nG0 Z5\nG1 X5 F100\nG1 X6\nG1 X7\nM2"),
        one(SpindleOff, Some(3), 3)
    );
    assert_eq!(
        found("G21 G90\nG0 Z5\nM3 S1000\nG1 X5\nM5"),
        one(NoFeed, Some(4), 1)
    );
    assert_eq!(found("G21 G90\nG0 Z5\nM3\nM5"), one(NoSpeed, Some(3), 1));
    assert_eq!(
        found("G21 G90\nM3 S1000\nG0 X5 Y5\nM5"),
        one(NoFirstLift, Some(3), 1)
    );
    assert_eq!(
        found("G21 G90\nG0 Z5\nM3 S1000\nG0 X5 Y5\n")[0].kind,
        SpindleRunning
    );
    assert_eq!(found("G21 G90\nG0 Z5\nM3 S1000\nG0 X5 Y5\n")[0].line, None);
    assert_eq!(
        found("G21 G90\nG0 Z5\nM3 S1000\nG1 X5 Y NaN F100\nM5")[0].kind,
        NotANumber
    );
    assert_eq!(
        found("G21 G90\nG0 Z5\nM3 S1000\nG1 X5 Y NaN F100\nM5")[0].line,
        Some(4)
    );
    assert!(found("G21 G90\nG0 Z5\nM3 S12000\nG1 Z-1 F100\nM5\nM2").is_empty());
}

#[test]
fn relative_programs_are_not_judged() {
    assert!(trace(&l("G21 G91\nG1 X5 F100\nM2")).hazards.is_empty());
}

// ---------- the read-back description, facts and the tool-changer checks ----------

/// What a TX-35 post writes: no spaces, modal G1, padded numbers, no comments.
fn tx35() -> ReadBack {
    ReadBack {
        comments: Comments::None,
        motion_always: false,
        dwell: Dwell::None,
        ..ReadBack::default()
    }
}

/// The facts and the trace of a text.
fn facts(lines: &[String], rb: &ReadBack) -> (Vec<String>, Trace) {
    let mut v = vec![];
    let t = read(lines, rb, &mut |f| {
        v.push(match f {
            Fact::Tool { line, number, .. } => format!("{line}: T{number}"),
            Fact::Change { line, .. } => format!("{line}: M6"),
            Fact::Spindle { line, on, .. } => {
                format!("{line}: spindle {}", if *on { "on" } else { "off" })
            }
            Fact::Pause { line } => format!("{line}: pause"),
            Fact::Offset { line, h, .. } => {
                format!("{line}: G43 H{}", h.map_or("-".into(), |h| h.to_string()))
            }
            Fact::Lost { line, axes } => format!("{line}: lost {axes}"),
            Fact::Move(m) => format!(
                "{}: {:?}{} {:?} written {} {}",
                m.line,
                m.motion,
                if m.coded { "" } else { " (modal)" },
                m.to,
                m.written,
                if m.spindle { "spindle" } else { "" }
            ),
        })
    });
    (v, t)
}

fn logo() -> Vec<String> {
    include_str!("../../tests/data/tx35/vcarve/logo.nc")
        .lines()
        .map(String::from)
        .collect()
}

#[test]
fn tx35_text_is_read_without_spaces_and_with_modal_moves() {
    let lines = logo();
    assert_eq!(
        lines[12], "G1X74.934Y70.699Z8.200",
        "the fixture as committed"
    );
    let (f, t) = facts(&lines, &tx35());
    let at = |n: usize| {
        f.iter()
            .filter(|s| s.starts_with(&format!("{n}: ")))
            .cloned()
            .collect::<Vec<_>>()
    };
    // the header: G28 home and G53 machine Z say nothing about the work position
    assert_eq!(at(1), ["1: lost 7"]);
    assert_eq!(at(4), ["4: lost 4"]);
    assert_eq!(at(6), ["6: T11", "6: M6"]);
    assert_eq!(at(8), ["8: spindle on"]);
    assert_eq!(at(9), ["9: G43 H11"]);
    assert_eq!(
        at(10),
        ["10: Rapid [Some(74.232), Some(71.412), None] written 3 spindle"]
    );
    assert_eq!(
        at(13),
        ["13: Feed [Some(74.934), Some(70.699), Some(8.2)] written 7 spindle"]
    );
    // a modal line: no G, still a cut, Z kept
    assert_eq!(
        at(15),
        ["15: Feed (modal) [Some(76.242), Some(69.401), Some(8.2)] written 3 spindle"]
    );
    assert_eq!(at(903), ["903: T10", "903: M6"]);
    assert_eq!(at(904), ["904: G43 H10"]);
    assert_eq!(at(905), ["905: spindle on"]);
    assert_eq!(at(1690), ["1690: spindle off"]);
    // the only hazard is the real one: VCarve's first sideways move comes after a machine-coordinate lift only
    assert_eq!(t.hazards.len(), 1, "{:?}", t.hazards);
    assert!(t.hazards[0].contains("line 7"), "{:?}", t.hazards);
    assert!(t.cut_moves > 1000);
}

#[test]
fn relative_moves_are_passed_over_until_the_program_is_absolute_again() {
    let (f, t) = facts(
        &l("G21 G91\nG0 Z5\nG90\nG0 Z5\nM3 S1000\nG0 X1 Y1\nG1 Z-1 F100\nM5\nM2"),
        &ReadBack::default(),
    );
    assert!(t.hazards.is_empty(), "{:?}", t.hazards);
    assert!(
        f.contains(&"2: lost 4".to_string())
            && f.iter()
                .any(|s| s.starts_with("4: Rapid [None, None, Some(5.0)]")),
        "{f:?}"
    );
    assert_eq!(t.cut_moves, 1);
}

#[test]
fn dwells_are_added_up_in_the_posts_unit() {
    let lines = l("G21 G90\nG40 G49 G80\nG4 P2\nG4 P0.13");
    assert!((trace(&lines).dwell_s - 2.13).abs() < 1e-9);
    let ms = ReadBack {
        dwell: Dwell::Milliseconds,
        ..ReadBack::default()
    };
    assert!((read(&l("G4 P130"), &ms, &mut |_| {}).dwell_s - 0.13).abs() < 1e-9);
}

#[test]
fn absolute_arc_centres_are_read_when_the_post_says_so() {
    let abs = ReadBack {
        ij_incremental: false,
        ..ReadBack::default()
    };
    let mut c = None;
    read(
        &l("G21 G90\nG0 Z1\nM3 S1\nG0 X10 Y0\nG3 X0 Y10 I0 J0 F100\nM5"),
        &abs,
        &mut |f| {
            if let Fact::Move(m) = f {
                if m.motion == Motion::Ccw {
                    c = m.center;
                }
            }
        },
    );
    assert_eq!(c, Some([0.0, 0.0]));
    read(
        &l("G21 G90\nG0 Z1\nM3 S1\nG0 X10 Y0\nG3 X0 Y10 I-10 J0 F100\nM5"),
        &ReadBack::default(),
        &mut |f| {
            if let Fact::Move(m) = f {
                if m.motion == Motion::Ccw {
                    c = m.center;
                }
            }
        },
    );
    assert_eq!(c, Some([0.0, 0.0]));
}

#[test]
fn a_pen_is_known_by_its_comment_or_by_its_tool_number() {
    let text = l("G21 G90\nG0 Z5\nT2 M6\nG0 X1 Y1\nG1 Z-0.5 F300\nM2");
    assert!(trace(&text)
        .hazards
        .iter()
        .any(|h| h.contains("spindle is off")));
    let pens = ReadBack {
        comments: Comments::None,
        pens: vec![2],
        ..ReadBack::default()
    };
    assert!(read(&text, &pens, &mut |_| {}).hazards.is_empty());
    let mut commented = text.clone();
    commented.insert(3, "(Pen: the spindle stays off)".into());
    assert!(trace(&commented).hazards.is_empty());
}

fn atc(text: &str, exp: AtcExpect) -> Result<(), String> {
    let mut c = AtcCheck::new(exp);
    read(&l(text), &ReadBack::default(), &mut |f| c.fact(f));
    c.finish().map_err(|e| e.text)
}
fn exp(stop: bool, h: bool, tools: &[(u16, u16)]) -> AtcExpect {
    AtcExpect {
        stop_before_change: Some(stop),
        length_offset: h,
        tools: tools.to_vec(),
    }
}

/// A good two-tool program for a changer that writes G43 and stops the spindle first.
const GOOD: &str = "G21 G90\nG53 G0 Z0\nT5 M6\nG43 H5\nM3 S10000\nG0 Z5\nG0 X1 Y1\nG1 Z-1 F100\nG0 Z5\nM5\nT7 M6\nG43 H17\nM3 S12000\nG0 X2\nG1 Z-1\nG0 Z5\nM5\nM30";

#[test]
fn a_good_tool_changer_program_passes_every_check() {
    assert_eq!(atc(GOOD, exp(true, true, &[(5, 5), (7, 17)])), Ok(()));
    // the TX-35 reference itself: G43 after every M6 and the right tools (it does not stop the spindle before M6)
    let mut c = AtcCheck::new(exp(false, true, &[(11, 11), (10, 10)]));
    read(&logo(), &tx35(), &mut |f| c.fact(f));
    assert_eq!(c.finish(), Ok(()));
}

#[test]
fn m6_with_the_spindle_running_fails_when_the_stop_property_is_on() {
    let text = GOOD.replace("G0 Z5\nM5\nT7", "G0 Z5\nT7");
    let e = atc(&text, exp(true, true, &[(5, 5), (7, 17)])).unwrap_err();
    assert!(
        e.contains("line 10") && e.contains("started on line 5") && e.contains("M5 before M6"),
        "{e}"
    );
    assert_eq!(
        atc(&text, exp(false, true, &[(5, 5), (7, 17)])),
        Ok(()),
        "only with the property"
    );
    // the TX-35 reference changes tools with the spindle on
    let mut c = AtcCheck::new(exp(true, true, &[(11, 11), (10, 10)]));
    read(&logo(), &tx35(), &mut |f| c.fact(f));
    assert!(c.finish().unwrap_err().contains("line 903"));
}

#[test]
fn every_m6_needs_its_length_offset_before_the_first_z_move() {
    let e = atc(
        &GOOD.replace("G43 H17\n", ""),
        exp(true, true, &[(5, 5), (7, 17)]),
    )
    .unwrap_err();
    assert!(
        e.contains("line 14")
            && e.contains("G1 Z-1")
            && e.contains("M6 on line 11")
            && e.contains("G43 H17"),
        "{e}"
    );
    let e = atc(
        &GOOD.replace("G43 H17", "G43 H7"),
        exp(true, true, &[(5, 5), (7, 17)]),
    )
    .unwrap_err();
    assert!(
        e.contains("line 12") && e.contains("H7") && e.contains("H17"),
        "{e}"
    );
    let e = atc(
        &GOOD.replace("G43 H5", "G43"),
        exp(true, true, &[(5, 5), (7, 17)]),
    )
    .unwrap_err();
    assert!(e.contains("no H"), "{e}");
    // a post without length offsets is not asked for them
    assert_eq!(
        atc(
            &GOOD.replace("G43 H17\n", ""),
            exp(true, false, &[(5, 5), (7, 17)])
        ),
        Ok(())
    );
    // a sideways move does not need it yet, a Z move does
    assert_eq!(
        atc(
            "G21 G90\nT5 M6\nM3 S1\nG0 X1 Y1\nG43 H5\nG0 Z5\nM5",
            exp(false, true, &[(5, 5)])
        ),
        Ok(())
    );
}

#[test]
fn the_spindle_must_run_for_every_cutting_move_unless_a_pen_draws() {
    let e = atc(
        &GOOD.replace("M3 S12000\n", ""),
        exp(true, true, &[(5, 5), (7, 17)]),
    )
    .unwrap_err();
    assert!(e.contains("line 14") && e.contains("spindle is off"), "{e}");
    let pen = "G21 G90\nT5 M6\nG43 H5\n(Pen: the spindle stays off)\nG0 Z5\nG1 Z0 F300\nG1 X5\nM30";
    assert_eq!(atc(pen, exp(true, true, &[(5, 5)])), Ok(()));
}

// ---------- the TX-35 checks ----------

/// Every failure of the ATC checks on a text (they go on after the first).
fn failures(text: &str, exp: AtcExpect) -> Vec<String> {
    let mut c = AtcCheck::new(exp);
    read(&l(text), &ReadBack::default(), &mut |f| c.fact(f));
    c.failures().iter().map(|f| f.text.clone()).collect()
}

#[test]
fn a_tool_changers_m6_leaves_the_tool_at_a_known_height() {
    // after M6 the changer has the tool clear above the work: a sideways move then is not a move at an unknown height
    let text =
        l("G21 G90\nG53 G0 Z0\nT1 M6\nG43 H1\nM3 S1000\nG0 X5 Y5\nG0 Z5\nG1 Z-1 F100\nM5\nM30");
    assert!(
        trace(&text)
            .hazards
            .iter()
            .any(|h| h.contains("tool's height")),
        "without m6_clears it is one"
    );
    assert!(read(
        &text,
        &ReadBack {
            m6_clears: true,
            ..ReadBack::default()
        },
        &mut |_| {}
    )
    .hazards
    .is_empty());
    // VCarve's own file: its only hazard was G54 X0 Y0 after M06T11
    assert!(read(
        &logo(),
        &ReadBack {
            m6_clears: true,
            ..tx35()
        },
        &mut |_| {}
    )
    .hazards
    .is_empty());
}

#[test]
fn no_work_z_before_the_first_tool_change_and_its_g43() {
    let e = atc(
        "G21 G90\nG0 Z5\nT5 M6\nG43 H5\nM3 S1\nG0 X1 Y1\nG0 Z5\nM5\nM30",
        exp(false, true, &[(5, 5)]),
    )
    .unwrap_err();
    assert!(
        e.contains("line 2 (G0 Z5)") && e.contains("before the first tool change and its G43"),
        "{e}"
    );
    // in machine coordinates it is fine; a post without length offsets is not asked
    assert_eq!(
        atc(
            "G21 G90\nG53 G0 Z0\nT5 M6\nG43 H5\nM3 S1\nG0 X1 Y1\nG0 Z5\nM5\nM30",
            exp(false, true, &[(5, 5)])
        ),
        Ok(())
    );
    assert_eq!(
        atc(
            "G21 G90\nG0 Z5\nT5 M6\nM3 S1\nG0 X1 Y1\nG0 Z5\nM5\nM30",
            exp(false, false, &[(5, 5)])
        ),
        Ok(())
    );
    // after an M6 that has no G43 it is the missing G43, said once
    let f = failures(
        "G21 G90\nT5 M6\nM3 S1\nG0 X1 Y1\nG0 Z5\nG1 Z-1 F100\nM5\nM30",
        exp(false, true, &[(5, 5)]),
    );
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0].contains("with no G43 H5"), "{f:?}");
}

#[test]
fn after_an_m6_x_and_y_come_first_then_z_alone() {
    let e = atc(
        &GOOD.replace("G0 X2\nG1 Z-1", "G0 X2 Z5\nG1 Z-1"),
        exp(true, true, &[(5, 5), (7, 17)]),
    )
    .unwrap_err();
    assert!(
        e.contains("line 14 (G0 X2 Z5)")
            && e.contains("after the M6 on line 11")
            && e.contains("X and Y first, then Z alone"),
        "{e}"
    );
    // the first Z move ends the rule: a ramp after it is a cut like any other
    assert_eq!(
        atc(
            &GOOD.replace(
                "G1 Z-1\nG0 Z5\nM5\nM30",
                "G1 Z-1\nG1 X3 Z-2\nG0 Z5\nM5\nM30"
            ),
            exp(true, true, &[(5, 5), (7, 17)])
        ),
        Ok(())
    );
    // without length offsets the post is not asked
    assert_eq!(
        atc(
            &GOOD
                .replace("G0 X2\nG1 Z-1", "G0 X2 Z5\nG1 Z-1")
                .replace("G43 H5\n", "")
                .replace("G43 H17\n", ""),
            exp(true, false, &[(5, 5), (7, 17)])
        ),
        Ok(())
    );
}

#[test]
fn one_m5_per_tool_change_when_the_property_is_on_and_none_when_it_is_off() {
    let x = &[(5, 5), (7, 17)];
    // two M5: the second stops a spindle that is stopped
    let e = atc(&GOOD.replace("M5\nT7", "M5\nM5\nT7"), exp(true, true, x)).unwrap_err();
    assert!(
        e.contains("line 12") && e.contains("M5 on line 11 stops a spindle that is not running"),
        "{e}"
    );
    // an M5 before the first M6, when the spindle never ran
    let e = atc(
        &GOOD.replace("G53 G0 Z0\nT5", "G53 G0 Z0\nM5\nT5"),
        exp(true, true, x),
    )
    .unwrap_err();
    assert!(
        e.contains("M5 on line 3 stops a spindle that is not running"),
        "{e}"
    );
    // with the property off: no M5 of the program's own before an M6
    let e = atc(GOOD, exp(false, true, x)).unwrap_err();
    assert!(
        e.contains("line 11") && e.contains("stop_spindle_before_tool_change is off"),
        "{e}"
    );
    assert_eq!(
        atc(&GOOD.replace("M5\nT7", "T7"), exp(false, true, x)),
        Ok(())
    );
    // a pause's M5 is not one: M5, M0, then the change (the spindle stays off)
    let paused = GOOD.replace("M5\nT7", "M5\nM0\nT7");
    assert_eq!(atc(&paused, exp(false, true, x)), Ok(()));
    assert_eq!(atc(&paused, exp(true, true, x)), Ok(()));
    // a post without the property (the built-in Mach3 / LinuxCNC) is not judged
    assert_eq!(
        atc(
            &GOOD.replace("M5\nT7", "M5\nM5\nT7"),
            AtcExpect {
                stop_before_change: None,
                ..exp(true, true, x)
            }
        ),
        Ok(())
    );
}

#[test]
fn the_spindle_starts_once_per_tool() {
    let x = &[(5, 5), (7, 17)];
    let e = atc(
        &GOOD.replace("M3 S12000\n", "S12000M03\nM3 S12000\n"),
        exp(true, true, x),
    )
    .unwrap_err();
    assert!(
        e.contains("line 14 (M3 S12000)")
            && e.contains("started again at the same speed (started on line 13"),
        "{e}"
    );
    // a new speed for the same tool is no second start; after M5 or M6 the spindle starts afresh (VCarve's form: no M5 at all)
    assert_eq!(
        atc(
            &GOOD.replace("M3 S12000\n", "M3 S12000\nM3 S14000\n"),
            exp(true, true, x)
        ),
        Ok(())
    );
    let mut c = AtcCheck::new(exp(false, true, &[(11, 11), (10, 10)]));
    read(&logo(), &tx35(), &mut |f| c.fact(f));
    assert_eq!(c.finish(), Ok(()));
}

#[test]
fn stops_and_spindle_speeds_are_facts() {
    let (f, _) = facts(&l("G21\nS12000M03\nM0\nM1\nM5"), &ReadBack::default());
    assert_eq!(
        f,
        ["2: spindle on", "3: pause", "4: pause", "5: spindle off"]
    );
    let mut s = vec![];
    read(
        &l("G21\nS12000M03\nM3S14000"),
        &ReadBack::default(),
        &mut |f| {
            if let Fact::Spindle { s: v, .. } = f {
                s.push(*v);
            }
        },
    );
    assert_eq!(s, [Some(12000.0), Some(14000.0)]);
}

#[test]
fn the_t_numbers_are_the_programs_tools_in_order() {
    let e = atc(
        &GOOD.replace("T7 M6", "T6 M6"),
        exp(true, true, &[(5, 5), (7, 17)]),
    )
    .unwrap_err();
    assert!(
        e.contains("line 11") && e.contains("T6 is not a tool"),
        "{e}"
    );
    let e = atc(GOOD, exp(true, true, &[(7, 17), (5, 5)])).unwrap_err();
    assert!(
        e.contains("line 3") && e.contains("loads T5") && e.contains("T7"),
        "{e}"
    );
    let e = atc(
        &GOOD.replace("T7 M6", "M6"),
        exp(true, true, &[(5, 5), (7, 17)]),
    )
    .unwrap_err();
    assert!(e.contains("loads T5"), "{e}");
    let e = atc(
        &GOOD.replace("T5 M6", "M6"),
        exp(true, true, &[(5, 5), (7, 17)]),
    )
    .unwrap_err();
    assert!(e.contains("no T word"), "{e}");
    let e = atc(GOOD, exp(true, true, &[(5, 5), (7, 17), (5, 5)])).unwrap_err();
    assert!(e.contains("2 tool changes") && e.contains("3 times"), "{e}");
    let e = atc(GOOD, exp(true, true, &[(5, 5)])).unwrap_err();
    assert!(e.contains("T7 is not a tool"), "{e}");
}

#[test]
fn scratch_buffer_read_preserves_comments_nan_precedence_and_m0_text() {
    // Mixed comments, nested parens, Marlin M0 text, G20+G21 on one line, G91+G90 on one line,
    // repeated axis words (first wins), and NaN/Inf detection outside comments.
    let prog = l(concat!(
        "(Pen: marker with NaN in comment)\n",
        "G20 G21 G91 G90 G0 Z5\n",
        "G0 X0 Y0\n",
        "G1 X10 X99 Y0 Z-1 F500 ; comment with inf\n",
        "M0 Change tool X999 Y999\n",
        "G1 X10 Y10\n",
        "G1 XNaN Y0\n",
        "G1 X0 YInf\n",
    ));
    let mut moves = Vec::new();
    let tr = read(&prog, &ReadBack::default(), &mut |f| {
        if let Fact::Move(m) = f {
            moves.push((m.line, m.to));
        }
    });
    assert_eq!(tr.cut_moves, 2, "only the two finite G1 lines are cuts");
    // Line 4: first X (10.0) wins over second X (99.0); G21 overrides G20 -> mm.
    assert_eq!(moves[2], (4, [Some(10.0), Some(0.0), Some(-1.0)]));
    // Line 5 (M0 ...) must not emit a move from its operator message.
    assert_eq!(moves[3], (6, [Some(10.0), Some(10.0), Some(-1.0)]));
    assert!(
        tr.hazards
            .iter()
            .any(|h| h.contains("line 7") && h.contains("not a number")),
        "{:?}",
        tr.hazards
    );
}

/// A reading asked to stop gives up at its next look (every few thousand lines) and gives no trace; one never asked reads as `read`.
#[test]
fn a_reading_gives_up_when_asked() {
    let mut lines = l("G21 G90\nG0 Z5\nM3 S12000\nG0 X0 Y0\nG1 Z-1 F200");
    for i in 0..10_000 {
        lines.push(format!("G1 X{} Y{}", i % 50, i % 7));
    }
    lines.extend(l("G0 Z5\nM5\nM2"));
    let rb = ReadBack::default();
    let whole = read(&lines, &rb, &mut |_| {});
    let mut facts = 0;
    let never = read_until(&lines, &rb, &mut |_| facts += 1, &|| false).unwrap();
    assert_eq!(
        (never.cut_moves, never.cut_len_mm.to_bits(), never.hazards),
        (whole.cut_moves, whole.cut_len_mm.to_bits(), whole.hazards)
    );
    assert!(facts > 10_000);
    for after in 0..3 {
        let looks = std::cell::Cell::new(0);
        let mut seen = 0;
        let r = read_until(&lines, &rb, &mut |_| seen += 1, &|| {
            looks.set(looks.get() + 1);
            looks.get() > after
        });
        assert!(r.is_none(), "stopped after {after} looks");
        // what the lines before the look that stopped it say, and nothing after
        let mut before = 0;
        read(&lines[..after * STOP_EVERY], &rb, &mut |_| before += 1);
        assert_eq!(seen, before);
    }
}

// ---------- translators ----------

/// A translator made at run time (not a `static`), as a loaded locale table would be: it marks every text it looks up.
struct Marked {
    mark: String,
}

impl Translator for Marked {
    fn tr(&self, s: &'static str) -> &'static str {
        // a test translator: the leak is the price of handing out `&'static str` from text made at run time
        Box::leak(format!("{}{s}", self.mark).into_boxed_str())
    }
}

#[test]
fn a_translator_made_at_run_time_words_the_tool_changer_check() {
    let t = Marked { mark: "«".into() };
    let mut c = AtcCheck::new_with(exp(true, true, &[(5, 5), (7, 17)]), &t);
    // the spindle is still running at the first M6
    read(
        &l(&GOOD.replace("M5\nT7", "T7")),
        &ReadBack::default(),
        &mut |f| c.fact(f),
    );
    let e = c.finish().unwrap_err();
    assert!(e.text.starts_with('«'), "{}", e.text);
}

/// Plurals go through `tr` like every other text, so a translator that only looks texts up translates them too.
#[test]
fn the_default_plural_is_looked_up_like_the_other_texts() {
    let t = Marked { mark: "«".into() };
    assert_eq!(t.tr_n(1, "{n} line", "{n} lines"), "«1 line");
    assert_eq!(t.tr_n(2, "{n} line", "{n} lines"), "«2 lines");
    let hazards = read_with(
        &l("G21 G90\nG0 Z5\nG1 X5 F100\nG1 X6\nG1 X7\nM2"),
        &ReadBack::default(),
        &mut |_| {},
        &t,
    )
    .hazards;
    assert!(
        hazards.len() == 1 && hazards[0].starts_with('«') && hazards[0].contains("« (2 more lines"),
        "{hazards:?}"
    );
}

/// The independent reader's own English and the app's translator agree word for word in English, for every hazard and for
/// the "n more lines" plurals.
#[test]
fn english_and_the_core_translator_agree_in_english() {
    for text in [
        "G21 G90\nG0 Z5\nG1 X5 F100\nM2",
        "G21 G90\nG0 Z5\nG1 X5 F100\nG1 X6\nM2",
        "G21 G90\nG0 Z5\nG1 X5 F100\nG1 X6\nG1 X7\nM2",
        "G21 G90\nG0 Z5\nM3 S1000\nG1 X5\nM5",
        "G21 G90\nG0 Z5\nM3\nM5",
        "G21 G90\nM3 S1000\nG0 X5 Y5\nM5",
        "G21 G90\nG0 Z5\nM3 S1000\nG0 X5 Y5\n",
        "G21 G90\nG0 Z5\nM3 S1000\nG1 X5 Y NaN F100\nM5",
    ] {
        let rb = ReadBack::default();
        let english = read_with(&l(text), &rb, &mut |_| {}, &English).hazards;
        let core = read(&l(text), &rb, &mut |_| {}).hazards;
        assert!(!english.is_empty(), "{text}");
        assert_eq!(english, core, "{text}");
    }
}
