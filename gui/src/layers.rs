//! What a layer edit asks and says. The layers themselves are listed in `objlist/layers.rs`.
//! A layer only organizes the drawing. Hiding one hides its shapes from the canvas (they cannot be picked either), but
//! operations still cut them; locking one keeps its shapes where they are.
use eframe::egui;
use patiocnc_core::i18n::{n_, tr, tr_nf};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::objects;

pub const HIDDEN_TIP: &str = n_("Hides this layer from the drawing. Operations still cut its shapes: the eye changes what you see, never what is cut.");

/// What is on a layer, by layer id: a line of text or a group counts once (matching the unified Objects tree).
#[cfg(test)]
pub fn count(d: &ProjectData, id: patiocnc_core::ids::LayerId) -> usize {
    let index = objects::ObjectIndex::new(d);
    let row = index.layers.iter().find(|l| l.layer.id == id);
    row.map_or(0, |l| l.count)
}

#[derive(Clone)]
pub enum LayerEdit {
    Move(Vec<ObjectId>, patiocnc_core::ids::LayerId),
    Delete(patiocnc_core::ids::LayerId),
}

impl LayerEdit {
    /// Makes the change as one step.
    fn run(&self, doc: &mut crate::app::Document) -> Option<patiocnc_core::document::Changed> {
        let r = match self {
            Self::Move(ids, target) => {
                patiocnc_core::commands::project::move_to_layer(doc, ids, *target)
            }
            Self::Delete(id) => patiocnc_core::commands::project::delete_layer(doc, *id),
        };
        r.ok().map(|o| o.changed)
    }

    fn apply(&self, d: &mut ProjectData) -> bool {
        match self {
            Self::Move(ids, target) => objects::move_to_layer(d, ids, *target),
            Self::Delete(id) => objects::delete_layer(d, *id),
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Move(..) => tr("Move to layer"),
            Self::Delete(_) => tr("Delete layer"),
        }
    }
}

pub struct LayerAsk {
    edit: LayerEdit,
    version: u64,
    changes: Vec<(patiocnc_core::ids::OperationId, usize, usize)>,
}

pub fn machining_changes(
    ui: &mut egui::Ui,
    d: &ProjectData,
    changes: &[(patiocnc_core::ids::OperationId, usize, usize)],
) {
    if changes.is_empty() {
        return;
    }
    ui.label(tr("Machining assignments will change."));
    egui::ScrollArea::vertical()
        .id_salt("layer_machining_changes")
        .max_height(160.0)
        .show(ui, |ui| {
            for &(id, added, removed) in changes {
                let Some((index, op)) = d.ops.iter().enumerate().find(|(_, op)| op.id == id) else {
                    continue;
                };
                let name = format!("{}. {}", index + 1, objects::operation_name(op));
                if added > 0 {
                    ui.label(tr_nf(
                        added as u64,
                        "{operation} gains {n} machining shape",
                        "{operation} gains {n} machining shapes",
                        &[("operation", &name)],
                    ));
                }
                if removed > 0 {
                    ui.label(tr_nf(
                        removed as u64,
                        "{operation} loses {n} machining shape",
                        "{operation} loses {n} machining shapes",
                        &[("operation", &name)],
                    ));
                }
            }
        });
}

impl crate::app::App {
    /// Puts the selected shapes (expanded to whole selection units) on a layer (one undo step).
    pub fn move_selection_to_layer(&mut self, id: patiocnc_core::ids::LayerId) {
        let sel = self.doc.selection().iter().copied().collect();
        self.edit_layer(LayerEdit::Move(sel, id));
    }

    /// Moves objects to a layer or deletes one. What cannot move says why, and what changes its layer in linked copies says so.
    pub fn edit_layer(&mut self, edit: LayerEdit) {
        let before = self.doc.data();
        if let LayerEdit::Move(ids, target) = &edit {
            if let Some(why) = objects::layer_move_why(before, ids, *target) {
                self.blocked(tr(why));
                return;
            }
        }
        if before.ops.iter().all(|o| o.p.layers.is_empty()) {
            self.run_layer_edit(&edit);
            return;
        }
        let mut after = before.clone();
        if !edit.apply(&mut after) {
            return;
        }
        let changes = objects::assignment_changes(before, &after);
        if changes.is_empty() {
            self.run_layer_edit(&edit);
        } else {
            self.ui.layer_ask = Some(LayerAsk {
                edit,
                version: self.doc.edit_ver(),
                changes,
            });
        }
    }

    fn run_layer_edit(&mut self, edit: &LayerEdit) {
        let Some(c) = edit.run(&mut self.doc) else {
            return;
        };
        self.after_edit(&c);
        if let LayerEdit::Move(ids, _) = edit {
            if c.any() && objects::in_linked_copies(self.doc.data(), ids) {
                self.say(
                    crate::app::Level::Info,
                    tr("The shapes changed layer in every linked copy of their group.").into(),
                );
            }
        }
    }

    pub fn layer_edit_window(&mut self, ctx: &egui::Context) {
        let Some(ask) = self.ui.layer_ask.take() else {
            return;
        };
        if ask.version != self.doc.edit_ver() {
            return;
        }
        let mut accept = false;
        let mut cancel = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        egui::Window::new("layer_edit_confirmation")
            .frame(crate::csd::dialog_frame(ctx))
            .constrain_to(crate::csd::dialog_bounds(ctx))
            .title_bar(false)
            .collapsible(false)
            .movable(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .current_pos(crate::csd::spot(
                ctx,
                "layer_edit_confirmation",
                ctx.content_rect().center(),
            ))
            .show(
                ctx,
                crate::csd::trapped(|ui| {
                    ui.set_width(crate::csd::dialog_w(400.0));
                    cancel |= crate::csd::dialog_header(ui, ask.edit.label(), true);
                    machining_changes(ui, self.doc.data(), &ask.changes);
                    ui.add_space(8.0);
                    let apply = crate::theme::components::primary(ui, tr("Apply"));
                    let pressed = crate::csd::footer(ui, apply, None, tr("Cancel"));
                    accept = pressed.go;
                    cancel |= pressed.leave;
                }),
            );
        if accept && !cancel {
            self.run_layer_edit(&ask.edit);
        } else if !cancel {
            self.ui.layer_ask = Some(ask);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use patiocnc_core::shapes;

    fn app() -> App {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None),
                shapes::new_rect([50.0, 10.0], [70.0, 30.0], 0.0, None),
            ];
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        a
    }

    #[test]
    fn move_with_machining_changes_waits_for_confirmation_and_undoes_in_one_step() {
        let mut a = app();
        let id = a.doc.data().loops[0].id;
        let target = a.edit(None, |d| {
            let old = d.add_layer("Old machining");
            d.loops[0].lay = Some(old);
            let target = d.add_layer("New machining");
            let ids = [id].into_iter().collect();
            for layer in [old, target] {
                patiocnc_core::shapes::add_operation(
                    d,
                    &ids,
                    patiocnc_core::opkind::OpKind::Outside,
                );
                let op = d.ops.last_mut().unwrap();
                op.p.layers = vec![layer];
                d.loops[0].ops.clear();
            }
            target
        });
        let before = a.doc.data().clone();
        a.doc.set_selection([id].into());
        a.move_selection_to_layer(target);
        assert_eq!(a.doc.data(), &before);
        let ask = a.ui.layer_ask.as_ref().unwrap();
        assert_eq!(
            ask.changes,
            [(before.ops[0].id, 0, 1), (before.ops[1].id, 1, 0)]
        );

        let ctx = egui::Context::default();
        let draw = |a: &mut App, events| {
            crate::headless::run_pass(
                &ctx,
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| a.layer_edit_window(ctx),
            )
        };
        let _ = draw(&mut a, vec![]);
        let frame = draw(&mut a, vec![]);
        let apply = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Apply" => {
                    Some(t.pos + t.galley.size() / 2.0)
                }
                _ => None,
            })
            .unwrap();
        let _ = draw(&mut a, vec![egui::Event::PointerMoved(apply)]);
        for pressed in [true, false] {
            let _ = draw(
                &mut a,
                vec![egui::Event::PointerButton {
                    pos: apply,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert!(a.ui.layer_ask.is_none());
        assert_eq!(a.ui.empty_ops, [before.ops[0].id]);
        assert_eq!(a.doc.data().loops[0].lay, Some(target));
        assert_eq!(a.doc.data().loops[0].id, id);
        a.do_undo();
        assert_eq!(a.doc.data(), &before);
        a.do_redo();
        assert_eq!(a.doc.data().loops[0].lay, Some(target));
        assert_eq!(a.doc.data().loops[0].id, id);
    }

    #[test]
    fn a_hidden_layer_cannot_be_picked_and_a_locked_one_cannot_move() {
        let mut a = app();
        let b = a.edit(None, |d| d.add_layer("Box"));
        a.edit(None, |d| {
            d.loops[1].lay = Some(b);
        });
        assert_eq!(
            a.pick_shape([50.0, 20.0], 1.0),
            Some(a.doc.data().loops[1].id)
        );
        a.edit(None, |d| {
            d.layer_mut(b).unwrap().hidden = true;
        });
        assert!(
            a.loop_hidden(a.doc.data().loops[1].id) && !a.loop_hidden(a.doc.data().loops[0].id)
        );
        assert_eq!(
            a.pick_shape([50.0, 20.0], 1.0),
            None,
            "not picked while hidden"
        );
        assert_eq!(
            a.pick_shape([10.0, 20.0], 1.0),
            Some(a.doc.data().loops[0].id),
            "the other layer still is"
        );
        a.edit(None, |d| {
            d.layer_mut(b).unwrap().hidden = false;
        });
        a.edit(None, |d| {
            d.layer_mut(b).unwrap().locked = true;
        });
        a.doc
            .set_selection([a.doc.data().loops[1].id].into_iter().collect());
        assert!(
            a.sel_locked(),
            "a shape on a locked layer stays where it is"
        );
        a.doc
            .set_selection([a.doc.data().loops[0].id].into_iter().collect());
        assert!(!a.sel_locked());
    }

    #[test]
    fn the_selection_moves_to_a_layer_and_back_with_undo() {
        let mut a = app();
        let id = a.edit(None, |d| d.add_layer("Two"));
        let sid = a.doc.data().loops[1].id;
        a.doc.set_selection([sid].into_iter().collect());
        a.move_selection_to_layer(id);
        let lay = |a: &App| {
            a.doc
                .data()
                .loops
                .iter()
                .find(|l| l.id == sid)
                .map(|l| l.lay)
        };
        assert_eq!(lay(&a), Some(Some(id)));
        assert_ne!(a.doc.data().layer_of(&a.doc.data().loops[0]), id);
        a.do_undo();
        assert_eq!(lay(&a), Some(None));
    }

    /// Move to layer says why it does nothing, and that the linked copies of a group change with it.
    #[test]
    fn a_move_to_a_layer_says_what_stays_and_what_goes_along() {
        let mut a = app();
        let two = a.edit(None, |d| d.add_layer("Two"));
        let ids: Vec<_> = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.doc.set_selection(ids.iter().copied().collect());
        a.group_selection();
        let why =
            |a: &App, ids: &[ObjectId]| objects::layer_move_why(a.doc.data(), ids, two).map(tr);
        let before = a.doc.data().clone();
        let group = a.selected_instance().unwrap();
        a.move_selection_to_layer(two);
        assert_eq!(a.doc.data(), &before);
        assert!(a.ui.error.is_some());
        assert_eq!(a.ui.error.as_deref(), why(&a, &[group]));
        let layers = |a: &App| -> Vec<_> {
            let d = patiocnc_core::expand::cutting(a.doc.data());
            d.loops.iter().map(|l| d.layer_of(l)).collect()
        };
        // one copy: nothing to say
        a.ui.error = None;
        a.doc.set_selection([ids[0]].into());
        a.move_selection_to_layer(two);
        assert_eq!(a.ui.error, None);
        assert_eq!(layers(&a).iter().filter(|l| **l == two).count(), 1);
        a.doc.set_selection([group].into());
        a.duplicate_linked();
        a.doc.set_selection([ids[1]].into());
        a.move_selection_to_layer(two);
        assert!(a
            .ui
            .error
            .as_deref()
            .is_some_and(|e| e.contains("linked copy")));
        assert_eq!(layers(&a), [two; 4]);
        // a locked layer takes nothing, and a hidden shape stays
        for hidden in [false, true] {
            let first = patiocnc_core::ids::LayerId::FIRST;
            a.edit(None, |d| {
                let l = d.layer_mut(if hidden { two } else { first }).unwrap();
                (l.hidden, l.locked) = (hidden, !hidden);
            });
            let before = a.doc.data().clone();
            a.move_selection_to_layer(first);
            assert_eq!(a.doc.data(), &before);
            let why = objects::layer_move_why(&before, &[ids[1]], first).map(tr);
            assert!(why.is_some());
            assert_eq!(a.ui.error.as_deref(), why);
            a.do_undo();
        }
    }

    #[test]
    fn new_shapes_go_on_the_active_layer() {
        let mut a = app();
        assert_eq!(a.new_shape_layer(), None);
        let b = a.edit(None, |d| d.add_layer("Box"));
        a.edit(None, |d| {
            d.active_layer = b;
        });
        a.add_loop(shapes::new_rect([0.0, 0.0], [5.0, 5.0], 0.0, None));
        assert_eq!(a.doc.data().loops.last().unwrap().lay, Some(b));
        // a layer that was deleted is not used any more
        a.edit(None, |d| {
            d.layers.retain(|l| l.id != b);
        });
        assert_eq!(a.new_shape_layer(), None);
    }

    #[test]
    fn copies_and_results_keep_the_layer_of_their_source() {
        let mut a = app();
        let b = a.edit(None, |d| d.add_layer("Box"));
        a.edit(None, |d| {
            d.loops[0].lay = Some(b);
        });
        a.doc
            .set_selection([a.doc.data().loops[0].id].into_iter().collect());
        a.tools.array.virtual_array = false;
        a.tools.array.cols = 2.0;
        a.array_selection();
        let on_b = a
            .doc
            .data()
            .loops
            .iter()
            .filter(|l| l.lay == Some(b))
            .count();
        assert_eq!(on_b, 2, "the copy stays on its source's layer");
        let c = shapes::combine(
            &[&a.doc.data().loops[0], &a.doc.data().loops[1]],
            patiocnc_core::shapes::BoolOp::Union,
            false,
        );
        assert!(c.iter().all(|l| l.lay == Some(b)));
    }

    #[test]
    fn the_tools_leave_the_shapes_of_a_locked_layer_alone() {
        let mut a = app();
        let b = a.edit(None, |d| d.add_layer("Box"));
        a.edit(None, |d| {
            d.loops[1].lay = Some(b);
        });
        a.edit(None, |d| {
            d.layer_mut(b).unwrap().locked = true;
        });
        let sid0 = a.doc.data().loops[0].id;
        let sid1 = a.doc.data().loops[1].id;
        a.doc.set_selection([sid1].into_iter().collect());
        let before = a.doc.data().loops.clone();
        assert!(
            !a.apply_shape_tool(patiocnc_core::tools::corners::ID),
            "no fillet on a locked shape"
        );
        assert!(!a.apply_shape_tool(patiocnc_core::tools::offset::ID));
        assert!(a.doc.data().loops == before);
        assert!(a
            .tools
            .note
            .as_ref()
            .is_some_and(|(k, m)| *k == "corners" || m.contains("locked")));
        // a preview shows nothing either
        a.shape_tool_preview(&patiocnc_core::tools::corners::CORNERS_TOOL);
        assert!(a.canvas.ghost.loops.is_empty());
        // nudging does nothing; the unlocked shape still can be changed
        a.nudge(5.0, 0.0);
        assert!(a.doc.data().loops == before);
        // Delete keeps a locked shape too, and deletes the unlocked ones of a mixed selection
        a.doc.set_selection([sid1].into_iter().collect());
        a.delete_selection();
        assert!(
            a.doc.data().loops == before,
            "a locked shape is not deleted"
        );
        a.doc.set_selection([sid0, sid1].into_iter().collect());
        a.delete_selection();
        assert_eq!(a.doc.data().loops.len(), 1);
        assert_eq!(
            a.doc.data().loops[0].lay,
            Some(b),
            "only the locked one is left"
        );
        let fresh = {
            let mut f = shapes::new_rect([0.0, 0.0], [5.0, 5.0], 0.0, None);
            f.id = a.edit(None, patiocnc_core::ids::fresh);
            f
        };
        a.doc.set_selection([fresh.id].into_iter().collect());
        a.edit(None, |d| {
            d.loops.insert(0, fresh);
        });
        assert!(a.apply_shape_tool(patiocnc_core::tools::corners::ID));
    }

    #[test]
    fn clean_up_leaves_locked_and_hidden_shapes_alone() {
        let mut a = app();
        // two identical shapes: a duplicate to remove, on the first layer; a third copy on a locked layer
        a.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None),
                shapes::new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None),
                shapes::new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None),
            ];
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        let b = a.edit(None, |d| d.add_layer("Box"));
        a.edit(None, |d| {
            d.loops[2].lay = Some(b);
        });
        a.edit(None, |d| {
            d.layer_mut(b).unwrap().locked = true;
        });
        a.doc.sel_mut().clear();
        a.apply_shape_tool(patiocnc_core::tools::clean::ID);
        assert_eq!(
            a.doc.data().loops.len(),
            2,
            "one duplicate went, the locked copy stays"
        );
        assert_eq!(
            a.doc
                .data()
                .loops
                .iter()
                .filter(|l| l.lay == Some(b))
                .count(),
            1
        );
        // a hidden layer is left alone too
        a.edit(None, |d| {
            d.layer_mut(b).unwrap().locked = false;
        });
        a.edit(None, |d| {
            d.layer_mut(b).unwrap().hidden = true;
        });
        let n = a.doc.data().loops.len();
        a.apply_shape_tool(patiocnc_core::tools::clean::ID);
        assert_eq!(a.doc.data().loops.len(), n);
    }

    #[test]
    fn simplify_in_clean_up_drops_points_of_a_noisy_outline_and_undo_restores_them() {
        let mut a = app();
        // a closed outline: a 40 x 20 rectangle with extra points along the sides, plus a plain rectangle
        let mut noisy = shapes::new_rect([0.0, 0.0], [40.0, 20.0], 0.0, None);
        noisy.pt = None;
        noisy.rc = None;
        let mut pts = Vec::new();
        for i in 0..40 {
            pts.push([i as f64, 0.0]);
        }
        for j in 0..20 {
            pts.push([40.0, j as f64]);
        }
        for i in 0..40 {
            pts.push([40.0 - i as f64, 20.0]);
        }
        for j in 0..20 {
            pts.push([0.0, 20.0 - j as f64]);
        }
        noisy.pts = patiocnc_core::model::Points::new(
            pts.iter()
                .flat_map(|p| [(p[0] * 1000.0) as i64, (p[1] * 1000.0) as i64])
                .collect(),
        );
        let rect = shapes::new_rect([100.0, 0.0], [120.0, 20.0], 0.0, None);
        let before = a.doc.data().loops.clone();
        a.edit(None, |d| {
            d.loops = vec![noisy, rect];
        });
        a.doc.sel_mut().clear();
        use patiocnc_core::settings::FieldValue;
        use patiocnc_core::tools::clean;
        let msg = a
            .try_tool(
                clean::ID,
                &[
                    (clean::DUPLICATES, FieldValue::Bool(false)),
                    (clean::JOIN, FieldValue::Bool(false)),
                    (clean::TINY, FieldValue::Bool(false)),
                    (clean::SIMPLIFY, FieldValue::Bool(true)),
                    (clean::SIMPLIFY_TOLERANCE, FieldValue::Length(0.02)),
                ],
            )
            .unwrap_or_default();
        assert!(msg.to_lowercase().contains("simplified"), "{msg}");
        assert_eq!(
            a.doc.data().loops[0].pts.len() / 2,
            4,
            "the noisy outline is down to its corners"
        );
        assert_eq!(a.doc.data().loops[1].pts.len() / 2, 4);
        a.do_undo();
        assert_eq!(
            a.doc.data().loops[0].pts.len() / 2,
            120,
            "undo brings the points back"
        );
        let _ = before;
    }

    fn dxf_two_layers() -> Vec<u8> {
        let circle =
            |layer: &str, x: f64| format!("0\nCIRCLE\n8\n{layer}\n10\n{x}\n20\n10\n40\n3\n");
        format!("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nCut\n70\n0\n62\n1\n0\nLAYER\n2\nGuide\n70\n1\n62\n5\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}{}{}0\nENDSEC\n0\nEOF\n", circle("Cut", 10.0), circle("Guide", 30.0), circle("Cut", 50.0)).into_bytes()
    }

    #[test]
    fn an_imported_dxf_brings_its_layers_and_a_later_one_reuses_them() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops.clear();
        });
        let imp = patiocnc_core::dxf::import(&dxf_two_layers()).unwrap();
        a.place_import(imp, "parts".into());
        let d = a.doc.data();
        let names: Vec<&str> = d.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Layer 1", "Cut", "Guide"]);
        let cut = d.layers.iter().find(|l| l.name == "Cut").unwrap();
        assert_eq!(cut.rgb(), Some([255, 0, 0]));
        let guide = d.layers.iter().find(|l| l.name == "Guide").unwrap();
        assert!(guide.hidden, "frozen in the file");
        let guide_id = guide.id;
        let loops = &d.parts[0].loops;
        assert_eq!(loops.len(), 3);
        assert_eq!(loops.iter().filter(|l| l.lay == Some(cut.id)).count(), 2);
        assert_eq!(loops.iter().filter(|l| l.lay == Some(guide.id)).count(), 1);
        // a second import joins the layers that are there, whatever the user did to them meanwhile
        a.edit(None, |d| {
            d.layer_mut(guide_id).unwrap().hidden = false;
        });
        let imp = patiocnc_core::dxf::import(&dxf_two_layers()).unwrap();
        a.place_import(imp, "again".into());
        let d = a.doc.data();
        assert_eq!(d.layers.len(), 3, "no duplicates");
        assert!(
            !d.layers.iter().find(|l| l.name == "Guide").unwrap().hidden,
            "the layer keeps its own state"
        );
        assert_eq!(d.parts.iter().map(|p| p.loops.len()).sum::<usize>(), 6);
    }

    #[test]
    fn shapes_on_no_layer_go_on_the_active_layer() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops.clear();
        });
        let b = a.edit(None, |d| d.add_layer("Mine"));
        a.edit(None, |d| {
            d.active_layer = b;
        });
        let imp = patiocnc_core::dxf::import(
            b"0\nSECTION\n2\nENTITIES\n0\nCIRCLE\n10\n5\n20\n5\n40\n2\n0\nENDSEC\n0\nEOF\n",
        )
        .unwrap();
        a.place_import(imp, "c".into());
        assert_eq!(a.doc.data().loops[0].lay, Some(b));
    }
}
