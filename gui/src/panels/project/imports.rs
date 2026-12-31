//! The cards of the backdrop picture and the 3D model in the Design sidebar, and the buttons of a selected text.

use crate::icons::{small_icon_button, small_toggle_button, Icon};
use crate::widgets::Tip;
use eframe::egui::{self, Ui};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f};

use super::long_name_r;
use super::placement::placement_fields;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum GroupAct {
    Delete,
    EditText,
    ToOutlines,
    SetScale,
    /// The relief built from shapes: made again from its shapes, taken as it is, opened in its window.
    RebuildRelief,
    KeepRelief,
    EditRelief,
}

/// Which card asked.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Card {
    Backdrop,
    Relief,
}

/// The backdrop picture and the 3D model with their position and size, and what can be done with them. What changes the project is
/// asked for in `out`; `act` is what the app does itself (a dialog, a tool, a delete). An imported drawing and a text are in the object
/// list.
pub(super) fn imports_section(
    ui: &mut Ui,
    d: &patiocnc_core::model::ProjectData,
    sheet: &patiocnc_core::sheets::SheetView,
    edit_ver: u64,
    rebuilding: bool,
    act: &mut Option<(Card, GroupAct)>,
    out: &mut Vec<Intent>,
) {
    if d.relief.is_none() && d.backdrop.is_none() {
        return;
    }
    ui.separator();
    if !crate::widgets::sidebar_header(ui, "imports", tr("Imported")) {
        return;
    }
    let (sw, sh) = (sheet.stock.w, sheet.stock.h);
    let zero = sheet.work_zero();
    if let Some(mut bd) = d.backdrop.clone() {
        let bd = &mut bd;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            let mut fit = false;
            ui.horizontal(|ui| {
                long_name_r(ui, &tr_f("Backdrop: {name}", &[("name", &bd.name)]), 164.0);
                // from the right: remove, lock, show, set the scale, fit to stock
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_icon_button(ui, Icon::Trash, true, tr("Remove the backdrop")).clicked() { *act = Some((Card::Backdrop, GroupAct::Delete)); }
                    if small_toggle_button(ui, Icon::Lock, bd.locked, if bd.locked { tr("Unlock the picture: then you can drag it to move it and its corners to resize it") } else { tr("Lock the picture so a drag does not move it") }).clicked() { bd.locked = !bd.locked; }
                    if small_toggle_button(ui, if bd.visible { Icon::Eye } else { Icon::EyeOff }, !bd.visible, if bd.visible { tr("Hide the picture without removing it") } else { tr("Show the picture") }).clicked() { bd.visible = !bd.visible; }
                    if small_icon_button(ui, Icon::Measure, true, tr("Set the scale: click two points on the picture whose real distance you know, then type that distance")).clicked() { *act = Some((Card::Backdrop, GroupAct::SetScale)); }
                    if small_icon_button(ui, Icon::Fit, true, tr("Fit to stock: as large as fits, centred")).clicked() { fit = true; }
                });
            });
            let b = [bd.x, bd.y, bd.x + bd.w, bd.y + bd.h()];
            if let Some(nb) = placement_fields(ui, egui::Id::unique("backdrop_box"), b, zero, true, false) {
                bd.x = nb[0]; bd.y = nb[1]; bd.w = nb[2].max(0.1);
            }
            if fit {
                bd.w = sw.min(sh / bd.aspect);
                bd.x = sheet.x + (sw - bd.w) / 2.0; bd.y = sheet.y + (sh - bd.h()) / 2.0;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr("Opacity"));
                let mut pct = (bd.opacity * 100.0).round();
                // the rail takes what the label and a value box of fixed width leave (the slider's own value box has no fixed width)
                let pct_kind = patiocnc_core::settings::FieldKind::Percent { min: 5.0, max: 100.0 };
                let vw = (crate::fields::number::need_width(ui, pct_kind, pct) + 18.0).max(70.0);
                ui.spacing_mut().slider_width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x - vw - 6.0).max(60.0);
                let moved = crate::theme::components::slider(ui, egui::Slider::new(&mut pct, 5.0..=100.0).show_value(false)).tip(tr("How strongly the picture shows")).changed();
                let typed = crate::fields::number::number(ui, vw - 18.0, pct_kind, &mut pct).changed(); ui.weak("%");
                if moved || typed { bd.opacity = (pct / 100.0).clamp(0.05, 1.0); }
            });
        });
        if d.backdrop.as_ref() != Some(bd) {
            out.push(Intent::Backdrop(bd.clone()));
        }
    }
    // a picture (for a Photo V-carve) and a 3D model share the relief data; it is a picture when only photo operations use it
    let is_picture =
        d.ops.iter().any(|o| o.p.kind.is_photo()) && !d.ops.iter().any(|o| o.p.kind.is_relief());
    if let Some(mut rel) = d.relief.clone() {
        let rel = &mut rel;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            let mut fit = false;
            ui.horizontal(|ui| {
                long_name_r(ui, &if is_picture { tr_f("Picture: {name}", &[("name", &rel.name)]) } else { tr_f("3D model: {name}", &[("name", &rel.name)]) }, 64.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_icon_button(ui, Icon::Trash, true, if is_picture { tr("Remove the picture (its Photo V-carve operations stop working)") } else { tr("Remove the 3D model (its relief operations stop working)") }).clicked() { *act = Some((Card::Relief, GroupAct::Delete)); }
                    if small_icon_button(ui, Icon::Fit, true, tr("Fit to stock: as large as fits, centred")).clicked() { fit = true; }
                });
            });
            let (w, h) = rel.size();
            let b = [rel.x, rel.y, rel.x + w, rel.y + h];
            if let Some(nb) = placement_fields(ui, egui::Id::unique("relief_box"), b, zero, true, false) {
                rel.x = nb[0]; rel.y = nb[1];
                rel.scale = (nb[2] / (rel.nx as f64 * rel.res)).max(0.001);
            }
            if !is_picture && crate::widgets::card_notes(ui) { ui.weak(crate::widgets::localize(ui, &tr_f("The model is {h} mm tall at this size; the 3D relief operation cuts that deep unless you set another depth.", &[("h", &format!("{:.1}", rel.zmax * rel.scale))]))); }
            // a relief built from shapes keeps its recipe: edit it, and rebuild it when its shapes changed
            if let Some((_, _, stale)) = crate::reliefgen::recipe(ui.ctx(), edit_ver, d) {
                if rebuilding {
                    ui.weak(tr("Rebuilding the relief from its shapes…"));
                } else if let Some(why) = &stale {
                    crate::msg::line(ui, crate::app::Level::Warning, &format!("{} {}", tr("Out of date."), why));
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!rebuilding, egui::Button::new(tr("Edit…"))).on_disabled_hover_text(tr("The relief is being rebuilt")).tip(tr("Open the Relief from shapes window with the settings it was built with")).clicked() { *act = Some((Card::Relief, GroupAct::EditRelief)); }
                    if stale.is_some() {
                        if ui.add_enabled(!rebuilding, egui::Button::new(tr("Rebuild"))).on_disabled_hover_text(tr("The relief is being rebuilt")).tip(tr("Build the relief again from its shapes as they are now")).clicked() { *act = Some((Card::Relief, GroupAct::RebuildRelief)); }
                        if ui.add_enabled(!rebuilding, egui::Button::new(tr("Keep as is"))).on_disabled_hover_text(tr("The relief is being rebuilt")).tip(tr("Keep the relief as it was built: it counts as up to date with its shapes as they are now")).clicked() { *act = Some((Card::Relief, GroupAct::KeepRelief)); }
                    }
                });
            }
            if fit {
                let k = (sw / (rel.nx as f64 * rel.res)).min(sh / (rel.ny as f64 * rel.res));
                if rel.scale > k { rel.scale = k; }
                let (w, h) = rel.size();
                rel.x = sheet.x + (sw - w) / 2.0; rel.y = sheet.y + (sh - h) / 2.0;
            }
        });
        if d.relief.as_ref() != Some(rel) {
            out.push(Intent::Relief(rel.clone()));
        }
    }
}

pub(super) fn text_actions(ui: &mut Ui, lock_now: bool) -> Option<GroupAct> {
    let mut act = None;
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
        if ui
            .add_enabled(!lock_now, egui::Button::new(tr("Edit text")))
            .on_disabled_hover_text(tr("The text is locked: unlock it first"))
            .tip(tr(
                "Change the words, font, size or place (double-click the text does the same)",
            ))
            .clicked()
        {
            act = Some(GroupAct::EditText);
        }
        if ui
            .add_enabled(!lock_now, egui::Button::new(tr("To outlines")))
            .on_disabled_hover_text(tr("The text is locked: unlock it first"))
            .tip(tr(
                "The letters become ordinary shapes you can edit point by point",
            ))
            .clicked()
        {
            act = Some(GroupAct::ToOutlines);
        }
    });

    act
}
