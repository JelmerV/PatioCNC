//! The cutter rows of the windows that make reliefs for a round cutter (Finger joint, Box): follow the operation's tool or
//! type a diameter, and the undercut for a press fit. Fillet, chamfer and dogbones are the registered tool
//! `patiocnc_core::tools::corners`.
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::i18n::tr;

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
        patiocnc_core::tools::corners::operation_dia(self.doc.data(), self.doc.selection())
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
}
