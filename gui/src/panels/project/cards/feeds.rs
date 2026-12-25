//! This operation's own feeds and speeds: the *Custom feeds and speeds* block of an operation card (behind Advanced options) and
//! the Spindle / Feed / Plunge / Stepover rows it shares with a relief's steps, on the shared form rows. A value that differs
//! from the tool's turns blue and gets a reset button; the others keep following the tool.

use crate::fields::number;
use crate::fields::row::{Reset, Section};
use crate::panels::clean;
use crate::widgets::NumberKind;
use eframe::egui::{self, Color32, Ui};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{CustomFeeds, OpParams, Tool};
use patiocnc_core::opkind::{self, Setting};

use super::CardCtx;

/// One row of a custom feeds block: key, name, unit, the value, the tool's value, the factor from the shown unit to the stored
/// one, how it steps.
type Rate<'a> = (
    &'static str,
    &'static str,
    &'a str,
    &'a mut Option<f64>,
    f64,
    f64,
    Option<NumberKind>,
);

/// The Spindle / Feed / Plunge / Stepover rows of a custom feeds block (`so_row`: with the stepover; a relief's step has its
/// own). Feeds are shown in the speed unit `spd` (name, mm/min per unit) of the tool library window and stored in mm/min; a
/// value typed equal to the tool's follows the tool again. Returns true when something changed.
pub(super) fn custom_rows(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    cf: &mut CustomFeeds,
    t0: &Tool,
    accent: Color32,
    spd: (&str, f64),
    so_row: bool,
) -> bool {
    let (sname, fk) = (spd.0, spd.1.max(1e-9));
    let shown = |v: f64| {
        let t = format!("{:.3}", v);
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let pct = patiocnc_core::settings::FieldKind::Percent {
        min: 1.0,
        max: 100.0,
    };
    let rows: [Rate; 4] = [
        (
            "rpm",
            tr("Spindle"),
            "rpm",
            &mut cf.rpm,
            t0.rpm,
            1.0,
            Some(NumberKind::Rpm),
        ),
        (
            "feed",
            tr("Feed"),
            sname,
            &mut cf.feed,
            t0.feed,
            fk,
            Some(NumberKind::Feed(fk)),
        ),
        (
            "plunge",
            tr("Plunge"),
            sname,
            &mut cf.plunge,
            t0.plunge,
            fk,
            Some(NumberKind::Feed(fk)),
        ),
        ("so", tr("Stepover"), "%", &mut cf.so, t0.so, 1.0, None),
    ];
    let n = if so_row { 4 } else { 3 };
    let mut rows: Vec<_> = rows.into_iter().take(n).collect();
    let mut vals: Vec<f64> = rows.iter().map(|r| r.3.unwrap_or(r.4) / r.5).collect();
    let lim = |k: f64| (0.001, 100000.0 / k, 3);
    // the four share the widest width any of them needs, so their units and reset buttons line up
    let w = rows
        .iter()
        .zip(&vals)
        .map(|(r, v)| match r.6 {
            Some(_) => {
                let (lo, hi, dec) = lim(r.5);
                number::need_plain(ui, lo, hi, dec, *v)
            }
            None => number::need_width(ui, pct, *v),
        })
        .fold(0.0_f32, f32::max);
    let mut s = Section::new(id);
    for (r, v) in rows.iter().zip(vals.iter_mut()) {
        let (key, name, unit, ov, base, k, kind) = (r.0, r.1, r.2, r.3.is_some(), r.4, r.5, r.6);
        s = s
            .custom(key, name, w, move |ui, w| {
                if ov {
                    ui.visuals_mut().override_text_color = Some(accent);
                }
                match kind {
                    Some(nk) => number::plain(ui, w, v, lim(k), nk),
                    None => number::number(ui, w, pct, v),
                }
            })
            .unit(unit)
            .reset(Reset::Clear)
            .overridden(ov)
            .reset_tip(tr("Use the tool's value again"))
            .note(tr_f("tool: {v}", &[("v", &shown(base / k))]));
    }
    let out = s.show(ui);
    let mut changed = false;
    for (r, v) in rows.iter_mut().zip(vals) {
        let (base, k) = (r.4, r.5);
        let Some(o) = out.row(r.0) else { continue };
        if o.reset {
            *r.3 = None;
            changed = true;
        } else if o.changed {
            let stored = v * k;
            // the tool's own value as the field shows it (three decimals in the shown unit) follows the tool again
            let as_shown = (v - base / k).abs() < 0.5e-3 + 1e-9 * (base / k).abs();
            *r.3 = if as_shown || (stored - base).abs() < 1e-6 * base.abs().max(1.0) {
                None
            } else {
                Some(stored)
            };
            changed = true;
        }
    }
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

/// The chip load and the usual range for the material (`[load, low, high]` in mm per tooth), all three in the shown unit.
fn chip_line(mm: [f64; 3], word: &str, material: &str, inches: bool) -> String {
    let [c, lo, hi] = mm.map(|v| match inches {
        true => format!("{:.4}", v / 25.4),
        false => format!("{v:.3}"),
    });
    let unit = if inches { "in" } else { "mm" };
    tr_f(
        "Chip load {c} {unit} per tooth, {word} (usual in {material}: {lo} to {hi})",
        &[
            ("c", &c),
            ("unit", &unit),
            ("word", &word),
            ("material", &material),
            ("lo", &lo),
            ("hi", &hi),
        ],
    )
}

/// *Custom feeds and speeds* behind Advanced options: the check box, the values suggested from the material, the chip load
/// and one block of rows per tool. Returns true when something changed.
pub(super) fn custom_block(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    lmin: f32,
) -> bool {
    let (k, tools, machine_now, spd) = (p.kind, ctx.tools, ctx.machine_now, ctx.spd);
    let (cut_mat, others) = ctx
        .cut_mats
        .split_first()
        .map_or(("", &[][..]), |(m, o)| (*m, o));
    let mut changed = false;
    let two = opkind::two_tools(p);
    let mut on = p.custom.is_some() || p.custom2.is_some();
    let out = super::rows::card_section("op_custom", id, lmin)
            .check("custom", tr("Custom feeds and speeds"), &mut on)
            .tip(tr("Use other spindle speed, feeds and stepover than the tool's for this operation only. Values you leave alone keep following the tool."))
            .show(ui);
    if out.changed {
        p.custom = if on {
            Some(patiocnc_core::model::CustomFeeds::default())
        } else {
            None
        };
        opkind::on_change(k, Setting::Custom, p);
        changed = true;
    }
    if on {
        let accent = custom_accent(ui);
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
                                    changed |= patiocnc_core::feeds::apply(p, cut_mat, (t1.as_ref(), t2.as_ref()), rigid, machine_now);
                                }
                            });
                            if let Some(m) = mat.filter(|_| !others.is_empty()) {
                                let name = |l: &str| patiocnc_core::i18n::tr_dyn(l).split(" (").next().unwrap_or_default().to_lowercase();
                                let rest: Vec<String> = others.iter().map(|o| patiocnc_core::feeds::material(o).map_or_else(|| tr("a material that is not set").to_string(), |o| name(o.label))).collect();
                                ui.add(egui::Label::new(egui::RichText::new(tr_f("This operation also cuts {others} on another sheet, with the same values. The suggestion is for {material}.", &[("others", &rest.join(", ")), ("material", &name(m.label))])).weak()).wrap());
                            }
                            // what the values make of the chip, against what is usual for this material
                            if let (Some(m), Some(t0)) = (mat, t1.as_ref()) {
                                let asked = p.custom.as_ref().map(|cf| cf.apply(t0)).unwrap_or_else(|| t0.clone());
                                let held = machine_now.map(|mc| mc.hold(&asked)).unwrap_or(asked);
                                if let (Some(c), Some((lo, hi))) = (patiocnc_core::toollib::chip_load(&held), patiocnc_core::feeds::chip_range(cut_mat, t0, rigid)) {
                                    let (word, col) = if c < lo * 0.9 { (tr("light: it may rub and heat the cutter"), None) } else if c > hi * 1.1 { (tr("heavy: more strain on the cutter and the machine"), Some(true)) } else { (tr("in the usual range"), None) };
                                    let name = patiocnc_core::i18n::tr_dyn(m.label).split(" (").next().unwrap_or_default().to_lowercase();
                                    let line = chip_line([c, lo, hi], word, &name, crate::widgets::inches(ui));
                                    match col { Some(_) => { crate::checkui::warn_line(ui, crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode), &line); } None => { ui.weak(line); } }
                                }
                                if let Some(s) = patiocnc_core::feeds::suggest(cut_mat, t0, rigid, machine_now) {
                                    let of_pass = s.pass_notes.iter().filter(|_| k.suggestion_sets_pass());
                                    for n in s.notes.iter().filter(|n| n.as_str() != patiocnc_core::feeds::starting_point_note()).chain(of_pass) { ui.add(egui::Label::new(egui::RichText::new(n).weak()).wrap()); }
                                }
                            }
                        });
        ui.indent(("cfs_opts", id), |ui| {
            if let (Some(cf), Some(t0)) = (p.custom.as_mut(), t1.as_ref()) {
                if two {
                    ui.label(
                        egui::RichText::new(tr_f("V-bit: {name}", &[("name", &clean(&t0.name))]))
                            .weak(),
                    );
                }
                changed |= custom_rows(ui, ("cfs", id), cf, t0, accent, spd, true);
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
                changed |= custom_rows(ui, ("cfs2", id), cf, t0, accent, spd, true);
            }
        });
    }
    changed
}

#[cfg(test)]
mod tests {
    /// The range stayed in mm beside a load in inches, so a normal chip read as far too small.
    #[test]
    fn the_chip_load_and_its_range_are_in_one_unit() {
        let mm = [0.0508, 0.0127, 0.0432];
        assert_eq!(
            super::chip_line(mm, "heavy", "hardwood", true),
            "Chip load 0.0020 in per tooth, heavy (usual in hardwood: 0.0005 to 0.0017)"
        );
        assert_eq!(
            super::chip_line(mm, "heavy", "hardwood", false),
            "Chip load 0.051 mm per tooth, heavy (usual in hardwood: 0.013 to 0.043)"
        );
    }
}
