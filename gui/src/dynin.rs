//! Typed input while drawing: start typing a number with the Line, Path, Rectangle or Ellipse tool and a small
//! panel takes the exact values (position, length and angle, or width and height). The Path tool takes them as the Line
//! tool does: its first node, then each next node by length and angle from the last (a corner, or with O an arc's
//! through-point and then its end, `PenInput::place`).
use crate::app::{App, Mode};
use eframe::egui::{self, Key, Modifiers, Vec2};
use patiocnc_core::curve::pen;
use patiocnc_core::i18n::tr;
use patiocnc_core::shapes;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The first point of a line: X and Y.
    Start,
    /// The next point of a line: length and angle from the last point.
    Segment,
    /// A rectangle or ellipse: X, Y, width and height (the lower-left corner is X, Y).
    Box,
    /// A circle: centre X, Y and radius (or diameter).
    Circle,
    /// Polygon, star or bolt circle: centre X, Y, radius and the direction of the first corner or hole.
    Radial,
}

#[derive(Clone, Debug)]
pub struct DynIn {
    pub kind: Kind,
    pub vals: Vec<String>,
    pub active: usize,
    pub focus: bool,
    /// The size field is a diameter, not a radius.
    pub diam: bool,
    /// The lengths are in inches (the unit shown), not mm.
    pub inch: bool,
    /// Where the panel hangs, near the pointer where it was when typing began.
    pub pos: egui::Pos2,
}

impl DynIn {
    /// Whether field `k` is an angle (degrees); the others are lengths.
    fn is_angle(&self, k: usize) -> bool {
        matches!((self.kind, k), (Kind::Segment, 1) | (Kind::Radial, 3))
    }
    /// The number in field `k`: mm, or degrees for an angle; `None` when it is empty or cannot be read.
    fn value(&self, k: usize) -> Option<f64> {
        let (s, unit) = (self.vals.get(k)?, if self.inch { 25.4 } else { 1.0 });
        match self.is_angle(k) {
            true => num(s),
            false => crate::widgets::parse_length(s, unit).map(|x| x * unit),
        }
    }
    /// The first field with something in it that is not a number: it must not count as empty.
    fn unreadable(&self) -> Option<usize> {
        (0..self.vals.len()).find(|&k| !self.vals[k].trim().is_empty() && self.value(k).is_none())
    }
    fn labels(&self) -> &'static [&'static str] {
        match self.kind {
            Kind::Start => &["X", "Y"],
            Kind::Segment => &["Length", "Angle"],
            Kind::Box => &["X", "Y", "Width", "Height"],
            Kind::Circle => {
                if self.diam {
                    &["X", "Y", "Diameter"]
                } else {
                    &["X", "Y", "Radius"]
                }
            }
            Kind::Radial => &["X", "Y", "Radius", "Angle"],
        }
    }
}

fn num(s: &str) -> Option<f64> {
    let t = s.trim().replace(',', ".");
    if t.is_empty() {
        None
    } else {
        t.parse::<f64>().ok().filter(|v| v.is_finite())
    }
}

/// What the typed values mean right now, in mm and radians: a length is in the unit shown, or in the one typed after it
/// (`1/4"`, `6 mm`), as in every length field. Empty fields follow the pointer; at least one value must be typed,
/// and every typed one must be a number.
pub enum Out {
    Point([f64; 2]),
    Box([f64; 2], [f64; 2]),
    Circle([f64; 2], f64),
    /// Centre, radius and the angle of the first corner (radians).
    Radial([f64; 2], f64, f64),
}

/// `last` is the previous point of the line being drawn, `hover` the pointer (already snapped), `zero` the XY zero.
pub fn evaluate(
    d: &DynIn,
    last: Option<[f64; 2]>,
    hover: [f64; 2],
    zero: (f64, f64),
) -> Option<Out> {
    let v: Vec<Option<f64>> = (0..d.vals.len()).map(|k| d.value(k)).collect();
    if v.iter().all(|x| x.is_none()) || d.unreadable().is_some() {
        return None;
    }
    match d.kind {
        Kind::Start => Some(Out::Point([
            v[0].map_or(hover[0], |x| x + zero.0),
            v[1].map_or(hover[1], |y| y + zero.1),
        ])),
        Kind::Segment => {
            let last = last?;
            let ang = v[1].map_or_else(
                || (hover[1] - last[1]).atan2(hover[0] - last[0]),
                |a| a.to_radians(),
            );
            let len = v[0].unwrap_or_else(|| (hover[0] - last[0]).hypot(hover[1] - last[1]));
            Some(Out::Point([
                last[0] + len * ang.cos(),
                last[1] + len * ang.sin(),
            ]))
        }
        Kind::Circle => {
            let r = v[2]? / if d.diam { 2.0 } else { 1.0 };
            if r <= 0.005 {
                return None;
            }
            Some(Out::Circle(
                [
                    v[0].map_or(hover[0], |x| x + zero.0),
                    v[1].map_or(hover[1], |y| y + zero.1),
                ],
                r,
            ))
        }
        Kind::Radial => {
            let r = v[2]?;
            if r <= 0.005 {
                return None;
            }
            let ang = v[3].map_or(std::f64::consts::FRAC_PI_2, |a| a.to_radians());
            Some(Out::Radial(
                [
                    v[0].map_or(hover[0], |x| x + zero.0),
                    v[1].map_or(hover[1], |y| y + zero.1),
                ],
                r,
                ang,
            ))
        }
        Kind::Box => {
            let (w, h) = (v[2]?, v[3]?);
            if w.abs() < 0.01 || h.abs() < 0.01 {
                return None;
            }
            let a = [
                v[0].map_or(hover[0], |x| x + zero.0),
                v[1].map_or(hover[1], |y| y + zero.1),
            ];
            Some(Out::Box(a, [a[0] + w, a[1] + h]))
        }
    }
}

/// The point a typed length and angle start from: the Line tool's last point, the Path tool's last node.
fn last_point(app: &App) -> Option<[f64; 2]> {
    match app.canvas.mode {
        Mode::Path => app.canvas.pen.nodes.last().map(|n| n.p),
        _ => app.canvas.poly.last().copied(),
    }
}

/// The circle an ellipse in the square box `a`–`b` is: its centre and radius (an exact native circle is drawn for it).
fn square_circle(a: [f64; 2], b: [f64; 2]) -> Option<([f64; 2], f64)> {
    shapes::box_is_square(a, b).then(|| {
        (
            [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            (b[0] - a[0]).abs() / 2.0,
        )
    })
}

/// What Enter would add, as outlines for the preview (world mm): one polyline per outline or mark.
pub fn preview(app: &App, hover: [f64; 2], zero: (f64, f64)) -> Option<Vec<Vec<[f64; 2]>>> {
    let d = app.canvas.dyn_in.as_ref()?;
    let closed = |l: patiocnc_core::model::LoopData| -> Vec<[f64; 2]> {
        let mut v: Vec<[f64; 2]> = l
            .pts
            .chunks_exact(2)
            .map(|c| [c[0] as f64 / shapes::S, c[1] as f64 / shapes::S])
            .collect();
        if let Some(f) = v.first().copied() {
            v.push(f);
        }
        v
    };
    let cross = |p: [f64; 2]| {
        vec![
            vec![[p[0] - 1.5, p[1]], [p[0] + 1.5, p[1]]],
            vec![[p[0], p[1] - 1.5], [p[0], p[1] + 1.5]],
        ]
    };
    let marks = |v: Vec<patiocnc_core::model::LoopData>| -> Vec<Vec<[f64; 2]>> {
        v.iter()
            .filter_map(shapes::bbox)
            .flat_map(|b| cross([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]))
            .collect()
    };
    match evaluate(d, last_point(app), hover, zero)? {
        Out::Point(p) if app.canvas.mode == Mode::Point => Some(cross(p)),
        // the path with the node Enter would place, as the tool's own preview makes it
        Out::Point(p) if app.canvas.mode == Mode::Path => {
            let live = app.canvas.pen.next_node(p);
            let c = pen::with_live(&app.canvas.pen.nodes, Some(live)).ok()?;
            Some(vec![crate::canvas::on_screen(&c, app.canvas.scale)])
        }
        Out::Point(p) => {
            let mut v: Vec<[f64; 2]> = app.canvas.poly.clone();
            v.push(p);
            Some(vec![v])
        }
        Out::Circle(c, r) => shapes::circle_shape(c, r).map(|l| vec![closed(l)]),
        Out::Radial(c, r, ang) if app.canvas.mode == Mode::Polygon => {
            let inner = if app.canvas.shapes.poly_star {
                Some(app.canvas.shapes.poly_inner / 100.0)
            } else {
                None
            };
            shapes::new_polygon(
                c,
                r,
                ang,
                app.canvas.shapes.poly_sides.round() as usize,
                inner,
                None,
            )
            .map(|l| vec![closed(l)])
        }
        Out::Radial(c, r, ang) => Some(marks(shapes::bolt_circle(
            c,
            r,
            ang,
            app.canvas.shapes.point_count.round() as usize,
            app.canvas.shapes.point_sweep,
            None,
        ))),
        Out::Box(a, b) if app.canvas.mode == Mode::Point => Some(marks(shapes::point_grid(
            a,
            b,
            app.canvas.shapes.grid_cols.round() as usize,
            app.canvas.shapes.grid_rows.round() as usize,
            None,
        ))),
        Out::Box(a, b) => {
            let l = if app.canvas.mode == Mode::Ellipse {
                // a square box makes the exact circle the commit adds
                square_circle(a, b)
                    .and_then(|(c, r)| shapes::circle_shape(c, r))
                    .unwrap_or_else(|| shapes::new_ellipse(a, b, None))
            } else {
                shapes::new_rect(a, b, app.canvas.shapes.rectangle_radius(), None)
            };
            Some(vec![closed(l)])
        }
    }
}

/// Drill points typed in: they join the drawing and the tool stays active.
fn add_points(app: &mut App, v: Vec<patiocnc_core::model::LoopData>) {
    if v.is_empty() {
        return;
    }
    let mut v = v;
    app.stamp_layer(&mut v);
    let r = patiocnc_core::commands::add_shapes(&mut app.doc, None, v);
    app.command(r);
    app.doc.sel_mut().clear();
}

/// Opens the panel when a number is typed over the drawing area, and runs it while it is open.
/// `hover` is the snapped pointer position, `canvas` the drawing area, which the panel stays inside.
pub fn drive(
    ctx: &egui::Context,
    app: &mut App,
    pointer_over: bool,
    hover: Option<[f64; 2]>,
    zero: (f64, f64),
    canvas: egui::Rect,
) {
    let usable = matches!(
        app.canvas.mode,
        Mode::Line | Mode::Path | Mode::Rect | Mode::Ellipse | Mode::Polygon | Mode::Point
    ) && app.canvas.tab_edit.is_none()
        && app.canvas.pen.drag.is_none()
        && app.canvas.node_edit.is_none()
        && matches!(app.canvas.drag, crate::app::Drag::None);
    if !usable {
        app.canvas.dyn_in = None;
        return;
    }
    // the kind follows the tool, and for lines whether a point has been placed
    let want = match app.canvas.mode {
        Mode::Line if app.canvas.poly.is_empty() => Kind::Start,
        Mode::Line => Kind::Segment,
        Mode::Path if app.canvas.pen.is_empty() => Kind::Start,
        Mode::Path => Kind::Segment,
        Mode::Ellipse if app.canvas.shapes.circle_mode => Kind::Circle,
        Mode::Polygon => Kind::Radial,
        Mode::Point if app.canvas.shapes.point_ring => Kind::Radial,
        Mode::Point if app.canvas.shapes.point_grid => Kind::Box,
        Mode::Point => Kind::Start,
        _ => Kind::Box,
    };
    if let Some(d) = &app.canvas.dyn_in {
        if d.kind != want {
            app.canvas.dyn_in = None;
        }
    }

    if app.canvas.dyn_in.is_none() {
        if ctx.egui_wants_keyboard_input() || !pointer_over {
            return;
        }
        let typed = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Text(t)
                    if t.chars()
                        .all(|c| c.is_ascii_digit() || c == '-' || c == '.' || c == ',')
                        && !t.is_empty() =>
                {
                    Some(t.clone())
                }
                _ => None,
            })
        });
        let Some(t) = typed else { return };
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
        let n = match want {
            Kind::Start | Kind::Segment => 2,
            Kind::Circle => 3,
            Kind::Box | Kind::Radial => 4,
        };
        let mut vals = vec![String::new(); n];
        // typing starts in the first field (X), then Tab goes on to Y, the size and so on
        vals[0] = t;
        let at = ctx
            .input(|i| i.pointer.latest_pos())
            .unwrap_or(canvas.center())
            + Vec2::new(18.0, 18.0);
        app.canvas.dyn_in = Some(DynIn {
            kind: want,
            vals,
            active: 0,
            focus: true,
            diam: app.canvas.shapes.circle_diam,
            inch: app.ui.disp_in,
            pos: at,
        });
    }

    // keys first, so Tab does not move the focus out of the panel
    {
        let now = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(crate::csd::DYN_ACTIVE), now));
    }
    let (enter, esc, tab) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::SHIFT, Key::Tab),
        )
    });
    if esc {
        app.canvas.dyn_in = None;
        return;
    }
    let Some(mut d) = app.canvas.dyn_in.clone() else {
        return;
    };
    // the unit named beside the fields is the one they are read in, also when it is switched while the panel is open
    d.inch = app.ui.disp_in;
    if tab {
        d.active = (d.active + 1) % d.vals.len();
        d.focus = true;
    }
    let title = match d.kind {
        Kind::Start if app.canvas.mode == Mode::Point => tr("Drill point"),
        Kind::Radial if app.canvas.mode == Mode::Point => tr("Bolt circle"),
        Kind::Radial => {
            if app.canvas.shapes.poly_star {
                tr("Star")
            } else {
                tr("Polygon")
            }
        }
        Kind::Box if app.canvas.mode == Mode::Point => tr("Point grid"),
        Kind::Start => tr("Start point"),
        Kind::Segment => tr("Next point"),
        Kind::Circle => tr("Circle"),
        Kind::Box => {
            if app.canvas.mode == Mode::Ellipse {
                tr("Ellipse")
            } else {
                tr("Rectangle")
            }
        }
    };
    let labels = d.labels();
    // near where the pointer was, but wholly inside the drawing area
    let (pw, ph) = (330.0, 80.0 + 32.0 * labels.len().div_ceil(2) as f32);
    let at = egui::pos2(
        d.pos
            .x
            .min(canvas.right() - pw - 6.0)
            .max(canvas.left() + 6.0),
        d.pos
            .y
            .min(canvas.bottom() - ph - 48.0)
            .max(canvas.top() + 6.0),
    );
    egui::Area::new(egui::Id::unique("dynin"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    ui.strong(title);
                    egui::Grid::new("dynin_grid")
                        .num_columns(4)
                        .spacing([6.0, 4.0])
                        .show(ui, |ui| {
                            for (k, lab) in labels.iter().enumerate() {
                                ui.label(patiocnc_core::i18n::tr_dyn(lab)); // the words are texts of other windows too
                                let id = egui::Id::unique(("dynin_field", k));
                                let r = crate::theme::components::field(
                                    ui,
                                    egui::TextEdit::singleline(&mut d.vals[k])
                                        .id(id)
                                        .desired_width(64.0),
                                );
                                if d.focus && d.active == k {
                                    r.request_focus();
                                }
                                if r.has_focus() {
                                    d.active = k;
                                }
                                let unit = match (d.is_angle(k), d.inch) {
                                    (true, _) => "°",
                                    (_, true) => "in",
                                    _ => "mm",
                                };
                                ui.weak(unit);
                                if (labels.len() == 4 && k % 2 == 1)
                                    || labels.len() == 2
                                    || (labels.len() == 3 && k != 0)
                                {
                                    ui.end_row();
                                }
                            }
                        });
                    ui.weak(tr("Enter confirms · Tab next · Esc cancels"));
                    ui.weak(tr("Empty fields follow the pointer"));
                });
        });
    d.focus = false;
    if enter {
        let res = hover.and_then(|h| evaluate(&d, last_point(app), h, zero));
        match res {
            Some(Out::Point(p)) if app.canvas.mode == Mode::Point => {
                let op = None;
                add_points(app, vec![shapes::new_point(p, op)]);
                app.canvas.dyn_in = None;
            }
            Some(Out::Point(p)) if app.canvas.mode == Mode::Path => {
                app.canvas.pen.place(p);
                app.canvas.dyn_in = None;
            }
            Some(Out::Point(p)) => {
                app.canvas.poly.push(p);
                app.canvas.dyn_in = None;
            }
            Some(Out::Radial(c, r, ang)) => {
                let op = None;
                if app.canvas.mode == Mode::Polygon {
                    let inner = if app.canvas.shapes.poly_star {
                        Some(app.canvas.shapes.poly_inner / 100.0)
                    } else {
                        None
                    };
                    if let Some(l) = shapes::new_polygon(
                        c,
                        r,
                        ang,
                        app.canvas.shapes.poly_sides.round() as usize,
                        inner,
                        op,
                    ) {
                        app.add_loop(l);
                    }
                } else {
                    add_points(
                        app,
                        shapes::bolt_circle(
                            c,
                            r,
                            ang,
                            app.canvas.shapes.point_count.round() as usize,
                            app.canvas.shapes.point_sweep,
                            op,
                        ),
                    );
                }
                app.canvas.dyn_in = None;
            }
            Some(Out::Box(a, b)) if app.canvas.mode == Mode::Point => {
                let op = None;
                add_points(
                    app,
                    shapes::point_grid(
                        a,
                        b,
                        app.canvas.shapes.grid_cols.round() as usize,
                        app.canvas.shapes.grid_rows.round() as usize,
                        op,
                    ),
                );
                app.canvas.dyn_in = None;
            }
            Some(Out::Circle(c, r)) => {
                app.add_circle(c, r);
                app.canvas.dyn_in = None;
            }
            Some(Out::Box(a, b))
                if app.canvas.mode == Mode::Ellipse && square_circle(a, b).is_some() =>
            {
                if let Some((c, r)) = square_circle(a, b) {
                    app.add_circle(c, r);
                }
                app.canvas.dyn_in = None;
            }
            Some(Out::Box(a, b)) => {
                let op = None;
                let l = if app.canvas.mode == Mode::Ellipse {
                    shapes::new_ellipse(a, b, op)
                } else {
                    shapes::new_rect(a, b, app.canvas.shapes.rectangle_radius(), op)
                };
                app.add_loop(l);
                app.canvas.dyn_in = None;
            }
            None => {
                // nothing is added: back to the field that cannot be read
                if let Some(k) = d.unreadable() {
                    (d.active, d.focus) = (k, true);
                }
                app.canvas.dyn_in = Some(d);
            }
        }
        return;
    }
    app.canvas.dyn_in = Some(d);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(kind: Kind, v: &[&str]) -> DynIn {
        DynIn {
            kind,
            vals: v.iter().map(|s| s.to_string()).collect(),
            active: 0,
            focus: false,
            diam: false,
            inch: false,
            pos: egui::Pos2::ZERO,
        }
    }

    #[test]
    fn typed_length_and_angle_make_the_next_point() {
        let last = Some([10.0, 10.0]);
        let Some(Out::Point(p)) = evaluate(
            &d(Kind::Segment, &["20", "90"]),
            last,
            [0.0, 0.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert!(
            (p[0] - 10.0).abs() < 1e-9 && (p[1] - 30.0).abs() < 1e-9,
            "{:?}",
            p
        );
        // no angle typed: the pointer gives the direction
        let Some(Out::Point(p)) = evaluate(
            &d(Kind::Segment, &["5", ""]),
            last,
            [10.0, 100.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert!((p[0] - 10.0).abs() < 1e-9 && (p[1] - 15.0).abs() < 1e-9);
        // decimal comma, nothing typed
        let Some(Out::Point(p)) = evaluate(
            &d(Kind::Segment, &["2,5", "0"]),
            last,
            [0.0, 0.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert!((p[0] - 12.5).abs() < 1e-9);
        assert!(evaluate(&d(Kind::Segment, &["", ""]), last, [0.0, 0.0], (0.0, 0.0)).is_none());
    }

    #[test]
    fn lengths_are_read_in_the_unit_shown_and_angles_are_not() {
        let inch = |kind, v: &[&str]| DynIn {
            inch: true,
            ..d(kind, v)
        };
        let point = |d: &DynIn, last| match evaluate(d, last, [0.0, 0.0], (100.0, 50.0)) {
            Some(Out::Point(p)) => p,
            _ => panic!("a point"),
        };
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
        // the XY zero is in mm, the typed values in inches: decimals, fractions, and a unit typed after the number
        let p = point(&inch(Kind::Start, &["1.5", "1/4"]), None);
        assert!(near(p, [100.0 + 38.1, 50.0 + 6.35]), "{p:?}");
        let p = point(&inch(Kind::Start, &["10 mm", "-1"]), None);
        assert!(near(p, [110.0, 50.0 - 25.4]), "{p:?}");
        // 2 in at 90 degrees
        let p = point(&inch(Kind::Segment, &["2", "90"]), Some([10.0, 10.0]));
        assert!(near(p, [10.0, 60.8]), "{p:?}");
        let Some(Out::Radial(_, r, a)) = evaluate(
            &inch(Kind::Radial, &["", "", "1", "30"]),
            None,
            [3.0, 4.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert!((r - 25.4).abs() < 1e-9 && (a - 30.0_f64.to_radians()).abs() < 1e-12);
        // in mm a value typed with an inch mark is inches too
        let p = point(&d(Kind::Start, &["1/2\"", "3"]), None);
        assert!(near(p, [112.7, 53.0]), "{p:?}");
    }

    #[test]
    fn a_value_that_cannot_be_read_does_not_count_as_empty() {
        // it once followed the pointer, as an empty field does
        let bad = [
            (Kind::Start, vec!["12x", "3"], 0),
            (Kind::Start, vec!["12", "3 mmm"], 1),
            (Kind::Segment, vec!["20", "9o"], 1),
            (Kind::Radial, vec!["1..2", "", "5", ""], 0),
            (Kind::Box, vec!["", "4,,", "10", "10"], 1),
        ];
        for (kind, v, field) in bad {
            let d = d(kind, &v);
            assert!(
                evaluate(&d, Some([0.0, 0.0]), [7.0, 8.0], (0.0, 0.0)).is_none(),
                "{v:?}"
            );
            assert_eq!(d.unreadable(), Some(field), "{v:?}");
        }
        // a space is as good as nothing typed
        let d = d(Kind::Start, &["12", " "]);
        assert_eq!(d.unreadable(), None);
        let Some(Out::Point(p)) = evaluate(&d, None, [7.0, 8.0], (0.0, 0.0)) else {
            panic!()
        };
        assert_eq!(p, [12.0, 8.0]);
    }

    #[test]
    fn the_start_point_is_relative_to_the_xy_zero() {
        let Some(Out::Point(p)) = evaluate(
            &d(Kind::Start, &["5", "-3"]),
            None,
            [0.0, 0.0],
            (200.0, 150.0),
        ) else {
            panic!()
        };
        assert_eq!(p, [205.0, 147.0]);
        // one value typed: the other follows the pointer
        let Some(Out::Point(p)) =
            evaluate(&d(Kind::Start, &["5", ""]), None, [1.0, 2.0], (0.0, 0.0))
        else {
            panic!()
        };
        assert_eq!(p, [5.0, 2.0]);
    }

    #[test]
    fn a_polygon_or_ring_takes_centre_radius_and_angle() {
        let Some(Out::Radial(c, r, a)) = evaluate(
            &d(Kind::Radial, &["10", "20", "15", "30"]),
            None,
            [0.0, 0.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert_eq!((c, r), ([10.0, 20.0], 15.0));
        assert!((a - 30.0_f64.to_radians()).abs() < 1e-12);
        // no angle: the first corner points straight up
        let Some(Out::Radial(_, _, a)) = evaluate(
            &d(Kind::Radial, &["", "", "5", ""]),
            None,
            [3.0, 4.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert!((a - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!(evaluate(
            &d(Kind::Radial, &["1", "2", "", "45"]),
            None,
            [0.0, 0.0],
            (0.0, 0.0)
        )
        .is_none());
    }

    #[test]
    fn a_circle_takes_radius_or_diameter() {
        let Some(Out::Circle(c, r)) = evaluate(
            &d(Kind::Circle, &["10", "20", "6"]),
            None,
            [0.0, 0.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert_eq!((c, r), ([10.0, 20.0], 6.0));
        let mut dd = d(Kind::Circle, &["", "", "6"]);
        dd.diam = true;
        let Some(Out::Circle(c, r)) = evaluate(&dd, None, [7.0, 8.0], (0.0, 0.0)) else {
            panic!()
        };
        assert_eq!((c, r), ([7.0, 8.0], 3.0)); // empty centre: the pointer
        assert!(evaluate(
            &d(Kind::Circle, &["10", "20", ""]),
            None,
            [0.0, 0.0],
            (0.0, 0.0)
        )
        .is_none());
    }

    #[test]
    fn a_box_needs_both_sizes() {
        assert!(evaluate(
            &d(Kind::Box, &["", "", "40", ""]),
            None,
            [0.0, 0.0],
            (0.0, 0.0)
        )
        .is_none());
        let Some(Out::Box(a, b)) = evaluate(
            &d(Kind::Box, &["10", "20", "40", "-15"]),
            None,
            [0.0, 0.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert_eq!((a, b), ([10.0, 20.0], [50.0, 5.0]));
        // empty X, Y: at the pointer
        let Some(Out::Box(a, _)) = evaluate(
            &d(Kind::Box, &["", "", "40", "10"]),
            None,
            [7.0, 8.0],
            (0.0, 0.0),
        ) else {
            panic!()
        };
        assert_eq!(a, [7.0, 8.0]);
    }
}
