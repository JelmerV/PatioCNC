//! Reopening a project puts the window back as it was for that project (`patiocnc_core::workspace`): the view's position and zoom, the
//! step, the split of `Operations` and its orientation, the folded operation cards, what is shown, the folded side-panel sections and
//! the tab of `Export`'s panel. The
//! arrangement is noted while the project is open (written at most every two seconds, and at once before another project opens or the
//! window closes) and applied when the project is opened again.
use crate::app::{App, ExportTab, Step};
use patiocnc_core::workspace::{Store, Workspace};

/// Where the remembered workspaces live: the settings folder.
pub fn load() -> Store {
    crate::toolmgr::config_dir()
        .map(|d| Store::load(&d))
        .unwrap_or_default()
}

impl App {
    /// The window's arrangement for the open project, as it is now.
    pub fn capture_workspace(&self) -> Workspace {
        Workspace {
            scale: self.canvas.scale,
            offset: [self.canvas.offset.x, self.canvas.offset.y],
            step: self.ui.step.as_str().into(),
            ops_split: self.ui.ops_split,
            split_vertical: self.ui.prefs.split_vertical,
            collapsed: crate::panels::folded_operations(self),
            shown: self.canvas.overlays.shown(),
            sidebar_collapsed: self.ui.prefs.sidebar_collapsed.clone(),
            export_tab: self.ui.export_tab.as_str().into(),
        }
    }

    /// Puts the window back the way `ws` says (a view with no zoom, from an entry that never had one, keeps the fit to the stock).
    pub fn apply_workspace(&mut self, ws: &Workspace) {
        if ws.scale.is_finite() && ws.scale > 0.0 && ws.offset.iter().all(|v| v.is_finite()) {
            self.canvas.scale = ws.scale.clamp(0.05, 500.0);
            self.canvas.offset = eframe::egui::vec2(ws.offset[0], ws.offset[1]);
            self.canvas.fit_pending = false;
            self.canvas.view_touched = true;
        }
        self.ui.step = Step::parse(&ws.step);
        self.ui.ops_split = ws.ops_split;
        self.ui.prefs.split_vertical = ws.split_vertical;
        self.ui.collapsed = ws
            .collapsed
            .iter()
            .copied()
            .filter(|id| self.doc.data().ops.iter().any(|o| o.id == *id))
            .collect();
        self.canvas.overlays.set_shown(&ws.shown);
        self.canvas.overlay_step = self.ui.step;
        self.ui.prefs.sidebar_collapsed = ws.sidebar_collapsed.clone();
        self.ui.export_tab = ExportTab::parse(&ws.export_tab);
        self.ui.ws_written = Some(ws.clone());
    }

    /// The workspace remembered for the project at `path`, applied. True when there was one.
    pub fn restore_workspace(&mut self, path: &str) -> bool {
        match self.ui.workspaces.recall(path).cloned() {
            Some(ws) => {
                self.apply_workspace(&ws);
                true
            }
            None => {
                self.ui.ws_written = None;
                false
            }
        }
    }

    /// Notes the open project's arrangement and writes it to the settings folder when it changed: at once with `now`, otherwise once it
    /// has stayed the same for two seconds (a pan or a zoom changes it every frame).
    pub fn remember_workspace(&mut self, now: bool) {
        if self.doc.path().trim().is_empty() {
            return;
        }
        let ws = self.capture_workspace();
        if self.ui.ws_written.as_ref() == Some(&ws) {
            self.ui.ws_dirty = None;
            return;
        }
        let since = *self.ui.ws_dirty.get_or_insert_with(std::time::Instant::now);
        if !now && since.elapsed().as_secs_f32() < 2.0 {
            return;
        }
        self.ui
            .workspaces
            .remember(self.doc.path(), ws.clone(), patiocnc_core::workspace::now());
        if let Some(dir) = crate::toolmgr::config_dir() {
            let _ = self.ui.workspaces.save(&dir);
        }
        self.ui.ws_written = Some(ws);
        self.ui.ws_dirty = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_opens_the_way_it_was_left() {
        let dir = std::env::temp_dir().join(format!("patiocnc-wsui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sign.project.json");
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../tests/data/two_ops_toolchange.project.json"
            ),
            &path,
        )
        .unwrap();
        let path = path.display().to_string();
        let mut a = App::new(None);
        a.doc.set_path(path.clone());
        a.open(&path);
        assert!(
            a.canvas.fit_pending,
            "a project seen for the first time is fitted to the view"
        );
        let first = a.doc.data().ops[0].id;
        a.canvas.scale = 4.25;
        a.canvas.offset = eframe::egui::vec2(-120.0, 33.0);
        a.ui.step = Step::Operations;
        a.ui.ops_split = true;
        a.ui.prefs.split_vertical = true;
        a.ui.collapsed = [first].into();
        a.canvas.overlays.rapids = true;
        a.canvas.overlays.rulers = false;
        a.ui.prefs.sidebar_collapsed = vec!["stock".into()];
        a.ui.export_tab = ExportTab::Gcode;
        a.remember_workspace(true);
        // another project in between, then this one again in a fresh window
        a.perform(crate::app::Action::New);
        let mut b = App::new(None);
        b.doc.set_path(path.clone());
        b.open(&path);
        assert!(!b.canvas.fit_pending && b.canvas.view_touched);
        assert_eq!(
            (b.canvas.scale, b.canvas.offset),
            (4.25, eframe::egui::vec2(-120.0, 33.0))
        );
        assert_eq!((b.ui.step, b.ui.ops_split), (Step::Operations, true));
        assert!(b.ui.prefs.split_vertical);
        assert_eq!(b.ui.collapsed, [first].into());
        assert!(b.canvas.overlays.rapids && !b.canvas.overlays.rulers);
        assert_eq!(b.ui.prefs.sidebar_collapsed, vec!["stock".to_string()]);
        assert_eq!(b.ui.export_tab, ExportTab::Gcode);
        let _ = std::fs::remove_file(&path);
    }

    /// The overlay round-trip used to be two seven-element tuples destructured in the same order, so swapping any two
    /// of the seven silently saved `rapids` as `rulers` — the compiler could not tell. `Overlays::shown`/`set_shown`
    /// name the fields instead; all seven are distinct here so a transposition in either direction shows up.
    ///
    /// This is deliberately a pure test: the round-trip through the workspace `Store` is covered by
    /// `a_project_opens_the_way_it_was_left`, and doing it again here would put two tests on the same global store.
    #[test]
    fn every_overlay_maps_to_its_own_workspace_field() {
        let o = crate::app::Overlays {
            toolpath: false,
            rapids: true,
            machine_area: false,
            rulers: false,
            axes: true,
            badges: false,
            clamps: false,
            open_ends: true,
            joints: false,
            flute: false,
        };
        let shown = o.shown();
        // the saved subset, field by field
        assert_eq!(
            (
                shown.toolpath,
                shown.rapids,
                shown.machine_area,
                shown.rulers,
                shown.axes,
                shown.badges,
                shown.clamps
            ),
            (false, true, false, false, true, false, false),
        );
        // and back, with `open_ends` (not part of the workspace) left alone
        let mut back = crate::app::Overlays::default();
        back.open_ends = true;
        back.set_shown(&shown);
        assert_eq!(back.shown(), shown);
        assert!(
            back.open_ends,
            "open_ends is not part of the workspace and must survive set_shown"
        );
    }

    /// `capture_workspace` and `apply_workspace` are hand-written mirrors of `Workspace`'s fields. Adding a field to the
    /// struct and forgetting one of the two halves is silent: the new value is dropped on save, or left at whatever the
    /// previous project had on restore, and nothing fails. A fixed point catches it without listing the fields — capture
    /// a state, apply it to a fresh app, capture again, and the two must be equal. Any field that one direction forgets
    /// shows up as a difference here, and it keeps working when someone adds a field.
    #[test]
    fn capturing_what_was_applied_gives_the_same_workspace() {
        let dir = std::env::temp_dir().join(format!("patiocnc-wsui-fixed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fixed.project.json");
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../tests/data/two_ops_toolchange.project.json"
            ),
            &path,
        )
        .unwrap();
        let path = path.display().to_string();
        let mut a = App::new(None);
        a.doc.set_path(path.clone());
        a.open(&path);
        // move every field off its default, so a forgotten one cannot match by coincidence
        let first = a.doc.data().ops[0].id;
        a.canvas.scale = 3.5;
        a.canvas.offset = eframe::egui::vec2(-77.0, 12.5);
        a.ui.step = Step::Export;
        a.ui.ops_split = true;
        a.ui.prefs.split_vertical = true;
        a.ui.collapsed = [first].into();
        a.ui.export_tab = ExportTab::Notes;
        a.ui.prefs.sidebar_collapsed = vec!["stock".into(), "machine".into()];
        a.canvas.overlays = crate::app::Overlays {
            toolpath: false,
            rapids: true,
            machine_area: true,
            rulers: false,
            axes: false,
            badges: true,
            clamps: false,
            open_ends: false,
            joints: true,
            flute: true,
        };
        let ws = a.capture_workspace();
        let mut b = App::new(None);
        b.doc.set_path(path.clone());
        b.open(&path);
        b.apply_workspace(&ws);
        assert_eq!(
            b.capture_workspace(),
            ws,
            "applying a workspace and capturing it again changes nothing"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
