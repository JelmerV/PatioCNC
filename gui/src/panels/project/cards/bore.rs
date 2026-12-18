//! The Bore card's own row: the steepest angle of the helix down.

use eframe::egui::Ui;
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::OpParams;
use patiocnc_core::opkind::Setting;

use super::super::{dflt, label_for, rec, tip_of};
use super::rows::card_section;
use crate::fields::row::Reset;

/// The helix angle in degrees, with the button back to the default (no override: `None`). Returns whether the value changed.
pub(super) fn angle_row(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let k = p.kind;
    rec(Setting::BoreAngle);
    let mut a = p.helix_a.unwrap_or(dflt(k, Setting::BoreAngle));
    let out = card_section("op_bore", id, lmin)
        .setting(
            k,
            Setting::BoreAngle,
            label_for(k, Setting::BoreAngle, "Helix angle"),
            &mut a,
        )
        .tip(tip_of(k, Setting::BoreAngle))
        .reset(Reset::Clear)
        .overridden(p.helix_a.is_some())
        .reset_tip(tr("Use the default helix angle"))
        .show(ui);
    match out.row(Setting::BoreAngle.name()) {
        Some(r) if r.reset => p.helix_a = None,
        Some(r) if r.changed => p.helix_a = Some(a),
        _ => {}
    }
    out.changed
}
