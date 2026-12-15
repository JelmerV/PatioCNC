//! Collapsible Advanced options section and custom feed/speed override grid for operation cards.

use crate::icons::{paint_icon, Icon};
use crate::panels::{clean, dl_r, dl_w, dv_w, tw};
use crate::toolmgr::rlabel;
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::model::OpParams;
use patiocnc_core::opkind::{self, Group, Setting};

#[cfg(test)]
use super::super::CARD_ROWS;
use super::super::{dflt, label_for, rec, rec_off, reset_button, row_on, tip_of};
use super::{CardCtx, CardLayout, CardOut};

/// The Spindle / Feed / Plunge / Stepover rows of a custom feeds block. A value that differs from the tool's turns blue (a lighter blue in
/// the dark theme) and shows the tool's value and a reset button; the others keep following the tool. Feeds are shown in the speed unit
/// `spd` (name, mm/min per unit) of the tool library window and stored in mm/min. Returns true when something changed.
#[allow(clippy::too_many_arguments)] // Shared grid layout helper for custom feed/speed overrides
pub(super) fn custom_rows(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    cf: &mut patiocnc_core::model::CustomFeeds,
    t0: &patiocnc_core::model::Tool,
    l1: f32,
    sp: f32,
    accent: Color32,
    spd: (&str, f64),
    so_row: bool,
) -> bool {
    let mut changed = false;
    let (sname, fk) = (spd.0, spd.1.max(1e-9));
    let shown = |v: f64| {
        let t = format!("{:.3}", v);
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    egui::Grid::new(id)
        .num_columns(5)
        .spacing([sp, 6.0])
        .show(ui, |ui| {
            // name, unit text, the value, the tool's value, the factor from the shown unit to the stored one
            let rows: [(&str, &str, &mut Option<f64>, f64, f64); 4] = [
                (tr("Spindle"), "rpm", &mut cf.rpm, t0.rpm, 1.0),
                (tr("Feed"), sname, &mut cf.feed, t0.feed, fk),
                (tr("Plunge"), sname, &mut cf.plunge, t0.plunge, fk),
                (tr("Stepover"), "%", &mut cf.so, t0.so, 1.0),
            ];
            // a 3D relief has its own stepover fields, so its block stops after Plunge
            for (name, unit, own, base, k) in rows.into_iter().take(if so_row { 4 } else { 3 }) {
                rlabel(ui, l1, name);
                let ov = own.is_some();
                let mut v = own.unwrap_or(base) / k;
                ui.scope(|ui| {
                    if ov {
                        ui.visuals_mut().override_text_color = Some(accent);
                    }
                    let hi = if unit == "%" { 100.0 } else { 100000.0 / k };
                    let size = [62.0, ui.spacing().interact_size.y];
                    let edited = if unit == "%" {
                        dv_w(ui, 62.0, &mut v, 1.0, hi, "")
                    } else {
                        crate::widgets::num_kind(
                            ui,
                            size,
                            &mut v,
                            0.001,
                            hi,
                            1.0,
                            3,
                            "",
                            if unit == "rpm" {
                                crate::widgets::NumberKind::Rpm
                            } else {
                                crate::widgets::NumberKind::Feed(k)
                            },
                        )
                        .changed()
                    };
                    if edited {
                        let stored = v * k;
                        *own = if (stored - base).abs() < 1e-6 * base.abs().max(1.0) {
                            None
                        } else {
                            Some(stored)
                        };
                        changed = true;
                    }
                });
                ui.weak(unit);
                let hint = tr_f("tool: {v}", &[("v", &shown(base / k))]);
                if ov {
                    ui.label(egui::RichText::new(hint).color(accent));
                } else {
                    ui.weak(hint);
                }
                if ov {
                    if reset_button(ui, tr("Use the tool's value again")) {
                        *own = None;
                        changed = true;
                    }
                } else {
                    ui.label("");
                }
                ui.end_row();
            }
        });
    changed
}

/// The blue of a value that differs from the tool's (a lighter one in the dark theme).
pub(super) fn custom_accent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        let c = ui.visuals().hyperlink_color;
        let m = |a: u8| a + ((255 - a as u16) / 2) as u8;
        Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
    } else {
        ui.visuals().hyperlink_color
    }
}

pub(super) fn show_advanced(
    ui: &mut Ui,
    id: patiocnc_core::ids::OperationId,
    p: &mut OpParams,
    layout: CardLayout,
    tw_of: &dyn Fn(&Ui, &str) -> f32,
    ctx: &CardCtx<'_>,
    out: &mut CardOut,
) {
    let k = p.kind;
    let CardLayout { l1, sp } = layout;
    let tools = ctx.tools;
    let flute_len = ctx.flute_len;
    let machine_now = ctx.machine_now;
    let cut_mat = ctx.cut_mat;
    let spd = ctx.spd;
    let mut changed = out.changed;
    // the options most jobs never touch sit behind one toggle (one for every card); an option that is on always shows
    let adv = {
        let n_on = opkind::advanced_on(p, tools);
        #[cfg(test)]
        CARD_ROWS.with(|r| r.borrow_mut().2 = n_on);
        let mut adv = crate::widgets::op_advanced(ui.ctx());
        let r = ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        let text = if n_on > 0 && !adv { tr_n(n_on as u64, "Advanced options ({n} on)", "Advanced options ({n} on)") } else { tr("Advanced options").to_string() };
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(tw(ui, &text) + 20.0, 20.0), egui::Sense::click());
                        let col = if resp.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
                        paint_icon(ui.painter(), if adv { Icon::ChevD } else { Icon::ChevR }, egui::pos2(rect.min.x + 7.0, rect.center().y), col, crate::theme::icon::SMALL);
                        ui.painter().text(egui::pos2(rect.min.x + 18.0, rect.center().y), egui::Align2::LEFT_CENTER, &text, egui::TextStyle::Body.resolve(ui.style()), col);
                        resp
                    }).inner.tip(tr("Show or hide the options most jobs do not need: helical entry, clearing strategy, slowing in corners, lead-in, air cut, a pause afterwards and this operation's own feeds and speeds. An option that is on is always shown. The choice is the same for every operation"));
        if r.clicked() {
            adv = !adv;
            crate::widgets::set_op_advanced(ui.ctx(), adv);
        }
        adv
    };
    if row_on(p, Setting::FlutePattern, tools, adv) {
        rec(Setting::FlutePattern);
        let t0 = tools.iter().find(|t| t.id == p.tool);
        changed |= crate::panels::flutecard::pattern(ui, id, p, t0, flute_len, l1, sp);
    }
    if row_on(p, Setting::FlatStock, tools, adv) {
        let tip = tr(
            "Sideways stock the end mill leaves for the V-bit to finish along the sloped walls.",
        );
        let mut stock = p.vcarve_wall_stock();
        ui.horizontal(|ui| {
            let label = tr("Wall stock");
            rlabel(ui, l1.max(tw_of(ui, label)), label).tip(tip);
            rec(Setting::FlatStock);
            let (lo, hi) = opkind::range(k, Setting::FlatStock);
            if dl_r(ui, 58.0, &mut stock, lo, hi, "").tip(tip).changed() {
                p.flat_stock = Some(stock);
                opkind::on_change(k, Setting::FlatStock, p);
                changed = true;
            }
            ui.weak(crate::widgets::len_unit(ui));
            if p.flat_stock.is_some() && reset_button(ui, tr("Clear without leaving wall stock")) {
                p.flat_stock = None;
                changed = true;
            }
        });
    }
    if row_on(p, Setting::FlatCusp, tools, adv) {
        let tip = tr("Maximum ridge height left by a sharp V-bit when clearing a flat floor.");
        let default_cusp = if opkind::clearing_tool(p, tools).is_some() {
            0.065
        } else {
            0.12
        };
        let mut cusp = p.vcarve_floor_cusp().unwrap_or(default_cusp);
        ui.horizontal(|ui| {
            let label = tr("Floor cusp");
            rlabel(ui, l1.max(tw_of(ui, label)), label).tip(tip);
            rec(Setting::FlatCusp);
            let (lo, hi) = opkind::range(k, Setting::FlatCusp);
            if dl_r(ui, 58.0, &mut cusp, lo, hi, "").tip(tip).changed() {
                p.flat_cusp = Some(cusp);
                opkind::on_change(k, Setting::FlatCusp, p);
                changed = true;
            }
            ui.weak(crate::widgets::len_unit(ui));
            if p.flat_cusp.is_some() && reset_button(ui, tr("Use default floor finish tolerance")) {
                p.flat_cusp = None;
                changed = true;
            }
        });
    }
    if row_on(p, Setting::Helix, tools, adv) {
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            // not with a lead-in arc, which already enters the cut gently
            let off = opkind::why_off(k, Setting::Helix, p);
            rec_off(Setting::Helix, off.is_none());
            changed |= crate::widgets::check_if(
                ui,
                off.is_none(),
                &mut p.helix,
                tr("Helical entry"),
                off.map(tr).unwrap_or_default(),
            )
            .tip(tip_of(k, Setting::Helix))
            .changed();
            if p.helix {
                let (mut d, mut a) = (
                    p.helix_d.unwrap_or(dflt(k, Setting::HelixCircle)),
                    p.helix_a.unwrap_or(dflt(k, Setting::HelixAngle)),
                );
                // a label and a field in the column of the tab row's Width or Height (when the tabs are on and the labels before leave room),
                // else one after the other; returns the field's width
                let cols = if p.tabs {
                    ui.data(|x| {
                        x.get_temp::<[(f32, f32, f32); 2]>(egui::Id::unique(("tab_columns", id)))
                    })
                } else {
                    None
                };
                // the same space between a label and its field as in the tab row, or the fields would sit a little off the columns
                if cols.is_some() {
                    ui.spacing_mut().item_spacing.x = 5.0;
                }
                let column = |ui: &mut Ui, k: usize, label: &str, dflt: f32| -> f32 {
                    let Some(c) = cols.map(|c| c[k]) else {
                        ui.add_space(10.0);
                        ui.label(label);
                        return dflt;
                    };
                    let gap = c.0 - tw(ui, label) - ui.next_widget_position().x;
                    if gap > 0.0 {
                        ui.add_space(gap);
                    }
                    ui.label(label);
                    let gap = c.1 - ui.next_widget_position().x;
                    if gap > 0.0 {
                        ui.add_space(gap);
                    }
                    c.2
                };
                let cw = column(ui, 0, tr("Circle"), 46.0);
                let (lo, hi) = opkind::range(k, Setting::HelixCircle);
                if dv_w(ui, cw, &mut d, lo, hi, "") {
                    p.helix_d = Some(d);
                    changed = true;
                }
                ui.weak("%");
                let aw = column(ui, 1, tr("Angle"), 36.0);
                let (lo, hi) = opkind::range(k, Setting::HelixAngle);
                if crate::widgets::num_kind(
                    ui,
                    [aw, ui.spacing().interact_size.y],
                    &mut a,
                    lo,
                    hi,
                    1.0,
                    2,
                    "",
                    crate::widgets::NumberKind::Angle,
                )
                .changed()
                {
                    p.helix_a = Some(a);
                    changed = true;
                }
                ui.weak("°");
            }
        });
    }
    if row_on(p, Setting::Clearing, tools, adv) {
        ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        ui.label(tr("Clearing"));
                        rec(Setting::Clearing);
                        let cur = if p.adaptive { 1 } else if p.troch { 2 } else { 0 };
                        let names = [tr("Rings"), tr("Adaptive"), tr("Trochoidal")];
                        let tips = [tr("Rings from the wall inwards, a stepover apart"), tr("A light stepover and the corners of the inner rings rounded, so the tool meets about the same amount of material all along the path. Gentler on the tool and the machine, and it can cut at full flute depth with a larger pass depth. More rings, so more moves"), tr("The ring along the wall is cut as a string of small loops, so the tool is never buried in the full width of the slot. For narrow slots, hard material and small bits; the file has many short moves")];
                        let mut pick = cur;
                        egui::ComboBox::from_id_salt(("clearing", id)).width(110.0).selected_text(names[cur]).show_ui(ui, |ui| {
                            for (i, n) in names.iter().enumerate() { ui.selectable_value(&mut pick, i, *n).on_hover_text(tips[i]); }
                        });
                        if pick != cur { p.adaptive = pick == 1; p.troch = pick == 2; changed = true; }
                        if opkind::shows(k, Setting::Adaptive, p) {
                            rec(Setting::Adaptive);
                            let mut a = p.adaptive_so.unwrap_or(dflt(k, Setting::Adaptive));
                            ui.add_space(10.0);
                            ui.label(tr("Stepover"));
                            let (lo, hi) = opkind::range(k, Setting::Adaptive);
                            if dv_w(ui, 38.0, &mut a, lo, hi, "") { p.adaptive_so = Some(a); changed = true; }
                            ui.weak("%");
                        }
                        if opkind::shows(k, Setting::Trochoidal, p) {
                            rec(Setting::Trochoidal);
                            let mut a = p.troch_so.unwrap_or(dflt(k, Setting::Trochoidal));
                            ui.add_space(10.0);
                            ui.label(tr("Step"));
                            let (lo, hi) = opkind::range(k, Setting::Trochoidal);
                            if dv_w(ui, 44.0, &mut a, lo, hi, "") { p.troch_so = Some(a); changed = true; }
                            ui.weak("%");
                        }
                    });
    }
    if row_on(p, Setting::CornerSlow, tools, adv) {
        ui.horizontal(|ui| {
                        rec(Setting::CornerSlow);
                        let mut on = p.cslow.is_some();
                        ui.add_space(6.0);
                        if crate::widgets::check(ui, &mut on, tr("Slow down in tight corners")).tip(tr("Cuts at a lower feed just before and after a sharp corner, where the tool is buried deeper in the material than along a straight edge: less chatter, gentler on thin bits")).changed() {
                            p.cslow = if on { opkind::default(k, Setting::CornerSlow) } else { None };
                            changed = true;
                        }
                        if let Some(v) = p.cslow.as_mut() {
                            ui.add_space(10.0);
                            ui.label(tr("Feed"));
                            let (lo, hi) = opkind::range(k, Setting::CornerSlow);
                            if dv_w(ui, 44.0, v, lo, hi, "") { changed = true; }
                            ui.weak("%");
                        }
                    });
    }
    if row_on(p, Setting::Lead, tools, adv) {
        ui.horizontal(|ui| {
                        rec(Setting::Lead);
                        let mut on = p.lead.is_some();
                        ui.add_space(6.0);
                        if crate::widgets::check(ui, &mut on, tr("Lead-in / out")).tip(tr("Enters and leaves the cut along an arc on the waste side, so the tool does not plunge on the line or leave a mark where it stops")).changed() {
                            let dia = tools.iter().find(|t| t.id == p.tool).map(|t| t.dia);
                            p.lead = if on { Some(opkind::default_lead(dia)) } else { None };
                            changed = true;
                        }
                        if let Some(r) = p.lead.as_mut() {
                            ui.add_space(10.0);
                            ui.label(tr("Radius"));
                            let (lo, hi) = opkind::range(k, Setting::Lead);
                            if dl_w(ui, if crate::widgets::inches(ui) { 56.0 } else { 42.0 }, r, lo, hi, "") { changed = true; }
                            ui.weak(crate::widgets::len_unit(ui));
                        }
                    });
    }
    if row_on(p, Setting::Air, tools, adv) {
        rec(Setting::Air);
        changed |= ui.horizontal(|ui| { ui.add_space(6.0); crate::widgets::check(ui, &mut p.air, label_for(k, Setting::Air, "Air cut (run without cutting)")).tip(tr("Runs this operation 10 mm above the stock (more for an operation deeper than 8 mm, so it never touches the stock) to check the movements")).changed() }).inner;
    }
    if row_on(p, Setting::Pause, tools, adv) {
        rec(Setting::Pause);
        let mut on = p.pause.is_some();
        if ui.horizontal(|ui| { ui.add_space(6.0); crate::widgets::check(ui, &mut on, tr("Pause afterwards")).tip(tr("When this operation is done the tool lifts, the spindle stops and the program waits until you resume it: flip the stock, move a clamp, clear the chips.")).changed() }).inner {
                        p.pause = if on { Some(String::new()) } else { None };
                        changed = true;
                    }
        if let Some(msg) = p.pause.as_mut() {
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                changed |= crate::theme::components::field(
                    ui,
                    egui::TextEdit::singleline(msg)
                        .hint_text(tr("Message, e.g. Flip the stock"))
                        .desired_width((ui.available_width() - 22.0).max(60.0)),
                )
                .changed();
            });
        }
    }
    // this operation's own spindle speed, feeds and stepover: one block for the tool, and for an inlay (or a V-carve with a flat floor) one for each of its two tools
    // (a relief's custom feeds sit in its steps above, not behind Advanced options)
    if opkind::group(k, Setting::Custom) == Group::Advanced
        && row_on(p, Setting::Custom, tools, adv)
    {
        rec(Setting::Custom);
        let two = opkind::two_tools(p);
        let mut on = p.custom.is_some() || p.custom2.is_some();
        if ui.horizontal(|ui| { ui.add_space(6.0); crate::widgets::check(ui, &mut on, tr("Custom feeds and speeds")).tip(tr("Use other spindle speed, feeds and stepover than the tool's for this operation only. Values you leave alone keep following the tool.")).changed() }).inner {
                        p.custom = if on { Some(patiocnc_core::model::CustomFeeds::default()) } else { None };
                        opkind::on_change(k, Setting::Custom, p);
                        changed = true;
                    }
        if on {
            let accent = if ui.visuals().dark_mode {
                {
                    let c = ui.visuals().hyperlink_color;
                    let m = |a: u8| a + ((255 - a as u16) / 2) as u8;
                    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
                }
            } else {
                ui.visuals().hyperlink_color
            };
            let t1 = tools.iter().find(|t| t.id == p.tool).cloned();
            let t2 = p
                .tool2
                .as_ref()
                .and_then(|tid| tools.iter().find(|t| &t.id == tid))
                .cloned();
            // numbers from the material: filled in as this operation's own values, to be changed freely
            let rigid = patiocnc_core::feeds::Rigidity::parse(
                machine_now.map(|m| m.rigid.as_str()).unwrap_or(""),
            );
            let mat = patiocnc_core::feeds::material(cut_mat);
            ui.indent(("cfs_sug", id), |ui| {
                            ui.horizontal(|ui| {
                                let r = ui.add_enabled(mat.is_some() && t1.is_some(), egui::Button::new(match mat { Some(m) => tr_f("Suggest for {material}", &[("material", &patiocnc_core::i18n::tr_dyn(m.label).split(" (").next().unwrap_or_default().to_lowercase())]), None => tr("Suggest from material").into() })).on_disabled_hover_text(if mat.is_none() { tr("Choose the stock material first (Stock panel)") } else { tr("Choose a tool first") });
                                let r = if mat.is_none() { r.on_disabled_hover_text(tr("Choose what you are cutting under Material in the Stock section first")) } else { r.on_hover_text(tr("Fills in spindle speed, feed, plunge and stepover (and the depth per pass) from the material, the tool and how stiff the machine is. A starting point for a test cut: change any value afterwards")) };
                                if r.clicked() {
                                    let fill = |cf: &mut Option<patiocnc_core::model::CustomFeeds>, t0: &patiocnc_core::model::Tool| -> Option<patiocnc_core::feeds::Suggestion> {
                                        let s = patiocnc_core::feeds::suggest(cut_mat, t0, rigid, machine_now)?;
                                        *cf = Some(patiocnc_core::model::CustomFeeds { rpm: Some(s.rpm), feed: Some(s.feed), plunge: Some(s.plunge), so: Some(s.so) });
                                        Some(s)
                                    };
                                    if let Some(t0) = t1.as_ref() {
                                        if let Some(s) = fill(&mut p.custom, t0) {
                                            // the depth per pass belongs to the cutting tool: not to a V-bit or a drill
                                            if let (Some(v), true) = (s.pass, k.suggestion_sets_pass()) { p.pass_depth = Some(v); }
                                        }
                                    }
                                    if let Some(t0) = t2.as_ref() { fill(&mut p.custom2, t0); }
                                    changed = true;
                                }
                            });
                            // what the values make of the chip, against what is usual for this material
                            if let (Some(m), Some(t0)) = (mat, t1.as_ref()) {
                                let asked = p.custom.as_ref().map(|cf| cf.apply(t0)).unwrap_or_else(|| t0.clone());
                                let held = machine_now.map(|mc| mc.hold(&asked)).unwrap_or(asked);
                                if let (Some(c), Some((lo, hi))) = (patiocnc_core::toollib::chip_load(&held), patiocnc_core::feeds::chip_range(cut_mat, t0, rigid)) {
                                    let (word, col) = if c < lo * 0.9 { (tr("light: it may rub and heat the cutter"), None) } else if c > hi * 1.1 { (tr("heavy: more strain on the cutter and the machine"), Some(true)) } else { (tr("in the usual range"), None) };
                                    let line = tr_f("Chip load {c} mm per tooth, {word} (usual in {material}: {lo} to {hi})", &[("c", &format!("{:.3}", c)), ("word", &word), ("material", &patiocnc_core::i18n::tr_dyn(m.label).split(" (").next().unwrap_or_default().to_lowercase()), ("lo", &format!("{:.3}", lo)), ("hi", &format!("{:.3}", hi))]);
                                    match col { Some(_) => { crate::checkui::warn_line(ui, crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode), &line); } None => { ui.weak(line); } }
                                }
                                if let Some(s) = patiocnc_core::feeds::suggest(cut_mat, t0, rigid, machine_now) {
                                    for n in s.notes.iter().filter(|n| n.as_str() != patiocnc_core::feeds::starting_point_note()) { ui.add(egui::Label::new(egui::RichText::new(n).weak()).wrap()); }
                                }
                            }
                        });
            ui.indent(("cfs_opts", id), |ui| {
                if let (Some(cf), Some(t0)) = (p.custom.as_mut(), t1.as_ref()) {
                    if two {
                        ui.label(
                            egui::RichText::new(tr_f(
                                "V-bit: {name}",
                                &[("name", &clean(&t0.name))],
                            ))
                            .weak(),
                        );
                    }
                    changed |= custom_rows(ui, ("cfs", id), cf, t0, l1, sp, accent, spd, true);
                }
                if let (Some(cf), Some(t0)) = (p.custom2.as_mut(), t2.as_ref()) {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(tr_f(
                            "Flat end mill: {name}",
                            &[("name", &clean(&t0.name))],
                        ))
                        .weak(),
                    );
                    changed |= custom_rows(ui, ("cfs2", id), cf, t0, l1, sp, accent, spd, true);
                }
            });
        }
    }
    out.changed = changed;
}
