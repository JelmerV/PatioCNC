//! Every load error names the file, line and fix; render errors instead of silent gaps.
use super::*;

#[test]
fn every_load_error_names_the_file_the_line_and_the_fix() {
    let at = |body: &str, line: Option<usize>, has: &str| {
        let e = load_err(body);
        assert_eq!(e.file, "t.toml");
        assert_eq!(e.line, line, "{body}: {e}");
        assert!(e.message.contains(has), "{body}: {e}");
        assert!(e.to_string().starts_with(&match line {
            Some(l) => format!("t.toml:{l}: "),
            None => "t.toml: ".into(),
        }));
    };
    // the version
    let e = Package::load("t.toml", "[post]\nname = \"T\"\n").unwrap_err();
    assert!(e.message.contains("add `format_version = 1`"), "{e}");
    let e = Package::load(
        "t.toml",
        "[post]\nformat_version = 2\nname = \"T\"\n[caps]\nteleport = true\n",
    )
    .unwrap_err();
    assert_eq!(e.line, Some(2));
    assert!(
        e.message
            .contains("format_version 2 is not one this PatioCNC reads"),
        "the version first, before the unknown key: {e}"
    );
    // syntax, unknown keys and sections, wrong types
    at("[caps\narcs = 1\n", Some(4), "");
    at(
        "[caps]\nteleport = true\n",
        Some(5),
        "unknown field `teleport`",
    );
    at(
        "[caps]\narcs = \"spiral\"\n",
        Some(5),
        "unknown variant `spiral`",
    );
    at("[cap]\narcs = \"xy\"\n", Some(4), "unknown field `cap`");
    at(
        "[templates]\non_teleport = \"G0\"\n",
        Some(5),
        "unknown field `on_teleport`",
    );
    at("[caps]\nlength_offset = \"yes\"\n", Some(5), "invalid type");
    let e = Package::load("t.toml", "[post]\nformat_version = 1\n").unwrap_err();
    assert!(
        e.message.contains("missing field `name`") && e.message.contains("add it"),
        "{e}"
    );
    at("[post2]\n", Some(4), "unknown field `post2`");
    let e = Package::load("t.toml", "[post]\nformat_version = 1\nname = \" \"\n").unwrap_err();
    assert!(e.message.contains("name is empty"), "{e}");
    // caps values
    at("[caps]\nmax_arc_sweep = 360\n", Some(5), "at most 180");
    at(
        "[caps]\nwcs_count = 12\n",
        Some(5),
        "1 (one fixed system) to 9",
    );
    // properties
    at(
        "\n[properties]\nBad = { type = \"bool\", default = true }\n",
        Some(6),
        "lowercase",
    );
    at(
        "[properties]\nx = { type = \"bool\", default = 1 }\n",
        Some(5),
        "true or false",
    );
    at(
        "[properties]\nx = { type = \"colour\", default = \"red\" }\n",
        Some(5),
        "unknown type \"colour\"",
    );
    at(
        "[properties]\nx = { type = \"enum\", default = \"c\", options = [\"a\", \"b\"] }\n",
        Some(5),
        "one of the options (a, b)",
    );
    at(
        "[properties]\nx = { type = \"enum\", default = \"a\" }\n",
        Some(5),
        "needs options",
    );
    at(
        "[properties]\nx = { type = \"int\", default = 1, options = [\"a\"] }\n",
        Some(5),
        "only an enum has options",
    );
    at(
        "[properties]\nx = { type = \"int\", default = 1.5 }\n",
        Some(5),
        "whole number",
    );
    at(
        "[properties]\nx = { type = \"text\", default = 1 }\n",
        Some(5),
        "text in quotes",
    );
    at(
        "[properties]\nx = { type = \"bool\", default = true, colour = 1 }\n",
        Some(5),
        "unknown field `colour`",
    );
    // formats and words
    at("[format]\nxyz = { decimals = 12 }\n", Some(5), "0 to 9");
    at(
        "[format]\nxyz = { trim = false }\n",
        Some(5),
        "needs decimals",
    );
    at(
        "[format]\nxyz = { inch_decimals = 4 }\n",
        Some(5),
        "needs decimals (for mm) too",
    );
    at(
        "[words]\nQ = { format = \"xyz\" }\n",
        Some(5),
        "the words are X Y Z I J F S P",
    );
    at("[words]\nG = { format = \"xyz\" }\n", Some(5), "[modal]");
    at(
        "[words]\nN = { format = \"xyz\" }\n",
        Some(5),
        "line numbers",
    );
    at(
        "[words]\nT = { format = \"xyz\" }\n",
        Some(5),
        "{tool.number}",
    );
    at(
        "[words]\nX = { format = \"mm\" }\n",
        Some(5),
        "no format `mm`",
    );
    at(
        "[words]\nX = { mode = \"modal\", modal = true }\n",
        Some(5),
        "not both",
    );
    at(
        "[words]\nX = { mode = \"sometimes\" }\n",
        Some(5),
        "unknown variant `sometimes`",
    );
    at(
        "[words]\nI = { incremental = false }\n",
        Some(5),
        "absolute arc centres",
    );
    at(
        "[words]\nF = { incremental = true }\n",
        Some(5),
        "only for I and J",
    );
    // the motion group
    at(
        "[modal]\nplane = { codes = [\"G17\"] }\n",
        Some(5),
        "one group, `motion`",
    );
    at(
        "[modal]\nmotion = { codes = [\"G0\", \"G1\"] }\n",
        Some(5),
        "G0, G1, G2 and G3",
    );
    at(
        "[modal]\nmotion = { codes = [\"G0\", \"G1\", \"G2\", \"G3\"], always = [\"G4\"] }\n",
        Some(5),
        "`G4` in always",
    );
    // templates: the line of the template in the file, also inside a multi-line string
    at(
        "[templates]\non_rapid = \"G0 {Q}\"\n",
        Some(5),
        "{Q} is not a word",
    );
    at(
        "[templates]\non_close = \"\"\"\nG0 {X:park}\nM30 {tool.number}\n\"\"\"\n",
        Some(7),
        "has no value here",
    );
    at(
        "[templates]\non_close = '''\nM30\n{message}'''\n",
        Some(7),
        "{message} has no value here",
    );
    at(
        "[templates]\non_command = \"?nope: M0\"\n",
        Some(5),
        "not a property or a flag",
    );
    at(
        "[templates]\non_circular = \"\"\n",
        Some(5),
        "on_circular is empty",
    );
    // the same template is fine where its words have values
    pkg("[templates]\non_close = \"\"\"\nG0 {X:park}\nM30\n\"\"\"\n");
    pkg("[caps]\narcs = \"none\"\n[templates]\non_circular = \"\"\n");
}

#[test]
fn render_errors_instead_of_silent_gaps() {
    let manual = pkg("[caps]\nspindle = \"manual\"\n");
    let e = manual
        .render(
            &Program {
                meta: Meta::default(),
                events: vec![Event::SpindleOn { rpm: 1000.0 }],
            },
            &ctx(),
        )
        .unwrap_err();
    assert!(e.message.contains("run by hand"), "{e}");
    let e = manual
        .render(
            &Program {
                meta: Meta::default(),
                events: vec![Event::SpindleOff],
            },
            &ctx(),
        )
        .unwrap_err();
    assert!(e.message.contains("run by hand"), "{e}");
    // a stop, a spindle command or a tool changer's change that writes nothing
    for (tpl, ev) in [
        ("?spindle_on: M3 {S}\n?spindle_off: M5", stop("x")),
        ("?stop: M0\n?spindle_off: M5", Event::SpindleOn { rpm: 1.0 }),
        ("?stop: M0\n?spindle_on: M3", Event::SpindleOff),
    ] {
        let p = pkg(&format!(
            "[templates]\non_command = \"\"\"\n{tpl}\n\"\"\"\n"
        ));
        let e = p
            .render(
                &Program {
                    meta: Meta::default(),
                    events: vec![ev.clone()],
                },
                &ctx(),
            )
            .unwrap_err();
        assert!(e.message.contains("writes nothing for it"), "{ev:?}: {e}");
    }
    let atc = pkg("[caps]\ntool_change = \"atc\"\ncomments = \"none\"\n[templates]\non_section_tool = \"(Tool {tool.number})\"\n");
    let e = atc
        .render(
            &Program {
                meta: Meta::default(),
                events: vec![tool(1, "a")],
            },
            &ctx(),
        )
        .unwrap_err();
    assert!(
        e.message.contains("changes the tool") && e.message.contains("on_section_tool"),
        "{e}"
    );
    // a manual change may write nothing: the stop before it told the operator
    assert!(pkg("[caps]\ncomments = \"none\"\n")
        .render(
            &Program {
                meta: Meta::default(),
                events: vec![tool(1, "a")]
            },
            &ctx()
        )
        .unwrap()
        .lines
        .is_empty());
    // a line longer than the controller reads
    let short = pkg("[caps]\nmax_line_len = 12\n");
    let e = short
        .render(
            &Program {
                meta: Meta::default(),
                events: vec![c("a long comment line", CommentKind::Info)],
            },
            &ctx(),
        )
        .unwrap_err();
    assert!(e.message.contains("max_line_len = 12"), "{e}");
}
