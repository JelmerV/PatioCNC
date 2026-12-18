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
