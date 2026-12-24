//! The rows behind the *Advanced options* switch of an operation card, on the shared form rows ([`crate::fields::row`]). The
//! switch is a filter, not a section (W12): each row is drawn in its own section of the card (`opkind::section`) while the
//! switch is on or its option is (`opkind::folded`). Path: the flute pattern, a V-carve's wall stock and floor cusp, the
//! clearing strategy and slowing in corners. Entry and holding: helical entry and lead-in. At the machine: air cut and the pause
//! afterwards. Tool: this operation's own feeds and speeds ([`super::feeds`]).
//!
//! Every row still records itself (`rec`, `rec_off`) for the card-row tests and the *Advanced options* count; an override that
//! is taken off goes back to `None`, and the core's follow-ups (`opkind::on_change`) run as before.

use crate::fields::row::Reset;
use crate::icons::{paint_icon, Icon};
use crate::panels::tw;
use crate::widgets::Tip;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{tr, tr_n};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::OpParams;
use patiocnc_core::opkind::{self, Group, Setting};

#[cfg(test)]
use super::super::CARD_ROWS;
use super::super::{dflt, label_for, rec, rec_off, row_on, tip_of};
use super::rows::{card_section, changed_if};
use super::CardCtx;

/// The words of the *Advanced options* switch: while it is closed, how many advanced options are on.
pub(super) fn toggle_text(open: bool, n_on: usize) -> String {
    if n_on > 0 && !open {
        tr_n(
            n_on as u64,
            "Advanced options ({n} on)",
            "Advanced options ({n} on)",
        )
    } else {
        tr("Advanced options").to_string()
    }
}

/// The *Advanced options* switch (one choice for every card), after the card's sections; its words count the options of `p`
/// that are on while it is closed. Returns whether it is open.
pub(super) fn toggle(ui: &mut Ui, p: &OpParams, ctx: &CardCtx<'_>) -> bool {
    let n_on = opkind::advanced_on(p, ctx.tools);
    #[cfg(test)]
    CARD_ROWS.with(|r| r.borrow_mut().2 = n_on);
    let mut adv = crate::widgets::op_advanced(ui.ctx());
    let r = ui.horizontal(|ui| {
        ui.add_space(6.0);
        let text = toggle_text(adv, n_on);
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
}

/// A flute's pattern along its path (Path). Returns whether it changed.
pub(super) fn flute_pattern(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    adv: bool,
    lmin: f32,
) -> bool {
    let tools = ctx.tools;
    if !row_on(p, Setting::FlutePattern, tools, adv) {
        return false;
    }
    rec(Setting::FlutePattern);
    let t0 = tools.iter().find(|t| t.id == p.tool);
    crate::panels::flutecard::pattern(ui, id, p, t0, ctx.flute_len, lmin)
}

/// This operation's own spindle speed, feeds and stepover (Tool): one block for the tool, and for an inlay (or a V-carve with a
/// flat floor) one for each of its two tools. A relief's custom feeds sit in its steps, not behind *Advanced options*.
pub(super) fn custom_feeds(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    adv: bool,
    lmin: f32,
) -> bool {
    if opkind::group(p.kind, Setting::Custom) != Group::Advanced
        || !row_on(p, Setting::Custom, ctx.tools, adv)
    {
        return false;
    }
    rec(Setting::Custom);
    super::feeds::custom_block(ui, id, p, ctx, lmin)
}

/// A V-carve's wall stock and floor cusp. Returns whether something changed.
pub(super) fn vcarve_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    adv: bool,
    lmin: f32,
) -> bool {
    let (k, tools) = (p.kind, ctx.tools);
    let has_stock = row_on(p, Setting::FlatStock, tools, adv);
    let has_cusp = row_on(p, Setting::FlatCusp, tools, adv);
    if !has_stock && !has_cusp {
        return false;
    }
    let mut stock = p.vcarve_wall_stock();
    let default_cusp = if opkind::clearing_tool(p, tools).is_some() {
        0.065
    } else {
        0.12
    };
    let mut cusp = p.vcarve_floor_cusp().unwrap_or(default_cusp);
    let mut s = card_section("op_vcarve_adv", id, lmin);
    if has_stock {
        rec(Setting::FlatStock);
        s = s
            .setting(k, Setting::FlatStock, tr("Wall stock"), &mut stock)
            .tip(tr("Sideways stock the end mill leaves for the V-bit to finish along the sloped walls."))
            .reset(Reset::Clear)
            .overridden(p.flat_stock.is_some())
            .reset_tip(tr("Clear without leaving wall stock"));
    }
    if has_cusp {
        rec(Setting::FlatCusp);
        s = s
            .setting(k, Setting::FlatCusp, tr("Floor cusp"), &mut cusp)
            .tip(tr(
                "Maximum ridge height left by a sharp V-bit when clearing a flat floor.",
            ))
            .reset(Reset::Clear)
            .overridden(p.flat_cusp.is_some())
            .reset_tip(tr("Use default floor finish tolerance"));
    }
    let out = s.show(ui);
    let row = |s: Setting| {
        out.rows
            .iter()
            .find(|r| r.key == egui::Id::unique(s.name()))
    };
    if let Some(r) = row(Setting::FlatStock) {
        if r.reset {
            p.flat_stock = None;
        } else if r.changed {
            p.flat_stock = Some(stock);
            opkind::on_change(k, Setting::FlatStock, p);
        }
    }
    if let Some(r) = row(Setting::FlatCusp) {
        if r.reset {
            p.flat_cusp = None;
        } else if r.changed {
            p.flat_cusp = Some(cusp);
            opkind::on_change(k, Setting::FlatCusp, p);
        }
    }
    out.changed
}

/// Helical entry with its circle and angle, and lead-in and out (Entry and holding). Returns whether something changed.
pub(super) fn entry_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    adv: bool,
    lmin: f32,
) -> bool {
    let (k, tools) = (p.kind, ctx.tools);
    let (has_helix, has_lead) = (
        row_on(p, Setting::Helix, tools, adv),
        row_on(p, Setting::Lead, tools, adv),
    );
    if !(has_helix || has_lead) {
        return false;
    }
    let mut helix = p.helix;
    let mut circle = p.helix_d.unwrap_or(dflt(k, Setting::HelixCircle));
    let mut angle = p.helix_a.unwrap_or(dflt(k, Setting::HelixAngle));
    let mut lead_on = p.lead.is_some();
    let mut lead = p.lead.unwrap_or_default();
    let mut s = card_section("op_adv", id, lmin);
    if has_helix {
        // not with a lead-in arc, which already enters the cut gently
        let off = opkind::why_off(k, Setting::Helix, p);
        rec_off(Setting::Helix, off.is_none());
        s = s
            .check("helix", tr("Helical entry"), &mut helix)
            .tip(tip_of(k, Setting::Helix))
            .off(off.map(tr));
        if p.helix {
            s = s
                .setting(
                    k,
                    Setting::HelixCircle,
                    label_for(k, Setting::HelixCircle, "Circle"),
                    &mut circle,
                )
                .reset(Reset::Clear)
                .overridden(p.helix_d.is_some())
                .setting(
                    k,
                    Setting::HelixAngle,
                    label_for(k, Setting::HelixAngle, "Angle"),
                    &mut angle,
                )
                .reset(Reset::Clear)
                .overridden(p.helix_a.is_some())
                .beside();
        }
    }
    if has_lead {
        rec(Setting::Lead);
        s = s
            .check("lead", tr("Lead-in / out"), &mut lead_on)
            .tip(tr("Enters and leaves the cut along an arc on the waste side, so the tool does not plunge on the line or leave a mark where it stops"));
        if p.lead.is_some() {
            s = s.setting(k, Setting::Lead, tr("Radius"), &mut lead);
        }
    }
    let out = s.show(ui);
    if out.changed("helix") {
        p.helix = helix;
    }
    let (circle_key, angle_key) = (Setting::HelixCircle.name(), Setting::HelixAngle.name());
    if out.reset(&circle_key) {
        p.helix_d = None;
    } else if out.changed(&circle_key) {
        p.helix_d = Some(circle);
    }
    if out.reset(&angle_key) {
        p.helix_a = None;
    } else if out.changed(&angle_key) {
        p.helix_a = Some(angle);
    }
    if out.changed("lead") {
        let dia = tools.iter().find(|t| t.id == p.tool).map(|t| t.dia);
        p.lead = if lead_on {
            Some(opkind::default_lead(dia))
        } else {
            None
        };
    } else if out.changed(Setting::Lead.name()) {
        p.lead = Some(lead);
    }
    out.changed
}

/// The clearing strategy with its stepover, and slowing in corners (Path). Returns whether something changed.
pub(super) fn clearing_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    adv: bool,
    lmin: f32,
) -> bool {
    let (k, tools) = (p.kind, ctx.tools);
    let (has_clearing, has_cslow) = (
        row_on(p, Setting::Clearing, tools, adv),
        row_on(p, Setting::CornerSlow, tools, adv),
    );
    if !(has_clearing || has_cslow) {
        return false;
    }
    let clear_cur = if p.adaptive {
        1
    } else if p.troch {
        2
    } else {
        0
    };
    let mut clear_pick = clear_cur;
    let mut adaptive = p.adaptive_so.unwrap_or(dflt(k, Setting::Adaptive));
    let mut troch = p.troch_so.unwrap_or(dflt(k, Setting::Trochoidal));
    let mut cslow_on = p.cslow.is_some();
    let mut cslow = p.cslow.unwrap_or_default();
    let names = [tr("Rings"), tr("Adaptive"), tr("Trochoidal")];
    let tips = [tr("Rings from the wall inwards, a stepover apart"), tr("Opened along the walls with small circles, then a light stepover and the corners of the inner rings rounded, so the tool meets about the same amount of material all along the path. Gentler on the tool and the machine, and it can cut at full flute depth with a larger pass depth. More moves, so it takes longer"), tr("The ring along the wall is cut as a string of small loops, so the tool is never buried in the full width of the slot. For narrow slots, hard material and small bits; the file has many short moves")];
    let mut s = card_section("op_clearing", id, lmin);
    if has_clearing {
        rec(Setting::Clearing);
        let w = crate::widgets::combo_fit(ui, &names);
        s = s.custom("clearing", tr("Clearing"), w, |ui, w| {
            let r = egui::ComboBox::from_id_salt(("clearing", id))
                .width(w)
                .selected_text(names[clear_cur])
                .show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut clear_pick, i, *n)
                            .on_hover_text(tips[i]);
                    }
                });
            changed_if(r.response, clear_pick != clear_cur)
        });
        if opkind::shows(k, Setting::Adaptive, p) {
            rec(Setting::Adaptive);
            s = s
                .setting(k, Setting::Adaptive, tr("Stepover"), &mut adaptive)
                .reset(Reset::Clear)
                .overridden(p.adaptive_so.is_some())
                .beside();
        }
        if opkind::shows(k, Setting::Trochoidal, p) {
            rec(Setting::Trochoidal);
            s = s
                .setting(k, Setting::Trochoidal, tr("Step"), &mut troch)
                .reset(Reset::Clear)
                .overridden(p.troch_so.is_some())
                .beside();
        }
    }
    if has_cslow {
        rec(Setting::CornerSlow);
        s = s
            .check("cslow", tr("Slow down in tight corners"), &mut cslow_on)
            .tip(tr("Cuts at a lower feed just before and after a sharp corner, where the tool is buried deeper in the material than along a straight edge: less chatter, gentler on thin bits"));
        if p.cslow.is_some() {
            s = s.setting(k, Setting::CornerSlow, tr("Feed"), &mut cslow);
        }
    }
    let out = s.show(ui);
    if clear_pick != clear_cur {
        p.adaptive = clear_pick == 1;
        p.troch = clear_pick == 2;
    }
    let (ad_key, tr_key) = (Setting::Adaptive.name(), Setting::Trochoidal.name());
    if out.reset(&ad_key) {
        p.adaptive_so = None;
    } else if out.changed(&ad_key) {
        p.adaptive_so = Some(adaptive);
    }
    if out.reset(&tr_key) {
        p.troch_so = None;
    } else if out.changed(&tr_key) {
        p.troch_so = Some(troch);
    }
    if out.changed("cslow") {
        p.cslow = if cslow_on {
            opkind::default(k, Setting::CornerSlow)
        } else {
            None
        };
    } else if out.changed(Setting::CornerSlow.name()) {
        p.cslow = Some(cslow);
    }
    out.changed
}

/// Air cut and the pause afterwards with its message (At the machine). Returns whether something changed.
pub(super) fn machine_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    adv: bool,
    lmin: f32,
) -> bool {
    let (k, tools) = (p.kind, ctx.tools);
    let (has_air, has_pause) = (
        row_on(p, Setting::Air, tools, adv),
        row_on(p, Setting::Pause, tools, adv),
    );
    if !(has_air || has_pause) {
        return false;
    }
    let mut air = p.air;
    let mut pause_on = p.pause.is_some();
    let mut s = card_section("op_machine", id, lmin);
    if has_air {
        rec(Setting::Air);
        s = s
            .check("air", label_for(k, Setting::Air, "Air cut (run without cutting)"), &mut air)
            .tip(tr("Runs this operation 10 mm above the stock (more for an operation deeper than 8 mm, so it never touches the stock) to check the movements"));
    }
    if has_pause {
        rec(Setting::Pause);
        s = s
            .check("pause", tr("Pause afterwards"), &mut pause_on)
            .tip(tr("When this operation is done the tool lifts, the spindle stops and the program waits until you resume it: flip the stock, move a clamp, clear the chips."));
    }
    let out = s.show(ui);
    let mut changed = out.changed;
    if out.changed("air") {
        p.air = air;
    }
    if out.changed("pause") {
        p.pause = if pause_on { Some(String::new()) } else { None };
    }
    if let Some(msg) = p.pause.as_mut().filter(|_| has_pause) {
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
    changed
}
