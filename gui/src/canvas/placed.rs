//! The shapes of placed groups and the live array copies on the canvas (`expand::for_display`), following every change to their
//! originals. A shape of a group is drawn as a loose one is, lit by the operation under the pointer. A live copy is dashed and muted,
//! and so is a group that is not cut, fainter still.
//!
//! Placing, dashing and tessellating them takes far longer than a frame has when a group is large, so the triangles are kept, as those
//! of the loose shapes are (`shapes_mesh`), until something they are made from changes: see [`Key`]. They are made when a
//! frame is drawn from the same as the one before; one that is not, as in a zoom or a drag, is drawn directly. Only what is on
//! screen or near it is made: at a close zoom a large outline has hundreds of thousands of dashes. Panning past that makes them again.
use super::shapes_mesh::{cut_by, hash};
use crate::app::{App, View};
use crate::preview::{array_copy, ArrayCopy};
use crate::theme::{op_color, Theme};
use eframe::egui::{self, epaint, Color32, Pos2, Rect, Stroke, Vec2};
use patiocnc_core::expand::{DisplayExpanded, ExpandedShape};
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::ProjectData;
use patiocnc_core::shapes;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const DASH: f64 = 5.0;
const GAP: f64 = 3.5;

/// Everything the triangles are made from, except where the drawing is on screen.
#[derive(Clone, PartialEq)]
struct Key {
    /// The document: its shapes, Parts, arrays, layers and operations.
    edit_ver: u64,
    sel_hash: u64,
    solo_op: Option<OperationId>,
    act_op: Option<OperationId>,
    hover_op: Option<OperationId>,
    hover_ops_hash: u64,
    listed_hash: u64,
    /// The copies in live arrays that the Array tool's preview replaces: those are not drawn.
    replaced: BTreeSet<ArrayCopy>,
    /// The shapes a tool's preview replaces.
    faded: BTreeSet<ObjectId>,
    scale_bits: u32,
    ppp_bits: u32,
    theme: Theme,
}

struct Cached {
    key: Key,
    /// Where the drawing's origin was on screen.
    base: Pos2,
    /// What was made, seen from there.
    region: Rect,
    mesh: Arc<egui::Mesh>,
}

/// The triangles kept for the project on screen; dropped with the other memos of what is placed (`App::forget_placed`).
#[derive(Default)]
pub struct Kept {
    now: RefCell<Option<Cached>>,
    /// What the last frame that had none was drawn from.
    last: RefCell<Option<Key>>,
    /// How many times they were made.
    #[cfg(test)]
    builds: std::cell::Cell<usize>,
}

impl Kept {
    /// The bytes the triangles take.
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> usize {
        self.now.borrow().as_ref().map_or(0, |c| {
            let (v, i) = (&c.mesh.vertices, &c.mesh.indices);
            v.capacity() * size_of::<epaint::Vertex>() + i.capacity() * size_of::<u32>()
        })
    }
}

/// The operations the pointer is over, in the list and those of the shape under it, and the objects it is over in the list.
#[derive(Clone, Copy)]
pub(super) struct Hover<'a> {
    pub op: Option<OperationId>,
    pub ops: &'a [OperationId],
    pub listed: &'a [ObjectId],
}

pub(super) fn paint(
    painter: &egui::Painter,
    view: &View,
    app: &App,
    shown: &DisplayExpanded,
    hover: Hover,
) {
    if shown.shapes.is_empty() {
        return;
    }
    let ctx = painter.ctx();
    let d = app.doc.data();
    let key = Key {
        edit_ver: app.doc.edit_ver(),
        sel_hash: hash(app.doc.selection().iter()),
        solo_op: app.canvas.solo_op,
        act_op: d.act,
        hover_op: hover.op,
        hover_ops_hash: hash(hover.ops.iter()),
        listed_hash: hash(hover.listed.iter()),
        replaced: match app.tools.array.open && app.canvas.ghost.owner == "array" {
            true => app.canvas.ghost.hide_copies.clone(),
            false => BTreeSet::new(),
        },
        faded: app.canvas.ghost.hide_placed.clone(),
        scale_bits: view.scale.to_bits(),
        ppp_bits: ctx.pixels_per_point().to_bits(),
        theme: app.ui.theme,
    };
    let base = view.w2s([0.0, 0.0]);
    let screen = painter.clip_rect();
    let seen = screen.translate(-base.to_vec2());
    let kept = &app.memos.placed_mesh;
    let mut now = kept.now.borrow_mut();
    // the old ones go before the new ones are made
    now.take_if(|c| c.key != key || !c.region.contains_rect(seen));
    if now.is_none() && kept.last.replace(Some(key.clone())).as_ref() != Some(&key) {
        // new in this frame, and while zooming or dragging new in the next one too: keeping would only cost a copy
        let mut marks = vec![];
        draw(view, app, shown, &key, hover, screen, |mark| {
            marks.push(mark);
            if marks.len() == 256 {
                painter.extend(marks.drain(..));
            }
        });
        painter.extend(marks);
        return;
    }
    let cached = now.get_or_insert_with(|| {
        #[cfg(test)]
        kept.builds.set(kept.builds.get() + 1);
        let region = screen.expand2(screen.size() / 2.0);
        let mut mesh = egui::Mesh::default();
        let options = epaint::TessellationOptions::default();
        let mut tess = epaint::Tessellator::new(ctx.pixels_per_point(), options, [1, 1], vec![]);
        draw(view, app, shown, &key, hover, region, |mark| {
            tess.tessellate_shape(mark, &mut mesh);
        });
        mesh.vertices.shrink_to_fit();
        mesh.indices.shrink_to_fit();
        Cached {
            mesh: Arc::new(mesh),
            key,
            base,
            region: region.translate(-base.to_vec2()),
        }
    });
    if cached.mesh.is_empty() {
        return;
    }
    let mut mesh = Arc::clone(&cached.mesh);
    let moved = base - cached.base;
    if moved != Vec2::ZERO {
        Arc::make_mut(&mut mesh).translate(moved);
    }
    painter.add(egui::Shape::Mesh(mesh));
}

/// The lines and marks that show in `region`.
fn draw(
    view: &View,
    app: &App,
    shown: &DisplayExpanded,
    key: &Key,
    hover: Hover,
    region: Rect,
    mut put: impl FnMut(egui::Shape),
) {
    let d = app.doc.data();
    let ops = cut_by(d);
    for s in &shown.shapes {
        let (shape, from) = (&s.geometry, &s.source);
        if array_copy(from).is_some_and(|c| key.replaced.contains(&c)) {
            continue;
        }
        let Some(b) = shapes::bbox(shape) else {
            continue;
        };
        let on_screen = Rect::from_two_pos(view.w2s([b[0], b[1]]), view.w2s([b[2], b[3]]));
        // as far as a mark or a line reaches round its place
        if !region.intersects(on_screen.expand(10.0)) {
            continue;
        }
        let feature = from.instance.is_some() && from.cell.is_none();
        let look = colour(app, d, s, &ops, feature, hover);
        if shapes::is_point(shape) {
            let c = view.w2s([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
            let st = Stroke::new(if look.selected { 2.5_f32 } else { 1.8_f32 }, look.colour);
            put(egui::Shape::circle_stroke(c, 4.0, st));
            for arm in [Vec2::new(8.0, 0.0), Vec2::new(0.0, 8.0)] {
                put(egui::Shape::line_segment([c - arm, c + arm], st));
            }
            continue;
        }
        let mut pts: Vec<Pos2> = shapes::iter_points(shape).map(|p| view.w2s(p)).collect();
        if shape.closed() {
            pts.extend(pts.first().copied());
        }
        if pts.len() < 2 {
            continue;
        }
        if look.hot || (feature && !from.skipped) {
            let width = match () {
                () if look.hot => 3.0_f32,
                () if look.selected => 2.5,
                () => 1.8,
            };
            let st = Stroke::new(width, look.colour);
            put(egui::Shape::line(pts, st));
        } else {
            let st = Stroke::new(if look.selected { 2.5_f32 } else { 1.4_f32 }, look.colour);
            dashes(&pts, region, |dash| {
                put(egui::Shape::line_segment(dash, st));
            });
        }
    }
}

/// How a shape is drawn: its colour, whether it or an operation that cuts it is under the pointer, and whether it is selected.
struct Look {
    colour: Color32,
    hot: bool,
    selected: bool,
}

fn colour(
    app: &App,
    d: &ProjectData,
    s: &ExpandedShape,
    ops: &HashMap<ObjectId, Vec<usize>>,
    feature: bool,
    hover: Hover,
) -> Look {
    let (shape, from) = (&s.geometry, &s.source);
    let th = app.ui.theme;
    let cutting = |ok: &dyn Fn(OperationId) -> bool| {
        let mut ops = ops.get(&from.shape).into_iter().flatten().copied();
        ops.find(|&k| d.ops.get(k).is_some_and(|o| ok(o.id)))
    };
    let hot = (hover.op)
        .and_then(|id| cutting(&|o| o == id))
        .or_else(|| cutting(&|o| hover.ops.contains(&o)));
    let listed = hover.listed.contains(&from.shape)
        || (from.instance).is_some_and(|i| hover.listed.contains(&i));
    let selected = app.doc.selection().contains(&from.shape)
        || (from.instance).is_some_and(|i| app.doc.selection().contains(&i));
    let base = if let Some(k) = hot {
        op_color(k, th.dark)
    } else if listed {
        th.accent()
    } else if selected {
        th.shape_selected()
    } else {
        let preferred = app.canvas.solo_op.or(d.act);
        let op = cutting(&|o| Some(o) == preferred).or_else(|| cutting(&|_| true));
        let layer = || {
            let layer = d.layers.iter().find(|x| x.id == d.layer_of(shape))?;
            layer.rgb().map(|c| Color32::from_rgb(c[0], c[1], c[2]))
        };
        op.map(|k| op_color(k, th.dark))
            .or_else(layer)
            .unwrap_or(th.shape_idle())
    };
    let solo = app.canvas.solo_op;
    let faded = solo.is_some_and(|id| cutting(&|o| o == id).is_none());
    // as the loose shapes a preview replaces
    let replaced = app.canvas.ghost.hide_placed.contains(&from.shape);
    if (hot.is_some() || listed) && !replaced {
        return Look {
            colour: base,
            hot: true,
            selected,
        };
    }
    let strength = if feature { 1.0 } else { 0.55 };
    let strength = strength * if replaced { 0.3 } else { 1.0 };
    let strength =
        strength * if faded { 0.12 } else { 1.0 } * if from.skipped { 0.45 } else { 1.0 };
    Look {
        colour: base.gamma_multiply(strength),
        hot: false,
        selected,
    }
}

/// The dashes of a line that show in `region`, each where it is in the whole line, so that moving the region moves none of them.
fn dashes(line: &[Pos2], region: Rect, mut dash: impl FnMut([Pos2; 2])) {
    let region = region.expand(DASH as f32);
    let mut before = 0.0;
    for &[a, b] in line.array_windows() {
        let v = b - a;
        let length = v.length() as f64;
        if length > 0.0 {
            if let Some((from, to)) = inside(a, v, region) {
                let (from, to) = (before + from * length, before + to * length);
                let mut k = (from / (DASH + GAP)).floor();
                while k * (DASH + GAP) < to {
                    let start = (k * (DASH + GAP)).max(from);
                    let end = (k * (DASH + GAP) + DASH).min(to);
                    if start < end {
                        let at = |s: f64| a + v * ((s - before) / length) as f32;
                        dash([at(start), at(end)]);
                    }
                    k += 1.0;
                }
            }
        }
        before += length;
    }
}

/// The part of the segment from `a` along `v` that lies in `r`, as fractions of it.
fn inside(a: Pos2, v: Vec2, r: Rect) -> Option<(f64, f64)> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (a, v, lo, hi) in [
        (a.x, v.x, r.left(), r.right()),
        (a.y, v.y, r.top(), r.bottom()),
    ] {
        let (a, v, lo, hi) = (a as f64, v as f64, lo as f64, hi as f64);
        if v == 0.0 {
            if a < lo || a > hi {
                return None;
            }
            continue;
        }
        let (p, q) = ((lo - a) / v, (hi - a) / v);
        from = from.max(p.min(q));
        to = to.min(p.max(q));
    }
    (from < to).then_some((from, to))
}

#[cfg(test)]
mod tests;
