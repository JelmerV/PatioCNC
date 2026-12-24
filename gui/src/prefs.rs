//! What the app remembers between runs (settings.json in the config folder): window size and place,
//! which panels are open, view options, the folders last used and the recent files.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Win {
    pub w: f32,
    pub h: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub maximized: bool,
}

/// Every field is optional: a missing one means "keep the app's own default".
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Settings {
    pub update_check: bool,
    pub operation_presets: Vec<patiocnc_core::op_presets::Preset>,
    pub number_step: Option<f64>,
    pub selection_anchor: Option<usize>,
    pub angle_step: Option<f64>,
    pub feed_step: Option<f64>,
    pub rpm_step: Option<f64>,
    pub autosave_enabled: Option<bool>,
    pub autosave_seconds: Option<u64>,
    pub rounded_rectangles: bool,
    pub rect_radius: Option<f64>,
    pub display_dpi: Option<f64>,
    pub split_vertical: bool,
    pub toolpath_opacity: Option<f32>,
    pub sidebar_collapsed: Vec<String>,
    /// The navigation hints at the bottom of the 2D and 3D views are hidden (Preferences, Appearance).
    pub hide_hints: bool,
    /// The explanatory sentences in the operation cards are hidden (Preferences, Appearance).
    pub hide_card_notes: bool,
    /// The operation cards show their advanced options (helical entry, clearing, lead-in, air cut, pause, own feeds ...).
    pub op_advanced: bool,
    /// The language of the interface: "auto" (the system's), or a code such as "en" or "it".
    pub language: Option<String>,
    /// The colour theme: "system" (the desktop's), "light" or "dark".
    pub theme: Option<String>,
    /// Where the accent and surfaces come from: "patiocnc" (the default) or "desktop" (the desktop's accent on grey surfaces).
    pub colours: Option<String>,
    /// Use the desktop's UI and monospace fonts instead of the bundled Inter and IBM Plex Mono (default false).
    pub desktop_fonts: Option<bool>,
    /// Usage recording is off (Preferences, Privacy): it is on unless the person turned it off (`docs/plans/usage.md`).
    pub usage_off: bool,
    /// The setup assistant was finished or skipped (absent in settings saved by older versions).
    pub setup_done: Option<bool>,
    pub window: Option<Win>,
    pub show_left: Option<bool>,
    pub show_right: Option<bool>,
    /// Custom unscaled widths of the left and right side panels (absent when at the default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_width: Option<f32>,
    pub export_tab: Option<String>,
    pub grid_on: Option<bool>,
    pub snap_on: Option<bool>,
    pub osnap_on: Option<bool>,
    pub snap_mm: Option<f64>,
    pub show_toolpath: Option<bool>,
    pub show_rapids: Option<bool>,
    pub show_machine_area: Option<bool>,
    pub show_rulers: Option<bool>,
    pub show_axes: Option<bool>,
    pub show_badges: Option<bool>,
    pub alignment_guides: Option<bool>,
    pub show_cut_cues: Option<bool>,
    pub show_clamps: Option<bool>,
    pub text_sections: Option<Vec<String>>,
    /// Lengths shown in inches.
    pub display_in: Option<bool>,
    pub fractions_in: Option<bool>,
    /// Decimals of a typical length field in inches (2 to 5) and the smallest fraction of an inch (16, 32, 64 or 128).
    pub inch_decimals: Option<usize>,
    /// Decimals shown by a typical length field in millimetres (0 to 3; 2 when not set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mm_decimals: Option<usize>,
    pub fraction_denom: Option<u32>,
    /// Speed unit of the tool library window when the lengths are shown in mm.
    pub tool_speed_idx: Option<usize>,
    /// The same when the lengths are shown in inches.
    pub tool_speed_idx_in: Option<usize>,
    /// How the export window splits the program: "one", "tool" or "operation".
    pub export_split: Option<String>,
    pub dir_project: Option<String>,
    pub dir_svg: Option<String>,
    pub dir_gcode: Option<String>,
    /// Imported SVG and DXF drawings keep their lines, arcs and curves as curve shapes (Preferences, Import). Absent means
    /// on, the default since the native curves sprint (CV4b); `false` is the person's choice to import polylines as before.
    /// No build before CV4b wrote this key, so an older settings file reads as on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_curves: Option<bool>,
    /// The folder machine files (`.patiomachine`) were last exported to or imported from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir_machine: Option<String>,
    /// The last settings of the bitmap trace dialog (the width is not kept: it depends on the picture and the stock).
    pub trace: Option<patiocnc_core::bitmap::Opts>,
    /// Which way is up when importing a 3D model, per file type.
    pub model_orient_obj: Option<patiocnc_core::relief::Orient>,
    pub model_orient_stl: Option<patiocnc_core::relief::Orient>,
    /// Tool list groups the user opened or closed: "<library id>|<unit>" and "<library id>|<unit>|<type>" -> open.
    pub tool_groups: std::collections::BTreeMap<String, bool>,
    /// Colours the user added to the colour picker's palette ("#RRGGBB").
    pub custom_colors: Vec<String>,
    pub recent: Vec<String>,
}

pub const MAX_RECENT: usize = 10;

fn path() -> Option<PathBuf> {
    crate::toolmgr::config_dir().map(|d| d.join("settings.json"))
}

/// True when a settings file exists, i.e. the app has run before.
pub fn exists() -> bool {
    path().is_some_and(|p| p.is_file())
}

/// The stored settings, or the defaults when there are none. A settings file that cannot be read is set aside, never overwritten
/// (`persist::read_config`), and a note says where it went ([`take_notes`]).
pub fn load() -> Settings {
    let Some(p) = path() else {
        return Settings::default();
    };
    read_config(&p, |s| serde_json::from_str(s).map_err(|e| e.to_string())).unwrap_or_default()
}

/// Notes about config files that could not be read and were set aside, for the app to show once it runs.
static NOTES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Reads a config file with `persist::read_config`: `None` when it is missing or unreadable, and in the second case a note.
pub fn read_config<T>(
    p: &std::path::Path,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> Option<T> {
    match patiocnc_core::persist::read_config(p, parse) {
        Ok(v) => v,
        Err(e) => {
            if let Ok(mut n) = NOTES.lock() {
                n.push(e.note());
            }
            None
        }
    }
}

/// The notes [`read_config`] made since the last call.
pub fn take_notes() -> Vec<String> {
    NOTES
        .lock()
        .map(|mut n| std::mem::take(&mut *n))
        .unwrap_or_default()
}

pub fn save(s: &Settings) {
    if let Some(p) = path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(j) = serde_json::to_string_pretty(s) {
            let _ = patiocnc_core::persist::write_atomic(&p, j.as_bytes());
        }
    }
}

/// Change one thing in the stored settings without touching the rest.
pub fn modify(f: impl FnOnce(&mut Settings)) {
    let mut s = load();
    f(&mut s);
    save(&s);
}

/// The folder of a file path. Whether it is still there is looked up when a dialog opens in it ([`StartDir`]).
pub fn dir_of(p: &std::path::Path) -> Option<String> {
    p.parent()
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.display().to_string())
}

/// The name of the worker thread a file dialog runs on (`App::spawn_dialog`).
pub const DIALOG_THREAD: &str = "file-dialog";

/// The folders a file dialog may open in, best first. Looking whether a folder still exists can take many seconds when it is on
/// a network share or drive that does not answer, so the list is made on the UI thread and only looked up by the dialog's worker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartDir(Vec<PathBuf>);

impl StartDir {
    /// Next best: a remembered folder, when there is one.
    pub fn or(mut self, d: &Option<String>) -> Self {
        self.0.extend(d.as_ref().map(PathBuf::from));
        self
    }

    /// Next best: a folder known by its path.
    pub fn or_path(mut self, d: Option<PathBuf>) -> Self {
        self.0.extend(d);
        self
    }

    /// Next best: the folder `file` is in (none for a project that was never saved).
    pub fn or_folder_of(self, file: &str) -> Self {
        let dir = std::path::Path::new(file)
            .parent()
            .filter(|d| !d.as_os_str().is_empty());
        self.or_path(dir.map(std::path::Path::to_path_buf))
    }

    /// The first folder that exists. Only for the dialog's worker thread: it may block.
    pub fn find(self) -> Option<PathBuf> {
        debug_assert_eq!(
            std::thread::current().name(),
            Some(DIALOG_THREAD),
            "looking for a folder may block for seconds: do it on the dialog's worker"
        );
        self.0.into_iter().find(|p| p.is_dir())
    }
}

/// Whether imported drawings keep their curves: on unless the person turned it off.
pub fn keep_curves(s: &Settings) -> bool {
    s.import_curves.unwrap_or(true)
}

/// The import options the settings ask for.
pub fn import_options(s: &Settings) -> patiocnc_core::imports::Options {
    patiocnc_core::imports::Options {
        keep_curves: keep_curves(s),
    }
}

/// Puts `path` first in the recent list (no duplicates, at most `MAX_RECENT`).
pub fn push_recent(list: &mut Vec<String>, path: &str) {
    // the full path is worked out without the disk: it may not answer
    let abs = patiocnc_core::workspace::key(path);
    list.retain(|p| *p != abs);
    list.insert(0, abs);
    list.truncate(MAX_RECENT);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The folders are only looked up on the dialog's worker: the first that exists wins, and gone ones are passed over.
    #[test]
    fn a_dialog_opens_in_the_first_folder_that_exists() {
        let there = std::env::temp_dir();
        let dir = StartDir::default()
            .or(&None)
            .or(&Some("/no/such/share".into()))
            .or_folder_of("")
            .or_folder_of(&there.join("a.patio").display().to_string());
        let look = |dir: StartDir| {
            crate::jobs::Job::spawn(
                &eframe::egui::Context::default(),
                DIALOG_THREAD,
                move || dir.find(),
            )
            .wait()
            .expect("the worker answers")
        };
        assert_eq!(look(dir), Some(there));
        assert_eq!(look(StartDir::default().or_folder_of("")), None);
    }

    /// Looking a folder up on the UI thread froze the window for as long as a network drive took to answer.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "do it on the dialog's worker")]
    fn a_folder_is_never_looked_up_on_the_ui_thread() {
        StartDir::default().find();
    }

    #[test]
    fn old_and_partial_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"update_check": true}"#).unwrap();
        assert!(s.update_check && s.window.is_none() && s.recent.is_empty());
        let s: Settings =
            serde_json::from_str(r#"{"window":{"w":1200.0,"h":700.0},"future_key":1}"#).unwrap();
        assert_eq!(s.window.unwrap().w, 1200.0);
        assert!(serde_json::from_str::<Settings>("not json").is_err());
    }

    #[test]
    fn curve_keeping_import_is_on_unless_turned_off() {
        // a settings file from before CV4b has no key: curves are kept, and saving writes no key for it
        let s: Settings = serde_json::from_str(r#"{"update_check": true}"#).unwrap();
        assert_eq!(s.import_curves, None);
        assert!(keep_curves(&s) && import_options(&s).keep_curves);
        assert!(!serde_json::to_string(&s).unwrap().contains("import_curves"));
        // an explicit choice is kept either way, and survives a save
        for on in [false, true] {
            let s: Settings =
                serde_json::from_str(&format!(r#"{{"import_curves": {on}}}"#)).unwrap();
            assert_eq!(keep_curves(&s), on);
            let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(back.import_curves, Some(on));
        }
    }

    #[test]
    fn round_trip_and_recent_list() {
        let mut s = Settings {
            snap_mm: Some(0.5),
            show_left: Some(false),
            left_width: Some(310.0),
            right_width: Some(420.0),
            export_tab: Some("gcode".into()),
            ..Default::default()
        };
        s.window = Some(Win {
            w: 1000.0,
            h: 600.0,
            x: Some(10.0),
            y: None,
            maximized: true,
        });
        let t: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(s, t);
        let empty = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!empty.contains("left_width") && !empty.contains("right_width"));
        let mut r = vec![];
        for i in 0..14 {
            push_recent(&mut r, &format!("/nonexistent/p{i}.json"));
        }
        assert_eq!(r.len(), MAX_RECENT);
        assert_eq!(r[0], "/nonexistent/p13.json");
        push_recent(&mut r, "/nonexistent/p10.json");
        assert_eq!(r[0], "/nonexistent/p10.json");
        assert_eq!(r.iter().filter(|p| p.ends_with("p10.json")).count(), 1);
    }
}
