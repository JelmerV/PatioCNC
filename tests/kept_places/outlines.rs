//! The edits that change the outline of a shape, each at a random place of a random shape.
use super::drawing::{self, closed, nodes, sharp, values, Rng};
use super::judge::Did;
use super::seen::{self, far, shape, Seen, P};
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
use std::collections::BTreeSet;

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
    Some(Did::edit().named("curves::set_primitive_value (corners)"))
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

fn corner_tool(s: &mut Stage, corner: &'static str) -> Option<bool> {
    let sel = s.some();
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
    Some(Did::edit().sized().named("tool corners (fillet)"))
}

pub fn chamfer(s: &mut Stage) -> Option<Did> {
    corner_tool(s, corners::CHAMFER)?;
    Some(Did::edit().sized().named("tool corners (chamfer)"))
}

pub fn dogbone(s: &mut Stage) -> Option<Did> {
    corner_tool(s, corners::DOGBONE)?;
    Some(Did::edit().named("tool corners (dogbone)"))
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
    Some(Did::edit())
}

pub fn offsets(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let keep = s.r.chance(2);
    let way = s.r.of(&[offset::INWARD, offset::OUTWARD])?;
    let set = [
        (offset::DISTANCE, FieldValue::Length(s.r.from(0.5, 3.0))),
        (offset::DIRECTION, FieldValue::Choice(way)),
        (offset::KEEP, FieldValue::Bool(keep)),
    ];
    s.tool(&offset::OFFSET, &set, sel);
    Some(offset_did(keep))
}

fn offset_did(keep: bool) -> Did {
    Did::edit().named(match keep {
        true => "offset (originals kept)",
        false => "offset (without the originals)",
    })
}

pub fn modify_offset(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let keep = s.r.chance(2);
    let by = s.r.from(0.5, 3.0);
    commands::modify::offset(&mut s.doc, &sel, by, keep).ok()?;
    Some(offset_did(keep))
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

/// A click on a shape that a line crosses.
pub fn trimmed(s: &mut Stage) -> Option<Did> {
    let id = s.one(LoopData::closed)?;
    let b = shapes::bbox(shape(s.doc.data(), id)?)?;
    let x = s.r.from(b[0] * 0.7 + b[2] * 0.3, b[0] * 0.3 + b[2] * 0.7);
    let line = shapes::new_poly(&[[x, b[1] - 5.0], [x + 0.37, b[3] + 5.0]], false, None)?;
    commands::add_shapes(&mut s.doc, None, vec![line]).ok()?;
    s.settled();
    let all = &s.doc.data().loops;
    let t = all.iter().position(|l| l.id == id)?;
    let plan = patiocnc_core::trim::plan_trim(all, t, [b[2], (b[1] + b[3]) / 2.0])?;
    let pieces = patiocnc_core::trim::trimmed_shapes(&all[t], &plan);
    trim::trim(&mut s.doc, id, pieces).ok()?;
    Some(Did::pieces_of(id))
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
    generate::place_text(&mut s.doc, loops, spec, "Text".into(), Some(g.id), None).ok()?;
    Some(Did::edit())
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
    let id = s.one(|l| shapes::is_rect(l) && shapes::corner_radius(l) == Some(0.0))?;
    s.tool(&patiocnc_core::tools::fingers::FINGERS, &[], [id].into());
    Some(Did::edit())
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
    let mm = FieldValue::Length(s.r.from(90.0, 130.0));
    v.set(
        boxes::WIDTH,
        mm,
        &patiocnc_core::settings::FieldContext::default(),
    )
    .ok()?;
    commands::regen::edit_box(&mut s.doc, key, &v).ok()?;
    Some(Did::edit())
}

pub fn shapes_added(s: &mut Stage) -> Option<Did> {
    let l = closed(&mut s.r, [700.0, 1200.0]);
    commands::add_shapes(&mut s.doc, None, vec![l]).ok()?;
    Some(Did::edit())
}
