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
//!
//! The steps by file: `fit` (the arcs), `events` (each event to its handler), `handlers` (its template or script) and `words` (the
//! words and values of one line). Here: the state they share and the render itself.
use super::manifest::Package;
use super::script::Runtime;
use super::{text, PostCtx, PostError, PropValue, Rendered};
use crate::i18n::tr_n;
use crate::model::Units;
use crate::program::{Event, Program, ToolRef, Xyz};

mod events;
mod fit;
mod handlers;
mod words;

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
            notes.push(tr_n(r.dropped_dwells as u64, "⚠ {n} pause after pen down is left out: the machine's post cannot write timed pauses (G4).",
                            "⚠ {n} pauses after pen down are left out: the machine's post cannot write timed pauses (G4)."));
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
}
