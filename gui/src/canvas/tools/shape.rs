//! The tools that draw a shape by dragging (Rectangle, Ellipse or circle, Polygon or star, and the Drill point tool's grid and
//! bolt circle), and the single drill point, placed by a click. The anchor is snapped with the keys held when the button went
//! down; the preview and the shape made on release are one reading of the drag (`draw::evaluate`).
use super::{CanvasEvent, CanvasKey, Hooks, Preview, ToolFrame};
use crate::app::{App, Drag, DrawKind, Mode};
use crate::canvas::draw::{
    commit_draw, draw_anchor, draw_kind, draw_policy, evaluate, point_centre, DrawHud,
};
use crate::canvas::snap::{resolve_point, Policy};
use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};
use patiocnc_core::i18n::tr;
use patiocnc_core::shapes;

pub(super) const HOOKS: Hooks = Hooks {
    event,
    key: |_: &mut App, _: CanvasKey| {},
    hover: |app, _, raw, keys| {
        Some(resolve_point(
            app,
            raw,
            keys.bypass(draw_kind(app).map_or(Policy::Point, draw_policy)),
        ))
    },
    cursor: |_, _| None,
    cancel: |_| false,
    preview,
    paint: |_, _, _, _| {},
    hint: draw_hint,
};

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    match (draw_kind(app), e) {
        (Some(kind), CanvasEvent::DragStart) => {
            if let Some(press) = f.press {
                app.canvas.drag = Drag::Draw {
                    start: draw_anchor(app, kind, press),
                    kind,
                };
            }
        }
        (Some(_), CanvasEvent::DragEnd) => {
            if let (Drag::Draw { start, kind }, Some(cur)) = (&app.canvas.drag, f.pointer) {
                let e = evaluate(app, *kind, *start, cur, f.keys);
                commit_draw(app, e);
            }
            app.canvas.drag = Drag::None;
        }
        // a single drill point: points stay in the tool, so a row of holes is a row of clicks
        (None, CanvasEvent::Click { .. }) => {
            if let Some(w) = f.pointer {
                let p = resolve_point(app, w, f.keys.free()).p;
                let mut pt = [shapes::new_point(p, None)];
                app.stamp_layer(&mut pt);
                let r = patiocnc_core::commands::add_shapes(&mut app.doc, None, pt.to_vec());
                app.command(r);
                app.doc.sel_mut().clear();
            }
        }
        _ => {}
    }
}

/// The shapes the drag would make, with the guide behind them (the grid's box, the bolt circle) and the size readout.
fn preview(
    app: &App,
    ui: &egui::Ui,
    painter: &egui::Painter,
    f: &ToolFrame,
    p: &Preview,
) -> Option<String> {
    let e = p.draw?;
    let to_s = |q: [f64; 2]| f.view.w2s(q);
    let col = p.colour;
    let (a, b) = (e.a, e.b);
    let faint = Stroke::new(1.0_f32, col.gamma_multiply(0.4));
    let outline = |l: &patiocnc_core::model::LoopData| {
        let mut pts: Vec<Pos2> = l
            .pts
            .chunks_exact(2)
            .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
            .collect();
        if let Some(f) = pts.first().copied() {
            pts.push(f);
        }
        egui::Shape::line(pts, Stroke::new(2.0_f32, col))
    };
    match e.kind {
        DrawKind::PointGrid | DrawKind::BoltCircle => {
            for c in e.loops.iter().filter_map(point_centre) {
                let s = to_s(c);
                let st = Stroke::new(2.0_f32, col);
                painter.circle_stroke(s, 4.0, st);
                painter.line_segment([s - Vec2::new(8.0, 0.0), s + Vec2::new(8.0, 0.0)], st);
                painter.line_segment([s - Vec2::new(0.0, 8.0), s + Vec2::new(0.0, 8.0)], st);
            }
            if e.kind == DrawKind::PointGrid {
                painter.rect_stroke(
                    Rect::from_two_pos(to_s(a), to_s(b)),
                    0.0,
                    faint,
                    egui::StrokeKind::Middle,
                );
            } else {
                painter.circle_stroke(
                    to_s(a),
                    (b[0] - a[0]).hypot(b[1] - a[1]) as f32 * app.canvas.scale,
                    faint,
                );
            }
        }
        _ => {
            for l in &e.loops {
                painter.add(outline(l));
            }
            if e.kind == DrawKind::Circle {
                let s = to_s(a);
                let st = Stroke::new(1.0_f32, col);
                painter.line_segment([s - Vec2::new(6.0, 0.0), s + Vec2::new(6.0, 0.0)], st);
                painter.line_segment([s - Vec2::new(0.0, 6.0), s + Vec2::new(0.0, 6.0)], st);
            }
        }
    }
    let l = |v: f64| crate::widgets::fmt_len(ui, v);
    Some(match e.hud {
        DrawHud::Holes { n, radius } => format!("{} holes, radius {}", n, l(radius)),
        DrawHud::Grid { n, w, h } => format!("{} holes, {} × {}", n, l(w), l(h)),
        DrawHud::Radius(r) => format!("radius {}", l(r)),
        DrawHud::Diameter(d) => format!("diameter {}", l(d)),
        DrawHud::Size(w, h) => format!("{} × {}", l(w), l(h)),
    })
}

/// The hint of a tool that draws by dragging (and of the single drill point): the drag and what each key does to it. Rectangles and
/// ellipses use Alt to draw from the centre, so only Ctrl suspends snapping there.
pub(in crate::canvas) fn draw_hint(app: &App) -> &'static str {
    let s = &app.canvas.shapes;
    match app.canvas.mode {
        Mode::Rect => tr("Drag to draw \u{b7} Shift: square \u{b7} Alt: from centre \u{b7} Ctrl: no snapping"),
        Mode::Ellipse if s.circle_mode => tr("Drag from the centre \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} or type centre X, Y and size"),
        Mode::Ellipse => tr("Drag a bounding box \u{b7} Shift: circle \u{b7} Alt: from centre \u{b7} Ctrl: no snapping"),
        Mode::Point if s.point_grid => tr("Drag from corner to corner \u{b7} Shift: square \u{b7} Alt or Ctrl: no snapping"),
        Mode::Point if s.point_ring => tr("Drag from the centre to the first hole \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping"),
        Mode::Point => tr("Click to place a drill point \u{b7} Alt or Ctrl: no snapping \u{b7} Grid and Bolt circle above"),
        _ => tr("Drag from the centre to a corner \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} sides above"),
    }
}
