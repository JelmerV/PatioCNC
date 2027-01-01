//! Numeric selection edits use the same anchored box and document command as
//! dragging on the drawing. Part instances translate together but have no scale.
use super::imports::text_actions;
use crate::app::{
    actions::{action, ActionId},
    App,
};
use crate::csd::ShowFollowing;
use crate::fields::{number::len_kind as len, row::Section};
use eframe::egui::{self, Ui};
use patiocnc_core::commands::modify::{selection_bar_frame, BarEdit};
use patiocnc_core::i18n::{tr, tr_n};
use patiocnc_core::{objects, parts, selection};

enum BoxChange {
    Move(f64, f64),
    Fit([f64; 4], [f64; 4]),
}

#[allow(clippy::too_many_arguments)] // the selection's box and what may be done with it
fn box_fields(
    ui: &mut Ui,
    canvas: &mut crate::app::CanvasState,
    sel: &selection::Selection,
    b: [f64; 4],
    zero: (f64, f64),
    has_instance: bool,
    fixed: Option<&'static str>,
    keeps_size: Option<&'static str>,
) -> Option<BoxChange> {
    ui.horizontal_wrapped(|ui| {
        ui.strong(tr("Position"));
        crate::widgets::anchor_picker(ui, &mut canvas.selection_anchor);
    });

    let anchor = canvas.selection_anchor;
    let [ax, ay] = selection::anchor_position(b, anchor);
    let (mut x, mut y) = (ax - zero.0, ay - zero.1);
    let (ow, oh) = (b[2] - b[0], b[3] - b[1]);
    let (mut w, mut h) = (ow, oh);
    let blocked = fixed.map(tr);
    let sized = fixed.or(keeps_size).map(tr);
    let rows = Section::new(("shape_box", &sel))
        .number("shape_x", "X", len(-100000., 100000.), &mut x)
        .off(blocked)
        .number("shape_y", "Y", len(-100000., 100000.), &mut y)
        .beside()
        .off(blocked)
        .number("shape_w", tr("Width"), len(0.01, 100000.), &mut w)
        .off(sized)
        .number("shape_h", tr("Height"), len(0.01, 100000.), &mut h)
        .beside()
        .off(sized)
        .check(
            "ratio",
            tr("Keep proportions"),
            &mut canvas.selection_aspect_lock,
        )
        .off(sized);
    let changes = rows.show(ui);
    if fixed.is_none()
        && ["shape_x", "shape_y", "shape_w", "shape_h"]
            .iter()
            .any(|key| changes.changed(*key))
    {
        if has_instance && !(changes.changed("shape_w") || changes.changed("shape_h")) {
            return Some(BoxChange::Move(x + zero.0 - ax, y + zero.1 - ay));
        }
        if canvas.selection_aspect_lock {
            if changes.changed("shape_w") && ow > 1e-9 {
                h = w * oh / ow;
            }
            if changes.changed("shape_h") && oh > 1e-9 {
                w = h * ow / oh;
            }
        }
        return Some(BoxChange::Fit(
            b,
            selection::bbox_from_anchor(
                [x + zero.0, y + zero.1],
                [w.max(0.01), h.max(0.01)],
                anchor,
            ),
        ));
    }
    None
}

fn name_field(
    ui: &mut Ui,
    row: &objects::Row,
    data: &patiocnc_core::model::ProjectData,
    sel: &selection::Selection,
) -> Option<(Vec<patiocnc_core::ids::ObjectId>, String)> {
    let mut renamed = None;
    // Row labels are trimmed for display. Keep the actual value while typing,
    // including the space before the next word. An older group may still
    // hold its name on a member other than the first.
    let mut name = if row.group.is_some() {
        data.instances
            .iter()
            .find(|i| sel.contains(&i.id))
            .map(|i| i.name.clone())
    } else {
        data.loops
            .iter()
            .find(|l| sel.contains(&l.id) && !l.name.trim().is_empty())
            .map(|l| l.name.clone())
    }
    .unwrap_or_default();
    let tip = tr("A name for this object, such as Outer edge or Mounting holes: the object list and the history use it");
    ui.horizontal(|ui| {
        ui.weak(tr("Name"));
        let response = crate::theme::components::field(
            ui,
            egui::TextEdit::singleline(&mut name)
                .id_salt(("shape_name", &row.shapes))
                .hint_text(row.label.as_str())
                .desired_width((ui.available_width() - ui.spacing().button_padding.x * 2.).max(0.)),
        );
        if response.on_hover_text(tip).changed() {
            renamed = Some((row.shapes.clone(), name));
        }
    });

    renamed
}

fn layer_field(
    ui: &mut Ui,
    data: &patiocnc_core::model::ProjectData,
    sel: &selection::Selection,
    objects: &objects::ObjectIndex,
) -> Option<patiocnc_core::ids::LayerId> {
    let mut move_to = None;
    let mut layers = (data.loops.iter())
        .chain(data.parts.iter().flat_map(|p| &p.loops))
        .filter(|l| sel.contains(&l.id))
        .map(|l| data.layer_of(l));
    if let Some(first) = layers.next() {
        let current = layers.all(|id| id == first).then_some(first);
        let label = current
            .and_then(|id| objects.layer_names.get(&id))
            .map_or_else(|| tr("Mixed"), String::as_str);
        let all = data.all_layers();
        let ids: Vec<_> = sel.iter().copied().collect();
        let why = objects::layer_move_sources(data, &ids).err();
        ui.horizontal(|ui| {
            ui.weak(tr("Layer"));
            let width = ui.available_width() - crate::theme::space::S;
            if all.len() > 1 && why.is_none() {
                egui::ComboBox::from_id_salt("selection_layer")
                    .width(width)
                    .selected_text(crate::widgets::combo_elide(ui, label, width))
                    .show_ui(ui, |ui| {
                        for layer in all {
                            let why = objects::layer_move_why(data, &ids, layer.id);
                            let button =
                                egui::Button::selectable(Some(layer.id) == current, layer.name);
                            let r = ui
                                .add_enabled(why.is_none(), button)
                                .on_disabled_hover_text(why.map_or("", tr));
                            // a greyed out one says why
                            if crate::app::blocked::tried(&r)
                                || r.clicked() && Some(layer.id) != current
                            {
                                move_to = Some(layer.id);
                            }
                        }
                    });
            } else {
                let r = ui.add(egui::Label::new(label).truncate());
                match why.filter(|_| all.len() > 1) {
                    Some(why) => r.on_hover_text(tr(why)),
                    None => r.on_hover_text(label),
                };
            }
        });
    }

    move_to
}

fn form() -> egui::Id {
    egui::Id::unique("shape_form")
}

/// Takes the keyboard to the width of what is selected, or to its first field that can be typed in, once the form is drawn.
pub fn type_width(ctx: &egui::Context) {
    let rows = ["shape_w", "shape_x"].map(egui::Id::unique);
    crate::fields::row::focus::want(ctx, form(), rows.to_vec());
}

impl App {
    pub(super) fn shape_inspector(&mut self, ui: &mut Ui) {
        let mut info = self.sel_info();
        if info.valid_sel_count != self.doc.selection().len() {
            let live = patiocnc_core::ids::all_ids(self.doc.data());
            self.doc.sel_mut().retain(|id| live.contains(id));
            if self.doc.selection().is_empty() {
                return;
            }
            info = self.sel_info();
        }
        let sel = self.doc.selection().clone();
        let data = self.doc.data();
        let objects = crate::objlist::object_index(ui, data, self.doc.edit_ver());
        let single = info.single_unit.as_ref().and_then(|(unit, _)| {
            objects
                .rows
                .iter()
                .find(|r| r.scope.is_none() && r.shapes == *unit)
        });
        if let Some(row) = single {
            ui.add(egui::Label::new(egui::RichText::new(&row.label).heading()).truncate())
                .on_hover_text(&row.label);
            let mut description = row.kind.clone();
            if row.group.is_none() {
                let name = row
                    .layer
                    .single()
                    .and_then(|id| objects.layer_names.get(&id))
                    .map_or_else(|| tr("Mixed"), String::as_str);
                description.push_str(" · ");
                description.push_str(name);
            }
            ui.add(egui::Label::new(egui::RichText::new(&description).weak()).truncate())
                .on_hover_text(description);
        } else if let Some(label) = parts::feature_label(data, &sel)
            .filter(|_| info.group_count == 0 && !data.loops.iter().any(|l| sel.contains(&l.id)))
        {
            ui.heading(label);
        } else {
            let n = info.obj_count as u64;
            ui.heading(match info.group_count {
                0 => tr_n(n, "{n} shape", "{n} shapes"),
                g if g == info.obj_count => tr_n(n, "{n} group", "{n} groups"),
                _ => tr_n(n, "{n} object", "{n} objects"),
            });
        }
        let has_instance = data.instances.iter().any(|i| sel.contains(&i.id));
        let mut edit = BarEdit::default();
        let mut goto = None;
        let mut add = false;
        let mut move_to = None;
        let zero = self.sheet().work_zero();
        let mut instance_delta = None;
        let mut drawn = None;
        let selected_text = self.selected_text();
        let mut text_action = None;
        let mut request = None;
        let actions: Vec<_> = [ActionId::EditGroup, ActionId::Unlink, ActionId::EditFeature]
            .into_iter()
            .filter(|&id| (action(id).why)(self).is_none())
            .collect();
        egui::ScrollArea::vertical()
            .id_salt("shape_properties")
            .auto_shrink([false, false])
            .show_following(ui, |ui| {
                crate::fields::row::focus::begin(ui.ctx(), form());
                if let Some(b) = info.shown_bbox {
                    match box_fields(
                        ui,
                        &mut self.canvas,
                        &sel,
                        b,
                        zero,
                        has_instance,
                        info.fixed,
                        info.keeps_size,
                    ) {
                        Some(BoxChange::Move(dx, dy)) => instance_delta = Some((dx, dy)),
                        Some(BoxChange::Fit(old, new)) => edit.fit = Some((old, new)),
                        None => {}
                    }
                }
                crate::fields::row::focus::finish(ui);
                drawn = super::drawn::fields(ui, data, &sel);
                if let Some(row) = single {
                    edit.name = name_field(ui, row, data, &sel);
                }
                if !has_instance {
                    move_to = layer_field(ui, data, &sel, &objects);
                }
                if selected_text.is_some() {
                    text_action = text_actions(ui, info.locked);
                }
                ui.horizontal_wrapped(|ui| {
                    for id in actions {
                        let a = action(id);
                        if ui.button(tr(a.label)).clicked() {
                            request = Some(id);
                        }
                    }
                });
                ui.separator();
                let usage = crate::usedby::row(ui, data, &sel);
                edit.link = usage.action;
                goto = usage.navigate;
                add = usage.add;
            });
        if let Some(value) = drawn {
            self.type_drawn_value(&sel, value);
        }
        if let Some((dx, dy)) = instance_delta {
            let result = patiocnc_core::commands::drag_selection(&mut self.doc, &sel, dx, dy);
            self.command(result);
        }
        if let Some((old, new)) = edit.fit.take_if(|_| has_instance) {
            let start = self.doc.edit_snapshot();
            let r =
                patiocnc_core::commands::groups::resize_drag(&mut self.doc, &start, &sel, old, new);
            self.group_command(r);
        }
        if edit.fit.is_some() || edit.name.is_some() || edit.link.is_some() {
            let result = selection_bar_frame(&mut self.doc, &sel, edit);
            self.command(result);
        }
        if let Some(target) = move_to {
            self.move_selection_to_layer(target);
        }
        if let (Some(id), Some(act)) = (selected_text, text_action) {
            self.ui.step = crate::app::Step::Design;
            match act {
                super::GroupAct::EditText => self.edit_text(id),
                super::GroupAct::ToOutlines => self.text_to_outlines(id),
                _ => {}
            }
        }
        if let Some(id) = request {
            self.run_action(ui.ctx(), id);
        }
        if let Some(id) = goto {
            self.inspect_operation(ui.ctx(), id);
        }
        if add {
            self.request_gallery(ui.ctx());
        }
    }
}

#[cfg(test)]
fn field_rect(ctx: &egui::Context, key: &str) -> egui::Rect {
    let id = crate::fields::row::drawn_at(egui::Id::unique(key));
    ctx.data(|d| d.get_temp::<(egui::Rect, Option<egui::Rect>)>(id))
        .expect("selection field was drawn")
        .0
}

#[cfg(test)]
mod aspect_field_tests {
    use super::*;
    use eframe::egui::{Modifiers, PointerButton, Pos2, Rect, Vec2};
    use patiocnc_core::shapes;
    #[test]
    fn locked_width_and_height_fields_preserve_the_selection_ratio() {
        for (label, anchor) in [("W", 0), ("H", 0), ("W", 4), ("H", 4), ("W", 8), ("H", 8)] {
            let ctx = egui::Context::default();
            let mut a = App::new(None);
            a.edit(None, |d| {
                d.loops = vec![shapes::new_rect([10.0, 20.0], [50.0, 40.0], 0.0, None)];
            });
            let first = a.doc.data().loops[0].id;
            a.doc.set_selection([first].into_iter().collect());
            a.canvas.selection_aspect_lock = true;
            a.canvas.selection_anchor = anchor;
            let mut point = None;
            for n in 0..6 {
                let events = if n >= 4 {
                    vec![
                        egui::Event::PointerMoved(point.unwrap()),
                        egui::Event::PointerButton {
                            pos: point.unwrap(),
                            button: PointerButton::Primary,
                            pressed: n == 4,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                } else {
                    vec![]
                };
                let _ = crate::headless::run_ui(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1000.0, 800.0),
                        )),
                        time: Some(n as f64 * 0.1),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(crate::RIGHT_W - 16.);
                        a.shape_inspector(ui);
                    },
                );

                let key = if label == "W" { "shape_w" } else { "shape_h" };
                let field = field_rect(&ctx, key);
                point = Some(egui::pos2(field.right() - 7., field.top() + 5.));
            }
            let b = shapes::bbox(&a.doc.data().loops[0]).unwrap();
            assert_eq!(
                patiocnc_core::selection::anchor_position(b, anchor),
                patiocnc_core::selection::anchor_position([10.0, 20.0, 50.0, 40.0], anchor)
            );
            assert!(
                (b[2] - b[0]) > 40.0,
                "{label}: arrow must resize the shape: {b:?}"
            );
            assert!(((b[2] - b[0]) / (b[3] - b[1]) - 2.0).abs() < 0.001, "{b:?}");
        }
    }
}

#[cfg(test)]
mod numeric_cancel_tests {
    use super::*;
    use eframe::egui::{Modifiers, PointerButton, Pos2, Rect, Vec2};
    use patiocnc_core::shapes;
    #[test]
    fn inspector_escape_keeps_selection_and_restores_geometry() {
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        app.edit(None, |d| {
            d.loops = vec![shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, None)]
        });
        let first = app.doc.data().loops[0].id;
        app.doc.sel_mut().insert(first);
        let mut time = 0.0;
        let mut frame = |events| {
            time += 0.1;
            let _ = crate::headless::run_ui(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    crate::canvas::handle_keys(ui.ctx(), &mut app);
                    ui.set_width(crate::RIGHT_W - 16.);
                    app.shape_inspector(ui);
                },
            );

            field_rect(&ctx, "shape_x").center()
        };
        for _ in 0..4 {
            frame(vec![]);
        }
        let p = frame(vec![]);
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        for _ in 0..3 {
            frame(vec![]);
        }
        frame(vec![egui::Event::Text("(80-2*6)/3".into())]);
        for key in [egui::Key::ArrowUp, egui::Key::Escape] {
            frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
        assert_eq!(app.doc.selection().len(), 1);
        assert_eq!(
            shapes::bbox(&app.doc.data().loops[0]).unwrap(),
            [20.0, 20.0, 80.0, 60.0]
        );
    }
}

#[cfg(test)]
mod group_shape_tests {
    use super::*;
    use eframe::egui::{Modifiers, PointerButton, Pos2, Rect, Vec2};
    use patiocnc_core::selection::Selection;
    use patiocnc_core::shapes;

    /// Presses the arrow of each field with a loose shape and a group (`whole`) or the shape in it selected, and says which of them
    /// changed the drawing.
    fn dragged(whole: bool, linked: bool) -> Vec<&'static str> {
        let mut changed = vec![];
        for key in ["shape_x", "shape_y", "shape_w", "shape_h"] {
            let ctx = egui::Context::default();
            let mut app = App::new(None);
            app.edit(None, |d| {
                let rect = |x: f64| shapes::new_rect([x, 20.0], [x + 40.0, 40.0], 0.0, None);
                d.loops = vec![rect(20.0), rect(100.0)];
                patiocnc_core::ids::normalize(d);
            });
            let ids: Vec<_> = app.doc.data().loops.iter().map(|l| l.id).collect();
            let inst = app
                .edit(None, |d| {
                    parts::make_part(d, &Selection::from([ids[1]]), "")
                })
                .expect("a group");
            if linked {
                let one = Selection::from([inst]);
                patiocnc_core::commands::groups::duplicate_linked(&mut app.doc, &one, [0.0, 50.0])
                    .unwrap();
            }
            let other = if whole { inst } else { ids[1] };
            app.ui.step = crate::app::Step::Operations;
            app.doc.set_selection(Selection::from([ids[0], other]));
            let before = app.doc.data().clone();
            let mut at: Option<Pos2> = None;
            for n in 0..6 {
                let mut events = vec![];
                if let Some(pos) = at {
                    events.push(egui::Event::PointerMoved(pos));
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: n == 4,
                        modifiers: Modifiers::NONE,
                    });
                }
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                    time: Some(n as f64 * 0.1),
                    events,
                    ..Default::default()
                };
                let _ = crate::headless::run_ui(&ctx, input, |ui| {
                    ui.set_width(crate::RIGHT_W - 16.);
                    app.shape_inspector(ui);
                });
                if n == 3 {
                    // a group with linked copies has no size fields
                    if linked && !matches!(key, "shape_x" | "shape_y") {
                        break;
                    }
                    let field = field_rect(&ctx, key);
                    at = Some(egui::pos2(field.right() - 7., field.top() + 5.));
                }
            }
            if app.doc.data() != &before {
                changed.push(key);
            }
        }
        changed
    }

    #[test]
    fn the_fields_do_not_leave_a_shape_of_a_group_behind() {
        let all = ["shape_x", "shape_y", "shape_w", "shape_h"];
        assert_eq!(dragged(true, false), all, "a whole group");
        assert_eq!(dragged(true, true), all[..2], "with a linked copy");
        assert!(dragged(false, false).is_empty());
    }
}
