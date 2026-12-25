//! The Fit joints window's own lines (`patiocnc_core::tools::fit_joints`, drawn by `toolhost`): what was found in the
//! selection, after the window's first line, and under the form the joints one by one, each switched on or off and given
//! its own fit. A choice is kept by the feature's key, so it reaches every copy of the feature; it is a value of the form
//! (`tools::fit_joints::FEATURES`), so the preview, OK and the fitted set's record all have it. Both read the joints worked
//! out once per document version, selection and setting (`App::joint_marks`), as the joints overlay does.
use crate::app::App;
use eframe::egui;
use patiocnc_core::commands::fit_joints::SetAt;
use patiocnc_core::fit_joints::Fit;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::settings::{FieldContext, FieldValue};
use patiocnc_core::tools::fit_joints::{self as fj, kind_name, Row};

/// The fits a joint can have of its own: none (the set's), or one of the presets.
const OWN_FITS: [Option<Fit>; 5] = [
    None,
    Some(Fit::Press),
    Some(Fit::Snug),
    Some(Fit::Slip),
    Some(Fit::Loose),
];

/// The label of an own fit.
fn fit_label(f: Option<Fit>) -> &'static str {
    match f {
        None => tr("The set's fit"),
        Some(f) => {
            let key = fj::fit_key(f).0;
            fj::FITS
                .iter()
                .find(|c| c.key == key)
                .map_or("", |c| tr(c.label))
        }
    }
}

/// A row's text: kind, measure as drawn, copies.
fn row_text(ui: &egui::Ui, r: &Row) -> String {
    let mm = crate::widgets::fmt_len(ui, r.measure_mm);
    let text = if r.kind.is_width() {
        tr_f(
            "{kind}, {mm} wide",
            &[("kind", &kind_name(r.kind)), ("mm", &mm)],
        )
    } else {
        tr_f(
            "{kind}, {mm} deep",
            &[("kind", &kind_name(r.kind)), ("mm", &mm)],
        )
    };
    if r.copies > 1 {
        format!("{text} ×{}", r.copies)
    } else {
        text
    }
}

impl App {
    /// What the Fit joints window found in the selection (its summary line), lengths in the unit shown.
    pub(crate) fn fit_joints_found(&mut self, ui: &egui::Ui) -> Option<String> {
        self.joint_marks()
            .as_ref()
            .as_ref()
            .map(|f| f.summary(&|mm| crate::widgets::fmt_len(ui, mm)))
    }

    /// The joints one by one, under the Fit joints form: on or off, and an own fit.
    pub(crate) fn fit_joints_list(&mut self, ui: &mut egui::Ui) {
        let found = self.joint_marks();
        let Some(f) = found.as_ref() else {
            return;
        };
        // a set that cannot be fitted again from its drawing: why, and the way out
        if let (Some(lost), Some(at)) = (f.lost, self.tools.host.editing_at()) {
            crate::msg::line(ui, crate::app::Level::Warning, lost.text());
            if ui
                .button(tr("Fit afresh from the shapes as they are"))
                .on_hover_text(tr(
                    "Takes the shapes as they are now as the design and fits their joints with these settings. The earlier drawing of this set is given up; one step to undo.",
                ))
                .clicked()
            {
                self.fit_joints_afresh(at);
                return;
            }
        }
        if f.rows.is_empty() {
            return;
        }
        let changed = f
            .rows
            .iter()
            .filter(|r| r.on == r.starts_off || r.fit.is_some())
            .count();
        let mut edit: Option<(u64, bool, Option<Fit>, bool)> = None;
        ui.add_space(4.0);
        egui::CollapsingHeader::new(tr_f(
            "Joints one by one ({n} changed)",
            &[("n", &changed)],
        ))
        .id_salt("fit_joints_rows")
        .default_open(changed > 0)
        .show(ui, |ui| {
            ui.weak(tr(
                "A choice holds for every copy of the joint. View > Joints of fitted shapes shows them in the drawing.",
            ));
            egui::ScrollArea::vertical()
                .id_salt("fit_joints_scroll")
                .max_height(200.0)
                .show(ui, |ui| {
                    for r in &f.rows {
                        ui.horizontal(|ui| {
                            let mut on = r.on;
                            let text = row_text(ui, r);
                            let box_ = crate::widgets::check(ui, &mut on, text);
                            if r.starts_off {
                                box_.on_hover_text(tr(
                                    "It meets nothing on another selected part, or may not be a joint: it stays as drawn unless you switch it on.",
                                ));
                            }
                            if on != r.on {
                                edit = Some((r.key, on, r.fit, r.starts_off));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let mut pick = r.fit;
                                    egui::ComboBox::from_id_salt(("fit_joints_fit", r.key))
                                        .selected_text(fit_label(r.fit))
                                        .width(crate::widgets::combo_fit(
                                            ui,
                                            &OWN_FITS.map(fit_label),
                                        ))
                                        .show_ui(ui, |ui| {
                                            for o in OWN_FITS {
                                                ui.selectable_value(&mut pick, o, fit_label(o));
                                            }
                                        })
                                        .response
                                        .on_hover_text(tr("This joint's own fit"));
                                    if pick != r.fit {
                                        edit = Some((r.key, r.on, pick, r.starts_off));
                                    }
                                },
                            );
                        });
                        if let Some(why) = r.problem {
                            crate::msg::line(ui, crate::app::Level::Error, why);
                        }
                    }
                });
        });
        if let Some((key, on, fit, starts_off)) = edit {
            let Some(values) = self.tools.host.values_of(fj::ID) else {
                return;
            };
            let text = fj::with_feature(&values, key, on, fit, starts_off);
            self.tools.host.set(
                fj::ID,
                fj::FEATURES,
                FieldValue::Text(text),
                &FieldContext::default(),
            );
        }
    }
}

impl App {
    /// The window on a selection it was not open on before: the choices for single joints made on other shapes go, and
    /// those of the fitted sets these shapes were in come (`commands::fit_joints::carried_overrides`).
    pub(crate) fn fit_joints_fresh(&mut self) {
        let carried = patiocnc_core::commands::fit_joints::carried_overrides_at(
            &patiocnc_core::tools::ToolContext::of(&self.doc),
        );
        self.tools.host.set(
            fj::ID,
            fj::FEATURES,
            FieldValue::Text(fj::encode(&carried)),
            &FieldContext::default(),
        );
    }

    /// "Fit afresh from the shapes as they are" for the fitted set `at`: one step; the window closes when it
    /// changed something, and says why when it did not.
    pub(crate) fn fit_joints_afresh(&mut self, at: impl Into<SetAt>) -> bool {
        let Some(values) = self.tools.host.values_of(fj::ID) else {
            return false;
        };
        let ver = self.doc.edit_ver();
        let done = patiocnc_core::commands::fit_joints::afresh_fit_set(&mut self.doc, at, &values);
        let note = self.command(done).flatten();
        let changed = self.doc.edit_ver() != ver;
        if let Some(m) = note {
            self.tools.note = Some((fj::ID.0, m));
        }
        if changed {
            self.tools.host.close();
        }
        changed
    }
}

/// For tests: slotfit's box sample (drawn for 3 mm) joined with Clean up, on stock 4 mm thick, every shape selected.
#[cfg(test)]
pub(crate) fn box_sample() -> App {
    let mut a = App::new(None);
    load_box_sample(&mut a);
    a
}

/// For tests: the drawing of `a` becomes [`box_sample`]'s.
#[cfg(test)]
pub(crate) fn load_box_sample(a: &mut App) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/fit_joints/box-3mm.svg"
    );
    let data = std::fs::read(path).expect("the sample");
    let loops = patiocnc_core::svg::import(&data).expect("an svg").loops;
    let o = patiocnc_core::cleanup::Options {
        join: true,
        duplicates: true,
        tiny: true,
        tol: 0.05,
    };
    let (loops, _, _) = patiocnc_core::cleanup::clean(&loops, None, o);
    a.edit(None, |d| {
        d.loops = loops;
        d.stock.t = 4.0;
        d.stock.w = 1200.0;
        d.stock.h = 1200.0;
    });
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
}

/// For tests: [`load_box_sample`] fitted with one joint switched off, the set selected and the Fit joints window open on
/// it, so the window shows every line it has: the set's settings and "Joints one by one" open.
#[cfg(test)]
pub(crate) fn open_on_fitted_sample(a: &mut App) {
    use patiocnc_core::commands::fit_joints::{fit_selection, FitParams};
    load_box_sample(a);
    let sel = a.doc.selection().clone();
    let v = patiocnc_core::settings::Values::defaults(fj::DESCRIPTOR.fields);
    let key = fj::found(a.doc.data(), &sel, Some(&v))
        .expect("joints")
        .rows[0]
        .key;
    let mut p = FitParams::default();
    p.overrides.insert(
        key,
        patiocnc_core::fit_joints::Override {
            off: true,
            ..Default::default()
        },
    );
    let done = fit_selection(&mut a.doc, &sel, &p);
    a.command(done).expect("fitted").expect("a set");
    a.open_tool_window(crate::app::ToolWin::Shape(fj::ID));
}
