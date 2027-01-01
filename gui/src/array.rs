//! Array and copy: repeat the selected shapes in a grid, around a circle or along a path.
use crate::app::App;
use crate::fields::{self, row::Section};
use crate::theme::space;
use crate::widgets::Tip;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{GridArray, ProjectData};
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::FieldKind;
use patiocnc_core::why::Copies;
use patiocnc_core::{arrays, shapes};

/// Most copies one array may make (a guard against typing a huge count).
const MAX_COPIES: usize = 500;

#[derive(Clone)]
pub struct ArrayTool {
    pub open: bool,
    pub circular: bool,
    /// Third mode: copies placed along another shape.
    pub along: bool,
    /// The shape the copies follow (by id), and whether the next canvas click chooses it.
    pub path: Option<ObjectId>,
    pub picking: bool,
    /// Copies along the path (the original not counted).
    pub pcount: f64,
    pub cols: f64,
    pub rows: f64,
    /// Space between neighbouring copies (edge to edge), or centre-to-centre pitch when `centres` is on, mm.
    pub gap_x: f64,
    pub gap_y: f64,
    pub centres: bool,
    /// Extra offset along X for every other row, and along Y for every other column, mm.
    pub row_shift: f64,
    pub col_shift: f64,
    pub mir_col_x: bool,
    pub mir_col_y: bool,
    pub mir_row_x: bool,
    pub mir_row_y: bool,
    pub rev_x: bool,
    pub rev_y: bool,
    /// Keep the grid as a live ("virtual") array until flattened.
    pub virtual_array: bool,
    /// Live array being edited, if any.
    pub editing: Option<i64>,
    /// Number of shapes in the ring, the original included.
    pub count: f64,
    /// The centre of the ring, in the drawing. The form counts it from the corner of the active sheet.
    pub cx: f64,
    pub cy: f64,
    /// The sheet, with its corner, whose middle the centre started from: another one starts from its own.
    centre_on: Option<(ObjectId, [f64; 2])>,
    pub angle: f64,
    pub rotate: bool,
}

impl Default for ArrayTool {
    fn default() -> Self {
        ArrayTool {
            open: false,
            circular: false,
            along: false,
            path: None,
            picking: false,
            pcount: 5.0,
            cols: 3.0,
            rows: 1.0,
            gap_x: 5.0,
            gap_y: 5.0,
            centres: false,
            row_shift: 0.0,
            col_shift: 0.0,
            mir_col_x: false,
            mir_col_y: false,
            mir_row_x: false,
            mir_row_y: false,
            rev_x: false,
            rev_y: false,
            virtual_array: true,
            editing: None,
            count: 6.0,
            cx: 0.0,
            cy: 0.0,
            centre_on: None,
            angle: 360.0,
            rotate: true,
        }
    }
}

impl ArrayTool {
    /// Loads the settings of the live array the selection belongs to, if any.
    pub fn load_from(&mut self, d: &ProjectData, sel: &Selection) {
        if let Some(g) = arrays::array_of(d, sel.iter()) {
            self.editing = Some(g.id);
            self.circular = false;
            self.along = false;
            self.picking = false;
            self.virtual_array = true;
            self.cols = g.cols as f64;
            self.rows = g.rows as f64;
            self.gap_x = g.sx;
            self.gap_y = g.sy;
            self.centres = g.centres;
            self.row_shift = g.row_shift;
            self.col_shift = g.col_shift;
            self.mir_col_x = g.mir_col_x;
            self.mir_col_y = g.mir_col_y;
            self.mir_row_x = g.mir_row_x;
            self.mir_row_y = g.mir_row_y;
            self.rev_x = g.rev_x;
            self.rev_y = g.rev_y;
        } else {
            self.editing = None;
        }
    }

    pub fn grid(&self) -> GridArray {
        GridArray {
            id: self.editing.unwrap_or(0),
            cols: (self.cols.round() as i64).clamp(1, 100) as u32,
            rows: (self.rows.round() as i64).clamp(1, 100) as u32,
            sx: self.gap_x,
            sy: self.gap_y,
            centres: self.centres,
            row_shift: self.row_shift,
            col_shift: self.col_shift,
            mir_col_x: self.mir_col_x,
            mir_col_y: self.mir_col_y,
            mir_row_x: self.mir_row_x,
            mir_row_y: self.mir_row_y,
            rev_x: self.rev_x,
            rev_y: self.rev_y,
        }
    }
}

impl App {
    /// Turns a live grid array into independent shapes.
    pub fn flatten_array(&mut self, id: i64) {
        if !self.doc.data().arrays.iter().any(|g| g.id == id) {
            return;
        }
        let r = patiocnc_core::commands::arrays::flatten(&mut self.doc, id);
        let added = self.command(r).unwrap_or_default();
        if self.tools.array.editing == Some(id) {
            self.tools.array.editing = None;
        }
        self.doc.sel_mut().extend(added);
    }

    /// Ends a live grid array, keeping only its originals.
    pub fn remove_array(&mut self, id: i64) {
        if !self.doc.data().arrays.iter().any(|g| g.id == id) {
            return;
        }
        let r = patiocnc_core::commands::arrays::remove(&mut self.doc, id);
        self.command(r);
        if self.tools.array.editing == Some(id) {
            self.tools.array.editing = None;
        }
    }

    /// Adds copies of the selected shapes (or creates/updates a live grid array), keeping the originals. Returns a message when nothing was made.
    pub fn array_selection(&mut self) -> Option<String> {
        if self.doc.selection().is_empty() {
            return Some(tr("Select one or more shapes first.").into());
        }
        // the tool stays open while the selection changes, so its menu entry's refusal is not enough
        let a = &self.tools.array;
        let how = match (a.along || a.circular, a.virtual_array) {
            (true, _) => Copies::Steps,
            (false, true) => Copies::Live,
            (false, false) => Copies::Grid,
        };
        // an update is of the live array, not of the selection, and one cell makes no copy
        let d = self.doc.data();
        let updates = a
            .editing
            .is_some_and(|id| d.arrays.iter().any(|x| x.id == id));
        let why = match how != Copies::Steps && (updates || a.grid().cell_count() <= 1) {
            true => patiocnc_core::why::group_shape(d, self.doc.selection()),
            false => patiocnc_core::why::array(d, self.doc.selection(), how),
        };
        if let Some(why) = why {
            return Some(tr(why).into());
        }
        let a = self.tools.array.clone();
        let src: Vec<usize> = patiocnc_core::ids::positions(self.doc.data(), self.doc.selection());
        let src_ids: Vec<ObjectId> = self.doc.selection().iter().copied().collect();
        let sel = self.doc.selection().clone();
        let insts = patiocnc_core::parts::selected_instances(self.doc.data(), &sel);
        let Some(b) = patiocnc_core::parts::selection_bbox(self.doc.data(), &sel) else {
            return Some(tr("Nothing to copy.").into());
        };
        // placed Parts are copied as placements of their Part, in a grid; a circle or a path needs shapes
        if !insts.is_empty() && (a.along || a.circular) {
            return Some(tr("Groups are copied in a grid: ungroup them to copy the shapes round a circle or along a path.").into());
        }
        if !insts.is_empty() && !a.along && !a.circular {
            let g = a.grid();
            let total = g.cell_count();
            if total <= 1 && a.editing.is_none() {
                return Some(tr("Nothing to copy: use more than one column, row or copy.").into());
            }
            if let Some(id) = a
                .editing
                .filter(|id| self.doc.data().arrays.iter().any(|x| x.id == *id))
            {
                if total <= 1 {
                    let r = patiocnc_core::commands::arrays::remove(&mut self.doc, id);
                    self.command(r);
                } else if a.virtual_array {
                    let r = patiocnc_core::commands::arrays::update(&mut self.doc, id, g, false);
                    self.command(r);
                } else {
                    let r = patiocnc_core::commands::arrays::update(&mut self.doc, id, g, true);
                    let added = self.command(r).unwrap_or_default();
                    self.doc.sel_mut().extend(added);
                }
                return None;
            }
            if a.virtual_array {
                let r = patiocnc_core::commands::arrays::create_for(&mut self.doc, &sel, g, false);
                self.command(r);
            } else {
                // copies of their own: a live grid made and flattened at once
                let r = patiocnc_core::commands::arrays::create_for(&mut self.doc, &sel, g, true);
                let added = self.command(r).unwrap_or_default();
                self.doc.sel_mut().extend(added);
            }
            return None;
        }
        if !a.along && !a.circular {
            let g = a.grid();
            let total = g.cell_count();
            let copies_n = total.saturating_sub(1) * src.len();
            if total <= 1 && a.editing.is_none() {
                return Some(tr("Nothing to copy: use more than one column, row or copy.").into());
            }
            if copies_n > MAX_COPIES {
                return Some(tr_f(
                    "That would make {n} shapes; the limit is {max}.",
                    &[("n", &copies_n), ("max", &MAX_COPIES)],
                ));
            }
            if a.virtual_array {
                if let Some(id) = a
                    .editing
                    .filter(|id| self.doc.data().arrays.iter().any(|x| x.id == *id))
                {
                    if total <= 1 {
                        let r = patiocnc_core::commands::arrays::remove(&mut self.doc, id);
                        self.command(r);
                    } else {
                        let r =
                            patiocnc_core::commands::arrays::update(&mut self.doc, id, g, false);
                        self.command(r);
                    }
                } else {
                    let r =
                        patiocnc_core::commands::arrays::create_for(&mut self.doc, &sel, g, false);
                    self.command(r);
                }
                return None;
            }
            // real (non-virtual) grid array: bake the copies directly into the drawing
            if let Some(id) = a
                .editing
                .filter(|id| self.doc.data().arrays.iter().any(|x| x.id == *id))
            {
                let r = patiocnc_core::commands::arrays::update(&mut self.doc, id, g, true);
                let added = self.command(r).unwrap_or_default();
                self.doc.sel_mut().extend(added);
                return None;
            }
            let r = patiocnc_core::commands::arrays::copy_grid(&mut self.doc, &sel, &g);
            let r = self.command(r).unwrap_or_default();
            self.doc
                .set_selection(src_ids.iter().copied().chain(r).collect());
            return None;
        }
        // circle or along a path
        use patiocnc_core::commands::arrays::Step;
        let mut steps: Vec<Step> = Vec::new();
        if a.along {
            let Some(pl) = &a.path.and_then(|pid| self.shape_in_place(pid)) else {
                return Some(
                    tr("Pick the path: click Pick path, then a shape in the drawing.").into(),
                );
            };
            let mut v = shapes::points(pl);
            if pl.closed() && v.len() > 2 {
                v.push(v[0]);
            }
            let lens: Vec<f64> = v
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .collect();
            let total: f64 = lens.iter().sum();
            if v.len() < 2 || total < 1e-6 {
                return Some(tr("That shape has no length to follow.").into());
            }
            let n = (a.pcount.round() as i64).max(1) as usize;
            let closed = pl.closed() && v.len() > 3;
            let c0 = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            // the point and the direction of travel at a distance along the path
            let at = |d: f64| -> ([f64; 2], f64) {
                let mut left = d;
                for (k, w) in v.windows(2).enumerate() {
                    if left <= lens[k] || k == lens.len() - 1 {
                        let t = if lens[k] > 0.0 {
                            (left / lens[k]).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        return (
                            [
                                w[0][0] + (w[1][0] - w[0][0]) * t,
                                w[0][1] + (w[1][1] - w[0][1]) * t,
                            ],
                            (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]).to_degrees(),
                        );
                    }
                    left -= lens[k];
                }
                (v[0], 0.0)
            };
            let a0 = at(0.0).1;
            for k in 0..n {
                let d = if closed {
                    total * k as f64 / n as f64
                } else if n == 1 {
                    0.0
                } else {
                    total * k as f64 / (n - 1) as f64
                };
                let (p, ang) = at(d);
                steps.push(Step::Place(
                    p[0] - c0[0],
                    p[1] - c0[1],
                    if a.rotate { ang - a0 } else { 0.0 },
                ));
            }
        } else {
            let n = (a.count.round() as i64).max(2) as usize;
            let full = a.angle.abs() >= 359.999;
            let each = if full {
                a.angle / n as f64
            } else {
                a.angle / (n - 1) as f64
            };
            let c0 = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            for k in 1..n {
                let th = each * k as f64;
                if a.rotate {
                    steps.push(Step::Turn(th));
                } else {
                    let (sn, cs) = th.to_radians().sin_cos();
                    let (x, y) = (c0[0] - a.cx, c0[1] - a.cy);
                    steps.push(Step::Shift(
                        a.cx + x * cs - y * sn - c0[0],
                        a.cy + x * sn + y * cs - c0[1],
                    ));
                }
            }
        }
        if steps.is_empty() {
            return Some(tr("Nothing to copy: use more than one column, row or copy.").into());
        }
        if steps.len() * src.len() > MAX_COPIES {
            return Some(tr_f(
                "That would make {n} shapes; the limit is {max}.",
                &[("n", &(steps.len() * src.len())), ("max", &MAX_COPIES)],
            ));
        }
        let (cx, cy) = (a.cx, a.cy);
        let c0 = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let r =
            patiocnc_core::commands::arrays::copy_steps(&mut self.doc, &sel, &steps, [cx, cy], c0);
        let made = self.command(r).unwrap_or_default();
        self.doc
            .set_selection(src_ids.iter().copied().chain(made).collect());
        None
    }
}

pub const HELP: &[&str] = &[
    n_("Grid repeats the selected shapes in columns and rows, keeping their operations. With Live array on, edits to the originals update every copy until you Flatten them into shapes of their own."),
    n_("Row shift moves every other row sideways along X (a brick pattern). Advanced has centre-to-centre spacing, column shift, alternating mirror and reverse direction."),
    n_("Along a path, click Pick path and then a shape in the drawing: the copies are spaced evenly along it, the first at its start and, on an open path, the last at its end. Turn the copies makes them follow the path's direction."),
    n_("Around a circle, Copies includes the original. With 360° the copies are spaced evenly all the way round."),
];

/// The live array that Apply changes: the one that is being edited, in the Grid mode.
fn updates(a: &ArrayTool) -> Option<i64> {
    a.editing.filter(|_| !a.circular && !a.along)
}

/// Why Apply has nothing to copy.
pub fn why(app: &App) -> Option<String> {
    let none = app.doc.selection().is_empty();
    none.then(|| tr("Select the shapes to copy first").into())
}

/// What the preview says: why it shows nothing.
pub fn warns(app: &App) -> Option<String> {
    // with nothing selected the first line says so already
    let note = (app.canvas.ghost.note_of("array")).filter(|_| !app.doc.selection().is_empty());
    note.map(String::from)
}

impl App {
    /// The array being edited, the centre of the circle and the preview follow the document.
    pub fn follow_array(&mut self) {
        if !self.tools.array.open {
            self.canvas.ghost.clear_if("array");
            self.tools.clear_note("array");
            return;
        }
        if let Some(id) = self.tools.array.editing {
            if !self.doc.data().arrays.iter().any(|g| g.id == id) {
                self.tools.array.editing = None;
            }
        }
        let [x0, y0, x1, y1] = self.sheet().rect();
        let sheet = self.active_sheet();
        let on = Some((sheet, [x0, y0]));
        let a = &mut self.tools.array;
        if a.centre_on != on {
            match a.centre_on {
                // the sheet made room for another one, and what is on it went along
                Some((id, [x, y])) if id == sheet => (a.cx, a.cy) = (a.cx + x0 - x, a.cy + y0 - y),
                _ => (a.cx, a.cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0),
            }
            a.centre_on = on;
        }
        let flags = (a.centres as u64)
            | ((a.mir_col_x as u64) << 1)
            | ((a.mir_col_y as u64) << 2)
            | ((a.mir_row_x as u64) << 3)
            | ((a.mir_row_y as u64) << 4)
            | ((a.rev_x as u64) << 5)
            | ((a.rev_y as u64) << 6)
            | ((a.virtual_array as u64) << 7);
        // the array as it is now, which an undo changes too
        let edited = self
            .doc
            .data()
            .arrays
            .iter()
            .find(|g| Some(g.id) == a.editing);
        let mut now = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&format!("{edited:?}"), &mut now);
        let params = [
            std::hash::Hasher::finish(&now),
            a.circular as u64,
            a.along as u64,
            a.path.map_or(u64::MAX, |p| p.get()),
            a.pcount.to_bits(),
            a.cols.to_bits(),
            a.rows.to_bits(),
            a.gap_x.to_bits(),
            a.gap_y.to_bits(),
            a.row_shift.to_bits(),
            a.col_shift.to_bits(),
            flags,
            a.editing.map_or(u64::MAX, |i| i as u64),
            a.count.to_bits(),
            a.cx.to_bits(),
            a.cy.to_bits(),
            a.angle.to_bits(),
            a.rotate as u64,
        ];
        self.preview("array", &params, |x| x.array_selection());
    }

    /// Makes the copies, or changes the live array that is being edited, and goes on with the array that is selected then.
    pub fn apply_array(&mut self) {
        if self.run_tool("array", |a| a.array_selection()) {
            self.array_load();
        }
    }
}

/// Two switches, X and Y, as the control of one row. Whether one was changed is in the response.
fn x_and_y(ui: &mut Ui, x: &mut bool, y: &mut bool) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::M;
        let a = crate::widgets::check(ui, x, tr("X"));
        a | crate::widgets::check(ui, y, tr("Y"))
    })
    .inner
}

const PLACE: FieldKind = FieldKind::Length {
    min: -100_000.0,
    max: 100_000.0,
    speed: 0.25,
    decimals: 2,
};
const SPACE: FieldKind = FieldKind::Length {
    min: -10_000.0,
    max: 10_000.0,
    speed: 0.25,
    decimals: 2,
};
const CELLS: FieldKind = FieldKind::Count { min: 1, max: 100 };

fn grid_rows(ui: &mut Ui, a: &mut ArrayTool) {
    let (gap_x, gap_y) = match a.centres {
        true => (tr("Pitch X"), tr("Pitch Y")),
        false => (tr("Gap X"), tr("Gap Y")),
    };
    Section::new("array_grid")
        .number("cols", tr("Columns"), CELLS, &mut a.cols)
        .number("rows", tr("Rows"), CELLS, &mut a.rows)
        .number("gap_x", gap_x, SPACE, &mut a.gap_x)
        .number("gap_y", gap_y, SPACE, &mut a.gap_y)
        .number("row_shift", tr("Row shift"), SPACE, &mut a.row_shift)
        .check("live", tr("Live array"), &mut a.virtual_array)
        .tip(tr("Keep copies synced with the originals until flattened; edits to the originals update every copy"))
        .show(ui);
    ui.add_space(space::S);
    egui::CollapsingHeader::new(tr("Advanced"))
        .id_salt("array_advanced")
        .default_open(false)
        .show_unindented(ui, |ui| {
            let icon = ui.spacing().icon_width + ui.spacing().icon_spacing;
            let text = crate::panels::tw(ui, tr("X")) + crate::panels::tw(ui, tr("Y"));
            let both = 2.0 * icon + text + space::M + 2.0;
            Section::new("array_advanced")
                .check("centres", tr("Space from centres"), &mut a.centres)
                .tip(tr(
                    "Off: gap between edges. On: distance between centres of neighbouring copies",
                ))
                .number("col_shift", tr("Column shift"), SPACE, &mut a.col_shift)
                .custom("mir_col", tr("Mirror every other column"), both, |ui, _| {
                    x_and_y(ui, &mut a.mir_col_x, &mut a.mir_col_y)
                })
                .custom("mir_row", tr("Mirror every other row"), both, |ui, _| {
                    x_and_y(ui, &mut a.mir_row_x, &mut a.mir_row_y)
                })
                .custom("reverse", tr("Reverse direction"), both, |ui, _| {
                    x_and_y(ui, &mut a.rev_x, &mut a.rev_y)
                })
                .show(ui);
        });
}

impl App {
    pub fn array_form(&mut self, ui: &mut Ui) {
        let app = self;
        let editing = updates(&app.tools.array);
        let selected = patiocnc_core::arrays::array_of(app.doc.data(), app.doc.selection().iter());
        ui.label(match editing {
            Some(id) if selected.is_some_and(|g| g.id == id) => {
                tr("Editing the selected live array: Apply changes it.").to_string()
            }
            Some(_) => tr("Apply changes this live array, not what is selected now.").to_string(),
            None if app.doc.selection().is_empty() => {
                tr("Select one or more shapes first.").to_string()
            }
            None => app.sel_info().counted(),
        });
        if let Some(id) = editing {
            ui.add_space(space::S);
            ui.horizontal_wrapped(|ui| {
                let flatten = ui.button(tr("Flatten"));
                if flatten
                    .tip(tr("Turn the live copies into independent shapes"))
                    .clicked()
                {
                    app.canvas.ghost.clear();
                    app.flatten_array(id);
                }
                let remove = ui.button(tr("Remove"));
                if remove
                    .tip(tr("Remove the live array and keep only the originals"))
                    .clicked()
                {
                    app.canvas.ghost.clear();
                    app.remove_array(id);
                }
            });
        }
        ui.add_space(space::S);
        let a = &mut app.tools.array;
        let mode = if a.along { 2 } else { a.circular as usize };
        let (chosen, _) = fields::choice(
            ui,
            "array_mode",
            ui.available_width(),
            &[tr("Grid"), tr("Circle"), tr("Path")],
            &[
                tr("Rows and columns"),
                tr("Around a centre point"),
                tr("Along a line or curve"),
            ],
            mode,
        );
        if let Some(i) = chosen {
            (a.circular, a.along) = (i == 1, i == 2);
            a.picking &= i == 2;
        }
        ui.add_space(space::S);
        match (a.along, a.circular) {
            (true, _) => app.array_path_rows(ui),
            (_, true) => app.array_circle_rows(ui),
            _ => grid_rows(ui, &mut app.tools.array),
        }
    }

    fn array_circle_rows(&mut self, ui: &mut Ui) {
        let app = self;
        let [x0, y0, ..] = app.sheet().rect();
        let a = &mut app.tools.array;
        // the centre counts from the corner of the active sheet
        let (mut x, mut y) = (a.cx - x0, a.cy - y0);
        let out = Section::new("array_circle")
            .number(
                "count",
                tr("Copies"),
                FieldKind::Count { min: 2, max: 200 },
                &mut a.count,
            )
            .number(
                "angle",
                tr("Angle"),
                FieldKind::Angle {
                    min: -360.0,
                    max: 360.0,
                },
                &mut a.angle,
            )
            .number("cx", tr("Centre X"), PLACE, &mut x)
            .number("cy", tr("Centre Y"), PLACE, &mut y)
            .check("rotate", tr("Turn the copies"), &mut a.rotate)
            .tip(tr(
                "Off: the copies keep their orientation and only move round the circle",
            ))
            .show(ui);
        if out.changed("cx") {
            a.cx = x + x0;
        }
        if out.changed("cy") {
            a.cy = y + y0;
        }
    }

    fn array_path_rows(&mut self, ui: &mut Ui) {
        let app = self;
        let path = (app.tools.array.path).and_then(|id| app.shape_in_place(id));
        let chosen = match path {
            Some(l) => match app.doc.data().loops.iter().position(|x| x.id == l.id) {
                Some(i) => tr_f("shape {n}", &[("n", &(i + 1))]),
                None => tr("a shape in a group").to_string(),
            },
            None => tr("none chosen").to_string(),
        };
        let a = &mut app.tools.array;
        let label = match a.picking {
            true => tr("Click a shape\u{2026}"),
            false => tr("Pick path"),
        };
        let wide = [tr("Click a shape\u{2026}"), tr("Pick path")]
            .iter()
            .map(|s| crate::panels::tw(ui, s))
            .fold(0.0_f32, f32::max)
            + 2.0 * ui.spacing().button_padding.x
            + 2.0;
        let picking = &mut a.picking;
        Section::new("array_path")
            .custom("path", tr("Path"), wide, |ui, _| {
                let mut r = ui.add(crate::theme::components::toggle(ui, label, *picking));
                if r.clicked() {
                    *picking = !*picking;
                    r.mark_changed();
                }
                r
            })
            .tip(tr(
                "Then click the line or curve the copies should follow",
            ))
            .note(chosen)
            .number(
                "pcount",
                tr("Copies"),
                FieldKind::Count { min: 1, max: 200 },
                &mut a.pcount,
            )
            .check("rotate", tr("Turn the copies"), &mut a.rotate)
            .tip(tr(
                "Off: the copies keep their orientation. On: they turn to follow the direction of the path",
            ))
            .show(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with_rect() -> App {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops.clear();
        });
        a.edit(None, |d| {
            d.loops
                .push(shapes::new_rect([0.0, 0.0], [10.0, 4.0], 0.0, None));
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        a.doc
            .set_selection([a.doc.data().loops[0].id].into_iter().collect());
        a
    }

    #[test]
    fn grid_makes_rows_and_columns() {
        let mut a = app_with_rect();
        a.tools.array.virtual_array = false;
        a.tools.array.cols = 3.0;
        a.tools.array.rows = 2.0;
        a.tools.array.gap_x = 5.0;
        a.tools.array.gap_y = 2.0;
        assert!(a.array_selection().is_none());
        assert_eq!(a.doc.data().loops.len(), 6);
        assert_eq!(a.doc.selection().len(), 6);
        let b = shapes::bbox_many(a.doc.data().loops.iter()).unwrap();
        assert!(
            (b[2] - (3.0 * 10.0 + 2.0 * 5.0)).abs() < 1e-3
                && (b[3] - (2.0 * 4.0 + 2.0)).abs() < 1e-3,
            "{b:?}"
        );
    }

    #[test]
    fn live_grid_updates_and_flattens() {
        let mut a = app_with_rect();
        a.tools.array.cols = 2.0;
        a.tools.array.rows = 2.0;
        a.tools.array.gap_x = 5.0;
        a.tools.array.gap_y = 2.0;
        a.tools.array.row_shift = 3.0;
        assert!(a.array_selection().is_none());
        assert_eq!(a.doc.data().arrays.len(), 1);
        assert_eq!(a.doc.data().loops.len(), 1);
        let id = a.doc.data().arrays[0].id;
        assert_eq!(patiocnc_core::expand::cutting(a.doc.data()).loops.len(), 4);
        a.tools.array.load_from(a.doc.data(), a.doc.selection());
        assert_eq!(a.tools.array.editing, Some(id));
        a.tools.array.cols = 3.0;
        assert!(a.run_tool("array", |x| x.array_selection()));
        assert_eq!(patiocnc_core::expand::cutting(a.doc.data()).loops.len(), 6);
        a.flatten_array(id);
        assert!(a.doc.data().arrays.is_empty());
        assert_eq!(a.doc.data().loops.len(), 6);
    }

    /// The tool counts a group as a group, as the bar over the drawing does.
    #[test]
    fn a_selected_group_is_called_a_group() {
        let mut a = app_with_rect();
        let l = shapes::new_rect([20.0, 0.0], [30.0, 4.0], 0.0, None);
        patiocnc_core::commands::modify::add_shape(&mut a.doc, l).unwrap();
        let both: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
        patiocnc_core::commands::groups::group(&mut a.doc, &both).unwrap();
        a.doc
            .set_selection([a.doc.data().instances[0].id].into_iter().collect());
        let ctx = egui::Context::default();
        a.tools.array.open = true;
        let mut said = String::new();
        for _ in 0..3 {
            let out = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
                a.follow_array();
                a.array_form(ui);
            });
            said = format!("{:?}", out.shapes);
        }
        assert!(said.contains("1 group selected."), "{said}");
        assert!(!said.contains("1 shape selected."), "{said}");
    }

    #[test]
    fn circle_spaces_copies_evenly() {
        let mut a = app_with_rect();
        a.tools.array.circular = true;
        a.tools.array.count = 4.0;
        a.tools.array.angle = 360.0;
        a.tools.array.cx = 5.0;
        a.tools.array.cy = -20.0;
        assert!(a.array_selection().is_none());
        assert_eq!(a.doc.data().loops.len(), 4);
        // turned copies are polygons, not rectangles
        assert!(a.doc.data().loops[1].rc.is_none());
        // the copy 180 degrees round sits on the other side of the centre
        let b = shapes::bbox(&a.doc.data().loops[2]).unwrap();
        assert!(
            ((b[0] + b[2]) / 2.0 - 5.0).abs() < 1e-2
                && ((b[1] + b[3]) / 2.0 - (-42.0)).abs() < 1e-2,
            "{b:?}"
        );
    }

    /// The ring starts round the middle of the active sheet, also when another one became active after the tool was used, and the
    /// fields count from that sheet's corner.
    #[test]
    fn the_centre_of_a_circle_is_of_the_active_sheet() {
        let mut a = app_with_rect();
        a.edit(None, |d| (d.stock.w, d.stock.h) = (200.0, 100.0));
        a.tools.array.open = true;
        a.tools.array.circular = true;
        let ctx = egui::Context::default();
        let show = |a: &mut App| {
            let mut said = String::new();
            for _ in 0..3 {
                let out = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
                    a.follow_array();
                    a.array_form(ui);
                });
                said = format!("{:?}", out.shapes);
            }
            (said, [a.tools.array.cx, a.tools.array.cy])
        };
        assert_eq!(show(&mut a).1, [100.0, 50.0]);
        a.tools.array.cx = 30.0;
        assert_eq!(show(&mut a).1, [30.0, 50.0], "what was typed stays");
        a.add_sheet();
        let [x, y, ..] = a.sheet().rect();
        assert!(x >= 200.0);
        let (said, at) = show(&mut a);
        assert_eq!(at, [x + 100.0, y + 50.0]);
        assert!(
            said.contains("\"100\"") && said.contains("\"50\""),
            "{said}"
        );
    }

    #[test]
    fn copies_follow_a_path_and_turn_with_it() {
        let mut a = app_with_rect();
        // an L-shaped open path: 100 along X, then 100 up
        let mut l =
            shapes::new_poly(&[[0.0, 50.0], [100.0, 50.0], [100.0, 150.0]], false, None).unwrap();
        a.edit(None, |d| {
            l.id = patiocnc_core::ids::fresh(d);
        });
        let path_id = l.id;
        a.edit(None, |d| {
            d.loops.push(l);
        });
        a.tools.array.along = true;
        a.tools.array.path = Some(path_id);
        a.tools.array.pcount = 3.0;
        a.tools.array.rotate = true;
        assert!(a.array_selection().is_none());
        assert_eq!(a.doc.data().loops.len(), 5);
        // the last copy sits at the path's end and has turned a quarter turn
        let b = shapes::bbox(&a.doc.data().loops[4]).unwrap();
        assert!(
            ((b[0] + b[2]) / 2.0 - 100.0).abs() < 1e-2
                && ((b[1] + b[3]) / 2.0 - 150.0).abs() < 1e-2,
            "{b:?}"
        );
        assert!(
            (b[2] - b[0] - 4.0).abs() < 1e-2 && (b[3] - b[1] - 10.0).abs() < 1e-2,
            "{b:?}"
        );
    }

    #[test]
    fn a_path_must_be_chosen() {
        let mut a = app_with_rect();
        a.tools.array.along = true;
        assert!(a.array_selection().unwrap().contains("Pick the path"));
    }

    #[test]
    fn nothing_selected_or_too_many_is_refused() {
        let mut a = app_with_rect();
        let id = a.doc.data().loops[0].id;
        a.doc.sel_mut().clear();
        assert!(a.array_selection().is_some());
        a.doc.set_selection([id].into_iter().collect());
        a.tools.array.cols = 100.0;
        a.tools.array.rows = 100.0;
        assert!(a.array_selection().unwrap().contains("limit"));
        assert_eq!(a.doc.data().loops.len(), 1);
    }

    #[test]
    fn an_apply_that_changes_nothing_talks_in_the_tool_not_the_banner() {
        let mut a = app_with_rect();
        a.tools.array.cols = 1.0;
        a.tools.array.rows = 1.0;
        let changed = a.run_tool("array", |a| a.array_selection());
        assert!(!changed);
        assert!(a.ui.error.is_none(), "banner: {:?}", a.ui.error);
        assert!(a
            .tools
            .note
            .as_ref()
            .is_some_and(|(k, m)| *k == "array" && m.contains("Nothing to copy")));
        // a working apply clears the note and changes the drawing
        a.tools.array.cols = 2.0;
        assert!(a.run_tool("array", |a| a.array_selection()));
        assert!(a.tools.note.is_none());
    }

    /// While a live array is edited, the copies that stay as they are keep being drawn; the preview holds the others only.
    #[test]
    fn the_preview_replaces_only_the_copies_that_change() {
        let mut a = app_with_rect();
        a.tools.array.open = true;
        (a.tools.array.cols, a.tools.array.gap_x) = (3.0, 5.0);
        let seen = |a: &mut App| {
            a.follow_array();
            let g = &a.canvas.ghost;
            let replaced: Vec<u32> = g.hide_copies.iter().map(|c| c.2 .1).collect();
            (g.loops.len(), replaced)
        };
        assert_eq!(seen(&mut a), (2, vec![]), "nothing is made yet");
        a.apply_array();
        assert!(a.tools.array.editing.is_some());
        assert_eq!(seen(&mut a), (0, vec![]), "as it was applied");
        a.tools.array.cols = 4.0;
        assert_eq!(seen(&mut a), (1, vec![]), "one more");
        a.tools.array.cols = 2.0;
        assert_eq!(seen(&mut a), (0, vec![2]), "one less");
        (a.tools.array.cols, a.tools.array.gap_x) = (3.0, 6.0);
        assert_eq!(seen(&mut a), (2, vec![1, 2]), "both move");
        // what an undo takes back is shown as the change it is
        a.tools.array.gap_x = 5.0;
        assert_eq!(seen(&mut a), (0, vec![]));
        a.tools.array.cols = 4.0;
        a.apply_array();
        assert_eq!(seen(&mut a), (0, vec![]));
        a.run_action(
            &egui::Context::default(),
            crate::app::actions::ActionId::Undo,
        );
        assert_eq!(seen(&mut a), (1, vec![]));
    }

    /// A group in a live array: what the preview replaces is found among the copies that are drawn.
    #[test]
    fn the_copies_of_a_group_are_replaced_too() {
        let mut a = app_with_rect();
        let l = shapes::new_rect([20.0, 0.0], [30.0, 4.0], 0.0, None);
        patiocnc_core::commands::modify::add_shape(&mut a.doc, l).unwrap();
        let both: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
        patiocnc_core::commands::groups::group(&mut a.doc, &both).unwrap();
        let group = a.doc.data().instances[0].id;
        a.doc.set_selection([group].into());
        a.tools.array.open = true;
        (a.tools.array.cols, a.tools.array.gap_x) = (3.0, 5.0);
        a.apply_array();
        a.tools.array.gap_x = 9.0;
        a.follow_array();
        let g = &a.canvas.ghost;
        assert_eq!((g.loops.len(), g.hide_copies.len()), (4, 4));
        assert!(g.hide_placed.is_empty(), "the original stays as it is");
        let drawn = patiocnc_core::expand::for_display(a.doc.data()).shapes;
        let drawn: std::collections::BTreeSet<_> = (drawn.iter())
            .filter_map(|s| crate::preview::array_copy(&s.source))
            .collect();
        assert_eq!(drawn, g.hide_copies);
    }
}
