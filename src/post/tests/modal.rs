//! The engine's modal resets, word modes, the motion group, `?` lines, dwell units, comment styles, arcs and park words.
use super::*;

fn tool_ev(n: u16) -> Event {
    Event::ToolChange {
        tool: Box::new(ToolRef {
            id: format!("t{n}"),
            name: format!("T{n}"),
            number: n,
            length_offset: None,
            from: crate::program::NumberFrom::Tool,
            dia: 3.0,
            shape: "flat".into(),
        }),
    }
}

#[test]
fn a_tool_change_writes_x_and_y_again_but_never_adds_z() {
    // the changer moved the machine: the modal X and Y are written again on the next move (Y did not change, X did), but a Z the move does
    // not give is not added to it (the tool would come down from the changer's height while it moves across)
    let p = tx_style();
    let ev = vec![
        Event::Setup,
        tool_ev(1),
        Event::SpindleOn { rpm: 10000.0 },
        rapid(Some(1.0), Some(2.0), None),
        rapid(None, None, Some(5.0)),
        Event::Feed {
            to: Xyz::new(None, None, Some(-1.0)),
            feed: 100.0,
            write_feed: true,
        },
        rapid(None, None, Some(5.0)),
        Event::SpindleOff,
        tool_ev(2),
        Event::SpindleOn { rpm: 12000.0 },
        rapid(Some(3.0), None, None),
        rapid(None, None, Some(5.0)),
        Event::SpindleOff,
        Event::ProgramEnd {
            park: Some(Xyz::new(Some(0.0), Some(0.0), Some(30.0))),
        },
    ];
    let t = render_with(
        &p,
        &Program {
            meta: Meta::default(),
            events: ev,
        },
    )
    .lines;
    assert_eq!(
        t,
        [
            "G21",
            "M06T1",
            "G43H1",
            "S10000M03",
            "G0X1.000Y2.000",
            "G0Z5.000",
            "G1Z-1.000F100.0",
            "G0Z5.000",
            "M5",
            "M06T2",
            "G43H2",
            "S12000M03",
            "G0X3.000Y2.000",
            "G0Z5.000",
            "M5",
            "G0Z30.000",
            "G0X0.000Y0.000",
            "M30"
        ]
    );
}

#[test]
fn a_section_start_keeps_the_modal_words() {
    // nothing moves at a section start: an axis that did not change is not written again
    let p = tx_style();
    let ev = vec![
        Event::Setup,
        tool_ev(1),
        Event::SpindleOn { rpm: 10000.0 },
        rapid(Some(1.0), Some(2.0), None),
        rapid(None, None, Some(5.0)),
        Event::OperationStart {
            index: 1,
            name: "pocket".into(),
        },
        rapid(Some(4.0), None, None),
        Event::OperationEnd { index: 1 },
    ];
    let t = render_with(
        &p,
        &Program {
            meta: Meta::default(),
            events: ev,
        },
    )
    .lines;
    assert_eq!(&t[t.len() - 1..], ["G0X4.000"], "{t:?}");
}

#[test]
fn a_cut_that_only_sets_the_feed_writes_it_on_the_next_cut_when_f_is_modal() {
    let ev = vec![
        Event::Setup,
        rapid(Some(1.0), Some(1.0), Some(5.0)),
        Event::Feed {
            to: Xyz::new(None, None, Some(-1.0)),
            feed: 250.0,
            write_feed: true,
        },
        Event::Feed {
            to: Xyz::NONE,
            feed: 800.0,
            write_feed: true,
        },
        Event::Feed {
            to: Xyz::new(Some(5.0), None, None),
            feed: 800.0,
            write_feed: false,
        },
    ];
    // modal F (VCarve's form): no line of its own, the next cut carries it
    let t = render_with(
        &tx_style(),
        &Program {
            meta: Meta::default(),
            events: ev.clone(),
        },
    )
    .lines;
    assert_eq!(
        &t[1..],
        ["G0X1.000Y1.000Z5.000", "G1Z-1.000F250.0", "X5.000F800.0"]
    );
    // the built-ins (F as given) write it where the generator says, as they always did
    let t = render_with(
        builtin(Dialect::Grbl),
        &Program {
            meta: Meta::default(),
            events: ev,
        },
    )
    .lines;
    assert_eq!(&t[1..], ["G0 X1 Y1 Z5", "G1 Z-1 F250", "G1 F800", "G1 X5"]);
}

#[test]
fn modal_words_padded_numbers_and_a_modal_motion_code() {
    let p = tx_style();
    let want = "\
G21
M06T1
G43H1
S18000M03
G0X10.000Y-2.500
G0Z5.000
G0Z0.500
G1Z-1.000F250.0
X20.000F800.0
X30.000Y10.000
G3X20.000Y20.000I-10.000J0.000
G0Z5.000
M5
M06T2
G43H2
S12000M03
G0X40.000Y20.000
G0Z5.000
G1Z-0.500F300.0
X50.000F1000.0
G0Z5.000
M5
M0
M5
G0Z5.000
G0X0.000Y0.000
M30";
    // comments none: no comment lines (and no section lines, which are comments here); dwell none: P has no value, so G4 is left out;
    // after each tool change and stop the modal words are written again, each axis on a move along it (the first rapid after a change
    // writes X and Y only); with length offsets the test program has no lift before the
    // first tool, and comes down on Z alone after each change (as the generator); the park's words are the park (G0Z5.000 after M0)
    assert_eq!(
        render_with(&p, &test_program(p.caps())).lines.join("\n"),
        want
    );
}

#[test]
fn as_given_modal_and_always_words() {
    let body = |mode: &str| {
        format!("[words]\nX = {{ format = \"xyz\", mode = \"{mode}\" }}\nY = {{ format = \"xyz\", mode = \"{mode}\" }}\nZ = {{ format = \"xyz\", mode = \"{mode}\" }}\n[templates]\non_rapid = \"G0 {{X}} {{Y}} {{Z}}\"\n")
    };
    let prog = Program {
        meta: Meta::default(),
        events: vec![
            rapid(Some(1.0), Some(2.0), Some(3.0)),
            rapid(Some(1.0001), None, None),
            rapid(None, Some(5.0), None),
            stop("x"),
            rapid(Some(4.0), None, None),
        ],
    };
    let lines = |mode: &str| {
        render_with(&pkg(&body(mode)), &prog)
            .lines
            .into_iter()
            .filter(|l| l.starts_with("G0"))
            .collect::<Vec<_>>()
    };
    // as given: exactly the axes the move gives, even when the text is the same (X1 again)
    assert_eq!(
        lines("as_given"),
        vec!["G0 X1 Y2 Z3", "G0 X1", "G0 Y5", "G0 X4"]
    );
    // modal: what changed as text; a move that changes no text writes no line; after a stop the axes again, each on a move along it
    // (Y with the move across; Z waits for a move up or down)
    assert_eq!(lines("modal"), vec!["G0 X1 Y2 Z3", "G0 Y5", "G0 X4 Y5"]);
    // always: the full position every time
    assert_eq!(
        lines("always"),
        vec!["G0 X1 Y2 Z3", "G0 X1 Y2 Z3", "G0 X1 Y5 Z3", "G0 X4 Y5 Z3"]
    );
    // a feed as given follows write_feed; modal compares the text
    let fp = |mode: &str| {
        pkg(&format!(
            "[words]\nF = {{ format = \"feed\", mode = \"{mode}\" }}\n"
        ))
    };
    let fprog = Program {
        meta: Meta::default(),
        events: vec![
            feed(Some(1.0), None, None, Some(800.0)),
            feed(Some(2.0), None, None, Some(800.02)),
            feed(Some(3.0), None, None, None),
        ],
    };
    assert_eq!(
        render_with(&fp("as_given"), &fprog).lines,
        vec!["G1 X1 F800", "G1 X2 F800", "G1 X3"]
    );
    assert_eq!(
        render_with(&fp("modal"), &fprog).lines,
        vec!["G1 X1 F800", "G1 X2", "G1 X3"]
    );
    assert_eq!(
        render_with(&fp("always"), &fprog).lines,
        vec!["G1 X1 F800", "G1 X2 F800", "G1 X3 F800"]
    );
}

#[test]
fn the_motion_group() {
    let prog = Program {
        meta: Meta::default(),
        events: vec![
            rapid(Some(1.0), None, None),
            feed(Some(2.0), None, None, Some(100.0)),
            feed(Some(3.0), None, None, None),
            rapid(None, None, Some(1.0)),
            feed(Some(4.0), None, None, None),
        ],
    };
    let g = |always: &str| {
        render_with(&pkg(&format!("[modal]\nmotion = {{ codes = [\"G3\", \"G2\", \"G1\", \"G0\"], always = [{always}] }}\n")), &prog).lines
    };
    assert_eq!(g(""), vec!["G0 X1", "G1 X2 F100", "X3", "G0 Z1", "G1 X4"]);
    assert_eq!(
        g("\"G1\""),
        vec!["G0 X1", "G1 X2 F100", "G1 X3", "G0 Z1", "G1 X4"]
    );
    assert_eq!(g("\"G0\", \"G1\", \"G2\", \"G3\""), g("\"G1\""));
}

#[test]
fn question_lines_take_properties_and_flags() {
    let body = r#"
[properties]
coolant = { type = "bool", default = false, title = "Coolant on with the spindle" }
park_z = { type = "number", default = 30, title = "Park height" }
[templates]
on_command = """
?spindle_on: M3 {S}
?spindle_on: ?coolant: M8
?spindle_off: M5
?stop: M0
"""
on_comment = """
?pass: (pass)
?!pass: ({text})
"""
on_close = """
G0 Z{prop.park_z}
M30
"""
"#;
    let p = pkg(body);
    assert_eq!(p.properties().len(), 2);
    let prog = Program {
        meta: Meta::default(),
        events: vec![
            c("Pass 1", CommentKind::Pass),
            c("hello", CommentKind::Info),
            Event::SpindleOn { rpm: 9000.0 },
            Event::ProgramEnd { park: None },
        ],
    };
    assert_eq!(
        render_with(&p, &prog).lines,
        vec![
            "(pass)",
            "(hello)",
            "M3 S9000",
            "?coolant: M8",
            "G0 Z30",
            "M30"
        ],
        "a ? line has one condition; the rest is text"
    );
    let mut props = BTreeMap::new();
    props.insert("park_z".to_string(), PropValue::Number(25.5));
    let r = p
        .render(
            &prog,
            &PostCtx {
                machine: &MACHINE,
                props: &props,
                safe_z: 5.0,
            },
        )
        .unwrap();
    assert_eq!(r.lines[4], "G0 Z25.5", "the machine's value");
    // a bool property switches a line
    let q = pkg(&body.replace("?spindle_on: ?coolant: M8", "?coolant: M8"));
    assert_eq!(render_with(&q, &prog).lines[3], "G0 Z30");
    props.insert("coolant".to_string(), PropValue::Bool(true));
    let r = q
        .render(
            &prog,
            &PostCtx {
                machine: &MACHINE,
                props: &props,
                safe_z: 5.0,
            },
        )
        .unwrap();
    assert_eq!(&r.lines[2..4], &["M3 S9000".to_string(), "M8".into()]);
    // a value of the wrong type is an error
    props.insert("coolant".to_string(), PropValue::Number(1.0));
    let e = q
        .render(
            &prog,
            &PostCtx {
                machine: &MACHINE,
                props: &props,
                safe_z: 5.0,
            },
        )
        .unwrap_err();
    assert!(e.message.contains("property `coolant`"), "{e}");
}

#[test]
fn tool_variables_and_flags() {
    let p = pkg(r#"
[caps]
tool_change = "atc"
[templates]
on_section_tool = """
?first: (first tool)
M6 T{tool.number} H{tool.offset} {S} ({tool.name})
?has_next: T{next_tool.number} (next: {next_tool.name|comment})
"""
"#);
    let mut prog = test_program(p.caps());
    if let Event::ToolChange { tool } = &mut prog.events[5] {
        tool.length_offset = Some(21);
    } else {
        panic!("{:?}", prog.events[5]);
    }
    let t = render_with(&p, &prog).lines;
    let a = t.iter().position(|l| l == "(first tool)").unwrap();
    assert_eq!(
        &t[a..a + 3],
        &[
            "(first tool)".to_string(),
            "M6 T1 H21 S18000 (1/8\u{2033} flat (end) mill)".into(),
            "T2 (next: 6 mm)".into()
        ]
    );
    let b = t.iter().position(|l| l.starts_with("M6 T2")).unwrap();
    assert_eq!(
        t[b], "M6 T2 H2 S12000 (6 mm)",
        "the offset is the number by default; S is the speed the tool starts at"
    );
    assert!(!t[b + 1].starts_with('T'), "no next tool after the last");
}

#[test]
fn dwell_units() {
    let prog = Program {
        meta: Meta::default(),
        events: vec![
            Event::Dwell {
                seconds: 2.0,
                why: DwellWhy::SpinUp,
            },
            Event::Dwell {
                seconds: 0.13,
                why: DwellWhy::Requested,
            },
        ],
    };
    assert_eq!(
        render_with(&pkg(""), &prog).lines,
        vec!["G4 P2", "G4 P0.13"]
    );
    assert_eq!(
        render_with(&pkg("[caps]\ndwell = \"milliseconds\"\n"), &prog).lines,
        vec!["G4 P2000", "G4 P130"]
    );
    assert!(
        render_with(&pkg("[caps]\ndwell = \"none\"\n"), &prog)
            .lines
            .is_empty(),
        "P has no value, so the line is left out"
    );
    let flags =
        pkg("[templates]\non_dwell = \"?spin_up: G4 {P} (spin up)\\n?requested: G4 {P}\"\n");
    assert_eq!(
        render_with(&flags, &prog).lines,
        vec!["G4 P2 (spin up)", "G4 P0.13"]
    );
}

/// Marlin's `G4` reads `P` as milliseconds (`S` is seconds): the built-in writes whole milliseconds, also where seconds × 1000 is
/// not a whole number in floating point (2.01 s is 2009.9999999999998 ms), and in inch output (a time, not a length).
#[test]
fn marlin_dwells_in_whole_milliseconds() {
    let dwells = [0.13, 2.01, 0.125, 30.0];
    let mut prog = Program {
        meta: Meta::default(),
        events: dwells
            .iter()
            .map(|&seconds| Event::Dwell {
                seconds,
                why: DwellWhy::Requested,
            })
            .collect(),
    };
    let want = vec!["G4 P130", "G4 P2010", "G4 P125", "G4 P30000"];
    assert_eq!(render(Dialect::Marlin, &prog).lines, want);
    prog.meta.units = Units::Imperial;
    assert_eq!(render(Dialect::Marlin, &prog).lines, want);
    // the other built-ins keep seconds, which their controllers read
    for d in [
        Dialect::Grbl,
        Dialect::GrblHal,
        Dialect::FluidNc,
        Dialect::Mach,
    ] {
        assert_eq!(
            render(d, &prog).lines,
            vec!["G4 P0.13", "G4 P2.01", "G4 P0.125", "G4 P30"],
            "{d:?}"
        );
    }
}

#[test]
fn comment_styles_inline_comments_and_the_machines_code() {
    let src = |style: &str| {
        format!("[caps]\ntool_change = \"atc\"\ncomments = \"{style}\"\n{MACHINE_PROPS}[templates]\non_section_tool = \"T{{tool.number}} M6 (Tool {{tool.number}}: {{tool.name|comment}})\"\n")
    };
    let code = props(&[
        (
            START_CODE,
            PropValue::Text("(dust shoe down)\nM8 (air)".into()),
        ),
        (END_CODE, PropValue::Text("( off )".into())),
    ]);
    let mut prog = Program {
        meta: Meta::default(),
        events: vec![
            c("  Pass 1 ", CommentKind::Pass),
            tool(1, "6 mm (2 flutes)"),
            Event::ProgramEnd { park: None },
        ],
    };
    prog.meta.start_at = 1;
    assert_eq!(
        render_props(&pkg(&src("paren")), &prog, &code).lines,
        vec![
            "(  Pass 1 )",
            "(dust shoe down)",
            "M8 (air)",
            "T1 M6 (Tool 1: 6 mm -2 flutes-)",
            "( off )",
            "M30"
        ]
    );
    assert_eq!(
        render_props(&pkg(&src("semicolon")), &prog, &code).lines,
        vec![
            "; Pass 1",
            "; dust shoe down",
            "M8 (air)",
            "T1 M6 ; Tool 1: 6 mm -2 flutes-",
            "; off",
            "M30"
        ]
    );
    let none = render_props(&pkg(&src("none")), &prog, &code);
    assert_eq!(none.lines, vec!["M8 (air)", "T1 M6", "M30"]);
    // what was put in, for the generator's note: the comment lines a post without comments leaves out are not
    assert_eq!((none.start_lines, none.end_lines), (1, 0));
    // a post without the properties has no machine code: a value for one is an error naming the machine (below)
    assert_eq!(
        render_with(&pkg(&src("paren").replace(MACHINE_PROPS, "")), &prog).lines,
        vec!["(  Pass 1 )", "T1 M6 (Tool 1: 6 mm -2 flutes-)", "M30"]
    );
}

#[test]
fn an_arc_event_through_on_circular() {
    let arc = |cw| {
        Event::Arc(Box::new(ArcTo {
            to: Xyz::new(Some(20.0), Some(0.0), Some(-1.0)),
            center: [15.0, 0.0],
            cw,
            feed: 600.0,
            write_feed: true,
        }))
    };
    let prog = Program {
        meta: Meta::default(),
        events: vec![rapid(Some(10.0), Some(0.0), None), arc(true), arc(false)],
    };
    assert_eq!(
        render(Dialect::Grbl, &prog).lines,
        vec!["G0 X10 Y0", "G2 X20 Y0 I5 J0 F600", "G3 X20 Y0 I-5 J0 F600"]
    );
    let mut inch = prog.clone();
    inch.meta.units = Units::Imperial;
    assert_eq!(
        render(Dialect::Grbl, &inch).lines[1],
        "G2 X0.7874 Y0 I0.1969 J0 F23.62"
    );
    // the default on_circular writes Z (a helix)
    assert_eq!(
        render_with(&pkg(""), &prog).lines[1],
        "G2 X20 Y0 Z-1 I5 J0 F600"
    );
    // an arc needs to know where it starts
    let e = builtin(Dialect::Grbl)
        .render(
            &Program {
                meta: Meta::default(),
                events: vec![arc(true)],
            },
            &ctx(),
        )
        .unwrap_err();
    assert!(e.message.contains("start is unknown"), "{e}");
}

#[test]
fn park_words_and_braces() {
    let p = pkg("[words]\nZ = { format = \"xyz\", modal = true }\n[templates]\non_close = \"G0 {Z:park} ({{park}})\\nG0 {X:park} {Y:park}\\nM30\"\n");
    let prog = Program {
        meta: Meta::default(),
        events: vec![
            rapid(Some(3.0), None, Some(7.0)),
            stop("x"),
            Event::ProgramEnd {
                park: Some(Xyz::new(Some(0.0), Some(0.0), None)),
            },
        ],
    };
    // Z:park: the park has no Z, so the current Z (written again: the stop made the modal Z forget); X and Y as the park gives them
    assert_eq!(
        render_with(&p, &prog).lines[2..],
        [
            "G0 Z7 ({park})".to_string(),
            "G0 X0 Y0".into(),
            "M30".into()
        ]
    );
}

#[test]
fn no_arcs_when_the_post_has_none() {
    let (p, _) = circle_program();
    let on = props(&[(ARCS, PropValue::Bool(true))]);
    let none = pkg(&format!("[caps]\narcs = \"none\"\n{MACHINE_PROPS}"));
    let r = render_props(&none, &p, &on);
    assert!(
        r.lines
            .iter()
            .all(|l| !l.starts_with("G2 ") && !l.starts_with("G3 "))
            && r.arcs == 0
    );
    assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
    assert!(r.notes[0].contains("no arcs"));
    // and a smaller sweep makes more, shorter arcs
    let short = pkg(&format!("[caps]\nmax_arc_sweep = 45\n{MACHINE_PROPS}"));
    let (a, b) = (
        render_props(&pkg(MACHINE_PROPS), &p, &on).arcs,
        render_props(&short, &p, &on).arcs,
    );
    assert!(b > a && b >= 8, "{a} arcs, {b} with 45 degrees");
}
