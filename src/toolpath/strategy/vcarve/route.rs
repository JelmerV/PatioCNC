//! Endpoint-aware path routing, closed-loop entry rotation, machine-time transition
//! scoring, machining provenance, and deterministic bounded spatial search for V-carve toolpaths.
use super::medial::{Boundary, CutPath};
use super::stock::{select_transition, ObstacleChecker, StockEvidence, TransitionFailure};
use crate::model::Tool;
use crate::motion::{cap_speed, retime, Motion, Rates};
use crate::moves::Move;
use crate::toolpath::geom::{dist2, nearest_order};
use crate::toolpath::input::MotionEnv;
#[cfg(test)]
use crate::toolpath::oppath::Item;
use crate::toolpath::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use crate::toolpath::ToolGeo;
use std::collections::BTreeMap;

/// Maximum number of occupied buckets inspected in fallback search for widely separated paths.
const MAX_FALLBACK_BUCKETS: usize = 512;
/// Maximum local-search evaluation steps before stopping early (preserving complete valid schedule).
const MAX_LOCAL_SEARCH_STEPS: usize = 40_000;

/// Machining stage within a V-carve operation (private to the planner).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    #[allow(dead_code)]
    FlatRough,
    VRough(usize),
    FloorFinish,
    VFinish,
}

/// Private planner provenance per polyline segment, preserved from medial graphs
/// through depth tasks and routing into emission and Phase 4 stock-aware planning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum SegmentKind {
    /// First traversal of a required variable-depth medial engraving edge.
    RequiredEngraving,
    /// Required final finishing contour (wall perimeter, floor finish, offset fallback).
    RequiredFinish,
    /// Depth-restricted roughing cut preparing material for final finishing.
    Roughing,
    /// Re-traversal / backtrack along a previously traversed graph edge.
    RepeatedTraversal,
    /// Optional transit edge across graph connectivity (not a required cut).
    OptionalTransit,
    /// Connecting move / stay-down link between separate paths.
    #[allow(dead_code)]
    ConnectingLink,
}

/// Semantic role of a prepared V-carve polyline for depth-stage planning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PathRole {
    /// Variable-depth medial engraving trajectory (roughed only where d_f > P, finished completely).
    Medial,
    /// Capped floor perimeter contour (finished in VFinish with preserved winding).
    WallPerimeter,
    /// Interior/residual floor clearing ring (finished once in FloorFinish before VFinish).
    FloorInterior,
    /// Constant-depth offset fallback contour (nonlinear profile or unavailable medial axis).
    OffsetFallback,
}

/// Cached immutable geometric metadata for a `VPath`, computed once on construction
/// instead of repeatedly scanning polyline vertices during candidate scoring.
#[derive(Clone, Copy, Debug)]
pub(super) struct PathMeta {
    pub(super) is_closed: bool,
    pub(super) max_depth: f64,
    pub(super) length_3d: f64,
    pub(super) first: [f64; 3],
    pub(super) last: [f64; 3],
    #[allow(dead_code)]
    pub(super) bbox_lo: [f64; 2],
    #[allow(dead_code)]
    pub(super) bbox_hi: [f64; 2],
}

impl PathMeta {
    fn compute(points: &[[f64; 3]]) -> Self {
        if points.is_empty() {
            return Self {
                is_closed: false,
                max_depth: 0.0,
                length_3d: 0.0,
                first: [0.0; 3],
                last: [0.0; 3],
                bbox_lo: [0.0; 2],
                bbox_hi: [0.0; 2],
            };
        }
        let first = points[0];
        let last = *points.last().unwrap();
        let is_closed = points.len() >= 2 && first == last;
        let mut max_depth = (-first[2]).max(0.0);
        let mut length_3d = 0.0;
        let mut bbox_lo = [first[0], first[1]];
        let mut bbox_hi = [first[0], first[1]];
        for w in points.windows(2) {
            let p = w[1];
            max_depth = max_depth.max(-p[2]);
            bbox_lo[0] = bbox_lo[0].min(p[0]);
            bbox_lo[1] = bbox_lo[1].min(p[1]);
            bbox_hi[0] = bbox_hi[0].max(p[0]);
            bbox_hi[1] = bbox_hi[1].max(p[1]);
            length_3d += (p[0] - w[0][0]).hypot(p[1] - w[0][1]).hypot(p[2] - w[0][2]);
        }
        Self {
            is_closed,
            max_depth,
            length_3d,
            first,
            last,
            bbox_lo,
            bbox_hi,
        }
    }
}

/// A single V-carve polyline prepared for routing with cached metadata and provenance.
#[derive(Clone, Debug)]
pub(super) struct VPath {
    pub(super) points: CutPath,
    /// Per-segment provenance (`seg_kinds.len() == points.len().saturating_sub(1)`).
    pub(super) seg_kinds: Vec<SegmentKind>,
    pub(super) role: PathRole,
    #[allow(dead_code)]
    pub(super) stage: Stage,
    /// True for open medial trajectories that may legally be cut in either direction.
    /// False for closed contours (climb/conventional winding must be preserved).
    pub(super) reversible: bool,
    pub(super) meta: PathMeta,
}

impl VPath {
    #[cfg(test)]
    pub(super) fn new(points: CutPath, reversible: bool) -> Self {
        Self::with_role(points, PathRole::Medial, reversible)
    }

    pub(super) fn with_role(points: CutPath, role: PathRole, reversible: bool) -> Self {
        let (stage, default_kind) = match role {
            PathRole::Medial => (Stage::VFinish, SegmentKind::RequiredEngraving),
            PathRole::FloorInterior => (Stage::FloorFinish, SegmentKind::RequiredFinish),
            PathRole::WallPerimeter | PathRole::OffsetFallback => {
                (Stage::VFinish, SegmentKind::RequiredFinish)
            }
        };
        let seg_kinds = vec![default_kind; points.len().saturating_sub(1)];
        Self::with_provenance(points, seg_kinds, role, stage, reversible)
    }

    pub(super) fn with_provenance(
        points: CutPath,
        mut seg_kinds: Vec<SegmentKind>,
        role: PathRole,
        stage: Stage,
        reversible: bool,
    ) -> Self {
        let expected = points.len().saturating_sub(1);
        if seg_kinds.len() != expected {
            let fill = match stage {
                Stage::VRough(_) | Stage::FlatRough => SegmentKind::Roughing,
                Stage::FloorFinish => SegmentKind::RequiredFinish,
                Stage::VFinish => match role {
                    PathRole::Medial => SegmentKind::RequiredEngraving,
                    _ => SegmentKind::RequiredFinish,
                },
            };
            seg_kinds.resize(expected, fill);
        }
        let meta = PathMeta::compute(&points);
        Self {
            points,
            seg_kinds,
            role,
            stage,
            reversible: reversible && !meta.is_closed,
            meta,
        }
    }

    #[inline]
    pub(super) fn is_closed(&self) -> bool {
        self.meta.is_closed
    }

    #[inline]
    pub(super) fn max_depth(&self) -> f64 {
        self.meta.max_depth
    }

    #[inline]
    #[allow(dead_code)]
    pub(super) fn length_3d(&self) -> f64 {
        self.meta.length_3d
    }

    #[inline]
    pub(super) fn passes(&self, pass_depth: f64) -> usize {
        (self.meta.max_depth / pass_depth - 1e-9).ceil().max(1.0) as usize
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.points.len() * std::mem::size_of::<[f64; 3]>()
            + self.seg_kinds.len() * std::mem::size_of::<SegmentKind>()
    }
}

/// One schedulable task in a stage: primary optimized candidate plus an optional equally-safe
/// deterministic baseline alternative (e.g., validated DFS route for a medial graph component).
#[derive(Clone, Debug)]
pub(super) struct StageTask {
    pub(super) primary: VPath,
    pub(super) alt: Option<VPath>,
}

impl StageTask {
    pub(super) fn single(vp: VPath) -> Self {
        Self {
            primary: vp,
            alt: None,
        }
    }

    pub(super) fn with_baseline(primary: VPath, baseline: VPath) -> Self {
        Self {
            primary,
            alt: Some(baseline),
        }
    }

    #[inline]
    pub(super) fn path(&self, use_alt: bool) -> &VPath {
        if use_alt {
            self.alt.as_ref().unwrap_or(&self.primary)
        } else {
            &self.primary
        }
    }
}

/// Entry choice on a closed polyline (exact vertex or collinear interior point on an edge).
#[derive(Clone, Copy, Debug)]
pub(super) struct ClosedEntry {
    pub(super) edge: usize,
    pub(super) t: f64,
    pub(super) pt: [f64; 3],
}

/// Rotate a closed polyline (`pts.first() == pts.last()`) to start and end at `entry`,
/// preserving exact winding, closure, and swept 3D geometry.
pub(super) fn rotate_closed(pts: &[[f64; 3]], entry: ClosedEntry) -> CutPath {
    let n = pts.len().saturating_sub(1);
    if n < 2 {
        return pts.to_vec();
    }
    if entry.t <= 1e-5 {
        let start = entry.edge % n;
        if start == 0 {
            return pts.to_vec();
        }
        let mut out = Vec::with_capacity(pts.len());
        out.extend_from_slice(&pts[start..n]);
        out.extend_from_slice(&pts[..=start]);
        return out;
    }
    if entry.t >= 1.0 - 1e-5 {
        let start = (entry.edge + 1) % n;
        if start == 0 {
            return pts.to_vec();
        }
        let mut out = Vec::with_capacity(pts.len());
        out.extend_from_slice(&pts[start..n]);
        out.extend_from_slice(&pts[..=start]);
        return out;
    }
    let e = entry.edge % n;
    let mut out = Vec::with_capacity(pts.len() + 1);
    out.push(entry.pt);
    out.extend_from_slice(&pts[(e + 1)..n]);
    out.extend_from_slice(&pts[..=e]);
    out.push(entry.pt);
    out
}

/// Closest point on a closed polyline to `target_xy`, with deterministic tie-breaking.
pub(super) fn best_closed_entry(pts: &[[f64; 3]], target_xy: [f64; 2]) -> ClosedEntry {
    let n = pts.len().saturating_sub(1);
    let mut best = ClosedEntry {
        edge: 0,
        t: 0.0,
        pt: pts[0],
    };
    let mut best_d2 = dist2([pts[0][0], pts[0][1]], target_xy);
    // Prefer exact vertices unless an interior projection is strictly closer by > 0.05 mm.
    for (i, pt) in pts.iter().enumerate().take(n).skip(1) {
        let d2 = dist2([pt[0], pt[1]], target_xy);
        if d2 < best_d2 - 1e-12 {
            best_d2 = d2;
            best = ClosedEntry {
                edge: i,
                t: 0.0,
                pt: *pt,
            };
        }
    }
    let best_v_dist = best_d2.sqrt();
    let mut best_edge = best;
    let mut best_edge_d2 = best_d2;
    for i in 0..n {
        let a = pts[i];
        let b = pts[i + 1];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        if l2 <= 1e-12 {
            continue;
        }
        let t = (((target_xy[0] - a[0]) * dx + (target_xy[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
        if t <= 1e-4 || t >= 1.0 - 1e-4 {
            continue;
        }
        let q = [a[0] + dx * t, a[1] + dy * t, a[2] + (b[2] - a[2]) * t];
        let d2 = dist2([q[0], q[1]], target_xy);
        if d2 < best_edge_d2 - 1e-12 {
            best_edge_d2 = d2;
            best_edge = ClosedEntry { edge: i, t, pt: q };
        }
    }
    if best_edge_d2.sqrt() + 0.05 < best_v_dist {
        best_edge
    } else {
        best
    }
}

/// Optimal entry on a closed polyline minimizing combined transition distance from `prev_xy`
/// and to `next_xy`, while also favoring stay-down link proximity to `prev_xy`.
fn best_closed_entry_between(
    pts: &[[f64; 3]],
    prev_xy: [f64; 2],
    next_xy: Option<[f64; 2]>,
    link_step: f64,
) -> ClosedEntry {
    let Some(next) = next_xy else {
        return best_closed_entry(pts, prev_xy);
    };
    let n = pts.len().saturating_sub(1);
    let score = |p: [f64; 3]| -> f64 {
        let d_in = dist2(prev_xy, [p[0], p[1]]).sqrt();
        let d_out = dist2([p[0], p[1]], next).sqrt();
        // A stay-down link saves a full retract+approach+plunge cycle (equivalent to ~25 mm rapid).
        let link_bonus = if d_in <= link_step { -25.0 } else { 0.0 };
        d_in + d_out + link_bonus
    };
    let mut best = ClosedEntry {
        edge: 0,
        t: 0.0,
        pt: pts[0],
    };
    let mut best_score = score(pts[0]);
    for (i, pt) in pts.iter().enumerate().take(n).skip(1) {
        let s = score(*pt);
        if s < best_score - 1e-9 {
            best_score = s;
            best = ClosedEntry {
                edge: i,
                t: 0.0,
                pt: *pt,
            };
        }
    }
    // Also evaluate direct projections of prev, next, and midpoint onto edges.
    for target in [
        prev_xy,
        next,
        [(prev_xy[0] + next[0]) * 0.5, (prev_xy[1] + next[1]) * 0.5],
    ] {
        let cand = best_closed_entry(pts, target);
        let s = score(cand.pt);
        if s < best_score - 0.05 {
            best_score = s;
            best = cand;
        }
    }
    best
}

/// Machine-motion cost model backed by the exact `motion` physics (`cap_speed`, `Motion`, `retime`).
#[derive(Clone, Copy)]
pub(super) struct MotionCost {
    rapid: f64,
    tsc: f64,
    rates: Rates,
    motion: Option<Motion>,
    feed: f64,
    plunge: f64,
    z0: f64,
    sz: f64,
    pass_depth: f64,
}

impl MotionCost {
    pub(super) fn new(machine: &MotionEnv, tool: &Tool, z0: f64, sz: f64, pass_depth: f64) -> Self {
        Self {
            rapid: machine.rapid.max(1.0),
            tsc: machine.tsc,
            rates: machine.rates(),
            motion: machine.motion(),
            feed: tool.feed.max(1e-6),
            plunge: tool.plunge.max(1e-6),
            z0,
            sz,
            pass_depth: pass_depth.max(1e-6),
        }
    }

    /// Time in minutes for one isolated rest-to-rest move from `a` to `b`.
    pub(super) fn single_move_min(&self, a: [f64; 3], b: [f64; 3], rapid: bool, feed: f64) -> f64 {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let dz = b[2] - a[2];
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        if len <= 1e-9 {
            return 0.0;
        }
        let asked = if rapid { self.rapid } else { feed };
        let speed = cap_speed(&self.rates, asked, a, b).max(1e-6);
        if let Some(m) = self.motion {
            let u = [dx / len, dy / len, dz / len];
            let acc = m.along(u).max(1e-6);
            let vmax = speed / 60.0;
            let peak = vmax.min((acc * len).sqrt());
            let ramp_len = peak * peak / acc;
            let cruise = (len - ramp_len).max(0.0);
            let secs = 2.0 * peak / acc + if peak > 0.0 { cruise / peak } else { 0.0 };
            secs / 60.0 * self.tsc
        } else {
            len / speed * self.tsc
        }
    }

    /// Exact transition time (minutes) from `cur` to the start of the next path using
    /// the current validated stay-down link rule or full safe-Z retract/rapid/approach/plunge.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn transition_min(
        &self,
        cur: [f64; 3],
        entry_xy: [f64; 2],
        first_entry_z: f64,
        allow_link: bool,
        link_step_sq: f64,
        boundary: &Boundary,
        geo: &ToolGeo,
    ) -> f64 {
        let here = [cur[0], cur[1]];
        let mut pos = cur;
        let mut t = 0.0;
        if here != entry_xy {
            // Never link horizontally deeper than one pass_depth below stock surface without
            // a stock clearance proof, guaranteeing stepdown safety across adjacent paths.
            let link_z = pos[2].max(first_entry_z).max(self.z0 - self.pass_depth);
            let radius = geo.r_at(self.z0 - link_z);
            if allow_link
                && link_z < self.z0
                && dist2(here, entry_xy) <= link_step_sq
                && boundary.permits_flat(here, entry_xy, radius)
            {
                if pos[2] < link_z {
                    let next = [pos[0], pos[1], link_z];
                    t += self.single_move_min(pos, next, false, self.plunge);
                    pos = next;
                }
                let next = [entry_xy[0], entry_xy[1], pos[2]];
                t += self.single_move_min(pos, next, false, self.feed);
                pos = next;
            } else {
                let up = [pos[0], pos[1], self.sz];
                t += self.single_move_min(pos, up, true, 0.0);
                let over = [entry_xy[0], entry_xy[1], self.sz];
                t += self.single_move_min(up, over, true, 0.0);
                pos = over;
            }
        }
        if pos[2] > self.z0 + 0.5 {
            let near = [pos[0], pos[1], self.z0 + 0.5];
            t += self.single_move_min(pos, near, true, 0.0);
            pos = near;
        }
        if pos[2] != first_entry_z {
            let down = [pos[0], pos[1], first_entry_z];
            t += self.single_move_min(pos, down, false, self.plunge);
        }
        t
    }

    /// Time in minutes for one isolated rest-to-rest move from `a` to `b`.
    #[inline]
    pub(super) fn move_min(&self, a: [f64; 3], b: [f64; 3], rapid: bool, feed: f64) -> f64 {
        self.single_move_min(a, b, rapid, feed)
    }

    /// Time in minutes to approach (if above `z0 + 0.5`) and plunge vertically from `pos` to `target_z`.
    pub(super) fn plunge_from_min(&self, mut pos: [f64; 3], target_z: f64) -> f64 {
        let mut t = 0.0;
        if pos[2] > self.z0 + 0.5 {
            let near = [pos[0], pos[1], self.z0 + 0.5];
            t += self.single_move_min(pos, near, true, 0.0);
            pos = near;
        }
        if (pos[2] - target_z).abs() > 1e-9 {
            let down = [pos[0], pos[1], target_z];
            t += self.single_move_min(pos, down, false, self.plunge);
        }
        t
    }

    /// Retract time from an exit position back up to `sz`.
    #[inline]
    pub(super) fn retract_min(&self, exit: [f64; 3]) -> f64 {
        self.single_move_min(exit, [exit[0], exit[1], self.sz], true, 0.0)
    }
}

/// Shared plunge-capped 3D feed calculation used everywhere V-carve emits variable-depth moves.
#[inline]
pub(super) fn cut_feed(cur: [f64; 3], to: [f64; 3], tool: &Tool) -> f64 {
    let dz = cur[2] - to[2];
    if dz > 0.0 {
        let len = (to[0] - cur[0]).hypot(to[1] - cur[1]).hypot(dz);
        tool.feed.min(tool.plunge * len / dz)
    } else {
        tool.feed
    }
}

/// Unified motion sink shared between materializing `PathBuilder` items and streaming time
/// evaluation so motion physics is never duplicated and two full `PathBuilder`s are never
/// retained simultaneously.
pub(super) trait MoveSink {
    fn cur(&self) -> [f64; 3];
    fn set_pass(&mut self, pn: u32);
    fn rapid(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>, kind: MoveKind);
    fn feed(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>, fd: f64, kind: MoveKind);
}

struct PathBuilderSink<'a>(&'a mut PathBuilder);

impl MoveSink for PathBuilderSink<'_> {
    #[inline]
    fn cur(&self) -> [f64; 3] {
        self.0.cur
    }
    #[inline]
    fn set_pass(&mut self, pn: u32) {
        self.0.pn = pn;
    }
    #[inline]
    fn rapid(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>, kind: MoveKind) {
        self.0.rapid(x, y, z, kind);
    }
    #[inline]
    fn feed(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>, fd: f64, kind: MoveKind) {
        self.0.feed(x, y, z, fd, kind);
    }
}

/// Streaming machine-time evaluator using the exact same `cap_speed` + `motion::retime`
/// physics as `Em::emit_op`. Allocates zero `Move`s when `machine.motion()` is `None`.
struct TimeEvalSink {
    cur: [f64; 3],
    rapid_rate: f64,
    rates: Rates,
    motion: Option<Motion>,
    tsc: f64,
    plain_time: f64,
    moves: Vec<Move>,
}

impl TimeEvalSink {
    fn new(start: [f64; 3], machine: &MotionEnv) -> Self {
        Self {
            cur: start,
            rapid_rate: machine.rapid.max(1.0),
            rates: machine.rates(),
            motion: machine.motion(),
            tsc: machine.tsc,
            plain_time: 0.0,
            moves: Vec::new(),
        }
    }

    fn record(&mut self, to: [f64; 3], rapid: bool, feed_asked: f64) {
        let len = (to[0] - self.cur[0])
            .hypot(to[1] - self.cur[1])
            .hypot(to[2] - self.cur[2]);
        if len > 1e-12 {
            let asked = if rapid {
                self.rapid_rate
            } else {
                feed_asked.max(1e-6)
            };
            let feed = cap_speed(&self.rates, asked, self.cur, to);
            let dt = len / feed * self.tsc;
            self.plain_time += dt;
            if self.motion.is_some() {
                self.moves.push(Move {
                    from: self.cur,
                    to,
                    cut: !rapid,
                    dt,
                    feed,
                    stop: false,
                    pass: 0,
                    op: 0,
                    alt: false,
                    det: false,
                    lap: false,
                });
            }
        }
        self.cur = to;
    }

    fn finish(mut self) -> f64 {
        if let Some(m) = self.motion {
            retime(&mut self.moves, &m, self.tsc)
        } else {
            self.plain_time
        }
    }
}

impl MoveSink for TimeEvalSink {
    #[inline]
    fn cur(&self) -> [f64; 3] {
        self.cur
    }
    #[inline]
    fn set_pass(&mut self, _pn: u32) {}
    #[inline]
    fn rapid(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>, _kind: MoveKind) {
        let to = [
            x.unwrap_or(self.cur[0]),
            y.unwrap_or(self.cur[1]),
            z.unwrap_or(self.cur[2]),
        ];
        self.record(to, true, 0.0);
    }
    #[inline]
    fn feed(&mut self, x: Option<f64>, y: Option<f64>, z: Option<f64>, fd: f64, _kind: MoveKind) {
        let to = [
            x.unwrap_or(self.cur[0]),
            y.unwrap_or(self.cur[1]),
            z.unwrap_or(self.cur[2]),
        ];
        self.record(to, false, fd);
    }
}

/// Evaluates the complete machine time (minutes) of an `OpPath` item slice using the exact
/// same `cap_speed` and `motion::retime` physics as `Em` + `toolpath::generate`.
#[cfg(test)]
pub(super) fn estimate_items_time(items: &[Item], start: [f64; 3], machine: &MotionEnv) -> f64 {
    let rapid = machine.rapid.max(1.0);
    let rates = machine.rates();
    let tsc = machine.tsc;
    let mut cur = start;
    let mut moves = Vec::with_capacity(items.len());
    let mut halted = false;
    let mut plain_time = 0.0;
    for item in items {
        match item {
            Item::Move(seg) => {
                let to = [
                    seg.x().unwrap_or(cur[0]),
                    seg.y().unwrap_or(cur[1]),
                    seg.z().unwrap_or(cur[2]),
                ];
                let len = ((to[0] - cur[0]).powi(2)
                    + (to[1] - cur[1]).powi(2)
                    + (to[2] - cur[2]).powi(2))
                .sqrt();
                if len > 1e-12 {
                    let asked = if seg.rapid { rapid } else { seg.feed.max(1e-6) };
                    let feed = cap_speed(&rates, asked, cur, to);
                    let dt = len / feed * tsc;
                    plain_time += dt;
                    moves.push(Move {
                        from: cur,
                        to,
                        cut: !seg.rapid,
                        dt,
                        feed,
                        stop: halted,
                        pass: seg.pass as usize,
                        op: 0,
                        alt: false,
                        det: false,
                        lap: seg.lap,
                    });
                    halted = false;
                }
                cur = to;
            }
            Item::Tool { .. } | Item::Stop { .. } | Item::Dwell { .. } => {
                halted = true;
            }
            // a V-carve plans no arcs
            Item::Comment { .. } | Item::Arc(_) => {}
        }
    }
    if let Some(m) = machine.motion() {
        retime(&mut moves, &m, tsc)
    } else {
        plain_time
    }
}

/// Exact internal cutting time (minutes) for a single-pass polyline in the given orientation,
/// using the exact `TimeEvalSink` (`cap_speed` + `motion::retime`) physics.
fn estimate_polyline_cut_min(
    pts: &[[f64; 3]],
    rev: bool,
    tool: &Tool,
    machine: &MotionEnv,
    z0: f64,
) -> f64 {
    if pts.len() < 2 {
        return 0.0;
    }
    let at = |i: usize| pts[if rev { pts.len() - 1 - i } else { i }];
    let p0 = at(0);
    let mut sink = TimeEvalSink::new([p0[0], p0[1], z0 + p0[2]], machine);
    for i in 1..pts.len() {
        let [px, py, pz] = at(i);
        let to = [px, py, z0 + pz];
        let fd = cut_feed(sink.cur(), to, tool);
        sink.feed(Some(px), Some(py), Some(to[2]), fd, MoveKind::Cut);
    }
    sink.finish()
}

/// A scheduled visit to one `StageTask` with its chosen candidate (`use_alt`), orientation,
/// or closed-loop entry.
#[derive(Clone, Copy, Debug)]
struct ScheduledPath {
    index: usize,
    use_alt: bool,
    reversed: bool,
    closed_entry: Option<ClosedEntry>,
}

/// Compute actual entry and exit 3D stock coordinates (and first-pass entry Z) for a `VPath`
/// under multi-pass alternating traversal (accounting for even/odd pass parity).
/// Uses O(1) cached `PathMeta` rather than rescanning points.
pub(super) fn path_endpoints(
    vp: &VPath,
    reversed: bool,
    closed_entry: Option<ClosedEntry>,
    z0: f64,
    pass_depth: f64,
) -> ([f64; 3], f64, [f64; 3]) {
    let depth = vp.meta.max_depth;
    let passes = vp.passes(pass_depth);
    let first_limit = -depth / passes as f64;
    if vp.meta.is_closed {
        let p = closed_entry.map_or(vp.meta.first, |e| e.pt);
        let entry_z = z0 + p[2].max(first_limit);
        let exit_z = z0 + p[2];
        ([p[0], p[1], entry_z], entry_z, [p[0], p[1], exit_z])
    } else {
        let first = if reversed {
            vp.meta.last
        } else {
            vp.meta.first
        };
        let other = if reversed {
            vp.meta.first
        } else {
            vp.meta.last
        };
        let entry_z = z0 + first[2].max(first_limit);
        // Pass 1: first -> other. Pass 2: other -> first. Odd passes exit at `other`, even at `first`.
        let exit_pt = if passes % 2 == 1 { other } else { first };
        let exit_z = z0 + exit_pt[2];
        (
            [first[0], first[1], entry_z],
            entry_z,
            [exit_pt[0], exit_pt[1], exit_z],
        )
    }
}

/// Why emitting one candidate schedule stopped.
#[derive(Debug)]
pub(super) enum RouteError {
    Gen(GenError),
    /// No legal transition exists somewhere in the schedule (see [`TransitionFailure`]).
    NoTransition(TransitionFailure),
}

impl From<GenError> for RouteError {
    fn from(e: GenError) -> Self {
        RouteError::Gen(e)
    }
}

impl RouteError {
    /// The structured transition failure becomes the operation's error.
    pub(super) fn into_gen(self) -> GenError {
        match self {
            RouteError::Gen(e) => e,
            RouteError::NoTransition(f) => GenError::Failed(f.to_string()),
        }
    }
}

/// Emit a scheduled list of multi-pass `StageTask`s stepping each path down locally in place,
/// using stock-aware transition selection and omitting upper roughing passes that are 100%
/// proven cleared by prior committed sweeps (while ALWAYS executing the final pass at target depth).
#[allow(clippy::too_many_arguments)]
fn emit_scheduled_multipass_into<S: MoveSink>(
    sink: &mut S,
    tasks: &[StageTask],
    schedule: &[ScheduledPath],
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    cost: &MotionCost,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    link_step: f64,
    pass_counter: &mut u32,
    allow_link_first: bool,
    obs: &ObstacleChecker<'_>,
    stock: &mut StockEvidence,
    cancel: &Cancel,
) -> Result<(), RouteError> {
    let link_step_sq = link_step * link_step;
    let mut scratch = Vec::with_capacity(64);
    for (idx, item) in schedule.iter().enumerate() {
        if idx.is_multiple_of(128) && cancel.is_cancelled() {
            return Err(GenError::Cancelled.into());
        }
        let vp = tasks[item.index].path(item.use_alt);
        let rotated;
        let points: &[[f64; 3]] = if let Some(ce) = item.closed_entry {
            rotated = rotate_closed(&vp.points, ce);
            &rotated
        } else {
            &vp.points
        };
        let is_closed = vp.meta.is_closed;
        let depth = vp.meta.max_depth;
        let passes = vp.passes(pass_depth);
        // Determine first non-cleared pass (upper roughing passes 1..passes may be skipped ONLY
        // if 100% proven cleared by prior sweeps; final pass `passes` is ALWAYS executed).
        let mut first_pass = 1usize;
        if stock.has_sweeps() && passes > 1 {
            while first_pass < passes {
                let limit = -depth * first_pass as f64 / passes as f64;
                if stock.is_path_cleared(points, limit, geo, obs, cancel)? {
                    first_pass += 1;
                } else {
                    break;
                }
            }
        }
        let first_pass_rev = if is_closed {
            false
        } else {
            item.reversed ^ first_pass.is_multiple_of(2)
        };
        let start_pt = if first_pass_rev {
            *points.last().unwrap()
        } else {
            points[0]
        };
        let [x, y, start_z] = start_pt;
        let first_limit = -depth * first_pass as f64 / passes as f64;
        let first_z = z0 + start_z.max(first_limit);
        *pass_counter += 1;
        sink.set_pass(*pass_counter);
        let cur = sink.cur();
        let here = [cur[0], cur[1]];
        let entry = [x, y];
        if here != entry {
            let trans = select_transition(
                cur,
                [x, y, first_z],
                idx > 0 || allow_link_first,
                link_step_sq,
                z0,
                sz,
                pass_depth,
                boundary,
                geo,
                tool,
                cost,
                obs,
                stock,
                true,
                &mut scratch,
            )
            .map_err(RouteError::NoTransition)?;
            trans.emit(sink);
        }
        if sink.cur()[2] > z0 + 0.5 {
            sink.rapid(None, None, Some(z0 + 0.5), MoveKind::Approach);
        }
        for pass in first_pass..=passes {
            if pass.is_multiple_of(32) && cancel.is_cancelled() {
                return Err(GenError::Cancelled.into());
            }
            let limit = -depth * pass as f64 / passes as f64;
            let pass_rev = if is_closed {
                false
            } else {
                item.reversed ^ pass.is_multiple_of(2)
            };
            let at = |i| points[if pass_rev { points.len() - 1 - i } else { i }];
            let entry_z = z0 + at(0)[2].max(limit);
            if sink.cur()[2] > entry_z {
                let mut z_top = sink.cur()[2].min(z0);
                while z_top - entry_z > pass_depth + 1e-6 {
                    let next_z = (z_top - pass_depth).max(entry_z);
                    let prev = sink.cur();
                    sink.feed(None, None, Some(next_z), tool.plunge, MoveKind::Plunge);
                    stock.record_v_move(prev, sink.cur(), z0, geo);
                    z_top = next_z;
                }
                if sink.cur()[2] != entry_z {
                    let prev = sink.cur();
                    sink.feed(None, None, Some(entry_z), tool.plunge, MoveKind::Plunge);
                    stock.record_v_move(prev, sink.cur(), z0, geo);
                }
            } else if sink.cur()[2] < entry_z {
                sink.feed(None, None, Some(entry_z), tool.plunge, MoveKind::Plunge);
            }
            for i in 1..points.len() {
                if i.is_multiple_of(1024) && cancel.is_cancelled() {
                    return Err(GenError::Cancelled.into());
                }
                let [px, py, pz] = at(i);
                let z = z0 + pz.max(limit);
                let prev = sink.cur();
                let fd = cut_feed(prev, [px, py, z], tool);
                sink.feed(Some(px), Some(py), Some(z), fd, MoveKind::Cut);
                stock.record_v_move(prev, sink.cur(), z0, geo);
            }
        }
    }
    Ok(())
}

/// Deterministic 2D spatial grid indexing candidate entry points of paths for genuinely bounded
/// neighbor lookup when `N` is large (including dense clusters, concentric contours, widely
/// separated clusters, and `N > 2,000`).
struct SpatialGrid {
    cell: f64,
    buckets: BTreeMap<(i32, i32), Vec<usize>>,
    min_cell: (i32, i32),
    max_cell: (i32, i32),
    /// Generation-stamped O(1) deduplication table (replaces O(k^2) `out.contains`).
    seen: Vec<u32>,
    stamp: u32,
}

impl SpatialGrid {
    fn build(tasks: &[StageTask], cancel: &Cancel) -> Result<Self, GenError> {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for (idx, task) in tasks.iter().enumerate() {
            if idx.is_multiple_of(1024) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let m = task.primary.meta;
            lo[0] = lo[0].min(m.first[0]).min(m.last[0]);
            lo[1] = lo[1].min(m.first[1]).min(m.last[1]);
            hi[0] = hi[0].max(m.first[0]).max(m.last[0]);
            hi[1] = hi[1].max(m.first[1]).max(m.last[1]);
        }
        let area = ((hi[0] - lo[0]).max(1.0) * (hi[1] - lo[1]).max(1.0)).max(1.0);
        let cell = (area / (tasks.len() as f64).max(1.0))
            .sqrt()
            .clamp(2.0, 50.0);
        let key_of = |p: [f64; 2]| {
            (
                (p[0] / cell)
                    .floor()
                    .clamp(i32::MIN as f64 / 4.0, i32::MAX as f64 / 4.0) as i32,
                (p[1] / cell)
                    .floor()
                    .clamp(i32::MIN as f64 / 4.0, i32::MAX as f64 / 4.0) as i32,
            )
        };
        let mut buckets: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
        let mut min_cell = (i32::MAX, i32::MAX);
        let mut max_cell = (i32::MIN, i32::MIN);
        let mut insert = |c: (i32, i32), idx: usize| {
            min_cell.0 = min_cell.0.min(c.0);
            min_cell.1 = min_cell.1.min(c.1);
            max_cell.0 = max_cell.0.max(c.0);
            max_cell.1 = max_cell.1.max(c.1);
            let list = buckets.entry(c).or_default();
            if list.last() != Some(&idx) {
                list.push(idx);
            }
        };
        for (idx, task) in tasks.iter().enumerate() {
            if idx.is_multiple_of(1024) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let vp = &task.primary;
            let c0 = key_of([vp.meta.first[0], vp.meta.first[1]]);
            insert(c0, idx);
            let c1 = key_of([vp.meta.last[0], vp.meta.last[1]]);
            if c1 != c0 {
                insert(c1, idx);
            }
            if vp.meta.is_closed && vp.points.len() > 3 {
                let mid = vp.points[vp.points.len() / 2];
                let cm = key_of([mid[0], mid[1]]);
                if cm != c0 && cm != c1 {
                    insert(cm, idx);
                }
            }
            if let Some(alt) = &task.alt {
                let ca = key_of([alt.meta.first[0], alt.meta.first[1]]);
                insert(ca, idx);
                let cb = key_of([alt.meta.last[0], alt.meta.last[1]]);
                if cb != ca {
                    insert(cb, idx);
                }
            }
        }
        Ok(Self {
            cell,
            buckets,
            min_cell,
            max_cell,
            seen: vec![0; tasks.len()],
            stamp: 0,
        })
    }

    fn next_stamp(&mut self) -> u32 {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.seen.fill(0);
            self.stamp = 1;
        }
        self.stamp
    }

    /// Collect unvisited, unseen candidates from one bucket up to the hard cap `target`.
    /// Lazily compacts dense buckets in amortized O(1) while preserving deterministic index order.
    fn drain_bucket(
        &mut self,
        key: (i32, i32),
        visited: &[bool],
        stamp: u32,
        target: usize,
        out: &mut Vec<usize>,
    ) -> bool {
        let Some(ids) = self.buckets.get_mut(&key) else {
            return false;
        };
        let mut skipped_visited = 0usize;
        for &id in ids.iter() {
            if visited[id] {
                skipped_visited += 1;
                continue;
            }
            if self.seen[id] != stamp {
                self.seen[id] = stamp;
                out.push(id);
                if out.len() >= target {
                    break;
                }
            }
        }
        if skipped_visited > target.saturating_mul(2) {
            ids.retain(|&id| !visited[id]);
            if ids.is_empty() {
                self.buckets.remove(&key);
            }
        }
        out.len() >= target
    }

    /// Deterministically collect at most `target` unvisited candidate indices around `xy`
    /// with O(1) deduplication and genuinely bounded work even in dense single-bucket clusters.
    fn query_unvisited(
        &mut self,
        xy: [f64; 2],
        visited: &[bool],
        target: usize,
        out: &mut Vec<usize>,
        cancel: &Cancel,
    ) -> Result<(), GenError> {
        out.clear();
        if target == 0 || self.buckets.is_empty() {
            return Ok(());
        }
        let stamp = self.next_stamp();
        let cx = (xy[0] / self.cell)
            .floor()
            .clamp(i32::MIN as f64 / 4.0, i32::MAX as f64 / 4.0) as i32;
        let cy = (xy[1] / self.cell)
            .floor()
            .clamp(i32::MIN as f64 / 4.0, i32::MAX as f64 / 4.0) as i32;
        let max_r = (cx.saturating_sub(self.min_cell.0))
            .saturating_abs()
            .max((self.max_cell.0.saturating_sub(cx)).saturating_abs())
            .max((cy.saturating_sub(self.min_cell.1)).saturating_abs())
            .max((self.max_cell.1.saturating_sub(cy)).saturating_abs())
            .min(64);
        'rings: for r in 0..=max_r {
            if r % 16 == 0 && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            if r == 0 {
                if self.drain_bucket((cx, cy), visited, stamp, target, out) {
                    break 'rings;
                }
            } else if r == 1 {
                // Visit the 8 immediate neighbor cells in ascending distance from `xy` so a
                // full bucket on the far side never hides an adjacent path 0.1 mm across a cell edge.
                let mut ring1 = [
                    (cx - 1, cy - 1),
                    (cx, cy - 1),
                    (cx + 1, cy - 1),
                    (cx - 1, cy),
                    (cx + 1, cy),
                    (cx - 1, cy + 1),
                    (cx, cy + 1),
                    (cx + 1, cy + 1),
                ];
                let cell = self.cell;
                ring1.sort_by(|&a, &b| {
                    let cell_d2 = |(gx, gy): (i32, i32)| {
                        let x0 = gx as f64 * cell;
                        let y0 = gy as f64 * cell;
                        let dx = (x0 - xy[0]).max(xy[0] - (x0 + cell)).max(0.0);
                        let dy = (y0 - xy[1]).max(xy[1] - (y0 + cell)).max(0.0);
                        dx * dx + dy * dy
                    };
                    cell_d2(a).total_cmp(&cell_d2(b)).then_with(|| a.cmp(&b))
                });
                for key in ring1 {
                    if self.drain_bucket(key, visited, stamp, target, out) {
                        break 'rings;
                    }
                }
            } else {
                for dx in -r..=r {
                    for key in [(cx + dx, cy - r), (cx + dx, cy + r)] {
                        if self.drain_bucket(key, visited, stamp, target, out) {
                            break 'rings;
                        }
                    }
                }
                for dy in (-r + 1)..=(r - 1) {
                    for key in [(cx - r, cy + dy), (cx + r, cy + dy)] {
                        if self.drain_bucket(key, visited, stamp, target, out) {
                            break 'rings;
                        }
                    }
                }
            }
        }
        // Widely separated clusters beyond the 64-cell ring horizon: inspect a bounded number
        // of occupied buckets to jump to the nearest non-empty cluster instead of an arbitrary id.
        if out.is_empty() {
            let mut best_key: Option<(i64, (i32, i32))> = None;
            let mut empty_keys = Vec::new();
            for (scanned, (&key, ids)) in self.buckets.iter().enumerate() {
                if scanned >= MAX_FALLBACK_BUCKETS {
                    break;
                }
                if scanned.is_multiple_of(128) && cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                if !ids.iter().any(|&id| !visited[id]) {
                    empty_keys.push(key);
                    continue;
                }
                let dx = i64::from(key.0) - i64::from(cx);
                let dy = i64::from(key.1) - i64::from(cy);
                let d2 = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
                if best_key.is_none_or(|(bd, bk)| d2 < bd || (d2 == bd && key < bk)) {
                    best_key = Some((d2, key));
                }
            }
            for k in empty_keys {
                self.buckets.remove(&k);
            }
            if let Some((_, key)) = best_key {
                self.drain_bucket(key, visited, stamp, target, out);
            }
        }
        debug_assert!(out.len() <= target);
        out.sort_unstable();
        Ok(())
    }
}

/// Cached per-task excess complete-execution times (`internal_cut + exit_retract` relative to
/// the fastest variant/orientation of that same task) so greedy & local search compare complete
/// entry + cut + exit costs accurately without biasing greedy ordering toward shallower or
/// shorter far-away tasks.
struct TaskCutCosts {
    /// Excess `(internal_cut + exit_retract)` time (minutes >= 0.0) for `(primary_fwd, primary_rev)`.
    primary_excess: Vec<[f64; 2]>,
    /// Optional excess `(internal_cut + exit_retract)` time (minutes >= 0.0) for `(alt_fwd, alt_rev)`.
    alt_excess: Vec<Option<[f64; 2]>>,
}

impl TaskCutCosts {
    fn compute(
        tasks: &[StageTask],
        single_pass: bool,
        cost: &MotionCost,
        tool: &Tool,
        machine: &MotionEnv,
        z0: f64,
        cancel: &Cancel,
    ) -> Result<Self, GenError> {
        let n = tasks.len();
        let mut primary_excess = vec![[0.0; 2]; n];
        let mut alt_excess = vec![None; n];
        if !single_pass {
            return Ok(Self {
                primary_excess,
                alt_excess,
            });
        }
        let exit_ret = |vp: &VPath, rev: bool| -> f64 {
            let ex = if vp.meta.is_closed || rev {
                vp.meta.first
            } else {
                vp.meta.last
            };
            cost.retract_min([ex[0], ex[1], z0 + ex[2]])
        };
        for (i, task) in tasks.iter().enumerate() {
            if i.is_multiple_of(256) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            if let Some(alt) = &task.alt {
                let pf = estimate_polyline_cut_min(&task.primary.points, false, tool, machine, z0)
                    + exit_ret(&task.primary, false);
                let pr = if task.primary.reversible {
                    estimate_polyline_cut_min(&task.primary.points, true, tool, machine, z0)
                        + exit_ret(&task.primary, true)
                } else {
                    pf
                };
                let af = estimate_polyline_cut_min(&alt.points, false, tool, machine, z0)
                    + exit_ret(alt, false);
                let ar = if alt.reversible {
                    estimate_polyline_cut_min(&alt.points, true, tool, machine, z0)
                        + exit_ret(alt, true)
                } else {
                    af
                };
                let base = pf.min(pr).min(af).min(ar);
                primary_excess[i] = [(pf - base).max(0.0), (pr - base).max(0.0)];
                alt_excess[i] = Some([(af - base).max(0.0), (ar - base).max(0.0)]);
            } else if task.primary.reversible
                && (task.primary.meta.first[2] - task.primary.meta.last[2]).abs() > 1e-6
            {
                let pf = estimate_polyline_cut_min(&task.primary.points, false, tool, machine, z0)
                    + exit_ret(&task.primary, false);
                let pr = estimate_polyline_cut_min(&task.primary.points, true, tool, machine, z0)
                    + exit_ret(&task.primary, true);
                let base = pf.min(pr);
                primary_excess[i] = [(pf - base).max(0.0), (pr - base).max(0.0)];
            }
        }
        Ok(Self {
            primary_excess,
            alt_excess,
        })
    }

    #[inline]
    fn excess(&self, index: usize, use_alt: bool, rev: bool) -> f64 {
        let dir = usize::from(rev);
        if use_alt {
            self.alt_excess[index].map_or(self.primary_excess[index][dir], |a| a[dir])
        } else {
            self.primary_excess[index][dir]
        }
    }
}

/// Endpoint-aware greedy + bounded local improvement scheduler for `StageTask`s.
#[allow(clippy::too_many_arguments)]
fn build_optimized_schedule(
    tasks: &[StageTask],
    start: [f64; 3],
    cost: &MotionCost,
    cut_costs: &TaskCutCosts,
    boundary: &Boundary,
    geo: &ToolGeo,
    z0: f64,
    pass_depth: f64,
    link_step: f64,
    allow_link_first: bool,
    cancel: &Cancel,
) -> Result<Vec<ScheduledPath>, GenError> {
    let n = tasks.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let link_step_sq = link_step * link_step;
    let use_grid = n > 512;
    let mut grid = if use_grid {
        Some(SpatialGrid::build(tasks, cancel)?)
    } else {
        None
    };
    let mut visited = vec![false; n];
    let mut schedule = Vec::with_capacity(n);
    let mut cur = start;
    let mut cands = Vec::with_capacity(64);
    let mut first_unvisited = 0usize;

    for step in 0..n {
        if step.is_multiple_of(64) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        while first_unvisited < n && visited[first_unvisited] {
            first_unvisited += 1;
        }
        let allow_link = step > 0 || allow_link_first;
        let candidates: &[usize] = if let Some(ref mut g) = grid {
            if n - step <= 128 {
                cands.clear();
                for (i, &v) in visited.iter().enumerate().skip(first_unvisited) {
                    if !v {
                        cands.push(i);
                    }
                }
            } else {
                g.query_unvisited([cur[0], cur[1]], &visited, 48, &mut cands, cancel)?;
                if cands.is_empty() {
                    cands.push(first_unvisited);
                }
            }
            &cands
        } else {
            cands.clear();
            for (i, &v) in visited.iter().enumerate().skip(first_unvisited) {
                if !v {
                    cands.push(i);
                }
            }
            &cands
        };

        let mut best: Option<(f64, ScheduledPath, [f64; 3])> = None;
        for &i in candidates {
            let task = &tasks[i];
            let variants: &[bool] = if task.alt.is_some() {
                &[false, true]
            } else {
                &[false]
            };
            for &use_alt in variants {
                let vp = task.path(use_alt);
                if vp.is_closed() {
                    let ce = best_closed_entry(&vp.points, [cur[0], cur[1]]);
                    let (entry, first_z, exit) =
                        path_endpoints(vp, false, Some(ce), z0, pass_depth);
                    let t = cost.transition_min(
                        cur,
                        [entry[0], entry[1]],
                        first_z,
                        allow_link,
                        link_step_sq,
                        boundary,
                        geo,
                    ) + cut_costs.excess(i, use_alt, false);
                    let better = match best {
                        None => true,
                        Some((bt, bp, _)) => {
                            t < bt - 1e-12
                                || ((t - bt).abs() <= 1e-12
                                    && (i, use_alt) < (bp.index, bp.use_alt))
                        }
                    };
                    if better {
                        best = Some((
                            t,
                            ScheduledPath {
                                index: i,
                                use_alt,
                                reversed: false,
                                closed_entry: Some(ce),
                            },
                            exit,
                        ));
                    }
                } else {
                    let orientations: &[bool] = if vp.reversible {
                        &[false, true]
                    } else {
                        &[false]
                    };
                    for &rev in orientations {
                        let (entry, first_z, exit) = path_endpoints(vp, rev, None, z0, pass_depth);
                        let t = cost.transition_min(
                            cur,
                            [entry[0], entry[1]],
                            first_z,
                            allow_link,
                            link_step_sq,
                            boundary,
                            geo,
                        ) + cut_costs.excess(i, use_alt, rev);
                        let better = match best {
                            None => true,
                            Some((bt, bp, _)) => {
                                t < bt - 1e-12
                                    || ((t - bt).abs() <= 1e-12
                                        && (i, use_alt, rev) < (bp.index, bp.use_alt, bp.reversed))
                            }
                        };
                        if better {
                            best = Some((
                                t,
                                ScheduledPath {
                                    index: i,
                                    use_alt,
                                    reversed: rev,
                                    closed_entry: None,
                                },
                                exit,
                            ));
                        }
                    }
                }
            }
        }
        let (_, chosen, exit) = best.unwrap();
        visited[chosen.index] = true;
        schedule.push(chosen);
        cur = exit;
    }

    // Bounded local improvement for interactive-sized path counts (variant/orientation flips,
    // bounded 2-opt, and pair-aware closed-loop re-rotation) with explicit work budget.
    if (2..=600).contains(&n) {
        let mut work_steps = 0usize;
        let mut exits = vec![start; n];
        let recompute_exits = |seq: &[ScheduledPath], exits: &mut [[f64; 3]]| {
            for (k, sp) in seq.iter().enumerate() {
                let vp = tasks[sp.index].path(sp.use_alt);
                let (_, _, ex) = path_endpoints(vp, sp.reversed, sp.closed_entry, z0, pass_depth);
                exits[k] = ex;
            }
        };
        recompute_exits(&schedule, &mut exits);

        let trans_cost = |prev: [f64; 3], sp: ScheduledPath, allow_link: bool| -> f64 {
            let vp = tasks[sp.index].path(sp.use_alt);
            let (entry, first_z, _) =
                path_endpoints(vp, sp.reversed, sp.closed_entry, z0, pass_depth);
            cost.transition_min(
                prev,
                [entry[0], entry[1]],
                first_z,
                allow_link,
                link_step_sq,
                boundary,
                geo,
            )
        };

        let slice_cost = |prev: [f64; 3],
                          slice: &[ScheduledPath],
                          first_idx: usize,
                          next_sp: Option<ScheduledPath>|
         -> f64 {
            let mut pos = prev;
            let mut total = 0.0;
            for (off, sp) in slice.iter().enumerate() {
                let vp = tasks[sp.index].path(sp.use_alt);
                let (entry, first_z, exit) =
                    path_endpoints(vp, sp.reversed, sp.closed_entry, z0, pass_depth);
                total += cost.transition_min(
                    pos,
                    [entry[0], entry[1]],
                    first_z,
                    first_idx + off > 0 || allow_link_first,
                    link_step_sq,
                    boundary,
                    geo,
                );
                total += cut_costs.excess(sp.index, sp.use_alt, sp.reversed);
                pos = exit;
            }
            if let Some(nsp) = next_sp {
                total += trans_cost(pos, nsp, true);
            } else {
                total += cost.retract_min(pos);
            }
            total
        };

        // 1. Single-task variant (opt vs dfs) and orientation flip pass (O(n) total).
        for _pass in 0..2 {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let mut improved = false;
            for i in 0..n {
                if work_steps >= MAX_LOCAL_SEARCH_STEPS {
                    break;
                }
                let task = &tasks[schedule[i].index];
                let has_alt = task.alt.is_some();
                if !has_alt && !task.primary.reversible {
                    continue;
                }
                let prev = if i == 0 { start } else { exits[i - 1] };
                let next_sp = schedule.get(i + 1).copied();
                let mut best_sp = schedule[i];
                let mut best_t = slice_cost(prev, &[best_sp], i, next_sp);
                work_steps += 1;

                let variants: &[bool] = if has_alt { &[false, true] } else { &[false] };
                for &use_alt in variants {
                    let vp = task.path(use_alt);
                    let revs: &[bool] = if vp.reversible {
                        &[false, true]
                    } else {
                        &[false]
                    };
                    for &rev in revs {
                        let ce = if vp.is_closed() {
                            Some(best_closed_entry(&vp.points, [prev[0], prev[1]]))
                        } else {
                            None
                        };
                        let cand = ScheduledPath {
                            index: schedule[i].index,
                            use_alt,
                            reversed: rev,
                            closed_entry: ce,
                        };
                        let cand_t = slice_cost(prev, &[cand], i, next_sp);
                        work_steps += 1;
                        if cand_t + 1e-9 < best_t {
                            best_t = cand_t;
                            best_sp = cand;
                        }
                    }
                }
                if best_sp.use_alt != schedule[i].use_alt
                    || best_sp.reversed != schedule[i].reversed
                {
                    schedule[i] = best_sp;
                    let vp = tasks[best_sp.index].path(best_sp.use_alt);
                    let (_, _, ex) =
                        path_endpoints(vp, best_sp.reversed, best_sp.closed_entry, z0, pass_depth);
                    exits[i] = ex;
                    improved = true;
                }
            }
            if !improved || work_steps >= MAX_LOCAL_SEARCH_STEPS {
                break;
            }
        }

        // 2. Bounded 2-opt segment reversal with parity-aware open reversal (O(n * window^2), budgeted).
        let window = 24usize;
        let mut scratch = Vec::with_capacity(window + 1);
        for _sweep in 0..2 {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            if work_steps >= MAX_LOCAL_SEARCH_STEPS {
                break;
            }
            let mut improved = false;
            let mut i = 0;
            while i + 1 < n && work_steps < MAX_LOCAL_SEARCH_STEPS {
                if i.is_multiple_of(32) && cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                let prev = if i == 0 { start } else { exits[i - 1] };
                let j_max = (i + window).min(n - 1);
                let mut best_j: Option<(usize, f64)> = None;
                for j in (i + 1)..=j_max {
                    work_steps += j - i + 1;
                    if work_steps >= MAX_LOCAL_SEARCH_STEPS {
                        break;
                    }
                    let next_sp = schedule.get(j + 1).copied();
                    let cur_t = slice_cost(prev, &schedule[i..=j], i, next_sp);
                    scratch.clear();
                    scratch.extend(schedule[i..=j].iter().rev().copied());
                    for sp in &mut scratch {
                        let vp = tasks[sp.index].path(sp.use_alt);
                        if vp.reversible && vp.passes(pass_depth) % 2 == 1 {
                            sp.reversed = !sp.reversed;
                        }
                    }
                    let new_t = slice_cost(prev, &scratch, i, next_sp);
                    let gain = cur_t - new_t;
                    if gain > 1e-7 && best_j.is_none_or(|(_, bg)| gain > bg) {
                        best_j = Some((j, gain));
                    }
                }
                if let Some((j, _)) = best_j {
                    schedule[i..=j].reverse();
                    for sp in &mut schedule[i..=j] {
                        let vp = tasks[sp.index].path(sp.use_alt);
                        if vp.reversible && vp.passes(pass_depth) % 2 == 1 {
                            sp.reversed = !sp.reversed;
                        }
                    }
                    recompute_exits(&schedule, &mut exits);
                    improved = true;
                    i = j + 1;
                } else {
                    i += 1;
                }
            }
            if !improved {
                break;
            }
        }

        // 3. Re-rotate closed loops accounting for both predecessor exit and successor entry (O(n) total).
        for i in 0..n {
            if i.is_multiple_of(64) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let sp = schedule[i];
            let vp = tasks[sp.index].path(sp.use_alt);
            if vp.is_closed() {
                let prev = if i == 0 { start } else { exits[i - 1] };
                let next_sp = schedule.get(i + 1).copied();
                let next_xy = next_sp.map(|nsp| {
                    let nvp = tasks[nsp.index].path(nsp.use_alt);
                    let (ne, _, _) =
                        path_endpoints(nvp, nsp.reversed, nsp.closed_entry, z0, pass_depth);
                    [ne[0], ne[1]]
                });
                let old_t = slice_cost(prev, &schedule[i..=i], i, next_sp);
                let cand_ce =
                    best_closed_entry_between(&vp.points, [prev[0], prev[1]], next_xy, link_step);
                let old_ce = schedule[i].closed_entry;
                schedule[i].closed_entry = Some(cand_ce);
                let new_t = slice_cost(prev, &schedule[i..=i], i, next_sp);
                if new_t + 1e-9 < old_t {
                    let (_, _, ex) = path_endpoints(vp, false, Some(cand_ce), z0, pass_depth);
                    exits[i] = ex;
                } else {
                    schedule[i].closed_entry = old_ce;
                }
            }
        }
    }

    Ok(schedule)
}

/// Deterministic safe baseline schedule (`nearest_order` by start point for <= 2,000 paths,
/// identity above; selects `alt` validated DFS when present) used as the non-regression guard.
fn build_baseline_schedule(
    tasks: &[StageTask],
    start: [f64; 3],
    prefer_alt: bool,
) -> Vec<ScheduledPath> {
    let order = if tasks.len() <= 2000 {
        let starts: Vec<_> = tasks
            .iter()
            .map(|t| {
                let p = t.path(prefer_alt).meta.first;
                [p[0], p[1]]
            })
            .collect();
        nearest_order(&starts, [start[0], start[1]])
    } else {
        (0..tasks.len()).collect()
    };
    order
        .into_iter()
        .map(|index| ScheduledPath {
            index,
            use_alt: prefer_alt && tasks[index].alt.is_some(),
            reversed: false,
            closed_entry: None,
        })
        .collect()
}

/// Emit a scheduled list of single-pass `StageTask`s within one machining stage, selecting
/// stock- and obstacle-validated transitions by machine time and recording committed sweeps
/// strictly in execution order.
#[allow(clippy::too_many_arguments)]
fn emit_scheduled_single_pass_into<S: MoveSink>(
    sink: &mut S,
    tasks: &[StageTask],
    schedule: &[ScheduledPath],
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    cost: &MotionCost,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    link_step: f64,
    pass_counter: &mut u32,
    allow_link_first: bool,
    obs: &ObstacleChecker<'_>,
    stock: &mut StockEvidence,
    cancel: &Cancel,
) -> Result<(), RouteError> {
    let link_step_sq = link_step * link_step;
    let mut scratch = Vec::with_capacity(64);
    for (idx, item) in schedule.iter().enumerate() {
        if idx.is_multiple_of(128) && cancel.is_cancelled() {
            return Err(GenError::Cancelled.into());
        }
        let vp = tasks[item.index].path(item.use_alt);
        let rotated;
        let points: &[[f64; 3]] = if let Some(ce) = item.closed_entry {
            rotated = rotate_closed(&vp.points, ce);
            &rotated
        } else {
            &vp.points
        };
        let is_closed = vp.meta.is_closed;
        let rev = !is_closed && item.reversed;
        let at = |i: usize| points[if rev { points.len() - 1 - i } else { i }];
        let [x, y, start_z] = at(0);
        let entry_z = z0 + start_z;
        *pass_counter += 1;
        sink.set_pass(*pass_counter);

        let cur = sink.cur();
        let here = [cur[0], cur[1]];
        let entry = [x, y];
        if here != entry {
            let trans = select_transition(
                cur,
                [x, y, entry_z],
                idx > 0 || allow_link_first,
                link_step_sq,
                z0,
                sz,
                pass_depth,
                boundary,
                geo,
                tool,
                cost,
                obs,
                stock,
                true,
                &mut scratch,
            )
            .map_err(RouteError::NoTransition)?;
            trans.emit(sink);
        }
        if sink.cur()[2] > z0 + 0.5 {
            sink.rapid(None, None, Some(z0 + 0.5), MoveKind::Approach);
        }
        if sink.cur()[2] > entry_z {
            // Step vertical re-entry through already-cleared depth in <= pass_depth increments
            // so every individual vertical plunge move obeys `from[2].min(z0) - to[2] <= pass_depth`.
            let mut z_top = sink.cur()[2].min(z0);
            while z_top - entry_z > pass_depth + 1e-6 {
                let next_z = (z_top - pass_depth).max(entry_z);
                let prev = sink.cur();
                sink.feed(None, None, Some(next_z), tool.plunge, MoveKind::Plunge);
                stock.record_v_move(prev, sink.cur(), z0, geo);
                z_top = next_z;
            }
            if sink.cur()[2] != entry_z {
                let prev = sink.cur();
                sink.feed(None, None, Some(entry_z), tool.plunge, MoveKind::Plunge);
                stock.record_v_move(prev, sink.cur(), z0, geo);
            }
        } else if sink.cur()[2] < entry_z {
            sink.feed(None, None, Some(entry_z), tool.plunge, MoveKind::Plunge);
        }

        for i in 1..points.len() {
            if i.is_multiple_of(1024) && cancel.is_cancelled() {
                return Err(GenError::Cancelled.into());
            }
            let [px, py, pz] = at(i);
            let z = z0 + pz;
            let prev = sink.cur();
            let fd = cut_feed(prev, [px, py, z], tool);
            sink.feed(Some(px), Some(py), Some(z), fd, MoveKind::Cut);
            stock.record_v_move(prev, sink.cur(), z0, geo);
        }
    }
    Ok(())
}

/// Stream-score a single-pass stage schedule (including final retract to `sz`) using `TimeEvalSink`
/// with zero-clone stock checkpoint/rollback so speculative candidates never leak sweeps.
#[allow(clippy::too_many_arguments)]
fn score_schedule_single_pass(
    start: [f64; 3],
    tasks: &[StageTask],
    schedule: &[ScheduledPath],
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    machine: &MotionEnv,
    cost: &MotionCost,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    link_step: f64,
    allow_link_first: bool,
    obs: &ObstacleChecker<'_>,
    stock: &mut StockEvidence,
    cancel: &Cancel,
) -> Result<f64, GenError> {
    let cp = stock.checkpoint();
    let mut sink = TimeEvalSink::new(start, machine);
    let mut dummy_pass = 0u32;
    let res = emit_scheduled_single_pass_into(
        &mut sink,
        tasks,
        schedule,
        boundary,
        geo,
        tool,
        cost,
        z0,
        sz,
        pass_depth,
        link_step,
        &mut dummy_pass,
        allow_link_first,
        obs,
        stock,
        cancel,
    );
    stock.rollback(cp);
    match res {
        Ok(()) => {}
        // A schedule with an illegal transition can never be chosen.
        Err(RouteError::NoTransition(_)) => return Ok(f64::INFINITY),
        Err(RouteError::Gen(e)) => return Err(e),
    }
    // Account for complete exit retract to safe Z at the end of the stage.
    sink.rapid(None, None, Some(sz), MoveKind::Retract);
    Ok(sink.finish())
}

/// Stream-score a multi-pass stage schedule (including final retract to `sz`) using `TimeEvalSink`
/// with zero-clone stock checkpoint/rollback.
#[allow(clippy::too_many_arguments)]
fn score_schedule_multipass(
    start: [f64; 3],
    tasks: &[StageTask],
    schedule: &[ScheduledPath],
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    machine: &MotionEnv,
    cost: &MotionCost,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    link_step: f64,
    allow_link_first: bool,
    obs: &ObstacleChecker<'_>,
    stock: &mut StockEvidence,
    cancel: &Cancel,
) -> Result<f64, GenError> {
    let cp = stock.checkpoint();
    let mut sink = TimeEvalSink::new(start, machine);
    let mut dummy_pass = 0u32;
    let res = emit_scheduled_multipass_into(
        &mut sink,
        tasks,
        schedule,
        boundary,
        geo,
        tool,
        cost,
        z0,
        sz,
        pass_depth,
        link_step,
        &mut dummy_pass,
        allow_link_first,
        obs,
        stock,
        cancel,
    );
    stock.rollback(cp);
    match res {
        Ok(()) => {}
        // A schedule with an illegal transition can never be chosen.
        Err(RouteError::NoTransition(_)) => return Ok(f64::INFINITY),
        Err(RouteError::Gen(e)) => return Err(e),
    }
    sink.rapid(None, None, Some(sz), MoveKind::Retract);
    Ok(sink.finish())
}

/// Plans and emits one single-pass V-carve stage (`VRough` level or `VFinish`),
/// comparing complete-plan optimized scheduling (including graph candidate choice, entry/exit,
/// stock-aware transitions, plunges and retracts) against deterministic safe baseline candidates
/// via streaming machine-time evaluation, and materializing `PathBuilder` items ONCE.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_stage_tasks(
    b: &mut PathBuilder,
    tasks: &[StageTask],
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    machine: &MotionEnv,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    link_step: f64,
    pass_counter: &mut u32,
    allow_link_first: bool,
    obs: &ObstacleChecker<'_>,
    stock: &mut StockEvidence,
    cancel: &Cancel,
) -> Result<(), GenError> {
    if tasks.is_empty() {
        return Ok(());
    }
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    let start = b.cur;
    let cost = MotionCost::new(machine, tool, z0, sz, pass_depth);
    let cut_costs = TaskCutCosts::compute(tasks, true, &cost, tool, machine, z0, cancel)?;

    let opt_sched = build_optimized_schedule(
        tasks,
        start,
        &cost,
        &cut_costs,
        boundary,
        geo,
        z0,
        f64::INFINITY,
        link_step,
        allow_link_first,
        cancel,
    )?;
    let opt_time = score_schedule_single_pass(
        start,
        tasks,
        &opt_sched,
        boundary,
        geo,
        tool,
        machine,
        &cost,
        z0,
        sz,
        pass_depth,
        link_step,
        allow_link_first,
        obs,
        stock,
        cancel,
    )?;

    let mut best_sched = opt_sched;
    let mut best_time = opt_time;

    // Also evaluate the per-component complete-time pre-selected schedule (picking each component's
    // fastest standalone entry+cut+exit candidate before ordering) so joint greedy selection never
    // drifts worse than independent per-component selection.
    if tasks.iter().any(|t| t.alt.is_some()) {
        let mut preselected = Vec::with_capacity(tasks.len());
        let mut pre_use_alt = vec![false; tasks.len()];
        let standalone_min = |vp: &VPath, rev: bool| -> f64 {
            let (entry, first_z, exit) = path_endpoints(vp, rev, None, z0, f64::INFINITY);
            let approach_z = (z0 + 0.5).max(first_z);
            let plunge = cost.single_move_min(
                [entry[0], entry[1], approach_z],
                [entry[0], entry[1], first_z],
                false,
                tool.plunge,
            );
            let cut = estimate_polyline_cut_min(&vp.points, rev, tool, machine, z0);
            plunge + cut + cost.retract_min(exit)
        };
        for (i, t) in tasks.iter().enumerate() {
            let use_alt = if let Some(alt) = &t.alt {
                let best_p = if t.primary.reversible {
                    standalone_min(&t.primary, false).min(standalone_min(&t.primary, true))
                } else {
                    standalone_min(&t.primary, false)
                };
                let best_a = if alt.reversible {
                    standalone_min(alt, false).min(standalone_min(alt, true))
                } else {
                    standalone_min(alt, false)
                };
                best_a + 1e-9 < best_p && alt.points.len() >= 2
            } else {
                false
            };
            pre_use_alt[i] = use_alt;
            preselected.push(StageTask::single(t.path(use_alt).clone()));
        }
        let p_cut_costs =
            TaskCutCosts::compute(&preselected, true, &cost, tool, machine, z0, cancel)?;
        let mut p_sched = build_optimized_schedule(
            &preselected,
            start,
            &cost,
            &p_cut_costs,
            boundary,
            geo,
            z0,
            f64::INFINITY,
            link_step,
            allow_link_first,
            cancel,
        )?;
        for sp in &mut p_sched {
            sp.use_alt = pre_use_alt[sp.index];
        }
        let p_time = score_schedule_single_pass(
            start,
            tasks,
            &p_sched,
            boundary,
            geo,
            tool,
            machine,
            &cost,
            z0,
            sz,
            pass_depth,
            link_step,
            allow_link_first,
            obs,
            stock,
            cancel,
        )?;
        if p_time + 1e-9 < best_time {
            best_time = p_time;
            best_sched = p_sched;
        }
    }

    // Deterministic start-point baseline on primary candidates (Phase 1 non-regression guard).
    let base_primary = build_baseline_schedule(tasks, start, false);
    let base_primary_time = score_schedule_single_pass(
        start,
        tasks,
        &base_primary,
        boundary,
        geo,
        tool,
        machine,
        &cost,
        z0,
        sz,
        pass_depth,
        link_step,
        allow_link_first,
        obs,
        stock,
        cancel,
    )?;
    if base_primary_time + 1e-9 < best_time {
        best_time = base_primary_time;
        best_sched = base_primary;
    }

    // If any medial graph component has an alternate validated DFS baseline, also evaluate the
    // complete DFS baseline schedule so graph optimization never regresses complete stage time.
    if tasks.iter().any(|t| t.alt.is_some()) {
        let base_dfs = build_baseline_schedule(tasks, start, true);
        let base_dfs_time = score_schedule_single_pass(
            start,
            tasks,
            &base_dfs,
            boundary,
            geo,
            tool,
            machine,
            &cost,
            z0,
            sz,
            pass_depth,
            link_step,
            allow_link_first,
            obs,
            stock,
            cancel,
        )?;
        if base_dfs_time + 1e-9 < best_time {
            best_sched = base_dfs;
        }
    }

    let mut sink = PathBuilderSink(b);
    emit_scheduled_single_pass_into(
        &mut sink,
        tasks,
        &best_sched,
        boundary,
        geo,
        tool,
        &cost,
        z0,
        sz,
        pass_depth,
        link_step,
        pass_counter,
        allow_link_first,
        obs,
        stock,
        cancel,
    )
    .map_err(RouteError::into_gen)
}

/// Plans and emits a multi-pass-in-place stage (`FloorFinish` residual floor rings) before `VFinish`,
/// stepping each ring down locally in `<= pass_depth` increments while streaming baseline comparison
/// and materializing `PathBuilder` items ONCE.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_multipass_stage_tasks(
    b: &mut PathBuilder,
    tasks: &[StageTask],
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    machine: &MotionEnv,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    link_step: f64,
    pass_counter: &mut u32,
    allow_link_first: bool,
    obs: &ObstacleChecker<'_>,
    stock: &mut StockEvidence,
    cancel: &Cancel,
) -> Result<(), GenError> {
    if tasks.is_empty() {
        return Ok(());
    }
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    let start = b.cur;
    let cost = MotionCost::new(machine, tool, z0, sz, pass_depth);
    let cut_costs = TaskCutCosts::compute(tasks, false, &cost, tool, machine, z0, cancel)?;

    let opt_sched = build_optimized_schedule(
        tasks,
        start,
        &cost,
        &cut_costs,
        boundary,
        geo,
        z0,
        pass_depth,
        link_step,
        allow_link_first,
        cancel,
    )?;
    let opt_time = score_schedule_multipass(
        start,
        tasks,
        &opt_sched,
        boundary,
        geo,
        tool,
        machine,
        &cost,
        z0,
        sz,
        pass_depth,
        link_step,
        allow_link_first,
        obs,
        stock,
        cancel,
    )?;

    let base_sched = build_baseline_schedule(tasks, start, false);
    let base_time = score_schedule_multipass(
        start,
        tasks,
        &base_sched,
        boundary,
        geo,
        tool,
        machine,
        &cost,
        z0,
        sz,
        pass_depth,
        link_step,
        allow_link_first,
        obs,
        stock,
        cancel,
    )?;

    let chosen = if opt_time + 1e-9 < base_time {
        opt_sched
    } else {
        base_sched
    };
    let mut sink = PathBuilderSink(b);
    emit_scheduled_multipass_into(
        &mut sink,
        tasks,
        &chosen,
        boundary,
        geo,
        tool,
        &cost,
        z0,
        sz,
        pass_depth,
        link_step,
        pass_counter,
        allow_link_first,
        obs,
        stock,
        cancel,
    )
    .map_err(RouteError::into_gen)
}

/// Evaluates multiple alternative floor-clearing strategies (e.g., connected contour-parallel,
/// clipped boustrophedon raster, and concentric rings) by exact estimated machine time via
/// streaming `TimeEvalSink` + `StockEvidence` rollback, and emits the fastest legal strategy ONCE.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_best_multipass_candidate(
    b: &mut PathBuilder,
    candidates: &[Vec<StageTask>],
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    machine: &MotionEnv,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    link_step: f64,
    pass_counter: &mut u32,
    allow_link_first: bool,
    obs: &ObstacleChecker<'_>,
    stock: &mut StockEvidence,
    cancel: &Cancel,
) -> Result<(), GenError> {
    if candidates.is_empty() {
        return Ok(());
    }
    if candidates.len() == 1 {
        return emit_multipass_stage_tasks(
            b,
            &candidates[0],
            boundary,
            geo,
            tool,
            machine,
            z0,
            sz,
            pass_depth,
            link_step,
            pass_counter,
            allow_link_first,
            obs,
            stock,
            cancel,
        );
    }
    let start = b.cur;
    let cost = MotionCost::new(machine, tool, z0, sz, pass_depth);
    let mut best: Option<(usize, Vec<ScheduledPath>, f64)> = None;

    for (cand_idx, tasks) in candidates.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if tasks.is_empty() {
            continue;
        }
        let cut_costs = TaskCutCosts::compute(tasks, false, &cost, tool, machine, z0, cancel)?;
        let opt_sched = build_optimized_schedule(
            tasks,
            start,
            &cost,
            &cut_costs,
            boundary,
            geo,
            z0,
            pass_depth,
            link_step,
            allow_link_first,
            cancel,
        )?;
        let opt_time = score_schedule_multipass(
            start,
            tasks,
            &opt_sched,
            boundary,
            geo,
            tool,
            machine,
            &cost,
            z0,
            sz,
            pass_depth,
            link_step,
            allow_link_first,
            obs,
            stock,
            cancel,
        )?;
        let base_sched = build_baseline_schedule(tasks, start, false);
        let base_time = score_schedule_multipass(
            start,
            tasks,
            &base_sched,
            boundary,
            geo,
            tool,
            machine,
            &cost,
            z0,
            sz,
            pass_depth,
            link_step,
            allow_link_first,
            obs,
            stock,
            cancel,
        )?;
        let (sched, time) = if opt_time + 1e-9 < base_time {
            (opt_sched, opt_time)
        } else {
            (base_sched, base_time)
        };
        if best.as_ref().is_none_or(|(_, _, bt)| time + 1e-9 < *bt) {
            best = Some((cand_idx, sched, time));
        }
    }

    if let Some((cand_idx, sched, _)) = best {
        let mut sink = PathBuilderSink(b);
        emit_scheduled_multipass_into(
            &mut sink,
            &candidates[cand_idx],
            &sched,
            boundary,
            geo,
            tool,
            &cost,
            z0,
            sz,
            pass_depth,
            link_step,
            pass_counter,
            allow_link_first,
            obs,
            stock,
            cancel,
        )
        .map_err(RouteError::into_gen)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Machine;
    use crate::toolpath::input::MotionEnv;
    use crate::toolpath::ToolGeo;

    fn test_machine() -> Machine {
        Machine {
            rapid: 3000.0,
            tsc: 1.0,
            accel: Some(300.0),
            accel_y: Some(300.0),
            accel_z: Some(100.0),
            rate: Some(3000.0),
            rate_y: Some(3000.0),
            rate_z: Some(800.0),
            junction: Some(0.01),
            ..Machine::default()
        }
    }

    fn test_vbit() -> (Tool, ToolGeo) {
        let t = Tool {
            id: "v90".into(),
            name: "90 deg".into(),
            sys: "mm".into(),
            shape: "vbit".into(),
            angle: 90.0,
            flutes: 2,
            dia: 12.0,
            rpm: 16000.0,
            feed: 1200.0,
            plunge: 400.0,
            so: 40.0,
            pd: 2.0,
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
        (t, g)
    }

    #[test]
    fn endpoint_parity_fixes_start_based_nearest_order_mistake() {
        let tasks = vec![
            StageTask::single(VPath::new(vec![[0.0, 0.0, -1.5], [100.0, 0.0, -1.5]], true)),
            StageTask::single(VPath::new(vec![[5.0, 0.0, -1.5], [15.0, 0.0, -1.5]], true)),
            StageTask::single(VPath::new(
                vec![[102.0, 0.0, -1.5], [112.0, 0.0, -1.5]],
                true,
            )),
        ];
        let (tool, geo) = test_vbit();
        let machine = test_machine();
        let boundary = Boundary::new(&[]);
        let cost = MotionCost::new(&MotionEnv::of(&machine), &tool, 0.0, 5.0, 2.0);
        let cancel = Cancel::never();
        let cut_costs = TaskCutCosts::compute(
            &tasks,
            false,
            &cost,
            &tool,
            &MotionEnv::of(&machine),
            0.0,
            &cancel,
        )
        .unwrap();

        let opt = build_optimized_schedule(
            &tasks,
            [0.0, 0.0, 5.0],
            &cost,
            &cut_costs,
            &boundary,
            &geo,
            0.0,
            2.0,
            0.45,
            false,
            &cancel,
        )
        .unwrap();
        let base = build_baseline_schedule(&tasks, [0.0, 0.0, 5.0], false);
        assert_eq!(
            base.iter().map(|s| s.index).collect::<Vec<_>>(),
            vec![0, 1, 2],
            "old start-based order makes the mistake"
        );

        let data = crate::shapes::blank_project().data;
        let obs_env = crate::toolpath::input::PlanEnv::of(&data, &machine);
        let obs = ObstacleChecker::new(&obs_env, &tool, 0.0, 5.0);
        let mut stock1 = StockEvidence::new();
        let mut opt_b = PathBuilder::new(0, [0.0, 0.0, 5.0]);
        let mut c1 = 0;
        emit_scheduled_multipass_into(
            &mut PathBuilderSink(&mut opt_b),
            &tasks,
            &opt,
            &boundary,
            &geo,
            &tool,
            &cost,
            0.0,
            5.0,
            2.0,
            0.45,
            &mut c1,
            false,
            &obs,
            &mut stock1,
            &cancel,
        )
        .unwrap();
        let mut stock2 = StockEvidence::new();
        let mut base_b = PathBuilder::new(0, [0.0, 0.0, 5.0]);
        let mut c2 = 0;
        emit_scheduled_multipass_into(
            &mut PathBuilderSink(&mut base_b),
            &tasks,
            &base,
            &boundary,
            &geo,
            &tool,
            &cost,
            0.0,
            5.0,
            2.0,
            0.45,
            &mut c2,
            false,
            &obs,
            &mut stock2,
            &cancel,
        )
        .unwrap();

        let t_opt = estimate_items_time(&opt_b.items, [0.0, 0.0, 5.0], &MotionEnv::of(&machine));
        let t_base = estimate_items_time(&base_b.items, [0.0, 0.0, 5.0], &MotionEnv::of(&machine));
        assert!(
            t_opt < t_base * 0.90,
            "endpoint-aware time {t_opt:.4} should clearly beat baseline {t_base:.4}"
        );
    }

    #[test]
    fn even_and_odd_pass_counts_compute_exact_exits() {
        let vp = VPath::new(vec![[10.0, 0.0, -1.0], [90.0, 0.0, -3.5]], true);
        let (e_f, _, x_f) = path_endpoints(&vp, false, None, 0.0, 2.0);
        assert_eq!([e_f[0], x_f[0]], [10.0, 10.0]);
        let (e_r, _, x_r) = path_endpoints(&vp, true, None, 0.0, 2.0);
        assert_eq!([e_r[0], x_r[0]], [90.0, 90.0]);

        let (e_f3, _, x_f3) = path_endpoints(&vp, false, None, 0.0, 1.2);
        assert_eq!([e_f3[0], x_f3[0]], [10.0, 90.0]);
        let (e_r3, _, x_r3) = path_endpoints(&vp, true, None, 0.0, 1.2);
        assert_eq!([e_r3[0], x_r3[0]], [90.0, 10.0]);
    }

    #[test]
    fn closed_loop_rotation_preserves_winding_and_closure() {
        let sq = vec![
            [0.0, 0.0, -2.0],
            [40.0, 0.0, -2.0],
            [40.0, 40.0, -2.0],
            [0.0, 40.0, -2.0],
            [0.0, 0.0, -2.0],
        ];
        let signed_area = |pts: &[[f64; 3]]| -> f64 {
            pts.windows(2)
                .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                .sum::<f64>()
                * 0.5
        };
        let ce = best_closed_entry(&sq, [45.0, 20.0]);
        let rot = rotate_closed(&sq, ce);
        assert_eq!(rot.first(), rot.last(), "must remain closed");
        assert!((rot[0][0] - 40.0).abs() < 1e-6 && (rot[0][1] - 20.0).abs() < 1e-6);
        assert!(
            (signed_area(&rot) - signed_area(&sq)).abs() < 1e-6,
            "winding and area must be preserved"
        );
    }

    #[test]
    fn over_2000_paths_are_ordered_deterministically_and_faster_than_unsorted() {
        let mut tasks = Vec::with_capacity(2100);
        for i in 0..2100usize {
            let x = ((i * 73) % 50) as f64 * 10.0;
            let y = ((i * 41) % 42) as f64 * 10.0;
            tasks.push(StageTask::single(VPath::new(
                vec![[x, y, -1.0], [x + 4.0, y, -1.0]],
                true,
            )));
        }
        let (tool, geo) = test_vbit();
        let machine = test_machine();
        let boundary = Boundary::new(&[]);
        let cost = MotionCost::new(&MotionEnv::of(&machine), &tool, 0.0, 5.0, 2.0);
        let cancel = Cancel::never();
        let cut_costs = TaskCutCosts::compute(
            &tasks,
            false,
            &cost,
            &tool,
            &MotionEnv::of(&machine),
            0.0,
            &cancel,
        )
        .unwrap();

        let s1 = build_optimized_schedule(
            &tasks,
            [0.0, 0.0, 5.0],
            &cost,
            &cut_costs,
            &boundary,
            &geo,
            0.0,
            2.0,
            0.45,
            false,
            &cancel,
        )
        .unwrap();
        let s2 = build_optimized_schedule(
            &tasks,
            [0.0, 0.0, 5.0],
            &cost,
            &cut_costs,
            &boundary,
            &geo,
            0.0,
            2.0,
            0.45,
            false,
            &cancel,
        )
        .unwrap();
        assert_eq!(
            s1.iter().map(|s| (s.index, s.reversed)).collect::<Vec<_>>(),
            s2.iter().map(|s| (s.index, s.reversed)).collect::<Vec<_>>(),
            "ordering above 2,000 paths must be deterministic"
        );
        let data = crate::shapes::blank_project().data;
        let obs_env = crate::toolpath::input::PlanEnv::of(&data, &machine);
        let obs = ObstacleChecker::new(&obs_env, &tool, 0.0, 5.0);
        let mut stock = StockEvidence::new();
        let base = build_baseline_schedule(&tasks, [0.0, 0.0, 5.0], false);
        let t_opt = score_schedule_multipass(
            [0.0, 0.0, 5.0],
            &tasks,
            &s1,
            &boundary,
            &geo,
            &tool,
            &MotionEnv::of(&machine),
            &cost,
            0.0,
            5.0,
            2.0,
            0.45,
            false,
            &obs,
            &mut stock,
            &cancel,
        )
        .unwrap();
        let t_base = score_schedule_multipass(
            [0.0, 0.0, 5.0],
            &tasks,
            &base,
            &boundary,
            &geo,
            &tool,
            &MotionEnv::of(&machine),
            &cost,
            0.0,
            5.0,
            2.0,
            0.45,
            false,
            &obs,
            &mut stock,
            &cancel,
        )
        .unwrap();
        assert!(
            t_opt < t_base * 0.75,
            "spatial >2000 ordering {t_opt:.3} should greatly beat unsorted {t_base:.3}"
        );
    }

    #[test]
    fn spatial_grid_strictly_bounds_candidates_on_dense_clusters_concentric_and_separated() {
        let (tool, geo) = test_vbit();
        let machine = test_machine();
        let boundary = Boundary::new(&[]);
        let cost = MotionCost::new(&MotionEnv::of(&machine), &tool, 0.0, 5.0, 2.0);
        let cancel = Cancel::never();

        // 1. Dense cluster: 2,500 paths packed into a single 1x1 mm square (all in one bucket!).
        let mut dense = Vec::with_capacity(2500);
        for i in 0..2500usize {
            let x = (i % 50) as f64 * 0.02;
            let y = (i / 50) as f64 * 0.02;
            dense.push(StageTask::single(VPath::new(
                vec![[x, y, -1.0], [x + 0.01, y, -1.0]],
                true,
            )));
        }
        let mut grid = SpatialGrid::build(&dense, &cancel).unwrap();
        let visited = vec![false; dense.len()];
        let mut out = Vec::new();
        grid.query_unvisited([0.5, 0.5], &visited, 48, &mut out, &cancel)
            .unwrap();
        assert!(
            out.len() <= 48,
            "dense single-bucket query exceeded target cap: {}",
            out.len()
        );
        assert_eq!(out.len(), 48);
        let cut_costs = TaskCutCosts::compute(
            &dense,
            false,
            &cost,
            &tool,
            &MotionEnv::of(&machine),
            0.0,
            &cancel,
        )
        .unwrap();
        let s_dense = build_optimized_schedule(
            &dense,
            [0.0, 0.0, 5.0],
            &cost,
            &cut_costs,
            &boundary,
            &geo,
            0.0,
            2.0,
            0.45,
            false,
            &cancel,
        )
        .unwrap();
        assert_eq!(s_dense.len(), 2500);

        // 2. Concentric contours: 2,200 nested squares centered at (200, 200).
        let mut concentric = Vec::with_capacity(2200);
        for i in 0..2200usize {
            let r = 1.0 + i as f64 * 0.08;
            let sq = vec![
                [200.0 - r, 200.0 - r, -1.5],
                [200.0 + r, 200.0 - r, -1.5],
                [200.0 + r, 200.0 + r, -1.5],
                [200.0 - r, 200.0 + r, -1.5],
                [200.0 - r, 200.0 - r, -1.5],
            ];
            concentric.push(StageTask::single(VPath::with_role(
                sq,
                PathRole::FloorInterior,
                false,
            )));
        }
        let cut_c = TaskCutCosts::compute(
            &concentric,
            false,
            &cost,
            &tool,
            &MotionEnv::of(&machine),
            0.0,
            &cancel,
        )
        .unwrap();
        let sc1 = build_optimized_schedule(
            &concentric,
            [0.0, 0.0, 5.0],
            &cost,
            &cut_c,
            &boundary,
            &geo,
            0.0,
            2.0,
            0.45,
            false,
            &cancel,
        )
        .unwrap();
        let sc2 = build_optimized_schedule(
            &concentric,
            [0.0, 0.0, 5.0],
            &cost,
            &cut_c,
            &boundary,
            &geo,
            0.0,
            2.0,
            0.45,
            false,
            &cancel,
        )
        .unwrap();
        assert_eq!(sc1.len(), 2200);
        assert_eq!(
            sc1.iter().map(|s| s.index).collect::<Vec<_>>(),
            sc2.iter().map(|s| s.index).collect::<Vec<_>>(),
            "concentric >2,000 scheduling must be deterministic"
        );

        // 3. Widely separated clusters: 3 clusters separated by 5,000 mm (> 64 grid cells apart).
        let mut separated = Vec::with_capacity(2100);
        for cluster in [0.0_f64, 5000.0, 10000.0] {
            for i in 0..700usize {
                let x = cluster + (i % 35) as f64 * 0.5;
                let y = (i / 35) as f64 * 0.5;
                separated.push(StageTask::single(VPath::new(
                    vec![[x, y, -1.0], [x + 0.3, y, -1.0]],
                    true,
                )));
            }
        }
        let cut_s = TaskCutCosts::compute(
            &separated,
            false,
            &cost,
            &tool,
            &MotionEnv::of(&machine),
            0.0,
            &cancel,
        )
        .unwrap();
        let ss = build_optimized_schedule(
            &separated,
            [0.0, 0.0, 5.0],
            &cost,
            &cut_s,
            &boundary,
            &geo,
            0.0,
            2.0,
            0.45,
            false,
            &cancel,
        )
        .unwrap();
        assert_eq!(ss.len(), 2100);
        // Cluster 0 (indices 0..700) should finish before cluster 1 (700..1400), then cluster 2 (1400..2100).
        let jumps = ss
            .windows(2)
            .filter(|w| (w[0].index / 700) != (w[1].index / 700))
            .count();
        assert_eq!(
            jumps, 2,
            "widely separated clusters must jump cleanly once per cluster, got {jumps} jumps"
        );
    }

    #[test]
    fn complete_plan_choice_accounts_for_entry_plunge_and_retract_over_internal_cut() {
        // Two routes covering the same component:
        // - `opt`: slightly shorter internal length (19.5 mm) but starts & ends at -6 mm (deep plunge + retract).
        // - `alt` (dfs): slightly longer internal length (20.0 mm) but starts & ends at 0 mm (no deep plunge).
        // Complete-plan scoring (entry plunge + cut + exit retract) must prefer `alt` over `opt`.
        let opt_vp = VPath::new(vec![[0.0, 0.0, -6.0], [19.5, 0.0, -6.0]], true);
        let alt_vp = VPath::new(
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, -2.0], [20.0, 0.0, 0.0]],
            true,
        );
        let tasks = vec![StageTask::with_baseline(opt_vp, alt_vp)];
        let (tool, geo) = test_vbit();
        let machine = test_machine();
        let boundary = Boundary::new(&[]);
        let cancel = Cancel::never();
        let data = crate::shapes::blank_project().data;
        let obs_env = crate::toolpath::input::PlanEnv::of(&data, &machine);
        let obs = ObstacleChecker::new(&obs_env, &tool, 0.0, 5.0);
        let mut stock = StockEvidence::new();
        let mut b = PathBuilder::new(0, [0.0, 0.0, 5.0]);
        let mut pass_counter = 0u32;
        emit_stage_tasks(
            &mut b,
            &tasks,
            &boundary,
            &geo,
            &tool,
            &MotionEnv::of(&machine),
            0.0,
            5.0,
            2.0,
            0.45,
            &mut pass_counter,
            false,
            &obs,
            &mut stock,
            &cancel,
        )
        .unwrap();
        // Verify emitted plunge stops at Z=0 (the shallow-entry `alt`), not Z=-6.
        let deepest = b
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Move(s) => s.z(),
                _ => None,
            })
            .fold(0.0_f64, f64::min);
        assert!(
            (deepest + 2.0).abs() < 1e-6,
            "complete-plan scoring should pick shallow-entry candidate, got deepest {deepest}"
        );
    }
}
