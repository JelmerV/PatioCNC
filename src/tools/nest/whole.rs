//! What is nested as one part: a closed outline with everything of the selection that belongs to it. Without this a plate would lose
//! the loose holes and engravings in it, each of which is a unit of its own to the other tools ([`align::units`]).
use super::super::align;
use super::unit::{cut_out_by, Shape};
use super::unit_shapes;
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::tools::StopFlag;
use crate::{nest, shapes};
use std::sync::atomic::Ordering;

/// What a closed shape can be to the ones around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// The edge of a part: cut along its outside, or right through on its line.
    Part,
    /// Nothing cuts it. It may be a part whose operation is still to come, or only a line drawn around or beside the parts.
    Bare,
    /// Worked into the part it lies on: a pocket, a hole, an engraving. It may stick out over the edge, as a rabbet does.
    Detail,
}

/// The kind of shape `l`, on a sheet `t` mm thick.
fn kind(d: &ProjectData, l: &LoopData, t: f64) -> Kind {
    let mut kind = Kind::Bare;
    for o in d.ops.iter().filter(|o| !o.p.air && d.op_cuts(o, l)) {
        match o.p.kind {
            OpKind::Outside | OpKind::Plug => return Kind::Part,
            OpKind::Online if o.p.effective_depth(t) >= t - 1e-6 => return Kind::Part,
            _ => kind = Kind::Detail,
        }
    }
    kind
}

/// The closed shapes of the selection, equal ones once.
#[derive(Default)]
struct Outlines {
    shapes: Vec<Shape>,
    /// The unit each is of, and its kind there. Of equal ones the first that is most of a part.
    unit: Vec<usize>,
    kind: Vec<Kind>,
    area: Vec<f64>,
}

/// The shapes of a unit: which of the outlines are its own, and its open ones.
struct Drawn {
    closed: Vec<usize>,
    open: Vec<nest::Poly>,
    kind: Kind,
}

/// The parts of `sel`, each the ids of its shapes and groups, in the order of the drawing.
///
/// What lies inside a closed outline goes with it, and what is worked into a part ([`Kind::Detail`]) or an open line goes with a part
/// whose edge it crosses. Two things stay parts of their own: what lies in a hole that is cut right out of the sheet, as that is where
/// nesting may have put it, and a part inside an outline that nothing cuts, such as a border drawn around them all. Two equal outlines
/// on top of each other are copies and so two parts; what is in them goes with the first. `thickness`: of the sheet each unit lies on,
/// by its box. `None` once `stop` is set.
pub(super) fn parts(
    d: &ProjectData,
    sel: &Selection,
    thickness: impl Fn([f64; 4]) -> f64,
    stop: &StopFlag,
) -> Option<Vec<Vec<ObjectId>>> {
    let units = align::units(d, sel);
    if units.len() < 2 {
        return Some(units);
    }
    let shapes: Vec<Vec<LoopData>> = units.iter().map(|u| unit_shapes(d, u)).collect();
    let to = together(d, &shapes, thickness, stop)?;
    let mut out: Vec<Vec<ObjectId>> = vec![vec![]; units.len()];
    for (unit, ids) in units.into_iter().enumerate() {
        out[to[unit]].extend(ids);
    }
    out.retain(|ids| !ids.is_empty());
    Some(out)
}

/// Whether the shapes `ls` of one group are several parts, not counting what is only worked into a part: a group of holes for one plate
/// stays whole. `None` once `stop` is set.
pub(super) fn several(d: &ProjectData, ls: &[LoopData], t: f64, stop: &StopFlag) -> Option<bool> {
    let edge = |l: &&LoopData| kind(d, l, t) != Kind::Detail && Shape::closed(d, l).is_some();
    if ls.iter().filter(edge).count() < 2 {
        return Some(false);
    }
    let units: Vec<Vec<LoopData>> = ls.iter().map(|l| vec![l.clone()]).collect();
    let to = together(d, &units, |_| t, stop)?;
    let mut parts: Vec<usize> = (units.iter().zip(&to))
        .filter(|(u, _)| u.iter().any(|l| edge(&l)))
        .map(|(_, to)| *to)
        .collect();
    parts.sort_unstable();
    parts.dedup();
    Some(parts.len() > 1)
}

/// Whether an outline that nothing cuts holds several of the shapes `ls` of a part, so that it may be only a border around parts.
pub(super) fn has_border(d: &ProjectData, ls: &[LoopData]) -> bool {
    let mut all = Outlines::default();
    // (what nothing cuts does not depend on the thickness)
    all.add(d, 0, ls, 0.0);
    let bare = (all.shapes.iter().zip(&all.kind)).filter(|(_, kind)| **kind == Kind::Bare);
    let bare: Vec<&Shape> = bare.map(|(s, _)| s).collect();
    (bare.iter()).any(|k| bare.iter().filter(|j| k.encloses(j)).count() > 2)
}

/// For each of `units` (their shapes) the number of the part it is of: that of the first unit in it.
fn together(
    d: &ProjectData,
    units: &[Vec<LoopData>],
    thickness: impl Fn([f64; 4]) -> f64,
    stop: &StopFlag,
) -> Option<Vec<usize>> {
    let stopped = || stop.load(Ordering::Relaxed);
    let mut all = Outlines::default();
    let mut drawn: Vec<Drawn> = vec![];
    let mut thick: Vec<f64> = vec![];
    for (unit, ls) in units.iter().enumerate() {
        if stopped() {
            return None;
        }
        let t = shapes::bbox_many(ls.iter()).map_or(0.0, &thickness);
        drawn.push(all.add(d, unit, ls, t));
        thick.push(t);
    }
    let mut around: Vec<Vec<usize>> = vec![];
    for k in 0..all.shapes.len() {
        if stopped() {
            return None;
        }
        let holds = |&j: &usize| j != k && all.shapes[j].encloses(&all.shapes[k]);
        around.push((0..all.shapes.len()).filter(holds).collect());
    }
    // the outlines each lies in: a hole is in an odd number of them
    let cut_out: Vec<bool> = (0..all.shapes.len())
        .map(|k| {
            let (around, t) = (&around[k], thick[all.unit[k]]);
            around.len() % 2 == 1 && !cut_out_by(d, &all.shapes, around, k, t).is_empty()
        })
        .collect();
    let mut first: Vec<usize> = (0..units.len()).collect();
    for unit in 0..units.len() {
        if stopped() {
            return None;
        }
        if let Some(with) = all.goes_with(unit, &drawn[unit], &around, &cut_out) {
            let (a, b) = (first[unit], first[with]);
            for f in first.iter_mut().filter(|f| **f == a.max(b)) {
                *f = a.min(b);
            }
        }
    }
    Some(first)
}

impl Outlines {
    /// Adds the shapes of `unit`, on a sheet `t` mm thick.
    fn add(&mut self, d: &ProjectData, unit: usize, ls: &[LoopData], t: f64) -> Drawn {
        let mut of = Drawn {
            closed: vec![],
            open: vec![],
            kind: Kind::Detail,
        };
        for l in ls {
            let Some(s) = Shape::closed(d, l) else {
                of.open.push(shapes::points(l));
                continue;
            };
            let kind = kind(d, l, t);
            of.kind = of.kind.min(kind);
            let twin = (self.shapes.iter()).position(|o| o.encloses(&s) && s.encloses(o));
            of.closed.push(twin.unwrap_or(self.shapes.len()));
            if let Some(k) = twin {
                self.shapes[k].draw_again(s);
                if kind < self.kind[k] {
                    (self.kind[k], self.unit[k]) = (kind, unit);
                }
            } else {
                self.area.push(s.area());
                self.unit.push(unit);
                self.kind.push(kind);
                self.shapes.push(s);
            }
        }
        of
    }

    /// The unit that `unit` goes with, if it is not a part of its own. `around`: the outlines each outline lies in, `cut_out`: whether
    /// it is a hole that is cut out.
    fn goes_with(
        &self,
        unit: usize,
        of: &Drawn,
        around: &[Vec<usize>],
        cut_out: &[bool],
    ) -> Option<usize> {
        let other = |k: &usize| self.unit[*k] != unit;
        // drawn again for something else that is done along it
        let again = |k: &usize| other(k) && self.kind[*k] < of.kind;
        if let Some(&k) = of.closed.iter().find(|k| again(k)) {
            return Some(self.unit[k]);
        }
        let holds = |k: &usize| {
            let whole = |&j: &usize| around[j].contains(k);
            of.closed.iter().all(whole) && of.open.iter().all(|l| self.shapes[*k].holds(l))
        };
        let within: Vec<usize> = (0..self.shapes.len())
            .filter(|k| other(k) && holds(k))
            .collect();
        let smallest = |bare: bool| {
            (within.iter().copied())
                .filter(|&k| (self.kind[k] == Kind::Bare) == bare)
                .min_by(|&a, &b| self.area[a].total_cmp(&self.area[b]))
        };
        let own = !of.closed.is_empty() && of.kind != Kind::Detail;
        if let Some(k) = smallest(false) {
            return (!own || !cut_out[k]).then(|| self.unit[k]);
        }
        if of.closed.is_empty() || of.kind != Kind::Part {
            if let Some(k) = self.crossed(unit, of, around, Kind::Part) {
                return Some(self.unit[k]);
            }
            if let Some(k) = smallest(true) {
                return Some(self.unit[k]);
            }
        }
        // a line, or a detail of what has no operation yet
        let mut rest = [Kind::Bare, Kind::Detail].into_iter().filter(|_| !own);
        rest.find_map(|kind| self.crossed(unit, of, around, kind))
            .map(|k| self.unit[k])
    }

    /// The first outline of this kind, of another unit, whose edge `of` crosses. What nothing cuts goes only with a larger one.
    fn crossed(&self, unit: usize, of: &Drawn, around: &[Vec<usize>], kind: Kind) -> Option<usize> {
        let area = |k: &usize| self.area[*k];
        let small = |k: &usize| {
            of.kind != Kind::Bare || of.closed.iter().map(area).fold(0.0, f64::max) < area(k)
        };
        let over = |k: &usize| {
            let apart = |j: &usize| around[*j].contains(k) || around[*k].contains(j);
            let meets = |j: &&usize| !apart(j) && self.shapes[*k].meets(&self.shapes[**j]);
            of.closed.iter().any(|j| meets(&j))
                || of.open.iter().any(|l| self.shapes[*k].is_entered_by(l))
        };
        (0..self.shapes.len())
            .find(|k| self.unit[*k] != unit && self.kind[*k] == kind && small(k) && over(k))
    }
}
