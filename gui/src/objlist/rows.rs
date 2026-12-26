//! The rows of the *Objects* tree: groups that open to show what is in them, texts, features and loose shapes, then the backdrop and
//! the 3D model.
use super::{
    click_keys, icon_col, name_field, rename_after, text_line, DragPayload, List, PanelAction,
    RenameTarget, Target, ROW_H,
};
use crate::icons::{paint_icon, row_kind_icon, row_toggle_button, Icon};
use eframe::egui::{self, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::objects::{self, Line, Row, RowKind};
use patiocnc_core::why;
use std::borrow::Cow;

/// How far a row is indented for each group it is in, for as many as fit.
const STEP: f32 = 14.0;
const MOST_STEPS: usize = 8;

/// The rows below the tree that stand for no shape.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Extra {
    Backdrop,
    Model,
}

impl List<'_> {
    /// The rows of the pictures under the drawing: a search leaves out those it does not find.
    pub(super) fn extras(&self, query: &str) -> Vec<Extra> {
        let query = query.to_lowercase();
        let found = |what: &str, name: &str| {
            let name = format!("{what} {name}").to_lowercase();
            query.split_whitespace().all(|w| name.contains(w))
        };
        let backdrop = self.d.backdrop.as_ref();
        let model = self.d.relief.as_ref();
        [
            (backdrop.is_some_and(|b| found(tr("Backdrop"), &b.name))).then_some(Extra::Backdrop),
            (model.is_some_and(|r| found(tr("3D model"), &r.name))).then_some(Extra::Model),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub(super) fn objects(&mut self, ui: &mut Ui, extras: &[Extra], reveal: Option<u64>) {
        let (index, tree) = (self.index, self.tree);
        let max_h = (ROW_H * 14.0).min(400.0);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("objects_scroll")
            .max_height(max_h)
            .auto_shrink([false, true]);
        let at = reveal.and_then(|key| tree.lines.iter().position(|l| l.key == key));
        if let Some(at) = at {
            scroll = scroll.vertical_scroll_offset((at as f32 * ROW_H - max_h / 2.0).max(0.0));
        }
        let rect = ui
            .scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let count = tree.lines.len() + extras.len();
                scroll
                    .show_rows(ui, ROW_H, count, |ui, range| {
                        self.auto_scroll(ui);
                        for at in range {
                            match tree.lines.get(at) {
                                Some(line) => {
                                    let row = &index.rows[line.row];
                                    ui.push_id(("object", line.key), |ui| {
                                        self.object(ui, row, line, at)
                                    });
                                }
                                None => self.extra(ui, extras[at - tree.lines.len()]),
                            }
                        }
                    })
                    .inner_rect
            })
            .inner;
        if reveal.is_some() {
            ui.scroll_to_rect(rect, None);
        }
        // beside the rows is the drawing itself
        let below = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.max.y + ROW_H));
        if let Some(drag) = self.drag.as_ref().filter(|_| self.target.is_none()) {
            if self.pointer.is_some_and(|p| below.contains(p)) && self.hovered.is_none() {
                self.target = (index.drop_on(drag.scope, None)).map(|to| self.place(to));
            }
        }
    }

    fn place(&self, to: objects::Drop) -> Target {
        let name = match to {
            objects::Drop::Into(group) => (self.index.rows.iter())
                .find(|r| r.shapes == [group])
                .map(|r| r.label.clone()),
            objects::Drop::Out => None,
        };
        Target::Place(to, name.unwrap_or_default())
    }

    fn auto_scroll(&self, ui: &mut Ui) {
        let (Some(_), Some(p)) = (&self.drag, self.pointer) else {
            return;
        };
        let clip = ui.clip_rect();
        if !clip.expand(10.0).contains(p) {
            return;
        }
        let speed = if p.y < clip.top() + ROW_H {
            6.0
        } else if p.y > clip.bottom() - ROW_H {
            -6.0
        } else {
            return;
        };
        ui.scroll_with_delta(Vec2::new(0.0, speed));
        ui.ctx().request_repaint();
    }

    fn object(&mut self, ui: &mut Ui, row: &Row, line: &Line, at: usize) {
        let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), ROW_H));
        let selected = self.index.selected(row, self.sel);
        let hovered = self
            .pointer
            .is_some_and(|p| rect.contains(p) && ui.clip_rect().contains(p));
        let round = crate::theme::radius::M;
        let fill = if selected {
            Some(ui.visuals().selection.bg_fill.gamma_multiply(0.45))
        } else {
            hovered.then(|| ui.visuals().widgets.hovered.weak_bg_fill)
        };
        if let Some(fill) = fill {
            ui.painter()
                .rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), round, fill);
        }
        if hovered {
            self.hovered = Some(line.row);
            let to = (self.drag.as_ref()).and_then(|drag| {
                let onto_itself = drag.ids.contains(&row.shapes[0]);
                (!onto_itself).then(|| self.index.drop_on(drag.scope, Some(line)))?
            });
            if let Some(to) = to {
                self.target = Some(self.place(to));
                if row.group.is_some() {
                    let line = Stroke::new(1.5_f32, ui.visuals().selection.bg_fill);
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        round,
                        line,
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
        // lines that tie what is in a group to it
        let guide = ui
            .visuals()
            .widgets
            .noninteractive
            .bg_stroke
            .color
            .gamma_multiply(0.45);
        let steps = line.depth.min(MOST_STEPS);
        for k in 0..steps {
            let x = rect.left() + 11.0 + k as f32 * STEP;
            ui.painter()
                .vline(x, rect.y_range(), Stroke::new(1.0_f32, guide));
        }
        let all = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), ROW_H), all, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(3.0 + steps as f32 * STEP);
            self.chevron(ui, line);
            let dimmed = row.hidden || row.layer_hidden || line.hidden || row.skipped;
            let (icon, _) = ui.allocate_exact_size(Vec2::new(16.0, ROW_H), Sense::hover());
            let colour = icon_col(ui, dimmed, selected);

            paint_icon(
                ui.painter(),
                row_kind_icon(row.row_kind),
                icon.center(),
                colour,
                crate::theme::icon::INLINE,
            );
            for id in row.layer.ids().iter().take(3) {
                let layer = self.index.layers.iter().find(|l| l.layer.id == *id);
                let [r, g, b] = (layer.and_then(|l| l.layer.rgb())).unwrap_or([0x80; 3]);
                let (dot, _) = ui.allocate_exact_size(Vec2::new(8.0, ROW_H), Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 3.0, egui::Color32::from_rgb(r, g, b));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(4.0);
                self.switches(ui, row, line);
                self.badge(ui, row);
                self.object_name(ui, row, line, at, (selected, dimmed));
            });
        });
    }

    fn chevron(&mut self, ui: &mut Ui, line: &Line) {
        let sense = if line.open.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, r) = ui.allocate_exact_size(Vec2::new(16.0, ROW_H), sense);
        let Some(open) = line.open else { return };
        let colour = match r.hovered() {
            true => ui.visuals().text_color(),
            false => ui.visuals().weak_text_color(),
        };
        let icon = if open { Icon::ChevD } else { Icon::ChevR };
        paint_icon(
            ui.painter(),
            icon,
            rect.center(),
            colour,
            crate::theme::icon::INLINE,
        );
        let tip = if open {
            tr("Close group")
        } else {
            tr("Show what is in this group")
        };
        if r.on_hover_text(tip).clicked() && !self.searching {
            if !self.open.remove(&line.key) {
                self.open.insert(line.key);
            }
            self.open_changed = true;
        }
    }

    /// The link of a group with copies, and how many there are.
    fn badge(&mut self, ui: &mut Ui, row: &Row) {
        let Some(group) = row.group.filter(|g| g.linked()) else {
            return;
        };
        let weak = ui.visuals().weak_text_color();
        let text = match (group.outside, group.copies) {
            (true, n) => format!("×{n}+"),
            (false, n) => format!("×{n}"),
        };
        let tip = match group.outside {
            true => tr("Linked: this group also has copies outside the group that is open. A change in one is made in all of them."),
            false => tr("Linked: a change in one copy is made in all of them. Unlink makes this one independent."),
        };
        ui.label(egui::RichText::new(text).weak().small())
            .on_hover_text(tip);
        let (rect, r) = ui.allocate_exact_size(Vec2::new(14.0, ROW_H), Sense::hover());
        paint_icon(
            ui.painter(),
            Icon::Link,
            rect.center(),
            weak,
            crate::theme::icon::INLINE,
        );
        r.on_hover_text(tip);
    }

    /// The tip of a switch that is for what is in a group: with linked copies it is for all of them.
    fn in_every_copy<'t>(&self, row: &Row, tip: &'t str, works: bool) -> Cow<'t, str> {
        match works && self.index.in_linked(row) {
            true => format!(
                "{tip}\n{}",
                tr("It does so in every linked copy of the group.")
            )
            .into(),
            false => tip.into(),
        }
    }

    fn says_every_copy(&self, row: &Row, r: egui::Response) -> egui::Response {
        match self.index.in_linked(row) {
            true => r.on_hover_text(every_copy()),
            false => r,
        }
    }

    /// Hides or shows a row; what is hidden leaves the selection.
    fn hide(&mut self, row: &Row) {
        if !row.hidden {
            for id in self.index.selects(row) {
                self.sel.remove(&id);
            }
        }
        self.out
            .push(Intent::Hidden(row.shapes.clone(), !row.hidden));
    }

    /// Lock, scissors and eye. What a layer or a group around the row decides is muted, and says where to change it.
    fn switches(&mut self, ui: &mut Ui, row: &Row, line: &Line) {
        let above = lock_above(row, line);
        let tip = above.unwrap_or(match row.locked {
            true => tr("Unlock this object"),
            false => tr("Lock this object: it cannot be moved or changed"),
        });
        let tip = self.in_every_copy(row, tip, above.is_none());
        let lock = row_toggle_button(ui, Icon::Lock, row.locked, above.is_some(), &tip);
        if lock.clicked() && above.is_none() {
            self.out
                .push(Intent::Locked(row.shapes.clone(), !row.locked));
        }
        if row.group.is_some() && row.scope.is_none() {
            let tip = match row.skipped {
                true => tr("Cut this group again"),
                false => tr("Don't cut this group: it stays in the drawing, greyed, and no operation cuts it"),
            };
            if row_toggle_button(ui, Icon::Scissors, row.skipped, false, tip).clicked() {
                self.out
                    .push(Intent::Skip(row.shapes.clone(), !row.skipped));
            }
        }
        let above = hidden_above(row, line);
        let tip = above.unwrap_or(match row.hidden {
            true => tr("Show this object"),
            false => tr("Hide this object from the drawing. Operations still cut it."),
        });
        let tip = self.in_every_copy(row, tip, above.is_none());
        let shown = !row.hidden && above.is_none();
        let icon = if shown { Icon::Eye } else { Icon::EyeOff };
        let eye = row_toggle_button(ui, icon, row.hidden, above.is_some(), &tip);
        if eye.clicked() && above.is_none() {
            self.hide(row);
        }
    }

    fn object_name(
        &mut self,
        ui: &mut Ui,
        row: &Row,
        line: &Line,
        at: usize,
        (selected, dimmed): (bool, bool),
    ) {
        let w = ui.available_width().max(50.0);
        match &mut self.rename {
            Some(RenameTarget::Object(key, name)) if *key == line.key => {
                let own = || {
                    if row.named {
                        row.label.clone()
                    } else {
                        String::new()
                    }
                };
                let name = name.get_or_insert_with(own);
                let done = name_field(ui, name, &row.label, w);
                if done == Some(true) {
                    let name = name.trim().to_string();
                    self.out.push(Intent::Name(row.shapes.clone(), name));
                }
                return rename_after(&mut self.rename, done);
            }
            Some(RenameTarget::Group(key, part, name)) if *key == line.key => {
                let done = name_field(ui, name, "", w);
                if done == Some(true) {
                    let name = name.trim().to_string();
                    self.out.push(Intent::RenamePart(*part, name));
                }
                return rename_after(&mut self.rename, done);
            }
            _ => {}
        }
        let r = ui.allocate_response(Vec2::new(w, ROW_H), Sense::click_and_drag());
        let ops: Vec<&str> = (row.ops.iter())
            .filter_map(|id| self.index.op_names.get(id).map(String::as_str))
            .collect();
        let mut detail = ops.join(", ");
        if row.skipped {
            let skipped = tr("Skipped").to_string();
            detail = if detail.is_empty() {
                skipped
            } else {
                format!("{skipped} · {detail}")
            };
        }
        let (text, weak) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
        let plain = !row.named && row.group.is_none() && row.row_kind != RowKind::Text;
        let (label, whole) = super::label_in(ui, r.rect, &row.label, !detail.is_empty());
        let name = (label.as_str(), if dimmed { weak } else { text }, plain);
        let faint = if selected {
            text.gamma_multiply(0.75)
        } else {
            weak
        };
        let shown = if whole { detail.as_str() } else { "" };
        text_line(ui, r.rect, name, (shown, faint));

        if r.drag_started() {
            let payload = self.payload(row, selected);
            ui.data_mut(|x| x.insert_temp(super::drag_id(), payload.clone()));
            self.drag = Some(payload);
        }
        if r.double_clicked() {
            self.rename = Some(self.rename_of(row, line));
        } else if r.clicked() {
            self.pick(ui, row, line, at, selected);
        }
        let r = r.on_hover_text(self.tooltip(row, line, &detail));
        crate::widgets::context_menu(&r, |ui| {
            if !selected {
                let shapes = self.index.selects(row);
                if !shapes.is_empty() {
                    *self.sel = shapes.into_iter().collect();
                }
            }
            self.object_menu(ui, row, line);
        });
    }

    /// A drag of a selected row takes along all that is selected.
    fn payload(&self, row: &Row, selected: bool) -> DragPayload {
        if selected && self.sel.len() > self.index.selects(row).len() {
            if let Some((scope, rows)) = self.index.dragged(row, self.sel) {
                return DragPayload {
                    ids: rows.iter().flat_map(|r| r.shapes.clone()).collect(),
                    label: tr_n(rows.len() as u64, "{n} object", "{n} objects"),
                    scope,
                    layer: None,
                };
            }
            let n = patiocnc_core::selection::unit_count(self.d, self.sel) as u64;
            return DragPayload {
                ids: self.sel.iter().copied().collect(),
                label: tr_n(n, "{n} object", "{n} objects"),
                scope: row.scope,
                layer: None,
            };
        }
        DragPayload {
            ids: row.shapes.clone(),
            label: row.label.clone(),
            scope: row.scope,
            layer: row.layer.single(),
        }
    }

    /// A group is renamed itself; one with linked copies gets a name of its own, as the menu can rename them all.
    fn rename_of(&self, row: &Row, line: &Line) -> RenameTarget {
        match row.group {
            Some(g) if !g.linked() && !row.named => {
                RenameTarget::Group(line.key, g.part, row.label.clone())
            }
            _ => RenameTarget::Object(line.key, None),
        }
    }

    /// A click: alone, with Ctrl to add or take away, with Shift for a range.
    fn pick(&mut self, ui: &Ui, row: &Row, line: &Line, at: usize, selected: bool) {
        let (ctrl, shift) = click_keys(ui);
        let shapes = self.index.selects(row);
        let lines = &self.tree.lines;
        let from =
            (self.anchor.filter(|_| shift)).and_then(|key| lines.iter().position(|l| l.key == key));
        if ctrl && !shift && selected {
            for id in &shapes {
                self.sel.remove(id);
            }
        } else {
            if !ctrl {
                self.sel.clear();
            }
            self.sel.extend(shapes);
        }
        if let Some(from) = from {
            for l in &lines[from.min(at)..=from.max(at)] {
                // an open group stands for what is listed under it, which the range may hold only in part
                if l.open != Some(true) && !l.hidden {
                    self.sel.extend(self.index.selects(&self.index.rows[l.row]));
                }
            }
        } else {
            self.anchor = Some(line.key);
        }
    }

    fn tooltip(&self, row: &Row, line: &Line, detail: &str) -> String {
        let layers: Vec<&str> = (row.layer.ids().iter())
            .filter_map(|id| self.index.layer_names.get(id).map(String::as_str))
            .collect();
        let mut what = row.kind.clone();
        for more in [layers.join(", ").as_str(), detail] {
            if !more.is_empty() {
                what = format!("{what} · {more}");
            }
        }
        let tip = if row.hidden || row.layer_hidden || line.hidden {
            tr("Hidden: show it to select it. Double-click to rename.")
        } else if row.group.is_some() && row.scope.is_some() {
            tr("Click to select the shapes in this group. Drag it into or out of a group.")
        } else {
            tr("Click to select, Ctrl+click to toggle, Shift+click for a range, double-click to rename. Drag it into or out of a group, or onto a layer.")
        };
        let tip = crate::shortcuts::platform(tip);
        format!("{}\n{what}\n{tip}", row.label)
    }

    fn object_menu(&mut self, ui: &mut Ui, row: &Row, line: &Line) {
        if ui.button(tr("Rename")).clicked() {
            self.rename = Some(self.rename_of(row, line));
            ui.close();
        }
        if let Some(g) = row.group {
            if g.linked() && ui.button(tr("Rename all copies")).clicked() {
                let part = self.d.parts.iter().find(|p| p.id == g.part);
                let name = part.map(|p| p.name.clone()).unwrap_or_default();
                self.rename = Some(RenameTarget::Group(line.key, g.part, name));
                ui.close();
            }
            if row.scope.is_none() {
                if ui.button(tr("Edit group")).clicked() {
                    self.action = Some(PanelAction::Edit(row.shapes[0]));
                    ui.close();
                }
                let skip = if row.skipped {
                    tr("Cut this group again")
                } else {
                    tr("Skip cutting")
                };
                if ui.button(skip).clicked() {
                    self.out
                        .push(Intent::Skip(row.shapes.clone(), !row.skipped));
                    ui.close();
                }
            }
        }
        if row.scope.is_some() && ui.button(tr("Take out of group")).clicked() {
            self.action = Some(PanelAction::OutOfGroup(row.shapes.clone()));
            ui.close();
        }
        if self.index.layers.len() > 1 {
            self.layer_choice(ui, row);
        }
        let above = hidden_above(row, line);
        let hide = if row.hidden { tr("Show") } else { tr("Hide") };
        let r = ui
            .add_enabled(above.is_none(), egui::Button::new(hide))
            .on_disabled_hover_text(above.unwrap_or_default());
        if self.says_every_copy(row, r).clicked() {
            self.hide(row);
            ui.close();
        }
        let above = lock_above(row, line);
        let lock = if row.locked { tr("Unlock") } else { tr("Lock") };
        let r = ui
            .add_enabled(above.is_none(), egui::Button::new(lock))
            .on_disabled_hover_text(above.unwrap_or_default());
        if self.says_every_copy(row, r).clicked() {
            self.out
                .push(Intent::Locked(row.shapes.clone(), !row.locked));
            ui.close();
        }
        let group = why::groups::group(self.d, self.sel).is_none();
        let ungroup = why::groups::ungroup(self.d, self.sel).is_none();
        if group || ungroup {
            ui.separator();
        }
        if group && ui.button(tr("Group")).clicked() {
            self.action = Some(PanelAction::Group);
            ui.close();
        }
        if ungroup && ui.button(tr("Ungroup")).clicked() {
            self.action = Some(PanelAction::Ungroup);
            ui.close();
        }
    }

    /// *Move to layer*: the selection when the row is in it, and of a group its shapes.
    fn layer_choice(&mut self, ui: &mut Ui, row: &Row) {
        let selected = self.index.selected(row, self.sel);
        let ids: Vec<ObjectId> = match selected {
            true => self.sel.iter().copied().collect(),
            false => row.shapes.clone(),
        };
        let here = row.layer.single().filter(|_| ids == row.shapes);
        crate::widgets::menu_button(ui, tr("Move to layer"), |ui| {
            let ids = objects::shapes_in(self.d, &ids);
            for l in &self.index.layers {
                let (id, name) = (l.layer.id, &l.layer.name);
                let why = match here == Some(id) {
                    true => Some(tr("Already on this layer")),
                    false => objects::layer_move_why(self.d, &ids, id).map(tr),
                };
                let name = match here == Some(id) {
                    true => tr_f("{name} (current layer)", &[("name", name)]),
                    false => name.clone(),
                };
                let r = ui
                    .add_enabled(why.is_none(), egui::Button::new(name))
                    .on_disabled_hover_text(why.unwrap_or_default());
                if r.clicked() || here != Some(id) && crate::app::blocked::tried(&r) {
                    self.action = Some(PanelAction::Move(ids.clone(), id));
                    ui.close();
                }
            }
        });
    }

    /// The row of the backdrop or the 3D model: a click unfolds its card.
    fn extra(&mut self, ui: &mut Ui, extra: Extra) {
        let (what, name, icon) = match (extra, &self.d.backdrop, &self.d.relief) {
            (Extra::Backdrop, Some(b), _) => (tr("Backdrop"), &b.name, Icon::Rect),
            (Extra::Model, _, Some(r)) => (tr("3D model"), &r.name, Icon::Relief),
            _ => return,
        };
        let backdrop = (self.d.backdrop.as_ref()).filter(|_| extra == Extra::Backdrop);
        let all = egui::Layout::left_to_right(egui::Align::Center);
        let row = Vec2::new(ui.available_width(), ROW_H);
        ui.push_id(("extra", what), |ui| {
            ui.allocate_ui_with_layout(row, all, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(21.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, ROW_H), Sense::hover());
                let hidden = backdrop.is_some_and(|b| !b.visible);
                let colour = icon_col(ui, hidden, false);
                paint_icon(ui.painter(), icon, rect.center(), colour, crate::theme::icon::INLINE);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.add_space(4.0);
                    if let Some(b) = backdrop {
                        let mut b = b.clone();
                        let tip = match b.locked {
                            true => tr("Unlock the picture: then you can drag it to move it and its corners to resize it"),
                            false => tr("Lock the picture so a drag does not move it"),
                        };
                        let lock = row_toggle_button(ui, Icon::Lock, b.locked, false, tip).clicked();
                        let (eye, tip) = match b.visible {
                            true => (Icon::Eye, tr("Hide the picture without removing it")),
                            false => (Icon::EyeOff, tr("Show the picture")),
                        };
                        let eye = row_toggle_button(ui, eye, !b.visible, false, tip).clicked();
                        b.locked ^= lock;
                        b.visible ^= eye;
                        if lock || eye {
                            self.out.push(Intent::Backdrop(b));
                        }
                    }
                    let w = Vec2::new(ui.available_width().max(50.0), ROW_H);
                    let r = ui.allocate_response(w, Sense::click());
                    let (text, weak) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
                    let colour = if hidden { weak } else { text };
                    text_line(ui, r.rect, (what, colour, false), (name, weak));
                    if r.on_hover_text(tr("Click for its size and place")).clicked() {
                        crate::widgets::unfold_section(ui.ctx(), "imports");
                    }
                });
            });
        });
    }
}

fn every_copy() -> &'static str {
    tr("It does so in every linked copy of the group.")
}

fn hidden_above(row: &Row, line: &Line) -> Option<&'static str> {
    if line.hidden {
        Some(tr("Hidden by its group; show the group to see it"))
    } else {
        (row.layer_hidden && !row.hidden)
            .then(|| tr("Hidden by its layer; show the layer to see it"))
    }
}

fn lock_above(row: &Row, line: &Line) -> Option<&'static str> {
    if line.locked {
        Some(tr("Locked by its group; unlock the group first"))
    } else if row.layer_locked && !row.locked {
        Some(match row.group.is_some() {
            true => tr("Something in this group is on a locked layer; unlock the layer first"),
            false => tr("Locked by its layer; unlock the layer first"),
        })
    } else {
        None
    }
}
