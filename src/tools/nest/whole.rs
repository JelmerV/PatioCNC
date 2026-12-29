//! What is nested as one part: a closed outline with everything of the selection that belongs to it. Without this a plate would lose
//! the loose holes and engravings in it, each of which is a unit of its own to the other tools ([`align::units`]).
use super::super::align;
use super::unit::{clears, cut_out_by, Shape};
use super::unit_shapes;
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::shapes::linked::Feature;
use crate::tools::StopFlag;
use crate::{nest, shapes};
use std::collections::HashMap;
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
    /// Whether an operation takes away all that is in it, and not only along its edge.
    clears: Vec<bool>,
    area: Vec<f64>,
}

/// The shapes of a unit: which of the outlines are its own, and its open ones.
struct Drawn {
    closed: Vec<usize>,
    open: Vec<nest::Poly>,
    kind: Kind,
    /// Whether an operation cuts some of it, and whether one takes away all that is in it.
    cut: bool,
    clears: bool,
}

/// The parts of a selection, each the ids of its shapes and groups, in the order of the drawing.
#[derive(Default)]
pub(super) struct Parts {
    pub units: Vec<Vec<ObjectId>>,
    /// The first id of each of the loose shapes and groups that are worked into several of them. Each goes with one at most.
    pub shared: Vec<ObjectId>,
    /// What of the selection is not among them, as it stays where it is.
    pub stays: Selection,
}

/// The parts of `sel`, but not those that hold something of `fixed`, which is selected too and stays where it is: what is cut around
/// it or in it stays with it.
///
/// What lies inside a closed outline goes with it, and what is worked into a part ([`Kind::Detail`]) or an open line goes first of all
/// with a part whose edge it crosses. Some things stay parts of their own: what lies in a hole that is cut right out of the sheet, as
/// that is where nesting may have put it, and a part inside an outline that does not belong to one part: a border that nothing cuts, or
/// a pocket over several parts. Two equal outlines on top of each other are copies and so two parts; what is in them goes with the
/// first. `thickness`: of the sheet each unit lies on, by its box. `None` once `stop` is set.
pub(super) fn parts(
    d: &ProjectData,
    sel: &Selection,
    fixed: &Selection,
    thickness: impl Fn([f64; 4]) -> f64,
    stop: &StopFlag,
) -> Option<Parts> {
    let mut units = align::units(d, sel);
    if units.len() < 2 && fixed.is_empty() {
        return Some(Parts {
            units,
            ..Parts::default()
        });
    }
    let mut shapes: Vec<Vec<LoopData>> = units.iter().map(|u| unit_shapes(d, u)).collect();
    // each shape by itself: a group may hold a plug and the pocket for it, which lie in different parts
    for id in fixed {
        for l in unit_shapes(d, &[*id]) {
            units.push(vec![*id]);
            shapes.push(vec![l]);
        }
    }
    let (to, worked) = together(d, &shapes, thickness, stop)?;
    let several = |of: &Vec<usize>| of.iter().any(|k| to[*k] != to[of[0]]);
    let shared = (units.iter().zip(&worked))
        .filter(|(_, of)| several(of))
        .filter_map(|(ids, _)| ids.first().copied())
        .collect();
    let stays = staying(d, &units, fixed, &to, &worked);
    let mut out: Vec<Vec<ObjectId>> = vec![vec![]; units.len()];
    let mut left = fixed.clone();
    for (unit, ids) in units.into_iter().enumerate() {
        match stays[to[unit]] {
            true => left.extend(ids),
            false => out[to[unit]].extend(ids),
        }
    }
    out.retain(|ids| !ids.is_empty());
    Some(Parts {
        units: out,
        shared,
        stays: left,
    })
}

/// Which parts stay (by the number that `to` has for each of `units`): those with something of `fixed`, and what cannot go without
/// them, as one shape is worked into both or a linked result of the one is made from the other. A linked inlay's plug that is fixed is
/// not made anew where its pocket goes.
fn staying(
    d: &ProjectData,
    units: &[Vec<ObjectId>],
    fixed: &Selection,
    to: &[usize],
    worked: &[Vec<usize>],
) -> Vec<bool> {
    let mut stays = vec![false; units.len()];
    if fixed.is_empty() {
        return stays;
    }
    for (unit, ids) in units.iter().enumerate() {
        stays[to[unit]] |= ids.iter().any(|id| fixed.contains(id));
    }
    let of: HashMap<ObjectId, usize> = (units.iter().enumerate())
        .flat_map(|(unit, ids)| ids.iter().map(move |id| (*id, to[unit])))
        .collect();
    let mut tied: Vec<(usize, usize)> = (worked.iter().enumerate())
        .flat_map(|(unit, parts)| parts.iter().map(move |p| (to[unit], to[*p])))
        .collect();
    for l in &d.loops {
        let group = (d.groups.iter()).find(|g| Some(g.id) == l.grp && g.linked.is_some());
        let (Some(group), Some(&result)) = (group, of.get(&l.id)) else {
            continue;
        };
        if fixed.contains(&l.id) && matches!(group.linked, Some(Feature::InlayPlug { .. })) {
            continue;
        }
        let from = shapes::linked::sources_of(d, group.id);
        tied.extend(from.iter().filter_map(|s| Some((result, *of.get(s)?))));
    }
    while let Some(&(a, b)) = tied.iter().find(|(a, b)| stays[*a] != stays[*b]) {
        (stays[a], stays[b]) = (true, true);
    }
    stays
}

/// Whether the shapes `ls` of one group are several parts, not counting what is only worked into a part: a group of holes for one plate
/// stays whole. `None` once `stop` is set.
pub(super) fn several(d: &ProjectData, ls: &[LoopData], t: f64, stop: &StopFlag) -> Option<bool> {
    let edge = |l: &&LoopData| kind(d, l, t) != Kind::Detail && Shape::closed(d, l).is_some();
    if ls.iter().filter(edge).count() < 2 {
        return Some(false);
    }
    let units: Vec<Vec<LoopData>> = ls.iter().map(|l| vec![l.clone()]).collect();
    let (to, _) = together(d, &units, |_| t, stop)?;
    let mut parts: Vec<usize> = (units.iter().zip(&to))
        .filter(|(u, _)| u.iter().any(|l| edge(&l)))
        .map(|(_, to)| *to)
        .collect();
    parts.sort_unstable();
    parts.dedup();
    Some(parts.len() > 1)
}

/// Whether an outline of the shapes `ls` of a part holds several that have no operation yet, so that it may be only a border around
/// parts.
pub(super) fn has_border(d: &ProjectData, ls: &[LoopData]) -> bool {
    let mut all = Outlines::default();
    // (what nothing cuts does not depend on the thickness)
    all.add(d, 0, ls, 0.0);
    let bare = |k: &usize| all.kind[*k] == Kind::Bare;
    let every = 0..all.shapes.len();
    let in_it = |k: usize, j: &usize| *j != k && bare(j) && all.shapes[k].encloses(&all.shapes[*j]);
    (every.clone().filter(|k| all.kind[*k] != Kind::Part))
        .any(|k| every.clone().filter(|j| in_it(k, j)).count() > 1)
}

/// For each of `units` (their shapes) the number of the part it is of, which is that of the first unit in it; and the units of the parts
/// it is worked into.
fn together(
    d: &ProjectData,
    units: &[Vec<LoopData>],
    thickness: impl Fn([f64; 4]) -> f64,
    stop: &StopFlag,
) -> Option<(Vec<usize>, Vec<Vec<usize>>)> {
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
    let on = Lying::new(d, &all, around, &thick);
    let mut first: Vec<usize> = (0..units.len()).collect();
    let mut worked: Vec<Vec<usize>> = vec![];
    for (unit, of) in drawn.iter().enumerate() {
        if stopped() {
            return None;
        }
        if let Some(with) = all.goes_with(unit, of, &on) {
            let (a, b) = (first[unit], first[with]);
            for f in first.iter_mut().filter(|f| **f == a.max(b)) {
                *f = a.min(b);
            }
        }
        worked.push(all.worked_into(unit, of, &on));
    }
    Some((first, worked))
}

/// How the outlines lie in each other.
struct Lying {
    /// The outlines each lies in.
    around: Vec<Vec<usize>>,
    /// Whether it is a hole that is cut right out.
    cut_out: Vec<bool>,
    /// The smallest edge of a part or hole that is cut out around it: what it is cut from or lies in.
    home: Vec<Option<usize>>,
    /// Whether it is worked into several parts, so that it belongs to none.
    spread: Vec<bool>,
}

impl Lying {
    fn new(d: &ProjectData, all: &Outlines, around: Vec<Vec<usize>>, thick: &[f64]) -> Lying {
        let every = 0..all.shapes.len();
        let cut_out: Vec<bool> = (every.clone())
            .map(|k| {
                let t = thick[all.unit[k]];
                !around[k].is_empty() && !cut_out_by(d, &all.shapes, &around[k], k, t).is_empty()
            })
            .collect();
        let home = (every.clone())
            .map(|k| {
                let edges = around[k].iter().copied();
                all.smallest(edges.filter(|&j| cut_out[j] || all.kind[j] == Kind::Part))
            })
            .collect();
        let mut on = Lying {
            around,
            cut_out,
            home,
            spread: vec![],
        };
        on.spread = (every.clone())
            .map(|k| {
                let mut under = every
                    .clone()
                    .filter(|&p| on.is_part(all, p) && on.covers(all, k, p));
                all.kind[k] == Kind::Detail && {
                    let one = under.next().map(|p| all.unit[p]);
                    under.any(|p| Some(all.unit[p]) != one)
                }
            })
            .collect();
        on
    }

    /// Whether `k` is the outer edge of a part, and not of something cut out of one.
    fn is_part(&self, all: &Outlines, k: usize) -> bool {
        all.kind[k] == Kind::Part
            && !self.cut_out[k]
            && self.home[k].is_none_or(|h| self.cut_out[h])
    }

    /// Whether outline `k` is worked into part `p`, as it lies around it or over its edge.
    fn covers(&self, all: &Outlines, k: usize, p: usize) -> bool {
        self.goes_round(k, p, all.clears[k]) || self.crosses(all, k, p)
    }

    /// Whether outline `k` lies around part `p`. What lies in a hole that is cut out is not worked by that hole, nor by what goes round
    /// the hole, unless that takes away all that is in it.
    fn goes_round(&self, k: usize, p: usize, clears: bool) -> bool {
        let beyond = self.home[p].is_some_and(|h| self.cut_out[h] && self.around[h].contains(&k));
        self.around[p].contains(&k) && !self.cut_out[k] && (clears || !beyond)
    }

    fn crosses(&self, all: &Outlines, k: usize, p: usize) -> bool {
        let apart = k == p || self.around[k].contains(&p) || self.around[p].contains(&k);
        !apart && all.shapes[p].has_some_of(&all.shapes[k])
    }
}

impl Outlines {
    /// Adds the shapes of `unit`, on a sheet `t` mm thick.
    fn add(&mut self, d: &ProjectData, unit: usize, ls: &[LoopData], t: f64) -> Drawn {
        let mut of = Drawn {
            closed: vec![],
            open: vec![],
            kind: Kind::Detail,
            cut: false,
            clears: false,
        };
        for l in ls {
            let mut cutting = (d.ops.iter())
                .filter(|o| !o.p.air && d.op_cuts(o, l))
                .peekable();
            of.cut |= cutting.peek().is_some();
            let clears = cutting.any(clears);
            of.clears |= clears;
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
                self.clears[k] |= clears;
                if kind < self.kind[k] {
                    (self.kind[k], self.unit[k]) = (kind, unit);
                }
            } else {
                self.area.push(s.area());
                self.unit.push(unit);
                self.kind.push(kind);
                self.clears.push(clears);
                self.shapes.push(s);
            }
        }
        of
    }

    /// The smallest of these outlines.
    fn smallest(&self, of: impl Iterator<Item = usize>) -> Option<usize> {
        of.min_by(|&a, &b| self.area[a].total_cmp(&self.area[b]))
    }

    /// The outlines of other units that all of `unit` lies in.
    fn within(&self, unit: usize, of: &Drawn, on: &Lying) -> Vec<usize> {
        let holds = |k: &usize| {
            of.closed.iter().all(|j| on.around[*j].contains(k))
                && of.open.iter().all(|l| self.shapes[*k].holds(l))
        };
        (0..self.shapes.len())
            .filter(|k| self.unit[*k] != unit && holds(k))
            .collect()
    }

    /// The unit that `unit` goes with, if it is not a part of its own.
    fn goes_with(&self, unit: usize, of: &Drawn, on: &Lying) -> Option<usize> {
        // drawn again for something else that is done along it
        let again = |k: &&usize| self.unit[**k] != unit && self.kind[**k] < of.kind;
        if let Some(&k) = of.closed.iter().find(again) {
            return Some(self.unit[k]);
        }
        let within = self.within(unit, of, on);
        let around = |bare: bool| {
            let all = within.iter().copied();
            self.smallest(all.filter(|&k| (self.kind[k] == Kind::Bare) == bare && !on.spread[k]))
        };
        let own = !of.closed.is_empty() && of.kind != Kind::Detail;
        if own {
            if let Some(k) = around(false) {
                return (!on.cut_out[k]).then(|| self.unit[k]);
            }
            if of.kind == Kind::Part {
                return None;
            }
        }
        let crossed = |kind| self.crossed(unit, of, on, &within, kind);
        // the part in a hole comes before the part that the hole is in
        let mut k = self.most_of(of, crossed(Kind::Part));
        if k.is_none() {
            k = around(false);
            if k.is_some_and(|hole| self.is_round_a_part_in(hole, unit, of, on)) {
                return None;
            }
        }
        // a line may end at the edge of its part
        let touched = |k: &usize| {
            self.unit[*k] != unit
                && on.is_part(self, *k)
                && of.open.iter().any(|l| self.shapes[*k].is_entered_by(l))
        };
        k = k.or_else(|| (0..self.shapes.len()).find(touched));
        k = k.or_else(|| around(true));
        if !own {
            // a line, or a detail of what has no operation yet
            k = k.or_else(|| self.most_of(of, crossed(Kind::Bare)));
            k = k.or_else(|| crossed(Kind::Detail).next().filter(|k| !on.spread[*k]));
        }
        k.map(|k| self.unit[k])
    }

    /// Whether `of` lies around a part in `hole`, which is cut right out: that part goes with it, and neither with what the hole is in.
    fn is_round_a_part_in(&self, hole: usize, unit: usize, of: &Drawn, on: &Lying) -> bool {
        let round = |p: usize| {
            let goes = |&j: &usize| !on.spread[j] && on.goes_round(j, p, self.clears[j]);
            self.unit[p] != unit && of.closed.iter().any(goes)
        };
        on.cut_out[hole]
            && (0..self.shapes.len())
                .any(|p| on.home[p] == Some(hole) && on.is_part(self, p) && round(p))
    }

    /// Which of these outlines holds the most of `of`: the first of equal ones.
    fn most_of(&self, of: &Drawn, these: impl Iterator<Item = usize>) -> Option<usize> {
        let mut these: Vec<usize> = these.collect();
        if these.len() < 2 {
            return these.pop();
        }
        let held = |k: usize| {
            let shape = &self.shapes[k];
            let areas = of.closed.iter().map(|j| shape.area_of(&self.shapes[*j]));
            let lengths = of.open.iter().map(|l| shape.length_of(l));
            (areas.sum::<f64>(), lengths.sum::<f64>())
        };
        let held: Vec<(usize, (f64, f64))> = these.into_iter().map(|k| (k, held(k))).collect();
        let most = held.iter().min_by(|(_, a), (_, b)| {
            let areas = b.0.total_cmp(&a.0);
            areas.then(b.1.total_cmp(&a.1))
        });
        most.map(|(k, _)| *k)
    }

    /// The outlines of this kind, of another unit, that `of` is partly in. Of the edges of a part only the outer ones, and what nothing
    /// cuts goes only with a larger one.
    fn crossed<'a>(
        &'a self,
        unit: usize,
        of: &'a Drawn,
        on: &'a Lying,
        within: &'a [usize],
        kind: Kind,
    ) -> impl Iterator<Item = usize> + 'a {
        let largest = of.closed.iter().map(|j| self.area[*j]).fold(0.0, f64::max);
        let small = move |k: usize| of.kind != Kind::Bare || largest < self.area[k];
        let over = move |k: usize| {
            // some shapes of a text may lie beside it and the others in it, with none over its edge
            let partly = |&j: &usize| on.home[j] == Some(k) || on.crosses(self, j, k);
            let entered = |l: &nest::Poly| match kind {
                Kind::Part => self.shapes[k].has_some_of_line(l),
                _ => self.shapes[k].is_entered_by(l),
            };
            of.closed.iter().any(partly) || of.open.iter().any(entered)
        };
        let edge = move |k: usize| kind != Kind::Part || on.is_part(self, k);
        (0..self.shapes.len()).filter(move |&k| {
            self.unit[k] != unit
                && self.kind[k] == kind
                && edge(k)
                && small(k)
                && !within.contains(&k)
                && over(k)
        })
    }

    /// The units of the parts that a line or a detail is worked into.
    fn worked_into(&self, unit: usize, of: &Drawn, on: &Lying) -> Vec<usize> {
        if !of.cut || (!of.closed.is_empty() && of.kind != Kind::Detail) {
            return vec![];
        }
        let within = self.within(unit, of, on);
        let mut out: Vec<usize> = self.crossed(unit, of, on, &within, Kind::Part).collect();
        let around = |p: &usize| (of.closed.iter()).any(|&j| on.goes_round(j, *p, of.clears));
        out.extend((0..self.shapes.len()).filter(|p| on.is_part(self, *p) && around(p)));
        let edges = within.iter().copied();
        let edges = edges.filter(|&k| on.cut_out[k] || self.kind[k] == Kind::Part);
        out.extend(self.smallest(edges).filter(|k| !on.cut_out[*k]));
        out.into_iter().map(|k| self.unit[k]).collect()
    }
}
