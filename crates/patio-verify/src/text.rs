//! Neutral text-formatting boundary so independent verification readers do not depend on `i18n` or locale files.

/// Translates user-facing messages produced by the independent reader.
/// [`English`] formats English templates directly without any locale table.
pub trait Translator: Sync {
    fn tr(&self, s: &'static str) -> &'static str {
        s
    }
    fn tr_f(&self, s: &'static str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
        fill(self.tr(s), args)
    }
    /// The default picks the English form and looks it up with [`Translator::tr`], like `tr_f`; a language with more plural
    /// forms overrides it.
    fn tr_n(&self, n: u64, one: &'static str, other: &'static str) -> String {
        fill(self.tr(if n == 1 { one } else { other }), &[("n", &n)])
    }
}

/// Plain English formatter (no locale table; used when running independent verification standalone).
#[derive(Debug, Clone, Copy, Default)]
pub struct English;

impl Translator for English {}

/// Shared [`English`] translator instance.
pub static ENGLISH: English = English;

fn fill(t: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = t.to_string();
    for (k, v) in args {
        out = out.replace(&format!("{{{k}}}"), &v.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_translator_formats_placeholders_and_plurals() {
        let plain = "hello";
        let fmt = "line {n}: {msg}";
        let one = "{n} item";
        let many = "{n} items";
        assert_eq!(ENGLISH.tr(plain), "hello");
        assert_eq!(
            ENGLISH.tr_f(fmt, &[("n", &4), ("msg", &"bad")]),
            "line 4: bad"
        );
        assert_eq!(ENGLISH.tr_n(1, one, many), "1 item");
        assert_eq!(ENGLISH.tr_n(3, one, many), "3 items");
    }
}
