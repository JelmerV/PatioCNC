//! The *Layers* section of the left panel: one compact row per layer. A click on the name selects what is on the layer, in groups too;
//! the pen says where new shapes go.
use super::{
    icon_col, name_field, rename_after, text_line, List, PanelAction, RenameTarget, ROW_H,
};
use crate::icons::{paint_icon, row_toggle_button, small_icon_button, Icon};
use eframe::egui::{self, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::LayerId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::objects::{self, LayerRow};
use patiocnc_core::opkind::OpKind;

/// The kinds of the quick *+ Op* menu: those that cut shapes and need nothing else than the layer.
const KINDS: [(Icon, OpKind); 8] = [
    (Icon::Profile, OpKind::Outside),
    (Icon::Pocket, OpKind::Pocket),
    (Icon::Drill, OpKind::Drill),
    (Icon::Bore, OpKind::Bore),
    (Icon::Chamfer, OpKind::Chamfer),
    (Icon::VCarve, OpKind::VCarve),
    (Icon::Flute, OpKind::Flute),
    (Icon::Pen, OpKind::Draw),
];

/// Asks for a change to layer `id`: `f` edits the layer as this frame has asked for it so far, so two controls of one
/// row used in the same frame both count.
pub(super) fn ask_layer(
    d: &ProjectData,
    out: &mut Vec<Intent>,
    id: LayerId,
    f: impl FnOnce(&mut patiocnc_core::model::Layer),
) {
    let asked = out.iter_mut().rev().find_map(|i| match i {
        Intent::Layer(l) if l.id == id => Some(l),
        _ => None,
    });
    if let Some(l) = asked {
        return f(l);
    }
    if let Some(mut layer) = d.all_layers().into_iter().find(|l| l.id == id) {
        f(&mut layer);
        out.push(Intent::Layer(layer));
    }
}

/// The operations that can cut the whole of layer `id`, as the entries of a menu: the one chosen, or why one is greyed out.
pub fn layer_operations(
    ui: &mut Ui,
    d: &ProjectData,
    id: LayerId,
) -> Option<Result<(LayerId, OpKind), &'static str>> {
    let mut act = None;
    for (icon, kind) in KINDS {
        let why = objects::layer_operation_why(d, id, kind);
        let button = egui::Button::new(kind.label());
        let r = ui
            .horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                let colour = icon_col(ui, why.is_some(), false);

                paint_icon(
                    ui.painter(),
                    icon,
                    rect.center(),
                    colour,
                    crate::theme::icon::INLINE,
                );
                ui.add_enabled(why.is_none(), button)
                    .on_disabled_hover_text(why.map_or("", tr))
            })
            .inner;
        if let Some(why) = why.filter(|_| crate::app::blocked::tried(&r)) {
            act = Some(Err(why));
            ui.close();
        } else if r.clicked() {
            act = Some(Ok((id, kind)));
            ui.close();
        }
    }
    act
}

impl List<'_> {
    pub(super) fn layers(&mut self, ui: &mut Ui) {
        let index = self.index;
        let mut open = true;
        ui.horizontal(|ui| {
            let title = tr_f("Layers ({n})", &[("n", &index.layers.len())]);
            open = crate::widgets::sidebar_header(ui, "layers", &title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let tip = tr("Add a layer; new shapes go on the active layer");
                if small_icon_button(ui, Icon::Add, true, tip).clicked() {
                    self.out.push(Intent::AddLayer);
                }
            });
        });
        if !open {
            return;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .id_salt("layers_scroll")
                .max_height(ROW_H * 8.0)
                .auto_shrink([false, true])
                .show_rows(ui, ROW_H, index.layers.len(), |ui, range| {
                    for row in &index.layers[range] {
                        ui.push_id(("layer", row.layer.id), |ui| self.layer(ui, row));
                    }
                });
        });
    }

    /// Asks for the layer to be hidden or shown; what hiding it hides leaves the selection.
    fn hide_layer(&mut self, id: LayerId, hidden: bool) {
        ask_layer(self.d, self.out, id, |l| l.hidden = hidden);
        if hidden {
            for member in objects::select_layer(self.d, id) {
                self.sel.remove(&member);
            }
        }
    }

    fn layer(&mut self, ui: &mut Ui, row: &LayerRow) {
        let (d, layer, id) = (self.d, &row.layer, row.layer.id);
        let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), ROW_H));
        let hovered =
            self.pointer.is_some_and(|p| rect.contains(p)) && ui.clip_rect().intersects(rect);
        let accent = ui.visuals().selection.bg_fill;
        if hovered
            && self
                .drag
                .as_ref()
                .is_some_and(|drag| drag.layer != Some(id))
        {
            self.target = Some(super::Target::Layer(id));
            let round = crate::theme::radius::M;
            ui.painter()
                .rect_filled(rect.shrink(1.0), round, accent.gamma_multiply(0.18));
            let line = Stroke::new(1.5_f32, accent);
            ui.painter()
                .rect_stroke(rect.shrink(1.0), round, line, egui::StrokeKind::Middle);
        }
        // the layer new shapes go on: a bar at the left, apart from the fill of selected objects
        if row.active {
            let min = Pos2::new(rect.min.x + 1.0, rect.min.y + 4.0);
            let bar = Rect::from_min_size(min, Vec2::new(3.0, ROW_H - 8.0));
            ui.painter().rect_filled(bar, 1.5, accent);
        }
        let names: Vec<&str> = (row.ops.iter())
            .filter_map(|id| self.index.op_names.get(id).map(String::as_str))
            .collect();
        let cut_by =
            (!names.is_empty()).then(|| tr_f("Cut by: {ops}", &[("ops", &names.join(", "))]));
        let all = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), ROW_H), all, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(7.0);
            let mut rgb = layer.rgb().unwrap_or([0x80, 0x80, 0x80]);
            let tip = tr("The colour of this layer's shapes while they are not in an operation");
            if crate::colorpick::swatch(ui, id, &mut rgb, tip).changed() {
                ask_layer(d, self.out, id, |l| l.color = patiocnc_core::model::hex_rgb(rgb));
            }
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(4.0);
                let tip = match layer.locked {
                    true => tr("Unlock this layer"),
                    false => tr("Lock this layer: its shapes cannot be moved or changed"),
                };
                if row_toggle_button(ui, Icon::Lock, layer.locked, false, tip).clicked() {
                    ask_layer(d, self.out, id, |l| l.locked = !layer.locked);
                }
                let (eye, tip) = match layer.hidden {
                    true => (Icon::EyeOff, tr("Show this layer")),
                    false => (Icon::Eye, tr(crate::layers::HIDDEN_TIP)),
                };
                if row_toggle_button(ui, eye, layer.hidden, false, tip).clicked() {
                    self.hide_layer(id, !layer.hidden);
                }
                self.pen(ui, row, hovered);
                ui.scope(|ui| {
                    ui.spacing_mut().interact_size.y = ROW_H - 5.0;
                    ui.spacing_mut().button_padding = Vec2::new(4.0, 1.0);
                    let text = egui::RichText::new(tr("+ Op")).small();
                    let plus = crate::widgets::menu_button(ui, text, |ui| {
                        self.add_operation(ui, id);
                    });
                    plus.response.on_hover_text(tr(
                        "Add an operation that cuts every shape on this layer, also the ones drawn on it later",
                    ));
                });
                ui.label(egui::RichText::new(row.count.to_string()).weak().small())
                    .on_hover_text(tr("How many shapes, texts and features are on this layer, in groups too"));
                if let Some(cut_by) = &cut_by {
                    self.cut_badges(ui, row, cut_by);
                }
                self.layer_name(ui, row, cut_by.as_deref());
            });
        });
    }

    /// The numbers of the operations that cut the layer, in their colours as on the drawing; as many as fit.
    fn cut_badges(&self, ui: &mut Ui, row: &LayerRow, cut_by: &str) {
        const MOST: usize = 3;
        let numbers = (self.d.ops.iter().enumerate()).filter(|(_, o)| row.ops.contains(&o.id));
        let shown: Vec<usize> = numbers.map(|(k, _)| k).take(MOST).collect();
        let size = Vec2::new(17.0, ROW_H);
        if row.ops.len() > MOST {
            ui.label(egui::RichText::new("…").weak().small());
        }
        for k in shown.into_iter().rev() {
            let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
            let colour = crate::theme::op_color(k, ui.visuals().dark_mode);
            ui.painter().circle_filled(rect.center(), 7.0, colour);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                k + 1,
                egui::FontId::proportional(10.0),
                crate::theme::best_ink(colour),
            );
            r.on_hover_text(cut_by);
        }
    }

    /// The pen: filled for the layer new shapes go on, faint on the others while the pointer is over the row.
    fn pen(&mut self, ui: &mut Ui, row: &LayerRow, hovered: bool) {
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
        let colour = if row.active {
            ui.visuals().selection.bg_fill
        } else if r.hovered() {
            ui.visuals().text_color()
        } else {
            let faint = if hovered { 0.7 } else { 0.3 };
            ui.visuals().weak_text_color().gamma_multiply(faint)
        };
        paint_icon(
            ui.painter(),
            Icon::Pen,
            rect.center(),
            colour,
            crate::theme::icon::INLINE,
        );
        let tip = match row.active {
            true => tr("Active drawing layer: new shapes go on this layer"),
            false => tr("Click to draw new shapes on this layer"),
        };
        if r.on_hover_text(tip).clicked() && !row.active {
            self.out.push(Intent::ActivateLayer(row.layer.id));
        }
    }

    fn add_operation(&mut self, ui: &mut Ui, id: LayerId) {
        match layer_operations(ui, self.d, id) {
            Some(Ok((id, kind))) => self.action = Some(PanelAction::AddOperation(id, kind)),
            Some(Err(why)) => self.action = Some(PanelAction::Blocked(why)),
            None => {}
        }
    }
    fn layer_name(&mut self, ui: &mut Ui, row: &LayerRow, cut_by: Option<&str>) {
        let (layer, id) = (&row.layer, row.layer.id);
        let w = ui.available_width().max(40.0);
        if let Some(RenameTarget::Layer(at, name)) = &mut self.rename {
            if *at == id {
                let done = name_field(ui, name, "", w);
                let name = name.trim().to_string();
                if done == Some(true) && !name.is_empty() && layer.name != name {
                    ask_layer(self.d, self.out, id, |l| l.name = name);
                }
                rename_after(&mut self.rename, done);
                return;
            }
        }
        let r = ui.allocate_response(Vec2::new(w, ROW_H), Sense::click());
        let colour = match layer.hidden {
            true => ui.visuals().weak_text_color(),
            false => ui.visuals().strong_text_color(),
        };
        text_line(ui, r.rect, (&layer.name, colour, false), ("", colour));
        if r.double_clicked() {
            self.rename = Some(RenameTarget::Layer(id, layer.name.clone()));
        } else if r.clicked() {
            self.pick_layer(ui, row);
        }
        let mut tip = tr("Click to select every visible shape on this layer, in groups too. Double-click to rename, right-click for more.").to_string();
        if let Some(cut_by) = cut_by {
            let explain = tr(
                "These operations cut every shape on this layer, also the ones drawn on it later",
            );
            tip = format!("{tip}\n{cut_by}\n{explain}");
        }
        let r = r.on_hover_text(tip);
        crate::widgets::context_menu(&r, |ui| self.layer_menu(ui, row));
    }

    /// Selects what is on the layer, with Ctrl or Shift besides what is selected; or says why there is nothing to select.
    fn pick_layer(&mut self, ui: &Ui, row: &LayerRow) {
        let on = objects::select_layer(self.d, row.layer.id);
        if on.is_empty() {
            self.action = Some(PanelAction::Blocked(nothing_to_select(row)));
            return;
        }
        let (ctrl, shift) = super::click_keys(ui);
        if !ctrl && !shift {
            self.sel.clear();
        }
        self.sel.extend(on);
    }

    fn layer_menu(&mut self, ui: &mut Ui, row: &LayerRow) {
        let (d, layer, id) = (self.d, &row.layer, row.layer.id);
        if ui
            .add_enabled(
                !row.active,
                egui::Button::new(tr("Set as active drawing layer")),
            )
            .on_disabled_hover_text(tr("New shapes already go on this layer"))
            .clicked()
        {
            self.out.push(Intent::ActivateLayer(id));
            ui.close();
        }
        if ui
            .add_enabled(
                row.count > 0 && !layer.hidden,
                egui::Button::new(tr("Select all shapes on layer")),
            )
            .on_disabled_hover_text(tr(nothing_to_select(row)))
            .clicked()
        {
            self.pick_layer(ui, row);
            ui.close();
        }
        crate::widgets::menu_button(ui, tr("Add operation for layer"), |ui| {
            self.add_operation(ui, id)
        });
        if ui.button(tr("Rename")).clicked() {
            self.rename = Some(RenameTarget::Layer(id, layer.name.clone()));
            ui.close();
        }
        let hide = if layer.hidden {
            tr("Show layer")
        } else {
            tr("Hide layer")
        };
        if ui.button(hide).clicked() {
            self.hide_layer(id, !layer.hidden);
            ui.close();
        }
        let lock = if layer.locked {
            tr("Unlock layer")
        } else {
            tr("Lock layer")
        };
        if ui.button(lock).clicked() {
            ask_layer(d, self.out, id, |l| l.locked = !layer.locked);
            ui.close();
        }
        ui.separator();
        let why = match id == LayerId::FIRST {
            true => tr("The first layer cannot be deleted: every drawing has one"),
            false => tr("Unlock the layers and their objects before deleting this layer"),
        };
        if ui
            .add_enabled(
                objects::can_delete_layer(d, id),
                egui::Button::new(tr("Delete layer")),
            )
            .on_disabled_hover_text(why)
            .clicked()
        {
            self.action = Some(PanelAction::DeleteLayer(id));
            ui.close();
        }
    }
}

fn nothing_to_select(row: &LayerRow) -> &'static str {
    use patiocnc_core::i18n::n_;
    if row.layer.hidden {
        n_("Show this layer to select its shapes")
    } else if row.count > 0 {
        n_("Everything on this layer is hidden")
    } else {
        n_("There is nothing on this layer")
    }
}
