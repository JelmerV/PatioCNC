//! Pick drawing inputs, configure a fill, then apply its preview as one drawing group.

use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};

pub struct TileFillTool {
    pub open: bool,
    pub fill: TileFill,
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

impl TileFillTool {
    pub fn open(&mut self, boundary: ObjectId) {
        *self = Self {
            open: true,
            ..Self::default()
        };
        self.fill.boundary = boundary;
    }
}

pub fn draw(
    ctx: &egui::Context,
    tool: &mut TileFillTool,
    anchor: egui::Pos2,
    selected: Option<&[ObjectId]>,
    selected_bounds: Option<[f64; 4]>,
    note: Option<&str>,
) -> (bool, bool) {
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
                            tool.master = ids.to_vec();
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
                        ui.weak(crate::widgets::len_unit(ui));
                        ui.label(tr("Coverage"));
                        crate::widgets::num(ui, [54.0, 24.0], &mut tool.coverage, 1.0, 100.0, 1.0, 1, "");
                        ui.weak("%");
                    });
                }

                lengths(ui, tr("Repeat origin"), &mut tool.fill.repeat_origin_mm, -10000.0);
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
