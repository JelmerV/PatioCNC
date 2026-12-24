//! Destination-layer prompt when grouping objects that span multiple layers.
//! Never silently reassigns geometry to another layer; lets the user pick the group's layer explicitly
//! and commits the grouping and layer placement as one undo step.
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::LayerId;
use patiocnc_core::selection::Selection;
use patiocnc_core::{objects, selection};

/// Pending cross-layer grouping request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupAsk {
    pub shapes: Selection,
    pub target: LayerId,
}

/// Shows the cross-layer group dialog when open. Returns the new group selection when confirmed.
pub fn window(
    ctx: &egui::Context,
    doc: &mut crate::app::Document,
    ask: &mut Option<GroupAsk>,
) -> Option<Selection> {
    let mut current = ask.clone()?;
    if &current.shapes != doc.selection() || !selection::can_group(doc.data(), &current.shapes) {
        *ask = None;
        return None;
    }
    let involved = selection::group_layers(doc.data(), &current.shapes);
    if involved.len() <= 1 {
        *ask = None;
        return None;
    }
    let all_layers = doc.data().all_layers();
    if !all_layers.iter().any(|l| l.id == current.target) {
        current.target = involved.first().copied().unwrap_or(LayerId::FIRST);
    }
    let involved_names: Vec<String> = all_layers
        .iter()
        .filter(|l| involved.contains(&l.id))
        .map(|l| l.name.clone())
        .collect();
    let ids: Vec<_> = current.shapes.iter().copied().collect();
    let movable = objects::layer_move_sources(doc.data(), &ids).is_some();
    let (enter, esc) = ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
        )
    });
    let (mut confirm, mut cancel) = (enter, esc);

    egui::Window::new("Group across layers")
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .movable(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .current_pos(crate::csd::spot(
            ctx,
            "Group across layers",
            ctx.content_rect().center(),
        ))
        .show(ctx, crate::csd::trapped(|ui| {
            ui.set_width(crate::csd::dialog_w(400.0));
            if crate::csd::dialog_header(ui, tr("Group across layers"), true) { cancel = true; }
            ui.add_space(4.0);
            ui.add(egui::Label::new(tr_f(
                "The selected objects are on different layers ({layers}). Choose which layer the group should belong to:",
                &[("layers", &involved_names.join(", "))],
            )).wrap());
            ui.add_space(8.0);
            egui::ScrollArea::vertical().id_salt("group_layer_pick").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                for l in &all_layers {
                    ui.horizontal(|ui| {
                        let c = l.rgb().unwrap_or([0x80, 0x80, 0x80]);
                        let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                        ui.painter().rect_filled(dot_rect.shrink(1.0), crate::theme::radius::S, egui::Color32::from_rgb(c[0], c[1], c[2]));
                        let label = if involved.contains(&l.id) {
                            l.name.clone()
                        } else {
                            tr_f("{name} (other layer)", &[("name", &l.name)])
                        };
                        let enabled = movable && objects::layer_accepts_objects(doc.data(), l.id);
                        if crate::theme::components::input_scope(ui, |ui| ui.add_enabled(enabled, egui::RadioButton::new(current.target == l.id, label)).on_disabled_hover_text(tr(crate::layers::MOVE_UNAVAILABLE)))
                            .clicked()
                        {
                            current.target = l.id;
                            confirm = false;
                        }
                    });
                }
            });
            let can_move = movable && objects::layer_accepts_objects(doc.data(), current.target);
            let mut changes = Vec::new();
            if can_move && doc.data().ops.iter().any(|o| !o.p.layers.is_empty()) {
                let mut after = doc.data().clone();
                if objects::move_to_layer(&mut after, &ids, current.target) {
                    changes = objects::assignment_changes(doc.data(), &after);
                }
            }
            crate::layers::machining_changes(ui, doc.data(), &changes);
            confirm &= can_move && changes.is_empty();
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(can_move, crate::theme::components::primary(ui, tr("Group")))
                    .on_disabled_hover_text(tr(crate::layers::MOVE_UNAVAILABLE))
                    .on_hover_text(tr("Move the selected objects to this layer and group them"))
                    .clicked()
                {
                    confirm = true;
                }
                if ui.button(tr("Cancel")).on_hover_text(tr("Keep the objects ungrouped on their layers (Esc)")).clicked() {
                    cancel = true;
                }
            });
        }));

    if confirm {
        let shapes = current.shapes.clone();
        let target = current.target;
        *ask = None;
        let r = patiocnc_core::commands::drawing::group_on_layer(doc, &shapes, target);
        return r.ok().and_then(|o| o.value);
    }
    if cancel {
        *ask = None;
        return None;
    }
    *ask = Some(current);
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use patiocnc_core::shapes;

    #[test]
    fn cross_layer_grouping_shows_machining_changes_before_applying() {
        let mut a = App::new(None);
        let target = a.edit(None, |d| {
            d.loops = vec![
                shapes::new_circle([10.0, 10.0], 4.0, None),
                shapes::new_circle([30.0, 10.0], 4.0, None),
            ];
            patiocnc_core::ids::normalize(d);
            let target = d.add_layer("Cut");
            d.loops[1].lay = Some(target);
            let selected = [d.loops[1].id].into_iter().collect();
            shapes::add_operation(d, &selected, patiocnc_core::opkind::OpKind::Outside);
            d.loops[1].ops.clear();
            d.ops[0].p.layers = vec![target];
            target
        });
        let ids = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.doc.set_selection(ids);
        a.group_selection();
        a.ui.group_ask.as_mut().unwrap().target = target;
        let ctx = egui::Context::default();
        let draw = |a: &mut App, events| {
            crate::headless::run_pass(
                &ctx,
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    window(ctx, &mut a.doc, &mut a.ui.group_ask);
                },
            )
        };
        let _ = draw(
            &mut a,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(a.doc.data().loops.iter().all(|l| l.ug.is_none()));
        let frame = draw(&mut a, vec![]);
        assert!(frame
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text().contains("gains 1 machining shape"))));
        let group = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Group" => {
                    Some(t.pos + t.galley.size() / 2.0)
                }
                _ => None,
            })
            .unwrap();
        let _ = draw(&mut a, vec![egui::Event::PointerMoved(group)]);
        for pressed in [true, false] {
            let _ = draw(
                &mut a,
                vec![egui::Event::PointerButton {
                    pos: group,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert!(a.ui.group_ask.is_none());
        assert!(a
            .doc
            .data()
            .loops
            .iter()
            .all(|l| l.lay == Some(target) && l.ug.is_some()));
    }

    #[test]
    fn cross_layer_grouping_prompts_and_groups_on_chosen_layer_with_single_undo() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![
                shapes::new_circle([10.0, 10.0], 4.0, None),
                shapes::new_circle([30.0, 10.0], 4.0, None),
            ];
            patiocnc_core::ids::normalize(d);
        });
        let lay2 = a.edit(None, |d| d.add_layer("Layer 2"));
        a.edit(None, |d| {
            d.loops[1].lay = Some(lay2);
        });
        let ids: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.doc.set_selection(ids.clone());

        a.group_selection();
        // Must NOT silently group or move shapes yet
        assert!(
            a.ui.group_ask.is_some(),
            "cross-layer group opens destination-layer prompt"
        );
        assert!(a.doc.data().loops.iter().all(|l| l.ug.is_none()));
        assert_eq!(
            a.doc.data().layer_of(&a.doc.data().loops[0]),
            LayerId::FIRST
        );
        assert_eq!(a.doc.data().layer_of(&a.doc.data().loops[1]), lay2);

        // Choose Layer 2 and press Enter
        if let Some(ask) = a.ui.group_ask.as_mut() {
            ask.target = lay2;
        }
        let ctx = egui::Context::default();
        let mut out = None;
        let _ = crate::headless::run_pass(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                out = window(ctx, &mut a.doc, &mut a.ui.group_ask);
            },
        );
        assert_eq!(out, Some(ids));
        assert!(a.ui.group_ask.is_none());
        assert!(
            a.doc.data().loops[0].ug.is_some()
                && a.doc.data().loops[0].ug == a.doc.data().loops[1].ug
        );
        assert_eq!(a.doc.data().layer_of(&a.doc.data().loops[0]), lay2);
        assert_eq!(a.doc.data().layer_of(&a.doc.data().loops[1]), lay2);

        // Single undo restores both ungrouped state and original layers
        a.do_undo();
        assert!(a.doc.data().loops.iter().all(|l| l.ug.is_none()));
        assert_eq!(
            a.doc.data().layer_of(&a.doc.data().loops[0]),
            LayerId::FIRST
        );
        assert_eq!(a.doc.data().layer_of(&a.doc.data().loops[1]), lay2);
    }
}
