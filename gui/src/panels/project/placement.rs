//! X, Y, width, and height placement fields shared by imported drawings, backdrops, and 3D models.

use crate::panels::tw;
use crate::toolmgr::rlabel;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;

/// X, Y, width and height of an imported thing. Returns the new (x, y, width, height) when a field was edited.
/// `zero` is the XY zero of the stock: X and Y are shown (and typed) relative to it, like the rulers.
pub(super) fn placement_fields(
    ui: &mut Ui,
    key: egui::Id,
    b: [f64; 4],
    zero: (f64, f64),
    aspect_fixed: bool,
    locked: bool,
) -> Option<[f64; 4]> {
    let (mut x, mut y, mut w, mut hh) = (b[0] - zero.0, b[1] - zero.1, b[2] - b[0], b[3] - b[1]);
    let keep_id = key.with("keep");
    let mut keep = aspect_fixed || ui.data(|d| d.get_temp::<bool>(keep_id)).unwrap_or(true);
    let (mut moved, mut sized) = (false, false);
    let lw = tw(ui, tr("Width")).max(tw(ui, tr("Height"))) + 8.0;
    // two rows with fixed column widths (no Grid, whose columns follow what was drawn last frame): the number boxes shrink when the
    // labels are long (Italian), so the card never pushes the panel wider
    let sp = 6.0_f32;
    let uw = tw(ui, crate::widgets::len_unit(ui)).max(10.0);
    let room = ui.available_width() - 1.0; // what the card has, with or without the panel's scroll bar
    let fw = ((room - 2.0 * (lw + uw) - 5.0 * sp) / 2.0).max(30.0);
    // a field is never narrower than its value needs (the numbers are never shrunk): all four as wide as the widest
    let need = |v: f64, lo: f64| {
        crate::fields::number::need_width(ui, crate::fields::number::len_kind(lo, 100000.0), v)
    };
    let fit = fw;
    let fw = fw
        .max(need(x, -100000.0))
        .max(need(y, -100000.0))
        .max(need(w, 0.1))
        .max(need(hh, 0.1));
    // two fields to a row while they fit, else one
    let wrap = fw > fit + 0.5;
    let fw_shown = fw;
    let unit = crate::widgets::len_unit(ui);
    // room left over when the labels are short (English): it goes between the two pairs so the second pair sits where it does in Italian
    let extra = (room - 2.0 * (lw + uw + fw_shown) - 5.0 * sp).max(0.0);
    let h = ui.spacing().interact_size.y;
    crate::widgets::why_ui(ui.add_enabled_ui(!locked, |ui| {
        let unit_cell = |ui: &mut Ui| { ui.allocate_ui_with_layout(egui::vec2(uw, h), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.weak(unit); }); };
        ui.spacing_mut().item_spacing = egui::vec2(sp, 6.0);
        let row = |ui: &mut Ui, first: &mut dyn FnMut(&mut Ui), second: &mut dyn FnMut(&mut Ui)| {
            if wrap {
                ui.horizontal(|ui| first(ui));
                ui.horizontal(|ui| second(ui));
            } else {
                ui.horizontal(|ui| { first(ui); ui.add_space(extra); second(ui); });
            }
        };
        let (mut mx, mut my) = (false, false);
        row(ui, &mut |ui| { rlabel(ui, lw, "X"); mx = crate::fields::number::length(ui, fw, &mut x, -100000.0, 100000.0); unit_cell(ui); },
            &mut |ui| { rlabel(ui, lw, "Y"); my = crate::fields::number::length(ui, fw, &mut y, -100000.0, 100000.0); unit_cell(ui); });
        moved = mx || my;
        let (mut wn, mut hn) = (w, hh);
        let (mut ws, mut hs) = (false, false);
        row(ui, &mut |ui| { rlabel(ui, lw, tr("Width")); ws |= crate::fields::number::length(ui, fw, &mut wn, 0.1, 100000.0); unit_cell(ui); },
            &mut |ui| { rlabel(ui, lw, tr("Height")); hs |= crate::fields::number::length(ui, fw, &mut hn, 0.1, 100000.0); unit_cell(ui); });
        if ws { sized = true; w = wn; if keep && b[2] - b[0] > 1e-9 { hh = w * (b[3] - b[1]) / (b[2] - b[0]); } }
        if hs { sized = true; hh = hn; if keep && b[3] - b[1] > 1e-9 { w = hh * (b[2] - b[0]) / (b[3] - b[1]); } }
    }), locked.then(|| tr("The selection is locked: unlock it in the object list, its layer or its imported drawing")));
    if !aspect_fixed {
        ui.add_space(6.0);
        if crate::widgets::check_if(ui, !locked, &mut keep, tr("Keep proportions"), tr("The selection is locked: unlock it in the object list, its layer or its imported drawing")).changed() { ui.data_mut(|d| d.insert_temp(keep_id, keep)); }
    }
    if moved || sized {
        Some([x + zero.0, y + zero.1, w, hh])
    } else {
        None
    }
}
