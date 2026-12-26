//! Messages are made with their lengths in millimetres. Here the lengths in such a text are written in inches: "a cut 12.2 mm deep"
//! becomes "a cut 0.48 in deep", "300 × 200 × 60 mm" becomes "11.811 × 7.874 × 2.362 in", "800 mm/min" becomes "31.5 in/min". A text
//! without a length stays as it is.
use crate::toolpath::{num, to_fixed};
use crate::Units;

/// The numbers of the chain ending just before byte `end` (`12`, `300 × 200 × 60`, `1 to 8`, `42.2, 31.1`): (start, end) of each, last first.
fn chain_before(t: &str, end: usize) -> Vec<(usize, usize)> {
    let b = t.as_bytes();
    let mut out = Vec::new();
    let mut e = end;
    loop {
        while e > 0 && b[e - 1] == b' ' {
            e -= 1;
        }
        let mut s = e;
        while s > 0 && (b[s - 1].is_ascii_digit() || b[s - 1] == b'.') {
            s -= 1;
        }
        if s == e || !b[s].is_ascii_digit() && b[s] != b'.' {
            break;
        }
        if s > 0 && b[s - 1] == b'-' && (s == 1 || b[s - 2] == b' ' || b[s - 2] == b'(') {
            s -= 1;
        }
        out.push((s, e));
        // a connector to the number before: "×" (multi-byte) or " to " or " x "
        let head = &t[..s];
        let trimmed = head.trim_end_matches(' ');
        if let Some(h) = trimmed.strip_suffix('×') {
            e = h.len();
        } else if head.ends_with(" to ") {
            e = s - 4;
        } else if let Some(h) = trimmed.strip_suffix(" x") {
            e = h.len();
        } else if let (Some(h), true) = (head.strip_suffix(", "), t[s..e].contains('.')) {
            // a place, "at 42.2, 31.1 mm": both with a decimal, which the numbers of a list seldom have
            let first = h.rsplit(' ').next().unwrap_or_default();
            if !first.contains('.') || first.parse::<f64>().is_err() {
                break;
            }
            e = h.len();
        } else {
            break;
        }
    }
    out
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
        Units::Metric => text.to_string(),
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

/// `text` with every length in millimetres (and mm/min, mm²) in inches, each number as `write` writes it.
pub fn in_inches(text: &str, write: impl Fn(f64, Measure) -> String) -> String {
    if !text.contains("mm") {
        return text.to_string();
    }
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut from = 0;
    while let Some(p) = text[from..].find("mm") {
        let at = from + p;
        from = at + 2;
        let bytes = text.as_bytes();
        // "mm" is the unit when it follows a number and does not start a longer word
        if at > 0 && bytes[at - 1].is_ascii_alphabetic() {
            continue;
        }
        let rest = &text[at + 2..];
        let (tail, new_tail, what) = if rest.starts_with("/min") {
            (4, "in/min", Measure::Speed)
        } else if rest.starts_with('²') {
            ('²'.len_utf8(), "in²", Measure::Area)
        } else if rest.chars().next().is_some_and(|c| {
            c.is_alphabetic()
                || c == '/' && !rest.starts_with("/pass") && !rest.starts_with("/tooth")
        }) {
            continue;
        } else {
            (0, "in", Measure::Length)
        };
        let nums = chain_before(text, at);
        if nums.is_empty() {
            continue;
        }
        for &(s, e) in &nums {
            let Ok(v) = text[s..e].parse::<f64>() else {
                continue;
            };
            let inch = match what {
                Measure::Area => v / (25.4 * 25.4),
                _ => v / 25.4,
            };
            edits.push((s, e, write(inch, what)));
        }
        edits.push((at, at + 2 + tail, new_tail.to_string()));
        from = at + 2 + tail;
    }
    edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for (s, e, r) in edits {
        if s < pos {
            continue;
        }
        out.push_str(&text[pos..s]);
        out.push_str(&r);
        pos = e;
    }
    out.push_str(&text[pos..]);
    out
}

#[cfg(test)]
mod tests {
    use super::in_units;
    use crate::Units;

    #[test]
    fn lengths_in_messages_follow_the_units() {
        let l = |t: &str| in_units(t, Units::Imperial);
        for (mm, inches) in [
            ("an outside cut 12.2 mm deep", "an outside cut 0.48 in deep"),
            ("near 50.8, 25.4 mm any more", "near 2, 1 in any more"),
            ("tool 3, 25.4 mm flat", "tool 3, 1 in flat"),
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
        ] {
            assert_eq!(in_units(t, Units::Imperial), t);
        }
    }
}
