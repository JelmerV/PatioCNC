//! X, Y, width, and height placement fields shared by imported drawings, backdrops, and 3D models.

use crate::fields::{number::len_kind as len, row::Section};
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
    let blocked = locked.then(|| tr("The selection is locked: unlock it in the object list, its layer or its imported drawing"));
    let mut fields = Section::new(key)
        .number("placed_x", "X", len(-100000., 100000.), &mut x)
        .off(blocked)
        .number("placed_y", "Y", len(-100000., 100000.), &mut y)
        .beside()
        .off(blocked)
        .number("placed_w", tr("Width"), len(0.1, 100000.), &mut w)
        .off(blocked)
        .number("placed_h", tr("Height"), len(0.1, 100000.), &mut hh)
        .beside()
        .off(blocked);
    if !aspect_fixed {
        fields = fields
            .check("placed_ratio", tr("Keep proportions"), &mut keep)
            .off(blocked);
    }
    let changes = fields.show(ui);
    if changes.changed("placed_ratio") {
        ui.data_mut(|d| d.insert_temp(keep_id, keep));
    }
    if changes.changed("placed_w") && keep && b[2] - b[0] > 1e-9 {
        hh = w * (b[3] - b[1]) / (b[2] - b[0]);
    }
    if changes.changed("placed_h") && keep && b[3] - b[1] > 1e-9 {
        w = hh * (b[2] - b[0]) / (b[3] - b[1]);
    }
    if !locked
        && ["placed_x", "placed_y", "placed_w", "placed_h"]
            .iter()
            .any(|key| changes.changed(*key))
    {
        Some([x + zero.0, y + zero.1, w, hh])
    } else {
        None
    }
}
