//! Independent read-side G-code summary: extracts plain facts from finished G-code lines without
//! depending on `ProjectData`, `toolpath`, `post`, or `i18n`.
//!
//! `patiocnc-core::summary` formats these facts into translated rows and optional file headers.

/// The words of a program line: letter (upper case), the word as written ("X-1.5") and its value, with or without spaces between
/// them, leaving out comments (`(…)`, `; …`) and the message of a stop (`M0 message`).
fn words(line: &str) -> Vec<(char, &str, f64)> {
    let code = match line.find("M0 ") {
        Some(i) => &line[..i + 2],
        None => line,
    };
    let b = code.as_bytes();
    let (mut out, mut i, mut depth) = (Vec::new(), 0, 0u32);
    while i < b.len() {
        match b[i] {
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b';' if depth == 0 => break,
            c if depth == 0 && c.is_ascii_alphabetic() => {
                let mut j = i + 1;
                while j < b.len() && (b[j].is_ascii_digit() || matches!(b[j], b'+' | b'-' | b'.')) {
                    j += 1;
                }
                if let Ok(v) = code[i + 1..j].parse::<f64>() {
                    out.push(((c as char).to_ascii_uppercase(), &code[i..j], v));
                }
                i = j.max(i + 1);
            }
            _ => i += 1,
        }
    }
    out
}

/// One program line as read: its words and, for a line that moves in work coordinates, its motion (0 rapid, 1 cut, 2 and 3 arcs; a
/// line of axis words without a G continues the last motion).
struct Read<'a> {
    w: Vec<(char, &'a str, f64)>,
    motion: Option<u8>,
}

impl Read<'_> {
    /// The value of the first word with this letter.
    fn get(&self, letter: char) -> Option<f64> {
        self.w.iter().find(|x| x.0 == letter).map(|x| x.2)
    }
    /// The line has this word ("M3" as `M3` or `M03`).
    fn has(&self, letter: char, v: f64) -> bool {
        self.w.iter().any(|x| x.0 == letter && x.2 == v)
    }
    /// A rapid or straight cut (not an arc).
    fn is_move(&self) -> bool {
        matches!(self.motion, Some(0 | 1))
    }
    fn is_rapid(&self) -> bool {
        self.motion == Some(0)
    }
    /// Its axis words as written, with a space between them ("X78.413 Y21.588").
    fn xyz(&self) -> String {
        self.w
            .iter()
            .filter(|x| matches!(x.0, 'X' | 'Y' | 'Z'))
            .map(|x| x.1)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Lines read between two looks at the caller's `stop` (well under a millisecond of reading).
const STOP_EVERY: usize = 1024;

/// Every line, read with the motion carried from line to line; `None` when `stop` says so (asked every [`STOP_EVERY`] lines).
fn read<'a>(lines: &'a [String], stop: &dyn Fn() -> bool) -> Option<Vec<Read<'a>>> {
    let mut mode: Option<u8> = None;
    lines
        .iter()
        .enumerate()
        .map(|(n, l)| {
            if n % STOP_EVERY == 0 && stop() {
                return None;
            }
            let w = words(l);
            for x in &w {
                if x.0 == 'G' && (0.0..=3.0).contains(&x.2) && x.2.fract() == 0.0 {
                    mode = Some(x.2 as u8);
                }
            }
            let axes = w.iter().any(|x| matches!(x.0, 'X' | 'Y' | 'Z'));
            // machine coordinates and moves home are not work moves
            let other = w
                .iter()
                .any(|x| x.0 == 'G' && (x.2 == 53.0 || x.2 == 28.0 || x.2 == 30.0));
            let motion = if axes && !other { mode } else { None };
            Some(Read { w, motion })
        })
        .collect()
}

pub fn strip_number(l: &str) -> &str {
    let b = l.as_bytes();
    if b.first() == Some(&b'N') {
        let digits = b[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && b.get(1 + digits) == Some(&b' ') {
            return &l[digits + 2..];
        }
    }
    l
}

/// Where the text of the stock comment ("Stock 200 x 150 x 12 mm; XY0 = ...", or "Plug piece ..." once `pieces` has named a plug's
/// file) starts in a program line, in either comment style a post writes: `(Stock ...)` or `; Stock ...` (Marlin), numbered or not.
/// `None` for any other line.
pub fn stock_comment_at(line: &str) -> Option<usize> {
    let body = strip_number(line);
    let rest = body
        .strip_prefix('(')
        .or_else(|| body.strip_prefix(';').map(str::trim_start))?;
    (rest.starts_with("Stock ") || rest.starts_with("Plug piece ")).then(|| line.len() - rest.len())
}

/// The message of a stop line (`M0 ; msg`, `M0 (msg)`, or `M0 msg`), read independently of `post`.
pub fn stop_message(line: &str) -> Option<&str> {
    let line = line.trim_end();
    if let Some(m) = line.strip_prefix("M0 ; ") {
        return Some(m);
    }
    if let Some(m) = line.strip_prefix("M0 (") {
        return Some(m.strip_suffix(')').unwrap_or(m));
    }
    line.strip_prefix("M0 ").filter(|m| !m.is_empty())
}

/// The tool a stop's message asks for, with or without the spindle to stop first (one the operator runs).
fn tool_change(m: &str) -> Option<&str> {
    m.strip_prefix("Change tool to ")
        .or_else(|| m.strip_prefix("Stop the spindle and change tool to "))
}

/// "2 min 8 s", "45 s", "1 h 05 min".
pub fn duration(min: f64) -> String {
    let s = (min * 60.0).round().max(0.0) as u64;
    if s >= 3600 {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{} s", s)
    }
}

/// Spindle start read from the G-code text.
#[derive(Debug, Clone, PartialEq)]
pub struct SpindleStart {
    pub rpm: Option<String>,
    pub wait_p: Option<f64>,
}

/// A tool change read from ATC G-code with `G43 H#` length offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RackedTool {
    pub number: i64,
    pub offset: Option<i64>,
    pub rpm: Option<String>,
    pub name: String,
}

/// Pure read-side facts extracted independently from the finished G-code text (and optional tool-change names from `Program`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextSummary {
    pub zero_comment: Option<String>,
    pub selects_wcs: bool,
    pub first_xy: Option<String>,
    pub lifted_before_first_xy: bool,
    pub spindle_start: Option<SpindleStart>,
    pub spindle_by_hand: bool,
    pub plotter: bool,
    pub stop_tool_changes: Vec<String>,
    pub m6_changes: usize,
    pub racked: Vec<RackedTool>,
    /// Operator pauses (other than tool-change stops): `Some(msg)` for named stops, `None` for bare `M0`.
    pub pauses: Vec<Option<String>>,
    pub deepest_cut_z: Option<f64>,
    pub end_lift_z: Option<f64>,
    pub end_spindle_stop: bool,
    pub end_park_xy: Option<String>,
}

/// The tools of a program for a tool changer that writes length offsets, as its text loads them: for every `M6` followed by a `G43`,
/// the tool number (`T`), its `H` and the speed of the spindle start that follows, before the next move; the name from the program's
/// tool changes when the numbers agree. Empty when the text writes no `G43` (every built-in post).
fn racked_tools(r: &[Read], program: &crate::program::Program) -> Vec<RackedTool> {
    if !r.iter().any(|x| x.has('G', 43.0)) {
        return vec![];
    }
    let names: Vec<(u16, &str)> = program
        .events
        .iter()
        .filter_map(|e| match e {
            crate::program::Event::ToolChange { tool } => Some((tool.number, tool.name.as_str())),
            _ => None,
        })
        .collect();
    let mut t: Option<f64> = None;
    let mut found = Vec::new();
    for (i, x) in r.iter().enumerate() {
        if let Some(v) = x.get('T') {
            t = Some(v);
        }
        if !x.has('M', 6.0) {
            continue;
        }
        let Some(number) = t else { continue };
        let after = r[i + 1..]
            .iter()
            .take_while(|y| y.motion.is_none() && !y.has('M', 6.0));
        let (mut h, mut s) = (None, None);
        for y in after {
            if y.has('G', 43.0) {
                h = h.or(y.get('H').map(|v| v as i64));
            }
            if y.has('M', 3.0) {
                s = s.or(y.get('S').map(|v| format!("{}", v as i64)));
            }
        }
        let name = names
            .get(found.len())
            .filter(|n| n.0 as f64 == number)
            .map_or(String::new(), |n| n.1.to_string());
        found.push(RackedTool {
            number: number as i64,
            offset: h,
            rpm: s,
            name,
        });
    }
    found
}

/// Independently inspects the finished G-code lines and returns plain read-side facts (`None` when cancelled by `stop`).
pub fn inspect_text_until(
    lines: &[String],
    program: &crate::program::Program,
    wcs: &str,
    stop: &dyn Fn() -> bool,
) -> Option<TextSummary> {
    let plain: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(n, x)| {
            if n % STOP_EVERY == 0 && stop() {
                return None;
            }
            Some(strip_number(x).to_string())
        })
        .collect::<Option<_>>()?;
    let l = &plain;
    let r = read(l, stop)?;

    let zero_comment = l
        .iter()
        .find_map(|x| stock_comment_at(x).map(|i| x[i..].trim_end().trim_end_matches(')')))
        .and_then(|h| h.split_once("; ").map(|(_, z)| z.to_string()));
    let selects_wcs = l
        .iter()
        .any(|x| !x.starts_with(['(', ';']) && x.split_whitespace().any(|w| w == wcs));

    let first_xy_idx = r
        .iter()
        .position(|x| x.is_move() && (x.get('X').is_some() || x.get('Y').is_some()));
    let lifted_before_first_xy = first_xy_idx.is_some_and(|i| {
        r[..i]
            .iter()
            .any(|x| (x.is_rapid() || x.has('G', 53.0)) && x.get('Z').is_some())
    });
    let first_xy = first_xy_idx.map(|i| r[i].xyz());

    let spindle_start = r
        .iter()
        .position(|x| x.has('M', 3.0))
        .map(|i| SpindleStart {
            rpm: r[i].get('S').map(|v| format!("{}", v as i64)),
            wait_p: r
                .get(i + 1)
                .filter(|x| x.has('G', 4.0))
                .and_then(|x| x.get('P')),
        });

    if stop() {
        return None;
    }
    let spindle_by_hand = l.iter().any(|x| x.contains("Spindle: by hand"));
    let plotter = l.iter().any(|x| x.starts_with("(Pen:")) && !r.iter().any(|x| x.has('M', 3.0));

    if stop() {
        return None;
    }
    let stop_tool_changes: Vec<String> = l
        .iter()
        .filter_map(|x| stop_message(x))
        .filter_map(tool_change)
        .map(|m| {
            m.rsplit_once(", then touch off")
                .map_or(m, |(t, _)| t)
                .to_string()
        })
        .collect();
    let m6_changes = r
        .iter()
        .filter(|x| x.has('M', 6.0))
        .count()
        .saturating_sub(1);
    let racked = racked_tools(&r, program);

    if stop() {
        return None;
    }
    let mut pauses: Vec<Option<String>> = l
        .iter()
        .filter_map(|x| stop_message(x))
        .filter(|m| tool_change(m).is_none())
        .map(|m| Some(m.to_string()))
        .collect();
    for _ in l
        .iter()
        .zip(&r)
        .filter(|(x, rd)| rd.has('M', 0.0) && stop_message(x).is_none())
    {
        pauses.push(None);
    }

    if stop() {
        return None;
    }
    let deepest = r
        .iter()
        .filter(|x| x.motion == Some(1))
        .filter_map(|x| x.get('Z'))
        .fold(f64::MAX, f64::min);
    let deepest_cut_z = (deepest < f64::MAX).then_some(deepest);

    let tail = &r[r.len().saturating_sub(6)..];
    let end_lift_z = tail
        .iter()
        .rev()
        .filter(|x| x.is_rapid())
        .find_map(|x| x.get('Z'));
    let end_spindle_stop = tail.iter().any(|x| x.has('M', 5.0));
    let end_park_xy = tail
        .iter()
        .rev()
        .find(|x| x.is_rapid() && x.get('X').is_some())
        .map(Read::xyz);

    Some(TextSummary {
        zero_comment,
        selects_wcs,
        first_xy,
        lifted_before_first_xy,
        spindle_start,
        spindle_by_hand,
        plotter,
        stop_tool_changes,
        m6_changes,
        racked,
        pauses,
        deepest_cut_z,
        end_lift_z,
        end_spindle_stop,
        end_park_xy,
    })
}

/// Independently inspects the finished G-code lines and returns plain read-side facts.
pub fn inspect_text(lines: &[String], program: &crate::program::Program, wcs: &str) -> TextSummary {
    inspect_text_until(lines, program, wcs, &|| false).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(0.5), "30 s");
        assert_eq!(duration(2.0 + 8.0 / 60.0), "2 min 8 s");
        assert_eq!(duration(65.0), "1 h 05 min");
    }

    #[test]
    fn stop_messages_and_stock_comments_are_read_independently() {
        assert_eq!(stop_message("M0 ; Flip"), Some("Flip"));
        assert_eq!(stop_message("M0 (Flip)"), Some("Flip"));
        assert_eq!(stop_message("M0 Flip  "), Some("Flip"));
        assert_eq!(stop_message("M0"), None);
        assert!(stock_comment_at("(Stock 100 x 50 x 12 mm; XY0 = ll)").is_some());
        assert!(stock_comment_at("N10 ; Stock 100 x 50 x 12 mm; XY0 = ll").is_some());
        assert!(stock_comment_at("G0 X0 Y0").is_none());
    }

    #[test]
    fn inspect_text_reads_lift_spindle_pauses_deepest_z_and_end() {
        let lines: Vec<String> = [
            "N10 (Stock 200 x 100 x 12 mm; XY0 = lower-left)",
            "N20 G21 G90 G54",
            "N30 G0 Z5",
            "N40 M3 S12000",
            "N50 G4 P2",
            "N60 G0 X10 Y20",
            "N70 G1 Z-3 F300",
            "N80 M0 ; Flip the stock",
            "N90 G0 Z5",
            "N100 M5",
            "N110 G0 X0 Y0",
            "N120 M30",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let ts = inspect_text(&lines, &crate::program::Program::default(), "G54");
        assert_eq!(ts.zero_comment.as_deref(), Some("XY0 = lower-left"));
        assert!(ts.selects_wcs);
        assert!(ts.lifted_before_first_xy);
        assert_eq!(ts.first_xy.as_deref(), Some("X10 Y20"));
        assert_eq!(
            ts.spindle_start,
            Some(SpindleStart {
                rpm: Some("12000".into()),
                wait_p: Some(2.0),
            })
        );
        assert_eq!(ts.pauses, vec![Some("Flip the stock".into())]);
        assert_eq!(ts.deepest_cut_z, Some(-3.0));
        assert_eq!(ts.end_lift_z, Some(5.0));
        assert!(ts.end_spindle_stop);
        assert_eq!(ts.end_park_xy.as_deref(), Some("X0 Y0"));
    }
}
