//! Core facade over [`patio_verify::verify`], binding PatioCNC's active UI language (`crate::i18n`)
//! to the independent G-code reader without sharing any code with `toolpath` or `post`.
pub use patio_verify::text::{English, Translator, ENGLISH};
pub use patio_verify::verify::{
    hazards_with, read_until_with, read_with, trace_with, AtcCheck, AtcExpect, Comments, Dwell,
    Fact, Failure, Hazard, HazardKind, Motion, ReadBack, TextMove, Trace,
};

pub(crate) struct CoreI18n;

impl Translator for CoreI18n {
    fn tr(&self, s: &'static str) -> &'static str {
        crate::i18n::tr(s)
    }
    fn tr_f(&self, s: &'static str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
        crate::i18n::tr_f(s, args)
    }
    fn tr_n(&self, n: u64, one: &'static str, other: &'static str) -> String {
        crate::i18n::tr_n(n, one, other)
    }
}

pub(crate) static CORE_I18N: CoreI18n = CoreI18n;

/// [`AtcCheck::new`] with the failure texts in the app's language (`AtcCheck::new` itself, in `patio-verify`, words them in
/// English).
pub fn atc_check(exp: AtcExpect) -> AtcCheck<'static> {
    AtcCheck::new_with(exp, &CORE_I18N)
}

/// Read the program. `lines` are the lines of the finished G-code, as written to the file.
pub fn trace(lines: &[String]) -> Trace {
    trace_with(lines, &CORE_I18N)
}

/// Read the program written by a post described by `rb`, and tell `sink` what each line does ([`Fact`]).
pub fn read(lines: &[String], rb: &ReadBack, sink: &mut dyn FnMut(&Fact)) -> Trace {
    read_with(lines, rb, sink, &CORE_I18N)
}

/// [`read`] that gives up when `stop` says so (the caller's cancellation, asked every few thousand lines): `None` then, and
/// `sink` has seen only the lines before.
pub fn read_until(
    lines: &[String],
    rb: &ReadBack,
    sink: &mut dyn FnMut(&Fact),
    stop: &dyn Fn() -> bool,
) -> Option<Trace> {
    read_until_with(lines, rb, sink, stop, &CORE_I18N)
}

/// The problems of a program, as warnings for the Notes tab.
pub fn hazards(lines: &[String]) -> Vec<String> {
    hazards_with(lines, &CORE_I18N)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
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

    /// The app-language constructors word failures through the app's translator (English in the tests: same text as
    /// the crate's own English, but through `CORE_I18N`).
    #[test]
    fn the_app_language_tool_changer_check_matches_the_english_one_in_english() {
        let text = l("G21 G90\nT5 M6\nG0 Z5\nM30");
        let exp = || AtcExpect {
            stop_before_change: Some(true),
            length_offset: true,
            tools: vec![(5, 5)],
        };
        let run = |mut c: AtcCheck<'static>| {
            read(&text, &ReadBack::default(), &mut |f| c.fact(f));
            c.finish().unwrap_err().text
        };
        assert_eq!(run(atc_check(exp())), run(AtcCheck::new(exp())));
    }
}
