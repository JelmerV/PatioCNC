//! Surface dialog: flatten the top of the stock, or the spoilboard, with a wide cutter.
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::surface::{self, SurfaceSpec};

pub struct SurfaceTool {
    pub open: bool,
    /// False = the stock's top, true = the spoilboard.
    pub spoil: bool,
    pub spec: Option<SurfaceSpec>,
    /// Make the stock as big as the machine's work area (spoilboard).
    pub fill_area: bool,
}

impl Default for SurfaceTool {
    fn default() -> Self {
        SurfaceTool {
            open: false,
            spoil: false,
            spec: None,
            fill_area: true,
        }
    }
}

impl App {
    /// Adds the surfacing operation over the active sheet, as the dialog set it. With `fill_area` that sheet becomes the size of the
    /// machine's work area first.
    pub fn add_surface(&mut self, spec: &SurfaceSpec, fill_area: bool) -> Option<String> {
        let spec = &SurfaceSpec {
            sheet: self.active_sheet(),
            ..spec.clone()
        };
        let r = patiocnc_core::commands::generate::add_surfacing(&mut self.doc, spec, fill_area);
        match self.command(r) {
            Some(Ok(takes)) => {
                let added = match spec.first {
                    true => tr("Surfacing added: it runs first."),
                    false => tr("Surfacing added: it runs last."),
                };
                Some(match takes {
                    Some(takes) => format!("{added} {takes}"),
                    None => added.into(),
                })
            }
            Some(Err(e)) => Some(e),
            None => None,
        }
    }
}

pub fn dialog(
    ctx: &egui::Context,
    tools: &mut crate::app::ToolWindows,
    doc: &crate::app::Document,
    sheet: patiocnc_core::ids::ObjectId,
    tools_open: &mut bool,
    anchor: egui::Pos2,
) -> Option<(SurfaceSpec, bool)> {
    if !tools.surface.open {
        tools.clear_note("surface");
        return None;
    }
    if tools.surface.spec.is_none() {
        let tool = surface::suggest_tool(&doc.data().tools).cloned();
        tools.surface.spec = tool.map(|t| surface::defaults(&t, false));
    }
    let tool_list = doc.data().tools.clone();
    // the tools in the machine's tool rack (with their slot): offered first in the cutter picker
    let rack: Vec<(String, u16)> = doc
        .data()
        .machine
        .as_ref()
        .map(|m| {
            m.tool_table
                .iter()
                .map(|s| (s.tool_id.clone(), s.number))
                .collect()
        })
        .unwrap_or_default();
    let (mut apply, mut close) = (false, false);
    egui::Window::new("Surface").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Surface", anchor)).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        if crate::csd::dialog_header_help(ui, tr("Surface"), true, |ui| {
            ui.label(tr("Takes a thin layer off the whole stock with a wide flat cutter, so the top is flat and level with the work zero. Use it on a new stock, or on the spoilboard to level the bed."));
            ui.add_space(4.0);
            ui.label(tr("It adds an ordinary Pocket operation over a rectangle as big as the stock, so you can still change it in Operations."));
        }) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
        let (c, _) = crate::zoomcard::seg2(ui, [tr("Stock top"), tr("Spoilboard")], [tr("Flatten the top of the material"), tr("Level the bed the material sits on")], tools.surface.spoil as usize);
        if let Some(i) = c { tools.surface.spoil = i == 1; if let Some(s) = tools.surface.spec.as_mut() { s.depth = if i == 1 { 1.0 } else { 0.5 }; s.pass = s.pass.min(s.depth); } }
        ui.add_space(6.0);
        let lw = [tr("Cutter"), tr("Depth"), tr("Pass depth"), tr("Stepover")].iter().map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
        let spoil = tools.surface.spoil;
        let area = doc.data().machine.as_ref().map(|m| (m.x, m.y));
        let stock = patiocnc_core::sheets::or_first(doc.data(), sheet).stock;
        let note = if spoil { tr_f("The stock is {w} × {h}: change it in Stock if the bed is bigger.", &[("w", &crate::widgets::fmt_len(ui, stock.w)), ("h", &crate::widgets::fmt_len(ui, stock.h))]) } else { String::new() };
        match tools.surface.spec.as_mut() {
            None => { ui.label(tr("Add a flat cutter in the tool library first.")); }
            Some(s) => {
                egui::Grid::new("surface_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    crate::toolmgr::rlabel(ui, lw, tr("Cutter"));
                    let cur = tool_list.iter().find(|t| t.id == s.tool).map(|t| t.name.replace('″', "\"")).unwrap_or_else(|| "none".into());
                    let cur = crate::widgets::combo_elide(ui, &cur, 230.0);
                    let (_, pk) = crate::toolpick::picker(ui, "surface_tool", 230.0, cur, Some(s.tool.as_str()), &rack, &[], &tool_list, |t| t.shape == "flat");
                    match pk {
                        Some(crate::toolpick::Picked::Tool(id)) => { if let Some(t) = tool_list.iter().find(|t| t.id == id) { let keep = (s.depth, s.first, s.air); *s = surface::defaults(t, spoil); s.depth = keep.0; s.pass = s.pass.min(s.depth); s.first = keep.1; s.air = keep.2; } }
                        Some(crate::toolpick::Picked::Manage) => *tools_open = true,
                        None => {}
                    }
                    ui.end_row();
                    crate::toolmgr::rlabel(ui, lw, tr("Depth"));
                    ui.horizontal(|ui| { crate::widgets::len(ui, [70.0, 24.0], &mut s.depth, 0.05, 20.0, 0.05, 2, "").tip(tr("How much material to take off in total")); ui.weak(crate::widgets::len_unit(ui)); });
                    ui.end_row();
                    crate::toolmgr::rlabel(ui, lw, tr("Pass depth"));
                    ui.horizontal(|ui| { crate::widgets::len(ui, [70.0, 24.0], &mut s.pass, 0.05, 20.0, 0.05, 2, "").tip(tr("Depth of each pass: a surfacing bit is happiest with light cuts")); ui.weak(crate::widgets::len_unit(ui)); });
                    ui.end_row();
                    crate::toolmgr::rlabel(ui, lw, tr("Stepover"));
                    ui.horizontal(|ui| { crate::widgets::num(ui, [70.0, 24.0], &mut s.stepover, 5.0, 100.0, 1.0, 0, "").tip(tr("Distance between passes, as a percentage of the cutter's diameter")); ui.weak("%"); });
                    ui.end_row();
                });
                ui.add_space(4.0);
                crate::widgets::check(ui, &mut s.first, tr("Run before the other operations")).tip(tr("The later operations then start from a flat top"));
                crate::widgets::check(ui, &mut s.air, tr("Air cut")).tip(tr("Run it above the material, to check the path"));
                if spoil && area.is_some() { crate::widgets::check(ui, &mut tools.surface.fill_area, tr("Make the stock the size of the work area")).tip(tr("The whole bed is surfaced")); }
            }
        }
        if !note.is_empty() && !tools.surface.fill_area { ui.weak(note); }
        if let Some(m) = tools.note_for("surface") { crate::msg::line(ui, crate::app::Level::Warning, m); }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(tools.surface.spec.is_some(), egui::Button::new(tr("OK"))).on_disabled_hover_text(tr("The surfacing settings do not fit the stock: see the message above")).on_hover_text(tr("Do it and close the window")).clicked() { apply = true; }
            if ui.button(tr("Cancel")).clicked() { close = true; }
        });
        });
    }));
    let out = if apply {
        tools
            .surface
            .spec
            .clone()
            .map(|spec| (spec, tools.surface.spoil && tools.surface.fill_area))
    } else {
        None
    };
    if close {
        tools.surface.open = false;
        tools.surface.spec = None;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfacing_is_added_and_undone() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.tools = patiocnc_core::setup::starter_tools(patiocnc_core::setup::ToolChoice {
                surfacing: true,
                ..Default::default()
            });
        });
        let t = surface::suggest_tool(&a.doc.data().tools).unwrap().clone();
        let spec = surface::defaults(&t, false);
        let (n, o) = (a.doc.data().loops.len(), a.doc.data().ops.len());
        assert!(a.run_tool("surface", |a| a.add_surface(&spec, false)));
        assert_eq!(
            (a.doc.data().loops.len(), a.doc.data().ops.len()),
            (n + 1, o + 1)
        );
        a.do_undo();
        assert_eq!((a.doc.data().loops.len(), a.doc.data().ops.len()), (n, o));
    }

    #[test]
    fn a_missing_cutter_changes_nothing() {
        let mut a = App::new(None);
        let spec = SurfaceSpec {
            tool: "nope".into(),
            depth: 0.5,
            pass: 0.5,
            stepover: 60.0,
            first: true,
            air: false,
            sheet: patiocnc_core::ids::ObjectId::NONE,
        };
        let n = a.doc.data().loops.len();
        assert!(!a.run_tool("surface", |a| a.add_surface(&spec, false)));
        assert_eq!(a.doc.data().loops.len(), n);
        assert!(a.tools.note.is_some());
    }
}
