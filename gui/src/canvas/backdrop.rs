//! Moving, resizing and scaling the backdrop picture in the drawing.
use super::*;
use patiocnc_core::backdrop::Backdrop;
use patiocnc_core::i18n::tr;

/// The screen position of a corner: 0 lower-left, 1 lower-right, 2 upper-right, 3 upper-left.
pub(super) fn bd_corner(view: &View, bd: &Backdrop, k: usize) -> Pos2 {
    let (x, y) = (
        if k == 1 || k == 2 { bd.x + bd.w } else { bd.x },
        if k >= 2 { bd.y + bd.h() } else { bd.y },
    );
    view.w2s([x, y])
}

/// A press in empty space: starts moving or resizing an unlocked backdrop. True when it did.
pub(super) fn bd_press(app: &mut App, view: &View, w: [f64; 2], ps: Pos2, shift: bool) -> bool {
    let Some(bd) = app
        .doc
        .data()
        .backdrop
        .as_ref()
        .filter(|b| b.visible && !b.locked)
    else {
        return false;
    };
    if shift {
        return false;
    }
    if let Some(k) = (0..4).find(|&k| bd_corner(view, bd, k).distance(ps) <= 9.0) {
        let o = (k + 2) % 4;
        let (ax, ay) = (
            if o == 1 || o == 2 { bd.x + bd.w } else { bd.x },
            if o >= 2 { bd.y + bd.h() } else { bd.y },
        );
        app.canvas.drag = Drag::BackdropSize {
            anchor: [ax, ay],
            sx: if k == 1 || k == 2 { 1.0 } else { -1.0 },
            sy: if k >= 2 { 1.0 } else { -1.0 },
        };
        return true;
    }
    if w[0] >= bd.x && w[0] <= bd.x + bd.w && w[1] >= bd.y && w[1] <= bd.y + bd.h() {
        app.canvas.drag = Drag::Backdrop {
            start: w,
            orig: [bd.x, bd.y],
        };
        return true;
    }
    false
}

/// Resizing the backdrop by a corner: the opposite corner `anchor` stays, the aspect ratio is the picture's and the width at least
/// 1 mm. The dragged corner follows the snap (Alt or Ctrl: freely; Shift adds nothing, the size is always proportional). Returns the
/// new x, y and width and the snap point the dragged corner really ends on: one that the fixed aspect moves it away from is not used,
/// the grid is used instead.
pub(super) fn backdrop_resize(
    app: &App,
    anchor: [f64; 2],
    sx: f64,
    sy: f64,
    aspect: f64,
    cur: [f64; 2],
    keys: super::snap::Keys,
) -> (f64, f64, f64, Option<crate::osnap::Hit>) {
    let size = |t: [f64; 2]| {
        let w = ((t[0] - anchor[0]) * sx)
            .max((t[1] - anchor[1]) * sy / aspect)
            .max(1.0);
        let (x, y) = (
            if sx > 0.0 { anchor[0] } else { anchor[0] - w },
            if sy > 0.0 {
                anchor[1]
            } else {
                anchor[1] - w * aspect
            },
        );
        // the dragged corner, opposite the anchor
        (
            x,
            y,
            w,
            [
                if sx > 0.0 { x + w } else { x },
                if sy > 0.0 { y + w * aspect } else { y },
            ],
        )
    };
    let r = super::snap::resolve_point(app, cur, keys.free());
    let (x, y, w, corner) = size(r.p);
    match r.hit {
        Some(h) if !super::snap::same_point(corner, h.p) => {
            let (x, y, w, _) = size(app.grid_snap(cur));
            (x, y, w, None)
        }
        hit => (x, y, w, hit),
    }
}

/// After two points are measured: ask the real distance between them and scale the backdrop to it (the first point stays put).
pub fn scale_dialog(ctx: &egui::Context, app: &mut App) {
    let Some(real) = app.canvas.bd_scale else {
        return;
    };
    if app.doc.data().backdrop.is_none() {
        app.canvas.bd_scale = None;
        return;
    }
    if app.canvas.mode != Mode::Measure {
        app.canvas.bd_scale = None;
        return;
    }
    if app.canvas.measure.len() < 2 {
        return;
    }
    let (a, b) = (app.canvas.measure[0], app.canvas.measure[1]);
    let dist = (b[0] - a[0]).hypot(b[1] - a[1]);
    if dist < 1e-6 {
        app.canvas.measure.clear();
        return;
    }
    let mut real = if real <= 0.0 { dist } else { real };
    let (mut apply, mut cancel) = (false, false);
    let dw = crate::csd::dialog_w(360.0);
    egui::Window::new("Backdrop scale")
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .movable(false)
        .resizable(false)
        .current_pos(crate::csd::spot(
            ctx,
            "Backdrop scale",
            egui::pos2(520.0, 200.0),
        ))
        .show(
            ctx,
            crate::csd::trapped(|ui| {
                ui.set_width(dw);
                if crate::csd::dialog_header(ui, tr("Backdrop scale"), true) {
                    cancel = true;
                }
                ui.horizontal(|ui| {
                    ui.label(tr("The two points are this far apart now:"));
                    ui.strong(crate::widgets::fmt_len(ui, dist));
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(tr("Their real distance:"));
                    crate::widgets::len(ui, [80.0, 24.0], &mut real, 0.01, 100000.0, 0.5, 2, "");
                    ui.weak(crate::widgets::len_unit(ui));
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(real > 0.0, egui::Button::new(tr("Apply")))
                        .on_disabled_hover_text(tr(
                            "Type the real distance between the two points first",
                        ))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            }),
        );
    app.canvas.bd_scale = Some(real);
    if apply {
        let f = real / dist;
        let r = patiocnc_core::commands::edit_backdrop(
            &mut app.doc,
            Some(tr("Scale backdrop")),
            false,
            |bd| {
                bd.x = a[0] + (bd.x - a[0]) * f;
                bd.y = a[1] + (bd.y - a[1]) * f;
                bd.w *= f;
            },
        );
        app.command(r);
    }
    if apply || cancel {
        app.canvas.bd_scale = None;
        app.canvas.measure.clear();
        app.canvas.mode = Mode::Select;
    }
}
