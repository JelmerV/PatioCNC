//! The emitter (`Em`), tool selection (`select_tool`, `select_pen`), operator pauses and work-zero formatting.
use super::note::{Note, NoteCode, Unit};
use super::oppath::{arc_point, arc_points_within, arc_sweep, ArcSeg};
use super::{num, to_fixed, tool_label, Move};
use crate::i18n::tr_f;
use crate::model::*;
use crate::modes::ZZero;
use crate::post::{ArcSupport, Post, PropValue};
use crate::program::{ArcTo, CommentKind, DwellWhy, Event, NumberFrom, ToolRef, Xyz};
use crate::role::ToolRole;

/// How the post may write a planned arc (`oppath::ArcSeg`): what [`Em::arc`] goes by, so that no strategy reads a post.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ArcOut {
    /// The post may write `G2`/`G3` (`caps.arcs` is not `none`) and its well-known `arcs` property is on. Off: every arc is short
    /// straight cuts, like the rest of the post's program.
    pub(super) xy: bool,
    /// An arc may also move Z (`caps.arcs = "helical"`); else a helix is short straight cuts.
    pub(super) helical: bool,
    /// The largest sweep of one arc, radians (`caps.max_arc_sweep`, half a circle at most).
    pub(super) max_sweep: f64,
    /// One unit of the last decimal the post writes for X, Y and for I and J, mm (`None`: not rounded).
    pub(super) unit: [Option<f64>; 2],
    pub(super) unit_ij: Option<f64>,
}

impl ArcOut {
    /// No arcs at all: every planned arc is short straight cuts.
    #[cfg(test)]
    pub(super) const LINES: ArcOut = ArcOut {
        xy: false,
        helical: false,
        max_sweep: std::f64::consts::PI,
        unit: [None; 2],
        unit_ij: None,
    };

    /// What `post` with the machine's property values writes, in `units`.
    pub(super) fn of(
        post: &dyn Post,
        props: &std::collections::BTreeMap<String, PropValue>,
        units: Units,
    ) -> Self {
        let caps = post.caps();
        let rb = post.read_back(units);
        let unit = |d: Option<u32>| d.map(|d| 10f64.powi(-(d as i32)) * units.factor());
        let on = caps.arcs != ArcSupport::None
            && crate::post::bool_prop_of(post, props, crate::post::ARCS) == Some(true);
        Self {
            xy: on,
            helical: on && caps.arcs == ArcSupport::Helical,
            max_sweep: crate::arcs::max_sweep(caps.max_arc_sweep),
            unit: [unit(rb.decimals[0]), unit(rb.decimals[1])],
            unit_ij: unit(rb.ij_decimals),
        }
    }

    /// Whether one arc from `from` around `center` to `to` (work mm, at most `max_sweep`) is safe to write as `G2`/`G3`: on the
    /// numbers as the post rounds them, the radius at the end is the radius at the start within what a Grbl-type controller accepts
    /// (the arc fitter's own limit), the radius is one the fitter would write, and the rounded ends differ (the same start and end
    /// would read as a full circle).
    fn writes(&self, from: [f64; 2], center: [f64; 2], to: [f64; 2]) -> bool {
        // the arc fitter's limits (`arcs`): the radius gap a controller accepts, and the radii it writes
        const MAX_RADIUS_GAP: f64 = 0.004;
        const RADII: std::ops::RangeInclusive<f64> = 0.05..=1000.0;
        let rd = |v: f64, u: Option<f64>| u.map_or(v, |u| (v / u).round() * u);
        let (s, e) = (
            [rd(from[0], self.unit[0]), rd(from[1], self.unit[1])],
            [rd(to[0], self.unit[0]), rd(to[1], self.unit[1])],
        );
        // I and J are written from the exact start (the post engine keeps the program's position), each rounded on its own
        let ij = [
            rd(center[0] - from[0], self.unit_ij),
            rd(center[1] - from[1], self.unit_ij),
        ];
        let r0 = ij[0].hypot(ij[1]);
        let r1 = (e[0] - s[0] - ij[0]).hypot(e[1] - s[1] - ij[1]);
        RADII.contains(&r0) && (r1 - r0).abs() <= MAX_RADIUS_GAP && s != e
    }
}

/// The emitter: walks the toolpath and pushes events (`program.rs`). It decides which axes a move writes, when the feed is written,
/// and keeps the move list and the time estimate; the post writes the text afterwards. What it emits depends on the post's
/// capabilities (`crate::post::Caps`), never on which controller it is.
pub(super) struct Em {
    pub(super) ev: Vec<Event>,
    pub(super) cur: [f64; 3],
    pub(super) lf: Option<f64>,
    pub(super) time: f64,
    pub(super) tc: f64,
    pub(super) pn: usize,
    pub(super) oi: usize,
    pub(super) lap: bool,
    pub(super) pw: Option<(usize, usize, bool)>,
    pub(super) moves: Vec<Move>,
    /// Event ranges of trochoidal loops (fitted as arcs when the machine does no arcs otherwise).
    pub(super) troch: Vec<(usize, usize)>,
    /// The number of events up to and including the last move: what comes after it is scanned for a halt.
    pub(super) last_ev: usize,
    /// Which of the operation's tools is in the spindle: the role of the moves pushed now.
    pub(super) role: ToolRole,
    pub(super) ox: f64,
    pub(super) oy: f64,
    pub(super) zt: f64,
    pub(super) ku: f64,
    pub(super) imp: bool,
    pub(super) rap: f64,
    pub(super) tsc: f64,
    pub(super) spin: f64,
    pub(super) rates: crate::motion::Rates,
    pub(super) capped: usize,
    /// `caps.spindle = manual`: the operator starts and stops the spindle when the program stops and asks.
    pub(super) manual_spindle: bool,
    /// `caps.tool_change = atc`: the controller changes the tool itself (no stop for the operator), and the machine stands still there.
    pub(super) atc: bool,
    /// `caps.length_offset`: the post writes `G43 H#` after every tool change, so the work Z is only known once the first tool is in
    /// (no first lift).
    pub(super) length_offset: bool,
    /// The controller changed the tool (`atc`, or a post with length offsets) and nothing moved since: the tool stands at the changer's
    /// height, so the next move is split (`go`): across at that height, then down at rapid to the safe height.
    pub(super) rearm: bool,
    /// The post's well-known `stop_spindle_before_tool_change` property, when it has one (`None`: it has not).
    pub(super) stop_prop: Option<bool>,
    /// The park height (stock coordinates) when the controller changes tools and the post has `park_z`: the program goes up to it
    /// before every tool change, as Vectric goes up to its home Z.
    pub(super) change_z: Option<f64>,
    /// The tools the program changes to, in order of first use (each once): their numbers are resolved after the walk (`toolnum`).
    pub(super) used: Vec<Tool>,
    /// X and Y have been written since the program started, or since the operator last had the machine (`lift_after_stop`): until then the
    /// machine's position on that axis is not known (`cur` only assumes it, for the time estimate), so the next sideways move writes it even when it is where `cur` says.
    pub(super) known: [bool; 2],
    /// How the post may write a planned arc.
    pub(super) arcs: ArcOut,
}

impl Em {
    pub(super) fn dec(&self) -> usize {
        if self.imp {
            4
        } else {
            3
        }
    }
    pub(super) fn rapid(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>) {
        self.go(false, x, y, z, 0.0);
    }
    pub(super) fn feed(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>, fd: f64) {
        self.go(true, x, y, z, fd);
    }
    /// A move to (x, y, z) (an axis left out stays where it is): a cut at `fd` mm/min, or a rapid. Only the axes that change are
    /// written, and the feed only when it changed; a move that writes nothing is no move.
    ///
    /// The first move after a tool change the controller makes (`rearm`) is split, so that every post writes it safely: the
    /// changer left the tool at its own height (in machine terms, the work Z is not known), so the tool first goes across at that height
    /// (X and Y both given, wherever they were), then down on Z alone at rapid, so that no plunge rate runs from the changer's height
    /// down to the safe height. A rapid is done by those two; a cut (never the first move of an
    /// operation) is preceded by both, over the point the tool is at and down to the height it was at.
    fn go(&mut self, is_cut: bool, x: Option<f64>, y: Option<f64>, z: Option<f64>, fd: f64) {
        // a move that gives one of X and Y gives the other too while the machine's place on it is not known: a strategy leaves out an
        // axis that is where `cur` says
        let sideways = x.is_some() || y.is_some();
        let x = x.unwrap_or(self.cur[0]);
        let y = y.unwrap_or(self.cur[1]);
        let z = z.unwrap_or(self.cur[2]);
        // in work coordinates: the renderer converts to the output units and rounds
        let mut to = Xyz::NONE;
        if x != self.cur[0] || (sideways && !self.known[0]) {
            to.put(0, x - self.ox);
        }
        if y != self.cur[1] || (sideways && !self.known[1]) {
            to.put(1, y - self.oy);
        }
        if z != self.cur[2] {
            to.put(2, z + self.zt);
        }
        let write_feed = is_cut && Some(fd) != self.lf;
        if to.is_empty() && !write_feed {
            return;
        }
        if self.rearm {
            self.settle(if is_cut { self.cur } else { [x, y, z] });
            if !is_cut {
                return;
            }
        }
        if write_feed {
            self.lf = Some(fd);
        }
        self.put(is_cut, to, [x, y, z], fd, write_feed);
    }
    /// After a tool change the controller made (`rearm`): across at the changer's height to X and Y of `[ax, ay, az]`, then down on Z
    /// alone to its height.
    fn settle(&mut self, [ax, ay, az]: [f64; 3]) {
        self.rearm = false;
        self.put(
            false,
            Xyz::new(Some(ax - self.ox), Some(ay - self.oy), None),
            [ax, ay, self.cur[2]],
            0.0,
            false,
        );
        self.put(
            false,
            Xyz::new(None, None, Some(az + self.zt)),
            [ax, ay, az],
            0.0,
            false,
        );
    }
    /// Before a move event: the pass comment a cut needs, and whether the machine stood still since the last move.
    fn before_move(&mut self, is_cut: bool) -> bool {
        // the text says which pass a move belongs to, so what reads the text (the 3D replay) can label it
        // (a rapid ends the pass for the reader, so the next cut says its pass again)
        if !is_cut {
            self.pw = None;
        }
        if is_cut && self.pn > 0 && self.pw != Some((self.oi, self.pn, self.lap)) {
            self.comment(
                CommentKind::Pass,
                format!(
                    "Pass {}{}",
                    self.pn,
                    if self.lap { ", levelling lap" } else { "" }
                ),
            );
            self.pw = Some((self.oi, self.pn, self.lap));
        }
        // the machine stops where, since the last move, the spindle starts or stops, it waits, pauses, or changes the tool itself
        self.ev[self.last_ev.min(self.ev.len())..]
            .iter()
            .any(|e| e.halts(self.atc))
    }
    /// One straight piece of the machine's path to `[x, y, z]`: its `Move` and its time. `stop`: the machine starts it from rest.
    fn track(&mut self, is_cut: bool, [x, y, z]: [f64; 3], fd: f64, stop: bool) {
        let dist =
            ((x - self.cur[0]).powi(2) + (y - self.cur[1]).powi(2) + (z - self.cur[2]).powi(2))
                .sqrt();
        let asked = if is_cut { fd } else { self.rap };
        let feed = crate::motion::cap_speed(&self.rates, asked, self.cur, [x, y, z]);
        if is_cut && feed < asked - 1e-6 {
            self.capped += 1;
        }
        let dt = dist / feed * self.tsc;
        self.moves.push(Move {
            from: self.cur,
            to: [x, y, z],
            cut: is_cut,
            dt,
            feed,
            stop,
            pass: self.pn,
            op: self.oi,
            role: self.role,
            lap: self.lap,
        });
        self.time += dt;
        if is_cut {
            self.tc += dt;
        }
        self.cur = [x, y, z];
    }
    /// One move event to `[x, y, z]` (`to`: the axes it gives, in work coordinates), with its `Move`, time and pass comment.
    fn put(&mut self, is_cut: bool, to: Xyz, [x, y, z]: [f64; 3], fd: f64, write_feed: bool) {
        let stop = self.before_move(is_cut);
        if to.get(0).is_some() {
            self.known[0] = true;
        }
        if to.get(1).is_some() {
            self.known[1] = true;
        }
        self.ev.push(if is_cut {
            Event::Feed {
                to,
                feed: fd,
                write_feed,
            }
        } else {
            Event::Rapid { to }
        });
        self.last_ev = self.ev.len();
        self.track(is_cut, [x, y, z], fd, stop);
    }
    /// A planned arc (`oppath::ArcSeg`) from where the tool is. Written as `Event::Arc`s of at most the post's largest sweep when
    /// the post may write them ([`ArcOut`]: arcs on, a helix only on a post with helical arcs, X and Y known, and each arc's numbers
    /// passing [`ArcOut::writes`]); otherwise, arc by arc, as straight cuts along its chords within `a.tol` (`oppath::arc_points_within`), which a post
    /// writes like any other cut. Either way the move list and the time come from those same chords.
    pub(super) fn arc(&mut self, a: &ArcSeg) {
        let from = self.cur;
        // a height that differs only in the last digit (the end of a ramp against the pass's own depth) makes no helix
        let z = a.z.filter(|z| (z - from[2]).abs() > 1e-6);
        let to = [a.to[0], a.to[1], z.unwrap_or(from[2])];
        let r = (from[0] - a.center[0]).hypot(from[1] - a.center[1]);
        if !r.is_finite() || r < 1e-6 {
            // no circle to follow: the tool stands on the centre
            return self.feed(Some(to[0]), Some(to[1]), a.z, a.feed);
        }
        if self.rearm {
            self.settle(from);
        }
        let sweep = arc_sweep([from[0], from[1]], a.center, a.to, a.ccw);
        let helix = z.is_some();
        let native = self.arcs.xy && self.known == [true; 2] && (!helix || self.arcs.helical);
        let n = ((sweep.abs() / self.arcs.max_sweep - 1e-9).ceil() as usize).max(1);
        let (o, c) = ([self.ox, self.oy], a.center);
        for k in 1..=n {
            let p0 = self.cur;
            let p1 = if k == n {
                to
            } else {
                arc_point(from, c, sweep, to[2], k as f64 / n as f64)
            };
            let part = sweep / n as f64;
            let chords = arc_points_within(p0, c, part, p1, a.tol);
            let work = |p: [f64; 3]| [p[0] - o[0], p[1] - o[1]];
            if native
                && self
                    .arcs
                    .writes(work(p0), [c[0] - o[0], c[1] - o[1]], work(p1))
            {
                let stop = self.before_move(true);
                let write_feed = Some(a.feed) != self.lf;
                self.lf = Some(a.feed);
                self.ev.push(Event::Arc(Box::new(ArcTo {
                    to: Xyz::new(
                        Some(p1[0] - o[0]),
                        Some(p1[1] - o[1]),
                        (p1[2] != p0[2]).then_some(p1[2] + self.zt),
                    ),
                    center: [c[0] - o[0], c[1] - o[1]],
                    cw: !a.ccw,
                    feed: a.feed,
                    write_feed,
                })));
                self.last_ev = self.ev.len();
                for (i, q) in chords.into_iter().enumerate() {
                    self.track(true, q, a.feed, stop && i == 0);
                }
            } else {
                for q in chords {
                    self.feed(Some(q[0]), Some(q[1]), helix.then_some(q[2]), a.feed);
                }
            }
        }
    }
    /// A comment line (`text` without its brackets).
    pub(super) fn comment(&mut self, kind: CommentKind, text: String) {
        self.ev.push(Event::Comment { text, kind });
    }
    /// A stop for the operator, with a message (the post writes it in its own form).
    pub(super) fn stop(&mut self, msg: &str) {
        self.ev.push(Event::Stop {
            message: msg.to_string(),
            optional: false,
        });
    }
    /// After a stop at which the operator may have moved the machine (a tool change with its touch-off, a pause): the program's idea of
    /// where the tool is no longer holds. The tool goes up to `safe` first, written even when the program had it there already (it
    /// stands on the touched-off surface), before the spindle starts; the next move then gives both X and Y.
    fn lift_after_stop(&mut self, safe: f64) {
        self.rearm = false;
        self.known = [false; 2];
        self.put(
            false,
            Xyz::new(None, None, Some(safe + self.zt)),
            [self.cur[0], self.cur[1], safe],
            0.0,
            false,
        );
    }
    /// The spindle starts at `rpm`, or, when the operator runs the spindle (`caps.spindle = manual`), a stop that asks them to.
    pub(super) fn spindle_on(&mut self, rpm: f64) {
        if self.manual_spindle {
            self.stop(&format!(
                "Start the spindle at {} rpm, then resume",
                num(rpm)
            ));
        } else {
            self.ev.push(Event::SpindleOn { rpm });
        }
    }
    /// The spindle stops, or nothing here when the operator runs it (the stop that follows says it).
    pub(super) fn spindle_off(&mut self) {
        if !self.manual_spindle {
            self.ev.push(Event::SpindleOff);
        }
    }
    /// Wait for the spindle to come up to speed (nothing when the wait is 0: a machine set to 0 s, an operator who runs the spindle, a
    /// controller that cannot dwell). Counted in the time estimate.
    pub(super) fn spin_wait(&mut self) {
        if self.spin > 0.0 {
            self.ev.push(Event::Dwell {
                seconds: self.spin,
                why: DwellWhy::SpinUp,
            });
            self.time += self.spin / 60.0;
        }
    }
    /// Closes the open operation: an `OperationEnd` after what it wrote, or, when it wrote nothing (no shapes, nothing to cut), no
    /// operation at all (its `OperationStart` is taken back; nothing was pushed after it).
    pub(super) fn end_op(&mut self) {
        let Some(i) = self
            .ev
            .iter()
            .rposition(|e| matches!(e, Event::OperationStart { .. } | Event::OperationEnd { .. }))
        else {
            return;
        };
        let Event::OperationStart { index, .. } = self.ev[i] else {
            return;
        };
        if i + 1 == self.ev.len() {
            self.ev.pop();
        } else {
            self.ev.push(Event::OperationEnd { index });
        }
    }
    /// This tool is in the spindle from here on. Its number is the order of first use for now; `generate` resolves the numbers of all
    /// the tools once the program is complete (first-use numbers skip the numbers of tools used later). `sz`: the operation's safe height.
    pub(super) fn tool_change(&mut self, tool: &Tool, number: usize, sz: f64) {
        if !self.used.iter().any(|t| t.id == tool.id) {
            self.used.push(tool.clone());
        }
        self.ev.push(Event::ToolChange {
            tool: Box::new(ToolRef {
                id: tool.id.clone(),
                name: tool.name.clone(),
                number: number.min(u16::MAX as usize) as u16,
                length_offset: None,
                from: NumberFrom::FirstUse,
                dia: tool.dia,
                shape: tool.shape.clone(),
            }),
        });
        // the changer leaves the tool at its own height: the next move goes across first, then down (`go`) to the operation's safe
        // height, which is where the program has the tool from here (not a park height it went up to before the change)
        if self.atc || self.length_offset {
            self.rearm = true;
            self.cur[2] = sz;
        }
    }
    /// The spindle stop before a tool change. A post with the `stop_spindle_before_tool_change` property decides it for a change the
    /// controller makes: one stop when the property is on and the spindle runs (`running`), none when it is off (the controller's
    /// macro stops it). Otherwise (a manual change, a post without the property) it is written as it always was (`ran`).
    fn stop_for_change(&mut self, running: bool, ran: bool) {
        let stop = match (self.atc, self.stop_prop) {
            (true, Some(on)) => on && running,
            _ => ran,
        };
        if stop {
            self.spindle_off();
        }
    }
    /// Before a tool change the controller makes, up from the safe height `sz` to the park height (`change_z`, never lower), and the
    /// spindle stop (`stop_for_change`). The tool comes back down to the safe height after the change (`go`).
    pub(super) fn leave_for_change(&mut self, sz: f64, running: bool, ran: bool) {
        let park = self.change_z.map(|pz| pz.max(sz));
        // right after a pause the way up to a higher park height is the lift (`lift_after_stop`): one line, not two
        let lift = self.last_ev.checked_sub(1).filter(|i| {
            park.is_some_and(|pz| pz > self.cur[2].max(sz))
                && i.checked_sub(1)
                    .is_some_and(|stop| matches!(self.ev[stop], Event::Stop { .. }))
        });
        if let Some(i) = lift {
            self.ev.remove(i);
            // the pause is looked at again: the way up starts from rest
            self.last_ev = i - 1;
            self.moves.pop();
        } else {
            self.rapid(None, None, Some(sz));
        }
        if let Some(pz) = park {
            self.rapid(None, None, Some(pz));
        }
        self.stop_for_change(running, ran);
    }
    /// The end of the program: up to the parking height, then across to X0 Y0. The height is the machine's (`machine`, above the stock)
    /// or else the post's (`post`: its `park_z`, work coordinates), never below the last lift; the note says when that raised it.
    pub(super) fn park(&mut self, machine: Option<f64>, post: Option<f64>) -> Option<Note> {
        let last = self.cur[2] + self.zt;
        let asked = machine.map(|above| above + self.zt).or(post);
        let note = asked.filter(|pz| *pz < last - 1e-9).map(|pz| {
            let (z, up) = (num(to_fixed(pz, 3)), num(to_fixed(last, 3)));
            let args: [(&str, &dyn std::fmt::Display); 2] = [("z", &z), ("last", &up)];
            Note::info(if machine.is_some() {
                tr_f("The machine's parking height (Z {z} mm) is below the last lift of the program: it parks at {last} mm instead.", &args)
            } else {
                tr_f("The post's park height (park_z = {z} mm) is below the last lift of the program: it parks at {last} mm instead.", &args)
            })
            .code(NoteCode::ParkRaised)
            .value("park_z", pz, Unit::Mm)
            .value("last_lift", last, Unit::Mm)
        });
        let height = asked.map(|pz| pz.max(last));
        // a program without a tool, such as the file of one operation that draws nothing, moves nowhere: its heights have no tool length yet
        let moves = !self.used.is_empty();
        // a post without `park_z` writes no height in its park: the lift is a move of its own before it (like the program's first lift,
        // it is not in the move list)
        if let Some(pz) = height.filter(|pz| moves && post.is_none() && *pz > last + 1e-9) {
            self.ev.push(Event::Rapid {
                to: Xyz::new(None, None, Some(pz)),
            });
        }
        self.ev.push(Event::ProgramEnd {
            park: moves.then(|| Xyz::new(Some(0.0), Some(0.0), height.filter(|_| post.is_some()))),
        });
        note
    }
    /// Emits one operation's `OpPath` into events and moves, applying every modal rule, tool change,
    /// trochoidal loop range (`MoveKind::Loop`) and operator stop. Checks `cancel` every [`EMIT_CHECK_EVERY`] items: a cancelled
    /// emission stops with the program half written, for the caller to drop.
    pub(super) fn emit_op(
        &mut self,
        ts: &mut ToolSt,
        path: &super::oppath::OpPath,
        tools: &super::strategy::ResolvedTools,
        cancel: &super::oppath::Cancel,
    ) -> Result<(), super::oppath::GenError> {
        use super::oppath::{Item, MoveKind};
        self.ev.reserve(path.items.len());
        self.moves.reserve(path.items.len());
        let mut loop_start: Option<usize> = None;
        let close_loop = |this: &mut Em, start: &mut Option<usize>| {
            if let Some(from) = start.take() {
                this.troch.push((from, this.ev.len()));
            }
        };
        for (i, item) in path.items.iter().enumerate() {
            cancel.check_every(i, EMIT_CHECK_EVERY)?;
            let is_loop = matches!(item, Item::Move(seg) if seg.kind == MoveKind::Loop);
            if is_loop && loop_start.is_none() {
                let floor = self.troch.last().map_or(0, |r| r.1);
                let (mut from, mut n) = (self.ev.len(), 0);
                while from > floor && n < 8 {
                    from -= 1;
                    if !self.ev[from].is_marker() {
                        n += 1;
                    }
                }
                loop_start = Some(from);
            } else if !is_loop {
                close_loop(self, &mut loop_start);
            }
            match item {
                Item::Move(seg) => {
                    self.pn = seg.pass as usize;
                    self.lap = seg.lap;
                    if seg.rapid {
                        self.rapid(seg.x(), seg.y(), seg.z());
                    } else {
                        self.feed(seg.x(), seg.y(), seg.z(), seg.feed);
                    }
                }
                Item::Arc(a) => {
                    self.pn = a.pass as usize;
                    self.lap = a.lap;
                    self.arc(a);
                }
                Item::Comment { kind, text } => self.comment(*kind, text.clone()),
                Item::Tool { role, safe_z } => {
                    self.role = ToolRole::Main;
                    if let Some((tool, dec)) = tools.get(*role) {
                        if tool.shape == "pen" {
                            select_pen(self, ts, tool, *safe_z);
                        } else {
                            let d = dec.unwrap_or_else(|| self.dec());
                            let dia_txt = num(to_fixed(tool.dia / self.ku, d));
                            let un = if self.imp { "in" } else { "mm" };
                            select_tool(self, ts, tool, *safe_z, &dia_txt, un);
                        }
                    }
                    self.role = *role;
                }
                Item::Stop { message } => {
                    self.role = ToolRole::Main;
                    if ts.spun {
                        self.spindle_off();
                    }
                    let msg = if self.manual_spindle && ts.spun {
                        format!("Stop the spindle. {message}")
                    } else {
                        message.clone()
                    };
                    self.stop(&msg);
                    // with length offsets no height of the work may be used before the first tool change has set the length
                    if !self.length_offset || ts.t.is_some() {
                        self.lift_after_stop(self.cur[2]);
                    }
                    ts.r = None;
                    self.lf = None;
                }
                Item::Dwell { seconds } => {
                    self.ev.push(Event::Dwell {
                        seconds: *seconds,
                        why: DwellWhy::Requested,
                    });
                }
            }
        }
        close_loop(self, &mut loop_start);
        self.role = ToolRole::Main;
        self.lap = false;
        Ok(())
    }
}

/// Items of an operation's path the emitter writes between two looks at the cancellation (about a millisecond of work).
const EMIT_CHECK_EVERY: usize = 8192;

pub(crate) fn zero_offsets(st: &Stock) -> (f64, f64) {
    st.work_zero_xy()
}
/// Where the job's zero is, as the stock comment says it after "; " ("XY0 = lower-left corner of stock, Z0 = top surface"), in `units`.
/// The summary says the same for a post that writes no comments.
pub(crate) fn zero_text(st: &Stock, units: Units) -> String {
    let (ku, imp) = (units.factor(), units == Units::Imperial);
    let fl = |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 });
    format!(
        "XY0 = {} of stock, Z0 = {}",
        st.xy_zero().words(),
        match st.z_zero() {
            ZZero::Top => "top surface".to_string(),
            ZZero::Height if st.zh == 0.0 => "stock bottom".to_string(),
            ZZero::Height => format!("stock bottom + {} {}", num(fl(st.zh)), units.name()),
        }
    )
}

/// Which tool is in the spindle, and the tool numbers (in order of first use).
#[derive(Default)]
/// `r` is the spindle speed that is running; `None` while the spindle is stopped (the next tool selection starts it again).
pub(super) struct ToolSt {
    pub(super) d: Option<f64>,
    pub(super) r: Option<f64>,
    pub(super) t: Option<String>,
    pub(super) ids: Vec<String>,
    pub(super) spun: bool,
}

/// Emit what it takes to start cutting with `tool`: spindle start, or a tool change when another tool was in.
pub(super) fn select_tool(
    e: &mut Em,
    st: &mut ToolSt,
    tool: &Tool,
    sz: f64,
    dia_txt: &str,
    un: &str,
) {
    if !st.ids.contains(&tool.id) {
        st.ids.push(tool.id.clone());
    }
    let tno = st.ids.iter().position(|i| *i == tool.id).unwrap_or(0) + 1;
    let rpm = tool.rpm;
    st.spun = true;
    match st.d {
        None => {
            e.tool_change(tool, tno, sz);
            e.spindle_on(rpm);
            e.spin_wait();
        }
        Some(_) if st.t.as_deref() != Some(tool.id.as_str()) => {
            e.leave_for_change(sz, st.r.is_some(), true);
            // a controller with a tool changer changes the tool itself (caps.tool_change = atc); else the program stops for the operator
            if !e.atc {
                // the name last: it may hold commas, and the summary reads up to ", then"
                let name = match super::tool_label(&tool.name).trim() {
                    "" => String::new(),
                    n => format!(": {n}"),
                };
                let what = if e.manual_spindle {
                    "Stop the spindle and change tool to"
                } else {
                    "Change tool to"
                };
                let m = format!("{what} {dia_txt} {un}{name}, then touch off Z0 and resume");
                e.stop(&m);
            }
            e.tool_change(tool, tno, sz);
            if !e.atc {
                e.lift_after_stop(sz);
            }
            e.spindle_on(rpm);
            e.spin_wait();
        }
        Some(_) if st.r != Some(rpm) => {
            e.spindle_on(rpm);
            e.spin_wait();
        }
        _ => {}
    }
    st.d = Some(tool.dia);
    st.r = Some(rpm);
    st.t = Some(tool.id.clone());
    e.lf = None;
}

/// Emit what it takes to start drawing with a pen: no spindle, ever. A tool change when another tool was in (the spindle stops first
/// if it ever ran), and a marker line the checker reads so that it does not call the moves "cutting with the spindle off".
pub(super) fn select_pen(e: &mut Em, st: &mut ToolSt, tool: &Tool, sz: f64) {
    if !st.ids.contains(&tool.id) {
        st.ids.push(tool.id.clone());
    }
    let tno = st.ids.iter().position(|i| *i == tool.id).unwrap_or(0) + 1;
    let tname = tool_label(&tool.name);
    match &st.t {
        None => e.tool_change(tool, tno, sz),
        Some(t) if *t != tool.id => {
            e.leave_for_change(sz, st.r.is_some(), st.spun);
            if !e.atc {
                // an operator who runs the spindle has to be told to stop it, unless a pause just did
                let first = if e.manual_spindle && st.r.is_some() {
                    "Stop the spindle and change"
                } else {
                    "Change"
                };
                // the paper is the stock top: with another Z zero, Z0 is where the job has it
                let place = if e.zt == 0.0 { " on the paper" } else { "" };
                e.stop(&format!(
                    "{first} tool to the pen {tname}, then touch off Z0{place} and resume"
                ));
            }
            e.tool_change(tool, tno, sz);
            if !e.atc {
                e.lift_after_stop(sz);
            }
        }
        _ => {}
    }
    e.comment(CommentKind::Info, "Pen: the spindle stays off".into());
    st.d = Some(tool.dia);
    st.r = None;
    st.t = Some(tool.id.clone());
    e.lf = None;
}
