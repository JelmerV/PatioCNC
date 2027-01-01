//! The question when a project opens whose operations use tools the tool library does not have: which of the library's tools take their
//! place, those in the machine's tool rack first. What is foreign, what is suggested and what to know about a choice is the core's
//! (`toolswap`); the answer goes to `App::answer_tool_question`.
//!
//! Opening adds the project's tools to the library (`App::sync_tools`), so the project can be cut while the window is open and when it is
//! closed without an answer. The tools that were replaced stay there only while the project is open, so that Undo can put them back: they
//! are left out of the libraries file (`Libraries::tool_libs_to_save`) and go when another project takes this one's place.
use crate::app::{App, Document, Level, Libraries};
use crate::toolpick::{picker_with, tool_line, Picked};
use eframe::egui::{self, RichText};
use patiocnc_core::i18n::{tr, tr_nf};
use patiocnc_core::model::Tool;
use patiocnc_core::toollib::ToolLibs;
use patiocnc_core::toolswap::{self, Row};

/// The answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Replace,
    /// The project's tools stay, and are in the library from now on. Closing the window says the same.
    Keep,
}

/// A project's tool that was replaced, and the library opening the project put it in.
#[derive(Debug, Clone)]
pub struct Replaced {
    library: String,
    tool: Tool,
}

impl Libraries {
    /// The tool libraries without the tools a project brought along that were replaced: what is saved.
    pub fn tool_libs_to_save(&self) -> ToolLibs {
        let mut libs = self.tool_libs.clone();
        // one the person put in a tool rack since stays
        let racked = |id: &str| {
            let mut machines = self.machines.list.iter();
            machines.any(|m| m.tool_table.iter().any(|s| s.tool_id == id))
        };
        for r in self.replaced_tools.iter().filter(|r| !racked(&r.tool.id)) {
            if let Some(l) = libs.libs.iter_mut().find(|l| l.id == r.library) {
                // one that was edited since is the person's own
                let keep = |t: &Tool| *t != r.tool;
                if l.tools.iter().any(keep) {
                    l.tools.retain(keep);
                }
            }
        }
        libs
    }

    /// The project the question and the replaced tools belong to is gone.
    pub fn forget_tool_question(&mut self) {
        self.tool_question = None;
        self.tool_libs = self.tool_libs_to_save();
        self.replaced_tools.clear();
    }
}

impl App {
    /// Asks about `rows`, the project's tools that were not in the library when it opened.
    pub(crate) fn ask_about_tools(&mut self, mut rows: Vec<Row>) {
        // a screenshot of a project is not one of this question
        if rows.is_empty() || self.scenes.skip_setup && !self.scenes.show_tool_question {
            return;
        }
        let d = self.doc.data();
        let rack = d.machine.as_ref().map_or(&[][..], |m| &m.tool_table);
        toolswap::suggest(d, &mut rows, &self.libs.tool_libs.current().tools, rack);
        self.libs.tool_question = Some(rows);
    }

    /// The answer to the question: the chosen tools take the place of the project's in every operation, as one step, or all stay.
    pub fn answer_tool_question(&mut self, a: Answer) {
        let Some(rows) = self.libs.tool_question.take() else {
            return;
        };
        let swaps = toolswap::swaps(&rows);
        if a == Answer::Keep || swaps.is_empty() {
            return;
        }
        let library = self.libs.tool_libs.current();
        let (id, tools) = (library.id.clone(), library.tools.clone());
        let r = patiocnc_core::commands::project::replace_tools(&mut self.doc, &swaps, &tools);
        let Some(n) = self.command(r) else { return };
        // as the library has them
        let gone = tools
            .into_iter()
            .filter(|t| swaps.iter().any(|(old, _)| *old == t.id));
        self.libs.replaced_tools.extend(gone.map(|tool| Replaced {
            library: id.clone(),
            tool,
        }));
        self.libs.libs_dirty = true;
        self.say_too(
            Level::Info,
            &tr_nf(
                n as u64,
                "{n} operation now uses a tool from your library. Undo puts the project's tool back.",
                "{n} operations now use tools from your library. Undo puts the project's tools back.",
                &[],
            ),
        );
    }
}

/// The window; `tools_open` opens the tool manager ("Manage tools…" in a picker).
pub fn window(
    ctx: &egui::Context,
    libs: &mut Libraries,
    doc: &Document,
    tools_open: &mut bool,
) -> Option<Answer> {
    let mut rows = libs.tool_question.take()?;
    let tools = &libs.tool_libs.current().tools;
    let d = doc.data();
    // an edit made since (Undo, another tool on the card) can have answered it
    rows.retain(|r| {
        let mut ops = d.ops.iter();
        ops.any(|o| o.p.roles().ids().any(|id| id == r.tool.id))
    });
    if rows.is_empty() {
        return None;
    }
    let rack: Vec<(String, u16)> = (d.machine.iter())
        .flat_map(|m| &m.tool_table)
        .filter(|s| !s.is_empty())
        .map(|s| (s.tool_id.clone(), s.number))
        .collect();
    let own: Vec<String> = rows.iter().map(|r| r.tool.id.clone()).collect();
    let mut answer: Option<Answer> = None;
    // Esc in an open list of tools closes that list only
    let listing = crate::widgets::any_popup_open(ctx);
    let mut manage = false;
    let title = "Tools not in your library";
    let width = crate::csd::dialog_w(620.0);
    egui::Window::new(title)
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .movable(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .current_pos(crate::csd::spot(ctx, title, ctx.content_rect().center()))
        .show(ctx, crate::csd::trapped(|ui| {
            ui.set_width(width);
            if crate::csd::dialog_header(ui, tr("Tools not in your library"), true) {
                answer = Some(Answer::Keep);
            }
            ui.add_space(4.0);
            ui.add(egui::Label::new(tr("This project uses tools that are not in your tool library. Choose which of your own tools take their place, in all operations. Tools in the machine's tool rack are suggested first.")).wrap());
            ui.add_space(8.0);
            let col = (width - 24.0) / 2.0;
            let room = (ctx.content_rect().height() - 270.0).max(80.0);
            egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("tool_question").num_columns(2).min_col_width(col - 12.0).max_col_width(col).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label(RichText::new(tr("In the project")).strong());
                    ui.label(RichText::new(tr("Use instead")).strong());
                    ui.end_row();
                    for i in 0..rows.len() {
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(tool_line(&rows[i].tool)).wrap());
                            let n = rows[i].ops as u64;
                            ui.label(RichText::new(tr_nf(n, "{n} operation", "{n} operations", &[])).small().weak());
                        });
                        ui.vertical(|ui| {
                            let w = col - 24.0;
                            let pick = rows[i].pick.clone();
                            let keep = tr("Keep the project's tool");
                            let full = (tools.iter().find(|t| Some(&t.id) == pick.as_ref())).map_or(keep.to_string(), |t| {
                                let slot = rack.iter().find(|(id, _)| *id == t.id);
                                slot.map_or(String::new(), |(_, n)| format!("T{n}  ")) + tool_line(t).as_str()
                            });
                            let short = crate::widgets::combo_elide(ui, &full, w);
                            let cut = short != full;
                            let only = |t: &Tool| !own.contains(&t.id) && toolswap::fits(d, &rows[i].tool, t);
                            let none = (keep, tr("The operations keep this tool, and it is added to your tool library"));
                            // (an empty choice is the row that keeps the project's tool)
                            let (r, got, kept) = picker_with(ui, ("tool_question", i), w, short, Some(pick.as_deref().unwrap_or_default()), &rack, &[], tools, only, Some(none));
                            if cut {
                                crate::fields::full_text(ui, r, &full);
                            }
                            if kept {
                                rows[i].pick = None;
                            }
                            match got {
                                Some(Picked::Tool(id)) => rows[i].pick = Some(id),
                                Some(Picked::Manage) => manage = true,
                                None => {}
                            }
                            if let Some(note) = toolswap::note(d, &rows, i, tools) {
                                ui.add(egui::Label::new(RichText::new(tr(note)).small().weak()).wrap());
                            }
                        });
                        ui.end_row();
                    }
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let some = rows.iter().any(|r| r.pick.is_some());
                    let replace = crate::theme::components::primary(ui, tr("Replace the tools"));
                    if ui
                        .add_enabled(some, replace)
                        .on_disabled_hover_text(tr("Choose one of your own tools first"))
                        .on_hover_text(tr("Every operation gets the tools chosen here. Check the toolpaths afterwards."))
                        .clicked()
                    {
                        answer = Some(Answer::Replace);
                    }
                    if ui
                        .button(tr("Keep the project's tools"))
                        .on_hover_text(tr("Nothing is replaced, and the project's tools are added to your tool library"))
                        .clicked()
                    {
                        answer = Some(Answer::Keep);
                    }
                });
            });
            ui.add_space(4.0);
        }));
    if answer.is_none()
        && !listing
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        answer = Some(Answer::Keep);
    }
    *tools_open |= manage;
    libs.tool_question = Some(rows);
    answer
}

#[cfg(test)]
pub(crate) mod tests;
