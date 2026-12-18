//! "What will this do?": a few plain lines about a generated program, read from the G-code itself and the project, for the person
//! standing at the machine: where the zero is, what the first moves do, which tools it asks for, how deep and how long, how it ends.
//!
//! The text is read word by word, with or without spaces between the words (`G0 X10 Y-2.5` as the built-ins write it, `G0X78.413Y21.588`,
//! `M06T10`, `S18000M03` and `M3S14000` as a tool-changer post such as the TX-35 writes it), lines that continue the last motion
//! without a G (`X23.000`), comments and the message of a stop left out.
use crate::i18n::{tr, tr_f, tr_n};
use crate::model::ProjectData;
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::toolpath::Output;
use crate::Units;

/// One line of the summary. `warn` marks something to do or look at before starting.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub label: &'static str,
    pub text: String,
    pub warn: bool,
}

fn row(label: &'static str, text: impl Into<String>, warn: bool) -> Row {
    Row {
        label,
        text: text.into(),
        warn,
    }
}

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

fn strip_number(l: &str) -> &str {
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
#[derive(Debug, Clone, PartialEq)]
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

/// Whether the operation writes anything: it has shapes, or it is a relief. An operation with no shapes is skipped by the generator (as it is
/// in a file of a split program, where the other operations keep their place in the list but have no shapes), so the summary leaves it out.
fn runs(data: &ProjectData, o: &crate::model::Operation) -> bool {
    if matches!(o.p.kind, OpKind::Relief | OpKind::Photo) {
        data.relief.is_some()
    } else {
        data.loops.iter().any(|l| l.uses_operation(o.id))
    }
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
        .filter_map(|m| m.strip_prefix("Change tool to "))
        .map(|m| m.split(", then").next().unwrap_or("").to_string())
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
        .filter(|m| !m.starts_with("Change tool to "))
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
    inspect_text_until(lines, program, wcs, &|| false).unwrap_or(TextSummary {
        zero_comment: None,
        selects_wcs: false,
        first_xy: None,
        lifted_before_first_xy: false,
        spindle_start: None,
        spindle_by_hand: false,
        plotter: false,
        stop_tool_changes: vec![],
        m6_changes: 0,
        racked: vec![],
        pauses: vec![],
        deepest_cut_z: None,
        end_lift_z: None,
        end_spindle_stop: false,
        end_park_xy: None,
    })
}

pub fn describe(data: &ProjectData, out: &Output, units: Units, piece: bool) -> Vec<Row> {
    describe_until(data, out, units, piece, &|| false).unwrap_or_default()
}

/// [`describe`] that gives up when `stop` says so (the generator's cancellation): `None` then. It reads the whole program, so it
/// asks `stop` every few thousand lines.
fn describe_until(
    data: &ProjectData,
    out: &Output,
    units: Units,
    piece: bool,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<Row>> {
    let un = units.name();
    let wcs = data.wcs_name();
    let ts = inspect_text_until(&out.lines, &out.program, wcs, stop)?;
    let mut rows = Vec::new();

    // zero: the header comment says it, for the main piece and for a plug piece alike; a post that writes no comments: the project
    let zero = ts.zero_comment.or_else(|| {
        (out.comments == crate::post::CommentStyle::None && !piece)
            .then(|| crate::toolpath::zero_text(&data.stock, units))
    });
    if let Some(z) = zero {
        // "in G54" only when the program selects it: a post without coordinate systems (Marlin, zero set with G92) writes none
        rows.push(row(
            tr("Zero"),
            if ts.selects_wcs {
                tr_f("{zero}, in {wcs}", &[("zero", &z), ("wcs", &wcs)])
            } else {
                z
            },
            false,
        ));
    }

    // the first sideways move with no lift before it: the tool goes wherever it stands
    if ts.first_xy.is_some() && !ts.lifted_before_first_xy {
        rows.push(row(tr("Before you start"), tr("Raise the tool clear of the stock and clamps. The program does not lift first: its first move travels sideways at the height the tool is at."), true));
    }

    // start: spindle (M3 S12000, M3S14000, S18000M03), dwell, first move
    if let Some(start) = &ts.spindle_start {
        let mut t = match &start.rpm {
            Some(r) => tr_f("Starts the spindle at {rpm} rpm", &[("rpm", r)]),
            None => tr("Starts the spindle").to_string(),
        };
        if let Some(w) = start.wait_p {
            t += &tr_f(" and waits {s} s", &[("s", &w)]);
        }
        if let Some(xy) = &ts.first_xy {
            t += &tr_f(", then moves to {xy}", &[("xy", xy)]);
        }
        rows.push(row(tr("Start"), t + ".", false));
    }

    // Marlin without spindle control: the operator runs it
    if ts.spindle_by_hand {
        rows.push(row(tr("Spindle"), tr("Not run by the program: it stops (M0) to ask you to start it at the speed shown, and again before a tool change and at the end to stop it. There is no work coordinate system: jog to the zero of the job and set it with G92 X0 Y0 Z0 first.").to_string(), true));
    }

    // a pen plotter: nothing spins
    let plotter = ts.plotter;
    if plotter {
        rows.push(row(tr("Spindle"), tr("Stays off: the pen draws. Put the paper under it, set Z0 on the paper's surface, and make sure the pen is held so that it can lift and lower by Z alone.").to_string(), false));
    }

    // tools: the names from the operations, and where the program stops for a change
    let mut names: Vec<String> = Vec::new();
    if !piece {
        let mut add = |id: &str| {
            if let Some(t) = data.tools.iter().find(|t| t.id == id) {
                if !names.contains(&t.name) {
                    names.push(t.name.clone());
                }
            }
        };
        for (i, o) in data.ops.iter().enumerate().filter(|(_, o)| runs(data, o)) {
            if o.p.kind == OpKind::Relief {
                if !o.p.r_off {
                    if let Some(t) = &o.p.tool2 {
                        add(t);
                    }
                }
                if !o.p.f_off {
                    add(&o.p.tool);
                }
            } else if let Some(t) = o.p.roles().flat_mill() {
                if out
                    .moves
                    .iter()
                    .any(|m| m.op == i && m.role == ToolRole::Second && m.cut)
                {
                    add(t);
                }
                add(&o.p.tool);
            } else {
                add(&o.p.tool);
                if matches!(o.p.kind, OpKind::Inlay | OpKind::Plug) {
                    if let Some(t) = &o.p.tool2 {
                        add(t);
                    }
                }
                if o.p.kind == OpKind::Pocket {
                    if let Some(t) = &o.p.rest {
                        add(t);
                    }
                }
            }
        }
    }
    let stops = &ts.stop_tool_changes;
    let changes = stops.len().max(ts.m6_changes);
    let racked = &ts.racked;
    if !racked.is_empty() && !piece {
        names = vec![racked
            .iter()
            .map(|rt| {
                let mut x = format!("T{}", rt.number);
                if !rt.name.is_empty() {
                    x += &format!(" {}", rt.name);
                }
                if let Some(s) = &rt.rpm {
                    x += &tr_f(" at {rpm} rpm", &[("rpm", s)]);
                }
                if let Some(h) = rt.offset.filter(|&h| h != rt.number) {
                    x += &format!(" (H{h})");
                }
                x
            })
            .collect::<Vec<_>>()
            .join(tr(", then "))];
    }
    let mut t = if names.is_empty() {
        String::new()
    } else {
        names.join(", ")
    };
    if changes == 0 {
        if !t.is_empty() {
            t += tr(". No tool change.");
        }
    } else if !stops.is_empty() {
        if !t.is_empty() {
            t += ". ";
        }
        t += &crate::i18n::tr_nf(
            changes as u64,
            "The program pauses {n} time for you to change the tool (to {tools}).",
            "The program pauses {n} times for you to change the tool (to {tools}).",
            &[("tools", &stops.join(tr(", then ")))],
        );
    } else {
        if !t.is_empty() {
            t += ". ";
        }
        t += &tr_n(
            changes as u64,
            "{n} tool change (M6).",
            "{n} tool changes (M6).",
        );
    }
    if !t.is_empty() {
        rows.push(row(tr("Tools"), t, false));
    }
    if !stops.is_empty() {
        rows.push(row(tr("At a tool change"), tr("Touch off Z0 again with the new tool before you resume: the controller does not know how long each tool is."), true));
    }
    if !racked.is_empty() {
        let slots = racked
            .iter()
            .map(|rt| match rt.offset {
                Some(h) => format!("T{}/H{h}", rt.number),
                None => format!("T{}", rt.number),
            })
            .collect::<Vec<_>>()
            .join(", ");
        rows.push(row(tr("Tool rack"), tr_f("The machine changes the tools itself and applies each tool's length offset (G43 H). Before you start, check that every tool is in its slot and its length is measured into its offset ({slots}): every depth after a tool change depends on it.", &[("slots", &slots)]), true));
    }

    // pauses the operator asked for (a tool change has its own row); a post that writes no comments writes a bare M0
    let pauses: Vec<String> = ts
        .pauses
        .iter()
        .map(|p| match p {
            Some(m) => format!("\u{201c}{m}\u{201d}"),
            None => tr("an M0 with no message").to_string(),
        })
        .collect();
    if !pauses.is_empty() {
        let n = pauses.len() as u64;
        let text = if plotter {
            crate::i18n::tr_nf(
                n,
                "The program stops {n} time: {what}. Resume it when you are ready.",
                "The program stops {n} times: {what}. Resume it when you are ready.",
                &[("what", &pauses.join(", "))],
            )
        } else {
            crate::i18n::tr_nf(n, "The program stops {n} time with the spindle off: {what}. Resume it when you are ready; the spindle starts again by itself.", "The program stops {n} times with the spindle off: {what}. Resume it when you are ready; the spindle starts again by itself.", &[("what", &pauses.join(", "))])
        };
        rows.push(row(tr("Pauses"), text, false));
    }

    // how deep, how much, how long
    let k = units.factor();
    let mut t = String::new();
    if let Some(deepest) = ts.deepest_cut_z {
        let z: [(&str, &dyn std::fmt::Display); 2] =
            [("z", &crate::toolpath::num(deepest)), ("un", &un)];
        t += &if plotter {
            tr_f("Pen down at Z {z} {un}. ", &z)
        } else {
            tr_f("Down to Z {z} {un}. ", &z)
        };
    }
    let len = crate::toolpath::num(crate::toolpath::to_fixed(
        out.cut_len_mm / k,
        if k == 1.0 { 0 } else { 1 },
    ));
    let all: [(&str, &dyn std::fmt::Display); 3] = [
        ("len", &len),
        ("un", &un),
        ("time", &duration(out.time_min)),
    ];
    t += &if plotter {
        tr_f("{len} {un} of drawing, about {time} in all.", &all)
    } else {
        tr_f("{len} {un} of cutting, about {time} in all.", &all)
    };
    rows.push(row(
        if plotter {
            tr("Drawing")
        } else {
            tr("Cutting")
        },
        t,
        false,
    ));

    // the end: the last lift, the spindle stop and the park among the last six lines
    let mut t = Vec::new();
    if let Some(z) = ts.end_lift_z {
        t.push(tr_f(
            "lifts to Z {z} {un}",
            &[("z", &crate::toolpath::num(z)), ("un", &un)],
        ));
    }
    if ts.end_spindle_stop {
        t.push(tr("stops the spindle").into());
    }
    if let Some(xy) = &ts.end_park_xy {
        t.push(tr_f("goes to {xy}", &[("xy", xy)]));
    }
    if !t.is_empty() {
        let mut s = t.join(", ");
        if let Some(c) = s.chars().next() {
            s = c.to_uppercase().collect::<String>() + &s[c.len_utf8()..];
        }
        rows.push(row(tr("End"), s + ".", false));
    }

    // air cut: nothing is cut
    if !piece {
        let air: Vec<String> = data
            .ops
            .iter()
            .enumerate()
            .filter(|(_, o)| runs(data, o) && o.p.air)
            .map(|(i, _)| (i + 1).to_string())
            .collect();
        if !air.is_empty() {
            rows.push(row(
                tr("Air cut"),
                crate::i18n::tr_nf(
                    air.len() as u64,
                    "Operation {ops} runs lifted off the stock: its lowest move stays at least 2 mm above it, so nothing is cut.",
                    "Operations {ops} run lifted off the stock: their lowest moves stay at least 2 mm above it, so nothing is cut.",
                    &[("ops", &air.join(", "))],
                ),
                true,
            ));
        }
    }

    // Visibility is carried onto the copies and placed instances that actually cut.
    if !piece
        && (data.layers.iter().any(|l| l.hidden)
            || data.instances.iter().any(|i| i.hide)
            || data
                .loops
                .iter()
                .chain(data.parts.iter().flat_map(|p| &p.loops))
                .any(|l| l.hide))
    {
        let data = crate::expand::cutting(data);
        if data.layers.iter().any(|l| l.hidden) {
            let ops: Vec<String> =
                data.ops
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| {
                        o.p.kind != OpKind::Relief
                            && data.loops.iter().any(|l| {
                                l.uses_operation(o.id) && data.layer_hidden(data.layer_of(l))
                            })
                    })
                    .map(|(i, _)| (i + 1).to_string())
                    .collect();
            if !ops.is_empty() {
                rows.push(row(tr("Hidden layers"), crate::i18n::tr_nf(ops.len() as u64, "Operation {ops} cuts shapes on a hidden layer: hiding a layer only hides it from the drawing.", "Operations {ops} cut shapes on a hidden layer: hiding a layer only hides it from the drawing.", &[("ops", &ops.join(", "))]), true));
            }
        }
        if data.loops.iter().any(|l| l.hide) {
            let ops: Vec<String> = data
                .ops
                .iter()
                .enumerate()
                .filter(|(_, o)| {
                    o.p.kind != OpKind::Relief
                        && data.loops.iter().any(|l| {
                            l.uses_operation(o.id) && l.hide && !data.layer_hidden(data.layer_of(l))
                        })
                })
                .map(|(i, _)| (i + 1).to_string())
                .collect();
            if !ops.is_empty() {
                rows.push(row(tr("Hidden objects"), crate::i18n::tr_nf(ops.len() as u64, "Operation {ops} cuts hidden objects: hiding an object only hides it from the drawing.", "Operations {ops} cut hidden objects: hiding an object only hides it from the drawing.", &[("ops", &ops.join(", "))]), true));
            }
        }
    }

    Some(rows)
}

/// Writes the summary at the top of the program as comments, so whoever opens the file at the machine reads what it will do. The rows
/// are the ones of the "What this will do" box, in plain ASCII without brackets and wrapped to short lines. Nothing else in the
/// program changes (the comments are ignored by every sender and by the 3D replay).
pub fn add_header(out: &mut Output, data: &ProjectData, units: Units, piece: bool) {
    add_header_until(out, data, units, piece, &|| false);
}

/// [`add_header`] that gives up when `stop` says so (the generator's cancellation), leaving `out` as it was: false then.
pub(crate) fn add_header_until(
    out: &mut Output,
    data: &ProjectData,
    units: Units,
    piece: bool,
    stop: &dyn Fn() -> bool,
) -> bool {
    if out.comments == crate::post::CommentStyle::None {
        return true;
    }
    // always in English: the file may be read at a machine set to any language, and a G-code comment is plain ASCII
    let Some(rows) = crate::i18n::english(|| describe_until(data, out, units, piece, stop)) else {
        return false;
    };
    let mut head = vec!["(Summary, written by PatioCNC)".to_string()];
    for r in &rows {
        let text: String = crate::toolpath::tool_label(
            &r.text
                .replace(['\u{201c}', '\u{201d}'], "'")
                .replace('\u{2019}', "'"),
        );
        let mut first = true;
        let mut line = String::new();
        let mut flush = |line: &mut String, first: &mut bool| {
            let lab = if *first {
                format!(
                    "{}:",
                    if r.warn {
                        format!("{} (!)", r.label)
                    } else {
                        r.label.to_string()
                    }
                )
            } else {
                String::new()
            };
            head.push(format!("({lab:<24}{line})").replace("  )", " )"));
            line.clear();
            *first = false;
        };
        for w in text.split_whitespace() {
            if !line.is_empty() && line.len() + 1 + w.len() > 70 {
                flush(&mut line, &mut first);
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(w);
        }
        if !line.is_empty() {
            flush(&mut line, &mut first);
        }
    }
    let head: Vec<String> = head
        .into_iter()
        .filter_map(|l| crate::post::text::machine_line(out.comments, &l))
        .collect();
    // the header has no event: the source map shifts by its length (`Output::insert_lines`); numbered lines are numbered again from N10
    let numbered = out.numbered;
    if numbered {
        for l in out.lines.iter_mut() {
            *l = strip_number(l).to_string();
        }
    }
    out.insert_lines(0, head);
    if numbered {
        out.lines = crate::toolpath::number_lines(std::mem::take(&mut out.lines));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{generate, load_project};

    fn rows(name: &str, units: Units) -> Vec<Row> {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/data/{name}.project.json"));
        let f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        let out = generate(&f.data, units).unwrap();
        describe(&f.data, &out, units, false)
    }
    fn get<'a>(r: &'a [Row], l: &str) -> Option<&'a Row> {
        r.iter().find(|x| x.label == l)
    }

    /// The header given up on (the generation cancelled) leaves the program as it was; never asked to stop, it is `add_header`'s.
    #[test]
    fn a_header_given_up_on_leaves_the_program_alone() {
        let d = load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        let out = generate(&d, Units::Metric).unwrap();
        let mut whole = out.clone();
        add_header(&mut whole, &d, Units::Metric, false);
        let mut never = out.clone();
        let total = std::cell::Cell::new(0);
        assert!(add_header_until(
            &mut never,
            &d,
            Units::Metric,
            false,
            &|| {
                total.set(total.get() + 1);
                false
            }
        ));
        assert_eq!(never.lines, whole.lines);
        assert_eq!(never.source, whole.source);
        assert!(total.get() > 1, "the header never looks at the flag");
        // stopped at each look it makes: before the reading, and between the parts of the summary
        for after in 0..total.get() {
            let looks = std::cell::Cell::new(0);
            let mut part = out.clone();
            let stop = || {
                looks.set(looks.get() + 1);
                looks.get() > after
            };
            assert!(!add_header_until(
                &mut part,
                &d,
                Units::Metric,
                false,
                &stop
            ));
            assert_eq!(part.lines, out.lines, "stopped after {after} looks");
            assert_eq!(part.source, out.source);
        }
    }

    #[test]
    fn layer_assignments_warn_about_hidden_shapes_layers_and_part_instances() {
        let mut d = load_project(include_str!("../tests/data/outside_holes.project.json"))
            .unwrap()
            .data;
        crate::ids::normalize(&mut d);
        let layer = d.add_layer("Cut");
        for l in &mut d.loops {
            l.lay = Some(layer);
            l.ops.clear();
        }
        d.ops[0].p.layers = vec![layer];
        d.loops[0].hide = true;
        let check = |d: &ProjectData, warning| {
            let out = generate(d, Units::Metric).unwrap();
            assert!(get(&describe(d, &out, Units::Metric, false), warning).is_some());
        };
        check(&d, "Hidden objects");
        d.layer_mut(layer).unwrap().hidden = true;
        check(&d, "Hidden layers");
        d.layer_mut(layer).unwrap().hidden = false;
        d.loops[0].hide = false;
        let sel = d.loops.iter().map(|l| l.id).collect();
        crate::parts::make_part(&mut d, &sel, "Bracket").unwrap();
        d.instances[0].hide = true;
        check(&d, "Hidden objects");
        let out = crate::pieces::generate_parts(&d, Units::Metric).unwrap();
        assert!(out[0]
            .out
            .lines
            .iter()
            .any(|line| line.contains("cuts hidden objects")));
    }

    #[test]
    fn a_single_tool_job_is_summarised() {
        let r = rows("outside_holes", Units::Metric);
        assert!(get(&r, "Zero")
            .unwrap()
            .text
            .contains("lower-left corner of stock"));
        assert!(
            get(&r, "Zero").unwrap().text.ends_with(", in G54"),
            "{}",
            get(&r, "Zero").unwrap().text
        );
        assert!(
            get(&r, "Start").unwrap().text.contains("rpm")
                && get(&r, "Start").unwrap().text.contains("waits 2 s")
        );
        assert!(get(&r, "Tools").unwrap().text.contains("No tool change"));
        let c = &get(&r, "Cutting").unwrap().text;
        assert!(
            c.contains("Down to Z -") && c.contains("mm of cutting") && c.contains("in all"),
            "{c}"
        );
        assert!(get(&r, "End").unwrap().text.contains("stops the spindle"));
        // the program lifts to safe Z before its first sideways move, so there is nothing to warn about
        assert!(get(&r, "Before you start").is_none());
        assert!(get(&r, "Air cut").is_none());
    }

    #[test]
    fn a_program_without_a_lift_is_warned_about() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/outside_holes.project.json");
        let f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        let mut out = generate(&f.data, Units::Metric).unwrap();
        let at = out
            .lines
            .iter()
            .position(|x| x.starts_with("G0 Z"))
            .unwrap();
        out.lines.remove(at);
        let r = describe(&f.data, &out, Units::Metric, false);
        assert!(get(&r, "Before you start").unwrap().warn);
    }

    #[test]
    fn a_tool_change_is_announced() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/outside_holes.project.json");
        let mut f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        // the second operation takes the last shape and a tool of another diameter
        let mut t2 = f
            .data
            .tools
            .iter()
            .find(|t| t.id == f.data.ops[0].p.tool)
            .unwrap()
            .clone();
        t2.id = "t2".into();
        t2.name = "6 mm flat end mill".into();
        t2.dia = 6.0;
        f.data.tools.push(t2);
        let other = "t2".to_string();
        let mut o2 = f.data.ops[0].clone();
        o2.id = crate::ids::OperationId::from_wire(99).unwrap();
        o2.p.tool = other;
        f.data.ops.push(o2);
        f.data
            .loops
            .last_mut()
            .unwrap()
            .set_operation(crate::ids::OperationId::from_wire(99));
        let out = generate(&f.data, Units::Metric).unwrap();
        let t = describe(&f.data, &out, Units::Metric, false)
            .into_iter()
            .find(|x| x.label == "Tools")
            .unwrap()
            .text;
        assert!(
            t.contains("pauses 1 time") && t.contains("change the tool"),
            "{t}"
        );
    }

    #[test]
    fn an_air_cut_is_flagged_and_inches_are_used() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/outside_holes.project.json");
        let mut f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        f.data.ops[0].p.air = true;
        let out = generate(&f.data, Units::Imperial).unwrap();
        let r = describe(&f.data, &out, Units::Imperial, false);
        let air = get(&r, "Air cut").unwrap();
        assert!(air.warn && air.text.contains("Operation 1 runs"));
        assert!(get(&r, "Cutting").unwrap().text.contains(" in of cutting"));
    }

    /// The air lift is 10 mm or the depth + 2 mm: the summary must not promise 10 mm of clearance, only the 2 mm the lowest
    /// move keeps (a clamp between 2 and 10 mm high is still hit).
    #[test]
    fn the_air_cut_row_states_the_clearance_the_lowest_move_keeps() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/outside_holes.project.json");
        let mut f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        f.data.ops[0].p.air = true;
        f.data.ops[0].p.depth = 12.0;
        let out = generate(&f.data, Units::Metric).unwrap();
        let text = get(&describe(&f.data, &out, Units::Metric, false), "Air cut")
            .unwrap()
            .text
            .clone();
        assert!(!text.contains("10 mm"), "{text}");
        assert!(text.contains("at least 2 mm above"), "{text}");
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(0.5), "30 s");
        assert_eq!(duration(2.0 + 8.0 / 60.0), "2 min 8 s");
        assert_eq!(duration(65.0), "1 h 05 min");
    }
}
