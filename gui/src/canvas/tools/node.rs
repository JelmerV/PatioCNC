//! Edit points. The tool: a click on a shape starts editing its points. The session (started by the tool, a double click in
//! Select or the Edit points context row): drag a point (the selected points follow), drag a box to select points, click an edge to
//! add a point, click another shape to edit that one; Delete removes the selected points, the arrows move them, a tool's key
//! leaves for that tool, and Esc drops the point selection, then ends the session. On a native curve shape the session edits
//! its nodes and handles instead (`curve_nodes`).
use super::curve_nodes;
use super::{CanvasEvent, CanvasKey, Hooks, Session, ToolFrame};
use crate::app::{App, Mode, NodeDrag};
use crate::canvas::nodes::{enter_node_edit, node_at, set_mode};
use crate::canvas::snap;
use eframe::egui::{self, Color32, Rect, Stroke, Vec2};
use patiocnc_core::i18n::tr;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;

/// The Edit points tool, before a shape is picked.
pub(super) const TOOL: Hooks = Hooks {
    event: |app, f, e| {
        if let (CanvasEvent::Click { .. }, Some(h)) =
            (e, f.hover.and_then(|w| app.pick_shape(w, f.tol)))
        {
            enter_node_edit(app, h);
        }
    },
    key: |_, _| {},
    hover: |_, _, _, _| None,
    cursor: |app, f| {
        f.hover
            .and_then(|w| app.pick_shape(w, f.tol))
            .map(|_| egui::CursorIcon::PointingHand)
    },
    cancel: |_| false,
    preview: |_, _, _, _, _| None,
    paint: |_, _, _, _| {},
    hint: |_| tr("Click a shape to edit its points"),
};

/// Editing the points of one shape.
pub(super) const SESSION: Session = Session {
    active: |app| app.canvas.node_edit.is_some(),
    begin,
    end,
    allowed: |p| p.edit_points,
    right_click_is_esc: true,
    hooks: Hooks {
        event,
        key,
        hover: |_, _, _, _| None,
        cursor,
        cancel,
        preview: |_, _, _, _, _| None,
        paint,
        hint: |app| match app.canvas.node_drag {
            NodeDrag::Move { .. } | NodeDrag::Curve { .. } | NodeDrag::CurveHandle { .. } => {
                tr("Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping")
            }
            _ if app.edited_curve().is_some() => tr(
                "Drag a node or a handle \u{b7} click a segment to add a node \u{b7} Del removes",
            ),
            _ => tr("Drag a point \u{b7} click an edge to add one \u{b7} Del removes"),
        },
    },
};

fn end(app: &mut App) {
    app.canvas.node_edit = None;
    app.canvas.node_corners.clear();
    app.canvas.node_drag = NodeDrag::None;
}

/// The shape being edited and its points, while it exists.
fn edited(app: &App) -> Option<(patiocnc_core::ids::ObjectId, Vec<[f64; 2]>)> {
    let id = app.canvas.node_edit?;
    let l = app.doc.data().loops.iter().find(|l| l.id == id)?;
    Some((id, shapes::points(l)))
}

/// A shape that is gone ends the session; selected points past its last are dropped.
fn begin(app: &mut App) {
    if let Some((_, c)) = app.edited_curve() {
        let n = c.node_count();
        // a released node that is not smooth any more (its handle was dragged alone, or an undo) is a corner: let go
        let smooth: std::collections::BTreeSet<usize> =
            (0..n).filter(|&k| c.is_smooth(k)).collect();
        app.canvas.node_sel.retain(|&i| i < n);
        // (not during a handle drag, so that Esc gives back a released node as it was)
        if !matches!(app.canvas.node_drag, NodeDrag::CurveHandle { .. }) {
            app.canvas.node_corners.retain(|k| smooth.contains(k));
        }
        return;
    }
    match edited(app) {
        Some((_, pts)) => app.canvas.node_sel.retain(|&i| i < pts.len()),
        None => end(app),
    }
}

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    if let Some((id, c)) = app.edited_curve() {
        let c = c.clone();
        return curve_nodes::event(app, f, e, id, c);
    }
    let Some((id, pts)) = edited(app) else { return };
    let shift = f.keys.shift;
    match e {
        CanvasEvent::DragStart => {
            let Some(press) = f.press else { return };
            let w = press.w;
            app.canvas.node_drag = match node_at(app, &pts, w) {
                Some(k) => {
                    if !app.canvas.node_sel.contains(&k) {
                        if !press.keys.shift {
                            app.canvas.node_sel.clear();
                        }
                        app.canvas.node_sel.insert(k);
                    }
                    NodeDrag::Move {
                        start: w,
                        base: pts[k],
                        applied: [0.0, 0.0],
                    }
                }
                None => NodeDrag::Box { start: w },
            };
        }
        // the point follows the pointer while it moves and once more where the button comes up
        CanvasEvent::Drag => {
            let (
                NodeDrag::Move {
                    start,
                    base,
                    applied,
                },
                Some(cur),
            ) = (&app.canvas.node_drag, f.pointer)
            else {
                return;
            };
            let (start, base, applied) = (*start, *base, *applied);
            // Shift: along the horizontal, the vertical or a diagonal through where the point was; Alt or Ctrl: no snapping.
            // The picked point is the reference; the other selected points keep their offsets to it.
            let r = snap::resolve_translation(app, base, start, cur, f.keys);
            app.canvas.snap_hit.set(r.hit);
            let t = r.p;
            let desired = [t[0] - base[0], t[1] - base[1]];
            let step = [desired[0] - applied[0], desired[1] - applied[1]];
            if step[0].abs() > 1e-9 || step[1].abs() > 1e-9 {
                let nodes = app.canvas.node_sel.clone();
                let ids = Selection::from([id]);
                let r = patiocnc_core::commands::edit_shapes(&mut app.doc, None, &ids, true, |l| {
                    shapes::move_points(l, &nodes, step[0], step[1]);
                });
                app.command(r);
                app.canvas.node_drag = NodeDrag::Move {
                    start,
                    base,
                    applied: desired,
                };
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
                if !shift {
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
                if shift {
                    if !app.canvas.node_sel.remove(&k) {
                        app.canvas.node_sel.insert(k);
                    }
                } else {
                    app.canvas.node_sel.clear();
                    app.canvas.node_sel.insert(k);
                }
                return;
            }
            let Some(mut l) = app.doc.data().loops.iter().find(|l| l.id == id).cloned() else {
                return;
            };
            if let Some(k) = shapes::insert_point(&mut l, w, f.tol) {
                let ids = Selection::from([id]);
                let r =
                    patiocnc_core::commands::edit_shapes(&mut app.doc, None, &ids, false, |s| {
                        *s = l.clone()
                    });
                app.command(r);
                app.canvas.node_sel.clear();
                app.canvas.node_sel.insert(k);
            } else if let Some(h) = app.pick_shape(w, f.tol).filter(|&h| h != id) {
                enter_node_edit(app, h); // clicking another shape edits that one instead
            } else if !shift {
                app.canvas.node_sel.clear();
            }
        }
        CanvasEvent::SecondaryClick => {}
    }
}

fn key(app: &mut App, k: CanvasKey) {
    if app.edited_curve().is_some() {
        return curve_nodes::key(app, k);
    }
    let Some((id, _)) = edited(app) else { return };
    match k {
        // another tool's key leaves point editing for it
        CanvasKey::Tool(m) if m != Mode::Node => set_mode(app, m),
        CanvasKey::Delete if !app.canvas.node_sel.is_empty() => {
            let Some(mut probe) = app.doc.data().loops.iter().find(|l| l.id == id).cloned() else {
                return;
            };
            if shapes::delete_points(&mut probe, &app.canvas.node_sel) {
                let ids = Selection::from([id]);
                let r =
                    patiocnc_core::commands::edit_shapes(&mut app.doc, None, &ids, false, |l| {
                        *l = probe.clone()
                    });
                app.command(r);
                app.canvas.node_sel.clear();
            }
        }
        CanvasKey::Arrows { x, y, shift } if !app.canvas.node_sel.is_empty() => {
            let [dx, dy] = crate::canvas::arrow_step(app, x, y, shift);
            let nodes = app.canvas.node_sel.clone();
            let ids = Selection::from([id]);
            let r = patiocnc_core::commands::edit_shapes(&mut app.doc, None, &ids, false, |l| {
                shapes::move_points(l, &nodes, dx, dy)
            });
            app.command(r);
        }
        _ => {}
    }
}

/// Esc: the selected points go first, then the session.
fn cancel(app: &mut App) -> bool {
    if edited(app).is_none() {
        return false;
    }
    if curve_nodes::cancel_drag(app) {
        return true;
    }
    if app.canvas.node_sel.is_empty() {
        app.canvas.node_edit = None;
    } else {
        app.canvas.node_sel.clear();
    }
    true
}

/// A point dragged: the closed hand. Otherwise over a point: the open hand; over an edge, where a click adds a point: the cross.
fn cursor(app: &App, f: &ToolFrame) -> Option<egui::CursorIcon> {
    if let Some((_, c)) = app.edited_curve() {
        return curve_nodes::cursor(app, f, c);
    }
    let (id, pts) = edited(app)?;
    match app.canvas.node_drag {
        NodeDrag::Move { .. } => f.pointer.map(|_| egui::CursorIcon::Grabbing),
        NodeDrag::Box { .. } | NodeDrag::Curve { .. } | NodeDrag::CurveHandle { .. } => None,
        NodeDrag::None => {
            let w = f.hover?;
            if node_at(app, &pts, w).is_some() {
                return Some(egui::CursorIcon::Grab);
            }
            let l = app.doc.data().loops.iter().find(|l| l.id == id)?;
            (l.pts.len() >= 4 && shapes::dist_to_loop(l, w) <= f.tol)
                .then_some(egui::CursorIcon::Crosshair)
        }
    }
}

/// The points of the shape (filled when selected, larger under the pointer), the box being dragged, and where a click would add a
/// point.
fn paint(app: &App, painter: &egui::Painter, f: &ToolFrame, _: Option<[f64; 2]>) {
    if let Some((_, c)) = app.edited_curve() {
        return curve_nodes::paint(app, painter, f, c);
    }
    let Some(node_shape) = app
        .canvas
        .node_edit
        .and_then(|id| app.doc.data().loops.iter().find(|l| l.id == id))
    else {
        return;
    };
    let th = app.ui.theme;
    let to_s = |p: [f64; 2]| f.view.w2s(p);
    let pts = shapes::points(node_shape);
    let hov = f.hover.and_then(|w| node_at(app, &pts, w));
    if let NodeDrag::Box { start } = &app.canvas.node_drag {
        if let Some(cur) = f.pointer {
            let r = Rect::from_two_pos(to_s(*start), to_s(cur));
            painter.rect_filled(r, 0.0, th.accent().gamma_multiply(0.12));
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0_f32, th.accent()),
                egui::StrokeKind::Middle,
            );
        }
    }
    // where a click would add a point
    if hov.is_none() && matches!(app.canvas.node_drag, NodeDrag::None) {
        if let Some(w) = f.hover {
            let mut probe = node_shape.clone();
            if let Some(i) = shapes::insert_point(&mut probe, w, f.tol) {
                let q = shapes::points(&probe)[i];
                painter.circle(
                    to_s(q),
                    4.5,
                    th.accent().gamma_multiply(0.35),
                    Stroke::new(1.0_f32, th.accent()),
                );
            }
        }
    }
    // very dense shapes (a flattened circle): small dots instead of handles that would merge into a blob
    let per: f32 = pts
        .windows(2)
        .map(|w| to_s(w[0]).distance(to_s(w[1])))
        .sum();
    let dense = per / (pts.len().max(1) as f32) < 8.0;
    for (k, p) in pts.iter().enumerate() {
        let s = to_s(*p);
        let (sel, hot) = (app.canvas.node_sel.contains(&k), hov == Some(k));
        if dense && !sel && !hot {
            painter.circle_filled(s, 1.6, th.accent());
            continue;
        }
        let r = Rect::from_center_size(s, Vec2::splat(if hot { 9.0 } else { 7.0 }));
        painter.rect_filled(r, 1.5, if sel { th.accent() } else { Color32::WHITE });
        painter.rect_stroke(
            r,
            1.5,
            Stroke::new(1.5_f32, th.accent()),
            egui::StrokeKind::Middle,
        );
    }
}
