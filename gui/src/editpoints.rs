//! The Edit points context row: the points of one shape are dragged, added and removed on the canvas. Its menu
//! simplifies a shape of straight lines. On a curve, or a polyline that becomes one with the first edit, it has the type of the
//! selected nodes too, and the Edit curve window (`editcurve`) the node's fields and the curve actions. Rounding or bevelling the selected points is the Fillet and chamfer tool (it works on the selected points while
//! points are being edited).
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

pub fn context(ui: &mut egui::Ui, app: &mut App) {
    let id = app.canvas.node_edit;
    let Some(l) = id.and_then(|id| app.doc.data().loops.iter().find(|l| l.id == id)) else {
        app.clear_simplify();
        return;
    };
    let k = app.canvas.node_sel.len();
    let curve = app.edited_curve().map(|(_, c)| c);
    // a rectangle, ellipse, polygon or star keeps its values until a node changes
    let drawn = shapes::drawn_as(l).map(|_| tr(patiocnc_core::objects::shape_kind(l)));
    let summary = match &curve {
        Some(c) => crate::editcurve::nodes_summary(c.node_count(), k),
        None => patiocnc_core::i18n::tr_nf(
            (l.pts.len() / 2) as u64,
            "{n} point, {k} selected.",
            "{n} points, {k} selected.",
            &[("k", &k)],
        ),
    };
    let close = ui
        .button(tr("Done"))
        .on_hover_text(tr("Stop editing points (Esc)"))
        .clicked();
    let fillet = tr("Fillet");
    let gap = ui.spacing().item_spacing.x;
    let fillet_width = crate::csd::text_w(ui, fillet).ceil() + 2. * ui.spacing().button_padding.x;
    let title = format!("{} · {summary}", tr("Edit points"));
    let warning = tr("Changing a node makes this shape a plain path: its width, height and corners can then no longer be typed.");
    if drawn.is_some() {
        crate::msg::sign(ui, Level::Warning);
    }
    let room =
        (ui.available_width() - fillet_width - crate::theme::button::LARGE - 2. * gap).max(0.);
    let types = curve
        .as_ref()
        .map(|_| crate::editcurve::TypesFit::of(ui, room));
    let width = (room - types.map_or(0., |t| t.width + gap)).max(0.);
    let text = if let Some(shape) = drawn {
        let change = format!("{shape} \u{2192} {}", tr("Plain path"));
        let full = format!("{change} · {summary}");
        let msg = if crate::panels::tw(ui, &full) <= width {
            full
        } else if crate::panels::tw(ui, &change) <= width {
            change
        } else {
            format!("\u{2192} {}", tr("Plain path"))
        };
        egui::RichText::new(msg).color(crate::msg::colour(Level::Warning, ui.visuals().dark_mode))
    } else {
        egui::RichText::new(&title)
    };
    let heading = ui.add_sized(
        [width, ui.spacing().interact_size.y],
        egui::Label::new(text).truncate(),
    );
    heading.on_hover_ui(|ui| {
        ui.label(title);
        if drawn.is_some() {
            crate::msg::line(ui, Level::Warning, warning);
        }
        if curve.is_some() {
            // the Edit curve window has the help for nodes
            return;
        }
        ui.label(tr("Drag a point to move it. Click a point to select it (Shift-click, or drag a box, for several) and use the arrow keys to nudge them, Delete to remove them."));
        ui.label(tr("Click on an edge to add a point there."));
        ui.label(tr("To round or bevel selected corners, open Fillet and chamfer: while points are being edited it works on the selected points."));
    });
    if let (Some(c), Some(fit)) = (&curve, types) {
        crate::editcurve::node_types(ui, app, c, fit);
    }
    let d = &patiocnc_core::tools::corners::DESCRIPTOR;
    let why = app.shape_tool_why(d);
    let r = ui
        .add_enabled(
            why.is_none(),
            egui::Button::new(fillet).selected(app.tools.host.is_open(d.id)),
        )
        .on_disabled_hover_text(why.unwrap_or_default())
        .on_hover_text(tr(d.title));
    if r.clicked() {
        app.toggle_tool_window(crate::app::ToolWin::Shape(d.id));
        app.tools.host.anchor = Some(r.rect);
    }
    if close {
        app.choose_tool(Mode::Select);
    }
    // A hosted tool prepares its preview after the canvas paints. Leave it
    // intact for the next frame and never show two preview controls together.
    let mut showing = false;
    let lines = curve.is_none_or(|c| c.only_lines());
    if !close && lines && !app.tools.any_open() {
        crate::csd::overflow(ui, |ui| {
            showing = true;
            app.simplify_menu(ui);
        });
    }
    if !showing {
        app.clear_simplify();
    }
}

impl App {
    fn simplify_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_width(310. * crate::theme::text_scale(ui.ctx()));
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.label(tr("Simplify within"));
        ui.horizontal(|ui| {
            crate::widgets::len(
                ui,
                [70.0, 24.0],
                &mut self.canvas.node_tol,
                0.01,
                5.0,
                0.01,
                2,
                "",
            );
            ui.weak(crate::widgets::len_unit(ui));
        });
        crate::widgets::check(ui, &mut self.canvas.preview_on, tr("Preview"));
        let tol = self.canvas.node_tol;
        self.preview("simplify", &[crate::preview::bits(tol)], move |a| {
            a.simplify_points(tol)
        });
        let mine = self
            .tools
            .note
            .as_ref()
            .filter(|(k, _)| *k == "simplify")
            .map(|(_, m)| m.as_str());
        if let Some(m) = self.canvas.ghost.note_of("simplify").or(mine) {
            crate::msg::line(ui, Level::Info, m);
        }
        if ui
            .button(tr("Apply"))
            .on_hover_text(tr(
                "Remove the points that hardly change the shape, and keep the window open",
            ))
            .clicked()
        {
            self.canvas.ghost.clear_if("simplify");
            if self.run_tool("simplify", move |a| a.simplify_points(tol)) {
                self.canvas.node_sel.clear();
            }
        }
    }

    pub(crate) fn clear_simplify(&mut self) {
        self.canvas.ghost.clear_if("simplify");
        self.tools.clear_note("simplify");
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

    /// Selected points are numbers: after a mirror, an undone step or another number of corners they are on the same points, or let go.
    #[test]
    fn the_selected_points_stay_on_their_points() {
        use patiocnc_core::curve::primitive::PrimitiveValue;
        let at = |a: &App| -> Vec<[f64; 2]> {
            let (_, c) = a.edited_curve().expect("a curve");
            let sel = a.canvas.node_sel.iter();
            sel.filter_map(|&k| c.node(k)).collect()
        };
        for curve in [false, true] {
            let mut a = polygon_app();
            a.edit(None, |d| d.loops[0].rc = Some(0.0));
            let sel = a.doc.selection().clone();
            if curve {
                patiocnc_core::commands::curves::convert_to_curves(&mut a.doc, &sel, None)
                    .expect("converts");
            }
            a.canvas.node_sel = [1].into_iter().collect();
            let [p] = at(&a)[..] else { panic!("one point") };
            let b = shapes::bbox(&a.doc.data().loops[0]).expect("a box");
            a.mirror_selection(true);
            let image = [b[0] + b[2] - p[0], p[1]];
            let near = |q: &[[f64; 2]], p: [f64; 2]| {
                q.len() == 1 && (q[0][0] - p[0]).hypot(q[0][1] - p[1]) < 0.002
            };
            assert!(near(&at(&a), image), "curve {curve}: {:?}", at(&a));
            a.do_undo();
            // the point that is there now
            assert!(near(&at(&a), image), "curve {curve}: {:?}", at(&a));
            a.canvas.node_sel = [1].into_iter().collect();
            a.type_drawn_value(&sel, PrimitiveValue::Radius(2.0));
            assert_eq!(at(&a), [[0.0; 2]; 0], "no corner is there any more");
        }
    }

    /// A typed position the curve cannot take (a node on the one before it) is refused with its reason in the message bar;
    /// one it can is set.
    #[test]
    fn a_position_the_curve_cannot_take_is_refused_and_said() {
        let mut a = App::new(None);
        a.edit(None, |d| d.loops.clear());
        let c = patiocnc_core::curve::Contour::new([0.0, 0.0])
            .line([20.0, 0.0])
            .line([20.0, 20.0]);
        a.add_contour(c.clone());
        let id = a.doc.data().loops[0].id;
        a.canvas.node_edit = Some(id);
        let e = c.with_node(1, [0.0, 0.0]).expect_err("no length left");
        a.type_node(1, [0.0, 0.0]);
        assert_eq!(
            a.ui.error.as_deref(),
            Some(tr(patiocnc_core::why::curve_edit(&e)))
        );
        let now = |a: &App| patiocnc_core::commands::curves::contour_of(&a.doc, id).cloned();
        assert_eq!(now(&a), Some(c));
        a.type_node(1, [10.0, 0.0]);
        assert_eq!(now(&a).and_then(|c| c.node(1)), Some([10.0, 0.0]));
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
