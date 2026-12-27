//! The Path tool (native curves CV2d): draws a native curve shape node by node. A click places a corner node (a straight
//! segment from the one before); a press-drag places a smooth node where the button went down, the drag setting its outgoing
//! handle (the incoming one mirrors it). Points snap as the Line tool's do (Shift: horizontal, vertical or 45° from the
//! previous node, or of a handle from its node; Alt or Ctrl: no snapping). Enter, a double click or a right-click ends the
//! path open; C, a click on the first node or a drag from it closes it. Esc drops the nodes placed so far.
//!
//! **Arcs** (CV2d increment 4): O makes the next segment a three-point arc: the next click places the point it passes
//! through (a small ring), the click after it its end (or the first node, closing the path with the arc), and the segment
//! after is a line again; O once more goes back to a line. A drag at the end gives that node a handle as usual. O is the
//! arc's key because A is Arrange's, which every step's action list takes first. Typed values (the Line tool's panel:
//! X and Y, then length and angle) place a corner, or with O the through-point and then the end (`PenInput::place`).
//!
//! The geometry is `curve::pen::contour`'s, for the preview and the commit alike, so what is drawn is what is made; the shape
//! is made by `commands::curves::add_contour`, one undo step.
use super::{CanvasEvent, CanvasKey, Hooks, Preview, ToolFrame};
use crate::app::{App, PenDrag, View};
use crate::canvas::draw::point_after;
use crate::canvas::snap::{resolve_directional, resolve_point, Keys, Resolved};
use eframe::egui::{self, Color32, Stroke};
use patiocnc_core::curve::pen::{self, Node};
use patiocnc_core::curve::{Contour, LowerLimits, Pt};
use patiocnc_core::i18n::tr;

pub(super) const HOOKS: Hooks = Hooks {
    event,
    key,
    hover: |app, view, raw, keys| {
        Some(match app.canvas.pen.drag {
            Some(d) => handle_point(app, d, raw, keys),
            None => path_point(app, view, raw, keys).0,
        })
    },
    cursor: |_, _| None,
    cancel: |app| {
        let had = !app.canvas.pen.is_empty();
        app.canvas.pen.clear();
        had
    },
    preview,
    paint: |_, _, _, _| {},
    hint: |app| {
        // the button is down and bends the curve: only the keys of a drag do anything
        if app.canvas.pen.drag.is_some() {
            return tr("Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping");
        }
        match (app.canvas.pen.arc, app.canvas.pen.via) {
        (true, None) => tr("Arc: click a point it passes through \u{b7} O: back to a line \u{b7} Shift: horizontal, vertical or 45° \u{b7} Esc cancels"),
        (true, Some(_)) => tr("Arc: click its end, or drag to give the end a handle \u{b7} O: back to a line \u{b7} C closes with the arc \u{b7} Esc cancels"),
        _ => tr("Click: corner \u{b7} Drag: curve \u{b7} O: arc \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} Enter ends \u{b7} C closes \u{b7} Esc cancels"),
    }
    },
};

/// Where a click would place the next node, and whether it would close the path on its first node instead (only when the
/// closed shape is a valid one: two corner nodes closed are no shape, so the click places a node there).
fn path_point(app: &App, view: &View, raw: Pt, keys: Keys) -> (Resolved, bool) {
    let placed: Vec<Pt> = app.canvas.pen.nodes.iter().map(|n| n.p).collect();
    let (r, close) = point_after(app, view, &placed, 2, raw, keys);
    // the through-point of an arc is not a closing click
    let through = app.canvas.pen.arc && app.canvas.pen.via.is_none();
    (
        r,
        close && !through && pen::contour(&app.canvas.pen.closing_nodes(), true).is_ok(),
    )
}

/// Where a drag puts the outgoing handle of its node: snapped as a point, or with Shift on one of eight directions from the
/// node.
fn handle_point(app: &App, d: PenDrag, raw: Pt, keys: Keys) -> Resolved {
    let Some(anchor) = app.canvas.pen.nodes.get(d.node).map(|n| n.p) else {
        return Resolved::raw(raw);
    };
    if keys.constrain() {
        resolve_directional(app, anchor, raw, keys.free())
    } else {
        resolve_point(app, raw, keys.free())
    }
}

/// Makes the shape of the nodes placed so far and empties the tool. Closing a path that has no area makes it open; fewer than
/// two nodes make nothing.
pub(super) fn finish(app: &mut App, close: bool) {
    let closing = app.canvas.pen.closing_nodes();
    let nodes = std::mem::take(&mut app.canvas.pen.nodes);
    let nodes = if close { closing } else { nodes };
    app.canvas.pen.clear();
    let c = match pen::contour(&nodes, close) {
        Err(_) if close => pen::contour(&nodes, false),
        r => r,
    };
    if let Ok(c) = c {
        app.add_contour(c);
    }
}

/// The dragged node with its handle where the pointer is now, and its index.
fn dragged(app: &App, f: &ToolFrame) -> Option<(usize, Node)> {
    let (d, w) = (app.canvas.pen.drag?, f.pointer?);
    let n = app.canvas.pen.nodes.get(d.node)?;
    let h = handle_point(app, d, w, f.keys).p;
    Some((d.node, Node::smooth(n.p, h).with_via(n.via)))
}

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    match e {
        CanvasEvent::Click { double } => {
            let Some(w) = f.pointer else { return };
            let (r, close) = path_point(app, f.view, w, f.keys);
            if close {
                finish(app, true);
                return;
            }
            app.canvas.pen.place(r.p);
            if double {
                finish(app, false);
            }
        }
        // the press places the node (or, on the first node of two or more, is the closing node); the drag sets its handle
        CanvasEvent::DragStart => {
            let Some(press) = f.press else { return };
            // closes on the first node only as a click there would: when the closed shape is valid
            let (r, close) = path_point(app, f.view, press.w, press.keys);
            // an arc's through-point is placed by the press: the drag does nothing more
            if app.canvas.pen.arc && app.canvas.pen.via.is_none() {
                app.canvas.pen.place(r.p);
                return;
            }
            if close {
                app.canvas.pen.start_closing();
                return;
            }
            app.canvas.pen.place(r.p);
            app.canvas.pen.drag = Some(PenDrag {
                node: app.canvas.pen.nodes.len() - 1,
                close: false,
                was: None,
            });
        }
        CanvasEvent::Drag | CanvasEvent::DragEnd => {
            if let Some((i, n)) = dragged(app, f) {
                app.canvas.pen.nodes[i] = n;
            }
            if !matches!(e, CanvasEvent::DragEnd) {
                return;
            }
            if app.canvas.pen.drag.take().is_some_and(|d| d.close) {
                finish(app, true);
            }
        }
        // the right-click ends the path, drops a single node, or with nothing placed is Esc
        CanvasEvent::SecondaryClick => {
            if app.canvas.pen.nodes.len() >= 2 {
                finish(app, false);
            } else if !app.canvas.pen.is_empty() {
                app.canvas.pen.clear();
            } else {
                app.ui.esc_request = true;
            }
        }
    }
}

fn key(app: &mut App, k: CanvasKey) {
    // while the button is down, the node it bends or the closing it began would go along into the shape
    if app.canvas.pen.is_empty() || app.canvas.pen.drag.is_some() {
        return;
    }
    match k {
        CanvasKey::Enter => finish(app, false),
        CanvasKey::C => finish(app, true),
        CanvasKey::O => {
            let p = &mut app.canvas.pen;
            p.arc = !p.arc;
            p.via = None;
        }
        _ => {}
    }
}

/// What the preview draws: the contour the nodes make now with, when no drag runs, the node a click would place (or the
/// path closed, when the click would close it). `None` when there is nothing to draw yet.
pub(crate) fn preview_contour(
    app: &App,
    view: &View,
    hover: Option<Pt>,
    keys: Keys,
) -> Option<Contour> {
    let pen_in = &app.canvas.pen;
    if let Some(d) = pen_in.drag {
        return pen::contour(&pen_in.nodes, d.close)
            .or_else(|_| pen::contour(&pen_in.nodes, false))
            .ok();
    }
    let next = hover
        .filter(|_| app.canvas.dyn_in.is_none())
        .map(|w| path_point(app, view, w, keys));
    // before an arc's through-point is placed, the line to the pointer shows where it would go
    match next {
        Some((_, true)) => pen::contour(&app.canvas.pen.closing_nodes(), true).ok(),
        Some((r, false)) => pen::with_live(&pen_in.nodes, Some(app.canvas.pen.next_node(r.p))).ok(),
        None => pen::with_live(&pen_in.nodes, None).ok(),
    }
}

/// The points of a previewed contour (mm; closed: the first again at the end), within a quarter pixel at `scale` (pixels per
/// mm): a preview needs no more, whatever the zoom.
pub(crate) fn on_screen(c: &Contour, scale: f32) -> Vec<Pt> {
    let tol = (0.25 / scale as f64).max(1e-4);
    let Ok(l) = c.lower(
        tol,
        LowerLimits {
            max_points: 200_000,
        },
        &|| false,
    ) else {
        return Vec::new();
    };
    let mut pts = l.pts;
    if l.closed {
        if let Some(&first) = pts.first() {
            pts.push(first);
        }
    }
    pts
}

/// A node's handles: the line through it and a ring at each end.
fn draw_handles(painter: &egui::Painter, view: &View, n: &Node, colour: Color32) {
    let (Some(o), Some(i)) = (n.handle_out(), n.handle_in()) else {
        return;
    };
    let thin = Stroke::new(1.0_f32, colour);
    painter.line_segment([view.w2s(i), view.w2s(o)], thin);
    for h in [i, o] {
        painter.circle_stroke(view.w2s(h), 3.5, thin);
    }
}

/// The path so far and the segment to where the next click would go, the nodes and the handles of the node being dragged
/// (else of the last node); the live segment's length beside the pointer.
fn preview(
    app: &App,
    ui: &egui::Ui,
    painter: &egui::Painter,
    f: &ToolFrame,
    p: &Preview,
) -> Option<String> {
    let pen_in = &app.canvas.pen;
    if pen_in.is_empty() {
        return None;
    }
    let c = preview_contour(app, f.view, f.hover, f.keys);
    if let Some(c) = &c {
        let pts = on_screen(c, f.view.scale);
        painter.add(egui::Shape::line(
            pts.iter().map(|&q| f.view.w2s(q)).collect(),
            Stroke::new(2.0_f32, p.colour),
        ));
    }
    let shown = pen_in
        .drag
        .map_or(pen_in.nodes.len().checked_sub(1), |d| Some(d.node));
    if let Some(n) = shown.and_then(|i| pen_in.nodes.get(i)) {
        draw_handles(painter, f.view, n, p.colour.gamma_multiply(0.7));
    }
    for (i, n) in pen_in.nodes.iter().enumerate() {
        let r = if i == 0 { 4.0 } else { 3.0 };
        painter.circle_filled(f.view.w2s(n.p), r, p.colour);
    }
    // an arc's through-point: a ring
    if let Some(m) = pen_in.via.filter(|_| pen_in.arc) {
        painter.circle_stroke(f.view.w2s(m), 4.0, Stroke::new(1.5_f32, p.colour));
    }
    // the length of the segment the pointer is drawing
    let c = c.filter(|_| f.hover.is_some() && pen_in.drag.is_none())?;
    let last = c.segs.len().checked_sub(1)?;
    let seg = Contour::of(c.seg_from(last), vec![c.segs[last]], false);
    seg.length(1e-3)
        .ok()
        .map(|len| crate::widgets::fmt_len(ui, len))
}
