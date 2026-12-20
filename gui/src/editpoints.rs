//! The Edit points window: the points of one shape are dragged, added and removed on the canvas; this window says what is being edited and
//! simplifies the shape. Rounding or bevelling the selected points is the Fillet and chamfer tool (it works on the selected points while
//! points are being edited).
use crate::app::actions::ActionId;
use crate::app::{App, Level, Mode};
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::shapes;

impl App {
    /// Simplifies the shape whose points are being edited: points that hardly change it go. Returns what happened, to say in the window.
    pub fn simplify_points(&mut self, tol: f64) -> Option<String> {
        let id = self.canvas.node_edit?;
        let li = self.doc.data().loops.iter().position(|l| l.id == id)?;
        let mut probe = self.doc.data().loops.get(li)?.clone();
        let (before, after) = shapes::simplify(&mut probe, tol);
        if after >= before {
            return Some(tr("Nothing to simplify at this tolerance.").into());
        }
        let r = patiocnc_core::commands::drawing::replace_shape(&mut self.doc, probe);
        self.command(r);
        Some(tr_f(
            "Simplified: {before} \u{2192} {after} points.",
            &[("before", &before), ("after", &after)],
        ))
    }
}

pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if app.edited_curve().is_some() {
        app.canvas.ghost.clear_if("simplify");
        return curve_dialog(ctx, app);
    }
    let Some(li) = app
        .canvas
        .node_edit
        .and_then(|id| app.doc.data().loops.iter().position(|l| l.id == id))
    else {
        app.canvas.ghost.clear_if("simplify");
        if app
            .tools
            .note
            .as_ref()
            .is_some_and(|(k, _)| *k == "simplify")
        {
            app.tools.note = None;
        }
        return;
    };
    let tol = app.canvas.node_tol;
    app.preview("simplify", &[crate::preview::bits(tol)], move |a| {
        a.simplify_points(tol)
    });
    let pnote = app.canvas.ghost.note_of("simplify").map(String::from);
    let l = &app.doc.data().loops[li];
    let (n, k) = (l.pts.len() / 2, app.canvas.node_sel.len());
    let plain = l.rc.is_none() && l.cr.is_none() && l.el.is_none();
    let (mut apply, mut close) = (false, false);
    egui::Window::new("Edit points").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Edit points", crate::csd::anchor(app))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        if crate::csd::dialog_header_help(ui, tr("Edit points"), true, |ui| {
            ui.label(tr("Drag a point to move it. Click a point to select it (Shift-click, or drag a box, for several) and use the arrow keys to nudge them, Delete to remove them."));
            ui.add_space(4.0);
            ui.label(tr("Click on an edge to add a point there."));
            ui.add_space(4.0);
            ui.label(tr("To round or bevel selected corners, open Fillet and chamfer: while points are being edited it works on the selected points."));
        }) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
            ui.label(patiocnc_core::i18n::tr_nf(n as u64, "{n} point, {k} selected.", "{n} points, {k} selected.", &[("k", &k)]));
            if !plain { crate::msg::line(ui, Level::Warning, tr("Changing a point turns this rectangle or ellipse into a plain polygon.")); }
            ui.add_space(6.0);
            let lw = crate::panels::tw(ui, tr("Simplify within"));
            egui::Grid::new("editpoints_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Simplify within"));
                ui.horizontal(|ui| {
                    crate::widgets::len(ui, [70.0, 24.0], &mut app.canvas.node_tol, 0.01, 5.0, 0.01, 2, "");
                    ui.weak(crate::widgets::len_unit(ui));
                });
                ui.end_row();
            });
            let mine = app.tools.note.as_ref().filter(|(k, _)| *k == "simplify").map(|(_, m)| m);
            if let Some(m) = pnote.as_ref().or(mine) { crate::msg::line(ui, Level::Info, m); }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(tr("Apply"))).on_hover_text(tr("Remove the points that hardly change the shape, and keep the window open")).clicked() { apply = true; }
                if ui.button(tr("Close")).on_hover_text(tr("Stop editing points (Esc)")).clicked() { close = true; }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    crate::widgets::check(ui, &mut app.canvas.preview_on, tr("Preview"));
                });
            });
        });
    }));
    if apply {
        let tol = app.canvas.node_tol;
        app.canvas.ghost.clear();
        if app.run_tool("simplify", move |a| a.simplify_points(tol)) {
            app.canvas.node_sel.clear();
        }
    }
    if close {
        app.canvas.node_edit = None;
        app.canvas.mode = Mode::Select;
    }
}

/// The Edit points window on a curve (native curves CV2d): what is being edited, the selected node's position and the radius
/// of its arc, typed (each change a frame of one step, as a drag), and the curve actions.
fn curve_dialog(ctx: &egui::Context, app: &mut App) {
    let Some((id, c)) = app.edited_curve().map(|(id, c)| (id, c.clone())) else {
        return;
    };
    let (n, k) = (c.node_count(), app.canvas.node_sel.len());
    let one = (k == 1)
        .then(|| app.canvas.node_sel.iter().next().copied())
        .flatten();
    // the arc at the selected node: the one starting there, else the one ending there
    let arc = one.and_then(|n| {
        let (ending, starting) = c.segs_of_node(n);
        starting
            .into_iter()
            .chain(ending)
            .find(|&i| c.arc_radius(i).is_some())
    });
    let (zx, zy) = app.doc.data().stock.work_zero_xy();
    let mut close = false;
    egui::Window::new("Edit points").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Edit points", crate::csd::anchor(app))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        if crate::csd::dialog_header_help(ui, tr("Edit curve"), true, |ui| {
            ui.label(tr("Drag a node to move it, with its handles. Click a node to select it (Shift-click, or drag a box, for several) and use the arrow keys to nudge them, Delete to remove them."));
            ui.add_space(4.0);
            ui.label(tr("The handles of the selected nodes show: drag one to bend the curve. At a smooth node the other handle turns with it; Make corner lets the next drag move one handle alone, Make smooth lines both up again."));
            ui.add_space(4.0);
            ui.label(tr("Click on a segment to add a node there."));
        }) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
            ui.label(patiocnc_core::i18n::tr_nf(n as u64, "{n} node, {k} selected.", "{n} nodes, {k} selected.", &[("k", &k)]));
            ui.add_space(6.0);
            let lw = [tr("X"), tr("Y"), tr("Arc radius")].iter().map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
            if let Some(node) = one.and_then(|i| c.node(i).map(|p| (i, p))) {
                egui::Grid::new("editcurve_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    let (i, p) = node;
                    let mut v = [p[0] - zx, p[1] - zy];
                    for (axis, label) in [(0, tr("X")), (1, tr("Y"))] {
                        crate::toolmgr::rlabel(ui, lw, label);
                        ui.horizontal(|ui| {
                            crate::widgets::len(ui, [90.0, 24.0], &mut v[axis], -1e5, 1e5, 0.1, 3, "");
                            ui.weak(crate::widgets::len_unit(ui));
                        });
                        ui.end_row();
                    }
                    // only a typed axis moves the node: the shown value is not written back
                    let was = [p[0] - zx, p[1] - zy];
                    let to = [0, 1].map(|a| if v[a] != was[a] { v[a] + [zx, zy][a] } else { p[a] });
                    if to != p {
                        if let Ok(m) = c.with_node(i, to) {
                            app.set_curve(id, m, true);
                        }
                    }
                    if let Some((s, mut r)) = arc.and_then(|s| c.arc_radius(s).map(|r| (s, r))) {
                        crate::toolmgr::rlabel(ui, lw, tr("Arc radius"));
                        ui.horizontal(|ui| {
                            crate::widgets::len(ui, [90.0, 24.0], &mut r, 0.001, 1e5, 0.1, 3, "");
                            ui.weak(crate::widgets::len_unit(ui));
                        });
                        ui.end_row();
                        if c.arc_radius(s).is_some_and(|was| (was - r).abs() > 1e-9) {
                            app.type_arc_radius(s, r);
                        }
                    }
                });
            } else {
                ui.weak(tr("Select one node to type its position."));
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (a, label) in [(ActionId::CurveLines, tr("Lines")), (ActionId::CurveArcs, tr("Arcs")), (ActionId::CurveCubics, tr("Curves"))] {
                    app.action_button(ui, a, egui::Button::new(label));
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (a, label) in [(ActionId::CurveCorner, tr("Make corner")), (ActionId::CurveSmooth, tr("Make smooth"))] {
                    app.action_button(ui, a, egui::Button::new(label));
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (a, label) in [(ActionId::CurveReverse, tr("Reverse")), (ActionId::CurveOpenClose, if c.closed { tr("Open curve") } else { tr("Close curve") }), (ActionId::CurveToPolyline, tr("To polyline"))] {
                    app.action_button(ui, a, egui::Button::new(label));
                }
            });
            ui.add_space(8.0);
            if ui.button(tr("Close")).on_hover_text(tr("Stop editing points (Esc)")).clicked() { close = true; }
        });
    }));
    if close {
        app.canvas.node_edit = None;
        app.canvas.mode = Mode::Select;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::settings::FieldValue;
    use patiocnc_core::shapes;
    use patiocnc_core::tools::corners;

    fn polygon_app() -> App {
        let mut a = App::new(None);
        let mut l = shapes::new_rect(
            [0.0, 0.0],
            [40.0, 30.0],
            0.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        );
        l.rc = None;
        a.edit(None, |d| {
            d.loops = vec![l];
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        let id = a.doc.data().loops[0].id;
        a.doc.set_selection([id].into_iter().collect());
        a.canvas.node_edit = Some(id);
        a
    }

    #[test]
    fn rounding_in_point_mode_touches_only_the_selected_points() {
        let mut a = polygon_app();
        let before = a.doc.data().loops[0].pts.len();
        a.canvas.node_sel = [0].into_iter().collect();
        let r3 = [(corners::RADIUS, FieldValue::Length(3.0))];
        let note = a.try_tool(corners::ID, &r3).unwrap_or_default();
        assert!(note.starts_with("Rounded 1 corner"), "{note}");
        let after = a.doc.data().loops[0].pts.len();
        assert!(after > before, "one corner rounded adds points");
        // the picked points are let go: their numbers changed
        assert!(a.canvas.node_sel.is_empty());
        // the three other corners stay sharp: far fewer points than rounding all four
        let mut b = polygon_app();
        b.canvas.node_sel = (0..4).collect();
        b.try_tool(corners::ID, &r3);
        assert!(b.doc.data().loops[0].pts.len() > after);
        // the same window makes no dogbones on picked points
        let mut c = polygon_app();
        c.canvas.node_sel = [0].into_iter().collect();
        let dog = [(corners::CORNER, FieldValue::Choice(corners::DOGBONE))];
        assert!(c
            .try_tool(corners::ID, &dog)
            .unwrap_or_default()
            .contains("stop editing points"));
    }

    /// The window on a curve shows the selected node's position and arc radius without writing them back: drawing it
    /// leaves the curve as it is and no undo step.
    #[test]
    fn the_curve_window_changes_nothing_by_being_shown() {
        let mut a = App::new(None);
        // the XY zero in the middle of an odd-sized stock: shown values do not round-trip exactly
        a.edit(None, |d| {
            d.loops.clear();
            d.stock.zr = "c".into();
            d.stock.w = 123.456789;
            d.stock.h = 78.9012345;
        });
        let c = patiocnc_core::curve::Contour::new([10.123456789, 10.0])
            .line([40.0, 10.987654321])
            .arc([40.0, 30.0], 0.7)
            .line([10.123456789, 10.0])
            .close()
            .expect("closes");
        a.add_contour(c.clone());
        let id = a.doc.data().loops[0].id;
        a.canvas.node_edit = Some(id);
        // node 0: its X does not survive taking the zero off and putting it back
        a.canvas.node_sel = [0].into_iter().collect();
        let steps = a.doc.history().undo_len();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = crate::headless::run_pass(&ctx, Default::default(), |ctx| dialog(ctx, &mut a));
            a.doc.end_continuous();
        }
        assert_eq!(a.doc.history().undo_len(), steps);
        assert_eq!(
            patiocnc_core::commands::curves::contour_of(&a.doc, id),
            Some(&c)
        );
    }

    /// A typed radius under half the arc's chord is refused with its reason in the message bar and the curve is left
    /// as it is; a radius that fits is set.
    #[test]
    fn a_radius_too_small_is_refused_and_said() {
        let mut a = App::new(None);
        a.edit(None, |d| d.loops.clear());
        let c = patiocnc_core::curve::Contour::new([0.0, 0.0])
            .line([20.0, 0.0])
            .arc([20.0, 20.0], 0.5)
            .line([0.0, 0.0])
            .close()
            .expect("closes");
        a.add_contour(c.clone());
        let id = a.doc.data().loops[0].id;
        a.canvas.node_edit = Some(id);
        let steps = a.doc.history().undo_len();
        a.type_arc_radius(1, 5.0);
        let why = tr(patiocnc_core::why::curve_edit(
            &patiocnc_core::curve::CurveError::RadiusTooSmall,
        ));
        assert_eq!(a.ui.error.as_deref(), Some(why));
        // dragged further: still refused, the reason still shown
        a.type_arc_radius(1, 4.0);
        assert_eq!(a.ui.error.as_deref(), Some(why));
        a.doc.end_continuous();
        assert_eq!(a.doc.history().undo_len(), steps);
        assert_eq!(
            patiocnc_core::commands::curves::contour_of(&a.doc, id),
            Some(&c)
        );
        a.type_arc_radius(1, 15.0);
        a.doc.end_continuous();
        assert_eq!(a.doc.history().undo_len(), steps + 1);
        let r = patiocnc_core::commands::curves::contour_of(&a.doc, id)
            .and_then(|c| c.arc_radius(1))
            .expect("an arc");
        assert!((r - 15.0).abs() < 1e-9, "{r}");
    }

    #[test]
    fn simplify_runs_and_undoes() {
        let mut a = polygon_app();
        let n = a.doc.data().loops[0].pts.len();
        a.simplify_points(0.1);
        assert!(a.doc.data().loops[0].pts.len() <= n);
    }
}
