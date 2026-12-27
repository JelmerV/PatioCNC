//! The template rules: every handler's default and a custom TX-style package.
use super::*;

/// Every handler with the engine's defaults (a package with no [templates]).
#[test]
fn the_default_of_every_handler() {
    let p = pkg("");
    let want = "\
(PatioCNC - test program)
(Stock 100 x 50 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface)
G21 G90 G17 G54
G0 Z5
(Tool: 1/8in flat -end- mill)
M3 S18000
G4 P2
(Operation 1: outside, tool 3.175 mm)
G0 X10 Y-2.5
G0 Z0.5
G1 Z-1 F250
(Pass 1)
G1 X20 F800
G1 X30 Y10
G3 X20 Y20 I-10 J0
G0 Z5
M5
M0 (Change tool to 6 mm, then touch off Z0 and resume)
(Tool: 6 mm)
M3 S12000
G4 P2
(Operation 2: pocket, tool 6 mm)
G0 X40 Y20
G1 Z-0.5 F300
G4 P0.13
G1 X50 Y20 F1000
G0 Z5
M5
M0 (Operation 2 done: resume when ready)
M5
G0 X0 Y0
M30";
    assert_eq!(
        render_with(&p, &test_program(p.caps())).lines.join("\n"),
        want
    );
    // an ATC with length offsets: T# M6 and G43 H# by default, no stop before the change
    let atc = pkg("[caps]\ntool_change = \"atc\"\nlength_offset = true\n");
    let t = render_with(&atc, &test_program(atc.caps())).lines;
    let i = t.iter().position(|l| l.starts_with("T2 M6")).unwrap();
    assert_eq!(
        &t[i - 1..i + 3],
        &[
            "M5".to_string(),
            "T2 M6 (Tool 2: 6 mm)".into(),
            "G43 H2".into(),
            "M3 S12000".into()
        ]
    );
    assert!(!t.iter().any(|l| l.contains("Change tool")));
}

fn parser_props() -> Vec<PropDef> {
    vec![
        PropDef {
            key: "stop_first".into(),
            title: "Stop first".into(),
            kind: PropKind::Bool,
            default: PropValue::Bool(true),
        },
        PropDef {
            key: "park_z".into(),
            title: "Park Z".into(),
            kind: PropKind::Number,
            default: PropValue::Number(30.0),
        },
    ]
}

fn parse_tpl(src: &str, h: template::Handler) -> Result<template::Template, PostError> {
    template::parse(
        src,
        h,
        &parser_props(),
        &template::Origin {
            file: "t.toml",
            line: Some(10),
        },
    )
}

fn parse_err(src: &str, h: template::Handler) -> PostError {
    let err = parse_tpl(src, h).unwrap_err();
    assert_eq!(err.file, "t.toml");
    err
}

#[test]
fn malformed_placeholders_give_clear_diagnostics() {
    use template::{Handler, Part, Word};

    // Empty and whitespace-only placeholders
    for src in ["{}", "{   }", "{\t}", "{\u{00A0}}", "G0 {X} ({})", "({})"] {
        let e = parse_err(src, Handler::Rapid);
        assert!(
            e.message.contains("empty placeholder"),
            "{src:?}: {}",
            e.message
        );
    }

    // Nested or unescaped `{` inside a placeholder
    for src in ["{X{Y}}", "{a{b}", "G0 {X {Y}", "({tool.name{x}})"] {
        let e = parse_err(src, Handler::SectionTool);
        assert!(e.message.contains("a { inside"), "{src:?}: {}", e.message);
    }

    // Unclosed `{` and unmatched `}`
    for src in ["G0 {X", "{{{", "G0 {X} ({Y"] {
        let e = parse_err(src, Handler::Rapid);
        assert!(e.message.contains("not closed"), "{src:?}: {}", e.message);
    }
    for src in ["G0 X}", "{{}", "G0 {X} }", "G0 {X} (ok})"] {
        let e = parse_err(src, Handler::Rapid);
        assert!(e.message.contains("with no {"), "{src:?}: {}", e.message);
    }
    assert!(parse_err("{}}", Handler::Rapid)
        .message
        .contains("empty placeholder"));

    // Whitespace inside placeholders (ASCII and Unicode whitespace)
    for (src, h, compact) in [
        ("{ X }", Handler::Rapid, "{X}"),
        ("{X }", Handler::Rapid, "{X}"),
        ("{\tX}", Handler::Rapid, "{X}"),
        ("{\u{00A0}X}", Handler::Rapid, "{X}"),
        ("{X: park}", Handler::Close, "{X:park}"),
        ("{X :park}", Handler::Close, "{X:park}"),
        (
            "{tool.name | comment}",
            Handler::SectionTool,
            "{tool.name|comment}",
        ),
        (
            "{tool.name| comment}",
            Handler::SectionTool,
            "{tool.name|comment}",
        ),
        (
            "{tool.name|comment }",
            Handler::SectionTool,
            "{tool.name|comment}",
        ),
        (
            "{tool.name\u{3000}|comment}",
            Handler::SectionTool,
            "{tool.name|comment}",
        ),
    ] {
        let e = parse_err(src, h);
        assert!(
            e.message.contains("whitespace is not allowed") && e.message.contains(compact),
            "{src:?}: {}",
            e.message
        );
    }

    // Missing, chained, or unknown filters and missing target before `|`
    assert!(parse_err("{tool.name|}", Handler::SectionTool)
        .message
        .contains("missing filter name"));
    assert!(parse_err("{|comment}", Handler::SectionTool)
        .message
        .contains("missing variable name before `|`"));
    assert!(parse_err("{tool.name|comment|plain}", Handler::SectionTool)
        .message
        .contains("only one filter is allowed"));
    assert!(parse_err("{message|loud}", Handler::Command)
        .message
        .contains("unknown filter |loud"));

    // Filters on words (including with :park)
    for (src, h) in [
        ("{X|comment}", Handler::Rapid),
        ("{X:park|comment}", Handler::Close),
        ("{G|plain}", Handler::Linear),
    ] {
        let e = parse_err(src, h);
        assert!(
            e.message.contains("only for variables, not words"),
            "{src:?}: {}",
            e.message
        );
    }

    // Empty / unknown variants, and variants on variables even with a filter
    assert!(parse_err("{X:}", Handler::Close)
        .message
        .contains("missing variant after `:`"));
    assert!(parse_err("{X:home}", Handler::Close)
        .message
        .contains("unknown variant :home"));
    assert!(parse_err("{:park}", Handler::Close)
        .message
        .contains("only X, Y and Z have a variant"));
    assert!(parse_err("{text:park|comment}", Handler::Comment)
        .message
        .contains("only X, Y and Z have a variant"));

    // Empty property name
    assert!(parse_err("{prop.}", Handler::Open)
        .message
        .contains("missing property name after `prop.`"));
    assert!(parse_err("{prop.|comment}", Handler::Open)
        .message
        .contains("missing property name after `prop.`"));

    // Duplicate word letter prefix (including :park), while spaced letter is valid
    assert!(parse_err("X{X:park}", Handler::Close)
        .message
        .contains("writes its letter itself"));
    assert!(parse_tpl("X {X}", Handler::Rapid).is_ok());

    // Valid escaped braces around and beside placeholders remain intact
    let t = parse_tpl("{{{X}}} {{Y}} {{}}", Handler::Rapid).unwrap();
    assert_eq!(
        t.lines[0].parts,
        vec![
            Part::Lit("{".into()),
            Part::Word {
                w: Word::X,
                park: false,
                lead: "".into(),
            },
            Part::Lit("} {Y} {}".into()),
        ]
    );
}

#[test]
fn invalid_conditions_give_clear_diagnostics() {
    use template::{Cond, Flag, Handler, Part};

    // Missing colon
    for src in ["?", "?!", "?stop", "?stop M0", "?!stop M0"] {
        let e = parse_err(src, Handler::Command);
        assert!(
            e.message.contains("needs a name and a colon"),
            "{src:?}: {}",
            e.message
        );
    }

    // Empty condition name
    for (src, prefix) in [
        ("?: M0", "?"),
        ("?!: M0", "?!"),
        ("?   : M0", "?"),
        ("?!\t: M0", "?!"),
    ] {
        let e = parse_err(src, Handler::Command);
        assert!(
            e.message.contains("missing condition name") && e.message.contains(prefix),
            "{src:?}: {}",
            e.message
        );
    }

    // Double negation
    for src in ["?!!stop: M0", "?!!stop_first: M5"] {
        let e = parse_err(src, Handler::Command);
        assert!(
            e.message.contains("double negation"),
            "{src:?}: {}",
            e.message
        );
    }

    // Space between `?` and `!`
    let e = parse_err("? !stop: M0", Handler::Command);
    assert!(
        e.message.contains("no space between `?` and `!`") && e.message.contains("?!stop:"),
        "{}",
        e.message
    );
    let e = parse_err("? ! : M0", Handler::Command);
    assert!(
        e.message.contains("no space between `?` and `!`"),
        "{}",
        e.message
    );

    // Repeated `?`
    for src in ["??stop: M0", "?!?stop: M0"] {
        let e = parse_err(src, Handler::Command);
        assert!(
            e.message.contains("starts with one `?` or `?!`"),
            "{src:?}: {}",
            e.message
        );
    }

    // Spaces or boolean operators in condition name
    for src in [
        "?stop && spindle_on: M0",
        "?stop || spindle_on: M0",
        "?stop spindle_on: M0",
        "?stop, spindle_on: M0",
        "?stop!: M0",
    ] {
        let e = parse_err(src, Handler::Command);
        assert!(
            e.message.contains("no spaces or operators"),
            "{src:?}: {}",
            e.message
        );
    }

    // `prop.` prefix in condition
    let e = parse_err("?prop.stop_first: M5", Handler::Open);
    assert!(
        e.message.contains("drop `prop.`") && e.message.contains("?stop_first:"),
        "{}",
        e.message
    );
    let e = parse_err("?!prop.stop_first: M5", Handler::Open);
    assert!(
        e.message.contains("drop `prop.`") && e.message.contains("?!stop_first:"),
        "{}",
        e.message
    );

    // Negated condition errors report `?!` accurately
    assert!(parse_err("?!stop:", Handler::Command)
        .message
        .contains("nothing to write after ?!stop:"));
    assert!(parse_err("?!park_z: M5", Handler::Open)
        .message
        .contains("?!park_z needs a true/false property"));
    assert!(parse_err("?!stop: M0", Handler::Open)
        .message
        .contains("the flag ?!stop is only set in on_command"));
    assert!(parse_err("?!nope: M5", Handler::Open)
        .message
        .contains("?!nope is not a property or a flag"));

    // Valid condition edge cases remain preserved (spaces around name, text starting with `?`)
    let t = parse_tpl("? stop_first : M5\n?!stop: ?other: M1", Handler::Command).unwrap();
    assert_eq!(t.lines.len(), 2);
    assert_eq!(t.lines[0].cond, Some((Cond::Prop(0), false)));
    assert_eq!(t.lines[0].parts, vec![Part::Lit("M5".into())]);
    assert_eq!(t.lines[1].cond, Some((Cond::Flag(Flag::Stop), true)));
    assert_eq!(t.lines[1].parts, vec![Part::Lit("?other: M1".into())]);
}

#[test]
fn unicode_in_templates_and_diagnostics() {
    use template::{Handler, Part, Word};

    // Valid Unicode in comments, inline comments, literals, and right before placeholders
    let t = parse_tpl(
        "(Fräser Ø6mm — 日本語)\nG0 {X} (Schälen Ø6 🔧)\nä{X}\n(Fräser (Ø6) — 工具)\n",
        Handler::Rapid,
    )
    .unwrap();
    assert_eq!(t.lines.len(), 4);
    assert!(t.lines[0].comment);
    assert_eq!(
        t.lines[0].parts,
        vec![Part::Lit("Fräser Ø6mm — 日本語".into())]
    );
    assert_eq!(
        t.lines[1].inline,
        Some((" ".into(), vec![Part::Lit("Schälen Ø6 🔧".into())]))
    );
    assert_eq!(
        t.lines[2].parts,
        vec![
            Part::Lit("ä".into()),
            Part::Word {
                w: Word::X,
                park: false,
                lead: "".into(),
            },
        ]
    );
    assert!(t.lines[3].comment);

    // Unicode inside malformed placeholders and invalid conditions (no UTF-8 slicing panic)
    for (src, h, has) in [
        ("{ä}", Handler::Rapid, "is not a variable"),
        ("{工具}", Handler::Rapid, "is not a variable"),
        ("{X:pä}", Handler::Close, "unknown variant :pä"),
        ("{tool.name|ä}", Handler::SectionTool, "unknown filter |ä"),
        ("{prop.ä}", Handler::Open, "no property `ä`"),
        ("{ ä }", Handler::Rapid, "whitespace is not allowed"),
        ("?fräsen: M0", Handler::Open, "not a property or a flag"),
        (
            "?!工具: M0",
            Handler::Open,
            "?!工具 is not a property or a flag",
        ),
        (
            "?fräsen && 工具: M0",
            Handler::Open,
            "no spaces or operators",
        ),
        (
            "G0 {X} (Fräser {工具})",
            Handler::Rapid,
            "is not a variable",
        ),
    ] {
        let e = parse_err(src, h);
        assert!(e.message.contains(has), "{src:?}: {}", e.message);
        assert_eq!(e.line, Some(10), "{src:?}: {e}");
    }

    // BOM is rejected with its line number
    let e = parse_err("\u{FEFF}?stop: M0", Handler::Command);
    assert_eq!(e.line, Some(10));
    assert!(e.message.contains("U+FEFF"), "{}", e.message);
    let e = parse_err("G0 {X}\n\u{FEFF}G0 {Y}", Handler::Rapid);
    assert_eq!(e.line, Some(11));
    assert!(e.message.contains("U+FEFF"), "{}", e.message);
}

#[test]
fn whitespace_handling_preserves_valid_templates() {
    use template::{Cond, Handler, Part, Word};

    // Leading/trailing spaces, tabs, and Unicode whitespace are trimmed; blank lines skipped
    let src = " \t \n\u{00A0}\u{3000}\n\t  ? stop_first :\t{G}\t{X}  {Y}\t(note)\t \n";
    let t = parse_tpl(src, Handler::Rapid).unwrap();
    assert_eq!(t.lines.len(), 1);
    let l = &t.lines[0];
    assert_eq!(l.cond, Some((Cond::Prop(0), false)));
    assert_eq!(
        l.parts,
        vec![
            Part::G { lead: "".into() },
            Part::Word {
                w: Word::X,
                park: false,
                lead: "\t".into(),
            },
            Part::Word {
                w: Word::Y,
                park: false,
                lead: "  ".into(),
            },
        ]
    );
    assert_eq!(
        l.inline,
        Some(("\t".into(), vec![Part::Lit("note".into())]))
    );

    // End-to-end rendering: omitted placeholder drops its preceding tabs/spaces
    let p = pkg("[templates]\non_rapid = \"\t{G}\t{X}  {Y} {Z} \"\n");
    let prog = Program {
        meta: Meta::default(),
        events: vec![rapid(Some(10.0), None, Some(5.0))],
    };
    assert_eq!(render_with(&p, &prog).lines, vec!["G0\tX10 Z5"]);
}

#[test]
fn unusual_line_endings_and_control_characters() {
    use template::Handler;

    // LF, CRLF, lone CR, mixed endings, and trailing endings all parse identically without stray \r
    let expected = parse_tpl("G0 {X}\nG0 {Y}\n", Handler::Rapid).unwrap();
    for src in [
        "G0 {X}\r\nG0 {Y}\r\n",
        "G0 {X}\rG0 {Y}\r",
        "G0 {X}\r\nG0 {Y}",
        "G0 {X}\rG0 {Y}",
        "G0 {X}\n\rG0 {Y}\r\n",
        "G0 {X}\r\r\nG0 {Y}\r",
    ] {
        let parsed = parse_tpl(src, Handler::Rapid).unwrap();
        assert_eq!(parsed, expected, "mismatch for {src:?}");
    }

    // Exact 1-based line numbers across LF, CRLF, lone CR, `\n\r`, and `\r\r\n`
    assert_eq!(parse_err("G0 {X}\r\n{Q}", Handler::Rapid).line, Some(11));
    assert_eq!(parse_err("G0 {X}\r{Q}", Handler::Rapid).line, Some(11));
    assert_eq!(
        parse_err("G0 {X}\r\n\r\n{Q}", Handler::Rapid).line,
        Some(12)
    );
    assert_eq!(parse_err("G0 {X}\n\r{Q}", Handler::Rapid).line, Some(12));
    assert_eq!(parse_err("G0 {X}\r\r\n{Q}", Handler::Rapid).line, Some(12));

    // Package::load with CRLF manifest preserves line numbers and renders identically to LF
    let crlf_manifest = "[post]\r\nformat_version = 1\r\nname = \"T\"\r\n[templates]\r\non_close = \"\"\"\r\nG0 {X:park}\r\nM30 {tool.number}\r\n\"\"\"\r\n";
    let e = Package::load("t.toml", crlf_manifest).unwrap_err();
    assert_eq!(e.line, Some(7), "{e}");
    assert!(e.message.contains("has no value here"), "{e}");

    let ok_crlf = "[post]\r\nformat_version = 1\r\nname = \"T\"\r\n[templates]\r\non_close = \"\"\"\r\nG0 {X:park} {Y:park}\r\nM30\r\n\"\"\"\r\n";
    let ok_lf = ok_crlf.replace("\r\n", "\n");
    let p_crlf = Package::load("t.toml", ok_crlf).unwrap();
    let p_lf = Package::load("t.toml", &ok_lf).unwrap();
    assert_eq!(
        render_with(&p_crlf, &test_program(p_crlf.caps())).lines,
        render_with(&p_lf, &test_program(p_lf.caps())).lines
    );

    // Unicode line separators (NEL, LS, PS) are rejected mid-line and at end-of-line
    for (ch, code) in [
        ('\u{0085}', "U+0085"),
        ('\u{2028}', "U+2028"),
        ('\u{2029}', "U+2029"),
    ] {
        for src in [format!("G0 {{X}}{ch}G0 {{Y}}"), format!("G0 {{X}}{ch}")] {
            let e = parse_err(&src, Handler::Rapid);
            assert_eq!(e.line, Some(10), "{src:?}: {e}");
            assert!(
                e.message.contains("unsupported Unicode line separator")
                    && e.message.contains(code),
                "{src:?}: {}",
                e.message
            );
        }
    }

    // Disallowed control characters are rejected with their code point, while `\t` is allowed
    for (ch, code) in [
        ('\0', "U+0000"),
        ('\x0B', "U+000B"),
        ('\x0C', "U+000C"),
        ('\x1B', "U+001B"),
        ('\x7F', "U+007F"),
    ] {
        let src = format!("G0 {{X}}\nG0 {ch}{{Y}}");
        let e = parse_err(&src, Handler::Rapid);
        assert_eq!(e.line, Some(11), "{src:?}: {e}");
        assert!(
            e.message.contains("unsupported control character") && e.message.contains(code),
            "{src:?}: {}",
            e.message
        );
    }
}
