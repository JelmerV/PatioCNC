//! The open tool in the inspector's place: its name and a cross at the top, its fields scrolling in the middle, and at the
//! bottom, always in the same spot, what it has to say, Apply, Close and the Preview switch. It comes before every other subject
//! of the inspector and never touches which one that is, so the one that was there is back when the tool ends. Where the
//! inspector does not dock it lies over the drawing: a click on the drawing puts it away, and the tool goes on without it.
use super::{above, extras, lead, search, status, task, Reopen, ToolHost};
use crate::app::{App, Level, Step, ToolWin};
use crate::csd::ShowFollowing;
use crate::frame::Side;
use crate::icons::Icon;
use crate::theme::{components, space};
use crate::widgets::Tip;
use eframe::egui::{self, Align, Layout, Rect, Ui, UiBuilder};
use patiocnc_core::i18n::tr;
use patiocnc_core::settings::FieldContext;
use patiocnc_core::tools::{Finish, ShapeTool, ToolDescriptor, ToolId, Unavailable};

/// How the inspector's place came to the open tool, and what it goes back to.
#[derive(Default)]
pub struct Stay {
    /// The tool that has the place and the step it was opened in.
    tool: Option<(ToolId, Step)>,
    /// Whether the inspector was shown, and whether it lay over the drawing, before the tool took its place.
    before: (bool, bool),
    /// The tool was asked for while it was open: its panel comes back when it was put away.
    call: bool,
}

impl ToolHost {
    /// The tool that is open was asked for again.
    pub fn call(&mut self) {
        self.stay.call = true;
    }
}

fn focus_key() -> egui::Id {
    egui::Id::unique("task_take_focus")
}

/// The first control of the tool takes the keyboard focus when it is drawn next (the last one after Shift+Tab). False when no
/// tool was on screen in the last frame.
pub fn take_focus(ctx: &egui::Context) -> bool {
    let shown = ctx
        .data(|d| d.get_temp::<u64>(egui::Id::unique("task_shown")))
        .is_some_and(|at| ctx.cumulative_frame_nr() <= at + 1);
    if shown {
        ctx.data_mut(|d| d.insert_temp(focus_key(), true));
        ctx.request_repaint();
    }
    shown
}

/// Whether the inspector is shown for the open tool only: it is hidden again when the tool ends.
pub fn borrowed(app: &App) -> bool {
    let stay = &app.tools.host.stay;
    stay.tool.is_some() && !stay.before.0
}

/// Whether a tool is open that is put away: its panel is not on screen.
pub fn put_away(app: &App) -> bool {
    task(app).is_some() && !app.ui.panel_visible(Side::Right)
}

/// Whether the button of tool `w` puts it away: it is open, and on screen when it is a task in the inspector.
pub fn ends(app: &App, w: ToolWin) -> bool {
    let task = task(app).is_some_and(|t| w == ToolWin::Shape(t.descriptor().id));
    app.tool_window_open(w) && !(task && put_away(app))
}

impl App {
    /// Ends the open task: another subject of the inspector was asked for, and would not be seen under it. Whether there was one.
    pub fn leave_tool(&mut self) -> bool {
        let open = task(self).is_some();
        if open {
            self.tools.host.close();
        }
        open
    }

    /// Before the panels are placed: shows the inspector for a tool that was opened or asked for, and ends one whose step was left
    /// or whose place something else asked for (Job setup, an operation). Puts the inspector back when the tool has ended, unless
    /// something else asked for it since.
    pub fn settle_tool(&mut self) {
        let step = self.ui.step;
        let asked = self.ui.inspector_asked();
        let host = &mut self.tools.host;
        let was = host.stay.tool;
        let left = |at| at != step || asked && !host.stay.call;
        if was.is_some_and(|(id, at)| left(at) && host.is_open(id)) {
            host.close();
        }
        let now = task(self).map(|t| t.descriptor().id);
        let over = self.ui.overlay() == Some((step, Side::Right));
        let stay = &mut self.tools.host.stay;
        let call = std::mem::take(&mut stay.call);
        stay.tool = now.map(|id| (id, step));
        match (was, now) {
            (None, Some(_)) => {
                stay.before = (self.ui.show_right, over);
                self.ui.reveal_panel(Side::Right);
            }
            (Some((old, _)), Some(id)) if old != id || call => self.ui.reveal_panel(Side::Right),
            (Some(_), None) if !asked => {
                let (shown, lay_over) = stay.before;
                self.ui.show_right &= shown;
                if over && !lay_over {
                    self.ui.close_overlay();
                }
            }
            _ => {}
        }
        self.ui.inspector_asked();
    }

    /// Draws the open tool in the inspector's place. False when there is none.
    pub fn show_tool(&mut self, ui: &mut Ui) -> bool {
        let Some(t) = task(self) else {
            return false;
        };
        let d = t.descriptor();
        let ctx = ui.ctx().clone();
        // the header and the keys may have changed the project since the last frame
        let edit = self.follow_tool(t);
        let avail = t.available(&self.tool_ctx(d));
        let line = match &edit {
            Some(r) => tr(r.line).to_string(),
            None => status(self, d, &avail),
        };
        let note = self.tool_says(t, &avail, edit.is_some());
        let nothing = self.nothing_to_do(t, avail.is_ok() && edit.is_none());
        let why = match avail {
            Err(Unavailable::NoSelection) => Some(tr(d.needs)),
            Err(why) => Some(why.message()),
            Ok(()) => (self.tools.host.search_why()).or(nothing.as_deref()),
        };

        let all = ui.available_rect_before_wrap();
        let row = ui.spacing().interact_size.y;
        let head = all.with_max_y(all.top() + row.max(crate::theme::button::MEDIUM));
        let foot = all.with_min_y(all.bottom() - row);
        let rule = foot.top() - space::M;
        let said = Said::new(ui, note, all.width(), (rule - head.bottom()) * 0.3);
        let words = Rect::from_min_max(
            egui::pos2(all.left(), rule - said.height),
            egui::pos2(all.right(), rule),
        );
        let fields = Rect::from_min_max(
            egui::pos2(all.left(), head.bottom() + space::S),
            egui::pos2(all.right(), words.top()),
        );
        let part = |ui: &mut Ui, rect: Rect, name: &str| {
            ui.new_child(
                UiBuilder::new()
                    .id_salt((name, d.id.0))
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            )
        };

        // in the order Tab goes: the fields, Apply, Close, the switch, and the cross last
        let trap = crate::csd::card_begin(ui, d.id.0);
        if ctx.data_mut(|m| m.remove_temp::<bool>(focus_key()).is_some()) {
            trap.enter(&ctx);
        }
        let mut middle = part(ui, fields, "task_fields");
        egui::ScrollArea::vertical()
            .id_salt("task_scroll")
            .auto_shrink([false, false])
            .show_following(&mut middle, |ui| {
                self.tool_form(ui, t, &line, avail.is_ok(), said.text())
            });
        said.show(&mut part(ui, words, "task_words"));
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().hline(all.x_range(), rule, edge);
        let (apply, close) = self.tool_footer(&mut part(ui, foot, "task_foot"), d, why, &edit);
        let title = tr(super::nest::title(self, d));
        let crossed = header(&mut part(ui, head, "task_head"), d, title);
        ui.allocate_rect(all, egui::Sense::hover());
        crate::csd::card_end(ui, trap);

        let now = ctx.cumulative_frame_nr();
        ctx.data_mut(|m| m.insert_temp(egui::Id::unique("task_shown"), now));
        #[cfg(test)]
        tests::note(&ctx, fields, foot);
        if apply {
            self.canvas.ghost.clear();
            match edit {
                Some(r) => self.apply_reopen(t, &r),
                None => self.apply_shape_tool(d.id),
            };
        }
        if close || crossed {
            self.tools.host.close();
        }
        true
    }

    /// What scrolls: what the tool works on, its form, its own lines and its search.
    fn tool_form(
        &mut self,
        ui: &mut Ui,
        t: &'static dyn ShapeTool,
        line: &str,
        ready: bool,
        said: Option<&str>,
    ) {
        let d = t.descriptor();
        // a tool's own lead follows the line, unless it is what the panel says at the bottom: it needs the panel to know the unit
        // lengths are shown in
        let found = lead(d.id).filter(|_| ready).and_then(|f| f(self, ui));
        match found.filter(|found| said != Some(found)) {
            Some(found) => ui.label(format!("{line} {found}")),
            None => ui.label(line),
        };
        ui.add_space(space::S);
        if let Some(f) = above(d.id) {
            f(ui, self);
        }
        let fctx = FieldContext {
            tools: &self.doc.data().tools,
        };
        crate::fields::form(ui, d.id.0, self.tools.host.values(t), &fctx);
        if let Some(f) = extras(d.id) {
            f(ui, self);
        }
        if ready {
            search::line(ui, &mut self.tools.host);
        }
        ui.add_space(space::M);
    }

    /// Apply, Close and the Preview switch. Whether Apply and Close were pressed.
    fn tool_footer(
        &mut self,
        ui: &mut Ui,
        d: &ToolDescriptor,
        why: Option<&str>,
        edit: &Option<Reopen>,
    ) -> (bool, bool) {
        let tip = match d.finish {
            Finish::Repeat => tr("Do it and keep the tool open, to go again"),
            Finish::Once => tr("Do it and close the tool"),
        };
        let ready = why.is_none();
        let why = crate::widgets::localize(ui, why.unwrap_or_default());
        ui.horizontal(|ui| {
            let apply = ui
                .add_enabled(ready, components::primary(ui, tr("Apply")))
                .on_disabled_hover_text(why)
                .on_hover_text(tip)
                .clicked();
            let close = ui.button(tr("Close")).clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match edit {
                // no ghost while a set is edited: a switch that does nothing is not shown
                Some(r) => ui.weak(tr("No preview")).tip(tr(r.no_preview)),
                None => crate::widgets::check(ui, &mut self.canvas.preview_on, tr("Preview")).tip(
                    tr("Show the result in the drawing while you change the values"),
                ),
            });
            (apply, close)
        })
        .inner
    }
}

/// The tool's name, its help and the cross, which is reported.
fn header(ui: &mut Ui, d: &ToolDescriptor, title: &str) -> bool {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let crossed = crate::icons::small_icon_button(ui, Icon::Close, true, tr("Close")).clicked();
        let size = egui::Vec2::splat(crate::theme::button::MEDIUM);
        let (mark, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        components::help_mark(ui, mark, |ui| {
            ui.label(tr(d.help));
        });
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(title).heading()).truncate());
        });
        crossed
    })
    .inner
}

/// What the tool has to say, and the height kept for it: all of it, up to a share of the panel, beyond which it scrolls.
struct Said {
    note: Option<(Level, String)>,
    height: f32,
}

impl Said {
    fn new(ui: &Ui, note: Option<(Level, String)>, width: f32, most: f32) -> Self {
        let height = note.as_ref().map_or(0., |(_, text)| {
            let text = crate::widgets::localize(ui, text);
            (crate::msg::height(ui, &text, width) + 2. * space::S).min(most)
        });
        Self { note, height }
    }

    fn text(&self) -> Option<&str> {
        self.note.as_ref().map(|(_, text)| text.as_str())
    }

    fn show(&self, ui: &mut Ui) {
        let Some((level, text)) = &self.note else {
            return;
        };
        ui.add_space(space::S);
        egui::ScrollArea::vertical()
            .max_height(self.height - 2. * space::S)
            .min_scrolled_height(0.)
            .auto_shrink([false, true])
            .show_following(ui, |ui| crate::msg::line(ui, *level, text));
    }
}

#[cfg(test)]
pub(crate) mod tests;
