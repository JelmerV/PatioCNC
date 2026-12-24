//! The operation's own toolpath (`OpPath`): labelled moves and markers before the emitter applies modal rules.
//!
//! All coordinates are in millimetres in stock coordinates (before work-zero offsets), feeds in mm/min,
//! and dwells in seconds.
use super::note::{Note, NoteCode, NoteLevel};
use super::TabMark;
pub use crate::program::CommentKind;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;

/// Cancellation flag checked by strategies in long preparation loops, and by every stage before it publishes anything.
///
/// A generation that sees it set returns [`GenError::Cancelled`] and leaves nothing behind: no output, and no cache entry whose
/// computation saw the flag. A prepare that completed without seeing it stays cached even when the flag was set while it ran
/// (each prepare checks through its own [`Cancel::probe`]): the GUI cancels on every edit, and an unchanged long prepare is
/// then not made again. [`Cancel::after_checks`] trips it at a chosen check, so tests and measurements can cancel at every point
/// a generation looks.
#[derive(Clone)]
pub struct Cancel(Arc<Flag>, Option<Arc<AtomicBool>>);

impl Default for Cancel {
    fn default() -> Self {
        Self::never()
    }
}

struct Flag {
    set: AtomicBool,
    /// Whether the flag counts its checks ([`Cancel::after_checks`]); fixed at creation, so a budget run below zero by checks on
    /// several threads still trips every later check.
    armed: bool,
    /// Checks left before the flag sets itself.
    budget: AtomicI64,
}

impl Cancel {
    pub fn never() -> Self {
        Self(
            Arc::new(Flag {
                set: AtomicBool::new(false),
                armed: false,
                budget: AtomicI64::new(0),
            }),
            None,
        )
    }
    pub fn new() -> Self {
        Self::never()
    }
    /// A flag that sets itself at its `n`-th check ([`Cancel::is_cancelled`]; 0: already set). For tests and measurements:
    /// with parallel preparation the order of the checks between operations is not fixed.
    pub fn after_checks(n: u64) -> Self {
        Self(
            Arc::new(Flag {
                set: AtomicBool::new(n == 0),
                armed: true,
                budget: AtomicI64::new(i64::try_from(n).unwrap_or(i64::MAX)),
            }),
            None,
        )
    }
    pub fn cancel(&self) {
        self.0.set.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        let set = self.0.set.load(Ordering::Relaxed) || {
            // the check that takes the budget to 0 sets the flag, and so does any after it (on another thread, before it sees the flag)
            self.0.armed && self.0.budget.fetch_sub(1, Ordering::Relaxed) <= 1
        };
        if set {
            self.cancel();
            if let Some(seen) = &self.1 {
                seen.store(true, Ordering::Relaxed);
            }
        }
        set
    }
    /// The same flag, with a record of whether a check through it found the flag set ([`Cancel::saw_cancel`]): handed to one
    /// computation, it tells a result that stopped early from one that was complete before the cancellation reached it.
    pub(crate) fn probe(&self) -> Cancel {
        Self(Arc::clone(&self.0), Some(Arc::new(AtomicBool::new(false))))
    }
    /// Whether a check through this probe found the flag set (always false for a flag that is not a [`Cancel::probe`]).
    pub(crate) fn saw_cancel(&self) -> bool {
        self.1.as_ref().is_some_and(|s| s.load(Ordering::Relaxed))
    }
    /// One check ([`Cancel::is_cancelled`]) as a result: `Err(Cancelled)` once the flag is set.
    pub(crate) fn check(&self) -> Result<(), GenError> {
        if self.is_cancelled() {
            Err(GenError::Cancelled)
        } else {
            Ok(())
        }
    }
    /// A check on every `every`-th pass of a loop counting `i` from 0 (the first included): for loops whose single pass is
    /// cheap, so the check costs nothing measurable and the stop still comes within a bounded amount of work.
    pub(crate) fn check_every(&self, i: usize, every: usize) -> Result<(), GenError> {
        if i.is_multiple_of(every.max(1)) {
            self.check()
        } else {
            Ok(())
        }
    }
    /// The flag itself, for code that takes a plain `AtomicBool` (the relief height map): it does not count as a check, and a probe
    /// does not see it, so such code must return `Cancelled` (never a partial result) when it stops on the flag.
    pub(crate) fn flag(&self) -> &AtomicBool {
        &self.0.set
    }
}

/// Why a generation (or a strategy's `prepare` or `plan`) produced no program. `Cancelled` is not a failure: the caller asked to
/// stop, and nothing of the run is published. `Failed` carries the diagnostic at [`NoteLevel::Error`]: its stable code, the
/// operation and setting when known, and the sentence (read it through `Deref<Target = str>` or `Display`).
#[derive(Debug, Clone, PartialEq)]
pub enum GenError {
    Failed(Box<Note>),
    Cancelled,
}

impl GenError {
    /// A failure with `code` and its sentence.
    pub fn failed(code: NoteCode, text: impl Into<String>) -> Self {
        Self::Failed(Box::new(Note::error(code, text)))
    }
    /// A fault in the generator itself (`internal: …`).
    pub fn internal(text: impl Into<String>) -> Self {
        Self::failed(NoteCode::Internal, text)
    }
    /// The diagnostic of a failure; `None` when cancelled.
    pub fn note(&self) -> Option<&Note> {
        match self {
            Self::Failed(n) => Some(n),
            Self::Cancelled => None,
        }
    }
    /// Names the operation the failure belongs to, unless it names one already (see [`Note::for_op`]).
    pub fn for_op(self, k: usize, id: crate::ids::OperationId) -> Self {
        match self {
            Self::Failed(n) => Self::Failed(Box::new(n.for_op(k, id))),
            c => c,
        }
    }
    /// Adds to the failure's diagnostic (a no-op when cancelled).
    pub fn map_note(self, f: impl FnOnce(Note) -> Note) -> Self {
        match self {
            Self::Failed(n) => Self::Failed(Box::new(f(*n))),
            c => c,
        }
    }
}

impl From<Note> for GenError {
    fn from(n: Note) -> Self {
        Self::Failed(Box::new(Note {
            level: NoteLevel::Error,
            ..n
        }))
    }
}

/// A sentence without a code of its own (`NoteCode::Other`): for callers outside the generator (an export that cannot write its
/// file) and for producers not yet given one. A generator fault uses [`GenError::internal`].
impl From<String> for GenError {
    fn from(s: String) -> Self {
        Self::failed(NoteCode::Other, s)
    }
}

impl std::fmt::Display for GenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(n) => f.write_str(&n.text),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

impl std::error::Error for GenError {}

/// What a strategy and its dressups decided for one operation, before the emitter applies modal rules.
#[derive(Debug, Clone)]
pub struct OpPath {
    pub items: Vec<Item>,
    /// Where the tool is after the last item (stock coordinates, mm), which must equal `Em.cur`.
    pub end: [f64; 3],
}

#[derive(Debug, Clone)]
pub enum Item {
    Move(Seg),
    /// An exact circular cut. Boxed, so that `Item` stays compact: only true circles make these (Bore's holes, and through
    /// `toolpath::native_arcs` the native arcs an on-line Profile or a Draw follows and the concentric arcs of a native shape's
    /// Profile or Pocket walls).
    Arc(Box<ArcSeg>),
    Comment {
        kind: CommentKind,
        text: String,
    },
    /// Use the operation's tool in `role` (its tool, its second tool or a relief's detail tool); the emitter writes the change,
    /// spindle start and wait. `safe_z`: stock coordinates, mm.
    Tool {
        role: crate::role::ToolRole,
        safe_z: f64,
    },
    /// An operator pause (`op_pause`): stop the spindle if it ran and emit `Stop` with `message`.
    Stop {
        message: String,
    },
    /// A requested dwell (a pen-down rest), seconds.
    Dwell {
        seconds: f64,
    },
}

/// One straight move in an `OpPath`. Packed so `Item` stays compact (48 bytes) on million-move jobs.
#[derive(Debug, Clone, Copy)]
pub struct Seg {
    to: [f64; 3],
    /// mm/min, already scaled (corner slowdown writes the slowed feed here).
    pub feed: f64,
    /// 1-based depth pass / stroke index, 0 = approach (`Em.pn`).
    pub pass: u32,
    /// Bitmask of axes explicitly given by the strategy (bit 0 = X, 1 = Y, 2 = Z).
    mask: u8,
    pub rapid: bool,
    pub kind: MoveKind,
    /// The levelling lap after ramped passes (`Em.lap`).
    pub lap: bool,
}

impl Seg {
    pub fn new(
        rapid: bool,
        to: [Option<f64>; 3],
        feed: f64,
        kind: MoveKind,
        pass: u32,
        lap: bool,
    ) -> Self {
        let mut vals = [0.0; 3];
        let mut mask = 0u8;
        for i in 0..3 {
            if let Some(v) = to[i] {
                vals[i] = v;
                mask |= 1 << i;
            }
        }
        Self {
            to: vals,
            feed,
            pass,
            mask,
            rapid,
            kind,
            lap,
        }
    }

    pub fn x(&self) -> Option<f64> {
        (self.mask & 1 != 0).then_some(self.to[0])
    }
    pub fn y(&self) -> Option<f64> {
        (self.mask & 2 != 0).then_some(self.to[1])
    }
    pub fn z(&self) -> Option<f64> {
        (self.mask & 4 != 0).then_some(self.to[2])
    }
}

/// One circular cut in the XY plane, from where the tool is: around `center` to `to`, counter-clockwise or clockwise, at most one
/// full turn (an end on the start is a full circle, as in G-code). With `z` the height changes evenly along it (a helix).
///
/// The strategy plans the exact curve; the emitter alone decides how it is written (`Em::arc`): as `Event::Arc` when the post may
/// write that arc, else as short straight cuts within [`ARC_CHORD_TOL`] of it. The move list and the time estimate always come from
/// the same chords ([`arc_points`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcSeg {
    /// The centre, X and Y (stock coordinates, mm).
    pub center: [f64; 2],
    /// The end point, X and Y.
    pub to: [f64; 2],
    /// The height at the end, when it changes (a helix).
    pub z: Option<f64>,
    /// Counter-clockwise (`G3`); else clockwise (`G2`).
    pub ccw: bool,
    /// mm/min.
    pub feed: f64,
    pub pass: u32,
    pub kind: MoveKind,
    /// The largest gap between a chord and the arc when it is written as chords, mm: [`ARC_CHORD_TOL`], or for an arc of a
    /// native curve the job accuracy's motion share (`toolpath::native_arcs`).
    pub tol: f64,
    /// Part of the levelling lap after ramped passes (`Seg::lap`).
    pub lap: bool,
}

/// The largest gap between a chord and the arc it stands for, mm (the replay cuts an arc it reads into chords this fine too).
pub const ARC_CHORD_TOL: f64 = 0.01;

/// Points per turn of a circle of radius `r` mm, so the chords stay within [`ARC_CHORD_TOL`] of it (at least 13: steps of half a
/// radian at most). Unlike the helical entry's own count (`dressup::entry`), the step has no lower limit, so a wide ring holds the
/// tolerance too: these chords are a hole's finished wall.
pub fn arc_steps(r: f64) -> usize {
    arc_steps_within(r, ARC_CHORD_TOL)
}

/// [`arc_steps`] for chords within `tol` mm of the circle.
pub fn arc_steps_within(r: f64, tol: f64) -> usize {
    let step = if r > tol {
        (2.0 * (1.0 - tol / r).acos()).min(0.5)
    } else {
        0.5
    };
    (std::f64::consts::TAU / step).ceil() as usize
}

/// The signed sweep of an arc from `from` around `center` to `to`, radians: positive counter-clockwise, never zero. An end on the
/// start (within a nanometre) is a full turn.
pub fn arc_sweep(from: [f64; 2], center: [f64; 2], to: [f64; 2], ccw: bool) -> f64 {
    let tau = std::f64::consts::TAU;
    if (to[0] - from[0]).hypot(to[1] - from[1]) < 1e-9 {
        return if ccw { tau } else { -tau };
    }
    let a0 = (from[1] - center[1]).atan2(from[0] - center[0]);
    let a1 = (to[1] - center[1]).atan2(to[0] - center[0]);
    let mut sweep = a1 - a0;
    if ccw {
        while sweep <= 0.0 {
            sweep += tau;
        }
    } else {
        while sweep >= 0.0 {
            sweep -= tau;
        }
    }
    sweep
}

/// The point at fraction `t` (0 to 1) of an arc from `from` around `center` through `sweep` radians, the height going evenly from
/// `from[2]` to `z_end`.
pub fn arc_point(from: [f64; 3], center: [f64; 2], sweep: f64, z_end: f64, t: f64) -> [f64; 3] {
    let r = (from[0] - center[0]).hypot(from[1] - center[1]);
    let a = (from[1] - center[1]).atan2(from[0] - center[0]) + sweep * t;
    [
        center[0] + r * a.cos(),
        center[1] + r * a.sin(),
        from[2] + (z_end - from[2]) * t,
    ]
}

/// The chord ends of an arc from `from` around `center` through `sweep` radians to exactly `to` (`to[2]` the height at the end):
/// evenly spaced, each chord within [`ARC_CHORD_TOL`] of the arc, the last point `to` itself. Never empty.
pub fn arc_points(from: [f64; 3], center: [f64; 2], sweep: f64, to: [f64; 3]) -> Vec<[f64; 3]> {
    arc_points_within(from, center, sweep, to, ARC_CHORD_TOL)
}

/// [`arc_points`] with each chord within `tol` mm of the arc.
pub fn arc_points_within(
    from: [f64; 3],
    center: [f64; 2],
    sweep: f64,
    to: [f64; 3],
    tol: f64,
) -> Vec<[f64; 3]> {
    let r = (from[0] - center[0]).hypot(from[1] - center[1]);
    let n = ((arc_steps_within(r, tol) as f64 * sweep.abs() / std::f64::consts::TAU).ceil()
        as usize)
        .max(1);
    (1..=n)
        .map(|k| {
            if k == n {
                to
            } else {
                arc_point(from, center, sweep, to[2], k as f64 / n as f64)
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    Approach,
    Plunge,
    Helix,
    Ramp,
    LeadIn,
    Cut,
    LeadOut,
    Link,
    TabUp,
    TabDown,
    Relief,
    Loop,
    Retract,
}

/// Planner-side builder for an `OpPath`: records labelled moves and tracks the tool's position,
/// pass number, pocket ring-linking state, tab marks and skipped-entry counts without touching `Em`.
pub(super) struct PathBuilder {
    pub(super) items: Vec<Item>,
    pub(super) cur: [f64; 3],
    pub(super) pn: u32,
    pub(super) oi: usize,
    pub(super) lap: bool,
    pub(super) last_ring: Option<(f64, Vec<[f64; 2]>)>,
    pub(super) link_ok: bool,
    pub(super) marks: Vec<TabMark>,
    pub(super) lead_skipped: usize,
    pub(super) helix_skipped: usize,
    /// Chord tolerance (mm) when arcs fall back to chords.
    pub(super) arc_tol: f64,
}

impl PathBuilder {
    pub(super) fn new(oi: usize, from: [f64; 3]) -> Self {
        Self {
            items: Vec::new(),
            cur: from,
            pn: 0,
            oi,
            lap: false,
            last_ring: None,
            link_ok: false,
            marks: Vec::new(),
            lead_skipped: 0,
            helix_skipped: 0,
            arc_tol: ARC_CHORD_TOL,
        }
    }

    pub(super) fn rapid(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>, kind: MoveKind) {
        if let Some(v) = x {
            self.cur[0] = v;
        }
        if let Some(v) = y {
            self.cur[1] = v;
        }
        if let Some(v) = z {
            self.cur[2] = v;
        }
        self.items.push(Item::Move(Seg::new(
            true,
            [x, y, z],
            0.0,
            kind,
            self.pn,
            self.lap,
        )));
    }

    pub(super) fn feed(
        &mut self,
        x: Option<f64>,
        y: Option<f64>,
        z: Option<f64>,
        fd: f64,
        kind: MoveKind,
    ) {
        if let Some(v) = x {
            self.cur[0] = v;
        }
        if let Some(v) = y {
            self.cur[1] = v;
        }
        if let Some(v) = z {
            self.cur[2] = v;
        }
        self.items.push(Item::Move(Seg::new(
            false,
            [x, y, z],
            fd,
            kind,
            self.pn,
            self.lap,
        )));
    }

    /// A circular cut from where the tool is, around `center` to `to` (see [`ArcSeg`]); `z`: the height at the end, for a helix.
    pub(super) fn arc(
        &mut self,
        center: [f64; 2],
        to: [f64; 2],
        z: Option<f64>,
        ccw: bool,
        fd: f64,
        kind: MoveKind,
    ) {
        self.cur = [to[0], to[1], z.unwrap_or(self.cur[2])];
        self.items.push(Item::Arc(Box::new(ArcSeg {
            center,
            to,
            z,
            ccw,
            feed: fd,
            pass: self.pn,
            kind,
            tol: self.arc_tol,
            lap: self.lap,
        })));
    }

    pub(super) fn op_comment(&mut self, text: String) {
        self.items.push(Item::Comment {
            kind: CommentKind::Operation,
            text,
        });
    }

    pub(super) fn tool(&mut self, role: crate::role::ToolRole, safe_z: f64) {
        self.items.push(Item::Tool { role, safe_z });
    }

    pub(super) fn dwell(&mut self, seconds: f64) {
        self.items.push(Item::Dwell { seconds });
    }

    /// Operator pause after an operation (`OpParams::pause`): lifts to `safe_z` and emits `Item::Stop`.
    /// Stops the program after the operation with `pause`'s message (empty: the standard one); `None`: no pause.
    pub(super) fn pause(&mut self, pause: Option<&str>, k: usize, safe_z: f64) {
        if let Some(msg) = pause {
            let msg: String = msg
                .replace(['″', '"'], "in")
                .replace(['(', ')'], "-")
                .chars()
                .filter(|c| c.is_ascii() && !c.is_ascii_control())
                .collect::<String>()
                .trim()
                .chars()
                .take(80)
                .collect();
            // an operation that has cut nothing has nothing to lift out of, and before the first tool change no height may be used
            if !self.items.is_empty() {
                self.rapid(None, None, Some(safe_z), MoveKind::Retract);
            }
            let message = if msg.is_empty() {
                format!("Operation {} done: resume when ready", k + 1)
            } else {
                msg
            };
            self.items.push(Item::Stop { message });
        }
    }

    pub(super) fn finish(self) -> (OpPath, Vec<TabMark>, usize, usize) {
        (
            OpPath {
                items: self.items,
                end: self.cur,
            },
            self.marks,
            self.lead_skipped,
            self.helix_skipped,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_flag_sets_itself_at_its_nth_check_and_stays_set() {
        assert!(!Cancel::never().is_cancelled() && !Cancel::default().is_cancelled());
        assert!(Cancel::after_checks(0).is_cancelled());
        let c = Cancel::after_checks(3);
        let seen: Vec<bool> = (0..5).map(|_| c.is_cancelled()).collect();
        assert_eq!(seen, [false, false, true, true, true]);
        // a clone shares the flag; the plain flag does not count as a check
        let c = Cancel::after_checks(2);
        let d = c.clone();
        assert!(!c.flag().load(Ordering::Relaxed));
        assert!(!d.is_cancelled());
        assert!(c.is_cancelled() && c.flag().load(Ordering::Relaxed));
        let n = Cancel::never();
        assert!((0..1000).all(|_| !n.is_cancelled()));
        // a budget taken below zero (checks on several threads at once) still reads as cancelled, even before the flag is seen
        let c = Cancel::after_checks(1);
        c.0.budget.store(-5, Ordering::Relaxed);
        assert!(c.is_cancelled());
    }

    #[test]
    fn seg_and_item_stay_compact() {
        assert!(
            std::mem::size_of::<Seg>() <= 48,
            "Seg is {} bytes",
            std::mem::size_of::<Seg>()
        );
        assert!(
            std::mem::size_of::<Item>() <= 56,
            "Item is {} bytes",
            std::mem::size_of::<Item>()
        );
    }

    #[test]
    fn an_arc_sweeps_the_way_it_is_told() {
        use std::f64::consts::{FRAC_PI_2, PI, TAU};
        let c = [10.0, 5.0];
        let (e, n, w) = ([12.0, 5.0], [10.0, 7.0], [8.0, 5.0]);
        assert!((arc_sweep(e, c, n, true) - FRAC_PI_2).abs() < 1e-12);
        assert!((arc_sweep(e, c, n, false) + 3.0 * FRAC_PI_2).abs() < 1e-12);
        assert!((arc_sweep(e, c, w, true) - PI).abs() < 1e-12);
        assert!((arc_sweep(e, c, w, false) + PI).abs() < 1e-12);
        // an end on the start is a full turn, never no move
        assert_eq!(arc_sweep(e, c, e, true), TAU);
        assert_eq!(arc_sweep(e, c, e, false), -TAU);
    }

    #[test]
    fn arc_chords_stay_within_the_tolerance_and_end_on_the_end() {
        for r in [0.005, 0.05, 0.6, 2.7, 9.0, 80.0, 900.0] {
            let c = [3.0, -4.0];
            let from = [c[0] + r, c[1], 1.0];
            let to = [c[0] - r, c[1], -2.0];
            let pts = arc_points(from, c, std::f64::consts::PI, to);
            assert_eq!(*pts.last().unwrap(), to, "the last point is the end itself");
            let mut prev = from;
            for (i, q) in pts.iter().enumerate() {
                // on the circle, the height rising evenly, the chord's middle within the tolerance of the arc
                assert!(((q[0] - c[0]).hypot(q[1] - c[1]) - r).abs() < 1e-9);
                let t = (i + 1) as f64 / pts.len() as f64;
                assert!((q[2] - (1.0 - 3.0 * t)).abs() < 1e-9);
                let mid = [(prev[0] + q[0]) / 2.0, (prev[1] + q[1]) / 2.0];
                let sag = r - (mid[0] - c[0]).hypot(mid[1] - c[1]);
                assert!(sag <= ARC_CHORD_TOL + 1e-9, "r {r}: sagitta {sag}");
                prev = *q;
            }
        }
        // a sliver of an arc is still one move
        let p = arc_points([1.0, 0.0, 0.0], [0.0, 0.0], 1e-6, [1.0, 1e-6, 0.0]);
        assert_eq!(p.len(), 1);
    }
}
