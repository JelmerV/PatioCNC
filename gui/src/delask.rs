//! The question before deleting shapes that operations cut: which operations lose them and how many shapes each keeps, with "Detach from
//! this operation" for each (the shapes stay, only that link goes) beside "Delete everywhere". Shapes no operation uses are deleted at once,
//! as before. Enter deletes, Esc keeps everything. What each operation loses is worked out in `patiocnc_core::deps`.
use crate::app::App;
use eframe::egui;
use patiocnc_core::deps;
use patiocnc_core::i18n::{tr, tr_n};
use patiocnc_core::selection::Selection;

impl App {
    /// True when the selection holds a shape of a Part that is not selected itself; the message bar then says where to delete it. It belongs
    /// to every instance, so it is deleted in the group editor.
    pub(crate) fn delete_refused(&mut self) -> bool {
        let stays =
            patiocnc_core::why::group_shape(self.doc.data(), self.doc.selection()).is_some();
        if stays {
            self.blocked(tr(
                "A shape in a group is deleted in the group itself: double-click the group in Design",
            ));
        }
        stays
    }

    /// Delete, as the Del key, the Edit menu and the selection's menu ask for it: asks first when operations use the shapes.
    pub fn request_delete(&mut self) {
        if self.doc.selection().is_empty() {
            return;
        }
        if self.delete_refused() {
            return;
        }
        let d = self.doc.data();
        let quiet = deps::impact(d, self.doc.selection()).is_empty()
            && deps::instance_impact(d, self.doc.selection()).is_empty();
        if quiet {
            self.delete_selection();
        } else {
            self.ui.delete_ask = Some(self.doc.selection().clone());
        }
    }
}

pub enum DelAction {
    Detached,
    Delete,
    /// What was clicked cannot be done, for this reason (translated).
    Blocked(&'static str),
}

pub fn window(
    ctx: &egui::Context,
    doc: &mut crate::app::Document,
    delete_ask: &mut Option<Selection>,
) -> Option<DelAction> {
    let asked = delete_ask.clone()?;
    // the question is about this selection: another one ends it
    if &asked != doc.selection() {
        *delete_ask = None;
        return None;
    }
    let impacts = deps::impact(doc.data(), &asked);
    // groups: what each operation keeps of their copies
    let placed = deps::instance_impact(doc.data(), &asked);
    let (enter, esc) = ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
        )
    });
    let mut detach: Option<patiocnc_core::ids::OperationId> = None;
    let mut blocked = None;
    let (mut delete, mut keep) = (enter, esc);
    let n = patiocnc_core::selection::unit_count(doc.data(), &asked);
    egui::Window::new("Delete shapes").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Delete shapes", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(440.0));
        if crate::csd::dialog_header(ui, &tr_n(n as u64, "Delete {n} object?", "Delete {n} objects?"), true) { keep = true; }
        // what is about to go, by name
        let rows: Vec<String> = patiocnc_core::objects::rows(doc.data()).into_iter().filter(|r| r.shapes.iter().any(|i| asked.contains(i))).map(|r| r.label).collect();
        let shown = if rows.len() > 4 { format!("{}, …", rows[..4].join(", ")) } else { rows.join(", ") };
        ui.add(egui::Label::new(egui::RichText::new(shown).strong()).wrap());
        ui.add_space(4.0);
        if impacts.is_empty() && placed.is_empty() {
            ui.label(tr("No operation uses them any more."));
        } else {
            ui.label(tr("These operations cut them:"));
            ui.add_space(2.0);
            let warn = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
            egui::Grid::new("delete_impacts").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                for im in &impacts {
                    let text = im.text();
                    if im.emptied() { ui.colored_label(warn, format!("• {text}")); } else { ui.label(format!("• {text}")); }
                    if ui.button(tr("Detach from this operation")).on_hover_text(tr("Keep the shapes, but take them out of this operation only; other operations keep them")).clicked() { detach = Some(im.op); }
                    ui.end_row();
                }
                for im in &placed {
                    ui.label(format!("• {}", im.text));
                    let why = tr("The other copies of this group would be taken out too: use Unlink on this one first.");
                    let button = ui.add_enabled(!im.linked, egui::Button::new(tr("Detach from this operation")))
                        .on_disabled_hover_text(why)
                        .on_hover_text(tr("Keep the shapes, but take them out of this operation only; other operations keep them"));
                    if button.clicked() { detach = Some(im.op); }
                    if crate::app::blocked::tried(&button) { blocked = Some(why); }
                    ui.end_row();
                }
            });
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let del = if impacts.is_empty() { tr("Delete") } else { tr("Delete everywhere") };
            if ui.add(crate::theme::components::danger(ui, del)).on_hover_text(tr("Delete the shapes; every operation that used them loses them (Enter)")).clicked() { delete = true; }
            if ui.button(if impacts.is_empty() { tr("Keep them") } else { tr("Cancel") }).on_hover_text(tr("Delete nothing (Esc)")).clicked() { keep = true; }
        });
    }));
    let mut act = blocked.map(DelAction::Blocked);
    if let Some(op) = detach {
        let shapes = deps::detachable(doc.data(), &asked);
        let r = patiocnc_core::commands::drawing::detach(doc, &shapes, op);
        if r.is_ok_and(|o| o.value && o.changed.any()) {
            act = Some(DelAction::Detached);
        }
    }
    if delete {
        *delete_ask = None;
        return Some(DelAction::Delete);
    }
    if keep {
        *delete_ask = None;
    }
    act
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::shapes;

    fn app() -> App {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
                shapes::new_circle([10.0, 10.0], 2.0, None),
            ];
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        a.edit(None, |d| {
            d.ops.clear();
        });
        let ids: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.edit(None, |d| {
            shapes::add_operation(d, &ids, patiocnc_core::opkind::OpKind::Outside);
        });
        a
    }

    #[test]
    fn deleting_used_shapes_asks_first_and_detaching_keeps_them() {
        let mut a = app();
        let op = a.doc.data().act.unwrap();
        let circle = a.doc.data().loops[1].id;
        a.doc.set_selection([circle].into_iter().collect());
        a.request_delete();
        assert_eq!(a.doc.data().loops.len(), 2, "nothing deleted yet");
        assert_eq!(a.ui.delete_ask, Some(a.doc.selection().clone()));
        // detach instead: the circle stays, out of the profile, and the question then offers a plain delete
        let sel = a.doc.selection().clone();
        assert!(a.edit(None, |d| deps::detach(d, &sel, op)));
        assert_eq!(a.doc.data().loops.len(), 2);
        assert!(!a
            .doc
            .data()
            .loops
            .iter()
            .find(|l| l.id == circle)
            .unwrap()
            .uses_operation(op));
        a.do_undo();
        assert!(
            a.doc
                .data()
                .loops
                .iter()
                .find(|l| l.id == circle)
                .unwrap()
                .uses_operation(op),
            "undo brings the link back"
        );
        // a shape no operation uses goes at once
        a.ui.delete_ask = None;
        a.edit(None, |d| {
            d.loops.push(shapes::new_point([5.0, 5.0], None));
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        let point = a.doc.data().loops[2].id;
        a.doc.set_selection([point].into_iter().collect());
        a.request_delete();
        assert!(a.ui.delete_ask.is_none());
        assert_eq!(a.doc.data().loops.len(), 2);
    }

    #[test]
    fn enter_deletes_everywhere_and_escape_keeps_everything() {
        let ctx = egui::Context::default();
        let key = |k| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut a = app();
        let rect = a.doc.data().loops[0].id;
        let circle = a.doc.data().loops[1].id;
        a.doc.set_selection([circle].into_iter().collect());
        a.request_delete();
        let _ = crate::headless::run_pass(
            &ctx,
            egui::RawInput {
                events: vec![key(egui::Key::Escape)],
                ..Default::default()
            },
            |ctx| {
                if let Some(DelAction::Delete) = window(ctx, &mut a.doc, &mut a.ui.delete_ask) {
                    a.delete_selection();
                }
            },
        );
        assert!(a.ui.delete_ask.is_none());
        assert_eq!(a.doc.data().loops.len(), 2);
        assert_eq!(
            *a.doc.selection(),
            [circle].into_iter().collect::<Selection>(),
            "Esc keeps the selection and every shape"
        );
        a.request_delete();
        let _ = crate::headless::run_pass(
            &ctx,
            egui::RawInput {
                events: vec![key(egui::Key::Enter)],
                ..Default::default()
            },
            |ctx| {
                if let Some(DelAction::Delete) = window(ctx, &mut a.doc, &mut a.ui.delete_ask) {
                    a.delete_selection();
                }
            },
        );
        assert_eq!(a.doc.data().loops.len(), 1);
        assert_eq!(
            a.doc.data().loops[0].id,
            rect,
            "Enter deletes the selected circle everywhere, the rectangle stays"
        );
    }

    #[test]
    fn deleting_an_instance_says_what_the_operations_keep_and_a_part_shape_is_left_to_the_part_editor(
    ) {
        let mut a = app();
        let all: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.doc.set_selection(all);
        a.make_part_from_selection();
        let first = a.selected_instance().unwrap();
        a.duplicate_linked();
        let second = a.selected_instance().unwrap();
        a.doc.set_selection([second].into_iter().collect());
        a.request_delete();
        assert_eq!(
            a.ui.delete_ask,
            Some(a.doc.selection().clone()),
            "the profile loses an instance: asked first"
        );
        assert_eq!(
            deps::instance_impact(a.doc.data(), a.doc.selection()),
            vec![deps::GroupImpact {
                op: a.doc.data().ops[0].id,
                text: "Profile outside loses 1 group (1 remain)".to_string(),
                linked: true,
            }]
        );
        a.ui.delete_ask = None;
        // a feature of the Part (picked in Operations) is not deleted: the note says where
        let shape = a.doc.data().parts[0].loops[0].id;
        a.doc.set_selection([shape].into_iter().collect());
        a.request_delete();
        assert!(
            a.ui.delete_ask.is_none()
                && a.ui
                    .error
                    .as_deref()
                    .is_some_and(|n| n.contains("in the group itself"))
        );
        assert_eq!(a.doc.data().parts[0].loops.len(), 2);
        let _ = first;
    }
}
