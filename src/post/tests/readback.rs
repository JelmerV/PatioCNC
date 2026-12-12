//! Tool numbers by tool-change kind and the read-back description from the package.
use super::*;

#[test]
fn tool_numbers_default_by_the_tool_change_and_can_be_set() {
    assert_eq!(pkg("").caps.tool_numbers, ToolNumbers::FirstUse);
    assert_eq!(
        pkg("[caps]\ntool_change = \"manual\"").caps.tool_numbers,
        ToolNumbers::FirstUse
    );
    assert_eq!(
        pkg("[caps]\ntool_change = \"atc\"").caps.tool_numbers,
        ToolNumbers::Required
    );
    assert_eq!(
        pkg("[caps]\ntool_change = \"atc\"\ntool_numbers = \"first_use\"")
            .caps
            .tool_numbers,
        ToolNumbers::FirstUse
    );
    assert_eq!(
        pkg("[caps]\ntool_numbers = \"required\"").caps.tool_numbers,
        ToolNumbers::Required
    );
    let e = load_err("[caps]\ntool_numbers = \"rack\"");
    assert_eq!(e.line, Some(5), "{e}");
    assert!(
        e.message.contains("first_use") && e.message.contains("required"),
        "{e}"
    );
    assert_eq!(
        builtin(Dialect::Mach).caps().tool_numbers,
        ToolNumbers::FirstUse
    );
}

#[test]
fn the_read_back_description_comes_from_the_package() {
    use crate::verify::{Comments, Dwell, ReadBack};
    // the built-ins: what verify read before it had a description
    let rb = builtin(Dialect::Grbl).read_back(Units::Metric);
    assert_eq!(rb, ReadBack::default());
    // (Mach3 / LinuxCNC is a tool-changer post: its M6 leaves the tool clear)
    assert_eq!(
        builtin(Dialect::Mach).read_back(Units::Imperial),
        ReadBack {
            decimals: [Some(4); 3],
            ij_decimals: Some(4),
            m6_clears: true,
            ..ReadBack::default()
        }
    );
    assert_eq!(
        builtin(Dialect::Marlin).read_back(Units::Metric),
        ReadBack {
            comments: Comments::Semicolon,
            dwell: Dwell::Milliseconds,
            ..ReadBack::default()
        }
    );
    // a TX-35-style package: modal G1, no comments, no dwell, 3 padded decimals in mm (and in inches: not a length format)
    let tx = pkg("[caps]\ncomments = \"none\"\ndwell = \"none\"\n[format]\nxyz = { decimals = 3, trim = false }\nfine = { decimals = 4 }\n[words]\nX = { format = \"xyz\", modal = true }\nY = { format = \"xyz\", modal = true }\nZ = { format = \"xyz\", modal = true }\nI = { format = \"fine\" }\nJ = { format = \"xyz\" }\n[modal]\nmotion = { codes = [\"G0\", \"G1\", \"G2\", \"G3\"], always = [\"G0\", \"G2\", \"G3\"] }");
    let want = ReadBack {
        comments: Comments::None,
        motion_always: false,
        dwell: Dwell::None,
        decimals: [Some(3); 3],
        ij_decimals: Some(3),
        ..ReadBack::default()
    };
    assert_eq!(tx.read_back(Units::Metric), want);
    assert_eq!(tx.read_back(Units::Imperial), want);
}
