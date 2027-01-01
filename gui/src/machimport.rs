//! The window of File → Import machine…: what a `.patiomachine` holds before anything is imported (the machine, its post and
//! whether it loads, its settings, its tool rack by tool name), and, when the list has a machine with the same id, whether to replace it
//! or add the file's as a new machine. Reading and importing are the core's (`machines::preview_import`, `Store::import`,
//! `Store::import_replacing`); a post that does not load is imported as it is and the machine is marked in the list.
use crate::app::{file_work::Access, App};
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::machines::{self as machs, ImportPreview};

/// A machine file read and waiting for the person's answer.
#[derive(Debug, Clone)]
pub struct Pending {
    pub path: std::path::PathBuf,
    pub bytes: Vec<u8>,
    pub preview: ImportPreview,
}

impl App {
    /// Reads a `.patiomachine` for the import window (nothing is imported yet).
    pub fn read_mach_import(&mut self, path: std::path::PathBuf) {
        self.file_work(&path.clone(), Access::Read, move || {
            let read = std::fs::read(&path).map_err(|e| e.to_string());
            Box::new(move |a: &mut App| a.preview_mach_import(path, read))
        });
    }

    fn preview_mach_import(&mut self, path: std::path::PathBuf, read: Result<Vec<u8>, String>) {
        match read.and_then(|b| machs::preview_import(&b, &self.libs.machines).map(|p| (b, p))) {
            Ok((bytes, preview)) => {
                self.libs.mach_import = Some(Pending {
                    path,
                    bytes,
                    preview,
                })
            }
            Err(e) => {
                self.libs.mach_msg = e.clone();
                self.say(
                    crate::app::Level::Error,
                    tr_f(
                        "Could not import {file}: {e}",
                        &[("file", &path.display()), ("e", &e)],
                    ),
                );
            }
        }
    }

    /// Imports the file of the import window: in place of the machine with the same id (`replace`), or as a machine of its own.
    pub fn import_pending_machine(&mut self, replace: bool) {
        let Some(p) = self.libs.mach_import.take() else {
            return;
        };
        let stem = p
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let r = if replace {
            self.libs
                .mach_store
                .import_replacing(&mut self.libs.machines, &p.bytes, &stem)
        } else {
            self.libs
                .mach_store
                .import(&mut self.libs.machines, &p.bytes, &stem)
        };
        match r {
            Ok(i) => {
                self.libs.mach_sel = i.id.clone();
                self.libs.mach_msg =
                    std::iter::once(tr_n(1, "Imported {n} machine.", "Imported {n} machines."))
                        .chain(i.notes)
                        .collect::<Vec<_>>()
                        .join(" ");
                self.libs.machines_dirty = true;
                // a machine replaced under the project: the project takes the imported one
                if replace {
                    self.libs.kept_post = None;
                    self.machine_edited();
                }
                self.ui.win.machines = true;
                self.libs.mach_tab = crate::machmgr::MachTab::Post;
            }
            Err(e) => {
                self.libs.mach_msg = e.clone();
                self.say(crate::app::Level::Error, e);
            }
        }
    }
}

pub fn window(ctx: &egui::Context, libs: &mut crate::app::Libraries) -> Option<bool> {
    let p = libs.mach_import.clone()?;
    let v = &p.preview;
    let (mut cancel, mut go): (bool, Option<bool>) = (false, None);
    let tools = libs.tool_libs.current().tools.clone();
    egui::Window::new("Import machine").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Import machine", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        let w = crate::csd::dialog_w(520.0);
        ui.set_width(w);
        if crate::csd::dialog_header(ui, tr("Import a machine"), true) { cancel = true; }
        let file = p.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        ui.add(egui::Label::new(egui::RichText::new(crate::widgets::elide_text(ui, &file, w - 8.0)).monospace().weak()));
        ui.add_space(6.0);
        let err = crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode);
        crate::csd::scroll(ui, if v.same_id.is_some() { 336.0 } else { 246.0 }, |ui| {
            egui::Grid::new("mach_import").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(egui::RichText::new(tr("Machine")).strong());
                ui.add(egui::Label::new(&v.name).wrap());
                ui.end_row();
                ui.label(egui::RichText::new(tr("Post")).strong());
                let post = match (&v.post_name, v.post_ref.as_str()) {
                    (Some(n), "local") => tr_f("{name} (its own post)", &[("name", n)]),
                    (Some(n), _) => n.clone(),
                    (None, _) => tr("its own post, which does not load").into(),
                };
                ui.add(egui::Label::new(post).wrap());
                ui.end_row();
                ui.label(egui::RichText::new(tr("Settings")).strong());
                if v.props.is_empty() { ui.weak(tr("the post's defaults")); } else {
                    ui.vertical(|ui| { for (k, val) in &v.props { ui.add(egui::Label::new(egui::RichText::new(format!("{k} = {val}")).monospace()).wrap()); } });
                }
                ui.end_row();
                ui.label(egui::RichText::new(tr("Tool rack")).strong());
                if v.rack.is_empty() { ui.weak(tr("empty")); } else {
                    ui.vertical(|ui| {
                        for s in &v.rack {
                            // tools by name from the library, never by id
                            let name = if s.is_empty() { tr("empty").into() } else { tools.iter().find(|t| t.id == s.tool_id).map(|t| t.name.replace('″', "\"")).unwrap_or_else(|| tr("a tool not in your library").into()) };
                            let note = if s.note.trim().is_empty() { String::new() } else { format!("  ({})", s.note.trim()) };
                            let h = s.length_offset.map(|h| format!(" H{h}")).unwrap_or_default();
                            ui.add(egui::Label::new(format!("T{}{h}  {name}{note}", s.number)).wrap());
                        }
                    });
                }
                ui.end_row();
                ui.label(egui::RichText::new(tr("Files")).strong());
                ui.add(egui::Label::new(egui::RichText::new(v.files.join(", ")).monospace()).wrap());
                ui.end_row();
            });
            if let Some(e) = &v.post_error {
                ui.add_space(6.0);
                ui.add(egui::Label::new(egui::RichText::new(tr_f("Its post does not load: {e}", &[("e", e)])).color(err)).wrap());
                ui.add(egui::Label::new(egui::RichText::new(tr("It is imported as it is, and the machine cannot export until post.toml is fixed in its folder.")).color(err)).wrap());
            }
            for n in &v.notes { crate::msg::line(ui, crate::app::Level::Info, n); }
        });
        ui.add_space(8.0);
        if let Some(other) = &v.same_id {
            let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
            ui.add(egui::Label::new(egui::RichText::new(tr_f("Your list has a machine with the same id: \"{name}\". Replace it (its folder is kept aside in machines/.deleted), or add this one as a new machine?", &[("name", other)])).color(col)).wrap());
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match &v.same_id {
                    Some(other) => {
                        if ui.add(crate::theme::components::primary(ui, tr_f("Replace \"{name}\"", &[("name", &crate::widgets::elide_text(ui, other, 160.0))]))).clicked() { go = Some(true); }
                        if ui.button(tr("Add as a new machine")).clicked() { go = Some(false); }
                    }
                    None => { if ui.add(crate::theme::components::primary(ui, tr("Import"))).clicked() || crate::csd::enter(ui) { go = Some(false); } }
                }
                if ui.button(tr("Cancel")).clicked() { cancel = true; }
            });
        });
        ui.add_space(4.0);
    }));
    if go.is_none() && (cancel || crate::csd::escape(ctx)) {
        libs.mach_import = None;
    }
    go
}
