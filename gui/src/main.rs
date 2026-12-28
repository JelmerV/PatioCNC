// no console window behind the app on Windows release builds
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! PatioCNC desktop GUI: 2D editor, operations, G-code and time estimate.
// Style lints that do not suit this code: geometry loops index several arrays by one counter (clearer than zips), and drawing/toolpath helpers take many plain parameters. Rewriting them would only risk changing the G-code.
// Shapes keep their points flat (x, y, x, y ...), so `chunks_exact(2)` is the natural way to read them; newer clippy suggests `as_chunks`.
#![allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
#![allow(
    clippy::needless_range_loop,
    clippy::field_reassign_with_default,
    clippy::explicit_counter_loop,
    clippy::manual_clamp,
    clippy::while_let_loop,
    clippy::neg_cmp_op_on_partial_ord
)]
#![deny(clippy::unwrap_used, clippy::expect_used)]
mod about;
mod align;
mod app;
mod array;
#[cfg(test)]
mod audit;
mod backup;
mod canvas;
mod checkui;
mod cleanup;
mod clipboard;
mod colorpick;
mod compareui;
mod crash;
mod csd;
mod cutcues;
mod delask;
mod display_dpi;
mod dynin;
mod editcurve;
mod editpoints;
mod exportui;
mod fields;
#[cfg(any(target_os = "macos", test))]
mod finder;
mod fitjoints;
mod frame;
#[cfg(test)]
mod fuzz;
mod gallery;
#[cfg(test)]
mod headless;
mod histui;
mod hoverlink;
mod icons;
mod imagechoice;
mod jobs;
mod layers;
#[cfg(test)]
mod lints;
mod machimport;
mod machmgr;
mod memo;
mod model3d;
mod msg;
mod multiopui;
mod navigation;
mod notices;
mod objlist;
mod osnap;
mod panels;
#[cfg(test)]
mod perf;
mod picrelief;
mod postask;
mod posttab;
mod prefs;
mod prefwin;
mod preview;
mod racktab;
mod recent;
mod recovery;
mod reliefgen;
mod scenes;
mod setup;
mod shortcuts;
mod startpt;
mod surface;
mod testpost;
mod text;
mod theme;
mod tile_fill;
mod timeui;
#[cfg(test)]
mod tips;
mod toolask;
mod toolhost;
mod toolmgr;
mod toolpick;
mod tour;
mod trace;
mod units;
mod update;
mod usage;
#[cfg(test)]
mod usage_perf;
mod usageui;
mod usedby;
mod view3d;
mod viewcube;
#[cfg(test)]
mod walkthrough;
mod widgets;
mod wmstate;
mod wsui;
mod zoomcard;

use app::App;
use eframe::egui;

/// Window icon (taskbar and window switcher), decoded from the bundled PNG.
fn window_icon() -> Option<egui::IconData> {
    let mut reader = png::Decoder::new(&include_bytes!("../../assets/icons/patiocnc-256.png")[..])
        .read_info()
        .ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    })
}

/// The application id: the desktop file, the AppStream metainfo and the icons go by it (`packaging/`).
pub const APP_ID: &str = "io.github.jelmerv.patiocnc";

fn main() -> eframe::Result<()> {
    // before anything reads the config folder: the first start imports PutiaCNC's (rebrand decision D5)
    let imported = toolmgr::import_legacy_config();
    let config = toolmgr::config_dir();
    let recovered = match config
        .as_deref()
        .map(patiocnc_core::backup::recover)
        .transpose()
    {
        Ok(recovered) => recovered.flatten(),
        Err(error) => {
            eprintln!("{error}");
            rfd::MessageDialog::new()
                .set_title("PatioCNC")
                .set_description(&error)
                .set_level(rfd::MessageLevel::Error)
                .show();
            return Ok(());
        }
    };
    crash::install_hook(config);
    let arg = std::env::args().nth(1);
    let scenes = scenes::Scenes::from_env();
    let saved = prefs::load().window;
    let saved_restore = saved.clone();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(start_size(&saved, scenes.win))
        .with_min_inner_size([MIN_W, MIN_H])
        .with_title("PatioCNC")
        // the app id is the desktop file's name (packaging/), so Wayland desktops find its icon; it differs from upstream PutiaCNC's
        .with_app_id(APP_ID)
        .with_decorations(false)
        .with_transparent(true);
    if scenes.win.is_none() {
        if let Some(w) = &saved {
            if w.maximized {
                viewport = viewport.with_maximized(true);
            }
            // the place is only restored when it is clearly on a screen (a monitor may have been unplugged)
            if let Some(p) = app::session::restore_pos(w) {
                viewport = viewport.with_position(p);
            }
        }
    }
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let opts = eframe::NativeOptions {
        viewport,
        // Wayland compositors stop sending frame callbacks to windows on other workspaces; with vsync
        // the buffer swap then blocks the whole event loop, the ping goes unanswered and GNOME shows
        // "Application not responding". Without vsync the swap never blocks.
        // (eframe 0.38 no longer blocks on Wayland either way; this keeps X11 and Windows as they were.)
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: false,
            ..Default::default()
        },
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    finder::install();
    eframe::run_native(
        "PatioCNC",
        opts,
        Box::new(move |cc| {
            // a real window reads and writes files beside itself; a screenshot scene needs the file named on the command line at once
            let real = scenes.win.is_none() && !scenes.skip_setup;
            #[cfg(target_os = "macos")]
            let arg = if real { finder::launch_file(arg) } else { arg };
            let (at_once, later) = if real { (None, arg) } else { (arg, None) };
            let opening_file = at_once.is_some() || later.is_some();
            let mut app = App::with(at_once, &scenes);
            app.ctx = cc.egui_ctx.clone();
            app.ui.file_work.inline = !real;
            // settings or tool libraries that could not be read were set aside on the way here: say where they went
            let notes = prefs::take_notes();
            if !notes.is_empty() {
                app.say_too(app::Level::Warning, &notes.join(" "));
            }
            if let Some(r) = &imported {
                let (level, msg) = toolmgr::legacy_import_message(r);
                app.say_too(level, &msg);
            }
            if let Some(q) = &scenes.obj_query {
                objlist::set_query(&app.ctx, q.clone());
            }
            if scenes.win.is_none() {
                app.ui.win_restore = saved_restore.map(app::session::WinRestore::new);
            }
            // first run: an assistant that was never finished or skipped; PATIOCNC_SKIP_SETUP keeps tests and screenshots clean
            // usage recording: the real window of a release build only, never a screenshot or scene run (`PATIOCNC_WIN`)
            if real {
                usage::start(toolmgr::config_dir(), !app.ui.prefs.usage_off);
            }
            let first_run = prefs::load().setup_done != Some(true);
            if scenes.show_setup.is_none()
                && first_run
                && !scenes.skip_setup
                && !opening_file
                && recovered.is_none()
            {
                app.ui.setup.pending_start = true;
            }
            if app.ui.updater.open {
                app.ui.updater.check(&app.ctx, false);
            } else if app.ui.updater.auto {
                app.ui.updater.check(&app.ctx, true);
            }
            theme::apply_fonts(&cc.egui_ctx, app.ui.prefs.desktop_fonts.unwrap_or(false));
            theme::apply_style(&cc.egui_ctx, &app.ui.theme);
            app.ui.recovery = recovery::State::start(toolmgr::config_dir(), &app.ctx);
            if let Some(path) = recovered {
                app.say_too(
                    app::Level::Warning,
                    &patiocnc_core::i18n::tr_f(
                        "An interrupted setup restore was rolled back. Recovery files: {folder}",
                        &[("folder", &path.display())],
                    ),
                );
            }
            #[cfg(target_os = "macos")]
            finder::attach(&app.ctx);
            if let Some(path) = later {
                app.open_argument(&path);
            }
            Ok(Box::new(app))
        }),
    )
}

impl App {
    /// The left panel; the value is the rectangle the content took (with its margin), which must never be wider than the panel.
    #[cfg(test)]
    fn show_left(&mut self, ui: &mut egui::Ui) -> egui::InnerResponse<egui::Rect> {
        let scale = theme::text_scale(ui.ctx());
        self.show_left_at(ui, self.ui.panel_width_scaled(frame::Side::Left, scale))
    }

    fn show_left_at(&mut self, ui: &mut egui::Ui, w: f32) -> egui::InnerResponse<egui::Rect> {
        let ctx = ui.ctx().clone();
        egui::Panel::left("left")
            .resizable(false)
            .exact_size(w)
            .frame(side_frame(&ctx))
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.scope_builder(
                            egui::UiBuilder::new().scope_id(egui::Id::unique("left_content")),
                            |ui| panels::left_panel(ui, self),
                        )
                    })
                    .response
                    .rect
            })
    }
    /// The right panel (see `show_left`).
    #[cfg(test)]
    fn show_right(&mut self, ui: &mut egui::Ui) -> egui::InnerResponse<egui::Rect> {
        let scale = theme::text_scale(ui.ctx());
        self.show_right_at(ui, self.ui.panel_width_scaled(frame::Side::Right, scale))
    }

    /// The right panel `w` points wide (the inspector width proof draws it at each candidate width).
    fn show_right_at(&mut self, ui: &mut egui::Ui, w: f32) -> egui::InnerResponse<egui::Rect> {
        let ctx = ui.ctx().clone();
        egui::Panel::right("right")
            .resizable(false)
            .exact_size(w)
            .frame(side_frame(&ctx))
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.scope_builder(
                            egui::UiBuilder::new().scope_id(egui::Id::unique("right_content")),
                            |ui| panels::right_panel(ui, self),
                        )
                    })
                    .response
                    .rect
            })
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        wmstate::apply(raw_input);
        scenes::showcase::input(ctx, self, raw_input);
        csd::tab_hook(ctx, raw_input);
        clipboard::forward_shortcut(ctx, raw_input);
        scenes::pointer::hook(ctx, self, raw_input);
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        scenes::showcase::output(output);
    }

    /// A clean exit writes the usage journal's last events now.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.end_gesture();
        usage::finish(self.ui.usage_info.unwrap_or_default());
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        if self.ui.gl_info.is_empty() {
            if let Some(gl) = frame.gl() {
                self.ui.gl_info = about::gl_summary(gl);
                if self.scenes.print_version_info {
                    eprintln!("{}", about::version_info(ctx, &self.ui.gl_info));
                }
            }
        }
        display_dpi::update(ctx, frame);
        self.ui.recovery.poll();
        if !self.ui.recovery.scanning()
            && std::mem::take(&mut self.ui.setup.pending_start)
            && !self.ui.recovery.prompt()
            && self.doc.path().is_empty()
            && !self.doc.dirty()
        {
            let untouched = setup::only_defaults(&self.libs);
            self.ui.setup.welcome(untouched);
        }
        self.ui_frame(ui);
        self.ui.usage_info = Some(self.usage_info(ctx));
        csd::focus_ring(ctx);
        scenes::showcase::paint(ctx);
        wmstate::find(frame);
    }
}

impl App {
    /// One frame of the whole window: everything `update` does except the OpenGL information (so tests can run frames without a window).
    pub(crate) fn ui_frame(&mut self, root: &mut egui::Ui) {
        // the frame's own CPU time, and the parts of the window its clicks fall in (`usage`)
        let frame_start = std::time::Instant::now();
        let mut areas = usage::Areas::default();
        let ctx = &root.ctx().clone();
        usage::input(ctx);
        self.drawing_pressed(ctx);
        self.pick_waiting_sheet();
        if !widgets::numeric_editing(ctx) {
            self.follow_selection();
        } else if ctx.memory(|m| m.focused().is_none()) {
            // a number typed last may have taken the selection to another sheet, and Tab goes on to the next number of the same place
            ctx.request_repaint();
        }
        navigation::begin_frame(ctx);
        self.canvas.solo_op = self
            .canvas
            .solo_op
            .filter(|id| self.doc.data().ops.iter().any(|o| o.id == *id));
        // a jump that waits for its program is of a list that is no longer on screen
        if self.ui.step != app::Step::Export {
            self.ui.v3.goto_op = None;
        }
        widgets::set_inches(ctx, self.ui.disp_in);
        if self.ui.disp_in {
            let made = self.tp.state.out_from.as_ref().map(|d| &d.tools[..]);
            widgets::set_tools(ctx, &self.doc.data().tools, made);
        }
        widgets::set_fractions(ctx, self.ui.frac_in);
        widgets::set_card_notes(ctx, self.ui.show_card_notes);
        widgets::set_op_advanced(ctx, self.ui.show_op_advanced);
        widgets::set_inch_precision(self.ui.inch_dec, self.ui.frac_den);
        widgets::set_sidebar_collapsed(ctx, self.ui.prefs.sidebar_collapsed.clone());
        widgets::set_mm_decimals(self.ui.mm_dec);
        let step = |value: Option<f64>, default: f64| {
            value
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(default)
        };
        widgets::set_steps(
            ctx,
            [
                step(self.ui.prefs.number_step, 1.0),
                step(self.ui.prefs.angle_step, 1.0),
                step(self.ui.prefs.feed_step, 50.0),
                step(self.ui.prefs.rpm_step, 100.0),
            ],
        );
        widgets::set_number_step(ctx, 1.0);
        widgets::set_speed_unit(ctx, self.tool_speed());
        self.sync_grid_units();
        // A popup or editor above a dialog gets first refusal. Consume the
        // dismissal before the panel, canvas or another window can see it.
        if self.ui.pending.is_none()
            && !self.ui.recovery.prompt()
            && !self.ui.commands.open
            && !self.ui.tour.open
            && !self.canvas.dragging()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !widgets::any_popup_open(ctx)
            && !widgets::numeric_escape(ctx)
        {
            // the Checks list lies beside the work: what is going on in the drawing or in a text field ends first, but not a tool
            // whose panel is put away, which nobody sees
            let tool = self.tools.any_open() && !toolhost::panel::put_away(self);
            let busy = tool || canvas::works_in_drawing(self) || canvas::left_text_field(ctx);
            if let Some(id) = csd::top_dialog(ctx).filter(|id| !busy || *id != checkui::list::id())
            {
                self.ui.win.dismiss_info(ctx, id);
            }
        }
        csd::tab_regions_reset(ctx);
        let dropped: Option<String> = ctx.input(|i| {
            i.raw
                .dropped_files
                .first()
                .filter(|f| !f.path().as_os_str().is_empty())
                .map(|f| f.path().display().to_string())
        });
        #[cfg(target_os = "macos")]
        let incoming = finder::next_action(self, dropped);
        #[cfg(not(target_os = "macos"))]
        let incoming = dropped.map(app::Action::Open);
        if let Some(action) = incoming {
            match action {
                app::Action::Open(ref path) if self.dispatch_import(path) => {}
                _ => self.request(action),
            }
            ctx.request_repaint();
        }

        // window close button: ask first when there are unsaved changes
        if ctx.input(|i| i.viewport().close_requested()) {
            self.remember_workspace(true);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.hold_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }

        self.housekeeping(ctx);
        self.poll_dialog();
        self.poll_file_work();
        if self.ui.pending.is_none() && !self.ui.recovery.prompt() {
            // the shortcuts of the action list first, then the keys of the canvas's modes and drags
            // a floating panel over the drawing closes first, but after the tool that is open in it; a docked inspector waits
            // for the drawing's own Esc
            let in_it = toolhost::task(self).is_some() && !toolhost::panel::put_away(self);
            let floats = self.ui.overlay().is_some() && !in_it;
            if floats || !canvas::claims_escape(self) {
                self.ui.dismiss_panel(ctx);
            }
            self.action_keyboard(ctx);
            if !self.ui.commands.open && self.ui.delete_ask.is_none() && self.ui.layer_ask.is_none()
            {
                canvas::handle_keys(ctx, self);
            }
        }
        // the group editor belongs to Design: a step switch made by a key, a menu or a button closes it
        self.part_edit_guard();
        self.settle_tool();

        let width = root.available_width();
        let scale = theme::text_scale(ctx);
        self.ui.place_panels(ctx, scale, width);
        let before = self.ui.overlay();
        let r = egui::Panel::top("menu")
            .frame(bar_frame(ctx, self.ui.theme.header()).corner_radius(csd::corners(ctx, true)))
            .show(root, |ui| {
                ui.set_min_height(csd::HEADER_H);
                csd::header(ui, self)
            });
        areas.header = Some(r.response.rect);
        let r = egui::Panel::bottom("status")
            .frame(bar_frame(ctx, self.ui.theme.header()).corner_radius(csd::corners(ctx, false)))
            .show(root, |ui| panels::status_bar(ui, self));
        tour::note(ctx, "status", r.response.rect);
        areas.status = Some(r.response.rect);
        let workspace = root.available_rect_before_wrap();
        self.ui.dismiss_from_bars(ctx, workspace, before);
        let layout_step = self.ui.step;
        self.canvas.enter_step(layout_step);
        let (fit_left, fit_right) = self.ui.place_panels(ctx, scale, width);
        // An action in a panel or canvas may request a different panel for next frame.
        let overlay = self.ui.overlay();
        // a floating panel covers only what the docked panels leave: a docked inspector stays live beside it
        let mut beside_docked = workspace;
        if fit_left {
            let r = self.show_left_at(root, self.ui.panel_width_scaled(frame::Side::Left, scale));
            tour::note(ctx, "left", r.response.rect);
            areas.left = Some(r.response.rect);
            csd::allow_tab(ctx, r.response.rect);
            beside_docked.min.x = beside_docked.min.x.max(r.response.rect.max.x);
        }
        if fit_right {
            let r = self.show_right_at(root, self.ui.panel_width_scaled(frame::Side::Right, scale));
            tour::note(ctx, "right", r.response.rect);
            areas.right = Some(r.response.rect);
            csd::allow_tab(ctx, r.response.rect);
            beside_docked.max.x = beside_docked.max.x.min(r.response.rect.min.x);
        }
        let r = egui::Panel::bottom("toolbar")
            .frame(bar_frame(ctx, self.ui.theme.header()))
            .show(root, |ui| {
                panels::tool_bar(ui, &mut self.canvas, &mut self.ui)
            });
        areas.toolbar = Some(r.response.rect);
        let preview = self.ui.only_3d();
        // dialogs may go anywhere in what the panels and bars leave, over the 3D half of the split view as well
        if !preview {
            let (row, rail) = self.drawing_docks(root);
            areas.context = Some(row);
            areas.modes = Some(rail);
        } else {
            self.clear_simplify();
        }
        let views = root.available_rect_before_wrap();
        self.show_notices(ctx, views);
        let split = self.ui.split_3d();
        self.canvas.split_rect = None;
        if split && self.ui.prefs.split_vertical {
            let h = root.available_rect_before_wrap().height();
            let r = egui::Panel::bottom("split3d_vertical")
                .resizable(true)
                .default_size((h * 0.45).max(150.0))
                .size_range(120.0..=(h - 160.0).max(121.0))
                .frame(egui::Frame::NONE.fill(self.ui.theme.view()))
                .show(root, |ui| view3d::preview(ui, self));
            self.canvas.split_rect = Some(r.response.rect);
        } else if split {
            let w = root.available_rect_before_wrap().width();
            let r = egui::Panel::right("split3d")
                .resizable(true)
                .default_size((w * 0.45).max(260.0))
                .size_range(220.0..=(w - 260.0).max(221.0))
                .frame(egui::Frame::NONE.fill(self.ui.theme.view()))
                .show(root, |ui| {
                    view3d::preview(ui, self);
                });
            self.canvas.split_rect = Some(r.response.rect);
        }
        let central = root.available_rect_before_wrap();
        canvas::set_central_rect(ctx, central);
        areas.view3d = if preview {
            Some(central)
        } else {
            self.canvas.split_rect
        };
        areas.canvas = (!preview).then_some(central);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(self.ui.theme.view()))
            .show(root, |ui| {
                if preview {
                    view3d::preview(ui, self)
                } else {
                    canvas::canvas(ui, self);
                    if !split {
                        view3d::warm_gl(ui, self);
                    }
                }
            });
        let budget = frame::panel_budget(width, scale, layout_step);
        if let Some(rect) = areas.left {
            let other = areas.right.map_or(0.0, |r| r.width());
            self.ui
                .resize_panel_edge(root, frame::Side::Left, scale, rect, budget - other);
        }
        if let Some(rect) = areas.right {
            let other = areas.left.map_or(0.0, |r| r.width());
            self.ui
                .resize_panel_edge(root, frame::Side::Right, scale, rect, budget - other);
        }
        if let Some(overlay) = overlay {
            // a panel drawn over the canvas is still the left or right panel for where a click lands
            match self.panel_over_canvas(ctx, scale, beside_docked, overlay) {
                Some((frame::Side::Left, r)) => areas.left = Some(r),
                Some((frame::Side::Right, r)) => areas.right = Some(r),
                None => {}
            }
        }
        self.checks_list(ctx, views, areas.left, areas.right);
        // the status bar's hint and pointer position, now that the views have answered this frame's input
        panels::status::fill(ctx, self);
        csd::edges(ctx);
        self.ui.show_op_advanced = widgets::op_advanced(ctx);
        panels::confirm_dialog(ctx, self);
        toolmgr::tool_manager(ctx, self);
        machmgr::machine_manager(ctx, self);
        testpost::window(ctx, &self.libs, &mut self.ui.win.test_post);
        if let Some(replace) = machimport::window(ctx, &mut self.libs) {
            self.import_pending_machine(replace);
        }
        backup::window(ctx, self);
        if let Some(a) = postask::window(ctx, &self.libs) {
            self.answer_post_question(a);
        }
        // one question at a time
        if self.libs.post_question.is_none() && !self.ui.setup.open {
            let tools_open = &mut self.ui.win.tools;
            if let Some(a) = toolask::window(ctx, &mut self.libs, &self.doc, tools_open) {
                self.answer_tool_question(a);
            }
        }
        self.ui.updater.poll();
        update::window(ctx, &mut self.ui);
        self.one_tool_window();
        // the open registered tool, then the tools with a window of their own (`app::tool_windows::WINDOWS`)
        toolhost::follow(ctx, self);
        self.draw_tool_windows(ctx);
        shortcuts::window(ctx, &mut self.ui.win.shortcuts);
        about::window(ctx, &mut self.ui.win.about, &self.ui.gl_info);
        usageui::window(ctx, self);
        setup::window(ctx, self);
        tour::window(ctx, &mut self.ui);
        gallery::window(ctx);
        checkui::gate::window(ctx, self);
        timeui::window(
            ctx,
            &self.doc,
            &mut self.tp,
            self.ui.theme.dark,
            &mut self.ui.win.time,
        );
        histui::window(ctx, self);
        if let Some(act) = delask::window(ctx, &mut self.doc, &mut self.ui.delete_ask) {
            match act {
                delask::DelAction::Detached => self.after_doc_edit(),
                delask::DelAction::Delete => self.delete_selection(),
                delask::DelAction::Blocked(why) => self.blocked(why),
            }
        }
        self.layer_edit_window(ctx);
        compareui::window(ctx, self);
        // Checks and Compare can select the Operations view after the panels
        // draw. Capture that choice before the next frame restores preferences.
        self.sync_prefs(ctx);
        exportui::window(ctx, self);
        self.file_work_card(ctx);
        editcurve::window(ctx, self);
        text::dialog(ctx, self);
        if let Some(trace::Action::Place { imp, name, origin }) =
            trace::dialog(ctx, &mut self.tools.trace)
        {
            self.tools.place_origin = origin;
            self.place_import(imp, name);
            self.tools.place_origin = None;
        }
        if let Some((pick, picture)) = imagechoice::dialog(ctx, &mut self.tools.pic) {
            self.finish_picture_import(pick, picture);
        }
        prefwin::dialog(ctx, self);
        canvas::scale_dialog(ctx, self);
        if let Some(act) = model3d::dialog(ctx, &mut self.tools.model3d) {
            match act {
                model3d::Action::Error(e) => self.say(app::Level::Error, e),
                model3d::Action::Place(r) => self.place_relief(r),
            }
        }
        if let Some(act) = picrelief::dialog(ctx, &mut self.tools.picrelief, &self.doc.data().tools)
        {
            match act {
                picrelief::Action::Error(e) => self.say(app::Level::Error, e),
                picrelief::Action::Place(r) => {
                    self.place_relief(r);
                    let r = patiocnc_core::commands::add_operation(
                        &mut self.doc,
                        &Default::default(),
                        patiocnc_core::opkind::OpKind::Photo,
                    );
                    self.command(r);
                }
            }
        }
        recovery::dialog(ctx, self);
        commands::window(ctx, self);
        csd::tab_skip(ctx);
        if self.libs.machines_dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.save_machines();
        }
        if self.libs.libs_dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.save_tool_libs();
        }

        let busy = ctx.input(|i| i.pointer.any_down());
        // a drag or a typed value ends: its frames become one undo step (or none, when it ended where it began)
        if !busy && !ctx.egui_wants_keyboard_input() {
            self.end_gesture();
        }
        self.report_dropped_steps();
        self.report_refusal();
        self.check_blocked();
        self.poll_checks();
        self.poll_generation();
        self.poll_export();
        self.schedule_generation(ctx, busy);
        if !self.ui.shows_3d() {
            view3d::prepare(self, ctx);
        }

        let title = format!(
            "{}{} - PatioCNC",
            self.file_name(),
            if self.doc.dirty() { " *" } else { "" }
        );
        if title != self.ui.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.ui.last_title = title;
        }
        if self.ui.want_quit {
            self.ui.want_quit = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        #[cfg(target_os = "macos")]
        finder::end_frame(self);
        usage::set_areas(areas);
        usage::take_crashes();
        usage::sample(self);
        usage::frame(frame_start.elapsed().as_micros().min(u128::from(u32::MAX)) as u32);
        usage::flush(ctx, || self.usage_info(ctx), false);
    }

    /// What the usage journal's session header says about the window: the renderer's class (never its name), the language,
    /// the length unit and the display scale.
    pub(crate) fn usage_info(&self, ctx: &egui::Context) -> usage::Info {
        usage::Info {
            renderer: patiocnc_core::usage::Renderer::classify(&self.ui.gl_info),
            language: patiocnc_core::usage::Code::new(patiocnc_core::i18n::language()),
            units: patiocnc_core::usage::Code::new(if self.ui.disp_in { "in" } else { "mm" }),
            scale_pct: (ctx.pixels_per_point() * 100.0).round().clamp(0.0, 1000.0) as u16,
        }
    }
}

fn bar_frame(ctx: &egui::Context, fill: egui::Color32) -> egui::Frame {
    egui::Frame::NONE
        .fill(fill)
        // egui 0.31 counts the stroke into a frame's size: the margin is a point smaller each side so the bars keep their height
        .inner_margin(egui::Margin::symmetric(7, 3))
        .stroke(egui::Stroke::new(
            1.0_f32,
            ctx.global_style()
                .visuals
                .widgets
                .noninteractive
                .bg_stroke
                .color,
        ))
}

#[cfg(test)]
use frame::LEFT_MIN_W;
use frame::{LEFT_W, RIGHT_W};
/// The panels' default widths: the same in every language (only the windows widen), wider with a larger UI font (`theme::text_scale`).
#[cfg(test)]
fn left_w(ctx: &egui::Context) -> f32 {
    (LEFT_W * theme::text_scale(ctx)).round()
}
#[cfg(test)]
fn right_w(ctx: &egui::Context) -> f32 {
    (RIGHT_W * theme::text_scale(ctx)).round()
}
/// Smallest canvas that still fits the bottom toolbar (view toggles left and right).
const MIN_CANVAS_W: f32 = 520.0;
/// Smallest window. It used to be both panels plus the smallest canvas (1354 x 640), but a window manager only tiles a window
/// into half the screen when the window may be that small (issue #43: Cinnamon would not tile it, not even to the top edge, where it
/// makes a top half). A window too narrow for the panels opens them on demand; a short one scrolls the panels. 680 is what
/// the Italian menus and the window buttons need side by side.
const MIN_W: f32 = 680.0;
const MIN_H: f32 = 360.0;

fn start_size(saved: &Option<prefs::Win>, win_override: Option<[f32; 2]>) -> [f32; 2] {
    if let Some(size) = win_override {
        return size;
    }
    // the size of the last session, kept within sensible limits
    if let Some(w) = saved {
        if w.w >= MIN_W && w.h >= MIN_H && w.w <= 8000.0 && w.h <= 6000.0 {
            return [w.w, w.h];
        }
    }
    [1440.0, 860.0]
}

/// Side panel frame without its own margin (the content adds it), so `exact_width` is the real outer width.
fn side_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::side_top_panel(&ctx.global_style()).inner_margin(0.0)
}

#[cfg(test)]
mod icon_tests {
    #[test]
    fn window_icon_decodes() {
        let i = super::window_icon().expect("icon");
        assert_eq!((i.width, i.height), (256, 256));
        assert_eq!(i.rgba.len(), 256 * 256 * 4);
    }

    #[test]
    fn idle_repaint_delay_is_at_most_three_seconds_when_focused() {
        use eframe::egui;
        let ctx = egui::Context::default();
        let mut app = super::App::new(None);
        app.ctx = ctx.clone();
        // Settle initial generation so the window is truly idle (no spinner or background work).
        crate::fuzz::settle(&mut app).expect("settle");
        // Set theme_checked to now so housekeeping does not spawn a theme job during this frame.
        app.ui.theme_checked = std::time::Instant::now();
        app.ui.win_restore = None;
        let run = |ctx: &egui::Context, app: &mut super::App, focused: bool, t: f64| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 860.0),
                )),
                time: Some(t),
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .focused = Some(focused);
            crate::headless::run_ui(ctx, input, |ui| app.ui_frame(ui))
        };
        // Warm up two frames so first-frame layout/focus repaints finish.
        let _ = run(&ctx, &mut app, true, 1.0);
        let _ = run(&ctx, &mut app, true, 2.0);
        let out_focused = run(&ctx, &mut app, true, 3.0);
        let delay_focused = out_focused.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(
            delay_focused <= std::time::Duration::from_secs(3),
            "focused idle repaint_delay {delay_focused:?} must be <= 3s"
        );
        assert!(
            delay_focused >= std::time::Duration::from_secs(1),
            "focused idle repaint_delay {delay_focused:?} should not spin faster than 1s when idle"
        );

        let out_unfocused = run(&ctx, &mut app, false, 4.0);
        let delay_unfocused = out_unfocused.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(
            delay_unfocused <= std::time::Duration::from_secs(30),
            "unfocused idle repaint_delay {delay_unfocused:?} must be <= 30s"
        );
    }
}

#[cfg(test)]
mod tests;

mod opdrag;

mod presetui;

mod commands;
