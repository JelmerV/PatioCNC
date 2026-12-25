//! The shipped TX-35 manifest.
use super::*;

#[test]
fn shipped_tx35_manifest_has_expected_settings() {
    let src = include_str!("../../../examples/machines/tx35/post.toml");
    let p =
        Package::load("examples/machines/tx35/post.toml", src).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        (p.name(), p.extension(), p.line_ending()),
        ("TX-35 ATC", "nc", LineEnding::Crlf)
    );
    let c = p.caps();
    assert_eq!(
        (
            c.arcs,
            c.tool_change,
            c.tool_numbers,
            c.length_offset,
            c.spindle,
            c.dwell,
            c.comments
        ),
        (
            ArcSupport::Xy,
            ToolChangeMode::Atc,
            ToolNumbers::Required,
            true,
            SpindleCtl::Controlled,
            DwellUnit::None,
            CommentStyle::None
        )
    );
    assert_eq!(
        p.properties()
            .iter()
            .map(|p| (p.key.as_str(), p.default.clone()))
            .collect::<Vec<_>>(),
        vec![
            ("arcs", PropValue::Bool(true)),
            ("end_code", PropValue::Text(String::new())),
            ("park_z", PropValue::Number(29.52)),
            ("preselect_next_tool", PropValue::Bool(false)),
            ("start_code", PropValue::Text(String::new())),
            ("start_feed", PropValue::Number(5000.0)),
            ("stop_spindle_before_tool_change", PropValue::Bool(true))
        ]
    );
    let t = render_with(&p, &test_program(c)).lines;
    // the VCarve header, then the first tool with no lift before it (no work Z before G43) and no M5 (the spindle has not run)
    assert_eq!(
        &t[..9],
        &[
            "G0 G28 G91 F5000",
            "G54",
            "G17 G80 G49 G0 G40 G90",
            "G53 G0 Z0",
            "G21",
            "M06T1",
            "G43H1",
            "S18000M03",
            "G0X10.000Y-2.500"
        ]
    );
    assert_eq!(t[9], "G0Z5.000", "Z alone after X and Y");
    // the tool change: one M5 (the program's SpindleOff), one spindle start, X and Y, then Z alone
    let i = t.iter().position(|l| l == "M06T2").unwrap();
    assert_eq!(
        &t[i - 1..i + 5],
        &[
            "M5",
            "M06T2",
            "G43H2",
            "S12000M03",
            "G0X40.000Y20.000",
            "G0Z5.000"
        ]
    );
    // padded numbers, modal G1 and F, no comments, no dwell
    for l in [
        "G1Z-1.000F250.0",
        "X20.000F800.0",
        "X30.000Y10.000",
        "G3X20.000Y20.000I-10.000J0.000",
        "G0X0.000Y0.000",
        "M30",
    ] {
        assert!(t.contains(&l.to_string()), "{l} in {t:#?}");
    }
    assert_eq!(
        t.iter().filter(|l| l.ends_with("M03")).count(),
        2,
        "one spindle start per tool"
    );
    assert!(
        t.iter().all(|l| !l.contains('(') && !l.starts_with("G4 ")),
        "{t:#?}"
    );
}
