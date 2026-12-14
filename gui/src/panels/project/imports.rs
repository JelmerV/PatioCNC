//! Imported drawings, placed text, backdrop pictures, and 3D model cards in the Design sidebar.

use crate::icons::{small_icon_button, small_toggle_button, Icon};
use crate::panels::dv_w;
use crate::widgets::Tip;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::shapes;

use super::long_name_r;
use super::placement::placement_fields;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum GroupAct {
    Delete,
    EditText,
    ToOutlines,
    SetScale,
}

/// The imported files (drawings and the 3D model) with their position and size, and what can be done with them.
pub(super) fn imports_section(
    ui: &mut Ui,
    d: &mut patiocnc_core::model::ProjectData,
    _sel: &std::collections::BTreeSet<u64>,
    act: &mut Option<(Option<i64>, GroupAct)>,
    changed: &mut bool,
) {
    // forget drawings whose shapes are all gone
    let alive: Vec<i64> = d
        .groups
        .iter()
        .filter(|g| d.loops.iter().any(|l| l.grp == Some(g.id)))
        .map(|g| g.id)
        .collect();
    if alive.len() != d.groups.len() {
        d.groups.retain(|g| alive.contains(&g.id));
    }
    // a linked feature is not an import: it is changed through its sources and Edit Feature
    let shown: Vec<_> = d
        .groups
        .iter()
        .filter(|g| g.linked.is_none())
        .cloned()
        .collect();
    if shown.is_empty() && d.relief.is_none() && d.backdrop.is_none() {
        return;
    }
    ui.separator();
    // a 3D model counts as imported (with only a model and no drawings, "all groups are text" would be true of nothing and say Text)
    let has_text = shown.iter().any(|g| g.text.is_some());
    let has_import =
        d.relief.is_some() || d.backdrop.is_some() || shown.iter().any(|g| g.text.is_none());
    if !crate::widgets::sidebar_header(
        ui,
        "imports",
        match (has_text, has_import) {
            (true, false) => tr("Text"),
            (true, true) => tr("Imported and text"),
            _ => tr("Imported"),
        },
    ) {
        return;
    }
    let (sw, sh) = (d.stock.w, d.stock.h);
    let zero = d.stock.work_zero_xy();
    for g in shown {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            let mut lock_now = g.locked;
            let mut fit = false;
            ui.horizontal(|ui| {
                long_name_r(ui, &g.name, if g.text.is_some() { 64.0 } else { 94.0 });
                // from the right: delete, lock, then fit to stock (not for a text, whose size is in the selection bar)
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_icon_button(ui, Icon::Trash, true, if g.text.is_some() { tr("Delete this text") } else { tr("Delete this drawing (all its shapes)") }).clicked() { *act = Some((Some(g.id), GroupAct::Delete)); }
                    if small_toggle_button(ui, Icon::Lock, g.locked, if g.locked { tr("Unlock this drawing") } else { tr("Lock this drawing: it cannot be moved, resized, rotated or flipped by accident") }).clicked() { lock_now = !g.locked; }
                    if g.text.is_none() && crate::icons::small_icon_button_why(ui, Icon::Fit, g.locked.then(|| tr("The drawing is locked: unlock it first")), tr("Fit to stock: scale it down to the stock if it is bigger, and centre it")).clicked() { fit = true; }
                });
            });
            if lock_now != g.locked {
                if let Some(x) = d.groups.iter_mut().find(|x| x.id == g.id) { x.locked = lock_now; *changed = true; }
            }
            if g.text.is_some() {
                // a placed text: its place and size are in the selection bar, turning is the rotate handles; only what is not
                // available elsewhere is here
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
                    if ui.add_enabled(!lock_now, egui::Button::new(tr("Edit text"))).on_disabled_hover_text(tr("The text is locked: unlock it first")).tip(tr("Change the words, font, size or place (double-click the text does the same)")).clicked() { *act = Some((Some(g.id), GroupAct::EditText)); }
                    if ui.add_enabled(!lock_now, egui::Button::new(tr("To outlines"))).on_disabled_hover_text(tr("The text is locked: unlock it first")).tip(tr("The letters become ordinary shapes you can edit point by point")).clicked() { *act = Some((Some(g.id), GroupAct::ToOutlines)); }
                });
                return;
            }
            let Some(b) = shapes::bbox_many(d.loops.iter().filter(|l| l.grp == Some(g.id))) else { return };
            // Convert to Part: the drawing becomes a Part named after its file, with one instance where it is
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
                if ui.add_enabled(!lock_now, egui::Button::new(tr("Convert to Part"))).on_disabled_hover_text(tr("The drawing is locked: unlock it first"))
                    .tip(tr("The drawing becomes a part: duplicate or mirror it, and every copy changes when the part is edited")).clicked() {
                    let sel: std::collections::BTreeSet<u64> = d.loops.iter().filter(|l| l.grp == Some(g.id)).map(|l| l.id.get()).collect();
                    let name = std::path::Path::new(&g.name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| g.name.clone());
                    if patiocnc_core::parts::make_part(d, &sel, &name).is_some() { *changed = true; }
                }
            });
            if let Some(nb) = placement_fields(ui, egui::Id::unique(("grp", g.id)), b, zero, false, lock_now) {
                let new = [nb[0], nb[1], nb[0] + nb[2], nb[1] + nb[3]];
                let mut refs: Vec<&mut patiocnc_core::model::LoopData> = d.loops.iter_mut().filter(|l| l.grp == Some(g.id)).collect();
                shapes::fit_to_bbox(&mut refs, b, new);
                *changed = true;
            }
            if fit && !lock_now {
                let (w, h) = (b[2] - b[0], b[3] - b[1]);
                let k = (sw / w).min(sh / h).min(1.0);
                let (nw, nh) = (w * k, h * k);
                let new = [(sw - nw) / 2.0, (sh - nh) / 2.0, (sw + nw) / 2.0, (sh + nh) / 2.0];
                let mut refs: Vec<&mut patiocnc_core::model::LoopData> = d.loops.iter_mut().filter(|l| l.grp == Some(g.id)).collect();
                shapes::fit_to_bbox(&mut refs, b, new);
                *changed = true;
            }
        });
    }
    if let Some(bd) = d.backdrop.as_mut() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            let mut fit = false;
            ui.horizontal(|ui| {
                long_name_r(ui, &tr_f("Backdrop: {name}", &[("name", &bd.name)]), 164.0);
                // from the right: remove, lock, show, set the scale, fit to stock
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_icon_button(ui, Icon::Trash, true, tr("Remove the backdrop")).clicked() { *act = Some((Some(-1), GroupAct::Delete)); }
                    if small_toggle_button(ui, Icon::Lock, bd.locked, if bd.locked { tr("Unlock the picture: then you can drag it to move it and its corners to resize it") } else { tr("Lock the picture so a drag does not move it") }).clicked() { bd.locked = !bd.locked; *changed = true; }
                    if small_toggle_button(ui, if bd.visible { Icon::Eye } else { Icon::EyeOff }, !bd.visible, if bd.visible { tr("Hide the picture without removing it") } else { tr("Show the picture") }).clicked() { bd.visible = !bd.visible; *changed = true; }
                    if small_icon_button(ui, Icon::Measure, true, tr("Set the scale: click two points on the picture whose real distance you know, then type that distance")).clicked() { *act = Some((Some(-1), GroupAct::SetScale)); }
                    if small_icon_button(ui, Icon::Fit, true, tr("Fit to stock: as large as fits, centred")).clicked() { fit = true; }
                });
            });
            let b = [bd.x, bd.y, bd.x + bd.w, bd.y + bd.h()];
            if let Some(nb) = placement_fields(ui, egui::Id::unique("backdrop_box"), b, zero, true, false) {
                bd.x = nb[0]; bd.y = nb[1]; bd.w = nb[2].max(0.1);
                *changed = true;
            }
            if fit {
                bd.w = sw.min(sh / bd.aspect);
                bd.x = (sw - bd.w) / 2.0; bd.y = (sh - bd.h()) / 2.0;
                *changed = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr("Opacity"));
                let mut pct = (bd.opacity * 100.0).round();
                // the rail takes what the label and a value box of fixed width leave (the slider's own value box has no fixed width)
                let vw = 70.0;
                ui.spacing_mut().slider_width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x - vw - 6.0).max(60.0);
                let moved = crate::theme::components::slider(ui, egui::Slider::new(&mut pct, 5.0..=100.0).show_value(false)).tip(tr("How strongly the picture shows")).changed();
                let typed = dv_w(ui, vw - 18.0, &mut pct, 5.0, 100.0, ""); ui.weak("%");
                if moved || typed { bd.opacity = (pct / 100.0).clamp(0.05, 1.0); *changed = true; }
            });
        });
    }
    // a picture (for a Photo V-carve) and a 3D model share the relief data; it is a picture when only photo operations use it
    let is_picture =
        d.ops.iter().any(|o| o.p.kind.is_photo()) && !d.ops.iter().any(|o| o.p.kind.is_relief());
    if let Some(rel) = d.relief.as_mut() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            let mut fit = false;
            ui.horizontal(|ui| {
                long_name_r(ui, &if is_picture { tr_f("Picture: {name}", &[("name", &rel.name)]) } else { tr_f("3D model: {name}", &[("name", &rel.name)]) }, 64.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_icon_button(ui, Icon::Trash, true, if is_picture { tr("Remove the picture (its Photo V-carve operations stop working)") } else { tr("Remove the 3D model (its relief operations stop working)") }).clicked() { *act = Some((None, GroupAct::Delete)); }
                    if small_icon_button(ui, Icon::Fit, true, tr("Fit to stock: as large as fits, centred")).clicked() { fit = true; }
                });
            });
            let (w, h) = rel.size();
            let b = [rel.x, rel.y, rel.x + w, rel.y + h];
            if let Some(nb) = placement_fields(ui, egui::Id::unique("relief_box"), b, zero, true, false) {
                rel.x = nb[0]; rel.y = nb[1];
                rel.scale = (nb[2] / (rel.nx as f64 * rel.res)).max(0.001);
                *changed = true;
            }
            if !is_picture && crate::widgets::card_notes(ui) { ui.weak(crate::widgets::localize(ui, &tr_f("The model is {h} mm tall at this size; the 3D relief operation cuts that deep unless you set another depth.", &[("h", &format!("{:.1}", rel.zmax * rel.scale))]))); }
            if fit {
                let k = (sw / (rel.nx as f64 * rel.res)).min(sh / (rel.ny as f64 * rel.res));
                if rel.scale > k { rel.scale = k; }
                let (w, h) = rel.size();
                rel.x = (sw - w) / 2.0; rel.y = (sh - h) / 2.0;
                *changed = true;
            }
        });
    }
}
