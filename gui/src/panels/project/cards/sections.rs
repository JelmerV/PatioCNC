//! The sections of an operation card (`docs/engineering/interface.md`, *Where things go*): the body is
//! drawn in the order of `opkind::Section::BODY` (Shapes, Tool, Depth, Path, Entry and holding, At the machine), each with its
//! heading when it has rows. Which section a setting sits in is the core's (`opkind::section_on`); this file only says which of them
//! have a row on this card.

use super::CardCtx;
use crate::widgets::fmt_len;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{OpParams, Tool};
use patiocnc_core::opkind::{self, Section, Setting};

use super::super::row_on;

/// The section a setting is drawn in on the card of `p` (`opkind::section_on`).
pub(super) fn drawn_in(p: &OpParams, s: Setting) -> Section {
    opkind::section_on(p.kind.card(), s)
}

/// Whether the card of `p` has a row in section `x`, with *Advanced options* `adv`. *Shapes* always has the type.
pub(super) fn has(p: &OpParams, tools: &[Tool], adv: bool, x: Section) -> bool {
    x == Section::Shapes
        || Setting::ROWS
            .into_iter()
            .any(|s| drawn_in(p, s) == x && row_on(p, s, tools, adv))
}

/// Temporary UI state keyed by operation, independent of order and project edits.
fn key(id: OperationId, section: Section) -> egui::Id {
    egui::Id::unique(("operation_section", id, section))
}

/// The rows that hold a setting, the best first: a number in the row of its own name, else the switch or the list it belongs to.
fn rows_of(s: Setting) -> Vec<String> {
    use Setting as S;
    let others: &[&str] = match s {
        S::Shapes => &["shapes"],
        S::Tool => &["tool"],
        S::Tool2 => &["tool2"],
        S::Rest => &["rest"],
        S::Corners => &["corners"],
        S::WallLeave => &["w_leave"],
        S::FinishPass => &["f_pass"],
        S::ThroughOffset | S::CutThrough => &["cut_through"],
        S::FlatPass => &["flat_pass"],
        S::VbitPass => &["vbit_pass"],
        S::Dir => &["dir"],
        S::Ramp => &["ramp"],
        S::Tabs => &["tabs"],
        S::TabLayout => &["TabCount", "placement"],
        S::Helix => &["helix"],
        S::Lead => &["lead"],
        S::Clearing => &["clearing"],
        S::CornerSlow => &["cslow"],
        S::Overrun => &["overrun_on"],
        S::Sheet => &["sheet"],
        S::SheetStock => &["zm"],
        S::Hatch => &["hatch"],
        S::FinishLines => &["lines"],
        S::Join => &["join"],
        S::Custom => &["custom"],
        S::Custom2 => &["custom2"],
        S::Rough => &["rough"],
        S::Finish => &["finish"],
        S::Air => &["air"],
        S::Pause => &["pause"],
        S::FluteProfile => &["shape"],
        S::FlutePattern => &["preset"],
        _ => &[],
    };
    let mut keys = vec![s.name()];
    keys.extend(others.iter().map(|k| (*k).to_owned()));
    keys
}

/// Has the card of operation `o` show setting `s`: its section is unfolded, an advanced row comes out with *Advanced options*, and
/// the row's control is scrolled to and takes the keyboard focus once it is drawn.
pub fn show_setting(
    ctx: &egui::Context,
    chrome: &mut crate::app::Chrome,
    o: &patiocnc_core::model::Operation,
    tools: &[Tool],
    s: Setting,
) {
    let adv = crate::widgets::op_advanced(ctx);
    if !row_on(&o.p, s, tools, adv) && row_on(&o.p, s, tools, true) {
        crate::widgets::set_op_advanced(ctx, true);
        chrome.show_op_advanced = true;
    }
    ctx.data_mut(|d| d.insert_temp(key(o.id, drawn_in(&o.p, s)), false));
    let rows = rows_of(s).iter().map(egui::Id::unique).collect();
    crate::fields::row::focus::want(ctx, egui::Id::unique(o.id), rows);
}

pub(in crate::panels::project) fn fold_all(
    ctx: &egui::Context,
    ids: impl Iterator<Item = OperationId>,
    folded: bool,
) {
    ctx.data_mut(|d| {
        for id in ids {
            for section in Section::BODY {
                d.insert_temp(key(id, section), folded);
            }
        }
    });
}

pub(in crate::panels::project) fn all_folded(
    ctx: &egui::Context,
    mut ids: impl Iterator<Item = OperationId>,
) -> bool {
    ctx.data(|d| {
        ids.all(|id| {
            Section::BODY
                .iter()
                .all(|&s| d.get_temp(key(id, s)).unwrap_or(false))
        })
    })
}

/// Draw a single-line disclosure, with the full summary available by pointer and keyboard.
fn disclosure(ui: &mut Ui, key: egui::Id, open: bool, title: &str, values: &str) -> bool {
    let (arrow, hint) = if open {
        ("▾", tr("Hide the settings"))
    } else {
        ("▸", tr("Show the settings"))
    };
    let mut title = format!("{arrow}  {title}");
    if !values.is_empty() {
        title.push_str(" · ");
        title.push_str(values);
    }
    let response = ui
        .push_id(key, |ui| {
            ui.add(
                egui::Button::new(egui::RichText::new(title).strong())
                    .frame(false)
                    .truncate(),
            )
        })
        .inner;
    if response.has_focus() && !values.is_empty() {
        crate::fields::row::focus_help(ui, response.id, response.rect, values);
    }
    let clicked = response.clicked();
    if clicked {
        response.request_focus();
        ui.data_mut(|d| d.insert_temp(key, open));
    }
    response.on_hover_ui(|ui| {
        if !values.is_empty() {
            ui.label(values);
        }
        ui.weak(hint);
    });
    open != clicked
}

pub(super) fn details(ui: &mut Ui, id: OperationId) -> bool {
    let key = egui::Id::unique(("operation_tool_details", id));
    let open = !ui.data(|d| d.get_temp(key).unwrap_or(true));
    disclosure(ui, key, open, tr("Details"), "")
}

/// A section the core says is absent has neither a disclosure nor a body.
pub(super) fn heading(
    ui: &mut Ui,
    id: OperationId,
    p: &OpParams,
    ctx: &CardCtx<'_>,
    adv: bool,
    x: Section,
) -> bool {
    if !has(p, ctx.tools, adv, x) {
        return false;
    }
    #[cfg(test)]
    super::HEADINGS.with(|h| {
        let at = crate::panels::project::CARD_ROWS.with(|r| r.borrow().0.len());
        h.borrow_mut().push((x, at));
    });
    // The first step for an empty operation is to attach outlines, even after Collapse all.
    if x == Section::Shapes && !p.kind.cuts_model() && ctx.op_count_total == 0 {
        crate::fields::row::heading(ui, x.label(), false);
        return true;
    }
    let key = key(id, x);
    let open = !ui.data(|d| d.get_temp(key).unwrap_or(false));
    let values = if open {
        String::new()
    } else {
        summary(ui, p, ctx, x)
    };
    disclosure(ui, key, open, x.label(), &values)
}

fn summary(ui: &Ui, p: &OpParams, ctx: &CardCtx<'_>, section: Section) -> String {
    use Setting as S;
    let shows = |s| opkind::shows(p.kind, s, p);
    let mut parts = Vec::new();
    match section {
        Section::Header => return String::new(),
        Section::Shapes => {
            parts.push(p.kind.label());
            if shows(S::Shapes) {
                parts.push(tr_n(ctx.op_count_total as u64, "{n} shape", "{n} shapes"));
            }
            if shows(S::Layers) {
                parts.extend(p.layers.iter().filter_map(|id| {
                    ctx.layer_names
                        .iter()
                        .find(|(lid, _)| lid == id)
                        .map(|(_, name)| name.clone())
                }));
            }
        }
        Section::Tool => {
            let name = |id: &str| super::rows::tool_name(ctx.tools, Some(id), tr("none"));
            parts.push(name(&p.tool));
            for (s, id) in [(S::Tool2, &p.tool2), (S::Rest, &p.rest)] {
                if opkind::visible(p.kind, s, p, ctx.tools) {
                    if let Some(id) = id {
                        parts.push(name(id));
                    }
                }
            }
            if opkind::is_on(S::Custom, p) && shows(S::Custom) {
                parts.push(tr("Custom feeds and speeds").into());
            }
        }
        Section::Depth => {
            let thick = ctx.boards.iter().copied().fold(f64::MIN, f64::max);
            let eff_depth = p.effective_depth(thick);
            let depth = super::depths(ui, p, ctx.boards);
            if shows(S::Overrun) {
                // For Chamfer the depth parameter means width, never penetration.
                parts.push(format!("{} {depth}", tr("Width")));
                if let Some(over) = p.overrun {
                    parts.push(format!("{} {}", tr("Deeper by"), fmt_len(ui, over)));
                }
            } else if p.kind.is_pen() {
                parts.push(tr_f("{unit} below the paper", &[("unit", &depth)]));
                let lift = fmt_len(ui, p.lift.unwrap_or(super::dflt(p.kind, S::Lift)));
                parts.push(tr_f("{unit} above the paper", &[("unit", &lift)]));
            } else if p.through && opkind::supports_through(p.kind) {
                parts.push(format!("{} ({depth})", tr("Cut through")));
            } else {
                let from = if eff_depth >= thick - 1e-9 {
                    tr("from stock top, cuts through")
                } else {
                    tr("from stock top")
                };
                parts.push(format!("{depth} {from}"));
                if let Some(flat) = p.flat.filter(|_| shows(S::Flat)) {
                    parts.push(format!(
                        "{} {}",
                        tr("Flat depth"),
                        fmt_len(ui, flat.min(eff_depth))
                    ));
                }
            }
        }
        Section::Path => {
            if shows(S::ChamferSide) {
                parts.push(
                    if opkind::chamfer_inside(p) {
                        tr("Inside")
                    } else {
                        tr("Outside")
                    }
                    .into(),
                );
            }
            if shows(S::BoreAngle) {
                let a = p.helix_a.unwrap_or(super::dflt(p.kind, S::BoreAngle));
                parts.push(format!("{} {a}°", tr("Helix angle")));
            }
            if opkind::why_off(p.kind, S::Dir, p).is_none() {
                parts.push(
                    match p.cut_dir() {
                        patiocnc_core::modes::CutDir::Climb => tr("Climb"),
                        patiocnc_core::modes::CutDir::Conventional => tr("Conventional"),
                    }
                    .into(),
                );
            }
            if shows(S::Clearing) {
                parts.push(
                    if p.adaptive {
                        tr("Adaptive")
                    } else if p.troch {
                        tr("Trochoidal")
                    } else {
                        tr("Rings")
                    }
                    .into(),
                );
            }
            if shows(S::Rough) && !p.r_off {
                parts.push(tr("Roughing").into());
            }
            if shows(S::Finish) && !p.f_off {
                parts.push(tr("Finishing").into());
            }
            if shows(S::FinishLines) {
                parts.push(
                    super::picture_relief::line_name(p.f_dir.as_deref().unwrap_or("x")).into(),
                );
            }
            if shows(S::FluteProfile) {
                use patiocnc_core::flute::Profile;
                parts.push(
                    match p.flute.as_ref().map(|f| f.profile).unwrap_or_default() {
                        Profile::Ramp { .. } => tr("Ramp"),
                        Profile::Taper { .. } => tr("Taper"),
                        Profile::Constant => tr("Constant"),
                    }
                    .into(),
                );
            }
            if shows(S::Repeat) {
                parts.push(format!(
                    "{} {}",
                    tr("Repeat"),
                    p.repeat.map_or(super::dflt(p.kind, S::Repeat), f64::from)
                ));
            }
        }
        Section::Entry => {
            if p.lead.is_some() && shows(S::Lead) {
                parts.push(tr("Lead-in / out").into());
            }
            if p.helix && shows(S::Helix) {
                parts.push(tr("Helical entry").into());
            }
            if p.ramp && shows(S::Ramp) && opkind::why_off(p.kind, S::Ramp, p).is_none() {
                parts.push(tr("Ramp in").into());
            }
            if shows(S::TabLayout) {
                let count = p.tab_pts.as_ref().map_or_else(
                    || p.tab_n.unwrap_or(super::dflt(p.kind, S::TabCount)) as usize,
                    |tabs| tabs.len() + ctx.held_tabs,
                );
                parts.push(tr_n(count as u64, "{n} tab", "{n} tabs"));
            }
        }
        Section::Machine => {
            if p.air {
                parts.push(tr("Air cut").into());
            }
            if p.pause.is_some() {
                parts.push(tr("Pause afterwards").into());
            }
        }
    }
    if parts.is_empty() {
        tr("Nothing set").into()
    } else {
        parts.join(" · ")
    }
}
