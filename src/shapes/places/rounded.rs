//! Places on an outline with rounded corners and on the one it was made from ([`crate::model::Fillet`]), which says exactly what each
//! part of it is: what is left of a side lies where it lay, and the two halves of a corner that was cut off are the halves of its arc.
//! So a radius that is changed, or corners that are picked or let go, take every place there and back.
use super::{following, same_edges, Line, Now, NO_LENGTH_MM};
use crate::curve::{Along, Cornered};
use crate::model::{Fillet, LoopData, Place};

/// How far (mm) a node between an arc and what is left of a side may lie from that side as it is drawn.
const NEAR_MM: f64 = 0.05;

/// The outline a rounded one was made from, and how the two go along with each other.
struct Rounded {
    source: LoopData,
    made: Cornered,
}

impl Rounded {
    fn of(l: &LoopData) -> Option<Self> {
        let f = l.fillet()?;
        let made = f.built_as(l.native()?.contour())?;
        Some(Rounded {
            source: f.shape()?,
            made,
        })
    }

    /// The places both have in order, along `source` and along `l`, which it is the rounding of.
    fn knots(&self, source: &Line, l: &Line) -> Vec<[f64; 2]> {
        let along = |line: &Line, at: &Along| {
            let node = line.nodes.get(at.seg).map_or(line.len, |n| n.1);
            let end = line.nodes.get(at.seg + 1).map_or(line.len, |n| n.1);
            (node, end, node + at.t * (end - node))
        };
        let mut out: Vec<[f64; 2]> = vec![];
        for [was, now] in &self.made.knots {
            let (from, to, mut s) = along(source, was);
            let mut t = along(l, now).2;
            if was.t > 0.0 && was.t < 1.0 {
                // (a parameter of a cubic is no length)
                let near = source.on(from, to - from, l.at(t), NEAR_MM);
                s = near.map_or(s, |x| x.0);
            }
            if let Some(last) = out.last() {
                // (in order but for the place on a cubic, and each can begin at any of its nodes)
                while source.closed() && s < last[0] - NEAR_MM.min(source.len / 2.0) {
                    s += source.len;
                }
                s = s.max(last[0]);
                while l.closed() && t < last[1] - NO_LENGTH_MM {
                    t += l.len;
                }
            }
            out.push([s, t]);
        }
        out
    }

    /// Where the place `s` of one of the two outlines is on the other, `from` and `to` in `knots`.
    fn across(&self, knots: &[[f64; 2]], [a, b]: [&Line; 2], from: usize, s: f64) -> Now {
        let to = 1 - from;
        let (Some(first), Some(last)) = (knots.first(), knots.last()) else {
            return Now::Gone;
        };
        // round a closed outline, on from the first knot
        let s = match a.closed() && s < first[from] - NO_LENGTH_MM {
            true => s + a.len,
            false => s,
        };
        let next = |k: &[f64; 2]| {
            let by = [a.len, b.len];
            [0, 1].map(|i| k[i] + by[usize::from(i != from)])
        };
        let over = a.closed().then(|| next(first));
        let all: Vec<[f64; 2]> = knots.iter().copied().chain(over).collect();
        let k = all.partition_point(|x| x[from] <= s);
        let (p, q) = match (k.checked_sub(1).map(|k| all[k]), all.get(k)) {
            (Some(p), Some(q)) => (p, *q),
            (Some(p), None) | (None, Some(&p)) => (p, p),
            (None, None) => (*last, *last),
        };
        let (long, on) = (q[from] - p[from], q[to] - p[to]);
        let share = if long > 0.0 {
            (s - p[from]) / long
        } else {
            0.0
        };
        let place = b.place(p[to] + share.clamp(0.0, 1.0) * on);
        // it was on a side that is gone between two corners
        match on < NO_LENGTH_MM && long > NO_LENGTH_MM && share > 0.0 && share < 1.0 {
            true => Now::Moved(place),
            false => Now::At(place),
        }
    }

    /// The place `place` of `l` on the outline it was made from, or the other way round when `back` is not set.
    fn now(&self, l: &LoopData, place: Place, back: bool) -> Now {
        let (Some(source), Some(made)) = (Line::of(&self.source, false), Line::of(l, false)) else {
            return Now::Gone;
        };
        let knots = self.knots(&source, &made);
        let (lines, from) = match back {
            true => ([&made, &source], 1),
            false => ([&source, &made], 0),
        };
        match lines[0].along(place, false) {
            Some(s) => self.across(&knots, lines, from, s),
            None => Now::Gone,
        }
    }
}

/// [`following`] for an edit that rounded the corners of `old` or rounded them otherwise. None: it is no such edit.
pub(super) fn follow(old: &LoopData, new: &LoopData) -> Option<impl Fn(Place) -> Now> {
    let to = Rounded::of(new)?;
    let from = Rounded::of(old).filter(|from| {
        let (a, b) = (to.source.numbers(), from.source.numbers());
        a.same_outline(b)
    });
    let (old, new) = (old.clone(), new.clone());
    Some(move |place| {
        let on = match &from {
            Some(from) => from.now(&old, place, true),
            None => Now::At(place),
        };
        let (moved, on) = match on {
            Now::At(p) => (false, p),
            Now::Moved(p) => (true, p),
            Now::Gone => return Now::Gone,
        };
        let was = from.as_ref().map_or(&old, |f| &f.source);
        let now = match same_edges(was, &to.source) {
            true => Now::At(on),
            false => following(was, &to.source, |now| now(on)),
        };
        let then = match now {
            Now::At(p) => to.now(&new, p, false),
            Now::Moved(p) => match to.now(&new, p, false) {
                Now::At(p) => Now::Moved(p),
                other => other,
            },
            Now::Gone => Now::Gone,
        };
        match then {
            Now::At(p) if moved => Now::Moved(p),
            then => then,
        }
    })
}

impl Fillet {
    /// The outline it rounds, as a shape.
    fn shape(&self) -> Option<LoopData> {
        let mut l = LoopData::default();
        l.set_native(self.source().clone(), self.error_bound())
            .ok()?;
        Some(l)
    }
}
