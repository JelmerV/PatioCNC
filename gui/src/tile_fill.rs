//! Pick drawing inputs, configure a fill, then apply its preview as one drawing group.

use crate::fields::{self, row::Section};
use crate::theme::space;
use eframe::egui;
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::settings::FieldKind;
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
    /// For the corners of a fillet, which can change in the project meanwhile.
    seen: Option<patiocnc_core::shapes::Seen>,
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
            seen: None,
        }
    }
}

impl TileFillTool {
    /// Has the picked corners of a fillet keep up with what changed in the project while the window is open.
    pub fn keep_up(&mut self, d: &patiocnc_core::model::ProjectData) {
        if let Some(f) = &mut self.geometry {
            patiocnc_core::shapes::keep_up(d, self.editing, f, &mut self.seen);
        }
    }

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

    /// For the audit: the tool with a tile of its own and keep-outs.
    #[cfg(test)]
    pub fn own_tile(&mut self) {
        (self.use_custom, self.whole) = (true, false);
        self.fill.keep_outs = vec![ObjectId::NONE];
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

    /// Whether it makes or changes an outline that follows another, not a fill.
    pub fn linked_outline(&self) -> bool {
        self.geometry.is_some()
    }

    pub fn title(&self) -> &'static str {
        self.geometry
            .as_ref()
            .map_or(tr("Tile Fill"), Feature::label)
    }

    pub fn help(&self) -> &'static [&'static str] {
        const OUTLINE: &[&str] = &[n_("The outline follows changes to its source.")];
        const FILL: &[&str] = &[n_("Select closed outlines on the canvas, then use them as the boundary, keep-outs, or custom master.")];
        match self.geometry {
            Some(_) => OUTLINE,
            None => FILL,
        }
    }

    /// Why Apply cannot make the fill.
    pub fn why(&self) -> Option<String> {
        let none = self.geometry.is_none() && self.fill.boundary.is_none();
        none.then(|| tr("Choose a fill boundary first.").into())
    }
}

pub fn form(
    ui: &mut egui::Ui,
    tool: &mut TileFillTool,
    selected: Option<&[ObjectId]>,
    selected_bounds: Option<[f64; 4]>,
    corners: Option<&PickedCorners>,
) {
    if let Some(feature) = &mut tool.geometry {
        let before = feature.clone();
        let source = selected.and_then(|ids| match ids {
            [id] => Some(*id),
            _ => None,
        });
        geometry_form(ui, feature, source, corners);
        if *feature != before {
            tool.revision = tool.revision.wrapping_add(1);
        }
        return;
    }
    let before = tool.fill.clone();
    let single = selected.and_then(|ids| match ids {
        [id] => Some(*id),
        _ => None,
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                single.is_some(),
                egui::Button::new(tr("Use selection as boundary")),
            )
            .on_disabled_hover_text(tr("Select one closed outline."))
            .clicked()
        {
            if let Some(id) = single {
                tool.fill.boundary = id;
            }
        }
        if !tool.fill.boundary.is_none() {
            ui.add(egui::Label::new(tr_f("Shape {id}", &[("id", &tool.fill.boundary)])).extend());
        }
    });
    ui.horizontal_wrapped(|ui| {
        let ids = selected.filter(|ids| !ids.is_empty() && !ids.contains(&tool.fill.boundary));
        if ui
            .add_enabled(
                ids.is_some(),
                egui::Button::new(tr("Use selection as keep-outs")),
            )
            .on_disabled_hover_text(tr("Select closed outlines other than the fill boundary."))
            .clicked()
        {
            if let Some(ids) = ids {
                tool.fill.keep_outs = ids.to_vec();
            }
        }
        ui.add(egui::Label::new(tool.fill.keep_outs.len().to_string()).extend());
        if !tool.fill.keep_outs.is_empty() && ui.button(tr("Clear")).clicked() {
            tool.fill.keep_outs.clear();
        }
    });

    crate::widgets::check(ui, &mut tool.use_custom, tr("Custom master"));
    if tool.use_custom {
        let ids = selected.filter(|ids| !ids.is_empty() && !ids.contains(&tool.fill.boundary));
        if ui
            .add_enabled(
                ids.is_some(),
                egui::Button::new(tr("Use selection as master")),
            )
            .on_disabled_hover_text(tr("Select the closed outlines for the master tile."))
            .clicked()
        {
            if let (Some(ids), Some([x0, y0, x1, y1])) = (ids, selected_bounds) {
                if tool.master.is_empty() {
                    tool.master_origin_mm = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
                }
                tool.master = ids.to_vec();
            }
        }
        pair(
            ui,
            tr("Master origin"),
            AXES,
            &mut tool.master_origin_mm,
            -10000.0,
        );
        let sides = [tr("Width"), tr("Height")];
        pair(
            ui,
            tr("Cell width and height"),
            sides,
            &mut tool.master_size_mm,
            0.1,
        );
        ui.add_space(space::S);
        ui.toggle_value(&mut tool.edit_tile, tr("Edit Tile"));
    } else {
        tool.edit_tile = false;
        const SHAPES: [Preset; 4] = [
            Preset::Square,
            Preset::Diamond,
            Preset::Triangle,
            Preset::Hexagon,
        ];
        let names = SHAPES.map(preset_name);
        let now = SHAPES.iter().position(|s| *s == tool.preset).unwrap_or(0);
        let mut chosen = None;
        Section::new("tile_preset")
            .custom(
                "shape",
                tr("Shape"),
                crate::widgets::combo_fit(ui, &names),
                |ui, w| {
                    let (c, r) = fields::choice(ui, "tile_shape", w, &names, &[], now);
                    chosen = c;
                    r
                },
            )
            .number("size", tr("Tile size"), length(0.1), &mut tool.size_mm)
            .number(
                "coverage",
                tr("Coverage"),
                FieldKind::Percent {
                    min: 1.0,
                    max: 100.0,
                },
                &mut tool.coverage,
            )
            .show(ui);
        if let Some(shape) = chosen.and_then(|i| SHAPES.get(i)) {
            tool.preset = *shape;
        }
    }

    pair(
        ui,
        tr("Offset from the centre"),
        AXES,
        &mut tool.fill.offset_mm,
        -10000.0,
    );
    ui.add_space(space::S);
    let whole = tool.whole;
    let mut section = Section::new("tile_edges")
        .number(
            "turn",
            tr("Orientation"),
            FieldKind::Angle {
                min: -360.0,
                max: 360.0,
            },
            &mut tool.fill.rotation_deg,
        )
        .check("whole", tr("Keep whole shapes"), &mut tool.whole);
    if !whole {
        let mm2 = &mut tool.min_area_mm2;
        let (factor, most, decimals) = area_shown(ui);
        let wide = fields::number::need_plain(ui, 0.0, most, decimals, *mm2 / factor);
        section = section
            .custom("least", tr("Minimum fragment area"), wide, |ui, w| {
                area(ui, w, mm2)
            })
            .unit(if crate::widgets::len_k(ui) == 1.0 {
                "mm²"
            } else {
                "in²"
            });
    }
    section.show(ui);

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
}

fn geometry_form(
    ui: &mut egui::Ui,
    feature: &mut Feature,
    candidate: Option<ObjectId>,
    picked: Option<&PickedCorners>,
) {
    match feature {
        Feature::Offset { offset } => {
            if let Some(new) = source_control(ui, offset.source, candidate) {
                offset.source = new;
            }
            const SIDES: [OffsetSide; 3] =
                [OffsetSide::Inside, OffsetSide::Outside, OffsetSide::Both];
            let names = [tr("Inward"), tr("Outward"), tr("Both")];
            let now = SIDES.iter().position(|s| *s == offset.side).unwrap_or(0);
            let mut chosen = None;
            Section::new("linked_offset")
                .number(
                    "distance",
                    tr("Distance"),
                    length(0.001),
                    &mut offset.distance_mm,
                )
                .custom(
                    "side",
                    tr("Side"),
                    fields::row::seg_width(ui, &names),
                    |ui, w| {
                        let (c, r) = fields::choice(ui, "linked_side", w, &names, &[], now);
                        chosen = c;
                        r
                    },
                )
                .narrows()
                .show(ui);
            if let Some(side) = chosen.and_then(|i| SIDES.get(i)) {
                offset.side = *side;
            }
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
            Section::new("linked_fillet")
                .number("radius", tr("Radius"), length(0.001), radius_mm)
                .show(ui);
            if let Some(corners) = corners.as_ref() {
                ui.label(tr_f(
                    "Selected corners: {count}",
                    &[("count", &corners.len())],
                ));
            }
            ui.horizontal_wrapped(|ui| {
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
        Feature::InlayPlug { .. } => {
            if let Some(mut center) = feature.plug_center() {
                pair(ui, tr("Plug center"), AXES, &mut center, -10000.0);
                feature.set_plug_center(center);
            }
            ui.weak(tr("On a sheet: from the sheet's lower-left corner. Beside the pocket: from the pocket's centre."));
            ui.label(tr(
                "Adjust the fit clearance with Room under plug in the plug operation.",
            ));
        }
        Feature::Tile { .. } => {}
    }
}

fn source_control(
    ui: &mut egui::Ui,
    source: ObjectId,
    candidate: Option<ObjectId>,
) -> Option<ObjectId> {
    let candidate = candidate.filter(|id| *id != source);
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Label::new(tr_f("Shape {id}", &[("id", &source)])).extend());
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

const AXES: [&str; 2] = ["X", "Y"];

const fn length(min: f64) -> FieldKind {
    FieldKind::Length {
        min,
        max: 10000.0,
        speed: 0.1,
        decimals: 2,
    }
}

/// Two lengths under one heading.
fn pair(ui: &mut egui::Ui, title: &str, labels: [&str; 2], [a, b]: &mut [f64; 2], min: f64) {
    ui.add_space(space::S);
    ui.label(title);
    Section::new(("tile_pair", title))
        .number("a", labels[0], length(min), a)
        .number("b", labels[1], length(min), b)
        .beside()
        .show(ui);
}

/// What one shown unit of area is in mm², the largest area there is a field for, and its decimals.
fn area_shown(ui: &egui::Ui) -> (f64, f64, usize) {
    let factor = crate::widgets::len_k(ui).powi(2);
    let decimals = if factor == 1.0 { 2 } else { 4 };
    (factor, 10000.0 / factor, decimals)
}

fn area(ui: &mut egui::Ui, w: f32, mm2: &mut f64) -> egui::Response {
    let (factor, most, decimals) = area_shown(ui);
    let mut display = *mm2 / factor;
    let r = crate::widgets::num_whole(ui, w, &mut display, 0.0, most, decimals, None);
    if r.changed() {
        *mm2 = display * factor;
    }
    r
}

#[cfg(test)]
mod tests {
    use patiocnc_core::selection::Selection;
    use patiocnc_core::shapes;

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
