//! An outline with the slot of a round cutter added to it or taken out of it: where it runs through the slot it goes round that on true
//! arcs instead, and everything else stays as it was.
use super::corners::{Cornered, Cut, Done};
use super::ops::split_seg;
use super::{arc_geom, dist, seg_eval, Along, Contour, CrossLimits, Meet, Pt, Seg, MIN_LEN_MM};

/// What a cutter of radius `radius` (mm) cuts on a straight line between two different points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub from: Pt,
    pub to: Pt,
    pub radius: f64,
}

/// A place nearer (mm) to the edge of a slot than this is on it.
const ON_MM: f64 = 1e-7;
/// How far (mm) an outline may be on the other side of the edge of a slot from where the places found on both say it is.
const OVER_MM: f64 = 1e-3;

impl Slot {
    /// Its edge, counter-clockwise: a side, the half circle about `to`, the other side and that about `from`.
    fn edge(&self) -> Option<Contour> {
        let long = dist(self.from, self.to);
        let n = [
            (self.from[1] - self.to[1]) / long * self.radius,
            (self.to[0] - self.from[0]) / long * self.radius,
        ];
        let beside = |p: Pt, by: f64| [p[0] + by * n[0], p[1] + by * n[1]];
        let c = Contour::new(beside(self.from, -1.0))
            .line(beside(self.to, -1.0))
            .arc(beside(self.to, 1.0), 1.0)
            .line(beside(self.from, 1.0))
            .arc(beside(self.from, -1.0), 1.0);
        let c = c.close().ok()?;
        c.validate().is_ok().then_some(c)
    }

    /// Whether any of the closed `outline` lies in it or on its edge.
    pub fn meets(&self, outline: &Contour) -> bool {
        let all = [0.0, outline.segs.len() as f64];
        self.goes(outline, all, |out| OVER_MM - out)
    }

    /// Whether `over` of how far outside it the outline `c` runs gets above nothing (by more than a tenth of [`OVER_MM`]) anywhere on
    /// the stretch that begins at the first of `part` and is as long as the second, both in segments. This looks at the distance
    /// alone, so it does not depend on the places where the two cross being found. `over` must not change faster than the distance.
    fn goes(&self, c: &Contour, part: [f64; 2], over: impl Fn(f64) -> f64) -> bool {
        let [begin, long] = part;
        let first = begin.floor();
        let mut todo: Vec<(usize, f64, f64)> = vec![];
        let mut k = 0.0;
        while first + k < begin + long {
            let (a, b) = ((begin - first - k).max(0.0), begin + long - first - k);
            todo.push(((first + k) as usize % c.segs.len(), a, b.min(1.0)));
            k += 1.0;
        }
        while let Some((seg, a, b)) = todo.pop() {
            let (from, s) = (c.seg_from(seg), &c.segs[seg]);
            let mid = (a + b) / 2.0;
            let here = over(self.outside(seg_eval(from, s, mid)));
            if here > 0.0 {
                return true;
            }
            let more = speed(from, s) * (b - a) / 2.0;
            if here + more > 0.0 && more > OVER_MM / 10.0 {
                todo.extend([(seg, a, mid), (seg, mid, b)]);
            }
        }
        false
    }

    /// How far outside it `p` lies, negative inside.
    fn outside(&self, p: Pt) -> f64 {
        let v = [self.to[0] - self.from[0], self.to[1] - self.from[1]];
        let w = [p[0] - self.from[0], p[1] - self.from[1]];
        let t = (v[0] * w[0] + v[1] * w[1]) / (v[0] * v[0] + v[1] * v[1]);
        let t = t.clamp(0.0, 1.0);
        dist(p, [self.from[0] + t * v[0], self.from[1] + t * v[1]]) - self.radius
    }
}

/// The most a point of a segment moves (mm) for its parameter.
fn speed(from: Pt, s: &Seg) -> f64 {
    match *s {
        Seg::Line { to } => dist(from, to),
        Seg::Arc { to, bulge } => {
            let g = arc_geom(from, to, bulge);
            g.radius * g.sweep.abs()
        }
        Seg::Cubic { c1, c2, to } => 3.0 * dist(from, c1).max(dist(c1, c2)).max(dist(c2, to)),
    }
}

/// A place where the outline goes over the edge of the slot: on both.
#[derive(Clone, Copy)]
struct Over {
    own: Along,
    edge: Along,
    p: Pt,
}

impl Contour {
    /// This closed outline with `slot` added to the area on its left side, or on its right side when `left` is not set, or taken out of
    /// that area (`add` not set). `None` when the slot changes nothing, when one outline without a hole does not say what comes of it,
    /// when the two run along each other, and when the places found where they cross do not tell where the outline runs in the slot.
    pub fn with_slot(&self, slot: &Slot, left: bool, add: bool) -> Option<Cornered> {
        let edge = slot.edge()?;
        let segs = self.segs.len();
        let met = (self.crossings(&edge, CrossLimits::default(), &|| false)).ok()?;
        if met.iter().any(|m| m.kind == Meet::OverlapStart) {
            return None;
        }
        let order = |a: &Along| a.seg as f64 + a.t;
        // a meeting where a line of the edge goes over into an arc is found on either, a last digit apart
        let one = |a: &Over, b: &Over| {
            let off = (order(&a.own) - order(&b.own)).abs();
            dist(a.p, b.p) < 1e-6 && off.min(segs as f64 - off) < 1e-3
        };
        let mut over: Vec<Over> = vec![];
        for m in &met {
            let next = Over {
                own: m.a,
                edge: m.b,
                p: m.p,
            };
            if !over.last().is_some_and(|o| one(o, &next)) {
                over.push(next);
            }
        }
        if over.len() > 1 && one(&over[0], &over[over.len() - 1]) {
            over.pop();
        }
        // the stretch from each of them to the next: whether it lies in the slot
        let n = over.len();
        let inside = |k: usize| -> Option<bool> {
            let (a, b) = (order(&over[k].own), order(&over[(k + 1) % n].own));
            let long = match b > a {
                true => b - a,
                false => b - a + segs as f64,
            };
            // (of several places, the one farthest from the edge says it)
            let off = (1..16).map(|i| {
                let s = (a + long * f64::from(i) / 16.0) % segs as f64;
                let seg = (s as usize).min(segs - 1);
                slot.outside(seg_eval(
                    self.seg_from(seg),
                    &self.segs[seg],
                    s - seg as f64,
                ))
            });
            let off = off.fold(0.0, |m: f64, v| if v.abs() > m.abs() { v } else { m });
            // (all of it has to be there: a place where they cross may not have been found)
            let side = off.signum();
            let other = slot.goes(self, [a, long], |out| -side * out - OVER_MM);
            (off.abs() > ON_MM && !other).then_some(off < 0.0)
        };
        let inside: Vec<bool> = (0..n).map(inside).collect::<Option<_>>()?;
        let changes: Vec<usize> = (0..n)
            .filter(|&k| inside[k] != inside[(k + n - 1) % n])
            .collect();
        if changes.is_empty() {
            return None;
        }
        // round the slot with the area on the same side as before
        let forward = left == add;
        let mut done = vec![];
        for (i, &k) in changes.iter().enumerate().filter(|(_, &k)| inside[k]) {
            let (a, b) = (over[k], over[changes[(i + 1) % changes.len()]]);
            let along = |at: &Along| match forward {
                true => (order(at) - order(&a.edge)).rem_euclid(4.0),
                false => (order(&a.edge) - order(at)).rem_euclid(4.0),
            };
            // another stretch of the outline comes out between them
            let to = along(&b.edge);
            let between = |&j: &usize| j != k && along(&over[j].edge) < to;
            if to <= 0.0 || changes.iter().any(between) {
                return None;
            }
            let cut = |o: &Over| Cut {
                seg: o.own.seg,
                t: o.own.t,
                p: o.p,
            };
            done.push(Done {
                node: done.len(),
                corner: false,
                cuts: [self.before(cut(&a)), self.after(cut(&b))],
                join: way(&edge, a.edge, to, forward, b.p),
                limited: false,
            });
        }
        // in the order of the outline, a stretch over its first node last
        done.sort_by(|x, y| {
            let at = |c: &Cut| c.seg as f64 + c.t;
            let over = |d: &Done| at(&d.cuts[1]) < at(&d.cuts[0]);
            (over(x).cmp(&over(y))).then(at(&x.cuts[0]).total_cmp(&at(&y.cuts[0])))
        });
        let made = self.cut_at(&done)?;
        let met = (made.contour).self_crossings(CrossLimits::default(), &|| false);
        met.is_ok_and(|all| all.is_empty()).then_some(made)
    }
}

/// The segments along the edge of a slot from its place `at` over `long` (in segments), which ends at `end`.
fn way(edge: &Contour, at: Along, long: f64, forward: bool, end: Pt) -> Vec<Seg> {
    let (edge, mut seg, mut t) = match forward {
        true => (edge.clone(), at.seg, at.t),
        false => (edge.reversed().0, 3 - at.seg, 1.0 - at.t),
    };
    if t >= 1.0 {
        (seg, t) = ((seg + 1) % 4, 0.0);
    }
    let mut left = long;
    let mut out: Vec<Seg> = vec![];
    while left > 1e-12 {
        let to = (t + left).min(1.0);
        left -= to - t;
        let (mut from, mut part) = (edge.seg_from(seg), edge.segs[seg]);
        if to < 1.0 {
            part = split_seg(from, &part, to).0;
        }
        if t > 0.0 {
            let (one, two) = split_seg(from, &part, t / to);
            (from, part) = (one.to(), two);
        }
        if dist(from, part.to()) >= MIN_LEN_MM {
            out.push(part);
        }
        (seg, t) = ((seg + 1) % 4, 0.0);
    }
    if let Some(last) = out.last_mut() {
        last.set_to(end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plate whose lower side is an arc of 10 m, and a slot over its first corner.
    fn plate_and_slot() -> (Contour, Slot) {
        let c = Contour::new([0.0, 0.0])
            .arc([200.0, 0.0], 0.005)
            .line([200.0, 100.0])
            .line([0.0, 100.0])
            .line([0.0, 0.0]);
        let slot = Slot {
            from: [3.0, 3.0],
            to: [2.1, 2.1],
            radius: 3.03,
        };
        (c.close().expect("closed"), slot)
    }

    #[test]
    fn an_outline_in_a_slot_is_seen_without_the_places_where_they_cross() {
        let (c, slot) = plate_and_slot();
        let into = |part: [f64; 2]| slot.goes(&c, part, |out| -out - OVER_MM);
        let out_of = |part: [f64; 2]| slot.goes(&c, part, |out| out - OVER_MM);
        assert!(slot.meets(&c) && into([0.0, 4.0]) && out_of([0.0, 4.0]));
        assert!(into([0.9, 3.9]) && !into([0.1, 3.8]), "the stretch counts");
        assert!(into([3.9, 0.2]) && !out_of([3.999, 0.002]), "over node 0");
        let off = |by: f64| {
            let at = |p: Pt| [p[0] + by, p[1] + by];
            Slot {
                from: at(slot.from),
                to: at(slot.to),
                ..slot
            }
        };
        assert!(!off(40.0).meets(&c) && !off(-40.0).meets(&c));
        // one that clears the walls by a hundredth and one that touches them
        let near = |by: f64| Slot {
            from: [20.0, 100.0 - 3.03 - by],
            to: [40.0, 100.0 - 3.03 - by],
            ..slot
        };
        assert!(!near(0.01).meets(&c) && near(0.0).meets(&c) && near(-0.01).meets(&c));
    }

    #[test]
    fn a_slot_that_changes_nothing_gives_no_outline() {
        let (c, slot) = plate_and_slot();
        for add in [true, false] {
            let way = Slot {
                from: [100.0, 50.0],
                to: [101.0, 50.0],
                ..slot
            };
            assert!(c.with_slot(&way, true, add).is_none());
        }
    }
}
