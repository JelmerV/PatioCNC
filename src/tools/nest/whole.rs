//! What is nested as one part: a closed outline with everything of the selection that is drawn inside it. Without this a plate would
//! lose the loose holes and engravings in it, each of which is a unit of its own to the other tools ([`align::units`]).
use super::super::align;
use super::unit::{cut_out_by, Shape};
use super::unit_shapes;
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::selection::Selection;
use crate::{nest, shapes};

/// The closed shapes of the selection, equal ones once, with the first unit they are of and the area it encloses.
#[derive(Default)]
struct Outlines {
    shapes: Vec<Shape>,
    unit: Vec<usize>,
    area: Vec<f64>,
}

/// The shapes of a unit: which of the outlines are its own, and its open ones.
#[derive(Default)]
struct Drawn {
    closed: Vec<usize>,
    open: Vec<nest::Poly>,
}

/// The parts of `sel`, each the ids of its shapes and groups, in the order of the drawing. A unit that lies inside an outline of another
/// one goes with that, and an open line with the first outline it runs over. What lies in a hole that is cut right out of the sheet is
/// a part of its own again: that is where nesting may have put it. Two equal outlines on top of each other are copies and so two parts;
/// what is in them goes with the first. `thickness`: of the sheet each unit lies on, by its box.
pub(super) fn parts(
    d: &ProjectData,
    sel: &Selection,
    thickness: impl Fn([f64; 4]) -> f64,
) -> Vec<Vec<ObjectId>> {
    let units = align::units(d, sel);
    if units.len() < 2 {
        return units;
    }
    let mut all = Outlines::default();
    let mut drawn: Vec<Drawn> = vec![];
    let mut thick: Vec<f64> = vec![];
    for (unit, ids) in units.iter().enumerate() {
        let ls = unit_shapes(d, ids);
        thick.push(shapes::bbox_many(ls.iter()).map_or(0.0, &thickness));
        drawn.push(all.add(d, unit, &ls));
    }
    // the outlines each outline lies in: a hole is in an odd number of them
    let around: Vec<Vec<usize>> = (0..all.shapes.len())
        .map(|k| {
            let holds = |&j: &usize| j != k && all.shapes[j].encloses(&all.shapes[k]);
            (0..all.shapes.len()).filter(holds).collect()
        })
        .collect();
    let cut_out: Vec<bool> = (0..all.shapes.len())
        .map(|k| {
            let (around, t) = (&around[k], thick[all.unit[k]]);
            around.len() % 2 == 1 && !cut_out_by(d, &all.shapes, around, k, t).is_empty()
        })
        .collect();
    let goes_with = |unit: usize| {
        let of = &drawn[unit];
        let in_it = |k: usize| {
            let whole = |&j: &usize| around[j].contains(&k);
            of.closed.iter().all(whole) && of.open.iter().all(|l| all.shapes[k].holds(l))
        };
        // the smallest outline of another unit around it
        let inner = (0..all.shapes.len())
            .filter(|&k| all.unit[k] != unit && in_it(k))
            .min_by(|&a, &b| all.area[a].total_cmp(&all.area[b]));
        match inner {
            Some(k) if cut_out[k] => None,
            Some(k) => Some(all.unit[k]),
            None if of.closed.is_empty() => (0..all.shapes.len())
                .find(|&k| of.open.iter().any(|l| all.shapes[k].is_entered_by(l)))
                .map(|k| all.unit[k]),
            None => None,
        }
    };
    let with: Vec<Option<usize>> = (0..units.len()).map(goes_with).collect();
    let mut out: Vec<Vec<ObjectId>> = vec![vec![]; units.len()];
    for (unit, ids) in units.into_iter().enumerate() {
        // ends at an outermost outline, as an outline only goes with a larger one
        let up = std::iter::successors(Some(unit), |&u| with[u]);
        let to = up.take(with.len()).last();
        out[to.unwrap_or(unit)].extend(ids);
    }
    out.retain(|ids| !ids.is_empty());
    out
}

/// How many closed outlines among `ls` lie in no other one.
pub(super) fn outlines(d: &ProjectData, ls: &[LoopData]) -> usize {
    let mut all = Outlines::default();
    all.add(d, 0, ls);
    let shapes = &all.shapes;
    let outermost =
        |k: &usize| (0..shapes.len()).all(|j| j == *k || !shapes[j].encloses(&shapes[*k]));
    (0..shapes.len()).filter(outermost).count()
}

impl Outlines {
    fn add(&mut self, d: &ProjectData, unit: usize, ls: &[LoopData]) -> Drawn {
        let mut of = Drawn::default();
        for l in ls {
            let Some(s) = Shape::closed(d, l) else {
                of.open.push(shapes::points(l));
                continue;
            };
            let twin = self
                .shapes
                .iter()
                .position(|o| o.encloses(&s) && s.encloses(o));
            of.closed.push(twin.unwrap_or(self.shapes.len()));
            if let Some(k) = twin {
                self.shapes[k].draw_again(s);
            } else {
                self.area.push(s.area());
                self.unit.push(unit);
                self.shapes.push(s);
            }
        }
        of
    }
}
