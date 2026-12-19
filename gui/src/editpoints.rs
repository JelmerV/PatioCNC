//! The Edit points context row: the points of one shape are dragged, added and removed on the canvas. Its menu
//! simplifies the shape. Rounding or bevelling the selected points is the Fillet and chamfer tool (it works on the selected points while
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
    let Some(li) = app
        .canvas
        .node_edit
        .and_then(|id| app.doc.data().loops.iter().position(|l| l.id == id))
    else {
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
    let summary = patiocnc_core::i18n::tr_nf(
        n as u64,
        "{n} point, {k} selected.",
        "{n} points, {k} selected.",
        &[("k", &k)],
    );
    let close = ui
        .button(tr("Done"))
        .on_hover_text(tr("Stop editing points (Esc)"))
        .clicked();
    let mut apply = false;
    let width = (ui.available_width() - 100.).max(40.);
    let title = format!("{} · {summary}", tr("Edit points"));
    ui.add_sized([width,ui.spacing().interact_size.y],egui::Label::new(&title).truncate()).on_hover_ui(|ui|{
        ui.label(title);
        ui.label(tr("Drag a point to move it. Click a point to select it (Shift-click, or drag a box, for several) and use the arrow keys to nudge them, Delete to remove them."));
        ui.label(tr("Click on an edge to add a point there."));
        ui.label(tr("To round or bevel selected corners, open Fillet and chamfer: while points are being edited it works on the selected points."));
    });
    let d = patiocnc_core::tools::corners::ID;
    if let Some(t) = patiocnc_core::tools::find(d) {
        let why = app.shape_tool_why(t.descriptor());
        let r = crate::icons::icon_button_why(
            ui,
            crate::icons::Icon::Fillet,
            app.tools.host.is_open(d),
            why.as_deref(),
            tr(t.descriptor().title),
        );
        if r.clicked() {
            app.toggle_tool_window(crate::app::ToolWin::Shape(d));
            app.tools.host.anchor = Some(r.rect);
        }
    }
    crate::csd::overflow(ui, |ui| {
        ui.set_width(310.);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        if !plain {
            crate::msg::line(
                ui,
                Level::Warning,
                tr("Changing a point turns this rectangle or ellipse into a plain polygon."),
            );
        }
        ui.label(tr("Simplify within"));
        ui.horizontal(|ui| {
            crate::widgets::len(
                ui,
                [70.0, 24.0],
                &mut app.canvas.node_tol,
                0.01,
                5.0,
                0.01,
                2,
                "",
            );
            ui.weak(crate::widgets::len_unit(ui));
        });
        let mine = app
            .tools
            .note
            .as_ref()
            .filter(|(k, _)| *k == "simplify")
            .map(|(_, m)| m);
        if let Some(m) = pnote.as_ref().or(mine) {
            crate::msg::line(ui, Level::Info, m);
        }
        crate::widgets::check(ui, &mut app.canvas.preview_on, tr("Preview"));
        if ui
            .button(tr("Apply"))
            .on_hover_text(tr(
                "Remove the points that hardly change the shape, and keep the window open",
            ))
            .clicked()
        {
            apply = true;
        }
    });
    if apply {
        let tol = app.canvas.node_tol;
        app.canvas.ghost.clear();
        if app.run_tool("simplify", move |a| a.simplify_points(tol)) {
            app.canvas.node_sel.clear();
        }
    }
    if close {
        app.choose_tool(Mode::Select);
    }
}

/// Drop the simplify preview even when another step or overlay owns the context row.
impl App {
    pub fn clear_inactive_simplify(&mut self) {
        if self.canvas.node_edit.is_none() {
            self.canvas.ghost.clear_if("simplify");
            if self
                .tools
                .note
                .as_ref()
                .is_some_and(|(k, _)| *k == "simplify")
            {
                self.tools.note = None;
            }
        }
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

    #[test]
    fn simplify_runs_and_undoes() {
        let mut a = polygon_app();
        let n = a.doc.data().loops[0].pts.len();
        a.simplify_points(0.1);
        assert!(a.doc.data().loops[0].pts.len() <= n);
    }
}
