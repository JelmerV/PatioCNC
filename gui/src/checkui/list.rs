//! The Checks list: every finding about the toolpath, in words, in one place. It hangs from the header's Checks button over the
//! drawing, beside the inspector, and blocks nothing: it stays open while the drawing and the operation are changed.
use super::counts::{level, Counts};
use super::Drawn;
use crate::app::{App, Step};
use crate::csd::ShowFollowing;
use crate::frame::Side;
use crate::icons::Icon;
use crate::theme::{radius, space};
use eframe::egui::{self, Rect, RichText, Ui};
use patiocnc_core::checks::Finding;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::OperationId;
use patiocnc_core::toolpath::note::Remedy;

/// The list's width and the least it is still read at, before text scaling.
const WIDTH: f32 = 400.;
const MIN_WIDTH: f32 = 300.;
/// The room between the list and what it stands beside.
const GAP: f32 = space::S;

pub fn id() -> egui::Id {
    egui::Id::unique("checks_list")
}

pub fn layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Middle, id())
}

/// The panel that lay over the drawing when the list was last drawn.
fn panel_key() -> egui::Id {
    id().with("panel")
}

fn focus_key() -> egui::Id {
    id().with("take_focus")
}

/// The first control of the list takes the keyboard focus when it is drawn next.
pub fn take_focus(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(focus_key(), true));
    ctx.request_repaint();
}

/// Whether the list was on screen in the last frame.
pub fn on_screen(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(id()))
        .is_some_and(|at| ctx.cumulative_frame_nr() <= at + 1)
}

/// A finding of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Row {
    /// By its place in `ToolpathState::checks`.
    Toolpath(usize),
    /// By its place among the findings about the drawing.
    Drawing(usize),
}

/// What a finding offers.
enum Act {
    Show(usize),
    Operation(Row),
    Setup(Row),
    Machines(Row),
    /// A sheet under what lies beside the only one.
    AddSheet,
}

/// The order of the rows: the most serious first (`Kind::rank`), of those the findings about the job as a whole, then operation by
/// operation. Findings of an older program (`old`) come after all that is known to hold.
pub(super) fn order(tp: &crate::app::Toolpaths, drawn: &Drawn, old: bool) -> Vec<Row> {
    let toolpath = (tp.state.checks.findings().enumerate())
        .filter(|_| tp.state.output.is_some())
        .map(|(i, f)| (old, f.kind.rank(), f.op, Row::Toolpath(i)));
    let drawing = drawn
        .iter()
        .map(|(i, f)| (false, f.kind.rank(), f.op, Row::Drawing(i)));
    let mut rows: Vec<_> = toolpath.chain(drawing).collect();
    rows.sort_unstable();
    rows.into_iter().map(|r| r.3).collect()
}

impl App {
    /// Opens the list, or closes it when it is open.
    pub(crate) fn toggle_checks(&mut self, ctx: &egui::Context) {
        if self.ui.win.checks {
            self.ui.win.checks = false;
        } else {
            self.ui.open_checks();
            // from the keyboard the list is where the next key goes; a click leaves the keys with the drawing
            if !ctx.input(|i| i.pointer.any_click()) {
                take_focus(ctx);
            }
        }
    }

    /// A finding of the list, its title, and the sheet it is about when there are several.
    pub(super) fn said<'a>(
        &'a self,
        drawn: &'a Drawn,
        row: Row,
    ) -> Option<(&'a Finding, String, Option<String>)> {
        let checks = &self.tp.state.checks;
        let (f, sheet) = match row {
            Row::Toolpath(i) => (checks.get(i)?, checks.sheet(i).map(str::to_owned)),
            Row::Drawing(i) => {
                let f = drawn.findings.get(i)?;
                (f, f.sheet_name(drawn.job(&self.doc)))
            }
        };
        let title = if self.clamps_as_checked(drawn, f) {
            f.title()
        } else {
            f.kind.title().into()
        };
        Some((f, title, sheet))
    }

    /// The operation a finding is about. `None` once it is gone.
    pub(super) fn found_in(&self, drawn: &Drawn, row: Row) -> Option<OperationId> {
        let ops = &drawn.job(&self.doc).ops;
        match row {
            Row::Toolpath(i) => {
                let id = self.tp.state.checks.operation(i)?;
                ops.iter().any(|o| o.id == id).then_some(id)
            }
            Row::Drawing(i) => Some(ops.get(drawn.findings.get(i)?.op?)?.id),
        }
    }

    /// A finding numbers the clamps of its sheet as they were when the program was checked: not once one was added or removed.
    fn clamps_as_checked(&self, drawn: &Drawn, f: &Finding) -> bool {
        let Some(made) = self.tp.state.out_from.as_deref() else {
            return true;
        };
        let Some(was) = patiocnc_core::sheets::all(made)
            .get(f.sheet.unwrap_or(0))
            .copied()
        else {
            return false;
        };
        let now = patiocnc_core::sheets::all(drawn.job(&self.doc));
        (now.iter().find(|s| s.id == was.id)).is_some_and(|s| s.clamps.len() == was.clamps.len())
    }

    /// What became of the operation that the finding of an older program numbers, when that number is not its own now.
    fn moved(&self, drawn: &Drawn, i: usize) -> Option<String> {
        let then = self.tp.state.checks.get(i)?.op?;
        let id = self.tp.state.checks.operation(i)?;
        match (drawn.job(&self.doc).ops.iter()).position(|o| o.id == id) {
            None => Some(tr("operation removed").to_string()),
            Some(now) if now != then => Some(tr_f("now operation {n}", &[("n", &(now + 1))])),
            Some(_) => None,
        }
    }

    /// Draws the list when it is open. `views`: the drawing and the 3D view. `left` and `right`: the side panels on screen.
    pub(crate) fn checks_list(
        &mut self,
        ctx: &egui::Context,
        views: Rect,
        left: Option<Rect>,
        right: Option<Rect>,
    ) {
        if !self.ui.win.checks {
            return;
        }
        let drawn = self.drawing_checks();
        let sheet_fits = self.sheet_fits_here();
        let scale = crate::theme::text_scale(ctx);
        let button = ctx
            .data(|d| d.get_temp::<crate::csd::HeaderLayout>(egui::Id::unique("header_layout")))
            .map_or(views.right(), |h| h.checks.right());
        let mut start = left.map_or(views.left(), |r| r.right().max(views.left())) + GAP;
        let mut end = right.map_or(button.min(views.right() - GAP), |r| r.left() - GAP);
        if end - start < MIN_WIDTH * scale {
            // a panel that was opened over the drawing while the list was there takes its place
            let before = ctx.data(|d| d.get_temp::<Option<(Step, Side)>>(panel_key()));
            let panel = self.ui.overlay();
            if on_screen(ctx) && panel.is_some() && before != Some(panel) {
                self.ui.win.checks = false;
                return;
            }
            start = views.left() + GAP;
            end = end.max(start + MIN_WIDTH * scale).min(views.right() - GAP);
        }
        ctx.data_mut(|d| d.insert_temp(panel_key(), self.ui.overlay()));
        let width = (WIDTH * scale).min(end - start).round();
        let mut free = crate::notices::clear_of(&self.canvas, views);
        if !self.ui.only_3d() && self.canvas.overlays.rulers {
            free.min.y = free.min.y.max(views.top() + crate::canvas::RULER);
        }
        let free = free.shrink2(egui::vec2(0., GAP));
        // the panel over the drawing is a layer as large as the drawing: the list lies on that, not under it
        if self.ui.overlay().is_some() {
            let above = ctx.memory(|m| {
                let at = |id| m.layer_ids().position(|l| l.id == id);
                at(id()) > at(crate::frame::overlay_id())
            });
            if !above {
                ctx.move_to_top(layer());
            }
        }
        if ctx.memory(|m| m.area_rect(id())).is_none() {
            ctx.request_discard("first checks list");
        }
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::ZERO);
        let inner = width - 2. * frame.stroke.width;
        let mut act = None;
        let mut close = false;
        egui::Area::new(id())
            .order(layer().order)
            .fixed_pos(egui::pos2(end - width, free.top()))
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .default_size(egui::vec2(width, free.height()))
            .sense(egui::Sense::click_and_drag())
            .show(ctx, |ui| {
                ui.set_max_height(free.height());
                frame.show(ui, |ui| {
                    ui.set_width(inner);
                    ui.spacing_mut().item_spacing.y = 0.;
                    crate::csd::allow_tab_in(ctx, ui.layer_id());
                    let focus = ctx.data_mut(|d| d.remove_temp::<bool>(focus_key()).is_some());
                    close = self.list_head(ui, &drawn, focus);
                    let room = (free.bottom() - ui.min_rect().bottom()).max(80.);
                    egui::ScrollArea::vertical()
                        .max_height(room)
                        .min_scrolled_height(0.)
                        .auto_shrink([false, true])
                        .show_following(ui, |ui| {
                            act = self.list_rows(ui, &drawn, sheet_fits, focus)
                        });
                });
            });
        let now = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(id(), now));
        #[cfg(test)]
        crate::audit::note(
            ctx,
            crate::audit::HeaderNote {
                title: tr("Checks").to_owned(),
                layer: id(),
                header: Rect::NOTHING,
                close: Rect::NOTHING,
                has_header: false,
            },
        );
        if close {
            self.ui.win.checks = false;
        }
        match act {
            Some(Act::Show(i)) => super::show_in_3d(&self.tp, &mut self.ui, i),
            Some(Act::Operation(row)) => self.go_to_finding(ctx, &drawn, row),
            Some(Act::Setup(row)) => {
                let found = self.pick(&drawn, row);
                let clamp = (found.as_ref())
                    .filter(|f| self.clamps_as_checked(&drawn, f))
                    .and_then(|f| f.clamps.iter().copied().min());
                // the form is about the sheet the finding is about
                if let Some(id) = found.and_then(|f| self.sheet_of(&drawn, row, &f)) {
                    self.click_sheet(ctx, id);
                }
                self.open_job_setup(ctx);
                if let Some(i) = clamp {
                    crate::panels::show_clamp(ctx, i);
                }
            }
            Some(Act::Machines(row)) => {
                self.pick(&drawn, row);
                self.ui.win.machines = true;
            }
            Some(Act::AddSheet) => self.add_sheet_here(),
            None => {}
        }
    }

    /// Marks the row that is followed, and its place in the 3D view when it has one.
    pub(super) fn pick(&mut self, drawn: &Drawn, row: Row) -> Option<Finding> {
        match row {
            Row::Toolpath(i) => {
                self.ui.check_sel = Some(i);
                self.tp.state.checks.get(i).cloned()
            }
            Row::Drawing(i) => {
                self.ui.check_sel = None;
                drawn.findings.get(i).cloned()
            }
        }
    }

    /// The sheet that finding `f` of `row` is about, unless it is gone.
    fn sheet_of(
        &self,
        drawn: &Drawn,
        row: Row,
        f: &Finding,
    ) -> Option<patiocnc_core::ids::ObjectId> {
        let now = drawn.job(&self.doc);
        let made = match row {
            Row::Toolpath(_) => self.tp.state.out_from.as_deref()?,
            Row::Drawing(_) => now,
        };
        let id = patiocnc_core::sheets::all(made).get(f.sheet?)?.id;
        patiocnc_core::sheets::index_of(now, id).map(|_| id)
    }

    /// The title, what is known about the program on hand, and the close button, which takes the `focus` when there is no row for it.
    /// True when that was pressed.
    fn list_head(&self, ui: &mut Ui, drawn: &Drawn, focus: bool) -> bool {
        let counts = Counts::of(&self.tp, drawn).map(Counts::all);
        let known = counts.filter(|c| c.total() > 0);
        let margin = egui::Margin::symmetric(space::L as i8, space::M as i8);
        let mut close = false;
        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::M;
                ui.strong(tr("Checks"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = crate::icons::small_icon_button(ui, Icon::Close, true, tr("Close"));
                    if focus && known.is_none() {
                        r.request_focus();
                        crate::csd::show_focus(ui.ctx());
                    }
                    close = r.clicked();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if let Some(word) = crate::notices::outdated(&self.tp) {
                            if self.tp.state.output.is_some() {
                                ui.weak(word);
                            }
                        } else if let Some(c) = known {
                            ui.weak(c.words());
                        }
                    });
                });
            });
        });
        close
    }

    fn list_rows(
        &self,
        ui: &mut Ui,
        drawn: &Drawn,
        sheet_fits: bool,
        mut focus: bool,
    ) -> Option<Act> {
        let tp = &self.tp;
        let waiting = super::unavailable(tp);
        let mut act = None;
        let rows = order(tp, drawn, waiting.is_some());
        let note = |ui: &mut Ui, text: &str, top: i8| {
            let margin = egui::Margin {
                left: space::L as i8,
                right: space::L as i8,
                top,
                bottom: space::L as i8,
            };
            egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
            });
        };
        if rows.is_empty() {
            note(
                ui,
                waiting.unwrap_or(tr("Nothing found: no move goes deeper than the cutting length, through the stock at rapid speed, outside the machine or into a clamp.")),
                0,
            );
            return None;
        }
        let line = |ui: &mut Ui| {
            let line = ui.visuals().widgets.noninteractive.bg_stroke;
            let size = egui::vec2(ui.available_width(), line.width);
            let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, line);
        };
        // why the rows below it may no longer hold; what the drawing says now stands above it
        let holds = rows.iter().filter(|r| matches!(r, Row::Drawing(_)));
        let mut why = waiting.map(|why| (why, holds.count()));
        for (at, &row) in rows.iter().enumerate() {
            if let Some((text, _)) = why.take_if(|(_, holds)| *holds == at) {
                if at > 0 {
                    line(ui);
                }
                note(ui, text, if at > 0 { space::M as i8 } else { 0 });
            }
            line(ui);
            act = self
                .row(ui, drawn, row, waiting, sheet_fits, &mut focus)
                .or(act);
        }
        if let Some((text, _)) = why {
            line(ui);
            note(ui, text, space::M as i8);
        }
        act
    }

    fn row(
        &self,
        ui: &mut Ui,
        drawn: &Drawn,
        row: Row,
        waiting: Option<&'static str>,
        sheet_fits: bool,
        focus: &mut bool,
    ) -> Option<Act> {
        let (f, title, sheet) = self.said(drawn, row)?;
        let i = match row {
            Row::Toolpath(i) => Some(i),
            Row::Drawing(_) => None,
        };
        // the drawing's findings are of the project as it is now
        let waiting = waiting.filter(|_| i.is_some());
        let mut act = None;
        let picked = i.is_some() && self.ui.check_sel == i;
        let fill = if picked {
            ui.visuals().widgets.noninteractive.weak_bg_fill
        } else {
            egui::Color32::TRANSPARENT
        };
        // a finding of an older program is grey: it is not known to hold for this one
        let weak = ui.visuals().weak_text_color();
        let (sign, text) = match waiting {
            Some(_) => (weak, weak),
            None => (
                crate::msg::colour(level(f), ui.visuals().dark_mode),
                ui.visuals().text_color(),
            ),
        };
        let mut offer = |ui: &mut Ui, on: bool, label: &str, to: Act| {
            let r = ui
                .add_enabled(on, egui::Button::new(label).corner_radius(radius::M))
                .on_disabled_hover_text(waiting.unwrap_or_default());
            if on && std::mem::take(focus) {
                r.request_focus();
                crate::csd::show_focus(ui.ctx());
            }
            if r.clicked() {
                act = Some(to);
            }
            r
        };
        let margin = egui::Margin::symmetric(space::L as i8, space::M as i8);
        let shown = egui::Frame::NONE.fill(fill).inner_margin(margin);
        let shown = shown.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(space::M, space::XS);
                let h = ui.text_style_height(&egui::TextStyle::Body);
                let (r, _) = ui.allocate_exact_size(egui::vec2(h, h), egui::Sense::hover());
                crate::msg::paint_sign_sized(ui.painter(), r.center(), level(f), sign, h * 0.42);
                ui.vertical(|ui| {
                    // one line of text high, so that the title stands beside its sign
                    let tall = std::mem::replace(&mut ui.spacing_mut().interact_size.y, h);
                    // on a line of its own when it does not fit beside the title
                    let tag = |ui: &mut Ui, text: String| {
                        ui.add(egui::Label::new(RichText::new(text).weak()).extend());
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(title.as_str()).strong().color(text));
                        if f.count > 1 && f.kind.counts_moves() {
                            tag(ui, tr_f("({count} moves)", &[("count", &f.count)]));
                        }
                        if let Some(sheet) = &sheet {
                            tag(ui, sheet.clone());
                        }
                        if let Some(now) = i.and_then(|i| self.moved(drawn, i)) {
                            tag(ui, now);
                        }
                    });
                    ui.spacing_mut().interact_size.y = tall;
                    let msg = RichText::new(crate::widgets::localize(ui, &f.msg)).color(text);
                    ui.add(egui::Label::new(msg).wrap());
                    ui.add_space(space::XXS);
                    ui.horizontal_wrapped(|ui| {
                        if self.found_in(drawn, row).is_some() {
                            offer(ui, true, tr("Go to operation"), Act::Operation(row));
                        }
                        if sheet_fits && f.kind == patiocnc_core::checks::Kind::OutsideStock {
                            offer(ui, true, tr("Add a sheet here"), Act::AddSheet)
                                .on_hover_text(tr("A second sheet under the parts that lie beside the stock: they are cut from it, in a file of its own"));
                        }
                        match f.leads_to() {
                            Remedy::Stock => {
                                offer(ui, true, tr("Job setup"), Act::Setup(row));
                            }
                            Remedy::Machine | Remedy::Post => {
                                offer(ui, true, tr("Machines…"), Act::Machines(row));
                            }
                            _ => {}
                        }
                        if let Some(i) = i.filter(|_| f.mv.is_some()) {
                            offer(ui, waiting.is_none(), tr("Show in 3D"), Act::Show(i))
                                .on_hover_text(tr(
                                    "Jump the preview to the first move that does it",
                                ));
                        }
                    });
                });
            });
        });
        if picked && ui.data(|d| d.get_temp(id().with("picked"))) != Some(i) {
            ui.scroll_to_rect(shown.response.rect, None);
            ui.data_mut(|d| d.insert_temp(id().with("picked"), i));
        }
        act
    }
}

impl crate::app::Chrome {
    /// Opens the list with nothing picked. A panel opened over the drawing makes room for it.
    pub(crate) fn open_checks(&mut self) {
        self.win.checks = true;
        self.check_sel = None;
        self.close_overlay();
    }
}

/// What the open list leaves of `view` at its left: where a control in the view's top right corner goes. The whole view when the
/// list leaves too little for that.
pub fn clear_of(ctx: &egui::Context, view: Rect) -> Rect {
    let list = on_screen(ctx)
        .then(|| ctx.memory(|m| m.area_rect(id())))
        .flatten();
    let mut r = view;
    if let Some(list) = list.filter(|l| l.intersects(view)) {
        let least = crate::frame::RIGHT_MIN_W * crate::theme::text_scale(ctx);
        if list.left() - view.left() >= least {
            r.max.x = list.left();
        }
    }
    r
}
