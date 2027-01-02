//! Every tab, chosen start and rounded corner of a project in space, on the outline that has it. This file alone knows how a project
//! stores them.
use patiocnc_core::ids::{LayerId, ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::nesting::Defs;
use patiocnc_core::shapes;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::{expand, parts};
use std::collections::BTreeSet;

pub type P = [f64; 2];

pub fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// An outline as a chain of short straight pieces, measured along its length.
#[derive(Clone, Debug)]
pub struct Line {
    pub pts: Vec<P>,
    /// The length up to each point, and with a closed one the whole at the end.
    pub along: Vec<f64>,
    pub closed: bool,
    /// Which of `pts` are nodes.
    pub nodes: Vec<usize>,
}

impl Line {
    pub fn new(pts: Vec<P>, closed: bool, nodes: Vec<usize>) -> Self {
        let mut along = vec![0.0];
        let ends = pts.iter().skip(1).chain(closed.then(|| &pts[0]));
        for (a, b) in pts.iter().zip(ends) {
            along.push(along[along.len() - 1] + far(*a, *b));
        }
        Self {
            pts,
            along,
            closed,
            nodes,
        }
    }

    pub fn of(l: &LoopData) -> Self {
        let Some(c) = l.native().map(|n| n.contour()) else {
            let pts = shapes::points(l);
            let nodes = (0..pts.len()).collect();
            return Self::new(pts, l.closed(), nodes);
        };
        let (mut pts, mut nodes) = (vec![], vec![]);
        for (k, s) in c.segs.iter().enumerate() {
            nodes.push(pts.len());
            let steps = match s {
                patiocnc_core::curve::Seg::Line { .. } => 1,
                _ => 64,
            };
            pts.extend((0..steps).filter_map(|i| c.eval(k, f64::from(i) / f64::from(steps))));
        }
        if !c.closed {
            nodes.push(pts.len());
            pts.push(c.end());
        }
        Self::new(pts, c.closed, nodes)
    }

    /// The middle of its box.
    pub fn middle(&self) -> P {
        [0, 1].map(|k| {
            let of = |f: fn(f64, f64) -> f64, from| self.pts.iter().map(|p| p[k]).fold(from, f);
            (of(f64::min, f64::INFINITY) + of(f64::max, f64::NEG_INFINITY)) / 2.0
        })
    }

    pub fn len(&self) -> f64 {
        self.along[self.along.len() - 1]
    }

    /// How far along the outline its place nearest to `p` is, and how far from `p`.
    pub fn on(&self, p: P) -> (f64, f64) {
        let mut best = (0.0, f64::INFINITY);
        for k in 0..self.along.len() - 1 {
            let (s, off) = self.on_piece(k, p);
            if off < best.1 {
                best = (s, off);
            }
        }
        best
    }

    /// When the place `s` is on a part that `new` does not have: where that ends, along this outline by the shorter way.
    pub fn end_of_gone(&self, s: f64, new: &Line) -> Option<P> {
        let end = |way: f64| {
            let mut gone = 0.0;
            while gone < self.len() {
                let p = self.at(s + way * gone);
                let off = new.on(p).1;
                if off < 0.01 {
                    return Some((gone, p));
                }
                // (as far on as that is away, there is nothing of it)
                gone += off - 0.005;
            }
            None
        };
        let ends = end(1.0).into_iter().chain(end(-1.0));
        ends.min_by(|a, b| a.0.total_cmp(&b.0)).map(|e| e.1)
    }

    /// The same on its piece `k` alone.
    fn on_piece(&self, k: usize, p: P) -> (f64, f64) {
        let (a, b) = (self.pts[k], self.pts[(k + 1) % self.pts.len()]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len2 = d[0] * d[0] + d[1] * d[1];
        let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2;
        let t = if len2 > 0.0 { t.clamp(0.0, 1.0) } else { 0.0 };
        let off = far(p, [a[0] + t * d[0], a[1] + t * d[1]]);
        (self.along[k] + t * len2.sqrt(), off)
    }

    /// Its bowed sides: how far along each begins and ends.
    pub fn bowed(&self) -> Vec<[f64; 2]> {
        let n = self.nodes.len();
        let side = |k: usize| {
            let (i, last) = (self.nodes[k], k + 1 == n);
            let j = if last {
                self.pts.len()
            } else {
                self.nodes[k + 1]
            };
            let end = if last { self.len() } else { self.along[j] };
            (j > i + 1 && (self.closed || !last)).then_some([self.along[i], end])
        };
        (0..n).filter_map(side).collect()
    }

    /// Whether two of its nodes are at `p`.
    pub fn twice(&self, p: P) -> bool {
        let at = |k: &usize| far(self.node(*k).0, p) < 1e-3;
        (0..self.nodes.len()).filter(at).count() > 1
    }

    /// How far along each of its short pieces is nearest to `p`, when that is within `within` (mm).
    pub fn beside(&self, p: P, within: f64) -> Vec<f64> {
        let pieces = (0..self.along.len() - 1).map(|k| self.on_piece(k, p));
        pieces.filter(|x| x.1 <= within).map(|x| x.0).collect()
    }

    /// Every place within `within` (mm) of `p`, one for each time the outline passes: how far along.
    pub fn passes(&self, p: P, within: f64) -> Vec<f64> {
        let mut out: Vec<(f64, f64)> = vec![];
        for k in 0..self.along.len() - 1 {
            let (t, off) = self.on_piece(k, p);
            match out.last_mut() {
                _ if off > within => {}
                Some(x) if t - x.0 < 4.0 * within => *x = if off < x.1 { (t, off) } else { *x },
                _ => out.push((t, off)),
            }
        }
        // the end of a closed one is its beginning
        if self.closed
            && out.len() > 1
            && self.len() - out[out.len() - 1].0 + out[0].0 < 4.0 * within
        {
            out.pop();
        }
        out.into_iter().map(|x| x.0).collect()
    }

    /// Whether it crosses itself or runs through one of its nodes again, its edges taken as straight.
    pub fn over_itself(&self) -> bool {
        let n = self.nodes.len();
        let node = |k: usize| self.node(k % n).0;
        let side = |a: P, b: P, p: P| {
            let of = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            of / far(a, b).max(1e-9)
        };
        let meet = |j: usize, k: usize| {
            let ([a, b], [c, d]) = ([node(j), node(j + 1)], [node(k), node(k + 1)]);
            side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
        };
        let crosses = (0..n).any(|k| (k + 2..n).any(|j| meet(k, j)));
        crosses || (0..n).any(|k| self.passes(node(k), 0.001).len() > 1)
    }

    pub fn at(&self, s: f64) -> P {
        let s = if self.closed {
            s.rem_euclid(self.len().max(1e-12))
        } else {
            s.clamp(0.0, self.len())
        };
        let last = self.along.len() - 2;
        let k = self.along.partition_point(|v| *v <= s).max(1) - 1;
        let k = k.min(last);
        let (a, b) = (self.pts[k], self.pts[(k + 1) % self.pts.len()]);
        let len = self.along[k + 1] - self.along[k];
        let t = if len > 0.0 {
            (s - self.along[k]) / len
        } else {
            0.0
        };
        [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
    }

    pub fn node(&self, k: usize) -> (P, f64) {
        (self.pts[self.nodes[k]], self.along[self.nodes[k]])
    }

    /// Twice the area within, positive counter-clockwise.
    pub fn area(&self) -> f64 {
        let next = self.pts.iter().cycle().skip(1);
        let cross = |(a, b): (&P, &P)| a[0] * b[1] - b[0] * a[1];
        self.pts.iter().zip(next).map(cross).sum()
    }

    pub fn reversed(&self) -> Self {
        let n = self.pts.len();
        let pts = self.pts.iter().rev().copied().collect();
        let nodes = self.nodes.iter().rev().map(|k| n - 1 - k).collect();
        Self::new(pts, self.closed, nodes)
    }

    pub fn moved(&self, f: impl Fn(P) -> P) -> Self {
        let pts = self.pts.iter().map(|p| f(*p)).collect();
        Self::new(pts, self.closed, self.nodes.clone())
    }
}

/// What makes the outlines of a shape again on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Maker {
    Offset,
    Fillet,
    Tile,
    Plug,
    Text,
    /// A box, finger joints or a fitted joint.
    Set,
}

/// One shape as it is cut, with the places on it.
#[derive(Clone, Debug)]
pub struct Seen {
    pub shape: ObjectId,
    /// The group on the drawing it is in.
    pub top: Option<ObjectId>,
    /// The group it is placed in, and which of the copies of the shape it is.
    pub within: Option<ObjectId>,
    pub nth: usize,
    pub line: Line,
    /// The outline as the curve that the first edit of a circle, ellipse or rounded rectangle of an older project begins with.
    pub curve: Option<Line>,
    pub native: bool,
    /// The centre of a drawn shape, and where its own axes leave its box.
    pub frame: Option<[P; 3]>,
    /// The operations it is linked to.
    pub linked: Vec<OperationId>,
    /// Only those of a closed outline: on an open one they wait.
    pub tabs: Vec<(OperationId, P)>,
    /// Those that wait on an open one.
    pub waiting: Vec<(OperationId, P)>,
    /// What cuts it.
    pub ops: Vec<OperationId>,
    /// Its name and layer.
    pub label: (String, Option<LayerId>),
    pub start: Option<P>,
    /// The corners linked fillets round.
    pub corners: Vec<P>,
    pub made_by: Option<Maker>,
    /// The shapes it follows.
    pub from: Vec<ObjectId>,
}

fn maker(g: &ShapeGroup) -> Option<Maker> {
    if g.text.is_some() {
        return Some(Maker::Text);
    }
    if g.generated.is_some() {
        return Some(Maker::Set);
    }
    Some(match g.linked.as_ref()? {
        Feature::Offset { .. } => Maker::Offset,
        Feature::Fillet { .. } => Maker::Fillet,
        Feature::Tile { .. } => Maker::Tile,
        Feature::InlayPlug { .. } => Maker::Plug,
    })
}

fn scopes(d: &ProjectData) -> impl Iterator<Item = (&Vec<LoopData>, &Vec<ShapeGroup>)> {
    std::iter::once((&d.loops, &d.groups)).chain(d.parts.iter().map(|p| (&p.loops, &p.groups)))
}

pub fn shape(d: &ProjectData, id: ObjectId) -> Option<&LoopData> {
    scopes(d).find_map(|(l, _)| l.iter().find(|l| l.id == id))
}

/// The shapes that were made from others or from settings.
pub fn made(d: &ProjectData) -> BTreeSet<ObjectId> {
    let of = |(loops, groups): (&Vec<LoopData>, &Vec<ShapeGroup>)| {
        let is = |g: i64| groups.iter().any(|x| x.id == g && maker(x).is_some());
        let made = loops.iter().filter(|l| l.grp.is_some_and(is));
        made.map(|l| l.id).collect::<Vec<_>>()
    };
    scopes(d).flat_map(of).collect()
}

/// The corners of the source `l` that linked fillets of its scope round, in the coordinates of the scope.
fn corners(l: &LoopData, groups: &[ShapeGroup]) -> Vec<P> {
    let pts = shapes::points(l);
    let mut out = vec![];
    for g in groups {
        let Some(Feature::Fillet {
            source,
            corners: Some(c),
            ..
        }) = &g.linked
        else {
            continue;
        };
        if *source == l.id {
            let at = shapes::places::points_of(l, c.iter().copied());
            out.extend(at.into_iter().map(|k| pts[k]));
        }
    }
    out
}

fn frame(l: &LoopData) -> Option<[P; 3]> {
    let p = l.primitive()?;
    let ([x, y], [w, h], place) = (p.centre(), p.axes(), p.place());
    let (s, c) = place.turn_deg.to_radians().sin_cos();
    let up = if place.mirrored { -h / 2.0 } else { h / 2.0 };
    let w = w / 2.0;
    Some([[x, y], [x + w * c, y + w * s], [x - up * s, y + up * c]])
}

/// The four sides and four round corners of a rectangle that is a polyline, which has as many points for each corner.
fn rounded(l: &LoopData) -> Option<Line> {
    let pts = shapes::points(l);
    let n = pts.len() / 4;
    (l.rc.is_some() && !l.is_native() && n > 1).then(|| {
        let ends = (0..4).flat_map(|k| [k * n, k * n + n - 1]);
        Line::new(pts, true, ends.collect())
    })
}

/// The shapes of `d` as they are cut, those that are left out included, each with its places.
pub fn seen(d: &ProjectData) -> Vec<Seen> {
    let mut all = d.clone();
    let nested = all.parts.iter_mut().flat_map(|p| &mut p.children);
    (all.instances.iter_mut().chain(nested)).for_each(|i| i.skip = false);
    all.ops.iter_mut().for_each(|o| o.p.tabs = true);
    let e = expand::for_cutting(&all);
    let defs = Defs::new(&all);
    let levels: Vec<_> = (all.instances.iter())
        .flat_map(|i| defs.levels(i))
        .collect();
    let mut out: Vec<Seen> = vec![];
    for (l, r) in e.data.loops.iter().zip(&e.provenance) {
        let line = Line::of(l);
        if line.pts.len() < 2 || l.pt.is_some() {
            continue;
        }
        let (loops, groups) = scopes(&all)
            .find(|(v, _)| v.iter().any(|l| l.id == r.shape))
            .expect("the shape it is of");
        let own = loops.iter().find(|l| l.id == r.shape).expect("there");
        let g = own.grp.and_then(|g| groups.iter().find(|x| x.id == g));
        let (mut tabs, mut waiting) = (vec![], vec![]);
        for o in &e.data.ops {
            for t in o.p.tab_pts.iter().flatten().filter(|t| t.s == l.id) {
                let on = shapes::tab_resolve(std::slice::from_ref(l), o.id, t);
                tabs.extend(on.map(|(p, _)| (o.id, p)));
                if !l.closed() {
                    let at = shapes::places::point_at(l, &t.place);
                    waiting.extend(at.map(|(p, _)| (o.id, p)));
                }
            }
        }
        let local = corners(own, groups);
        let placed = match r.within {
            None => local,
            Some(w) => (levels.iter())
                .filter(|v| v.place.id == w)
                .map(|v| (local.iter().map(|p| parts::to_world(&v.place, *p))).collect::<Vec<_>>())
                .find(|c| c.iter().all(|p| line.on(*p).1 < 0.003))
                .unwrap_or_default(),
        };
        let drawn = l.is_native() || l.rc.is_some() || l.cr.is_some() || l.el.is_some();
        let lifted = drawn.then(|| l.lifted().ok()).flatten();
        let key = |s: &&Seen| (s.shape, s.within) == (r.shape, r.within);
        let nth = out.iter().filter(key).count();
        out.push(Seen {
            shape: r.shape,
            top: r.instance,
            within: r.within,
            nth,
            curve: rounded(l)
                .or_else(|| (lifted.as_ref()).filter(|_| !l.is_native()).map(Line::of)),
            native: l.is_native(),
            frame: lifted.as_ref().and_then(frame),
            line,
            linked: l.ops.clone(),
            tabs,
            waiting,
            ops: all.cut_by(own),
            label: (own.name.clone(), own.lay),
            start: shapes::places::start_point(l),
            // (not on the copies of an array)
            corners: if nth == 0 { placed } else { vec![] },
            made_by: g.and_then(maker),
            from: (g.and_then(|g| g.linked.as_ref()))
                .map(|f| f.sources().collect())
                .unwrap_or_default(),
        });
    }
    out
}

/// What a project names that is not there: a tab, a start or a corner on nothing.
pub fn on_nothing(d: &ProjectData) -> Vec<String> {
    let mut bad = vec![];
    for (o, t) in (d.ops.iter()).flat_map(|o| o.p.tab_pts.iter().flatten().map(move |t| (o, t))) {
        if !d.loops.iter().any(|l| l.id == t.s) {
            bad.push(format!("a tab of {:?} on no shape", o.id));
        }
    }
    for p in &d.parts {
        for t in &p.tabs {
            if !p.loops.iter().any(|l| l.id == t.s) {
                bad.push(format!("a tab of group {:?} on no shape", p.id));
            }
        }
    }
    bad
}

/// The place of the outline of `l` nearest to `p`, as a chosen start.
pub fn start_at(l: &mut LoopData, p: P) {
    l.start = shapes::places::nearest(l, p);
}

/// The corners `picked` (numbers in the order of the outline) of a linked fillet of radius `mm` on `l`.
pub fn fillet(l: &LoopData, mm: f64, picked: &[usize]) -> Feature {
    Feature::Fillet {
        source: l.id,
        radius_mm: mm,
        corners: Some(l.numbers_of_nodes(&picked.iter().copied().collect())),
    }
}

/// The place of `l` nearest to `p`, as the command that sets a start takes it.
pub fn place_on(l: &LoopData, p: P) -> Option<Place> {
    shapes::places::nearest(l, p)
}
