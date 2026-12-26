//! Messages are made with their lengths in millimetres. Here they are said in inches: "a cut 12.2 mm deep" becomes "a cut 0.48 in
//! deep", "30, 20 mm" becomes "1.181, 0.787 in", "800 mm/min" becomes "31.5 in/min".
//!
//! **A text says every one of its lengths in one unit, or it is left alone completely.** That rests on two things:
//!
//! - The words of the person (the name of a cutter, a shape or a file) are marked when they are put into a text
//!   ([`verbatim`], by `i18n` for the values in `i18n::OWN_WORDS`), so "6 mm flat end mill" stays as the tool table says it. The mark
//!   is a character without a width; every text said through here is without it ([`plain`]).
//! - What is left are the texts of the catalogue, whose lengths have a few forms. `tests/unit_text.rs` puts every one of them, in every
//!   language, through this module. A text with a number in no known form, with a length without its unit or with one that would become
//!   0 in stays in millimetres.
use crate::toolpath::{num, to_fixed};
use crate::Units;

/// Stands before an "mm" in the person's own words (U+2060, word joiner: no width, no break).
const MARK: char = '\u{2060}';

/// `words` of the person as they go into a text: an "mm" in them is no unit of the text.
pub fn verbatim(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut before = ' ';
    for (i, c) in words.char_indices() {
        let unit = c == 'm' && words[i + 1..].starts_with('m');
        if unit && (before.is_ascii_digit() || before == '-' || before.is_whitespace()) {
            out.push(MARK);
        }
        out.push(c);
        before = c;
    }
    out
}

/// A text without the marks of [`verbatim`]: for a file, a report or a script.
pub fn plain(text: &str) -> String {
    text.replace(MARK, "")
}

/// What a number in a text measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Length,
    Area,
    Speed,
}

/// `text` as it is said for a program in `units`: on the setup sheet and the command line.
pub fn in_units(text: &str, units: Units) -> String {
    match units {
        Units::Metric => plain(text),
        Units::Imperial => in_inches(text, |v, what| {
            let decimals = match what {
                Measure::Length => 3,
                Measure::Area => 4,
                Measure::Speed => 1,
            };
            num(to_fixed(v, decimals))
        }),
    }
}

/// `text` with every length in millimetres (and mm/min, mm²) in inches, each number as `write` writes it. When one of them cannot be
/// told, all stay in millimetres.
pub fn in_inches(text: &str, write: impl Fn(f64, Measure) -> String) -> String {
    let edits = edits(text, write).unwrap_or_default();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for (s, e, new) in edits {
        out.push_str(&text[pos..s]);
        out.push_str(&new);
        pos = e;
    }
    out.push_str(&text[pos..]);
    plain(&out)
}

/// A piece of the text (start, end) and what takes its place.
type Edit = (usize, usize, String);

/// What to change, from the front. `None` when a length cannot be told.
fn edits(text: &str, write: impl Fn(f64, Measure) -> String) -> Option<Vec<Edit>> {
    let mut edits: Vec<Edit> = vec![];
    for (at, _) in text.match_indices("mm") {
        let (head, rest) = (&text[..at], &text[at + 2..]);
        let before = head.chars().next_back();
        if before.is_some_and(|c| c.is_alphabetic() || c == MARK) {
            continue;
        }
        let (unit, new, what) = if rest.starts_with("/min") {
            ("mm/min", "in/min", Measure::Speed)
        } else if rest.starts_with('²') {
            ("mm²", "in²", Measure::Area)
        } else if rest.starts_with("/s") {
            return None;
        } else if rest.starts_with(char::is_alphanumeric) {
            continue;
        } else {
            ("mm", "in", Measure::Length)
        };
        // a unit without its number says it for numbers elsewhere in the text: "(stock coordinates in mm)"
        let mut nums = numbers_before(text, strip_gap(head).len())?;
        let end = at + unit.len();
        nums.extend(tool_value(text, end));
        for (s, e) in nums {
            let said = &text[s..e];
            let v = said.replace(',', ".").replace('−', "-").parse::<f64>();
            let v = match what {
                Measure::Area => v.ok()? / (25.4 * 25.4),
                _ => v.ok()? / 25.4,
            };
            let mut inch = write(v, what);
            if v != 0.0 && inch.trim_start_matches('-').parse() == Ok(0.0) {
                return None;
            }
            if said.contains(',') {
                inch = inch.replace('.', ",");
            }
            edits.push((s, e, inch));
        }
        edits.push((at, end, new.into()));
    }
    edits.sort_by_key(|e| e.0);
    let told = |at: usize| edits.iter().any(|(s, e, _)| (*s..*e).contains(&at));
    (edits.is_empty() || coordinates(text).all(told)).then_some(edits)
}

/// `head` up to the number of the unit that follows it: "3 mm", "3mm", "3-mm-Schaft".
fn strip_gap(head: &str) -> &str {
    let head = head.strip_suffix('-').unwrap_or(head);
    head.trim_end_matches([' ', '\u{a0}'])
}

/// Between two numbers that share the unit after the last: "30, 20 mm", "0.1 to 0.3 mm", "between 1 and 2 mm", "3 × 4 mm", "3 → 4 mm".
/// The words are those of every language.
const SIGNS: [&str; 6] = ["×", "→", "–", "-", ",", "x"];
const WORDS: [&str; 11] = [
    "to", "and", "bis", "und", "tot", "en", "à", "et", "a", "y", "e",
];

/// The numbers whose unit stands at `end`: (start, end) of each. `None` when there is none, or one in a form that is not known.
fn numbers_before(text: &str, end: usize) -> Option<Vec<(usize, usize)>> {
    let mut out = vec![number_before(text, end)?];
    loop {
        let head = &text[..out[out.len() - 1].0];
        let gap = head.trim_end();
        let word = WORDS.iter().find_map(|w| {
            let h = gap.strip_suffix(w)?;
            (gap.len() < head.len() && h.ends_with(' ')).then_some(h)
        });
        let sign = || SIGNS.iter().find_map(|s| gap.strip_suffix(s));
        let Some(h) = word.or_else(sign).map(str::trim_end) else {
            return Some(out);
        };
        if !h.ends_with(|c: char| c.is_ascii_digit()) {
            return Some(out);
        }
        out.push(number_before(text, h.len())?);
    }
}

/// The number that ends at `end`, with its minus sign.
fn number_before(text: &str, end: usize) -> Option<(usize, usize)> {
    let digits = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let start = text[..end].trim_end_matches(digits).len();
    let (whole, part) = match text[start..end].split_once(['.', ',']) {
        Some((whole, part)) => (whole, Some(part)),
        None => (&text[start..end], None),
    };
    let count = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    // "1,000" can be a thousand and one
    let thousands = text[start..end].contains(',')
        && part.is_some_and(|p| p.len() == 3)
        && !whole.trim_start_matches('0').is_empty();
    if !(count(whole) || whole.is_empty() && part.is_some()) || !part.is_none_or(count) || thousands
    {
        return None;
    }
    let head = &text[..start];
    let begins = |h: &str| h.is_empty() || h.ends_with([' ', '(', '\u{a0}', '\n']);
    if let Some(h) = head.strip_suffix(['-', '−']).filter(|h| begins(h)) {
        return Some((h.len(), end));
    }
    // part of something else: "1/1000", "$11", "T3"
    let own = begins(head)
        || head.ends_with([
            '+', '×', 'x', '→', '–', '-', 'Ø', '"', '“', '„', '«', '~', '=', '<', '>',
        ]);
    own.then_some((start, end))
}

/// "feed 500 mm/min (tool: 800)": the second number of the notes about a machine's limits, which has no unit of its own.
fn tool_value(text: &str, end: usize) -> Option<(usize, usize)> {
    let rest = text[end..].strip_prefix(" (tool: ")?;
    let len = rest.find(')')?;
    let start = text.len() - rest.len();
    number_before(text, start + len).filter(|(s, _)| *s == start)
}

/// Where the numbers of coordinates stand: "X 12", "Y3.5".
fn coordinates(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.match_indices(['X', 'Y', 'Z']).filter_map(|(i, _)| {
        let word = text[..i].ends_with(char::is_alphanumeric);
        let rest = text[i + 1..].trim_start_matches(' ');
        let number = rest
            .trim_start_matches('-')
            .starts_with(|c: char| c.is_ascii_digit());
        (!word && number).then(|| text.len() - rest.len())
    })
}

#[cfg(test)]
mod tests {
    use super::{in_units, plain};
    use crate::i18n::tr_f;
    use crate::Units;

    #[test]
    fn lengths_in_messages_follow_the_units() {
        let l = |t: &str| in_units(t, Units::Imperial);
        for (mm, inches) in [
            ("an outside cut 12.2 mm deep", "an outside cut 0.48 in deep"),
            ("near 50.8, 25.4 mm any more", "near 2, 1 in any more"),
            ("a clamp at 30, 20 mm.", "a clamp at 1.181, 0.787 in."),
            ("braucht 0,1 bis 0,3 mm", "braucht 0,004 bis 0,012 in"),
            ("de 0.1 a 0.3 mm", "de 0.004 a 0.012 in"),
            ("0.1 à 0.3 mm", "0.004 à 0.012 in"),
            ("5–10 mm, 2x3 mm", "0.197–0.394 in, 0.079x0.118 in"),
            ("diameter 6 mm → 8 mm", "diameter 0.236 in → 0.315 in"),
            ("feed 254 → 508 mm/min", "feed 10 → 20 in/min"),
            ("feed 508 mm/min (tool: 762)", "feed 20 in/min (tool: 30)"),
            ("Der 25.4-mm-Schaft", "Der 1-in-Schaft"),
            ("Ø6.35 mm (+0.40 mm)", "Ø0.25 in (+0.016 in)"),
            (
                "Work area 300 × 200 × 60 mm",
                "Work area 11.811 × 7.874 × 2.362 in",
            ),
            (
                "feed 800 mm/min, plunge 254 mm/min",
                "feed 31.5 in/min, plunge 10 in/min",
            ),
            ("1 to 8 mm", "0.039 to 0.315 in"),
            ("(-25.4 mm)", "(-1 in)"),
            (
                "Specks of 645.16 mm² are left out",
                "Specks of 1 in² are left out",
            ),
            ("3.175 mm per pass", "0.125 in per pass"),
        ] {
            assert_eq!(l(mm), inches);
            assert_eq!(in_units(mm, Units::Metric), mm);
        }
    }

    #[test]
    fn other_text_is_left_alone() {
        for t in [
            "The summary mentions nothing",
            "mm without a number",
            "a commit message",
            "0.5 in deep",
            "from (1, 2) to (3, 4), 5 mm deep (coordinates in mm)",
            "near X 30 Y 20 it stays 5 mm up",
            "G-code line 4 (G1 X30 Y20): 5 mm off",
            "a part of 1/1000 mm, or 5 mm",
            "1,234.5 mm or 5 mm",
            "1,000 mm or 5 mm",
            "within 0.01 mm of 5 mm",
            "9810 mm/s² and 5 mm",
        ] {
            assert_eq!(in_units(t, Units::Imperial), t);
        }
    }

    /// The person's own words keep their "mm", whatever they end in, and the mark in them is never said.
    #[test]
    fn a_name_with_a_length_stays_as_it_is() {
        for name in ["6 mm flat end mill", "Plate 6mm 2", "6-mm", "mm", "Hammer"] {
            let text = tr_f(
                "{op}: the {shank} mm shank of the {tool} would rub the walls ({ex} mm of material above its cutting length of {flute} mm).",
                &[("op", &name), ("shank", &8), ("tool", &name), ("ex", &5), ("flute", &12)],
            );
            let said = |shank, ex, flute| {
                format!("{name}: the {shank} shank of the {name} would rub the walls ({ex} of material above its cutting length of {flute}).")
            };
            let mm = said("8 mm", "5 mm", "12 mm");
            assert_eq!(in_units(&text, Units::Metric), mm);
            assert_eq!(plain(&text), mm);
            let inches = said("0.315 in", "0.197 in", "0.472 in");
            assert_eq!(in_units(&text, Units::Imperial), inches);
            // what becomes a name itself has no mark
            assert_eq!(
                tr_f("{name} (copy)", &[("name", &name)]),
                format!("{name} (copy)")
            );
        }
    }
}
