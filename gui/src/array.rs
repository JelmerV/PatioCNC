//! Array / copy dialog: repeat the selected shapes in a grid, around a circle or along a path.
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{GridArray, ProjectData};
use patiocnc_core::selection::Selection;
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
    pub cx: f64,
    pub cy: f64,
    pub centre_set: bool,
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
            centre_set: false,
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
        self.flattened(added);
    }

    /// Selects the copies a flattened array made, and says when those of a group are not linked to it.
    fn flattened(&mut self, made: Vec<ObjectId>) {
        if patiocnc_core::arrays::unlinked(self.doc.data(), &made) {
            self.say(
                crate::app::Level::Info,
                tr("The copies of groups are not linked: linked copies cannot keep the cutting order of this array.").into(),
            );
        }
        self.doc.sel_mut().extend(made);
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
        // the window stays open while the selection changes, so its menu entry's refusal is not enough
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
                    self.flattened(added);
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
                self.flattened(added);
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

pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if !app.tools.array.open {
        app.canvas.ghost.clear_if("array");
        if app.tools.note.as_ref().is_some_and(|(k, _)| *k == "array") {
            app.tools.note = None;
        }
        return;
    }
    if let Some(id) = app.tools.array.editing {
        if !app.doc.data().arrays.iter().any(|g| g.id == id) {
            app.tools.array.editing = None;
        }
    }
    if !app.tools.array.centre_set {
        let s = &app.doc.data().stock;
        (
            app.tools.array.cx,
            app.tools.array.cy,
            app.tools.array.centre_set,
        ) = (s.w / 2.0, s.h / 2.0, true);
    }
    {
        let a = &app.tools.array;
        let flags = (a.centres as u64)
            | ((a.mir_col_x as u64) << 1)
            | ((a.mir_col_y as u64) << 2)
            | ((a.mir_row_x as u64) << 3)
            | ((a.mir_row_y as u64) << 4)
            | ((a.rev_x as u64) << 5)
            | ((a.rev_y as u64) << 6)
            | ((a.virtual_array as u64) << 7);
        let params = [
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
        app.preview("array", &params, |x| x.array_selection());
    }
    // the window already says what to select; the preview's own message would repeat it
    let pnote = app
        .canvas
        .ghost
        .note_of("array")
        .filter(|_| !app.doc.selection().is_empty())
        .map(String::from);
    let (n, selected) = (app.doc.selection().len(), app.sel_info().counted());
    let path = (app.tools.array.path).and_then(|pid| app.shape_in_place(pid));
    let (mut apply, mut close, mut flatten, mut remove_id) = (false, false, None, None);
    egui::Window::new("Array and copy").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Array and copy", crate::csd::anchor(app))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        if crate::csd::dialog_header_help(ui, tr("Array and copy"), true, |ui| {
            ui.label(tr("Grid repeats the selected shapes in columns and rows, keeping their operations. With Live array on, edits to the originals update every copy until you Flatten them into shapes of their own."));
            ui.add_space(4.0);
            ui.label(tr("Row shift moves every other row sideways along X (a brick pattern). Advanced has centre-to-centre spacing, column shift, alternating mirror and reverse direction."));
            ui.add_space(4.0);
            ui.label(tr("Along a path, click Pick path and then a shape in the drawing: the copies are spaced evenly along it, the first at its start and, on an open path, the last at its end. Turn the copies makes them follow the path's direction."));
            ui.add_space(4.0);
            ui.label(tr("Around a circle, Copies includes the original. With 360° the copies are spaced evenly all the way round."));
        }) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
        let a = &app.tools.array;
        let updating = a.editing.is_some() && !a.circular && !a.along;
        ui.label(if n == 0 { tr("Select one or more shapes first.").to_string() } else if updating { tr("Update changes this live array, not what is selected now.").to_string() } else { selected.clone() });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (c, _) = crate::zoomcard::seg3(ui, [tr("Grid"), tr("Circle"), tr("Path")], [tr("Rows and columns"), tr("Around a centre point"), tr("Along a line or curve")], if app.tools.array.along { 2 } else { app.tools.array.circular as usize });
            if let Some(i) = c { app.tools.array.circular = i == 1; app.tools.array.along = i == 2; if i != 2 { app.tools.array.picking = false; } }
        });
        ui.add_space(6.0);
        let a = &mut app.tools.array;
        let field = |ui: &mut egui::Ui, v: &mut f64, lo: f64, hi: f64, dec: usize, unit: &str| {
            if unit == "mm" { crate::widgets::len(ui, [70.0, 24.0], v, lo, hi, 0.25, dec, ""); ui.weak(crate::widgets::len_unit(ui)); }
            else {
                if unit == "°" { crate::widgets::num_kind(ui, [70.0, 24.0], v, lo, hi, 1.0, dec, "", crate::widgets::NumberKind::Angle); }
                else { crate::widgets::num(ui, [70.0, 24.0], v, lo, hi, 1.0, dec, ""); }
                ui.weak(unit);
            }
        };
        // the same label columns in both modes, so the dialog does not change width when you switch
        let l1 = [tr("Columns"), tr("Gap X"), tr("Pitch X"), tr("Row shift"), tr("Copies"), tr("Centre X")].iter().map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
        let l3 = [tr("Rows"), tr("Gap Y"), tr("Pitch Y"), tr("Angle"), tr("Centre Y")].iter().map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
        egui::Grid::new("array_grid").num_columns(4).spacing([10.0, 8.0]).show(ui, |ui| {
            if a.along {
                crate::toolmgr::rlabel(ui, l1, tr("Copies")); field(ui, &mut a.pcount, 1.0, 200.0, 0, "");
                ui.horizontal(|ui| {
                    let label = if a.picking { tr("Click a shape\u{2026}") } else { tr("Pick path") };
                    if ui.add(crate::theme::components::toggle(ui, label, a.picking)).on_hover_text(tr("Then click the line or curve the copies should follow")).clicked() { a.picking = !a.picking; }
                    let n = path.as_ref().map(|l| app.doc.data().loops.iter().position(|x| x.id == l.id));
                    ui.weak(match n { Some(Some(i)) => tr_f("shape {n}", &[("n", &(i + 1))]), Some(None) => tr("a shape in a group").to_string(), None => tr("none chosen").to_string() });
                });
                ui.end_row();
            } else if !a.circular {
                crate::toolmgr::rlabel(ui, l1, tr("Columns")); field(ui, &mut a.cols, 1.0, 100.0, 0, "");
                crate::toolmgr::rlabel(ui, l3, tr("Rows")); field(ui, &mut a.rows, 1.0, 100.0, 0, "");
                ui.end_row();
                let (lx, ly) = if a.centres { (tr("Pitch X"), tr("Pitch Y")) } else { (tr("Gap X"), tr("Gap Y")) };
                crate::toolmgr::rlabel(ui, l1, lx); field(ui, &mut a.gap_x, -10000.0, 10000.0, 2, "mm");
                crate::toolmgr::rlabel(ui, l3, ly); field(ui, &mut a.gap_y, -10000.0, 10000.0, 2, "mm");
                ui.end_row();
                crate::toolmgr::rlabel(ui, l1, tr("Row shift")); field(ui, &mut a.row_shift, -10000.0, 10000.0, 2, "mm");
                ui.end_row();
            } else {
                crate::toolmgr::rlabel(ui, l1, tr("Copies")); field(ui, &mut a.count, 2.0, 200.0, 0, "");
                crate::toolmgr::rlabel(ui, l3, tr("Angle")); field(ui, &mut a.angle, -360.0, 360.0, 1, "°");
                ui.end_row();
                crate::toolmgr::rlabel(ui, l1, tr("Centre X")); field(ui, &mut a.cx, -100000.0, 100000.0, 2, "mm");
                crate::toolmgr::rlabel(ui, l3, tr("Centre Y")); field(ui, &mut a.cy, -100000.0, 100000.0, 2, "mm");
                ui.end_row();
            }
        });
        if !a.circular && !a.along {
            ui.add_space(4.0);
            crate::widgets::check(ui, &mut a.virtual_array, tr("Live array")).tip(tr("Keep copies synced with the originals until flattened; edits to the originals update every copy"));
            ui.add_space(2.0);
            egui::CollapsingHeader::new(tr("Advanced")).default_open(false).show(ui, |ui| {
                crate::widgets::check(ui, &mut a.centres, tr("Space from centres")).tip(tr("Off: gap between edges. On: distance between centres of neighbouring copies"));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(tr("Col shift"));
                    field(ui, &mut a.col_shift, -10000.0, 10000.0, 2, "mm");
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(tr("Mirror alternate columns:"));
                    crate::widgets::check(ui, &mut a.mir_col_x, tr("X"));
                    crate::widgets::check(ui, &mut a.mir_col_y, tr("Y"));
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Mirror alternate rows:"));
                    crate::widgets::check(ui, &mut a.mir_row_x, tr("X"));
                    crate::widgets::check(ui, &mut a.mir_row_y, tr("Y"));
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Reverse direction:"));
                    crate::widgets::check(ui, &mut a.rev_x, tr("X"));
                    crate::widgets::check(ui, &mut a.rev_y, tr("Y"));
                });
            });
        }
        if a.circular || a.along {
            ui.add_space(4.0);
            crate::widgets::check(ui, &mut a.rotate, tr("Turn the copies")).tip(if a.along { tr("Off: the copies keep their orientation. On: they turn to follow the direction of the path") } else { tr("Off: the copies keep their orientation and only move round the circle") });
        }
        let editing_id = a.editing.filter(|_| !a.circular && !a.along);
        let mine = app.tools.note.as_ref().filter(|(k, _)| *k == "array").map(|(_, m)| m);
        if let Some(n) = pnote.as_ref().or(mine) { crate::msg::line(ui, crate::app::Level::Warning, n); }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let apply_lbl = if editing_id.is_some() { tr("Update") } else { tr("Apply") };
            if ui.add_enabled(n > 0, egui::Button::new(apply_lbl)).on_disabled_hover_text(tr("Select the shapes to copy first")).on_hover_text(tr("Do it and keep the window open, to go again")).clicked() { apply = true; }
            if let Some(id) = editing_id {
                if ui.button(tr("Flatten")).on_hover_text(tr("Turn the live copies into independent shapes")).clicked() { flatten = Some(id); }
                if ui.button(tr("Remove")).on_hover_text(tr("Remove the live array and keep only the originals")).clicked() { remove_id = Some(id); }
            }
            if ui.button(tr("Close")).clicked() { close = true; }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::widgets::check(ui, &mut app.canvas.preview_on, tr("Preview")).tip(tr("Show the result in the drawing while you change the values"));
            });
        });
        });
    }));
    if apply {
        app.canvas.ghost.clear();
        if app.run_tool("array", |a| a.array_selection()) {
            app.tools
                .array
                .load_from(app.doc.data(), app.doc.selection());
        }
    }
    if let Some(id) = flatten {
        app.canvas.ghost.clear();
        app.flatten_array(id);
    }
    if let Some(id) = remove_id {
        app.canvas.ghost.clear();
        app.remove_array(id);
    }
    if close {
        app.tools.array.open = false;
        app.tools.array.picking = false;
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

    /// The window counts a group as a group, as the bar over the drawing does.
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
        // the window measures itself first
        for _ in 0..3 {
            let out = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
                dialog(ui.ctx(), &mut a);
            });
            said = format!("{:?}", out.shapes);
        }
        assert!(said.contains("1 group selected."), "{said}");
        assert!(!said.contains("1 shape selected."), "{said}");
    }

    /// Shape 2 is cut between the shapes of the group, in every cell: copies that keep that cannot be linked, and the message says so.
    #[test]
    fn copies_of_a_group_that_are_not_linked_are_told() {
        for between in [true, false] {
            let mut a = app_with_rect();
            for x in [20.0, 40.0] {
                let l = shapes::new_rect([x, 0.0], [x + 10.0, 4.0], 0.0, None);
                patiocnc_core::commands::modify::add_shape(&mut a.doc, l).unwrap();
            }
            let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
            // the order counts within an operation
            let all: Selection = ids.iter().copied().collect();
            let draw = patiocnc_core::opkind::OpKind::Draw;
            patiocnc_core::commands::add_operation(&mut a.doc, &all, draw).unwrap();
            let grouped = if between {
                [ids[0], ids[2]]
            } else {
                [ids[0], ids[1]]
            };
            let sel: Selection = grouped.into_iter().collect();
            patiocnc_core::commands::groups::group(&mut a.doc, &sel).unwrap();
            let d = a.doc.data();
            let all: Selection = (d.loops.iter().map(|l| l.id))
                .chain(d.instances.iter().map(|i| i.id))
                .collect();
            let g = GridArray {
                cols: 2,
                rows: 1,
                sx: 5.0,
                ..GridArray::default()
            };
            patiocnc_core::commands::groups::array(&mut a.doc, &all, g).unwrap();
            a.ui.error = None;
            let id = a.doc.data().arrays[0].id;
            a.flatten_array(id);
            assert_eq!(a.doc.data().instances.len(), 2);
            let told =
                a.ui.error
                    .as_deref()
                    .is_some_and(|m| m.contains("not linked"));
            assert_eq!(told, between, "{:?}", a.ui.error);
        }
    }

    #[test]
    fn circle_spaces_copies_evenly() {
        let mut a = app_with_rect();
        a.tools.array.circular = true;
        a.tools.array.count = 4.0;
        a.tools.array.angle = 360.0;
        a.tools.array.cx = 5.0;
        a.tools.array.cy = -20.0;
        a.tools.array.centre_set = true;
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
    fn an_apply_that_changes_nothing_talks_in_the_window_not_the_banner() {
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
}
