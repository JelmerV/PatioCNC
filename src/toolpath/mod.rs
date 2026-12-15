//! Toolpath and G-code generation. This is a direct port of the browser app's `build()`
//! so the two produce the same output for the same project.
use crate::i18n::{tr, tr_f, tr_n};
use crate::model::*;
use crate::opsettings::air_lift;
pub use crate::post::{number_lines, stop_message};
use crate::post::{Post, PropValue, ToolChangeMode};
use crate::program::{Event, Program, ToolRef};

pub mod cache;
mod dressup;
mod emit;
mod geom;
pub mod input;
pub mod note;
pub mod oppath;
mod pipeline;
mod plan;
mod strategy;

pub use cache::{op_key, op_keys, Cache, CacheStats, OpKey};
#[cfg(test)]
pub(crate) use emit::zero_offsets;
pub(crate) use emit::zero_text;
pub(crate) use geom::inside_eo;
pub use input::relief_depth;
pub use note::{Note, NoteCode, NoteLevel};
pub use oppath::{Cancel, GenError};
pub use plan::finish_depths;
pub use strategy::STRATEGIES;

/// A tool's name as the G-code writes it in a comment: plain ASCII, no brackets (the posts' `comment` filter).
pub(crate) fn tool_label(name: &str) -> String {
    crate::post::text::comment_text(name)
}

// the move record lives in `moves` because the replay builds it too, and the replay shares no code with this module
pub use crate::moves::Move;

/// Where the generated toolpath leaves a holding tab uncut: the middle of the tab on the toolpath
/// and the direction of the path there. Lets the drawing show the tabs where they really are.
#[derive(Debug, Clone)]
pub struct TabMark {
    /// Index of the operation.
    pub op: usize,
    pub mid: [f64; 2],
    pub dir: [f64; 2],
}

/// The note for an operation without shapes, and whether a note is one (in the language in use: `pieces` and `split` drop them).
pub use note::no_shapes_note;

#[derive(Debug, Clone)]
pub struct Output {
    /// The G-code text: the program as the job's post writes it. `summary::add_header`, `split` and `pieces` edit these lines
    /// afterwards (a header, file comments), so for their outputs the lines hold more than `program` renders.
    pub lines: Vec<String>,
    /// The source map, one entry per line of `lines`: the index of the event in `program` that wrote the line (`Rendered.source`), `None`
    /// for the machine's own start and end code and for the lines added after rendering (the summary header, the comments of `split`).
    /// Lines are only ever added through [`Output::insert_lines`], which keeps the two in step. The G-code tab and the 3D preview link a
    /// line to its step through it (`gcodelink`), whatever the post writes.
    pub source: Vec<Option<usize>>,
    /// What the generator decided, as events (`program.rs`), before it was written as text.
    pub program: Program,
    pub moves: Vec<Move>,
    pub time_min: f64,
    pub cut_time_min: f64,
    pub cut_len_mm: f64,
    pub notes: Vec<Note>,
    pub tab_marks: Vec<TabMark>,
    /// The lines are numbered (`N10 …`; the post's `line_numbers` property): `summary::add_header` numbers its header too.
    pub numbered: bool,
    /// The post's file extension (without the dot) and line ending: how the program is written to a file (`write_program`).
    pub extension: String,
    pub line_ending: crate::post::LineEnding,
    /// Comment syntax for summary and split-file annotations added after rendering.
    pub comments: crate::post::CommentStyle,
}

impl Output {
    /// The text as one string, lines joined by `\n` (for the G-code tab, the clipboard and the golden files). A file is written with
    /// the post's line ending: `program_text`.
    pub fn gcode(&self) -> String {
        self.lines.join("\n")
    }

    /// The program as its file holds it: the post's line ending after every line for a CRLF post (as VCarve writes them), lines
    /// joined by `\n` for an LF post (with no newline after the last, as PatioCNC always wrote them). Every line counts, the summary
    /// header and the comments `split` and `pieces` add included; a line never holds a line break of its own.
    pub fn program_text(&self) -> String {
        match self.line_ending {
            crate::post::LineEnding::Lf => self.gcode(),
            crate::post::LineEnding::Crlf => {
                let mut s = String::with_capacity(self.lines.iter().map(|l| l.len() + 2).sum());
                for l in &self.lines {
                    s.push_str(l);
                    s.push_str("\r\n");
                }
                s
            }
        }
    }

    /// Writes exactly what [`Output::program_text`] holds to `w`, line by line, without building the whole text in memory first
    /// (a big program is a hundred megabytes of text). Give it a buffered writer.
    pub fn stream_program(&self, w: &mut impl std::io::Write) -> std::io::Result<()> {
        let crlf = self.line_ending == crate::post::LineEnding::Crlf;
        for (i, l) in self.lines.iter().enumerate() {
            if crlf {
                w.write_all(l.as_bytes())?;
                w.write_all(b"\r\n")?;
            } else {
                if i > 0 {
                    w.write_all(b"\n")?;
                }
                w.write_all(l.as_bytes())?;
            }
        }
        Ok(())
    }

    /// Puts `new` in before line `at` (at most the end), with no event in the source map: the summary header, the comments of a split
    /// file. The one way lines are added after rendering, so `source` always has one entry per line.
    pub fn insert_lines(&mut self, at: usize, new: Vec<String>) {
        let at = at.min(self.lines.len());
        // an output made by hand (tests) may have no map: it gets one of the right length first
        if self.source.len() != self.lines.len() {
            self.source.resize(self.lines.len(), None);
        }
        let n = new.len();
        self.lines.splice(at..at, new);
        self.source.splice(at..at, std::iter::repeat_n(None, n));
    }

    /// `path` with the post's extension when it has none ("job" → "job.nc", "job.tap" stays).
    pub fn file_path(&self, path: &std::path::Path) -> std::path::PathBuf {
        if path.extension().is_some() || self.extension.is_empty() {
            path.to_path_buf()
        } else {
            path.with_extension(&self.extension)
        }
    }

    /// Writes the program to `path` (with the post's extension when the path has none): `program_text`. Returns the path written.
    pub fn write_program(&self, path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
        let p = self.file_path(path);
        self.save_program(&p)?;
        Ok(p)
    }

    /// Writes the program to exactly `path`, atomically, streamed through a buffer ([`Output::stream_program`]).
    pub fn save_program(&self, path: &std::path::Path) -> std::io::Result<()> {
        crate::persist::write_atomic_with(path, |f| {
            let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
            self.stream_program(&mut w)?;
            std::io::Write::flush(&mut w)
        })
    }

    /// Where the estimated time goes, per operation (the index in the project's list): cutting moves, and moves between cuts.
    /// The time the moves do not account for is the wait for the spindle. Pauses for the operator and tool changes by hand
    /// take no time here, as in `time_min`. `n_ops` makes the list at least that long.
    pub fn timing(&self, n_ops: usize) -> Timing {
        let n = self
            .moves
            .iter()
            .map(|m| m.op + 1)
            .max()
            .unwrap_or(0)
            .max(n_ops);
        let mut ops = vec![OpTime::default(); n];
        for m in &self.moves {
            if m.cut {
                ops[m.op].cut += m.dt;
            } else {
                ops[m.op].travel += m.dt;
            }
        }
        let moved: f64 = ops.iter().map(|o| o.cut + o.travel).sum();
        Timing {
            ops,
            waits: (self.time_min - moved).max(0.0),
        }
    }
}

/// Minutes one operation takes: cutting, and moving between cuts (rapids, plunges, retracts).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OpTime {
    pub cut: f64,
    pub travel: f64,
}
impl OpTime {
    pub fn total(&self) -> f64 {
        self.cut + self.travel
    }
}

/// The estimated time, split up. `ops` plus `waits` add up to the output's `time_min`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timing {
    pub ops: Vec<OpTime>,
    /// Minutes waiting for the spindle to come up to speed.
    pub waits: f64,
}

// ---------- number formatting identical to JavaScript's +n.toFixed(d) and String(n) ----------
pub fn to_fixed(v: f64, dec: usize) -> f64 {
    if !v.is_finite() {
        return v;
    }
    // Rust's own rounding is exact, and differs from JavaScript's only on an exact tie (half up there, half to even here). A tie needs
    // v * 2^(dec+1) to be a whole number, a test that is exact in floating point; everything else takes the short way, which is much
    // faster than writing 40 decimals (it matters for the hundreds of thousands of numbers of a 3D relief).
    if let Some(n) = fixed_units(v, dec) {
        let r = n as f64 / 10f64.powi(dec as i32);
        return if v < 0.0 { -r } else { r };
    }
    to_fixed_exact(v, dec)
}

/// `|v|` in units of `10^-dec`, rounded to the nearest (`to_fixed` is this over `10^dec`, with `v`'s sign), when the short way applies:
/// `dec <= 15`, `|v| < 1e15` and no tie. `None` sends the caller the long way.
pub(crate) fn fixed_units(v: f64, dec: usize) -> Option<u128> {
    if !(dec <= 15 && v.abs() < 1e15 && (v * 2f64.powi(dec as i32 + 1)).fract() != 0.0) {
        return None;
    }
    nearest_units(v.abs(), dec).or_else(|| {
        // the formatted digits: exact, and slower (a string per number)
        let s = format!("{:.*}", dec, v.abs());
        s.replace('.', "").parse::<u128>().ok()
    })
}

/// The whole number nearest to `a * 10^dec` (`a` finite, not negative, not halfway between two), found with one multiplication and
/// proved with exact integer arithmetic on `a`'s bits. `None` when the guess is not proved; the caller then formats the number, which
/// gives the same answer the slow way. Writing G-code rounds two or three numbers per line, so this is most of the time of a big file.
fn nearest_units(a: f64, dec: usize) -> Option<u128> {
    let p = 10u128.pow(dec as u32);
    let guess = (a * p as f64).round();
    if !(0.0..1e30).contains(&guess) {
        return None;
    }
    let n = guess as u128;
    let bits = a.to_bits();
    let (be, frac) = (((bits >> 52) & 0x7ff) as i64, bits & ((1u64 << 52) - 1));
    // a = mant * 2^exp exactly
    let (mant, exp) = if be == 0 {
        (frac as u128, -1074i64)
    } else {
        ((frac | (1u64 << 52)) as u128, be - 1075)
    };
    if exp >= 0 {
        // a whole number: a * 10^dec is exact
        let x = mant.checked_shl(exp as u32)?.checked_mul(p)?;
        return (x == n).then_some(n);
    }
    // |a * 10^dec - n| < 1/2  <=>  |2 mant 10^dec - 2 n 2^e| < 2^e, with e = -exp
    let e = (-exp) as u32;
    if e > 120 {
        return None;
    }
    let lhs = mant.checked_mul(p)?.checked_mul(2)?;
    let rhs = n.checked_mul(2)?.checked_mul(1u128 << e)?;
    (lhs.abs_diff(rhs) < (1u128 << e)).then_some(n)
}

/// `to_fixed` the long way: the exact decimal expansion, rounded half up.
fn to_fixed_exact(v: f64, dec: usize) -> f64 {
    // a number this large has no fraction to round (and would overflow the integer below)
    if v.abs() >= 1e22 {
        return v;
    }
    let neg = v < 0.0;
    let s = format!("{:.40}", v.abs());
    let (ip, fp) = s.split_once('.').unwrap();
    let mut digits = String::from(ip);
    digits.push_str(&fp[..dec]);
    let next = fp.as_bytes()[dec];
    let mut n: u128 = digits.parse().unwrap();
    if next >= b'5' {
        n += 1;
    }
    let r = n as f64 / 10f64.powi(dec as i32);
    if neg {
        -r
    } else {
        r
    }
}
pub fn num(v: f64) -> String {
    if v == 0.0 {
        "0".into()
    } else {
        format!("{}", v)
    }
}

// ---------- tool geometry ----------
#[derive(Debug, Clone, Copy)]
pub struct ToolGeo {
    pub r: f64,
    pub shape: ShapeKind,
    pub cone: bool,
    pub tn: f64,
    /// Depth at which the cutting edge reaches the full diameter (V-bits, tapers, ball noses).
    pub z_full: f64,
    /// Tip radius of a cone-shaped tool (0 = sharp).
    pub rt: f64,
    /// Arc profile bit: radius of the arc that forms the cutting edge, and whether it is concave.
    pub arc: f64,
    pub concave: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Flat,
    Ball,
    Bull,
    VBit,
    Engrave,
    Taper,
    Arc,
}

impl ShapeKind {
    pub fn parse(s: &str) -> Self {
        match s {
            "ball" => Self::Ball,
            "bull" => Self::Bull,
            "vbit" => Self::VBit,
            "engrave" => Self::Engrave,
            "taper" => Self::Taper,
            "arc" => Self::Arc,
            _ => Self::Flat,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat end mill",
            Self::Ball => "Ball nose",
            Self::Bull => "Bull nose",
            Self::VBit => "V-bit",
            Self::Engrave => "Engraving bit",
            Self::Taper => "Tapered ball nose",
            Self::Arc => "Arc profile bit",
        }
    }
}

impl ToolGeo {
    pub fn new(t: &Tool) -> Self {
        let r = t.dia / 2.0;
        let shape = ShapeKind::parse(&t.shape);
        let cone = matches!(
            shape,
            ShapeKind::VBit | ShapeKind::Engrave | ShapeKind::Taper
        );
        let ang = if t.angle != 0.0 { t.angle } else { 60.0 };
        let half = ang.clamp(10.0, 150.0) * std::f64::consts::PI / 360.0;
        let tn = half.tan();
        // the tip sphere has to fit inside the diameter
        let rt = if cone && t.tip.is_finite() {
            t.tip.clamp(0.0, r / half.cos())
        } else {
            0.0
        };
        // the arc cannot be tighter than the bit is wide
        // a concave arc cannot be tighter than the bit is wide; a convex one smaller than the bit radius leaves a flat bottom
        let arc = if shape == ShapeKind::Arc {
            let a = if t.arc.is_finite() { t.arc } else { r };
            if t.concave {
                a.max(r)
            } else {
                a.max(0.05)
            }
        } else {
            0.0
        };
        let mut g = ToolGeo {
            r,
            shape,
            cone,
            tn,
            z_full: 0.0,
            rt,
            arc,
            concave: shape == ShapeKind::Arc && t.concave,
        };
        g.z_full = if cone || matches!(shape, ShapeKind::Ball | ShapeKind::Arc) {
            g.rise(r)
        } else {
            0.0
        };
        g
    }
    /// Height of the cutting edge above the tip at distance `rho` from the axis (infinity beyond the tool).
    /// A cone with a tip radius is a cone ending in a sphere that touches it.
    pub fn rise(&self, rho: f64) -> f64 {
        if rho > self.r + 1e-12 {
            return f64::INFINITY;
        }
        let rho = rho.max(0.0);
        if self.cone {
            if self.rt <= 0.0 {
                return rho / self.tn;
            }
            let (sin_a, cos_a) = {
                let a = self.tn.atan();
                (a.sin(), a.cos())
            };
            let (rho_t, z_t) = (self.rt * cos_a, self.rt * (1.0 - sin_a));
            if rho <= rho_t {
                return self.rt - (self.rt * self.rt - rho * rho).max(0.0).sqrt();
            }
            return z_t + (rho - rho_t) / self.tn;
        }
        if self.shape == ShapeKind::Ball {
            return self.r - (self.r * self.r - rho * rho).max(0.0).sqrt();
        }
        if self.shape == ShapeKind::Arc {
            let rs = self.arc;
            let sag = |u: f64| rs - (rs * rs - u * u).max(0.0).sqrt();
            // convex: part of a sphere; concave: the same arc turned over, flaring out towards the rim
            if self.concave {
                return sag(self.r) - sag(self.r - rho);
            }
            // flat bottom of radius r - rs when the arc is tighter than the bit
            let flat = (self.r - rs).max(0.0);
            return sag((rho - flat).max(0.0));
        }
        0.0
    }
    /// Radius of the cutting edge at the surface when the tip is `d` below it.
    pub fn r_at(&self, d: f64) -> f64 {
        let d = d.max(0.0);
        if self.cone {
            if self.rt <= 0.0 {
                return self.r.min(d * self.tn);
            }
            let (sin_a, cos_a) = {
                let a = self.tn.atan();
                (a.sin(), a.cos())
            };
            let (rho_t, z_t) = (self.rt * cos_a, self.rt * (1.0 - sin_a));
            let r = if d <= z_t {
                (2.0 * self.rt * d - d * d).max(0.0).sqrt()
            } else {
                rho_t + (d - z_t) * self.tn
            };
            return r.min(self.r);
        }
        if self.shape == ShapeKind::Ball {
            return if d >= self.r {
                self.r
            } else {
                (2.0 * self.r * d - d * d).max(0.0).sqrt()
            };
        }
        if self.shape == ShapeKind::Arc {
            // the profile only rises, so find where it reaches height d
            if d >= self.rise(self.r) {
                return self.r;
            }
            let (mut lo, mut hi) = (0.0, self.r);
            for _ in 0..50 {
                let mid = (lo + hi) / 2.0;
                if self.rise(mid) < d {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            return (lo + hi) / 2.0;
        }
        self.r
    }
}

/// `tool` with an operation's custom feeds and speeds, held to the machine's limits (with a note when they were held).
fn custom_tool(
    cf: &CustomFeeds,
    tool: &Tool,
    limits: &crate::model::Limits,
    notes: &mut Vec<String>,
    pre: &str,
    which: &str,
) -> Tool {
    let asked = cf.apply(tool);
    let what = limits.hold_text(&asked);
    if !what.is_empty() {
        let who = if which.is_empty() {
            String::new()
        } else {
            format!(" ({which})")
        };
        notes.push(tr_f(
            "⚠ {pre}Custom feeds and speeds{who} held to the machine's limits: {what}.",
            &[("pre", &pre), ("who", &who), ("what", &what)],
        )); // the sign first, like every warning note
    }
    limits.hold(&asked)
}

/// Numbers no machine could use: a damaged or hand-edited project file can hold them, and they would make the generator run for
/// hours, use all the memory or write infinite times. They are refused with a message instead.
fn sanity(data: &ProjectData) -> Result<(), String> {
    let ok = |v: f64, max: f64| v.is_finite() && v.abs() <= max;
    let st = &data.stock;
    if !(ok(st.w, 1e5) && ok(st.h, 1e5) && ok(st.t, 1e5)) {
        return Err(tr("The stock size is out of range (up to 100 m).").into());
    }
    if !ok(data.job.safe, 1e4) {
        return Err(tr("The safe Z is out of range.").into());
    }
    for t in &data.tools {
        if !(ok(t.dia, 1e3)
            && ok(t.pd, 1e4)
            && ok(t.so, 1e4)
            && ok(t.feed, 1e6)
            && ok(t.plunge, 1e6)
            && ok(t.rpm, 1e6))
        {
            return Err(tr_f(
                "Tool {v}: a value is out of range.",
                &[("v", &(if t.name.is_empty() { &t.id } else { &t.name }))],
            ));
        }
    }
    if data
        .loops
        .iter()
        .any(|l| l.pts.iter().any(|v| !ok(*v as f64, 1e9)))
    {
        return Err(tr("A shape has a point far outside any work area.").into());
    }
    for o in &data.ops {
        if !ok(o.p.depth, 1e4) {
            return Err(tr("An operation's depth is out of range.").into());
        }
    }
    Ok(())
}

pub(crate) fn gen_err_string(e: GenError) -> String {
    match e {
        GenError::Failed(s) => s,
        GenError::Cancelled => "Cancelled".into(),
    }
}

/// The program for a project, written with its machine's post (`post::for_machine`: the built-in the machine copy names, or the
/// machine's own package that the copy carries) and the machine's property values (`Machine.post_props`). A machine whose own post
/// is missing or does not load is the error.
pub fn generate(data: &ProjectData, units: Units) -> Result<Output, String> {
    generate_cached(data, units, &Cache::new(), &Cancel::never()).map_err(gen_err_string)
}

/// Like [`generate`], reusing `cache` across edits and honouring `cancel`.
pub fn generate_cached(
    data: &ProjectData,
    units: Units,
    cache: &Cache,
    cancel: &Cancel,
) -> Result<Output, GenError> {
    let m = input::machine_of(data);
    let post = crate::post::for_machine(&m).map_err(GenError::Failed)?;
    generate_cached_with(data, units, &*post, &m.post_props, cache, cancel)
}

/// `generate` with a given post and its property values (`PostCtx.props`), whatever the machine copy names: for tests and test posts.
pub fn generate_with(
    data: &ProjectData,
    units: Units,
    post: &dyn Post,
    props: &std::collections::BTreeMap<String, PropValue>,
) -> Result<Output, String> {
    generate_cached_with(data, units, post, props, &Cache::new(), &Cancel::never())
        .map_err(gen_err_string)
}

/// Like [`generate_with`], reusing `cache` across edits, preparing cache misses in parallel, and honouring `cancel`.
pub fn generate_cached_with(
    data: &ProjectData,
    units: Units,
    post: &dyn Post,
    props: &std::collections::BTreeMap<String, PropValue>,
    cache: &Cache,
    cancel: &Cancel,
) -> Result<Output, GenError> {
    // the stages are in `pipeline`; each takes only what the stages before it made
    let to = pipeline::Target { post, props, units };
    let mut job = pipeline::resolve_job(data, units, post, cancel)?;
    let job_notes = std::mem::take(&mut job.notes);
    let pipeline::Started {
        em: mut e,
        mut notes,
        start_at,
    } = pipeline::start_program(&job, to, job_notes);
    let ops = pipeline::prepare_ops(&job, units, cache, cancel)?;
    let mut emitted = pipeline::plan_and_emit(&mut e, ops, cache, cancel)?;
    notes.append(&mut emitted.notes);
    let program = pipeline::finish_program(&mut e, &emitted, &mut notes, &job, start_at, to)?;
    let cut_len: f64 = e
        .moves
        .iter()
        .filter(|m| m.cut)
        .map(|m| {
            ((m.to[0] - m.from[0]).powi(2)
                + (m.to[1] - m.from[1]).powi(2)
                + (m.to[2] - m.from[2]).powi(2))
            .sqrt()
        })
        .sum();
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    let text = pipeline::render(
        &program,
        &job,
        to,
        std::mem::take(&mut emitted.arc_ctxs),
        &mut notes,
    )?;
    if e.capped > 0 {
        notes.push(Note::info(tr_n(e.capped as u64, "{n} cutting move asked for more than the machine's top speed on an axis; the time estimate holds it down to it, as the controller does.", "{n} cutting moves asked for more than the machine's top speed on an axis; the time estimate holds them down to it, as the controller does.")));
    }
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    notes.extend(pipeline::verify(&program, &text, to)?);
    let (time_min, cut_time_min) = pipeline::retime(&mut e.moves, &job.machine, e.time, e.tc);
    Ok(Output {
        lines: text.lines,
        source: text.source,
        program,
        moves: e.moves,
        time_min,
        cut_time_min,
        cut_len_mm: cut_len,
        notes,
        tab_marks: emitted.marks,
        numbered: text.numbered,
        extension: text.extension,
        line_ending: text.line_ending,
        comments: post.caps().comments,
    })
}

/// The final text read back by `verify` (which knows only the post's [`crate::verify::ReadBack`]): the hazards as notes, then the motion
/// cross-check against the program's events (`crosscheck`) and, for a tool-changer post, the ATC checks, all in one pass. A
/// cross-check or ATC failure is the error.
fn read_back(
    program: &Program,
    lines: &[String],
    source: &[Option<usize>],
    numbered: bool,
    post: &dyn Post,
    props: &std::collections::BTreeMap<String, PropValue>,
    units: Units,
) -> Result<Vec<String>, String> {
    let caps = post.caps();
    let mut rb = post.read_back(units);
    rb.numbered = numbered;
    let tools: Vec<&ToolRef> = program
        .events
        .iter()
        .filter_map(|e| match e {
            Event::ToolChange { tool } => Some(&**tool),
            _ => None,
        })
        .collect();
    rb.pens = tools
        .iter()
        .filter(|t| t.shape == "pen")
        .map(|t| t.number)
        .collect();
    let mut cc = crate::crosscheck::Checker::new(
        &program.events,
        source,
        &rb,
        crate::crosscheck::Tol::new(&rb, units.factor()),
    );
    let mut atc = (caps.tool_change == ToolChangeMode::Atc).then(|| {
        crate::verify::AtcCheck::new(crate::verify::AtcExpect {
            stop_before_change: crate::post::bool_prop_of(
                post,
                props,
                crate::post::STOP_SPINDLE_BEFORE_TOOL_CHANGE,
            ),
            length_offset: caps.length_offset,
            tools: tools.iter().map(|t| (t.number, t.offset())).collect(),
        })
    });
    let trace = crate::verify::read(lines, &rb, &mut |f| {
        cc.fact(f);
        if let Some(a) = atc.as_mut() {
            a.fact(f);
        }
    });
    let machine_moves = cc.machine_moves;
    cc.finish()?;
    if let Some(a) = atc {
        a.finish()?;
    }
    let mut notes = trace.hazards;
    if machine_moves > 0 {
        notes.push(tr_n(machine_moves as u64, "The machine's own start or end code has {n} move: it is not checked against the toolpath; make sure it is safe.", "The machine's own start or end code has {n} moves: they are not checked against the toolpath; make sure they are safe."));
    }
    Ok(notes)
}

#[cfg(test)]
mod to_fixed_tests {
    use super::*;
    #[test]
    fn the_short_way_matches_the_long_way() {
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut vals: Vec<f64> = vec![
            0.125, 0.375, 2.5, -2.5, 1.005, 0.0005, 123.4565, -0.0049999, 0.0, -0.0, 1e14,
            299.9995, 0.3, 4.35,
        ];
        for _ in 0..50_000 {
            let r = next();
            let mag = 10f64.powi((r % 9) as i32 - 3);
            let v = ((next() >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2.0 * mag;
            vals.push(v);
            // values on a grid of halves of the last kept digit, where the ties live
            vals.push(((next() % 2_000_000) as f64 - 1_000_000.0) / 2000.0);
        }
        for &v in &vals {
            for dec in 0..=5 {
                let (a, b) = (to_fixed(v, dec), to_fixed_exact(v, dec));
                assert!(
                    a == b || (a == 0.0 && b == 0.0),
                    "{v} to {dec} places: {a} vs {b}"
                );
            }
        }
    }
}

#[cfg(test)]
mod fixed_units_tests {
    use super::*;

    /// The proved guess gives the digits formatting gives, for every number of places the short way takes, across magnitudes from
    /// the smallest subnormal to 1e15; and it proves almost every number G-code holds (else writing G-code is slow again).
    #[test]
    fn the_proved_guess_is_the_formatted_number() {
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let (mut proved, mut tried) = (0usize, 0usize);
        let mut vals = vec![
            5e-324,
            1e-300,
            0.1,
            0.7,
            1.0,
            9.9999999,
            123.4565,
            299.9995,
            1e14 + 0.3,
            999_999_999_999_999.9,
        ];
        for _ in 0..40_000 {
            let mag = 10f64.powi((next() % 22) as i32 - 6);
            vals.push((next() >> 11) as f64 / (1u64 << 53) as f64 * mag);
            vals.push(f64::from_bits(next() >> 2).abs());
        }
        for &a in vals.iter().filter(|a| a.is_finite() && **a < 1e15) {
            for dec in 0..=15usize {
                if (a * 2f64.powi(dec as i32 + 1)).fract() == 0.0 {
                    continue;
                }
                let want: u128 = format!("{:.*}", dec, a).replace('.', "").parse().unwrap();
                // G-code numbers: up to 100 m, to at most 6 places
                let usual = (1e-4..1e5).contains(&a) && dec <= 6;
                tried += usize::from(usual);
                if let Some(n) = nearest_units(a, dec) {
                    proved += usize::from(usual);
                    assert_eq!(n, want, "{a:e} to {dec} places");
                }
                assert_eq!(fixed_units(a, dec), Some(want), "{a:e} to {dec} places");
            }
        }
        assert!(proved * 10 > tried * 9, "{proved} of {tried} proved");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emit::{Em, ToolSt};
    use input::OpEnv;
    #[test]
    fn the_finishing_pass_goes_full_depth_or_in_its_own_steps() {
        let zs = [-3.0, -6.0, -9.0];
        // by itself: the passes' depths, or the whole depth when the cut length is known and reaches it
        assert_eq!(finish_depths(&zs, 0.0, None), (zs.to_vec(), false));
        assert_eq!(finish_depths(&zs, 12.0, None), (vec![-9.0], false));
        assert_eq!(finish_depths(&zs, 8.0, None), (zs.to_vec(), false));
        // the whole depth at once
        assert_eq!(finish_depths(&zs, 0.0, Some(0.0)), (vec![-9.0], false));
        // even steps of at most 5 mm: two of 4.5
        assert_eq!(
            finish_depths(&zs, 0.0, Some(5.0)),
            (vec![-4.5, -9.0], false)
        );
        // never deeper than the flutes reach: full depth asked with a 4 mm cut length is three steps of 3, and says so
        assert_eq!(
            finish_depths(&zs, 4.0, Some(0.0)),
            (vec![-3.0, -6.0, -9.0], true)
        );
        assert_eq!(finish_depths(&[], 4.0, Some(0.0)), (vec![], false));
    }

    #[test]
    fn a_profile_finishing_pass_follows_its_depth_setting() {
        let mut d = crate::shapes::blank_project().data;
        d.loops.clear();
        d.loops.push(crate::shapes::new_rect(
            [20.0, 20.0],
            [60.0, 50.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        ));
        d.ops.clear();
        let tool = d
            .tools
            .iter()
            .find(|t| t.shape == "flat")
            .unwrap()
            .id
            .clone();
        let mut p = crate::shapes::default_op_params(&tool);
        p.kind = crate::opkind::OpKind::Outside;
        p.depth = 9.0;
        p.pass_depth = Some(3.0);
        p.w_leave = Some(0.2);
        p.tabs = false;
        d.ops.push(crate::model::Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p,
        });
        d.stock.t = 12.0;
        // the comment of the finishing pass, the deepest Z it reaches, and how long the program takes
        let finish = |d: &ProjectData| -> (String, f64, f64) {
            let out = generate(d, Units::Metric).unwrap();
            let at = out
                .lines
                .iter()
                .position(|l| l.contains("finishing pass to size"))
                .expect("a finishing pass");
            let deepest = out.lines[at..]
                .iter()
                .flat_map(|l| l.split_whitespace())
                .filter_map(|w| w.strip_prefix('Z'))
                .filter_map(|v| v.parse::<f64>().ok())
                .fold(0.0_f64, f64::min);
            let t = out.timing(d.ops.len());
            (
                out.lines[at].clone(),
                deepest,
                t.ops.iter().map(|o| o.total()).sum(),
            )
        };
        let (c, z, t_auto) = finish(&d);
        assert!(
            c.ends_with("to size)") && z == -9.0,
            "by itself, cut length unknown: the depths of the passes, as before ({c}, {z})"
        );
        d.ops[0].p.f_pass = Some(0.0);
        let (c, z, t_full) = finish(&d);
        assert!(c.contains("full depth") && z == -9.0, "{c}, {z}");
        d.ops[0].p.f_pass = Some(5.0);
        let (c, z, t_steps) = finish(&d);
        assert!(c.contains("2 steps") && z == -9.0, "{c}, {z}");
        assert!(
            t_full < t_steps && t_steps < t_auto,
            "fewer finishing steps save time: {t_full} {t_steps} {t_auto}"
        );
    }
    #[test]
    fn to_fixed_matches_javascript() {
        assert_eq!(to_fixed(0.0625, 3), 0.063); // exact tie rounds up, like JS
        assert_eq!(to_fixed(2.5, 0), 3.0);
        assert_eq!(to_fixed(-0.0005, 3), -0.001);
        assert_eq!(to_fixed(1.005, 2), 1.0); // 1.005 is really 1.00499999999999989...
        assert_eq!(to_fixed(60.3535, 3), 60.353); // the double is 60.35349999..., so JS also gives 60.353
        assert_eq!(to_fixed(8.345, 2), 8.35); // 8.3450000000000006394..., rounds up
        assert_eq!(num(to_fixed(-0.0001, 3)), "0");
        assert_eq!(num(5.0), "5");
        assert_eq!(num(0.5), "0.5");
    }
    fn drill_project(depth: f64, pass: Option<f64>) -> ProjectData {
        let mut d = crate::shapes::blank_project().data;
        d.loops.clear();
        d.loops.push(crate::shapes::new_circle(
            [100.0, 20.0],
            1.5,
            crate::ids::OperationId::from_wire(1),
        ));
        d.loops.push(crate::shapes::new_circle(
            [10.0, 10.0],
            1.5,
            crate::ids::OperationId::from_wire(1),
        ));
        d.loops.push(crate::shapes::new_circle(
            [12.0, 30.0],
            1.5,
            crate::ids::OperationId::from_wire(1),
        ));
        d.ops.clear();
        let mut p = crate::shapes::default_op_params(&d.tools[0].id);
        p.kind = crate::opkind::OpKind::Drill;
        p.depth = depth;
        p.pass_depth = pass;
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p,
        });
        d
    }

    #[test]
    fn drill_visits_each_hole_nearest_first_and_pecks() {
        let d = drill_project(6.0, Some(2.0));
        let o = generate(&d, Units::Metric).unwrap();
        // the nearest hole to the origin first, then the next closest, then the far one
        let plunges: Vec<[f64; 2]> = o
            .moves
            .iter()
            .filter(|m| m.cut && m.to[2] < m.from[2])
            .map(|m| [m.to[0], m.to[1]])
            .collect();
        let mut order: Vec<[f64; 2]> = vec![];
        for p in plunges {
            if order.last() != Some(&p) {
                order.push(p);
            }
        }
        assert_eq!(order, vec![[10.0, 10.0], [12.0, 30.0], [100.0, 20.0]]);
        // 6 mm in 2 mm pecks = 3 plunges per hole, never any sideways cutting
        assert_eq!(o.moves.iter().filter(|m| m.cut).count(), 9);
        assert!(o
            .moves
            .iter()
            .filter(|m| m.cut)
            .all(|m| m.from[0] == m.to[0] && m.from[1] == m.to[1]));
        let bottom = o.moves.iter().map(|m| m.to[2]).fold(f64::MAX, f64::min);
        assert!((bottom + 6.0).abs() < 1e-9);
        assert!(o.gcode().contains("(Operation 1: drill"));
    }

    #[test]
    fn drill_points_are_drilled_where_they_are_and_other_operations_skip_them() {
        let mut d = drill_project(3.0, None);
        d.loops.clear();
        d.loops.push(crate::shapes::new_point(
            [20.0, 20.0],
            crate::ids::OperationId::from_wire(1),
        ));
        d.loops.push(crate::shapes::new_point(
            [40.0, 25.0],
            crate::ids::OperationId::from_wire(1),
        ));
        let o = generate(&d, Units::Metric).unwrap();
        let mut plunges: Vec<[f64; 2]> = o
            .moves
            .iter()
            .filter(|m| m.cut && m.to[2] < m.from[2])
            .map(|m| [m.to[0], m.to[1]])
            .collect();
        plunges.dedup();
        assert_eq!(plunges.len(), 2);
        assert!((plunges[0][0] - 20.0).abs() < 1e-6 && (plunges[1][0] - 40.0).abs() < 1e-6);
        assert!(
            !o.notes.iter().any(|n| n.contains("not circles")),
            "{:?}",
            o.notes
        );
        // the same points under a pocket are ignored, with a note
        d.ops[0].p.kind = crate::opkind::OpKind::Pocket;
        let r = generate(&d, Units::Metric);
        if let Ok(o) = r {
            assert!(
                o.notes.iter().any(|n| n.contains("drill point")),
                "{:?}",
                o.notes
            );
        }
    }

    #[test]
    fn drill_in_one_go_when_the_peck_is_deep_enough() {
        let d = drill_project(3.0, Some(5.0));
        let o = generate(&d, Units::Metric).unwrap();
        assert_eq!(o.moves.iter().filter(|m| m.cut).count(), 3);
    }

    #[test]
    fn drill_warns_about_holes_wider_than_the_tool() {
        let mut d = drill_project(3.0, None);
        d.loops.push(crate::shapes::new_circle(
            [50.0, 50.0],
            10.0,
            crate::ids::OperationId::from_wire(1),
        ));
        let o = generate(&d, Units::Metric).unwrap();
        assert!(o.notes.iter().any(|n| n.contains("wider than the tool")));
    }

    #[test]
    fn cone_radius_grows_with_depth() {
        let t = Tool {
            id: "t".into(),
            name: "v".into(),
            sys: "mm".into(),
            shape: "vbit".into(),
            angle: 90.0,
            flutes: 2,
            dia: 6.0,
            rpm: 1.0,
            feed: 1.0,
            plunge: 1.0,
            so: 40.0,
            pd: 1.0,
            notes: String::new(),
            tip: 0.0,
            arc: 0.0,
            concave: false,
            flute: 0.0,
            shank: 0.0,
            stick: 0.0,
            color: None,
            number: None,
            length_offset: None,
        };
        let g = ToolGeo::new(&t);
        assert!((g.r_at(1.5) - 1.5).abs() < 1e-9);
        assert!((g.r_at(10.0) - 3.0).abs() < 1e-9);
        assert!((g.z_full - 3.0).abs() < 1e-9);
    }

    #[test]
    fn every_op_kind_has_exactly_one_strategy() {
        let mut seen = std::collections::HashSet::new();
        for s in STRATEGIES {
            assert!(
                !s.kinds().is_empty(),
                "a strategy must declare at least one kind"
            );
            for &k in s.kinds() {
                assert!(
                    seen.insert(k),
                    "duplicate strategy registration for kind {k:?}"
                );
            }
        }
        for kind in crate::opkind::OpKind::ALL {
            let matches: Vec<_> = STRATEGIES
                .iter()
                .filter(|s| s.kinds().contains(&kind))
                .collect();
            assert_eq!(
                matches.len(),
                1,
                "crate::opkind::OpKind::{kind:?} matched {} strategies",
                matches.len()
            );
            assert_eq!(
                matches[0].settings(kind),
                crate::opkind::settings(kind),
                "a strategy reads the settings its card shows"
            );
        }
        assert_eq!(
            seen.len(),
            crate::opkind::OpKind::ALL.len(),
            "STRATEGIES and crate::opkind::OpKind::ALL must cover the exact same kinds"
        );
    }

    #[test]
    fn unknown_operation_kind_is_refused_with_its_name() {
        // an unknown kind never reaches the generator: the project is refused as it loads, naming the operation and the kind
        let mut f = crate::shapes::blank_project();
        f.data.loops.push(crate::shapes::new_rect(
            [10.0, 10.0],
            [40.0, 30.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        ));
        let tool = f.data.tools[0].id.clone();
        for id in 1..=3 {
            f.data.ops.push(crate::model::Operation {
                name: String::new(),
                id: crate::ids::OperationId::from_wire(id).unwrap(),
                p: crate::shapes::default_op_params(&tool),
            });
        }
        let json = crate::save_project(&f).unwrap();
        // the third operation's type
        let at = json
            .match_indices("\"type\":\"outside\"")
            .nth(2)
            .map(|(i, _)| i)
            .unwrap();
        let json = format!(
            "{}\"type\":\"spiral\"{}",
            &json[..at],
            &json[at + "\"type\":\"outside\"".len()..]
        );
        let err = crate::load_project(&json)
            .map(|_| ())
            .expect_err("unknown operation kind must be refused");
        assert_eq!(err, "Operation 3 has an unknown type \"spiral\".");
    }

    #[test]
    fn strategies_and_dressups_do_not_import_post_events_or_emitter() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolpath");
        let mut files: Vec<std::path::PathBuf> = vec![root.join("plan.rs")];
        for dir in ["strategy", "dressup"] {
            let d = root.join(dir);
            if d.is_dir() {
                for ent in std::fs::read_dir(&d).expect("read dir") {
                    let p = ent.expect("dir entry").path();
                    if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                        files.push(p);
                    }
                }
            }
        }
        let forbidden = [
            "crate::post",
            "crate::program::Event",
            "emit::Em",
            "super::emit",
            "super::super::emit",
        ];
        let mut bad = Vec::new();
        for f in files {
            let src = std::fs::read_to_string(&f).expect("read source");
            for (i, line) in src.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") {
                    continue;
                }
                if t.starts_with("use ")
                    || t.starts_with("pub use ")
                    || t.starts_with("pub(") && t.contains(" use ")
                {
                    for &pat in &forbidden {
                        if t.contains(pat) {
                            bad.push(format!(
                                "{}:{}: forbidden import `{pat}` in `{t}`",
                                f.display(),
                                i + 1
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "dependency boundary violations:\n{}",
            bad.join("\n")
        );
    }

    /// Strategies, dressups and the planning helpers read only their resolved [`OpInput`]: no path back to the whole project or the
    /// machine, whose other values are not in the operation's cache key.
    #[test]
    fn strategies_read_only_their_resolved_inputs() {
        fn rs_files(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for ent in std::fs::read_dir(d).expect("read dir") {
                let p = ent.expect("dir entry").path();
                if p.is_dir() {
                    rs_files(&p, out);
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    out.push(p);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolpath");
        let mut files = vec![
            root.join("plan.rs"),
            root.join("geom.rs"),
            root.join("oppath.rs"),
        ];
        rs_files(&root.join("strategy"), &mut files);
        rs_files(&root.join("dressup"), &mut files);
        let forbidden = [
            "ProjectData",
            "Machine",
            "LoopData",
            "model::Relief",
            "input.data",
            "input.machine",
            "Document",
            "crate::expand",
            "crate::parts",
            "crate::stale",
        ];
        let mut bad = Vec::new();
        for f in &files {
            let src = std::fs::read_to_string(f).expect("read source");
            // the unit tests below a module (`#[cfg(test)] mod …`) may build a whole project to drive it; a single test-only item
            // elsewhere in the file is still checked, and does not end the check
            let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
            for (i, line) in code.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") {
                    continue;
                }
                for &pat in &forbidden {
                    let hit = t.match_indices(pat).any(|(at, _)| {
                        let before = t[..at].chars().next_back();
                        let after = t[at + pat.len()..].chars().next();
                        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                            && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
                    });
                    if hit {
                        bad.push(format!("{}:{}: `{pat}` in `{t}`", f.display(), i + 1));
                    }
                }
            }
        }
        assert!(
            files.len() > 15,
            "the strategy and dressup sources were not found: {files:?}"
        );
        assert!(bad.is_empty(), "a strategy reaches past its OpInput (pass the value through toolpath::input and its key instead):\n{}", bad.join("\n"));
    }

    /// The strategies ported to resolved settings (Ext 7b: Draw) read an operation's settings, tool and job values only
    /// through its resolved operation (`OpInput::resolved`, `opsettings::ResolvedOp`), never from its authored parameters.
    #[test]
    fn ported_strategies_read_only_resolved_settings() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolpath/strategy");
        let forbidden = ["o.p.", "params", "OpParams", "input.tools", "input.env"];
        let mut bad = Vec::new();
        for name in ["draw.rs"] {
            let src = std::fs::read_to_string(dir.join(name)).expect("read source");
            let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
            assert!(
                code.contains("input.resolved()"),
                "{name} does not read its resolved settings"
            );
            for (i, line) in code.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") {
                    continue;
                }
                for pat in forbidden {
                    if t.contains(pat) {
                        bad.push(format!("{name}:{}: `{pat}` in `{t}`", i + 1));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "a ported strategy reads past its resolved settings:\n{}",
            bad.join("\n")
        );
    }

    /// An operation's settings are resolved once per generation: only `input::resolve` calls `opsettings::resolve`, and only it
    /// builds an `OpInput`, which every strategy reads them from.
    #[test]
    fn settings_are_resolved_once() {
        fn rs_files(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for ent in std::fs::read_dir(d).expect("read dir") {
                let p = ent.expect("dir entry").path();
                if p.is_dir() {
                    rs_files(&p, out);
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    out.push(p);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        rs_files(&root.join("src"), &mut files);
        rs_files(&root.join("gui/src"), &mut files);
        let (mut calls, mut builds) = (Vec::new(), Vec::new());
        for f in &files {
            let src = std::fs::read_to_string(f).expect("read source");
            let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
            let rel = f.strip_prefix(root).unwrap_or(f).display().to_string();
            for line in code.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
                let imports_resolve = line.starts_with("use ")
                    && line.contains("opsettings::")
                    && line
                        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .any(|w| w == "resolve");
                if line.contains("opsettings::resolve(") || imports_resolve {
                    calls.push(rel.clone());
                }
                if line.contains("OpInput {")
                    && !line.contains("struct OpInput")
                    && !line.contains("impl")
                {
                    builds.push(rel.clone());
                }
            }
        }
        assert!(files.len() > 50, "the sources were not found");
        assert_eq!(
            calls,
            ["src/toolpath/input.rs"],
            "who resolves operation settings"
        );
        assert_eq!(builds, ["src/toolpath/input.rs"], "who builds an OpInput");
    }

    /// Where a source file's unit-test module starts: the first `#[cfg(test)]` whose next item is a `mod`.
    fn test_module_start(src: &str) -> Option<usize> {
        src.match_indices("#[cfg(test)]")
            .map(|(at, _)| at)
            .find(|&at| {
                src[at + "#[cfg(test)]".len()..]
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .is_some_and(|l| l.starts_with("mod ") || l.starts_with("pub mod "))
            })
    }

    /// A strategy's `prepare` never reads the planning inputs (`OpInput::plan`): they are not in the prepare key, so a prepare that
    /// read them would be served stale from the cache after a clamp, holder, travel or motion edit.
    #[test]
    fn no_prepare_reads_the_planning_inputs() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolpath/strategy");
        let mut bad = Vec::new();
        let mut prepares = 0;
        for ent in std::fs::read_dir(&dir).expect("read dir") {
            let p = ent.expect("dir entry").path();
            if p.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let src = std::fs::read_to_string(&p).expect("read source");
            for (at, _) in src.match_indices("    fn prepare(") {
                prepares += 1;
                // the body runs to the next method of the impl
                let rest = &src[at + 4..];
                let body = &rest[..rest.find("\n    fn ").unwrap_or(rest.len())];
                for pat in [".plan", "plan_env("] {
                    if body.match_indices(pat).any(|(i, _)| {
                        !body[i + pat.len()..]
                            .starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '(')
                            || pat.ends_with('(')
                    }) {
                        bad.push(format!("{}: `{pat}` in prepare", p.display()));
                    }
                }
            }
        }
        assert!(
            prepares >= 9,
            "every strategy's prepare was found ({prepares})"
        );
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn dressups_never_read_operation_kinds() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolpath/dressup");
        let mut bad = Vec::new();
        let forbidden = [
            "OpParams",
            ".p.kind",
            "\"outside\"",
            "\"inside\"",
            "\"online\"",
            "\"pocket\"",
            "\"vcarve\"",
            "\"drill\"",
            "\"inlay\"",
            "\"plug\"",
            "\"relief\"",
            "\"photo\"",
            "\"draw\"",
        ];
        for ent in std::fs::read_dir(&dir).expect("read dressup dir") {
            let p = ent.expect("dir entry").path();
            if p.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let src = std::fs::read_to_string(&p).expect("read source");
            for (i, line) in src.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") {
                    continue;
                }
                for &pat in &forbidden {
                    if t.contains(pat) {
                        bad.push(format!(
                            "{}:{}: dressup must read Role, not operation kind `{pat}`: `{t}`",
                            p.display(),
                            i + 1
                        ));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "dressup kind-coupling violations:\n{}",
            bad.join("\n")
        );
    }

    #[test]
    fn oppath_end_matches_emitter_position_across_ops_and_posts() {
        let verify_project =
            |data: &ProjectData,
             units: Units,
             post: &dyn Post,
             props: &std::collections::BTreeMap<String, PropValue>| {
                let mut machine = data.machine.clone().unwrap_or_default();
                crate::machines::normalize(&mut machine);
                let mut e = pipeline::new_emitter(data, &machine, units, post, props);
                let mut ts = ToolSt::default();
                let cancel = Cancel::never();
                for (k, o) in data.ops.iter().enumerate() {
                    e.oi = k;
                    let strat = strategy::find(o.p.kind, k).expect("known kind");
                    let input = input::resolve(
                        data,
                        OpEnv::of(data, &machine),
                        &input::PlanEnv::of(data, &machine),
                        k,
                        units,
                    )
                    .expect("operation");
                    let prep = strat.prepare(&input, &cancel).expect("prepare");
                    let planned = strat.plan(&prep, &input, e.cur, &cancel).expect("plan");
                    e.emit_op(&mut ts, &planned.path, &planned.tools);
                    assert_eq!(
                        planned.path.end,
                        e.cur,
                        "OpPath.end != Em.cur on op {} ({}) post {}",
                        k + 1,
                        o.p.kind,
                        post.name()
                    );
                }
            };

        let grbl = crate::post::for_machine(&Machine::default()).expect("grbl");
        let empty_props = std::collections::BTreeMap::new();
        for kind in [
            crate::sample::Kind::NamePlate,
            crate::sample::Kind::Box,
            crate::sample::Kind::Oval,
            crate::sample::Kind::Relief,
        ] {
            let mut p = crate::shapes::blank_project();
            crate::sample::fill_kind(&mut p.data, false, kind).expect("sample");
            verify_project(&p.data, Units::Metric, &*grbl, &empty_props);
        }
        // Drill + pen + TX-35 with length_offset = true and park_z
        verify_project(
            &drill_project(3.0, None),
            Units::Metric,
            &*grbl,
            &empty_props,
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let pen_json =
            std::fs::read_to_string(root.join("tests/data/hardware_pen_test.project.json"))
                .expect("pen project");
        let pen: ProjectFile = serde_json::from_str(&pen_json).expect("parse pen");
        verify_project(&pen.data, Units::Metric, &*grbl, &empty_props);
        let tx_json = std::fs::read_to_string(root.join("tests/data/tx35_two_tools.project.json"))
            .expect("tx35 project");
        let mut tx: ProjectFile = serde_json::from_str(&tx_json).expect("parse tx35");
        let (tx_machine, _) =
            crate::machines::read_folder(&root.join("examples/machines/tx35"), "tx35")
                .expect("tx35 machine");
        let tx_post = crate::post::for_machine(&tx_machine).expect("tx35 post");
        tx.data.machine = Some(tx_machine.clone());
        verify_project(&tx.data, Units::Metric, &*tx_post, &tx_machine.post_props);
    }

    #[test]
    fn emit_op_records_trochoid_ranges_from_loop_moves() {
        use oppath::{MoveKind, PathBuilder};
        let tool = Tool {
            id: "t1".into(),
            name: "Flat 6".into(),
            sys: "mm".into(),
            shape: "flat".into(),
            angle: 0.0,
            flutes: 2,
            dia: 6.0,
            rpm: 12000.0,
            feed: 1000.0,
            plunge: 300.0,
            so: 40.0,
            pd: 3.0,
            notes: String::new(),
            tip: 0.0,
            arc: 0.0,
            concave: false,
            flute: 0.0,
            shank: 0.0,
            stick: 0.0,
            color: None,
            number: None,
            length_offset: None,
        };
        let mut b = PathBuilder::new(0, [0.0, 0.0, 5.0]);
        b.tool(0, 5.0);
        b.rapid(Some(10.0), Some(10.0), None, MoveKind::Approach);
        b.feed(None, None, Some(-1.0), 300.0, MoveKind::Plunge);
        b.pn = 1;
        b.feed(Some(11.0), Some(10.0), Some(-1.0), 1000.0, MoveKind::Loop);
        b.feed(Some(12.0), Some(11.0), Some(-1.0), 1000.0, MoveKind::Loop);
        b.rapid(None, None, Some(5.0), MoveKind::Retract);
        let (path, ..) = b.finish();

        let mut e = Em {
            ev: vec![],
            cur: [0.0, 0.0, 5.0],
            lf: None,
            time: 0.0,
            tc: 0.0,
            pn: 0,
            oi: 0,
            lap: false,
            pw: None,
            troch: vec![],
            moves: vec![],
            last_ev: 0,
            alt: false,
            det: false,
            ox: 0.0,
            oy: 0.0,
            zt: 0.0,
            ku: 1.0,
            imp: false,
            rap: 3000.0,
            tsc: 1.0,
            spin: 0.0,
            rates: crate::motion::Rates::default(),
            capped: 0,
            manual_spindle: false,
            atc: false,
            length_offset: false,
            rearm: false,
            stop_prop: None,
            change_z: None,
            used: vec![],
            known: [false; 2],
            arcs: emit::ArcOut::LINES,
        };
        let mut ts = ToolSt::default();
        e.emit_op(&mut ts, &path, &[Some((tool, None)), None, None]);
        assert_eq!(e.troch.len(), 1);
        let (from, to) = e.troch[0];
        assert!(
            from < to && to < e.ev.len(),
            "expected trochoid range before final retract: {:?}",
            e.troch
        );
        assert_eq!(path.end, e.cur);
    }
}
