//! The machine manager's Tool rack tab: one row per slot of the machine's tool changer, with the tool in it (picked from the
//! tool library, shown by its shape, name and diameter, never by its id), the slot number (`T#`) and an optional length offset register
//! (`H#`). Rows can be added, removed and sorted by slot; a slot two rows share, a tool in two rows, slot 0 or a tool the library does not
//! have are shown at the row (`toolnum::rack_problems`, the rule `toolnum::resolve` refuses a program by). The rack is written to the list
//! machine and, through `machine_edited` → `machines::apply_to_project`, to the project's copy.
use crate::app::{Document, Libraries};
use crate::widgets::Tip;
use eframe::egui::{self, Sense, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::ToolSlot;
use patiocnc_core::toolnum;

/// How a rack row names its tool: the tool's line in the picker (name and size), or that it is not in the library.
fn tool_text(tools: &[patiocnc_core::model::Tool], id: &str) -> String {
    match tools.iter().find(|t| t.id == id) {
        Some(t) => {
            let (name, dia) = (
                t.name.replace('″', "\""),
                patiocnc_core::toollib::fmt_dia(t.dia, &t.sys, true),
            );
            if name.contains(&dia) {
                name
            } else {
                format!("{name}  ({dia})")
            }
        }
        None => tr("A tool not in this library").into(),
    }
}

pub fn rack_tab(ui: &mut Ui, libs: &mut Libraries, doc: &Document, tools_open: &mut bool) -> bool {
    let Some(mut m) = libs.machines.get(&libs.mach_sel).cloned() else {
        return false;
    };
    let tools = libs.tool_libs.current().tools.clone();
    // the tools the project's operations use: the picker offers them first
    let mut used: Vec<String> = Vec::new();
    for o in &doc.data().ops {
        if !o.p.tool.is_empty() && !used.contains(&o.p.tool) {
            used.push(o.p.tool.clone());
        }
    }
    let mut changed = false;
    ui.add(egui::Label::new(egui::RichText::new(tr("Which tool sits in which slot of the tool changer. The program writes T and the slot for the tool, and with length offsets H and the slot, or the H given here. A job for a tool changer needs a slot for every tool it uses.")).weak()).wrap());
    ui.add_space(6.0);
    let atc = patiocnc_core::post::for_machine(&m)
        .ok()
        .map(|p| {
            use patiocnc_core::post::Post;
            p.caps().tool_change == patiocnc_core::post::ToolChangeMode::Atc
        })
        .unwrap_or(false);
    if m.tool_table.is_empty() {
        ui.weak(tr("No tools in the rack yet."));
        ui.add(egui::Label::new(egui::RichText::new(if atc { tr("This machine changes tools itself: add a slot for every tool your jobs use, or the export stops and names them.") }
            else { tr("Without a rack, a tool takes its own number (tool library), or 1, 2, 3… in the order it is first used.") }).small().weak()).wrap());
    }
    let problems = toolnum::rack_problems(&m.tool_table, &tools);
    let numbers: Vec<u16> = m.tool_table.iter().map(|s| s.number).collect();
    let mut manage = false;
    let mut remove: Option<usize> = None;
    let mut pick: Option<(usize, String)> = None;
    let err = crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode);
    let tw = (ui.available_width() - 56.0 - 56.0 - 30.0 - 40.0 - 4.0 * 8.0).clamp(160.0, 300.0);
    if !m.tool_table.is_empty() {
        egui::Grid::new("rack_rows").num_columns(5).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.weak(tr("Slot (T)"));
            ui.weak(tr("Offset (H)"));
            ui.label("");
            ui.weak(tr("Tool"));
            ui.label("");
            ui.end_row();
            for (i, s) in m.tool_table.iter_mut().enumerate() {
                let mut n = s.number as f64;
                if crate::widgets::num(ui, [56.0, 22.0], &mut n, 0.0, 9999.0, 0.2, 0, "").tip(tr("The slot the tool sits in: the program writes T and this number")).changed() { s.number = n.round().clamp(0.0, 9999.0) as u16; changed = true; }
                let mut h = s.length_offset.unwrap_or(0) as f64;
                if crate::widgets::num(ui, [56.0, 22.0], &mut h, 0.0, 9999.0, 0.2, 0, "").tip(tr("The length offset register (H) of this slot, when it is not the slot number. 0 = the slot number.")).changed() {
                    let h = h.round().clamp(0.0, 9999.0) as u16;
                    s.length_offset = if h == 0 { None } else { Some(h) };
                    changed = true;
                }
                let (ic, _) = ui.allocate_exact_size(egui::vec2(16.0, 24.0), Sense::hover());
                if let Some(t) = tools.iter().find(|t| t.id == s.tool_id) {
                    crate::icons::paint_cutter(ui.painter(), ic, &t.shape, t.angle, if t.shape == "pen" { t.dia } else { t.tip / (t.dia / 2.0).max(1e-6) }, (t.arc / (t.dia / 2.0).max(1e-6), t.concave), ui.visuals().text_color());
                }
                let (r, got) = crate::toolpick::picker(ui, ("rack_tool", i), tw, tool_text(&tools, &s.tool_id), Some(s.tool_id.as_str()), &[], &used, &tools, |_| true);
                let _ = r.tip(tr("The tool in this slot, from the tool library"));
                match got {
                    Some(crate::toolpick::Picked::Tool(id)) => pick = Some((i, id)),
                    Some(crate::toolpick::Picked::Manage) => manage = true,
                    None => {}
                }
                if crate::icons::small_icon_button(ui, crate::icons::Icon::Trash, true, tr("Remove this slot")).clicked() { remove = Some(i); }
                ui.end_row();
                if !problems[i].is_empty() {
                    ui.label(""); ui.label(""); ui.label("");
                    ui.vertical(|ui| {
                        ui.set_max_width(tw);
                        for p in &problems[i] { ui.add(egui::Label::new(egui::RichText::new(p.message(|j| numbers[j])).color(err)).wrap()); }
                    });
                    ui.end_row();
                }
            }
        });
    }
    if manage {
        *tools_open = true;
    }
    if let Some((i, id)) = pick {
        if let Some(s) = m.tool_table.get_mut(i) {
            s.tool_id = id;
            changed = true;
        }
    }
    if let Some(i) = remove {
        m.tool_table.remove(i);
        changed = true;
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .button(tr("+ Add a slot"))
            .on_hover_text(tr(
                "A new row with the lowest free slot and a tool the rack does not have yet",
            ))
            .clicked()
        {
            let tool = tools
                .iter()
                .find(|t| !m.tool_table.iter().any(|s| s.tool_id == t.id))
                .or(tools.first())
                .map(|t| t.id.clone())
                .unwrap_or_default();
            m.tool_table.push(ToolSlot {
                tool_id: tool,
                number: toolnum::free_slot(&m.tool_table),
                length_offset: None,
            });
            changed = true;
        }
        if ui
            .add_enabled(
                m.tool_table.len() > 1,
                egui::Button::new(tr("Sort by slot")),
            )
            .on_disabled_hover_text(tr("There is only one row to sort"))
            .on_hover_text(tr("Put the rows in the order of their slots"))
            .clicked()
        {
            m.tool_table = toolnum::sorted(&m.tool_table);
            changed = true;
        }
    });
    if changed {
        if let Some(slot) = libs.machines.get_mut(&libs.mach_sel) {
            *slot = m;
        }
        libs.mach_msg.clear();
    }
    changed
}
