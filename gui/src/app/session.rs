//! Starting a new project, loading one, and the preferences.
use super::*;
use eframe::egui::{self, ViewportCommand};
use std::borrow::Cow;

/// Where the window is put back at start: the saved place, when it is clearly on a screen
/// (a monitor may have been unplugged).
pub fn restore_pos(w: &crate::prefs::Win) -> Option<[f32; 2]> {
    let (x, y) = (w.x?, w.y?);
    ((0.0..=3000.0).contains(&x) && (0.0..=2000.0).contains(&y)).then_some([x, y])
}

/// The saved window state while it is being put back. The viewport builder asks for it when the
/// window is created, but on X11 the window manager can miss that request (maximizing is asked
/// right after the window is mapped, before the manager has taken it) or place the window itself,
/// so once the window is up the same is asked again. Until that has settled the window state is
/// not saved, so a window that came up wrong does not overwrite what was saved.
#[derive(Debug, Clone)]
pub struct WinRestore {
    want: crate::prefs::Win,
    start: Option<f64>,
    asked: bool,
}

/// What the restore wants done this frame.
#[derive(Debug, PartialEq)]
pub enum RestoreStep {
    Wait,
    Ask(Vec<ViewportCommand>),
    Done,
}

impl WinRestore {
    /// Seconds after the first frame before asking again (the window manager may still be at it).
    const ASK_AFTER: f64 = 0.25;
    /// Seconds after the first frame when it gives up and saves whatever the window is.
    const GIVE_UP: f64 = 1.5;

    pub fn new(want: crate::prefs::Win) -> Self {
        Self {
            want,
            start: None,
            asked: false,
        }
    }

    /// One frame: `now` in seconds, whether the window is maximized and where its outer corner is.
    pub fn step(&mut self, now: f64, maximized: bool, outer: Option<egui::Pos2>) -> RestoreStep {
        let start = *self.start.get_or_insert(now);
        let pos = restore_pos(&self.want);
        let placed =
            |o: egui::Pos2, p: [f32; 2]| (o.x - p[0]).abs() <= 2.0 && (o.y - p[1]).abs() <= 2.0;
        let right = if self.want.maximized {
            maximized
        } else {
            match (pos, outer) {
                (Some(p), Some(o)) => placed(o, p),
                (None, _) => true,
                (_, None) => false,
            }
        };
        // the first frames can come before the window manager has placed the window, so it is only
        // judged once the manager has had a moment
        if now - start < Self::ASK_AFTER {
            return RestoreStep::Wait;
        }
        if right || now - start > Self::GIVE_UP {
            return RestoreStep::Done;
        }
        if self.asked {
            return RestoreStep::Wait;
        }
        self.asked = true;
        let mut cmds = vec![];
        if let Some(p) = pos {
            if !maximized {
                cmds.push(ViewportCommand::OuterPosition(p.into()));
            }
        }
        if self.want.maximized {
            cmds.push(ViewportCommand::Maximized(true));
        }
        RestoreStep::Ask(cmds)
    }
}

impl App {
    pub fn new_project(&mut self) {
        let mut f = shapes::blank_project();
        f.data.tools.clear(); // a new project uses the current library
        self.doc.replace(f, String::new());
        self.reset_after_load();
        self.doc.clear_dirty();
    }

    /// "Sample projects": a new project made to fit the machine and tools in use (a name plate, or a finger-joint box).
    pub fn load_sample(&mut self, kind: patiocnc_core::sample::Kind) {
        self.new_project();
        let inches = self.ui.disp_in;
        let mut f = self.doc.file().clone();
        match patiocnc_core::sample::fill_kind(&mut f.data, inches, kind) {
            Ok(()) => {
                f.name = kind.title().into();
                // the sample is a new project: a new document, which counts as changed (it has never been saved)
                let path = self.doc.path().to_string();
                self.doc.replace(f, path);
                // the 3D finished preview beside the Notes that explain the sample
                self.ui.show_export_tab(if self.scenes.tab_gcode {
                    ExportTab::Gcode
                } else {
                    ExportTab::Notes
                });
                self.doc.sel_mut().clear();
                self.tp.state.gen_pending = true;
                self.canvas.fit_pending = true;
                self.doc.mark_dirty();
                if self.complete_welcome() {
                    self.offer_tour();
                }
            }
            Err(e) => {
                self.new_project();
                self.libs.mach_msg = e;
            }
        }
    }

    pub(crate) fn reset_after_load(&mut self) {
        // the document was just replaced (`Document::replace`): ids normalized, history empty, nothing selected
        self.ui.inspector = None;
        self.tools.host.leave_project();
        // edits of a Part that the project refused were given up
        if self.canvas.part_edit.take().is_some() {
            self.ui.error = None;
        }
        self.forget_waiting();
        self.ui.recovery.clear();
        self.forget_placed();
        self.doc.sel_mut().clear();
        self.canvas.pick_cycle = None;
        self.canvas.solo_op = None;
        self.canvas.sheet = patiocnc_core::ids::ObjectId::NONE;
        self.canvas.sheet_for = None;
        self.canvas.sheet_menu = None;
        (self.ui.v3.goto_op, self.ui.v3.goto_line) = (None, None);
        self.canvas.drag = Drag::None;
        self.canvas.poly.clear();
        self.canvas.pen.clear();
        self.canvas.leave_node_edit();
        self.canvas.tab_edit = None;
        self.doc.clear_dirty();
        self.canvas.fit_pending = true;
        // a toolpath still being worked out belongs to the project that was open before: cancel and forget it, and its results
        self.tp.clear_on_load();
        self.ui.win.compare = false;
        // (the export window can be open: its ticks are of the sheets of the other project)
        self.ui.export_ticks = Default::default();
        self.ui.check_sel = None;
        self.libs.keep_project_tools = false;
        self.libs.keep_project_machine = false;
        self.libs.forget_tool_question();
        // a tool list that opened the library was one of the other project
        self.libs.tool_for = None;
        self.libs.tools_added.clear();
        // (before the library takes the project's tools)
        let library = &self.libs.tool_libs.current().tools;
        let foreign = patiocnc_core::toolswap::foreign(self.doc.data(), library);
        let n = self.sync_tools();
        self.sync_machine();
        self.ask_about_tools(foreign);
        // operations that moved to another cutter are a change to save; a library or machine copy brought up to date is not
        if n > 0 {
            self.doc.mark_dirty();
        } else {
            self.doc.clear_dirty();
        }
    }

    /// Takes the remembered settings from disk (called once at start).
    pub(crate) fn apply_prefs(&mut self) {
        self.apply_settings(crate::prefs::load());
    }

    pub(crate) fn apply_settings(&mut self, p: crate::prefs::Settings) {
        self.canvas.shapes.rounded_rectangles = p.rounded_rectangles;
        self.canvas.shapes.rect_radius = p
            .rect_radius
            .filter(|r| (0.01..=500.).contains(r))
            .unwrap_or(2.);
        self.ui.updater.auto = p.update_check;
        patiocnc_core::i18n::set_language(
            self.scenes
                .lang
                .as_deref()
                .or(p.language.as_deref())
                .unwrap_or("auto"),
        );
        if let Some(m) = p
            .theme
            .as_deref()
            .filter(|m| matches!(*m, "system" | "light" | "dark"))
        {
            self.ui.theme_mode = m.to_string();
        }
        self.canvas.selection_anchor = p.selection_anchor.unwrap_or(6).min(8);
        if let Some(v) = p.show_left {
            self.ui.show_left = v;
        }
        if let Some(v) = p.show_right {
            self.ui.show_right = v;
        }
        self.ui.left_width = p
            .left_width
            .map_or(crate::LEFT_W, |w| crate::frame::Side::Left.clamp(w));
        self.ui.right_width = p
            .right_width
            .map_or(crate::RIGHT_W, |w| crate::frame::Side::Right.clamp(w));
        if let Some(t) = p.export_tab.as_deref() {
            self.ui.export_tab = ExportTab::parse(t);
        }
        if let Some(v) = p.grid_on {
            self.canvas.snap.grid_on = v;
        }
        if let Some(v) = p.snap_on {
            self.canvas.snap.snap_on = v;
        }
        if let Some(v) = p.osnap_on {
            self.canvas.snap.osnap_on = v;
        }
        if let Some(v) = p.snap_mm.filter(|v| *v > 0.0 && *v <= 1000.0) {
            self.canvas.snap.snap_mm = v;
        }
        if let Some(v) = p.show_rapids {
            self.canvas.overlays.rapids = v;
        }
        if let Some(v) = p.show_machine_area {
            self.canvas.overlays.machine_area = v;
        }
        if let Some(v) = p.show_rulers {
            self.canvas.overlays.rulers = v;
        }
        if let Some(v) = p.show_axes {
            self.canvas.overlays.axes = v;
        }
        if let Some(v) = p.show_badges {
            self.canvas.overlays.badges = v;
        }
        if let Some(v) = p.show_clamps {
            self.canvas.overlays.clamps = v;
        }
        if let Some(v) = &p.text_sections {
            self.tools.text.sections = v.iter().cloned().collect();
        }
        if let Some(v) = p.display_in {
            self.ui.disp_in = v;
        }
        if let Some(v) = p.fractions_in {
            self.ui.frac_in = v;
        }
        if let Some(v) = p.inch_decimals {
            self.ui.inch_dec = v.clamp(2, 5);
        }
        if let Some(v) = p.mm_decimals {
            self.ui.mm_dec = v.min(crate::widgets::MAX_MM_DECIMALS);
        }
        self.ui.show_hints = !p.hide_hints;
        self.ui.show_card_notes = !p.hide_card_notes;
        self.ui.show_op_advanced = p.op_advanced;
        if let Some(v) = p.fraction_denom {
            if crate::widgets::FRACTION_DENOMS.contains(&v) {
                self.ui.frac_den = v;
            }
        }
        if let Some(v) = self.scenes.fractions {
            self.ui.frac_in = v;
        }
        if let Some(v) = self.scenes.units {
            self.ui.disp_in = v;
        }
        if let Some(v) = p.tool_speed_idx.filter(|v| *v < 3) {
            self.ui.tool_speed_mm = v;
        }
        if let Some(v) = p.tool_speed_idx_in {
            self.ui.tool_speed_in = v;
        }
        if let Some(i) = self.scenes.speed_unit {
            self.ui.disp_in = i >= 3;
            *self.tool_speed_slot() = i;
        }
        if let Some(v) = &p.export_split {
            self.ui.export_split = patiocnc_core::split::Split::from_id(v);
        }
        crate::colorpick::set_custom(&p.custom_colors);
        self.ui.prefs_saved = p.clone();
        self.ui.prefs = p;
        self.ui.theme = self.current_theme();
    }

    /// Periodic idle housekeeping (runs every frame; owns the single idle wake-up tick: 3 s focused, 30 s unfocused).
    ///
    /// Clients of the idle tick:
    /// - Desktop theme poll (dark/light, accent, font size) on a background `Job` (at most one in flight).
    /// - Recovery autosave timer and status-age display.
    /// - Periodic workspace layout write (`remember_workspace`).
    pub fn housekeeping(&mut self, ctx: &eframe::egui::Context) {
        if let Some(job) = &self.ui.theme_job {
            match job.poll() {
                crate::jobs::Poll::Ready(d) => {
                    self.ui.theme_job = None;
                    if d != self.ui.desktop {
                        self.ui.desktop = d;
                        let t = self.current_theme();
                        if t != self.ui.theme {
                            self.ui.theme = t;
                            crate::theme::apply_style(ctx, &t);
                        }
                    }
                }
                crate::jobs::Poll::Running => {}
                // the theme is cosmetic: a worker that dies just leaves the previous theme in place, silently
                crate::jobs::Poll::Lost => {
                    self.ui.theme_job = None;
                }
            }
        }
        if self.ui.theme_checked.elapsed().as_secs() >= 3 && self.ui.theme_job.is_none() {
            self.ui.theme_checked = std::time::Instant::now();
            self.ui.theme_job =
                Some(crate::jobs::Job::spawn(ctx, "theme", crate::theme::read_desktop).routine());
        }
        let busy = ctx.input(|i| i.pointer.any_down());
        if !busy {
            self.remember_workspace(false);
        }
        // an error in the banner stays: that a copy failed is said after it, if that is still so
        let error =
            |ui: &super::Chrome| ui.error.is_some() && ui.banner_level_now() == Level::Error;
        let copy_failed = if error(&self.ui) {
            None
        } else {
            self.ui.recovery.pending_error.take()
        };
        let copy_failed = copy_failed.map(|e| self.say(Level::Warning, e)).is_some();
        // a copy for recovery waits for the tabs outside an open group too, for a while
        let busy = self.recovery_waits() || busy;
        let (doc, edit) = (&self.doc, self.canvas.part_edit.as_deref());
        let mut notes = None;
        self.ui.recovery.tick(
            ctx,
            || match edit {
                None => Cow::Borrowed(doc.file()),
                // the whole project with the Part as edited so far, worked out on a copy: the editor stays as it is
                Some(e) => {
                    let mut file = e.project().file().clone();
                    let (job, told) = e.whole_job_told(doc);
                    if let Cow::Owned(done) = job {
                        file.data = done;
                    }
                    notes = Some(told);
                    Cow::Owned(file)
                }
            },
            doc.path(),
            doc.dirty() || edit.is_some_and(|e| e.waiting_dirty()),
            self.ui.prefs.autosave_enabled.unwrap_or(true),
            self.ui.prefs.autosave_seconds.unwrap_or(30),
            busy,
        );
        // nor do the tabs take the place of an error, or of what the copy says of itself: a later copy tells of them
        let error = error(&self.ui) || copy_failed || self.ui.recovery.pending_error.is_some();
        if let Some(notes) = notes.filter(|notes| notes.is_empty() || !error) {
            self.say_tabs_outside(notes);
        }
        // Idle tick: wakes desktop theme poll, recovery autosave/age, and workspace persistence.
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        ctx.request_repaint_after(std::time::Duration::from_secs(if focused { 3 } else { 30 }));
    }

    /// The theme the Preferences ask for (theme and colour choice) with the desktop's last read settings.
    pub(crate) fn current_theme(&self) -> crate::theme::Theme {
        crate::theme::for_mode(
            &self.ui.theme_mode,
            crate::theme::Colours::parse(self.ui.prefs.colours.as_deref()),
            &self.ui.desktop,
        )
    }

    pub(crate) fn current_settings(&self, ctx: &eframe::egui::Context) -> crate::prefs::Settings {
        let mut s = self.ui.prefs.clone();
        s.sidebar_collapsed = crate::widgets::sidebar_collapsed(ctx);
        s.rounded_rectangles = self.canvas.shapes.rounded_rectangles;
        s.rect_radius = Some(self.canvas.shapes.rect_radius);
        s.update_check = self.ui.updater.auto;
        s.theme = Some(self.ui.theme_mode.clone());
        s.selection_anchor = Some(self.canvas.selection_anchor);
        s.show_left = Some(self.ui.show_left);
        s.show_right = Some(self.ui.show_right && !crate::toolhost::panel::borrowed(self));
        let lw = crate::frame::Side::Left.clamp(self.ui.left_width);
        let rw = crate::frame::Side::Right.clamp(self.ui.right_width);
        s.left_width = ((lw - crate::LEFT_W).abs() >= 0.5).then_some(lw.round());
        s.right_width = ((rw - crate::RIGHT_W).abs() >= 0.5).then_some(rw.round());
        s.export_tab = Some(self.ui.export_tab.as_str().to_string());
        s.grid_on = Some(self.canvas.snap.grid_on);
        s.snap_on = Some(self.canvas.snap.snap_on);
        s.osnap_on = Some(self.canvas.snap.osnap_on);
        s.snap_mm = Some(self.canvas.snap.snap_mm);
        // Toolpath visibility belongs to the project workspace and current step.
        s.show_toolpath = None;
        s.show_rapids = Some(self.canvas.overlays.rapids);
        s.show_machine_area = Some(self.canvas.overlays.machine_area);
        s.show_rulers = Some(self.canvas.overlays.rulers);
        s.show_axes = Some(self.canvas.overlays.axes);
        s.show_badges = Some(self.canvas.overlays.badges);
        s.show_clamps = Some(self.canvas.overlays.clamps);
        s.text_sections = Some(self.tools.text.sections.iter().cloned().collect());
        s.display_in = Some(self.ui.disp_in);
        s.fractions_in = Some(self.ui.frac_in);
        s.inch_decimals = Some(self.ui.inch_dec);
        s.mm_decimals = Some(self.ui.mm_dec);
        s.hide_hints = !self.ui.show_hints;
        s.hide_card_notes = !self.ui.show_card_notes;
        s.op_advanced = self.ui.show_op_advanced;
        s.fraction_denom = Some(self.ui.frac_den);
        s.tool_speed_idx = Some(self.ui.tool_speed_mm);
        s.tool_speed_idx_in = Some(self.ui.tool_speed_in);
        s.export_split = Some(self.ui.export_split.id().to_string());
        s.custom_colors = crate::colorpick::custom_hex();
        if let Some(o) = self.tools.trace.remember.clone() {
            s.trace = Some(o);
        }
        if let Some(o) = self.tools.model3d.remember_obj {
            s.model_orient_obj = Some(o);
        }
        if let Some(o) = self.tools.model3d.remember_stl {
            s.model_orient_stl = Some(o);
        }
        s
    }

    /// Writes changed settings when the pointer is up.
    pub fn sync_prefs(&mut self, ctx: &eframe::egui::Context) {
        let mut s = self.current_settings(ctx);
        let (inner, outer, maximized) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false))
        });
        let mut settling = false;
        if let Some(r) = &mut self.ui.win_restore {
            match r.step(ctx.input(|i| i.time), maximized, outer.map(|o| o.min)) {
                RestoreStep::Done => self.ui.win_restore = None,
                RestoreStep::Wait => settling = true,
                RestoreStep::Ask(cmds) => {
                    settling = true;
                    for c in cmds {
                        ctx.send_viewport_cmd(c);
                    }
                }
            }
            // Start-up window-placement timer: re-check until the window manager settles (stops after 1.5 s).
            if settling {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        if let (Some(r), false) = (inner, settling) {
            let mut w = s.window.clone().unwrap_or_default();
            w.maximized = maximized;
            // a maximized window keeps the size it had before
            if !maximized && r.width() > 100.0 && r.height() > 100.0 {
                w.w = r.width();
                w.h = r.height();
                if let Some(o) = outer {
                    w.x = Some(o.min.x);
                    w.y = Some(o.min.y);
                }
            }
            if w.w > 0.0 {
                s.window = Some(w);
            }
        }
        if s != self.ui.prefs_saved && !ctx.input(|i| i.pointer.any_down()) {
            crate::prefs::save(&s);
            self.ui.prefs_saved = s.clone();
        }
        self.ui.prefs = s;
    }

    pub(super) fn remember_dir(&mut self, kind: DlgKind, p: &std::path::Path) {
        let d = crate::prefs::dir_of(p);
        if d.is_none() {
            return;
        }
        match kind {
            DlgKind::Open | DlgKind::SaveAs => self.ui.prefs.dir_project = d,
            DlgKind::Import | DlgKind::Model | DlgKind::Bitmap | DlgKind::ExportDrawing => {
                self.ui.prefs.dir_svg = d
            }
            DlgKind::ExportGcode => self.ui.prefs.dir_gcode = d,
            DlgKind::MachExport
            | DlgKind::MachImport
            | DlgKind::SetupExport
            | DlgKind::SetupImport => self.ui.prefs.dir_machine = d,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Win;
    fn win(x: f32, y: f32, maximized: bool) -> Win {
        Win {
            w: 1000.0,
            h: 600.0,
            x: Some(x),
            y: Some(y),
            maximized,
        }
    }

    #[test]
    fn a_maximized_window_that_came_up_normal_is_maximized_again() {
        let mut r = WinRestore::new(win(7.0, 8.0, true));
        assert_eq!(
            r.step(0.0, false, Some(egui::pos2(25.0, 25.0))),
            RestoreStep::Wait
        );
        assert_eq!(
            r.step(0.3, false, Some(egui::pos2(25.0, 25.0))),
            RestoreStep::Ask(vec![
                ViewportCommand::OuterPosition(egui::pos2(7.0, 8.0)),
                ViewportCommand::Maximized(true)
            ])
        );
        assert_eq!(
            r.step(0.4, false, None),
            RestoreStep::Wait,
            "asked only once"
        );
        assert_eq!(r.step(0.5, true, None), RestoreStep::Done);
    }

    #[test]
    fn a_window_the_manager_placed_elsewhere_is_moved_back() {
        let mut r = WinRestore::new(win(6.9, 7.7, false));
        assert_eq!(
            r.step(10.0, false, Some(egui::pos2(24.6, 24.6))),
            RestoreStep::Wait
        );
        assert_eq!(
            r.step(10.3, false, Some(egui::pos2(24.6, 24.6))),
            RestoreStep::Ask(vec![ViewportCommand::OuterPosition(egui::pos2(6.9, 7.7))])
        );
        assert_eq!(
            r.step(10.4, false, Some(egui::pos2(6.9, 7.7))),
            RestoreStep::Done
        );
        // moved by the manager after a first frame that was still in the right place
        let mut r = WinRestore::new(win(6.9, 7.7, false));
        assert_eq!(
            r.step(0.0, false, Some(egui::pos2(6.9, 7.7))),
            RestoreStep::Wait
        );
        assert_eq!(
            r.step(0.3, false, Some(egui::pos2(24.6, 24.6))),
            RestoreStep::Ask(vec![ViewportCommand::OuterPosition(egui::pos2(6.9, 7.7))])
        );
    }

    #[test]
    fn a_window_already_in_place_is_left_alone_and_it_gives_up_in_the_end() {
        let settled = |w: Win, max: bool, at: egui::Pos2| {
            let mut r = WinRestore::new(w);
            r.step(0.0, max, Some(at));
            r.step(0.3, max, Some(at))
        };
        assert_eq!(
            settled(win(100.0, 50.0, false), false, egui::pos2(100.5, 50.0)),
            RestoreStep::Done
        );
        assert_eq!(
            settled(win(100.0, 50.0, true), true, egui::pos2(0.0, 0.0)),
            RestoreStep::Done
        );
        // off every screen: the place is not restored, nothing to wait for
        assert_eq!(
            settled(win(-5000.0, 50.0, false), false, egui::pos2(30.0, 30.0)),
            RestoreStep::Done
        );
        let mut r = WinRestore::new(win(100.0, 50.0, true));
        r.step(0.0, false, None);
        r.step(0.3, false, None);
        assert_eq!(r.step(1.6, false, None), RestoreStep::Done);
    }

    #[test]
    fn rounded_rectangle_default_survives_toggling_and_reopening() {
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        assert_eq!(app.canvas.shapes.rectangle_radius(), 0.);
        app.canvas.shapes.rounded_rectangles = true;
        app.canvas.shapes.rect_radius = 4.5;
        let mut next = App::new(None);
        next.apply_settings(app.current_settings(&ctx));
        assert_eq!(next.canvas.shapes.rectangle_radius(), 4.5);
        next.canvas.shapes.rounded_rectangles = false;
        assert_eq!(next.canvas.shapes.rectangle_radius(), 0.);
        assert_eq!(next.canvas.shapes.rect_radius, 4.5);
    }

    #[test]
    fn apply_settings_clamps_and_resets_default_panel_widths() {
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        app.ui.left_width = 410.0;
        app.ui.right_width = 500.0;
        let saved = app.current_settings(&ctx);
        assert_eq!(saved.left_width, Some(410.0));
        assert_eq!(saved.right_width, Some(500.0));

        // Importing settings with omitted (default) panel widths resets custom widths back to defaults.
        app.apply_settings(crate::prefs::Settings::default());
        assert_eq!(app.ui.left_width, crate::LEFT_W);
        assert_eq!(app.ui.right_width, crate::RIGHT_W);
        let at_default = app.current_settings(&ctx);
        assert_eq!(at_default.left_width, None);
        assert_eq!(at_default.right_width, None);

        // Out-of-range and non-finite widths are clamped safely.
        app.apply_settings(crate::prefs::Settings {
            left_width: Some(10.0),
            right_width: Some(9999.0),
            ..Default::default()
        });
        assert_eq!(app.ui.left_width, crate::frame::LEFT_MIN_W);
        assert_eq!(app.ui.right_width, crate::frame::RIGHT_MAX_W);

        app.apply_settings(crate::prefs::Settings {
            left_width: Some(f32::NAN),
            right_width: Some(f32::INFINITY),
            ..Default::default()
        });
        assert_eq!(app.ui.left_width, crate::LEFT_W);
        assert_eq!(app.ui.right_width, crate::RIGHT_W);
    }
}
