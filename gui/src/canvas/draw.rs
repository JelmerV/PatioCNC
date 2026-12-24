//! Helpers for the drawing tools: shapes from a drag, snapping the end point, move targets.
use super::snap::*;
use super::*;
use crate::app::DrawKind;

/// The shape the active tool draws by dragging, from the tool and its options; None for the tools that place by clicking.
pub(super) fn draw_kind(app: &App) -> Option<DrawKind> {
    match app.canvas.mode {
        Mode::Point if app.canvas.shapes.point_grid => Some(DrawKind::PointGrid),
        Mode::Point if app.canvas.shapes.point_ring => Some(DrawKind::BoltCircle),
        Mode::Polygon => Some(DrawKind::Polygon),
        Mode::Ellipse if app.canvas.shapes.circle_mode => Some(DrawKind::Circle),
        Mode::Ellipse => Some(DrawKind::Ellipse),
        Mode::Rect => Some(DrawKind::Rect),
        _ => None,
    }
}

/// Which keys suspend snapping while this shape is drawn: Alt draws a rectangle or an ellipse from its centre, so there only Ctrl does.
pub(super) fn draw_policy(kind: DrawKind) -> Policy {
    match kind {
        DrawKind::Rect | DrawKind::Ellipse => Policy::CentreBox,
        _ => Policy::Point,
    }
}

/// The size readout next to the pointer while a shape is drawn, describing the shape that would be made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DrawHud {
    Holes { n: usize, radius: f64 },
    Grid { n: usize, w: f64, h: f64 },
    Radius(f64),
    Diameter(f64),
    Size(f64, f64),
}

/// One reading of a drawing drag: the point the pointer resolved to (what the snap marker and the coordinates show), the guide
/// (the circle or box drawn faintly behind the shape) and the shapes that releasing the button would add. The live preview and the
/// commit both come from here, so the shape made is the shape that was shown.
#[derive(Clone, Debug)]
pub(crate) struct DrawEval {
    pub kind: DrawKind,
    /// The resolved end of the drag: the first hole, the first corner, the point on the circle or the dragged corner.
    pub active: Resolved,
    /// The two corners of the box (grid, rectangle, ellipse) or the centre and the active point (radial shapes).
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// The new shapes, empty when the drag is too small to make one.
    pub loops: Vec<patiocnc_core::model::LoopData>,
    /// The exact circle made (centre and radius), when the shape is one: the Circle tool's, or the Ellipse tool's in a square
    /// box. Its shape in `loops` is the native circle (`shapes::circle_shape`) and the commit adds the same contour.
    pub circle: Option<([f64; 2], f64)>,
    pub hud: DrawHud,
}

/// The centre of a drill point (its octagon's box), not its first vertex.
pub(super) fn point_centre(l: &patiocnc_core::model::LoopData) -> Option<[f64; 2]> {
    shapes::bbox(l).map(|b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])
}

/// Reads a drawing drag from its anchor `start` (already resolved when the button went down) to the raw pointer `raw`, with `keys`.
///
/// - Bolt circle, polygon, star, circle: the end is resolved first (Shift: one of eight directions from the centre); the radius and
///   the angle both come from that one point, so the first hole or corner is exactly where the snap marker is.
/// - Grid of points: the opposite corner; Shift makes the footprint square. The holes themselves are not snapped one by one.
/// - Rectangle, ellipse: the dragged corner; Shift makes it square, Alt draws from the centre (the reflected corner is not snapped).
///
/// Under a square constraint an object snap point that the constrained corner does not reach is dropped for the grid.
pub(super) fn evaluate(
    app: &App,
    kind: DrawKind,
    start: [f64; 2],
    raw: [f64; 2],
    keys: Keys,
) -> DrawEval {
    let bypass = keys.bypass(draw_policy(kind));
    let o = &app.canvas.shapes;
    match kind {
        DrawKind::BoltCircle | DrawKind::Polygon | DrawKind::Circle => {
            let active = if keys.constrain() {
                resolve_directional(app, start, raw, bypass)
            } else {
                resolve_point(app, raw, bypass)
            };
            let (dx, dy) = (active.p[0] - start[0], active.p[1] - start[1]);
            let (r, angle) = (dx.hypot(dy), dy.atan2(dx));
            let loops = match kind {
                DrawKind::BoltCircle => shapes::bolt_circle(
                    start,
                    r,
                    angle,
                    o.point_count.round() as usize,
                    o.point_sweep,
                    None,
                ),
                DrawKind::Polygon => {
                    let inner = if o.poly_star {
                        Some(o.poly_inner / 100.0)
                    } else {
                        None
                    };
                    shapes::new_polygon(start, r, angle, o.poly_sides.round() as usize, inner, None)
                        .into_iter()
                        .collect()
                }
                _ => (r > 0.01)
                    .then(|| shapes::circle_shape(start, r))
                    .flatten()
                    .into_iter()
                    .collect(),
            };
            let circle = (kind == DrawKind::Circle && !loops.is_empty()).then_some((start, r));
            let hud = match kind {
                DrawKind::BoltCircle => DrawHud::Holes {
                    n: loops.len(),
                    radius: r,
                },
                DrawKind::Circle if o.circle_diam => DrawHud::Diameter(2.0 * r),
                _ => DrawHud::Radius(r),
            };
            DrawEval {
                kind,
                active,
                a: start,
                b: active.p,
                loops,
                circle,
                hud,
            }
        }
        DrawKind::PointGrid | DrawKind::Rect | DrawKind::Ellipse => {
            let square = keys.constrain();
            let centre = keys.alt && kind != DrawKind::PointGrid;
            let corners = |p: [f64; 2]| shapes::drag_corners(start, p, square, centre);
            let mut active = resolve_point(app, raw, bypass);
            let (mut a, mut b) = corners(active.p);
            // a snap point the square corner does not reach is not used: the corner follows the grid instead
            if active.hit.is_some() && !same_point(b, active.p) {
                active = Resolved::raw(app.grid_snap(raw));
                (a, b) = corners(active.p);
            }
            if square {
                active.p = b;
            }
            let (w, h) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
            if kind == DrawKind::PointGrid {
                let (cols, rows) = (
                    o.grid_cols.round().max(1.0) as usize,
                    o.grid_rows.round().max(1.0) as usize,
                );
                let grid = |a: [f64; 2], b: [f64; 2]| {
                    // several columns (rows) on top of each other would be the same holes drilled twice
                    let collapsed = (cols > 1 && (b[0] - a[0]).abs() < 0.01)
                        || (rows > 1 && (b[1] - a[1]).abs() < 0.01);
                    if collapsed {
                        vec![]
                    } else {
                        shapes::point_grid(a, b, cols, rows, None)
                    }
                };
                let mut loops = grid(a, b);
                // a single row or column does not use the dragged corner's other coordinate: a snap point counts only where a hole is
                if active.hit.is_some_and(|h| {
                    !loops
                        .iter()
                        .filter_map(point_centre)
                        .any(|c| same_point(c, h.p))
                }) {
                    active = Resolved::raw(app.grid_snap(raw));
                    (a, b) = corners(active.p);
                    if square {
                        active.p = b;
                    }
                    loops = grid(a, b);
                }
                let hud = DrawHud::Grid {
                    n: loops.len(),
                    w: (b[0] - a[0]).abs(),
                    h: (b[1] - a[1]).abs(),
                };
                return DrawEval {
                    kind,
                    active,
                    a,
                    b,
                    loops,
                    circle: None,
                    hud,
                };
            }
            // an ellipse in a square box is a circle: the exact one the Circle tool draws
            let circle = (kind == DrawKind::Ellipse && w > 0.01 && shapes::box_is_square(a, b))
                .then(|| ([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], w / 2.0));
            let loops = if w > 0.01 && h > 0.01 {
                match circle {
                    Some((c, r)) => shapes::circle_shape(c, r).into_iter().collect(),
                    None if kind == DrawKind::Rect => {
                        vec![shapes::new_rect(a, b, o.rectangle_radius(), None)]
                    }
                    None => vec![shapes::new_ellipse(a, b, None)],
                }
            } else {
                vec![]
            };
            DrawEval {
                kind,
                active,
                a,
                b,
                circle: circle.filter(|_| !loops.is_empty()),
                loops,
                hud: DrawHud::Size(w, h),
            }
        }
    }
}

/// The anchor of a drawing drag: where the button went down, snapped by the keys held then (Alt keeps snapping for a rectangle or an
/// ellipse, where it means "from the centre").
pub(super) fn draw_anchor(app: &App, kind: DrawKind, press: Sample) -> [f64; 2] {
    resolve_point(app, press.w, press.keys.bypass(draw_policy(kind))).p
}

/// Adds the shapes of a finished drawing drag: drill points stay in the tool (and nothing is selected), any other shape is selected
/// and hands back to the Select tool. One undo step either way. A circle is added as the exact native circle it was shown as.
pub(super) fn commit_draw(app: &mut App, e: DrawEval) {
    let mut loops = e.loops;
    if loops.is_empty() {
        return;
    }
    if let Some((c, r)) = e.circle {
        app.add_circle(c, r);
        return;
    }
    match e.kind {
        DrawKind::PointGrid | DrawKind::BoltCircle => {
            app.stamp_layer(&mut loops);
            let r = patiocnc_core::commands::add_shapes(&mut app.doc, None, loops);
            app.command(r);
            app.doc.sel_mut().clear();
        }
        _ => {
            if let Some(l) = loops.pop() {
                app.add_loop(l);
            }
        }
    }
}

/// A click of the Line tool: the point (Shift: on one of eight directions from the previous point) and whether it closes the shape
/// on its first point. Closing by coming near the first point is a snap of its own: Alt or Ctrl turns it off (C still closes), and
/// with Shift it closes only when the first point lies on the constrained direction.
pub(super) fn line_point(app: &App, view: &View, raw: [f64; 2], keys: Keys) -> (Resolved, bool) {
    point_after(app, view, &app.canvas.poly, 3, raw, keys)
}

/// [`line_point`] after the points `placed` (the Line tool's, or the Path tool's nodes): closing needs `min_close` of them.
pub(super) fn point_after(
    app: &App,
    view: &View,
    placed: &[[f64; 2]],
    min_close: usize,
    raw: [f64; 2],
    keys: Keys,
) -> (Resolved, bool) {
    let r = match placed.last() {
        Some(&last) if keys.constrain() => resolve_directional(app, last, raw, keys.free()),
        _ => resolve_point(app, raw, keys.free()),
    };
    let close = placed.len() >= min_close.max(1)
        && !keys.free()
        && view.w2s(placed[0]).distance(view.w2s(r.p)) < 10.0
        && (!keys.constrain() || {
            let last = placed[placed.len() - 1];
            let d = [placed[0][0] - last[0], placed[0][1] - last[1]];
            let c = patiocnc_core::alignment::constrain(d).0;
            (c[0] - d[0]).abs() < 1e-6 && (c[1] - d[1]).abs() < 1e-6
        });
    (r, close)
}

/// A point of the Measure tool: a snap point, else the nearest point on an edge ([`edge_snap`]), else the grid. Shift keeps the second
/// point on the horizontal or the vertical through the first (the larger of the raw X and Y offsets decides); an object snap point off
/// that line is not used (the free coordinate stops where the line crosses an edge within reach, or else follows the grid).
pub(super) fn measure_point(app: &App, raw: [f64; 2], keys: Keys) -> Resolved {
    let r = resolve_point(app, raw, keys.free());
    let on_edge = |p, held| {
        let hit = (!keys.free()).then(|| edge_snap(app, p, held)).flatten();
        hit.map(|h| Resolved {
            p: h.p,
            hit: Some(h),
        })
    };
    let Some(a) = app
        .canvas
        .measure
        .first()
        .copied()
        .filter(|_| keys.constrain() && app.canvas.measure.len() == 1)
    else {
        return if r.hit.is_some() {
            r
        } else {
            on_edge(raw, None).unwrap_or(r)
        };
    };
    // the coordinate that is held: Y on a horizontal measurement, X on a vertical one
    let held = if (raw[0] - a[0]).abs() >= (raw[1] - a[1]).abs() {
        1
    } else {
        0
    };
    let r = if r.hit.is_some_and(|h| (h.p[held] - a[held]).abs() > 1e-9) {
        Resolved::raw(app.grid_snap(raw))
    } else {
        r
    };
    if r.hit.is_none() {
        let mut p = raw;
        p[held] = a[held];
        if let Some(r) = on_edge(p, Some(held)) {
            return r;
        }
    }
    let mut p = r.p;
    p[held] = a[held];
    Resolved { p, hit: r.hit }
}

/// The resolved pointer of a placing tool before any click or drag: what the marker, the coordinates and the typed-value fields that
/// follow the pointer use. None in the tools that pick shapes rather than places.
pub(super) fn hover_target(app: &App, view: &View, raw: [f64; 2], keys: Keys) -> Option<Resolved> {
    (super::tools::hooks(app.canvas.mode).hover)(app, view, raw, keys)
}

/// Options of the active drawing tool, in a second bar under the palette so the palette itself stays compact.
/// Where the selection's lower-left corner goes while it is dragged: the key points of its box
/// (corners, edge middles, centre) jump to a nearby snap point, otherwise the corner follows the grid.
/// Shift constrains it to the horizontal, the vertical or a 45° diagonal through where it was picked up; Alt or Ctrl (Cmd) moves it freely,
/// with no grid, object snap or alignment guides.
pub(super) fn move_target(
    app: &App,
    start: [f64; 2],
    anchor: [f64; 2],
    applied: [f64; 2],
    cur: [f64; 2],
    keys: Keys,
) -> [f64; 2] {
    let delta = [cur[0] - start[0], cur[1] - start[1]];
    // the box of the selection (its shapes and its placed Parts), already moved by `applied`
    let sel_box = || patiocnc_core::parts::selection_bbox(app.doc.data(), app.doc.selection());
    if keys.constrain() {
        let (delta, axis) = patiocnc_core::alignment::constrain(delta);
        let target = [anchor[0] + delta[0], anchor[1] + delta[1]];
        if keys.free() {
            return target;
        }
        use patiocnc_core::alignment::DragAxis;
        // only the coordinate that moves follows the grid and the alignment guides: the other stays where the drag started
        let mut target = constrained_grid(app, target, axis);
        if app.canvas.snap.osnap_on
            && app.ui.prefs.alignment_guides.unwrap_or(true)
            && matches!(axis, DragAxis::Horizontal | DragAxis::Vertical)
        {
            if let Some(mut b) = sel_box() {
                let offset = [
                    target[0] - anchor[0] - applied[0],
                    target[1] - anchor[1] - applied[1],
                ];
                for a in 0..2 {
                    b[a] += offset[a];
                    b[a + 2] += offset[a];
                }
                let c = patiocnc_core::alignment::correction(
                    b,
                    &alignment_boxes(app),
                    app.canvas.snap.tol_mm,
                );
                let a = if axis == DragAxis::Horizontal { 0 } else { 1 };
                target[a] += c[a];
            }
        }
        return target;
    }
    if keys.free() {
        return [anchor[0] + delta[0], anchor[1] + delta[1]];
    }
    let mut best: Option<([f64; 2], f64, crate::osnap::Hit)> = None;
    if app.canvas.snap.osnap_on {
        if let Some(b) = sel_box() {
            // the box is already at `applied`; this is where it would be with the full drag
            let (ox, oy) = (delta[0] - applied[0], delta[1] - applied[1]);
            let (mx, my) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            let keys = [
                [b[0], b[1]],
                [mx, b[1]],
                [b[2], b[1]],
                [b[0], my],
                [mx, my],
                [b[2], my],
                [b[0], b[3]],
                [mx, b[3]],
                [b[2], b[3]],
            ]
            .map(|q| [q[0] + ox, q[1] + oy]);
            for (q, hit) in keys.iter().zip(app.object_snaps(&keys)) {
                if let Some(h) = hit {
                    let c = [h.p[0] - q[0], h.p[1] - q[1]];
                    let d = c[0].hypot(c[1]);
                    if best.is_none_or(|(_, bd, _)| d < bd) {
                        best = Some((c, d, h));
                    }
                }
            }
        }
    }
    app.canvas.snap_hit.set(best.map(|b| b.2));
    match best {
        Some((c, _, _)) => [anchor[0] + delta[0] + c[0], anchor[1] + delta[1] + c[1]],
        None => {
            let mut target = app.grid_snap([anchor[0] + delta[0], anchor[1] + delta[1]]);
            if app.canvas.snap.osnap_on && app.ui.prefs.alignment_guides.unwrap_or(true) {
                if let Some(mut b) = sel_box() {
                    let offset = [
                        target[0] - anchor[0] - applied[0],
                        target[1] - anchor[1] - applied[1],
                    ];
                    for axis in 0..2 {
                        b[axis] += offset[axis];
                        b[axis + 2] += offset[axis];
                    }
                    let c = patiocnc_core::alignment::correction(
                        b,
                        &alignment_boxes(app),
                        app.canvas.snap.tol_mm,
                    );
                    target[0] += c[0];
                    target[1] += c[1];
                }
            }
            target
        }
    }
}

pub(super) fn alignment_boxes(app: &App) -> Vec<[f64; 4]> {
    app.doc
        .data()
        .loops
        .iter()
        .filter(|l| !app.doc.selection().contains(&l.id) && !app.doc.data().shape_hidden(l))
        .filter_map(shapes::bbox)
        .collect()
}
/// The alignment guides and gaps of the selection while it is moved; none while Alt or Ctrl moves it freely (`free`), even where it
/// happens to line up, as nothing is aligned then.
pub(super) fn paint_alignment(
    ui: &Ui,
    app: &App,
    painter: &egui::Painter,
    view: &View,
    free: bool,
) {
    if free
        || !matches!(app.canvas.drag, Drag::Move { .. })
        || !app.ui.prefs.alignment_guides.unwrap_or(true)
    {
        return;
    }
    let Some(b) = patiocnc_core::parts::selection_bbox(app.doc.data(), app.doc.selection()) else {
        return;
    };
    let col = app.ui.theme.shape_selected();
    for g in patiocnc_core::alignment::guides(b, &alignment_boxes(app), 0.01) {
        let a = view.w2s(g.from);
        let b = view.w2s(g.to);
        egui::Shape::dashed_line(&[a, b], Stroke::new(1.0_f32, col), 5.0, 4.0)
            .into_iter()
            .for_each(|s| {
                painter.add(s);
            });
        if g.gap {
            let distance = (g.to[0] - g.from[0]).hypot(g.to[1] - g.from[1]);
            let text = crate::widgets::fmt_len(ui, distance);
            let galley = painter.layout_no_wrap(text, egui::FontId::proportional(11.0), col);
            let at = a.lerp(b, 0.5) - galley.size() / 2.0;
            painter.rect_filled(
                Rect::from_min_size(at - Vec2::splat(2.0), galley.size() + Vec2::splat(4.0)),
                2.0,
                app.ui.theme.view(),
            );
            painter.galley(at, galley, col);
        }
    }
}

#[cfg(test)]
mod guide_tests {
    use super::*;
    #[test]
    fn movement_displays_gaps_only_during_the_drag() {
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        app.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None),
                shapes::new_rect([30.0, 0.0], [40.0, 10.0], 0.0, None),
            ]
        });
        let first = app.doc.data().loops[0].id;
        app.doc.sel_mut().insert(first);
        let view = View {
            scale: 2.0,
            offset: Vec2::new(10.0, 100.0),
            origin: Pos2::ZERO,
        };
        for moving in [true, false] {
            app.canvas.drag = if moving {
                Drag::Move {
                    start: [0.0; 2],
                    anchor: [0.0; 2],
                    applied: [0.0; 2],
                }
            } else {
                Drag::None
            };
            for free in [false, true] {
                let out = crate::headless::run_ui(&ctx, Default::default(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        paint_alignment(ui, &app, ui.painter(), &view, free)
                    });
                });
                let gap = out
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="20 mm"));
                assert_eq!(gap, moving && !free, "moving {moving}, free {free}");
            }
        }
    }
}
