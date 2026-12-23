//! Pick drawing inputs, configure a fill, then apply its preview as one drawing group.

use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
use patiocnc_core::shapes::OffsetSide;

pub struct TileFillTool {
    pub open: bool,
    pub fill: TileFill,
    pub editing: Option<i64>,
    pub edit_tile: bool,
    geometry: Option<Feature>,
    preset: Preset,
    use_custom: bool,
    size_mm: f64,
    coverage: f64,
    master: Vec<ObjectId>,
    master_origin_mm: [f64; 2],
    master_size_mm: [f64; 2],
    whole: bool,
    min_area_mm2: f64,
    pub revision: u64,
}

impl Default for TileFillTool {
    fn default() -> Self {
        Self {
            open: false,
            editing: None,
            edit_tile: false,
            geometry: None,
            fill: TileFill {
                boundary: ObjectId::NONE,
                keep_outs: Vec::new(),
                pattern: Pattern::Preset {
                    shape: Preset::Diamond,
                    size_mm: 12.0,
                    coverage: 0.8,
                },
                offset_mm: [0.0; 2],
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

impl TileFillTool {
    pub fn feature(&self) -> Feature {
        self.geometry.clone().unwrap_or_else(|| Feature::Tile {
            fill: self.fill.clone(),
        })
    }

    pub fn edit_feature(&mut self, id: i64, feature: Feature) {
        let Feature::Tile { fill } = feature else {
            self.open_geometry(Some(id), feature);
            return;
        };
        self.open(fill.boundary);
        self.editing = Some(id);
        match &fill.pattern {
            Pattern::Preset {
                shape,
                size_mm,
                coverage,
            } => {
                self.preset = *shape;
                self.size_mm = *size_mm;
                self.coverage = coverage * 100.0;
            }
            Pattern::Custom {
                shapes,
                origin_mm,
                size_mm,
            } => {
                self.use_custom = true;
                self.master.clone_from(shapes);
                self.master_origin_mm = *origin_mm;
                self.master_size_mm = *size_mm;
            }
        }
        match fill.edges {
            EdgeTreatment::Trim { min_area_mm2 } => self.min_area_mm2 = min_area_mm2,
            EdgeTreatment::WholeShapes => self.whole = true,
        }
        self.fill = fill;
    }

    pub fn open_geometry(&mut self, editing: Option<i64>, feature: Feature) {
        *self = Self {
            open: true,
            editing,
            geometry: Some(feature),
            ..Self::default()
        };
    }

    pub fn open(&mut self, boundary: ObjectId) {
        *self = Self {
            open: true,
            ..Self::default()
        };
        self.fill.boundary = boundary;
    }
}

/// The unrotated master cell and its neighboring repeats, in drawing coordinates.
pub fn tile_scene(
    tool: &TileFillTool,
    project: &patiocnc_core::model::ProjectData,
) -> Option<([f64; 4], Vec<patiocnc_core::model::LoopData>)> {
    use patiocnc_core::shapes::translate;
    if !tool.open || !tool.edit_tile || !tool.use_custom {
        return None;
    }
    let [x, y] = tool.master_origin_mm;
    let [w, h] = tool.master_size_mm;
    if ![x, y, w, h]
        .into_iter()
        .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
        || w <= 0.0
        || h <= 0.0
    {
        return None;
    }
    let originals: Vec<_> = project
        .loops
        .iter()
        .filter(|l| {
            tool.master.contains(&l.id)
                && !project.shape_hidden(l)
                && l.pts
                    .iter()
                    .all(|p| (-1_000_000_000..=1_000_000_000).contains(p))
        })
        .collect();
    let mut copies = Vec::new();
    for row in -1..=1 {
        for col in -1..=1 {
            for source in &originals {
                let mut copy = (*source).clone();
                translate(&mut copy, f64::from(col) * w, f64::from(row) * h);
                copies.push(copy);
            }
        }
    }
    Some(([x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0], copies))
}

pub struct PickedCorners {
    pub source: ObjectId,
    pub points: std::collections::BTreeSet<usize>,
    pub point_count: usize,
}

impl TileFillTool {
    pub fn keeps_node_tool(&self) -> bool {
        self.open && (self.edit_tile || matches!(self.geometry, Some(Feature::Fillet { .. })))
    }
}

pub fn draw(
    ctx: &egui::Context,
    tool: &mut TileFillTool,
    anchor: egui::Pos2,
    selected: Option<&[ObjectId]>,
    selected_bounds: Option<[f64; 4]>,
    corners: Option<&PickedCorners>,
    note: Option<&str>,
) -> (bool, bool) {
    if let Some(feature) = &mut tool.geometry {
        let before = feature.clone();
        let source = selected.and_then(|ids| match ids {
            [id] => Some(*id),
            _ => None,
        });
        let event = geometry_dialog(ctx, feature, anchor, source, corners, note);
        if *feature != before {
            tool.revision = tool.revision.wrapping_add(1);
        }
        return event;
    }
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
            crate::csd::scroll(ui, 96.0, |ui| {
                let single = selected.and_then(|ids| match ids {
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
                    let ids = selected.filter(|ids| !ids.is_empty() && !ids.contains(&tool.fill.boundary));
                    if ui.add_enabled(ids.is_some(), egui::Button::new(tr("Use selection as keep-outs")))
                        .on_disabled_hover_text(tr("Select closed outlines other than the fill boundary.")).clicked()
                    {
                        if let Some(ids) = ids {
                            tool.fill.keep_outs = ids.to_vec();
                        }
                    }
                    ui.label(tool.fill.keep_outs.len().to_string());
                    if !tool.fill.keep_outs.is_empty() && ui.button(tr("Clear")).clicked() {
                        tool.fill.keep_outs.clear();
                    }
                });

                crate::widgets::check(ui, &mut tool.use_custom, tr("Custom master"));
                if tool.use_custom {
                    let ids = selected.filter(|ids| !ids.is_empty() && !ids.contains(&tool.fill.boundary));
                    if ui.add_enabled(ids.is_some(), egui::Button::new(tr("Use selection as master")))
                        .on_disabled_hover_text(tr("Select the closed outlines for the master tile.")).clicked()
                    {
                        if let (Some(ids), Some([x0, y0, x1, y1])) = (ids, selected_bounds) {
                            if tool.master.is_empty() {
                                tool.master_origin_mm = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
                            }
                            tool.master = ids.to_vec();
                        }
                    }
                    lengths(ui, tr("Master origin"), &mut tool.master_origin_mm, -10000.0);
                    lengths(ui, tr("Cell width and height"), &mut tool.master_size_mm, 0.1);
                    ui.toggle_value(&mut tool.edit_tile, tr("Edit Tile"));
                } else {
                    tool.edit_tile = false;
                    egui::ComboBox::from_id_salt("tile_preset")
                        .selected_text(preset_name(tool.preset))
                        .show_ui(ui, |ui| {
                            for shape in [Preset::Square, Preset::Diamond, Preset::Triangle, Preset::Hexagon] {
                                ui.selectable_value(&mut tool.preset, shape, preset_name(shape));
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.label(tr("Tile size"));
                        length(ui, &mut tool.size_mm, 0.1);
                        ui.weak(crate::widgets::len_unit(ui));
                        ui.label(tr("Coverage"));
                        crate::widgets::num(ui, [54.0, 24.0], &mut tool.coverage, 1.0, 100.0, 1.0, 1, "");
                        ui.weak("%");
                    });
                }

                lengths(ui, tr("Offset from the centre"), &mut tool.fill.offset_mm, -10000.0);
                ui.horizontal(|ui| {
                    ui.label(tr("Orientation"));
                    crate::widgets::num_kind(ui, [54.0, 24.0], &mut tool.fill.rotation_deg, -360.0, 360.0, 1.0, 1, "", crate::widgets::NumberKind::Angle);
                    ui.weak("°");
                });
                crate::widgets::check(ui, &mut tool.whole, tr("Keep whole shapes"));
                if !tool.whole {
                    ui.horizontal(|ui| {
                        ui.label(tr("Minimum fragment area"));
                        area(ui, &mut tool.min_area_mm2);
                    });
                }
                if let Some(note) = note {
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
    (apply, close)
}

fn geometry_dialog(
    ctx: &egui::Context,
    feature: &mut Feature,
    anchor: egui::Pos2,
    candidate: Option<ObjectId>,
    picked: Option<&PickedCorners>,
    note: Option<&str>,
) -> (bool, bool) {
    let title = feature.label();
    let mut apply = false;
    let mut close = false;
    egui::Window::new("Linked geometry")
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .current_pos(crate::csd::spot(ctx, "Linked geometry", anchor))
        .show(
            ctx,
            crate::csd::trapped(|ui| {
                ui.set_width(crate::csd::dialog_w(300.0));
                close |= crate::csd::dialog_header_help(ui, title, true, |ui| {
                    ui.label(tr("The outline follows changes to its source."));
                });
                match feature {
                    Feature::Offset { offset } => {
                        if let Some(new) = source_control(ui, offset.source, candidate) {
                            offset.source = new;
                        }
                        ui.horizontal(|ui| {
                            ui.label(tr("Distance"));
                            length(ui, &mut offset.distance_mm, 0.001);
                            ui.weak(crate::widgets::len_unit(ui));
                        });
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut offset.side, OffsetSide::Inside, tr("Inward"));
                            ui.selectable_value(
                                &mut offset.side,
                                OffsetSide::Outside,
                                tr("Outward"),
                            );
                            ui.selectable_value(&mut offset.side, OffsetSide::Both, tr("Both"));
                        });
                    }
                    Feature::Fillet {
                        source,
                        radius_mm,
                        corners,
                        point_count,
                    } => {
                        if let Some(new) = source_control(ui, *source, candidate) {
                            *source = new;
                            *corners = None;
                            *point_count = None;
                        }
                        ui.horizontal(|ui| {
                            ui.label(tr("Radius"));
                            length(ui, radius_mm, 0.001);
                            ui.weak(crate::widgets::len_unit(ui));
                        });
                        if let Some(corners) = corners.as_ref() {
                            ui.label(tr_f(
                                "Selected corners: {count}",
                                &[("count", &corners.len())],
                            ));
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    picked.is_some(),
                                    egui::Button::new(tr("Use selected corners")),
                                )
                                .on_disabled_hover_text(tr("Select points in Edit points first."))
                                .clicked()
                            {
                                if let Some(picked) = picked {
                                    *source = picked.source;
                                    *corners = Some(picked.points.clone());
                                    *point_count = Some(picked.point_count);
                                }
                            }
                            if corners.is_some() && ui.button(tr("Use all corners")).clicked() {
                                *corners = None;
                                *point_count = None;
                            }
                        });
                    }
                    // the field would bring the mark that the plug has to be placed again into its range
                    f if patiocnc_core::shapes::linked::placeless(f) => {
                        ui.label(tr("The place of this plug is not known. Switch 'Cut from a separate piece' on or off in its plug operation: that places the plug again."));
                    }
                    Feature::InlayPlug { center_mm, .. } => {
                        lengths(ui, tr("Plug center"), center_mm, -10000.0);
                        ui.weak(tr("On its own blank: from the blank's lower-left corner. On the main stock: from the pocket's centre."));
                        ui.label(tr(
                            "Adjust the fit clearance under Gap on the plug operation.",
                        ));
                    }
                    Feature::Tile { .. } => {}
                }
                if let Some(note) = note {
                    crate::msg::line(ui, crate::app::Level::Warning, note);
                }
                ui.horizontal(|ui| {
                    apply = ui.button(tr("OK")).clicked();
                    close |= ui.button(tr("Cancel")).clicked();
                });
            }),
        );
    (apply, close)
}

fn source_control(
    ui: &mut egui::Ui,
    source: ObjectId,
    candidate: Option<ObjectId>,
) -> Option<ObjectId> {
    let candidate = candidate.filter(|id| *id != source);
    ui.horizontal(|ui| {
        ui.label(tr_f("Shape {id}", &[("id", &source)]));
        ui.add_enabled(
            candidate.is_some(),
            egui::Button::new(tr("Use selection as source")),
        )
        .on_disabled_hover_text(tr("Select one closed outline."))
        .clicked()
        .then_some(candidate)
        .flatten()
    })
    .inner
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

fn area(ui: &mut egui::Ui, mm2: &mut f64) {
    let factor = crate::widgets::len_k(ui).powi(2);
    let mut display = *mm2 / factor;
    let decimals = if factor == 1.0 { 2 } else { 4 };
    if crate::widgets::num(
        ui,
        [72.0, 24.0],
        &mut display,
        0.0,
        10000.0 / factor,
        0.1 / factor,
        decimals,
        "",
    )
    .changed()
    {
        *mm2 = display * factor;
    }
    ui.weak(if factor == 1.0 { "mm²" } else { "in²" });
}

#[cfg(test)]
mod tests {
    use patiocnc_core::selection::Selection;
    use patiocnc_core::shapes;

    /// The window of a plug that has to be placed again has no field for its place: that would bring the mark into its range.
    #[test]
    fn a_plug_without_a_place_gets_none_by_opening_its_window() {
        let ids = patiocnc_core::ids::OperationId::from_wire;
        let mut plug = super::Feature::InlayPlug {
            pocket: ids(1).unwrap(),
            plug: ids(2).unwrap(),
            sources: vec![],
            center_mm: [2_000_000.0; 2],
        };
        let field = |plug: &mut super::Feature| {
            let was = plug.clone();
            let ctx = egui::Context::default();
            let mut found = false;
            for _ in 0..3 {
                let out = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
                    let ctx = ui.ctx();
                    super::geometry_dialog(ctx, plug, egui::Pos2::ZERO, None, None, None);
                });
                found |= out.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Plug center")
                });
            }
            assert!(*plug == was, "{plug:?}");
            found
        };
        assert!(!field(&mut plug));
        if let super::Feature::InlayPlug { center_mm, .. } = &mut plug {
            *center_mm = [60.0, 40.0];
        }
        assert!(field(&mut plug));
    }

    /// The repeats of the master tile are picked as shapes are: on their outline, inside only while the master is selected.
    #[test]
    fn a_repeat_picks_its_master_on_the_outline() {
        let mut a = crate::app::App::new(None);
        a.edit(None, |d| {
            d.loops = vec![shapes::new_rect([40.0, 40.0], [60.0, 60.0], 0.0, None)];
            patiocnc_core::ids::normalize(d);
        });
        let id = a.doc.data().loops[0].id;
        a.doc.set_selection(Selection::new());
        let t = &mut a.tools.tile_fill;
        (t.open, t.edit_tile, t.use_custom) = (true, true, true);
        t.master = vec![id];
        t.master_origin_mm = [50.0, 50.0];
        t.master_size_mm = [40.0, 40.0];
        // the repeat to the right of the master
        let (edge, inside) = ([80.3, 50.0], [90.0, 50.0]);
        let target = |a: &crate::app::App, p| a.pick_target(p, 1.0).map(|h| h.shape);
        assert_eq!(a.pick_shape(edge, 1.0), Some(id));
        assert_eq!(target(&a, edge), Some(id));
        assert_eq!(a.pick_shape(inside, 1.0), None);
        assert_eq!(target(&a, inside), None);
        a.doc.set_selection(Selection::from([id]));
        assert_eq!(target(&a, inside), Some(id));
        assert_eq!(a.pick_shape(inside, 1.0), None);
        // without the tile view there are no repeats
        a.tools.tile_fill.edit_tile = false;
        assert_eq!(target(&a, edge), None);
        assert_eq!(target(&a, inside), None);
    }
}
