//! The Stock and Clamps cards of the project panel.
use super::*;
use crate::widgets::Tip;
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::model::ProjectData;

/// The Stock card. Returns the width it was laid out in and the width of its frame, which the Clamps card matches. What the
/// person changed is asked for in `out` as the stock's new value.
pub(super) fn stock_card(ui: &mut Ui, d: &ProjectData, out: &mut Vec<Intent>) -> (f32, f32) {
    // ---- stock -------------------------------------------------------------------
    ui.separator();
    let stock_w = ui.available_width();
    if !crate::widgets::sidebar_header(ui, "stock", tr("Stock")) {
        return (stock_w, stock_w - 12.0);
    }
    let sp = ui.spacing().item_spacing.x;
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text_w = |ui: &Ui, s: &str| {
        ui.fonts_mut(|f| {
            f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
    };
    let stock_w = ui.available_width();
    let _ = (&text_w, sp);
    let mut stock = d.stock.clone();
    let stock_frame = egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_max_width(stock_w - 34.0);
            let l1 = tw(ui, tr("Thickness")).max(tw(ui, tr("XY zero"))).max(tw(ui, tr("Appearance"))).max(tw(ui, tr("Material")));
            let l3 = tw(ui, tr("Height")).max(tw(ui, tr("Z zero")));
            // where the Z block starts when it is not pushed right (kept from the last frame), so the Height label can be widened to line up with it
            let nat_id = egui::Id::unique("stock_z_nat");
            let nat: f32 = ui.data(|x| x.get_temp(nat_id)).unwrap_or(0.0);
            let left0 = ui.min_rect().left();
            // the number boxes shrink when the labels are long, so the row never passes the card
            let unit_w = tw(ui, crate::widgets::len_unit(ui));
            let fw = ((stock_w - 34.0 - l1 - l3 - 2.0 * unit_w - 5.0 * 8.0 + 8.0) / 2.0)
                .max(36.0);
            // the length fields are a little wider in inches (`len`): this width is already what the row can take
            // room left over when the fields are at their largest: it goes before the Height column, so the card stays as wide as the others
            let spare = (stock_w - 34.0 - l1 - l3 - 2.0 * (fw + unit_w) - 5.0 * 8.0 + 8.0).max(0.0);
            // a field is never narrower than its value needs (the numbers are never shrunk): all four as wide as the widest
            let need = |v: f64, lo: f64, hi: f64| crate::fields::number::need_width(ui, crate::fields::number::len_kind(lo, hi), v);
            let fit = fw;
            let fw = fw.max(need(stock.w, 1.0, 10000.0)).max(need(stock.h, 1.0, 10000.0)).max(need(stock.t, 0.1, 1000.0)).max(need(stock.zh, 0.0, 1000.0));
            // when they no longer fit two to a row, Height gets a row of its own
            let wrap = fw > fit + 0.5;
            let mut col4_x = 0.0_f32;
            // two rows of fixed cells (no Grid, whose columns follow what was drawn last frame: its unit column would stay as wide as
            // "mm" for a frame after the units change to inches, and the wider fields would push the panel out)
            let h = ui.spacing().interact_size.y;
            let unit_cell = |ui: &mut Ui| { ui.allocate_ui_with_layout(egui::vec2(unit_w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.weak(crate::widgets::len_unit(ui)); }); };
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
                let mut height = |ui: &mut Ui, lh: f32| { rlabel(ui, lh, tr("Height")); crate::fields::number::length(ui, fw, &mut stock.h, 1.0, 10000.0); unit_cell(ui); };
                ui.horizontal(|ui| {
                    rlabel(ui, l1, tr("Width"));
                    crate::fields::number::length(ui, fw, &mut stock.w, 1.0, 10000.0); unit_cell(ui);
                    if !wrap {
                        ui.add_space(spare);
                        col4_x = ui.next_widget_position().x;
                        height(ui, l3 + (nat - (col4_x - left0)).max(0.0));
                    }
                });
                if wrap {
                    ui.horizontal(|ui| height(ui, l1));
                }
                ui.horizontal(|ui| {
                    rlabel(ui, l1, tr("Thickness"));
                    crate::fields::number::length(ui, fw, &mut stock.t, 0.1, 1000.0); unit_cell(ui);
                });
            });
            ui.add_space(12.0);
            ui.horizontal_top(|ui| {
                rlabel(ui, l1, tr("XY zero"));
                xy_picker(ui, &mut stock.zr);
                // the Z block lines up with the Height / Safe Z column above
                let gap = col4_x - ui.next_widget_position().x - 3.0 * ui.spacing().item_spacing.x;
                ui.add_space(gap.max(6.0));
                // the natural start of the Z block (relative to the card), for the next frame
                let here = ui.next_widget_position().x - left0 + ui.spacing().item_spacing.x;
                let want = if gap >= 6.0 { 0.0 } else { here };
                if (want - nat).abs() > 0.5 { ui.data_mut(|x| x.insert_temp(nat_id, want)); ui.ctx().request_repaint(); }
                egui::Grid::new("stock_z").num_columns(2).spacing([8.0, 10.0]).show(ui, |ui| {
                    let lz = l3;
                    rlabel(ui, lz, tr("Z zero"));
                    let zm_w = (crate::widgets::combo_fit(ui, &ZMODES.iter().map(|(_, l)| *l).collect::<Vec<_>>())).min((stock_w - 34.0 - (ui.next_widget_position().x - ui.min_rect().left()) - l3 - 24.0).max(60.0) - 10.0);
                    crate::fields::combo(ui, "zm", zm_w, &mut stock.zm, ZMODES).tip(tr("Where Z0 is measured from"));
                    ui.end_row();
                    if stock.z_zero() == patiocnc_core::modes::ZZero::Height {
                        rlabel(ui, lz, "Z0");
                        ui.horizontal(|ui| {
                            crate::fields::number::length(ui, fw, &mut stock.zh, 0.0, 1000.0);
                            ui.weak(crate::widgets::len_unit(ui));
                        });
                        ui.end_row();
                    }
                });
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                rlabel(ui, l1, tr("Appearance"));
                if !MATERIALS.iter().any(|(k, _)| *k == stock.mat) { stock.mat = "wood".into(); }
                // as wide as the longest name, so the box does not change size with the choice
                let mat_w = (crate::widgets::combo_fit(ui, &MATERIALS.iter().map(|(_, l)| *l).collect::<Vec<_>>())).min(ui.available_width() - 14.0);
                crate::fields::combo(ui, "stock_mat", mat_w, &mut stock.mat, MATERIALS).tip(tr("How the stock looks in the drawing and the 3D preview"));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                rlabel(ui, l1, tr("Material"));
                let mut opts: Vec<(&str, &str)> = vec![("", tr("Not set"))];
                opts.extend(patiocnc_core::feeds::MATERIALS.iter().map(|m| (m.id, m.label)));
                if !opts.iter().any(|(k, _)| *k == stock.cut) { stock.cut.clear(); }
                let w = (crate::widgets::combo_fit(ui, &opts.iter().map(|(_, l)| *l).collect::<Vec<_>>())).min(ui.available_width() - 14.0);
                let c = crate::fields::combo(ui, "stock_cut", w, &mut stock.cut, &opts).tip(tr("What you are cutting. An operation's Suggest button uses it to fill in spindle speed, feeds, stepover and depth per pass. The stock's look changes to match; change Appearance afterwards if you like")).changed();
                // choosing a material gives the stock the matching look
                if c { if let Some(m) = patiocnc_core::feeds::material(&stock.cut) { stock.mat = m.look.into(); } }
            });
        });

    if stock != d.stock {
        out.push(Intent::Stock(stock));
    }
    (stock_w, stock_frame.response.rect.width())
}

/// The Clamps card: keep-out zones on the table. `stock_w` and `frame_w` come from `stock_card`, so both cards line up.
/// What the person changed is asked for in `out` as the new clamp list.
pub(super) fn clamps_card(
    ui: &mut Ui,
    d: &ProjectData,
    show_clamps: &mut bool,
    stock_w: f32,
    frame_w: f32,
    out: &mut Vec<Intent>,
) {
    let mut clamps = d.clamps.clone();
    // ---- clamps ------------------------------------------------------------------
    ui.add_space(6.0);
    let mut open = true;
    ui.horizontal(|ui| {
            // the small text sits on the heading's baseline instead of floating at its middle
            let hg = ui.fonts_mut(|f| f.row_height(&egui::TextStyle::Heading.resolve(ui.style())));
            open = crate::widgets::sidebar_header(ui, "clamps", tr("Clamps"));
            let g = ui.painter().layout_no_wrap(tr("keep-out zones").to_string(), egui::TextStyle::Body.resolve(ui.style()), ui.visuals().weak_text_color());
            let (r, resp) = ui.allocate_exact_size(egui::vec2(g.size().x, hg), egui::Sense::hover());
            ui.painter().galley(egui::pos2(r.min.x, r.max.y - g.size().y), g, ui.visuals().weak_text_color());
            resp.tip(tr("Rectangles on the table that the tool must not touch. X and Y are measured from the stock's lower-left corner; Width is the size along X, Length along Y, and Rise is how far the clamp stands above the stock top. The toolpath warnings check them"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let tip = if *show_clamps { tr("Clamps are drawn in the drawing and the 3D preview. Click to hide them (the toolpath warnings still check them)") } else { tr("Clamps are hidden in the drawing and the 3D preview. Click to show them") };
                if small_icon_button(ui, if *show_clamps { Icon::Eye } else { Icon::EyeOff }, true, tip).clicked() { *show_clamps = !*show_clamps; }
            });
        });
    if !open {
        return;
    }
    let clamp_inner_w = frame_w - 22.0;
    egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_max_width(stock_w - 34.0);
            ui.set_min_width(clamp_inner_w);
            let mut del = None;
            if clamps.is_empty() && crate::widgets::card_notes(ui) { crate::theme::components::empty_state(ui, tr("None. Add one for each clamp or screw on the table.")); }
            let n_clamps = clamps.len();
            let (lc1, lc2) = (tw(ui, tr("Width")).max(tw(ui, tr("Rise"))).max(tw(ui, "X")), tw(ui, tr("Length")).max(tw(ui, "Y")));
            let (sp, uw, h) = (8.0_f32, tw(ui, crate::widgets::len_unit(ui)), ui.spacing().interact_size.y);
            let fw = ((stock_w - 34.0 - lc1 - lc2 - 2.0 * uw - 5.0 * sp) / 2.0).max(30.0);
            // a field is never narrower than its value needs (the numbers are never shrunk)
            let need = |v: f64, lo: f64, hi: f64| crate::fields::number::need_width(ui, crate::fields::number::len_kind(lo, hi), v);
            let fit = fw;
            let fw = clamps.iter().fold(fw, |w, c| w.max(need(c.x, -10000.0, 10000.0)).max(need(c.y, -10000.0, 10000.0)).max(need(c.w, 0.1, 10000.0)).max(need(c.h, 0.1, 10000.0)).max(need(c.height, 0.1, 10000.0)));
            // which clamps are folded away (a view setting: kept for the session, not in the project)
            let (inch, frac) = (crate::widgets::inches(ui), crate::widgets::fractions(ui));
            let lnum = |mm: f64| if inch { crate::widgets::fmt_inch(mm / 25.4, crate::widgets::inch_decimals(1), frac) } else { fnum(mm) };
            let fold_key = egui::Id::unique("clamp_folded");
            let mut folded: Vec<bool> = ui.data(|x| x.get_temp(fold_key)).unwrap_or_default();
            folded.resize(n_clamps, false);
            for (i, c) in clamps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if small_icon_button(ui, if folded[i] { Icon::ChevR } else { Icon::ChevD }, true, if folded[i] { tr("Show this clamp's settings") } else { tr("Hide this clamp's settings") }).clicked() { folded[i] = !folded[i]; }
                    ui.label(egui::RichText::new(tr_f("Clamp {n}", &[("n", &(i + 1))])).strong());
                    if folded[i] { ui.weak(tr_f("X {x} · Y {y} · {w} × {h} · rise {rise}", &[("x", &lnum(c.x)), ("y", &lnum(c.y)), ("w", &lnum(c.w)), ("h", &lnum(c.h)), ("rise", &lnum(c.height))])); }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_icon_button(ui, Icon::Trash, true, tr("Remove this clamp")).clicked() { del = Some(i); }
                    });
                });
                if !folded[i] {
                // rows with fixed column widths (a Grid takes its columns from the last frame and can push the panel wider): the number
                // boxes shrink when the labels are long
                ui.spacing_mut().item_spacing = egui::vec2(sp, 8.0);
                let unit_cell = |ui: &mut Ui| { ui.allocate_ui_with_layout(egui::vec2(uw, h), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.weak(crate::widgets::len_unit(ui)); }); };
                // two fields to a row while they fit, else one
                let wrap = fw > fit + 0.5;
                let lw = if wrap { lc1.max(lc2) } else { 0.0 };
                let field = |ui: &mut Ui, lc: f32, label: &str, v: &mut f64, lo: f64| { rlabel(ui, lc.max(lw), label); crate::fields::number::length(ui, fw, v, lo, 10000.0); unit_cell(ui); };
                for (a, b) in [((lc1, "X", &mut c.x, -10000.0), (lc2, "Y", &mut c.y, -10000.0)), ((lc1, tr("Width"), &mut c.w, 0.1), (lc2, tr("Length"), &mut c.h, 0.1))] {
                    if wrap {
                        ui.horizontal(|ui| field(ui, a.0, a.1, a.2, a.3));
                        ui.horizontal(|ui| field(ui, b.0, b.1, b.2, b.3));
                    } else {
                        ui.horizontal(|ui| { field(ui, a.0, a.1, a.2, a.3); field(ui, b.0, b.1, b.2, b.3); });
                    }
                }
                ui.horizontal(|ui| {
                    field(ui, lc1, tr("Rise"), &mut c.height, 0.1);
                });
                }
                if i + 1 < n_clamps { ui.add_space(4.0); ui.separator(); ui.add_space(4.0); }
            }
            if let Some(i) = del { if i < folded.len() { folded.remove(i); } }
            ui.data_mut(|x| x.insert_temp(fold_key, folded));
            ui.add_space(if n_clamps > 0 { 8.0 } else { 4.0 });
            if let Some(i) = del { clamps.remove(i); }
            ui.horizontal(|ui| {
                if icon_text_button(ui, Icon::Add, tr("Add clamp"), tr("A clamp on the left edge, 20 mm tall; edit X, Y, width (X size), length (Y size) and rise (how far it stands above the stock top), in the shown unit"), None).clicked() {
                    clamps.push(patiocnc_core::model::Clamp { x: -30.0, y: d.stock.h / 2.0 - 15.0, w: 30.0, h: 30.0, height: 20.0 });
                }
            });
        });
    if clamps != d.clamps {
        out.push(Intent::Clamps(clamps));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_material_has_a_look_in_the_appearance_list_and_the_list_has_no_repeats() {
        for m in patiocnc_core::feeds::MATERIALS.iter() {
            assert!(
                MATERIALS.iter().any(|(k, _)| *k == m.look),
                "{} has look {:?}",
                m.id,
                m.look
            );
        }
        for (i, (k, _)) in MATERIALS.iter().enumerate() {
            assert!(
                MATERIALS.iter().skip(i + 1).all(|(o, _)| o != k),
                "{k} twice"
            );
        }
        // each look has colours of its own in both themes (an unknown name would read as light wood)
        for dark in [false, true] {
            let th = crate::theme::Theme {
                dark,
                desktop_accent: eframe::egui::Color32::BLUE,
                size: 14.0,
                colours: crate::theme::Colours::Brand,
            };
            let wood = th.material("wood").top;
            for (k, _) in MATERIALS.iter().filter(|(k, _)| *k != "wood") {
                assert_ne!(
                    th.material(k).top,
                    wood,
                    "{k} looks like light wood (dark: {dark})"
                );
            }
        }
    }
}
