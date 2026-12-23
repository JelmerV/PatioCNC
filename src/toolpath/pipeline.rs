//! The stages of one generation, in the order [`super::generate_cached_with`] runs them:
//!
//! 1. [`resolve_job`]: refuse what cannot be cut, expand arrays and Parts, check the numbers, normalize the machine and say which used
//!    tools its limits hold ([`Job`]; the tools are held by `input::resolve`).
//! 2. [`start_program`]: the emitter for the post's capabilities, the project-wide notes and the program's opening events ([`Started`]).
//! 3. [`prepare_ops`]: every operation's inputs resolved and keyed once, cache hits taken, misses prepared in parallel ([`PreparedOp`]).
//! 4. [`plan_and_emit`]: in operation order, each plan (memoised by prepare key, plan key and start position) emitted as events, and
//!    the post arc guard's context of every V-carve operation rebuilt from its prepared geometry and current inputs ([`Emitted`]).
//! 5. [`finish_program`]: the end of the program, tool numbers and length offsets ([`Program`]).
//! 6. [`render`]: the post writes the text, through the V-carve arc guard when any operation has one ([`Rendered`]).
//! 7. [`verify`]: the text is read back by the independent reader (`verify`, `crosscheck`), which shares nothing with stages 1–6.
//! 8. [`retime`]: with an acceleration set, the move times are what the machine really needs.
//!
//! Each stage takes what the previous ones made and nothing else. Cancellation is checked between stages and between operations (and
//! inside `Strategy::prepare`); a prepared operation stays in the cache even when the generation is cancelled or fails later, and
//! so does a prepare that completed while the cancellation came without seeing it (`Cancel::probe`); nothing that saw the
//! cancellation is kept.
use super::cache::{plan_key, prep_key, Cache, OpKey};
use super::emit::{zero_offsets, zero_text, Em, ToolSt};
use super::input::{self, OpEnv, OpInput, PlanEnv};
use super::note::{Note, NoteCode, Unit};
use super::oppath::{Cancel, GenError};
use super::sanity::sanity;
use super::strategy::{self, Prepared, Strategy};
use super::{num, to_fixed, Move, TabMark};
use crate::i18n::{tr, tr_f, tr_n};
use crate::model::{Machine, ProjectData, Tool, Units};
use crate::opkind::Setting;
use crate::post::{DwellUnit, Post, PostCtx, PropValue, SpindleCtl, ToolChangeMode, ToolNumbers};
use crate::program::{CommentKind, Event, Meta, Program, Xyz};
use crate::role::ToolRole;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

type Props = BTreeMap<String, PropValue>;

/// What the program is written for: the post, its property values and the output units.
#[derive(Clone, Copy)]
pub(super) struct Target<'a> {
    pub post: &'a dyn Post,
    pub props: &'a Props,
    pub units: Units,
}

/// A value in output units, rounded as the notes and comments write it.
fn out_len(units: Units) -> impl Fn(f64) -> f64 {
    let (ku, imp) = (units.factor(), units == Units::Imperial);
    move |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 })
}

/// Stage 1: the project as it is cut.
pub(super) struct Job<'a> {
    /// Expanded (`expand::cutting`); borrowed when there is nothing to expand. Its tools are not held: `input::resolve` holds them.
    pub data: Cow<'a, ProjectData>,
    /// The project's machine copy (or the default), normalized.
    pub machine: Machine,
    /// One "held to the machine's limits" note per used tool that was held.
    pub notes: Vec<Note>,
}

/// Stage 1: refuses several sheets in one program and an inlay without one placement, expands the project, refuses numbers no machine could use and inches on a post
/// that writes none, and words which used tools the machine's limits hold.
pub(super) fn resolve_job<'a>(
    data: &'a ProjectData,
    units: Units,
    post: &dyn Post,
    cancel: &Cancel,
) -> Result<Job<'a>, GenError> {
    // one program is cut from one stock: `sheets::jobs` makes a project per sheet, and nothing else may cut them all from the first
    if crate::sheets::several(data) {
        return Err(GenError::failed(
            NoteCode::Other,
            crate::i18n::tr(
                "This project has several sheets, which this version cannot export yet.",
            ),
        ));
    }
    // an inlay on a repeated Part or live array has no one placement: refused before anything is expanded
    if let Some(e) = crate::parts::inlay_conflicts(data).into_iter().next() {
        return Err(GenError::failed(NoteCode::InlayPlacement, e));
    }
    crate::shapes::linked::check_cutting(data)
        .map_err(|e| GenError::failed(NoteCode::LinkedShape, e))?;
    let data = crate::expand::cutting(data);
    sanity(&data).map_err(|e| GenError::failed(NoteCode::OutOfRange, e))?;
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    let machine = input::machine_of(&data);
    if units == Units::Imperial && !post.writes_inches() {
        return Err(GenError::failed(
            NoteCode::InchesUnsupported,
            crate::post::inch_refused(post, &machine),
        ));
    }
    // a job that asks for its accuracy (CV3b) is refused when the post's rounding alone spends more than the post share
    if let Some(e) = super::accuracy::post_refusal(&data, post, units) {
        return Err(GenError::failed(NoteCode::JobAccuracy, e));
    }
    // the tools themselves are held when each operation's inputs are resolved (`input::resolve`); here only what was held is said
    let notes = input::held_tool_notes(&data, &machine.limits(), units)
        .into_iter()
        .map(|t| Note::warning(t).code(NoteCode::MachineLimits))
        .collect();
    Ok(Job {
        data,
        machine,
        notes,
    })
}

/// The emitter for `data` on `machine`, set up for the post's capabilities and property values, standing at the work origin at the
/// first safe height.
pub(super) fn new_emitter(
    data: &ProjectData,
    machine: &Machine,
    units: Units,
    post: &dyn Post,
    props: &Props,
) -> Em {
    let st = &data.stock;
    let (ox, oy) = zero_offsets(st);
    let zt = st.top_z();
    // what the controller can do decides what is emitted; the post writes the text at the end
    let caps = post.caps();
    let manual_spindle = caps.spindle == SpindleCtl::Manual;
    Em {
        ev: vec![],
        cur: [ox, oy, data.job.safe],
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
        role: ToolRole::Main,
        ox,
        oy,
        zt,
        ku: units.factor(),
        imp: units == Units::Imperial,
        rap: machine.rapid,
        tsc: machine.tsc,
        spin: if manual_spindle || caps.dwell == DwellUnit::None {
            0.0
        } else {
            machine.spin_up_s()
        },
        rates: machine.rates(),
        capped: 0,
        manual_spindle,
        atc: caps.tool_change_halts(),
        length_offset: caps.length_offset,
        rearm: false,
        stop_prop: crate::post::bool_prop_of(
            post,
            props,
            crate::post::STOP_SPINDLE_BEFORE_TOOL_CHANGE,
        ),
        change_z: crate::post::number_prop(post, props, crate::post::PARK_Z)
            .filter(|_| caps.tool_change_halts())
            .map(|pz| pz - zt),
        used: vec![],
        known: [false; 2],
        arcs: super::emit::ArcOut::of(post, props, units),
    }
}

/// Stage 2: the emitter with the program's opening events, and the notes about the whole project.
pub(super) struct Started {
    pub em: Em,
    pub notes: Vec<Note>,
    /// The event the machine's own start lines (the post's `start_code`) go in front of.
    pub start_at: usize,
}

/// Stage 2: the project-wide notes (after the job's own), the header comments, the setup event and the first lift.
pub(super) fn start_program(job: &Job, to: Target, job_notes: Vec<Note>) -> Started {
    let Target { post, props, units } = to;
    let (data, machine) = (job.data.as_ref(), &job.machine);
    let (fl, un) = (out_len(units), units.name());
    let st = &data.stock;
    let mut e = new_emitter(data, machine, units, post, props);
    let mut notes = job_notes;
    if !crate::checks::shapes_outside_stock(data).is_empty() {
        notes.push(
            Note::warning(tr("⚠ Shapes extend beyond the stock.")).code(NoteCode::OutsideStock),
        );
    }
    if data
        .loops
        .iter()
        .any(|l| !data.ops.iter().any(|o| l.uses_operation(o.id)))
    {
        notes.push(
            Note::info(tr("Some shapes have no operation (not machined)."))
                .code(NoteCode::NoOperation),
        );
    }
    if let Some(n) = super::accuracy::curve_note(data) {
        notes.push(n);
    }
    if crate::checks::stock_exceeds_machine(st, machine) {
        notes.push(
            Note::warning(tr_f(
                "⚠ The stock is larger than the machine work area ({v} × {v2} × {v3} {un}).",
                &[
                    ("v", &num(fl(machine.x))),
                    ("v2", &num(fl(machine.y))),
                    ("v3", &num(fl(machine.z))),
                    ("un", &un),
                ],
            ))
            .code(NoteCode::StockExceedsMachine),
        );
    }
    e.comment(CommentKind::Info, format!("PatioCNC - {}", post.name()));
    e.comment(
        CommentKind::Info,
        format!(
            "Stock {} x {} x {} {}; {}",
            num(fl(st.w)),
            num(fl(st.h)),
            num(fl(st.t)),
            un,
            zero_text(st, units)
        ),
    );
    // units, absolute, plane, feed mode and the work coordinate system (G54 unless the job says another), as the post writes them
    e.ev.push(Event::Setup);

    // the machine's own start lines (the post's `start_code` property) go in front of this event, after arc fitting, so the fitting
    // never sees them
    let start_at = e.ev.len();

    // the tool may be wherever the last job or the zeroing left it, so lift to safe Z before anything moves sideways
    // (the moves below assume the tool is already there and write nothing, so this one has no move of its own). Not with length offsets:
    // a work Z means nothing before the first tool's G43, so the post's own header lifts (G53 G0 Z0), and after the first tool change the
    // first move goes across, then down to this height (`Em::go`)
    if !post.caps().length_offset {
        e.ev.push(Event::Rapid {
            to: Xyz::new(None, None, Some(e.cur[2] + e.zt)),
        });
    }
    Started {
        em: e,
        notes,
        start_at,
    }
}

/// Keeps a note pointing at a row the user can reach: a setting the operation's card hides for its tools (`opkind::visible`: rest
/// machining without a flat main tool, wall stock with a V-bit…) gives way to the main tool, whose shape is what hides the row.
pub(super) fn on_card(n: &mut Note, data: &ProjectData) {
    let Some(o) = n.op.and_then(|k| data.ops.get(k)) else {
        return;
    };
    let Some(c) = n.ctx.as_deref_mut() else {
        return;
    };
    let Some(s) = c.setting else { return };
    if crate::opkind::visible(o.p.kind, s, &o.p, &data.tools) {
        return;
    }
    c.setting = Some(Setting::Tool);
    c.role = Some(ToolRole::Main);
    c.tool = Some(o.p.tool.clone()).filter(|t| !t.is_empty());
}

/// Stage 3: one operation, resolved, keyed and prepared.
pub(super) struct PreparedOp<'a> {
    pub input: OpInput<'a>,
    /// The operation's id, which its diagnostics name.
    pub id: crate::ids::OperationId,
    /// The prepare key ([`prep_key`]).
    pub key: OpKey,
    /// The plan key ([`plan_key`]): what the plan reads beyond the prepare key.
    pub plan_key: OpKey,
    /// The operation's strategy, or the error naming a kind none serves.
    pub strategy: Result<&'static dyn Strategy, String>,
    /// The prepared geometry (from the cache or just made), or the strategy's error.
    pub prep: Result<Arc<Prepared>, GenError>,
}

/// Stage 3: resolves every operation's inputs once (from the expanded, machine-held project) and keys each from exactly those inputs,
/// takes the cache hits and prepares the misses, in parallel when there are several. A strategy's error stays with its operation (it
/// is reported in operation order by stage 4); only cancellation ends the stage early.
pub(super) fn prepare_ops<'a>(
    job: &'a Job,
    units: Units,
    cache: &Cache,
    cancel: &Cancel,
) -> Result<Vec<PreparedOp<'a>>, GenError> {
    let data = job.data.as_ref();
    let env = OpEnv::of(data, &job.machine);
    let plan_env = PlanEnv::of(data, &job.machine);
    let budget = super::accuracy::Budget::of(data).map_err(|v| {
        GenError::failed(
            NoteCode::JobAccuracy,
            tr_f(
                "The job accuracy ({v} mm) must be between {min} and {max} mm.",
                &[
                    ("v", &num(v)),
                    ("min", &num(super::accuracy::MIN_MM)),
                    ("max", &num(super::accuracy::MAX_MM)),
                ],
            ),
        )
    })?;
    let stop = || cancel.is_cancelled();
    let read = input::Reading {
        budget,
        cancel: &stop,
    };
    let mut ops: Vec<PreparedOp<'a>> = Vec::with_capacity(data.ops.len());
    let mut misses: Vec<usize> = Vec::new();
    for (k, o) in data.ops.iter().enumerate() {
        let strategy = strategy::find(o.p.kind, k);
        let Some(input) = input::resolve(data, env, &plan_env, k, units, &read) else {
            return Err(
                GenError::internal(format!("operation {} was not resolved", k + 1)).for_op(k, o.id),
            );
        };
        // a lowering stopped by the cancellation is not a reason the operation cannot be cut: nothing is kept
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let (key, plan_key) = (prep_key(&input), plan_key(&input));
        // a miss keeps this until it is prepared below; one left over would be reported instead of panicking on it
        let mut prep = Err(GenError::internal(format!(
            "operation {} was not prepared",
            k + 1
        )));
        match &strategy {
            Ok(_) => match cache.get_prep(key) {
                Some(hit) => prep = Ok(hit),
                None => misses.push(k),
            },
            Err(msg) => prep = Err(GenError::failed(NoteCode::UnknownKind, msg.clone())),
        }
        ops.push(PreparedOp {
            input,
            id: o.id,
            key,
            plan_key,
            strategy,
            prep,
        });
    }

    let run = |k: usize| prepare_one(&ops[k], cache, cancel);
    let computed: Vec<(usize, Result<Arc<Prepared>, GenError>)> = match misses.len() {
        0 => Vec::new(),
        1 => {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            vec![(misses[0], run(misses[0]))]
        }
        _ => {
            use rayon::prelude::*;
            misses.par_iter().map(|&k| (k, run(k))).collect()
        }
    };
    for (k, r) in computed {
        ops[k].prep = r;
    }
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    Ok(ops)
}

/// Prepares one operation that missed the cache. A complete prepare is kept, also when the cancellation came while it ran: it did
/// not see it (its own [`Cancel::probe`] says so), so it did not stop early. One that saw it is not kept, whatever it returned,
/// and the generation is cancelled either way.
fn prepare_one(op: &PreparedOp, cache: &Cache, cancel: &Cancel) -> Result<Arc<Prepared>, GenError> {
    let Ok(strat) = op.strategy else {
        unreachable!("only operations with a strategy are prepared")
    };
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    cache.record_prep_run();
    let probe = cancel.probe();
    let r = strat.prepare(&op.input, &probe).map(Arc::new);
    if let (Ok(p), false) = (&r, probe.saw_cancel()) {
        cache.insert_prep(op.key, Arc::clone(p));
    }
    if probe.saw_cancel() || cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    r
}

/// Stage 4: what the operations added to the program.
pub(super) struct Emitted {
    pub notes: Vec<Note>,
    pub marks: Vec<TabMark>,
    /// At least one operation produced a toolpath.
    pub any: bool,
    /// The tool state at the end, for the spindle stop.
    pub ts: ToolSt,
    /// The post arc guard's context for each operation (by index): `Some` for every V-carve operation that produced a toolpath.
    pub arc_ctxs: Vec<Option<strategy::vcarve::VCarveOpArcCtx>>,
}

/// Stage 4: in operation order, plans each operation from where the tool is (memoised by `(key, plan_key, from)`), emits it and
/// gathers its notes and tab marks. The first operation that failed (in order) is the error.
///
/// The arc guard's context of a V-carve operation is rebuilt here from its prepared geometry and its current resolved inputs, whether
/// the prepare and the plan came from the cache or not. A V-carve operation that produced a toolpath without one is an error: its arcs
/// would otherwise go unchecked.
pub(super) fn plan_and_emit(
    e: &mut Em,
    ops: Vec<PreparedOp>,
    cache: &Cache,
    cancel: &Cancel,
) -> Result<Emitted, GenError> {
    let n = ops.len();
    let mut out = Emitted {
        notes: Vec::new(),
        marks: Vec::new(),
        any: false,
        ts: ToolSt::default(),
        arc_ctxs: (0..n).map(|_| None).collect(),
    };
    for (k, op) in ops.into_iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let kind = op.input.kind;
        e.end_op();
        e.ev.push(Event::OperationStart {
            index: k,
            name: kind.to_string(),
        });
        e.oi = k;
        let pre = format!("Op {}: ", k + 1);
        let id = op.id;
        let strat = op
            .strategy
            .map_err(|e| GenError::failed(NoteCode::UnknownKind, e).for_op(k, id))?;
        let prep = op.prep.map_err(|e| e.for_op(k, id))?;
        let guarded = input::reads_plan_env(kind);
        if guarded {
            out.arc_ctxs[k] = strategy::vcarve::arc_ctx_from_prepared(&prep, &op.input)
                .map_err(|e| e.for_op(k, id))?;
        }
        let from = e.cur;
        let planned = if let Some(hit) = cache.get_plan(op.key, op.plan_key, from) {
            hit
        } else {
            cache.record_plan_run();
            // a failed or cancelled plan is returned before it could be memoised, and so is one that finished after the cancellation
            let r = strat.plan(&prep, &op.input, from, cancel);
            // a plan that ends after the cancellation, failed or not, is the cancellation's: an inner loop that stopped early may
            // report a failure it would not have had
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let p = Arc::new(r.map_err(|e| e.for_op(k, id))?);
            cache.insert_plan(op.key, op.plan_key, from, Arc::clone(&p));
            p
        };
        if guarded && planned.produced && out.arc_ctxs[k].is_none() {
            return Err(GenError::internal(format!(
                "internal: operation {} has no arc guard context",
                k + 1
            ))
            .for_op(k, id));
        }
        out.notes.extend(
            prep.notes
                .iter()
                .chain(&planned.notes)
                .map(|n| n.clone().for_op(k, id)),
        );
        if planned.helix_skipped > 0 {
            out.notes.push(
                Note::info(tr_f("{pre}helical entry skipped on {n} path(s): not enough room for the circle, so they enter as the Ramp in setting says.", &[("pre", &pre), ("n", &planned.helix_skipped)]))
                    .code(NoteCode::HelixSkipped)
                    .setting(Setting::Helix)
                    .value("paths", planned.helix_skipped as f64, Unit::Count)
                    .for_op(k, id),
            );
        }
        if planned.lead_skipped > 0 {
            out.notes.push(
                Note::info(tr_f(
                    "{pre}lead-in/out skipped on {n} path(s): not enough room for the arc.",
                    &[("pre", &pre), ("n", &planned.lead_skipped)],
                ))
                .code(NoteCode::LeadSkipped)
                .setting(Setting::Lead)
                .value("paths", planned.lead_skipped as f64, Unit::Count)
                .for_op(k, id),
            );
        }
        out.marks.extend(planned.marks.iter().cloned());
        let move_start = e.moves.len();
        e.emit_op(&mut out.ts, &planned.path, &planned.tools, cancel)?;
        if guarded {
            strategy::vcarve::validate_emitted_moves(
                &e.moves[move_start..],
                &planned.tools,
                &op.input,
                &prep,
                cancel,
            )
            .map_err(|e| e.for_op(k, id))?;
        }
        debug_assert_eq!(
            planned.path.end,
            e.cur,
            "OpPath.end diverged from Em.cur on op {} ({})",
            k + 1,
            kind
        );
        if planned.produced {
            out.any = true;
        }
    }
    e.end_op();
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    Ok(out)
}

/// Stage 5: ends the program (spindle off, park) and numbers its tools, or says why nothing was cut. `notes` are all the notes so far.
pub(super) fn finish_program(
    e: &mut Em,
    emitted: &Emitted,
    notes: &mut Vec<Note>,
    job: &Job,
    start_at: usize,
    to: Target,
) -> Result<Program, GenError> {
    let Target { post, props, units } = to;
    let machine = &job.machine;
    if !emitted.any {
        // say why, operation by operation, when we know; the general advice only when nothing more specific is known
        let why: Vec<&str> = notes
            .iter()
            .filter(|n| n.starts_with("Op "))
            .map(|n| n.text.as_str())
            .collect();
        let all: Vec<&str> = notes.iter().map(|n| n.text.as_str()).collect();
        return Err(GenError::failed(
            NoteCode::NoToolpath,
            if why.is_empty() {
                tr_f("No toolpath: attach closed shapes to an operation (or the tool is too large). {notes}", &[("notes", &all.join(" "))])
            } else {
                tr_f("No toolpath. {why}", &[("why", &why.join(" "))])
            },
        ));
    }
    if emitted.ts.spun && e.manual_spindle {
        e.stop("Stop the spindle, then resume");
    } else if emitted.ts.spun {
        e.ev.push(Event::SpindleOff);
    }
    // the park: X0 Y0, at the post's park height when it has one (`park_z`, work coordinates), never below the last lift
    let park_z = crate::post::number_prop(post, props, crate::post::PARK_Z).map(|pz| {
        let last = e.cur[2] + e.zt;
        if pz < last - 1e-9 {
            notes.push(
                Note::info(tr_f("The post's park height (park_z = {z} mm) is below the last lift of the program: it parks at {last} mm instead.", &[("z", &num(pz)), ("last", &num(to_fixed(last, 3)))]))
                    .code(NoteCode::ParkRaised)
                    .value("park_z", pz, Unit::Mm)
                    .value("last_lift", last, Unit::Mm),
            );
        }
        pz.max(last)
    });
    e.ev.push(Event::ProgramEnd {
        park: Some(Xyz::new(Some(0.0), Some(0.0), park_z)),
    });
    // tool numbers and length offsets: the machine's rack, the tool's own number, or the order of first use (`toolnum`)
    let caps = post.caps();
    let used: Vec<&Tool> = e.used.iter().collect();
    let nums = crate::toolnum::resolve(&used, machine, caps.tool_numbers)
        .map_err(|e| GenError::failed(NoteCode::ToolNumbers, e))?;
    for ev in e.ev.iter_mut() {
        if let Event::ToolChange { tool } = ev {
            if let Some(r) = e.used.iter().position(|t| t.id == tool.id).map(|i| nums[i]) {
                tool.number = r.number;
                tool.length_offset = Some(r.offset);
                tool.from = r.from;
            }
        }
    }
    if caps.tool_change == ToolChangeMode::Atc
        && !caps.length_offset
        && caps.tool_numbers == ToolNumbers::Required
        && used.len() > 1
    {
        notes.push(Note::info(tr("This post writes no length offsets (G43 H): every tool after the first relies on the controller's own tool length handling.")).code(NoteCode::NoLengthOffsets));
    }
    Ok(Program {
        meta: Meta {
            units,
            wcs: caps.wcs_name(job.data.job.wcs),
            start_at,
            troch: std::mem::take(&mut e.troch),
        },
        events: std::mem::take(&mut e.ev),
    })
}

/// Stage 6: the program as the post writes it.
pub(super) struct Rendered {
    pub lines: Vec<String>,
    pub source: Vec<Option<usize>>,
    pub numbered: bool,
    pub extension: String,
    pub line_ending: crate::post::LineEnding,
}

/// Stage 6: the post writes the text (arcs, the events, the machine's own start and end lines, line numbers); its notes join `notes`.
/// When any operation has an arc guard context (`arc_ctxs`, from stage 4), every arc the post fits is offered to the V-carve arc guard
/// (`Post::render_guarded`), which keeps an arc of a V-carve operation only when it proves it safe and leaves it as linear moves
/// otherwise; without one the post renders as it always has.
pub(super) fn render(
    program: &Program,
    job: &Job,
    to: Target,
    arc_ctxs: Vec<Option<strategy::vcarve::VCarveOpArcCtx>>,
    notes: &mut Vec<Note>,
    cancel: &Cancel,
) -> Result<Rendered, GenError> {
    let Target { post, props, .. } = to;
    let machine = &job.machine;
    let ctx = PostCtx {
        machine,
        props,
        safe_z: job.data.job.safe,
    };
    // the engine looks at the cancellation every few thousand events; a render it stopped is an error only the flag explains
    let stop = || cancel.is_cancelled();
    let r = if arc_ctxs.iter().any(Option::is_some) {
        // the same work offsets the emitter wrote the program in (`new_emitter`)
        let st = &job.data.stock;
        let (ox, oy) = zero_offsets(st);
        let zt = st.top_z();
        let mut guard = strategy::vcarve::VCarveArcGuard::new(ox, oy, zt, arc_ctxs);
        post.render_until(program, &ctx, Some(&mut guard), &stop)
    } else {
        post.render_until(program, &ctx, None, &stop)
    }
    .map_err(|e| {
        if cancel.flag().load(std::sync::atomic::Ordering::Relaxed) {
            return GenError::Cancelled;
        }
        GenError::from(
            Note::error(NoteCode::PostRender, e.to_string()).post_file(e.file.clone(), e.line),
        )
    })?;
    if r.troch_arcs > 0 {
        notes.push(Note::info(tr_f("Trochoidal loops written as {n} G2/G3 arcs: run an air cut first if this machine has not done arcs before.", &[("n", &r.troch_arcs)])).code(NoteCode::TrochoidArcs).value("arcs", r.troch_arcs as f64, Unit::Count));
    }
    if r.arcs > 0 {
        notes.push(Note::info(tr_n(r.arcs as u64, "{n} arc written as G2/G3: shorter file; run an air cut first if this machine has not done arcs before.", "{n} arcs written as G2/G3: shorter file; run an air cut first if this machine has not done arcs before.")).code(NoteCode::ArcsWritten).value("arcs", r.arcs as f64, Unit::Count));
    }
    notes.extend(
        r.notes
            .iter()
            .map(|t| Note::signed(t.clone()).code(NoteCode::PostNote)),
    );
    if r.start_lines > 0 || r.end_lines > 0 {
        notes.push(Note::info(tr_f("{machine}: {start} and {end} of your own G-code added; the time estimate does not include any moves in them.", &[("machine", &machine.name),
            ("start", &tr_n(r.start_lines as u64, "{n} start line", "{n} start lines")), ("end", &tr_n(r.end_lines as u64, "{n} end line", "{n} end lines"))])).code(NoteCode::MachineCode)
            .value("start_lines", r.start_lines as f64, Unit::Count)
            .value("end_lines", r.end_lines as f64, Unit::Count));
    }
    Ok(Rendered {
        lines: r.lines,
        source: r.source,
        numbered: r.numbered,
        extension: r.extension,
        line_ending: r.line_ending,
    })
}

/// Stage 7: the final text read back by a checker that shares nothing with stages 1–6: its hazards are notes, and its moves must be the
/// program's (the cross-check), and on a tool changer its tool changes safe (the ATC checks); those stop the export.
pub(super) fn verify(
    program: &Program,
    text: &Rendered,
    to: Target,
    cancel: &Cancel,
) -> Result<Vec<Note>, GenError> {
    let Target { post, props, units } = to;
    super::readback::read_back(program, text, post, props, units, cancel)
}

/// Stage 8: with an acceleration set, the moves take what the machine really needs (the waits for the spindle stay as they were).
/// Returns the total and cutting time in minutes; a cancelled retiming leaves the moves half retimed, for the caller to drop.
pub(super) fn retime(
    moves: &mut [Move],
    machine: &Machine,
    time: f64,
    cut_time: f64,
    cancel: &Cancel,
) -> Result<(f64, f64), GenError> {
    let Some(m) = machine.motion() else {
        return Ok((time, cut_time));
    };
    let before: f64 = moves.iter().map(|mv| mv.dt).sum();
    let after = crate::motion::retime_until(moves, &m, machine.tsc, &|| cancel.is_cancelled())
        .ok_or(GenError::Cancelled)?;
    // only the change is added: `time + after - before` rounds differently in the last bit, and the estimate must not move
    Ok((
        time + (after - before),
        moves.iter().filter(|mv| mv.cut).map(|mv| mv.dt).sum(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Operation;
    use crate::opkind::OpKind;

    /// Three profile operations on their own shapes; the second and third have no tool.
    fn project() -> ProjectData {
        let mut d = crate::shapes::blank_project().data;
        let tool = d
            .tools
            .iter()
            .find(|t| t.shape == "flat")
            .unwrap()
            .id
            .clone();
        for (id, x) in [(1, 10.0), (2, 40.0), (3, 70.0)] {
            let mut p = crate::shapes::default_op_params(if id == 1 { &tool } else { "" });
            p.kind = OpKind::Outside;
            d.ops.push(Operation {
                name: String::new(),
                id: crate::ids::OperationId::from_wire(id).unwrap(),
                p,
            });
            d.loops.push(crate::shapes::new_rect(
                [x, 10.0],
                [x + 20.0, 30.0],
                0.0,
                crate::ids::OperationId::from_wire(id),
            ));
        }
        d
    }

    /// Retiming adds only the change to the time from stage 4 (`time + (after - before)`, the order the estimate has always used):
    /// re-associating it moves the total and the spindle waits by the last bit.
    #[test]
    fn retime_adds_only_the_change() {
        let machine = Machine {
            accel: Some(500.0),
            ..Machine::default()
        };
        let mv = |from: [f64; 3], to: [f64; 3], cut: bool, dt: f64| Move {
            from,
            to,
            cut,
            dt,
            feed: 1000.0,
            stop: false,
            pass: 1,
            op: 0,
            role: ToolRole::Main,
            lap: false,
        };
        let base = vec![
            mv([0.0, 0.0, 5.0], [10.0, 0.0, 5.0], false, 0.01),
            mv([10.0, 0.0, 5.0], [10.0, 0.0, -1.0], true, 0.0061),
            mv([10.0, 0.0, -1.0], [37.3, 11.1, -1.0], true, 0.0294),
        ];
        let waits = 1.0 / 30.0;
        let before: f64 = base.iter().map(|m| m.dt).sum();
        let time = waits + before;
        let mut moves = base.clone();
        let (t, cut) = retime(&mut moves, &machine, time, 0.0, &Cancel::never()).unwrap();
        let after: f64 = moves.iter().map(|m| m.dt).sum();
        assert!(after > before, "acceleration must slow these moves down");
        assert_eq!(t.to_bits(), (time + (after - before)).to_bits());
        assert_eq!(cut.to_bits(), (moves[1].dt + moves[2].dt).to_bits());
        let mut plain = base.clone();
        assert_eq!(
            retime(
                &mut plain,
                &Machine::default(),
                time,
                0.25,
                &Cancel::never()
            ),
            Ok((time, 0.25)),
            "no acceleration: the times stay"
        );
    }

    #[test]
    fn the_first_failing_operation_is_the_error_and_finished_prepares_stay_cached() {
        let d = project();
        let post = crate::post::for_machine(&Machine::default()).unwrap();
        let props = Props::new();
        let cache = Cache::new();
        let err = super::super::generate_cached_with(
            &d,
            Units::Metric,
            &*post,
            &props,
            &cache,
            &Cancel::never(),
        )
        .map(|_| ())
        .unwrap_err();
        let GenError::Failed(msg) = err else {
            panic!("not cancelled")
        };
        assert!(msg.starts_with("Operation 2:"), "{msg}");
        assert_eq!(
            cache.stats().prepare_runs,
            3,
            "every operation is prepared before any is planned"
        );
        assert_eq!(
            cache.stats().prep_entries,
            1,
            "the operation that prepared stays cached"
        );

        // stage by stage: the same keys and the same outcome
        let to = Target {
            post: &*post,
            props: &props,
            units: Units::Metric,
        };
        let job = resolve_job(&d, Units::Metric, &*post, &Cancel::never()).unwrap();
        let ops = prepare_ops(&job, Units::Metric, &cache, &Cancel::never()).unwrap();
        let keys: Vec<OpKey> = ops
            .iter()
            .map(|o| super::super::cache::fingerprint(&o.input))
            .collect();
        assert_eq!(
            keys,
            crate::toolpath::op_keys(&d, &job.machine, Units::Metric),
            "the stale preview's fingerprints are the cache's"
        );
        assert!(ops
            .iter()
            .all(|o| o.key == prep_key(&o.input) && o.plan_key == plan_key(&o.input)));
        assert!(ops[0].prep.is_ok() && ops[1].prep.is_err() && ops[2].prep.is_err());
        let mut started = start_program(&job, to, Vec::new());
        assert!(plan_and_emit(&mut started.em, ops, &cache, &Cancel::never()).is_err());
    }

    /// Profile, but its plan sets the cancel flag as it ends and returns its complete plan, or (`fail`) a failure.
    struct CancelsWhilePlanning {
        fail: bool,
    }
    static PLAN_THEN_CANCEL: CancelsWhilePlanning = CancelsWhilePlanning { fail: false };
    static FAIL_THEN_CANCEL: CancelsWhilePlanning = CancelsWhilePlanning { fail: true };
    impl Strategy for CancelsWhilePlanning {
        fn kinds(&self) -> &'static [OpKind] {
            &[]
        }
        fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
            strategy::find(OpKind::Outside, 0)?.prepare(input, cancel)
        }
        fn plan(
            &self,
            prep: &Prepared,
            input: &OpInput,
            from: [f64; 3],
            cancel: &Cancel,
        ) -> Result<super::super::strategy::Planned, GenError> {
            let r = strategy::find(OpKind::Outside, 0)?.plan(prep, input, from, &Cancel::never());
            cancel.cancel();
            if self.fail {
                Err(GenError::internal("stopped early"))
            } else {
                r
            }
        }
    }

    /// A plan that ends after the cancellation is not memoised, even complete, and one that fails then is the cancellation.
    #[test]
    fn a_plan_that_ends_after_the_cancellation_is_not_kept() {
        let d = project();
        let post = crate::post::for_machine(&Machine::default()).unwrap();
        let props = Props::new();
        let to = Target {
            post: &*post,
            props: &props,
            units: Units::Metric,
        };
        for fake in [&PLAN_THEN_CANCEL, &FAIL_THEN_CANCEL] {
            let cache = Cache::new();
            let job = resolve_job(&d, Units::Metric, &*post, &Cancel::never()).unwrap();
            let mut ops = prepare_ops(&job, Units::Metric, &cache, &Cancel::never()).unwrap();
            ops[0].strategy = Ok(fake);
            let mut started = start_program(&job, to, Vec::new());
            let cancel = Cancel::new();
            let r = plan_and_emit(&mut started.em, ops, &cache, &cancel);
            assert!(matches!(r, Err(GenError::Cancelled)), "fail: {}", fake.fail);
            let s = cache.stats();
            assert_eq!((s.plan_runs, s.plan_entries), (1, 0), "{s:?}");
        }
    }

    /// Profile, but its prepare is complete when the cancel flag is set at its end (`look`: it then looks at the flag, as a
    /// strategy that stopped early would, and returns its result all the same).
    struct CancelledWhilePreparing {
        look: bool,
    }
    static PREPARED_THEN_CANCELLED: CancelledWhilePreparing =
        CancelledWhilePreparing { look: false };
    static SAW_THE_CANCEL: CancelledWhilePreparing = CancelledWhilePreparing { look: true };
    impl Strategy for CancelledWhilePreparing {
        fn kinds(&self) -> &'static [OpKind] {
            &[]
        }
        fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
            let r = strategy::find(OpKind::Outside, 0)?.prepare(input, &Cancel::never());
            cancel.cancel();
            if self.look {
                let _ = cancel.is_cancelled();
            }
            r
        }
        fn plan(
            &self,
            prep: &Prepared,
            input: &OpInput,
            from: [f64; 3],
            cancel: &Cancel,
        ) -> Result<super::super::strategy::Planned, GenError> {
            strategy::find(OpKind::Outside, 0)?.plan(prep, input, from, cancel)
        }
    }

    /// A prepare that completed while the cancellation came, without seeing it, stays cached (the next generation takes it); one
    /// that saw it is not kept. The generation is cancelled either way.
    #[test]
    fn a_complete_prepare_the_cancellation_did_not_reach_stays_cached() {
        let d = project();
        let post = crate::post::for_machine(&Machine::default()).unwrap();
        let job = resolve_job(&d, Units::Metric, &*post, &Cancel::never()).unwrap();
        for (fake, kept) in [(&PREPARED_THEN_CANCELLED, 1), (&SAW_THE_CANCEL, 0)] {
            let mut ops =
                prepare_ops(&job, Units::Metric, &Cache::new(), &Cancel::never()).unwrap();
            ops[0].strategy = Ok(fake);
            let cache = Cache::new();
            let r = prepare_one(&ops[0], &cache, &Cancel::new());
            assert!(matches!(r, Err(GenError::Cancelled)), "look: {}", fake.look);
            let s = cache.stats();
            assert_eq!(
                (s.prepare_runs, s.prep_entries),
                (1, kept),
                "look: {} {s:?}",
                fake.look
            );
            if kept == 1 {
                assert!(cache.get_prep(ops[0].key).is_some());
            }
        }
    }

    #[test]
    fn a_cancelled_generation_stops_before_preparing() {
        let d = project();
        let post = crate::post::for_machine(&Machine::default()).unwrap();
        let cache = Cache::new();
        let cancel = Cancel::new();
        cancel.cancel();
        let r = super::super::generate_cached_with(
            &d,
            Units::Metric,
            &*post,
            &Props::new(),
            &cache,
            &cancel,
        );
        assert!(matches!(r, Err(GenError::Cancelled)));
        assert_eq!(cache.stats().prepare_runs, 0);
    }
}
