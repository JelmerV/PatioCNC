//! Opening, saving, importing and exporting files.
use super::*;
use crate::clipboard::{read_artwork, Artwork};
use crate::imagechoice::{Pick, Picture};
use patiocnc_core::drawing_export::{self, Format};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::imports::{self, Artifact, Kind};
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

/// Whether Save writes to `path` itself. Not when there is no file yet, and not when it is a PutiaCNC project (compat(L-PUTIA-01)):
/// that file is never overwritten in the new format, so Save asks for a name, with `.patio` suggested beside it.
fn save_in_place(path: &str) -> bool {
    !path.is_empty() && !patiocnc_core::legacy::is_project_path(Path::new(path))
}

fn import_dialog(kind: Kind, label: &str) -> rfd::FileDialog {
    let mut dlg =
        rfd::FileDialog::new().add_filter(label, &imports::extensions(imports::FORMATS, kind));
    for f in imports::FORMATS.iter().filter(|f| f.kind == kind) {
        if let Some(name) = f.filter {
            dlg = dlg.add_filter(tr(name), f.extensions);
        }
    }
    dlg.add_filter(tr("All files"), &["*"])
}

impl App {
    pub fn open(&mut self, path: &str) {
        self.ui.error = None;
        match std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|s| patiocnc_core::load_project_with_report(&s))
        {
            Ok((p, notes)) => {
                self.doc.replace(p, path.to_string());
                self.reset_after_load();
                // what loading changed in an older file (core's load report), each as a warning
                for note in notes {
                    let note = note.to_string();
                    let msg = match &self.ui.error {
                        Some(prev) => format!("{prev} {note}"),
                        None => note,
                    };
                    self.say(crate::app::Level::Warning, msg);
                }
                if patiocnc_core::legacy::is_project_path(Path::new(path)) {
                    let note = tr("This project was saved by PutiaCNC. It is open as a PatioCNC project; Save writes it as a new .patio file and leaves this file as it is.");
                    let msg = match &self.ui.error {
                        Some(prev) => format!("{prev} {note}"),
                        None => note.to_string(),
                    };
                    self.say(crate::app::Level::Info, msg);
                }
                crate::prefs::push_recent(&mut self.ui.prefs.recent, path);
                self.restore_workspace(path);
                self.doc.capture_saved_data();
            }
            Err(e) => {
                self.say(
                    crate::app::Level::Error,
                    tr_f("Could not open {path}: {e}", &[("path", &path), ("e", &e)]),
                );
                self.ui.prefs.recent.retain(|r| r != path);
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
        // opening, starting anew or quitting closes the Part editor first, keeping its changes
        self.finish_part_edit();
        if self.doc.dirty() {
            self.ui.pending = Some(a);
        } else {
            self.perform(a);
        }
    }

    pub fn perform(&mut self, a: Action) {
        self.ui.pending = None;
        // the project being left keeps its window arrangement for next time
        self.remember_workspace(true);
        match a {
            Action::New => self.new_project(),
            Action::Open(p) => self.open(&p),
            Action::Sample(k) => self.load_sample(k),
            Action::Recover(path) => match self.ui.recovery.restore(&path) {
                Ok(project) => {
                    let recovery = std::mem::take(&mut self.ui.recovery);
                    self.doc.replace(project, String::new());
                    self.reset_after_load();
                    self.canvas.mode = Mode::Select;
                    self.doc.mark_dirty();
                    self.ui.recovery = recovery;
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
            return;
        }
        let job = crate::jobs::Job::spawn(&self.ctx, "file-dialog", f);
        self.ui.dlg = Some(Dlg { kind, job });
    }

    /// Called every frame: finish a dialog that has been answered. The worker wakes the window when it closes.
    pub fn poll_dialog(&mut self) {
        let Some(d) = &self.ui.dlg else { return };
        let kind = d.kind;
        match d.job.poll() {
            crate::jobs::Poll::Ready(res) => {
                self.ui.dlg = None;
                match res {
                    Ok(Some(p)) => self.finish_dialog(kind, p),
                    Ok(None) => {
                        self.ui.after_save = None;
                        if kind == DlgKind::ExportGcode {
                            self.tp.export.export_snap = None;
                        }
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
                if kind == DlgKind::SetupSheet {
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

    pub(crate) fn finish_dialog(&mut self, kind: DlgKind, mut p: std::path::PathBuf) {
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
                let path = project_save_path(p).display().to_string();
                let saved = self.write_project(&path);
                if let Some(action) = self.ui.after_save.take().filter(|_| saved) {
                    self.perform(action);
                }
            }
            DlgKind::Import => self.import_file(&p.display().to_string()),
            DlgKind::Model => self.import_model(&p.display().to_string()),
            DlgKind::Bitmap => self.import_bitmap(&p.display().to_string()),
            DlgKind::ExportDrawing => {
                let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                self.ui.note = Some(tr_f("Exported \"{name}\".", &[("name", &name)]));
            }
            DlgKind::ExportGcode => {
                // the post's extension when the name has none; each file is written with the post's line ending (`Output::program_text`)
                if p.extension().is_none() {
                    p.set_extension(crate::exportui::post_extension(self));
                }
                let Some(snap) = self
                    .tp
                    .export
                    .export_snap
                    .take()
                    .or_else(|| self.capture_export_snapshot())
                else {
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
                self.start_export_job(snap, p);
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
        }
    }

    pub fn open_dialog(&mut self) {
        let dir = crate::prefs::existing_dir(&self.ui.prefs.dir_project);
        self.spawn_dialog(DlgKind::Open, move || {
            let mut dlg = rfd::FileDialog::new()
                .add_filter(tr("PatioCNC project"), PROJECT_EXTENSIONS)
                .add_filter(tr("All files"), &["*"]);
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            dlg.pick_file()
        });
    }

    pub fn save_as_dialog(&mut self) {
        self.finish_part_edit();
        let name = self.file_stem("project");
        let dir = if self.doc.path().is_empty() {
            crate::prefs::existing_dir(&self.ui.prefs.dir_project)
        } else {
            std::path::Path::new(self.doc.path())
                .parent()
                .map(|d| d.to_path_buf())
        };
        self.spawn_dialog(DlgKind::SaveAs, move || {
            let mut dlg = rfd::FileDialog::new()
                .add_filter(tr("PatioCNC project"), &[PROJECT_EXTENSION])
                .set_file_name(format!("{name}.{PROJECT_EXTENSION}"));
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            dlg.save_file()
        });
    }

    /// Save to the current path, asking for one if the project has none yet.
    pub fn save(&mut self) {
        // the file holds the whole project: an open Part editor is closed (and its changes kept) first
        self.finish_part_edit();
        if !save_in_place(self.doc.path()) {
            self.save_as_dialog();
        } else {
            let path = self.doc.path().to_owned();
            self.write_project(&path);
        }
    }

    pub fn dispatch_import(&mut self, path: &str) -> bool {
        match imports::kind(path) {
            Some(Kind::Drawing) => self.import_file(path),
            Some(Kind::Bitmap) => self.import_bitmap(path),
            Some(Kind::Model) => self.import_model(path),
            None => return false,
        }
        true
    }

    pub fn import_dialog(&mut self) {
        let dir = crate::prefs::existing_dir(&self.ui.prefs.dir_svg)
            .or_else(|| crate::prefs::existing_dir(&self.ui.prefs.dir_project));
        self.spawn_dialog(DlgKind::Import, move || {
            let mut dlg = import_dialog(Kind::Drawing, tr("Drawings (SVG, DXF)"));
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            dlg.pick_file()
        });
    }

    pub fn export_drawing_dialog(&mut self, format: Format, selection_only: bool) {
        if self.ui.dlg.is_some() {
            return;
        }
        let selection = selection_only.then(|| self.doc.selection().clone());
        let project = self.doc.edit_snapshot();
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
        let dir = crate::prefs::existing_dir(&self.ui.prefs.dir_svg)
            .or_else(|| {
                std::path::Path::new(self.doc.path())
                    .parent()
                    .filter(|p| p.is_dir())
                    .map(|p| p.to_path_buf())
            })
            .or_else(|| crate::prefs::existing_dir(&self.ui.prefs.dir_project));
        self.spawn_file_job(DlgKind::ExportDrawing, move || {
            let mut dialog = rfd::FileDialog::new()
                .add_filter(filter, &[ext])
                .set_file_name(filename);
            if let Some(dir) = dir {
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

    pub fn import_model_dialog(&mut self) {
        let dir = crate::prefs::existing_dir(&self.ui.prefs.dir_svg)
            .or_else(|| crate::prefs::existing_dir(&self.ui.prefs.dir_project));
        self.spawn_dialog(DlgKind::Model, move || {
            let mut dlg = import_dialog(Kind::Model, "3D models (STL, OBJ)");
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            dlg.pick_file()
        });
    }

    pub fn import_bitmap_dialog(&mut self) {
        let dir = crate::prefs::existing_dir(&self.ui.prefs.dir_svg)
            .or_else(|| crate::prefs::existing_dir(&self.ui.prefs.dir_project));
        self.spawn_dialog(DlgKind::Bitmap, move || {
            let mut dlg = import_dialog(Kind::Bitmap, tr("Pictures (PNG, JPG, BMP)"));
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            dlg.pick_file()
        });
    }

    pub fn paste_artwork(&mut self) {
        let result = match read_artwork() {
            Ok(Some(Artwork::Svg(bytes))) => {
                imports::decode(imports::FORMATS, "clipboard.svg", bytes)
                    .and_then(imports::drawing)
                    .map(|drawing| self.place_import(drawing, "Clipboard drawing".into()))
            }
            Ok(Some(Artwork::Picture(bytes))) => self.tools.pic.load(Picture {
                name: "Clipboard picture".into(),
                bytes,
            }),
            Ok(None) => {
                self.say(
                    Level::Info,
                    tr("Copy an SVG or picture to the clipboard first.").into(),
                );
                return;
            }
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = result {
            self.say(
                Level::Error,
                tr_f("Could not paste from the clipboard: {e}", &[("e", &e)]),
            );
        }
    }

    /// Ask whether to trace the picture, show it as a backdrop, or V-carve it.
    pub fn import_bitmap(&mut self, path: &str) {
        let result = Picture::from_file(path)
            .map_err(|e| e.to_string())
            .and_then(|picture| self.tools.pic.load(picture));
        if let Err(e) = result {
            self.say(
                Level::Error,
                tr_f("Could not open {path}: {e}", &[("path", &path), ("e", &e)]),
            );
        }
    }

    pub fn finish_picture_import(&mut self, pick: Pick, picture: Picture) {
        let st = &self.doc.data().stock;
        let result = match pick {
            Pick::Trace => {
                self.tools
                    .trace
                    .load(&picture, (st.w, st.h), self.ui.prefs.trace.clone())
            }
            Pick::Photo => self.tools.picrelief.load(&picture, (st.w, st.h, st.t)),
            Pick::Backdrop => self.place_backdrop(&picture),
        };
        if let Err(e) = result {
            self.say(
                Level::Error,
                tr_f(
                    "Could not import {path}: {e}",
                    &[("path", &picture.name), ("e", &e)],
                ),
            );
        }
    }

    pub fn import_picture_as(&mut self, path: &str, pick: Pick) {
        match Picture::from_file(path) {
            Ok(picture) => self.finish_picture_import(pick, picture),
            Err(e) => self.say(
                Level::Error,
                tr_f("Could not open {path}: {e}", &[("path", &path), ("e", &e)]),
            ),
        }
    }

    /// Put the picture behind the drawing, as large as fits on the stock and centred.
    fn place_backdrop(&mut self, picture: &Picture) -> Result<(), String> {
        let st = &self.doc.data().stock;
        let mut bd = patiocnc_core::backdrop::Backdrop::from_bytes(
            &picture.name,
            &picture.bytes,
            st.w,
            0.0,
            0.0,
        )?;
        bd.w = (st.w.min(st.h / bd.aspect) * 10.0).floor() / 10.0;
        bd.x = ((st.w - bd.w) / 2.0 * 10.0).round() / 10.0;
        bd.y = ((st.h - bd.h()) / 2.0 * 10.0).round() / 10.0;
        let r = patiocnc_core::commands::set_backdrop(
            &mut self.doc,
            Some(tr("Place backdrop picture")),
            Some(bd),
        );
        self.command(r);
        Ok(())
    }

    /// Import an STL model as a height map for relief operations. It is centred on the stock, and scaled
    /// down (keeping its proportions) when it is bigger than the stock.
    pub fn import_model(&mut self, path: &str) {
        let bytes = match imports::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.tools.model3d.error = Some(tr_f(
                    "Could not read {path}: {e}",
                    &[("path", &path), ("e", &e)],
                ));
                return;
            }
        };
        match imports::decode(imports::FORMATS, path, bytes) {
            Ok(Artifact::Model { mesh, y_up }) => {
                let saved = if y_up {
                    self.ui.prefs.model_orient_obj
                } else {
                    self.ui.prefs.model_orient_stl
                };
                self.tools.model3d.load(path, mesh, y_up, saved);
            }
            Err(e) => {
                self.tools.model3d.error = Some(tr_f(
                    "Could not import {path}: {e}",
                    &[("path", &path), ("e", &e)],
                ))
            }
            _ => self.tools.model3d.error = Some(tr("Unsupported file format.").into()),
        }
    }

    /// Put a height map on the stock, centred, and scaled down (keeping its proportions) when it is bigger than the stock.
    pub fn place_relief(&mut self, rel: patiocnc_core::model::Relief) {
        let mut rel = rel;
        let (mw, mh) = rel.size();
        let mut note = vec![tr_f(
            "Imported {name}: {w} × {h} × {z} mm.",
            &[
                ("name", &rel.name),
                ("w", &format!("{:.1}", mw)),
                ("h", &format!("{:.1}", mh)),
                ("z", &format!("{:.1}", rel.zmax)),
            ],
        )];
        let st = self.doc.data().stock.clone();
        if mw > st.w || mh > st.h {
            rel.scale = (st.w / mw).min(st.h / mh);
            note.push(tr_f("Scaled down to {pct}% to fit the stock ({w} × {h} mm); change the size with Width in the Imported section.", &[("pct", &format!("{:.0}", rel.scale * 100.0)), ("w", &format!("{:.1}", rel.size().0)), ("h", &format!("{:.1}", rel.size().1))]));
        }
        let (mw, mh) = rel.size();
        rel.x = (st.w - mw) / 2.0;
        rel.y = (st.h - mh) / 2.0;
        let r = patiocnc_core::commands::set_relief(
            &mut self.doc,
            Some(tr("Import 3D model")),
            Some(rel),
        );
        self.command(r);
        self.say(Level::Info, note.join(" "));
    }

    /// Import an SVG or DXF file into the current project. The drawing is centred on the stock when it
    /// fits, otherwise its lower-left corner is put at the stock origin. New shapes are put
    /// in no operation and become the selection.
    pub fn import_file(&mut self, path: &str) {
        let imp = match imports::load(path, Kind::Drawing).and_then(imports::drawing) {
            Ok(i) => i,
            Err(e) => {
                self.say(
                    crate::app::Level::Error,
                    tr_f(
                        "Could not import {path}: {e}",
                        &[("path", &path), ("e", &e)],
                    ),
                );
                return;
            }
        };
        let gname = std::path::Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "drawing".into());
        self.place_import(imp, gname);
    }

    /// Put imported shapes on the stock as one drawing: centred when it fits, otherwise its lower-left corner
    /// at the stock origin. The shapes are in no operation and become the selection.
    pub fn place_import(&mut self, imp: patiocnc_core::svg::Imported, gname: String) {
        if imp.loops.is_empty() {
            self.say(crate::app::Level::Warning, imp.warnings.join(" "));
            return;
        }
        let Some(b) = shapes::bbox_many(imp.loops.iter()) else {
            return;
        };
        let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
        let st = self.doc.data().stock.clone();
        let (ox, oy) = if let Some(o) = self.tools.place_origin.take() {
            (o[0], o[1])
        } else if bw <= st.w && bh <= st.h {
            ((st.w - bw) / 2.0 - b[0], (st.h - bh) / 2.0 - b[1])
        } else {
            (-b[0], -b[1])
        };
        let mut note = imp.warnings.clone();
        let mut sentences: Vec<(super::NoteUntil, String)> = Vec::new();
        let gid = self
            .doc
            .data()
            .groups
            .iter()
            .map(|g| g.id)
            .max()
            .unwrap_or(0)
            + 1;
        let open = patiocnc_core::cleanup::open_count(&imp.loops);
        if open > 0 {
            note.push(patiocnc_core::i18n::tr_n(open as u64, "{n} open contour (loose ends are marked): Modify > Clean up drawing can join it.", "{n} open contours (loose ends are marked): Modify > Clean up drawing can join them."));
            sentences.push((
                super::NoteUntil::Closed(gid),
                note.last().cloned().unwrap_or_default(),
            ));
            self.canvas.overlays.open_ends = true;
        }
        if bw > st.w || bh > st.h {
            note.push(tr_f("The drawing ({w} × {h} mm) is larger than the stock; resize it with Width/Height in the Selection panel.", &[("w", &format!("{:.1}", bw)), ("h", &format!("{:.1}", bh))]));
            sentences.push((
                super::NoteUntil::Fits(gid),
                note.last().cloned().unwrap_or_default(),
            ));
        }
        let r =
            patiocnc_core::commands::generate::place_import(&mut self.doc, imp, gid, gname, ox, oy);
        self.command(r);
        self.canvas.mode = Mode::Select;
        if note.is_empty() {
            self.ui.error = None;
        } else {
            self.say(Level::Warning, note.join(" "));
        }
        self.ui.notes = sentences;
    }

    /// The G-code files an export writes: the main piece to `path`, then one per plug piece next to it ("name-plug.nc").
    #[cfg(test)]
    pub fn gcode_files(&self, path: &std::path::Path) -> Vec<(std::path::PathBuf, String)> {
        let Some(o) = &self.tp.state.output else {
            return vec![];
        };
        let mut v = vec![(path.to_path_buf(), o.program_text())];
        for pp in &self.tp.state.pieces {
            let suffix = if self.tp.state.pieces.len() == 1 {
                "-plug".to_string()
            } else {
                format!("-plug-{}", pp.job.op_index + 1)
            };
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = match path.extension() {
                Some(e) => format!("{stem}{suffix}.{}", e.to_string_lossy()),
                None => format!("{stem}{suffix}"),
            };
            v.push((path.with_file_name(name), pp.output.program_text()));
        }
        v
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
            .or_else(|| self.tp.state.gen_error.clone())
    }

    /// Freezes the current toolpath, plug pieces and project snapshot before the save dialog opens.
    fn capture_output_snapshot(&self) -> Option<ExportSnapshot> {
        patiocnc_core::shapes::linked::check_cutting(self.doc.data()).ok()?;
        if patiocnc_core::why::relief_out_of_date(self.doc.data()).is_some() {
            return None;
        }
        let output = self.tp.state.output.as_ref().map(std::sync::Arc::clone)?;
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
            output,
            pieces: self.tp.state.pieces.clone(),
            data,
            units,
            split: patiocnc_core::split::Split::One,
            name: self.file_name(),
        })
    }

    fn plug_files(
        pieces: &[PiecePart],
        path: &std::path::Path,
    ) -> Vec<(std::path::PathBuf, std::sync::Arc<Output>)> {
        let mut v = Vec::with_capacity(pieces.len());
        for pp in pieces {
            let suffix = if pieces.len() == 1 {
                "-plug".to_string()
            } else {
                format!("-plug-{}", pp.job.op_index + 1)
            };
            v.push((
                Self::split_path(path, &suffix),
                std::sync::Arc::clone(&pp.output),
            ));
        }
        v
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
        let mut out: Vec<(std::path::PathBuf, std::sync::Arc<Output>)> = if split {
            let files = patiocnc_core::split::generate_files_with(
                &snap.data,
                snap.units,
                snap.split,
                cache,
                cancel,
                &mut |done, total| {
                    progress.update(done, total);
                    wake();
                },
            )?;
            files
                .into_iter()
                .map(|f| {
                    (
                        Self::split_path(path, &f.suffix),
                        std::sync::Arc::new(f.out),
                    )
                })
                .collect()
        } else {
            vec![(path.to_path_buf(), std::sync::Arc::clone(&snap.output))]
        };
        out.extend(Self::plug_files(&snap.pieces, path));
        if !progress.begin_writing(cancel, out.len()) {
            return Err(GenError::Cancelled);
        }
        // once writing starts every file is written, so a cancelled export never leaves half a set of files behind
        for (i, (p, o)) in out.iter().enumerate() {
            progress.update(i, out.len());
            wake();
            o.save_program(p).map_err(|e| e.to_string())?;
        }
        let names: Vec<String> = out
            .iter()
            .filter_map(|(p, _)| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        Ok(ExportDone { names, split })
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
                self.say(Level::Info, tr_f("Saved {n} files: {names}. Each file is complete: check the note at its top before you start it.", &[("n", &done.names.len()), ("names", &done.names.join(", "))]));
            }
            Ok(done) if done.names.len() > 1 => {
                self.ui.error = None;
                self.say(
                    Level::Info,
                    tr_f(
                        "Saved {n} files: {names}. Each piece has its own work zero.",
                        &[("n", &done.names.len()), ("names", &done.names.join(", "))],
                    ),
                );
            }
            Ok(_) => self.ui.error = None,
        }
        false
    }

    /// A number that stands for the current warnings (what they are and where), so "Export anyway" is asked once for the same ones.
    pub fn checks_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (p, f) in self.tp.state.checks.rows() {
            (f.kind, f.op, f.count, &f.msg, p).hash(&mut h);
        }
        h.finish()
    }

    pub fn export_gcode_dialog(&mut self) {
        if let Some(why) = patiocnc_core::why::relief_out_of_date(self.doc.data()) {
            self.say(crate::app::Level::Warning, tr(why).into());
            return;
        }
        if self.tp.state.output.is_none() && (self.doc.data().ops.is_empty() || !self.gen_stale()) {
            self.say(
                crate::app::Level::Warning,
                tr("Nothing to export: there is no G-code yet.").into(),
            );
            return;
        }
        // warnings about the toolpath that the person has not seen the export through yet: ask first (only then)
        if !self.gen_stale()
            && self.tp.state.checks_ver == self.tp.state.out_ver
            && !self.tp.state.checks.is_empty()
            && self.checks_key() != self.ui.export_ack
        {
            self.ui.win.export_warn = true;
            return;
        }
        self.ui.win.export = true;
        if !self.can_split() {
            self.ui.export_split = patiocnc_core::split::Split::One;
        }
    }

    /// File → Setup sheet…: asks where to save the page, then writes it and opens it in the browser to print or save as PDF.
    pub fn setup_sheet_dialog(&mut self) {
        if self.ui.dlg.is_some() {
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
        let dir_gcode = self.ui.prefs.dir_gcode.clone();
        let dir_project = self.ui.prefs.dir_project.clone();
        let project_path = self.doc.path().to_string();
        self.spawn_file_job(DlgKind::SetupSheet, move || {
            let dir = crate::prefs::existing_dir(&dir_gcode)
                .or_else(|| {
                    std::path::Path::new(&project_path)
                        .parent()
                        .map(|d| d.to_path_buf())
                })
                .or_else(|| crate::prefs::existing_dir(&dir_project));
            let mut dlg = rfd::FileDialog::new()
                .add_filter(tr("Web page"), &["html"])
                .set_file_name(filename);
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            let Some(mut p) = dlg.save_file() else {
                return Ok(None);
            };
            if p.extension().is_none() {
                p.set_extension("html");
            }
            let mut parts = vec![patiocnc_core::pieces::PartOutput {
                piece: None,
                out: (*snap.output).clone(),
            }];
            parts.extend(
                snap.pieces
                    .into_iter()
                    .map(|pp| patiocnc_core::pieces::PartOutput {
                        piece: Some(pp.job),
                        out: (*pp.output).clone(),
                    }),
            );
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
        patiocnc_core::split::groups(self.doc.data(), patiocnc_core::split::Split::PerOperation)
            .len()
            >= 2
    }

    /// The file dialog of an export; the program is written when a name is chosen.
    pub fn choose_export_file(&mut self) {
        let name = self.file_stem("output");
        let dir = crate::prefs::existing_dir(&self.ui.prefs.dir_gcode)
            .or_else(|| {
                if self.doc.path().is_empty() {
                    None
                } else {
                    std::path::Path::new(self.doc.path())
                        .parent()
                        .map(|d| d.to_path_buf())
                }
            })
            .or_else(|| crate::prefs::existing_dir(&self.ui.prefs.dir_project));
        let ext = crate::exportui::post_extension(self);
        self.spawn_dialog(DlgKind::ExportGcode, move || {
            let mut exts = vec![ext.as_str(), "nc", "gcode", "tap", "gc"];
            exts.dedup();
            let mut dlg = rfd::FileDialog::new()
                .add_filter("G-code", &exts)
                .set_file_name(format!("{name}.{ext}"));
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            dlg.save_file()
        });
    }

    fn write_project(&mut self, path: &str) -> bool {
        // a value still being typed or dragged is written too: it becomes its undo step first
        self.doc.end_continuous();
        // the name follows the file name, and the file carries only the tools its operations reference (core's save adapter)
        match patiocnc_core::persistence::save_to(Path::new(path), self.doc.file()) {
            Ok(()) => {
                self.ui.recovery.clear();
                self.doc.mark_saved(path);
                self.ui.error = None;
                crate::prefs::push_recent(&mut self.ui.prefs.recent, path);
                self.remember_workspace(true);
                true
            }
            Err(e) => {
                self.say(
                    crate::app::Level::Error,
                    tr_f("Save failed: {e}", &[("e", &e)]),
                );
                false
            }
        }
    }
}

/// New saves use a recognizable project extension. Projects saved as `.json` still open, and Save keeps their path; PutiaCNC's
/// `.putia` and `.putiacnc` open too, but Save asks for a new name (`save_in_place`).
fn project_save_path(mut path: std::path::PathBuf) -> std::path::PathBuf {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(PROJECT_EXTENSION))
    {
        path.set_extension(PROJECT_EXTENSION);
    }
    path
}

#[cfg(test)]
mod project_extension_tests {
    use super::*;
    use patiocnc_core::{load_project, save_project};
    #[test]
    fn new_project_extension_and_older_file_names_round_trip() {
        for name in [
            "design",
            "design.json",
            "design.putiacnc",
            "design.putia",
            "design.patio",
        ] {
            assert_eq!(
                project_save_path(name.into()),
                std::path::PathBuf::from("design.patio")
            );
        }
        assert_eq!(
            project_save_path("design.PATIO".into()),
            std::path::PathBuf::from("design.PATIO")
        );
        let text = include_str!("../../../tests/data/outside_holes.project.json");
        let p = load_project(text).unwrap();
        assert_eq!(
            load_project(&save_project(&p).unwrap()).unwrap().data.loops,
            p.data.loops
        );
    }
}

#[cfg(test)]
mod saved_project_tests {
    use super::*;
    use patiocnc_core::{load_project, save_project};

    #[test]
    fn save_writes_core_s_wire_text_named_after_the_file() {
        // the bytes the app wrote before the save adapter moved to core: `save_project(&project_for_save(file, stem))`
        let mut a = App::new(None);
        a.doc.replace(
            load_project(include_str!(
                "../../../tests/data/rack_two_tools.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        let dir = std::env::temp_dir().join(format!("patio-save-wire-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Rack 2.patio");
        a.doc.set_path(path.display().to_string());
        a.save();
        let want = save_project(&patiocnc_core::project_for_save(a.doc.file(), "Rack 2")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), want);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_as_writes_patio_and_older_file_names_still_open() {
        let mut a = App::new(None);
        a.doc.replace(
            load_project(include_str!(
                "../../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("patio-save-{unique}"));
        a.finish_dialog(DlgKind::SaveAs, path.clone());
        let saved = path.with_extension("patio");
        assert_eq!(std::path::Path::new(a.doc.path()), saved);
        assert_eq!(a.file_name(), format!("patio-save-{unique}.patio"));
        assert!(!a.doc.dirty());
        let mut reopened = App::new(None);
        reopened.open(saved.to_str().unwrap());
        assert_eq!(reopened.doc.data().loops, a.doc.data().loops);
        assert_eq!(reopened.doc.data().ops, a.doc.data().ops);
        // a `.json` project keeps its name on Save (PutiaCNC's `.putia`/`.putiacnc` do not: see the test below)
        let older = path.with_extension("json");
        std::fs::copy(&saved, &older).unwrap();
        reopened.perform(Action::Open(older.to_str().unwrap().to_string()));
        assert_eq!(reopened.doc.data().loops, a.doc.data().loops);
        assert_eq!(reopened.doc.data().ops, a.doc.data().ops);
        reopened.save();
        assert_eq!(
            std::path::Path::new(reopened.doc.path()),
            older,
            "Save preserves the existing file name"
        );
        load_project(&std::fs::read_to_string(&older).unwrap()).unwrap();
        std::fs::remove_file(older).unwrap();
        std::fs::remove_file(saved).unwrap();
    }

    /// compat(L-PUTIA-01): a project PutiaCNC saved opens with its drawing and operations, says so, and Save never writes into it.
    #[test]
    fn a_putiacnc_project_opens_and_save_does_not_overwrite_it() {
        let fixture = include_str!("../../../tests/fixtures/putiacnc/two_ops_toolchange.putia");
        let twin = load_project(include_str!(
            "../../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for extension in ["putia", "putiacnc"] {
            let old = std::env::temp_dir().join(format!("patio-legacy-{unique}.{extension}"));
            std::fs::write(&old, fixture).unwrap();
            let mut a = App::new(None);
            a.open(old.to_str().unwrap());
            assert_eq!(a.doc.data().loops, twin.data.loops);
            assert_eq!(a.doc.data().ops, twin.data.ops);
            assert!(
                a.ui.error
                    .as_deref()
                    .is_some_and(|m| m.contains("PutiaCNC")),
                "{:?}",
                a.ui.error
            );
            assert!(!save_in_place(a.doc.path()));
            assert!(
                save_in_place("/a/b.patio") && save_in_place("/a/b.json") && !save_in_place("")
            );
            // what Save As writes carries the current tag only
            assert!(save_project(a.doc.file())
                .unwrap()
                .contains(r#""app":"patio-cnc""#));
            assert_eq!(std::fs::read_to_string(&old).unwrap(), fixture);
            std::fs::remove_file(old).unwrap();
        }
    }

    #[test]
    fn saved_project_omits_gcode_and_older_files_with_gcode_still_open() {
        let mut a = App::new(None);
        a.doc.replace(
            load_project(include_str!(
                "../../../tests/data/outside_holes.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        a.start_generation();
        a.finish_generation();
        assert!(a.tp.state.output.is_some());
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("patio-no-gcode-{unique}.patio"));
        a.doc.set_path(path.display().to_string());
        a.save();
        let json = std::fs::read_to_string(&path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(
            val["data"].get("gcode").is_none(),
            "saved project must not embed a gcode key"
        );
        // An older project file that still carries a "gcode" key opens without error.
        let mut legacy = val;
        legacy["data"]["gcode"] = serde_json::Value::String("G0 X10 Y10\nM2".into());
        let loaded = load_project(&serde_json::to_string(&legacy).unwrap()).unwrap();
        assert_eq!(loaded.data.loops, a.doc.data().loops);
        assert_eq!(loaded.data.ops, a.doc.data().ops);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn save_after_edit_returns_immediately_without_waiting_for_generation() {
        let mut a = App::new(None);
        a.doc.replace(
            load_project(include_str!(
                "../../../tests/data/outside_holes.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("patio-fast-save-{unique}.patio"));
        a.doc.set_path(path.display().to_string());
        // Attach a pending generation job that never completes; Save must not block on it.
        let (_tx, pending) = crate::jobs::Job::pending();
        a.tp.jobs.gen_job = Some(pending);
        a.edit(None, |d| {
            d.stock.t += 3.0;
        });
        a.after_doc_edit();
        assert!(a.gen_stale());
        a.save();
        assert!(!a.doc.dirty(), "Save succeeded immediately");
        assert!(
            a.gen_stale(),
            "Save did not wait for or consume the running generation"
        );
        let reopened = load_project(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(reopened.data.stock.t, a.doc.data().stock.t);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod project_name_tests {
    use super::*;
    use patiocnc_core::load_project;
    #[test]
    fn save_as_switches_to_the_new_filename_and_save_writes_there() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("patio-save-as-{unique}"));
        std::fs::create_dir(&dir).unwrap();
        let original = dir.join("Garden sign.project.json");
        let legacy = include_str!("../../../tests/data/two_ops_toolchange.project.json");
        std::fs::write(&original, legacy).unwrap();

        let mut a = App::new(None);
        assert_eq!(a.file_name(), tr("Untitled"));
        a.perform(Action::Open(original.display().to_string()));
        assert_eq!(a.file_name(), "Garden sign.project.json");

        let copy = dir.join("Sign for Anna.patio");
        a.finish_dialog(DlgKind::SaveAs, dir.join("Sign for Anna"));
        assert_eq!(a.file_name(), "Sign for Anna.patio");
        assert_eq!(a.file_stem("output"), "Sign for Anna");
        assert!(!a.doc.dirty());
        a.edit(None, |d| d.stock.t += 2.0);
        a.save();
        let saved = load_project(&std::fs::read_to_string(&copy).unwrap()).unwrap();
        assert_eq!(saved.name, "Sign for Anna");
        assert_eq!(saved.data.stock.t, a.doc.data().stock.t);
        assert_eq!(std::fs::read_to_string(&original).unwrap(), legacy);

        a.edit(None, |d| d.stock.t += 2.0);
        a.finish_dialog(DlgKind::SaveAs, dir.join("missing").join("New name"));
        assert!(a.doc.dirty());
        assert_eq!(a.file_name(), "Sign for Anna.patio");
        assert!(a.ui.error.is_some());
        a.perform(Action::Open(
            dir.join("missing.patio").display().to_string(),
        ));
        assert_eq!(a.file_name(), "Sign for Anna.patio");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opening_legacy_tab_anchors_shows_warning_and_normalized_saved_data() {
        let mut a = App::new(None);
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/data/old_tab_anchors.project.json");
        a.open(&path.display().to_string());
        assert_eq!(
            a.ui.banner_level.as_ref().map(|(l, _)| *l),
            Some(Level::Warning)
        );
        assert!(
            a.ui.error
                .as_deref()
                .is_some_and(|e| e.contains("Outer profile")),
            "expected warning banner naming Outer profile, got: {:?}",
            a.ui.error
        );
        // the banner is the note the file's text gives, word for word (the load report says the same as before it existed)
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            a.ui.error,
            patiocnc_core::machines::old_tab_note(&text),
            "banner text"
        );
        let saved = a.doc.saved_data().expect("saved_data set on open");
        assert!(
            patiocnc_core::changes::diff(saved, a.doc.data()).is_empty(),
            "saved_data taken after normalize must report no changes on a freshly opened file"
        );
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;
    use patiocnc_core::history::Scope;
    #[test]
    fn import_suffixes() {
        for p in ["a.SvG", "x.svgZ", "a.DXF"] {
            assert_eq!(imports::kind(p), Some(Kind::Drawing));
        }
        for p in ["a.PNG", "x.jpg", "a.JpEg", "a.bmp"] {
            assert_eq!(imports::kind(p), Some(Kind::Bitmap));
        }
        for p in ["a.OBJ", "x.stl"] {
            assert_eq!(imports::kind(p), Some(Kind::Model));
        }
        assert_eq!(imports::kind("a.svg.tmp"), None);
    }
    #[test]
    fn import_open_path_is_one_reversible_group() {
        let mut a = App::new(None);
        let before = a.doc.data().loops.len();
        let drawing=patiocnc_core::svg::import(br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path stroke="black" d="M0 0 L50 50"/></svg>"#).unwrap();
        a.place_import(drawing, "line".into());
        let d = a.doc.data();
        assert_eq!(d.loops.len(), before + 1);
        let b = shapes::bbox_many(d.loops[before..].iter()).unwrap();
        assert!((b[0] + b[2] - d.stock.w).abs() < 0.01);
        assert!(d.loops[before].grp.is_some());
        assert!(a.canvas.overlays.open_ends && a.ui.error.is_some());
        assert!(a.doc.undo(Scope::All).is_some());
        assert_eq!(a.doc.data().loops.len(), before);
        assert!(a.doc.redo(Scope::All).is_some());
        assert_eq!(a.doc.data().loops.len(), before + 1);
    }
}
