//! The text pieces of the post engine: number formats, the comment styles and the text filters. Each is a general option of a
//! package, never a dialect: a built-in uses them the way any package can.
use super::CommentStyle;
use crate::toolpath::to_fixed;
use std::fmt::Write;

/// How a number is written (`[format]` of a package).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Format {
    /// Decimals in mm output; `None`: not rounded, written in its shortest form.
    pub decimals: Option<u32>,
    /// Decimals in inch output (the built-ins write inches); `None`: as `decimals`.
    pub inch_decimals: Option<u32>,
    /// Trailing zeros dropped (`1.5`, `0`) or kept (`1.500`, `0.000`).
    pub trim: bool,
    /// A length (or a length per minute): divided by 25.4 in inch output, before it is rounded.
    pub length: bool,
}

impl Format {
    /// The decimals for these units.
    pub fn decimals(&self, inch: bool) -> Option<u32> {
        if inch {
            self.inch_decimals.or(self.decimals)
        } else {
            self.decimals
        }
    }

    /// `v` in the output units and rounded, as the text will read back: what the arc fitter sees.
    pub fn value(&self, v: f64, inch: bool, k: f64) -> f64 {
        let v = if self.length { v / k } else { v };
        match self.decimals(inch) {
            Some(d) => to_fixed(v, d as usize),
            None => v,
        }
    }

    /// Writes `v` (in mm, or already in the output units when `in_units`). In this order (the golden files depend on it): the
    /// mm value divided by the units factor, rounded with `to_fixed` (JavaScript's ties), then written.
    pub fn write(&self, out: &mut String, v: f64, inch: bool, k: f64, in_units: bool) {
        let v = if self.length && !in_units { v / k } else { v };
        match self.decimals(inch) {
            None => push_num(out, v),
            Some(d) if self.trim => push_num(out, to_fixed(v, d as usize)),
            Some(d) => {
                // the digits of `to_fixed`'s whole number of 10^-d units are what `{:.d}` writes for its value (below 2^50 units the
                // value is far nearer to them than half a unit); written straight from them, without formatting a float twice
                if let Some(n) =
                    crate::toolpath::fixed_units(v, d as usize).filter(|n| *n < 1 << 50)
                {
                    push_units(out, v < 0.0 && n != 0, n, d as usize);
                    return;
                }
                let r = to_fixed(v, d as usize);
                let _ = write!(out, "{:.*}", d as usize, if r == 0.0 { 0.0 } else { r });
            }
        }
    }
}

/// `n` units of `10^-d` with `d` decimals ("-12.340" for 12340 units, 3 places, negative).
fn push_units(out: &mut String, neg: bool, n: u128, d: usize) {
    if neg {
        out.push('-');
    }
    let p = 10u128.pow(d as u32);
    let _ = write!(out, "{}", n / p);
    if d > 0 {
        let _ = write!(out, ".{:0d$}", n % p, d = d);
    }
}

/// `toolpath::num` written into `out`: "0" for zero (also -0), else Rust's shortest form that reads back the same number.
pub fn push_num(out: &mut String, v: f64) {
    if v == 0.0 {
        out.push('0');
    } else {
        let _ = write!(out, "{}", v);
    }
}

/// The `comment` filter: text that is safe inside a comment. Plain ASCII without control characters, `(` and `)` as `-`, `″` and `"`
/// as `in` (Mach3 and some LinuxCNC setups choke on more), without `!` and `~` ([`is_live`]). What tool names in comments always were
/// (`toolpath::tool_label`).
pub fn comment_text(s: &str) -> String {
    s.replace(['″', '"'], "in")
        .replace(['(', ')'], "-")
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control() && !is_live(*c))
        .collect()
}

/// `!` and `~`: GRBL takes them out of the stream wherever they stand, comments included, and holds the feed or resumes at once.
fn is_live(c: char) -> bool {
    matches!(c, '!' | '~')
}

/// The `plain` filter: a message for a controller that reads everything after `M0` (Marlin). Plain ASCII without control characters,
/// no `;`, `(`, `)`, `!` or `~`, a space between a letter and a number that follows it (a reader would take "Z0" for a move), trimmed. A P or
/// an S before a number gets a `#` as well ("STEP #2"): Marlin skips the space and takes `P2` or `S2` after `M0` as the time to wait,
/// and then goes on by itself.
pub fn plain_text(s: &str) -> String {
    let mut t = String::with_capacity(s.len() + 4);
    let mut prev_alpha = false;
    // the last character that is no space
    let mut before = ' ';
    for c in s
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control() && !matches!(c, ';' | '(' | ')'))
        .filter(|c| !is_live(*c))
    {
        let number = c.is_ascii_digit() || matches!(c, '.' | '-');
        if prev_alpha && number {
            t.push(' ');
        }
        if (number || c == '+') && matches!(before, 'P' | 'p' | 'S' | 's') {
            t.push('#');
        }
        prev_alpha = c.is_ascii_alphabetic();
        if c != ' ' {
            before = c;
        }
        t.push(c);
    }
    t.trim().to_string()
}

/// A whole-line comment with `inner` inside its brackets, in a comment style: `(inner)`, `; inner` (trimmed) or nothing.
pub fn comment_line(style: CommentStyle, inner: &str) -> Option<String> {
    match style {
        CommentStyle::Paren => Some(format!("({inner})")),
        CommentStyle::Semicolon => Some(format!("; {}", inner.trim())),
        CommentStyle::None => None,
    }
}

/// A line of the machine's own start or end code in a comment style: a whole-line `(…)` is a comment (written as
/// [`comment_line`]); any other line stays as it is. Its comments lose `!` and `~` ([`is_live`]); outside a comment they are the
/// machine's own code.
pub fn machine_line(style: CommentStyle, line: &str) -> Option<String> {
    let (mut depth, mut rest) = (0u32, false);
    let line: String = line
        .chars()
        .filter(|&c| {
            match c {
                '(' if !rest => depth += 1,
                ')' if !rest => depth = depth.saturating_sub(1),
                ';' if depth == 0 => rest = true,
                _ => {}
            }
            !((depth > 0 || rest) && is_live(c))
        })
        .collect();
    let t = line.trim();
    match t.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        Some(inner) => comment_line(style, inner),
        None => Some(line),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(f: &Format, v: f64, inch: bool) -> String {
        let mut s = String::new();
        f.write(&mut s, v, inch, if inch { 25.4 } else { 1.0 }, false);
        s
    }

    /// Fixed decimals are written from the rounded whole number of units: the same text as formatting the rounded value, for
    /// positive and negative numbers, zero and almost zero, ties and every number of places.
    #[test]
    fn fixed_decimals_read_as_the_rounded_value_formatted() {
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut vals = vec![
            0.0,
            -0.0,
            -0.0004,
            0.0005,
            2.5,
            -2.5,
            1.0005,
            299.9995,
            -1234.56789,
            1e9 + 0.25,
            1e16,
        ];
        for _ in 0..30_000 {
            let mag = 10f64.powi((next() % 10) as i32 - 4);
            vals.push(((next() >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2.0 * mag);
            vals.push(((next() % 2_000_000) as f64 - 1_000_000.0) / 2000.0);
        }
        for d in 0..=6u32 {
            let f = Format {
                decimals: Some(d),
                inch_decimals: None,
                trim: false,
                length: true,
            };
            for &v in &vals {
                let r = to_fixed(v, d as usize);
                let want = format!("{:.*}", d as usize, if r == 0.0 { 0.0 } else { r });
                assert_eq!(w(&f, v, false), want, "{v:e} to {d} places");
            }
        }
    }

    #[test]
    fn numbers_trimmed_and_padded() {
        let xyz = Format {
            decimals: Some(3),
            inch_decimals: Some(4),
            trim: true,
            length: true,
        };
        assert_eq!(w(&xyz, 12.7, false), "12.7");
        assert_eq!(
            w(&xyz, 0.0004, false),
            "0",
            "rounds to nothing: 0, not -0 or 0.000"
        );
        assert_eq!(w(&xyz, -0.0004, false), "0");
        assert_eq!(
            w(&xyz, 1.0625, false),
            "1.063",
            "an exact tie goes up (JavaScript's toFixed), not to even"
        );
        assert_eq!(
            w(&xyz, 5.0, true),
            "0.1969",
            "inches: divided by 25.4, then 4 decimals"
        );
        assert_eq!(w(&xyz, 12.7, true), "0.5");
        let tx = Format {
            decimals: Some(3),
            inch_decimals: None,
            trim: false,
            length: true,
        };
        assert_eq!(w(&tx, 74.2324, false), "74.232");
        assert_eq!(w(&tx, 14.28, false), "14.280");
        assert_eq!(w(&tx, -0.0001, false), "0.000", "no minus sign on zero");
        assert_eq!(w(&tx, 0.0, false), "0.000");
        assert_eq!(
            w(&tx, 25.4, true),
            "1.000",
            "inch_decimals falls back to decimals"
        );
        let feed = Format {
            decimals: Some(1),
            inch_decimals: Some(2),
            trim: false,
            length: true,
        };
        assert_eq!(w(&feed, 2500.0, false), "2500.0");
        assert_eq!(w(&feed, 800.0, true), "31.50");
        // not rounded: the shortest form, and no unit conversion without `length`
        let raw = Format {
            decimals: None,
            inch_decimals: None,
            trim: true,
            length: false,
        };
        assert_eq!(w(&raw, 18000.5, false), "18000.5");
        assert_eq!(w(&raw, 2.0, true), "2");
        assert_eq!(w(&raw, 0.13, false), "0.13");
        // already in the output units: not divided again
        let mut s = String::new();
        xyz.write(&mut s, 0.5, true, 25.4, true);
        assert_eq!(s, "0.5");
        assert_eq!(xyz.value(12.7, true, 25.4), 0.5);
        assert_eq!(xyz.value(1.23456, false, 1.0), 1.235);
    }

    #[test]
    fn the_filters() {
        assert_eq!(
            comment_text("1/8\u{2033} flat (end) mill"),
            "1/8in flat -end- mill"
        );
        assert_eq!(comment_text("6 mm \"bit\" é\t"), "6 mm inbitin ");
        // GRBL would hold the feed at a `!` and resume at a `~`
        assert_eq!(comment_text("New! 6 mm ~ long"), "New 6 mm  long");
        assert_eq!(plain_text("Flip it! ~"), "Flip it");
        assert_eq!(plain_text("Set Z0 (here); then go"), "Set Z 0 here then go");
        assert_eq!(plain_text("  move X-1.5 now  "), "move X -1.5 now");
        assert_eq!(plain_text(";;;"), "");
        assert_eq!(
            plain_text("Stop the spindle and change tool to 6 mm, then touch off Z0 and resume"),
            "Stop the spindle and change tool to 6 mm, then touch off Z 0 and resume"
        );
    }

    #[test]
    fn comment_styles() {
        assert_eq!(
            comment_line(CommentStyle::Paren, "Pass 1"),
            Some("(Pass 1)".into())
        );
        assert_eq!(
            comment_line(CommentStyle::Semicolon, " Tool: 6 mm "),
            Some("; Tool: 6 mm".into())
        );
        assert_eq!(comment_line(CommentStyle::None, "Pass 1"), None);
        assert_eq!(
            machine_line(CommentStyle::Semicolon, "(start: dust shoe)"),
            Some("; start: dust shoe".into())
        );
        assert_eq!(
            machine_line(CommentStyle::Semicolon, "M8"),
            Some("M8".into())
        );
        assert_eq!(
            machine_line(CommentStyle::Semicolon, "G0 X1 (not whole)"),
            Some("G0 X1 (not whole)".into())
        );
        assert_eq!(machine_line(CommentStyle::None, "(gone)"), None);
        assert_eq!(
            machine_line(CommentStyle::Paren, "(kept)"),
            Some("(kept)".into())
        );
        for (line, want) in [
            ("(Vacuum on!)", "(Vacuum on)"),
            ("(Vacuum (both) on!)", "(Vacuum (both) on)"),
            ("M8 (air! ~) M7 ; go!", "M8 (air ) M7 ; go"),
            ("M117 Hello!", "M117 Hello!"),
        ] {
            assert_eq!(
                machine_line(CommentStyle::Paren, line),
                Some(want.into()),
                "only in comments"
            );
        }
    }
}
