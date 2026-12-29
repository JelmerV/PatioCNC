//! Opening, saving and exporting files (importing is in `app/import`).
use super::file_work::Access;
use super::*;
use crate::checkui::gate::Question;
use crate::prefs::StartDir;
use patiocnc_core::drawing_export::{self, Format};
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::toolpath::GenError;
use std::path::Path;

const PROJECT_EXTENSION: &str = "patio";
/// What File → Open offers: PatioCNC's extension, `.json`, and PutiaCNC's (compat(L-PUTIA-01)).
const PROJECT_EXTENSIONS: &[&str] = &[
    PROJECT_EXTENSION,
    "json",
    patiocnc_core::legacy::PROJECT_EXTENSIONS[0],
    patiocnc_core::legacy::PROJECT_EXTENSIONS[1],
];

impl App {
    /// Whether Save writes to `path` itself. Not when there is no file yet, and not when it is a PutiaCNC project (compat(L-PUTIA-01)),
    /// whatever its name: that file is never overwritten in the new format, so Save asks for a name, with `.patio` suggested beside it.
    fn save_in_place(&self, path: &str) -> bool {
        !path.is_empty()
            && !patiocnc_core::legacy::is_project_path(Path::new(path))
            && self.ui.putia_file.as_deref() != Some(path)
    }

    /// The file named on the command line (a double-clicked project).
    pub fn open_argument(&mut self, path: &str) {
        if !self.dispatch_import(path) {
            // what the start had to say stays
            let said = self.take_message();
            self.open(path);
            self.say_first(said);
        }
    }

    pub fn open(&mut self, path: &str) {
        self.open_over(path, None);
    }

    /// Opens `path`. `given_up`: the save of the open project the user chose not to wait for.
    fn open_over(&mut self, path: &str, given_up: Option<u64>) {
        self.ui.error = None;
        let ticket = self.ui.file_work.begin_open();
        let ver = self.doc.edit_ver();
        let path = path.to_string();
        self.file_work(Path::new(&path.clone()), Access::Read, move || {
            let t = std::time::Instant::now();
            let text = std::fs::read_to_string(&path);
            let bytes = text.as_ref().map_or(0, |s| s.len() as u64);
            let putia = (text.as_ref()).is_ok_and(|s| patiocnc_core::persistence::is_putia(s));
            let gone = (text.as_ref()).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
            let loaded = text
                .map_err(|e| ("read", e.to_string()))
                .and_then(|s| patiocnc_core::load_project_with_report(&s).map_err(|e| ("load", e)));
            let took = t.elapsed();
            Box::new(move |a: &mut App| {
                crate::usage::file(
                    patiocnc_core::usage::FileKind::Open,
                    project_format(&path),
                    bytes,
                    took,
                    loaded.as_ref().err().map(|e| e.0),
                );
                if !a.ui.file_work.is_last_open(ticket) {
                    return;
                }
                if loaded.is_ok() {
                    // the user is asked about the open project's changes, or asked for something else since: that is about this project
                    if a.ui.pending.is_some() || a.ui.after_save.is_some() {
                        return;
                    }
                    // it is being saved, or given a name: it stays until that is done
                    let save = a.ui.file_work.save_ticket();
                    if a.save_as_is_open() || save.is_some() && save != given_up {
                        a.ui.after_save = Some(Action::Open(path));
                        return;
                    }
                }
                // the project was edited while the file was read: ask about those changes first
                if loaded.is_ok() && a.doc.edit_ver() != ver {
                    a.request(Action::Open(path));
                    return;
                }
                if gone {
                    a.ui.prefs.recent.retain(|r| *r != path);
                }
                if loaded.is_ok() {
                    a.ui.putia_file = putia.then(|| path.clone());
                }
                a.apply_opened(&path, loaded.map_err(|e| e.1), putia);
            })
        });
    }

    fn apply_opened(
        &mut self,
        path: &str,
        loaded: Result<
            (
                patiocnc_core::ProjectFile,
                Vec<patiocnc_core::persistence::Note>,
            ),
            String,
        >,
        putia: bool,
    ) {
        match loaded {
            Ok((p, notes)) => {
                self.ui.file_work.forget_project();
                self.doc.replace(p, path.to_string());
                self.complete_welcome();
                // what the start had to say stays
                let said = self.take_message();
                self.reset_after_load();
                self.say_first(said);
                self.say_load_notes(notes);
                if putia {
                    self.say_too(Level::Info, tr("This project was saved by PutiaCNC. It is open as a PatioCNC project; Save writes it as a new .patio file and leaves this file as it is."));
                }
                crate::prefs::push_recent(&mut self.ui.prefs.recent, path);
                self.restore_workspace(path);
                self.doc.capture_saved_data();
            }
            Err(e) => {
                self.say_too(
                    Level::Error,
                    &tr_f("Could not open {path}: {e}", &[("path", &path), ("e", &e)]),
                );
            }
        }
    }

    pub fn file_name(&self) -> String {
        Path::new(self.doc.path())
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("Untitled").into())
    }

    /// Base name for files created from the current project.
    pub fn file_stem(&self, fallback: &str) -> String {
        Path::new(self.doc.path())
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| fallback.into())
    }

    /// Run an action, asking first if there are unsaved changes.
    pub fn request(&mut self, a: Action) {
        // opening, starting anew or quitting closes the group editor first, keeping its changes
        // a file that is still being written comes first
        let quit = matches!(a, Action::Quit);
        if quit && self.quit_waits() {
            return;
        }
        // edits the project refuses stay open: only the answer Discard gives them up
        let closed = self.close_part_editor();
        if !closed && self.tabs_awaited() {
            self.leave_when_closed(Box::new(move |x| x.request(a)));
            return;
        }
        let busy = self.ui.file_work.saving() || self.save_as_is_open();
        if !quit && busy && self.ui.after_save.is_none() {
            // it goes on when the project is saved, or has its name; asked a second time, it does not wait for that
            self.ui.after_save = Some(a);
        } else if !closed || self.doc.dirty() {
            self.ui.pending = Some(a);
        } else {
            self.perform(a);
        }
    }

    /// Says what loading changed in an older file (core's load report), each as a warning.
    fn say_load_notes(&mut self, notes: Vec<patiocnc_core::persistence::Note>) {
        for note in notes {
            self.say_too(Level::Warning, &note.to_string());
        }
    }

    /// Takes what the message bar says out of it.
    fn take_message(&mut self) -> Option<(Level, String)> {
        let level = self.ui.banner_level_now();
        self.ui.error.take().map(|msg| (level, msg))
    }

    /// Puts what was said earlier before what the message bar says now.
    fn say_first(&mut self, said: Option<(Level, String)>) {
        let Some((level, msg)) = said else { return };
        let now = self.take_message();
        self.say(level, msg);
        if let Some((level, msg)) = now {
            self.say_too(level, &msg);
        }
    }

    /// Says `msg` after what the message bar says now, which stays; the bar has the more serious of the two levels.
    pub(crate) fn say_too(&mut self, level: Level, msg: &str) {
        let Some(prev) = self.ui.error.clone() else {
            return self.say(level, msg.to_owned());
        };
        let level = match (self.ui.banner_level_now(), level) {
            (Level::Error, _) | (_, Level::Error) => Level::Error,
            (Level::Warning, _) | (_, Level::Warning) => Level::Warning,
            _ => Level::Info,
        };
        self.say(level, format!("{prev} {msg}"));
    }

    /// The question for this project's file name is on screen.
    pub(crate) fn save_as_is_open(&self) -> bool {
        let (dlg, now) = (self.ui.dlg.as_ref(), self.ui.file_work.project());
        dlg.is_some_and(|d| d.kind == DlgKind::SaveAs && d.project == now)
    }

    /// The same, and what waits for a save waits for that name.
    fn name_awaited(&self) -> bool {
        self.save_as_is_open() && self.ui.dlg.as_ref().is_some_and(|d| !d.spare)
    }

    pub fn perform(&mut self, a: Action) {
        // edits of an open group the project refuses go with the project, once another one takes its place
        self.ui.pending = None;
        self.ui.after_save = None;
        let given_up = self.ui.file_work.save_ticket();
        // (a project to open takes this one's place once it is read)
        if !matches!(a, Action::Open(_)) {
            self.ui.file_work.forget_project();
        }
        // the project being left keeps its window arrangement for next time
        self.remember_workspace(true);
        match a {
            Action::New => self.new_project(),
            Action::Open(p) => self.open_over(&p, given_up),
            Action::Sample(k) => self.load_sample(k),
            Action::Recover(path) => match self.ui.recovery.restore(&path) {
                Ok((project, notes)) => {
                    let recovery = std::mem::take(&mut self.ui.recovery);
                    self.doc.replace(project, String::new());
                    self.reset_after_load();
                    self.canvas.mode = Mode::Select;
                    self.doc.mark_dirty();
                    self.ui.recovery = recovery;
                    self.say_load_notes(notes);
                }
                Err(error) => self.say(Level::Error, error),
            },
            Action::Quit => {
                self.ui.recovery.clear();
                self.ui.quit_ok = true;
                self.ui.want_quit = true;
            }
        }
    }

    /// Run a blocking file dialog on a worker thread; `poll_dialog` picks up the answer.
    pub fn spawn_dialog(
        &mut self,
        kind: DlgKind,
        f: impl FnOnce() -> Option<std::path::PathBuf> + Send + 'static,
    ) {
        self.spawn_file_job(kind, move || Ok(f()));
    }

    fn spawn_file_job(
        &mut self,
        kind: DlgKind,
        f: impl FnOnce() -> Result<Option<std::path::PathBuf>, String> + Send + 'static,
    ) {
        if self.ui.dlg.is_some() {
            if kind == DlgKind::SaveAs {
                let asks = self.ui.dlg.as_ref().is_some_and(|d| d.kind == kind);
                self.say(Level::Warning, if asks {
                    tr("The project is not saved yet: the dialog that asks for its file name is open already. Answer that one.")
                } else {
                    tr("The project was not saved: another file dialog is open. Close that one and save again.")
                }.into());
            }
            return;
        }
        // a test gets no window of the desktop
        #[cfg(test)]
        let f = move || {
            drop(f);
            Ok(None)
        };
        let job = crate::jobs::Job::spawn(&self.ctx, "file-dialog", f);
        let project = self.ui.file_work.project();
        self.ui.dlg = Some(Dlg {
            kind,
            job,
            project,
            spare: false,
        });
    }

    /// Called every frame: finish a dialog that has been answered. The worker wakes the window when it closes.
    pub fn poll_dialog(&mut self) {
        let Some(d) = &self.ui.dlg else { return };
        let kind = d.kind;
        // a file name asked for a project that is gone is not the next one's
        let left = kind == DlgKind::SaveAs && !self.save_as_is_open();
        let spare = d.spare;
        match d.job.poll() {
            crate::jobs::Poll::Ready(res) => {
                self.ui.dlg = None;
                match res {
                    Ok(Some(p)) if left => self.say(
                        Level::Warning,
                        tr_f(
                            "{path} was not saved: another project is open now.",
                            &[("path", &p.display())],
                        ),
                    ),
                    Ok(Some(p)) => self.finish_dialog(kind, p),
                    Ok(None) => {
                        self.ui.after_save.take_if(|_| !spare);
                        if kind == DlgKind::ExportGcode {
                            self.tp.export.export_snap = None;
                        }
                    }
                    Err(e) if kind == DlgKind::SaveAs => {
                        self.ui.after_save.take_if(|_| !spare);
                        self.say(Level::Error, tr_f("Save failed: {e}", &[("e", &e)]));
                    }
                    Err(e) if kind == DlgKind::SetupSheet => {
                        self.say(
                            Level::Error,
                            tr_f("Could not save the setup sheet: {e}", &[("e", &e)]),
                        );
                    }
                    Err(e) => self.say(Level::Error, tr_f("Export failed: {e}", &[("e", &e)])),
                }
            }
            crate::jobs::Poll::Running => {}
            crate::jobs::Poll::Lost => {
                self.ui.dlg = None;
                self.ui.after_save = None;
                self.tp.export.export_snap = None;
                if kind == DlgKind::ExportDrawing {
                    self.say(
                        Level::Error,
                        tr_f(
                            "Export failed: {e}",
                            &[("e", &tr("the export stopped without an answer."))],
                        ),
                    );
                } else if kind == DlgKind::SetupSheet {
                    self.say(
                        Level::Error,
                        tr_f(
                            "Could not save the setup sheet: {e}",
                            &[("e", &tr("the export stopped without an answer."))],
                        ),
                    );
                }
            }
        }
    }

    pub(crate) fn finish_dialog(&mut self, kind: DlgKind, p: std::path::PathBuf) {
        // a folder chosen in Preferences is the folder itself (the others remember the folder a file is in)
        let chosen = Some(p.display().to_string());
        match kind {
            DlgKind::DirProject => {
                self.ui.prefs.dir_project = chosen;
                return;
            }
            DlgKind::DirImport => {
                self.ui.prefs.dir_svg = chosen;
                return;
            }
            DlgKind::DirGcode => {
                self.ui.prefs.dir_gcode = chosen;
                return;
            }
            _ => {}
        }
        if kind != DlgKind::SetupSheet {
            self.remember_dir(kind, &p);
        }
        match kind {
            DlgKind::DirProject | DlgKind::DirImport | DlgKind::DirGcode => {}
            DlgKind::Open => self.request(Action::Open(p.display().to_string())),
            DlgKind::SaveAs => {
                // answered with a group opened since: what comes after the save waits with it
                if !self.close_part_editor() {
                    self.when_closed(Box::new(move |x| x.finish_dialog(kind, p)));
                    return;
                }
                let path = project_save_path(p).display().to_string();
                self.write_project(&path);
            }
            DlgKind::Import => self.import_file(&p.display().to_string()),
            DlgKind::Model => self.import_model(&p.display().to_string()),
            DlgKind::Bitmap => self.import_bitmap(&p.display().to_string()),
            DlgKind::ExportDrawing => {
                let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                self.ui.note = Some(tr_f("Exported \"{name}\".", &[("name", &name)]));
            }
            DlgKind::ExportGcode => {
                // the program as it was when *Export…* was pressed: any other was not asked about
                let Some(snap) = self.tp.export.export_snap.take() else {
                    self.say(
                        crate::app::Level::Error,
                        tr_f(
                            "Export failed: {e}",
                            &[(
                                "e",
                                &self
                                    .export_blocked()
                                    .unwrap_or_else(|| tr("there is no G-code.").into()),
                            )],
                        ),
                    );
                    return;
                };
                let path = snap.parts[0].output.file_path(&p);
                self.start_export_job(snap, path);
            }
            DlgKind::SetupSheet => {
                let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                self.say(Level::Info, tr_f("Saved {file} and opened it in your browser: print it, or save it as PDF from there.", &[("file", &name)]));
            }
            DlgKind::LibExport => self.finish_lib_export(p),
            DlgKind::LibImport => self.finish_lib_import(p),
            DlgKind::MachExport => self.finish_mach_export(p),
            DlgKind::MachImport => self.finish_mach_import(p),
            DlgKind::SetupExport => self.finish_setup_export(p),
            DlgKind::SetupImport => self.read_setup_import(p),
            DlgKind::UsageBundle => self.ui.usage.save_bundle(&self.ctx, p),
        }
    }

    pub fn open_dialog(&mut self) {
        let dir = StartDir::default().or(&self.ui.prefs.dir_project);
        self.spawn_dialog(DlgKind::Open, move || {
            let mut dlg = rfd::FileDialog::new()
                .add_filter(tr("PatioCNC project"), PROJECT_EXTENSIONS)
                .add_filter(tr("All files"), &["*"]);
            if let Some(d) = dir.find() {
                dlg = dlg.set_directory(d);
            }
            dlg.pick_file()
        });
    }

    pub fn save_as_dialog(&mut self) {
        if !self.close_part_editor() {
            self.when_closed(Box::new(App::save_as_dialog));
            return;
        }
        let name = self.file_stem("project");
        let dir = if self.doc.path().is_empty() {
            StartDir::default().or(&self.ui.prefs.dir_project)
        } else {
            StartDir::default().or_folder_of(self.doc.path())
        };
        self.spawn_file_job(DlgKind::SaveAs, move || {
            let mut dlg = rfd::FileDialog::new()
                .add_filter(tr("PatioCNC project"), &[PROJECT_EXTENSION])
                .set_file_name(format!("{name}.{PROJECT_EXTENSION}"));
            if let Some(d) = dir.find() {
                dlg = dlg.set_directory(d);
            }
            dlg.save_file().map(confirmed_save_path).transpose()
        });
    }

    /// The project's file: during a slow *Save as* it already belongs to the new one.
    fn save_path(&self) -> &str {
        self.ui.file_work.saving_to().unwrap_or(self.doc.path())
    }

    /// Save to the current path, asking for one if the project has none yet.
    pub fn save(&mut self) {
        // the file holds the whole project: an open group editor is closed (and its changes kept) first
        if !self.close_part_editor() {
            self.when_closed(Box::new(App::save));
            return;
        }
        let path = self.save_path();
        if !self.save_in_place(path) {
            self.save_as_dialog();
        } else {
            let path = path.to_owned();
            self.write_project(&path);
        }
    }

    /// Saves and then goes on with `action`, also when the save waits for the tabs outside an open group. When no save begins (another
    /// file dialog is open, a group stays open) or it fails, a later one does not go on with it. A project that has a file does not wait
    /// for a *Save as* dialog that happens to be open.
    pub(crate) fn save_then(&mut self, action: Action) {
        self.ui.after_save = Some(action);
        if self.save_as_is_open() && self.save_in_place(self.save_path()) {
            self.ui.dlg.iter_mut().for_each(|d| d.spare = true);
        }
        self.save();
        let begun = |x: &mut App| {
            if !x.ui.file_work.saving() && !x.name_awaited() {
                x.ui.after_save = None;
            }
        };
        if self.tabs_awaited() {
            self.when_closed(Box::new(begun));
        } else {
            begun(self);
        }
    }

    /// What an exported drawing is made from. The whole drawing closes an open group editor (and keeps its changes) first, as Save
    /// does, and is nothing when the editor stays open; a selection is of the drawing on screen, so in the editor it is the selected shapes
    /// of the Part.
    pub(super) fn drawing_to_export(
        &mut self,
        selection_only: bool,
    ) -> Option<(
        std::sync::Arc<ProjectData>,
        Option<patiocnc_core::selection::Selection>,
    )> {
        if !selection_only && !self.close_part_editor() {
            return None;
        }
        let selection = selection_only.then(|| self.doc.selection().clone());
        Some((self.doc.edit_snapshot(), selection))
    }

    pub fn export_drawing_dialog(&mut self, format: Format, selection_only: bool) {
        if self.ui.dlg.is_some() {
            return;
        }
        let Some((project, selection)) = self.drawing_to_export(selection_only) else {
            self.when_closed(Box::new(move |x| {
                x.export_drawing_dialog(format, selection_only)
            }));
            return;
        };
        let ext = format.extension();
        let filter = match format {
            Format::Svg => tr("SVG drawing"),
            Format::Dxf => tr("DXF drawing"),
        };
        let name = self.file_stem("drawing");
        let suffix = if selection_only { tr("selection") } else { "" };
        let filename = if suffix.is_empty() {
            format!("{name}.{ext}")
        } else {
            format!("{name} - {suffix}.{ext}")
        };
        let dir = StartDir::default()
            .or(&self.ui.prefs.dir_svg)
            .or_folder_of(self.doc.path())
            .or(&self.ui.prefs.dir_project);
        self.spawn_file_job(DlgKind::ExportDrawing, move || {
            let mut dialog = rfd::FileDialog::new()
                .add_filter(filter, &[ext])
                .set_file_name(filename);
            if let Some(dir) = dir.find() {
                dialog = dialog.set_directory(dir);
            }
            let Some(mut path) = dialog.save_file() else {
                return Ok(None);
            };
            if path.extension().is_none() {
                path.set_extension(ext);
                if path.try_exists().map_err(|e| e.to_string())? {
                    return Err(tr_f(
                        "Choose {path} in the save dialog to confirm replacing it.",
                        &[("path", &path.display())],
                    ));
                }
            } else if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(ext))
            {
                return Err(tr_f("Use a .{ext} file extension.", &[("ext", &ext)]));
            }
            let data = drawing_export::encode(&project, selection.as_ref(), format)
                .ok_or_else(|| tr("There are no contours to export.").to_string())?;
            patiocnc_core::persist::write_atomic(&path, data.as_bytes()).map_err(|e| {
                tr_f(
                    "Could not write {path}: {e}",
                    &[("path", &path.display()), ("e", &e)],
                )
            })?;
            Ok(Some(path))
        });
    }

    /// The G-code files an export writes: with one sheet `path`, with several one per sheet next to it ("name-sheet-2-plug.nc").
    #[cfg(test)]
    pub fn gcode_files(&self, path: &std::path::Path) -> Vec<(std::path::PathBuf, String)> {
        let st = &self.tp.state;
        let Some(d) = &st.out_from else {
            return vec![];
        };
        let parts: Vec<SheetPart> = st.first.iter().chain(&st.others).cloned().collect();
        (Self::sheet_files(d, &parts, path).into_iter())
            .map(|(p, out)| (p, out.program_text()))
            .collect()
    }

    /// Export G-code: with two or more operations that can stand alone the export window asks how to split the program first.
    /// The path of a split file: the chosen name with the file's ending before the extension.
    pub fn split_path(path: &std::path::Path, suffix: &str) -> std::path::PathBuf {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = match path.extension() {
            Some(e) => format!("{stem}{suffix}.{}", e.to_string_lossy()),
            None => format!("{stem}{suffix}"),
        };
        path.with_file_name(name)
    }

    pub fn capture_export_snapshot(&self) -> Option<ExportSnapshot> {
        let mut snap = self.capture_output_snapshot()?;
        let (ticks, d) = (&self.ui.export_ticks, self.doc.data());
        let skipped = snap.parts.extract_if(.., |p| ticks.skips(d, p.id));
        snap.left_out = skipped
            .map(|p| patiocnc_core::sheets::numbered(&snap.data, p.index))
            .collect();
        if snap.parts.is_empty() {
            return None;
        }
        if self.ui.export_split != patiocnc_core::split::Split::One && self.can_split() {
            snap.split = self.ui.export_split;
        }
        Some(snap)
    }

    /// Why nothing can be exported although generation has finished: generation was refused (its message), a linked feature
    /// became outdated after the toolpath was made, or the relief an operation carves was built from shapes that changed
    /// since (the export window may stay open while the drawing is edited).
    pub fn export_blocked(&self) -> Option<String> {
        patiocnc_core::shapes::linked::check_cutting(self.doc.data())
            .err()
            .or_else(|| {
                patiocnc_core::why::relief_out_of_date(self.doc.data()).map(|why| tr(why).into())
            })
            .or_else(|| self.tp.state.gen_error.as_ref().map(|e| e.text.clone()))
    }

    /// Freezes the current toolpaths and project snapshot before the save dialog opens.
    fn capture_output_snapshot(&self) -> Option<ExportSnapshot> {
        patiocnc_core::shapes::linked::check_cutting(self.doc.data()).ok()?;
        if patiocnc_core::why::relief_out_of_date(self.doc.data()).is_some() {
            return None;
        }
        let first = self.tp.state.first.clone()?;
        let parts = std::iter::once(first).chain(self.tp.state.others.iter().cloned());
        let data = self
            .tp
            .state
            .out_from
            .as_ref()
            .map(std::sync::Arc::clone)
            .unwrap_or_else(|| std::sync::Arc::new(self.doc.data().clone()));
        let units = if self.ui.imperial {
            Units::Imperial
        } else {
            Units::Metric
        };
        Some(ExportSnapshot {
            parts: parts.collect(),
            left_out: vec![],
            data,
            units,
            split: patiocnc_core::split::Split::One,
            name: self.file_name(),
        })
    }

    /// The files of `parts`, the programs of sheets of `d`.
    fn sheet_files(
        d: &patiocnc_core::ProjectData,
        parts: &[SheetPart],
        path: &std::path::Path,
    ) -> Vec<(std::path::PathBuf, std::sync::Arc<Output>)> {
        (parts.iter())
            .map(|p| {
                let suffix = patiocnc_core::sheets::file_suffix(d, p.index);
                (
                    Self::split_path(path, &suffix),
                    std::sync::Arc::clone(&p.output),
                )
            })
            .collect()
    }

    /// Makes and writes the files on a worker thread. A split export makes each file's toolpath again, from the cache the toolpath
    /// on screen was made with (so the operations already worked out are not worked out again); the progress card shows how far
    /// it has got and its Cancel stops it before anything is written. Each file is streamed to disk through a buffer.
    fn start_export_job(&mut self, snap: ExportSnapshot, path: std::path::PathBuf) {
        self.cancel_export();
        let cancel = patiocnc_core::toolpath::Cancel::new();
        let worker_cancel = cancel.clone();
        let progress = std::sync::Arc::new(crate::app::toolpaths::ExportProgress::default());
        let worker_progress = std::sync::Arc::clone(&progress);
        let cache = self.tp.state.gen_cache.clone();
        let ctx = self.ctx.clone();
        self.tp.export.export_job = Some(crate::jobs::Job::spawn(&self.ctx, "export", move || {
            Self::run_export(
                &snap,
                &path,
                &cache,
                &worker_cancel,
                &worker_progress,
                &|| ctx.request_repaint(),
            )
        }));
        self.tp.export.export_cancel = Some(cancel);
        self.tp.export.export_progress = progress;
    }

    /// The export's work, on the worker thread: make the files (a split makes each one's toolpath, from `cache`), then write them.
    /// `wake` repaints the window each time `progress` moves. A set `cancel` stops it before anything is written.
    pub(crate) fn run_export(
        snap: &ExportSnapshot,
        path: &std::path::Path,
        cache: &patiocnc_core::toolpath::Cache,
        cancel: &patiocnc_core::toolpath::Cancel,
        progress: &crate::app::toolpaths::ExportProgress,
        wake: &dyn Fn(),
    ) -> Result<ExportDone, GenError> {
        let split = snap.split != patiocnc_core::split::Split::One;
        // what only the files of a split warn of is said once they are written
        let mut warnings = vec![];
        let out: Vec<(std::path::PathBuf, std::sync::Arc<Output>)> = if split {
            let only: Vec<usize> = snap.parts.iter().map(|p| p.index).collect();
            let files = patiocnc_core::split::generate_files_with(
                &snap.data,
                snap.units,
                snap.split,
                Some(&only),
                cache,
                cancel,
                &mut |done, total| {
                    progress.update(done, total);
                    wake();
                },
            )?;
            // Splitting can reverse a path and adds returns to zero that the
            // combined preview never made. Check every file before writing any.
            // Each one is held to its own sheet: that is where its stock and clamps are.
            let of: std::collections::BTreeMap<usize, (&SheetPart, Vec<_>)> = (snap.parts.iter())
                .map(|p| {
                    let whole = patiocnc_core::checks::obstructions(&p.data, &p.output);
                    (p.index, (p, whole))
                })
                .collect();
            let mut checked = Vec::with_capacity(files.len());
            let mut known: Vec<&[patiocnc_core::toolpath::Note]> = Vec::with_capacity(files.len());
            for file in files {
                if cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                let destination = Self::split_path(path, &file.suffix);
                // every sheet that is exported has its program in the snapshot
                let Some((part, whole)) = of.get(&file.sheet) else {
                    return Err(super::generate::generator_lost().into());
                };
                if let Some(reason) =
                    patiocnc_core::checks::split_obstruction(&part.data, whole, &file.out)
                {
                    return Err(format!("{}: {reason}", destination.display()).into());
                }
                known.push(&part.output.notes);
                checked.push((destination, std::sync::Arc::new(file.out)));
            }
            let named: Vec<_> = (checked.iter().zip(known))
                .map(
                    |((p, o), known): (&(std::path::PathBuf, std::sync::Arc<Output>), _)| {
                        let name = p.file_name().unwrap_or_default();
                        (name.to_string_lossy().into_owned(), &**o, known)
                    },
                )
                .collect();
            warnings = patiocnc_core::checks::job::of_files(&named);
            checked
        } else {
            Self::sheet_files(&snap.data, &snap.parts, path)
        };
        if !progress.begin_writing(cancel, out.len()) {
            return Err(GenError::Cancelled);
        }
        // all files or none: never half a set, or new files beside old ones
        let t = std::time::Instant::now();
        patiocnc_core::persist::set::write_all(&out, |i, o, file| {
            progress.update(i, out.len());
            wake();
            o.write_to(file)
        })
        .map_err(|e| e.note())?;
        let bytes = out
            .iter()
            .map(|(p, _)| std::fs::metadata(p).map_or(0, |m| m.len()))
            .sum();
        let names: Vec<String> = out
            .iter()
            .filter_map(|(p, _)| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        Ok(ExportDone {
            names,
            left_out: snap.left_out.clone(),
            split,
            warnings,
            bytes,
            write: t.elapsed(),
        })
    }

    /// The Cancel button of the export's progress card: the worker stops before it writes anything.
    pub fn cancel_export(&mut self) {
        if let Some(cancel) = &self.tp.export.export_cancel {
            self.tp.export.export_progress.cancel(cancel);
        }
    }

    /// Picks up a finished background export job and surfaces errors or multi-file notes.
    pub fn poll_export(&mut self) -> bool {
        let Some(job) = &self.tp.export.export_job else {
            return false;
        };
        let res = match job.poll() {
            crate::jobs::Poll::Ready(r) => r,
            crate::jobs::Poll::Running => return true,
            crate::jobs::Poll::Lost => Err(tr("the export stopped without an answer.")
                .to_string()
                .into()),
        };
        self.tp.export.export_job = None;
        self.tp.export.export_cancel = None;
        if let Ok(done) = &res {
            // the time to write the files (making them is the export job's own time)
            crate::usage::file(
                patiocnc_core::usage::FileKind::Export,
                "gcode",
                done.bytes,
                done.write,
                None,
            );
            crate::usage::post(self.doc.data().machine_or_default().post.as_deref());
        } else if let Err(GenError::Failed(_)) = &res {
            // making or writing the program failed (a cancel is not a failure): no size, no time worth keeping
            crate::usage::file(
                patiocnc_core::usage::FileKind::Export,
                "gcode",
                0,
                std::time::Duration::ZERO,
                Some("export"),
            );
        }
        match res {
            Err(GenError::Cancelled) => self.say(
                Level::Info,
                tr("Export cancelled: no files were written.").into(),
            ),
            Err(GenError::Failed(e)) => self.say(
                crate::app::Level::Error,
                tr_f("Export failed: {e}", &[("e", &e)]),
            ),
            Ok(done) if done.split => {
                self.ui.error = None;
                let names = done.names.join(", ");
                let mut said = match done.names.len() {
                    1 => tr_f("Saved {names}.", &[("names", &names)]),
                    n => tr_f("Saved {n} files: {names}. Each file is complete: check the note at its top before you start it.", &[("n", &n), ("names", &names)]),
                };
                let level = match done.warnings.is_empty() {
                    true => Level::Info,
                    false => Level::Warning,
                };
                for more in left_out(&done).iter().chain(&done.warnings) {
                    said = format!("{said} {more}");
                }
                self.say(level, said);
            }
            Ok(done) if done.names.len() > 1 || !done.left_out.is_empty() => {
                self.ui.error = None;
                let names = done.names.join(", ");
                let mut said = match done.names.len() {
                    1 => tr_f("Saved {names}.", &[("names", &names)]),
                    n => tr_f(
                        "Saved {n} files: {names}. Each sheet has its own work zero.",
                        &[("n", &n), ("names", &names)],
                    ),
                };
                if let Some(more) = left_out(&done) {
                    said = format!("{said} {more}");
                }
                self.say(Level::Info, said);
            }
            Ok(_) => self.ui.error = None,
        }
        false
    }

    pub fn export_gcode_dialog(&mut self) {
        // the program is the whole project's: an open group editor is closed (and its changes kept) first, as Save does
        if !self.close_part_editor() {
            self.when_closed(Box::new(App::export_gcode_dialog));
            return;
        }
        if let Some(why) = patiocnc_core::why::relief_out_of_date(self.doc.data()) {
            self.say(crate::app::Level::Warning, tr(why).into());
            return;
        }
        if self.tp.state.output.is_none() && (self.doc.data().ops.is_empty() || !self.gen_stale()) {
            self.say(crate::app::Level::Warning, no_program().into());
            return;
        }
        if self.export_question() == Question::Ask {
            self.ui.win.export_warn = true;
            return;
        }
        if !self.ui.win.export {
            self.ui.export_ticks = Default::default();
        }
        self.ui.win.export = true;
        if !self.can_split() {
            self.ui.export_split = patiocnc_core::split::Split::One;
        }
    }

    /// *Export…* in the export window: the program on hand is written once a file is chosen, and never without the question when one
    /// is due.
    pub fn export_from_window(&mut self) {
        // ticks that went with a change of the sheets are shown before anything is written
        if self.ui.export_ticks.renew(self.doc.data()) {
            return;
        }
        match self.export_question() {
            Question::Wait(_) => {}
            Question::Ask => self.ui.win.export_warn = true,
            Question::Clear => match self.capture_export_snapshot() {
                None => {
                    let none = (self.none_ticked()).then(|| tr(NONE_TICKED).to_owned());
                    let why = none.or_else(|| self.export_blocked());
                    self.say(Level::Warning, why.unwrap_or_else(|| no_program().into()));
                }
                _ if self.ui.dlg.is_some() => self.say(
                    Level::Warning,
                    tr("The G-code was not exported: another file dialog is open. Close that one and export again.").into(),
                ),
                _ => self.choose_export_file(),
            },
        }
    }

    /// Whether no sheet that is cut is ticked in the export window.
    pub fn none_ticked(&self) -> bool {
        let st = &self.tp.state;
        let mut parts = st.first.iter().chain(&st.others);
        let (ticks, d) = (&self.ui.export_ticks, self.doc.data());
        st.first.is_some() && parts.all(|p| ticks.skips(d, p.id))
    }

    /// The question was answered with "Export anyway": to the export window, or on to the file where that window asked.
    pub fn go_on_exporting(&mut self) {
        if self.ui.win.export {
            self.export_from_window();
        } else {
            self.export_gcode_dialog();
        }
    }

    /// File → Setup sheet…: asks where to save the page, then writes it and opens it in the browser to print or save as PDF.
    pub fn setup_sheet_dialog(&mut self) {
        if self.ui.dlg.is_some() {
            return;
        }
        // the sheet is of the whole project: an open group editor is closed (and its changes kept) first
        if !self.close_part_editor() {
            self.when_closed(Box::new(App::setup_sheet_dialog));
            return;
        }
        // If Design is waiting for idle time, start the toolpath now.
        if self.gen_deferred() {
            self.start_generation();
        }
        if self.gen_stale() {
            self.say(
                crate::app::Level::Warning,
                tr("The toolpath is still being worked out").into(),
            );
            return;
        }
        let Some(snap) = self.capture_output_snapshot() else {
            let why = self
                .export_blocked()
                .unwrap_or_else(|| tr("There is no toolpath yet: add an operation first.").into());
            self.say(crate::app::Level::Warning, why);
            return;
        };
        let name = self.file_stem("job");
        let filename = format!("{name} setup sheet.html");
        let dir = self.gcode_dir();
        self.spawn_file_job(DlgKind::SetupSheet, move || {
            let mut dlg = rfd::FileDialog::new()
                .add_filter(tr("Web page"), &["html"])
                .set_file_name(filename);
            if let Some(d) = dir.find() {
                dlg = dlg.set_directory(d);
            }
            let Some(mut p) = dlg.save_file() else {
                return Ok(None);
            };
            if p.extension().is_none() {
                p.set_extension("html");
            }
            let sheets = patiocnc_core::sheets::all(&snap.data);
            let parts: Vec<patiocnc_core::sheets::SheetOutput> = (snap.parts.iter())
                .filter_map(|p| {
                    Some(patiocnc_core::sheets::SheetOutput {
                        index: p.index,
                        id: sheets.get(p.index)?.id,
                        data: std::sync::Arc::clone(&p.data),
                        out: (*p.output).clone(),
                    })
                })
                .collect();
            let info = patiocnc_core::setupsheet::SheetInfo {
                version: env!("CARGO_PKG_VERSION").into(),
            };
            let page =
                patiocnc_core::setupsheet::html(&snap.data, &parts, snap.units, &info, &snap.name);
            patiocnc_core::persist::write_atomic(&p, page.as_bytes()).map_err(|e| e.to_string())?;
            let _ = open::that_detached(&p);
            Ok(Some(p))
        });
    }

    pub fn setup_sheet_pending(&self) -> bool {
        self.ui
            .dlg
            .as_ref()
            .is_some_and(|dlg| dlg.kind == DlgKind::SetupSheet)
    }

    pub fn can_split(&self) -> bool {
        patiocnc_core::split::can_split(self.doc.data())
    }

    /// Where the dialogs of the G-code and the setup sheet open: the folder last exported to, else the project's own, else the one
    /// projects were last opened from.
    fn gcode_dir(&self) -> StartDir {
        StartDir::default()
            .or(&self.ui.prefs.dir_gcode)
            .or_folder_of(self.doc.path())
            .or(&self.ui.prefs.dir_project)
    }

    /// The file dialog of an export; the program is written when a name is chosen.
    pub fn choose_export_file(&mut self) {
        // Reserve the dialog before replacing its snapshot. The directory lookup alone
        // can take long enough for a second export request to arrive.
        if self.ui.dlg.is_some() || self.tp.export.export_job.is_some() {
            return;
        }
        let Some(snap) = self.capture_export_snapshot() else {
            return;
        };
        let ext = snap.parts[0].output.extension.clone();
        self.tp.export.export_snap = Some(snap);
        self.ui.win.export = false;
        let name = self.file_stem("output");
        let dir = self.gcode_dir();
        self.spawn_dialog(DlgKind::ExportGcode, move || {
            let mut exts = vec![ext.as_str(), "nc", "gcode", "tap", "gc"];
            exts.dedup();
            let mut dlg = rfd::FileDialog::new()
                .add_filter("G-code", &exts)
                .set_file_name(format!("{name}.{ext}"));
            if let Some(d) = dir.find() {
                dlg = dlg.set_directory(d);
            }
            dlg.save_file()
        });
    }

    /// Saves the project to `path` on a worker, then goes on with `after_save`. Whether it is saved already (`FileWork::inline`).
    pub(crate) fn write_project(&mut self, path: &str) -> bool {
        // the file dialog can be answered with a Part opened since
        if !self.close_part_editor() {
            let path = path.to_owned();
            self.when_closed(Box::new(move |x| {
                let _ = x.write_project(&path);
            }));
            return false;
        }
        // a value still being typed or dragged is written too: it becomes its undo step first
        self.doc.end_continuous();
        let ticket = self.ui.file_work.begin_save(path);
        let ver = self.doc.edit_ver();
        let file = self.doc.file().clone();
        let path = path.to_string();
        let landed = self.ui.file_work.landed();
        self.file_work(Path::new(&path.clone()), Access::Write, move || {
            // the name follows the file name, and the file carries only the tools its operations reference (core's save adapter)
            let t = std::time::Instant::now();
            let saved = landed.save(ticket, Path::new(&path), &file);
            // a failed save may leave the old file: its size is not this save's
            let bytes = if saved.is_ok() {
                std::fs::metadata(&path).map_or(0, |m| m.len())
            } else {
                0
            };
            let took = t.elapsed();
            Box::new(move |a: &mut App| {
                crate::usage::file(
                    patiocnc_core::usage::FileKind::Save,
                    project_format(&path),
                    bytes,
                    took,
                    saved.is_err().then_some("write"),
                );
                // Every failed destination matters, even after another Save As or a project switch: only a newer save on its way to
                // the same file speaks for this one. Only the current ticket owns the document's saved state and deferred action.
                let current = a.ui.file_work.end_save(ticket);
                if let Err(e) = saved {
                    if a.ui.file_work.saves_again(&path) {
                        return;
                    }
                    if current {
                        a.ui.after_save = None;
                    }
                    a.say(
                        Level::Error,
                        tr_f("Could not write {path}: {e}", &[("path", &path), ("e", &e)]),
                    );
                } else if current {
                    a.apply_saved(&path, file.data, ver);
                }
            })
        });
        !self.ui.file_work.saving() && !self.doc.dirty()
    }

    /// The project as it was at edit version `ver` (`data`) was written to `path`.
    fn apply_saved(&mut self, path: &str, data: ProjectData, ver: u64) {
        // with a name being asked for, what waits goes on after the save under that name
        let naming = self.name_awaited();
        let after = self.ui.after_save.take_if(|_| !naming);
        // it was saved over by name: it is a PatioCNC project now
        self.ui.putia_file.take_if(|p| p == path);
        let all = match &mut self.canvas.part_edit {
            Some(part) => part.mark_written(&mut self.doc, path, data, ver),
            None => self.doc.mark_written(path, data, ver),
        };
        if all {
            self.ui.recovery.clear();
        }
        if !self.ui.file_work.error_since_save() {
            self.ui.error = None;
        }
        crate::prefs::push_recent(&mut self.ui.prefs.recent, path);
        self.remember_workspace(true);
        // edits made while the file was written are asked about first
        if let Some(action) = after {
            let spare = !matches!(action, Action::Quit) && self.save_as_is_open();
            if spare && !self.part_editing() && !self.doc.dirty() {
                // nor does the action itself wait for a dialog the save did not need
                self.perform(action);
            } else {
                self.request(action);
            }
        }
    }
}

pub const NONE_TICKED: &str = n_("Tick a sheet to export");

/// What an export says about the sheets it left out.
fn left_out(done: &super::ExportDone) -> Option<String> {
    let sheets = done.left_out.join(", ");
    (!sheets.is_empty()).then(|| tr_f("Not exported: {sheets}.", &[("sheets", &sheets)]))
}

fn no_program() -> &'static str {
    tr("Nothing to export: there is no G-code yet.")
}

/// The usage recorder's name for a project file's format, from its extension: never the extension itself.
fn project_format(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some(PROJECT_EXTENSION) => "patio",
        Some("json") => "json",
        _ if patiocnc_core::legacy::is_project_path(Path::new(path)) => "putia",
        _ => "other",
    }
}

/// New saves use a recognizable project extension. Projects saved as `.json` still open, and Save keeps their path; PutiaCNC's
/// `.putia` and `.putiacnc` open too, but Save asks for a new name (`App::save_in_place`).
fn project_save_path(mut path: std::path::PathBuf) -> std::path::PathBuf {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(PROJECT_EXTENSION))
    {
        path.set_extension(PROJECT_EXTENSION);
    }
    path
}

/// The file to save as for the answer of the dialog. It asked before replacing that file, not one the added extension names.
fn confirmed_save_path(answer: std::path::PathBuf) -> Result<std::path::PathBuf, String> {
    let path = project_save_path(answer.clone());
    if path != answer && path.try_exists().map_err(|e| e.to_string())? {
        return Err(tr_f(
            "Choose {path} in the save dialog to confirm replacing it.",
            &[("path", &path.display())],
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests;
