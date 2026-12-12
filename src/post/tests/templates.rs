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
