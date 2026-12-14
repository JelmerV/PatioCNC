//! Clean up drawing: join the pieces of broken outlines, remove duplicates and specks, and show the open ends.
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::cleanup::{self, Options};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::shapes;

#[derive(Clone)]
pub struct CleanTool {
    pub open: bool,
    pub join: bool,
    pub dups: bool,
    pub tiny: bool,
    pub tol: f64,
    pub simplify: bool,
    pub simp_tol: f64,
    pub msg: String,
}

impl Default for CleanTool {
    fn default() -> Self {
        CleanTool {
            open: false,
            join: true,
            dups: true,
            tiny: true,
            tol: 0.05,
            simplify: false,
            simp_tol: 0.02,
            msg: String::new(),
        }
    }
}

impl App {
    /// The shapes cleaning works on: the selection, or the whole drawing when nothing is selected, without the shapes of a locked layer
    /// or locked drawing and without those on a hidden layer (what cannot be seen is not tidied).
    pub fn clean_scope(&self) -> std::collections::BTreeSet<usize> {
        let d = self.doc.data();
        let all: Vec<usize> = if self.doc.selection().is_empty() {
            (0..d.loops.len()).collect()
        } else {
            patiocnc_core::ids::positions(d, self.doc.selection())
        };
        all.into_iter()
            .filter(|&i| {
                !self.doc.loop_locked_ref(&d.loops[i])
                    && !d.shape_hidden(&d.loops[i])
                    && patiocnc_core::why::reshape(d, &d.loops[i]).is_none()
            })
            .collect()
    }

    /// The shapes Simplify may change: the cleaning scope without the letters of placed text (they stay as the font draws them).
    pub fn simplify_scope(&self) -> std::collections::BTreeSet<usize> {
        let d = self.doc.data();
        self.clean_scope()
            .into_iter()
            .filter(|&i| {
                !d.loops[i]
                    .grp
                    .is_some_and(|g| d.groups.iter().any(|x| x.id == g && x.text.is_some()))
            })
            .collect()
    }

    /// Cleans the selection (or the whole drawing when nothing is selected).
    pub fn clean_drawing(&mut self) -> String {
        let t = self.tools.clean.clone();
        let o = Options {
            join: t.join,
            duplicates: t.dups,
            tiny: t.tiny,
            tol: t.tol.max(1e-4),
        };
        let scope = self.clean_scope();
        if scope.is_empty() {
            return tr("Nothing to clean up: the shapes are locked or hidden.").into();
        }
        // simplify first, while the shapes still have their numbers; joining then works on the simplified outlines
        let mut base = self.doc.data().loops.clone();
        let simplified = if t.simplify {
            cleanup::simplify(&mut base, &self.simplify_scope(), t.simp_tol.max(1e-4))
        } else {
            0
        };
        let (res, removed, rep) = cleanup::clean(&base, Some(&scope), o);
        let changed = simplified > 0
            || !removed.is_empty()
            || res.len() != self.doc.data().loops.len()
            || rep.closed > 0
            || rep.joined > 0
            || res
                .iter()
                .zip(&self.doc.data().loops)
                .any(|(a, b)| a.pts != b.pts || a.c != b.c);
        if !changed {
            return tr("Nothing to clean up.").into();
        }
        // the shapes that went take their tabs and their place in the selection with them
        let gone: Vec<u64> = removed
            .iter()
            .filter_map(|&i| self.doc.data().loops.get(i).map(|l| l.id))
            .map(|id| id.get())
            .collect();
        for id in &gone {
            self.doc.sel_mut().remove(id);
        }
        self.edit(Some(patiocnc_core::i18n::tr("Clean up drawing")), |d| {
            shapes::tabs_drop(&mut d.ops, &gone);
            d.loops = res;
        });
        let mut parts: Vec<String> = Vec::new();
        if rep.joined > 0 {
            parts.push(tr_n(
                rep.joined as u64,
                "joined {n} piece",
                "joined {n} pieces",
            ));
        }
        if rep.closed > 0 {
            parts.push(tr_n(
                rep.closed as u64,
                "closed {n} outline",
                "closed {n} outlines",
            ));
        }
        if rep.duplicates > 0 {
            parts.push(tr_n(
                rep.duplicates as u64,
                "removed {n} duplicate",
                "removed {n} duplicates",
            ));
        }
        if rep.tiny > 0 {
            parts.push(tr_n(
                rep.tiny as u64,
                "removed {n} empty shape",
                "removed {n} empty shapes",
            ));
        }
        if simplified > 0 {
            parts.push(tr_n(
                simplified as u64,
                "simplified outlines ({n} point removed)",
                "simplified outlines ({n} points removed)",
            ));
        }
        let mut m = parts.join(", ");
        if let Some(c) = m.chars().next() {
            m = c.to_uppercase().collect::<String>() + &m[c.len_utf8()..];
        }
        m.push('.');
        if rep.open_left > 0 {
            m.push(' ');
            m.push_str(&tr_n(
                rep.open_left as u64,
                "{n} open contour left.",
                "{n} open contours left.",
            ));
        }
        m
    }
}

pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if !app.tools.clean.open {
        return;
    }
    let scope: Vec<&patiocnc_core::model::LoopData> = app
        .clean_scope()
        .into_iter()
        .filter_map(|i| app.doc.data().loops.get(i))
        .collect();
    let owned: Vec<patiocnc_core::model::LoopData> = scope.into_iter().cloned().collect();
    let open = cleanup::open_count(&owned);
    let ends = cleanup::loose_ends(&owned, app.tools.clean.tol);
    let joinable = ends.iter().filter(|e| e.3).count();
    let n = if app.doc.selection().is_empty() {
        None
    } else {
        Some(app.doc.selection().len())
    };
    let (mut apply, mut close) = (false, false);
    egui::Window::new("Clean up drawing").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Clean up drawing", crate::csd::anchor(app))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        if crate::csd::dialog_header_help(ui, tr("Clean up drawing"), true, |ui| { ui.label(tr("Rectangles, circles and ellipses are left as they are. Undo restores everything.")); }) { close = true; }
        crate::csd::scroll(ui, 90.0, |ui| {
        ui.label(match n { Some(n) => tr_n(n as u64, "Working on the {n} selected shape.", "Working on the {n} selected shapes."), None => tr("Working on the whole drawing (select shapes to limit it).").to_string() });
        ui.add_space(4.0);
        if open == 0 { ui.label(tr("No open contours.")); }
        else { crate::msg::line(ui, crate::app::Level::Warning, &tr_f("{contours}, {ends} ({joinable} can be joined at this tolerance).", &[("contours", &tr_n(open as u64, "{n} open contour", "{n} open contours")), ("ends", &tr_n(ends.len() as u64, "{n} loose end", "{n} loose ends")), ("joinable", &joinable)])); }
        ui.add_space(6.0);
        let lw = crate::panels::tw(ui, tr("Gap tolerance")).max(crate::panels::tw(ui, tr("Simplify tolerance")));
        egui::Grid::new("clean_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            crate::toolmgr::rlabel(ui, lw, tr("Gap tolerance"));
            ui.horizontal(|ui| {
                crate::widgets::len(ui, [80.0, 24.0], &mut app.tools.clean.tol, 0.001, 5.0, 0.005, 3, "");
                ui.weak(crate::widgets::len_unit(ui));
            });
            ui.end_row();
            crate::toolmgr::rlabel(ui, lw, tr("Simplify tolerance")).tip(tr("The most an outline may move when Simplify drops points"));
            ui.horizontal(|ui| {
                crate::widgets::why_ui(ui.add_enabled_ui(app.tools.clean.simplify, |ui| { crate::widgets::len(ui, [80.0, 24.0], &mut app.tools.clean.simp_tol, 0.001, 2.0, 0.002, 3, ""); }), (!app.tools.clean.simplify).then(|| tr("Turn on Simplify to set its tolerance")));
                ui.weak(crate::widgets::len_unit(ui));
            });
            ui.end_row();
        });
        ui.add_space(4.0);
        crate::widgets::check(ui, &mut app.tools.clean.join, tr("Join pieces whose ends meet")).tip(tr("Lines and curves drawn as separate pieces become one outline; a ring of pieces closes into a shape"));
        crate::widgets::check(ui, &mut app.tools.clean.dups, tr("Remove duplicate shapes")).tip(tr("The same outline drawn twice would be cut twice"));
        crate::widgets::check(ui, &mut app.tools.clean.tiny, tr("Remove empty and tiny shapes")).tip(tr("Shapes with no length, repeated points"));
        crate::widgets::check(ui, &mut app.tools.clean.simplify, tr("Simplify outlines")).tip(tr("Drops the points that do not change the outline by more than the tolerance: fewer points in imported or traced drawings, a shorter G-code. Corners stay; rectangles, circles and placed text are left alone"));
        if app.tools.clean.simplify {
            let mut copy: Vec<patiocnc_core::model::LoopData> = app.doc.data().loops.clone();
            let total: usize = app.simplify_scope().iter().map(|&i| copy[i].pts.len() / 2).sum();
            let gone = cleanup::simplify(&mut copy, &app.simplify_scope(), app.tools.clean.simp_tol.max(1e-4));
            ui.indent("simp_note", |ui| { ui.weak(tr_f("{stay} of {total} points would stay (green on the drawing; red ones go).", &[("stay", &(total - gone)), ("total", &total)])); });
        }
        crate::widgets::check(ui, &mut app.canvas.overlays.open_ends, tr("Show loose ends on the drawing")).tip(tr("Red rings: nothing meets this end. Amber rings: another end is within the tolerance"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Clean up")).clicked() { apply = true; }
            if ui.button(tr("Close")).clicked() { close = true; }
        });
        if !app.tools.clean.msg.is_empty() { ui.add_space(2.0); ui.weak(crate::widgets::localize(ui, app.tools.clean.msg.as_str())); }
        });
    }));
    if apply {
        app.tools.clean.msg = app.clean_drawing();
    }
    if close {
        app.tools.clean.open = false;
    }
}
