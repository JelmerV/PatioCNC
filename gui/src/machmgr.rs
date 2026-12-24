//! Machine manager: the list of machines (name, rapid rate, time correction, work area) and the
//! dialog to edit them, like the browser app's "Machines" dialog.
use crate::app::{file_work::Access, App};
use crate::csd::ShowFollowing;
use crate::toolmgr::{config_dir, rlabel};
use crate::widgets::Tip;
use eframe::egui::{self, Align, Layout, Sense, Ui};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::machines::{self as machs, Loaded, Store};
#[cfg(test)]
use patiocnc_core::post::{PropValue, LINE_NUMBERS};
use patiocnc_core::toollib::SPEED_UNITS;

/// The user's documents folder (`%USERPROFILE%\Documents`, `$HOME/Documents`), when the system names one.
fn dirs_documents() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| std::path::PathBuf::from(h).join("Documents"))
}

/// The machine list from its folders (`<config dir>/machines/`; the list of a version before 0.8.0 is not read, and a note says so).
/// Without a config dir: the default list, kept in memory only.
pub fn load_machines() -> Loaded {
    match config_dir() {
        Some(c) => Store::load(&c),
        None => Loaded {
            machines: Default::default(),
            store: Store::none(),
            notes: vec![],
        },
    }
}

/// The tabs of the machine manager's right side.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MachTab {
    #[default]
    Machine,
    Post,
    Rack,
}

impl App {
    pub fn save_machines(&mut self) {
        if let Err(e) = self.try_save_machines() {
            self.libs.mach_msg = tr_f("Could not save the machines: {e}", &[("e", &e)]);
        }
    }

    pub(crate) fn try_save_machines(&mut self) -> Result<(), String> {
        let mut copy = self.libs.machines.clone();
        copy.repair();
        self.libs.mach_store.save(&mut copy)?;
        // a machine that just got its folder: its own post now names that folder
        for m in self.libs.machines.list.iter_mut() {
            if let (Some(p), Some(c)) = (
                m.post_package.as_mut(),
                copy.get(&m.id).and_then(|c| c.post_package.as_ref()),
            ) {
                p.folder = c.folder.clone();
            }
        }
        self.libs.machines_dirty = false;
        Ok(())
    }

    /// Make the project's machine match the list: a machine the project brings along is added,
    /// otherwise the project uses the default machine. A project from a version before 0.8.0 keeps its old machine copy, which cannot
    /// export, and the banner asks for its machine to be chosen again (`machines::old_machine_note`): its machine is never guessed.
    pub fn sync_machine(&mut self) {
        if let Some(note) = machs::old_machine_note(self.doc.data()) {
            self.libs.kept_post = None;
            self.say(crate::app::Level::Warning, note);
            self.tp.state.gen_pending = true;
            return;
        }
        let before = self.doc.data().machine.clone();
        self.libs.machines.adopt_from_project(self.doc.data());
        let id = self
            .doc
            .data()
            .machine
            .as_ref()
            .map(|m| m.id.clone())
            .filter(|id| self.libs.machines.get(id).is_some())
            .unwrap_or_else(|| self.libs.machines.def.clone());
        self.fill_machine_from_job(&id);
        let kept = self.libs.kept_post.clone().filter(|k| k.id == id);
        let m = self.libs.machines.resolve(&id).clone();
        match kept {
            // "Keep the project's post" was the answer: the machine's other settings, the project's post
            Some(k) => {
                self.doc.sync_machine(&m, Some(&k), false);
            }
            None => {
                // the project's own copy of a machine's post that differs from the one installed: the installed one is used (what happens when
                // the question is dismissed), and the person is asked which one to use
                if let Some(diff) = before
                    .as_ref()
                    .and_then(|c| machs::post_difference(c, &self.libs.machines))
                {
                    self.libs.post_question = Some(crate::postask::Question {
                        diff,
                        copy: before.clone().unwrap_or_default(),
                    });
                }
                self.doc.sync_machine(&m, None, false);
            }
        }
        self.apply_machine_units();
        self.tp.state.gen_pending = true;
        self.libs.machines_dirty = true;
    }

    /// The answer to the question of `postask`: the installed machine's post (already in use) or the project's own copy, or no answer
    /// (the window was closed): the installed one stays in use, and the banner says so.
    pub fn answer_post_question(&mut self, a: crate::postask::Answer) {
        let Some(q) = self.libs.post_question.take() else {
            return;
        };
        match a {
            crate::postask::Answer::UseMachine => self.say(
                crate::app::Level::Info,
                tr_f(
                    "\"{name}\": the machine's current post ({post}) is in use for this project.",
                    &[("name", &q.diff.machine), ("post", &q.diff.installed_post)],
                ),
            ),
            crate::postask::Answer::KeepProject => {
                // the person's choice for this project: an undoable edit
                if let Some(m) = self.libs.machines.get(&q.copy.id).cloned() {
                    let copy = q.copy.clone();
                    let r = patiocnc_core::commands::project::set_machine_keeping_post(
                        &mut self.doc,
                        &m,
                        &copy,
                    );
                    self.command(r);
                }
                self.say(crate::app::Level::Info, tr_f("\"{name}\": this project keeps its own post ({post}). Choose the machine again in File → Machines to use the installed one.", &[("name", &q.diff.machine), ("post", &q.diff.project_post)]));
                self.libs.kept_post = Some(q.copy);
                self.tp.state.gen_pending = true;
            }
            crate::postask::Answer::Dismissed => {
                self.libs.mach_msg = tr_f("This project had another version of the post of \"{name}\": the one in the machine's folder is used now.", &[("name", &q.diff.machine)]);
                self.say(crate::app::Level::Warning, self.libs.mach_msg.clone());
            }
        }
    }

    /// The user picked another machine for this project.
    pub fn set_machine(&mut self, id: &str) {
        if self.libs.machines.get(id).is_none() {
            return;
        }
        self.libs.keep_project_machine = false;
        self.libs.kept_post = None;
        self.libs.machines.def = id.to_string();
        self.fill_machine_from_job(id);
        // the person's choice for this project: an undoable edit
        let m = self.libs.machines.resolve(id).clone();
        let r = patiocnc_core::commands::project::set_machine(&mut self.doc, &m);
        self.command(r);
        self.apply_machine_units();
        self.tp.state.gen_pending = true;
        self.libs.machines_dirty = true;
    }

    /// A machine saved before the units moved onto it takes them from the session. (Not the safe Z: a machine of the list always has one,
    /// `machines::DEFAULT_SAFE_Z` when it was saved without, never the open project's.)
    fn fill_machine_from_job(&mut self, id: &str) {
        let imperial = self.ui.imperial;
        if let Some(m) = self.libs.machines.list.iter_mut().find(|m| m.id == id) {
            if m.inches.is_none() {
                m.inches = Some(imperial);
            }
        }
    }

    /// The machine's G-code units become the current choice (the G-code tab can still change it for the session).
    fn apply_machine_units(&mut self) {
        // the machine's units are the units of everything: the G-code, and the lengths and speeds the app shows (File > Preferences > Units can still
        // change the display afterwards)
        if let Some(i) = self.doc.data().machine.as_ref().and_then(|m| m.inches) {
            self.ui.imperial = i;
            self.ui.disp_in = i;
        }
        if let Some(in_units) = self.scenes.units {
            self.ui.disp_in = in_units;
        }
    }

    /// Where the machine file dialogs open: the folder machines were last exported to or imported from, else the project's folder, else
    /// the documents folder. Never left to the system: on Windows a dialog without a folder opens in Quick access / Recent, which can take
    /// seconds to list (network drives, cloud folders).
    pub fn machine_dir(&self) -> crate::prefs::StartDir {
        crate::prefs::StartDir::default()
            .or(&self.ui.prefs.dir_machine)
            .or(&self.ui.prefs.dir_project)
            .or_folder_of(self.doc.path())
            .or_path(dirs_documents())
    }

    /// The save dialog of a machine export, for the selected machine.
    fn spawn_mach_export(&mut self) {
        let fname = format!(
            "{}.{}",
            self.libs
                .machines
                .resolve(&self.libs.mach_sel)
                .name
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '.' || c == '-' {
                    c
                } else {
                    '_'
                })
                .collect::<String>(),
            machs::EXTENSION
        );
        let dir = self.machine_dir();
        self.spawn_dialog(crate::app::DlgKind::MachExport, move || {
            let mut d = rfd::FileDialog::new()
                .add_filter(tr("Machine"), &[machs::EXTENSION])
                .set_file_name(fname);
            if let Some(dir) = dir.find() {
                d = d.set_directory(dir);
            }
            d.save_file()
        });
    }

    /// File → Import machine…: a `.patiomachine`, shown in the import window before anything is imported.
    pub fn import_machine_dialog(&mut self) {
        let dir = self.machine_dir();
        self.spawn_dialog(crate::app::DlgKind::MachImport, move || {
            let mut d = rfd::FileDialog::new().add_filter(
                tr("Machine"),
                &[machs::EXTENSION, patiocnc_core::legacy::MACHINE_EXTENSION],
            );
            if let Some(dir) = dir.find() {
                d = d.set_directory(dir);
            }
            d.pick_file()
        });
    }

    /// File → Export machine…: the project's machine as one `.patiomachine` file, its own post included.
    pub fn export_machine_dialog(&mut self) {
        if let Some(id) = self
            .doc
            .data()
            .machine
            .as_ref()
            .map(|m| m.id.clone())
            .filter(|id| self.libs.machines.get(id).is_some())
        {
            self.libs.mach_sel = id;
        }
        if self.libs.machines.get(&self.libs.mach_sel).is_none() {
            self.libs.mach_sel = self.libs.machines.def.clone();
        }
        self.spawn_mach_export();
    }

    /// Writes the selected machine's folder as one `.patiomachine` file (its post included).
    pub fn finish_mach_export(&mut self, mut p: std::path::PathBuf) {
        if p.extension().is_none() {
            p.set_extension(machs::EXTENSION);
        }
        let id = self.libs.mach_sel.clone();
        self.save_machines();
        let name = self.libs.machines.resolve(&id).name.clone();
        let bytes = self
            .libs
            .mach_store
            .folder_of(&id)
            .ok_or_else(|| tr("The machine has no folder yet.").to_string())
            .and_then(|dir| machs::export_folder(&dir));
        self.file_work(&p.clone(), Access::Write, move || {
            let r = bytes.and_then(|bytes| {
                patiocnc_core::persist::write_atomic(&p, &bytes).map_err(|e| e.to_string())
            });
            Box::new(move |a: &mut App| a.say_mach_export(&name, r))
        });
    }

    fn say_mach_export(&mut self, name: &str, r: Result<(), String>) {
        let ok = r.is_ok();
        if !ok {
            self.ui.file_work.stay_open();
        }
        self.libs.mach_msg = match r {
            Ok(()) => tr_f("Exported \"{name}\".", &[("name", &name)]),
            Err(e) => tr_f("Could not export: {e}", &[("e", &e)]),
        };
        // from the File menu the machine manager is closed: the banner says it
        if !self.ui.win.machines {
            self.say(
                if ok {
                    crate::app::Level::Info
                } else {
                    crate::app::Level::Error
                },
                self.libs.mach_msg.clone(),
            );
        }
    }

    /// A `.patiomachine` file goes to the import window first (what it holds, and whether it replaces a machine).
    pub fn finish_mach_import(&mut self, p: std::path::PathBuf) {
        self.read_mach_import(p);
    }

    /// Call after editing a machine in the manager: the project's copy follows the list machine (`machines::apply_to_project`), but keeps
    /// its own post while "Keep the project's post" holds.
    pub(crate) fn machine_edited(&mut self) {
        // a sync waits for an open gesture (a panel field still being typed in) and then reports no change: close it first,
        // so the units switch and the regeneration below follow this sync
        self.doc.end_continuous();
        let cur = self
            .doc
            .data()
            .machine
            .as_ref()
            .map(|m| m.id.clone())
            .unwrap_or_default();
        if let Some(m) = self.libs.machines.get(&cur).cloned() {
            let units_changed =
                self.doc.data().machine.as_ref().map(|p| p.inches) != Some(m.inches);
            let keep = self.libs.kept_post.clone().filter(|k| k.id == cur);
            // an automatic sync: the project follows the machine of the list, with no undo step of its own
            if self.doc.sync_machine(&m, keep.as_ref(), true) {
                if units_changed {
                    self.apply_machine_units();
                }
                self.tp.state.gen_pending = true;
            }
        }
        self.libs.machines_dirty = true;
    }

    /// Call after the person changed a machine's post on the Post tab (picked one, customised, reloaded): the project takes it, even if it
    /// had kept its own post.
    pub(crate) fn post_changed(&mut self, id: &str) {
        if self.libs.kept_post.as_ref().is_some_and(|k| k.id == id) {
            self.libs.kept_post = None;
        }
        self.machine_edited();
    }
}

pub fn machine_manager(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.machines {
        return;
    }
    let mut open = true;
    let mut close = false;
    crate::csd::tall_dialog(
        ctx,
        "Machines",
        egui::Window::new("Machines")
            .frame(crate::csd::dialog_frame(ctx))
            .constrain_to(crate::csd::dialog_bounds(ctx))
            .title_bar(false)
            .collapsible(false)
            .movable(false)
            .resizable(true)
            .default_size([830.0, 580.0])
            .min_width(830.0)
            .max_width(830.0)
            .min_height(320.0),
        830.0,
        580.0,
    )
    .pivot(egui::Align2::CENTER_CENTER)
    .current_pos(crate::csd::spot(
        ctx,
        "Machines",
        ctx.content_rect().center(),
    ))
    .show(
        ctx,
        crate::csd::trapped(|ui| {
            if crate::csd::dialog_header(ui, tr("Machines"), true) {
                close = true;
            }
            body(ui, app);
        }),
    );
    if close {
        open = false;
    }
    if !open {
        app.ui.win.machines = false;
        app.libs.machines.repair();
        if !app.libs.keep_project_machine {
            app.sync_machine();
        }
        app.save_machines();
    }
}

fn body(ui: &mut Ui, app: &mut App) {
    if app.libs.machines.get(&app.libs.mach_sel).is_none() {
        app.libs.mach_sel = app
            .doc
            .data()
            .machine
            .as_ref()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| app.libs.machines.def.clone());
    }
    // the list and the form each scroll on their own, as tall as the window leaves room for (the footer takes the rest)
    // the paste box takes room too: counted here, or the window grows with it, which leaves more room, which grows the list... and it flickers
    let extra = if app.libs.grbl_paste.is_some() {
        190.0
    } else {
        0.0
    };
    let h = (ui.available_height() - 100.0 - extra).clamp(
        120.0,
        (ui.ctx().content_rect().height() - 240.0 - extra).max(160.0),
    );
    ui.horizontal_top(|ui| {
        let used_id = app.doc.data().machine.as_ref().map(|m| m.id.clone()).unwrap_or_default();
        ui.allocate_ui_with_layout(egui::vec2(260.0, h), Layout::top_down(Align::LEFT), |ui| list(ui, &mut app.libs, &used_id, h));
        let (sep, _) = ui.allocate_exact_size(egui::vec2(8.0, h), Sense::hover());
        ui.painter().line_segment([egui::pos2(sep.center().x, sep.min.y), egui::pos2(sep.center().x, sep.max.y)], ui.visuals().widgets.noninteractive.bg_stroke);
        let w = ui.available_width().max(380.0);
        ui.allocate_ui_with_layout(egui::vec2(w, h), Layout::top_down(Align::LEFT), |ui| {
            // the machine, its post, its tool rack
            let tabs = [tr("Machine"), tr("Post"), tr("Tool rack")];
            let tips = [tr("Name, speeds, work area, units, safe Z and limits"), tr("The post that writes this machine's G-code, and its settings"), tr("Which tool sits in which slot of the tool changer (T#), with its length offset (H#)")];
            let (c, _) = crate::zoomcard::seg3(ui, tabs, tips, app.libs.mach_tab as usize);
            if let Some(i) = c { app.libs.mach_tab = [MachTab::Machine, MachTab::Post, MachTab::Rack][i]; app.libs.customise_ask = false; }
            ui.add_space(6.0);
            let hh = (h - 34.0).max(80.0);
            let tab = app.libs.mach_tab;
            egui::ScrollArea::vertical().id_salt(("machform", tab as usize)).max_height(hh).min_scrolled_height(hh).auto_shrink([false, false]).show_following(ui, |ui| match tab {
                MachTab::Machine => form(ui, app),
                MachTab::Post => crate::posttab::post_tab(ui, app),
                MachTab::Rack => if crate::racktab::rack_tab(ui, &mut app.libs, &app.doc, &mut app.ui.win.tools) { app.machine_edited(); },
            });
        });
    });
    ui.add_space(6.0);
    let (ln, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [ln.left_center(), ln.right_center()],
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    ui.add_space(8.0);
    if paste_panel(ui, &mut app.libs) {
        app.machine_edited();
    }
    footer(ui, app);
    ui.add_space(8.0);
    let used = app
        .doc
        .data()
        .machine
        .as_ref()
        .map(|p| p.id == app.libs.mach_sel)
        .unwrap_or(false);
    ui.weak(if !app.libs.mach_msg.is_empty() {
        app.libs.mach_msg.as_str()
    } else if used {
        tr("Used by the current project. Machines are saved automatically.")
    } else {
        tr("Machines are saved automatically.")
    });
}

/// The box for pasting a Grbl `$$` dump, with the button that turns it into a machine.
fn paste_panel(ui: &mut Ui, libs: &mut crate::app::Libraries) -> bool {
    let Some(text) = libs.grbl_paste.as_mut() else {
        return false;
    };
    let mut created = false;
    ui.label(tr(
        "Paste what Grbl prints for $$ (send $$ from any sender, copy the lines):",
    ));
    egui::ScrollArea::vertical()
        .id_salt("grblpaste")
        .max_height(110.0)
        .show(ui, |ui| {
            crate::theme::components::field(
                ui,
                egui::TextEdit::multiline(text)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("$110=3000.000\n$111=3000.000\n$130=300.000 ..."),
            );
        });
    let dump = text.clone();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !dump.trim().is_empty(),
                egui::Button::new(tr("Make machine")),
            )
            .on_disabled_hover_text(tr("Paste the output of $$ from the machine first"))
            .clicked()
        {
            match patiocnc_core::grblsettings::machine_from_dump(&dump) {
                Ok(m) => {
                    libs.mach_sel = libs.machines.push_unique(m);
                    libs.mach_msg = tr(
                        "Machine made from the $$ settings. Give it a name and check the values.",
                    )
                    .into();
                    libs.grbl_paste = None;
                    created = true;
                }
                Err(e) => libs.mach_msg = e,
            }
        }
        if ui.button(tr("Cancel")).clicked() {
            libs.grbl_paste = None;
        }
    });
    ui.add_space(6.0);
    created
}

fn footer(ui: &mut Ui, app: &mut App) {
    let sname = app.tool_speed().0;
    ui.horizontal(|ui| {
        if app.libs.confirm_mach_del {
            ui.colored_label(crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode), tr("Delete this machine?"));
            if ui.button(tr("Delete")).clicked() {
                let id = app.libs.mach_sel.clone();
                match app.libs.machines.delete(&id) {
                    Ok(next) => {
                        app.libs.mach_sel = next;
                        // a project that used it moves to the default machine
                        if app.doc.data().machine.as_ref().map(|p| p.id == id).unwrap_or(false) {
                            app.sync_machine();
                            app.doc.mark_dirty();
                            app.libs.mach_msg = tr("The project now uses another machine.").into();
                        } else { app.libs.mach_msg.clear(); }
                        app.libs.machines_dirty = true;
                    }
                    Err(e) => app.libs.mach_msg = e,
                }
                app.libs.confirm_mach_del = false;
                return;
            }
            if ui.button(tr("Cancel")).clicked() { app.libs.confirm_mach_del = false; }
        } else {
            crate::widgets::menu_button(ui, tr("+ New machine"), |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.set_min_width(200.0);
                if ui.button(tr("Blank machine")).clicked() {
                    let id = app.libs.machines.add(None, false);
                    app.libs.mach_sel = id;
                    app.machine_edited();
                    ui.close();
                }
                let sel_name = app.libs.machines.resolve(&app.libs.mach_sel).name.clone();
                if ui.button(tr_f("Copy of \"{name}\"", &[("name", &sel_name)])).clicked() {
                    let sel = app.libs.mach_sel.clone();
                    let id = app.libs.machines.add(Some(&sel), true);
                    app.libs.mach_sel = id;
                    app.machine_edited();
                    ui.close();
                }
                crate::widgets::menu_button(ui, tr("From the catalogue"), |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.set_min_width(180.0);
                    for maker in patiocnc_core::setup::makers() {
                        crate::widgets::menu_button(ui, maker, |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            for c in patiocnc_core::setup::catalog().iter().filter(|c| c.maker == maker) {
                                let size = format!("{} × {} × {} mm", c.x, c.y, c.z);
                                let about = if c.published() { size } else { format!("{size}\n{}", c.note) };
                                if ui.button(&c.model).on_hover_text(about).clicked() {
                                    let mut ms = c.setup();
                                    ms.inches = app.ui.imperial;
                                    let m = ms.into_machine();
                                    app.libs.mach_sel = m.id.clone();
                                    app.libs.machines.push_unique(m);
                                    app.machine_edited();
                                    ui.close();
                                }
                            }
                        });
                    }
                }).response.on_hover_text(tr("A ready-made machine with the maker's published figures"));
                if ui.button(tr("From a file…")).on_hover_text(tr("A machine exported from PatioCNC (or PutiaCNC)")).clicked() {
                    app.import_machine_dialog();
                    ui.close();
                }
                if ui.button(tr("From a Grbl $$ dump…")).on_hover_text(tr("Paste the settings a Grbl controller prints for $$: travel, top speeds, accelerations, spindle range")).clicked() {
                    app.libs.grbl_paste = Some(String::new());
                    ui.close();
                }
            });
            ui.add_space(12.0);
            if ui.button(tr("Export")).on_hover_text(tr("Save this machine to a file, with its own post when it has one")).clicked() {
                app.spawn_mach_export();
            }
            if ui.button(tr("Delete")).on_hover_text(tr("Delete this machine")).clicked() {
                if app.libs.machines.list.len() < 2 { app.libs.mach_msg = tr("Keep at least one machine.").into(); } else { app.libs.confirm_mach_del = true; }
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("mspd").width(crate::widgets::combo_fit(ui, &patiocnc_core::toollib::SPEED_UNITS.iter().map(|(n, _)| *n).collect::<Vec<_>>()).max(90.0)).selected_text(sname).show_ui(ui, |ui| {
                let slot = app.tool_speed_slot();
                for (i, (n, _)) in SPEED_UNITS.iter().enumerate() { ui.selectable_value(slot, i, *n); }
            });
            ui.label(tr("Speeds in"));
            ui.add_space(8.0);
            let (c, _) = crate::zoomcard::seg2(ui, ["mm", "in"], ["", ""], app.ui.disp_in as usize);
            if let Some(i) = c { app.ui.disp_in = i == 1; }
            ui.label(tr("Lengths in"));
        });
    });
}

fn list(ui: &mut Ui, libs: &mut crate::app::Libraries, used: &str, h: f32) {
    let mut pick: Option<String> = None;
    egui::ScrollArea::vertical()
        .id_salt("machlist")
        .max_height(h)
        .auto_shrink([false, false])
        .show_following(ui, |ui| {
            for m in &libs.machines.list {
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::click());
                let sel = m.id == libs.mach_sel;
                let vis = ui.visuals().clone();
                if sel {
                    ui.painter()
                        .rect_filled(rect, crate::theme::radius::M, vis.selection.bg_fill);
                } else if resp.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        crate::theme::radius::M,
                        vis.widgets.hovered.bg_fill,
                    );
                }
                let col = if sel {
                    vis.selection.stroke.color
                } else {
                    vis.text_color()
                };
                let font = egui::TextStyle::Body.resolve(ui.style());
                // a machine that cannot export (its post does not load, a setting it refuses) is marked
                let broken = !machs::post_issues(m).is_empty();
                let tag = match (m.id == used, broken) {
                    (true, true) => tr("⚠ in use"),
                    (false, true) => "⚠",
                    (true, false) => tr("in use"),
                    _ => "",
                };
                let tcol = if broken {
                    crate::msg::colour(crate::app::Level::Error, vis.dark_mode)
                } else {
                    col.gamma_multiply(0.7)
                };
                let gt = ui
                    .painter()
                    .layout_no_wrap(tag.to_string(), font.clone(), tcol);
                let gn = ui.painter().layout_no_wrap(m.name.clone(), font, col);
                let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
                    rect.min,
                    egui::pos2(rect.max.x - gt.size().x - 12.0, rect.max.y),
                ));
                clip.galley(
                    egui::pos2(rect.min.x + 10.0, rect.center().y - gn.size().y / 2.0),
                    gn,
                    col,
                );
                ui.painter().galley(
                    egui::pos2(
                        rect.max.x - gt.size().x - 8.0,
                        rect.center().y - gt.size().y / 2.0,
                    ),
                    gt,
                    tcol,
                );
                let resp = if broken {
                    resp.on_hover_text(tr("This machine cannot export: see its Post tab."))
                } else {
                    resp
                };
                if resp.clicked() {
                    pick = Some(m.id.clone());
                }
            }
        });
    if let Some(id) = pick {
        libs.mach_sel = id;
        libs.confirm_mach_del = false;
        libs.customise_ask = false;
        libs.mach_msg.clear();
    }
}

fn form(ui: &mut Ui, app: &mut App) {
    let uname = if app.ui.disp_in { "in" } else { "mm" };
    let k = if app.ui.disp_in { 25.4 } else { 1.0 };
    let (sname, sfac) = app.tool_speed();
    let Some(mut m) = app.libs.machines.get(&app.libs.mach_sel).cloned() else {
        return;
    };
    let mut changed = false;

    // compact fixed layout: two label + field pairs side by side
    let (lw, fw) = (178.0_f32, 100.0_f32);
    let ts = crate::theme::text_scale(ui.ctx());
    // the fields that sit flush right share the width the widest of them needs (each as it is drawn below)
    let need = |lo: f64, hi: f64, dec: usize, v: f64| {
        crate::fields::number::need_plain(ui, lo, hi, dec, v)
    };
    let rw = need(0.1, 100.0, 2, m.tsc)
        .max(need(
            0.001,
            10.0,
            3,
            m.junction
                .unwrap_or(patiocnc_core::motion::DEFAULT_JUNCTION),
        ))
        .max(need(0.0, 100_000.0, 0, m.accel_z.unwrap_or(0.0)))
        .max(need(0.0, 1.0e6, 3, m.rate_y.unwrap_or(0.0) / sfac));
    let sp = 8.0_f32;
    let gap = 20.0_f32;
    let aw = 2.0 * (lw + fw) + gap + 4.0 * sp;
    let spacer = |ui: &mut Ui| {
        ui.allocate_exact_size(egui::vec2(gap, 1.0), Sense::hover());
    };
    // The right edge of the form's last column, measured where the limit fields end (below, last frame's value until they are drawn):
    // what sits flush right on a row above them lines up with those fields, whatever the grids' own column widths come to.
    let edge_id = egui::Id::unique("mach_form_right_edge");
    let edge: Option<f32> = ui.ctx().data(|d| d.get_temp(edge_id));
    // The three controls at the right end of a row (Time correction, Line numbers, Copy test lines) stop a little short of that edge,
    // so they do not crowd the scroll bar; the window keeps its size.
    const RIGHT_MARGIN: f32 = 20.0;
    let flush_right = |cell: egui::Rect, w: f32| {
        let right = edge.unwrap_or(cell.right()) - RIGHT_MARGIN;
        egui::Rect::from_min_max(
            egui::pos2(right - w, cell.top()),
            egui::pos2(right, cell.bottom()),
        )
    };

    // The right-hand pair of a row: label and box together flush with the right edge, like the checkbox and the button below. Where
    // the longest label and its field have no room beside the left-hand field (a long language, large text), each pair takes a row
    // of its own instead.
    let speed_y = tr_f("Top speed Y ({unit})", &[("unit", &sname)]);
    let widest = [
        tr("Time correction ×"),
        tr("Corner deviation (mm)"),
        tr("Acceleration Z (mm/s²)"),
        &speed_y,
    ]
    .iter()
    .map(|l| crate::panels::tw(ui, l))
    .fold(0.0_f32, f32::max);
    let left_end = ui.cursor().left() + lw + sp + fw * ts;
    let stacked = edge.is_some_and(|e| e - RIGHT_MARGIN - rw - 8.0 - widest < left_end + 8.0);
    // stacked, those labels are in the left-hand column, which is made wide enough for them
    let lcol = if stacked { lw.max(widest) } else { lw };
    let right_pair = |ui: &mut Ui, label: &str, tip: &str, field: &mut dyn FnMut(&mut Ui, f32)| {
        if stacked {
            ui.end_row();
            rlabel(ui, lcol, label).tip(tip);
            field(ui, fw);
            return;
        }
        spacer(ui);
        ui.allocate_exact_size(egui::vec2(lw, 22.0), Sense::hover());
        let (cell, _) = ui.allocate_exact_size(egui::vec2(fw, 22.0), Sense::hover());
        let mut c = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(flush_right(cell, rw + 8.0 + lw))
                .layout(Layout::right_to_left(Align::Center)),
        );
        field(&mut c, rw / ts);
        c.add_space(8.0 - c.spacing().item_spacing.x);
        c.add(egui::Label::new(label).extend()).tip(tip);
    };

    egui::Grid::new("mach_name").num_columns(2).spacing([sp, 8.0]).show(ui, |ui| {
        rlabel(ui, lcol, tr("Name"));
        let r = crate::theme::components::field(ui, egui::TextEdit::singleline(&mut m.name).desired_width(aw - lcol - sp + 8.0).char_limit(60));
        changed |= r.changed();
        // two machines never share a name: a taken one gets a number when the field is left
        let taken = app.libs.machines.list.iter().any(|o| o.id != m.id && o.name == m.name.trim());
        if r.lost_focus() && (taken || m.name.trim().is_empty() || m.name != m.name.trim()) { m.name = app.libs.machines.unique_name(&m.name, Some(&m.id)); changed = true; }
        ui.end_row();
        if taken && r.has_focus() { ui.label(""); ui.colored_label(ui.visuals().warn_fg_color, tr("Another machine has this name: a number is added when you leave the field.")); ui.end_row(); }
    });
    ui.add_space(2.0);
    egui::Grid::new("mach_perf").num_columns(5).spacing([sp, 8.0]).show(ui, |ui| {
        rlabel(ui, lcol, tr_f("Rapid rate ({unit})", &[("unit", &sname)]));
        let mut r = m.rapid / sfac;
        if crate::widgets::num_kind(ui, [fw, 22.0], &mut r, 0.01, 1.0e6, 10.0 / sfac, 3, "", crate::widgets::NumberKind::Feed(sfac)).tip(tr("How fast the machine travels in its rapid (G0) moves. Used for the time estimate and the playback only: the G-code does not carry it, the controller moves at its own rapid speed.")).changed() { m.rapid = (r * sfac).max(1.0); changed = true; }
        let tip = tr("Multiplies the estimated time to account for acceleration and corners");
        right_pair(ui, tr("Time correction ×"), tip, &mut |ui, w| changed |= crate::widgets::num(ui, [w, 22.0], &mut m.tsc, 0.1, 100.0, 0.01, 2, "").tip(tip).changed());
        ui.end_row();
        // the acceleration model: 0 leaves it off (the time is then length / feed times the correction)
        rlabel(ui, lcol, tr("Acceleration (mm/s²)"));
        let mut acc = m.accel.unwrap_or(0.0);
        let atip = tr("How fast the machine speeds up and slows down (Grbl's $120 to $122). With a value here the time estimate and the playback account for the ramps and the corners; leave 0 to use the plain length / feed times the correction.");
        if crate::widgets::num(ui, [fw, 22.0], &mut acc, 0.0, 100_000.0, 10.0, 0, "").tip(atip).changed() {
            // the correction was standing in for the ramps and corners: it goes back to 1 when they are modelled
            if m.accel.is_none() && acc > 0.0 && m.tsc > 1.0 { m.tsc = 1.0; }
            m.accel = if acc > 0.0 { Some(acc) } else { None };
            changed = true;
        }
        let jtip = tr("How closely the path may cut a corner off (Grbl's $11, 0.01 mm by default): the larger it is, the faster corners are taken. Used with the acceleration.");
        let mut jd = m.junction.unwrap_or(patiocnc_core::motion::DEFAULT_JUNCTION);
        right_pair(ui, tr("Corner deviation (mm)"), jtip, &mut |ui, w| { crate::widgets::why_ui(ui.add_enabled_ui(m.accel.is_some(), |ui| {
            if crate::widgets::num(ui, [w, 22.0], &mut jd, 0.001, 10.0, 0.005, 3, "").tip(jtip).changed() { m.junction = Some(jd); changed = true; }
        }), (!m.accel.is_some()).then(|| tr("Set the acceleration first: the corner deviation is used with it"))); });
        ui.end_row();
        // Y and Z can differ from X (Z is usually the slowest); 0 = the same as the first value
        let ztip = tr("Grbl's $121 (Y) and $122 (Z) where they differ from the first value: Z is often much slower than X and Y, and it decides how fast the machine plunges and ramps. 0 = the same as the first.");
        rlabel(ui, lcol, tr("Acceleration Y (mm/s²)"));
        let mut ay = m.accel_y.unwrap_or(0.0);
        crate::widgets::why_ui(ui.add_enabled_ui(m.accel.is_some(), |ui| {
            if crate::widgets::num(ui, [fw, 22.0], &mut ay, 0.0, 100_000.0, 10.0, 0, "").tip(ztip).changed() { m.accel_y = if ay > 0.0 { Some(ay) } else { None }; changed = true; }
        }), (!m.accel.is_some()).then(|| tr("Set the acceleration of X first")));
        let mut az = m.accel_z.unwrap_or(0.0);
        right_pair(ui, tr("Acceleration Z (mm/s²)"), ztip, &mut |ui, w| { crate::widgets::why_ui(ui.add_enabled_ui(m.accel.is_some(), |ui| {
            if crate::widgets::num(ui, [w, 22.0], &mut az, 0.0, 100_000.0, 10.0, 0, "").tip(ztip).changed() { m.accel_z = if az > 0.0 { Some(az) } else { None }; changed = true; }
        }), (!m.accel.is_some()).then(|| tr("Set the acceleration of X first"))); });
        ui.end_row();
        // the top speed of each axis (Grbl's $110 to $112): 0 = no limit; Y and Z follow X where they are 0
        let rtip = tr("The fastest each axis can go (Grbl's $110 to $112). The time estimate holds every move down to what its slowest axis allows, and a note says when a cut is asked to go faster. 0 = no limit; Y and Z follow X where they are 0.");
        rlabel(ui, lcol, tr_f("Top speed X ({unit})", &[("unit", &sname)]));
        let mut rx = m.rate.unwrap_or(0.0) / sfac;
        if crate::widgets::num(ui, [fw, 22.0], &mut rx, 0.0, 1.0e6, 10.0 / sfac, 3, "").tip(rtip).changed() { m.rate = if rx > 0.0 { Some(rx * sfac) } else { None }; changed = true; }
        let mut ry = m.rate_y.unwrap_or(0.0) / sfac;
        right_pair(ui, &speed_y, rtip, &mut |ui, w| {
            if crate::widgets::num(ui, [w, 22.0], &mut ry, 0.0, 1.0e6, 10.0 / sfac, 3, "").tip(rtip).changed() { m.rate_y = if ry > 0.0 { Some(ry * sfac) } else { None }; changed = true; }
        });
        ui.end_row();
        rlabel(ui, lcol, tr_f("Top speed Z ({unit})", &[("unit", &sname)]));
        let mut rz = m.rate_z.unwrap_or(0.0) / sfac;
        if crate::widgets::num(ui, [fw, 22.0], &mut rz, 0.0, 1.0e6, 10.0 / sfac, 3, "").tip(rtip).changed() { m.rate_z = if rz > 0.0 { Some(rz * sfac) } else { None }; changed = true; }
        ui.end_row();
    });
    ui.add_space(2.0);
    egui::Grid::new("mach_gcode").num_columns(2).spacing([sp, 8.0]).show(ui, |ui| {
        // the post, its line numbers, arcs and the machine's own start and end code are on the Post tab (its properties)
        rlabel(ui, lcol, tr("G-code units"));
        let in_now = m.inches.unwrap_or(false);
        let (c, combo_resp) = crate::zoomcard::seg2(ui, ["mm", tr("inches")], ["", tr("A project that uses this machine writes its G-code in inches")], in_now as usize);
        if let Some(i) = c { m.inches = Some(i == 1); changed = true; }
        // the code sits after the switch without taking any room from the grid, so the columns never move
        ui.painter().text(egui::pos2(combo_resp.rect.right() + 6.0, combo_resp.rect.center().y), egui::Align2::LEFT_CENTER,
            if in_now { "(G20)" } else { "(G21)" }, egui::TextStyle::Small.resolve(ui.style()), ui.visuals().weak_text_color());
        ui.end_row();
        rlabel(ui, lcol, tr_f("Safe Z ({unit})", &[("unit", &uname)]));
        let mut sz = m.safe.unwrap_or(machs::DEFAULT_SAFE_Z) / k;
        if crate::widgets::num(ui, [fw, 22.0], &mut sz, 0.1 / k, 200.0 / k, 0.5 / k, 3, "").tip(tr("Height above the stock where the tool travels between cuts")).changed() { m.safe = Some((sz * k).clamp(0.1, 200.0)); changed = true; }
        ui.end_row();
        rlabel(ui, lcol, tr_f("Parking height ({unit})", &[("unit", &uname)]));
        let mut park = m.park.unwrap_or(0.0) / k;
        if crate::widgets::num(ui, [fw, 22.0], &mut park, 0.0, m.z / k, 5.0 / k, 3, "").tip(tr("Height above the stock the tool goes up to at the end of the program, before it goes to X0 Y0. Moves between cuts stay at the safe Z. 0 = the post's own park height, or the safe Z when the post has none.")).changed() { m.park = if park > 0.0 { Some((park * k).min(m.z)) } else { None }; changed = true; }
        ui.end_row();
        rlabel(ui, lcol, tr("Spindle wait (s)"));
        let mut sw = m.spin_up_s();
        if crate::widgets::num(ui, [fw, 22.0], &mut sw, 0.0, 60.0, 0.5, 1, "").tip(tr("How long the program waits after the spindle starts or changes speed before the tool touches anything. 0 = no wait.")).changed() { m.spin_up = Some(sw.clamp(0.0, 60.0)); changed = true; }
        ui.end_row();
        rlabel(ui, lcol, tr("Tool holder"));
        let holder_tip = tr("Off by default. When on, give the holder's diameter here and each tool's stick-out in the tool manager: the warnings and the 3D preview then check the holder against the clamps and draw it.");
        let hr = crate::widgets::check(ui, &mut m.holder_on, "").tip(holder_tip);
        if hr.changed() { changed = true; }
        // the words sit after the box without taking any room from the grid, so the columns never move
        let words = ui.painter().text(egui::pos2(hr.rect.right() + 6.0, hr.rect.center().y), egui::Align2::LEFT_CENTER, tr("Check it against the clamps"), egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color());
        crate::widgets::tip_rect(ui, words, "holder words", holder_tip);
        ui.end_row();
        if m.holder_on {
            rlabel(ui, lcol, tr_f("Holder dia. ({unit})", &[("unit", &uname)]));
            let mut hd = m.holder.unwrap_or(0.0) / k;
            if crate::widgets::num(ui, [fw, 22.0], &mut hd, 0.0, 1000.0 / k, 0.5 / k, 3, "").tip(tr("Diameter of the collet nut or spindle nose, whatever hangs lowest. 0 = not known: not checked.")).changed() { m.holder = if hd > 0.0 { Some((hd * k).min(1000.0)) } else { None }; changed = true; }
            ui.end_row();
        }
    });
    ui.add_space(10.0);
    ui.weak(tr("Limits (0 = no limit). A tool that asks for more is held to the limit in the G-code, with a warning."));
    ui.add_space(4.0);
    let limits = egui::Grid::new("mach_limits")
        .num_columns(5)
        .spacing([sp, 8.0])
        .show(ui, |ui| {
            let lim = |ui: &mut Ui,
                       v: &mut Option<f64>,
                       f: f64,
                       max: f64,
                       step: f64,
                       kind: crate::widgets::NumberKind|
             -> bool {
                let mut d = v.unwrap_or(0.0) / f;
                let ch = crate::widgets::num_kind(
                    ui,
                    [fw, 22.0],
                    &mut d,
                    0.0,
                    max / f,
                    step / f,
                    3,
                    "",
                    kind,
                )
                .tip(tr("0 = no limit"))
                .changed();
                if ch {
                    *v = if d > 0.0 { Some(d * f) } else { None };
                }
                ch
            };
            rlabel(ui, lw, tr("Spindle min (rpm)"));
            changed |= lim(
                ui,
                &mut m.rpm_min,
                1.0,
                200000.0,
                100.0,
                crate::widgets::NumberKind::Rpm,
            );
            spacer(ui);
            rlabel(ui, lw, tr("Spindle max (rpm)"));
            changed |= lim(
                ui,
                &mut m.rpm_max,
                1.0,
                200000.0,
                100.0,
                crate::widgets::NumberKind::Rpm,
            );
            ui.end_row();
            rlabel(ui, lw, tr_f("Max feed ({unit})", &[("unit", &sname)]));
            changed |= lim(
                ui,
                &mut m.feed_max,
                sfac,
                1.0e6,
                10.0,
                crate::widgets::NumberKind::Feed(sfac),
            );
            spacer(ui);
            rlabel(ui, lw, tr_f("Max plunge ({unit})", &[("unit", &sname)]));
            changed |= lim(
                ui,
                &mut m.plunge_max,
                sfac,
                1.0e6,
                10.0,
                crate::widgets::NumberKind::Feed(sfac),
            );
            ui.end_row();
        });
    // remember where the last column ends; the rows above use it from the next frame on (one more frame if it moved)
    let right = limits.response.rect.right();
    if edge.is_none_or(|e| (e - right).abs() > 0.5) {
        ui.ctx().data_mut(|d| d.insert_temp(edge_id, right));
        ui.ctx().request_repaint();
    }
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        rlabel(ui, lw, tr("Rigidity"));
        let cur = patiocnc_core::feeds::RIGIDITY.iter().find(|r| r.0 == m.rigid).map(|r| tr(r.1)).unwrap_or(tr(patiocnc_core::feeds::RIGIDITY[0].1));
        egui::ComboBox::from_id_salt("mach_rigid").selected_text(cur).show_ui(ui, |ui| {
            for (k, l) in patiocnc_core::feeds::RIGIDITY { if ui.selectable_label(m.rigid == k || (m.rigid.is_empty() && k == "light"), tr(l)).clicked() { m.rigid = if k == "light" { String::new() } else { k.into() }; changed = true; } }
        }).response.on_hover_text(tr("How stiff the machine is: the feeds and speeds suggestion takes heavier chips and deeper cuts from a stiffer one. Start with light unless you know better"));
    });
    ui.add_space(10.0);
    ui.weak(tr("Max size of operation (work area)"));
    ui.add_space(4.0);
    egui::Grid::new("mach_area")
        .num_columns(5)
        .spacing([sp, 8.0])
        .show(ui, |ui| {
            for (i, (lab, v)) in [("X", &mut m.x), ("Y", &mut m.y), ("Z", &mut m.z)]
                .into_iter()
                .enumerate()
            {
                rlabel(ui, lw, format!("{lab} ({uname})"));
                let mut d = *v / k;
                if crate::widgets::num(
                    ui,
                    [fw, 22.0],
                    &mut d,
                    0.1 / k,
                    100000.0 / k,
                    1.0 / k,
                    3,
                    "",
                )
                .changed()
                {
                    *v = (d * k).max(1.0);
                    changed = true;
                }
                if i % 2 == 0 {
                    spacer(ui);
                } else {
                    ui.end_row();
                }
            }
        });
    ui.add_space(8.0);
    egui::Grid::new("mach_notes")
        .num_columns(2)
        .spacing([sp, 8.0])
        .show(ui, |ui| {
            rlabel(ui, lw, tr("Notes"));
            changed |= crate::theme::components::field(
                ui,
                egui::TextEdit::multiline(&mut m.notes)
                    .desired_rows(3)
                    .desired_width(aw - lw - sp + 8.0),
            )
            .changed();
            ui.end_row();
        });
    if changed {
        if let Some(slot) = app.libs.machines.get_mut(&app.libs.mach_sel) {
            *slot = m;
        }
        app.libs.mach_msg.clear();
        app.machine_edited();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_a_local_project_warns_when_the_installed_machine_selected_a_builtin() {
        let mut a = App::new(None);
        let mut copy = patiocnc_core::model::Machine {
            id: "post-switch-warning".into(),
            name: "Shop".into(),
            post: Some("local".into()),
            ..Default::default()
        };
        copy.post_package = Some(patiocnc_core::model::PostPackage::new(
            "machines/shop",
            [(
                "post.toml".to_string(),
                patiocnc_core::post::Dialect::Grbl.source().to_string(),
            )]
            .into(),
        ));
        let mut installed = copy.clone();
        installed.post = Some("builtin:mach".into());
        a.libs.machines = machs::Machines {
            def: installed.id.clone(),
            list: vec![installed],
        };
        a.edit(None, |d| {
            d.machine = Some(copy);
        });
        a.sync_machine();
        // the installed one is in use while the question is open, and when it is closed without an answer the banner says so
        assert_eq!(a.doc.data().post_name(), "Mach3 / LinuxCNC");
        let q = a.libs.post_question.clone().expect("the question");
        assert_eq!(
            (
                q.diff.installed_ref.as_str(),
                q.diff.installed_hash.as_str()
            ),
            ("builtin:mach", "")
        );
        a.answer_post_question(crate::postask::Answer::Dismissed);
        assert_eq!(a.banner_level_now(), crate::app::Level::Warning);
        assert!(a
            .ui
            .error
            .as_deref()
            .is_some_and(|e| e.contains("another version of the post of \"Shop\"")));
    }

    /// A list machine without a safe Z (saved before it moved onto the machine) has the documented default, not the open project's.
    #[test]
    fn a_machine_without_a_safe_z_does_not_take_the_open_projects() {
        let tmp = std::env::temp_dir().join(format!("patiocnc-safez-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("machines/old")).unwrap();
        std::fs::write(tmp.join("machines/old/machine.json"), r#"{"id":"old","name":"Old","rapid":3000,"tsc":1.1,"x":400,"y":300,"z":80,"post":"builtin:grbl"}"#).unwrap();
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.job.safe = 9.0;
        });
        let l = Store::load(&tmp);
        a.libs.machines = l.machines;
        a.libs.mach_store = l.store;
        a.libs.machines.def = "old".into();
        a.sync_machine();
        assert_eq!(
            a.libs.machines.get("old").unwrap().safe,
            Some(machs::DEFAULT_SAFE_Z)
        );
        assert_eq!(
            a.doc.data().job.safe,
            machs::DEFAULT_SAFE_Z,
            "the machine decides the project's safe Z"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// "Keep the project's post": the project keeps its copy of the post while the rest of the machine follows the list; changing the
    /// machine's post on the Post tab ends it.
    #[test]
    fn keeping_the_projects_post_lasts_until_the_machines_post_changes() {
        let grbl = patiocnc_core::post::Dialect::Grbl.source();
        let own = |name: &str| {
            let mut m = patiocnc_core::model::Machine {
                id: "keep-post".into(),
                name: "Shop".into(),
                post: Some("local".into()),
                ..Default::default()
            };
            m.post_package = Some(patiocnc_core::model::PostPackage::new(
                "machines/shop",
                [(
                    "post.toml".to_string(),
                    grbl.replace("name = \"GRBL\"", &format!("name = \"{name}\"")),
                )]
                .into(),
            ));
            m
        };
        let mut a = App::new(None);
        a.libs.mach_store = Store::none();
        a.libs.machines = machs::Machines {
            def: "keep-post".into(),
            list: vec![own("Installed")],
        };
        a.edit(None, |d| {
            d.machine = Some(own("Project"));
        });
        a.sync_machine();
        assert_eq!(a.doc.data().post_name(), "Installed");
        a.answer_post_question(crate::postask::Answer::KeepProject);
        assert_eq!(a.doc.data().post_name(), "Project");
        assert!(a.libs.post_question.is_none() && a.libs.kept_post.is_some());
        // the rack edited in the manager reaches the project, the post stays the project's; closing the manager keeps it too
        a.libs.machines.get_mut("keep-post").unwrap().tool_table =
            vec![patiocnc_core::model::ToolSlot {
                tool_id: "t".into(),
                number: 4,
                length_offset: None,
                note: String::new(),
            }];
        a.machine_edited();
        assert_eq!(
            (
                a.doc.data().post_name().as_str(),
                a.doc.data().machine.as_ref().unwrap().tool_table.len()
            ),
            ("Project", 1)
        );
        a.sync_machine();
        assert!(a.libs.post_question.is_none());
        assert_eq!(a.doc.data().post_name(), "Project");
        // the Post tab changes the machine's post: the project takes it
        machs::set_post(
            a.libs.machines.get_mut("keep-post").unwrap(),
            "builtin:mach",
        );
        a.post_changed("keep-post");
        assert_eq!(a.doc.data().post_name(), "Mach3 / LinuxCNC");
        assert!(a.libs.kept_post.is_none());
        // "Use the machine's current post" changes nothing more
        a.libs.machines.get_mut("keep-post").unwrap().post = Some("local".into());
        a.libs.machines.get_mut("keep-post").unwrap().post_package = own("Installed").post_package;
        a.edit(None, |d| {
            d.machine = Some(own("Project"));
        });
        a.sync_machine();
        a.answer_post_question(crate::postask::Answer::UseMachine);
        assert_eq!(
            (a.doc.data().post_name().as_str(), a.banner_level_now()),
            ("Installed", crate::app::Level::Info)
        );
    }

    /// The Tool rack tab's rows reach the project's copy; a post picked on the Post tab drops the settings it does not have.
    #[test]
    fn the_rack_and_the_post_tab_reach_the_project() {
        let mut a = App::new(None);
        a.libs.mach_store = Store::none();
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        let id = a.doc.data().machine.as_ref().unwrap().id.clone();
        machs::set_prop(
            a.libs.machines.get_mut(&id).unwrap(),
            LINE_NUMBERS,
            PropValue::Bool(true),
        );
        a.machine_edited();
        let dropped = machs::set_post(a.libs.machines.get_mut(&id).unwrap(), "builtin:marlin");
        assert!(dropped.is_empty(), "Marlin has line numbers too");
        a.post_changed(&id);
        assert_eq!(
            a.doc
                .data()
                .machine
                .as_ref()
                .unwrap()
                .post_props
                .get(LINE_NUMBERS),
            Some(&PropValue::Bool(true))
        );
        // the TX-35's post has no line numbers: the value goes, so the export does not stop on it
        let tx = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/machines/tx35/post.toml"
        ))
        .unwrap();
        let m = a.libs.machines.get_mut(&id).unwrap();
        m.post_package = Some(patiocnc_core::model::PostPackage::new(
            "machines/x",
            [("post.toml".to_string(), tx)].into(),
        ));
        assert_eq!(machs::set_post(m, "local"), vec![LINE_NUMBERS.to_string()]);
        a.post_changed(&id);
        assert!(a.doc.data().machine.as_ref().unwrap().post_props.is_empty());
        assert!(machs::post_issues(a.libs.machines.get(&id).unwrap()).is_empty());
    }

    #[test]
    fn switching_machine_switches_the_units_shown() {
        let mut a = App::new(None);
        let mm = a.libs.machines.list[0].id.clone();
        a.libs.machines.list[0].inches = Some(false);
        let id = a.libs.machines.add(Some(&mm), true);
        a.libs.machines.get_mut(&id).unwrap().inches = Some(true);
        a.set_machine(&id);
        assert!(
            a.ui.disp_in && a.ui.imperial,
            "an inch machine shows and writes inches"
        );
        a.set_machine(&mm);
        assert!(!a.ui.disp_in && !a.ui.imperial);
    }

    #[test]
    fn the_machine_decides_the_post_its_properties_and_rack_of_the_project() {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        let id = a.doc.data().machine.as_ref().unwrap().id.clone();
        assert!(
            a.libs.machines.get(&id).is_some(),
            "the project's machine is in the list"
        );
        // the dialect picker writes the post reference, the line-number switch a property: both reach the project's copy and the G-code
        let m = a.libs.machines.get_mut(&id).unwrap();
        m.post = Some(patiocnc_core::post::Dialect::Mach.post_ref());
        machs::set_prop(m, LINE_NUMBERS, PropValue::Bool(true));
        m.tool_table = vec![patiocnc_core::model::ToolSlot {
            tool_id: a.doc.data().ops[0].p.tool.clone(),
            number: 9,
            length_offset: None,
            note: String::new(),
        }];
        a.machine_edited();
        let copy = a.doc.data().machine.clone().unwrap();
        assert_eq!(
            (
                copy.post.as_deref(),
                copy.post_props.get(LINE_NUMBERS),
                copy.tool_table.len()
            ),
            (Some("builtin:mach"), Some(&PropValue::Bool(true)), 1)
        );
        a.start_generation();
        a.finish_generation();
        let g = a.tp.state.output.as_ref().unwrap().gcode();
        assert!(
            g.contains(" T9 M6 (Tool 9:") && g.starts_with("N10 "),
            "{}",
            g.lines()
                .filter(|l| l.contains("M6"))
                .collect::<Vec<_>>()
                .join(" | ")
        );
        assert_eq!(a.doc.data().post_name(), "Mach3 / LinuxCNC");
        // the machine's own post: the project carries its files; back on a built-in, it carries none
        let m = a.libs.machines.get_mut(&id).unwrap();
        m.post = Some("local".into());
        m.post_package = Some(patiocnc_core::model::PostPackage::new(
            "machines/x",
            [(
                "post.toml".to_string(),
                patiocnc_core::post::Dialect::Grbl
                    .source()
                    .replace("name = \"GRBL\"", "name = \"Own\""),
            )]
            .into(),
        ));
        a.machine_edited();
        assert!(a
            .doc
            .data()
            .machine
            .as_ref()
            .unwrap()
            .post_package
            .is_some());
        a.start_generation();
        a.finish_generation();
        assert!(
            a.tp.state
                .output
                .as_ref()
                .unwrap()
                .gcode()
                .contains("(PatioCNC - Own)"),
            "{:?}",
            a.tp.state.gen_error
        );
        a.libs.machines.get_mut(&id).unwrap().post = Some("builtin:grbl".into());
        a.machine_edited();
        assert!(a
            .doc
            .data()
            .machine
            .as_ref()
            .unwrap()
            .post_package
            .is_none());
    }

    /// A project of a version before 0.8.0: the banner asks for its machine, nothing exports until one is chosen, and its old machine copy
    /// never joins the list.
    #[test]
    fn an_old_project_asks_for_its_machine_and_exports_once_one_is_chosen() {
        let mut a = App::new(None);
        let n = a.libs.machines.list.len();
        a.open(&format!(
            "{}/../tests/fixtures/old-project/rack_two_tools-v0.7.6.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        assert_eq!(a.banner_level_now(), crate::app::Level::Warning);
        assert!(
            a.ui.error
                .as_deref()
                .is_some_and(|e| e.contains("choose its machine again")),
            "{:?}",
            a.ui.error
        );
        assert_eq!(
            a.libs.machines.list.len(),
            n,
            "the old machine copy is not added to the list"
        );
        assert_eq!(
            a.doc
                .data()
                .machine
                .as_ref()
                .and_then(|m| m.post.as_deref()),
            Some("mach"),
            "not converted"
        );
        assert!(
            !a.doc.data().ops.is_empty() && !a.doc.data().loops.is_empty(),
            "the drawing and the operations are there"
        );
        a.start_generation();
        a.finish_generation();
        assert!(
            a.tp.state.output.is_none()
                && a.tp
                    .state
                    .gen_error
                    .as_deref()
                    .is_some_and(|e| e.contains("\"mach\"")),
            "{:?}",
            a.tp.state.gen_error
        );
        // the machine chosen in File → Machines: it exports with that machine's post
        let id = a.libs.machines.def.clone();
        a.set_machine(&id);
        assert_eq!(machs::old_machine_note(a.doc.data()), None);
        a.start_generation();
        a.finish_generation();
        assert!(
            a.tp.state
                .output
                .as_ref()
                .is_some_and(|o| o.gcode().contains("(PatioCNC - GRBL)")),
            "{:?}",
            a.tp.state.gen_error
        );
    }
}

#[cfg(test)]
mod edit_ver_tests {
    use super::*;

    /// Finding 1a: `set_machine` writes `project.data.machine` directly. It must also bump `edit_ver`, or the
    /// edit-keyed memos (`stale_ops`, `sel_info`, the layers cache) keep serving the pre-change answer.
    #[test]
    fn switching_the_machine_invalidates_the_edit_keyed_caches() {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        let other = a
            .libs
            .machines
            .list
            .iter()
            .map(|m| m.id.clone())
            .find(|id| Some(id) != a.doc.data().machine.as_ref().map(|m| &m.id))
            .expect("a second machine");
        let before = a.stale_ops();
        let ver = a.doc.edit_ver();
        a.set_machine(&other);
        assert_eq!(
            a.doc.data().machine.as_ref().map(|m| m.id.clone()),
            Some(other.clone()),
            "the project follows the machine"
        );
        assert!(
            a.doc.edit_ver() > ver,
            "the edit version moved with the data"
        );
        let _ = before;
        assert!(a.doc.dirty(), "and the project shows as changed");
    }

    /// Finding 1b: `sync_tools` replaces the project's tool list. With `gen_pending` alone the stale set kept
    /// the previous `(out_ver, edit_ver)` answer; now both move together.
    #[test]
    fn a_library_change_that_replaces_the_tools_bumps_the_edit_version() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.tools.clear();
        });
        let ver = a.doc.edit_ver();
        let n = a.sync_tools();
        assert!(
            !a.doc.data().tools.is_empty(),
            "the library's tools are on the project"
        );
        assert!(
            a.doc.edit_ver() > ver,
            "the tool list change is visible to the edit-keyed caches ({n} re-pointed)"
        );
        assert!(a.tp.state.gen_pending, "and the toolpath is marked stale");
    }
}
