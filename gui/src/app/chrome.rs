//! Window chrome state owned by `App.ui`: preferences, workspaces, theme, side panels, 3D view state,
//! banners/notes, display units, open modal windows, and lifecycle flags.
use crate::app::{session, Action, Dlg, ExportTab, Level, NoteUntil, Step};
use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;
use std::collections::BTreeSet;

/// Which of the app's own windows are open. Every field is a window (or the confirmation before one), and they are
/// grouped because they are opened, closed and tested by the same kind of code — the menu, the shortcuts, the window
/// itself — and because a flat list of twelve `*_open` flags in `Chrome` reads as noise between the preferences and the
/// job state.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Windows {
    /// The export window (how to split the program).
    pub export: bool,
    /// The question before an export (`checkui::gate`). The export window waits behind it when it was asked from there.
    pub export_warn: bool,
    /// The warnings list.
    pub checks: bool,
    /// The window with the estimated time split by operation.
    pub time: bool,
    /// The History window (Edit → History…).
    pub history: bool,
    /// The comparison with the saved version is open.
    pub compare: bool,
    pub shortcuts: bool,
    pub about: bool,
    /// The Preferences window is open.
    pub prefs: bool,
    pub tools: bool,
    pub machines: bool,
    /// The "Test post" window of the selected machine.
    pub test_post: bool,
}

impl Windows {
    /// Esc closes the read-only windows, which have no edit to cancel, and the managers, whose changes are kept as they are made.
    pub fn dismiss_info(&mut self, ctx: &eframe::egui::Context, id: eframe::egui::Id) {
        use eframe::egui;
        // Window::new hashes the optional text of its title atoms.
        let window = |title: &str| egui::Id::unique(Some(title));
        for (its, open) in [
            (window("Keyboard shortcuts"), &mut self.shortcuts),
            (crate::checkui::list::id(), &mut self.checks),
            (window("Compare with saved"), &mut self.compare),
            (window("About PatioCNC"), &mut self.about),
            (window("Estimated time"), &mut self.time),
        ] {
            if *open
                && id == its
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                *open = false;
                return;
            }
        }
        // these have something to finish as they close, so they close by their own header; Esc in a text field leaves the field first
        let managers = [
            "Tool library",
            "Add a ready-made library",
            "Machines",
            "Preferences",
            "History",
            "Check for updates",
        ];
        if managers.iter().any(|title| id == window(title))
            && !crate::canvas::left_text_field(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            crate::csd::close_dialog(ctx, id);
        }
    }
}

pub struct Chrome {
    // Preferences & workspaces
    /// What is remembered between runs: the live values and what is on disk.
    pub prefs: crate::prefs::Settings,
    pub prefs_saved: crate::prefs::Settings,
    /// The saved window state still being applied at start (see `sync_prefs`).
    pub win_restore: Option<session::WinRestore>,
    /// Which of the recent projects (`prefs.recent`) are gone, for the File menu.
    pub recent_files: crate::recent::RecentFiles,
    /// The window arrangement of each project (`patiocnc_core::workspace`), what was last written for the open one and since when it differs.
    pub workspaces: patiocnc_core::workspace::Store,
    pub ws_written: Option<patiocnc_core::workspace::Workspace>,
    pub ws_dirty: Option<std::time::Instant>,

    // Theme
    pub desktop: crate::theme::Desktop,
    pub theme: crate::theme::Theme,
    pub theme_checked: std::time::Instant,
    pub theme_job: Option<crate::jobs::Job<crate::theme::Desktop>>,
    /// The Preferences choice of theme: "system", "light" or "dark".
    pub theme_mode: String,

    /// Operations' Arrange toggle: shapes can be moved there while it is on (`workflow::canvas_policy`).
    pub arrange: bool,

    // Layout, panels & 3D view
    pub show_left: bool,
    pub show_right: bool,
    /// Unscaled side panel widths (before `theme::text_scale`).
    pub left_width: f32,
    pub right_width: f32,
    pub placement: crate::frame::Placement,
    /// A temporary subject, scoped to the current step. Never written to the project.
    pub inspector: Option<(Step, crate::panels::Subject)>,
    /// The step of the workflow (`Design`, `Operations`, `Export`): it decides the side panels and the central view.
    pub step: Step,
    /// The 3D preview beside or below the drawing in `Operations`.
    pub ops_split: bool,
    /// The tab of the Job summary.
    pub export_tab: ExportTab,
    pub v3: crate::view3d::State,
    /// Operations to fold in the inspector, from a restored workspace or a screenshot scene: the navigator folds their
    /// sections on its next frame and empties this (ids; not saved in the project).
    pub collapsed: BTreeSet<OperationId>,
    /// Operations selected together (Ctrl+click on their headers) to edit their shared settings at once (ids; not saved).
    pub op_sel: BTreeSet<OperationId>,
    /// The operation whose toolpath was clicked: the list shows its row in the next frame.
    pub op_reveal: Option<OperationId>,

    // Banners, status & system info
    pub error: Option<String>,
    /// Unread main-thread crash report from the previous run (`crash.rs`).
    pub crash_report: Option<std::path::PathBuf>,
    /// The level of the banner message; it counts only while `error` still holds exactly that text, otherwise the message is an error.
    pub banner_level: Option<(Level, String)>,
    /// The banner says why an action was blocked, for as long as this holds.
    pub blocked: Option<crate::app::blocked::Blocked>,
    /// A message for the status bar, taken (and shown for a few seconds) the next time it is drawn.
    pub note: Option<String>,
    /// Preview actions are valid only for the revision and selection just imported.
    pub import_offers: Option<super::import::NextSteps>,
    /// The document version that the message tells of a change to, for its Undo button.
    pub undo_offer: Option<u64>,
    /// The document version that a message without that button is about: it goes with the next edit as well.
    pub true_at: Option<u64>,
    /// What the last size typed for a sheet said.
    pub board_told: Option<super::sheets::BoardTold>,
    /// Sentences of the banner that describe the state of a drawing, with the condition that makes each obsolete: they leave the
    /// banner as soon as the problem is fixed.
    pub notes: Vec<(NoteUntil, String)>,
    /// The corner radius (mm) typed last and for which shapes, until its gesture ends ([`App::say_radius_held`]).
    pub radius_typed: Option<(Selection, f64)>,
    /// The operations that had no shapes after the last change (so the status bar mentions each one only once).
    pub empty_ops: Vec<OperationId>,
    /// Set by a right-click on the drawing; the next frame treats it as the Esc key.
    pub esc_request: bool,
    /// An action asked for from a field, for the next frame, and the text field that gets the keyboard back then
    /// (`App::save_from_field`).
    pub after_field: Option<(super::actions::ActionId, Option<egui::Id>)>,
    pub last_title: String,
    /// The OpenGL renderer and version, read once from the first frame (for Help > About > Copy system info).
    pub gl_info: String,
    /// What the usage journal's header says about the window, as of the last frame (the exit has no frame to ask).
    pub usage_info: Option<crate::usage::Info>,
    /// Help → Usage data.
    pub usage: crate::usageui::State,

    // Units & display preferences
    pub imperial: bool,
    /// Lengths are shown (and typed) in inches; stored values stay in mm.
    pub disp_in: bool,
    /// Inch fields show fractions of an inch (3/16) where the value is one to 1/64.
    pub frac_in: bool,
    /// Decimals of a typical length field in inches, and the smallest fraction of an inch (see `widgets::set_inch_precision`).
    pub inch_dec: usize,
    /// Decimals shown by a typical length field in millimetres (Preferences).
    pub mm_dec: usize,
    pub frac_den: u32,
    /// The display units the grid size was last set for (see `sync_grid_units`).
    pub grid_units_in: Option<bool>,
    /// Preferences: the navigation hints under the 2D and 3D views are shown.
    pub show_hints: bool,
    /// Preferences: the explanatory sentences in the operation cards are shown.
    pub show_card_notes: bool,
    /// The operation cards show their advanced options (Preferences file `op_advanced`; the toggle in any card switches it for all).
    pub show_op_advanced: bool,
    /// Speed unit (index into `SPEED_UNITS`) of the tool library window and the custom feeds block: one for each view of the lengths (mm, in).
    pub tool_speed_mm: usize,
    pub tool_speed_in: usize,

    // Dialogs & app lifecycle
    pub pending: Option<Action>,
    /// A file dialog running on its own thread (so the window keeps answering the compositor).
    pub dlg: Option<Dlg>,
    /// The files being read and written on worker threads.
    pub file_work: super::file_work::FileWork,
    /// The project file that was opened, when PutiaCNC saved it.
    pub putia_file: Option<String>,
    /// Action to carry on with once the project is saved.
    pub after_save: Option<Action>,
    pub quit_ok: bool,
    pub want_quit: bool,
    /// Which of the app's windows are open.
    pub win: Windows,
    /// How the exported program is split, and the program with its warnings that the person already said "Export anyway" to (a hash, see
    /// `checks_key`). These belong to the export window but outlive it, so they stay here.
    pub export_split: patiocnc_core::split::Split,
    /// Which sheets are not ticked in the export window. All are when it opens.
    pub export_ticks: crate::exportui::ticks::Ticks,
    pub export_ack: Option<u64>,
    /// The warning picked in the list: drawn larger in the 3D preview.
    pub check_sel: Option<usize>,
    /// The question before deleting shapes that operations cut (the selection it is about), see `delask.rs`.
    pub delete_ask: Option<Selection>,
    /// The question before moving shapes to a layer whose operations would cut them (see `layers.rs`).
    pub layer_ask: Option<crate::layers::LayerAsk>,
    pub commands: crate::commands::State,
    pub setup: crate::setup::Wizard,
    pub tour: crate::tour::Tour,
    pub updater: crate::update::Updater,
    pub recovery: crate::recovery::State,
    /// A setup backup read and waiting in the import window (File → Import app setup…).
    pub setup_import: Option<crate::backup::Pending>,
}

impl Chrome {
    pub fn new() -> Self {
        let desktop = crate::theme::read_desktop();
        let theme = crate::theme::for_mode("system", crate::theme::Colours::Brand, &desktop);
        Self {
            prefs: Default::default(),
            prefs_saved: Default::default(),
            win_restore: None,
            recent_files: Default::default(),
            workspaces: crate::wsui::load(),
            ws_written: None,
            ws_dirty: None,

            desktop,
            theme,
            theme_checked: std::time::Instant::now(),
            theme_job: None,
            theme_mode: "system".into(),

            arrange: false,
            show_left: true,
            show_right: true,
            left_width: crate::LEFT_W,
            right_width: crate::RIGHT_W,
            placement: crate::frame::Placement::docked(),
            inspector: None,
            step: Step::Design,
            ops_split: false,
            export_tab: ExportTab::Export,
            v3: Default::default(),
            collapsed: BTreeSet::new(),
            op_sel: BTreeSet::new(),
            op_reveal: None,

            error: None,
            crash_report: crate::toolmgr::config_dir()
                .and_then(|d| crate::crash::pending_report(&d)),
            banner_level: None,
            note: None,
            import_offers: None,
            undo_offer: None,
            true_at: None,
            board_told: None,
            notes: Vec::new(),
            radius_typed: None,
            empty_ops: Vec::new(),
            esc_request: false,
            after_field: None,
            last_title: String::new(),
            gl_info: String::new(),
            usage_info: None,
            usage: Default::default(),

            imperial: false,
            disp_in: false,
            frac_in: false,
            inch_dec: 4,
            mm_dec: 2,
            frac_den: 64,
            grid_units_in: None,
            show_hints: true,
            show_card_notes: true,
            show_op_advanced: false,
            tool_speed_mm: 0,
            tool_speed_in: 3,

            pending: None,
            blocked: None,
            dlg: None,
            file_work: super::file_work::FileWork::new(),
            putia_file: None,
            after_save: None,
            quit_ok: false,
            want_quit: false,
            win: Default::default(),
            export_split: Default::default(),
            export_ticks: Default::default(),
            export_ack: None,
            check_sel: None,
            delete_ask: None,
            layer_ask: None,
            commands: Default::default(),
            setup: Default::default(),
            tour: Default::default(),
            updater: crate::update::Updater::new(),
            recovery: Default::default(),
            setup_import: None,
        }
    }

    /// Shows `msg` in the banner at the given level.
    pub fn say(&mut self, level: Level, msg: String) {
        // the level and the action running now, never the text
        crate::usage::record(patiocnc_core::usage::Event::Message {
            level: match level {
                Level::Error => patiocnc_core::usage::Level::Error,
                Level::Warning => patiocnc_core::usage::Level::Warning,
                Level::Info => patiocnc_core::usage::Level::Info,
            },
            action: crate::usage::current_action(),
        });
        if level == Level::Error {
            self.file_work.stay_open();
            // nor does it close after the save that is still under way
            self.after_save.take_if(|a| matches!(a, Action::Quit));
        }
        self.import_offers = None;
        (self.undo_offer, self.true_at) = (None, None);
        self.banner_level = Some((level, msg.clone()));
        self.error = Some(msg);
    }

    /// The level of the message now in the banner.
    pub fn banner_level_now(&self) -> Level {
        match (&self.banner_level, &self.error) {
            (Some((l, m)), Some(e)) if m == e => *l,
            _ => Level::Error,
        }
    }

    /// The speed unit shown for tools: the one chosen for the current view of the lengths (name, mm/min per unit).
    pub fn tool_speed(&self) -> (&'static str, f64) {
        let i = if self.disp_in {
            self.tool_speed_in
        } else {
            self.tool_speed_mm
        };
        patiocnc_core::toollib::SPEED_UNITS[i.min(patiocnc_core::toollib::SPEED_UNITS.len() - 1)]
    }

    /// The setting `tool_speed` reads, for the "Speeds in" box to change.
    pub fn tool_speed_slot(&mut self) -> &mut usize {
        if self.disp_in {
            &mut self.tool_speed_in
        } else {
            &mut self.tool_speed_mm
        }
    }
}

impl Chrome {
    /// True when the 3D preview is on screen: `Export`, or `Operations` with the split.
    /// What the canvas may do in this step (`workflow::canvas_policy`).
    pub fn canvas_policy(&self) -> patiocnc_core::workflow::CanvasPolicy {
        patiocnc_core::workflow::canvas_policy(self.step, self.arrange)
    }

    pub fn shows_3d(&self) -> bool {
        self.step == Step::Export || self.split_3d()
    }
    /// True when the 3D preview shares the window with the drawing (`Operations` with the split).
    pub fn split_3d(&self) -> bool {
        self.step == Step::Operations && self.ops_split
    }
    /// True when the 3D preview fills the window (`Export`).
    pub fn only_3d(&self) -> bool {
        self.step == Step::Export
    }
    /// Shows the operation cards: switches to `Operations` with its panel open.
    pub fn show_operations(&mut self) {
        self.inspector = None;
        self.step = Step::Operations;
        self.reveal_panel(crate::frame::Side::Right);
    }
    /// Shows a tab of the Job summary: switches to `Export` with that panel open.
    pub fn show_export_tab(&mut self, tab: ExportTab) {
        self.inspector = None;
        self.step = Step::Export;
        self.reveal_panel(crate::frame::Side::Right);
        self.export_tab = tab;
    }
    /// Shows the 3D preview, staying in place when it is already on screen.
    pub fn show_in_3d(&mut self) {
        if !self.shows_3d() {
            self.step = Step::Export;
        }
    }
}

#[cfg(test)]
mod tests;
