//! The Bore card's own row: the steepest angle of the helix down.

use eframe::egui::Ui;
use patiocnc_core::i18n::tr;
use patiocnc_core::model::OpParams;
use patiocnc_core::opkind::{self, Setting};

use super::super::{dflt, label_for, rec, reset_button, tip_of};
use crate::toolmgr::rlabel;
use crate::widgets::Tip;

/// The helix angle in degrees, with the button back to the default. Returns whether the value changed.
pub(super) fn angle_row(ui: &mut Ui, p: &mut OpParams, l1: f32, sp: f32) -> bool {
    let k = p.kind;
    let mut changed = false;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sp;
        let tip = tip_of(k, Setting::BoreAngle);
        rlabel(ui, l1, label_for(k, Setting::BoreAngle, "Helix angle")).tip(tip);
        rec(Setting::BoreAngle);
        let mut a = p.helix_a.unwrap_or(dflt(k, Setting::BoreAngle));
        let (lo, hi) = opkind::range(k, Setting::BoreAngle);
        if crate::widgets::num_kind(
            ui,
            [46.0, ui.spacing().interact_size.y],
            &mut a,
            lo,
            hi,
            0.5,
            2,
            "",
            crate::widgets::NumberKind::Angle,
        )
        .tip(tip)
        .changed()
        {
            p.helix_a = Some(a);
            changed = true;
        }
        ui.weak("°");
        if p.helix_a.is_some() && reset_button(ui, tr("Use the default helix angle")) {
            p.helix_a = None;
            changed = true;
        }
    });
    changed
}
