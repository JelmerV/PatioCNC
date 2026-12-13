//! Pick drawing inputs, configure a fill, then apply its preview as one drawing group.

use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::LoopData;
use patiocnc_core::shapes::tile_fill::{
    EdgeTreatment, FillError, Pattern, Preset, ResolveError, TileFill,
};

use crate::app::App;

const TOOL: &str = "tile_fill";

pub struct TileFillTool {
    pub open: bool,
    fill: TileFill,
    preset: Preset,
    use_custom: bool,
    size_mm: f64,
    coverage: f64,
    master: Vec<ObjectId>,
    master_origin_mm: [f64; 2],
    master_size_mm: [f64; 2],
    whole: bool,
    min_area_mm2: f64,
    revision: u64,
}

impl Default for TileFillTool {
    fn default() -> Self {
        Self {
            open: false,
            fill: TileFill {
                boundary: ObjectId::NONE,
                keep_outs: Vec::new(),
                pattern: Pattern::Preset {
                    shape: Preset::Diamond,
                    size_mm: 12.0,
                    coverage: 0.8,
                },
                repeat_origin_mm: [0.0; 2],
                rotation_deg: 0.0,
                edges: EdgeTreatment::Trim { min_area_mm2: 1.0 },
            },
            preset: Preset::Diamond,
            use_custom: false,
            size_mm: 12.0,
            coverage: 80.0,
            master: Vec::new(),
            master_origin_mm: [0.0; 2],
            master_size_mm: [12.0; 2],
            whole: false,
            min_area_mm2: 1.0,
            revision: 0,
        }
    }
}

pub fn open(app: &mut App) {
    let boundary = selected_outlines(app).filter(|ids| ids.len() == 1);
    let mut tool = TileFillTool {
        open: true,
        ..Default::default()
    };
    if let Some(ids) = boundary {
        tool.fill.boundary = ids[0];
    }
    app.tools.tile_fill = tool;
}

pub fn dialog(ctx: &egui::Context, app: &mut App) {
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
    let before = tool.fill.clone();
    let mut apply = false;
    let mut close = false;
    egui::Window::new("Tile Fill")
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .current_pos(crate::csd::spot(ctx, "Tile Fill", anchor))
        .show(ctx, crate::csd::trapped(|ui| {
            ui.set_width(crate::csd::dialog_w(376.0));
            close |= crate::csd::dialog_header_help(ui, tr("Tile Fill"), true, |ui| {
                ui.label(tr("Select closed outlines on the canvas, then use them as the boundary, keep-outs, or custom master."));
            });
            crate::csd::scroll(ui, 90.0, |ui| {
                let single = selected.as_ref().and_then(|ids| match ids.as_slice() {
                    [id] => Some(*id),
                    _ => None,
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(single.is_some(), egui::Button::new(tr("Use selection as boundary")))
                        .on_disabled_hover_text(tr("Select one closed outline.")).clicked()
                    {
                        if let Some(id) = single {
                            tool.fill.boundary = id;
                        }
                    }
                    if !tool.fill.boundary.is_none() {
                        ui.label(tr_f("Shape {id}", &[("id", &tool.fill.boundary)]));
                    }
                });
                ui.horizontal(|ui| {
                    let ids = selected.as_ref().filter(|ids| !ids.is_empty() && !ids.contains(&tool.fill.boundary));
                    if ui.add_enabled(ids.is_some(), egui::Button::new(tr("Use selection as keep-outs")))
                        .on_disabled_hover_text(tr("Select closed outlines other than the fill boundary.")).clicked()
                    {
                        if let Some(ids) = ids {
                            tool.fill.keep_outs.clone_from(ids);
                        }
                    }
                    ui.label(tool.fill.keep_outs.len().to_string());
                    if !tool.fill.keep_outs.is_empty() && ui.button(tr("Clear")).clicked() {
                        tool.fill.keep_outs.clear();
                    }
                });

                crate::widgets::check(ui, &mut tool.use_custom, tr("Custom master"));
                if tool.use_custom {
                    let ids = selected.as_ref().filter(|ids| !ids.is_empty() && !ids.contains(&tool.fill.boundary));
                    if ui.add_enabled(ids.is_some(), egui::Button::new(tr("Use selection as master")))
                        .on_disabled_hover_text(tr("Select the closed outlines for the master tile.")).clicked()
                    {
                        if let (Some(ids), Some([x0, y0, x1, y1])) = (ids, selected_bounds) {
                            tool.master.clone_from(ids);
                            tool.master_origin_mm = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
                        }
                    }
                    lengths(ui, tr("Master origin"), &mut tool.master_origin_mm, -10000.0);
                    lengths(ui, tr("Cell width and height"), &mut tool.master_size_mm, 0.1);
                } else {
                    egui::ComboBox::from_id_source("tile_preset")
                        .selected_text(preset_name(tool.preset))
                        .show_ui(ui, |ui| {
                            for shape in [Preset::Square, Preset::Diamond, Preset::Triangle, Preset::Hexagon] {
                                ui.selectable_value(&mut tool.preset, shape, preset_name(shape));
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.label(tr("Tile size"));
                        length(ui, &mut tool.size_mm, 0.1);
                        ui.label(tr("Coverage"));
                        crate::widgets::num(ui, [54.0, 24.0], &mut tool.coverage, 1.0, 100.0, 1.0, 1, "%");
                    });
                }

                lengths(ui, tr("Repeat origin"), &mut tool.fill.repeat_origin_mm, -10000.0);
                ui.horizontal(|ui| {
                    ui.label(tr("Orientation"));
                    crate::widgets::num_kind(ui, [54.0, 24.0], &mut tool.fill.rotation_deg, -360.0, 360.0, 1.0, 1, "°", crate::widgets::NumberKind::Angle);
                });
                crate::widgets::check(ui, &mut tool.whole, tr("Keep whole shapes"));
                if !tool.whole {
                    ui.horizontal(|ui| {
                        ui.label(tr("Minimum fragment area"));
                        crate::widgets::num(ui, [72.0, 24.0], &mut tool.min_area_mm2, 0.0, 10000.0, 0.1, 2, " mm²");
                    });
                }
                if let Some(note) = &note {
                    crate::msg::line(ui, crate::app::Level::Warning, note);
                }
            });
            ui.horizontal(|ui| {
                apply = ui.add_enabled(!tool.fill.boundary.is_none(), egui::Button::new(tr("OK")))
                    .on_disabled_hover_text(tr("Choose a fill boundary first.")).clicked();
                close |= ui.button(tr("Cancel")).clicked();
            });
        }));

    tool.fill.pattern = if tool.use_custom {
        Pattern::Custom {
            shapes: tool.master.clone(),
            origin_mm: tool.master_origin_mm,
            size_mm: tool.master_size_mm,
        }
    } else {
        Pattern::Preset {
            shape: tool.preset,
            size_mm: tool.size_mm,
            coverage: tool.coverage / 100.0,
        }
    };
    tool.fill.edges = if tool.whole {
        EdgeTreatment::WholeShapes
    } else {
        EdgeTreatment::Trim {
            min_area_mm2: tool.min_area_mm2,
        }
    };
    if tool.fill != before {
        tool.revision = tool.revision.wrapping_add(1);
    }
    let fill = tool.fill.clone();
    let revision = tool.revision;
    if apply && app.run_tool(TOOL, |app| apply_fill(app, &fill)) {
        close = true;
    }
    if close {
        app.tools.tile_fill.open = false;
        app.canvas.ghost.clear_if(TOOL);
        app.tools.clear_note(TOOL);
    } else if !fill.boundary.is_none() {
        app.preview(TOOL, &[app.doc.edit_ver(), revision], |app| {
            apply_fill(app, &fill)
        });
    }
}

fn preset_name(preset: Preset) -> &'static str {
    match preset {
        Preset::Square => tr("Square"),
        Preset::Diamond => tr("Diamond"),
        Preset::Triangle => tr("Triangle"),
        Preset::Hexagon => tr("Hexagon"),
    }
}

fn length(ui: &mut egui::Ui, value: &mut f64, min: f64) {
    crate::widgets::len(ui, [54.0, 24.0], value, min, 10000.0, 0.1, 2, "");
}

fn lengths(ui: &mut egui::Ui, label: &str, values: &mut [f64; 2], min: f64) {
    ui.horizontal(|ui| {
        ui.label(label);
        for value in values {
            length(ui, value, min);
        }
        ui.weak(crate::widgets::len_unit(ui));
    });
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

fn apply_fill(app: &mut App, fill: &TileFill) -> Option<String> {
    let paths = match fill.resolve(app.doc.data()) {
        Ok(paths) if paths.is_empty() => {
            return Some(tr("No tiles fit inside this boundary.").into())
        }
        Ok(paths) => paths,
        Err(error) => return Some(fill_error(error)),
    };
    let layer = app.new_shape_layer();
    let selection = app.edit(Some(tr("Tile Fill")), |d| {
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
    app.doc.set_selection(selection);
    None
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
        open(&mut app);
        let fill = app.tools.tile_fill.fill.clone();
        let expected = fill.resolve(app.doc.data()).unwrap();
        assert!(expected.len() > 1);
        assert!(apply_fill(&mut app, &fill).is_none());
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
