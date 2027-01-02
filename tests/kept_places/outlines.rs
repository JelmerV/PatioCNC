//! The edits that change the outline of a shape, each at a random place of a random shape.
use super::cut::Cut;
use super::did::Did;
use super::drawing::{self, closed, nodes, sharp, values, Rng};
use super::loops;
use super::made;
use super::seen::{self, far, shape, Line, Seen, P};
use super::Stage;
use patiocnc_core::commands::{self, curves, drawing as points, generate, linked, tools, trim};
use patiocnc_core::curve::primitive::PrimitiveValue;
use patiocnc_core::curve::{Contour, JoinEnds, NodeType, SegType};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::*;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::tools::{clean, combine, corners, offset, to_curve, ShapeTool, ToolContext};
use std::collections::{BTreeSet, HashMap};

/// The node of shape `id` at `from` went to `to`.
fn node_moved(id: ObjectId, from: P, to: P) -> Did {
    let of = move |s: &Seen| s.shape == id;
    Did::moved(of, move |p| if far(p, from) < 1e-6 { to } else { p })
}

impl Stage {
    /// A loose shape that `ok` accepts, not one that follows something.
    fn one(&mut self, ok: impl Fn(&LoopData) -> bool) -> Option<ObjectId> {
        let d = self.doc.data();
        let made = seen::made(d);
        let fits = |l: &&LoopData| !made.contains(&l.id) && l.pt.is_none() && ok(l);
        let all: Vec<ObjectId> = d.loops.iter().filter(fits).map(|l| l.id).collect();
        self.r.of(&all)
    }
    fn curve(&mut self) -> Option<(ObjectId, Contour)> {
        let id = self.one(LoopData::is_native)?;
        let c = curves::contour_of(&self.doc, id)?.clone();
        Some((id, c))
    }
    fn polyline(&mut self) -> Option<(ObjectId, LoopData)> {
        let plain = |l: &LoopData| !l.is_native() && l.pts.len() / 2 < 12;
        let id = self.one(plain)?;
        Some((id, shape(self.doc.data(), id)?.clone()))
    }
    /// A small step, never none.
    fn step(&mut self) -> P {
        let v = |r: &mut Rng| r.from(0.7, 3.0) * if r.chance(2) { 1.0 } else { -1.0 };
        [v(&mut self.r), v(&mut self.r)]
    }

    pub fn tool(&mut self, t: &dyn ShapeTool, set: &[(&str, FieldValue)], sel: Selection) -> bool {
        self.doc.set_selection(sel);
        let ctx = ToolContext::of(&self.doc);
        if t.available(&ctx).is_err() {
            return false;
        }
        let Ok(plan) = t.plan(&ctx, &values(t, set)) else {
            return false;
        };
        self.said |= !plan.notes.is_empty();
        tools::commit(&mut self.doc, &plan).is_ok()
    }

    /// One to three things on the drawing, whole texts and features.
    pub fn some(&mut self) -> Selection {
        if let Some(sel) = self.sets.clone() {
            return sel;
        }
        let d = self.doc.data();
        let all: Vec<ObjectId> = (d.loops.iter().map(|l| l.id))
            .chain(d.instances.iter().map(|i| i.id))
            .collect();
        let n = 1 + self.r.below(3);
        let some: Vec<ObjectId> = (0..n).filter_map(|_| self.r.of(&all)).collect();
        let d = self.doc.data();
        (some.iter())
            .flat_map(|id| patiocnc_core::selection::unit_of(d, &[*id]))
            .collect()
    }
}

pub fn drag_node(s: &mut Stage) -> Option<Did> {
    let (id, c) = s.curve()?;
    let n = s.r.below(c.node_count());
    let (from, by) = (c.node(n)?, s.step());
    let to = |k: f64| [from[0] + by[0] * k, from[1] + by[1] * k];
    // there, too far, and back
    for k in [0.4, 2.0, 1.0] {
        if let Ok(new) = c.with_node(n, to(k)) {
            curves::set_contour(&mut s.doc, id, new, true).ok()?;
        }
    }
    s.doc.end_continuous();
    let now = curves::contour_of(&s.doc, id)?.node(n)?;
    Some(node_moved(id, from, now))
}

pub fn split_seg(s: &mut Stage) -> Option<Did> {
    let (id, c) = s.curve()?;
    let new = c.split(s.r.below(c.segs.len()), s.r.from(0.2, 0.8)).ok()?.0;
    curves::set_contour(&mut s.doc, id, new, false).ok()?;
    Some(Did::edit().named("curves::set_contour (a node added)"))
}

pub fn seg_kinds(s: &mut Stage) -> Option<Did> {
    let (id, c) = s.curve()?;
    let n = BTreeSet::from([s.r.below(c.node_count())]);
    let kind = s.r.of(&[SegType::Line, SegType::Cubic, SegType::Arc])?;
    curves::set_seg_kinds(&mut s.doc, id, &n, kind).ok()?;
    Some(Did::edit())
}

pub fn node_types(s: &mut Stage) -> Option<Did> {
    let (id, c) = s.curve()?;
    let n = BTreeSet::from([s.r.below(c.node_count())]);
    curves::set_node_types(&mut s.doc, id, &n, NodeType::Smooth).ok()?;
    Some(Did::edit())
}

pub fn delete_nodes(s: &mut Stage) -> Option<Did> {
    let (id, c) = s.curve()?;
    let n = s.r.below(c.node_count());
    let gone = BTreeSet::from([n, (n + s.r.below(2)) % c.node_count()]);
    let refit = s.r.chance(2);
    curves::delete_nodes(&mut s.doc, id, &gone, refit).ok()?;
    Some(Did::edit())
}

pub fn delete_segment(s: &mut Stage) -> Option<Did> {
    let (id, c) = s.curve()?;
    curves::delete_segment(&mut s.doc, id, s.r.below(c.segs.len())).ok()?;
    Some(Did::pieces_of(id))
}

pub fn break_at_node(s: &mut Stage) -> Option<Did> {
    let (id, c) = s.curve()?;
    curves::break_at_node(&mut s.doc, id, s.r.below(c.node_count())).ok()?;
    Some(Did::pieces_of(id))
}

/// A closed curve is broken and its ends are joined again: its tabs waited, and are where they were.
pub fn join_nodes(s: &mut Stage) -> Option<Did> {
    let (id, c) = s.curve()?;
    let mut end = c.segs.len();
    if c.closed {
        curves::break_at_node(&mut s.doc, id, s.r.below(c.node_count())).ok()?;
        end = curves::contour_of(&s.doc, id)?.segs.len();
    }
    curves::join_nodes(&mut s.doc, (id, 0), (id, end), JoinEnds::Line).ok()?;
    // (opened, the start is automatic again, and one chosen before is said to be gone)
    Some(Did::edit().opened())
}

pub fn reverse(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    curves::reverse_curves(&mut s.doc, &sel).ok()?;
    Some(Did::edit())
}

pub fn to_polylines(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    curves::convert_to_polylines(&mut s.doc, &sel).ok()?;
    Some(Did::edit())
}

pub fn to_curves(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let recognise = s.r.chance(2).then_some(0.05);
    curves::convert_to_curves(&mut s.doc, &sel, recognise).ok()?;
    Some(Did::edit())
}

pub fn to_paths(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    curves::convert_to_paths(&mut s.doc, &sel).ok()?;
    Some(Did::edit())
}

pub fn primitive_value(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let v = s.r.from(20.0, 45.0);
    let value = match s.r.below(3) {
        0 => PrimitiveValue::Width(v),
        1 => PrimitiveValue::Height(v),
        _ => PrimitiveValue::Radius(s.r.of(&[0.0, 2.5, 7.0, 40.0])?),
    };
    let drag = s.r.chance(2);
    curves::set_primitive_value(&mut s.doc, &sel, value, drag).ok()?;
    s.doc.end_continuous();
    Some(match value {
        PrimitiveValue::Radius(_) => {
            (Did::edit().sized()).named("curves::set_primitive_value (radius)")
        }
        _ => Did::edit().sized(),
    })
}

/// Another number of corners is rule 6.
pub fn primitive_corners(s: &mut Stage) -> Option<Did> {
    let id = s.one(|l| l.primitive().is_some_and(|p| !p.outer_corners().is_empty()))?;
    let value = match s.r.below(2) {
        0 => PrimitiveValue::Corners(3 + s.r.below(9) as u32),
        _ => PrimitiveValue::Ratio(s.r.of(&[None, Some(0.4)])?),
    };
    curves::set_primitive_value(&mut s.doc, &[id].into(), value, false).ok()?;
    let did = Did::edit().again([id].into(), made::first_corner);
    Some(did.named("curves::set_primitive_value (corners)"))
}

pub fn move_points(s: &mut Stage) -> Option<Did> {
    let (id, l) = s.polyline()?;
    let k = s.r.below(l.pts.len() / 2);
    let by = s.step();
    let from = shapes::points(&l)[k];
    if shapes::points(&l).iter().filter(|p| **p == from).count() > 1 {
        // which of the two went is not to be seen
        return None;
    }
    for f in [0.5, 1.0] {
        points::edit_points(&mut s.doc, id, true, |now| {
            shapes::move_points(now, &BTreeSet::from([k]), by[0] * f, by[1] * f);
        })
        .ok()?;
    }
    s.doc.end_continuous();
    let now = shapes::points(shape(s.doc.data(), id)?)[k];
    Some(node_moved(id, from, now))
}

pub fn insert_point(s: &mut Stage) -> Option<Did> {
    let (id, l) = s.polyline()?;
    let line = seen::Line::of(&l);
    let p = line.at(s.r.unit() * line.len());
    points::edit_points(&mut s.doc, id, false, |l| {
        shapes::insert_point(l, p, 1.0);
    })
    .ok()?;
    Some(Did::edit().named("drawing::edit_points (a point added)"))
}

pub fn delete_points(s: &mut Stage) -> Option<Did> {
    let (id, l) = s.polyline()?;
    let k = s.r.below(l.pts.len() / 2);
    points::edit_points(&mut s.doc, id, false, |l| {
        shapes::delete_points(l, &BTreeSet::from([k]));
    })
    .ok()?;
    Some(Did::edit().named("drawing::edit_points (points deleted)"))
}

pub fn simplify(s: &mut Stage) -> Option<Did> {
    let id = s.one(|l| !l.is_native() && l.pts.len() > 40)?;
    let mut l = shape(s.doc.data(), id)?.clone();
    shapes::simplify(&mut l, 0.1);
    points::replace_shape(&mut s.doc, l).ok()?;
    Some(Did::edit())
}

/// Another outline in the place of a shape, that says nothing of the nodes it had: every tab moves along it, which is told.
pub fn replaced(s: &mut Stage) -> Option<Did> {
    let id = s.one(LoopData::closed)?;
    let mut l = shape(s.doc.data(), id)?.clone();
    if seen::Line::of(&l).over_itself() {
        // which time it passes there a tab is on is not to be seen
        return None;
    }
    let b = shapes::bbox(&l)?;
    // (with as many corners it could be the same outline with all of them moved)
    let n = if l.pts.len() == 18 { 10 } else { 9 };
    let v = drawing::corners(&mut s.r, [b[2] + 90.0, b[3] + 90.0], n);
    l.drop_native();
    (l.rc, l.cr, l.el, l.fj) = (None, None, None, None);
    l.pts = shapes::new_poly(&v, true, None)?.pts;
    points::replace_shape(&mut s.doc, l).ok()?;
    Some(Did::edit().again([id].into(), made::round).moves())
}

fn corner_tool(s: &mut Stage, corner: &'static str) -> Option<bool> {
    let sel = if s.r.chance(5) {
        let id = loops::closing_twice(s)?;
        s.settled();
        loops::holder(s, id)
    } else {
        s.some()
    };
    let mm = FieldValue::Length(s.r.from(0.5, 3.0));
    let set = [
        (corners::CORNER, FieldValue::Choice(corner)),
        (corners::RADIUS, mm.clone()),
        (corners::DISTANCE, mm),
        (corners::CUTTER, FieldValue::Choice(corners::FROM_SIZE)),
    ];
    let set = if corner == corners::DOGBONE {
        &set[..]
    } else {
        &set[..3]
    };
    Some(s.tool(&corners::CORNERS_TOOL, set, sel))
}

pub fn fillet(s: &mut Stage) -> Option<Did> {
    corner_tool(s, corners::FILLET)?;
    Some(Did::edit().sized().recut().named("tool corners (fillet)"))
}

pub fn chamfer(s: &mut Stage) -> Option<Did> {
    corner_tool(s, corners::CHAMFER)?;
    Some(Did::edit().sized().recut().named("tool corners (chamfer)"))
}

pub fn dogbone(s: &mut Stage) -> Option<Did> {
    corner_tool(s, corners::DOGBONE)?;
    // how many there are is not about tabs and starts
    s.said = false;
    let gone = s.gone();
    Some(
        Did::edit()
            .joined(gone)
            .recut()
            .named("tool corners (dogbone)"),
    )
}

/// Fillet of the points picked in Edit points.
pub fn fillet_points(s: &mut Stage) -> Option<Did> {
    let (id, l) = s.polyline()?;
    let picked: BTreeSet<usize> = sharp(&mut s.r, &l, 2.0).into_iter().collect();
    s.doc.set_selection([id].into());
    let at = patiocnc_core::tools::Points {
        shape: id,
        picked: &picked,
    };
    let ctx = ToolContext {
        points: Some(at),
        ..ToolContext::of(&s.doc)
    };
    let t = &corners::CORNERS_TOOL;
    let set = [(corners::RADIUS, FieldValue::Length(2.0))];
    let plan = t.plan(&ctx, &values(t, &set)).ok()?;
    s.said |= !plan.notes.is_empty();
    tools::commit_at(&mut s.doc, &plan, Some(at)).ok()?;
    Some(Did::edit().recut())
}

pub fn offsets(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let keep = s.r.chance(2);
    let way = s.r.of(&[offset::INWARD, offset::OUTWARD])?;
    let by = s.r.from(0.5, 3.0);
    let set = [
        (offset::DISTANCE, FieldValue::Length(by)),
        (offset::DIRECTION, FieldValue::Choice(way)),
        (offset::KEEP, FieldValue::Bool(keep)),
    ];
    s.tool(&offset::OFFSET, &set, sel.clone());
    // what it says of its own is not about tabs and starts
    s.said = false;
    Some(offset_did(keep, sel, by))
}

fn offset_did(keep: bool, of: Selection, by: f64) -> Did {
    match keep {
        true => Did::edit().named("offset (originals kept)"),
        false => (Did::edit().beside(of, by)).named("offset (without the originals)"),
    }
}

pub fn modify_offset(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let keep = s.r.chance(2);
    let by = s.r.from(0.5, 3.0);
    commands::modify::offset(&mut s.doc, &sel, by, keep).ok()?;
    Some(offset_did(keep, sel, by))
}

/// Clean up of the whole drawing with one shape on it twice, or of only the second of the two.
pub fn clean_up(s: &mut Stage) -> Option<Did> {
    let mut sel = Selection::new();
    if let Some(id) = s.one(|l| l.closed()) {
        let mut twin = shape(s.doc.data(), id)?.clone();
        twin.start = None;
        let twin = commands::add_shapes(&mut s.doc, None, vec![twin])
            .ok()?
            .value;
        drawing::mark(&mut s.doc, &mut s.r, twin[0]);
        if s.r.chance(3) {
            sel.extend(twin);
        }
        s.settled();
    }
    let simplify = s.r.chance(2);
    let set = [
        (clean::JOIN, FieldValue::Bool(true)),
        (clean::DUPLICATES, FieldValue::Bool(true)),
        (clean::SIMPLIFY, FieldValue::Bool(simplify)),
    ];
    s.tool(&clean::CLEAN, &set, sel);
    // what it says of its own is not about tabs and starts
    s.said = false;
    // one of two shapes on each other, and paths that were joined
    let gone = s.gone();
    Some(Did::edit().taken_over(gone).named(match simplify {
        true => "tool clean (simplify)",
        false => "tool clean",
    }))
}

pub fn combined(s: &mut Stage) -> Option<Did> {
    let id = s.one(LoopData::closed)?;
    let c = s.r.of(&nodes(s.doc.data(), id))?;
    let ids = commands::add_shapes(&mut s.doc, None, vec![shapes::new_circle(c, 6.0, None)]);
    let other = ids.ok()?.value[0];
    s.settled();
    let how =
        s.r.of(&[combine::UNION, combine::SUBTRACT, combine::INTERSECT])?;
    s.tool(
        &combine::COMBINE,
        &[(combine::OP, FieldValue::Choice(how))],
        [id, other].into(),
    );
    Some(Did::edit())
}

pub fn tool_to_curve(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let set = [(to_curve::RECOGNISE, FieldValue::Bool(s.r.chance(2)))];
    s.tool(&to_curve::TO_CURVE, &set, sel);
    Some(Did::edit())
}

/// A click of Trim on a shape, loose or in a group, that a new line or circle crosses at two places, or on that one.
pub fn trimmed(s: &mut Stage) -> Option<Did> {
    if s.r.chance(4) {
        let id = match s.r.chance(3) {
            true => loops::closing_twice(s)?,
            false => loops::crossing_itself(s)?,
        };
        s.settled();
        return clicked(s, id).map(|cut| Did {
            cut: Some(cut),
            ..Did::pieces_of(id)
        });
    }
    let arch = s.r.chance(3).then(|| flat_or_round(s)).flatten();
    let d = s.doc.data();
    let made = seen::made(d);
    let view = trim::in_view(&s.doc).to_vec();
    let fits = |l: &&LoopData| {
        let open = |id| !matches!(trim::from_group(&s.doc, id), Some(Err(_)));
        !made.contains(&l.id) && l.pt.is_none() && l.arr.is_none() && open(l.id)
    };
    let all: Vec<&LoopData> = view.iter().filter(fits).collect();
    let arch = all.iter().find(|l| Some(l.id) == arch).copied();
    let l = arch.or_else(|| s.r.of(&all))?;
    let line = Line::of(l);
    let [a, b] = [0, 1].map(|_| line.at(s.r.unit() * line.len()));
    let apart = far(a, b);
    if apart < 2.0 {
        return None;
    }
    let along = |k: f64| [0, 1].map(|i| a[i] + k * (b[i] - a[i]));
    let over = s.r.from(3.0, 20.0) / apart;
    let wall = if arch.is_some() && !s.r.chance(4) || s.r.chance(6) {
        // (a hole on it)
        let by = [0, 1].map(|_| s.r.from(-1.0, 1.0));
        Contour::circle_of([a[0] + by[0], a[1] + by[1]], s.r.from(2.0, 12.0)).ok()?
    } else if arch.is_some() || s.r.chance(2) {
        let bend = if s.r.chance(2) {
            s.r.from(-0.03, 0.03)
        } else {
            0.0
        };
        let (from, to) = (along(-over), along(1.0 + over));
        match bend == 0.0 {
            true => Contour::new(from).line(to),
            false => Contour::new(from).arc(to, bend),
        }
    } else {
        let by = s.r.from(-apart, apart);
        let middle = along(0.5);
        let c = [
            middle[0] - by * (b[1] - a[1]) / apart,
            middle[1] + by * (b[0] - a[0]) / apart,
        ];
        Contour::circle_of(c, far(c, a)).ok()?
    };
    let mut new = LoopData::default();
    new.set_native(wall, None).ok()?;
    if s.r.chance(3) {
        new.drop_native();
    }
    // (cut alike, the two can become one)
    new.ops = if s.r.chance(3) { vec![] } else { l.ops.clone() };
    // (where the wall meets it, and the ends of an open one)
    let mut l_ends = vec![a, b];
    if !l.closed() {
        l_ends.extend([line.at(0.0), line.at(0.0), line.at(line.len())]);
    }
    let (mut id, l_ops) = (l.id, l.ops.clone());
    let wall = commands::add_shapes(&mut s.doc, None, vec![new])
        .ok()?
        .value;
    let wall = *wall.first()?;
    drawing::mark(&mut s.doc, &mut s.r, wall);
    // others that end where it ends, which is no cut, or at a place where it may be cut
    let (own, mut beside) = (l_ends, vec![]);
    for _ in 0..s.r.below(4) {
        let p = s.r.of(&own)?;
        let to = [0, 1].map(|i| p[i] + s.r.from(-40.0, 40.0));
        let c = match s.r.chance(2) {
            true => Contour::new(p).arc(to, s.r.from(-1.5, 1.5)),
            false => Contour::new(to).line(p),
        };
        let mut new = LoopData::default();
        if new.set_native(c, None).is_err() {
            continue;
        }
        if s.r.chance(3) {
            new.drop_native();
        }
        new.ops = l_ops.clone();
        new.name = format!("beside {}", beside.len());
        beside.push(new);
    }
    if !beside.is_empty() {
        commands::add_shapes(&mut s.doc, None, beside).ok()?;
    }
    for _ in 0..1 + s.r.below(3) {
        // with something on both, also while a path is open
        for id in [id, wall] {
            drawing::waiting(&mut s.doc, &mut s.r, id);
        }
        s.settled();
        let was = id;
        let cut = Some(clicked(s, id)?);
        if s.r.chance(2) || id == wall {
            return Some(Did {
                cut,
                ..Did::pieces_of(was)
            });
        }
        // next the new shape, which the pieces can close
        id = wall;
    }
    None
}

/// A click of Trim somewhere on shape `id`.
fn clicked(s: &mut Stage, id: ObjectId) -> Option<Cut> {
    let view = trim::in_view(&s.doc).to_vec();
    let t = view.iter().position(|l| l.id == id)?;
    let line = Line::of(&view[t]);
    let at = line.at(s.r.unit() * line.len());
    let shape = match trim::from_group(&s.doc, id) {
        Some(l) => l.ok()?,
        None => view[t].clone(),
    };
    let plan = patiocnc_core::trim::plan_trim(&shape, &view, t, at).ok()?;
    let red = plan.remove.clone();
    trim::trim(&mut s.doc, id, plan).ok()?;
    Some(Cut { at, red })
}

/// A new shape: the arched top of a door, which is a very flat arc, alone or on its two posts, or a plate with round corners.
fn flat_or_round(s: &mut Stage) -> Option<ObjectId> {
    let ops = s.r.of(&s.doc.data().loops)?.ops.clone();
    let at = [s.r.from(-200.0, 400.0), s.r.from(-200.0, 400.0)];
    // (the judge follows places along short straight pieces, which are too coarse for it on a much larger one)
    let w = s.r.from(150.0, 900.0);
    let to = |x: f64, y: f64| [at[0] + x, at[1] + y];
    let bend = if s.r.chance(2) { 1.0 } else { -1.0 } * 0.004 * 20f64.powf(s.r.unit());
    let c = match s.r.below(3) {
        0 => Contour::new(to(0.0, 0.0)).arc(to(w, 0.0), bend),
        1 => {
            let c = Contour::new(to(0.0, 0.0))
                .line(to(w, 0.0))
                .line(to(w, 300.0));
            c.arc(to(0.0, 300.0), bend).close().ok()?
        }
        _ => {
            let l = shapes::new_rect(to(0.0, 0.0), to(w, 120.0), s.r.from(1.0, 50.0), None);
            l.outline()?.into_owned()
        }
    };
    let mut new = LoopData::default();
    new.set_native(c, None).ok()?;
    new.ops = ops;
    let id = *commands::add_shapes(&mut s.doc, None, vec![new])
        .ok()?
        .value
        .first()?;
    drawing::mark(&mut s.doc, &mut s.r, id);
    Some(id)
}

pub fn extended(s: &mut Stage) -> Option<Did> {
    let id = s.one(|l| !l.closed())?;
    let ends = nodes(s.doc.data(), id);
    let (a, b) = (ends[ends.len() - 2], ends[ends.len() - 1]);
    let d = [b[0] - a[0], b[1] - a[1]];
    let far = [b[0] + d[0], b[1] + d[1]];
    let wall = [
        [far[0] - d[1], far[1] + d[0]],
        [far[0] + d[1], far[1] - d[0]],
    ];
    let line = shapes::new_poly(&wall, false, None)?;
    commands::add_shapes(&mut s.doc, None, vec![line]).ok()?;
    s.settled();
    let all = &s.doc.data().loops;
    let t = all.iter().position(|l| l.id == id)?;
    let plan = patiocnc_core::trim::plan_extend(all, t, b)?;
    let new = patiocnc_core::trim::extended_shape(&all[t], &plan);
    trim::extend(&mut s.doc, id, new).ok()?;
    Some(Did::edit())
}

pub fn join_paths(s: &mut Stage) -> Option<Did> {
    let open = |l: &&LoopData| !l.closed();
    let sel = s
        .doc
        .data()
        .loops
        .iter()
        .filter(open)
        .map(|l| l.id)
        .collect();
    s.doc.set_selection(sel);
    commands::join::join_paths(&mut s.doc).ok()?;
    let gone = s.gone();
    Some(Did::edit().taken_over(gone))
}

/// The settings of a linked outline changed: it is made again.
pub fn feature_edited(s: &mut Stage) -> Option<Did> {
    let groups = s.doc.data().groups.clone();
    let all: Vec<ShapeGroup> = groups.into_iter().filter(|g| g.linked.is_some()).collect();
    let g = s.r.of(&all)?;
    let mut f = g.linked?;
    match &mut f {
        Feature::Offset { offset } => offset.distance_mm = s.r.from(1.0, 4.0),
        Feature::Fillet { radius_mm, .. } => *radius_mm = s.r.from(1.0, 4.0),
        Feature::Tile { fill } => fill.rotation_deg = s.r.from(0.0, 30.0),
        Feature::InlayPlug { .. } => return None,
    }
    let done = linked::put(&mut s.doc, Some(g.id), f, None).ok()?.value;
    done.ok()?;
    Some(Did::edit().remade())
}

pub fn feature_added(s: &mut Stage) -> Option<Did> {
    let id = s.one(LoopData::closed)?;
    let kind = s.r.below(3);
    let corners =
        |d: &ProjectData| -> usize { seen::seen(d).iter().map(|x| x.corners.len()).sum() };
    let had = corners(s.doc.data());
    drawing::follow(&mut s.doc, &mut s.r, id, kind);
    // the corners picked for it
    Some(Did::edit().sets(corners(s.doc.data()) - had))
}

pub fn text_edited(s: &mut Stage) -> Option<Did> {
    let g = (s.doc.data().groups.iter())
        .find(|g| g.text.is_some())?
        .clone();
    let b = shapes::bbox_many(s.doc.data().loops.iter().filter(|l| l.grp == Some(g.id)))?;
    let content = s.r.of(&["Abi", "Obi", "Ab", "Abit"])?;
    let (loops, spec) = drawing::text(content, [b[0], b[1]], s.r.from(10.0, 16.0));
    // which letter each outline was: the font makes them again as they were set
    let was = g.text.as_ref()?;
    let (olds, _) = drawing::text(&was.content, [0.0; 2], was.size);
    let line = |l: &LoopData| seen::Line::of(l);
    let own = |l: &&LoopData| l.grp == Some(g.id);
    let own: Vec<&LoopData> = s.doc.data().loops.iter().filter(own).collect();
    let own: Vec<(ObjectId, seen::Line)> = own.into_iter().map(|l| (l.id, line(l))).collect();
    let (mut first, mut stay) = (HashMap::new(), vec![]);
    for (old, (k, turn)) in olds.iter().zip(turns(&was.content)) {
        let same = |(id, l): &(ObjectId, seen::Line)| Some((*id, made::first_of(&line(old), l)?));
        // (one that was split has two of the same letter)
        if let [(id, at)] = &own.iter().filter_map(same).collect::<Vec<_>>()[..] {
            first.insert(*id, at.clone());
            let to = stays(&was.content, content, k).map(|k| (k, turn));
            stay.push((*id, to.and_then(|to| turns(content).position(|t| t == to))));
        }
    }
    let new: Vec<Vec<i64>> = loops.iter().map(|l| l.pts.to_vec()).collect();
    generate::place_text(&mut s.doc, loops, spec, "Text".into(), Some(g.id), None).ok()?;
    // (of a letter that was copied within the text one stays)
    let copied = own.len() > olds.len();
    for (id, to) in stay.into_iter().filter(|_| !copied) {
        let now = s.doc.data().loops.iter().find(|l| l.id == id);
        let now = now.map(|l| l.pts.to_vec());
        assert_eq!(
            now,
            to.map(|k| new[k].clone()),
            "{} to {content}",
            was.content
        );
    }
    let ids = own.iter().map(|x| x.0).collect();
    Some(Did::edit().again(ids, made::letters(first)).fewer())
}

/// Which letter each outline of `content` in the font of the drawing is, and which one of that letter.
fn turns(content: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let each = |c| if c == 't' { 1 } else { 2 };
    (content.chars().enumerate()).flat_map(move |(k, c)| (0..each(c)).map(move |turn| (k, turn)))
}

/// Where the letter `k` of `old` is in `new`: letters are the same from the front, and then from the back.
fn stays(old: &str, new: &str, k: usize) -> Option<usize> {
    let from = (0..=k).all(|i| old.chars().nth(i) == new.chars().nth(i));
    let end = |s: &str, i: usize| s.chars().rev().nth(i);
    let behind = old.len() - k;
    let to = (0..behind).all(|i| end(old, i) == end(new, i));
    match (from, to && new.len() >= behind) {
        (true, _) => Some(k),
        (_, true) => Some(new.len() - behind),
        _ => None,
    }
}

pub fn text_added(s: &mut Stage) -> Option<Did> {
    let (loops, spec) = drawing::text("No", [20.0, 900.0], 12.0);
    generate::place_text(&mut s.doc, loops, spec, "Text: No".into(), None, None).ok()?;
    Some(Did::edit())
}

pub fn text_to_outlines(s: &mut Stage) -> Option<Did> {
    let g = (s.doc.data().groups.iter()).find(|g| g.text.is_some())?.id;
    generate::text_to_outlines(&mut s.doc, g).ok()?;
    Some(Did::edit())
}

/// Finger joints on a rectangle.
pub fn fingers(s: &mut Stage) -> Option<Did> {
    use patiocnc_core::tools::fingers;
    let id = s.one(|l| shapes::is_rect(l) && l.closed())?;
    let mut set = vec![(fingers::WIDTH, FieldValue::Length(s.r.from(3.0, 9.0)))];
    for edge in [fingers::BOTTOM, fingers::RIGHT, fingers::TOP, fingers::LEFT] {
        let how = s.r.of(&[fingers::FLAT, fingers::TABS, fingers::SLOTS])?;
        set.push((edge, FieldValue::Choice(how)));
    }
    if s.r.chance(3) {
        set.push((fingers::DOGBONE, FieldValue::Bool(true)));
        set.push((fingers::CUTTER, FieldValue::Choice(corners::FROM_SIZE)));
        set.push((fingers::DIAMETER, FieldValue::Length(1.0)));
    }
    s.tool(&fingers::FINGERS, &set, [id].into());
    let cut = made::plates(s.before(), s.doc.data(), false);
    Some(Did::edit().again([id].into(), cut))
}

pub fn box_edited(s: &mut Stage) -> Option<Did> {
    use patiocnc_core::tools::boxes;
    let is = |g: &&ShapeGroup| matches!(g.generated, Some(Generated::Box(_)));
    let g = s.doc.data().groups.iter().find(is)?.id;
    let ids: Selection = (s.doc.data().loops.iter())
        .filter(|l| l.grp == Some(g))
        .map(|l| l.id)
        .collect();
    let (key, mut v) = commands::regen::selected_box(s.doc.data(), &ids)?;
    let on = s.r.chance(2);
    let set = match s.r.below(6) {
        0 => vec![(boxes::LID, FieldValue::Bool(on))],
        1 => vec![(boxes::DIV_W, FieldValue::Count(s.r.below(3) as i64))],
        2 => vec![(boxes::FINGER, FieldValue::Length(s.r.from(8.0, 20.0)))],
        3 => vec![
            (boxes::DOGBONE, FieldValue::Bool(on)),
            (boxes::CUTTER, FieldValue::Choice(corners::FROM_SIZE)),
            (boxes::DIAMETER, FieldValue::Length(3.0)),
        ],
        _ => vec![(boxes::WIDTH, FieldValue::Length(s.r.from(90.0, 130.0)))],
    };
    let ctx = patiocnc_core::settings::FieldContext::default();
    set.into_iter()
        .try_for_each(|(k, x)| v.set(k, x, &ctx))
        .ok()?;
    commands::regen::edit_box(&mut s.doc, key, &v).ok()?;
    // (a lid or a divider that goes takes its tabs with it, and so does the slot it was in)
    let cut = made::plates(s.before(), s.doc.data(), false);
    Some(Did::edit().again(ids, cut).fewer())
}

/// The joints of the plates of a box fitted to the stock or to another thickness, and fitted again after that.
pub fn joints_fitted(s: &mut Stage) -> Option<Did> {
    use commands::fit_joints::{self as fit, FitParams, SetAt, SetGroup, Target};
    use patiocnc_core::fit_joints::Fit;
    use patiocnc_core::generators::SetScope;
    use patiocnc_core::tools::fit_joints as tool;
    let d = s.doc.data();
    let parts = d.parts.iter().map(|p| (SetScope::Part(p.id), &p.groups));
    let scopes = std::iter::once((SetScope::Drawing, &d.groups)).chain(parts);
    let made = |g: &ShapeGroup| g.generated.clone();
    let mut sets = scopes.flat_map(|(at, gs)| gs.iter().map(move |g| (at, g)));
    let (scope, key, made) = sets.find_map(|(at, g)| Some((at, g.id, made(g)?)))?;
    let plates = scope.loops(d)?.iter().filter(|l| l.grp == Some(key));
    let ids: Selection = plates.map(|l| l.id).collect();
    if scope == SetScope::Drawing && s.r.chance(3) {
        // where the set stands is found from its shapes when it is fitted again
        return super::whole::mirror_these(s, &ids);
    }
    let target = match s.r.chance(4) {
        true => Target::Stock,
        false => Target::Fixed(s.r.from(4.0, 8.0)),
    };
    let params = FitParams {
        groups: vec![SetGroup {
            target,
            fit: s.r.of(&[Fit::Press, Fit::Snug, Fit::Loose])?,
            ..SetGroup::default()
        }],
        ..FitParams::default()
    };
    let at = SetAt { scope, key };
    let form = [
        (tool::TARGET, FieldValue::Choice(tool::FIXED)),
        (tool::TARGET_MM, FieldValue::Length(s.r.from(4.0, 8.0))),
    ];
    match (made, s.r.below(5)) {
        (Generated::FitJoints(_), 0) => {
            let v = values(&tool::FIT_JOINTS, &form);
            fit::afresh_fit_set(&mut s.doc, at, &v).ok()?;
        }
        (Generated::FitJoints(_), 1) => {
            let v = values(&tool::FIT_JOINTS, &form);
            fit::edit_fit_set(&mut s.doc, at, &v).ok()?;
        }
        (Generated::FitJoints(_), _) => {
            fit::refit_set(&mut s.doc, scope, key, &params).ok()?;
        }
        (_, 0) => {
            s.tool(&tool::FIT_JOINTS, &form, ids.clone());
        }
        _ => {
            let _ = fit::fit_selection(&mut s.doc, &ids, &params).ok()?.value;
        }
    }
    Some(Did::edit().again(ids, made::fitted))
}

pub fn shapes_added(s: &mut Stage) -> Option<Did> {
    let l = closed(&mut s.r, [700.0, 1200.0]);
    commands::add_shapes(&mut s.doc, None, vec![l]).ok()?;
    Some(Did::edit())
}
