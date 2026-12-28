//! The Line tool: each click places a point of a polyline. A double click, Enter or a right-click ends it open; C, or a click
//! on the first point, closes it. Esc drops the points placed so far.
use super::{CanvasEvent, CanvasKey, Hooks, Preview, ToolFrame};
use crate::app::App;
use crate::canvas::draw::line_point;
use crate::canvas::snap::same_point;
use eframe::egui::{self, Pos2, Stroke};
use patiocnc_core::i18n::tr;
use patiocnc_core::shapes::Drawing;

pub(super) const HOOKS: Hooks = Hooks {
    event,
    key,
    hover: |app, view, raw, keys| Some(line_point(app, view, raw, keys).0),
    cursor: |_, _| None,
    cancel: |app| {
        let had = !app.canvas.poly.is_empty();
        app.canvas.poly.clear();
        had
    },
    preview,
    paint: |_, _, _, _| {},
    hint: |_| {
        tr("Click points \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} Enter ends \u{b7} C closes \u{b7} Esc cancels")
    },
};

/// Makes the shape of the points placed so far (closed or open) and empties the tool; nothing with fewer than two points.
pub(super) fn finish(app: &mut App, close: bool) {
    let line = Drawing::Line {
        points: std::mem::take(&mut app.canvas.poly),
        closed: close,
    };
    if line.shape().is_some() {
        app.add_drawn(&line);
    }
}

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    match e {
        CanvasEvent::Click { double } => {
            let Some(w) = f.pointer else { return };
            let (r, close) = line_point(app, f.view, w, f.keys);
            if close {
                finish(app, true);
            } else {
                if app.canvas.poly.last().is_none_or(|l| !same_point(*l, r.p)) {
                    app.canvas.poly.push(r.p);
                }
                if double {
                    finish(app, false);
                }
            }
        }
        // the right-click ends the line, drops a single point, or with nothing placed is Esc
        CanvasEvent::SecondaryClick => {
            if app.canvas.poly.len() >= 2 {
                finish(app, false);
            } else if !app.canvas.poly.is_empty() {
                app.canvas.poly.clear();
            } else {
                app.ui.esc_request = true;
            }
        }
        _ => {}
    }
}

fn key(app: &mut App, k: CanvasKey) {
    if app.canvas.poly.is_empty() {
        return;
    }
    match k {
        CanvasKey::Enter => finish(app, false),
        CanvasKey::C => finish(app, true),
        _ => {}
    }
}

/// The points placed so far and the segment to where the next click would go, with its length beside the pointer (not while
/// values are typed: the typed segment shows instead).
fn preview(
    app: &App,
    ui: &egui::Ui,
    painter: &egui::Painter,
    f: &ToolFrame,
    p: &Preview,
) -> Option<String> {
    if app.canvas.poly.is_empty() {
        return None;
    }
    let to_s = |q: [f64; 2]| f.view.w2s(q);
    let mut pts: Vec<Pos2> = app.canvas.poly.iter().map(|q| to_s(*q)).collect();
    let mut hud = None;
    if let (Some(c), Some(&last), true) =
        (p.next, app.canvas.poly.last(), app.canvas.dyn_in.is_none())
    {
        hud = Some(crate::widgets::fmt_len(
            ui,
            (c[0] - last[0]).hypot(c[1] - last[1]),
        ));
        pts.push(to_s(c));
    }
    painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, p.colour)));
    for q in &app.canvas.poly {
        painter.circle_filled(to_s(*q), 3.0, p.colour);
    }
    hud
}
