//! Connects the Tile Fill controls to selection, preview, and document edits.

use eframe::egui;
use patiocnc_core::i18n::n_;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::tools::ToolContext;

use super::App;
use crate::tile_fill;

pub(super) const TOOL: &str = "tile_fill";

impl App {
    pub fn open_tile_fill(&mut self) {
        let boundary = selected_outlines(self)
            .ok()
            .flatten()
            .filter(|ids| ids.len() == 1)
            .map_or(ObjectId::NONE, |ids| ids[0]);
        self.tools.tile_fill.open(boundary);
    }

    /// The outline a Linked Offset or Fillet is made from: the selected one, also when it is the one shape of a selected group. The
    /// error is why there is none, to be translated.
    pub fn linked_outline_source(&self) -> Result<ObjectId, &'static str> {
        const ONE: &str = n_("Select one closed outline.");
        let Some(source) = self.canvas.node_edit else {
            return match selected_outlines(self)?.as_deref() {
                Some([one]) => Ok(*one),
                _ => Err(ONE),
            };
        };
        let mut all = self.doc.data().loops.iter();
        all.any(|l| l.id == source && l.closed() && l.pt.is_none())
            .then_some(source)
            .ok_or(ONE)
    }

    /// The points of the outline that are the nodes picked in Edit points. `None` for every corner: nothing is picked, or the shape has
    /// arcs or curves, whose points come and go with its size.
    fn picked_corners(&self) -> Option<tile_fill::PickedCorners> {
        let id = self.canvas.node_edit?;
        let picked = &self.canvas.node_sel;
        let l = self.doc.data().loops.iter().find(|l| l.id == id)?;
        let lines = self.edited_curve().is_none_or(|(_, c)| c.only_lines());
        (l.closed() && lines && !picked.is_empty()).then(|| tile_fill::PickedCorners {
            source: id,
            points: l.points_at_nodes(picked),
            point_count: l.pts.len() / 2,
        })
    }

    pub fn open_linked_outline(&mut self, fillet: bool) {
        let Ok(source) = self.linked_outline_source() else {
            return;
        };
        let feature = if fillet {
            let picked = self.picked_corners().filter(|p| p.source == source);
            let (corners, point_count) = picked.map(|p| (p.points, p.point_count)).unzip();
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
        let (before, in_group) = (self.project_beside().clone(), self.part_editing());
        let r = patiocnc_core::commands::linked::add_inlay(&mut self.doc, &selection, layer);
        match self.command(r) {
            Some(Ok(_)) => {
                self.ui.show_operations();
                // the operations need the whole project, and so does what lies beside the sheets; one undo takes back all that was
                // done in the group
                if self.close_part_editor() {
                    self.show_plug_sheet(&before, !in_group);
                }
            }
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

    /// *Tile Fill…* was asked for while the tool was open: with a linked outline in it a new fill starts.
    pub(super) fn tile_fill_again(&mut self) {
        if self.tools.tile_fill.linked_outline() {
            self.open_tile_fill();
        }
    }

    /// The fields of the tool, with what is selected to fill them from.
    pub(super) fn tile_fill_form(&mut self, ui: &mut egui::Ui) {
        let app = self;
        let selected = selected_outlines(app).ok().flatten();
        let selected_bounds = patiocnc_core::shapes::bbox_many(
            app.doc
                .data()
                .loops
                .iter()
                .filter(|l| app.doc.selection().contains(&l.id)),
        );
        let picked = app.picked_corners();
        tile_fill::form(
            ui,
            &mut app.tools.tile_fill,
            selected.as_deref(),
            selected_bounds,
            picked.as_ref(),
        );
    }

    /// Why the preview shows nothing.
    pub(super) fn tile_fill_warns(&self) -> Option<String> {
        self.canvas.ghost.note_of(TOOL).map(str::to_owned)
    }

    pub(super) fn apply_tile_fill(&mut self) {
        let app = self;
        let (editing, feature) = (app.tools.tile_fill.editing, app.tools.tile_fill.feature());
        let changed = app.run_tool(TOOL, |app| app.apply_linked_feature(editing, feature));
        // Apply on a feature left as it is ends the tool too; a refusal or a note keeps it open to be read
        let quiet = app.tools.note.as_ref().is_none_or(|(k, _)| *k != TOOL);
        if changed || (editing.is_some() && quiet) {
            app.close_tool_windows();
        }
    }

    /// Its values and its preview follow the document.
    pub fn follow_tile_fill(&mut self) {
        let app = self;
        if !app.tools.tile_fill.open {
            app.canvas.ghost.clear_if(TOOL);
            app.tools.clear_note(TOOL);
            return;
        }
        app.tools.tile_fill.keep_up(app.doc.data());
        let tool = &app.tools.tile_fill;
        let feature = tool.feature();
        let (editing, revision) = (tool.editing, tool.revision);
        if tool.edit_tile {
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

/// The selected shapes, those of groups included, when all of them are closed outlines. An error is why a selected group cannot be
/// changed.
fn selected_outlines(app: &App) -> Result<Option<Vec<ObjectId>>, &'static str> {
    let ctx = ToolContext::of(&app.doc);
    let lifted = ctx.lifted().transpose()?;
    let (data, selection) = match &lifted {
        Some(l) => (&l.data, &l.selection),
        None => (ctx.data, ctx.selection),
    };
    let outlines: Vec<_> = (data.loops.iter())
        .filter(|l| selection.contains(&l.id) && l.closed() && l.pt.is_none())
        .map(|l| l.id)
        .collect();
    Ok((outlines.len() == selection.len()).then_some(outlines))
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

    /// The Linked Fillet window is open while its source is mirrored: OK rounds the corner that was picked, not the one that has its
    /// number now.
    #[test]
    fn a_fillet_window_keeps_up_with_its_source() {
        let mut app = App::new(None);
        app.edit(None, |d| d.loops.clear());
        let (a, b) = ([20.0, 20.0], [80.0, 60.0]);
        let radius = 0.0;
        assert!(app.add_drawn(&shapes::Drawing::Rect { a, b, radius }));
        let source = app.doc.data().loops[0].id;
        let feature = Feature::Fillet {
            source,
            radius_mm: 6.0,
            corners: Some([0].into()),
            point_count: Some(4),
        };
        assert_eq!(app.apply_linked_feature(None, feature), None);
        app.edit_linked_feature();
        let show = |app: &mut App| {
            app.follow_tile_fill();
        };
        show(&mut app);
        app.doc.set_selection([source].into());
        app.mirror_selection(true);
        show(&mut app);
        let (editing, feature) = (app.tools.tile_fill.editing, app.tools.tile_fill.feature());
        assert_eq!(app.apply_linked_feature(editing, feature), None);
        let d = app.doc.data();
        let made = d.loops.iter().find(|l| l.id != source).expect("a result");
        let has = |p: [i64; 2]| made.pts.chunks(2).any(|q| q == p);
        assert!(has([20_000, 20_000]) && !has([80_000, 20_000]));
        // corners that are only in the window say that they have to be picked again
        let Feature::Fillet { radius_mm, .. } = app.tools.tile_fill.feature() else {
            panic!("a fillet");
        };
        let feature = Feature::Fillet {
            source,
            radius_mm,
            corners: Some([2].into()),
            point_count: Some(4),
        };
        app.tools.tile_fill.open_geometry(None, feature);
        show(&mut app);
        app.doc.set_selection([source].into());
        app.mirror_selection(false);
        show(&mut app);
        let said = app.apply_linked_feature(None, app.tools.tile_fill.feature());
        assert!(said.is_some_and(|m| m.contains("point count changed")));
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
