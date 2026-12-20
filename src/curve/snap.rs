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
//! Crossings with other shapes are not here: the GUI finds them on the flattened points, which lie within the shape's
//! lowering tolerance of the curve.
use super::{arc_geom, dist, seg_eval, Contour, Pt, Seg};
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
        let mut out: Vec<SnapPoint> = (0..self.node_count())
            .filter_map(|n| self.node(n))
            .map(|p| SnapPoint {
                p,
                kind: SnapKind::Node,
            })
            .collect();
        let mut centres: Vec<Pt> = Vec::new();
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
            out.push(SnapPoint {
                p: mid,
                kind: SnapKind::Midpoint,
            });
            if let Seg::Arc { to, bulge } = *s {
                let g = arc_geom(from, to, bulge);
                // only a centre within reach is kept, before the duplicate check: a contour of many arcs on their own
                // circles would otherwise cost the square of their number on every frame (review of #257)
                if dist(g.center, p) <= r && !centres.iter().any(|&c| dist(c, g.center) < SAME_MM) {
                    centres.push(g.center);
                }
                // the quadrant angles strictly inside the sweep, in the arc's direction
                let mut quads: Vec<(f64, Pt)> = (0..4)
                    .map(|q| q as f64 * FRAC_PI_2)
                    .map(|ang| {
                        let turned = if g.sweep > 0.0 {
                            (ang - g.a0).rem_euclid(TAU)
                        } else {
                            (g.a0 - ang).rem_euclid(TAU)
                        };
                        let p = [
                            g.center[0] + g.radius * ang.cos(),
                            g.center[1] + g.radius * ang.sin(),
                        ];
                        (turned * g.radius, p)
                    })
                    .filter(|(along, _)| {
                        *along > SAME_MM && *along < g.sweep.abs() * g.radius - SAME_MM
                    })
                    .collect();
                quads.sort_by(|a, b| a.0.total_cmp(&b.0));
                out.extend(quads.into_iter().map(|(_, p)| SnapPoint {
                    p,
                    kind: SnapKind::Quadrant,
                }));
            }
        }
        if self.closed && !self.segs.is_empty() {
            let b = self.bounds();
            let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            if !centres.iter().any(|&k| dist(k, c) < SAME_MM) {
                centres.push(c);
            }
        }
        out.extend(centres.into_iter().map(|p| SnapPoint {
            p,
            kind: SnapKind::Centre,
        }));
        out.retain(|s| dist(s.p, p) <= r);
        out
    }
}
