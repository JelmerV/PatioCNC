//! Operation presets in the window: the presets menu (apply to the selection, delete), Save as preset… on an
//! operation, and the line on an operation's card that says whether it still matches its preset (put the preset back,
//! update the preset, unlink).
use crate::app::App;
use eframe::egui;
use patiocnc_core::{i18n::tr, op_presets::Preset};
pub fn panel(ui: &mut egui::Ui, app: &mut App, label: &str) {
    let picked = crate::widgets::menu_button(ui, label, |ui| {
        if app.ui.prefs.operation_presets.is_empty() {
            ui.weak(tr("Right-click an operation row to save a preset."));
        }
        choices(ui, app, "", true)
    });
    picked.response.on_hover_text(tr(
        "Add an operation to the selected shapes using a saved preset",
    ));
    if let Some(choice) = picked.inner.flatten() {
        app.preset_choice(ui.ctx(), choice);
    }
}

pub enum Choice {
    Apply(usize),
    Delete(usize),
}

pub fn choices(ui: &mut egui::Ui, app: &App, needle: &str, manage: bool) -> Option<Choice> {
    let mut picked = None;
    let mut first = true;
    let available = !patiocnc_core::ids::positions(app.doc.data(), app.doc.selection()).is_empty();
    for (i, p) in app.ui.prefs.operation_presets.iter().enumerate() {
        if !p.name.to_lowercase().contains(needle) {
            continue;
        }
        if first && !manage {
            ui.strong(tr("Operation presets"));
            first = false;
        }
        let why =
            patiocnc_core::why::drill_selection(app.doc.data(), app.doc.selection(), p.params.kind);
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        available && why.is_none(),
                        egui::Button::new(&p.name).truncate(),
                    )
                    .on_disabled_hover_text(why.map_or_else(|| tr("Select the shapes first"), tr))
                    .clicked()
                {
                    picked = Some(Choice::Apply(i));
                    ui.close();
                }
                if manage
                    && ui
                        .small_button("×")
                        .on_hover_text(tr("Delete preset"))
                        .clicked()
                {
                    picked = Some(Choice::Delete(i));
                }
            });
        });
    }
    picked
}

impl App {
    pub(crate) fn preset_choice(&mut self, ctx: &egui::Context, choice: Choice) {
        let presets = &mut self.ui.prefs.operation_presets;
        let preset = match choice {
            Choice::Delete(i) => {
                presets.remove(i);
                return;
            }
            Choice::Apply(i) => &presets[i],
        };
        let sel = self.doc.selection().clone();
        let r = patiocnc_core::commands::project::apply_preset(&mut self.doc, preset, &sel);
        if let Some(id) = self.command(r).flatten() {
            self.inspect_operation(ctx, id);
        }
    }
}

pub fn save_menu(
    ui: &mut egui::Ui,
    op: &patiocnc_core::model::Operation,
    d: &patiocnc_core::ProjectData,
) -> Option<Preset> {
    let mut saved = None;
    crate::widgets::why_ui(
        ui.add_enabled_ui(patiocnc_core::op_presets::supported(op.p.kind), |ui| {
            crate::widgets::menu_button(ui, tr("Save as preset…"), |ui| {
                let key = ui.scope_id().with(("preset_name", op.id));
                let mut name = ui
                    .data(|d| d.get_temp::<String>(key))
                    .unwrap_or_else(|| crate::panels::operation_name(op));
                crate::theme::components::field(
                    ui,
                    egui::TextEdit::singleline(&mut name).hint_text(tr("Preset name")),
                );
                if ui
                    .add_enabled(
                        !name.trim().is_empty(),
                        egui::Button::new(tr("Save preset")),
                    )
                    .on_disabled_hover_text(tr("Type a name for the preset first"))
                    .clicked()
                {
                    saved = Preset::capture(name.clone(), op, d);
                    ui.close();
                }
                ui.data_mut(|d| d.insert_temp(key, name));
            });
        }),
        (!patiocnc_core::op_presets::supported(op.p.kind))
            .then(|| tr("Presets are available for outline operations.")),
    );
    saved
}

/// What the preset line of an operation card asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Reapply,
    Update,
    Unlink,
}

/// The line under an operation's name that says whether it still matches the preset it was made from, with the ways to bring the two
/// together again: put the preset back on the operation, or the operation's settings into the preset.
pub fn status_line(ui: &mut egui::Ui, s: &patiocnc_core::op_presets::Status) -> Option<Act> {
    use patiocnc_core::i18n::tr_f;
    use patiocnc_core::op_presets::Status;
    let mut act = None;
    let ok = crate::msg::colour(crate::app::Level::Info, ui.visuals().dark_mode);
    let warn = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
    match s {
        Status::None => {}
        Status::Matches(name) => {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ok, tr_f("✔ Matches preset {name}", &[("name", name)]))
                    .on_hover_text(tr("Its settings and cutters are the preset's."));
                if ui
                    .small_button(tr("Unlink"))
                    .on_hover_text(tr("Keep the settings but forget the preset"))
                    .clicked()
                {
                    act = Some(Act::Unlink);
                }
            });
        }
        Status::Differs(name, keys) => {
            let what: Vec<String> = keys
                .iter()
                .map(|k| patiocnc_core::changes::setting_label(k))
                .collect();
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    warn,
                    tr_f(
                        "Changed from preset {name}: {what}",
                        &[("name", name), ("what", &what.join(", "))],
                    ),
                )
                .on_hover_text(tr(
                    "This operation's settings no longer match the preset it was made from.",
                ));
            });
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(tr("Reapply preset")).on_hover_text(tr_f("Put the settings and cutters of {name} back on this operation (its shapes, tabs and pause stay)", &[("name", name)])).clicked() { act = Some(Act::Reapply); }
                if ui.small_button(tr("Update preset")).on_hover_text(tr_f("Save this operation's settings into {name}, for the operations made from it later", &[("name", name)])).clicked() { act = Some(Act::Update); }
                if ui.small_button(tr("Unlink")).on_hover_text(tr("Keep the settings but forget the preset")).clicked() { act = Some(Act::Unlink); }
            });
        }
        Status::Missing(name) => {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    warn,
                    tr_f("Preset {name} no longer exists", &[("name", name)]),
                );
                if ui
                    .small_button(tr("Save it again"))
                    .on_hover_text(tr("Make the preset again from this operation's settings"))
                    .clicked()
                {
                    act = Some(Act::Update);
                }
                if ui
                    .small_button(tr("Unlink"))
                    .on_hover_text(tr("Keep the settings but forget the preset"))
                    .clicked()
                {
                    act = Some(Act::Unlink);
                }
            });
        }
    }
    act
}
