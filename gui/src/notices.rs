//! The notices over the views: the crash report and the message. They lie over the top of the drawing or the 3D preview and take no
//! room from it, so a notice that comes or goes never moves or resizes the view. What the checks find is not one: it is counted in
//! the header and said in the Checks list (`checkui`).
use crate::app::{App, CanvasState, Toolpaths};
use crate::csd::ShowFollowing;
use eframe::egui::{self, Rect, Ui};
use patiocnc_core::i18n::tr;

/// The notices cover at most this share of the view; when there is more to say they scroll (one line always shows).
const MAX_SHARE: f32 = 0.4;

fn area_id() -> egui::Id {
    egui::Id::unique("notices")
}

/// The layer of the notices: over the drawing and the 3D view, under the panels, windows and menus opened over them.
pub fn layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Background, area_id())
}

/// What the notices leave of `view`: controls that hang off the top of a view start here. Only for placing them; the view itself
/// keeps its whole rectangle.
pub fn clear_of(canvas: &CanvasState, view: Rect) -> Rect {
    let mut r = view;
    if let Some(n) = canvas.notices.filter(|n| n.intersects(view)) {
        r.min.y = n.bottom().clamp(view.top(), view.bottom());
    }
    r
}

/// The word beside a finding of an older program: the finding is not known to hold for the current one.
pub fn outdated(tp: &Toolpaths) -> Option<&'static str> {
    crate::checkui::unavailable(tp)?;
    Some(if tp.gen_stale() || tp.jobs.checks_job.is_some() {
        tr("checking…")
    } else {
        tr("not checked again")
    })
}

/// One line of a notice: its buttons from the right, then the sign and the text (which may wrap) in what is left.
pub fn line(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.set_min_width(size.x);
            add(ui);
        },
    );
}

impl App {
    /// Draws the notices there are over the top of `views` (the drawing, the 3D view, or both side by side) and notes where they are.
    pub(crate) fn show_notices(&mut self, ctx: &egui::Context, views: Rect) {
        let app = self;
        app.canvas.notices = None;
        let crash = app.ui.crash_report.is_some();
        let message = app.ui.error.is_some();
        if !(crash || message) {
            return;
        }
        let mut at = views;
        // the rulers are the edge of the drawing: they stay readable
        if !app.ui.only_3d() && app.canvas.overlays.rulers {
            at.min += egui::Vec2::splat(crate::canvas::RULER).min(views.size());
        }
        // with the 3D view below it, the drawing has about half the height
        let stacked = app.ui.split_3d() && app.ui.prefs.split_vertical;
        let share = views.height() * MAX_SHARE * if stacked { 0.5 } else { 1.0 };
        // one line with its margins always shows
        let max_h = share.max(ctx.global_style().spacing.interact_size.y + 14.0);
        // egui measures a new area in a pass that shows nothing: draw again, so the first notice is not a frame late
        if ctx.memory(|m| m.area_rect(area_id())).is_none() {
            ctx.request_discard("first notice");
        }
        let frame = crate::bar_frame(ctx, app.ui.theme.header())
            .inner_margin(egui::Margin::symmetric(9, 5));
        let shown = egui::Area::new(area_id())
            .order(layer().order)
            .fixed_pos(at.min)
            .movable(false)
            // takes what lands between the controls: a click or drag on a notice is never one on the drawing
            .sense(egui::Sense::click_and_drag())
            .constrain(false)
            .fade_in(false)
            .default_size(at.size())
            .show(ctx, |ui| {
                ui.set_width(at.width());
                ui.set_max_height(max_h);
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical()
                    .max_height(max_h)
                    .min_scrolled_height(0.0)
                    .auto_shrink([false, true])
                    .show_following(ui, |ui| {
                        let mut notice = |id: &str, on: bool, add: &mut dyn FnMut(&mut Ui)| {
                            if on {
                                ui.push_id(id, |ui| {
                                    frame.show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        add(ui);
                                    })
                                });
                            }
                        };
                        // the most serious first: it is the one that shows when they do not all fit
                        notice("message", message, &mut |ui| {
                            crate::panels::message_bar(ui, &mut app.ui);
                            app.import_buttons(ui);
                        });
                        notice("crash", crash, &mut |ui| {
                            crate::crash::bar(ui, &mut app.ui.crash_report, app.ui.theme.dark);
                        });
                    });
            })
            .response
            .rect
            .intersect(at);
        app.canvas.notices = Some(shown);
    }
}

#[cfg(test)]
mod tests;
