//! Rhai script handlers: formatter and source map, tool context, arcs, every handler's data, failures and validated output.
use super::*;

fn scripted(manifest: &str, script: &str) -> Package {
    Package::load_with_script("shop/post.toml", manifest, Some(("shop/post.rhai", script))).unwrap()
}

#[test]
fn script_handlers_use_the_engine_formatter_and_source_map() {
    let manifest = format!(
        r#"[post]
format_version = 1
name = "Scripted"
line_ending = "crlf"
{MACHINE_PROPS}
[templates]
on_linear = "G1 {{X}} {{Y}} {{Z}} {{F}} (template linear)"
[format]
xyz = {{ decimals = 3, length = true, trim = false }}
[words]
X = {{ modal = true }}
Y = {{ modal = true }}
Z = {{ modal = true }}
F = {{ modal = true }}
[modal]
motion = {{ codes = ["G0", "G1", "G2", "G3"], always = [] }}
"#
    );
    let p = scripted(
        &manifest,
        r#"
fn on_linear(e, ctx) {
    if ctx.units != "G21" || ctx.wcs != "G54" || ctx.safe_z != 5.0 { error("bad context"); }
    if e.x_given && e.x == 1.0 {
        comment("first (linear)");
        warning("first cut");
    }
    block("{G}{X}{Y}{Z}{F}");
}
"#,
    );
    let prog = Program {
        meta: Meta {
            start_at: 1,
            ..Meta::default()
        },
        events: vec![
            Event::Setup,
            rapid(Some(0.0), Some(2.0), Some(5.0)),
            feed(Some(1.0), None, None, Some(800.0)),
            feed(Some(2.0), None, None, None),
            stop("touch off"),
            feed(Some(3.0), None, None, None),
            Event::ProgramEnd {
                park: Some(Xyz::new(Some(0.0), Some(0.0), None)),
            },
        ],
    };
    let r = render_props(
        &p,
        &prog,
        &props(&[
            (LINE_NUMBERS, PropValue::Bool(true)),
            (START_CODE, PropValue::Text("M8".into())),
            (END_CODE, PropValue::Text("M9".into())),
        ]),
    );
    assert_eq!(
        r.lines,
        [
            "N10 G21 G90 G17 G54",
            "N20 M8",
            "N30 G0 X0.000 Y2.000 Z5.000",
            "N40 (first -linear-)",
            "N50 G1X1.000F800",
            "N60 X2.000",
            "N70 M0 (touch off)",
            "N80 G1X3.000Y2.000F800",
            "N90 G0 X0.000 Y0.000",
            "N100 M9",
            "N110 M30",
        ]
    );
    assert_eq!(
        r.source,
        [
            Some(0),
            None,
            Some(1),
            Some(2),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(6),
            None,
            Some(6)
        ]
    );
    assert_eq!(r.line_ending, LineEnding::Crlf);
    assert_eq!(r.notes, ["first cut"]);
}

#[test]
fn script_tool_context_exposes_typed_properties_and_validated_tool_numbers() {
    let manifest = r#"[post]
format_version = 1
name = "Scripted ATC"
[caps]
tool_change = "atc"
length_offset = true
[properties]
preselect = { type = "bool", default = true }
slot_limit = { type = "number", default = 99 }
controller = { type = "enum", options = ["atc", "manual"], default = "atc" }
"#;
    let p = scripted(
        manifest,
        r#"
fn on_section_tool(e, ctx) {
    if ctx.props.controller != "atc" || e.tool.number > ctx.props.slot_limit { error("unexpected tool"); }
    if e.flags.first && e.rpm == 18000.0 { comment(e.tool.name); }
    block("M06T{tool.number}");
    if ctx.props.preselect && e.flags.has_next && e.next_tool.number == 2 { block("T{next_tool.number}"); }
    if !e.flags.has_next && e.next_tool != () { error("unexpected next tool"); }
    block("G43H{tool.offset}");
}
"#,
    );
    let prog = test_program(p.caps());
    let r = render_with(&p, &prog);
    let i = r.lines.iter().position(|l| l == "M06T1").unwrap();
    assert_eq!(
        r.lines[i - 1..=i + 3],
        [
            "(1/8in flat -end- mill)",
            "M06T1",
            "T2",
            "G43H1",
            "M3 S18000"
        ]
    );
    assert!(r.source[i - 1..=i + 2].iter().all(|s| *s == r.source[i]));
    let i = r.lines.iter().position(|l| l == "M06T2").unwrap();
    assert_eq!(r.lines[i..=i + 2], ["M06T2", "G43H2", "M3 S12000"]);
    let r = render_props(
        &p,
        &prog,
        &props(&[
            ("preselect", PropValue::Bool(false)),
            ("slot_limit", PropValue::Int(2)),
        ]),
    );
    assert!(!r.lines.iter().any(|l| l == "T2"));

    for (key, value) in [
        ("preselect", PropValue::Text("no".into())),
        ("typo", PropValue::Bool(true)),
    ] {
        let err = p
            .render(
                &prog,
                &PostCtx {
                    props: &props(&[(key, value)]),
                    ..ctx()
                },
            )
            .unwrap_err();
        assert_eq!(err.file, "shop/post.toml");
        assert!(err.message.contains(key), "{err}");
    }
}

#[test]
fn scripted_arcs_keep_the_first_source_event_and_non_motion_handlers_run_once() {
    let manifest = r#"[post]
format_version = 1
name = "Scripted arcs"
[properties]
arcs = { type = "bool", default = true }
[templates]
on_circular = ""
"#;
    let p = scripted(
        manifest,
        r#"
fn on_circular(e, ctx) {
    if e.clockwise || !e.x_given || !e.y_given || e.z_given || e.i == () || e.j == () { error("bad arc"); }
    block("{G} {X} {Y} {Z} {I} {J} {F}");
    comment("scripted arc");
}
fn on_comment(e, ctx) {
    if e.flags.pass && e.text == "boundary" { warning("arc boundary"); }
}
"#,
    );
    let (mut prog, first) = circle_program();
    let boundary = first + 12;
    prog.events
        .insert(boundary, c("boundary", CommentKind::Pass));
    let r = render_with(&p, &prog);
    assert_eq!(r.notes, ["arc boundary"]);
    assert_eq!(r.lines.len(), r.source.len());
    let written_arcs: Vec<_> = r
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.starts_with("G3 "))
        .collect();
    assert!(
        written_arcs.len() >= 2 && written_arcs.len() == r.arcs,
        "{:?}",
        r.lines
    );
    assert_eq!(r.source[written_arcs[0].0], Some(first));
    assert_eq!(r.source[written_arcs[1].0], Some(boundary + 1));
    for (i, _) in written_arcs {
        assert_eq!(r.lines[i + 1], "(scripted arc)");
        assert_eq!(r.source[i + 1], r.source[i]);
    }
}

#[test]
fn remaining_script_handlers_get_their_event_data() {
    let p = scripted(
        Dialect::Grbl.source(),
        r#"
fn on_open(e, ctx) { block("{units} G90 {wcs}"); }
fn on_section(e, ctx) { comment("start " + e.section.name); }
fn on_section_end(e, ctx) { comment("end " + e.section.name); }
fn on_rapid(e, ctx) {
    if e.z_given && e.z == ctx.safe_z { comment("safe height"); }
    block("{G} {X} {Y} {Z}");
}
fn on_dwell(e, ctx) {
    if e.flags.requested && e.dwell < 1.0 { comment("short dwell"); }
    block("G4 {P}");
}
fn on_command(e, ctx) {
    if e.flags.spindle_on && e.rpm > 0.0 { block("{S}M03"); }
    if e.flags.spindle_off { block("M5"); }
    if e.flags.stop && e.message != () { block("M0 ({message|comment})"); }
}
fn on_close(e, ctx) {
    if e.park.x == 0.0 && e.park.y == 0.0 && e.park.z == () { block("G0 {X:park} {Y:park}"); }
    block("M30");
}
"#,
    );
    let r = render_with(&p, &test_program(p.caps()));
    for line in [
        "G21 G90 G54",
        "(start outside)",
        "(end outside)",
        "(safe height)",
        "(short dwell)",
        "S18000M03",
        "M5",
        "G0 X0 Y0",
        "M30",
    ] {
        assert!(r.lines.iter().any(|l| l == line), "{line}: {:?}", r.lines);
    }
    assert!(r.lines.iter().any(|l| l.starts_with("M0 (Change tool")));
}

#[test]
fn script_failures_identify_the_file_line_and_handler() {
    for (src, line, problem) in [
        ("fn on_open(e, ctx) {\nblock(\"G21\");\nerror(\"machine refused\");\n}", 3, "machine refused"),
        ("fn helper() {\nblock(\"{F}\");\n}\nfn on_open(e, ctx) { helper(); }", 2, "{F}"),
        ("fn on_open(e, ctx) {\nblock(\"G21\\nG90\");\n}", 2, "single line"),
        ("fn on_open(e, ctx) {\nfor i in 0..65 { comment(\"too many\"); }\n}", 2, "64 output requests"),
        ("fn on_open(e, ctx) {\nloop {}\n}", 1, "Too many operations"),
        ("fn on_open(e, ctx) {\nlet msg = \"x\";\nfor i in 0..13 { msg += msg; }\ncomment(msg);\n}", 4, "4096 bytes"),
    ] {
        let p = scripted(Dialect::Grbl.source(), src);
        let err = p.render(&test_program(p.caps()), &ctx()).unwrap_err();
        assert_eq!(err.file, "shop/post.rhai");
        assert_eq!(err.line, Some(line), "{err}");
        assert!(err.message.contains("on_open") && err.message.contains(problem), "{err}");
    }
}

#[test]
fn script_blocks_validate_formatted_output_and_essential_commands() {
    let p = scripted(
        Dialect::Grbl.source(),
        r#"fn on_open(e, ctx) { block("{prop.start_code|comment}"); }"#,
    );
    let prog = test_program(p.caps());
    let err = p
        .render(
            &prog,
            &PostCtx {
                props: &props(&[(START_CODE, PropValue::Text("G90\nM0".into()))]),
                ..ctx()
            },
        )
        .unwrap_err();
    assert_eq!(err.file, "shop/post.rhai");
    assert!(
        err.message.contains("start_code") && err.message.contains("one line"),
        "{err}"
    );
    let p = scripted(
        Dialect::Grbl.source(),
        r#"fn on_open(e, ctx) { block("({prop.start_code})"); }"#,
    );
    let err = p
        .render(
            &prog,
            &PostCtx {
                props: &props(&[(START_CODE, PropValue::Text("a".repeat(4096)))]),
                ..ctx()
            },
        )
        .unwrap_err();
    assert_eq!(err.file, "shop/post.rhai");
    assert!(err.message.contains("4096 bytes"), "{err}");

    let p = scripted(
        Dialect::Grbl.source(),
        r#"fn on_command(e, ctx) { comment("command went missing"); }"#,
    );
    let err = p.render(&prog, &ctx()).unwrap_err();
    assert_eq!(err.file, "shop/post.rhai");
    assert!(
        err.message
            .contains("on_command ?spindle_on writes no command"),
        "{err}"
    );
}
