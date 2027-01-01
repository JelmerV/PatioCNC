//! An outline with the slot of a round cutter added to it or taken out of it: where it runs through the slot it goes round that on true
//! arcs instead, and everything else stays as it was.
use super::corners::{Cut, Done};
use super::ops::split_seg;
use super::{dist, seg_eval, Along, Contour, CrossLimits, Meet, Pt, Seg, MIN_LEN_MM};

/// What a cutter of radius `radius` (mm) cuts on a straight line between two different points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub from: Pt,
    pub to: Pt,
    pub radius: f64,
}

/// A place nearer (mm) to the edge of a slot than this is on it.
const ON_MM: f64 = 1e-7;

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

    /// Whether any of the closed `outline` lies in it or on its edge (also when that is not known).
    pub fn meets(&self, outline: &Contour) -> bool {
        let clear = |edge: Contour| {
            let met = edge.crossings(outline, CrossLimits::default(), &|| false);
            met.is_ok_and(|m| m.is_empty())
        };
        self.outside(outline.start) <= ON_MM || !self.edge().is_some_and(clear)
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

/// A place where the outline goes over the edge of the slot: on both.
#[derive(Clone, Copy)]
struct Over {
    own: Along,
    edge: Along,
    p: Pt,
}

impl Contour {
    /// This closed outline with `slot` added to the area on its left side, or on its right side when `left` is not set, or taken out of
    /// that area (`add` not set). A slot that does not meet the outline changes nothing. `None` when one outline without a hole does not say what comes of it, or the two run along each other.
    pub fn with_slot(&self, slot: &Slot, left: bool, add: bool) -> Option<Contour> {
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
            (off.abs() > ON_MM).then_some(off < 0.0)
        };
        if n == 0 {
            return (slot.outside(self.start) > 0.0).then(|| self.clone());
        }
        let inside: Vec<bool> = (0..n).map(inside).collect::<Option<_>>()?;
        let changes: Vec<usize> = (0..n)
            .filter(|&k| inside[k] != inside[(k + n - 1) % n])
            .collect();
        if changes.is_empty() {
            return (!inside[0]).then(|| self.clone());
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
        let c = self.cut_at(&done)?.contour;
        c.self_crossings(CrossLimits::default(), &|| false)
            .is_ok_and(|all| all.is_empty())
            .then_some(c)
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
