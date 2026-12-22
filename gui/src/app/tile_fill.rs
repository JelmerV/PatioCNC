//! Connects the Tile Fill controls to selection, preview, and document edits.

use eframe::egui;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes::linked::{self, Feature};

use super::App;
use crate::tile_fill;

const TOOL: &str = "tile_fill";

impl App {
    pub fn open_tile_fill(&mut self) {
        let boundary = selected_outlines(self)
            .filter(|ids| ids.len() == 1)
            .map_or(ObjectId::NONE, |ids| ids[0]);
        self.tools.tile_fill.open(boundary);
    }

    pub fn linked_outline_source(&self) -> Option<ObjectId> {
        let source = if let Some(id) = self.canvas.node_edit {
            id
        } else {
            let ids = selected_outlines(self)?;
            let [source] = ids.as_slice() else {
                return None;
            };
            *source
        };
        self.doc
            .data()
            .loops
            .iter()
            .any(|l| l.id == source && l.closed() && l.pt.is_none())
            .then_some(source)
    }

    pub fn open_linked_outline(&mut self, fillet: bool) {
        let Some(source) = self.linked_outline_source() else {
            return;
        };
        let feature = if fillet {
            // a curve's picked nodes are not points of its outline: every corner then
            let corners = (self.canvas.node_edit.is_some()
                && self.edited_curve().is_none()
                && !self.canvas.node_sel.is_empty())
            .then(|| self.canvas.node_sel.clone());
            let point_count = corners.as_ref().and_then(|_| {
                self.doc
                    .data()
                    .loops
                    .iter()
                    .find(|l| l.id == source)
                    .map(|l| l.pts.len() / 2)
            });
            Feature::Fillet {
                source,
                radius_mm: 2.0,
                corners,
                point_count,
            }
        } else {
            Feature::Offset {
                offset: patiocnc_core::shapes::LinkedOffset {
                    source,
                    distance_mm: 2.0,
                    side: patiocnc_core::shapes::OffsetSide::Inside,
                },
            }
        };
        self.open_tool_window(super::ToolWin::TileFill);
        self.tools.tile_fill.open_geometry(None, feature);
    }

    pub fn add_linked_inlay(&mut self) {
        let selection = self.doc.selection().clone();
        let layer = self.new_shape_layer();
        let r = patiocnc_core::commands::linked::add_inlay(&mut self.doc, &selection, layer);
        match self.command(r) {
            Some(Ok(_)) => self.ui.show_operations(),
            Some(Err(error)) => self.say(super::Level::Warning, error.to_owned()),
            // the core refused the batch: `App::report_refusal` says so
            None => {}
        }
    }

    pub fn edit_linked_feature(&mut self) {
        let Some((id, feature)) = linked::selected(self.doc.data(), self.doc.selection()) else {
            return;
        };
        let feature = feature.clone();
        self.open_tool_window(super::ToolWin::TileFill);
        self.tools.tile_fill.edit_feature(id, feature);
    }

    pub fn tile_fill_dialog(&mut self, ctx: &egui::Context) {
        let app = self;
        if !app.tools.tile_fill.open {
            app.canvas.ghost.clear_if(TOOL);
            return;
        }
        let selected = selected_outlines(app);
        let selected_bounds = patiocnc_core::shapes::bbox_many(
            app.doc
                .data()
                .loops
                .iter()
                .filter(|l| app.doc.selection().contains(&l.id)),
        );
        let note = app
            .canvas
            .ghost
            .note_of(TOOL)
            .or_else(|| app.tools.note_for(TOOL).map(String::as_str))
            .map(str::to_owned);
        let picked = app
            .canvas
            .node_edit
            .filter(|_| !app.canvas.node_sel.is_empty() && app.edited_curve().is_none())
            .and_then(|id| {
                app.doc
                    .data()
                    .loops
                    .iter()
                    .find(|l| l.id == id && l.closed())
            })
            .map(|l| tile_fill::PickedCorners {
                source: l.id,
                points: app.canvas.node_sel.clone(),
                point_count: l.pts.len() / 2,
            });
        let anchor = crate::csd::anchor(app);
        let tool = &mut app.tools.tile_fill;
        let (apply, mut close) = tile_fill::draw(
            ctx,
            tool,
            anchor,
            selected.as_deref(),
            selected_bounds,
            picked.as_ref(),
            note.as_deref(),
        );
        let feature = tool.feature();
        let editing = tool.editing;
        let revision = tool.revision;
        let edit_tile = tool.edit_tile;
        if apply {
            let changed = app.run_tool(TOOL, |app| {
                app.apply_linked_feature(editing, feature.clone())
            });
            // OK on a feature left as it is closes the window too; a refusal or a note keeps it open to be read
            let quiet = app.tools.note.as_ref().is_none_or(|(k, _)| *k != TOOL);
            if changed || (editing.is_some() && quiet) {
                close = true;
            }
        }
        if close {
            app.tools.tile_fill.open = false;
            app.canvas.ghost.clear_if(TOOL);
            app.tools.clear_note(TOOL);
        } else if edit_tile {
            app.canvas.ghost.clear();
            app.canvas.ghost.owner = TOOL;
            app.canvas.ghost.hide.extend(0..app.doc.data().loops.len());
        } else if feature.sources().all(|id| !id.is_none()) {
            app.preview(TOOL, &[app.doc.edit_ver(), revision], |app| {
                app.apply_linked_feature(editing, feature.clone())
            });
            if editing.is_some() && app.canvas.ghost.owner == TOOL {
                let sources: std::collections::BTreeSet<_> = feature.sources().collect();
                app.canvas.ghost.hide.extend(
                    app.doc
                        .data()
                        .loops
                        .iter()
                        .enumerate()
                        .filter(|(_, l)| l.grp != editing && !sources.contains(&l.id))
                        .map(|(i, _)| i),
                );
            }
        }
    }

    fn apply_linked_feature(&mut self, editing: Option<i64>, feature: Feature) -> Option<String> {
        let layer = self.new_shape_layer();
        let r = patiocnc_core::commands::linked::put(&mut self.doc, editing, feature, layer);
        match self.command(r) {
            Some(Ok(_)) => None,
            Some(Err(error)) => Some(error.to_owned()),
            // the core refused the batch: `App::report_refusal` says so
            None => None,
        }
    }
}

fn selected_outlines(app: &App) -> Option<Vec<ObjectId>> {
    let selection = app.doc.selection();
    let outlines: Vec<_> = app
        .doc
        .data()
        .loops
        .iter()
        .filter(|l| selection.contains(&l.id) && l.closed() && l.pt.is_none())
        .map(|l| l.id)
        .collect();
    (outlines.len() == selection.len()).then_some(outlines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::{opkind::OpKind, shapes};

    #[test]
    fn applying_a_fill_is_one_undoable_group_that_can_take_a_cam_operation() {
        let mut app = App::new(None);
        let boundary = app.edit(None, |project| {
            let mut outline = shapes::new_rect([0.0, 0.0], [40.0, 40.0], 0.0, None);
            outline.id = patiocnc_core::ids::fresh(project);
            let id = outline.id;
            project.loops = vec![outline];
            id
        });
        app.doc.set_selection([boundary].into_iter().collect());
        app.open_tile_fill();
        let fill = app.tools.tile_fill.fill.clone();
        let expected = fill.resolve(app.doc.data()).unwrap();
        assert!(expected.len() > 1);
        assert!(app
            .apply_linked_feature(None, Feature::Tile { fill: fill.clone() })
            .is_none());
        assert_eq!(app.doc.selection().len(), expected.len());
        assert!(linked::selected(app.doc.data(), app.doc.selection()).is_some());
        app.edit_linked_feature();
        assert_eq!(app.tools.tile_fill.fill, fill);
        assert!(app.tools.tile_fill.editing.is_some());
        let assigned = app.doc.selection().clone();
        app.edit(None, |d| {
            shapes::add_operation(d, &assigned, OpKind::Pocket)
        });
        assert!(app.doc.data().loops[1..].iter().all(|l| l.ops.len() == 1));
        app.do_undo();
        app.do_undo();
        assert_eq!(app.doc.data().loops.len(), 1);
        assert_eq!(app.doc.data().loops[0].id, boundary);
    }

    #[test]
    fn a_linked_result_alone_is_not_moved_and_says_why() {
        use crate::app::actions::{action, ActionId};
        let mut app = App::new(None);
        let source = app.edit(None, |project| {
            let mut outline = shapes::new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None);
            outline.id = patiocnc_core::ids::fresh(project);
            let id = outline.id;
            project.loops = vec![outline];
            id
        });
        app.doc.set_selection([source].into_iter().collect());
        app.open_linked_outline(false);
        assert!(app
            .apply_linked_feature(None, app.tools.tile_fill.feature())
            .is_none());
        let result = app.doc.selection().clone();
        let before = app.doc.data().clone();
        app.nudge(5.0, 0.0);
        assert_eq!(*app.doc.data(), before);
        let why = (action(ActionId::MirrorX).why)(&app).unwrap();
        assert!(why.contains("Edit Feature"), "{why}");

        // generation refuses the result once its source is gone, and export says so
        app.edit(None, |d| shapes::add_operation(d, &result, OpKind::Pocket));
        app.edit(None, |d| {
            shapes::delete_shapes(d, &[source].into_iter().collect());
        });
        assert!(app.export_blocked().unwrap().contains("Linked Offset"));
    }

    #[test]
    fn align_moves_a_linked_result_with_its_source_and_reshaping_tools_refuse_it() {
        let mut app = App::new(None);
        let (source, other) = app.edit(None, |project| {
            let mut outline = shapes::new_rect([100.0, 100.0], [140.0, 130.0], 0.0, None);
            outline.id = patiocnc_core::ids::fresh(project);
            let mut other = shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None);
            other.id = patiocnc_core::ids::fresh(project);
            let ids = (outline.id, other.id);
            project.loops = vec![outline, other];
            ids
        });
        app.doc.set_selection([source].into_iter().collect());
        app.open_linked_outline(false);
        let Feature::Offset { mut offset } = app.tools.tile_fill.feature() else {
            panic!("an offset");
        };
        offset.side = patiocnc_core::shapes::OffsetSide::Outside;
        offset.distance_mm = 5.0;
        assert!(app
            .apply_linked_feature(None, Feature::Offset { offset })
            .is_none());
        let mut all = app.doc.selection().clone();
        all.extend([source, other]);
        app.doc.set_selection(all.clone());
        assert_eq!(crate::align::units(&app).len(), 2);
        // left edges to each other: the result (the widest) leads and its source keeps 5 mm inside it
        assert!(crate::align::align_selection(&mut app, true, 0));
        let left = |app: &App, id: ObjectId| {
            let l = app.doc.data().loops.iter().find(|l| l.id == id).unwrap();
            shapes::bbox_many(std::iter::once(l)).unwrap()[0]
        };
        let result = *all.iter().find(|&&id| id != source && id != other).unwrap();
        assert_eq!(left(&app, result), left(&app, other));
        assert_eq!(left(&app, source), left(&app, result) + 5.0);

        let before = app.doc.data().clone();
        assert!(!app.apply_shape_tool(patiocnc_core::tools::corners::ID));
        assert!(app
            .tools
            .note_for("corners")
            .unwrap()
            .contains("Edit Feature"));
        assert_eq!(*app.doc.data(), before);
    }
}
