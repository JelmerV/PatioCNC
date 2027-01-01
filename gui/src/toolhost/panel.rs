//! The open tool in the inspector's place: its name and a cross at the top, its fields scrolling in the middle, and at the
//! bottom, always in the same spot, what it has to say, Apply, Close and the Preview switch. It comes before every other subject
//! of the inspector and never touches which one that is, so the one that was there is back when the tool ends. Where the
//! inspector does not dock it lies over the drawing: a click on the drawing puts it away, and the tool goes on without it.
use super::{above, extras, lead, search, status, task, Reopen, Task, ToolHost};
use crate::app::tool_windows::OwnTool;
use crate::app::{App, Level, Step, ToolWin};
use crate::csd::ShowFollowing;
use crate::frame::Side;
use crate::icons::Icon;
use crate::theme::{components, space};
use crate::widgets::Tip;
use eframe::egui::{self, Align, Layout, Rect, Ui, UiBuilder};
use patiocnc_core::i18n::tr;
use patiocnc_core::settings::FieldContext;
use patiocnc_core::tools::{Finish, ShapeTool, Unavailable};

/// How the inspector's place came to the open tool, and what it goes back to.
#[derive(Default)]
pub struct Stay {
    /// The tool that has the place and the step it was opened in.
    tool: Option<(ToolWin, Step)>,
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
    let task = task(app).is_some_and(|t| t.id() == w);
    app.tool_window_open(w) && !(task && put_away(app))
}

impl App {
    /// Ends the open task: another subject of the inspector was asked for, and would not be seen under it. Whether there was one.
    pub fn leave_tool(&mut self) -> bool {
        let open = task(self).is_some();
        if open {
            self.close_tool_windows();
        }
        open
    }

    /// Before the panels are placed: shows the inspector for a tool that was opened or asked for, and ends one whose step was left
    /// or whose place something else asked for (Job setup, an operation). Puts the inspector back when the tool has ended, unless
    /// something else asked for it since.
    pub fn settle_tool(&mut self) {
        let step = self.ui.step;
        let asked = self.ui.inspector_asked();
        let (was, call) = (self.tools.host.stay.tool, self.tools.host.stay.call);
        let left = |at| at != step || asked && !call;
        if was.is_some_and(|(w, at)| left(at) && self.tools.is_open(w)) {
            self.close_tool_windows();
        }
        let now = task(self).map(Task::id);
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
        let key = t.key();
        let ctx = ui.ctx().clone();
        // the header and the keys may have changed the project since the last frame
        let shown = match t {
            Task::Shape(t) => self.shape_tool_shown(t),
            Task::Own(t) => {
                (t.follow)(&ctx, self);
                self.own_tool_shown(t)
            }
        };

        let all = ui.available_rect_before_wrap();
        let row = ui.spacing().interact_size.y;
        let head = all.with_max_y(all.top() + row.max(crate::theme::button::MEDIUM));
        let foot = all.with_min_y(all.bottom() - row);
        let rule = foot.top() - space::M;
        let said = Said::new(
            ui,
            shown.note.clone(),
            all.width(),
            (rule - head.bottom()) * 0.3,
        );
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
                    .id_salt((name, key))
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            )
        };

        // in the order Tab goes: the fields, Apply, Close, the switch, and the cross last
        let trap = crate::csd::card_begin(ui, key);
        if ctx.data_mut(|m| m.remove_temp::<bool>(focus_key()).is_some()) {
            trap.enter(&ctx);
        }
        let mut middle = part(ui, fields, "task_fields");
        egui::ScrollArea::vertical()
            .id_salt("task_scroll")
            .auto_shrink([false, false])
            .show_following(&mut middle, |ui| match t {
                Task::Shape(t) => self.tool_form(ui, t, &shown.line, shown.ready, said.text()),
                Task::Own(t) => {
                    (t.form)(ui, self);
                    ui.add_space(space::M);
                }
            });
        said.show(&mut part(ui, words, "task_words"));
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().hline(all.x_range(), rule, edge);
        let (apply, close) = self.tool_footer(&mut part(ui, foot, "task_foot"), &shown);
        let crossed = header(&mut part(ui, head, "task_head"), &shown);
        ui.allocate_rect(all, egui::Sense::hover());
        crate::csd::card_end(ui, trap);

        let now = ctx.cumulative_frame_nr();
        ctx.data_mut(|m| m.insert_temp(egui::Id::unique("task_shown"), now));
        #[cfg(test)]
        tests::note(&ctx, fields, foot);
        if apply {
            self.canvas.ghost.clear();
            match (t, &shown.edit) {
                (Task::Shape(t), Some(r)) => {
                    self.apply_reopen(t, r);
                }
                (Task::Shape(t), None) => {
                    self.apply_shape_tool(t.descriptor().id);
                }
                (Task::Own(t), _) => (t.apply)(self),
            }
        }
        if close || crossed {
            self.close_tool_windows();
        }
        true
    }

    /// What the panel of the registered tool `t` says and allows now.
    fn shape_tool_shown(&mut self, t: &'static dyn ShapeTool) -> Shown {
        let d = t.descriptor();
        let edit = self.follow_tool(t);
        let avail = t.available(&self.tool_ctx(d));
        let line = match &edit {
            Some(r) => tr(r.line).to_string(),
            None => status(self, d, &avail),
        };
        let note = self.tool_says(t, &avail, edit.is_some());
        let nothing = self.nothing_to_do(t, avail.is_ok() && edit.is_none());
        let ready = avail.is_ok();
        let why = match avail {
            Err(Unavailable::NoSelection) => Some(tr(d.needs).to_string()),
            Err(why) => Some(why.message().into()),
            Ok(()) => (self.tools.host.search_why())
                .map(str::to_string)
                .or(nothing),
        };
        Shown {
            title: tr(super::nest::title(self, d)),
            help: std::slice::from_ref(&d.help),
            line,
            ready,
            note,
            why,
            finish: d.finish,
            preview: true,
            edit,
        }
    }

    /// What the panel of `t`, one of `OWN_TOOLS`, says and allows now. Its form has the line that says what it works on.
    fn own_tool_shown(&self, t: &OwnTool) -> Shown {
        let why = (t.why)(self);
        let says = (t.warns)(self).or_else(|| self.tools.note_for(t.key).cloned());
        Shown {
            title: (t.title)(self),
            help: (t.help)(self),
            line: String::new(),
            ready: why.is_none(),
            note: says.map(|m| (Level::Warning, m)),
            why,
            finish: t.finish,
            preview: t.preview,
            edit: None,
        }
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

    /// Apply, Close and the Preview switch, for a tool that has a preview. Whether Apply and Close were pressed.
    fn tool_footer(&mut self, ui: &mut Ui, shown: &Shown) -> (bool, bool) {
        let tip = match shown.finish {
            Finish::Repeat => tr("Do it and keep the tool open, to go again"),
            Finish::Once => tr("Do it and close the tool"),
        };
        let ready = shown.why.is_none();
        let why = crate::widgets::localize(ui, shown.why.as_deref().unwrap_or_default());
        ui.horizontal(|ui| {
            let apply = ui
                .add_enabled(ready, components::primary(ui, tr("Apply")))
                .on_disabled_hover_text(why)
                .on_hover_text(tip)
                .clicked();
            let close = ui.button(tr("Close")).clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                match &shown.edit {
                    // no ghost while a set is edited: a switch that does nothing is not shown
                    Some(r) => {
                        ui.weak(tr("No preview")).tip(tr(r.no_preview));
                    }
                    None if shown.preview => {
                        crate::widgets::check(ui, &mut self.canvas.preview_on, tr("Preview")).tip(
                            tr("Show the result in the drawing while you change the values"),
                        );
                    }
                    None => {}
                }
            });
            (apply, close)
        })
        .inner
    }
}

/// What the panel of an open tool says and allows this frame.
struct Shown {
    title: &'static str,
    /// Its help, a paragraph each, to be translated.
    help: &'static [&'static str],
    /// What a registered tool works on, its first line.
    line: String,
    /// Whether it has what it needs.
    ready: bool,
    note: Option<(Level, String)>,
    /// Why Apply is greyed out.
    why: Option<String>,
    finish: Finish,
    /// Whether it shows its result in the drawing beforehand.
    preview: bool,
    /// What it makes again, if it edits what it made.
    edit: Option<Reopen>,
}

/// The tool's name, its help and the cross, which is reported.
fn header(ui: &mut Ui, shown: &Shown) -> bool {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let crossed = crate::icons::small_icon_button(ui, Icon::Close, true, tr("Close")).clicked();
        let size = egui::Vec2::splat(crate::theme::button::MEDIUM);
        let (mark, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        components::help_mark(ui, mark, |ui| {
            for (i, text) in shown.help.iter().enumerate() {
                if i > 0 {
                    ui.add_space(space::S);
                }
                ui.label(tr(text));
            }
        });
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let title = egui::RichText::new(shown.title).heading();
            ui.add(egui::Label::new(title).truncate());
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
