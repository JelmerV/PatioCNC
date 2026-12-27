//! Property values from the machine, extensions and old type names, dwells a controller cannot do.
use super::*;

#[test]
fn the_machines_property_values_reach_the_templates() {
    let p = pkg("[properties]\nslow = { type = \"bool\", default = false }\npark_z = { type = \"number\", default = 30 }\nmode = { type = \"enum\", default = \"a\", options = [\"a\", \"b\"] }\nlabel = { type = \"text\", default = \"x\" }\n\
                 [templates]\non_open = \"?slow: (slow)\\n?!slow: (fast)\\nG0 Z{prop.park_z} ({prop.mode} {prop.label})\"\n");
    let prog = Program {
        meta: Meta::default(),
        events: vec![Event::Setup],
    };
    assert_eq!(
        render_with(&p, &prog).lines,
        vec!["(fast)", "G0 Z30 (a x)"],
        "the defaults"
    );
    let set = props(&[
        ("slow", PropValue::Bool(true)),
        ("park_z", PropValue::Number(42.5)),
        ("mode", PropValue::Text("b".into())),
        ("label", PropValue::Text("y".into())),
    ]);
    assert_eq!(
        render_props(&p, &prog, &set).lines,
        vec!["(slow)", "G0 Z42.5 (b y)"]
    );
    // a whole number for a number property is that number
    assert_eq!(
        render_props(&p, &prog, &props(&[("park_z", PropValue::Int(12))])).lines[1],
        "G0 Z12 (a x)"
    );
}

#[test]
fn a_wrong_or_unknown_property_value_names_the_machine_the_property_and_what_it_must_be() {
    let p = pkg("[properties]\nslow = { type = \"bool\", default = false }\nn = { type = \"int\", default = 1 }\nmode = { type = \"enum\", default = \"a\", options = [\"a\", \"b\"] }\n");
    let prog = Program {
        meta: Meta::default(),
        events: vec![Event::Setup],
    };
    let m = Machine {
        name: "Shop router".into(),
        ..Machine::default()
    };
    let err = |kv: &[(&str, PropValue)]| {
        let pr = props(kv);
        p.render(
            &prog,
            &PostCtx {
                machine: &m,
                props: &pr,
                safe_z: 5.0,
            },
        )
        .unwrap_err()
        .to_string()
    };
    let e = err(&[("slow", PropValue::Text("yes".into()))]);
    assert_eq!(e, "t.toml: machine \"Shop router\": its post property `slow` is \"yes\" (a text), but the post \"T\" wants true or false");
    assert!(err(&[("n", PropValue::Number(1.5))])
        .contains("`n` is 1.5 (a number), but the post \"T\" wants a whole number"));
    assert!(err(&[("mode", PropValue::Text("c".into()))])
        .contains("`mode` is \"c\" (a text), but the post \"T\" wants one of \"a\", \"b\""));
    // an unknown name is an error, not a value left at its default: a mistyped name would otherwise leave a setting off
    let e = err(&[("slwo", PropValue::Bool(true))]);
    assert!(e.contains("machine \"Shop router\": its post property `slwo` is not a property of the post \"T\" (its properties: mode, n, slow)"), "{e}");
    let e = builtin(Dialect::Grbl)
        .render(
            &prog,
            &PostCtx {
                machine: &m,
                props: &props(&[("numbered", PropValue::Bool(true))]),
                safe_z: 5.0,
            },
        )
        .unwrap_err();
    assert!(e.message.contains("`numbered` is not a property of the post \"GRBL\" (its properties: arcs, end_code, line_numbers, start_code)"), "{e}");
}

#[test]
fn a_property_a_template_writes_in_a_line_must_be_one_line() {
    let p = pkg("[properties]\nnote = { type = \"text\", default = \"\" }\nstart_code = { type = \"text\", default = \"\" }\n[templates]\non_open = \"({prop.note})\"\n");
    let prog = Program {
        meta: Meta {
            start_at: 1,
            ..Meta::default()
        },
        events: vec![Event::Setup, rapid(None, None, Some(5.0))],
    };
    let e = p
        .render(
            &prog,
            &PostCtx {
                machine: &MACHINE,
                props: &props(&[("note", PropValue::Text("a\nb".into()))]),
                safe_z: 5.0,
            },
        )
        .unwrap_err();
    assert!(
        e.message.contains("`note` has more than one line") && e.message.contains("{prop.note}"),
        "{e}"
    );
    // the machine's start code is lines by nature: the engine puts each in, the template does not write it
    let r = render_props(
        &p,
        &prog,
        &props(&[("start_code", PropValue::Text("M8\nG4 P1".into()))]),
    );
    assert_eq!(r.lines, vec!["()", "M8", "G4 P1", "G0 Z5"]);
}

#[test]
fn inline_property_defaults_cannot_hide_extra_commands_in_comments() {
    for (kind, options) in [("text", ""), ("enum", ", options = [\"hello\\nG0 X999\"]")] {
        let p = pkg(&format!("[caps]\ncomments = \"semicolon\"\n[properties]\nnote = {{ type = \"{kind}\", default = \"hello\\nG0 X999\"{options} }}\n[templates]\non_open = \"({{prop.note}})\"\n"));
        let e = p
            .render(
                &Program {
                    events: vec![Event::Setup],
                    ..Default::default()
                },
                &ctx(),
            )
            .unwrap_err();
        assert!(
            e.message.contains("`note` has more than one line"),
            "{kind}: {e}"
        );
    }
    // A default intended for separate start-code lines is still valid when no template interpolates it.
    let p = pkg("[properties]\nstart_code = { type = \"text\", default = \"M8\\nG4 P1\" }\n");
    let r = render_with(
        &p,
        &Program {
            events: vec![Event::Setup],
            ..Default::default()
        },
    );
    assert!(r.lines.contains(&"M8".to_string()) && r.lines.contains(&"G4 P1".to_string()));
}

#[test]
fn extensions_are_portable_file_suffixes() {
    for extension in [
        "../tap", "a/b", "a\\b", "C:tap", ".tap", "nc.", "a\nb", "a\0b",
    ] {
        let src = format!(
            "[post]\nformat_version = 1\nname = \"T\"\nextension = {}\n",
            serde_json::to_string(extension).unwrap()
        );
        let e = Package::load("bad-extension.toml", &src).unwrap_err();
        assert_eq!(e.line, Some(4), "{extension:?}: {e}");
        assert!(
            e.message.contains("extension must be a file suffix"),
            "{extension:?}: {e}"
        );
    }
    for extension in ["", "nc", "tap", "NC", "g-code_1", "nc.txt"] {
        let p = Package::load(
            "ok.toml",
            &format!("[post]\nformat_version = 1\nname = \"T\"\nextension = \"{extension}\"\n"),
        )
        .unwrap();
        assert_eq!(p.extension(), extension);
    }
}

#[test]
fn the_names_putiacnc_reads_must_have_their_type() {
    for (key, bad) in [
        (LINE_NUMBERS, "text"),
        (ARCS, "int"),
        (START_CODE, "bool"),
        (END_CODE, "number"),
        (STOP_SPINDLE_BEFORE_TOOL_CHANGE, "text"),
    ] {
        let default = match bad {
            "text" => "\"x\"",
            "int" | "number" => "1",
            _ => "true",
        };
        let e = load_err(&format!(
            "[properties]\n{key} = {{ type = \"{bad}\", default = {default} }}\n"
        ));
        assert_eq!(e.line, Some(5), "{key}");
        assert!(
            e.message.contains(&format!(
                "property `{key}`: PatioCNC reads this name itself"
            )),
            "{e}"
        );
    }
}

#[test]
fn a_dwell_the_controller_cannot_do_is_left_out_with_a_note() {
    let prog = Program {
        meta: Meta::default(),
        events: vec![
            Event::Dwell {
                seconds: 0.5,
                why: DwellWhy::Requested,
            },
            rapid(None, None, Some(5.0)),
            Event::Dwell {
                seconds: 0.25,
                why: DwellWhy::Requested,
            },
        ],
    };
    let r = render_with(&pkg("[caps]\ndwell = \"none\"\n"), &prog);
    assert_eq!(r.lines, vec!["G0 Z5"]);
    assert_eq!(r.notes, vec!["⚠ 2 pauses after pen down are left out: the machine's post cannot write timed pauses (G4).".to_string()]);
    // a post that dwells: no note; arcs fitted around a dwell do not count it twice
    assert!(render_with(&pkg(""), &prog).notes.is_empty());
    let (mut c, first) = circle_program();
    c.events.insert(
        first + 20,
        Event::Dwell {
            seconds: 0.5,
            why: DwellWhy::Requested,
        },
    );
    let r = render_props(
        &pkg(&format!("[caps]\ndwell = \"none\"\n{MACHINE_PROPS}")),
        &c,
        &props(&[(ARCS, PropValue::Bool(true))]),
    );
    assert_eq!(
        r.notes,
        vec![
            "⚠ 1 pause after pen down is left out: the machine's post cannot write timed pauses (G4)."
                .to_string()
        ]
    );
}
