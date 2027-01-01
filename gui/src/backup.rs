//! File → Export app setup… and File → Import app setup…: the whole setup of the app (the settings, the tool libraries, the machines
//! with their tool racks and their own posts, the remembered window arrangements) in one file, and back again in one click.
//!
//! The format and the rules that keep it safe are the core's (`patiocnc_core::backup`); this is the app's side: the file dialogs, the
//! window that says what a file holds before anything is written, and the restore that puts the setup back into the running app.
use crate::app::{file_work::Access, App};
use eframe::egui;
use patiocnc_core::backup::{self, Bundle, Manifest};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use std::path::{Path, PathBuf};

/// A setup backup read and waiting for the person's answer.
#[derive(Debug)]
pub struct Pending {
    pub path: std::path::PathBuf,
    pub bundle: Bundle,
    pub summary: Summary,
}

/// What a file holds, as the import window shows it.
#[derive(Debug)]
pub struct Summary {
    /// When the file was made and with which version of the app.
    pub made: String,
    /// Whether the file has the settings.
    pub settings: bool,
    /// The tool libraries: their name and how many tools they hold.
    pub libs: Vec<(String, usize)>,
    pub has_machines: bool,
    /// The machines: their name, their post and how many slots their rack has.
    pub machines: Vec<(String, String, usize)>,
    /// Whether the file has the remembered window arrangements.
    pub workspaces: bool,
}

impl Summary {
    /// Reads what the file holds. The bundle is already checked (it is ours), so this only reads.
    pub fn of(bundle: &Bundle, manifest: &Manifest) -> Summary {
        let libs = bundle
            .tool_libs()
            .ok()
            .flatten()
            .map(|l| {
                l.libs
                    .into_iter()
                    .map(|lib| (lib.name, lib.tools.len()))
                    .collect()
            })
            .unwrap_or_default();
        let machines = machine_folders(bundle)
            .map(|(folder, text)| {
                let m: Option<patiocnc_core::model::Machine> = serde_json::from_str(text).ok();
                let (name, post) = match &m {
                    Some(m) => (
                        if m.name.is_empty() {
                            folder.to_string()
                        } else {
                            m.name.clone()
                        },
                        match m.post.as_deref() {
                            Some("local") => tr("its own post").into(),
                            Some(p) => p.strip_prefix("builtin:").unwrap_or(p).to_string(),
                            None => tr("no post").into(),
                        },
                    ),
                    None => (folder.to_string(), tr("cannot be read").into()),
                };
                let rack = m.map(|m| m.tool_table.len()).unwrap_or(0);
                (name, post, rack)
            })
            .collect();
        Summary {
            made: format!(
                "{}, PatioCNC {}",
                when(manifest.created),
                manifest.app_version
            ),
            settings: bundle.has(backup::SETTINGS),
            libs,
            has_machines: bundle.includes(backup::MACHINES),
            machines,
            workspaces: bundle.has(backup::WORKSPACES),
        }
    }
}

/// The machine folders of a bundle: the folder name and the machine's own text.
fn machine_folders(bundle: &Bundle) -> impl Iterator<Item = (&str, &str)> {
    bundle.files.iter().filter_map(|(path, text)| {
        let (folder, file) = path.strip_prefix("machines/")?.split_once('/')?;
        (file == patiocnc_core::machines::MACHINE_JSON).then_some((folder, text.as_str()))
    })
}

fn settings(bundle: &Bundle) -> Result<Option<crate::prefs::Settings>, String> {
    bundle
        .get(backup::SETTINGS)
        .map(|text| serde_json::from_str(text).map_err(|e| format!("{}: {e}", backup::SETTINGS)))
        .transpose()
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(value).map_err(|e| format!("{}: {e}", path.display()))?;
    patiocnc_core::persist::write_atomic(path, &json)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The moment of the export, as a date and a time.
fn when(created: u64) -> String {
    // seconds since 1970 as a plain date and time; the app has no date formatter of its own
    let days = (created / 86400) as i64;
    let secs = created % 86400;
    let (h, m) = (secs / 3600, (secs % 3600) / 60);
    // days since 1970 to a year, a month and a day (the civil-from-days rule of Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}")
}

impl App {
    /// The folder the setup backup files are written to and read from: the folder machine files were last used in, else the home folder.
    pub fn setup_dir(&self) -> crate::prefs::StartDir {
        crate::prefs::StartDir::default()
            .or(&self.ui.prefs.dir_machine)
            .or(&self.ui.prefs.dir_project)
            .or_path(dirs_home())
    }

    /// File → Export app setup…: a file dialog for the setup backup.
    pub fn export_setup_dialog(&mut self) {
        let dir = self.setup_dir();
        self.spawn_dialog(crate::app::DlgKind::SetupExport, move || {
            let mut d = rfd::FileDialog::new()
                .add_filter(tr("Setup backup"), &[backup::EXTENSION])
                .set_file_name(format!("setup.{}", backup::EXTENSION));
            if let Some(dir) = dir.find() {
                d = d.set_directory(dir);
            }
            d.save_file()
        });
    }

    /// File → Import app setup…: a file dialog for the setup backup.
    pub fn import_setup_dialog(&mut self) {
        let dir = self.setup_dir();
        self.spawn_dialog(crate::app::DlgKind::SetupImport, move || {
            let mut d = rfd::FileDialog::new().add_filter(
                tr("Setup backup"),
                &[backup::EXTENSION, patiocnc_core::legacy::BACKUP_EXTENSION],
            );
            if let Some(dir) = dir.find() {
                d = d.set_directory(dir);
            }
            d.pick_file()
        });
    }

    /// Writes the whole setup as one file.
    pub fn finish_setup_export(&mut self, mut p: std::path::PathBuf) {
        if p.extension().is_none() {
            p.set_extension(backup::EXTENSION);
        }
        let bytes = crate::toolmgr::config_dir()
            .ok_or_else(|| tr("There is no config folder to export.").to_string())
            .and_then(|config| self.setup_bytes(&config));
        self.file_work(&p.clone(), Access::Write, move || {
            let r = bytes.and_then(|(bytes, left_out)| write_setup(&p, &bytes).map(|()| left_out));
            Box::new(move |a: &mut App| a.say_setup_export(&p, r))
        });
    }

    fn say_setup_export(&mut self, p: &Path, r: Result<Vec<String>, String>) {
        match r {
            Ok(left_out) => {
                let said = tr_f(
                    "Exported your setup to {file}.",
                    &[("file", &p.display().to_string())],
                );
                let level = match left_out.is_empty() {
                    true => crate::app::Level::Info,
                    false => crate::app::Level::Warning,
                };
                self.say(level, [vec![said], left_out].concat().join(" "));
            }
            Err(e) => self.say(
                crate::app::Level::Error,
                tr_f("Could not export your setup: {e}", &[("e", &e)]),
            ),
        }
    }

    #[cfg(test)]
    fn export_setup_to(&mut self, config: &Path, output: &Path) -> Result<Vec<String>, String> {
        let (bytes, left_out) = self.setup_bytes(config)?;
        write_setup(output, &bytes)?;
        Ok(left_out)
    }

    /// The whole setup as the bytes of a backup file, and what is left out of it: machines whose files are refused, so the app does not
    /// have them either.
    fn setup_bytes(&mut self, config: &Path) -> Result<(Vec<u8>, Vec<String>), String> {
        backup::ensure_ready(config)?;
        let mut bundle = backup::collect(config)?;
        if self.libs.machines_dirty || !bundle.includes(backup::MACHINES) {
            self.try_save_machines()?;
            bundle = backup::collect(config)?;
        }
        bundle.leave_out_refused_machines();
        let mut libs = self.libs.tool_libs_to_save();
        libs.repair();
        for (name, json) in [
            (
                backup::SETTINGS,
                serde_json::to_string_pretty(&self.current_settings(&self.ctx)),
            ),
            (backup::TOOL_LIBS, serde_json::to_string_pretty(&libs)),
            (
                backup::WORKSPACES,
                serde_json::to_string_pretty(&self.workspace_snapshot()),
            ),
        ] {
            bundle.put(name, &json.map_err(|e| format!("{name}: {e}"))?);
        }
        bundle.put(
            backup::MANIFEST,
            &Manifest::now(env!("CARGO_PKG_VERSION")).to_json(),
        );
        settings(&bundle)?;
        Ok((bundle.to_zip()?, bundle.left_out))
    }

    fn workspace_snapshot(&self) -> patiocnc_core::workspace::Store {
        let mut store = self.ui.workspaces.clone();
        let current = self.capture_workspace();
        if self.ui.ws_written.as_ref() != Some(&current) {
            store.remember(self.doc.path(), current, patiocnc_core::workspace::now());
        }
        store
    }

    /// Reads and validates a setup backup once for the confirmation window.
    pub fn read_setup_import(&mut self, path: PathBuf) {
        self.ui.setup_import = None;
        self.file_work(&path.clone(), Access::Read, move || {
            let result = Bundle::read_zip(&path).and_then(|bundle| {
                settings(&bundle)?;
                let manifest = bundle
                    .manifest()
                    .ok_or_else(|| tr("This is not a PatioCNC setup backup.").to_string())?;
                let summary = Summary::of(&bundle, &manifest);
                Ok((bundle, summary))
            });
            Box::new(move |a: &mut App| a.show_setup_import(path, result))
        });
    }

    fn show_setup_import(&mut self, path: PathBuf, result: Result<(Bundle, Summary), String>) {
        match result {
            Ok((bundle, summary)) => {
                self.ui.setup_import = Some(Pending {
                    path,
                    bundle,
                    summary,
                });
            }
            Err(e) => self.say(
                crate::app::Level::Error,
                tr_f(
                    "Could not read {file}: {e}",
                    &[("file", &path.display().to_string()), ("e", &e)],
                ),
            ),
        }
    }

    /// Puts the included components back into the app.
    pub fn restore_setup(&mut self) {
        let Some(pending) = self.ui.setup_import.take() else {
            return;
        };
        let result = crate::toolmgr::config_dir()
            .ok_or_else(|| tr("There is no config folder to restore into.").to_string())
            .and_then(|config| self.restore_setup_from(&config, pending.bundle, &pending.summary));
        if let Err(e) = result {
            self.say(
                crate::app::Level::Error,
                tr_f("Could not restore your setup: {e}", &[("e", &e)]),
            );
        }
    }

    fn restore_setup_from(
        &mut self,
        config: &Path,
        mut bundle: Bundle,
        summary: &Summary,
    ) -> Result<(), String> {
        use patiocnc_core::machines::Store;
        backup::ensure_ready(config)?;
        bundle.validate()?;
        let current = self.current_settings(&self.ctx);
        let incoming_settings = settings(&bundle)?;
        if let Some(mut incoming) = incoming_settings {
            incoming.window = current.window.clone();
            incoming.recent.clone_from(&current.recent);
            bundle.put(
                backup::SETTINGS,
                &serde_json::to_string_pretty(&incoming).map_err(|e| e.to_string())?,
            );
        }
        bundle.validate()?;
        let preserve = |snapshot: &Path| {
            if bundle.has(backup::SETTINGS) {
                write_json(&snapshot.join(backup::SETTINGS), &current)?;
            }
            if bundle.has(backup::TOOL_LIBS) {
                write_json(&snapshot.join(backup::TOOL_LIBS), &self.libs.tool_libs)?;
            }
            if bundle.includes(backup::MACHINES) && self.libs.machines_dirty {
                backup::snapshot_machines(
                    config,
                    snapshot,
                    &self.libs.mach_store,
                    &self.libs.machines,
                )?;
            }
            if bundle.has(backup::WORKSPACES) {
                write_json(
                    &snapshot.join(backup::WORKSPACES),
                    &self.workspace_snapshot(),
                )?;
            }
            Ok(())
        };

        let (restored, (prefs, libs, machines, workspaces)) =
            backup::restore_and_load(&bundle, config, preserve, |active, installed| {
                let machines = if bundle.includes(backup::MACHINES) {
                    let loaded = Store::load(active);
                    if !loaded.notes.is_empty()
                        || (!summary.machines.is_empty()
                            && loaded.machines.list.len() != summary.machines.len())
                    {
                        return Err(format!(
                            "{}: could not load restored machines. {}",
                            backup::MACHINES,
                            loaded.notes.join(" ")
                        ));
                    }
                    Some(loaded)
                } else {
                    None
                };
                Ok((
                    if bundle.has(backup::SETTINGS) {
                        settings(installed)?
                    } else {
                        None
                    },
                    if bundle.has(backup::TOOL_LIBS) {
                        installed.tool_libs()?
                    } else {
                        None
                    },
                    machines,
                    if bundle.has(backup::WORKSPACES) {
                        installed.workspaces()?
                    } else {
                        None
                    },
                ))
            })?;

        let mut notes = bundle.left_out.clone();
        if let Some(prefs) = prefs {
            crate::widgets::set_sidebar_collapsed(&self.ctx, prefs.sidebar_collapsed.clone());
            self.tools.trace.remember = prefs.trace.clone();
            self.tools.model3d.remember_obj = prefs.model_orient_obj;
            self.tools.model3d.remember_stl = prefs.model_orient_stl;
            self.apply_settings(prefs);
            crate::theme::apply_style(&self.ctx, &self.ui.theme);
            crate::theme::apply_fonts(&self.ctx, self.ui.prefs.desktop_fonts.unwrap_or(false));
        }
        if let Some(libs) = libs {
            let missing: std::collections::BTreeSet<_> = self
                .doc
                .data()
                .ops
                .iter()
                .flat_map(|op| op.p.roles().ids())
                .filter(|id| {
                    !id.is_empty() && !libs.current().tools.iter().any(|tool| tool.id == *id)
                })
                .collect();
            if !missing.is_empty() {
                notes.push(tr_f("Tools missing from the restored current library ({ids}). The open project retains its tool assignments and copies.",
                    &[("ids", &missing.into_iter().collect::<Vec<_>>().join(", "))]));
            }
            self.libs.tool_sel = libs.current().tools[0].id.clone();
            self.libs.tool_libs = libs;
            self.libs.libs_dirty = false;
            self.libs.keep_project_tools = true;
            self.libs.tool_question = None;
            self.libs.replaced_tools.clear();
            self.libs.confirm_tool_del = false;
            self.libs.confirm_lib_del = false;
        }
        if let Some(loaded) = machines {
            if let Some(machine) = self
                .doc
                .data()
                .machine
                .as_ref()
                .filter(|machine| loaded.machines.get(&machine.id).is_none())
            {
                notes.push(tr_f("Machine {name} is missing from the restored list. The open project retains its machine copy.", &[("name", &machine.name)]));
            }
            self.libs.mach_sel = loaded.machines.def.clone();
            self.libs.machines = loaded.machines;
            self.libs.mach_store = loaded.store;
            self.libs.machines_dirty = false;
            self.libs.keep_project_machine = true;
            self.libs.post_question = None;
        }
        if let Some(workspaces) = workspaces {
            self.ui.workspaces = workspaces;
            self.ui.ws_written = Some(self.capture_workspace());
            self.ui.ws_dirty = None;
        }
        let level = if notes.is_empty() {
            crate::app::Level::Info
        } else {
            crate::app::Level::Warning
        };
        let mut message = tr_f(
            "Your setup is restored: {what}.",
            &[("what", &restored_sentence(summary))],
        );
        if let Some(path) = restored.recovery_dir.as_deref() {
            message.push(' ');
            message.push_str(&tr_f(
                "Previous setup: {folder}",
                &[("folder", &path.display())],
            ));
        }
        for note in notes {
            message.push(' ');
            message.push_str(&note);
        }
        self.say(level, message);
        Ok(())
    }
}

fn write_setup(output: &Path, bytes: &[u8]) -> Result<(), String> {
    patiocnc_core::persist::write_atomic(output, bytes).map_err(|e| e.to_string())
}

/// The home folder, when the system names one.
fn dirs_home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(std::path::PathBuf::from)
}

/// The window of File → Import app setup…: what the file holds, and the button that restores it.
pub fn window(ctx: &egui::Context, app: &mut App) -> bool {
    let Some(p) = app.ui.setup_import.as_ref() else {
        return false;
    };
    let s = &p.summary;
    let mut cancel = false;
    let mut go = false;
    let file = p
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    egui::Window::new("Import app setup").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Import app setup", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        let w = crate::csd::dialog_w(520.0);
        ui.set_width(w);
        if crate::csd::dialog_header(ui, tr("Restore your app setup"), true) { cancel = true; }
        ui.add(egui::Label::new(egui::RichText::new(crate::widgets::elide_text(ui, &file, w - 8.0)).monospace().weak()));
        ui.add_space(6.0);
        crate::csd::scroll(ui, 266.0, |ui| {
            egui::Grid::new("setup_import").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(egui::RichText::new(tr("Made")).strong());
                ui.add(egui::Label::new(&s.made).wrap());
                ui.end_row();
                ui.label(egui::RichText::new(tr("Settings")).strong());
                if s.settings { ui.label(tr("your preferences and your choices")); } else { ui.weak(tr("kept as is")); }
                ui.end_row();
                ui.label(egui::RichText::new(tr("Tool libraries")).strong());
                if s.libs.is_empty() { ui.weak(tr("kept as is")); } else {
                    ui.vertical(|ui| {
                        for (name, n) in &s.libs {
                            let tools = tr_n(*n as u64, "{n} tool", "{n} tools");
                            ui.add(egui::Label::new(format!("{name} ({tools})")).wrap());
                        }
                    });
                }
                ui.end_row();
                ui.label(egui::RichText::new(tr("Machines")).strong());
                if !s.has_machines { ui.weak(tr("kept as is")); } else if s.machines.is_empty() { ui.label(tr("default machine")); } else {
                    ui.vertical(|ui| {
                        for (name, post, rack) in &s.machines {
                            let rack = if *rack == 0 { String::new() } else { format!(", {}", tr_n(*rack as u64, "{n} slot in its rack", "{n} slots in its rack")) };
                            ui.add(egui::Label::new(format!("{name} ({post}{rack})")).wrap());
                        }
                    });
                }
                ui.end_row();
                ui.label(egui::RichText::new(tr("Window layouts")).strong());
                if s.workspaces { ui.label(tr("the layout of each project")); } else { ui.weak(tr("kept as is")); }
                ui.end_row();
            });
            ui.add_space(8.0);
            let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
            ui.add(egui::Label::new(egui::RichText::new(tr("Restoring replaces the included components and keeps the previous setup in the config folder. The open project keeps its tools and machine.")).color(col)).wrap());
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(crate::theme::components::primary(ui, tr("Restore"))).clicked() || crate::csd::enter(ui) { go = true; }
                if ui.button(tr("Cancel")).clicked() { cancel = true; }
            });
        });
        ui.add_space(4.0);
    }));
    if cancel || crate::csd::escape(ctx) {
        app.ui.setup_import = None;
    }
    if go {
        app.restore_setup();
    }
    go
}

/// A sentence about what was restored: how many tool libraries and machines the file held.
pub fn restored_sentence(s: &Summary) -> String {
    let mut parts = Vec::new();
    if s.settings {
        parts.push(tr("Settings").to_string());
    }
    if !s.libs.is_empty() {
        parts.push(tr_n(
            s.libs.len() as u64,
            "{n} tool library",
            "{n} tool libraries",
        ));
    }
    if s.has_machines {
        parts.push(tr_n(
            s.machines.len().max(1) as u64,
            "{n} machine",
            "{n} machines",
        ));
    }
    if s.workspaces {
        parts.push(tr("Window layouts").to_string());
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_moment_of_the_export_is_a_date_and_a_time() {
        assert_eq!(when(0), "1970-01-01 00:00");
        assert_eq!(when(1_700_000_000), "2023-11-14 22:13");
    }

    #[test]
    fn a_summary_says_what_the_file_holds() {
        let mut b = Bundle::new();
        b.put(backup::MANIFEST, &Manifest::now("0.8.0").to_json());
        b.put(backup::SETTINGS, "{}");
        b.put(backup::TOOL_LIBS, r#"{"app":"patio-cnc-toollibs","v":1,"cur":"l","libs":[{"id":"l","name":"My tools","tools":[{"id":"t","dia":3.0,"rpm":1000,"feed":100,"plunge":50,"so":50,"pd":1}]}]}"#);
        b.put("machines/index.json", "{}");
        b.put("machines/shop/machine.json", r#"{"id":"m","name":"Shop","rapid":1000.0,"tsc":1.0,"x":300.0,"y":200.0,"z":50.0,"post":"builtin:grbl","toolTable":[{"tool_id":"t","number":1}]}"#);
        let m = Manifest::now("0.8.0");
        let s = Summary::of(&b, &m);
        assert!(s.settings);
        assert_eq!(s.libs, vec![("My tools".to_string(), 1)]);
        assert_eq!(s.machines.len(), 1);
        assert_eq!(s.machines[0].0, "Shop");
        assert_eq!(s.machines[0].2, 1, "the rack has one slot");
        assert!(!s.workspaces);
    }

    fn test_config(tag: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("patiocnc-setup-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn restores_custom_posts_libraries_and_layouts_without_changing_the_open_project() {
        use patiocnc_core::{machines, toollib, workspace::Workspace};
        let config = test_config("roundtrip");
        let mut a = App::new(None);
        a.ui.prefs = Default::default();
        a.ui.workspaces = Default::default();
        a.libs.mach_store = machines::Store::load(&config).store;
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/machines/tx35");
        let (machine, _) = machines::read_folder(&example, "tx35").unwrap();
        let package = machine.post_package.clone().unwrap();
        a.libs.machines.def = machine.id.clone();
        a.libs.machines.list = vec![machine];
        a.libs.machines_dirty = true;
        a.libs.tool_libs = toollib::ToolLibs::default();
        a.libs.tool_libs.current_mut().name = "Shop tools".into();
        a.libs.tool_libs.duplicate();
        let libraries = a.libs.tool_libs.clone();
        let layout = Workspace {
            scale: 4.0,
            offset: [15.0, -30.0],
            ops_split: true,
            ..Default::default()
        };
        a.ui.workspaces
            .remember("another-project.patio", layout.clone(), 42);
        a.ui.prefs.window = Some(crate::prefs::Win {
            w: 800.0,
            h: 600.0,
            ..Default::default()
        });
        a.ui.prefs.recent = vec!["other-computer.patio".into()];

        let output = config.join("shop.patiobackup");
        a.export_setup_to(&config, &output).unwrap();
        a.read_setup_import(output);
        let Pending {
            bundle, summary, ..
        } = a.ui.setup_import.take().unwrap();
        assert_eq!(summary.libs.len(), 2);

        let file = serde_json::from_str(include_str!(
            "../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap();
        a.doc.replace(file, "open-project.patio".into());
        let project = a.doc.data().clone();
        a.ui.prefs.number_step = Some(7.5);
        a.ui.prefs.recent = vec!["local-project.patio".into()];
        a.ui.prefs.window = Some(crate::prefs::Win {
            w: 1200.0,
            h: 900.0,
            x: Some(50.0),
            y: Some(100.0),
            maximized: true,
        });
        let (window, recent) = (a.ui.prefs.window.clone(), a.ui.prefs.recent.clone());
        a.libs.tool_libs.current_mut().name = "Unsaved library".into();
        a.libs.machines.list[0].name = "Unsaved machine name".into();
        a.libs.machines_dirty = true;
        a.ui.workspaces = Default::default();
        std::fs::write(config.join(backup::SETTINGS), "{}").unwrap();

        a.restore_setup_from(&config, bundle, &summary).unwrap();
        assert_eq!(a.libs.tool_libs.to_json(), libraries.to_json());
        let restored = a.libs.machines.get("tx35").unwrap();
        assert_eq!(restored.post_package.as_ref().unwrap().files, package.files);
        assert!(patiocnc_core::post::for_machine(restored).is_ok());
        assert_eq!(
            a.ui.workspaces.recall("another-project.patio"),
            Some(&layout)
        );
        assert_eq!(a.doc.data().tools, project.tools);
        assert_eq!(a.doc.data().ops, project.ops);
        assert_eq!(a.doc.data().machine, project.machine);
        assert_eq!(a.ui.prefs.window, window);
        assert_eq!(a.ui.prefs.recent, recent);
        assert!(a
            .ui
            .error
            .as_ref()
            .unwrap()
            .contains(&project.ops[0].p.tool));
        assert!(a
            .ui
            .error
            .as_ref()
            .unwrap()
            .contains(&project.machine.as_ref().unwrap().name));
        assert_eq!(a.ui.prefs.number_step, None);

        let retained = std::fs::read_dir(&config)
            .unwrap()
            .filter_map(Result::ok)
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("setup-replaced-")
            })
            .unwrap()
            .path();
        let unsaved = retained.join("unsaved");
        let settings: crate::prefs::Settings =
            serde_json::from_str(&std::fs::read_to_string(unsaved.join(backup::SETTINGS)).unwrap())
                .unwrap();
        assert_eq!(settings.number_step, Some(7.5));
        assert_eq!(settings.recent, recent);
        assert_eq!(settings.window, window);
        assert_eq!(
            machines::Store::load(&unsaved)
                .machines
                .get("tx35")
                .unwrap()
                .name,
            "Unsaved machine name"
        );
        let saved_libraries = toollib::ToolLibs::from_json(
            &std::fs::read_to_string(unsaved.join(backup::TOOL_LIBS)).unwrap(),
        )
        .unwrap();
        assert_eq!(saved_libraries.current().name, "Unsaved library");
        std::fs::remove_dir_all(config).unwrap();
    }

    #[test]
    fn malformed_settings_do_not_touch_disk_or_the_open_app() {
        let config = test_config("settings");
        let path = config.join(backup::SETTINGS);
        std::fs::write(&path, "{}").unwrap();
        let mut bundle = Bundle::new();
        let manifest = Manifest::now("0.8.0");
        bundle.put(backup::MANIFEST, &manifest.to_json());
        bundle.put(backup::SETTINGS, r#"{"hide_hints":"invalid"}"#);
        let mut app = App::new(None);
        let old = app.ui.prefs.clone();
        let summary = Summary::of(&bundle, &manifest);
        let input = config.join("malformed.patiobackup");
        std::fs::write(&input, bundle.to_zip().unwrap()).unwrap();
        app.read_setup_import(input);
        assert!(app.ui.setup_import.is_none());
        assert!(app.restore_setup_from(&config, bundle, &summary).is_err());
        assert_eq!(app.ui.prefs, old);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{}");
        std::fs::remove_dir_all(config).unwrap();
    }

    #[test]
    fn a_refused_machine_folder_does_not_hold_back_the_export() {
        let config = test_config("refused-machine");
        let mut app = App::new(None);
        app.libs.mach_store = patiocnc_core::machines::Store::load(&config).store;
        app.libs.machines_dirty = true;
        app.try_save_machines().unwrap();
        let old = config.join("machines/old/machine.json");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, r#"{"id":"old","name":"Old"}"#).unwrap();
        let output = config.join("setup.patiobackup");
        let left_out = app.export_setup_to(&config, &output).unwrap();
        assert!(left_out.len() == 1 && left_out[0].contains("machines/old"));
        assert!(old.is_file());
        app.read_setup_import(output);
        let read = app.ui.setup_import.take().unwrap();
        assert_eq!(read.summary.machines.len(), app.libs.machines.list.len());
        std::fs::remove_dir_all(config).unwrap();
    }

    #[test]
    fn export_reports_machine_save_failure_and_preserves_existing_output() {
        let config = test_config("save-failure");
        let mut app = App::new(None);
        app.libs.mach_store = patiocnc_core::machines::Store::load(&config).store;
        app.libs.machines_dirty = true;
        std::fs::create_dir_all(config.join("machines/index.json")).unwrap();
        let output = config.join("existing.patiobackup");
        std::fs::write(&output, "original").unwrap();
        assert!(app
            .export_setup_to(&config, &output)
            .unwrap_err()
            .contains("index.json"));
        assert_eq!(std::fs::read_to_string(output).unwrap(), "original");
        assert!(app.libs.machines_dirty);
        std::fs::remove_dir_all(config).unwrap();
    }
}
