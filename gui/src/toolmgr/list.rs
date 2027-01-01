//! The tool list: search, groups by unit and kind, and the buttons under it.
use super::rack_machine;
use crate::app::App;
use crate::csd::ShowFollowing;
use crate::icons::{icon_button, paint_cutter, Icon};
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Sense, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::toollib::{self, shape_label};

pub(super) fn tool_list(ui: &mut Ui, app: &mut App, h: f32) {
    let groups: [(&str, &str); 2] = if app.ui.disp_in {
        [("in", tr("Imperial")), ("mm", tr("Metric"))]
    } else {
        [("mm", tr("Metric")), ("in", tr("Imperial"))]
    };
    let dark = app.ui.theme.dark;
    let lib = app.libs.tool_libs.current().clone();
    // each tool's slot in the tool rack of the project's machine (read only; the Tool rack tab of the machine edits it)
    let rack = rack_machine(app);
    let mut pick: Option<String> = None;
    let mut toggles: Vec<(String, bool)> = Vec::new(); // groups the user clicked: (key, now open)
    ui.horizontal(|ui| {
        let clear_w = if app.libs.tool_query.is_empty() {
            0.0
        } else {
            56.0
        };
        let r = crate::theme::components::field(
            ui,
            egui::TextEdit::singleline(&mut app.libs.tool_query)
                .hint_text(tr("Search tools (name, type, size)"))
                .desired_width(ui.available_width() - clear_w - 6.0),
        );
        if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.libs.tool_query.clear();
        }
        if !app.libs.tool_query.is_empty() && ui.button(tr("Clear")).clicked() {
            app.libs.tool_query.clear();
        }
    });
    ui.add_space(4.0);
    let words: Vec<String> = app
        .libs
        .tool_query
        .to_lowercase()
        .replace('\u{2033}', "\"")
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    let searching = !words.is_empty();
    let matches = |t: &patiocnc_core::model::Tool| -> bool {
        if !searching {
            return true;
        }
        let hay = format!(
            "{} {} {} {} {} {}",
            t.name,
            shape_label(&t.shape),
            toollib::category(&t.shape).1,
            toollib::fmt_dia(t.dia, &t.sys, false),
            t.dia,
            t.notes
        )
        .to_lowercase()
        .replace('\u{2033}', "\"");
        words.iter().all(|w| hay.contains(w.as_str()))
    };
    let mut shown = 0usize;
    egui::ScrollArea::vertical()
        .id_salt("toollist")
        .max_height(h - 44.0 - 30.0)
        .auto_shrink([false, false])
        .show_following(ui, |ui| {
            for (sys, label) in groups {
                let g: Vec<_> = lib
                    .tools
                    .iter()
                    .filter(|t| t.sys == sys && matches(t))
                    .collect();
                shown += g.len();
                if g.is_empty() {
                    continue;
                }
                // a group the user opened or closed stays that way (also after a restart); the others start open only around the selected tool
                let ukey = format!("{}|{}", lib.id, sys);
                let unit_open = searching
                    || app
                        .ui
                        .prefs
                        .tool_groups
                        .get(&ukey)
                        .copied()
                        .unwrap_or_else(|| g.iter().any(|t| t.id == app.libs.tool_sel));
                let ur = egui::CollapsingHeader::new(
                    egui::RichText::new(format!("{label}  ({})", g.len())).strong(),
                )
                .id_salt(("tgrp", lib.id.clone(), sys))
                .open(Some(unit_open))
                .show(ui, |ui| {
                    let mut kinds: Vec<(usize, &str)> =
                        g.iter().map(|t| toollib::category(&t.shape)).collect();
                    kinds.sort();
                    kinds.dedup();
                    for (ko, kname) in kinds {
                        let n = g
                            .iter()
                            .filter(|t| toollib::category(&t.shape).0 == ko)
                            .count();
                        let has_sel = g.iter().any(|t| {
                            t.id == app.libs.tool_sel && toollib::category(&t.shape).0 == ko
                        });
                        let tkey = format!("{}|{}|{}", lib.id, sys, ko);
                        let type_open = searching
                            || app
                                .ui
                                .prefs
                                .tool_groups
                                .get(&tkey)
                                .copied()
                                .unwrap_or(has_sel);
                        let tr = egui::CollapsingHeader::new(
                            egui::RichText::new(format!("{kname}  ({n})"))
                                .small()
                                .weak(),
                        )
                        .id_salt(("tgrp", lib.id.clone(), sys, ko))
                        .open(Some(type_open))
                        .show(ui, |ui| {
                            for t in g
                                .iter()
                                .filter(|t| toollib::category(&t.shape).0 == ko)
                                .copied()
                            {
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 30.0),
                                    Sense::click(),
                                );
                                let sel = t.id == app.libs.tool_sel;
                                let vis = ui.visuals().clone();
                                if sel {
                                    ui.painter().rect_filled(
                                        rect,
                                        crate::theme::radius::M,
                                        vis.selection.bg_fill,
                                    );
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        crate::theme::radius::M,
                                        vis.widgets.hovered.bg_fill,
                                    );
                                }
                                let col = if sel {
                                    vis.selection.stroke.color
                                } else {
                                    vis.text_color()
                                };
                                let ic = egui::Rect::from_center_size(
                                    egui::pos2(rect.min.x + 18.0, rect.center().y),
                                    egui::vec2(16.0, 24.0),
                                );
                                paint_cutter(
                                    ui.painter(),
                                    ic,
                                    &t.shape,
                                    t.angle,
                                    if t.shape == "pen" {
                                        t.dia
                                    } else {
                                        t.tip / (t.dia / 2.0).max(1e-6)
                                    },
                                    (t.arc / (t.dia / 2.0).max(1e-6), t.concave),
                                    if sel {
                                        vis.selection.stroke.color
                                    } else {
                                        vis.text_color()
                                    },
                                );
                                // the ink of a pen, as a dot at the foot of its picture
                                if let Some(c) = t.ink_rgb().filter(|_| t.shape == "pen") {
                                    let at = egui::pos2(ic.max.x + 2.0, ic.max.y - 4.0);
                                    ui.painter().circle(
                                        at,
                                        4.5,
                                        Color32::from_rgb(c[0], c[1], c[2]),
                                        egui::Stroke::new(1.0_f32, col.gamma_multiply(0.8)),
                                    );
                                }
                                let font = egui::TextStyle::Body.resolve(ui.style());
                                let slot = rack
                                    .as_ref()
                                    .and_then(|m| patiocnc_core::toolnum::slot_of(m, &t.id))
                                    .map(|s| format!("T{}  ", s.number))
                                    .unwrap_or_default();
                                let dia =
                                    format!("{slot}Ø{}", toollib::fmt_dia(t.dia, &t.sys, false));
                                let gd = ui.painter().layout_no_wrap(
                                    dia,
                                    font.clone(),
                                    col.gamma_multiply(0.7),
                                );
                                // the name is cut with an ellipsis where it would run into the diameter (the tooltip has the full name)
                                let room = rect.max.x - gd.size().x - 30.0 - (rect.min.x + 36.0);
                                let full = t.name.replace('″', "\"");
                                let mut chars: Vec<char> = full.chars().collect();
                                let mut gn =
                                    ui.painter().layout_no_wrap(full.clone(), font.clone(), col);
                                while gn.size().x > room && chars.len() > 1 {
                                    chars.pop();
                                    while chars.last() == Some(&' ') {
                                        chars.pop();
                                    }
                                    gn = ui.painter().layout_no_wrap(
                                        format!("{}\u{2026}", chars.iter().collect::<String>()),
                                        font.clone(),
                                        col,
                                    );
                                }
                                let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
                                    rect.min,
                                    egui::pos2(rect.max.x - gd.size().x - 30.0, rect.max.y),
                                ));
                                clip.galley(
                                    egui::pos2(
                                        rect.min.x + 36.0,
                                        rect.center().y - gn.size().y / 2.0,
                                    ),
                                    gn,
                                    col,
                                );
                                ui.painter().galley(
                                    egui::pos2(
                                        rect.max.x - gd.size().x - 8.0,
                                        rect.center().y - gd.size().y / 2.0,
                                    ),
                                    gd,
                                    col,
                                );
                                let resp = resp.tip(format!(
                                    "{}\n{} \u{b7} \u{00d8}{}",
                                    t.name,
                                    shape_label(&t.shape),
                                    toollib::fmt_dia(t.dia, &t.sys, false)
                                ));
                                if resp.clicked() {
                                    pick = Some(t.id.clone());
                                }
                            }
                        });
                        if tr.header_response.clicked() && !searching {
                            toggles.push((tkey, !type_open));
                        }
                    }
                });
                if ur.header_response.clicked() && !searching {
                    toggles.push((ukey, !unit_open));
                }
                ui.add_space(6.0);
            }
            if searching && shown == 0 {
                ui.add_space(6.0);
                ui.weak(tr("No tool in this library matches."));
            }
        });
    let _ = dark;
    for (k, v) in toggles {
        app.ui.prefs.tool_groups.insert(k, v);
    }
    ui.add_space(4.0);
    tool_buttons(ui, app);
    if let Some(id) = pick {
        app.libs.tool_sel = id;
        app.libs.confirm_tool_del = false;
        app.libs.tool_msg.clear();
    }
}

fn tool_buttons(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        if app.libs.confirm_tool_del {
            ui.colored_label(
                crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode),
                tr("Delete this tool?"),
            );
            if ui.button(tr("Delete")).clicked() {
                if app.libs.tool_libs.current().tools.len() < 2 {
                    app.libs.tool_msg = tr("Keep at least one tool in the library.").into();
                } else {
                    let id = app.libs.tool_sel.clone();
                    app.libs
                        .tool_libs
                        .current_mut()
                        .tools
                        .retain(|t| t.id != id);
                    let tools = app.libs.tool_libs.current().tools.clone();
                    // operations that used the deleted cutter move to the first one: an undoable edit
                    let r = patiocnc_core::commands::project::reassign_missing_tools(
                        &mut app.doc,
                        &tools,
                    );
                    let n = app.command(r).unwrap_or(0);
                    app.libs.tool_sel = tools[0].id.clone();
                    app.tools_edited();
                    if n > 0 {
                        app.libs.tool_msg = patiocnc_core::i18n::tr_nf(
                            n as u64,
                            "{n} operation now uses \"{name}\".",
                            "{n} operations now use \"{name}\".",
                            &[("name", &tools[0].name)],
                        );
                    }
                }
                app.libs.confirm_tool_del = false;
                return;
            }
            if ui.button(tr("Cancel")).clicked() {
                app.libs.confirm_tool_del = false;
            }
        } else {
            if icon_button(ui, Icon::Add, false, true, tr("New tool")).clicked() {
                let sel = app
                    .libs
                    .tool_libs
                    .current()
                    .tools
                    .iter()
                    .find(|t| t.id == app.libs.tool_sel)
                    .cloned();
                let sys = if app.ui.disp_in { "in" } else { "mm" };
                let mut t = toollib::new_tool_from(sel.as_ref(), false, sys);
                t.sys = sys.into();
                app.libs.tool_sel = t.id.clone();
                app.libs.tools_added.push(t.id.clone());
                app.libs.tool_libs.current_mut().tools.push(t);
                app.tools_edited();
                app.libs.tool_msg.clear();
            }
            if icon_button(ui, Icon::Copy, false, true, tr("Duplicate tool")).clicked() {
                let sel = app
                    .libs
                    .tool_libs
                    .current()
                    .tools
                    .iter()
                    .find(|t| t.id == app.libs.tool_sel)
                    .cloned();
                let sys = if app.ui.disp_in { "in" } else { "mm" };
                let t = toollib::new_tool_from(sel.as_ref(), true, sys);
                app.libs.tool_sel = t.id.clone();
                app.libs.tools_added.push(t.id.clone());
                app.libs.tool_libs.current_mut().tools.push(t);
                app.tools_edited();
                app.libs.tool_msg.clear();
            }
            if icon_button(ui, Icon::Trash, false, true, tr("Delete tool")).clicked() {
                if app.libs.tool_libs.current().tools.len() < 2 {
                    app.libs.tool_msg = tr("Keep at least one tool in the library.").into();
                } else {
                    app.libs.confirm_tool_del = true;
                }
            }
        }
    });
}
