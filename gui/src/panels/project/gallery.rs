//! One searchable menu for operation creation. The underlying panel intent
//! owns membership, including the special two-operation Inlay command.
use super::{App, Intent, Note, OpKind};
use crate::icons::{icon_text_button, Icon};
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::LayerId;

impl App {
    /// Adds an operation that cuts the whole of a layer, and opens its form.
    pub(crate) fn add_layer_operation(&mut self, ui: &mut Ui, (layer, kind): (LayerId, OpKind)) {
        let had = self.doc.data().ops.len();
        self.apply_panel_intent(ui, &Intent::AddLayerOperation(layer, kind));
        let d = self.doc.data();
        if let Some(id) = d.act.filter(|_| d.ops.len() > had) {
            self.inspect_operation(ui.ctx(), id);
        }
    }

    pub(super) fn apply_panel_intent(&mut self, ui: &mut Ui, intent: &Intent) {
        let board = match intent {
            Intent::Stock(_) => Some(patiocnc_core::ids::ObjectId::NONE),
            Intent::Sheet(id, _) => Some(*id),
            _ => None,
        };
        let was = board.map(|id| self.board_before(id));
        let r = patiocnc_core::commands::panel::apply(&mut self.doc, intent);
        let note = self.command(r).flatten();
        if let Some(was) = &was {
            return self.say_of_board(was, note);
        }
        match note {
            Some(Note::Fingers(m) | Note::Sheet(m)) => self.say(crate::app::Level::Warning, m),
            Some(Note::Reboard(_)) => {}
            // Existing references survive: the new operation reuses the selected geometry.
            Some(Note::GeometryReused) => {
                let now = ui.input(|i| i.time);
                ui.ctx().data_mut(|x| {
                    x.insert_temp(
                        egui::Id::unique("status_note"),
                        (
                            tr("Geometry reused: existing operations keep their links").to_string(),
                            now,
                        ),
                    )
                });
            }
            None => {}
        }
    }

    pub(crate) fn request_gallery(&mut self, ctx: &egui::Context) {
        self.open_operation_gallery(ctx);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("request_gallery"), true));
    }

    pub(super) fn operation_gallery(&mut self, ui: &mut Ui) {
        let popup = egui::Id::unique("operation_gallery");
        let requested = ui
            .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("request_gallery")))
            .unwrap_or_default();
        let response = ui
            .horizontal_wrapped(|ui| {
                let w = ui.available_width();
                let wide = |t| crate::panels::tw(ui, t) + ui.spacing().button_padding.x * 2. + 2.;
                let beside = w - wide(tr("Preset")) - ui.spacing().item_spacing.x;
                let add = wide(tr("+ Add operation"));
                // beside each other when both are whole, else a row each
                let btn_w = if add <= beside {
                    add.max(w * 0.58).min(beside)
                } else {
                    w
                };
                let button = ui.add_sized(
                    [btn_w, ui.spacing().interact_size.y],
                    egui::Button::new(tr("+ Add operation")).truncate(),
                );
                crate::presetui::panel(ui, self, tr("Preset"));
                button
            })
            .inner;
        if requested {
            egui::Popup::open_id(ui.ctx(), popup);
        }
        let query = popup.with("query");
        if requested || response.clicked() {
            ui.data_mut(|d| d.remove::<String>(query));
        }
        let mut pick = None;
        egui::Popup::from_toggle_button_response(&response)
            .id(popup)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(320.)
            .layout(egui::Layout::top_down(egui::Align::LEFT))
            .show(|ui| {
                ui.set_width(320.);
                let mut filter = ui.data(|d| d.get_temp::<String>(query)).unwrap_or_default();
                let field = crate::theme::components::field(
                    ui,
                    egui::TextEdit::singleline(&mut filter)
                        .hint_text(tr("Search commands…"))
                        .desired_width(f32::INFINITY),
                );
                if requested || response.clicked() {
                    field.request_focus();
                }
                let needle = filter.trim().to_lowercase();
                ui.data_mut(|d| d.insert_temp(query, filter));
                if self.doc.selection().is_empty() {
                    ui.weak(tr("Select the shapes, then add an operation for them."));
                }
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() - 230.).max(140.))
                    .show(ui, |ui| {
                        if let Some(choice) = crate::presetui::choices(ui, self, &needle, false) {
                            self.preset_choice(ui.ctx(), choice);
                        }
                        pick = self.gallery_items(ui, &needle);
                    });
                if pick.is_some() {
                    ui.close();
                }
            });
        if let Some(Err(why)) = pick {
            self.blocked(why);
        }
        if let Some(Ok(kind)) = pick {
            let intent = Intent::AddOperation(self.doc.selection().clone(), kind);
            let before = self.doc.data().ops.len();
            self.apply_panel_intent(ui, &intent);
            if self.doc.data().ops.len() > before {
                if let Some(id) = self.doc.data().act {
                    self.inspect_operation(ui.ctx(), id);
                }
            }
        }
    }

    /// The kind that was chosen, or why the one that was clicked cannot be added.
    fn gallery_items(&self, ui: &mut Ui, needle: &str) -> Option<Result<OpKind, &'static str>> {
        let labels = [
            tr("Profile"),
            tr("Pocket"),
            tr("V-carve"),
            tr("Drill"),
            tr("Bore"),
            tr("Chamfer"),
            tr("Inlay"),
            tr("Draw"),
            tr("3D relief"),
            tr("Photo"),
            tr("Stroke carving"),
        ];
        let kinds = [
            (Icon::Profile, OpKind::Outside),
            (Icon::Pocket, OpKind::Pocket),
            (Icon::VCarve, OpKind::VCarve),
            (Icon::Drill, OpKind::Drill),
            (Icon::Bore, OpKind::Bore),
            (Icon::Chamfer, OpKind::Chamfer),
            (Icon::Inlay, OpKind::Inlay),
            (Icon::Pen, OpKind::Draw),
            (Icon::Relief, OpKind::Relief),
            (Icon::VCarve, OpKind::Photo),
            (Icon::Flute, OpKind::Flute),
        ];
        let groups: [(&str, &[usize]); 4] = [
            (tr("Cut"), &[0, 1, 3, 4, 5]),
            (tr("V-carve"), &[2, 6, 10]),
            (tr("3D relief"), &[8, 9]),
            (tr("Draw"), &[7]),
        ];
        let mut result = None;
        for (title, indices) in groups {
            let mut first = true;
            for &i in indices {
                if !labels[i].to_lowercase().contains(needle)
                    && !title.to_lowercase().contains(needle)
                {
                    continue;
                }
                if first {
                    ui.strong(title);
                    first = false;
                }
                let (icon, kind) = kinds[i];
                let tip = match i {
                4 => tr("Add a Bore operation: the cutter spirals down inside each selected circle and cuts the hole to size (for holes wider than the tool)").to_string(),
                5 => tr("Add a Chamfer operation: a V-bit breaks the edge of the selected shapes, outside or inside. Run it after the cut that clears that edge, before the part comes loose").to_string(),
                6 => tr("Add an inlay: a pocket operation and a matching plug operation (a mirrored copy of the selection beside it)").to_string(),
                7 => tr("Add a Draw operation: a pen follows the outlines of the selected shapes (for a plotter: choose a pen tool)").to_string(),
                8 => tr("Carve the imported 3D model: roughing, then a finishing pass that follows the surface").to_string(),
                9 => tr("Photo V-carve: etch the imported picture with a V-bit, deeper where it is darker").to_string(),
                10 => tr("Carve along selected paths with variable depth and an optional repeating pattern").to_string(),
                _ => tr_f("Add a {label} operation for the selected shapes", &[("label", &labels[i])]),
            };

                let why =
                    patiocnc_core::why::add_operation(self.doc.data(), self.doc.selection(), kind)
                        .map(tr);
                let r = crate::widgets::why_ui(
                    ui.add_enabled_ui(why.is_none(), |ui| {
                        icon_text_button(ui, icon, labels[i], &tip, None)
                    }),
                    why,
                )
                .inner;
                if r.clicked() {
                    result = Some(Ok(kind));
                } else if let Some(why) = why.filter(|_| crate::app::blocked::tried(&r)) {
                    result = Some(Err(why));
                }
            }
        }
        result
    }
}
