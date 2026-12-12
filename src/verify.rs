//! An independent check of the finished G-code. It reads the text of the program, line by line, the way a controller would, and knows
//! nothing about how the program was made: it keeps its own idea of the tool's position, the spindle and the feed, and reports what
//! would hurt (cutting with the spindle off, a feed move with no feed, a sideways move before the tool height is known, numbers that
//! are not numbers, a spindle left running). `trace` also measures the program (cutting length, deepest cut) so tests can compare it
//! with what the generator thinks it wrote.
//!
//! It reads absolute G-code with G0 to G3 (arcs by I and J), G20 / G21, G90 / G91, G53, G28, G43 H, G4 P, M3 / M4 / M5, M6 and T,
//! M2 / M30, S and F, with or without line numbers, comments and spaces between words (`G1X74.934Y70.699Z8.200`, `M06T11`), and
//! lines that continue the last motion without a G (`X76.242Y69.401`). Anything else on a line is passed over.
//!
//! What it knows of the post that wrote the text is a small description, [`ReadBack`], plain data that the post package fills in (its
//! comment style, whether I/J are incremental, line numbers, whether motion codes are written on every move, the dwell unit, the
//! decimals of the axes, which tool numbers are pens). It parses the text itself and shares no code with the generator or the post
//! engine (docs/architecture/cam.md), so a broken post cannot hide a wrong move behind the code that wrote it. [`read`] reports what it sees
//! as [`Fact`]s, line by line, for the motion cross-check (`crosscheck`) and the tool-changer checks ([`AtcCheck`]); one pass serves
//! all three.

use crate::i18n::{tr, tr_f};
/// Parse one G-code line's words (`X-1.5`, etc.) into `out`, reusing `stripped` when comments are present.
fn parse_words(line: &str, has_comment: bool, out: &mut Vec<(char, f64)>, stripped: &mut String) {
    out.clear();
    let clean: &str = if has_comment {
        stripped.clear();
        let mut depth = 0u32;
        for c in line.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ';' if depth == 0 => break,
                c if depth == 0 => stripped.push(c),
                _ => {}
            }
        }
        stripped.as_str()
    } else {
        line
    };
    let b = clean.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_digit() || matches!(b[j], b'+' | b'-' | b'.')) {
                j += 1;
            }
            if j > i + 1 {
                if let Ok(v) = clean[i + 1..j].parse::<f64>() {
                    out.push((b[i].to_ascii_uppercase() as char, v));
                }
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
}

/// How the post that wrote the text writes it: what [`read`] needs to know beyond plain G-code. Plain data, filled in by the post
/// package (`Post::read_back`); the default reads what every built-in writes.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadBack {
    /// The post's comment style. `(…)` and everything after `;` are read as comments in every style (controllers read both, and the
    /// GRBL built-ins write `M0 ; message` beside paren comments); with `None` the post writes no comments, so a pen is only known by
    /// its tool number (`pens`).
    pub comments: Comments,
    /// I and J are the arc centre from the arc's start (true for every post today), else absolute.
    pub ij_incremental: bool,
    /// The lines start with a line number (`N10`), which is read past.
    pub numbered: bool,
    /// The post writes the motion code (G0 G1 G2 G3) on every move. A move line without one then did not come from a move template
    /// the usual way, which the cross-check reports; otherwise a line of axis words continues the last motion, as on any controller.
    pub motion_always: bool,
    /// The unit of `G4 P` (for the dwell total).
    pub dwell: Dwell,
    /// Decimals of the X, Y and Z words in the output units (`None` = not rounded): the cross-check's tolerance.
    pub decimals: [Option<u32>; 3],
    /// Decimals of I and J in the output units.
    pub ij_decimals: Option<u32>,
    /// Tool numbers that are pens: after `M6` with one of these, moves with the spindle off are drawing, not cutting. (The built-ins
    /// also say so with a `(Pen: …)` comment, which needs a post that writes comments.)
    pub pens: Vec<u16>,
    /// `M6` is a tool change the controller makes (a tool changer), whose macro leaves the tool clear above the work at the changer's
    /// height: a sideways move after it is not a move "before the program has set the tool's height". (After a tool change on a
    /// machine with length offsets the work Z is only known again once the program writes one; it goes across first, then down.)
    pub m6_clears: bool,
}

impl Default for ReadBack {
    fn default() -> ReadBack {
        ReadBack {
            comments: Comments::Paren,
            ij_incremental: true,
            numbered: false,
            motion_always: true,
            dwell: Dwell::Seconds,
            decimals: [Some(3); 3],
            ij_decimals: Some(3),
            pens: vec![],
            m6_clears: false,
        }
    }
}

/// A post's comment style, as [`ReadBack`] gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comments {
    Paren,
    Semicolon,
    None,
}

/// The unit of `G4 P`, as [`ReadBack`] gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dwell {
    Seconds,
    Milliseconds,
    None,
}

/// The motion of a move line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Rapid,
    Feed,
    Cw,
    Ccw,
}

/// A move as the text says it, in mm and absolute work coordinates (`None`: not known from the text yet).
#[derive(Debug, Clone)]
pub struct TextMove<'a> {
    /// 1-based line number and the line as written.
    pub line: usize,
    pub text: &'a str,
    pub motion: Motion,
    pub from: [Option<f64>; 3],
    pub to: [Option<f64>; 3],
    /// The axes the line writes (bit 0 X, 1 Y, 2 Z).
    pub written: u8,
    /// An arc's centre (X, Y in mm).
    pub center: Option<[f64; 2]>,
    /// The line writes a motion code (G0 to G3) itself.
    pub coded: bool,
    /// The spindle runs, and the tool is a pen (drawing with the spindle off).
    pub spindle: bool,
    pub pen: bool,
}

/// What [`read`] reports, line by line. On one line, everything else comes before its move (a controller runs `M3`, `M6` and `G43`
/// before the motion of the same line).
#[derive(Debug, Clone)]
pub enum Fact<'a> {
    /// A `T` word; `text` is the line.
    Tool {
        line: usize,
        text: &'a str,
        number: f64,
    },
    /// `M6`: the tool changes to the one `T` selected.
    Change {
        line: usize,
        text: &'a str,
    },
    /// The spindle starts (`M3`, `M4`) or stops (`M5`, `M2`, `M30`); `text` is the line, `s` the speed in effect (the last `S`).
    Spindle {
        line: usize,
        text: &'a str,
        on: bool,
        s: Option<f64>,
    },
    /// The program stops for the operator (`M0`, `M1`).
    Pause {
        line: usize,
    },
    /// `G43`, with its `H` word.
    Offset {
        line: usize,
        text: &'a str,
        h: Option<f64>,
    },
    /// A line that moves in another frame (`G53` machine coordinates, `G28` home, a relative move): the axes it gives are not known
    /// any more.
    Lost {
        line: usize,
        axes: u8,
    },
    Move(TextMove<'a>),
}

/// What the program does, measured from its text.
#[derive(Debug, Default, Clone)]
pub struct Trace {
    /// Length of everything cut with G1, G2 and G3, in mm (a G1 counts in 3D, like the generator's own figure).
    pub cut_len_mm: f64,
    /// The lowest Z of any cutting move, in mm, as the program writes it (its own zero).
    pub deepest_cut_mm: Option<f64>,
    /// Number of cutting moves.
    pub cut_moves: usize,
    /// Seconds of `G4` dwells, in the post's unit (`ReadBack::dwell`).
    pub dwell_s: f64,
    /// Problems, each as a ready sentence starting with a warning sign.
    pub hazards: Vec<String>,
}

#[derive(Default)]
struct Found {
    first: usize,
    count: usize,
}

/// Read the program. `lines` are the lines of the finished G-code, as written to the file.
pub fn trace(lines: &[String]) -> Trace {
    read(lines, &ReadBack::default(), &mut |_| {})
}

/// Read the program written by a post described by `rb`, and tell `sink` what each line does ([`Fact`]).
pub fn read(lines: &[String], rb: &ReadBack, sink: &mut dyn FnMut(&Fact)) -> Trace {
    let mut t = Trace::default();
    // one entry per kind of problem: the first line it happens on and how many lines have it
    let mut found: Vec<(&'static str, Found)> = Vec::new();
    let mut flag = |kind: &'static str, line: usize| match found.iter_mut().find(|f| f.0 == kind) {
        Some(f) => f.1.count += 1,
        None => found.push((
            kind,
            Found {
                first: line,
                count: 1,
            },
        )),
    };

    let mut k = 1.0; // mm per unit
    let mut pos: [Option<f64>; 3] = [None; 3];
    let mut mode = 0u8; // 0..3 once a G word has set it
    let mut mode_set = false;
    let (mut spindle, mut spindle_s): (bool, Option<f64>) = (false, None);
    let mut feed: Option<f64> = None;
    let mut seen_sideways = false;
    // a tool changer's M6 leaves the tool clear above the work (`ReadBack::m6_clears`)
    let mut cleared = false;
    // a pen plotter draws with the spindle off: the program says so with a comment (or a pen's tool number), until the next M3
    let mut pen = false;
    let mut tool: Option<f64> = None;
    // relative moves (G91) are not followed: what they move is not known until the program is absolute again
    let mut relative = false;
    let ms = match rb.dwell {
        Dwell::Milliseconds => 0.001,
        _ => 1.0,
    };

    let mut w: Vec<(char, f64)> = Vec::with_capacity(16);
    let mut stripped = String::new();
    for (n, raw) in lines.iter().enumerate() {
        let line_no = n + 1;
        let text = raw.as_str();
        // (the text of a comment may say anything, so only the part before one is looked at)
        let comment_pos = text.as_bytes().iter().position(|&b| b == b'(' || b == b';');
        let code = match comment_pos {
            Some(i) => &text[..i],
            None => text,
        };
        if comment_pos.is_some() {
            if text.contains("(Pen:")
                || text.contains("; Pen:")
                || text.contains("Spindle: by hand")
            {
                pen = true;
            }
        } else if text.as_bytes().contains(&b'S') && text.contains("Spindle: by hand") {
            pen = true;
        }
        if code.len() >= 3
            && code.as_bytes().iter().any(|&b| b == b'a' || b == b'f')
            && (code.contains("NaN")
                || code.contains("nan")
                || code.contains("inf")
                || code.contains("Inf"))
        {
            flag("nan", line_no);
            continue;
        }
        // the text of a Marlin stop is for the operator, not code
        let parse_slice = if text.as_bytes().contains(&b'M') {
            text.find("M0 ").map_or(text, |i| &text[..i + 2])
        } else {
            text
        };
        parse_words(parse_slice, comment_pos.is_some(), &mut w, &mut stripped);

        let (mut has_g91, mut has_g90, mut has_g20, mut has_g21) = (false, false, false, false);
        let (mut has_g4, mut has_g43, mut has_g53, mut has_g28, mut has_g30) =
            (false, false, false, false, false);
        let (mut has_m6, mut has_m0_1, mut has_m3_4, mut has_m5_2_30) =
            (false, false, false, false);
        let mut coded = false;
        let mut last_motion: Option<u8> = None;
        let (mut x, mut y, mut z, mut i_w, mut j_w, mut p_w, mut h_w) =
            (None, None, None, None, None, None, None);
        for &(ch, v) in &w {
            match ch {
                'G' => {
                    if (0.0..=3.0).contains(&v) && v.fract() == 0.0 {
                        coded = true;
                    }
                    match v.round() as i64 {
                        c @ 0..=3 => last_motion = Some(c as u8),
                        4 => has_g4 = true,
                        20 => has_g20 = true,
                        21 => has_g21 = true,
                        28 => has_g28 = true,
                        30 => has_g30 = true,
                        43 => has_g43 = true,
                        53 => has_g53 = true,
                        90 => has_g90 = true,
                        91 => has_g91 = true,
                        _ => {}
                    }
                }
                'M' => match v.round() as i64 {
                    0 | 1 => has_m0_1 = true,
                    3 | 4 => has_m3_4 = true,
                    2 | 5 | 30 => has_m5_2_30 = true,
                    6 => has_m6 = true,
                    _ => {}
                },
                'X' => {
                    x.get_or_insert(v);
                }
                'Y' => {
                    y.get_or_insert(v);
                }
                'Z' => {
                    z.get_or_insert(v);
                }
                'I' => {
                    i_w.get_or_insert(v);
                }
                'J' => {
                    j_w.get_or_insert(v);
                }
                'P' => {
                    p_w.get_or_insert(v);
                }
                'H' => {
                    h_w.get_or_insert(v);
                }
                _ => {}
            }
        }
        if has_g91 {
            relative = true;
        }
        if has_g90 {
            relative = false;
        }
        if has_g20 {
            k = 25.4;
        }
        if has_g21 {
            k = 1.0;
        }
        if let Some(c) = last_motion {
            mode = c;
            mode_set = true;
        }
        if has_g4 {
            if let Some(p) = p_w {
                t.dwell_s += p * ms;
            }
        }
        for &(ch, v) in &w {
            if ch == 'S' {
                spindle_s = Some(v);
            }
            if ch == 'F' {
                feed = Some(v);
            }
            if ch == 'T' {
                tool = Some(v);
                sink(&Fact::Tool {
                    line: line_no,
                    text,
                    number: v,
                });
            }
        }
        if has_m6 {
            if tool.is_some_and(|t| t >= 0.0 && rb.pens.iter().any(|&p| p as f64 == t)) {
                pen = true;
            }
            if rb.m6_clears {
                cleared = true;
            }
            sink(&Fact::Change {
                line: line_no,
                text,
            });
        }
        if has_m0_1 {
            sink(&Fact::Pause { line: line_no });
        }
        if has_m3_4 {
            spindle = true;
            pen = false;
            if !spindle_s.is_some_and(|s| s > 0.0) {
                flag("s0", line_no);
            }
            sink(&Fact::Spindle {
                line: line_no,
                text,
                on: true,
                s: spindle_s,
            });
        }
        if has_m5_2_30 {
            spindle = false;
            sink(&Fact::Spindle {
                line: line_no,
                text,
                on: false,
                s: spindle_s,
            });
        }
        if has_g43 {
            sink(&Fact::Offset {
                line: line_no,
                text,
                h: h_w,
            });
        }

        let written = x.is_some() as u8 | (y.is_some() as u8) << 1 | (z.is_some() as u8) << 2;
        // a line in machine coordinates (G53), a move home (G28, G30) or a relative move says nothing about the work position, which is
        // then not known any more
        if has_g53 || has_g28 || has_g30 || relative {
            for (a, v) in [x, y, z].iter().enumerate() {
                if v.is_some() {
                    pos[a] = None;
                }
            }
            if has_g28 || has_g30 {
                pos = [None; 3];
                sink(&Fact::Lost {
                    line: line_no,
                    axes: 7,
                });
            } else if written != 0 {
                sink(&Fact::Lost {
                    line: line_no,
                    axes: written,
                });
            }
            continue;
        }
        if !mode_set || written == 0 {
            continue;
        }
        let cut = mode >= 1;
        if (x.is_some() || y.is_some()) && !seen_sideways {
            seen_sideways = true;
            // nothing set the tool's height before the first sideways move: it goes wherever the tool stands
            if pos[2].is_none() && z.is_none() && !cleared {
                flag("nolift", line_no);
            }
        }
        if cut {
            if !spindle && !pen {
                flag("spindle", line_no);
            }
            if mode == 1 && !feed.is_some_and(|f| f > 0.0) {
                flag("feed", line_no);
            }
        }
        let to = [
            x.map(|v| v * k).or(pos[0]),
            y.map(|v| v * k).or(pos[1]),
            z.map(|v| v * k).or(pos[2]),
        ];
        let mut center = None;
        if mode >= 2 {
            if let (Some(i), Some(j)) = (i_w, j_w) {
                center = if rb.ij_incremental {
                    pos[0].zip(pos[1]).map(|(a, b)| [a + i * k, b + j * k])
                } else {
                    Some([i * k, j * k])
                };
            }
        }
        if cut {
            t.cut_moves += 1;
            if let Some(z) = to[2] {
                t.deepest_cut_mm = Some(t.deepest_cut_mm.map_or(z, |d| d.min(z)));
            }
            if let (Some(a), Some(b)) = (pos[0].zip(pos[1]), to[0].zip(to[1])) {
                let dz = match (pos[2], to[2]) {
                    (Some(p), Some(q)) => q - p,
                    _ => 0.0,
                };
                if mode == 1 {
                    t.cut_len_mm += ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2) + dz * dz).sqrt();
                } else if let Some([cx, cy]) = center {
                    let r = (a.0 - cx).hypot(a.1 - cy);
                    let (a0, a1) = ((a.1 - cy).atan2(a.0 - cx), (b.1 - cy).atan2(b.0 - cx));
                    let tau = std::f64::consts::TAU;
                    let mut sweep = if mode == 3 { a1 - a0 } else { a0 - a1 };
                    while sweep <= 1e-9 {
                        sweep += tau;
                    }
                    while sweep > tau + 1e-9 {
                        sweep -= tau;
                    }
                    if (a.0 - b.0).hypot(a.1 - b.1) < 1e-9 {
                        sweep = tau;
                    }
                    let flat = r * sweep;
                    t.cut_len_mm += (flat * flat + dz * dz).sqrt();
                }
            }
        }
        let motion = match mode {
            0 => Motion::Rapid,
            1 => Motion::Feed,
            2 => Motion::Cw,
            _ => Motion::Ccw,
        };
        sink(&Fact::Move(TextMove {
            line: line_no,
            text,
            motion,
            from: pos,
            to,
            written,
            center,
            coded,
            spindle,
            pen,
        }));
        pos = to;
    }
    if spindle {
        flag("running", lines.len());
    }
    t.finish(found)
}
impl Trace {
    fn finish(mut self, found: Vec<(&'static str, Found)>) -> Trace {
        for (kind, f) in found {
            let more = if f.count > 1 {
                crate::i18n::tr_n(
                    f.count as u64 - 1,
                    " ({n} more line like it)",
                    " ({n} more lines like it)",
                )
            } else {
                String::new()
            };
            let msg = match kind {
                "nan" => tr_f("⚠ G-code line {line}: a value that is not a number{more}. Do not run this program.", &[("line", &f.first), ("more", &more)]),
                "spindle" => tr_f("⚠ G-code line {line}: a cutting move while the spindle is off{more}.", &[("line", &f.first), ("more", &more)]),
                "feed" => tr_f("⚠ G-code line {line}: a cutting move with no feed rate set{more}. Most controllers stop with an error.", &[("line", &f.first), ("more", &more)]),
                "s0" => tr_f("⚠ G-code line {line}: the spindle is started with no speed (S){more}.", &[("line", &f.first), ("more", &more)]),
                "nolift" => tr_f("⚠ G-code line {line}: the first sideways move comes before the program has set the tool's height{more}: raise the tool clear of the stock and clamps before you start.", &[("line", &f.first), ("more", &more)]),
                "running" => tr("⚠ The program ends with the spindle still running (no M5, M2 or M30 after the last M3).").to_string(),
                _ => continue,
            };
            self.hazards.push(msg);
        }
        self
    }
}

/// The problems of a program, as warnings for the Notes tab.
pub fn hazards(lines: &[String]) -> Vec<String> {
    trace(lines).hazards
}

/// What the tool-changer checks expect, from the program and the post (plain data).
#[derive(Debug, Clone, Default)]
pub struct AtcExpect {
    /// The post's `stop_spindle_before_tool_change` property: `Some(true)`, the spindle is stopped before every `M6` with exactly one
    /// `M5` (none when it is not running); `Some(false)`, the program writes no `M5` of its own before an `M6` (the controller's
    /// tool-change macro stops the spindle); `None`, the post has no such property and its stops are not judged.
    pub stop_before_change: Option<bool>,
    /// The post writes `G43 H#` (`caps.length_offset`): no work Z move before the first `G43`; after every `M6`, a `G43` with that
    /// tool's `H` before the first Z move, and X and Y first, then Z alone (the tool stands at the changer's height).
    pub length_offset: bool,
    /// The program's tool changes, in order: (tool number, length offset).
    pub tools: Vec<(u16, u16)>,
}

/// The checks of a program for a machine with an automatic tool changer, on the facts of [`read`]:
/// - the tool loaded at each `M6` is the one the program changes to (and every `T` word is one of its tools);
/// - the spindle runs before every cutting move (a pen draws with it off), and starts once per tool: an `M3` while it already runs at
///   that speed, with no `M5` or `M6` since, means the post starts it twice;
/// - with the `stop_spindle_before_tool_change` property on, the spindle is stopped at every `M6`, by one `M5` (an `M5` that finds it
///   stopped, right before the `M6`, is a stop written twice, or one for a spindle that never ran); with it off, no `M5` right before
///   an `M6` (the controller's macro stops it);
/// - when the post writes length offsets: no Z move in work coordinates before the first `M6` and its `G43` (a machine-coordinate
///   `G53 G0 Z0` is not one), a `G43` with the tool's `H` after every `M6` before the first Z move, and after every `M6` X and Y before
///   Z: the first move that moves Z moves Z alone.
///
/// "Right before an `M6`": since the last move line, spindle start or stop for the operator. The first failure is the error
/// ([`AtcCheck::finish`]); the checks go on, so that [`AtcCheck::failures`] lists every one (for tests).
pub struct AtcCheck {
    exp: AtcExpect,
    spindle: Option<usize>,
    tool: Option<(f64, usize)>,
    changes: usize,
    pending: Option<(u16, usize)>,
    /// Work Z moves are allowed: a `G43` has been read (or a work Z before the first `M6` has been reported once).
    z_free: bool,
    /// The line of the last `M6`, until the first move that moves Z alone.
    approach: Option<usize>,
    /// Right before an `M6`: how many `M5`, and the first that found the spindle stopped already.
    stops: usize,
    idle_stop: Option<usize>,
    /// The spindle start in effect since the last `M5` or `M6`: its line and speed.
    started: Option<(usize, Option<f64>)>,
    fails: Vec<String>,
}

impl AtcCheck {
    pub fn new(exp: AtcExpect) -> AtcCheck {
        AtcCheck {
            exp,
            spindle: None,
            tool: None,
            changes: 0,
            pending: None,
            z_free: false,
            approach: None,
            stops: 0,
            idle_stop: None,
            started: None,
            fails: vec![],
        }
    }

    fn fail(&mut self, msg: String) {
        self.fails.push(msg);
    }

    /// Every failure so far, in the order of the text.
    pub fn failures(&self) -> &[String] {
        &self.fails
    }

    /// A move, a spindle start or a stop for the operator: what comes after is no longer "right before" an `M6`.
    fn settle(&mut self) {
        self.stops = 0;
        self.idle_stop = None;
    }

    pub fn fact(&mut self, f: &Fact) {
        match f {
            Fact::Tool { line, text, number } => {
                if !self.exp.tools.iter().any(|t| t.0 as f64 == *number) {
                    let want = self
                        .exp
                        .tools
                        .iter()
                        .map(|t| format!("T{}", t.0))
                        .collect::<Vec<_>>()
                        .join(", ");
                    return self.fail(tr_f("G-code line {line} ({text}): T{t} is not a tool of this program (its tools are {want}).", &[("line", line), ("text", &text.trim()), ("t", number), ("want", &want)]));
                }
                self.tool = Some((*number, *line));
            }
            Fact::Change { line, text } => {
                let text = text.trim();
                let k = self.changes;
                self.changes += 1;
                match self.exp.stop_before_change {
                    Some(true) => {
                        if let Some(on) = self.spindle {
                            self.fail(tr_f("G-code line {line} ({text}): M6 (tool change) while the spindle runs (started on line {on}, no M5 since). The post's stop_spindle_before_tool_change is on: write M5 before M6.", &[("line", line), ("text", &text), ("on", &on)]));
                        } else if let Some(at) = self.idle_stop {
                            self.fail(tr_f("G-code line {line} ({text}): the M5 on line {at} stops a spindle that is not running (stopped already, or never started) right before this M6. One M5 when the spindle runs, none when it does not: the post writes the stop twice.", &[("line", line), ("text", &text), ("at", &at)]));
                        }
                    }
                    Some(false) if self.stops > 0 => {
                        self.fail(tr_f("G-code line {line} ({text}): M5 right before this M6, but the post's stop_spindle_before_tool_change is off (the controller's tool-change macro stops the spindle): leave the M5 out, or turn the property on.", &[("line", line), ("text", &text)]));
                    }
                    _ => {}
                }
                self.settle();
                self.started = None;
                let Some(&(number, offset)) = self.exp.tools.get(k) else {
                    return self.fail(tr_f("G-code line {line} ({text}): an M6 (tool change) the program does not have (it changes tools {n} times).", &[("line", line), ("text", &text), ("n", &self.exp.tools.len())]));
                };
                match self.tool {
                    Some((t, _)) if t == number as f64 => {}
                    Some((t, tl)) => self.fail(tr_f("G-code line {line} ({text}): M6 loads T{t} (line {tl}), but the program changes to T{want} here.", &[("line", line), ("text", &text), ("t", &t), ("tl", &tl), ("want", &number)])),
                    None => self.fail(tr_f("G-code line {line} ({text}): M6 with no T word before it; the program changes to T{want} here.", &[("line", line), ("text", &text), ("want", &number)])),
                }
                if self.exp.length_offset {
                    self.pending = Some((offset, *line));
                    self.approach = Some(*line);
                }
            }
            Fact::Spindle {
                line,
                text,
                on: true,
                s,
            } => {
                if let Some((at, _)) = self.started.filter(|(_, was)| was == s) {
                    self.fail(tr_f("G-code line {line} ({text}): the spindle is started again at the same speed (started on line {at}, with no M5 or M6 since): the post starts it twice for one tool.", &[("line", line), ("text", &text.trim()), ("at", &at)]));
                }
                self.started = Some((*line, *s));
                self.spindle = Some(*line);
                self.settle();
            }
            Fact::Spindle {
                line, on: false, ..
            } => {
                if self.spindle.is_none() && self.idle_stop.is_none() {
                    self.idle_stop = Some(*line);
                }
                self.stops += 1;
                self.spindle = None;
                self.started = None;
            }
            Fact::Pause { .. } => self.settle(),
            Fact::Offset { line, text, h } => {
                self.z_free = true;
                if let Some((want, _)) = self.pending.take() {
                    if *h != Some(want as f64) {
                        let got = h.map_or("no H".to_string(), |h| format!("H{h}"));
                        self.fail(tr_f("G-code line {line} ({text}): G43 with {got}, but this tool's length offset is H{want}.", &[("line", line), ("text", &text.trim()), ("got", &got), ("want", &want)]));
                    }
                }
            }
            // a machine-coordinate Z (G53 G0 Z0, all the way up) is safe before the offset; G28 is not a work Z either
            Fact::Lost { .. } => {}
            Fact::Move(m) => {
                self.settle();
                let z = m.written & 4 != 0;
                if let (Some((want, at)), true) = (self.pending, z) {
                    self.pending = None;
                    self.fail(tr_f("G-code line {line} ({text}): a Z move after the M6 on line {at} with no G43 H{want} (length offset) before it.", &[("line", &m.line), ("text", &m.text.trim()), ("at", &at), ("want", &want)]));
                } else if self.exp.length_offset && !self.z_free && self.changes == 0 && z {
                    self.z_free = true;
                    self.fail(tr_f("G-code line {line} ({text}): a Z move in work coordinates before the first tool change and its G43 (length offset): no tool length is applied yet, so the height is off by the tool's length. Lift in machine coordinates (G53 G0 Z0) until the first tool change has set its offset.", &[("line", &m.line), ("text", &m.text.trim())]));
                }
                if let (Some(at), true) = (self.approach, z) {
                    self.approach = None;
                    if m.written != 4 {
                        self.fail(tr_f("G-code line {line} ({text}): Z moves together with X or Y after the M6 on line {at}. After a tool change the tool stands at the changer's height: move X and Y first, then Z alone.", &[("line", &m.line), ("text", &m.text.trim()), ("at", &at)]));
                    }
                }
                if m.motion != Motion::Rapid && !m.spindle && !m.pen {
                    self.fail(tr_f(
                        "G-code line {line} ({text}): a cutting move while the spindle is off.",
                        &[("line", &m.line), ("text", &m.text.trim())],
                    ));
                }
            }
        }
    }

    /// The first failure, or that every tool change of the program was in the text.
    pub fn finish(self) -> Result<(), String> {
        if let Some(e) = self.fails.into_iter().next() {
            return Err(e);
        }
        if self.changes < self.exp.tools.len() {
            return Err(tr_f(
                "The G-code has {got} tool changes (M6), but the program changes tools {n} times.",
                &[("got", &self.changes), ("n", &self.exp.tools.len())],
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn l(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    #[test]
    fn a_good_program_has_nothing_to_report_and_is_measured() {
        let t = trace(&l("(demo)\nG21 G90 G17\nG0 Z5\nM3 S12000\nG4 P2\nG0 X10 Y10\nG0 Z0.5\nG1 Z-1 F250\nG1 X20 F800\nG1 Y20\nG0 Z5\nM5\nG0 X0 Y0\nM2"));
        assert!(t.hazards.is_empty(), "{:?}", t.hazards);
        assert_eq!(t.cut_moves, 3);
        // 1.5 down (0.5 -> -1), then 10 and 10 along
        assert!((t.cut_len_mm - 21.5).abs() < 1e-9, "{}", t.cut_len_mm);
        assert_eq!(t.deepest_cut_mm, Some(-1.0));
    }

    #[test]
    fn numbered_lines_comments_and_inches_are_read() {
        let t = trace(&l("N10 G20 G90\nN20 G0 Z0.2\nN30 M3 S10000 (on)\nN40 G0 X1 Y1\nN50 G1 Z-0.1 F10 ; plunge\nN60 G1 X2\nN70 M5\nN80 M30"));
        assert!(t.hazards.is_empty(), "{:?}", t.hazards);
        assert!((t.deepest_cut_mm.unwrap() + 2.54).abs() < 1e-9);
        assert!(
            (t.cut_len_mm - (0.3 * 25.4 + 25.4)).abs() < 1e-9,
            "{}",
            t.cut_len_mm
        );
    }

    #[test]
    fn arcs_are_measured() {
        // a half circle of radius 5 (centre 5 to the right of the start), counter-clockwise, then a full circle clockwise
        let t = trace(&l("G21 G90\nG0 Z5\nM3 S1000\nG0 X0 Y0\nG1 Z-1 F100\nG3 X10 Y0 I5 J0\nG2 X10 Y0 I-5 J0\nM5\nM2"));
        assert!(t.hazards.is_empty(), "{:?}", t.hazards);
        let want = 6.0 + std::f64::consts::PI * 5.0 + std::f64::consts::TAU * 5.0;
        assert!(
            (t.cut_len_mm - want).abs() < 1e-9,
            "{} vs {}",
            t.cut_len_mm,
            want
        );
    }

    #[test]
    fn each_kind_of_problem_is_found() {
        let h = |s: &str| trace(&l(s)).hazards.join("\n");
        assert!(h("G21 G90\nG0 Z5\nG1 X5 F100\nM2").contains("spindle is off"));
        assert!(h("G21 G90\nG0 Z5\nM3 S1000\nG1 X5\nM5").contains("no feed"));
        assert!(h("G21 G90\nG0 Z5\nM3\nM5").contains("no speed"));
        assert!(h("G21 G90\nM3 S1000\nG0 X5 Y5\nM5")
            .contains("before the program has set the tool's height"));
        assert!(h("G21 G90\nG0 Z5\nM3 S1000\nG0 X5 Y5\n").contains("still running"));
        assert!(h("G21 G90\nG0 Z5\nM3 S1000\nG1 X5 Y NaN F100\nM5").contains("not a number"));
        // a G53 lift counts only as far as it goes: the work height is still not known
        assert!(h("G21 G90\nG53 G0 Z0\nM3 S1000\nG0 X5 Y5\nM5").contains("tool's height"));
    }

    #[test]
    fn the_same_problem_on_many_lines_is_one_note() {
        let h = trace(&l("G21 G90\nG0 Z5\nG1 X5 F100\nG1 X6\nG1 X7\nM2")).hazards;
        assert_eq!(h.len(), 1);
        assert!(
            h[0].contains("line 3") && h[0].contains("2 more lines"),
            "{}",
            h[0]
        );
    }

    #[test]
    fn relative_programs_are_not_judged() {
        assert!(trace(&l("G21 G91\nG1 X5 F100\nM2")).hazards.is_empty());
    }

    // ---------- the read-back description, facts and the tool-changer checks ----------

    /// What a TX-35 post writes: no spaces, modal G1, padded numbers, no comments.
    fn tx35() -> ReadBack {
        ReadBack {
            comments: Comments::None,
            motion_always: false,
            dwell: Dwell::None,
            ..ReadBack::default()
        }
    }

    /// The facts and the trace of a text.
    fn facts(lines: &[String], rb: &ReadBack) -> (Vec<String>, Trace) {
        let mut v = vec![];
        let t = read(lines, rb, &mut |f| {
            v.push(match f {
                Fact::Tool { line, number, .. } => format!("{line}: T{number}"),
                Fact::Change { line, .. } => format!("{line}: M6"),
                Fact::Spindle { line, on, .. } => {
                    format!("{line}: spindle {}", if *on { "on" } else { "off" })
                }
                Fact::Pause { line } => format!("{line}: pause"),
                Fact::Offset { line, h, .. } => {
                    format!("{line}: G43 H{}", h.map_or("-".into(), |h| h.to_string()))
                }
                Fact::Lost { line, axes } => format!("{line}: lost {axes}"),
                Fact::Move(m) => format!(
                    "{}: {:?}{} {:?} written {} {}",
                    m.line,
                    m.motion,
                    if m.coded { "" } else { " (modal)" },
                    m.to,
                    m.written,
                    if m.spindle { "spindle" } else { "" }
                ),
            })
        });
        (v, t)
    }

    fn logo() -> Vec<String> {
        include_str!("../tests/data/tx35/vcarve/logo.nc")
            .lines()
            .map(String::from)
            .collect()
    }

    #[test]
    fn tx35_text_is_read_without_spaces_and_with_modal_moves() {
        let lines = logo();
        assert_eq!(
            lines[12], "G1X74.934Y70.699Z8.200",
            "the fixture as committed"
        );
        let (f, t) = facts(&lines, &tx35());
        let at = |n: usize| {
            f.iter()
                .filter(|s| s.starts_with(&format!("{n}: ")))
                .cloned()
                .collect::<Vec<_>>()
        };
        // the header: G28 home and G53 machine Z say nothing about the work position
        assert_eq!(at(1), ["1: lost 7"]);
        assert_eq!(at(4), ["4: lost 4"]);
        assert_eq!(at(6), ["6: T11", "6: M6"]);
        assert_eq!(at(8), ["8: spindle on"]);
        assert_eq!(at(9), ["9: G43 H11"]);
        assert_eq!(
            at(10),
            ["10: Rapid [Some(74.232), Some(71.412), None] written 3 spindle"]
        );
        assert_eq!(
            at(13),
            ["13: Feed [Some(74.934), Some(70.699), Some(8.2)] written 7 spindle"]
        );
        // a modal line: no G, still a cut, Z kept
        assert_eq!(
            at(15),
            ["15: Feed (modal) [Some(76.242), Some(69.401), Some(8.2)] written 3 spindle"]
        );
        assert_eq!(at(903), ["903: T10", "903: M6"]);
        assert_eq!(at(904), ["904: G43 H10"]);
        assert_eq!(at(905), ["905: spindle on"]);
        assert_eq!(at(1690), ["1690: spindle off"]);
        // the only hazard is the real one: VCarve's first sideways move comes after a machine-coordinate lift only
        assert_eq!(t.hazards.len(), 1, "{:?}", t.hazards);
        assert!(t.hazards[0].contains("line 7"), "{:?}", t.hazards);
        assert!(t.cut_moves > 1000);
    }

    #[test]
    fn relative_moves_are_passed_over_until_the_program_is_absolute_again() {
        let (f, t) = facts(
            &l("G21 G91\nG0 Z5\nG90\nG0 Z5\nM3 S1000\nG0 X1 Y1\nG1 Z-1 F100\nM5\nM2"),
            &ReadBack::default(),
        );
        assert!(t.hazards.is_empty(), "{:?}", t.hazards);
        assert!(
            f.contains(&"2: lost 4".to_string())
                && f.iter()
                    .any(|s| s.starts_with("4: Rapid [None, None, Some(5.0)]")),
            "{f:?}"
        );
        assert_eq!(t.cut_moves, 1);
    }

    #[test]
    fn dwells_are_added_up_in_the_posts_unit() {
        let lines = l("G21 G90\nG40 G49 G80\nG4 P2\nG4 P0.13");
        assert!((trace(&lines).dwell_s - 2.13).abs() < 1e-9);
        let ms = ReadBack {
            dwell: Dwell::Milliseconds,
            ..ReadBack::default()
        };
        assert!((read(&l("G4 P130"), &ms, &mut |_| {}).dwell_s - 0.13).abs() < 1e-9);
    }

    #[test]
    fn absolute_arc_centres_are_read_when_the_post_says_so() {
        let abs = ReadBack {
            ij_incremental: false,
            ..ReadBack::default()
        };
        let mut c = None;
        read(
            &l("G21 G90\nG0 Z1\nM3 S1\nG0 X10 Y0\nG3 X0 Y10 I0 J0 F100\nM5"),
            &abs,
            &mut |f| {
                if let Fact::Move(m) = f {
                    if m.motion == Motion::Ccw {
                        c = m.center;
                    }
                }
            },
        );
        assert_eq!(c, Some([0.0, 0.0]));
        read(
            &l("G21 G90\nG0 Z1\nM3 S1\nG0 X10 Y0\nG3 X0 Y10 I-10 J0 F100\nM5"),
            &ReadBack::default(),
            &mut |f| {
                if let Fact::Move(m) = f {
                    if m.motion == Motion::Ccw {
                        c = m.center;
                    }
                }
            },
        );
        assert_eq!(c, Some([0.0, 0.0]));
    }

    #[test]
    fn a_pen_is_known_by_its_comment_or_by_its_tool_number() {
        let text = l("G21 G90\nG0 Z5\nT2 M6\nG0 X1 Y1\nG1 Z-0.5 F300\nM2");
        assert!(trace(&text)
            .hazards
            .iter()
            .any(|h| h.contains("spindle is off")));
        let pens = ReadBack {
            comments: Comments::None,
            pens: vec![2],
            ..ReadBack::default()
        };
        assert!(read(&text, &pens, &mut |_| {}).hazards.is_empty());
        let mut commented = text.clone();
        commented.insert(3, "(Pen: the spindle stays off)".into());
        assert!(trace(&commented).hazards.is_empty());
    }

    fn atc(text: &str, exp: AtcExpect) -> Result<(), String> {
        let mut c = AtcCheck::new(exp);
        read(&l(text), &ReadBack::default(), &mut |f| c.fact(f));
        c.finish()
    }
    fn exp(stop: bool, h: bool, tools: &[(u16, u16)]) -> AtcExpect {
        AtcExpect {
            stop_before_change: Some(stop),
            length_offset: h,
            tools: tools.to_vec(),
        }
    }

    /// A good two-tool program for a changer that writes G43 and stops the spindle first.
    const GOOD: &str = "G21 G90\nG53 G0 Z0\nT5 M6\nG43 H5\nM3 S10000\nG0 Z5\nG0 X1 Y1\nG1 Z-1 F100\nG0 Z5\nM5\nT7 M6\nG43 H17\nM3 S12000\nG0 X2\nG1 Z-1\nG0 Z5\nM5\nM30";

    #[test]
    fn a_good_tool_changer_program_passes_every_check() {
        assert_eq!(atc(GOOD, exp(true, true, &[(5, 5), (7, 17)])), Ok(()));
        // the TX-35 reference itself: G43 after every M6 and the right tools (it does not stop the spindle before M6)
        let mut c = AtcCheck::new(exp(false, true, &[(11, 11), (10, 10)]));
        read(&logo(), &tx35(), &mut |f| c.fact(f));
        assert_eq!(c.finish(), Ok(()));
    }

    #[test]
    fn m6_with_the_spindle_running_fails_when_the_stop_property_is_on() {
        let text = GOOD.replace("G0 Z5\nM5\nT7", "G0 Z5\nT7");
        let e = atc(&text, exp(true, true, &[(5, 5), (7, 17)])).unwrap_err();
        assert!(
            e.contains("line 10") && e.contains("started on line 5") && e.contains("M5 before M6"),
            "{e}"
        );
        assert_eq!(
            atc(&text, exp(false, true, &[(5, 5), (7, 17)])),
            Ok(()),
            "only with the property"
        );
        // the TX-35 reference changes tools with the spindle on
        let mut c = AtcCheck::new(exp(true, true, &[(11, 11), (10, 10)]));
        read(&logo(), &tx35(), &mut |f| c.fact(f));
        assert!(c.finish().unwrap_err().contains("line 903"));
    }

    #[test]
    fn every_m6_needs_its_length_offset_before_the_first_z_move() {
        let e = atc(
            &GOOD.replace("G43 H17\n", ""),
            exp(true, true, &[(5, 5), (7, 17)]),
        )
        .unwrap_err();
        assert!(
            e.contains("line 14")
                && e.contains("G1 Z-1")
                && e.contains("M6 on line 11")
                && e.contains("G43 H17"),
            "{e}"
        );
        let e = atc(
            &GOOD.replace("G43 H17", "G43 H7"),
            exp(true, true, &[(5, 5), (7, 17)]),
        )
        .unwrap_err();
        assert!(
            e.contains("line 12") && e.contains("H7") && e.contains("H17"),
            "{e}"
        );
        let e = atc(
            &GOOD.replace("G43 H5", "G43"),
            exp(true, true, &[(5, 5), (7, 17)]),
        )
        .unwrap_err();
        assert!(e.contains("no H"), "{e}");
        // a post without length offsets is not asked for them
        assert_eq!(
            atc(
                &GOOD.replace("G43 H17\n", ""),
                exp(true, false, &[(5, 5), (7, 17)])
            ),
            Ok(())
        );
        // a sideways move does not need it yet, a Z move does
        assert_eq!(
            atc(
                "G21 G90\nT5 M6\nM3 S1\nG0 X1 Y1\nG43 H5\nG0 Z5\nM5",
                exp(false, true, &[(5, 5)])
            ),
            Ok(())
        );
    }

    #[test]
    fn the_spindle_must_run_for_every_cutting_move_unless_a_pen_draws() {
        let e = atc(
            &GOOD.replace("M3 S12000\n", ""),
            exp(true, true, &[(5, 5), (7, 17)]),
        )
        .unwrap_err();
        assert!(e.contains("line 14") && e.contains("spindle is off"), "{e}");
        let pen =
            "G21 G90\nT5 M6\nG43 H5\n(Pen: the spindle stays off)\nG0 Z5\nG1 Z0 F300\nG1 X5\nM30";
        assert_eq!(atc(pen, exp(true, true, &[(5, 5)])), Ok(()));
    }

    // ---------- the TX-35 checks ----------

    /// Every failure of the ATC checks on a text (they go on after the first).
    fn failures(text: &str, exp: AtcExpect) -> Vec<String> {
        let mut c = AtcCheck::new(exp);
        read(&l(text), &ReadBack::default(), &mut |f| c.fact(f));
        c.failures().to_vec()
    }

    #[test]
    fn a_tool_changers_m6_leaves_the_tool_at_a_known_height() {
        // after M6 the changer has the tool clear above the work: a sideways move then is not a move at an unknown height
        let text = l(
            "G21 G90\nG53 G0 Z0\nT1 M6\nG43 H1\nM3 S1000\nG0 X5 Y5\nG0 Z5\nG1 Z-1 F100\nM5\nM30",
        );
        assert!(
            trace(&text)
                .hazards
                .iter()
                .any(|h| h.contains("tool's height")),
            "without m6_clears it is one"
        );
        assert!(read(
            &text,
            &ReadBack {
                m6_clears: true,
                ..ReadBack::default()
            },
            &mut |_| {}
        )
        .hazards
        .is_empty());
        // VCarve's own file: its only hazard was G54 X0 Y0 after M06T11
        assert!(read(
            &logo(),
            &ReadBack {
                m6_clears: true,
                ..tx35()
            },
            &mut |_| {}
        )
        .hazards
        .is_empty());
    }

    #[test]
    fn no_work_z_before_the_first_tool_change_and_its_g43() {
        let e = atc(
            "G21 G90\nG0 Z5\nT5 M6\nG43 H5\nM3 S1\nG0 X1 Y1\nG0 Z5\nM5\nM30",
            exp(false, true, &[(5, 5)]),
        )
        .unwrap_err();
        assert!(
            e.contains("line 2 (G0 Z5)") && e.contains("before the first tool change and its G43"),
            "{e}"
        );
        // in machine coordinates it is fine; a post without length offsets is not asked
        assert_eq!(
            atc(
                "G21 G90\nG53 G0 Z0\nT5 M6\nG43 H5\nM3 S1\nG0 X1 Y1\nG0 Z5\nM5\nM30",
                exp(false, true, &[(5, 5)])
            ),
            Ok(())
        );
        assert_eq!(
            atc(
                "G21 G90\nG0 Z5\nT5 M6\nM3 S1\nG0 X1 Y1\nG0 Z5\nM5\nM30",
                exp(false, false, &[(5, 5)])
            ),
            Ok(())
        );
        // after an M6 that has no G43 it is the missing G43, said once
        let f = failures(
            "G21 G90\nT5 M6\nM3 S1\nG0 X1 Y1\nG0 Z5\nG1 Z-1 F100\nM5\nM30",
            exp(false, true, &[(5, 5)]),
        );
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("with no G43 H5"), "{f:?}");
    }

    #[test]
    fn after_an_m6_x_and_y_come_first_then_z_alone() {
        let e = atc(
            &GOOD.replace("G0 X2\nG1 Z-1", "G0 X2 Z5\nG1 Z-1"),
            exp(true, true, &[(5, 5), (7, 17)]),
        )
        .unwrap_err();
        assert!(
            e.contains("line 14 (G0 X2 Z5)")
                && e.contains("after the M6 on line 11")
                && e.contains("X and Y first, then Z alone"),
            "{e}"
        );
        // the first Z move ends the rule: a ramp after it is a cut like any other
        assert_eq!(
            atc(
                &GOOD.replace(
                    "G1 Z-1\nG0 Z5\nM5\nM30",
                    "G1 Z-1\nG1 X3 Z-2\nG0 Z5\nM5\nM30"
                ),
                exp(true, true, &[(5, 5), (7, 17)])
            ),
            Ok(())
        );
        // without length offsets the post is not asked
        assert_eq!(
            atc(
                &GOOD
                    .replace("G0 X2\nG1 Z-1", "G0 X2 Z5\nG1 Z-1")
                    .replace("G43 H5\n", "")
                    .replace("G43 H17\n", ""),
                exp(true, false, &[(5, 5), (7, 17)])
            ),
            Ok(())
        );
    }

    #[test]
    fn one_m5_per_tool_change_when_the_property_is_on_and_none_when_it_is_off() {
        let x = &[(5, 5), (7, 17)];
        // two M5: the second stops a spindle that is stopped
        let e = atc(&GOOD.replace("M5\nT7", "M5\nM5\nT7"), exp(true, true, x)).unwrap_err();
        assert!(
            e.contains("line 12")
                && e.contains("M5 on line 11 stops a spindle that is not running"),
            "{e}"
        );
        // an M5 before the first M6, when the spindle never ran
        let e = atc(
            &GOOD.replace("G53 G0 Z0\nT5", "G53 G0 Z0\nM5\nT5"),
            exp(true, true, x),
        )
        .unwrap_err();
        assert!(
            e.contains("M5 on line 3 stops a spindle that is not running"),
            "{e}"
        );
        // with the property off: no M5 of the program's own before an M6
        let e = atc(GOOD, exp(false, true, x)).unwrap_err();
        assert!(
            e.contains("line 11") && e.contains("stop_spindle_before_tool_change is off"),
            "{e}"
        );
        assert_eq!(
            atc(&GOOD.replace("M5\nT7", "T7"), exp(false, true, x)),
            Ok(())
        );
        // a pause's M5 is not one: M5, M0, then the change (the spindle stays off)
        let paused = GOOD.replace("M5\nT7", "M5\nM0\nT7");
        assert_eq!(atc(&paused, exp(false, true, x)), Ok(()));
        assert_eq!(atc(&paused, exp(true, true, x)), Ok(()));
        // a post without the property (the built-in Mach3 / LinuxCNC) is not judged
        assert_eq!(
            atc(
                &GOOD.replace("M5\nT7", "M5\nM5\nT7"),
                AtcExpect {
                    stop_before_change: None,
                    ..exp(true, true, x)
                }
            ),
            Ok(())
        );
    }

    #[test]
    fn the_spindle_starts_once_per_tool() {
        let x = &[(5, 5), (7, 17)];
        let e = atc(
            &GOOD.replace("M3 S12000\n", "S12000M03\nM3 S12000\n"),
            exp(true, true, x),
        )
        .unwrap_err();
        assert!(
            e.contains("line 14 (M3 S12000)")
                && e.contains("started again at the same speed (started on line 13"),
            "{e}"
        );
        // a new speed for the same tool is no second start; after M5 or M6 the spindle starts afresh (VCarve's form: no M5 at all)
        assert_eq!(
            atc(
                &GOOD.replace("M3 S12000\n", "M3 S12000\nM3 S14000\n"),
                exp(true, true, x)
            ),
            Ok(())
        );
        let mut c = AtcCheck::new(exp(false, true, &[(11, 11), (10, 10)]));
        read(&logo(), &tx35(), &mut |f| c.fact(f));
        assert_eq!(c.finish(), Ok(()));
    }

    #[test]
    fn stops_and_spindle_speeds_are_facts() {
        let (f, _) = facts(&l("G21\nS12000M03\nM0\nM1\nM5"), &ReadBack::default());
        assert_eq!(
            f,
            ["2: spindle on", "3: pause", "4: pause", "5: spindle off"]
        );
        let mut s = vec![];
        read(
            &l("G21\nS12000M03\nM3S14000"),
            &ReadBack::default(),
            &mut |f| {
                if let Fact::Spindle { s: v, .. } = f {
                    s.push(*v);
                }
            },
        );
        assert_eq!(s, [Some(12000.0), Some(14000.0)]);
    }

    #[test]
    fn the_t_numbers_are_the_programs_tools_in_order() {
        let e = atc(
            &GOOD.replace("T7 M6", "T6 M6"),
            exp(true, true, &[(5, 5), (7, 17)]),
        )
        .unwrap_err();
        assert!(
            e.contains("line 11") && e.contains("T6 is not a tool"),
            "{e}"
        );
        let e = atc(GOOD, exp(true, true, &[(7, 17), (5, 5)])).unwrap_err();
        assert!(
            e.contains("line 3") && e.contains("loads T5") && e.contains("T7"),
            "{e}"
        );
        let e = atc(
            &GOOD.replace("T7 M6", "M6"),
            exp(true, true, &[(5, 5), (7, 17)]),
        )
        .unwrap_err();
        assert!(e.contains("loads T5"), "{e}");
        let e = atc(
            &GOOD.replace("T5 M6", "M6"),
            exp(true, true, &[(5, 5), (7, 17)]),
        )
        .unwrap_err();
        assert!(e.contains("no T word"), "{e}");
        let e = atc(GOOD, exp(true, true, &[(5, 5), (7, 17), (5, 5)])).unwrap_err();
        assert!(e.contains("2 tool changes") && e.contains("3 times"), "{e}");
        let e = atc(GOOD, exp(true, true, &[(5, 5)])).unwrap_err();
        assert!(e.contains("T7 is not a tool"), "{e}");
    }

    #[test]
    fn scratch_buffer_read_preserves_comments_nan_precedence_and_m0_text() {
        // Mixed comments, nested parens, Marlin M0 text, G20+G21 on one line, G91+G90 on one line,
        // repeated axis words (first wins), and NaN/Inf detection outside comments.
        let prog = l(concat!(
            "(Pen: marker with NaN in comment)\n",
            "G20 G21 G91 G90 G0 Z5\n",
            "G0 X0 Y0\n",
            "G1 X10 X99 Y0 Z-1 F500 ; comment with inf\n",
            "M0 Change tool X999 Y999\n",
            "G1 X10 Y10\n",
            "G1 XNaN Y0\n",
            "G1 X0 YInf\n",
        ));
        let mut moves = Vec::new();
        let tr = read(&prog, &ReadBack::default(), &mut |f| {
            if let Fact::Move(m) = f {
                moves.push((m.line, m.to));
            }
        });
        assert_eq!(tr.cut_moves, 2, "only the two finite G1 lines are cuts");
        // Line 4: first X (10.0) wins over second X (99.0); G21 overrides G20 -> mm.
        assert_eq!(moves[2], (4, [Some(10.0), Some(0.0), Some(-1.0)]));
        // Line 5 (M0 ...) must not emit a move from its operator message.
        assert_eq!(moves[3], (6, [Some(10.0), Some(10.0), Some(-1.0)]));
        assert!(
            tr.hazards
                .iter()
                .any(|h| h.contains("line 7") && h.contains("not a number")),
            "{:?}",
            tr.hazards
        );
    }
}
