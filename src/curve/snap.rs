//! The points of a contour that object snapping offers (native curves CV2d, increment 3), read from the contour itself and
//! never from its flattened points, so a tool snaps to what was drawn and not to a vertex of the tessellation:
//!
//! - every **node** (the ends of an open contour included);
//! - the **centre** of every arc (once for arcs of one circle), and of a closed contour's bounds, as every closed shape has;
//! - the **midpoint** of every segment, at half its arclength: a line's middle, an arc's middle by angle, and for a cubic
//!   the point where half its length lies behind (found on 256 chords, then evaluated on the curve, so the point is on
//!   the cubic and its distance along is right to well under a micrometre for any drawn size);
//! - the **quadrant points** of every arc: where its circle is furthest left, right, up or down, when that lies on the
//!   arc itself and is not one of its ends, in the arc's direction.
//!
//! Where outlines cross near the pointer is found by [`CrossingsNear`], on the segments themselves and with the search Trim cuts
//! by, so a point drawn on a crossing is where Trim cuts.
use super::nodes::{box_distance, nearest_on};
use super::{arc_geom, dist, seg_crossings, seg_eval, Contour, CrossLimits, Pt, Seg};
use std::f64::consts::{FRAC_PI_2, TAU};

/// What a snap point of a contour is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Node,
    Centre,
    Midpoint,
    Quadrant,
}

/// A point of a contour to snap to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapPoint {
    pub p: Pt,
    pub kind: SnapKind,
}

/// Two centres closer than this (mm) are one (the arcs of one circle).
const SAME_MM: f64 = 1e-6;

/// The centres kept so far, each once: a centre within [`SAME_MM`] of one kept is the same. Looked up in a grid of cells
/// [`SAME_MM`] wide (the cell and its eight neighbours), so keeping `n` centres costs about `n`, not `n²`, however many are
/// in reach (review of #257: a dense contour of arcs at extreme zoom-out took 0.6 s a query).
#[derive(Default)]
struct Centres {
    kept: Vec<Pt>,
    cells: std::collections::HashMap<(i64, i64), Vec<usize>>,
}

impl Centres {
    fn cell(p: Pt) -> (i64, i64) {
        (
            (p[0] / SAME_MM).floor() as i64,
            (p[1] / SAME_MM).floor() as i64,
        )
    }
    /// Keeps `p` unless a centre within [`SAME_MM`] is kept already.
    fn insert(&mut self, p: Pt) {
        let (x, y) = Self::cell(p);
        let seen = (x.saturating_sub(1)..=x.saturating_add(1))
            .flat_map(|i| (y.saturating_sub(1)..=y.saturating_add(1)).map(move |j| (i, j)))
            .filter_map(|k| self.cells.get(&k))
            .flatten()
            .any(|&i| dist(self.kept[i], p) < SAME_MM);
        if !seen {
            self.cells.entry((x, y)).or_default().push(self.kept.len());
            self.kept.push(p);
        }
    }
}

/// Most segments within reach of the pointer that are crossed with each other, the nearest ones.
const MOST_NEAR: usize = 400;
/// Most pairs with a curve among those, the nearest first: however many curves go through one point, a frame takes a few milliseconds.
const MOST_PAIRS: usize = 300;
/// Most pairs of pieces of two segments that are looked at: two that go along each other for long give no point to snap to.
const PAIR_WORK: usize = 4_000;

/// Where the outlines near a point cross or touch. Built up for one query: the outlines first, then [`CrossingsNear::points`].
pub struct CrossingsNear {
    at: Pt,
    reach: f64,
    /// The segments within reach: how far, where it starts, and the segment.
    near: Vec<(f64, Pt, Seg)>,
}

impl CrossingsNear {
    /// Those within `reach` (mm) of `at`.
    pub fn new(at: Pt, reach: f64) -> Self {
        Self {
            at,
            reach,
            near: vec![],
        }
    }

    /// Adds a segment of an outline, that starts at `from`.
    pub fn add(&mut self, from: Pt, s: &Seg) {
        if box_distance(from, s, self.at) > self.reach {
            return;
        }
        let d = dist(nearest_on(from, s, self.at).1, self.at);
        if d <= self.reach {
            self.near.push((d, from, *s));
        }
    }

    /// Adds every segment of `c`.
    pub fn add_contour(&mut self, c: &Contour) {
        (c.segs.iter().enumerate()).for_each(|(i, s)| self.add(c.seg_from(i), s));
    }

    /// The crossings within reach, but for those at the end of a segment: that is a node, which is a point to snap to itself.
    pub fn points(mut self) -> Vec<Pt> {
        self.near.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.near.truncate(MOST_NEAR);
        let limits = CrossLimits {
            max_work: PAIR_WORK,
        };
        let (mut out, mut pairs) = (vec![], 0);
        for (i, (_, from, s)) in self.near.iter().enumerate() {
            let mut keep = |p: Pt, ends: &[Pt]| {
                if dist(p, self.at) <= self.reach && ends.iter().all(|e| dist(*e, p) >= SAME_MM) {
                    out.push(p);
                }
            };
            if matches!(s, Seg::Cubic { .. }) {
                let one = Contour::of(*from, vec![*s], false);
                let own = one.self_crossings(limits, &|| false).unwrap_or_default();
                own.iter().for_each(|x| keep(x.p, &[*from, s.to()]));
            }
            // with those nearer than it
            for (_, other, t) in &self.near[..i] {
                if apart(*from, s, *other, t) {
                    continue;
                }
                if !matches!((s, t), (Seg::Line { .. }, Seg::Line { .. })) {
                    pairs += 1;
                    if pairs > MOST_PAIRS {
                        return out;
                    }
                }
                let met = seg_crossings(*from, s, *other, t, limits, &|| false);
                let ends = [*from, s.to(), *other, t.to()];
                (met.unwrap_or_default().iter()).for_each(|x| keep(x.p, &ends));
            }
        }
        out
    }
}

/// Whether two segments are both lines, of which one is wholly beside the other.
fn apart(a: Pt, s: &Seg, c: Pt, t: &Seg) -> bool {
    let (Seg::Line { to: b }, Seg::Line { to: d }) = (*s, *t) else {
        return false;
    };
    let one_side = |a: Pt, b: Pt, c: Pt, d: Pt| {
        let of = |p: Pt| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let (u, v, by) = (of(c), of(d), SAME_MM * dist(a, b));
        u.min(v) > by || u.max(v) < -by
    };
    one_side(a, b, c, d) || one_side(c, d, a, b)
}

/// How many chords a cubic's half length is found on.
const CHORDS: usize = 256;

/// The parameter of cubic segment `s` (from `from`) where half its length lies behind.
fn half_length_t(from: Pt, s: &Seg) -> f64 {
    let mut cum = Vec::with_capacity(CHORDS + 1);
    let mut prev = from;
    let mut total = 0.0;
    cum.push(0.0);
    for k in 1..=CHORDS {
        let p = seg_eval(from, s, k as f64 / CHORDS as f64);
        total += dist(prev, p);
        cum.push(total);
        prev = p;
    }
    if total <= 0.0 {
        return 0.5;
    }
    let half = total / 2.0;
    let k = cum.partition_point(|&c| c < half).clamp(1, CHORDS);
    let (a, b) = (cum[k - 1], cum[k]);
    let f = if b > a { (half - a) / (b - a) } else { 0.0 };
    (k as f64 - 1.0 + f) / CHORDS as f64
}

impl Contour {
    /// The snap points of the contour (see the module doc), nodes first, then each segment's in order, the centres last.
    /// It measures every cubic (256 chords each): for a query every frame, use [`Contour::snap_points_near`].
    pub fn snap_points(&self) -> Vec<SnapPoint> {
        self.snap_points_near([0.0, 0.0], f64::INFINITY)
    }

    /// The snap points within `r` (mm) of `p`, in the order of [`Contour::snap_points`]. A cubic whose control points lie
    /// farther than `r` from `p` is not measured, so asking every frame for the points near the pointer stays cheap on
    /// a drawing of many cubics.
    pub fn snap_points_near(&self, p: Pt, r: f64) -> Vec<SnapPoint> {
        let mut out: Vec<SnapPoint> = Vec::new();
        for n in 0..self.node_count() {
            if let Some(q) = self.node(n) {
                if dist(q, p) <= r {
                    out.push(SnapPoint {
                        p: q,
                        kind: SnapKind::Node,
                    });
                }
            }
        }
        let mut centres = Centres::default();
        for (i, s) in self.segs.iter().enumerate() {
            let from = self.seg_from(i);
            let mid = match *s {
                Seg::Line { .. } | Seg::Arc { .. } => seg_eval(from, s, 0.5),
                Seg::Cubic { c1, c2, to } => {
                    // the curve lies in the box of its control points
                    let hull = [from, c1, c2, to];
                    let lo = |k: usize| hull.iter().map(|q| q[k]).fold(f64::INFINITY, f64::min);
                    let hi = |k: usize| hull.iter().map(|q| q[k]).fold(f64::NEG_INFINITY, f64::max);
                    let far = (0..2).any(|k| p[k] < lo(k) - r || p[k] > hi(k) + r);
                    if far {
                        continue;
                    }
                    seg_eval(from, s, half_length_t(from, s))
                }
            };
            if dist(mid, p) <= r {
                out.push(SnapPoint {
                    p: mid,
                    kind: SnapKind::Midpoint,
                });
            }
            if let Seg::Arc { to, bulge } = *s {
                let g = arc_geom(from, to, bulge);
                let dc = dist(g.center, p);
                // only a centre within reach is kept (review of #257), each once
                if dc <= r {
                    centres.insert(g.center);
                }
                // skip quadrant trig if the entire circle is farther than r from p
                if dc <= g.radius + r {
                    // the quadrant angles strictly inside the sweep, in the arc's direction
                    let mut quads = [(0.0_f64, [0.0_f64; 2]); 4];
                    let mut nq = 0usize;
                    let arc_len = g.sweep.abs() * g.radius;
                    for q in 0..4 {
                        let ang = q as f64 * FRAC_PI_2;
                        let turned = if g.sweep > 0.0 {
                            (ang - g.a0).rem_euclid(TAU)
                        } else {
                            (g.a0 - ang).rem_euclid(TAU)
                        };
                        let along = turned * g.radius;
                        if along > SAME_MM && along < arc_len - SAME_MM {
                            let qp = [
                                g.center[0] + g.radius * ang.cos(),
                                g.center[1] + g.radius * ang.sin(),
                            ];
                            if dist(qp, p) <= r {
                                quads[nq] = (along, qp);
                                nq += 1;
                            }
                        }
                    }
                    quads[..nq].sort_by(|a, b| a.0.total_cmp(&b.0));
                    for &(_, qp) in &quads[..nq] {
                        out.push(SnapPoint {
                            p: qp,
                            kind: SnapKind::Quadrant,
                        });
                    }
                }
            }
        }
        if self.closed && !self.segs.is_empty() {
            let b = self.bounds();
            let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            if dist(c, p) <= r {
                centres.insert(c);
            }
        }
        out.extend(centres.kept.into_iter().map(|p| SnapPoint {
            p,
            kind: SnapKind::Centre,
        }));
        out
    }
}
