//! The pieces an offset of a contour can be made of (curves everywhere plan, AC3c, contract 4): beside a line a parallel line, beside
//! an arc the arc about the same centre, both exact; beside a cubic, cubics fitted to its offset within [`FIT_TOL_MM`]; at a corner an
//! arc about it, the two sides run on to where they meet, or a straight cut.
//!
//! They are laid one after the other along the source, each saying which part of it it lies beside. Which of them the offset is made of,
//! and from where to where, the polygon kernel says ([`super::recover`]).
use super::ops::split_seg;
use super::recover::{Piece, Pieces, Source, SPECK_MM};
use super::*;
use crate::clip::OffsetJoin;
use std::f64::consts::{FRAC_PI_2, PI};

/// How far (mm) a fitted cubic may lie from the offset of the cubic it stands for.
pub const FIT_TOL_MM: f64 = 0.001;

/// Two straight sides meet in a point instead of an arc or a cut when that lies no farther than this (mm) from it: an outline of many
/// short lines then has as many beside it, not twice as many.
const MEET_MM: f64 = 0.001;

/// Turns (radians) below this get a straight cut even when a sharp corner is asked for, as the kernel does for a polyline's corners (5°).
pub(crate) const MIN_MITER_TURN: f64 = 5.0 * PI / 180.0;

/// The sharpest corner (interior angle, radians) a sharp join reaches in full; a sharper one is cut at four times the distance, as
/// `clip::offset_with_join`'s limit does.
pub(crate) fn min_miter_angle() -> f64 {
    2.0 * 0.25_f64.asin()
}

/// The turn (radians) at or below which a node is no corner.
const NO_TURN: f64 = 1e-6;

/// How often a cubic is looked at for where its offset turns back.
const LOOKS: usize = 64;
/// How often the part of a cubic that one fitted cubic stands for is halved at most.
const HALVINGS: usize = 12;

fn add(a: Pt, b: Pt, k: f64) -> Pt {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}

fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The direction to the right of `u`.
fn right_of(u: Pt) -> Pt {
    [u[1], -u[0]]
}

/// A part of a cubic's offset: where it starts, the cubic, the two parameters on the source it lies between, and how far off it is.
struct Fitted {
    from: Pt,
    seg: Seg,
    at: [f64; 2],
    off: f64,
    /// Whether the next one begins where this one ends.
    next: bool,
}

/// One segment of a contour with the distance to its right that is asked for.
struct Side<'a> {
    c: &'a Contour,
    i: usize,
    right: f64,
}

impl Side<'_> {
    fn tangent(&self, t: f64) -> Option<Pt> {
        self.c.tangent(self.i, t)
    }

    /// The point beside the parameter `t`.
    fn point(&self, t: f64) -> Option<Pt> {
        let p = self.c.eval(self.i, t)?;
        Some(add(p, right_of(self.tangent(t)?), self.right))
    }

    /// How fast the point beside `t` runs along the source's direction, as a part of the source's own speed cubed: negative where the
    /// offset turns back, because the cubic is tighter there than the distance.
    fn forward(&self, t: f64) -> f64 {
        let (Some(Seg::Cubic { c1, c2, to }), from) =
            (self.c.segs.get(self.i), self.c.seg_from(self.i))
        else {
            return 1.0;
        };
        let d = seg_deriv(from, &self.c.segs[self.i], t);
        let (a, b, e) = (sub(*c1, from), sub(*c2, *c1), sub(*to, *c2));
        let dd = [0, 1].map(|k| 6.0 * ((1.0 - t) * (b[k] - a[k]) + t * (e[k] - b[k])));
        len(d).powi(3) + self.right * cross(d, dd)
    }

    /// The parts of the cubic whose offset runs forwards.
    fn parts(&self) -> Vec<[f64; 2]> {
        let at = |k: usize| k as f64 / LOOKS as f64;
        let ahead = |t: f64| self.forward(t) > 0.0;
        // the ends are looked at a little inside: a handle that lies on its node stops the cubic there
        let look = |k: usize| ahead(at(k).clamp(1e-4, 1.0 - 1e-4));
        let turn = |mut a: f64, mut b: f64, was: bool| {
            for _ in 0..50 {
                let m = (a + b) / 2.0;
                if ahead(m) == was {
                    a = m;
                } else {
                    b = m;
                }
            }
            (a + b) / 2.0
        };
        let mut out = vec![];
        let mut since = look(0).then_some(0.0);
        for k in 0..LOOKS {
            let (was, is) = (look(k), look(k + 1));
            if was != is {
                let t = turn(at(k).max(1e-4), at(k + 1).min(1.0 - 1e-4), was);
                match since.take() {
                    Some(a) => out.push([a, t]),
                    None => since = Some(t),
                }
            }
        }
        out.extend(since.map(|a| [a, 1.0]));
        out
    }

    /// The cubic through the two points beside `a` and `b` with the source's tangents there that comes nearest the offset between them,
    /// and how far off it is.
    fn cubic(&self, a: f64, b: f64) -> Option<(Pt, Seg, f64)> {
        let (p, q) = (self.point(a)?, self.point(b)?);
        let (u, v) = (self.tangent(a)?, self.tangent(b)?);
        let middle = self.point((a + b) / 2.0)?;
        let chord = dist(p, q);
        let made = |h: f64, k: f64| Seg::Cubic {
            c1: add(p, u, h),
            c2: add(q, v, -k),
            to: q,
        };
        let mut best: Option<(Seg, f64)> = None;
        let mut try_one = |h: f64, k: f64| {
            if best.as_ref().is_some_and(|b| b.1 <= FIT_TOL_MM) {
                return;
            }
            let fine = |x: f64| x.is_finite() && x >= 0.0 && x <= 2.0 * chord;
            if !(fine(h) && fine(k)) {
                return;
            }
            let s = made(h, k);
            if let Some(off) = self.off(p, &s, a, b) {
                if best.as_ref().is_none_or(|x| off < x.1) {
                    best = Some((s, off));
                }
            }
        };
        // handles that take it through the point beside the middle: what an arc's cubic has
        let need = [0, 1].map(|k| (middle[k] - (p[k] + q[k]) / 2.0) * 8.0 / 3.0);
        let det = cross(v, u);
        if det.abs() > 1e-9 {
            // need = h u - k v
            try_one(cross(v, need) / det, cross(u, need) / det);
        }
        // and handles as fast as the offset itself runs
        let speed = |t: f64| {
            let d = len(seg_deriv(self.c.seg_from(self.i), &self.c.segs[self.i], t));
            let k = if d > 1e-9 {
                self.forward(t) / d.powi(3)
            } else {
                0.0
            };
            d * k * (b - a) / 3.0
        };
        try_one(speed(a), speed(b));
        try_one(chord / 3.0, chord / 3.0);
        best.map(|(s, off)| (p, s, off))
    }

    /// How far the cubic `s` from `p` lies from the offset between the parameters `a` and `b`: at points close together, and a little
    /// more for what lies between them.
    fn off(&self, p: Pt, s: &Seg, a: f64, b: f64) -> Option<f64> {
        const AT: usize = 16;
        let source = (self.c.seg_from(self.i), &self.c.segs[self.i]);
        let (mut most, mut t) = (0.0_f64, a);
        for k in 1..AT {
            let q = seg_eval(p, s, k as f64 / AT as f64);
            t = foot_near(
                source.0,
                source.1,
                q,
                (t + (b - a) / AT as f64).min(b),
                a,
                b,
            );
            let d = sub(q, seg_eval(source.0, source.1, t));
            let u = self.tangent(t)?;
            // off the offset to the side, and past its ends along it
            most = most.max((dot(d, right_of(u)) - self.right).hypot(dot(d, u)));
        }
        Some(most * 1.2)
    }

    /// The offset of the cubic between `a` and `b` as cubics within the tolerance.
    fn fit(&self, a: f64, b: f64, left: usize, out: &mut Vec<Fitted>) -> Option<()> {
        // a cubic that turns no more than a quarter cannot run into itself, and has one point nearest to any near it
        let turn = {
            let u = [0.0, 0.25, 0.5, 0.75, 1.0].map(|k| self.tangent(a + (b - a) * k));
            let pair = |k: usize| Some(cross(u[k]?, u[k + 1]?).atan2(dot(u[k]?, u[k + 1]?)).abs());
            pair(0)? + pair(1)? + pair(2)? + pair(3)?
        };
        let one = (turn <= FRAC_PI_2 + 1e-6)
            .then(|| self.cubic(a, b))
            .flatten();
        if let Some((from, seg, off)) = one {
            if off <= FIT_TOL_MM || (left == 0 && dist(from, seg.to()) <= 2.0 * SPECK_MM) {
                out.push(Fitted {
                    from,
                    seg,
                    at: [a, b],
                    off,
                    next: true,
                });
                return Some(());
            }
        }
        let m = (a + b) / 2.0;
        let left = left.checked_sub(1)?;
        self.fit(a, m, left, out)?;
        self.fit(m, b, left, out)
    }
}

/// The parameter in [`low`, `high`] of the point of the cubic `s` from `from` nearest `q`, near `t`.
fn foot_near(from: Pt, s: &Seg, q: Pt, mut t: f64, low: f64, high: f64) -> f64 {
    let Seg::Cubic { c1, c2, to } = *s else {
        return t;
    };
    let (a, b, c) = (sub(c1, from), sub(c2, c1), sub(to, c2));
    for _ in 0..8 {
        let u = 1.0 - t;
        let d = [0, 1].map(|k| 3.0 * (u * u * a[k] + 2.0 * u * t * b[k] + t * t * c[k]));
        let dd = [0, 1].map(|k| 6.0 * (u * (b[k] - a[k]) + t * (c[k] - b[k])));
        let w = sub(q, seg_eval(from, s, t));
        let slope = dot(d, d) - dot(w, dd);
        // beside the centre of its bend the point does not say where it belongs: the plain step then
        let slope = if slope > 0.05 * dot(d, d) {
            slope
        } else {
            dot(d, d)
        };
        if slope <= 1e-18 {
            break;
        }
        let next = (t + dot(w, d) / slope).clamp(low, high);
        if (next - t).abs() < 1e-10 {
            return next;
        }
        t = next;
    }
    t
}

/// The parameter of the point nearest `p` on a cubic that turns no more than a quarter.
pub(super) fn foot(from: Pt, s: &Seg, p: Pt) -> f64 {
    const AT: usize = 4;
    let at = |k: usize| k as f64 / AT as f64;
    let far = |t: f64| dist(seg_eval(from, s, t), p);
    let mut start = (0.0, far(0.0));
    for t in (1..=AT).map(at) {
        let d = far(t);
        if d < start.1 {
            start = (t, d);
        }
    }
    let t = foot_near(from, s, p, start.0, 0.0, 1.0);
    // the steps went astray, as beside a cubic that nearly stops: shorter ones that only come nearer then
    let fine = far(t) <= start.1 && {
        let (d, w) = (seg_deriv(from, s, t), sub(p, seg_eval(from, s, t)));
        t == 0.0 || t == 1.0 || dot(d, w).abs() <= 1e-4 * len(d)
    };
    if fine {
        t
    } else {
        super::nodes::nearest_from(from, s, p, start.0, 1.0 / AT as f64).0
    }
}

/// What lies beside one segment, before the corners are made.
fn beside(side: &Side) -> Option<Vec<Fitted>> {
    let (c, i, right) = (side.c, side.i, side.right);
    let (from, seg) = (c.seg_from(i), c.segs[i]);
    let whole = |from: Pt, seg: Seg| {
        vec![Fitted {
            from,
            seg,
            at: [0.0, 1.0],
            off: 0.0,
            next: true,
        }]
    };
    Some(match seg {
        Seg::Line { .. } => whole(
            side.point(0.0)?,
            Seg::Line {
                to: side.point(1.0)?,
            },
        ),
        Seg::Arc { to, bulge } => {
            // an arc that turns left has its right side outside
            let r = arc_geom(from, to, bulge).radius + right * bulge.signum();
            if r * 4.0 * bulge.atan().abs() <= SPECK_MM {
                return Some(vec![]);
            }
            whole(
                side.point(0.0)?,
                Seg::Arc {
                    to: side.point(1.0)?,
                    bulge,
                },
            )
        }
        Seg::Cubic { .. } => {
            let mut out = vec![];
            for [a, b] in side.parts() {
                side.fit(a, b, HALVINGS, &mut out)?;
                if let Some(last) = out.last_mut() {
                    last.next = b == 1.0;
                }
            }
            out
        }
    })
}

/// What a corner gets.
#[derive(Default)]
struct Corner {
    /// Where the straight side before it runs on to.
    before: Option<Pt>,
    /// What goes from the one side to the other. Nothing at a corner whose sides cross before it, or that is none.
    segs: Vec<Seg>,
    /// Where the straight side after it begins already.
    after: Option<Pt>,
    /// How far off this is.
    off: f64,
}

/// What the corner `v` between the directions `u` and `w` gets. `straight`: whether the side before it and the one after it are lines.
fn corner(v: Pt, u: Pt, w: Pt, right: f64, straight: [bool; 2], join: OffsetJoin) -> Corner {
    let turn = cross(u, w).atan2(dot(u, w));
    // near a reversal the sign is that of the side asked for: the offset goes round it either way
    let turn = if PI - turn.abs() < 1e-9 {
        PI * right.signum()
    } else {
        turn
    };
    let phi = turn.abs();
    if phi <= NO_TURN || turn * right <= 0.0 {
        return Corner::default();
    }
    let (a, b) = (add(v, right_of(u), right), add(v, right_of(w), right));
    let d = right.abs();
    // the two sides run on by this much, each to its own point or to one
    let run_on = |by: f64, off: f64| {
        let (x, y) = (add(a, u, by), add(b, w, -by));
        let one = dist(x, y) <= 1e-6 * d;
        let y = if one { x } else { y };
        let mut segs = vec![];
        if !straight[0] {
            segs.push(Seg::Line { to: x });
        }
        if !one {
            segs.push(Seg::Line { to: y });
        }
        if !straight[1] {
            segs.push(Seg::Line { to: b });
        }
        Corner {
            before: straight[0].then_some(x),
            segs,
            after: straight[1].then_some(y),
            off,
        }
    };
    let past = d * (1.0 / (phi / 2.0).cos() - 1.0);
    if straight == [true; 2] && phi < 0.5 && past <= MEET_MM {
        return run_on(d * (phi / 2.0).tan(), past);
    }
    let of = |s: Seg| Corner {
        segs: vec![s],
        ..Corner::default()
    };
    match join {
        OffsetJoin::Round => of(Seg::Arc {
            to: b,
            bulge: (turn / 4.0).tan(),
        }),
        OffsetJoin::Miter if phi >= MIN_MITER_TURN => {
            let most = d / (min_miter_angle() / 2.0).tan();
            let by = if PI - phi < min_miter_angle() {
                most
            } else {
                d * (phi / 2.0).tan()
            };
            run_on(by, 0.0)
        }
        _ => of(Seg::Line { to: b }),
    }
}

/// Everything that can be part of the offset of the closed contour `c` by `right` mm to the right of its direction (negative: to the
/// left), with the corners joined as `join` says. `back`: of the contour run the other way round, still naming the segments and
/// parameters of `c`. `contour` is the name of `c` in what is made ([`Source`]). `None` when a cubic could not be followed.
pub fn beside_of(
    contour: usize,
    c: &Contour,
    right: f64,
    join: OffsetJoin,
    back: bool,
) -> Option<Pieces> {
    let n = c.segs.len();
    if !c.closed || n == 0 || !right.is_finite() || right == 0.0 {
        return None;
    }
    let turned = back.then(|| c.reversed().0);
    let run = turned.as_ref().unwrap_or(c);
    let side = |i: usize| Side { c: run, i, right };
    let mut sides: Vec<Vec<Fitted>> = (0..n).map(|i| beside(&side(i))).collect::<Option<_>>()?;
    let straight = |i: usize| matches!(run.segs[i], Seg::Line { .. });
    // the corner at the start of each segment
    let mut corners: Vec<Corner> = Vec::with_capacity(n);
    for k in 0..n {
        let before = (k + n - 1) % n;
        let (Some(u), Some(w)) = (run.tangent(before, 1.0), run.tangent(k, 0.0)) else {
            corners.push(Corner::default());
            continue;
        };
        let lines = [straight(before), straight(k)];
        corners.push(corner(run.seg_from(k), u, w, right, lines, join));
    }
    // straight sides run on
    for (k, corner) in corners.iter().enumerate() {
        let (before, v) = ((k + n - 1) % n, run.seg_from(k));
        let share = |i: usize, p: Pt| {
            let d = sub(run.segs[i].to(), run.seg_from(i));
            dot(sub(p, v), d) / dot(d, d)
        };
        if let (Some(p), Some(f)) = (corner.before, sides[before].last_mut()) {
            f.seg.set_to(p);
            f.at[1] = 1.0 + share(before, p);
            f.off = f.off.max(corner.off);
        }
        if let (Some(p), Some(f)) = (corner.after, sides[k].first_mut()) {
            f.from = p;
            f.at[0] = share(k, p);
            f.off = f.off.max(corner.off);
        }
    }
    let (seg_name, node_name) = (
        |i: usize| if back { n - 1 - i } else { i },
        |k: usize| if back { (n - k) % n } else { k },
    );
    // where a side begins when nothing of its start is missing, and where it ends
    let begins = |k: usize| sides[k].first().filter(|f| f.at[0] <= 0.0).map(|f| f.from);
    let ends = |k: usize| sides[k].last().filter(|f| f.next).map(|f| f.seg.to());
    let mut out: Vec<Piece> = vec![];
    for (k, corner) in corners.iter().enumerate() {
        let (v, before) = (run.seg_from(k), (k + n - 1) % n);
        let u = run.tangent(before, 1.0);
        let beside = u.map(|u| add(v, right_of(u), right));
        let mut from = corner.before.or(beside).unwrap_or(v);
        // a cut or sharp corner is the whole of its two or four edges: beside a side that is not there its edge from the node shows
        let shows = join != OffsetJoin::Round && !corner.segs.is_empty();
        let of = Source::Corner {
            contour,
            node: node_name(k),
        };
        if shows && ends(before).is_none() {
            out.push(Piece {
                from: v,
                seg: Seg::Line { to: from },
                of,
                next: true,
                off: 0.0,
            });
        }
        for (j, s) in corner.segs.iter().enumerate() {
            let next = j + 1 < corner.segs.len() || begins(k).is_some() || shows;
            out.push(Piece {
                from,
                seg: *s,
                of,
                next,
                off: 0.0,
            });
            from = s.to();
        }
        if shows && begins(k).is_none() {
            out.push(Piece {
                from,
                seg: Seg::Line { to: v },
                of,
                next: false,
                off: 0.0,
            });
        }
        for f in &sides[k] {
            let at = if back { f.at.map(|t| 1.0 - t) } else { f.at };
            let of = Source::Side {
                contour,
                seg: seg_name(k),
                at,
            };
            out.push(Piece {
                from: f.from,
                seg: f.seg,
                of,
                next: f.next,
                off: f.off,
            });
        }
        // the last of a side is followed by its corner, or by the next side when that begins at the same place
        let after = (k + 1) % n;
        if let (Some(end), Some(last)) = (ends(k), out.last_mut()) {
            last.next = !corners[after].segs.is_empty()
                || begins(after).is_some_and(|p| dist(p, end) <= SPECK_MM);
        }
    }
    Some(Pieces::of(out).at_distance(c, right))
}

/// The same contour's own segments, as the pieces a result made of parts of it runs along: how Combine uses [`super::recover`].
pub fn along_of(contour: usize, c: &Contour, back: bool) -> Option<Pieces> {
    let n = c.segs.len();
    if !c.closed || n == 0 {
        return None;
    }
    let turned = back.then(|| c.reversed().0);
    let run = turned.as_ref().unwrap_or(c);
    let mut out = vec![];
    for i in 0..n {
        let seg = if back { n - 1 - i } else { i };
        // a cubic can run into itself: each half of it is known apart
        let parts: &[[f64; 2]] = match run.segs[i] {
            Seg::Cubic { .. } => &[[0.0, 0.5], [0.5, 1.0]],
            _ => &[[0.0, 1.0]],
        };
        for &[a, b] in parts {
            let (from, s) = part_of(run.seg_from(i), &run.segs[i], a, b);
            let at = if back { [1.0 - a, 1.0 - b] } else { [a, b] };
            let of = Source::Side { contour, seg, at };
            out.push(Piece {
                from,
                seg: s,
                of,
                next: true,
                off: 0.0,
            });
        }
    }
    Some(Pieces::of(out))
}

/// The part of `s` from `from` between two parameters, `a` before `b`: where it starts and the segment.
pub(super) fn part_of(from: Pt, s: &Seg, a: f64, b: f64) -> (Pt, Seg) {
    let (s, whole) = if b < 1.0 {
        (split_seg(from, s, b).0, b)
    } else {
        (*s, 1.0)
    };
    if a <= 0.0 {
        return (from, s);
    }
    let at = a / whole;
    let (first, rest) = split_seg(from, &s, at);
    (first.to(), rest)
}
