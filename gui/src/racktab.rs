//! The machine manager's Tool rack tab: one row per slot of the machine's tool changer, with the tool in it (picked from the
//! tool library, shown by its shape, name and diameter, never by its id), the slot number (`T#`), an optional length offset register
//! (`H#`) and a note of the person's own. A row can also be an empty slot, which keeps its number and note. Rows can be added, removed
//! and sorted by slot; a slot two rows share, a tool in two rows, slot 0 or a tool the library does not have are shown at the row (`toolnum::rack_problems`, the rule `toolnum::resolve` refuses a program by). The rack is written to the list
//! machine and, through `machine_edited` → `machines::apply_to_project`, to the project's copy.
use crate::app::{Document, Libraries};
use crate::widgets::Tip;
use eframe::egui::{self, Sense, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::ToolSlot;
use patiocnc_core::toolnum;

/// How a rack row names its tool: the tool's line in the picker (name and size), that the slot is empty, or that the tool is not in the
/// library.
fn tool_text(tools: &[patiocnc_core::model::Tool], id: &str) -> String {
    if id.is_empty() {
        return tr("Empty slot").into();
    }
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
    // the tool and the note share what the numbers, their headings and the icons leave
    let numbers_w = [tr("Slot (T)"), tr("Offset (H)")]
        .iter()
        .map(|h| crate::panels::tw(ui, h).max(62.0))
        .sum::<f32>();
    let room = ui.available_width() - numbers_w - 16.0 - 28.0 - 5.0 * 8.0;
    let tw = (room * 0.58).clamp(160.0, 300.0);
    let nw = (room - tw - 12.0).clamp(100.0, 300.0);
    if !m.tool_table.is_empty() {
        egui::Grid::new("rack_rows").num_columns(6).min_col_width(16.0).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.weak(tr("Slot (T)"));
            ui.weak(tr("Offset (H)"));
            ui.label("");
            ui.weak(tr("Tool"));
            ui.weak(tr("Note"));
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
                // a long name is shortened to the column, so the note keeps its room; the full name is in the help
                let full = tool_text(&tools, &s.tool_id);
                let short = crate::widgets::combo_elide(ui, &full, tw);
                let cut = short != full;
                let none = (tr("Empty slot"), tr("No tool in this slot: the row keeps its number and its note"));
                let (r, got, emptied) = crate::toolpick::picker_with(ui, ("rack_tool", i), tw, short, Some(s.tool_id.as_str()), &[], &used, &tools, |_| true, Some(none));
                if emptied { pick = Some((i, String::new())); }
                let r = r.tip(tr("The tool in this slot, from the tool library"));
                if cut { crate::fields::full_text(ui, r, &full); }
                match got {
                    Some(crate::toolpick::Picked::Tool(id)) => pick = Some((i, id)),
                    Some(crate::toolpick::Picked::Manage) => manage = true,
                    None => {}
                }
                // a note longer than its field is read whole in the help
                let long = crate::panels::tw(ui, &s.note) > nw - 16.0;
                let about = tr("Your own note about this slot, such as its collet. It is saved with the machine and is not in the program.");
                let about = if long { s.note.clone() } else { about.to_string() };
                let note = egui::TextEdit::singleline(&mut s.note).id_salt(("rack_note", i)).desired_width(nw).min_size(egui::vec2(nw, 0.0));
                if crate::theme::components::field(ui, note).tip(about).changed() { changed = true; }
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
                note: String::new(),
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

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::machmgr::MachTab;
    use eframe::egui::{self, pos2, Event, Pos2, Rect};

    fn spots(s: &egui::Shape, out: &mut Vec<(Pos2, String)>) {
        match s {
            egui::Shape::Text(t) => out.push((
                t.pos + t.galley.rect.center().to_vec2(),
                t.galley.text().to_string(),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|x| spots(x, out)),
            _ => {}
        }
    }

    /// One frame with these events; where each text was drawn.
    fn frame(
        a: &mut App,
        ctx: &egui::Context,
        t: &mut f64,
        events: Vec<Event>,
    ) -> Vec<(Pos2, String)> {
        *t += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_max(Pos2::ZERO, pos2(1600.0, 1000.0))),
            time: Some(*t),
            events,
            ..Default::default()
        };
        let mut at = vec![];
        for c in &crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui)).shapes {
            spots(&c.shape, &mut at);
        }
        at
    }

    fn click(a: &mut App, ctx: &egui::Context, t: &mut f64, p: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(a, ctx, t, vec![Event::PointerMoved(p)]);
        frame(a, ctx, t, vec![button(true)]);
        frame(a, ctx, t, vec![button(false)]);
        frame(a, ctx, t, vec![]);
    }

    #[test]
    fn a_note_is_typed_and_a_slot_is_emptied_in_the_tab() {
        let mut a = App::new(None);
        crate::audit::tx35_project(&mut a);
        a.ui.show_left = false;
        a.ui.show_right = false;
        a.libs.mach_sel = "tx35".into();
        a.ui.win.machines = true;
        a.libs.mach_tab = MachTab::Rack;
        let (ctx, mut t) = (egui::Context::default(), 0.0);
        let mut at = vec![];
        for _ in 0..8 {
            at = frame(&mut a, &ctx, &mut t, vec![]);
        }
        let find = |at: &[(Pos2, String)], s: &str| {
            at.iter()
                .find(|(_, x)| x.starts_with(s))
                .unwrap_or_else(|| panic!("{s:?} is not drawn"))
                .0
        };
        // the field under the "Note" heading, on the row of the first tool
        let tool = find(&at, "6 mm flat");
        let note = pos2(find(&at, "Note").x, tool.y);
        click(&mut a, &ctx, &mut t, note);
        frame(&mut a, &ctx, &mut t, vec![Event::Text("ER32 6 mm".into())]);
        // "Empty slot" in the row's tool picker
        click(&mut a, &ctx, &mut t, tool);
        // (the panel takes its size and place in its first frames)
        for _ in 0..4 {
            at = frame(&mut a, &ctx, &mut t, vec![]);
        }
        click(&mut a, &ctx, &mut t, find(&at, "Empty slot"));
        let row = a.libs.machines.get("tx35").unwrap().tool_table[0].clone();
        assert_eq!(
            (row.tool_id.as_str(), row.number, row.note.as_str()),
            ("", 11, "ER32 6 mm")
        );
        let copy = a.doc.data().machine.as_ref().unwrap();
        assert_eq!(copy.tool_table[0], row, "the project's copy follows");
    }
}
