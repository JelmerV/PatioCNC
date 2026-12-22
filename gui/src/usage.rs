//! The usage recorder in the app ([plan](../../docs/plans/usage.md)): [`record`] pushes one `Copy` event into a
//! preallocated ring (`patiocnc_core::usage::Ring`) owned by the UI thread. No lock, no allocation, no I/O; off, it is one
//! branch. Nothing here writes a file or sends anything.
//!
//! Only the choke points of the plan's table call [`record`] (`lints::usage` enforces it): running an action, an edit and
//! its refusal, undo and redo, a banner message, a background job, generation, the frame, a crash. Everything else is seen
//! by the **state sampler**: [`sample`] runs at the end of each frame, copies a small [`Snapshot`] (step, canvas tool, tool
//! window, 3D view, palette, tour) and records what differs from the previous frame's, so a new step, tool or window is
//! recorded without its author knowing the recorder exists.
//!
//! The recorder lives in a thread-local of the UI thread: started once by `main` in a release build of the real window,
//! never in debug builds, tests, headless or scene runs. A test starts it on its own thread with [`start_for_test`].
use crate::app::actions::{ActionId, ACTIONS};
use crate::app::{App, ToolWin};
use eframe::egui::{self, Pos2, Rect};
use patiocnc_core::usage::{
    Code, EditOutcome, Event, Gesture, Histogram, Phase, Ring, Stamped, Surface,
};
use patiocnc_core::workflow::Step;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Events kept in memory between writes: a busy minute is a few hundred.
pub const CAPACITY: usize = 16_384;

struct Recorder {
    ring: Ring,
    /// The generation cache's hits as last seen ([`cache_hit`]).
    cache_hits: usize,
    /// A G-code export was written in this session ([`Event::FirstExport`]).
    exported: bool,
    start: Instant,
    /// The last action run: banner messages are attributed to it.
    action: Option<Code>,
    /// Actions run and changing edits so far, to tell an applied tool from a cancelled one and a palette miss.
    actions_run: u32,
    edits_changed: u32,
    held: Held,
    prev: Option<Snapshot>,
    hist: Histogram,
    /// A drag under way, and the part of the window it started in.
    drag: Option<&'static str>,
    /// The parts of the window as the previous frame laid them out ([`set_areas`]).
    areas: Areas,
    /// Where the events are written, when they are (`start`; tests record without a journal).
    journal: Option<Journal>,
    /// Time with input (frames with a click, a key, a scroll), at most a second per gap, and when input was last seen.
    active_ms: u64,
    last_input: Option<Instant>,
    /// When the last scroll and zoom were seen: a pause longer than [`GESTURE_GAP`] starts a new one.
    scrolled: Option<Instant>,
    zoomed: Option<Instant>,
}

thread_local! {
    static REC: RefCell<Option<Recorder>> = const { RefCell::new(None) };
    /// Where a menu row is drawn: the menu bar, or the right-click menu while [`MenuSurface`] is held.
    static MENU_SURFACE: Cell<Surface> = const { Cell::new(Surface::Menu) };
}

/// Starts recording on this thread (the UI thread), with an empty ring.
fn start_with(capacity: usize) {
    REC.with(|r| {
        *r.borrow_mut() = Some(Recorder {
            ring: Ring::new(capacity),
            cache_hits: 0,
            exported: false,
            start: Instant::now(),
            action: None,
            actions_run: 0,
            edits_changed: 0,
            held: Held::default(),
            prev: None,
            hist: Histogram::default(),
            drag: None,
            areas: Areas::default(),
            scrolled: None,
            zoomed: None,
            journal: None,
            active_ms: 0,
            last_input: None,
        })
    });
}

/// The journal of a recording session: its folder, its random run id, and the write on its way.
struct Journal {
    dir: std::path::PathBuf,
    run: u64,
    /// The day whose file has this session's header already.
    header_day: Option<patiocnc_core::usage::Day>,
    last_write: Instant,
    job: Option<crate::jobs::Job<()>>,
    /// *Delete* was asked: the files go once the write under way has ended, before any other write ([`delete_journal`]).
    delete_pending: bool,
    /// What the session header says about the window, as last given to [`flush`].
    info: Info,
}

/// What the session header says that only the window knows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub renderer: patiocnc_core::usage::Renderer,
    pub language: Code,
    pub units: Code,
    pub scale_pct: u16,
}

impl Default for Info {
    fn default() -> Self {
        Info {
            renderer: patiocnc_core::usage::Renderer::Unknown,
            language: Code::new("en"),
            units: Code::new("mm"),
            scale_pct: 100,
        }
    }
}

/// How often the events are written while the app runs.
pub const WRITE_EVERY: std::time::Duration = std::time::Duration::from_secs(180);

/// Starts recording for the real window, writing to the journal in `config`: only in a release build and when the
/// Preferences switch is on. `main` calls it once the window exists, and not for scene or screenshot runs. The install id
/// is made now when there is none.
pub fn start(config: Option<std::path::PathBuf>, on: bool) {
    if cfg!(debug_assertions) {
        return;
    }
    REAL_WINDOW.store(true, std::sync::atomic::Ordering::Relaxed);
    if start_if(config, on) {
        own_crashes();
    }
}

/// [`start`] in any build: whether the switch started a recording.
fn start_if(config: Option<std::path::PathBuf>, on: bool) -> bool {
    if on {
        start_journal(config, CAPACITY);
    }
    on
}

fn start_journal(config: Option<std::path::PathBuf>, capacity: usize) {
    start_with(capacity);
    let Some(config) = config else {
        return;
    };
    let dir = journal::folder(&config);
    let _ = journal::install_id(&dir);
    REC.with(|r| {
        if let Some(rec) = r.borrow_mut().as_mut() {
            rec.journal = Some(Journal {
                dir,
                run: patiocnc_core::usage::bundle::install_id(journal::random()),
                header_day: None,
                last_write: Instant::now(),
                job: None,
                delete_pending: false,
                info: Info::default(),
            });
        }
    });
}

/// Whether `main` called [`start`] for the real window: a scene or screenshot run never did, so its switch starts nothing.
static REAL_WINDOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The Preferences switch: on starts a new recording session (in a release build of the real window), off writes what
/// was recorded and stops.
pub fn set_recording(on: bool, config: Option<std::path::PathBuf>, info: Info) {
    if on == is_on() {
        return;
    }
    if on {
        if !REAL_WINDOW.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        start(config, true);
    } else {
        finish(info);
        REC.with(|r| *r.borrow_mut() = None);
    }
}

/// Writes what was recorded on a job, every [`WRITE_EVERY`] (or now with `force`), with the session header in the first
/// lines of each day file. One write at a time: while one runs, the events wait in the ring. `info` is asked only when
/// writing.
pub fn flush(ctx: &egui::Context, info: impl FnOnce() -> Info, force: bool) {
    // the running write is polled outside the recorder's borrow: a job's poll records the job
    let job = REC.with(|r| {
        r.borrow_mut()
            .as_mut()
            .and_then(|rec| rec.journal.as_mut()?.job.take())
    });
    if let Some(job) = job {
        if matches!(job.poll(), crate::jobs::Poll::Running) {
            put_job(job);
            return;
        }
    }
    // Delete waits for the write before it, and the writes after it wait for Delete: one job at a time
    let delete = REC.with(|r| {
        let mut r = r.borrow_mut();
        let j = r.as_mut()?.journal.as_mut()?;
        std::mem::take(&mut j.delete_pending).then(|| j.dir.clone())
    });
    if let Some(dir) = delete {
        put_job(crate::jobs::Job::spawn(ctx, "usage-delete", move || {
            let _ = journal::delete_all(&dir);
        }));
        return;
    }
    let due = REC.with(|r| {
        r.borrow()
            .as_ref()
            .and_then(|rec| rec.journal.as_ref())
            .is_some_and(|j| force || j.last_write.elapsed() >= WRITE_EVERY)
    });
    if !due {
        return;
    }
    let Some(w) = prepare_write(info()) else {
        return;
    };
    let job = crate::jobs::Job::spawn(ctx, "usage-write", move || {
        // a failed write is let go: recording never bothers the person
        let _ = journal::append(&w.dir, w.day, w.header.as_ref(), &w.events);
    });
    put_job(job);
}

fn put_job(job: crate::jobs::Job<()>) {
    REC.with(|r| {
        if let Some(j) = r.borrow_mut().as_mut().and_then(|rec| rec.journal.as_mut()) {
            j.job = Some(job);
        }
    });
}

/// One write: where, which day, the header when this day's file has none yet, and the events.
struct Write {
    dir: std::path::PathBuf,
    day: patiocnc_core::usage::Day,
    header: Option<patiocnc_core::usage::Session>,
    events: Vec<Stamped>,
}

/// Takes the events for a write. `None` without a journal.
fn prepare_write(info: Info) -> Option<Write> {
    let events = take_events();
    REC.with(|r| {
        let mut r = r.try_borrow_mut().ok()?;
        let j = r.as_mut()?.journal.as_mut()?;
        // at exit or a crash, a Delete that has not run yet runs now, before this write
        if std::mem::take(&mut j.delete_pending) {
            let _ = journal::delete_all(&j.dir);
        }
        j.info = info;
        j.last_write = Instant::now();
        let day = journal::today();
        // a file deleted since (Delete in the Usage data window) needs the header again
        let file_there = j.dir.join(day.file_name().to_string()).is_file();
        let header = (j.header_day != Some(day) || !file_there).then(|| {
            patiocnc_core::usage::Session::this_build(
                j.run,
                day,
                info.renderer,
                info.language,
                info.units,
                info.scale_pct,
            )
        });
        j.header_day = Some(day);
        Some(Write {
            dir: j.dir.clone(),
            day,
            header,
            events,
        })
    })
}

/// *Delete* in the Usage data window, while recording: what is recorded and not yet written is dropped, the session
/// goes on under a new run id with a new header (so nothing after the Delete joins anything before it), and the files
/// and the install id go on the next [`flush`], once a write under way has ended. `false` when nothing records: the
/// window deletes the files itself.
pub fn delete_journal() -> bool {
    REC.with(|r| {
        let Ok(mut r) = r.try_borrow_mut() else {
            return false;
        };
        let Some(rec) = r.as_mut() else {
            return false;
        };
        let Some(j) = rec.journal.as_mut() else {
            return false;
        };
        j.run = patiocnc_core::usage::bundle::install_id(journal::random());
        j.header_day = None;
        j.delete_pending = true;
        let mut gone = Vec::new();
        rec.ring.drain_into(0, &mut gone);
        rec.hist = Histogram::default();
        rec.start = Instant::now();
        rec.active_ms = 0;
        rec.last_input = None;
        // the next frame records the step and view the new session starts in
        rec.prev = None;
        rec.held = Held::default();
        rec.exported = false;
        true
    })
}

/// Lets the journal's write or delete under way end (for at most `limit`) before a write on this thread, so the two
/// never cross: at a clean exit, when recording is switched off (a frame then waits, normally a few milliseconds) and
/// when the UI thread crashes. A crash inside `flush`, between taking the job out and putting it back, leaves it
/// unseen here: a narrow window, accepted.
fn end_job(limit: std::time::Duration) {
    let job = REC.with(|r| {
        r.try_borrow_mut()
            .ok()?
            .as_mut()?
            .journal
            .as_mut()?
            .job
            .take()
    });
    if let Some(job) = job {
        let _ = job.wait_up_to(limit);
    }
}

/// The clean end of a session: records [`Event::End`] with the active time and writes everything now, on this thread.
pub fn finish(info: Info) {
    let active_ms = REC.with(|r| r.borrow().as_ref().map_or(0, |rec| rec.active_ms));
    if !is_on() {
        return;
    }
    record(Event::End { active_ms });
    end_job(std::time::Duration::from_secs(2));
    if let Some(w) = prepare_write(info) {
        let _ = journal::append(&w.dir, w.day, w.header.as_ref(), &w.events);
    }
}

/// Starts recording on the calling test's thread, in any build.
#[cfg(test)]
pub fn start_for_test() {
    start_with(CAPACITY);
}

/// [`start_for_test`], and this thread takes the worker crashes.
#[cfg(test)]
pub fn start_for_test_with_crashes() {
    start_with(CAPACITY);
    own_crashes();
}

/// Stops recording and drops what was not taken.
#[cfg(test)]
pub fn stop() {
    REC.with(|r| *r.borrow_mut() = None);
}

/// Whether this thread records.
pub fn is_on() -> bool {
    REC.with(|r| r.borrow().is_some())
}

/// Records `e` with the time since the session started. One branch when off.
#[inline]
pub fn record(e: Event) {
    REC.with(|r| {
        // a crash during a record (the panic hook) finds the recorder borrowed: the event is let go
        if let Ok(mut r) = r.try_borrow_mut() {
            if let Some(rec) = r.as_mut() {
                let t = rec.start.elapsed().as_millis() as u64;
                match e {
                    // opening or closing the palette is not running something from it
                    Event::Action {
                        refused: false,
                        action,
                        ..
                    } if action.as_str() != "Palette" => rec.actions_run += 1,
                    Event::Edit {
                        outcome: EditOutcome::Changed,
                    } => rec.edits_changed += 1,
                    _ => {}
                }
                rec.ring.push(Stamped { t, event: e });
            }
        }
    });
}

/// What one hold (a button down, or a field with the keyboard) said already, so a drag that repeats it each frame counts
/// once.
#[derive(Clone, Copy, Default)]
struct Held {
    /// An edit that did nothing, outside a gesture. It waits for the end of the hold: a drag that has not moved anything
    /// yet does nothing for a few frames, and is then a gesture.
    no_op: bool,
    /// The last refusal recorded.
    refused: Option<Code>,
}

fn with_held<R>(f: impl FnOnce(&mut Held) -> R) -> Option<R> {
    REC.with(|r| Some(f(&mut r.try_borrow_mut().ok()?.as_mut()?.held)))
}

fn put_edit(outcome: EditOutcome) {
    record(Event::Edit { outcome });
}

/// Records what became of one edit sent to the document. `in_gesture`: it was a frame of a gesture still open, which is
/// recorded once, by [`gestures`]; a refusal in it is recorded at once, and once.
pub fn edit(outcome: EditOutcome, in_gesture: bool) {
    match outcome {
        EditOutcome::Refused(code) => {
            if with_held(|h| h.refused.replace(code) != Some(code)) == Some(true) {
                put_edit(outcome);
            }
        }
        _ if in_gesture => {}
        EditOutcome::NoOp => {
            with_held(|h| h.no_op = true);
        }
        EditOutcome::Changed => {
            put_no_op();
            put_edit(outcome);
        }
    }
}

/// Records the gestures the document closed, each as one edit: what the undo history made of it.
pub fn gestures(ends: patiocnc_core::document::GestureEnds) {
    if ends == Default::default() {
        return;
    }
    // the frames before the gesture's first change were its own; a gesture that was only refused is recorded as that
    let refused = with_held(|h| {
        h.no_op = false;
        h.refused.is_some()
    });
    for _ in 0..ends.changed {
        put_edit(EditOutcome::Changed);
    }
    if refused == Some(false) {
        for _ in 0..ends.unchanged {
            put_edit(EditOutcome::NoOp);
        }
    }
}

/// The hold ended: an edit that did nothing in it is recorded, and the next refusal is a new one.
pub fn edits_settled() {
    put_no_op();
    with_held(|h| h.refused = None);
}

fn put_no_op() {
    if with_held(|h| std::mem::take(&mut h.no_op)) == Some(true) {
        put_edit(EditOutcome::NoOp);
    }
}

/// Takes every event recorded so far, oldest first, with the frame histogram since the last take as an
/// [`Event::Frames`] at the end. Empty when off.
#[cfg(test)]
pub fn take() -> Vec<Stamped> {
    take_events()
}

fn take_events() -> Vec<Stamped> {
    REC.with(|r| {
        let mut out = Vec::new();
        // `try_`: from the panic hook the recorder may be borrowed by the record that panicked
        if let Some(rec) = r
            .try_borrow_mut()
            .ok()
            .as_deref_mut()
            .and_then(Option::as_mut)
        {
            let t = rec.start.elapsed().as_millis() as u64;
            rec.ring.drain_into(t, &mut out);
            if !rec.hist.is_empty() {
                out.push(Stamped {
                    t,
                    event: Event::Frames {
                        hist: std::mem::take(&mut rec.hist),
                    },
                });
            }
        }
        out
    })
}

/// The parts of the window this frame, as the frame laid them out: what a click is attributed to. Only rectangles of
/// panels; never kept, never written.
#[derive(Clone, Copy, Default, Debug)]
pub struct Areas {
    pub header: Option<Rect>,
    pub status: Option<Rect>,
    pub toolbar: Option<Rect>,
    pub context: Option<Rect>,
    pub modes: Option<Rect>,
    pub left: Option<Rect>,
    pub right: Option<Rect>,
    /// The 3D view: the split's half, or the whole middle in Export.
    pub view3d: Option<Rect>,
    pub canvas: Option<Rect>,
}

impl Areas {
    /// The name of the part of the window at `pos`: a floating window, menu or popup first, then the panels. A side panel
    /// drawn over the canvas (a narrow window) is an area too, but it is the left or right panel, and a click beside it
    /// lands on what is underneath.
    fn at(&self, ctx: &egui::Context, pos: Pos2) -> &'static str {
        if ctx.layer_id_at(pos).is_some_and(|l| {
            l.order != egui::Order::Background && l.id != crate::frame::overlay_id()
        }) {
            return "window";
        }
        let parts = [
            (self.header, "header"),
            (self.status, "status"),
            (self.toolbar, "toolbar"),
            (self.left, "left"),
            (self.right, "right"),
            (self.context, "toolbar"),
            (self.modes, "toolbar"),
            (self.view3d, "view3d"),
            (self.canvas, "canvas"),
        ];
        parts
            .iter()
            .find(|(r, _)| r.is_some_and(|r| r.contains(pos)))
            .map_or("other", |(_, n)| n)
    }
}

/// Input after a pause longer than this counts this much: the person was away, not working.
const ACTIVE_GAP: std::time::Duration = std::time::Duration::from_secs(1);

/// A scroll or zoom after a pause this long is a new one.
const GESTURE_GAP: std::time::Duration = std::time::Duration::from_millis(400);

/// Keeps the parts of the window this frame laid out, for the clicks of the next frame ([`input`]).
pub fn set_areas(areas: Areas) {
    REC.with(|r| {
        if let Some(rec) = r.borrow_mut().as_mut() {
            rec.areas = areas;
        }
    });
}

/// Records this frame's clicks, drags, scrolls and zooms with the part of the window each happened in. Never a position,
/// never a key. Free when off.
///
/// Called at the start of the frame: the click landed on what the person saw, the previous frame's panels
/// ([`set_areas`]) and floating windows. At the end, a menu the click itself opened would already cover the spot.
pub fn input(ctx: &egui::Context) {
    let Some(areas) = REC.with(|r| r.borrow().as_ref().map(|rec| rec.areas)) else {
        return;
    };
    let areas = &areas;
    // positions first, inside egui's input lock; the parts of the window after it (finding a floating window reads egui's
    // memory, which must not be locked inside the input)
    let mut found: [Option<(Gesture, Pos2)>; 8] = [None; 8];
    let (dragging, origin, scroll, zoom, hover, any_input) = ctx.input(|i| {
        let mut n = 0;
        let mut push = |g: Gesture, p: Pos2| {
            if n < found.len() {
                found[n] = Some((g, p));
                n += 1;
            }
        };
        for e in &i.events {
            if let egui::Event::PointerButton {
                pos,
                button,
                pressed: true,
                ..
            } = e
            {
                let g = match button {
                    egui::PointerButton::Primary => Gesture::Click,
                    egui::PointerButton::Secondary => Gesture::RightClick,
                    egui::PointerButton::Middle => Gesture::MiddleClick,
                    _ => continue,
                };
                push(g, *pos);
            }
        }
        if i.pointer
            .button_double_clicked(egui::PointerButton::Primary)
        {
            if let Some(p) = i.pointer.interact_pos() {
                push(Gesture::DoubleClick, p);
            }
        }
        (
            i.pointer.is_decidedly_dragging(),
            i.pointer.press_origin(),
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::MouseWheel { .. })),
            i.zoom_delta() != 1.0,
            i.pointer.hover_pos(),
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::PointerButton { .. }
                        | egui::Event::PointerMoved(_)
                        | egui::Event::MouseWheel { .. }
                        | egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::Touch { .. }
                )
            }),
        )
    });
    for (g, p) in found.into_iter().flatten() {
        record(Event::Input {
            gesture: g,
            area: Code::new(areas.at(ctx, p)),
        });
    }
    let origin_area = origin.map(|p| areas.at(ctx, p));
    let now = Instant::now();
    if any_input {
        REC.with(|r| {
            if let Some(rec) = r.borrow_mut().as_mut() {
                if let Some(last) = rec.last_input {
                    rec.active_ms += now.duration_since(last).min(ACTIVE_GAP).as_millis() as u64;
                }
                rec.last_input = Some(now);
            }
        });
    }
    // where the pointer is, only when a scroll, a zoom or a drag needs it (finding a floating window locks egui's memory)
    let here = || hover.map_or("other", |p| areas.at(ctx, p));
    let (drag_start, drag_end, new_scroll, new_zoom) = REC.with(|r| {
        let mut r = r.borrow_mut();
        let Some(rec) = r.as_mut() else {
            return (None, None, false, false);
        };
        let start = match (rec.drag, dragging) {
            (None, true) => {
                let a = origin_area.unwrap_or_else(here);
                rec.drag = Some(a);
                Some(a)
            }
            _ => None,
        };
        let end = match (rec.drag, dragging) {
            (Some(a), false) => {
                rec.drag = None;
                Some(a)
            }
            _ => None,
        };
        let fresh = |last: &mut Option<Instant>, on: bool| {
            if !on {
                return false;
            }
            let new = last.is_none_or(|t| now.duration_since(t) > GESTURE_GAP);
            *last = Some(now);
            new
        };
        let s = fresh(&mut rec.scrolled, scroll && !zoom);
        let z = fresh(&mut rec.zoomed, zoom);
        (start, end, s, z)
    });
    let put = |g, a| {
        record(Event::Input {
            gesture: g,
            area: Code::new(a),
        })
    };
    if let Some(a) = drag_start {
        put(Gesture::DragStart, a);
    }
    if let Some(a) = drag_end {
        put(Gesture::DragEnd, a);
    }
    if new_scroll {
        put(Gesture::Scroll, here());
    }
    if new_zoom {
        put(Gesture::Zoom, here());
    }
}

/// The name of an action: its `ActionId` variant (`MirrorX`), the same in every language and release.
pub fn action_code(id: ActionId) -> Code {
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        // built once from the variants' own names: one short string per action, for the life of the process
        ACTIONS
            .iter()
            .map(|a| -> &'static str { Box::leak(format!("{:?}", a.id).into_boxed_str()) })
            .collect()
    });
    Code::new(names.get(id as usize).copied().unwrap_or("?"))
}

/// Records that `id` was asked for from `surface` (refused: it could not run), and makes it the action later messages
/// are attributed to.
pub fn action(id: ActionId, surface: Surface, refused: bool) {
    if !is_on() {
        return;
    }
    let code = action_code(id);
    record(Event::Action {
        action: code,
        surface,
        refused,
    });
    if !refused {
        REC.with(|r| {
            if let Ok(mut r) = r.try_borrow_mut() {
                if let Some(rec) = r.as_mut() {
                    rec.action = Some(code);
                }
            }
        });
    }
}

/// The action that ran last, for a message that appears now.
pub fn current_action() -> Option<Code> {
    REC.with(|r| r.try_borrow().ok().and_then(|r| r.as_ref()?.action))
}

/// A frame held over this long (50 ms) records an [`Event::SlowFrame`] as well; exactly 50 ms is in the histogram's
/// ≤ 50 ms bin and is not slow.
pub const SLOW_FRAME_US: u32 = 50_000;

/// Adds the frame's time to the histogram, and a frame over [`SLOW_FRAME_US`] as a slow-frame event with what the
/// window showed (the step, the 3D view, the drawing's size in powers of ten), as the sampler saw it this frame. `us` is
/// the frame's CPU time in microseconds.
#[inline]
pub fn frame(us: u32) {
    let slow = REC.with(|r| {
        let mut r = r.try_borrow_mut().ok()?;
        let rec = r.as_mut()?;
        rec.hist.add(us);
        if us <= SLOW_FRAME_US {
            return None;
        }
        let p = rec.prev?;
        Some(Event::SlowFrame {
            ms: us / 1000,
            step: Code::new(p.step.as_str()),
            view3d: p.view3d,
            shapes: patiocnc_core::usage::bucket(p.shapes as u64),
        })
    });
    if let Some(e) = slow {
        record(e);
    }
}

/// Whether the generation cache was used since the last call, from its running count of hits (prepared and planned
/// operations reused). The count is shared: a superseded worker that has not yet seen its cancel, and a split export,
/// add their hits too, so `true` means "the cache answered since the last recorded generation" and leans that way.
pub fn cache_hit(total_hits: usize) -> bool {
    REC.with(|r| {
        let mut r = r.try_borrow_mut().ok()?;
        let rec = r.as_mut()?;
        let hit = total_hits > rec.cache_hits;
        rec.cache_hits = total_hits;
        Some(hit)
    })
    .unwrap_or(false)
}

/// The post a finished export used: a built-in post's key (`grbl`, `mach` …) or `custom` for a machine's own post,
/// never its folder or name.
pub fn post(machine_post: Option<&str>) {
    use patiocnc_core::post::machine::{choice, PostChoice};
    let key = match choice(machine_post) {
        PostChoice::Builtin(d) => d.key(),
        _ => "custom",
    };
    record(Event::Post {
        post: Code::new(key),
    });
}

/// A file opened, saved or exported: its kind, its format (a fixed name, never the file's), its size in powers of ten,
/// how long it took and, when it failed, at which step.
pub fn file(
    kind: patiocnc_core::usage::FileKind,
    format: &'static str,
    bytes: u64,
    took: std::time::Duration,
    error: Option<&'static str>,
) {
    if !is_on() {
        return;
    }
    let first_export = kind == patiocnc_core::usage::FileKind::Export
        && error.is_none()
        && REC.with(|r| {
            r.try_borrow_mut()
                .ok()
                .and_then(|mut r| {
                    r.as_mut()
                        .map(|rec| !std::mem::replace(&mut rec.exported, true))
                })
                .unwrap_or(false)
        });
    if first_export {
        record(Event::FirstExport);
    }
    record(Event::File {
        kind,
        format: Code::new(format),
        size: patiocnc_core::usage::bucket(bytes),
        ms: took.as_millis().min(u128::from(u32::MAX)) as u32,
        error: error.map(Code::new),
    });
}

/// Held while a right-click menu is drawn: the menu rows inside it record [`Surface::RightClick`].
pub struct MenuSurface(Surface);

impl MenuSurface {
    pub fn enter(s: Surface) -> MenuSurface {
        MenuSurface(MENU_SURFACE.with(|c| c.replace(s)))
    }
}

impl Drop for MenuSurface {
    fn drop(&mut self) {
        MENU_SURFACE.with(|c| c.set(self.0));
    }
}

/// The surface of a menu row drawn now.
pub fn menu_surface() -> Surface {
    MENU_SURFACE.with(Cell::get)
}

/// What the sampler compares from one frame to the next. Small and `Copy`: reading it costs a few field loads.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Snapshot {
    pub step: Step,
    pub tool: &'static str,
    pub window: Option<&'static str>,
    pub view3d: bool,
    pub palette: bool,
    /// While the palette is open: whether its search is empty and how many rows it lists.
    pub palette_query: bool,
    pub palette_rows: usize,
    pub tour: Option<usize>,
    /// How many shapes the drawing has (for a slow frame; no event of its own).
    pub shapes: usize,
    /// The counters at the time the current tool, window and palette were opened.
    tool_mark: u32,
    window_mark: u32,
    palette_mark: u32,
}

/// The name of a tool window: a registered tool's id, or the window's own.
pub fn window_code(w: ToolWin) -> &'static str {
    match w {
        ToolWin::Shape(id) => id.0,
        ToolWin::TileFill => "tile_fill",
        ToolWin::Array => "array",
        ToolWin::Surface => "surface",
        ToolWin::Relief => "relief",
    }
}

fn open_window(app: &App) -> Option<&'static str> {
    if let Some(id) = app.tools.host.open {
        return Some(id.0);
    }
    crate::app::tool_windows::WINDOWS
        .iter()
        .find(|w| (w.is_open)(&app.tools))
        .map(|w| window_code(w.id))
}

/// Compares the app's state at the end of a frame with the previous frame's and records what changed. Free when off.
pub fn sample(app: &App) {
    if !is_on() {
        return;
    }
    let (actions_run, edits_changed) = REC.with(|r| {
        r.borrow()
            .as_ref()
            .map_or((0, 0), |r| (r.actions_run, r.edits_changed))
    });
    // a gesture still open (a value in a field that keeps the keyboard) counts for the tool it is made with
    let edits_changed = edits_changed + u32::from(app.doc.in_continuous());
    let mut now = Snapshot {
        step: app.ui.step,
        tool: crate::canvas::tool_name(app.canvas.mode),
        window: open_window(app),
        view3d: app.ui.shows_3d(),
        palette: app.ui.commands.open,
        palette_query: app.ui.commands.has_query(),
        palette_rows: app.ui.commands.shown,
        tour: app.ui.tour.open.then_some(app.ui.tour.step),
        shapes: app.doc.data().loops.len(),
        tool_mark: edits_changed,
        window_mark: edits_changed,
        palette_mark: actions_run,
    };
    let prev = REC.with(|r| r.borrow().as_ref().and_then(|r| r.prev));
    let Some(prev) = prev else {
        // the first frame: where the session starts
        record(Event::Step {
            step: Code::new(now.step.as_str()),
        });
        record(Event::View3d { on: now.view3d });
        set_prev(now);
        return;
    };
    if now.step != prev.step {
        record(Event::Step {
            step: Code::new(now.step.as_str()),
        });
    }
    if now.tool != prev.tool {
        // the tool left behind was applied when an edit changed the project while it was up
        if prev.tool != SELECT {
            record(Event::CanvasTool {
                tool: Code::new(prev.tool),
                phase: done(edits_changed, prev.tool_mark),
            });
        }
        if now.tool != SELECT {
            record(Event::CanvasTool {
                tool: Code::new(now.tool),
                phase: Phase::Opened,
            });
        }
    } else {
        now.tool_mark = prev.tool_mark;
    }
    if now.window != prev.window {
        if let Some(w) = prev.window {
            record(Event::ToolWindow {
                window: Code::new(w),
                phase: done(edits_changed, prev.window_mark),
            });
        }
        if let Some(w) = now.window {
            record(Event::ToolWindow {
                window: Code::new(w),
                phase: Phase::Opened,
            });
        }
    } else {
        now.window_mark = prev.window_mark;
    }
    if now.view3d != prev.view3d {
        record(Event::View3d { on: now.view3d });
    }
    if now.palette && prev.palette {
        now.palette_mark = prev.palette_mark;
    }
    if prev.palette && !now.palette && actions_run == prev.palette_mark {
        // closed without running anything: a search that found nothing, or one given up
        record(Event::PaletteMiss {
            escaped: !(prev.palette_query && prev.palette_rows == 0),
        });
    }
    if now.tour != prev.tour {
        if let Some(step) = now.tour {
            record(Event::Tour {
                step: step.min(u8::MAX as usize) as u8,
            });
        }
    }
    set_prev(now);
}

/// The Select tool's name: being in it is no tool at all.
const SELECT: &str = "select";

fn done(now: u32, mark: u32) -> Phase {
    if now > mark {
        Phase::Applied
    } else {
        Phase::Cancelled
    }
}

fn set_prev(s: Snapshot) {
    REC.with(|r| {
        if let Some(rec) = r.borrow_mut().as_mut() {
            rec.prev = Some(s);
        }
    });
}

/// A crash on a worker thread, waiting for the UI thread to record it ([`take_crashes`]).
static CRASHED: AtomicBool = AtomicBool::new(false);
static CRASHES: Mutex<Vec<(Code, Code, u32)>> = Mutex::new(Vec::new());
/// The most worker crashes kept between two frames.
const MAX_CRASHES: usize = 16;

/// Records a panic at `file:line` (from the panic hook, on any thread). On the UI thread it is recorded at once; on a
/// worker it waits for the next frame. Only names from code: `main` or `worker`, and the source file of the panic from its
/// `src/` on (`Code::source_location`).
pub fn crash(main: bool, file: Option<Code>, line: u32) {
    let e = (
        Code::new(if main { "main" } else { "worker" }),
        file.unwrap_or(Code::new("unknown")),
        line,
    );
    if main && is_on_in_hook() {
        record(Event::Crash {
            thread: e.0,
            file: e.1,
            line: e.2,
        });
        // the window is going: what led up to the crash is written now, on this thread
        let info = REC.with(|r| {
            r.try_borrow()
                .ok()
                .and_then(|r| Some(r.as_ref()?.journal.as_ref()?.info))
        });
        end_job(std::time::Duration::from_millis(300));
        if let Some(w) = info.and_then(prepare_write) {
            let _ = journal::append(&w.dir, w.day, w.header.as_ref(), &w.events);
        }
        return;
    }
    // a panic hook must never wait: a busy list loses the crash rather than block the worker
    if let Ok(mut v) = CRASHES.try_lock() {
        if v.len() < MAX_CRASHES {
            v.push(e);
            CRASHED.store(true, Ordering::Release);
        }
    }
}

/// The thread that records the worker crashes: the UI thread of the window (`start`), or a test that asks.
static CRASH_OWNER: Mutex<Option<std::thread::ThreadId>> = Mutex::new(None);

fn own_crashes() {
    if let Ok(mut o) = CRASH_OWNER.lock() {
        *o = Some(std::thread::current().id());
    }
}

/// [`is_on`] for the panic hook: never panics, even while the recorder is borrowed or the thread is ending.
fn is_on_in_hook() -> bool {
    REC.try_with(|r| r.try_borrow().is_ok_and(|r| r.is_some()))
        .unwrap_or(false)
}

/// Records the worker crashes reported since the last frame (one atomic load when there are none). Only the recording
/// thread that owns them takes them ([`CRASH_OWNER`]): in a test process, other tests' frames leave them alone.
pub fn take_crashes() {
    if !CRASHED.load(Ordering::Acquire) || !is_on() {
        return;
    }
    let owner = CRASH_OWNER.lock().ok().and_then(|o| *o);
    if owner != Some(std::thread::current().id()) || !CRASHED.swap(false, Ordering::AcqRel) {
        return;
    }
    let crashes: Vec<_> = match CRASHES.lock() {
        Ok(mut v) => std::mem::take(&mut *v),
        Err(e) => std::mem::take(&mut *e.into_inner()),
    };
    for (thread, file, line) in crashes {
        record(Event::Crash { thread, file, line });
    }
}

pub mod journal;

#[cfg(test)]
mod tests;
