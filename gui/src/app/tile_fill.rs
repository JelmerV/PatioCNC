//! Connects the Tile Fill controls to selection, preview, and document edits.

use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::LoopData;
use patiocnc_core::shapes::tile_fill::{FillError, ResolveError, TileFill};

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
                .filter(|l| app.doc.selection().contains(&l.id.get())),
        );
        let note = app
            .canvas
            .ghost
            .note_of(TOOL)
            .or_else(|| app.tools.note_for(TOOL).map(String::as_str))
            .map(str::to_owned);
        let anchor = crate::csd::anchor(app);
        let tool = &mut app.tools.tile_fill;
        let (apply, mut close) = tile_fill::draw(
            ctx,
            tool,
            anchor,
            selected.as_deref(),
            selected_bounds,
            note.as_deref(),
        );
        let fill = tool.fill.clone();
        let revision = tool.revision;
        if apply && app.run_tool(TOOL, |app| app.apply_tile_fill(&fill)) {
            close = true;
        }
        if close {
            app.tools.tile_fill.open = false;
            app.canvas.ghost.clear_if(TOOL);
            app.tools.clear_note(TOOL);
        } else if !fill.boundary.is_none() {
            app.preview(TOOL, &[app.doc.edit_ver(), revision], |app| {
                app.apply_tile_fill(&fill)
            });
        }
    }

    fn apply_tile_fill(&mut self, fill: &TileFill) -> Option<String> {
        let paths = match fill.resolve(self.doc.data()) {
            Ok(paths) if paths.is_empty() => {
                return Some(tr("No tiles fit inside this boundary.").into())
            }
            Ok(paths) => paths,
            Err(error) => return Some(fill_error(error)),
        };
        let layer = self.new_shape_layer();
        let selection = self.edit(Some(tr("Tile Fill")), |d| {
            let start = d.loops.len();
            patiocnc_core::shapes::with_fresh_ids(d, |d| {
                d.loops.extend(paths.into_iter().map(|path| LoopData {
                    c: 1,
                    lay: layer,
                    pts: path.into_iter().flatten().collect(),
                    ..Default::default()
                }));
            });
            let selection = d.loops[start..].iter().map(|l| l.id.get()).collect();
            patiocnc_core::selection::group(d, &selection).unwrap_or(selection)
        });
        self.doc.set_selection(selection);
        None
    }
}

fn selected_outlines(app: &App) -> Option<Vec<ObjectId>> {
    let selection = app.doc.selection();
    let outlines: Vec<_> = app
        .doc
        .data()
        .loops
        .iter()
        .filter(|l| selection.contains(&l.id.get()) && l.closed() && l.pt.is_none())
        .map(|l| l.id)
        .collect();
    (outlines.len() == selection.len()).then_some(outlines)
}

fn fill_error(error: ResolveError) -> String {
    use FillError::*;
    match error {
        ResolveError::MissingOutline(id)
        | ResolveError::AmbiguousOutline(id)
        | ResolveError::InvalidOutline(id) => tr_f(
            "Shape {id} no longer identifies a closed outline.",
            &[("id", &id)],
        ),
        ResolveError::Fill(error) => match error {
            InvalidGrid => tr("The tile size, orientation, or origin is out of range."),
            InvalidBoundary => tr("The fill boundary cannot form a closed region."),
            InvalidKeepOut => tr("A keep-out cannot form a closed region."),
            InvalidMaster => tr("The master tile needs closed geometry with an enclosed area."),
            InvalidMinimumArea => tr("The minimum fragment area is invalid."),
            TooManyRepeats => {
                tr("Too many repeats. Increase the tile size or reduce the fill area.")
            }
        }
        .into(),
    }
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
        app.doc
            .set_selection([boundary.get()].into_iter().collect());
        app.open_tile_fill();
        let fill = app.tools.tile_fill.fill.clone();
        let expected = fill.resolve(app.doc.data()).unwrap();
        assert!(expected.len() > 1);
        assert!(app.apply_tile_fill(&fill).is_none());
        assert_eq!(app.doc.selection().len(), expected.len());
        assert!(patiocnc_core::selection::is_whole_group(
            app.doc.data(),
            app.doc.selection()
        ));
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
}
