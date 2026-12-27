//! Separate, atomic recovery copies. Active windows hold OS locks; a later process only offers abandoned copies.
use crate::app::{Action, App};
use crate::jobs::{Job, Poll};
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::load_project_with_report;
use patiocnc_core::model::{native, ProjectFile};
use patiocnc_core::persistence::Note;
use patiocnc_core::persistence::CURRENT_VERSION;
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize)]
struct Snapshot {
    format: String,
    saved: u64,
    original: String,
    project: ProjectFile,
}
/// A copy as it is read: the project is still text, so the loader reads all of it, as it reads a project file.
#[derive(Deserialize)]
struct Kept {
    format: String,
    saved: u64,
    original: String,
    project: Box<serde_json::value::RawValue>,
}
#[derive(Clone)]
pub struct Candidate {
    pub file: PathBuf,
    pub original: String,
    pub saved: u64,
    /// Why this version cannot restore it. The copy is left where it is.
    pub refused: Option<String>,
}
pub struct State {
    saved_at: Option<SystemTime>,
    failed: bool,
    dir: Option<PathBuf>,
    own: PathBuf,
    _owner: Option<File>,
    generation: Arc<Mutex<u64>>,
    job: Option<Job<Result<u64, String>>>,
    scan: Option<Job<Vec<Candidate>>>,
    hash: Option<u64>,
    next: Instant,
    armed: bool,
    adopted: Option<(PathBuf, File)>,
    pub candidates: Vec<Candidate>,
    pub open: bool,
    pub pending_error: Option<String>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            saved_at: None,
            failed: false,
            dir: None,
            own: PathBuf::new(),
            _owner: None,
            generation: Arc::new(Mutex::new(0)),
            job: None,
            scan: None,
            hash: None,
            next: Instant::now() + Duration::from_secs(30),
            armed: false,
            adopted: None,
            candidates: Vec::new(),
            open: false,
            pending_error: None,
        }
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
/// The tag of the copies written now. Earlier versions check nothing else, and would restore a project format they do not know
/// without what they do not know in it: they leave a copy with this tag alone.
const FORMAT: &str = "patio-recovery-v2";
fn lock_path(path: &Path) -> PathBuf {
    path.with_extension("lock")
}
fn lock(path: &Path) -> std::io::Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path(path))?;
    f.try_lock().map_err(std::io::Error::other)?;
    Ok(f)
}
/// The recovery copy at `path`.
fn read(path: &Path) -> Result<Kept, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let kept: Kept = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    // compat(L-PUTIA-02): a PutiaCNC recovery snapshot restores like one of PatioCNC's
    let tag = patiocnc_core::legacy::current_tag(&kept.format);
    // the first tag is read to say why a copy of an earlier version is refused
    if tag != FORMAT && tag != "patio-recovery-v1" {
        return Err("Unknown recovery format".into());
    }
    Ok(kept)
}
impl Kept {
    /// The project, with what loading changed in it.
    fn load(&self) -> Result<(ProjectFile, Vec<Note>), String> {
        load_project_with_report(self.project.get())
    }
}
fn scan(dir: &Path) -> Vec<Candidate> {
    let mut entries = Vec::new();
    if let Ok(files) = fs::read_dir(dir) {
        for entry in files.flatten() {
            let file = entry.path();
            if file.extension().is_none_or(|e| {
                e != "patio-recovery" && e != patiocnc_core::legacy::RECOVERY_EXTENSION
            }) {
                continue;
            }
            let Ok(_guard) = lock(&file) else { continue }; // active windows stay private
            if let Ok(kept) = read(&file) {
                entries.push(Candidate {
                    file,
                    refused: kept.load().err(),
                    original: kept.original,
                    saved: kept.saved,
                });
            }
        }
    }
    entries.sort_by_key(|a| std::cmp::Reverse(a.saved));
    entries
}
#[cfg(test)]
impl State {
    /// Has a copy due now.
    pub(crate) fn due(&mut self) {
        self.next = Instant::now();
    }
    /// Whether the last tick wrote one. No worker uses the folder after this.
    pub(crate) fn writes(&mut self) -> bool {
        drop(self.scan.take().map(Job::wait));
        let written = self.job.take().and_then(Job::wait);
        written.is_some_and(|w| w.is_ok()) && self.own.exists()
    }
}
impl State {
    pub fn start(dir: Option<PathBuf>, ctx: &egui::Context) -> Self {
        let mut s = Self::default();
        let Some(dir) = dir else {
            s.pending_error =
                Some(tr("Recovery copies are unavailable: no configuration folder.").into());
            return s;
        };
        let directory = dir.join("recovery");
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        s.own = directory.join(format!("{}-{unique}.patio-recovery", std::process::id()));
        match fs::create_dir_all(&directory).and_then(|_| lock(&s.own)) {
            Ok(owner) => {
                s._owner = Some(owner);
                s.dir = Some(directory.clone());
            }
            Err(e) => {
                s.pending_error = Some(tr_f(
                    "Cannot create recovery copies: {error}",
                    &[("error", &e)],
                ));
                return s;
            }
        }
        s.scan = Some(Job::spawn(ctx, "recovery-scan", move || scan(&directory)));
        s
    }
    pub fn poll(&mut self) {
        if let Some(scan) = &self.scan {
            match scan.poll() {
                Poll::Ready(candidates) => {
                    self.candidates = candidates;
                    self.open = !self.candidates.is_empty();
                    self.scan = None;
                }
                Poll::Lost => {
                    self.scan = None;
                }
                Poll::Running => {}
            }
        }
        if let Some(job) = &self.job {
            match job.poll() {
                Poll::Ready(Ok(hash)) => {
                    self.hash = Some(hash);
                    self.saved_at = fs::metadata(&self.own).and_then(|m| m.modified()).ok();
                    self.failed = false;
                    self.pending_error = None;
                    self.job = None;
                }
                Poll::Ready(Err(e)) => {
                    self.failed = true;
                    self.pending_error = Some(tr_f(
                        "Recovery copy could not be saved: {error}",
                        &[("error", &e)],
                    ));
                    self.job = None;
                }
                Poll::Lost => {
                    self.failed = true;
                    self.pending_error =
                        Some(tr("The recovery writer stopped unexpectedly.").into());
                    self.job = None;
                }
                Poll::Running => {}
            }
        }
    }
    pub fn clear(&mut self) {
        if self.dir.is_none() {
            return;
        }
        let mut generation = self.generation.lock().unwrap_or_else(|e| e.into_inner());
        *generation += 1; // invalidates any in-flight snapshot before it can commit
        self.saved_at = None;
        self.failed = false;
        self.pending_error = None;
        self.job = None;
        self.hash = None;
        self.armed = false;
        let _ = fs::remove_file(&self.own);
        if let Some((file, guard)) = self.adopted.take() {
            let _ = fs::remove_file(&file);
            drop(guard);
            let _ = fs::remove_file(lock_path(&file));
        }
        self.next = Instant::now() + Duration::from_secs(30);
    }
    /// Writes a copy when one is due; only then is `project` asked for what to write.
    #[allow(clippy::too_many_arguments)] // Periodic recovery tick taking project state and user preferences
    pub fn tick<'a>(
        &mut self,
        ctx: &egui::Context,
        project: impl FnOnce() -> Cow<'a, ProjectFile>,
        path: &str,
        modified: bool,
        enabled: bool,
        seconds: u64,
        busy: bool,
    ) {
        self.poll();
        if !modified {
            if self.armed || self.adopted.is_some() {
                self.clear();
            }
            return;
        }
        if enabled
            && self.dir.is_some()
            && !busy
            && self.job.is_none()
            && Instant::now() >= self.next
        {
            self.queue(ctx, &project(), path);
            self.next = Instant::now() + Duration::from_secs(seconds.clamp(10, 600));
        }
    }
    fn queue(&mut self, ctx: &egui::Context, project: &ProjectFile, path: &str) {
        if self.dir.is_none() {
            return;
        }
        let mut project = project.clone();
        project.v = CURRENT_VERSION;
        let snapshot = Snapshot {
            format: FORMAT.into(),
            saved: now(),
            original: path.into(),
            project,
        };
        let destination = self.own.clone();
        let guard = self.generation.clone();
        let previous = self.hash;
        let token = {
            let mut g = guard.lock().unwrap_or_else(|e| e.into_inner());
            *g += 1;
            *g
        };
        self.armed = true;
        self.job = Some(Job::spawn(
            ctx,
            "recovery-write",
            move || -> Result<u64, String> {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                // The timestamp must not cause unchanged projects to be rewritten.
                let body = serde_json::to_vec(&(&snapshot.project, &snapshot.original))
                    .map_err(|e| e.to_string())?;
                body.hash(&mut hasher);
                let hash = hasher.finish();
                if previous == Some(hash) {
                    return Ok(hash);
                }
                let bytes = serde_json::to_vec(&snapshot).map_err(|e| e.to_string())?;
                native::with_point_budget(native::MAX_LOAD_POINTS, || {
                    serde_json::from_slice::<Snapshot>(&bytes)
                })
                .map_err(|e| e.to_string())?;
                patiocnc_core::persist::write_atomic_checked(&destination, &bytes, || {
                    *guard.lock().unwrap_or_else(|e| e.into_inner()) == token
                })
                .map_err(|e| e.to_string())?;
                Ok(hash)
            },
        ));
    }
    pub fn restore(&mut self, path: &Path) -> Result<(ProjectFile, Vec<Note>), String> {
        let guard = lock(path)
            .map_err(|_| tr("This recovery copy is already open in another window.").to_string())?;
        let restored = read(path)?.load()?;
        self.clear();
        self.adopted = Some((path.to_path_buf(), guard));
        self.candidates.retain(|c| c.file != path);
        self.open = false;
        self.next = Instant::now();
        Ok(restored)
    }
    /// Stops offering the copy at `path`, which this version cannot restore. The file stays, under the name returned.
    pub fn set_aside(&mut self, path: &Path) -> Result<PathBuf, String> {
        let guard = lock(path)
            .map_err(|_| tr("This recovery copy is already open in another window.").to_string())?;
        let mut name = path.as_os_str().to_owned();
        name.push(".refused");
        let to = PathBuf::from(name);
        fs::rename(path, &to).map_err(|e| e.to_string())?;
        drop(guard);
        let _ = fs::remove_file(lock_path(path));
        self.candidates.retain(|c| c.file != path);
        Ok(to)
    }
    pub fn status(&self, modified: bool, path: &str, enabled: bool) -> String {
        if !modified {
            return tr(if path.is_empty() {
                "New project"
            } else {
                "Saved"
            })
            .into();
        }
        let detail = if !enabled {
            tr("Recovery off").to_string()
        } else if self.failed {
            tr("Recovery failed").into()
        } else if self.dir.is_none() {
            tr("Recovery unavailable").into()
        } else if self.job.is_some() {
            tr("Saving recovery copy…").into()
        } else if let Some(saved) = self.saved_at {
            tr_f(
                "Recovery copy {seconds}s ago",
                &[("seconds", &saved.elapsed().unwrap_or_default().as_secs())],
            )
        } else {
            tr("Recovery pending").into()
        };
        format!("{} · {detail}", tr("Unsaved changes"))
    }
    pub fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    pub fn prompt(&self) -> bool {
        self.open && !self.candidates.is_empty()
    }
}

pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if !app.ui.recovery.prompt() {
        return;
    }
    let mut restore = None;
    let mut aside = None;
    let mut later = false;
    egui::Area::new(egui::Id::unique("recovery_shield"))
        .movable(false)
        .order(egui::Order::Foreground)
        .fixed_pos(ctx.content_rect().min)
        .show(ctx, |ui| {
            let (r, _) =
                ui.allocate_exact_size(ctx.content_rect().size(), egui::Sense::click_and_drag());
            ui.painter()
                .rect_filled(r, 0.0, crate::theme::tokens(ctx).scrim);
        });
    let dialog_id = egui::Id::unique("recovery_dialog");
    egui::Area::new(dialog_id).order(egui::Order::Foreground).movable(false).anchor(egui::Align2::CENTER_CENTER,egui::Vec2::ZERO).show(ctx,|ui| {
      egui::Frame::popup(ui.style()).show(ui,crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(440.0));
        if crate::csd::dialog_header(ui,tr("Recover unsaved work"),true){later=true;}
        ui.label(tr("A previous session left recovery copies. Restore one as an unsaved copy; your saved project will stay untouched."));
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height(280.0).show(ui,|ui| {
            for candidate in &app.ui.recovery.candidates {
                ui.group(|ui| {
                    let name = Path::new(&candidate.original).file_name()
                        .map(|name| name.to_string_lossy()).unwrap_or_else(|| tr("Untitled").into());
                    ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate()).on_hover_text(&candidate.original);
                    ui.weak(tr_f("Recovery saved {minutes} minutes ago",&[("minutes",&(now().saturating_sub(candidate.saved)/60))]));
                    match &candidate.refused {
                        Some(why) => {
                            ui.label(why);
                            ui.weak(candidate.file.display().to_string());
                            if ui.button(tr("Do not show again")).on_hover_text(tr("Keeps the recovery copy in its folder, but no longer offers it")).clicked() {
                                aside = Some(candidate.file.clone());
                            }
                        }
                        None => if ui.button(tr("Restore copy")).clicked(){restore=Some(candidate.file.clone());}
                    }
                });
            }
        });
        ui.add_space(8.0);
        if ui.button(tr("Later")).clicked(){later=true;}
      }));
    });
    ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, dialog_id));
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        later = true;
    }
    if later {
        app.ui.recovery.open = false;
    }
    if let Some(path) = aside {
        if let Err(e) = app.ui.recovery.set_aside(&path) {
            app.say(crate::app::Level::Error, e);
        }
    }
    if let Some(path) = restore {
        app.ui.recovery.open = false;
        app.request(Action::Recover(path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temp() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "patio-recovery-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }
    fn finish(s: &mut State) {
        for _ in 0..300 {
            s.poll();
            if s.job.is_none() && s.scan.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("writer did not finish");
    }
    #[test]
    fn recovery_survives_a_crash_and_skips_active_windows() {
        let ctx = egui::Context::default();
        let directory = temp();
        let original = directory.join("job.patio");
        fs::write(&original, "saved original").unwrap();
        let mut a = State::start(Some(directory.clone()), &ctx);
        let mut project = patiocnc_core::shapes::blank_project();
        project.name = "Unsaved design".into();
        a.queue(&ctx, &project, original.to_str().unwrap());
        finish(&mut a);
        assert!(
            scan(&directory.join("recovery")).is_empty(),
            "active windows are not offered"
        );
        let snapshot = a.own.clone();
        drop(a); // OS releases its lock after a crash
        let mut b = State::start(Some(directory.clone()), &ctx);
        finish(&mut b);
        assert_eq!(b.candidates.len(), 1);
        assert!(b.prompt());
        let restored = b.restore(&snapshot).unwrap();
        assert_eq!(restored.0.name, project.name);
        assert_eq!(fs::read_to_string(&original).unwrap(), "saved original");
        b.clear();
        assert!(!snapshot.exists());
        drop(b);
        fs::remove_dir_all(directory).unwrap();
    }
    /// compat(L-PUTIA-02): a snapshot PutiaCNC left behind (old format tag, old extension) is offered and restores.
    #[test]
    fn a_putiacnc_recovery_snapshot_is_offered() {
        let directory = temp();
        fs::create_dir_all(directory.join("recovery")).unwrap();
        let mut project = patiocnc_core::shapes::blank_project();
        project.name = "From PutiaCNC".into();
        let text = serde_json::to_string(&Snapshot {
            format: "putia-recovery-v1".into(),
            saved: 1,
            original: "/home/a/sign.putia".into(),
            project,
        })
        .unwrap()
        .replace(r#""app":"patio-cnc","v":7"#, r#""app":"putia-cnc","v":2"#);
        assert!(text.contains(r#""app":"putia-cnc""#));
        let file = directory.join("recovery/1-2.putia-recovery");
        fs::write(&file, text).unwrap();
        let found = scan(&directory.join("recovery"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].refused, None);
        let project = read(&file).unwrap().load().unwrap().0;
        assert_eq!(project.name, "From PutiaCNC");
        assert_eq!(project.app, "patio-cnc");
        fs::remove_dir_all(directory).unwrap();
    }
    /// A copy this version cannot restore was offered at every start, without a way to end that. The file itself stays.
    #[test]
    fn a_refused_copy_can_be_set_aside() {
        let directory = temp();
        let folder = directory.join("recovery");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("1-2.patio-recovery");
        let project = serde_json::json!({"app": "patio-cnc", "v": 3, "name": "x", "data": {}});
        let text = serde_json::json!({"format": "patio-recovery-v1", "saved": 1, "original": "", "project": project}).to_string();
        fs::write(&file, &text).unwrap();
        let mut state = State {
            candidates: scan(&folder),
            ..State::default()
        };
        assert!(state.candidates[0].refused.is_some());
        let kept = state.set_aside(&file).unwrap();
        assert!(state.candidates.is_empty() && scan(&folder).is_empty());
        assert_eq!(fs::read_to_string(kept).unwrap(), text);
        fs::remove_dir_all(directory).unwrap();
    }
    fn snapshot_of(project: serde_json::Value) -> String {
        serde_json::json!({"format": "putia-recovery-v1", "saved": 1, "original": "", "project": project})
            .to_string()
    }
    /// compat(L-PROJ-01), compat(L-PROJ-05): a snapshot is read as a project file is, so what only its text says counts too: the air
    /// cut of the whole job, and the groups.
    #[test]
    fn a_putiacnc_recovery_snapshot_keeps_its_air_cut_and_groups() {
        let directory = temp();
        let file = directory.join("1-2.putia-recovery");
        let mut project: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/old-project/air_cut_job.project.json"
        ))
        .unwrap();
        let loops = project["data"]["loops"].as_array_mut().unwrap();
        let mut second = loops[0].clone();
        second["id"] = 99.into();
        loops.push(second);
        loops.iter_mut().for_each(|l| l["ug"] = 1.into());
        fs::write(&file, snapshot_of(project)).unwrap();
        let (f, notes) = read(&file).unwrap().load().unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert!(!f.data.ops.is_empty() && f.data.ops.iter().all(|o| o.p.air));
        assert_eq!((f.data.loops.len(), f.data.instances.len()), (0, 1));
        fs::remove_dir_all(directory).unwrap();
    }
    /// G21: a copy of another format is offered with the reason why it cannot be restored, and stays on the disk.
    #[test]
    fn a_recovery_copy_of_another_format_is_refused_and_kept() {
        let ctx = egui::Context::default();
        let directory = temp();
        fs::create_dir_all(directory.join("recovery")).unwrap();
        let mut project = serde_json::to_value(patiocnc_core::shapes::blank_project()).unwrap();
        project["v"] = 4.into();
        let file = directory.join("recovery/1-2.patio-recovery");
        fs::write(&file, snapshot_of(project)).unwrap();
        let mut s = State::start(Some(directory.clone()), &ctx);
        finish(&mut s);
        let why = s.candidates[0].refused.clone().unwrap();
        assert!(why.contains("project format 4"), "{why}");
        assert_eq!(s.restore(&file).unwrap_err(), why);
        s.clear();
        assert!(file.exists());
        drop(s);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn a_recovery_copy_keeps_curves() {
        let ctx = egui::Context::default();
        let directory = temp();
        let mut s = State::start(Some(directory.clone()), &ctx);
        let mut project = patiocnc_core::shapes::blank_project();
        let mut l = patiocnc_core::model::LoopData::default();
        let c = patiocnc_core::curve::Contour::new([0.0, 0.0])
            .line([10.0, 0.0])
            .arc([0.0, 0.0], 1.0)
            .close()
            .unwrap();
        l.set_native(c, None).unwrap();
        project.data.loops.push(l);
        // and the types of their nodes
        use patiocnc_core::curve::NodeType::{Corner, Smooth, Symmetric};
        let c = patiocnc_core::curve::Contour::new([0.0, 30.0])
            .cubic([5.0, 40.0], [10.0, 30.0], [20.0, 30.0])
            .cubic([30.0, 30.0], [40.0, 30.0], [40.0, 40.0])
            .cubic([40.0, 45.0], [45.0, 50.0], [50.0, 60.0])
            .with_types(vec![Corner, Symmetric, Smooth, Corner])
            .unwrap();
        let mut l = patiocnc_core::model::LoopData::default();
        l.set_native(c.clone(), None).unwrap();
        project.data.loops.push(l);
        s.queue(&ctx, &project, "");
        finish(&mut s);
        let written: serde_json::Value =
            serde_json::from_slice(&fs::read(&s.own).unwrap()).unwrap();
        assert_eq!(written["project"]["v"], CURRENT_VERSION);
        let back = read(&s.own).unwrap().load().unwrap().0.data.loops;
        assert!(back[0].is_native());
        assert_eq!(back[1].native().unwrap().contour(), &c);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn status_reports_only_successfully_written_recovery() {
        let ctx = egui::Context::default();
        let directory = temp();
        let mut s = State::start(Some(directory.clone()), &ctx);
        assert_eq!(s.status(false, "example.patio", true), "Saved");
        assert!(s.status(true, "", true).contains("pending"));
        s.queue(&ctx, &patiocnc_core::shapes::blank_project(), "");
        finish(&mut s);
        assert!(s.status(true, "", true).contains("Recovery copy"));
        assert!(s.status(true, "", false).contains("off"));
        s.clear();
        assert!(s.saved_at.is_none());
        drop(s);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn restoring_is_guarded_and_keeps_the_copy_until_a_deliberate_save() {
        let ctx = egui::Context::default();
        let directory = temp();
        let mut source = State::start(Some(directory.clone()), &ctx);
        let mut project = patiocnc_core::shapes::blank_project();
        project.name = "Recovered copy".into();
        source.queue(&ctx, &project, "/never-overwrite.patio");
        finish(&mut source);
        let snapshot = source.own.clone();
        drop(source);
        let mut app = App::new(None);
        app.ui.recovery = State::start(Some(directory.clone()), &ctx);
        finish(&mut app.ui.recovery);
        app.doc.mark_dirty();
        app.request(Action::Recover(snapshot.clone()));
        assert!(app.ui.pending.is_some());
        assert_ne!(app.doc.file().name, project.name);
        let action = app.ui.pending.take().unwrap();
        app.perform(action);
        assert_eq!(app.doc.file().name, project.name);
        assert!(app.doc.path().is_empty());
        assert!(app.doc.dirty());
        assert!(snapshot.exists());
        assert_eq!(app.canvas.mode, crate::app::Mode::Select);
        app.ui.recovery.clear();
        assert!(!snapshot.exists());
        drop(app);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn save_or_new_project_invalidates_a_pending_writer() {
        let ctx = egui::Context::default();
        let directory = temp();
        let mut s = State::start(Some(directory.clone()), &ctx);
        s.queue(&ctx, &patiocnc_core::shapes::blank_project(), "");
        s.clear();
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            !s.own.exists(),
            "a late worker must not resurrect a recovery file after Save"
        );
        // Incomplete temporary files and malformed files never become offered projects.
        fs::write(directory.join("recovery/broken.patio-recovery"), "broken").unwrap();
        fs::write(directory.join("recovery/unfinished.pending-1"), "broken").unwrap();
        assert!(scan(&directory.join("recovery")).is_empty());
        drop(s);
        fs::remove_dir_all(directory).unwrap();
    }
    /// An app whose project has a group (a rectangle and a circle in it) and one more shape, with recovery copies due at once.
    fn app_with_group(
        ctx: &egui::Context,
        directory: &Path,
    ) -> (App, patiocnc_core::ids::ObjectId) {
        use patiocnc_core::shapes::{new_circle, new_rect};
        let mut app = App::new(None);
        app.ui.recovery = State::start(Some(directory.to_path_buf()), ctx);
        finish(&mut app.ui.recovery);
        app.ui.step = patiocnc_core::workflow::Step::Design;
        app.edit(None, |d| {
            d.loops = vec![
                new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None),
                new_circle([20.0, 20.0], 2.0, None),
                new_rect([80.0, 10.0], [90.0, 20.0], 0.0, None),
            ];
            patiocnc_core::ids::normalize(d);
        });
        let ids = |app: &App| -> Vec<_> { app.doc.data().loops.iter().map(|l| l.id).collect() };
        app.doc
            .set_selection(ids(&app)[..2].iter().copied().collect());
        app.make_part_from_selection();
        let inst = app.selected_instance().expect("the group");
        (app, inst)
    }
    /// The recovery copy the app writes now, as the next session reads it.
    fn copy_of(app: &mut App, ctx: &egui::Context) -> patiocnc_core::model::ProjectData {
        app.ui.theme_checked = Instant::now();
        app.ui.recovery.next = Instant::now();
        app.housekeeping(ctx);
        finish(&mut app.ui.recovery);
        assert!(app.ui.recovery.own.exists(), "a copy was written");
        read(&app.ui.recovery.own).unwrap().load().unwrap().0.data
    }
    #[test]
    fn a_copy_is_written_while_a_group_is_open_and_holds_the_edits_so_far() {
        let ctx = egui::Context::default();
        let directory = temp();
        let (mut app, inst) = app_with_group(&ctx, &directory);
        let before = app.doc.data().clone();
        app.enter_part_edit(inst);
        // opened only: the project as it is
        assert_eq!(copy_of(&mut app, &ctx).parts, before.parts);
        let hole = app.doc.data().loops[1].id;
        app.doc.set_selection([hole].into_iter().collect());
        app.nudge(5.0, 0.0);
        // and a drag that is still open
        let sel = app.doc.selection().clone();
        let r = patiocnc_core::commands::drag_selection(&mut app.doc, &sel, 0.0, 3.0);
        app.command(r);
        let (session, ver) = (app.doc.data().clone(), app.doc.edit_ver());
        let steps = app.doc.history().undo_len();
        let saved = copy_of(&mut app, &ctx);
        // the editor is as it was: open, the same drawing, the same steps, the drag still open
        assert!(app.part_editing() && app.doc.in_continuous());
        assert_eq!((app.doc.data(), app.doc.edit_ver()), (&session, ver));
        assert_eq!(app.doc.history().undo_len(), steps);
        // the session ends without another word
        let file = app.ui.recovery.own.clone();
        // what Done would have written, to compare with
        assert!(app.finish_part_edit());
        let done = app.doc.data().clone();
        assert_ne!(done.parts, before.parts);
        assert_eq!(
            (&saved.parts, &saved.instances),
            (&done.parts, &done.instances)
        );
        drop(app);
        let mut next = App::new(None);
        next.ui.recovery = State::start(Some(directory.clone()), &ctx);
        finish(&mut next.ui.recovery);
        assert_eq!(next.ui.recovery.candidates.len(), 1, "it is offered");
        next.perform(Action::Recover(file));
        let d = next.doc.data();
        assert_eq!(d.parts, done.parts, "the edit is back");
        assert_eq!((&d.loops, &d.instances), (&done.loops, &done.instances));
        assert!(next.doc.dirty());
        drop(next);
        fs::remove_dir_all(directory).unwrap();
    }
    /// An edit that cannot be written back (here the open group is gone from the project) leaves the project from before the editor.
    #[test]
    fn a_copy_of_edits_that_cannot_be_written_back_is_the_project_from_before() {
        let ctx = egui::Context::default();
        let directory = temp();
        let (mut app, inst) = app_with_group(&ctx, &directory);
        let before = app.doc.data().clone();
        app.enter_part_edit(inst);
        let all = app.doc.data().loops.iter().map(|l| l.id).collect();
        app.doc.set_selection(all);
        app.nudge(5.0, 0.0);
        app.canvas.part_edit.as_mut().unwrap().instance = patiocnc_core::ids::ObjectId::NONE;
        let saved = copy_of(&mut app, &ctx);
        assert_eq!((&saved.parts, &saved.loops), (&before.parts, &before.loops));
        assert!(app.part_editing());
        drop(app);
        fs::remove_dir_all(directory).unwrap();
    }
    /// After a refused Done the copy is the project from before the editor: the edits are in the editor only, all of them, until the
    /// one that was refused is undone.
    #[test]
    fn a_copy_after_a_refused_done_is_the_project_from_before_until_the_cause_is_undone() {
        use patiocnc_core::{ids::fresh, nesting::MAX_GROUP_DEPTH, parts};
        let ctx = egui::Context::default();
        let directory = temp();
        let (mut app, inst) = app_with_group(&ctx, &directory);
        let before = app.doc.data().clone();
        app.enter_part_edit(inst);
        let hole = app.doc.data().loops[1].id;
        app.doc.set_selection([hole].into_iter().collect());
        app.nudge(5.0, 0.0);
        // as many groups in each other as a project can hold: one more round them is too many
        app.edit(None, |d| {
            parts::make_part(d, &[hole].into(), "").unwrap();
            let placed = d.instances[0].clone();
            for _ in 1..MAX_GROUP_DEPTH {
                let (part, child) = (fresh(d), fresh(d));
                let mut round = d.parts[0].clone();
                (round.id, round.loops) = (part, vec![]);
                let mut inner = placed.clone();
                (inner.id, inner.part) = (child, d.instances[0].part);
                round.children = vec![inner];
                d.instances[0].part = part;
                d.parts.push(round);
            }
        });
        let drawn = app.doc.data().clone();
        assert!(!app.finish_part_edit());
        let saved = copy_of(&mut app, &ctx);
        assert_eq!(
            (&saved.parts, &saved.instances, &saved.loops),
            (&before.parts, &before.instances, &before.loops)
        );
        assert!(app.part_editing() && *app.doc.data() == drawn);
        app.do_undo_drawing();
        let saved = copy_of(&mut app, &ctx);
        assert!(app.finish_part_edit());
        assert_ne!(saved.parts, before.parts, "the move of the hole is in it");
        assert_eq!(saved.parts, app.doc.data().parts);
        drop(app);
        fs::remove_dir_all(directory).unwrap();
    }
}
