//! The G-code text played back as a list of steps, for the 3D preview: what the machine will do, in order, read from the text alone.
//!
//! Each step is a `Move` (the same record the generator keeps, so the simulation and the cutter animation work on either) plus an
//! `Info` saying which line of the text it comes from and what kind of step it is. Besides cuts and rapids there are steps that
//! take no distance: a wait (`G4`), a stop for the operator (`M0`, with its message), a tool in the spindle, the spindle starting or
//! stopping. Arcs (`G2`/`G3`) are cut into short straight pieces.
//!
//! What the text does not say is read from the comments the generator writes: `(Operation k: ...)` for the operation,
//! `(Tool: name)` for the tool in the spindle (an operation's second or detail tool shows in the move's `role`), `(Pass n)` and `(Pass n, levelling lap)`.
//! Lines it cannot place (machine coordinates with `G53`, relative moves, radius arcs) are listed in `unknown`, not guessed at.
//!
//! The independence rule (`docs/architecture/cam.md`): this module reads the final text and shares no code with `toolpath` or the posts, so a
//! mistake in the generator or a post shows in the preview instead of agreeing with itself. Where the work zero is, how a stop line
//! carries its message and how a tool's name looks in a comment are worked out here; `tests/independence.rs` fails on an import of
//! either. The move record itself is plain data in `moves`.
use crate::model::ProjectData;
use crate::motion::{Motion, Rates};
use crate::moves::Move;
use crate::role::ToolRole;
use crate::verify::Dwell;

/// Stock dimensions and work-zero frame as plain data for independent replay.
/// `replay` resolves `(ox, oy)` and `zt` itself from these fields without importing `toolpath` or `post`.
#[derive(Debug, Clone, PartialEq)]
pub struct StockFrame {
    pub width_mm: f64,
    pub height_mm: f64,
    pub thickness_mm: f64,
    /// XY zero key (`"ll"`, `"lr"`, `"ul"`, `"ur"`, `"c"`; anything else is lower-left).
    pub xy_zero: String,
    /// Z zero key (`"top"`, or table/bottom with `z_height_mm`).
    pub z_zero: String,
    pub z_height_mm: f64,
}

impl Default for StockFrame {
    fn default() -> Self {
        Self {
            width_mm: 0.0,
            height_mm: 0.0,
            thickness_mm: 0.0,
            xy_zero: "ll".into(),
            z_zero: "top".into(),
            z_height_mm: 0.0,
        }
    }
}

/// Raw tool names for one operation's roles; `replay` normalizes them itself to match comments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpTools {
    pub main: String,
    pub second: Option<String>,
    pub detail: Option<String>,
}

/// Minimal neutral inputs for independent G-code replay (no `ProjectData`, `Machine`, `Stock`, `post`, or `toolpath`).
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayContext {
    pub stock: StockFrame,
    /// Machine rapid rate, mm/min (clamped to >= 1.0 during replay).
    pub rapid_mm_min: f64,
    /// Machine time-correction multiplier.
    pub tsc: f64,
    /// Per-axis top speeds, mm/min (`f64::INFINITY` where unlimited).
    pub rates: Rates,
    /// Acceleration and junction deviation limits, when set.
    pub motion: Option<Motion>,
    /// Controller dwell unit for `G4 P`.
    pub dwell: Dwell,
    /// Per-operation tool names in operation order.
    pub op_tools: Vec<OpTools>,
}

impl Default for ReplayContext {
    fn default() -> Self {
        Self {
            stock: StockFrame::default(),
            rapid_mm_min: 1000.0,
            tsc: 1.0,
            rates: [f64::INFINITY; 3],
            motion: None,
            dwell: Dwell::Seconds,
            op_tools: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A rapid or a cut.
    Move,
    /// `G4`: seconds (read from `P`: seconds, or milliseconds on Marlin).
    Wait(f64),
    /// `M0`: the program stops until the operator resumes it; the message from the line's comment.
    Stop(String),
    /// A tool is in the spindle from here on (its name as the comment writes it).
    Tool(String),
    /// The spindle starts (`true`) or stops.
    Spindle(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    /// Index into the program's lines.
    pub line: usize,
    pub kind: Kind,
}

#[derive(Debug, Clone, Default)]
pub struct Replay {
    pub moves: Vec<Move>,
    /// One per move, same order.
    pub info: Vec<Info>,
    /// Lines that were not played because they cannot be placed in the work coordinates.
    pub unknown: Vec<usize>,
}

impl Replay {
    /// Index of the first step that comes from this line or a later one (where the preview should be when that line is "current").
    pub fn step_of_line(&self, line: usize) -> usize {
        self.info.partition_point(|i| i.line < line)
    }
}

fn number_prefix(l: &str) -> &str {
    let b = l.as_bytes();
    if b.first() == Some(&b'N') {
        let digits = b[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && b.get(1 + digits) == Some(&b' ') {
            return &l[digits + 2..];
        }
    }
    l
}

/// Gives back the room a replay's vectors hold beyond what they use when it is more than an eighth: the `Replay` is kept as long as
/// the preview shows it. Room reserved and never written was never resident, so this frees address space and the unused tail of a
/// vector that doubled, at the cost of one `realloc` (shrinking in place, or `mremap` for a large block).
fn trim<T>(v: &mut Vec<T>) {
    if v.capacity() - v.len() > v.len() / 8 {
        v.shrink_to_fit();
    }
}

/// Splits a line into its words and its comments (the text inside brackets, or after a semicolon),
/// reusing caller-owned scratch buffers to avoid per-line heap allocations on plain move lines.
fn split_into(
    line: &str,
    words: &mut Vec<(char, f64)>,
    comments: &mut Vec<String>,
    code_buf: &mut String,
    cur_comment: &mut String,
) {
    words.clear();
    comments.clear();
    let code: &str = if line.as_bytes().iter().any(|&b| b == b'(' || b == b';') {
        code_buf.clear();
        cur_comment.clear();
        let mut depth = 0u32;
        for (i, c) in line.char_indices() {
            match c {
                '(' => {
                    depth += 1;
                    if depth == 1 {
                        cur_comment.clear();
                    } else {
                        cur_comment.push(c);
                    }
                }
                ')' if depth > 0 => {
                    depth -= 1;
                    if depth == 0 {
                        comments.push(std::mem::take(cur_comment));
                    } else {
                        cur_comment.push(c);
                    }
                }
                ';' if depth == 0 => {
                    comments.push(line[i + 1..].trim().to_string());
                    break;
                }
                _ if depth > 0 => cur_comment.push(c),
                _ => code_buf.push(c),
            }
        }
        code_buf.as_str()
    } else {
        line
    };
    let b = code.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < b.len()
                && (b[j].is_ascii_digit() || b[j] == b'.' || b[j] == b'-' || b[j] == b'+')
            {
                j += 1;
            }
            if let Ok(v) = code[i + 1..j].parse::<f64>() {
                words.push((c.to_ascii_uppercase(), v));
            }
            i = j;
        } else {
            i += 1;
        }
    }
}

/// Where the job's XY zero is on the drawing, from the stock frame: the text's X0 Y0 is this point. `xy_zero` names a corner of the
/// stock, its first letter lower or upper (Y at 0 or at the stock's height), its second left or right (X at 0 or at the width); `c`
/// is the centre. Anything else is the lower-left corner.
fn work_zero(st: &StockFrame) -> (f64, f64) {
    match st.xy_zero.as_str() {
        "lr" => (st.width_mm, 0.0),
        "ul" => (0.0, st.height_mm),
        "ur" => (st.width_mm, st.height_mm),
        "c" => (st.width_mm / 2.0, st.height_mm / 2.0),
        _ => (0.0, 0.0),
    }
}

/// A tool's name as a comment in the text carries it, to know the tool a `(Tool: …)` comment names: an inch mark (`"` or `″`)
/// becomes `in`, a bracket `-` (it would end the comment), and only plain ASCII without control characters is left.
fn name_in_comment(name: &str) -> String {
    let mut s = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '"' | '″' => s.push_str("in"),
            '(' | ')' => s.push('-'),
            c if c.is_ascii() && !c.is_ascii_control() => s.push(c),
            _ => {}
        }
    }
    s
}

/// The message of a stop line (`M0`) whose comments give none: what follows the `M0` word, without the marks of a `;` comment
/// (`M0 ; message`) or a bracketed one (`M0 (message)`), or as it stands for a controller that shows everything after `M0`
/// (`M0 message`, Marlin). `None` when nothing follows.
fn stop_text(line: &str) -> Option<&str> {
    let rest = line.trim_end().strip_prefix("M0 ")?;
    if let Some(m) = rest.strip_prefix("; ") {
        return Some(m);
    }
    if let Some(m) = rest.strip_prefix('(') {
        return Some(m.strip_suffix(')').unwrap_or(m));
    }
    Some(rest).filter(|m| !m.is_empty())
}

/// The tool name in a `(Tool: name)` or `(Tool 2: name)` comment.
fn tool_in(comment: &str) -> Option<String> {
    let r = comment.strip_prefix("Tool")?;
    let r = r.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ');
    Some(r.strip_prefix(':')?.trim().to_string())
}

/// Builds a neutral [`ReplayContext`] from a project (core adapter).
pub fn context_from_project(data: &ProjectData) -> ReplayContext {
    let machine = data.machine.clone().unwrap_or_default();
    let st = &data.stock;
    let dwell = if (data.dwell_p_seconds() - 0.001).abs() < 1e-6 {
        Dwell::Milliseconds
    } else {
        Dwell::Seconds
    };
    let op_tools = data
        .ops
        .iter()
        .map(|o| {
            let name = |id: &str| {
                data.tools
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.name.clone())
                    .unwrap_or_default()
            };
            let roles = o.p.roles();
            OpTools {
                main: name(roles.main),
                second: roles.second.id().map(name),
                detail: roles.detail.map(name),
            }
        })
        .collect();
    ReplayContext {
        stock: StockFrame {
            width_mm: st.w,
            height_mm: st.h,
            thickness_mm: st.t,
            xy_zero: st.zr.clone(),
            z_zero: st.zm.clone(),
            z_height_mm: st.zh,
        },
        rapid_mm_min: machine.rapid,
        tsc: machine.tsc,
        rates: machine.rates(),
        motion: machine.motion(),
        dwell,
        op_tools,
    }
}

/// Plays `lines` (the generator's G-code for `data`, in mm or inches, numbered or not).
pub fn replay(lines: &[String], data: &ProjectData) -> Replay {
    replay_with_context(lines, &context_from_project(data))
}

/// Plays `lines` back using only the neutral [`ReplayContext`], independent of `ProjectData`, `Machine`, `post`, and `toolpath`.
pub fn replay_with_context(lines: &[String], ctx: &ReplayContext) -> Replay {
    let (rapid, tsc) = (ctx.rapid_mm_min.max(1.0), ctx.tsc);
    let rates = ctx.rates;
    let st = &ctx.stock;
    let (ox, oy) = work_zero(st);
    let zt = if st.z_zero == "top" {
        0.0
    } else {
        st.thickness_mm - st.z_height_mm
    };
    // seconds per unit of G4's P, as the controller reads it: milliseconds on Marlin, else seconds
    let p_secs = match ctx.dwell {
        Dwell::Milliseconds => 0.001,
        Dwell::Seconds | Dwell::None => 1.0,
    };
    // per operation: the labels of its tool, its second tool and its detail tool as comments carry them
    let labels: Vec<(String, Option<String>, Option<String>)> = ctx
        .op_tools
        .iter()
        .map(|o| {
            (
                name_in_comment(&o.main),
                o.second.as_deref().map(name_in_comment),
                o.detail.as_deref().map(name_in_comment),
            )
        })
        .collect();

    // Room for a move per line, the common case (one move per line of a move-heavy program), so the vectors are not copied as they
    // grow. A comment- or setup-heavy program makes far fewer moves than lines and an arc-heavy one more: `trim` at the end gives back
    // what is left over. (Measured against a reservation capped at 65,536: the capped one was 20-30 % slower on 520k move lines.)
    let first = lines.len();
    let mut r = Replay {
        moves: Vec::with_capacity(first),
        info: Vec::with_capacity(first),
        unknown: Vec::new(),
    };
    let mut ku = 1.0; // mm per program unit
    let mut pos = [ox, oy, f64::NAN];
    let (mut feed, mut mode) = (0.0f64, 0u8);
    let (mut op, mut pass, mut lap) = (0usize, 0usize, false);
    let mut tool = String::new();
    let mut w: Vec<(char, f64)> = Vec::with_capacity(16);
    let mut comments: Vec<String> = Vec::new();
    let mut code_buf = String::new();
    let mut cur_comment = String::new();
    let mut m_codes: Vec<i32> = Vec::new();
    for (li, raw) in lines.iter().enumerate() {
        let text = number_prefix(raw);
        if text.is_empty() {
            continue;
        }
        split_into(text, &mut w, &mut comments, &mut code_buf, &mut cur_comment);
        for c in &comments {
            if let Some(rest) = c.strip_prefix("Operation ") {
                if let Some(k) = rest
                    .split(':')
                    .next()
                    .and_then(|n| n.trim().parse::<usize>().ok())
                {
                    op = k.saturating_sub(1);
                    pass = 0;
                    lap = false;
                }
            } else if let Some(rest) = c.strip_prefix("Pass ") {
                let n_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
                if let Ok(n) = rest[..n_len].parse::<usize>() {
                    pass = n;
                    lap = rest.contains("levelling lap");
                }
            } else if let Some(name) = tool_in(c) {
                tool = name.clone();
                r.moves.push(zero(pos, op, pass, 0.0));
                r.info.push(Info {
                    line: li,
                    kind: Kind::Tool(name),
                });
            }
        }
        if w.is_empty() {
            continue;
        }
        let mut g_motion: Option<u8> = None;
        let (mut x, mut y, mut z, mut i_, mut j_, mut f, mut p_) =
            (None, None, None, None, None, None, None);
        m_codes.clear();
        let mut unplaceable = false;
        for &(c, v) in &w {
            match c {
                'G' => match v as i32 {
                    0 => g_motion = Some(0),
                    1 => g_motion = Some(1),
                    2 => g_motion = Some(2),
                    3 => g_motion = Some(3),
                    4 => m_codes.push(4),
                    20 => ku = 25.4,
                    21 => ku = 1.0,
                    17 | 40 | 49 | 54 | 80 | 90 | 94 => {}
                    _ => unplaceable = true, // G53, G91, G92, G28 ...: not placed
                },
                'M' => m_codes.push(v as i32 + 1000),
                'X' => x = Some(v),
                'Y' => y = Some(v),
                'Z' => z = Some(v),
                'I' => i_ = Some(v),
                'J' => j_ = Some(v),
                'F' => f = Some(v),
                'P' => p_ = Some(v),
                'R' => unplaceable = true,
                _ => {}
            }
        }
        if let Some(v) = f {
            feed = v * ku;
        }
        for &m in &m_codes {
            match m {
                4 => {
                    let secs = p_.unwrap_or(0.0).max(0.0) * p_secs;
                    r.moves.push(zero(pos, op, pass, secs / 60.0));
                    r.info.push(Info {
                        line: li,
                        kind: Kind::Wait(secs),
                    });
                }
                1003 | 1004 => {
                    r.moves.push(zero(pos, op, pass, 0.0));
                    r.info.push(Info {
                        line: li,
                        kind: Kind::Spindle(true),
                    });
                }
                1005 => {
                    r.moves.push(zero(pos, op, pass, 0.0));
                    r.info.push(Info {
                        line: li,
                        kind: Kind::Spindle(false),
                    });
                }
                1000 | 1001 => {
                    let msg = comments
                        .iter()
                        .find(|c| !c.is_empty())
                        .cloned()
                        .or_else(|| stop_text(text.trim()).map(String::from))
                        .unwrap_or_default();
                    r.moves.push(zero(pos, op, pass, 0.0));
                    r.info.push(Info {
                        line: li,
                        kind: Kind::Stop(msg),
                    });
                }
                _ => {}
            }
        }
        let has_axes = x.is_some() || y.is_some() || z.is_some();
        if let Some(g) = g_motion {
            mode = g;
        }
        if !has_axes {
            if unplaceable {
                r.unknown.push(li);
            }
            continue;
        }
        if unplaceable || (!comments.is_empty() && text.contains("G53")) {
            r.unknown.push(li);
            continue;
        }
        let to = [
            x.map_or(pos[0], |v| v * ku + ox),
            y.map_or(pos[1], |v| v * ku + oy),
            z.map_or(pos[2], |v| v * ku - zt),
        ];
        if pos[2].is_nan() {
            pos[2] = if to[2].is_nan() { 0.0 } else { to[2] };
        }
        let to = [to[0], to[1], if to[2].is_nan() { pos[2] } else { to[2] }];
        // the tool of this move, told by the name in the text (its own mapping, not `ToolRole::tool_id`): the second tool of the
        // operation (inlay floor, relief roughing) or its detail tool when the name is theirs and not the operation's tool's
        let det = labels
            .get(op)
            .is_some_and(|(t1, _, t3)| t3.as_ref().is_some_and(|t3| *t3 == tool && *t1 != tool));
        let alt = !det
            && labels.get(op).is_some_and(|(t1, t2, _)| {
                t2.as_ref().is_some_and(|t2| *t2 == tool && *t1 != tool)
            });
        let role = if det {
            ToolRole::Detail
        } else if alt {
            ToolRole::Second
        } else {
            ToolRole::Main
        };
        let cut = mode != 0;
        // a rapid ends the pass: the cuts after it say their pass again
        if !cut {
            pass = 0;
            lap = false;
        }
        let asked = if cut { feed } else { rapid };
        let mut emit_seg = |pos: &mut [f64; 3], q: [f64; 3]| {
            let d = ((q[0] - pos[0]).powi(2) + (q[1] - pos[1]).powi(2) + (q[2] - pos[2]).powi(2))
                .sqrt();
            if d > 0.0 {
                let speed = crate::motion::cap_speed(&rates, asked, *pos, q);
                let secs_per_mm = if speed > 0.0 { tsc / speed } else { 0.0 };
                r.moves.push(Move {
                    from: *pos,
                    to: q,
                    cut,
                    dt: d * secs_per_mm,
                    feed: speed,
                    stop: false,
                    pass,
                    op,
                    role,
                    lap: lap && cut,
                });
                r.info.push(Info {
                    line: li,
                    kind: Kind::Move,
                });
            }
            *pos = q;
        };
        if (mode == 2 || mode == 3) && (i_.is_some() || j_.is_some()) {
            let start = pos;
            let (cx, cy) = (
                start[0] + i_.unwrap_or(0.0) * ku,
                start[1] + j_.unwrap_or(0.0) * ku,
            );
            let rad = ((start[0] - cx).powi(2) + (start[1] - cy).powi(2)).sqrt();
            let a0 = (start[1] - cy).atan2(start[0] - cx);
            let a1 = (to[1] - cy).atan2(to[0] - cx);
            let tau = std::f64::consts::TAU;
            // G2 turns clockwise (the angle falls), G3 counter-clockwise; the same start and end is a full circle
            let mut sweep = a1 - a0;
            if mode == 2 {
                while sweep >= 0.0 {
                    sweep -= tau;
                }
                if (to[0] - start[0]).abs() < 1e-9 && (to[1] - start[1]).abs() < 1e-9 {
                    sweep = -tau;
                }
            } else {
                while sweep <= 0.0 {
                    sweep += tau;
                }
                if (to[0] - start[0]).abs() < 1e-9 && (to[1] - start[1]).abs() < 1e-9 {
                    sweep = tau;
                }
            }
            // pieces short enough that the chord stays within 0.01 mm of the curve
            let step = if rad > 0.02 {
                2.0 * (1.0 - 0.01 / rad).clamp(-1.0, 1.0).acos()
            } else {
                0.5
            }
            .clamp(0.02, 0.5);
            let n = ((sweep.abs() / step).ceil() as usize).max(1);
            for k in 1..=n {
                let t = k as f64 / n as f64;
                let a = a0 + sweep * t;
                let q = if k == n {
                    to
                } else {
                    [
                        cx + rad * a.cos(),
                        cy + rad * a.sin(),
                        start[2] + (to[2] - start[2]) * t,
                    ]
                };
                emit_seg(&mut pos, q);
            }
        } else {
            emit_seg(&mut pos, to);
        }
    }
    // with an acceleration set, the moves take what the machine really needs
    if let Some(m) = ctx.motion {
        crate::motion::retime(&mut r.moves, &m, tsc);
    }
    trim(&mut r.moves);
    trim(&mut r.info);
    r
}

/// A step that takes no distance: `dt` minutes of waiting, or (almost) none. Every step takes a moment, so the times at which steps end
/// are all different and a stop can be told from the step after it.
fn zero(pos: [f64; 3], op: usize, pass: usize, dt: f64) -> Move {
    let at = [pos[0], pos[1], if pos[2].is_nan() { 0.0 } else { pos[2] }];
    Move {
        from: at,
        to: at,
        cut: false,
        dt: dt.max(1e-7),
        feed: 0.0,
        stop: true,
        pass,
        op,
        role: ToolRole::Main,
        lap: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_work_zero_is_the_corner_the_stock_names() {
        let mut st = StockFrame {
            width_mm: 300.0,
            height_mm: 200.0,
            thickness_mm: 12.0,
            xy_zero: String::new(),
            z_zero: "top".into(),
            z_height_mm: 0.0,
        };
        for (zr, want) in [
            ("ll", (0.0, 0.0)),
            ("lr", (300.0, 0.0)),
            ("ul", (0.0, 200.0)),
            ("ur", (300.0, 200.0)),
            ("c", (150.0, 100.0)),
            ("", (0.0, 0.0)),
            ("xx", (0.0, 0.0)),
        ] {
            st.xy_zero = zr.into();
            assert_eq!(work_zero(&st), want, "{zr:?}");
        }
    }

    #[test]
    fn a_tool_name_is_matched_as_a_comment_carries_it() {
        assert_eq!(name_in_comment("6 mm flat end mill"), "6 mm flat end mill");
        assert_eq!(name_in_comment("1/4\" V-bit (60°)"), "1/4in V-bit -60-");
        assert_eq!(name_in_comment("3″ ball\tnose é"), "3in ballnose ");
    }

    #[test]
    fn a_stop_message_is_read_in_each_form_a_controller_shows() {
        assert_eq!(
            stop_text("M0 ; Change tool to 3 mm"),
            Some("Change tool to 3 mm")
        );
        assert_eq!(stop_text("M0 (Flip the stock)"), Some("Flip the stock"));
        assert_eq!(stop_text("M0 (unclosed"), Some("unclosed"));
        assert_eq!(
            stop_text("M0 Change tool to 3 mm  "),
            Some("Change tool to 3 mm")
        );
        assert_eq!(stop_text("M0"), None);
        assert_eq!(stop_text("M0   "), None);
        assert_eq!(
            stop_text("M1 Look"),
            None,
            "the text after the word is read on M0 only (an M1 gives its message in a comment)"
        );
        assert_eq!(stop_text("G0 X0"), None);
    }

    #[test]
    fn replay_keeps_little_unused_room_for_any_program_shape() {
        let d = crate::shapes::blank_project().data;
        let mut comments: Vec<String> = vec!["G21 G90".into(), "G0 Z5".into()];
        comments.extend((0..100_000).map(|k| {
            if k % 50 == 0 {
                format!("G1 X{} F500", k % 97)
            } else {
                format!("(note {k})")
            }
        }));
        let mut arcs: Vec<String> = vec!["G21 G90".into(), "G0 X0 Y0 Z0".into()];
        arcs.extend((0..2_000).map(|k| {
            if k % 2 == 0 {
                "G3 X-5 Y5 I-5 J0 F800".to_string()
            } else {
                "G2 X0 Y0 I0 J-5".to_string()
            }
        }));
        let mut plain: Vec<String> = vec!["G21 G90".into(), "G0 Z5".into()];
        plain.extend((0..100_000).map(|k| format!("G1 X{} Y{} F800", k % 100, k % 7)));
        for (name, lines) in [
            ("comment-heavy", &comments),
            ("arc-heavy", &arcs),
            ("move-heavy", &plain),
        ] {
            let rp = replay(lines, &d);
            assert!(!rp.moves.is_empty(), "{name}");
            for (len, cap) in [
                (rp.moves.len(), rp.moves.capacity()),
                (rp.info.len(), rp.info.capacity()),
            ] {
                assert!(cap - len <= len / 8, "{name}: {len} used of {cap} kept");
            }
        }
    }

    #[test]
    fn scratch_buffer_replay_handles_comments_arcs_and_g53() {
        let d = crate::shapes::blank_project().data;
        let lines: Vec<String> = vec![
            "(Operation 1: Test)".into(),
            "(Tool: 6 mm flat)".into(),
            "(Pass 1)".into(),
            "G21 G90 G0 Z5.0".into(),
            "G0 X0.0 Y0.0".into(),
            "M3 S12000".into(),
            "G1 Z-1.0 F300".into(),
            "G1 X10.0 Y0.0 F800 (cut ; semi)".into(),
            "G2 X10.0 Y0.0 I-5.0 J0.0".into(),
            "G53 G0 Z0.0".into(),
            "M0 ; Flip stock".into(),
            "M5".into(),
        ];
        let rp = replay(&lines, &d);
        assert_eq!(rp.unknown, vec![9], "G53 line is recorded as unknown");
        assert!(rp
            .info
            .iter()
            .any(|i| matches!(&i.kind, Kind::Stop(s) if s == "Flip stock")));
        assert!(
            rp.moves.iter().filter(|m| m.cut).count() > 20,
            "arc is subdivided into chord segments"
        );
        let last_cut = rp.moves.iter().rev().find(|m| m.cut).unwrap();
        assert!((last_cut.to[0] - 10.0).abs() < 1e-6 && last_cut.to[1].abs() < 1e-6);
    }
}
