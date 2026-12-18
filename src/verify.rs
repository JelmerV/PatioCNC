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

/// Plain English formatter (no locale table; used when running independent verification without `i18n`).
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
    /// The same problems, one per entry of `hazards` and in its order: what kind, on which line, how many lines.
    pub found: Vec<Hazard>,
}

/// What kind of problem the reader found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HazardKind {
    /// A value that is not a number.
    NotANumber,
    /// A cutting move while the spindle is off.
    SpindleOff,
    /// A cutting move with no feed rate set.
    NoFeed,
    /// The spindle started with no speed.
    NoSpeed,
    /// A sideways move before the tool's height is set.
    NoFirstLift,
    /// The program ends with the spindle running.
    SpindleRunning,
}

/// One kind of problem the reader found ([`Trace::found`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hazard {
    pub kind: HazardKind,
    /// The first 1-based line it happens on; `None` for the program as a whole (the spindle left running).
    pub line: Option<usize>,
    /// How many lines have it.
    pub count: usize,
}

/// Why the read-back refused a program (the cross-check or the tool-changer checks): the sentence, and where in the text and the
/// program it happened when known. Reads as its sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// 1-based line of the text.
    pub line: Option<usize>,
    /// Index of the program event the text should have written, when the check knows it.
    pub event: Option<usize>,
    pub text: String,
}

impl Failure {
    /// A refusal of text line `line` (1-based), the line its sentence names.
    pub fn at_line(line: usize, text: String) -> Self {
        Failure {
            line: Some(line),
            event: None,
            text,
        }
    }
    /// A refusal of the text as a whole (no one line).
    pub fn new(text: String) -> Self {
        Failure {
            line: None,
            event: None,
            text,
        }
    }
}

impl std::ops::Deref for Failure {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

#[derive(Default)]
struct Found {
    first: usize,
    count: usize,
}

/// Read the program. `lines` are the lines of the finished G-code, as written to the file.
pub fn trace(lines: &[String]) -> Trace {
    trace_with(lines, &CORE_I18N)
}

/// [`trace`] formatting hazard text with `translator`.
pub fn trace_with(lines: &[String], translator: &dyn Translator) -> Trace {
    read_with(lines, &ReadBack::default(), &mut |_| {}, translator)
}

/// Read the program written by a post described by `rb`, and tell `sink` what each line does ([`Fact`]).
pub fn read(lines: &[String], rb: &ReadBack, sink: &mut dyn FnMut(&Fact)) -> Trace {
    read_with(lines, rb, sink, &CORE_I18N)
}

/// [`read`] formatting hazard text with `translator`.
pub fn read_with(
    lines: &[String],
    rb: &ReadBack,
    sink: &mut dyn FnMut(&Fact),
    translator: &dyn Translator,
) -> Trace {
    read_until_with(lines, rb, sink, &|| false, translator).unwrap_or_default()
}

/// Lines [`read_until`] reads between two looks at its `stop` (well under a millisecond of reading).
const STOP_EVERY: usize = 4096;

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

/// [`read_until`] formatting hazard text with `translator`.
pub fn read_until_with(
    lines: &[String],
    rb: &ReadBack,
    sink: &mut dyn FnMut(&Fact),
    stop: &dyn Fn() -> bool,
    translator: &dyn Translator,
) -> Option<Trace> {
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
        if n % STOP_EVERY == 0 && stop() {
            return None;
        }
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
    Some(t.finish(found, translator))
}
impl Trace {
    fn finish(mut self, found: Vec<(&'static str, Found)>, t: &dyn Translator) -> Trace {
        for (kind, f) in found {
            let more = if f.count > 1 {
                t.tr_n(
                    f.count as u64 - 1,
                    " ({n} more line like it)",
                    " ({n} more lines like it)",
                )
            } else {
                String::new()
            };
            let (msg, k) = match kind {
                "nan" => (t.tr_f("⚠ G-code line {line}: a value that is not a number{more}. Do not run this program.", &[("line", &f.first), ("more", &more)]), HazardKind::NotANumber),
                "spindle" => (t.tr_f("⚠ G-code line {line}: a cutting move while the spindle is off{more}.", &[("line", &f.first), ("more", &more)]), HazardKind::SpindleOff),
                "feed" => (t.tr_f("⚠ G-code line {line}: a cutting move with no feed rate set{more}. Most controllers stop with an error.", &[("line", &f.first), ("more", &more)]), HazardKind::NoFeed),
                "s0" => (t.tr_f("⚠ G-code line {line}: the spindle is started with no speed (S){more}.", &[("line", &f.first), ("more", &more)]), HazardKind::NoSpeed),
                "nolift" => (t.tr_f("⚠ G-code line {line}: the first sideways move comes before the program has set the tool's height{more}: raise the tool clear of the stock and clamps before you start.", &[("line", &f.first), ("more", &more)]), HazardKind::NoFirstLift),
                "running" => (t.tr("⚠ The program ends with the spindle still running (no M5, M2 or M30 after the last M3).").to_string(), HazardKind::SpindleRunning),
                _ => continue,
            };
            self.hazards.push(msg);
            self.found.push(Hazard {
                kind: k,
                line: (k != HazardKind::SpindleRunning).then_some(f.first),
                count: f.count,
            });
        }
        self
    }
}

/// The problems of a program, as warnings for the Notes tab.
pub fn hazards(lines: &[String]) -> Vec<String> {
    trace(lines).hazards
}

/// [`hazards`] formatting hazard text with `translator`.
pub fn hazards_with(lines: &[String], translator: &dyn Translator) -> Vec<String> {
    trace_with(lines, translator).hazards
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
pub struct AtcCheck<'t> {
    exp: AtcExpect,
    tr: &'t dyn Translator,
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
    fails: Vec<Failure>,
}

impl AtcCheck<'static> {
    pub fn new(exp: AtcExpect) -> Self {
        Self::new_with(exp, &CORE_I18N)
    }
}

impl<'t> AtcCheck<'t> {
    /// [`AtcCheck::new`] with the failure texts in `tr`'s language; `tr` may be built at run time (a loaded locale table).
    pub fn new_with(exp: AtcExpect, tr: &'t dyn Translator) -> Self {
        AtcCheck {
            exp,
            tr,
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

    fn fail(&mut self, line: usize, msg: String) {
        self.fails.push(Failure::at_line(line, msg));
    }

    /// Every failure so far, in the order of the text.
    pub fn failures(&self) -> &[Failure] {
        &self.fails
    }

    /// A move, a spindle start or a stop for the operator: what comes after is no longer "right before" an `M6`.
    fn settle(&mut self) {
        self.stops = 0;
        self.idle_stop = None;
    }

    pub fn fact(&mut self, f: &Fact) {
        let tr = self.tr;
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
                    return self.fail(*line, tr.tr_f("G-code line {line} ({text}): T{t} is not a tool of this program (its tools are {want}).", &[("line", line), ("text", &text.trim()), ("t", number), ("want", &want)]));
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
                            self.fail(*line, tr.tr_f("G-code line {line} ({text}): M6 (tool change) while the spindle runs (started on line {on}, no M5 since). The post's stop_spindle_before_tool_change is on: write M5 before M6.", &[("line", line), ("text", &text), ("on", &on)]));
                        } else if let Some(at) = self.idle_stop {
                            self.fail(*line, tr.tr_f("G-code line {line} ({text}): the M5 on line {at} stops a spindle that is not running (stopped already, or never started) right before this M6. One M5 when the spindle runs, none when it does not: the post writes the stop twice.", &[("line", line), ("text", &text), ("at", &at)]));
                        }
                    }
                    Some(false) if self.stops > 0 => {
                        self.fail(*line, tr.tr_f("G-code line {line} ({text}): M5 right before this M6, but the post's stop_spindle_before_tool_change is off (the controller's tool-change macro stops the spindle): leave the M5 out, or turn the property on.", &[("line", line), ("text", &text)]));
                    }
                    _ => {}
                }
                self.settle();
                self.started = None;
                let Some(&(number, offset)) = self.exp.tools.get(k) else {
                    return self.fail(*line, tr.tr_f("G-code line {line} ({text}): an M6 (tool change) the program does not have (it changes tools {n} times).", &[("line", line), ("text", &text), ("n", &self.exp.tools.len())]));
                };
                match self.tool {
                    Some((t, _)) if t == number as f64 => {}
                    Some((t, tl)) => self.fail(*line, tr.tr_f("G-code line {line} ({text}): M6 loads T{t} (line {tl}), but the program changes to T{want} here.", &[("line", line), ("text", &text), ("t", &t), ("tl", &tl), ("want", &number)])),
                    None => self.fail(*line, tr.tr_f("G-code line {line} ({text}): M6 with no T word before it; the program changes to T{want} here.", &[("line", line), ("text", &text), ("want", &number)])),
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
                    self.fail(*line, tr.tr_f("G-code line {line} ({text}): the spindle is started again at the same speed (started on line {at}, with no M5 or M6 since): the post starts it twice for one tool.", &[("line", line), ("text", &text.trim()), ("at", &at)]));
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
                        self.fail(*line, tr.tr_f("G-code line {line} ({text}): G43 with {got}, but this tool's length offset is H{want}.", &[("line", line), ("text", &text.trim()), ("got", &got), ("want", &want)]));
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
                    self.fail(m.line, tr.tr_f("G-code line {line} ({text}): a Z move after the M6 on line {at} with no G43 H{want} (length offset) before it.", &[("line", &m.line), ("text", &m.text.trim()), ("at", &at), ("want", &want)]));
                } else if self.exp.length_offset && !self.z_free && self.changes == 0 && z {
                    self.z_free = true;
                    self.fail(m.line, tr.tr_f("G-code line {line} ({text}): a Z move in work coordinates before the first tool change and its G43 (length offset): no tool length is applied yet, so the height is off by the tool's length. Lift in machine coordinates (G53 G0 Z0) until the first tool change has set its offset.", &[("line", &m.line), ("text", &m.text.trim())]));
                }
                if let (Some(at), true) = (self.approach, z) {
                    self.approach = None;
                    if m.written != 4 {
                        self.fail(m.line, tr.tr_f("G-code line {line} ({text}): Z moves together with X or Y after the M6 on line {at}. After a tool change the tool stands at the changer's height: move X and Y first, then Z alone.", &[("line", &m.line), ("text", &m.text.trim()), ("at", &at)]));
                    }
                }
                if m.motion != Motion::Rapid && !m.spindle && !m.pen {
                    self.fail(
                        m.line,
                        tr.tr_f(
                            "G-code line {line} ({text}): a cutting move while the spindle is off.",
                            &[("line", &m.line), ("text", &m.text.trim())],
                        ),
                    );
                }
            }
        }
    }

    /// The first failure, or that every tool change of the program was in the text.
    pub fn finish(self) -> Result<(), Failure> {
        if let Some(e) = self.fails.into_iter().next() {
            return Err(e);
        }
        if self.changes < self.exp.tools.len() {
            return Err(Failure::new(self.tr.tr_f(
                "The G-code has {got} tool changes (M6), but the program changes tools {n} times.",
                &[("got", &self.changes), ("n", &self.exp.tools.len())],
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
