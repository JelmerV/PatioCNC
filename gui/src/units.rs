//! The lengths of a message in the unit the window shows, with its decimals or fractions of an inch (Preferences, Units). Which
//! numbers of a text are lengths is decided in core (`patiocnc_core::unit_text`).
use crate::widgets::{fmt_inch, inch_decimals};
use patiocnc_core::unit_text::{in_inches, Measure};

/// `text`, which is written in millimetres, in inches when the window shows `inches`. `frac`: a length that is a fraction of an inch
/// as one. `names`: the names of the project's cutters, which stay as they are.
pub fn localize(text: &str, names: &[String], inches: bool, frac: bool) -> String {
    if !inches {
        return text.to_string();
    }
    in_inches(text, names, |v, what| match what {
        Measure::Length => fmt_inch(v, inch_decimals(1), frac),
        Measure::Area => fmt_inch(v, 4, false),
        Measure::Speed => fmt_inch(v, 2, false),
    })
}

#[test]
fn messages_follow_the_units_of_the_window() {
    let text = "3.175 mm per pass, 250 mm/min, 645.16 mm²";
    assert_eq!(localize(text, &[], false, false), text);
    assert_eq!(
        localize(text, &[], true, false),
        "0.125 in per pass, 9.84 in/min, 1 in²"
    );
    assert_eq!(
        localize(text, &[], true, true),
        "1/8 in per pass, 9.84 in/min, 1 in²"
    );
}
