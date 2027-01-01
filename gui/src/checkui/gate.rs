//! The question before an export. [`App::export_question`] alone says whether one is due, and every way to a file asks it: where the
//! export window opens, and again where its *Export…* is pressed, because the program can change behind an open window.
use super::{counts, list, unavailable, Drawn};
use crate::app::App;
use crate::theme::space;
use eframe::egui::{self, RichText};
use patiocnc_core::checks::{job, Finding};
use patiocnc_core::i18n::{tr, tr_f};

/// Whether the program on hand can be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// Not known yet, or there is no program: why.
    Wait(&'static str),
    /// There are findings that were not accepted.
    Ask,
    /// Nothing was found, or all of it was accepted.
    Clear,
}

/// How many lines the question says in words.
const ROWS: usize = 4;

/// The findings the question showed in the last frame: "Export anyway" is the answer to those.
fn shown_key() -> egui::Id {
    egui::Id::unique("export_question_about")
}

impl App {
    /// A number that stands for the program on hand and all the findings that count, of the toolpath and of the drawing, in whatever
    /// order. The words are left out: another language is no other finding.
    pub fn checks_key(&mut self) -> u64 {
        use std::hash::{Hash, Hasher};
        let drawn = self.drawing_checks();
        let key = |part: usize, f: &Finding| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (part, f.sheet, f.kind, f.op, f.mv, f.count, &f.clamps).hash(&mut h);
            h.finish()
        };
        let toolpath = self.tp.state.checks.rows().map(|(p, f)| key(p, f));
        let drawing = drawn.iter().map(|(_, f)| key(usize::MAX, f));
        let mut all: Vec<u64> = toolpath.chain(drawing).collect();
        all.sort_unstable();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.tp.state.out_ver, all).hash(&mut h);
        h.finish()
    }

    /// Whether an export has to ask first. An answer is for one program: the next one can have something else wrong with it in the
    /// same words.
    pub fn export_question(&mut self) -> Question {
        if let Some(why) = unavailable(&self.tp) {
            return Question::Wait(why);
        }
        let none = self.tp.state.checks.is_empty() && self.drawing_checks().iter().next().is_none();
        let key = self.checks_key();
        if none || self.ui.export_ack == Some(key) {
            Question::Clear
        } else {
            Question::Ask
        }
    }
}

/// The findings in words, the most serious first, a few of them. The same clamps in the way of several operations are one line.
fn findings(ui: &mut egui::Ui, app: &App, drawn: &Drawn, waiting: Option<&str>) {
    let rows = list::order(&app.tp, drawn, false);
    let why = waiting.or(rows
        .is_empty()
        .then(|| tr("No unresolved toolpath warnings")));
    if let Some(why) = why {
        ui.add(egui::Label::new(why).wrap());
        return;
    }
    if let Some(c) = counts::Counts::of(&app.tp, drawn).filter(|_| rows.len() > 1) {
        ui.weak(c.all().words());
        ui.add_space(4.0);
    }
    let said: Vec<_> = rows.iter().filter_map(|r| app.said(drawn, *r)).collect();
    let found: Vec<_> = said.iter().map(|(f, _, sheet)| (sheet, *f)).collect();
    let mut lines = job::lines(&found);
    lines.truncate(ROWS);
    for line in &lines {
        let (f, title, sheet) = &said[line[0]];
        let of: Vec<&Finding> = line.iter().map(|i| found[*i].1).collect();
        let msg = job::line(&of);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(space::M, space::XS);
            // one line of text high, so that the title stands beside its sign
            let h = ui.text_style_height(&egui::TextStyle::Body);
            ui.spacing_mut().interact_size.y = h;
            let (at, _) = ui.allocate_exact_size(egui::vec2(h, h), egui::Sense::hover());
            let level = counts::level(f);
            let col = crate::msg::colour(level, ui.visuals().dark_mode);
            crate::msg::paint_sign_sized(ui.painter(), at.center(), level, col, h * 0.42);
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(title);
                    if let Some(sheet) = sheet {
                        ui.weak(sheet);
                    }
                });
                ui.add(egui::Label::new(crate::widgets::localize(ui, &msg)).wrap());
            });
        });
        ui.add_space(space::S);
    }
    let more = said.len() - lines.iter().map(Vec::len).sum::<usize>();
    if more > 0 {
        ui.weak(tr_f("…and {n} more", &[("n", &more)]));
        ui.add_space(4.0);
    }
}

/// "Before you export": asked once about the same program. Review warnings, the primary action, opens the list; Export anyway
/// accepts them and goes on where the export was; Cancel goes back.
pub fn window(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.export_warn {
        return;
    }
    // the program can change behind the question: warnings of the one before are neither shown nor accepted for this one
    let waiting = unavailable(&app.tp);
    let drawn = app.drawing_checks();
    let key = waiting.is_none().then(|| app.checks_key());
    let shown = ctx.data_mut(|d| {
        let shown = d.get_temp::<Option<u64>>(shown_key());
        d.insert_temp(shown_key(), key);
        shown.flatten()
    });
    let (mut close, mut review, mut go) = (false, false, false);
    egui::Window::new("Before you export").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Before you export", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(480.0));
        if crate::csd::dialog_header(ui, tr("Before you export"), true) { close = true; }
        // the buttons stay on screen however much there is to say
        let reserve = 96.0 + 60.0 * crate::theme::text_scale(ctx);
        crate::csd::scroll(ui, reserve, |ui| {
            ui.add_space(8.0);
            findings(ui, app, &drawn, waiting);
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(tr("The G-code can still be written. You will not be asked again while the program stays the same.")).weak()).wrap());
        });
        ui.add_space(10.0);
        review = crate::csd::enter(ui);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // looking at the warnings is the action this window is for; writing the file without is the other way on
                if ui.add(crate::theme::components::primary(ui, tr("Review warnings"))).clicked() { review = true; }
                if ui.add_enabled(waiting.is_none(), egui::Button::new(tr("Export anyway"))).on_disabled_hover_text(waiting.unwrap_or_default()).clicked() { go = true; }
                if ui.button(tr("Cancel")).clicked() { close = true; }
            });
        });
        ui.add_space(4.0);
    }));
    close |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if go && key.is_some() && key == shown {
        app.ui.export_ack = key;
        app.ui.win.export_warn = false;
        app.go_on_exporting();
    } else if review {
        (app.ui.win.export_warn, app.ui.win.export) = (false, false);
        app.ui.open_checks();
    } else if close {
        app.ui.win.export_warn = false;
    }
    if !app.ui.win.export_warn {
        ctx.data_mut(|d| d.remove::<Option<u64>>(shown_key()));
    }
}
