//! Edit points on a native curve shape (native curves CV2d, increment 2): the same session as for a polyline's points
//! (`node.rs` hands over when the shape being edited is a curve), working on the contour's nodes and handles instead of
//! its derived points, so no point of the curve's flattening is ever offered as a node.
//!
//! Drag a node (the selected nodes follow, each with its handles), a handle shown at a selected node (the node does with it what
//! its type says, `Contour::with_handle_smooth`; with Alt it moves alone, `Contour::with_handle_alone`), a segment, which bends
//! (`Contour::with_seg_bent`), or with Shift from a node that shows no handles, which pulls out a pair
//! (`Contour::with_handles_pulled`). Shift, except in that last one, keeps the move to horizontal, vertical or 45° (a handle from
//! its node), Alt or Ctrl leaves snapping (for a handle only Ctrl); a node also snaps to the other nodes of the curve. Each
//! frame is made from the contour as it was when the drag began and set as a frame of one gesture
//! (`commands::curves::set_contour`, continuous), so what is drawn is what is kept and the drag is one undo step; Esc puts the
//! curve back. A click on a segment adds a node there (`Contour::split` at the nearest point), Delete removes the selected nodes
//! (`Contour::without_nodes`), the arrows move them.
use super::{CanvasEvent, CanvasKey, ToolFrame};
use crate::app::{App, Level, Mode, NodeDrag};
use crate::canvas::nodes::{node_at, set_mode};
use crate::canvas::snap::{self, resolve_directional, resolve_point, Keys, Policy, Resolved};
use crate::osnap::{Hit, Kind};
use eframe::egui::{self, Rect, Stroke, Vec2};
use patiocnc_core::curve::{Contour, CurveError, Handle, NodeType, Pt, Seg};
use std::collections::BTreeSet;
use std::rc::Rc;

/// A handle of the curve being edited that can be dragged: its segment, which end, where it is and the node it hangs from.
struct Grip {
    seg: usize,
    h: Handle,
    at: Pt,
    node: Pt,
}

/// The nodes of `c`, in order.
fn nodes(c: &Contour) -> Vec<Pt> {
    (0..c.node_count()).filter_map(|n| c.node(n)).collect()
}

/// The handles shown: both handles of every cubic segment that touches a selected node, and of the segment being bent.
fn grips(c: &Contour, sel: &BTreeSet<usize>, bent: Option<usize>) -> Vec<Grip> {
    let mut segs = c.segs_at(sel);
    segs.extend(bent.filter(|i| *i < c.segs.len()));
    segs.into_iter()
        .filter_map(|i| match c.segs[i] {
            Seg::Cubic { c1, c2, to } => Some([
                Grip {
                    seg: i,
                    h: Handle::Start,
                    at: c1,
                    node: c.seg_from(i),
                },
                Grip {
                    seg: i,
                    h: Handle::End,
                    at: c2,
                    node: to,
                },
            ]),
            _ => None,
        })
        .flatten()
        .collect()
}

/// What the marks and the pointer's shape read of the curve in a frame.
pub(crate) struct Marks {
    nodes: Vec<Pt>,
    grips: Vec<Grip>,
    /// The node under the pointer; else the handle there (an index in `grips`); else where a click would add a node.
    node: Option<usize>,
    grip: Option<usize>,
    split: Option<Pt>,
}

#[cfg(test)]
impl Marks {
    /// How many handles show.
    pub(crate) fn handles(&self) -> usize {
        self.grips.len()
    }
}

/// What [`Marks`] are made from.
#[derive(PartialEq)]
pub(crate) struct MarksKey {
    curve: Contour,
    picked: BTreeSet<usize>,
    hover: Option<Pt>,
    bent: Option<usize>,
    tol: f64,
    scale: f32,
}

/// The marks of this frame: worked out once and shared by [`cursor`] and [`paint`], and kept while the curve, the picked
/// nodes, the pointer and the zoom stay as they are.
fn marks(app: &App, f: &ToolFrame, c: &Contour) -> Rc<Marks> {
    let mut memo = app.canvas.curve_marks.borrow_mut();
    let sel = &app.canvas.node_sel;
    let bent = match app.canvas.node_drag {
        NodeDrag::CurveBend { seg, .. } => Some(seg),
        _ => None,
    };
    let same = |k: &MarksKey| {
        k.hover == f.hover
            && k.bent == bent
            && k.tol == f.tol
            && k.scale == app.canvas.scale
            && k.picked == *sel
            && k.curve == *c
    };
    if let Some((_, m)) = memo.as_ref().filter(|(k, _)| same(k)) {
        return m.clone();
    }
    let (nodes, grips) = (nodes(c), grips(c, sel, bent));
    let node = f.hover.and_then(|w| node_at(app, &nodes, w));
    let grip = (f.hover.filter(|_| node.is_none())).and_then(|w| {
        let g = grip_at(app, &grips, w)?;
        grips.iter().position(|x| std::ptr::eq(x, g))
    });
    let split = (f.hover.filter(|_| node.is_none() && grip.is_none()))
        .and_then(|w| split_at(c, w, f.tol))
        .map(|(_, _, q)| q);
    let m = Rc::new(Marks {
        nodes,
        grips,
        node,
        grip,
        split,
    });
    let key = MarksKey {
        curve: c.clone(),
        picked: sel.clone(),
        hover: f.hover,
        bent,
        tol: f.tol,
        scale: app.canvas.scale,
    };
    *memo = Some((key, m.clone()));
    m
}

/// The handle under the pointer, if any (7 px reach; a node there is taken first by the caller).
fn grip_at<'a>(app: &App, grips: &'a [Grip], w: Pt) -> Option<&'a Grip> {
    let s = app.canvas.scale as f64;
    grips
        .iter()
        .map(|g| (g, (g.at[0] - w[0]).hypot(g.at[1] - w[1]) * s))
        .filter(|(_, d)| *d <= 7.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g)
}

/// The segment and parameter a click at `w` would split, when the pointer is on the curve (within `tol`) and not too near a
/// node for a valid split.
fn split_at(c: &Contour, w: Pt, tol: f64) -> Option<(usize, f64, Pt)> {
    let n = c.nearest(w).filter(|n| n.dist <= tol)?;
    c.split(n.seg, n.t).ok().map(|_| (n.seg, n.t, n.point))
}

/// The curve the running drag makes with the pointer at `cur`, and what it snapped to; `None` when no drag changes the curve.
fn dragged(app: &App, cur: Pt, keys: Keys) -> Option<(Option<Hit>, Result<Contour, CurveError>)> {
    let to = |start: &Pt, base: Pt| [base[0] + cur[0] - start[0], base[1] + cur[1] - start[1]];
    Some(match &app.canvas.node_drag {
        NodeDrag::Curve {
            start,
            node,
            base,
            from,
        } => {
            let r = snap::resolve_translation(app, *base, *start, cur, keys);
            if let Some((hit, next)) = onto_own_node(app, from, *node, to(start, *base), &r, keys) {
                return Some((Some(hit), Ok(next)));
            }
            let d = [r.p[0] - base[0], r.p[1] - base[1]];
            (r.hit, from.with_nodes_moved(&app.canvas.node_sel, d))
        }
        NodeDrag::CurveHandle {
            start,
            base,
            seg,
            h,
            from,
        } => {
            let node = match h {
                Handle::Start => from.seg_from(*seg),
                Handle::End => from.segs[*seg].to(),
            };
            // Alt has another meaning here: only Ctrl leaves snapping
            let (raw, free) = (to(start, *base), keys.bypass(Policy::CentreBox));
            let r = if keys.constrain() {
                resolve_directional(app, node, raw, free)
            } else {
                resolve_point(app, raw, free)
            };
            let next = if keys.alt {
                from.with_handle_alone(*seg, *h, r.p)
            } else {
                from.with_handle_smooth(*seg, *h, r.p)
            };
            (r.hit, next)
        }
        NodeDrag::CurvePull {
            start,
            node,
            h,
            from,
        } => {
            // Shift is what began it, so it holds no direction
            let r = resolve_point(app, to(start, from.node(*node)?), keys.free());
            (r.hit, from.with_handles_pulled(*node, *h, r.p))
        }
        NodeDrag::CurveBend {
            start,
            base,
            seg,
            t,
            from,
        } => {
            let r = snap::resolve_translation(app, *base, *start, cur, keys);
            let d = [r.p[0] - base[0], r.p[1] - base[1]];
            (r.hit, from.with_seg_bent(*seg, *t, d))
        }
        NodeDrag::None | NodeDrag::Box { .. } | NodeDrag::Move { .. } => return None,
    })
}

/// The dragged node on another node of its own curve, when one is within reach of `raw` and nearer than what `r` snapped to.
fn onto_own_node(
    app: &App,
    from: &Contour,
    node: usize,
    raw: Pt,
    r: &Resolved,
    keys: Keys,
) -> Option<(Hit, Contour)> {
    let snap = &app.canvas.snap;
    if !snap.osnap_on || keys.constrain() || keys.free() {
        return None;
    }
    let far = |p: Pt| (p[0] - raw[0]).hypot(p[1] - raw[1]);
    let (p, next) = from.with_nodes_onto_another(&app.canvas.node_sel, node, raw, snap.tol_mm)?;
    if r.hit.as_ref().is_some_and(|h| far(h.p) < far(p)) {
        return None;
    }
    let kind = match from.only_lines() {
        true => Kind::Corner,
        false => Kind::Node,
    };
    Some((Hit { p, kind }, next))
}

pub(super) fn event(
    app: &mut App,
    f: &ToolFrame,
    e: CanvasEvent,
    id: patiocnc_core::ids::ObjectId,
    c: Contour,
) {
    let pts = nodes(&c);
    match e {
        CanvasEvent::DragStart => {
            let Some(press) = f.press else { return };
            let w = press.w;
            app.canvas.node_drag = if let Some(k) = node_at(app, &pts, w) {
                if press.keys.shift && c.is_bare(k) {
                    app.canvas.node_sel = [k].into();
                    let to = f.pointer.unwrap_or(w);
                    NodeDrag::CurvePull {
                        start: w,
                        node: k,
                        h: c.handle_towards(k, [to[0] - w[0], to[1] - w[1]]),
                        from: c,
                    }
                } else {
                    if !app.canvas.node_sel.contains(&k) {
                        if !press.keys.shift {
                            app.canvas.node_sel.clear();
                        }
                        app.canvas.node_sel.insert(k);
                    }
                    NodeDrag::Curve {
                        start: w,
                        node: k,
                        base: pts[k],
                        from: c,
                    }
                }
            } else if let Some(g) = grip_at(app, &grips(&c, &app.canvas.node_sel, None), w) {
                NodeDrag::CurveHandle {
                    start: w,
                    base: g.at,
                    seg: g.seg,
                    h: g.h,
                    from: c,
                }
            } else if let Some(n) = c.nearest(w).filter(|n| n.dist <= f.tol) {
                NodeDrag::CurveBend {
                    start: w,
                    base: n.point,
                    seg: n.seg,
                    t: n.t,
                    from: c,
                }
            } else {
                NodeDrag::Box { start: w }
            };
        }
        // each frame from the contour the drag began with, set as a frame of the one gesture
        CanvasEvent::Drag => {
            let Some((hit, next)) = f.pointer.and_then(|cur| dragged(app, cur, f.keys)) else {
                return;
            };
            app.canvas.snap_hit.set(hit);
            // a frame that would make no valid curve is skipped: the curve stays at the last good one
            if let Ok(next) = next {
                if app.edited_curve().is_none_or(|(_, c)| *c != next) {
                    app.set_curve(id, next, true);
                }
            }
        }
        CanvasEvent::DragEnd => {
            if let (NodeDrag::Box { start }, Some(end)) = (&app.canvas.node_drag, f.pointer) {
                let r = [
                    start[0].min(end[0]),
                    start[1].min(end[1]),
                    start[0].max(end[0]),
                    start[1].max(end[1]),
                ];
                if !f.keys.shift {
                    app.canvas.node_sel.clear();
                }
                for (i, p) in pts.iter().enumerate() {
                    if p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3] {
                        app.canvas.node_sel.insert(i);
                    }
                }
            }
            app.canvas.node_drag = NodeDrag::None;
        }
        CanvasEvent::Click { .. } => {
            let Some(w) = f.hover else { return };
            if let Some(k) = node_at(app, &pts, w) {
                if f.keys.shift {
                    if !app.canvas.node_sel.remove(&k) {
                        app.canvas.node_sel.insert(k);
                    }
                } else {
                    app.canvas.node_sel.clear();
                    app.canvas.node_sel.insert(k);
                }
                return;
            }
            // a click on a handle only grabs it (by dragging)
            if grip_at(app, &grips(&c, &app.canvas.node_sel, None), w).is_some() {
                return;
            }
            if let Some((seg, t, _)) = split_at(&c, w, f.tol) {
                if let Ok((n, remap)) = c.split(seg, t) {
                    let kept: BTreeSet<usize> = app
                        .canvas
                        .node_sel
                        .iter()
                        .filter_map(|&k| remap.node(k))
                        .collect();
                    if app.set_curve(id, n, false) {
                        app.canvas.node_sel = kept;
                        if !f.keys.shift {
                            app.canvas.node_sel.clear();
                        }
                        app.canvas.node_sel.insert(seg + 1);
                    }
                }
            } else if !app.edit_points_at(w, f.tol, Some(id)) && !f.keys.shift {
                app.canvas.node_sel.clear();
            }
        }
        CanvasEvent::SecondaryClick => {}
    }
}

pub(super) fn key(app: &mut App, k: CanvasKey) {
    match k {
        // during a drag the curve goes back first, as Esc would: the half-made drag is not kept behind the next tool
        CanvasKey::Tool(m) if m != Mode::Node => {
            cancel_drag(app);
            set_mode(app, m);
        }
        CanvasKey::Delete if !app.canvas.node_sel.is_empty() => {
            let sel = app.canvas.node_sel.clone();
            if app.edit_curve(|c| c.without_nodes(&sel)) {
                app.canvas.node_sel.clear();
            }
        }
        CanvasKey::Arrows { x, y, shift } if !app.canvas.node_sel.is_empty() => {
            let d = crate::canvas::arrow_step(app, x, y, shift);
            let sel = app.canvas.node_sel.clone();
            app.edit_curve(|c| c.with_nodes_moved(&sel, d));
        }
        _ => {}
    }
}

/// Esc during a drag puts the curve back as it was and leaves no step; `false` when no curve drag runs.
pub(super) fn cancel_drag(app: &mut App) -> bool {
    if !app.canvas.node_drag.edits_curve() {
        return false;
    }
    app.canvas.node_drag = NodeDrag::None;
    let c = app.doc.cancel_continuous();
    if c.any() {
        app.after_edit(&c);
    }
    true
}

/// Dragging: the closed hand. Over a node or a shown handle: the open hand; over a segment, where a click adds a node and a
/// drag bends it: the cross.
pub(super) fn cursor(app: &App, f: &ToolFrame, c: &Contour) -> Option<egui::CursorIcon> {
    match app.canvas.node_drag {
        NodeDrag::Box { .. } | NodeDrag::Move { .. } => None,
        NodeDrag::Curve { .. }
        | NodeDrag::CurveHandle { .. }
        | NodeDrag::CurvePull { .. }
        | NodeDrag::CurveBend { .. } => f.pointer.map(|_| egui::CursorIcon::Grabbing),
        NodeDrag::None => {
            f.hover?;
            let m = marks(app, f, c);
            if m.node.is_some() || m.grip.is_some() {
                return Some(egui::CursorIcon::Grab);
            }
            m.split.map(|_| egui::CursorIcon::Crosshair)
        }
    }
}

/// The nodes (smooth ones round, corners square; filled when selected, larger under the pointer), the handles of the
/// segments at the selected nodes, the box being dragged, where a click would add a node, and a ring around each node that could
/// not take the type it was given last.
pub(super) fn paint(app: &App, painter: &egui::Painter, f: &ToolFrame, c: &Contour) {
    let th = app.ui.theme;
    let (accent, ground) = (th.accent(), th.view());
    let to_s = |p: Pt| f.view.w2s(p);
    let m = marks(app, f, c);
    if let NodeDrag::Box { start } = &app.canvas.node_drag {
        if let Some(cur) = f.pointer {
            let r = Rect::from_two_pos(to_s(*start), to_s(cur));
            painter.rect_filled(r, 0.0, accent.gamma_multiply(0.12));
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0_f32, accent),
                egui::StrokeKind::Middle,
            );
        }
    }
    let thin = Stroke::new(1.0_f32, accent.gamma_multiply(0.8));
    for g in &m.grips {
        painter.line_segment([to_s(g.node), to_s(g.at)], thin);
    }
    for (i, g) in m.grips.iter().enumerate() {
        let r = if m.grip == Some(i) { 4.5 } else { 3.5 };
        painter.circle(to_s(g.at), r, ground, Stroke::new(1.5_f32, accent));
    }
    // where a click would add a node
    if matches!(app.canvas.node_drag, NodeDrag::None) {
        if let Some(q) = m.split {
            painter.circle(
                to_s(q),
                4.5,
                accent.gamma_multiply(0.35),
                Stroke::new(1.0_f32, accent),
            );
        }
    }
    for (k, p) in m.nodes.iter().enumerate() {
        let s = to_s(*p);
        let (sel, hot) = (app.canvas.node_sel.contains(&k), m.node == Some(k));
        let fill = if sel { accent } else { ground };
        let stroke = Stroke::new(1.5_f32, accent);
        let size = if hot { 9.0 } else { 7.0 };
        if c.node_type(k).is_some_and(|t| t != NodeType::Corner) {
            painter.circle(s, size / 2.0 + 0.5, fill, stroke);
        } else {
            let r = Rect::from_center_size(s, Vec2::splat(size));
            painter.rect_filled(r, 1.5, fill);
            painter.rect_stroke(r, 1.5, stroke, egui::StrokeKind::Middle);
        }
    }
    if let Some((of, sel, refused)) = &app.canvas.refused_nodes {
        let now = app.edited_curve().is_some_and(|(_, c)| Rc::ptr_eq(&c, of));
        if now && *sel == app.canvas.node_sel {
            let dark = painter.ctx().global_style().visuals.dark_mode;
            let warn = crate::msg::colour(Level::Warning, dark);
            for p in refused.iter().filter_map(|k| m.nodes.get(*k)) {
                painter.circle_stroke(to_s(*p), 9.0, Stroke::new(2.0_f32, warn));
            }
        }
    }
}
