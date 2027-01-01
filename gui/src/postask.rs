//! The question when a project opens whose copy of its machine's own post differs from the installed machine's: use the
//! machine's current post, or keep the project's. The facts are the core's (`machines::post_difference`: both posts' names and hashes, the
//! installed folder, what differs); the answer goes to `App::answer_post_question`. While the window is open, and when it is closed without
//! an answer, the installed post is in use, and the banner says so.
use crate::app::Libraries;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::machines::PostDifference;
use patiocnc_core::model::Machine;

/// The question and what it needs: the facts, and the project's copy of the machine (to keep its post).
#[derive(Debug, Clone)]
pub struct Question {
    pub diff: PostDifference,
    pub copy: Machine,
}

/// The answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    UseMachine,
    KeepProject,
    Dismissed,
}

pub fn window(ctx: &egui::Context, libs: &Libraries) -> Option<Answer> {
    let q = libs.post_question.clone()?;
    let d = &q.diff;
    let mut answer: Option<Answer> = None;
    egui::Window::new("Which post").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Which post", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(560.0));
        if crate::csd::dialog_header(ui, tr("Which post for this project?"), true) { answer = Some(Answer::Dismissed); }
        ui.add_space(4.0);
        ui.add(egui::Label::new(tr_f("This project carries its own copy of the post of \"{machine}\", and the machine installed on this computer has another one. Which one should write its G-code?", &[("machine", &d.machine)])).wrap());
        ui.add_space(8.0);
        let hash = |h: &str| if h.is_empty() { tr("built in").to_string() } else { tr_f("hash {h}", &[("h", &h)]) };
        egui::Grid::new("post_question").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(egui::RichText::new(tr("In the project")).strong());
            ui.add(egui::Label::new(format!("{} ({})", d.project_post, hash(&d.project_hash))).wrap());
            ui.end_row();
            ui.label(egui::RichText::new(tr("Installed")).strong());
            let folder = if d.installed_folder.is_empty() { String::new() } else { format!(", {}", d.installed_folder) };
            ui.add(egui::Label::new(format!("{} ({}{folder})", d.installed_post, hash(&d.installed_hash))).wrap());
            ui.end_row();
        });
        if !d.summary.is_empty() {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr("What differs")).strong());
            for s in &d.summary { ui.add(egui::Label::new(format!("• {s}")).wrap()); }
        }
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new(tr("Until you choose, the installed post is in use. Keeping the project's post lasts until you pick a machine or change this machine's post.")).weak().small()).wrap());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(crate::theme::components::primary(ui, tr("Use the machine's current post"))).on_hover_text(tr("The post installed with the machine, as in its folder now")).clicked() { answer = Some(Answer::UseMachine); }
                if ui.button(tr("Keep the project's post")).on_hover_text(tr("The copy saved with this project: the G-code stays as it was")).clicked() { answer = Some(Answer::KeepProject); }
            });
        });
        ui.add_space(4.0);
    }));
    if answer.is_none()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        answer = Some(Answer::Dismissed);
    }
    answer
}
