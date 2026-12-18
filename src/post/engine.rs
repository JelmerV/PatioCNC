//! The post engine: a [`Program`] rendered with a [`Package`].
//!
//! Steps, in this order (the golden files depend on it):
//! 1. **Arcs.** Runs of short cuts are fitted as arcs (`arcs::fit_items_from`) on the numbers as the post writes them (in the output
//!    units, rounded by the X/Y format): over the whole program with the `arcs` property on, else over the trochoidal ranges only;
//!    nothing when `caps.arcs = "none"` (with a note). The fitter's position comes from the program's moves only (from where the tool
//!    is at the start of a range), never from the text of other lines. Fitting comes before rendering, so that a post with modal words
//!    renders the arcs in order.
//! 2. **Events.** Each event through its scripted handler or template, in order: a fitted arc through `on_circular`, in place of the cuts it
//!    replaces. The engine keeps the full current position in work mm (for `{X:park}`, modal axes and an `Arc` event's centre),
//!    what each modal word last wrote and the last motion code. A cut that moves no axis (it only sets the feed) writes no line when
//!    the F word is modal: the next cut writes the feed. It forgets the modal words at a tool change and a stop (they are written
//!    again: the controller's macro or the operator may have moved the machine), each axis on the next move along it: X and Y on a
//!    move across, Z on a move up or down. A reset never adds an axis to a move (the X/Y move after a tool change does not come down
//!    from the changer's height on the way, a lift after a stop does not go across).
//! 3. **The machine's start and end code** (the `start_code` and `end_code` properties): the start code before the first line of the
//!    event at `Meta.start_at`, the end code before the last line, whole-line `(…)` comments in the comment style.
//! 4. **Line numbers** (`N10`, step 10) over everything, with the `line_numbers` property on.
//!
//! A source map follows the lines: the event of each line (a fitted arc: the first cut it replaces; start and end code: none).
//!
//! The property values come from the machine (`PostCtx.props`, its `post_props`), else the package's defaults; a name the package
//! does not have, or a value of the wrong type, is an error naming the machine. (A user post writes millimetres only: the generator
//! refuses inches for it, `Post::writes_inches`.)
use super::manifest::{Mode, Package};
use super::script::{self, Effect, Runtime, Script};
use super::template::{Cond, Filter, Flag, Handler, Line, Part, Var, Word};
use super::{
    text, ArcSupport, CommentStyle, DwellUnit, PostCtx, PostError, PropValue, Rendered, SpindleCtl,
};
use crate::arcs::{self, Item};
use crate::i18n::{tr, tr_n};
use crate::model::Units;
use crate::program::{CommentKind, DwellWhy, Event, Program, ToolRef, Xyz};
use rhai::{Dynamic, Map};
use std::borrow::Cow;

/// A fitted arc, in event terms: it replaces the cuts `first..=last`, ends at `end` and has its centre `ij` from its start (both in
/// the output units, as the fitter read and rounded them).
#[derive(Clone, Copy)]
struct Fit {
    first: usize,
    last: usize,
    end: [f64; 2],
    ij: [f64; 2],
    cw: bool,
}

/// What a handler sees of one event.
#[derive(Default)]
struct Ev<'a> {
    flags: u32,
    /// Moves: the target position in work mm (the axes not given: the current position), and which axes are given.
    target: [Option<f64>; 3],
    given: u8,
    /// A fitted arc: its end X and Y and its centre, already in the output units.
    end_units: Option<[f64; 2]>,
    ij: Option<([f64; 2], bool)>,
    motion: usize,
    /// The feed (mm/min) and whether the event gives it.
    feed: Option<(f64, bool)>,
    rpm: Option<f64>,
    dwell: Option<f64>,
    park: Option<&'a Xyz>,
    text: Option<&'a str>,
    message: Option<&'a str>,
    section: Option<(usize, &'a str)>,
    tool: Option<&'a ToolRef>,
    next_tool: Option<&'a ToolRef>,
}

impl Ev<'_> {
    fn script_data(&self, h: Handler, unit_factor: f64) -> Result<Map, &'static str> {
        let text_bytes = self.text.map_or(0, str::len)
            + self.message.map_or(0, str::len)
            + self.section.map_or(0, |(_, name)| name.len())
            + self.tool.map_or(0, |t| t.name.len())
            + self.next_tool.map_or(0, |t| t.name.len());
        if text_bytes > script::STRING_BYTES {
            return Err("event text exceeds the script data limit");
        }

        let tool = |t: &ToolRef| {
            script::map([
                ("number", i64::from(t.number).into()),
                ("offset", i64::from(t.offset()).into()),
                ("name", t.name.as_str().into()),
            ])
        };
        let flags: Map = h
            .flags()
            .map(|(name, flag)| (name.into(), (self.flags & flag.bit() != 0).into()))
            .collect();
        let mut map = script::map([("flags", flags.into())]);
        match h {
            Handler::Open => {}
            Handler::Section | Handler::SectionEnd => {
                if let Some((index, name)) = self.section {
                    map.insert(
                        "section".into(),
                        script::map([
                            ("number", ((index + 1) as i64).into()),
                            ("name", name.into()),
                        ])
                        .into(),
                    );
                }
            }
            Handler::SectionTool => {
                map.insert(
                    "tool".into(),
                    self.tool.map_or(Dynamic::UNIT, |t| tool(t).into()),
                );
                map.insert(
                    "next_tool".into(),
                    self.next_tool.map_or(Dynamic::UNIT, |t| tool(t).into()),
                );
                map.insert("rpm".into(), script::number(self.rpm));
            }
            Handler::Rapid | Handler::Linear | Handler::Circular => {
                let mut target = self.target;
                if let Some([x, y]) = self.end_units {
                    target[0] = Some(x * unit_factor);
                    target[1] = Some(y * unit_factor);
                }
                for (i, (axis, given)) in [("x", "x_given"), ("y", "y_given"), ("z", "z_given")]
                    .into_iter()
                    .enumerate()
                {
                    map.insert(axis.into(), script::number(target[i]));
                    map.insert(given.into(), (self.given & (1 << i) != 0).into());
                }
                if h != Handler::Rapid {
                    map.insert("feed".into(), script::number(self.feed.map(|(f, _)| f)));
                    map.insert(
                        "write_feed".into(),
                        self.feed.is_some_and(|(_, g)| g).into(),
                    );
                }
                if let Some(([i, j], fitted)) = self.ij {
                    let k = if fitted { unit_factor } else { 1.0 };
                    map.insert("i".into(), (i * k).into());
                    map.insert("j".into(), (j * k).into());
                    map.insert("clockwise".into(), (self.motion == 2).into());
                }
            }
            Handler::Dwell => {
                map.insert("dwell".into(), script::number(self.dwell));
            }
            Handler::Command => {
                map.insert("rpm".into(), script::number(self.rpm));
                map.insert(
                    "message".into(),
                    self.message.map_or(Dynamic::UNIT, Into::into),
                );
            }
            Handler::Comment => {
                map.insert("text".into(), self.text.map_or(Dynamic::UNIT, Into::into));
            }
            Handler::Close => {
                let park = |i| script::number(self.park.and_then(|p| p.get(i)));
                map.insert(
                    "park".into(),
                    script::map([("x", park(0)), ("y", park(1)), ("z", park(2))]).into(),
                );
            }
        }
        Ok(map)
    }
}

/// What the engine remembers between events.
#[derive(Default, Clone)]
struct State {
    pos: [Option<f64>; 3],
    /// The text each modal word last wrote (`None`: forgotten, the next one is written).
    last: [Option<String>; 8],
    motion: Option<usize>,
    /// The name of the open section (for `on_section_end`).
    section: (usize, String),
}

impl State {
    fn forget(&mut self) {
        for l in self.last.iter_mut() {
            *l = None;
        }
        self.motion = None;
    }
    fn moved(&mut self, to: &Xyz) {
        for i in 0..3 {
            if let Some(v) = to.get(i) {
                self.pos[i] = Some(v);
            }
        }
    }
}

struct Renderer<'a> {
    pkg: &'a Package,
    prog: &'a Program,
    props: &'a [PropValue],
    inch: bool,
    k: f64,
    st: State,
    lines: Vec<String>,
    source: Vec<Option<usize>>,
    /// A scratch renderer of the arc plan: it only counts the lines an event writes.
    planning: bool,
    /// The events that are tool changes, in order, and how many have been rendered.
    tools: &'a [usize],
    tool_k: usize,
    scratch: String,
    script: Option<Runtime>,
    script_notes: Vec<String>,
    script_bytes: usize,
    /// Requested dwells left out because the controller cannot dwell (`caps.dwell = "none"`), for a note.
    dropped_dwells: usize,
    /// Whether to give up (the generation was cancelled): asked every [`STOP_EVERY`] steps of the long loops.
    stop: &'a dyn Fn() -> bool,
}

/// Events (or arc-plan steps) the engine renders between two looks at `Renderer::stop`: a fraction of a millisecond of work.
const STOP_EVERY: usize = 4096;
/// Steps of the arc guard's pass between two looks: each fitted arc it meets is proved against the V-carve's geometry, which
/// takes far longer than writing an event.
const GUARD_STOP_EVERY: usize = 256;

const MOTION: [&str; 4] = ["G0", "G1", "G2", "G3"];

impl Package {
    pub(crate) fn render_program(
        &self,
        prog: &Program,
        ctx: &PostCtx,
    ) -> Result<Rendered, PostError> {
        self.render_program_guarded(prog, ctx, None, &|| false)
    }

    pub(crate) fn render_program_guarded(
        &self,
        prog: &Program,
        ctx: &PostCtx,
        guard: Option<&mut dyn super::ArcGuard>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Rendered, PostError> {
        let m = &prog.meta;
        let inch = m.units == Units::Imperial;
        let props = self.prop_values(ctx)?;
        let script = self
            .script
            .as_ref()
            .filter(|s| s.handlers.iter().any(Option::is_some))
            .map(|s| {
                s.runtime(
                    &self.props,
                    &props,
                    if inch { "G20" } else { "G21" },
                    m.wcs,
                    ctx.safe_z,
                )
            })
            .transpose()?;
        let flag = |key: &str| {
            self.props
                .iter()
                .position(|p| p.key == key)
                .is_some_and(|i| matches!(props[i], PropValue::Bool(true)))
        };
        let style = self.caps.comments;
        // the machine's own lines, trimmed, without blank ones, whole-line (…) in the comment style
        let code = |key: &str| -> Vec<String> {
            match self
                .props
                .iter()
                .position(|p| p.key == key)
                .map(|i| &props[i])
            {
                Some(PropValue::Text(t)) => t
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .filter_map(|l| text::machine_line(style, l))
                    .collect(),
                _ => vec![],
            }
        };
        let (numbered, arcs_on, start_code, end_code) = (
            flag(super::LINE_NUMBERS),
            flag(super::ARCS),
            code(super::START_CODE),
            code(super::END_CODE),
        );
        let k = m.units.factor();
        let tools: Vec<usize> = prog
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Event::ToolChange { .. }))
            .map(|(i, _)| i)
            .collect();
        let mut r = Renderer {
            pkg: self,
            prog,
            props: &props,
            inch,
            k,
            st: State::default(),
            lines: Vec::with_capacity(prog.events.len() + 8),
            source: Vec::with_capacity(prog.events.len() + 8),
            planning: false,
            tools: &tools,
            tool_k: 0,
            scratch: String::new(),
            script,
            script_notes: vec![],
            script_bytes: 0,
            dropped_dwells: 0,
            stop,
        };
        let mut notes = Vec::new();
        let (fits, troch_arcs, arcs) = r.plan_arcs(arcs_on, guard, &mut notes)?;
        // the arcs the program itself holds (a strategy's exact circles) are written as arcs too
        let arcs = arcs
            + prog
                .events
                .iter()
                .filter(|e| matches!(e, Event::Arc(_)))
                .count();

        let ev = &prog.events;
        let mut fi = 0;
        let mut i = 0;
        let mut steps = 0usize;
        while i < ev.len() {
            r.look(steps)?;
            steps += 1;
            if let Some(f) = fits.get(fi).filter(|f| f.first == i) {
                r.arc(f)?;
                // the cuts it replaces move the tool; anything between them writes no line (it was not a line for the fitter either)
                for (j, e) in ev.iter().enumerate().take(f.last + 1).skip(f.first) {
                    match e {
                        Event::Feed { to, .. } => r.st.moved(to),
                        _ => r.event(j)?,
                    }
                }
                i = f.last + 1;
                fi += 1;
                continue;
            }
            r.event(i)?;
            i += 1;
        }
        notes.append(&mut r.script_notes);
        if r.dropped_dwells > 0 {
            notes.push(tr_n(r.dropped_dwells as u64, "This post cannot dwell (caps.dwell = \"none\"): {n} requested pause (G4) was left out.",
                            "This post cannot dwell (caps.dwell = \"none\"): {n} requested pauses (G4) were left out."));
        }
        let (mut lines, mut source) = (r.lines, r.source);

        // the machine's own lines, after the fitting so it never sees them: before the event at start_at, and before the last line
        let (start_lines, end_lines) = (start_code.len(), end_code.len());
        if !start_code.is_empty() || !end_code.is_empty() {
            let start = source.partition_point(|s| s.is_some_and(|e| e < m.start_at));
            let last = lines.len().saturating_sub(1);
            for (j, l) in end_code.into_iter().enumerate() {
                lines.insert(last + j, l);
                source.insert(last + j, None);
            }
            for (j, l) in start_code.into_iter().enumerate() {
                lines.insert(start + j, l);
                source.insert(start + j, None);
            }
        }
        if numbered {
            lines = super::number_lines(lines);
        }
        if let Some(max) = self.caps.max_line_len {
            if let Some((n, l)) = lines.iter().enumerate().find(|(_, l)| l.len() > max) {
                return Err(PostError { file: self.file.clone(), line: None, message: format!("line {} of the program has {} characters, more than the controller reads (caps.max_line_len = {max}): {l}", n + 1, l.len()) });
            }
        }
        Ok(Rendered {
            lines,
            source,
            extension: self.extension.clone(),
            line_ending: self.line_ending,
            notes,
            troch_arcs,
            arcs,
            numbered,
            start_lines,
            end_lines,
        })
    }

    /// The property values, by the package's list: the machine's (`PostCtx.props`), or the defaults. A machine value for a property the
    /// package does not have, or of the wrong type, is an error naming the machine, the property and what it must be: a mistyped name
    /// would otherwise leave a setting the user believes is on at its default.
    pub(crate) fn prop_values(&self, ctx: &PostCtx) -> Result<Vec<PropValue>, PostError> {
        let fail = |message: String| PostError {
            file: self.file.clone(),
            line: None,
            message,
        };
        let who = super::machine::machine_label(ctx.machine);
        if let Some(k) = ctx
            .props
            .keys()
            .find(|k| !self.props.iter().any(|p| &p.key == *k))
        {
            let have = if self.props.is_empty() {
                "none".to_string()
            } else {
                self.props
                    .iter()
                    .map(|p| p.key.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            return Err(fail(format!("{who}: its post property `{k}` is not a property of the post \"{}\" (its properties: {have}): correct the name, or remove it from the machine's settings (post_props in machine.json)", self.name)));
        }
        self.props.iter().enumerate().map(|(i, p)| {
            // Defaults reach the same templates as overrides, so they need the same validation (including line breaks): the one check the
            // machine manager's form makes too (`props::check`)
            let given = ctx.props.get(&p.key).unwrap_or(&p.default);
            super::props::check(p, self.prop_in_line[i], given).map_err(|e| match e {
                super::props::PropProblem::NotOneLine => fail(format!("{who}: its post property `{}` has more than one line, but a template writes it within one line ({{prop.{}}}): give it one line", p.key, p.key)),
                _ => {
                    let shown = match given { PropValue::Text(t) => format!("\"{t}\""), _ => given.to_string() };
                    fail(format!("{who}: its post property `{}` is {shown} ({}), but the post \"{}\" wants {}", p.key, given.kind_name(), self.name, p.kind.expected()))
                }
            })
        }).collect()
    }
}

impl<'a> Renderer<'a> {
    fn err(&self, message: String) -> PostError {
        PostError {
            file: self.pkg.file.clone(),
            line: None,
            message,
        }
    }

    /// Which runs become arcs (step 1).
    fn plan_arcs(
        &mut self,
        arcs_on: bool,
        guard: Option<&mut dyn super::ArcGuard>,
        notes: &mut Vec<String>,
    ) -> Result<(Vec<Fit>, usize, usize), PostError> {
        let m = &self.prog.meta;
        if !arcs_on && m.troch.is_empty() {
            return Ok((vec![], 0, 0));
        }
        if self.pkg.caps.arcs == ArcSupport::None {
            notes.push(tr("This post writes no arcs (G2/G3): circles and trochoidal loops stay as short straight moves.").to_string());
            return Ok((vec![], 0, 0));
        }
        let n = self.prog.events.len();
        let ranges: Vec<(usize, usize)> = if arcs_on {
            vec![(0, n)]
        } else {
            m.troch.clone()
        };
        let (xf, yf) = (
            self.pkg.words[Word::X.idx()].format,
            self.pkg.words[Word::Y.idx()].format,
        );
        let dec = self.pkg.words[Word::I.idx()]
            .format
            .decimals(self.inch)
            .unwrap_or(12) as usize;
        let sweep = arcs::max_sweep(self.pkg.caps.max_arc_sweep);
        let (inch, k) = (self.inch, self.k);
        let rd = |f: &crate::post::text::Format, v: Option<f64>| v.map(|v| f.value(v, inch, k));
        let mut fits = Vec::new();
        let mut count = 0;
        let mut items: Vec<Item> = Vec::new();
        let mut from: Vec<usize> = Vec::new();
        // the program's own position (work mm) up to the range being planned: where the tool is when the range starts
        let (mut px, mut py, mut walked) = (None, None, 0usize);
        for (a, b) in ranges {
            items.clear();
            from.clear();
            for e in &self.prog.events[walked.min(a)..a] {
                let to = match e {
                    Event::Rapid { to } | Event::Feed { to, .. } => Some(to),
                    Event::Arc(c) => Some(&c.to),
                    Event::ProgramEnd { park: Some(p) } => Some(p),
                    _ => None,
                };
                if let Some(to) = to {
                    px = to.x().or(px);
                    py = to.y().or(py);
                }
            }
            walked = walked.max(a);
            let start = match (rd(&xf, px), rd(&yf, py)) {
                (Some(x), Some(y)) => Some([x, y]),
                _ => None,
            };
            for i in a..b.min(n) {
                self.look(i - a)?;
                match &self.prog.events[i] {
                    Event::Feed { to, write_feed, .. }
                        if to.z().is_none() && (to.x().is_some() || to.y().is_some()) =>
                    {
                        items.push(Item::Cut {
                            x: rd(&xf, to.x()),
                            y: rd(&yf, to.y()),
                            f: *write_feed,
                        });
                        from.push(i);
                    }
                    Event::Feed { to, .. } | Event::Rapid { to } => {
                        items.push(Item::Other {
                            x: rd(&xf, to.x()),
                            y: rd(&yf, to.y()),
                        });
                        from.push(i);
                    }
                    Event::Arc(c) => {
                        items.push(Item::Other {
                            x: rd(&xf, c.to.x()),
                            y: rd(&yf, c.to.y()),
                        });
                        from.push(i);
                    }
                    // any other event: each line it writes breaks a run, but gives no position: the position comes from the program's
                    // moves only, never from X/Y words in a stop message or a tool name; an event that writes no line is not there for
                    // the fitter
                    _ => {
                        let mut s = Renderer {
                            pkg: self.pkg,
                            prog: self.prog,
                            props: self.props,
                            inch,
                            k,
                            st: State::default(),
                            lines: vec![],
                            source: vec![],
                            planning: true,
                            tools: self.tools,
                            tool_k: self.tools.partition_point(|&t| t < i),
                            scratch: String::new(),
                            script: None,
                            script_notes: vec![],
                            script_bytes: 0,
                            dropped_dwells: 0,
                            stop: self.stop,
                        };
                        s.event(i)?;
                        for _ in &s.lines {
                            items.push(Item::Other { x: None, y: None });
                            from.push(i);
                        }
                    }
                }
            }
            let fitted = arcs::fit_items_until(&items, start, dec, k, sweep, self.stop);
            let Some(fitted) = fitted else {
                return Err(self.stopped());
            };
            for f in fitted {
                fits.push(Fit {
                    first: from[f.first],
                    last: from[f.last],
                    end: f.end,
                    ij: f.ij,
                    cw: f.cw,
                });
                count += 1;
            }
        }
        fits.sort_by_key(|f| f.first);
        if let Some(g) = guard {
            if !fits.is_empty() {
                let zf = self.pkg.words[Word::Z.idx()].format;
                let mut kept: Vec<Fit> = Vec::with_capacity(fits.len());
                let mut fi = 0usize;
                let mut i = 0usize;
                let mut cur_op: Option<usize> = None;
                let mut cur_tool = String::new();
                let mut pos = [0.0_f64; 3];
                let mut has_pos = [false; 3];
                let ev = &self.prog.events;
                let mut steps = 0usize;
                while i < n {
                    if steps.is_multiple_of(GUARD_STOP_EVERY) && (self.stop)() {
                        return Err(self.stopped());
                    }
                    steps += 1;
                    if let Some(f) = fits.get(fi).filter(|f| f.first == i) {
                        let accepted = if has_pos[0] && has_pos[1] && has_pos[2] {
                            let start_mm = [pos[0], pos[1]];
                            let end_mm = [f.end[0] * k, f.end[1] * k];
                            let center_mm = [pos[0] + f.ij[0] * k, pos[1] + f.ij[1] * k];
                            let rad =
                                (start_mm[0] - center_mm[0]).hypot(start_mm[1] - center_mm[1]);
                            let mut max_sag = 0.0_f64;
                            let mut p_cur = start_mm;
                            for e_sub in &ev[f.first..=f.last] {
                                if let Event::Feed { to, .. } = e_sub {
                                    let nx = rd(&xf, to.x()).map_or(p_cur[0], |v| v * k);
                                    let ny = rd(&yf, to.y()).map_or(p_cur[1], |v| v * k);
                                    let mid = [0.5 * (p_cur[0] + nx), 0.5 * (p_cur[1] + ny)];
                                    let dm = (mid[0] - center_mm[0]).hypot(mid[1] - center_mm[1]);
                                    max_sag = max_sag.max((rad - dm).abs());
                                    p_cur = [nx, ny];
                                }
                            }
                            let cand = super::ArcCandidate {
                                op: cur_op,
                                tool_id: &cur_tool,
                                start_work_mm: start_mm,
                                end_work_mm: end_mm,
                                center_work_mm: center_mm,
                                z_work_mm: pos[2],
                                cw: f.cw,
                                max_chord_sagitta_mm: max_sag,
                            };
                            g.accept_arc(&cand)
                        } else {
                            true
                        };
                        fi += 1;
                        if accepted {
                            kept.push(*f);
                            pos[0] = f.end[0] * k;
                            pos[1] = f.end[1] * k;
                            i = f.last + 1;
                            continue;
                        }
                        // Rejected locally: fall through and process events f.first..=f.last as linear moves.
                    }
                    match &ev[i] {
                        Event::OperationStart { index, .. } => cur_op = Some(*index),
                        Event::OperationEnd { .. } => cur_op = None,
                        Event::ToolChange { tool } => cur_tool = tool.id.clone(),
                        Event::Rapid { to } => {
                            if let Some(x) = rd(&xf, to.x()) {
                                pos[0] = x * k;
                                has_pos[0] = true;
                            }
                            if let Some(y) = rd(&yf, to.y()) {
                                pos[1] = y * k;
                                has_pos[1] = true;
                            }
                            if let Some(z) = rd(&zf, to.z()) {
                                pos[2] = z * k;
                                has_pos[2] = true;
                            }
                        }
                        Event::Feed { to, .. } => {
                            let prev = pos;
                            let prev_ok = has_pos[0] && has_pos[1] && has_pos[2];
                            if let Some(x) = rd(&xf, to.x()) {
                                pos[0] = x * k;
                                has_pos[0] = true;
                            }
                            if let Some(y) = rd(&yf, to.y()) {
                                pos[1] = y * k;
                                has_pos[1] = true;
                            }
                            if let Some(z) = rd(&zf, to.z()) {
                                pos[2] = z * k;
                                has_pos[2] = true;
                            }
                            if prev_ok && has_pos[0] && has_pos[1] && has_pos[2] {
                                g.observe_linear(cur_op, &cur_tool, prev, pos);
                            }
                        }
                        Event::Arc(c) => {
                            if let Some(x) = rd(&xf, c.to.x()) {
                                pos[0] = x * k;
                                has_pos[0] = true;
                            }
                            if let Some(y) = rd(&yf, c.to.y()) {
                                pos[1] = y * k;
                                has_pos[1] = true;
                            }
                            if let Some(z) = rd(&zf, c.to.z()) {
                                pos[2] = z * k;
                                has_pos[2] = true;
                            }
                        }
                        Event::ProgramEnd { park: Some(p) } => {
                            if let Some(x) = rd(&xf, p.x()) {
                                pos[0] = x * k;
                                has_pos[0] = true;
                            }
                            if let Some(y) = rd(&yf, p.y()) {
                                pos[1] = y * k;
                                has_pos[1] = true;
                            }
                            if let Some(z) = rd(&zf, p.z()) {
                                pos[2] = z * k;
                                has_pos[2] = true;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                count = kept.len();
                fits = kept;
            }
        }
        Ok(if arcs_on {
            (fits, 0, count)
        } else {
            (fits, count, 0)
        })
    }

    /// Gives up, with an error, when the caller's `stop` says so; asked on every [`STOP_EVERY`]-th step `n` of a loop.
    fn look(&self, n: usize) -> Result<(), PostError> {
        if n.is_multiple_of(STOP_EVERY) && (self.stop)() {
            return Err(self.stopped());
        }
        Ok(())
    }

    /// The error of a render given up on (`stop`): the caller tells it from a failure by its own flag.
    fn stopped(&self) -> PostError {
        PostError {
            file: self.pkg.file.clone(),
            line: None,
            message: "rendering stopped: the generation was cancelled".into(),
        }
    }

    /// A fitted arc through `on_circular`, from the event of its first cut.
    fn arc(&mut self, f: &Fit) -> Result<(), PostError> {
        let Event::Feed {
            feed, write_feed, ..
        } = &self.prog.events[f.first]
        else {
            return Err(self.err("an arc must start at a cut".into()));
        };
        let ev = Ev {
            target: [None, None, self.st.pos[2]],
            given: 0b011,
            end_units: Some(f.end),
            ij: Some((f.ij, true)),
            motion: if f.cw { 2 } else { 3 },
            feed: Some((*feed, *write_feed)),
            ..Ev::default()
        };
        self.handler(Handler::Circular, &ev, f.first)
    }

    /// Event `i` through its handler (step 2).
    fn event(&mut self, i: usize) -> Result<(), PostError> {
        let (prog, pkg) = (self.prog, self.pkg);
        let caps = &pkg.caps;
        let target = |st: &State, to: &Xyz| {
            let mut t = st.pos;
            for (a, v) in t.iter_mut().enumerate() {
                if let Some(x) = to.get(a) {
                    *v = Some(x);
                }
            }
            t
        };
        let given =
            |to: &Xyz| (0..3).fold(0u8, |m, a| if to.get(a).is_some() { m | 1 << a } else { m });
        match &prog.events[i] {
            Event::Comment { text, kind } => {
                let f = match kind {
                    CommentKind::Info => Flag::Info,
                    CommentKind::Operation => Flag::Operation,
                    CommentKind::Pass => Flag::Pass,
                    CommentKind::Warning => Flag::Warning,
                };
                self.handler(
                    Handler::Comment,
                    &Ev {
                        flags: f.bit(),
                        text: Some(text),
                        ..Ev::default()
                    },
                    i,
                )
            }
            Event::Setup => self.handler(Handler::Open, &Ev::default(), i),
            Event::OperationStart { index, name } => {
                // a section start changes nothing on the machine: the modal words go on (VCarve's form)
                self.st.section = (*index, name.clone());
                self.handler(
                    Handler::Section,
                    &Ev {
                        section: Some((*index, name)),
                        ..Ev::default()
                    },
                    i,
                )
            }
            Event::OperationEnd { index } => {
                let name = if self.st.section.0 == *index {
                    std::mem::take(&mut self.st.section.1)
                } else {
                    String::new()
                };
                self.handler(
                    Handler::SectionEnd,
                    &Ev {
                        section: Some((*index, &name)),
                        ..Ev::default()
                    },
                    i,
                )
            }
            Event::ToolChange { tool } => {
                self.st.forget();
                let k = self.tool_k;
                self.tool_k += 1;
                let next = self.tools.get(k + 1).and_then(|&j| match &prog.events[j] {
                    Event::ToolChange { tool } => Some(&**tool),
                    _ => None,
                });
                // the speed this tool starts at: the spindle start that follows, before the next move
                let rpm = prog.events[i + 1..]
                    .iter()
                    .take_while(|e| {
                        !matches!(
                            e,
                            Event::Rapid { .. }
                                | Event::Feed { .. }
                                | Event::Arc(_)
                                | Event::ToolChange { .. }
                                | Event::ProgramEnd { .. }
                        )
                    })
                    .find_map(|e| match e {
                        Event::SpindleOn { rpm } => Some(*rpm),
                        _ => None,
                    });
                let flags = if k == 0 { Flag::First.bit() } else { 0 }
                    | if next.is_some() {
                        Flag::HasNext.bit()
                    } else {
                        0
                    };
                let ev = Ev {
                    flags,
                    tool: Some(tool),
                    next_tool: next,
                    rpm,
                    ..Ev::default()
                };
                // with a manual change the stop before it tells the operator; a tool changer must be told
                if caps.tool_change_halts() {
                    self.must_write(
                        Handler::SectionTool,
                        &ev,
                        i,
                        "changes the tool",
                        "on_section_tool",
                    )
                } else {
                    self.handler(Handler::SectionTool, &ev, i)
                }
            }
            Event::SpindleOn { rpm } => {
                if caps.spindle == SpindleCtl::Manual {
                    return Err(self.err("the program starts the spindle, but this post's spindle is run by hand (caps.spindle = \"manual\"): the generator must ask the operator with a stop".into()));
                }
                self.must_write(
                    Handler::Command,
                    &Ev {
                        flags: Flag::SpindleOn.bit(),
                        rpm: Some(*rpm),
                        ..Ev::default()
                    },
                    i,
                    "starts the spindle",
                    "on_command ?spindle_on",
                )
            }
            Event::SpindleOff => {
                if caps.spindle == SpindleCtl::Manual {
                    return Err(self.err("the program stops the spindle, but this post's spindle is run by hand (caps.spindle = \"manual\")".into()));
                }
                self.must_write(
                    Handler::Command,
                    &Ev {
                        flags: Flag::SpindleOff.bit(),
                        ..Ev::default()
                    },
                    i,
                    "stops the spindle",
                    "on_command ?spindle_off",
                )
            }
            Event::Dwell { seconds, why } => {
                let dwell = match caps.dwell {
                    DwellUnit::Seconds => Some(*seconds),
                    DwellUnit::Milliseconds => Some(seconds * 1000.0),
                    DwellUnit::None => None,
                };
                let flags = match why {
                    DwellWhy::SpinUp => Flag::SpinUp,
                    DwellWhy::Requested => Flag::Requested,
                }
                .bit();
                // the scratch renderers of the arc plan do not count
                if dwell.is_none() && *why == DwellWhy::Requested && !self.planning {
                    self.dropped_dwells += 1;
                }
                self.handler(
                    Handler::Dwell,
                    &Ev {
                        flags,
                        dwell,
                        ..Ev::default()
                    },
                    i,
                )
            }
            Event::Rapid { to } => {
                let ev = Ev {
                    target: target(&self.st, to),
                    given: given(to),
                    motion: 0,
                    ..Ev::default()
                };
                self.handler(Handler::Rapid, &ev, i)?;
                self.st.moved(to);
                Ok(())
            }
            Event::Feed {
                to,
                feed,
                write_feed,
            } => {
                // a cut that moves no axis only sets the feed: with a modal F the next cut writes it (as VCarve does), so no line of its own
                if to.is_empty() && pkg.words[Word::F.idx()].mode == Mode::Modal {
                    return Ok(());
                }
                let ev = Ev {
                    target: target(&self.st, to),
                    given: given(to),
                    motion: 1,
                    feed: Some((*feed, *write_feed)),
                    ..Ev::default()
                };
                self.handler(Handler::Linear, &ev, i)?;
                self.st.moved(to);
                Ok(())
            }
            Event::Arc(a) => {
                let (Some(x0), Some(y0)) = (self.st.pos[0], self.st.pos[1]) else {
                    return Err(self.err(
                        "an arc before the program has given X and Y: its start is unknown".into(),
                    ));
                };
                let ev = Ev {
                    target: target(&self.st, &a.to),
                    given: given(&a.to),
                    motion: if a.cw { 2 } else { 3 },
                    ij: Some(([a.center[0] - x0, a.center[1] - y0], false)),
                    feed: Some((a.feed, a.write_feed)),
                    ..Ev::default()
                };
                self.handler(Handler::Circular, &ev, i)?;
                self.st.moved(&a.to);
                Ok(())
            }
            Event::Stop { message, optional } => {
                self.st.forget();
                let (f, key) = if *optional {
                    (Flag::OptionalStop, "on_command ?optional_stop")
                } else {
                    (Flag::Stop, "on_command ?stop")
                };
                self.must_write(
                    Handler::Command,
                    &Ev {
                        flags: f.bit(),
                        message: Some(message),
                        ..Ev::default()
                    },
                    i,
                    "stops for the operator",
                    key,
                )
            }
            Event::ProgramEnd { park } => {
                self.handler(
                    Handler::Close,
                    &Ev {
                        park: park.as_ref(),
                        ..Ev::default()
                    },
                    i,
                )?;
                if let Some(p) = park {
                    self.st.moved(p);
                }
                Ok(())
            }
        }
    }

    /// `handler` for an event the machine must not miss (a spindle start or stop, a stop for the operator, a tool change the controller
    /// makes): a handler must emit a line for it.
    fn must_write(
        &mut self,
        h: Handler,
        ev: &Ev,
        src: usize,
        what: &str,
        key: &str,
    ) -> Result<(), PostError> {
        let n = self.lines.len();
        self.handler(h, ev, src)?;
        if let Some(script) = &self.pkg.script {
            if let Some(line) = script.handlers[h.idx()] {
                if !self.planning
                    && self.lines[n..]
                        .iter()
                        .all(|l| l.trim_start().starts_with(['(', ';']))
                {
                    return Err(PostError { file: script.file.clone(), line: Some(line),
                        message: format!("the program {what} (event {src}), but {key} writes no command for it: add a block for it") });
                }
            }
        }
        if self.lines.len() == n {
            return Err(self.err(format!("the program {what} (event {src}), but {key} writes nothing for it: add a line for it")));
        }
        Ok(())
    }

    /// The first choice is a named script function. Templates remain the fallback for the other handlers.
    fn handler(&mut self, h: Handler, ev: &Ev, src: usize) -> Result<(), PostError> {
        let pkg = self.pkg;
        if let Some(script) = &pkg.script {
            if let Some(line) = script.handlers[h.idx()] {
                if self.planning {
                    // A scripted non-motion event is an arc boundary. Never execute it while planning.
                    self.lines.push(String::new());
                    self.source.push(Some(src));
                } else {
                    self.script_handler(script, h, ev, src, line)?;
                }
                return Ok(());
            }
        }
        for line in &pkg.templates[h.idx()].lines {
            if let Some(l) = self.template_line(line, ev) {
                self.lines.push(l);
                self.source.push(Some(src));
            }
        }
        Ok(())
    }

    fn template_line(&mut self, line: &Line, ev: &Ev) -> Option<String> {
        if let Some((c, neg)) = line.cond {
            let on = match c {
                Cond::Prop(p) => matches!(self.props[p], PropValue::Bool(true)),
                Cond::Flag(f) => ev.flags & f.bit() != 0,
            };
            if on == neg {
                return None;
            }
        }
        let style = self.pkg.caps.comments;
        if line.comment && style == CommentStyle::None {
            return None;
        }
        self.line(line, ev, style)
    }

    fn script_handler(
        &mut self,
        script: &Script,
        h: Handler,
        ev: &Ev,
        src: usize,
        handler_line: usize,
    ) -> Result<(), PostError> {
        let fail = |line: Option<usize>, message| PostError {
            file: script.file.clone(),
            line: line.or(Some(handler_line)),
            message: format!("{} (event {src}): {message}", h.key()),
        };
        let event = ev
            .script_data(h, self.k)
            .map_err(|e| fail(None, e.into()))?;
        let runtime = self
            .script
            .as_ref()
            .ok_or_else(|| fail(None, "script runtime is unavailable".into()))?;
        let requests = runtime
            .run(script, h, event)
            .map_err(|e| fail(script::error_line(&e), script::error_message(&e)))?;
        for request in requests {
            let fail = |msg| fail(request.line, msg);
            let line = match request.effect {
                Effect::Block => {
                    let origin = super::template::Origin {
                        file: &script.file,
                        line: request.line,
                    };
                    let block = super::template::parse(&request.text, h, &self.pkg.props, &origin)
                        .map_err(|e| fail(e.message))?;
                    let Some(line) = block.lines.first() else {
                        continue;
                    };
                    for p in line
                        .parts
                        .iter()
                        .chain(line.inline.iter().flat_map(|(_, parts)| parts))
                    {
                        if let Part::Var {
                            v: Var::Prop(i), ..
                        } = p
                        {
                            let prop = &self.pkg.props[*i];
                            super::props::check(prop, true, &self.props[*i]).map_err(|e| {
                                fail(format!("property {}: {}", prop.key, e.message()))
                            })?;
                        }
                    }
                    self.template_line(line, ev)
                }
                Effect::Comment => {
                    text::comment_line(self.pkg.caps.comments, &text::comment_text(&request.text))
                }
                Effect::Warning => {
                    script::count_written(&mut self.script_bytes, &request.text)
                        .map_err(|e| fail(e.into()))?;
                    self.script_notes.push(request.text.to_string());
                    continue;
                }
            };
            if let Some(l) = line.filter(|l| !l.trim().is_empty()) {
                script::count_written(&mut self.script_bytes, &l).map_err(|e| fail(e.into()))?;
                self.lines.push(l);
                self.source.push(Some(src));
            }
        }
        Ok(())
    }

    /// One template line, or `None` when it is left out (its placeholders have no value).
    fn line(&mut self, line: &Line, ev: &Ev, style: CommentStyle) -> Option<String> {
        let (mut seen, mut any) = (0, false);
        let mut out = String::with_capacity(40);
        if line.comment {
            let mut inner = String::new();
            self.parts(&line.parts, ev, &mut inner, &mut seen, &mut any);
            if seen > 0 && !any {
                return None;
            }
            return text::comment_line(style, &inner);
        }
        self.parts(&line.parts, ev, &mut out, &mut seen, &mut any);
        if let Some((gap, inside)) = &line.inline {
            if style != CommentStyle::None {
                let mut inner = String::new();
                self.parts(inside, ev, &mut inner, &mut seen, &mut any);
                out.push_str(gap);
                match style {
                    CommentStyle::Paren => {
                        out.push('(');
                        out.push_str(&inner);
                        out.push(')');
                    }
                    _ => {
                        out.push_str("; ");
                        out.push_str(inner.trim());
                    }
                }
            }
        }
        if seen > 0 && !any {
            return None;
        }
        Some(out)
    }

    fn parts(
        &mut self,
        parts: &[Part],
        ev: &Ev,
        out: &mut String,
        seen: &mut usize,
        any: &mut bool,
    ) {
        for p in parts {
            match p {
                Part::Lit(s) => out.push_str(s),
                Part::G { lead } => {
                    *seen += 1;
                    let c = ev.motion;
                    if self.pkg.always[c] || self.st.motion != Some(c) {
                        if !out.is_empty() {
                            out.push_str(lead);
                        }
                        out.push_str(MOTION[c]);
                        self.st.motion = Some(c);
                        *any = true;
                    }
                }
                Part::Word { w, park, lead } => {
                    *seen += 1;
                    if self.word(*w, *park, ev, lead, out) {
                        *any = true;
                    }
                }
                Part::Var { v, filter, lead } => {
                    *seen += 1;
                    if let Some(t) = self.var(*v, ev) {
                        if !out.is_empty() {
                            out.push_str(lead);
                        }
                        match filter {
                            Filter::None => out.push_str(&t),
                            Filter::Comment => out.push_str(&text::comment_text(&t)),
                            Filter::Plain => out.push_str(&text::plain_text(&t)),
                        }
                        *any = true;
                    }
                }
            }
        }
    }

    /// A word: written (with the whitespace before it) or not, by its mode.
    fn word(&mut self, w: Word, park: bool, ev: &Ev, lead: &str, out: &mut String) -> bool {
        let def = self.pkg.words[w.idx()];
        // the value, whether the event gives it, and whether it is already in the output units
        let (v, given, in_units) = match w {
            Word::X | Word::Y | Word::Z => {
                let a = w.idx();
                if park {
                    match ev.park.and_then(|p| p.get(a)) {
                        Some(v) => (v, true, false),
                        None => match self.st.pos[a] {
                            Some(v) => (v, false, false),
                            None => return false,
                        },
                    }
                } else if let (Some(e), true) = (ev.end_units, a < 2) {
                    (e[a], true, true)
                } else {
                    match ev.target[a] {
                        Some(v) => (v, ev.given & (1 << a) != 0, false),
                        None => return false,
                    }
                }
            }
            Word::I | Word::J => match ev.ij {
                Some((ij, u)) => (ij[w.idx() - 3], true, u),
                None => return false,
            },
            Word::F => match ev.feed {
                Some((f, g)) => (f, g, false),
                None => return false,
            },
            Word::S => match ev.rpm {
                Some(r) => (r, true, false),
                None => return false,
            },
            Word::P => match ev.dwell {
                Some(d) => (d, true, false),
                None => return false,
            },
        };
        if def.mode == Mode::AsGiven && !given {
            return false;
        }
        // a modal axis forgotten at a reset is written again on the next move along it only: X and Y with a move across, Z with a move up
        // or down, so that a reset never adds an axis to a move (the park's words are the park)
        if def.mode == Mode::Modal && !park && self.st.last[w.idx()].is_none() {
            let along = match w {
                Word::X | Word::Y => ev.given & 0b011 != 0,
                Word::Z => ev.given & 0b100 != 0,
                _ => true,
            };
            if !along {
                return false;
            }
        }
        let start = out.len();
        if !out.is_empty() {
            out.push_str(lead);
        }
        let word_at = out.len();
        out.push(w.letter());
        def.format.write(out, v, self.inch, self.k, in_units);
        if def.mode == Mode::Modal {
            let last = &mut self.st.last[w.idx()];
            if last.as_deref() == Some(&out[word_at..]) {
                out.truncate(start);
                return false;
            }
            match last {
                Some(s) => {
                    s.clear();
                    s.push_str(&out[word_at..]);
                }
                None => *last = Some(out[word_at..].to_string()),
            }
        }
        true
    }

    fn var<'b>(&'b mut self, v: Var, ev: &'b Ev) -> Option<Cow<'b, str>> {
        let num = |n: usize| -> Cow<str> { Cow::Owned(n.to_string()) };
        Some(match v {
            Var::Units => Cow::Borrowed(if self.inch { "G20" } else { "G21" }),
            Var::Wcs => Cow::Borrowed(self.prog.meta.wcs),
            Var::Text => Cow::Borrowed(ev.text?),
            Var::Message => Cow::Borrowed(ev.message?),
            Var::SectionNumber => num(ev.section?.0 + 1),
            Var::SectionName => Cow::Borrowed(ev.section?.1),
            Var::ToolNumber => num(ev.tool?.number as usize),
            Var::ToolOffset => {
                let t = ev.tool?;
                num(t.length_offset.unwrap_or(t.number) as usize)
            }
            Var::ToolName => Cow::Borrowed(&ev.tool?.name),
            Var::NextToolNumber => num(ev.next_tool?.number as usize),
            Var::NextToolOffset => {
                let t = ev.next_tool?;
                num(t.length_offset.unwrap_or(t.number) as usize)
            }
            Var::NextToolName => Cow::Borrowed(&ev.next_tool?.name),
            Var::Prop(p) => {
                self.scratch.clear();
                use std::fmt::Write;
                let _ = write!(self.scratch, "{}", self.props[p]);
                Cow::Borrowed(&self.scratch)
            }
        })
    }
}
