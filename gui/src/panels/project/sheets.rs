//! The list of sheets in the navigator, when there are several: a small picture, the name, the board and what is found on it. A click
//! makes a sheet the active one, a double click also shows it as large as it goes, a right-click opens its menu.
use crate::app::{actions::ActionId, App, Level};
use crate::icons::{paint_icon, small_icon_button_why, Icon};
use crate::widgets::fmt_len;
use eframe::egui::{self, pos2, vec2, Pos2, Rect, Sense, Stroke, TextStyle, Ui};
use patiocnc_core::i18n::{tr, tr_n};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{ProjectData, Stock};
use patiocnc_core::shapes::{self, S};
use patiocnc_core::sheets;
use std::sync::Arc;

/// Outlines in the picture of a sheet, the largest first, and points of each.
const OUTLINES: usize = 40;
const POINTS: usize = 24;
/// How much of the panel the list takes at most. The objects under it keep the rest.
const SHARE: f32 = 0.32;

/// One sheet of the list.
pub struct SheetRow {
    pub id: ObjectId,
    pub name: String,
    pub stock: Stock,
    /// Outlines of what lies on it, in mm from its corner.
    outlines: Vec<Vec<[f32; 2]>>,
    /// Something is cut from it.
    cut: bool,
}

/// The rows of a project, without what is found on the sheets.
fn rows(d: &ProjectData) -> Vec<SheetRow> {
    let places = sheets::Places::new(d);
    let placed = patiocnc_core::expand::for_display(d);
    let loops: Vec<_> = (d.loops.iter().filter(|l| !d.shape_hidden(l)))
        .chain(placed.shapes.iter().map(|s| &s.geometry))
        .collect();
    let mut on: Vec<Vec<(f64, usize)>> = vec![vec![]; sheets::all(d).len()];
    for (i, l) in loops.iter().enumerate() {
        let Some(b) = shapes::bbox(l) else { continue };
        if let Some(there) = places.of(b).and_then(|k| on.get_mut(k)) {
            there.push(((b[2] - b[0]) * (b[3] - b[1]), i));
        }
    }
    let cut = |l: &patiocnc_core::model::LoopData| d.ops.iter().any(|o| d.op_cuts(o, l));
    (sheets::all(d).iter().zip(on).enumerate())
        .map(|(k, (s, mut there))| {
            there.sort_by(|a, b| b.0.total_cmp(&a.0));
            let outlines = there.iter().take(OUTLINES).map(|&(_, i)| {
                let l = loops[i];
                let n = l.pts.len() / 2;
                let step = n.div_ceil(POINTS).max(1);
                let point = |j: usize| {
                    let at = |axis: usize, corner| (l.pts[2 * j + axis] as f64 / S - corner) as f32;
                    [at(0, s.x), at(1, s.y)]
                };
                let mut pts: Vec<_> = (0..n).step_by(step).map(point).collect();
                let last = if l.closed() { 0 } else { n.saturating_sub(1) };
                if n > 1 {
                    pts.push(point(last));
                }
                pts
            });
            SheetRow {
                id: s.id,
                name: sheets::listed(d, k),
                stock: s.stock.clone(),
                outlines: outlines.collect(),
                cut: there.iter().any(|&(_, i)| cut(loops[i])),
            }
        })
        .collect()
}

/// The name of what a board is made of, or of its look when no material was chosen.
fn material(st: &Stock) -> &'static str {
    match patiocnc_core::feeds::material(&st.cut) {
        Some(m) => tr(m.label),
        None => (crate::panels::MATERIALS.iter().find(|(k, _)| *k == st.mat))
            .map_or("", |(_, label)| tr(label)),
    }
}

/// A board in a few words: "18 mm Birch plywood".
pub(crate) fn board(ui: &Ui, st: &Stock) -> String {
    format!("{} {}", fmt_len(ui, st.t), material(st))
}

/// "2440 × 1220 × 18 mm": the unit once, for the rows are short.
fn size(ui: &Ui, st: &Stock) -> String {
    let unit = format!(" {}", crate::widgets::len_unit(ui));
    let of = [st.w, st.h, st.t].map(|v| fmt_len(ui, v));
    let bare = of.each_ref().map(|v| v.trim_end_matches(&unit));
    bare.join(" × ") + unit.as_str()
}

impl App {
    fn sheet_rows(&mut self) -> Arc<Vec<SheetRow>> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(
            memos
                .sheet_rows_memo
                .get((doc.edit_ver(), patiocnc_core::i18n::language()), || {
                    Arc::new(rows(doc.data()))
                }),
        )
    }

    /// How serious the findings on each sheet are and how many, in the order of the sheets. `None`: not known for the drawing as it is now.
    fn found_on_sheets(&mut self) -> Vec<Option<(Level, usize)>> {
        let drawn = self.drawing_checks();
        let job = drawn.job(&self.doc);
        let made = self.tp.state.out_from.as_deref().unwrap_or(job);
        let (then, now) = (sheets::all(made), sheets::all(job));
        let mut found = vec![(Level::Info, 0); now.len()];
        let mut count = |k: Option<usize>, f: &patiocnc_core::checks::Finding| {
            if let Some(n) = k.and_then(|k| found.get_mut(k)) {
                n.1 += 1;
                if n.0 != Level::Error {
                    n.0 = crate::checkui::counts::level(f);
                }
            }
        };
        for (_, f) in drawn.iter() {
            count(f.sheet, f);
        }
        let current = crate::checkui::unavailable(&self.tp).is_none();
        if current && self.tp.state.output.is_some() {
            for f in self.tp.state.checks.findings() {
                // a finding numbers the sheets of the project it was made from
                let id = f.sheet.and_then(|k| then.get(k)).map(|s| s.id);
                count(id.and_then(|id| now.iter().position(|s| s.id == id)), f);
            }
        }
        (found.into_iter())
            .map(|f| (current || f.1 > 0).then_some(f))
            .collect()
    }

    /// The name of the active sheet over the form about it, with what is done most with one, for several.
    pub(super) fn sheet_heading(&mut self, ui: &mut Ui) {
        let d = self.doc.data();
        let k = sheets::index_of(d, self.active_sheet()).unwrap_or(0);
        let name = sheets::numbered(d, k);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (id, icon) in [
                    (ActionId::RemoveSheet, Icon::Trash),
                    (ActionId::DuplicateSheet, Icon::Copy),
                    (ActionId::ZoomToSheet, Icon::Fit),
                ] {
                    let a = crate::app::actions::action(id);
                    let why = (a.why)(self);
                    if small_icon_button_why(ui, icon, why.as_deref(), tr(a.label)).clicked() {
                        self.run_action(ui.ctx(), id);
                    }
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let text = egui::RichText::new(&name).heading();
                    ui.add(egui::Label::new(text).truncate())
                        .on_hover_text(&name);
                });
            });
        });
    }

    /// The sheets, under the job card with its button for one more.
    pub(super) fn sheet_list(&mut self, ui: &mut Ui) {
        let rows = self.sheet_rows();
        let found = self.found_on_sheets();
        let line = ui.text_style_height(&TextStyle::Button);
        let small = ui.text_style_height(&TextStyle::Small);
        let room = ui.available_height() * SHARE;
        // a line on the board under the name, when the rows then still fit
        let two = line + small + 10.0;
        let (high, long) = match rows.len() as f32 * two <= room {
            true => (two, true),
            false => (line + 6.0, false),
        };
        let (active, th) = (self.active_sheet(), self.ui.theme);
        let mut picked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt("sheet_list")
            .max_height(room.max(2.4 * high))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (row, found) in rows.iter().zip(found) {
                    let r = sheet_row(ui, &th, (high, long), row, row.id == active, found);
                    if r.clicked() || r.secondary_clicked() {
                        picked = Some(row.id);
                    }
                    if r.double_clicked() {
                        self.zoom_to_sheet(row.id);
                    }
                    let shown = egui::Id::unique("sheet_list_at");
                    if row.id == active && ui.data(|d| d.get_temp(shown)) != Some(active) {
                        ui.data_mut(|d| d.insert_temp(shown, active));
                        r.scroll_to_me(None);
                    }
                    crate::widgets::context_menu(&r, |ui| {
                        crate::canvas::sheets::menu_items(ui, self);
                    });
                }
            });
        ui.spacing_mut().item_spacing.y = crate::theme::space::S;
        ui.separator();
        if let Some(id) = picked {
            self.pick_sheet(id);
        }
    }
}

fn sheet_row(
    ui: &mut Ui,
    th: &crate::theme::Theme,
    (high, long): (f32, bool),
    row: &SheetRow,
    active: bool,
    found: Option<(Level, usize)>,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
    let detail = format!("{} · {}", size(ui, &row.stock), material(&row.stock));
    let state = found.map(|(_, n)| match n {
        0 => tr("Nothing found on this sheet").to_owned(),
        n => tr_n(
            n as u64,
            "{n} check on this sheet",
            "{n} checks on this sheet",
        ),
    });
    let said = format!("{}\n{detail}", row.name);
    r.widget_info(|| {
        let lock = match row.stock.nest_lock {
            true => format!("\n{}", tr("Locked for nesting")),
            false => String::new(),
        };
        egui::WidgetInfo::selected(egui::Role::Button, true, active, format!("{said}{lock}"))
    });
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let v = ui.visuals();
    let (text, weak, accent) = (v.text_color(), v.weak_text_color(), v.selection.bg_fill);
    if active {
        let p = ui.painter();
        p.rect_filled(rect, crate::theme::radius::S, accent.gamma_multiply(0.16));
        let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
        p.rect_filled(bar, 0.0, accent);
    } else if r.hovered() {
        let fill = v.widgets.hovered.weak_bg_fill;
        ui.painter()
            .rect_filled(rect, crate::theme::radius::S, fill);
    }
    if r.has_focus() {
        let line = v.widgets.active.bg_stroke;
        let line = Stroke::new(line.width.max(1.0), accent);
        (ui.painter()).rect_stroke(
            rect,
            crate::theme::radius::S,
            line,
            egui::StrokeKind::Inside,
        );
    }
    let pad = if long { 5.0 } else { 3.0 };
    let line = ui.text_style_height(&TextStyle::Button);
    let pic = Rect::from_min_size(
        rect.min + vec2(8.0, pad),
        vec2(line * if long { 2.5 } else { 1.7 }, high - 2.0 * pad),
    );
    picture(ui, th, pic, row);
    let at = |x: f32, y: f32| pos2(x, y);
    // the state, at the right end of the name
    let mut right = rect.right() - 6.0;
    let first = rect.top() + pad;
    let lay = |ui: &Ui, t: String, style: TextStyle| {
        let font = style.resolve(ui.style());
        (ui.painter()).layout_no_wrap(t, font, egui::Color32::PLACEHOLDER)
    };
    match found {
        Some((level, n)) if n > 0 => {
            let g = lay(ui, n.to_string(), TextStyle::Small);
            let col = crate::msg::colour(level, ui.visuals().dark_mode);
            right -= g.size().x;
            let y = first + (line - g.size().y) / 2.0;
            ui.painter().galley(at(right, y), g, col);
            right -= line * 0.5 + 3.0;
            let c = at(right, first + line / 2.0);
            crate::msg::paint_sign_sized(ui.painter(), c, level, col, line * 0.42);
            right -= line * 0.5;
        }
        Some(_) if row.cut => {
            right -= line * 0.5;
            let c = at(right, first + line / 2.0);
            paint_icon(
                ui.painter(),
                Icon::Check,
                c,
                weak,
                crate::theme::icon::INLINE,
            );
            right -= line * 0.5;
        }
        _ => {}
    }
    let locked = row.stock.nest_lock;
    if locked {
        right -= line * 0.5 + 3.0;
        let c = at(right, first + line / 2.0);
        paint_icon(
            ui.painter(),
            Icon::Lock,
            c,
            weak,
            crate::theme::icon::INLINE,
        );
        right -= line * 0.5;
    }
    let x = pic.right() + 8.0;
    let name = crate::widgets::elide_text(ui, &row.name, (right - x - 4.0).max(0.0));
    let mut cut = !long || name != row.name;
    let g = lay(ui, name, TextStyle::Button);
    ui.painter().galley(at(x, first), g, text);
    if long {
        let room = rect.right() - 4.0 - x;
        let shown = lay(ui, detail.clone(), TextStyle::Small);
        let shown = match shown.size().x <= room {
            true => shown,
            // the size alone, rather than half a word of the material
            false => lay(ui, size(ui, &row.stock), TextStyle::Small),
        };
        cut |= shown.text() != detail || shown.size().x > room;
        let clip = Rect::from_min_max(at(x, rect.top()), at(x + room, rect.bottom()));
        (ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()))).galley(
            at(x, first + line),
            shown,
            weak,
        );
    }
    let mut tip = vec![];
    if cut {
        tip.push(said);
    }
    tip.extend(locked.then(|| tr("Locked for nesting").to_owned()));
    tip.extend(state.filter(|_| found.is_some_and(|f| f.1 > 0) || row.cut));
    match tip.is_empty() {
        true => r,
        false => r.on_hover_text(tip.join("\n")),
    }
}

/// The sheet with what lies on it, as large as fits in `r`.
fn picture(ui: &Ui, th: &crate::theme::Theme, r: Rect, row: &SheetRow) {
    let (w, h) = (row.stock.w as f32, row.stock.h as f32);
    let k = (r.width() / w.max(1e-3)).min(r.height() / h.max(1e-3));
    let board = Rect::from_center_size(r.center(), vec2(w * k, h * k));
    let look = th.material(&row.stock.mat);
    let p = ui.painter().with_clip_rect(board.intersect(ui.clip_rect()));
    p.rect_filled(board, 0.0, look.fill);
    let line = Stroke::new(1.0_f32, look.stroke);
    p.rect_stroke(board, 0.0, line, egui::StrokeKind::Inside);
    for o in &row.outlines {
        let to = |q: &[f32; 2]| Pos2::new(board.left() + q[0] * k, board.bottom() - q[1] * k);
        p.add(egui::Shape::line(o.iter().map(to).collect(), line));
    }
}

#[cfg(test)]
mod tests;
