//! The Stock and Clamps cards of the project panel.
use super::*;
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::model::ProjectData;
use patiocnc_core::sheets::{self, SheetView};

use crate::fields::{combo, combo_width, number::len_kind as len, row::Section};

/// The inspector uses the same measured rows as operation settings. A long label
/// may put a control below it, but never pushes its value out of the panel.
/// `on`: the sheet it is about.
pub(super) fn stock_card(ui: &mut Ui, d: &ProjectData, on: &SheetView, out: &mut Vec<Intent>) {
    ui.separator();
    if !crate::widgets::sidebar_header(ui, "stock", tr("Stock")) {
        return;
    }
    let mut materials = vec![("", tr("Not set"))];
    materials.extend(
        patiocnc_core::feeds::MATERIALS
            .iter()
            .map(|m| (m.id, m.label)),
    );
    // A value the combos do not know (a newer or hand-edited file) shows as the default. That is written only
    // together with a change the person makes, never just by drawing the card.
    let mut shown = on.stock.clone();
    if !MATERIALS.iter().any(|(k, _)| *k == shown.mat) {
        shown.mat = "wood".into();
    }
    if !materials.iter().any(|(k, _)| *k == shown.cut) {
        shown.cut.clear();
    }
    let mut stock = shown.clone();
    let height = stock.z_zero() == patiocnc_core::modes::ZZero::Height;
    crate::fields::row::focus::begin(ui.ctx(), stock_form());
    let several = sheets::several(d);
    let (mut name, id) = (stock.name.clone(), on.id);
    let k = sheets::index_of(d, id).unwrap_or(0);
    let mut rows = Section::new("stock_setup");
    if several {
        let (hint, name) = (tr_f("Sheet {n}", &[("n", &(k + 1))]), &mut name);
        rows = rows
            .custom("sheet_name", tr("Name"), 150., move |ui, w| {
                let field = egui::TextEdit::singleline(&mut *name)
                    .id_salt(("sheet_name", id))
                    .hint_text(hint)
                    .desired_width(w - ui.spacing().button_padding.x * 2.);
                let r = crate::theme::components::field(ui, field);
                // from the keyboard, what is typed replaces the name
                if r.gained_focus() && !ui.input(|i| i.pointer.any_down()) {
                    crate::widgets::select_all(ui.ctx(), r.id, name.chars().count());
                }
                r
            })
            .tip(tr(
                "The sheet's name in the lists and in the names of its files",
            ));
    }
    let mut rows = rows
        .number("w", tr("Width"), len(1., 10000.), &mut stock.w)
        .off(size_why(d))
        .number("h", tr("Height"), len(1., 10000.), &mut stock.h)
        .off(size_why(d))
        .beside()
        .number("t", tr("Thickness"), len(0.1, 1000.), &mut stock.t)
        .custom("xy", tr("XY zero"), 76., |ui, _| {
            let mut r = ui.scope(|ui| xy_picker(ui, &mut stock.zr));
            if r.inner {
                r.response.mark_changed();
            }
            r.response
        })
        .custom("zm", tr("Z zero"), combo_width(ui, ZMODES), |ui, w| {
            combo(ui, "stock_z", w, &mut stock.zm, ZMODES)
        })
        .narrows()
        .tip(tr("Where Z0 is measured from"));
    if height {
        rows = rows.number("zh", "Z0", len(0., 1000.), &mut stock.zh);
    }
    let result=rows
        .custom("cut",tr("Material"),combo_width(ui,&materials),|ui,w|combo(ui,"stock_cut",w,&mut stock.cut,&materials))
        .narrows()
        .tip(tr("What you are cutting. An operation's Suggest button uses it to fill in spindle speed, feeds, stepover and depth per pass. The stock's look changes to match; change Appearance afterwards if you like"))
        .custom("look",tr("Appearance"),combo_width(ui,MATERIALS),|ui,w|combo(ui,"stock_mat",w,&mut stock.mat,MATERIALS))
        .narrows()
        .tip(tr("How the stock looks in the drawing and the 3D preview"))
        .show(ui);
    if result.changed("cut") {
        if let Some(material) = patiocnc_core::feeds::material(&stock.cut) {
            stock.mat = material.look.to_owned();
        }
    }
    crate::fields::row::focus::finish(ui);
    stock.name = name;
    if stock != shown {
        out.push(match on.id.is_none() {
            true => Intent::Stock(stock),
            false => Intent::Sheet(on.id, stock),
        });
    }
}

/// Why no sheet can get another size now.
pub(super) fn size_why(d: &ProjectData) -> Option<&'static str> {
    sheets::keep_size(d).then(|| tr("Finish editing the group first"))
}

/// The stock card, for [`crate::fields::row::focus`].
fn stock_form() -> egui::Id {
    egui::Id::unique("stock_form")
}

/// Has the job setup take the keyboard to the name of the active sheet once it is drawn.
pub fn name_sheet(ctx: &egui::Context) {
    let row = egui::Id::unique("sheet_name");
    crate::fields::row::focus::want(ctx, stock_form(), vec![row]);
}

fn folded_key() -> egui::Id {
    egui::Id::unique("clamp_folded")
}

/// Has the job setup show clamp `i`: it is unfolded and scrolled to, and its first number takes the keyboard focus once it is drawn.
pub fn show_clamp(ctx: &egui::Context, i: usize) {
    crate::widgets::unfold_section(ctx, "clamps");
    ctx.data_mut(|d| {
        if let Some(folded) = d
            .get_temp_mut_or_default::<Vec<bool>>(folded_key())
            .get_mut(i)
        {
            *folded = false;
        }
    });
    crate::fields::row::focus::want(ctx, form(), vec![egui::Id::unique(("clamp", i))]);
}

/// The clamps card, for [`crate::fields::row::focus`].
fn form() -> egui::Id {
    egui::Id::unique("clamps_form")
}

/// The clamp list is edited as one intent. The visibility toggle affects the view only.
pub(super) fn clamps_card(
    ui: &mut Ui,
    d: &ProjectData,
    on: &SheetView,
    show_clamps: &mut bool,
    out: &mut Vec<Intent>,
) {
    let mut clamps = on.clamps.to_vec();
    // ---- clamps ------------------------------------------------------------------
    ui.add_space(6.0);
    let mut open = true;
    ui.horizontal(|ui| {
            open = crate::widgets::sidebar_header(ui, "clamps", tr("Clamps"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let tip = if *show_clamps { tr("Clamps are drawn in the drawing and the 3D preview. Click to hide them (the toolpath warnings still check them)") } else { tr("Clamps are hidden in the drawing and the 3D preview. Click to show them") };
                if small_icon_button(ui, if *show_clamps { Icon::Eye } else { Icon::EyeOff }, true, tip).clicked() { *show_clamps = !*show_clamps; }
            });
        });
    if !open {
        return;
    }
    crate::fields::row::focus::begin(ui.ctx(), form());
    if sheets::several(d) {
        if !on.id.is_none() {
            let was = sheets::has_own_clamps(d, sheets::index_of(d, on.id));
            let mut own = was;
            Section::new("clamps_of")
                .check("own", tr("Clamps of its own"), &mut own)
                .tip(tr("Off: the sheet has the clamps of the first sheet, at the same places from its corner. A change here is then for all sheets that share them"))
                .show(ui);
            if own != was {
                out.push(Intent::OwnClamps(on.id, own));
            }
        } else {
            ui.weak(tr("The same on every sheet without clamps of its own"));
        }
    }
    ui.scope(|ui| {
            let mut del = None;
            if clamps.is_empty() && crate::widgets::card_notes(ui) { crate::theme::components::empty_state(ui, tr("None. Add one for each clamp or screw on the table.")); }
            let n_clamps = clamps.len();
            // which clamps are folded away (a view setting: kept for the session, not in the project)
            let (inch, frac) = (crate::widgets::inches(ui), crate::widgets::fractions(ui));
            let lnum = |mm: f64| if inch { crate::widgets::fmt_inch(mm / 25.4, crate::widgets::inch_decimals(1), frac) } else { fnum(mm) };
            let mut folded: Vec<bool> = ui.data(|x| x.get_temp(folded_key())).unwrap_or_default();
            folded.resize(n_clamps, false);
            for (i, c) in clamps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if small_icon_button(ui, if folded[i] { Icon::ChevR } else { Icon::ChevD }, true, if folded[i] { tr("Show this clamp's settings") } else { tr("Hide this clamp's settings") }).clicked() { folded[i] = !folded[i]; }
                    ui.label(egui::RichText::new(tr_f("Clamp {n}", &[("n", &(i + 1))])).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_icon_button(ui, Icon::Trash, true, tr("Delete this clamp")).clicked() { del = Some(i); }
                    });
                });
                    if folded[i] { ui.weak(tr_f("X {x} · Y {y} · {w} × {h} · rise {rise}", &[("x", &lnum(c.x)), ("y", &lnum(c.y)), ("w", &lnum(c.w)), ("h", &lnum(c.h)), ("rise", &lnum(c.height))])); }
                if !folded[i] {
                    Section::new(("clamp", i))
                        .number(("clamp",i),"X",len(-10000.,10000.),&mut c.x)
                        .number("y","Y",len(-10000.,10000.),&mut c.y).beside()
                        .number("w",tr("Width"),len(0.1,10000.),&mut c.w)
                        .number("h",tr("Length"),len(0.1,10000.),&mut c.h).beside()
                        .number("height",tr("Rise"),len(0.1,10000.),&mut c.height)
                        .tip(tr("Rectangles on the table that the tool must not touch. X and Y are measured from the stock's lower-left corner; Width is the size along X, Length along Y, and Rise is how far the clamp stands above the stock top. The toolpath warnings check them"))
                        .show(ui);
                }
                if i + 1 < n_clamps { ui.add_space(4.0); ui.separator(); ui.add_space(4.0); }
            }
            if let Some(i) = del { if i < folded.len() { folded.remove(i); } }
            ui.data_mut(|x| x.insert_temp(folded_key(), folded));
            ui.add_space(if n_clamps > 0 { 8.0 } else { 4.0 });
            if let Some(i) = del { clamps.remove(i); }
            ui.horizontal(|ui| {
                if icon_text_button(ui, Icon::Add, tr("Add clamp"), tr("A clamp on the left edge, 20 mm tall; edit X, Y, width (X size), length (Y size) and rise (how far it stands above the stock top), in the shown unit"), None).clicked() {
                    clamps.push(patiocnc_core::model::Clamp { x: -30.0, y: on.stock.h / 2.0 - 15.0, w: 30.0, h: 30.0, height: 20.0 });
                }
            });
        });
    crate::fields::row::focus::finish(ui);
    if clamps != on.clamps {
        out.push(Intent::Clamps(on.id, clamps));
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

    fn draw(d: &ProjectData) -> Vec<Intent> {
        let ctx = egui::Context::default();
        let mut out = vec![];
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 900.0),
                )),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                stock_card(ui, d, &sheets::or_first(d, Default::default()), &mut out)
            });
        }
        out
    }

    /// An appearance or material the card does not know shows as the default without the card writing it to the project.
    #[test]
    fn unknown_stock_values_are_shown_as_defaults_without_an_edit() {
        let mut d = crate::app::App::new(None).doc.data().clone();
        assert!(draw(&d).is_empty());
        d.stock.mat = "unobtanium".into();
        d.stock.cut = "not-a-material".into();
        assert!(draw(&d).is_empty());
    }
}
