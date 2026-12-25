//! What is under a point of the drawing: the one place that decides which shape or placed Part a click takes.
//!
//! - [`edge`] is a click: the nearest visible outline within reach, loose shapes and the shapes of placed Parts alike. The inside
//!   of a closed shape is empty space, so what lies in an outline can be clicked and a selection box can start there.
//! - [`selected_inside`] is the exception for what is already selected: its inside counts too, so it can be dragged from there. Ask
//!   it only when [`edge`] finds nothing ([`target`] does both).
//! - [`stack`] is everything there, for stepping through overlapping things.
//! - [`in_box`] is what a selection box takes.
//! - [`whole_group`] is the group a click takes as a whole where it otherwise takes one shape.
//!
//! Hidden shapes, layers and instances are never found. A live-array copy of an instance stands for its original.
use crate::ids::ObjectId;
use crate::model::{LoopData, PartDef, PartInstance, ProjectData};
use crate::nesting::Defs;
use crate::parts::{shape_world, to_local};
use crate::selection::{unit_of, Selection};
use crate::shapes::{self, within_reach};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

mod area;
pub use area::in_box;

/// Two outlines this close (mm) are equally near. A placed shape's points are rounded to 1/1000 mm, so outlines that lie on each
/// other can differ by that much.
const TIE: f64 = 0.002;

/// How far (mm) a placed shape can lie from the exact transform of its Part shape: the rounding of its points, and a native
/// curve's points derived again.
const PLACING: f64 = 0.01;

/// A shape found under a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// The shape, or the Part's own shape when it is a placed one.
    pub shape: ObjectId,
    /// The top-level instance it is placed by, whatever it is nested in there; none for a loose shape.
    pub instance: Option<ObjectId>,
}

impl Hit {
    /// What a click selects: the shape, or for a placed one the whole instance, unless the step picks `features`.
    pub fn id(&self, features: bool) -> ObjectId {
        self.instance.filter(|_| !features).unwrap_or(self.shape)
    }
}

/// The top-level group that a click on `hit` selects as a whole, also where a step picks single shapes: one made with *Group* or from
/// a PutiaCNC project ([`PartDef::whole`]), whatever groups the shape is nested in there. None for a loose shape, and for a shape of a
/// Part or an imported drawing, which is picked by itself.
pub fn whole_group(d: &ProjectData, hit: &Hit) -> Option<ObjectId> {
    let top = d.instances.iter().find(|i| Some(i.id) == hit.instance)?;
    let part = d.parts.iter().find(|p| p.id == top.part)?;
    part.whole.then_some(top.id)
}

/// The nearest hit so far, and the nearest among what is selected.
struct Nearest {
    tol: f64,
    any: Option<(Hit, f64)>,
    selected: Option<(Hit, f64)>,
}

impl Nearest {
    fn new(tol: f64) -> Self {
        Self {
            tol,
            any: None,
            selected: None,
        }
    }
    /// What lies farther than this cannot change the answer.
    fn limit(&self) -> f64 {
        self.any.map_or(self.tol, |(_, d)| self.tol.min(d + TIE))
    }
    fn offer(&mut self, hit: Hit, dist: f64, selected: bool) {
        if dist > self.tol {
            return;
        }
        if self.any.is_none_or(|(_, d)| dist < d) {
            self.any = Some((hit, dist));
        }
        if selected && self.selected.is_none_or(|(_, d)| dist < d) {
            self.selected = Some((hit, dist));
        }
    }
    fn result(self) -> Option<Hit> {
        let (any, dist) = self.any?;
        Some(
            self.selected
                .filter(|(_, d)| *d <= dist + TIE)
                .map_or(any, |(hit, _)| hit),
        )
    }
}

fn pickable(p: [f64; 2], tol: f64) -> bool {
    p[0].is_finite() && p[1].is_finite() && tol >= 0.0
}

/// The nearest visible outline within `tol` mm of `p`. Of outlines equally near, one that is selected wins, then a loose shape over
/// a placed one, then the first in the project. With `features` a placed shape is selected by its own id, else by its instance's.
pub fn edge(
    d: &ProjectData,
    p: [f64; 2],
    tol: f64,
    features: bool,
    selection: &Selection,
) -> Option<Hit> {
    if !pickable(p, tol) {
        return None;
    }
    let mut near = Nearest::new(tol);
    for l in d.loops.iter().filter(|l| !d.shape_hidden(l)) {
        if shapes::bbox(l).is_some_and(|b| within_reach(p, b, near.limit())) {
            let hit = Hit {
                shape: l.id,
                instance: None,
            };
            near.offer(hit, shapes::pick_distance(l, p), selection.contains(&l.id));
        }
    }
    placed_edges(d, p, features, selection, &mut near);
    near.result()
}

/// The outlines of placed Parts within reach, offered to `near`.
fn placed_edges(
    d: &ProjectData,
    p: [f64; 2],
    features: bool,
    selection: &Selection,
    near: &mut Nearest,
) {
    let instances = placements(d);
    for pl in placed(d, &instances) {
        if !within_reach(p, pl.bbox, near.limit()) {
            continue;
        }
        // the point in the Part's own coordinates tells which shapes are worth placing
        let local = to_local(&pl.inst, p);
        for l in pl.part.loops.iter().filter(|l| !d.shape_hidden(l)) {
            if shapes::bbox(l).is_some_and(|b| within_reach(local, b, near.limit() + PLACING)) {
                let hit = Hit {
                    shape: l.id,
                    instance: Some(pl.top),
                };
                let dist = shapes::pick_distance(&shape_world(&pl.inst, l), p);
                near.offer(hit, dist, selection.contains(&hit.id(features)));
            }
        }
    }
}

/// The smallest selected closed shape around `p`: what a drag from inside the selection takes.
pub fn selected_inside(
    d: &ProjectData,
    p: [f64; 2],
    features: bool,
    selection: &Selection,
) -> Option<Hit> {
    if selection.is_empty() {
        return None;
    }
    let mut found = insides(d, p, features, |id| selection.contains(&id));
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    found.first().map(|(hit, _)| *hit)
}

/// What a press at `p` takes: the outline it touches, else the selected shape it is inside.
pub fn target(
    d: &ProjectData,
    p: [f64; 2],
    tol: f64,
    features: bool,
    selection: &Selection,
) -> Option<Hit> {
    edge(d, p, tol, features, selection).or_else(|| selected_inside(d, p, features, selection))
}

/// Every visible outline within `tol` of `p`, with its distance.
fn edges(d: &ProjectData, p: [f64; 2], tol: f64) -> Vec<(Hit, f64)> {
    let mut edges: Vec<(Hit, f64)> = Vec::new();
    for l in d.loops.iter().filter(|l| !d.shape_hidden(l)) {
        if shapes::bbox(l).is_some_and(|b| within_reach(p, b, tol)) {
            let hit = Hit {
                shape: l.id,
                instance: None,
            };
            edges.push((hit, shapes::pick_distance(l, p)));
        }
    }
    let instances = placements(d);
    for pl in placed(d, &instances) {
        if !within_reach(p, pl.bbox, tol) {
            continue;
        }
        for l in pl.part.loops.iter().filter(|l| !d.shape_hidden(l)) {
            let hit = Hit {
                shape: l.id,
                instance: Some(pl.top),
            };
            edges.push((hit, shapes::pick_distance(&shape_world(&pl.inst, l), p)));
        }
    }
    edges.retain(|(_, dist)| *dist <= tol);
    edges
}

/// The nearest visible outline within `tol` mm of `p` that `ok` accepts, for a tool that cannot use every shape: one it cannot use does
/// not hide another beside it.
pub fn edge_of(
    d: &ProjectData,
    p: [f64; 2],
    tol: f64,
    mut ok: impl FnMut(&Hit) -> bool,
) -> Option<Hit> {
    if !pickable(p, tol) {
        return None;
    }
    let mut near = edges(d, p, tol);
    near.sort_by(|a, b| a.1.total_cmp(&b.1));
    near.into_iter().map(|(hit, _)| hit).find(|hit| ok(hit))
}

/// Every selectable thing at `p`, once each (a text or a linked feature is one): first those whose outline is within `tol`, nearest
/// first, then the closed ones around the point, smallest first. Equal ones go front to back.
pub fn stack(d: &ProjectData, p: [f64; 2], tol: f64, features: bool) -> Vec<Hit> {
    if !pickable(p, tol) {
        return vec![];
    }
    let mut edges = edges(d, p, tol);
    let mut inner = insides(d, p, features, |_| true);
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for found in [&mut edges, &mut inner] {
        found.reverse();
        found.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (hit, _) in found.iter() {
            let id = hit.id(features);
            if !seen.contains(&id) {
                seen.extend(unit_of(d, &[id]));
                out.push(*hit);
            }
        }
    }
    out
}

/// Where stepping through what lies at one place has got to.
#[derive(Debug, Clone, PartialEq)]
pub struct Cycle {
    at: [f64; 2],
    /// The units there, in the order they are stepped through, each by its lowest id: which member of a text or group is nearest
    /// changes with the slightest move of the pointer.
    units: Vec<ObjectId>,
    now: usize,
}

impl Cycle {
    /// The place of the current one, from 1, and how many there are.
    pub fn count(&self) -> (usize, usize) {
        (self.now + 1, self.units.len())
    }
}

/// The next thing at `p`: the nearest first, and within `tol` of the last step the one after it. The order stays the one it started
/// with; what has gone from there is dropped and what is new comes last.
pub fn next_in_stack(
    d: &ProjectData,
    p: [f64; 2],
    tol: f64,
    features: bool,
    last: Option<Cycle>,
) -> Option<(Hit, Cycle)> {
    let hits: Vec<(ObjectId, Hit)> = stack(d, p, tol, features)
        .into_iter()
        .map(|h| {
            let id = h.id(features);
            (unit_of(d, &[id]).into_iter().min().unwrap_or(id), h)
        })
        .collect();
    let last = last.filter(|c| (c.at[0] - p[0]).hypot(c.at[1] - p[1]) <= tol);
    let (mut units, from) = last.map_or((vec![], 0), |c| (c.units, c.now + 1));
    for (unit, _) in &hits {
        if !units.contains(unit) {
            units.push(*unit);
        }
    }
    let find = |unit: &ObjectId| hits.iter().find(|(u, _)| u == unit);
    let (unit, hit) = (0..units.len())
        .filter_map(|k| units.get((from + k) % units.len()))
        .find_map(find)
        .copied()?;
    units.retain(|u| find(u).is_some());
    let now = units.iter().position(|u| *u == unit)?;
    Some((hit, Cycle { at: p, units, now }))
}

/// The visible closed shapes around `p` that `ok` accepts (by the id a click selects), with the areas of their bounding boxes.
fn insides(
    d: &ProjectData,
    p: [f64; 2],
    features: bool,
    ok: impl Fn(ObjectId) -> bool,
) -> Vec<(Hit, f64)> {
    let mut out = Vec::new();
    let mut offer = |hit: Hit, l: &LoopData| {
        let Some(b) = shapes::bbox(l) else { return };
        let boxed = p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3];
        if boxed && shapes::point_in_loop(l, p) {
            out.push((hit, (b[2] - b[0]) * (b[3] - b[1])));
        }
    };
    for l in &d.loops {
        if l.closed() && ok(l.id) && !d.shape_hidden(l) {
            let hit = Hit {
                shape: l.id,
                instance: None,
            };
            offer(hit, l);
        }
    }
    let instances = placements(d);
    for pl in placed(d, &instances) {
        if !within_reach(p, pl.bbox, 0.0) {
            continue;
        }
        for l in pl.part.loops.iter().filter(|l| l.closed()) {
            let hit = Hit {
                shape: l.id,
                instance: Some(pl.top),
            };
            if ok(hit.id(features)) && !d.shape_hidden(l) {
                offer(hit, &shape_world(&pl.inst, l));
            }
        }
    }
    out
}

/// The feature whose outline is nearest to `p` (mm), within `tol`: the Part shape's id and the instance it was picked on.
pub fn pick_feature(d: &ProjectData, p: [f64; 2], tol: f64) -> Option<(ObjectId, ObjectId)> {
    if !pickable(p, tol) {
        return None;
    }
    let mut near = Nearest::new(tol);
    placed_edges(d, p, true, &Selection::new(), &mut near);
    near.result().and_then(|h| Some((h.shape, h.instance?)))
}

/// The instance whose outline is nearest to `p` (mm), within `tol`.
pub fn pick_instance(d: &ProjectData, p: [f64; 2], tol: f64) -> Option<ObjectId> {
    pick_feature(d, p, tol).map(|(_, i)| i)
}

/// A shown placement of a Part, by an instance or nested in what one places, with a box around it in the drawing.
struct Placed<'a> {
    /// The top-level instance.
    top: ObjectId,
    inst: Cow<'a, PartInstance>,
    part: &'a PartDef,
    bbox: [f64; 4],
}

/// The instances and their array copies.
fn placements(d: &ProjectData) -> Cow<'_, [PartInstance]> {
    if d.arrays.is_empty() || d.instances.is_empty() {
        Cow::Borrowed(&d.instances)
    } else {
        let all = crate::expand::placements(d);
        Cow::Owned(all.into_iter().map(|(i, _)| i).collect())
    }
}

/// The placements that show something.
fn placed<'a>(d: &'a ProjectData, instances: &'a [PartInstance]) -> Vec<Placed<'a>> {
    if instances.is_empty() {
        return vec![];
    }
    let boxes: HashMap<ObjectId, [f64; 4]> = d
        .parts
        .iter()
        .filter_map(|part| {
            let shown = part.loops.iter().filter(|l| !d.shape_hidden(l));
            Some((part.id, shapes::bbox_many(shown)?))
        })
        .collect();
    let defs = Defs::new(d);
    let mut out = Vec::with_capacity(instances.len());
    for top in instances.iter().filter(|i| !i.hide) {
        for level in defs.levels(top) {
            let Some(local) = boxes.get(&level.part.id).filter(|_| !level.place.hide) else {
                continue;
            };
            out.push(Placed {
                top: top.id,
                bbox: placed_box(&level.place, *local),
                inst: level.place,
                part: level.part,
            });
        }
    }
    out
}

/// A box in the drawing that surely holds everything inside a Part's own `local` box, placed by `inst`.
fn placed_box(inst: &PartInstance, local: [f64; 4]) -> [f64; 4] {
    let (s, c) = inst.rot_deg.to_radians().sin_cos();
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for lx in [local[0], local[2]] {
        for ly in [local[1], local[3]] {
            let x = if inst.mirror { -lx } else { lx };
            let (wx, wy) = (inst.x + x * c - ly * s, inst.y + x * s + ly * c);
            b = [b[0].min(wx), b[1].min(wy), b[2].max(wx), b[3].max(wy)];
        }
    }
    [
        b[0] - PLACING,
        b[1] - PLACING,
        b[2] + PLACING,
        b[3] + PLACING,
    ]
}

#[cfg(test)]
mod tests;
