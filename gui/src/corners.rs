//! Fillet / chamfer dialog: round off or bevel the corners of the selected shapes.
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_n};
use patiocnc_core::shapes::{self, CornerKind};

pub struct CornerTool {
    pub open: bool,
    pub chamfer: bool,
    pub size: f64,
    pub dog: bool,
    pub dia: f64,
    pub outside: bool,
    pub auto: bool,
    pub tbone: bool,
    pub undercut: f64,
}

impl Default for CornerTool {
    fn default() -> Self {
        CornerTool {
            open: false,
            chamfer: false,
            size: 2.0,
            dog: false,
            dia: 3.175,
            outside: false,
            auto: true,
            tbone: false,
            undercut: 0.0,
        }
    }
}

impl App {
    /// True when something in the selection has a corner to round (circles and ellipses do not).
    pub fn selection_has_corners(&self) -> bool {
        self.doc
            .data()
            .loops
            .iter()
            .any(|l| self.doc.selection().contains(&l.id.get()) && shapes::has_corners(l))
    }

    /// Rounds or bevels every sharp corner of the selected shapes. Returns a message when nothing was done
    /// or some corners had to be made smaller than asked.
    pub fn corner_selection(&mut self, kind: CornerKind, size: f64) -> Option<String> {
        let mut changes: Vec<(u64, patiocnc_core::model::LoopData)> = Vec::new();
        let (mut limited, mut corners) = (0, 0);
        for idx in patiocnc_core::ids::positions(self.doc.data(), self.doc.selection()) {
            let l = &self.doc.data().loops[idx];
            // a plain rectangle keeps being a rectangle: only its corner radius changes
            if kind == CornerKind::Fillet && l.rc.is_some_and(|r| r < 1e-9) {
                let mut r = l.clone();
                shapes::set_corner_radius(&mut r, size);
                if r.rc.is_some_and(|v| v < size - 1e-9) {
                    limited += 4;
                }
                corners += 4;
                changes.push((l.id.get(), r));
            } else if let Some((r, n, lim)) = shapes::round_corners(l, kind, size) {
                corners += n;
                limited += lim;
                changes.push((l.id.get(), r));
            }
        }
        if changes.is_empty() {
            return Some(tr("There are no sharp corners in the selection.").into());
        }
        // rounded letters are no longer what the font draws: a changed text becomes plain outlines
        let texts = self.edit(Some(patiocnc_core::i18n::tr("Fillet and chamfer")), |d| {
            let mut by_id: std::collections::HashMap<u64, patiocnc_core::model::LoopData> =
                changes.into_iter().collect();
            let mut texts: Vec<i64> = Vec::new();
            for l in &mut d.loops {
                if let Some(r) = by_id.remove(&l.id.get()) {
                    if let Some(g) = l
                        .grp
                        .filter(|g| d.groups.iter().any(|x| x.id == *g && x.text.is_some()))
                    {
                        texts.push(g);
                    }
                    *l = r;
                }
            }
            texts.sort_unstable();
            texts.dedup();
            for g in &texts {
                for l in d.loops.iter_mut().filter(|l| l.grp == Some(*g)) {
                    l.grp = None;
                }
                d.groups.retain(|x| x.id != *g);
            }
            texts
        });
        let _ = corners;
        let mut note = String::new();
        if limited > 0 {
            note = tr_n(
                limited as u64,
                "{n} corner was too tight for that size and got the largest that fits.",
                "{n} corners were too tight for that size and got the largest that fits.",
            );
        }
        if !texts.is_empty() {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(tr(
                "The text is now plain outlines, so it can no longer be edited as text.",
            ));
        }
        if note.is_empty() {
            None
        } else {
            Some(note)
        }
    }
}

/// The diameter reliefs are cut for: the tool's when `auto` and there is one, else the typed one.
pub fn cutter_dia(auto: bool, op_dia: Option<f64>, typed: f64) -> f64 {
    if auto {
        op_dia.unwrap_or(typed)
    } else {
        typed
    }
}

/// The "Cutter" row of a dialog that makes dogbones: a check to follow the operation's tool, else a typed diameter or one picked from a tool.
pub fn cutter_row(
    ui: &mut egui::Ui,
    lw: f32,
    dia: &mut f64,
    auto: &mut bool,
    op_dia: Option<f64>,
    tools: &[(String, f64)],
) {
    crate::toolmgr::rlabel(ui, lw, tr("Cutter"));
    ui.vertical(|ui| {
        crate::widgets::check(ui, auto, tr("Tool of the operation")).tip(tr("Take the diameter from the tool of the operation these shapes are cut in, so the reliefs always match the cutter"));
        if *auto {
            match op_dia { Some(d) => { ui.weak(crate::widgets::fmt_len(ui, d)); } None => { ui.weak(tr("Not in an operation yet: using the size below.")); } }
        }
        if !*auto || op_dia.is_none() {
            ui.horizontal(|ui| {
                crate::widgets::len(ui, [70.0, 24.0], dia, 0.1, 50.0, 0.25, 3, "");
                ui.weak(crate::widgets::len_unit(ui));
                egui::ComboBox::from_id_salt("dog_tool").selected_text(tr("from tool")).width(110.0).show_ui(ui, |ui| {
                    for (n, d) in tools { if ui.selectable_label(false, format!("{n} ({})", crate::widgets::fmt_len(ui, *d))).clicked() { *dia = *d; } }
                });
            });
        }
    });
    ui.end_row();
}

/// The "Undercut" row of a dialog that makes dogbones: how far the reliefs stop short of the corners. 0 is a full relief (the square
/// corner of the mating part fits with room); a few tenths leave a sliver it presses into: a press fit, and smaller notches.
pub fn undercut_row(ui: &mut egui::Ui, lw: f32, undercut: &mut f64, dia: f64) {
    let most = patiocnc_core::joints::max_undercut(dia);
    crate::toolmgr::rlabel(ui, lw, tr("Undercut"));
    ui.horizontal(|ui| {
        crate::widgets::len(ui, [70.0, 24.0], undercut, 0.0, most.max(0.01), 0.05, 2, "")
            .tip(tr("How far the relief stops short of the corner. 0: a full relief, the square corner fits with room. A few tenths of a mm leave a little material in the corner for the part to press into: a tight press fit and much smaller gaps beside the joint"));
        ui.weak(crate::widgets::len_unit(ui));
        if *undercut <= 1e-9 { ui.weak(tr("full relief")); } else { ui.weak(tr("press fit")); }
    });
    ui.end_row();
}

impl App {
    fn tool_dia(&self, id: &str) -> Option<f64> {
        self.doc
            .data()
            .tools
            .iter()
            .find(|t| t.id == id && t.shape != "pen" && t.dia > 0.0)
            .map(|t| t.dia)
    }

    /// The cutter diameter of the operation the selected shapes are in (the first shape that is in one).
    pub fn sel_cutter_dia(&self) -> Option<f64> {
        let d = self.doc.data();
        patiocnc_core::ids::positions(d, self.doc.selection())
            .into_iter()
            .filter_map(|i| d.loops.get(i))
            .find_map(|l| {
                d.ops
                    .iter()
                    .find(|o| l.uses_operation(o.id))
                    .and_then(|o| self.tool_dia(&o.p.tool))
            })
    }

    /// The cutter diameter a new operation would start with: the last operation's tool, else the first cutter.
    pub fn inherited_cutter_dia(&self) -> Option<f64> {
        let d = self.doc.data();
        d.ops
            .last()
            .and_then(|o| self.tool_dia(&o.p.tool))
            .or_else(|| {
                d.tools
                    .iter()
                    .find(|t| t.shape != "pen" && t.dia > 0.0)
                    .map(|t| t.dia)
            })
    }

    /// The tools of the project as (name, diameter) for a picker.
    pub fn cutter_choices(&self) -> Vec<(String, f64)> {
        self.doc
            .data()
            .tools
            .iter()
            .filter(|t| t.dia > 0.0 && t.shape != "pen")
            .map(|t| (t.name.clone(), t.dia))
            .collect()
    }

    /// Adds a dogbone relief to each inside corner of the selected closed shapes, for a cutter of diameter `dia`.
    /// `outside` is for shapes that will be cut around (parts with a notch), otherwise for pockets and cut-outs.
    #[cfg(test)]
    pub fn dogbone_selection(&mut self, dia: f64, outside: bool, tbone: bool) -> Option<String> {
        self.dogbone_selection_with(dia, outside, tbone, 0.0)
    }

    /// [`Self::dogbone_selection`] with the reliefs stopping `undercut` mm short of the corners, for a press fit.
    pub fn dogbone_selection_with(
        &mut self,
        dia: f64,
        outside: bool,
        tbone: bool,
        undercut: f64,
    ) -> Option<String> {
        let idx: Vec<usize> = patiocnc_core::ids::positions(self.doc.data(), self.doc.selection())
            .into_iter()
            .filter(|&i| self.doc.data().loops[i].closed())
            .collect();
        if idx.is_empty() {
            return Some(tr("Select one or more closed shapes.").into());
        }
        let op = self.doc.data().loops[idx[0]].first_operation();
        let cut = if outside {
            patiocnc_core::joints::Cut::Outside
        } else {
            patiocnc_core::joints::Cut::Inside
        };
        let refs: Vec<&patiocnc_core::model::LoopData> =
            idx.iter().map(|&i| &self.doc.data().loops[i]).collect();
        let Some((result, n)) = patiocnc_core::joints::reliefs_with_undercut(
            &refs,
            dia,
            cut,
            op,
            if tbone {
                patiocnc_core::joints::Relief::TBone
            } else {
                patiocnc_core::joints::Relief::Dogbone
            },
            undercut,
        ) else {
            return Some(
                tr("There are no sharp inside corners that need a relief for this cutter.").into(),
            );
        };
        let (new_sel, texts) = self.edit(Some(patiocnc_core::i18n::tr("Dog-bone corners")), |d| {
            let mut texts: Vec<i64> = idx
                .iter()
                .filter_map(|&i| d.loops[i].grp)
                .filter(|g| d.groups.iter().any(|x| x.id == *g && x.text.is_some()))
                .collect();
            texts.sort_unstable();
            texts.dedup();
            let gone: Vec<u64> = idx
                .iter()
                .filter_map(|&i| d.loops.get(i).map(|l| l.id))
                .map(|id| id.get())
                .collect();
            for &i in idx.iter().rev() {
                d.loops.remove(i);
            }
            shapes::tabs_drop(&mut d.ops, &gone);
            for g in &texts {
                for l in d.loops.iter_mut().filter(|l| l.grp == Some(*g)) {
                    l.grp = None;
                }
                d.groups.retain(|x| x.id != *g);
            }
            let start = d.loops.len();
            d.loops.extend(result);
            patiocnc_core::ids::normalize(d);
            (
                d.loops[start..]
                    .iter()
                    .map(|l| l.id.get())
                    .collect::<std::collections::BTreeSet<u64>>(),
                texts,
            )
        });
        self.doc.set_selection(new_sel);
        let mut note = if tbone {
            tr_n(n as u64, "{n} T-bone added.", "{n} T-bones added.")
        } else {
            tr_n(n as u64, "{n} dogbone added.", "{n} dogbones added.")
        };
        if !texts.is_empty() {
            note.push(' ');
            note.push_str(tr("The text is now plain outlines."));
        }
        Some(note)
    }
}

/// Where the window starts: under the option bars, or, while points are being edited, under the Edit points window.
fn fillet_base(ctx: &egui::Context, app: &App, node: bool) -> egui::Pos2 {
    let a = crate::csd::anchor(app);
    if !node {
        return a;
    }
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::unique("Edit points"));
    match ctx.memory(|m| m.area_rect(layer.id)) {
        Some(r) => egui::pos2(a.x, r.bottom() + 8.0),
        None => egui::pos2(a.x, a.y + 160.0),
    }
}

pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if !app.tools.corners.open {
        app.canvas.ghost.clear_if("corners");
        if app
            .tools
            .note
            .as_ref()
            .is_some_and(|(k, _)| *k == "corners")
        {
            app.tools.note = None;
        }
        return;
    }
    // while the points of a shape are being edited the window works on the selected points, not on whole shapes
    let node = app
        .canvas
        .node_edit
        .is_some_and(|id| app.doc.data().loops.iter().any(|l| l.id.get() == id));
    if node {
        app.tools.corners.dog = false;
    }
    {
        let kind = if app.tools.corners.chamfer {
            CornerKind::Chamfer
        } else {
            CornerKind::Fillet
        };
        let size = app.tools.corners.size;
        let (dog, outside, tbone, under) = (
            app.tools.corners.dog,
            app.tools.corners.outside,
            app.tools.corners.tbone,
            app.tools.corners.undercut,
        );
        let dia = cutter_dia(
            app.tools.corners.auto,
            app.sel_cutter_dia(),
            app.tools.corners.dia,
        );
        let pk = if node {
            crate::editpoints::points_key(app)
        } else {
            0
        };
        app.preview(
            "corners",
            &[
                app.tools.corners.chamfer as u64,
                crate::preview::bits(size),
                dog as u64,
                crate::preview::bits(dia),
                outside as u64,
                tbone as u64,
                node as u64,
                pk,
                crate::preview::bits(under),
            ],
            move |a| {
                if node {
                    a.corner_points(kind, size)
                } else if dog {
                    a.dogbone_selection_with(dia, outside, tbone, under)
                } else {
                    a.corner_selection(kind, size)
                }
            },
        );
    }
    let pnote = app
        .canvas
        .ghost
        .note_of("corners")
        .filter(|_| !app.doc.selection().is_empty())
        .map(String::from);
    let n = app.doc.selection().len();
    let has = if node {
        let kind = if app.tools.corners.chamfer {
            CornerKind::Chamfer
        } else {
            CornerKind::Fillet
        };
        app.canvas
            .node_edit
            .and_then(|id| app.doc.data().loops.iter().find(|l| l.id.get() == id))
            .is_some_and(|l| {
                shapes::round_corners_at(
                    l,
                    kind,
                    app.tools.corners.size,
                    Some(&app.canvas.node_sel),
                )
                .is_some()
            })
    } else {
        app.selection_has_corners()
            || (app.tools.corners.dog
                && app
                    .doc
                    .data()
                    .loops
                    .iter()
                    .any(|l| app.doc.selection().contains(&l.id.get()) && l.closed()))
    };
    let (mut apply, mut close) = (false, false);
    egui::Window::new("Fillet and chamfer").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Fillet and chamfer", fillet_base(ctx, app, node))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        if crate::csd::dialog_header_help(ui, tr("Fillet and chamfer"), true, |ui| {
            ui.label(tr("Smooth curves, circles and ellipses are left alone."));
            ui.add_space(4.0);
            ui.label(tr("A chamfer is measured as a distance along each edge from the corner."));
            ui.add_space(4.0);
            ui.label(tr("While you are editing the points of a shape, it rounds or bevels only the corners you selected."));
            ui.add_space(4.0);
            ui.label(tr("A dogbone is a small round notch in each inside corner, as wide as the cutter, so a square corner can fit."));
            ui.add_space(4.0);
            ui.label(tr("Dogbones here change the drawing itself (useful for a DXF sent elsewhere). For a non-destructive relief that follows the cutter, use the Corners option on a Profile or Pocket operation instead."));
        }) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
        let k = app.canvas.node_sel.len();
        ui.label(if node { if k == 0 { tr("Select points first: click one, Shift-click or drag a box for several.").to_string() } else { tr_n(k as u64, "{n} point selected.", "{n} points selected.") } }
                 else if n == 0 { tr("Select one or more shapes first.").to_string() } else { tr_n(n as u64, "{n} shape selected.", "{n} shapes selected.") });
        ui.add_space(6.0);
        let lw = [tr("Corner"), tr("Distance"), tr("Radius"), tr("Cutter"), tr("Relief"), tr("Undercut")].iter().map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
        egui::Grid::new("corner_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            crate::toolmgr::rlabel(ui, lw, tr("Corner"));
            ui.horizontal(|ui| {
                let cur = if app.tools.corners.dog { 2 } else { app.tools.corners.chamfer as usize };
                if node {
                    let (c, _) = crate::zoomcard::seg2(ui, [tr("Fillet"), tr("Chamfer")], [tr("Round the corners"), tr("Cut the corners off with a straight bevel")], app.tools.corners.chamfer as usize);
                    if let Some(i) = c { app.tools.corners.chamfer = i == 1; }
                } else {
                let (c, _) = crate::zoomcard::seg3(ui, [tr("Fillet"), tr("Chamfer"), tr("Dogbone")], [tr("Round the corners"), tr("Cut the corners off with a straight bevel"), tr("Cut a small round relief into each inside corner so a square part fits a pocket the round cutter made")], cur);
                if let Some(i) = c { app.tools.corners.dog = i == 2; if i < 2 { app.tools.corners.chamfer = i == 1; } }
                }
            });
            ui.end_row();
            if app.tools.corners.dog {
                let (od, tools) = (app.sel_cutter_dia(), app.cutter_choices());
                let c = &mut app.tools.corners;
                cutter_row(ui, lw, &mut c.dia, &mut c.auto, od, &tools);
                crate::toolmgr::rlabel(ui, lw, tr("Cut"));
                ui.horizontal(|ui| {
                    let (c, _) = crate::zoomcard::seg2(ui, [tr("Inside"), tr("Around")], [tr("For pockets and cut-outs: the shape is the hole"), tr("For parts cut out around the outside, with a notch in them")], app.tools.corners.outside as usize);
                    if let Some(i) = c { app.tools.corners.outside = i == 1; }
                });
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Relief"));
                ui.horizontal(|ui| {
                    let (c, _) = crate::zoomcard::seg2(ui, [tr("Dogbone"), tr("T-bone")], [tr("Along the diagonal, into both walls"), tr("Straight into the longer wall only")], app.tools.corners.tbone as usize);
                    if let Some(i) = c { app.tools.corners.tbone = i == 1; }
                });
                ui.end_row();
                let dia = cutter_dia(app.tools.corners.auto, app.sel_cutter_dia(), app.tools.corners.dia);
                undercut_row(ui, lw, &mut app.tools.corners.undercut, dia);
            } else {
                crate::toolmgr::rlabel(ui, lw, if app.tools.corners.chamfer { tr("Distance") } else { tr("Radius") });
                ui.horizontal(|ui| {
                    crate::widgets::len(ui, [70.0, 24.0], &mut app.tools.corners.size, 0.01, 1000.0, 0.25, 2, "");
                    ui.weak(crate::widgets::len_unit(ui));
                });
                ui.end_row();
            }
        });
        let mine = app.tools.note.as_ref().filter(|(k, _)| *k == "corners").map(|(_, m)| m);
        if let Some(n) = pnote.as_ref().or(mine) { crate::msg::line(ui, crate::app::Level::Warning, n); }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(has, egui::Button::new(tr("Apply"))).on_disabled_hover_text(tr("Select an outline with sharp corners (a circle or an ellipse has none)")).on_hover_text(tr("Do it and keep the window open, to go again")).clicked() { apply = true; }
            if ui.button(tr("Close")).clicked() { close = true; }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::widgets::check(ui, &mut app.canvas.preview_on, tr("Preview")).tip(tr("Show the result in the drawing while you change the values"));
            });
        });
        });
    }));
    if apply {
        let kind = if app.tools.corners.chamfer {
            CornerKind::Chamfer
        } else {
            CornerKind::Fillet
        };
        let size = app.tools.corners.size;
        let (dog, outside, tbone, under) = (
            app.tools.corners.dog,
            app.tools.corners.outside,
            app.tools.corners.tbone,
            app.tools.corners.undercut,
        );
        let dia = cutter_dia(
            app.tools.corners.auto,
            app.sel_cutter_dia(),
            app.tools.corners.dia,
        );
        app.canvas.ghost.clear();
        if node {
            if app.run_tool("corners", move |a| a.corner_points(kind, size)) {
                app.canvas.node_sel.clear();
            }
        } else {
            app.run_tool("corners", |a| {
                if dog {
                    a.dogbone_selection_with(dia, outside, tbone, under)
                } else {
                    a.corner_selection(kind, size)
                }
            });
        }
    }
    if close {
        app.tools.corners.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with(loops: Vec<patiocnc_core::model::LoopData>) -> App {
        let mut a = App::new(None);
        a.set_up(|d| {
            // shapes made in operation 1 need that operation to stay in it
            if loops
                .iter()
                .any(|l| l.uses_operation(patiocnc_core::ids::OperationId::from_wire(1).unwrap()))
            {
                d.ops = vec![patiocnc_core::model::Operation {
                    name: String::new(),
                    id: patiocnc_core::ids::OperationId::from_wire(1).unwrap(),
                    p: shapes::default_op_params(""),
                }];
                d.oid = 1;
            }
            d.loops = loops;
        });
        a.doc
            .set_selection(a.doc.data().loops.iter().map(|l| l.id.get()).collect());
        a
    }

    #[test]
    fn button_condition_and_apply() {
        let mut a = app_with(vec![shapes::new_circle(
            [5.0, 5.0],
            3.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        )]);
        assert!(!a.selection_has_corners());
        assert!(a.corner_selection(CornerKind::Fillet, 1.0).is_some());
        let mut a = app_with(vec![
            shapes::new_circle(
                [5.0, 5.0],
                3.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ),
            shapes::new_rect(
                [0.0, 0.0],
                [20.0, 10.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ),
        ]);
        assert!(a.selection_has_corners());
        assert!(a.corner_selection(CornerKind::Fillet, 2.0).is_none());
        // the rectangle stays a rectangle with a corner radius; the circle is untouched
        assert_eq!(a.doc.data().loops[1].rc, Some(2.0));
        assert!(shapes::is_circle(&a.doc.data().loops[0]));
        // undo restores the sharp corners
        a.do_undo();
        assert_eq!(a.doc.data().loops[1].rc, Some(0.0));
        // a chamfer turns the rectangle into a polygon
        assert!(a.corner_selection(CornerKind::Chamfer, 2.0).is_none());
        assert!(a.doc.data().loops[1].rc.is_none());
        assert_eq!(a.doc.data().loops[1].pts.len() / 2, 8);
    }

    #[test]
    fn dogbones_replace_the_selected_shapes_and_undo_restores_them() {
        let mut a = app_with(vec![shapes::new_rect(
            [0.0, 0.0],
            [30.0, 20.0],
            0.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        )]);
        let msg = a.dogbone_selection(3.0, false, false).unwrap();
        assert!(msg.starts_with("4 dogbones"), "{msg}");
        assert_eq!(a.doc.data().loops.len(), 1);
        assert!(a.doc.data().loops[0].pts.len() / 2 > 8);
        assert_eq!(
            a.doc.data().loops[0].first_operation(),
            patiocnc_core::ids::OperationId::from_wire(1)
        );
        a.do_undo();
        assert_eq!(a.doc.data().loops[0].rc, Some(0.0));
        let mut a = app_with(vec![shapes::new_circle(
            [5.0, 5.0],
            3.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        )]);
        assert!(a
            .dogbone_selection(3.0, false, false)
            .unwrap()
            .contains("no sharp"));
    }

    #[test]
    fn an_undercut_makes_smaller_dogbones_for_a_press_fit() {
        let bb = |a: &App| shapes::bbox(&a.doc.data().loops[0]).unwrap();
        let mut full = app_with(vec![shapes::new_rect(
            [0.0, 0.0],
            [30.0, 20.0],
            0.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        )]);
        full.dogbone_selection(3.0, false, false);
        let mut tight = app_with(vec![shapes::new_rect(
            [0.0, 0.0],
            [30.0, 20.0],
            0.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        )]);
        assert!(tight
            .dogbone_selection_with(3.0, false, false, 0.2)
            .unwrap()
            .starts_with("4 dogbones"));
        // the reliefs reach less far past the walls
        assert!(
            bb(&tight)[0] > bb(&full)[0] + 0.1 && bb(&tight)[0] < 0.0,
            "{:?} vs {:?}",
            bb(&tight),
            bb(&full)
        );
    }

    #[test]
    fn the_dogbone_cutter_follows_the_tool_of_the_operation() {
        let mut a = app_with(vec![shapes::new_rect([0.0, 0.0], [30.0, 20.0], 0.0, None)]);
        // not in an operation: the typed size
        assert_eq!(a.sel_cutter_dia(), None);
        assert_eq!(cutter_dia(true, a.sel_cutter_dia(), 3.175), 3.175);
        a.edit(None, |d| {
            d.tools[0].dia = 6.0;
        });
        a.edit(None, |d| {
            d.tools[0].shape = "flat".into();
        });
        let sel = a.doc.selection().clone();
        a.edit(None, |d| {
            shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Pocket);
        });
        let id = a.doc.data().tools[0].id.clone();
        a.edit(None, |d| {
            d.ops[0].p.tool = id;
        });
        assert_eq!(a.sel_cutter_dia(), Some(6.0));
        assert_eq!(cutter_dia(true, a.sel_cutter_dia(), 3.175), 6.0);
        assert_eq!(cutter_dia(false, a.sel_cutter_dia(), 3.175), 3.175);
        // change the operation's tool and the reliefs follow
        a.edit(None, |d| {
            d.tools[0].dia = 4.0;
        });
        assert_eq!(a.sel_cutter_dia(), Some(4.0));
        assert_eq!(a.inherited_cutter_dia(), Some(4.0));
    }

    #[test]
    fn rounding_the_corners_of_text_turns_it_into_outlines() {
        use patiocnc_core::model::{ShapeGroup, TextSpec};
        use patiocnc_core::text::{Align, Flow};
        let mut r = shapes::new_rect(
            [0.0, 0.0],
            [20.0, 10.0],
            0.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        );
        r.grp = Some(1);
        let mut a = app_with(vec![r]);
        a.edit(None, |d| {
            d.groups.push(ShapeGroup {
                id: 1,
                name: "Text: A".into(),
                locked: false,
                linked: None,
                text: Some(TextSpec {
                    content: "A".into(),
                    font: "Hack".into(),
                    size: 10.0,
                    spacing: 0.0,
                    word_spacing: 0.0,
                    kerning: false,
                    align: Align::Left,
                    flow: Flow::Straight,
                    radius: 0.0,
                    arc_deg: 90.0,
                    arc_in: false,
                    fit_width: 0.0,
                    shadow: [0.0, 0.0],
                    path: vec![],
                    outside: false,
                }),
            })
        });
        let msg = a
            .corner_selection(CornerKind::Fillet, 1.0)
            .expect("a note about the text");
        assert!(msg.contains("plain outlines"), "{msg}");
        assert!(a.doc.data().groups.is_empty() && a.doc.data().loops[0].grp.is_none());
    }
}
