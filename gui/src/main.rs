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
mod editpoints;
mod exportui;
mod fields;
mod fitjoints;
mod frame;
#[cfg(test)]
mod fuzz;
mod gallery;
mod groupask;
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
    eframe::run_native(
        "PatioCNC",
        opts,
        Box::new(move |cc| {
            let mut app = App::with(arg, &scenes);
            app.ctx = cc.egui_ctx.clone();
            // settings or tool libraries that could not be read were set aside on the way here: say where they went
            let notes = prefs::take_notes();
            if !notes.is_empty() {
                app.say(app::Level::Warning, notes.join(" "));
            }
            if let Some(r) = &imported {
                let (level, msg) = toolmgr::legacy_import_message(r);
                app.say(level, msg);
            }
            if let Some(q) = &scenes.obj_query {
                objlist::set_query(&app.ctx, q.clone());
            }
            if scenes.win.is_none() {
                app.ui.win_restore = saved_restore.map(app::session::WinRestore::new);
            }
            // first run: no settings file yet (or an assistant that was never finished); PATIOCNC_SKIP_SETUP keeps tests and screenshots clean
            // usage recording: the real window of a release build only, never a screenshot or scene run (`PATIOCNC_WIN`)
            if scenes.win.is_none() && !scenes.skip_setup {
                usage::start(toolmgr::config_dir(), !app.ui.prefs.usage_off);
            }
            let first_run = !prefs::exists() || prefs::load().setup_done == Some(false);
            if scenes.show_setup.is_none() && first_run && !scenes.skip_setup {
                app.ui.setup.start(true);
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
                app.say(
                    app::Level::Warning,
                    patiocnc_core::i18n::tr_f(
                        "An interrupted setup restore was rolled back. Recovery files: {folder}",
                        &[("folder", &path.display())],
                    ),
                );
            }
            Ok(Box::new(app))
        }),
    )
}

impl App {
    /// The left panel; the value is the rectangle the content took (with its margin), which must never be wider than the panel.
    fn show_left(&mut self, ui: &mut egui::Ui) -> egui::InnerResponse<egui::Rect> {
        self.show_left_at(ui, left_w(ui.ctx()))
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
    fn show_right(&mut self, ui: &mut egui::Ui) -> egui::InnerResponse<egui::Rect> {
        let w = right_w(ui.ctx());
        self.show_right_at(ui, w)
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
        csd::tab_hook(ctx, raw_input);
        clipboard::forward_shortcut(ctx, raw_input);
    }

    /// A clean exit writes the usage journal's last events now.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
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
        self.ui_frame(ui);
        self.ui.usage_info = Some(self.usage_info(ctx));
        csd::focus_ring(ctx);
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
        self.canvas.solo_op = self
            .canvas
            .solo_op
            .filter(|id| self.doc.data().ops.iter().any(|o| o.id == *id));
        widgets::set_inches(ctx, self.ui.disp_in);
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
        csd::tab_regions_reset(ctx);
        let dropped: Option<String> = ctx.input(|i| {
            i.raw
                .dropped_files
                .first()
                .filter(|f| !f.path().as_os_str().is_empty())
                .map(|f| f.path().display().to_string())
        });
        if let Some(p) = dropped {
            if !self.dispatch_import(&p) {
                self.request(app::Action::Open(p));
            }
        }

        // window close button: ask first when there are unsaved changes
        if ctx.input(|i| i.viewport().close_requested()) {
            self.remember_workspace(true);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.doc.dirty() && !self.ui.quit_ok {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.ui.pending = Some(app::Action::Quit);
        }

        self.housekeeping(ctx);
        self.poll_dialog();
        if self.ui.pending.is_none() && !self.ui.recovery.prompt() {
            // the shortcuts of the action list first, then the keys of the canvas's modes and drags
            self.ui.dismiss_panel(ctx);
            self.action_keyboard(ctx);
            if !self.ui.commands.open
                && self.ui.delete_ask.is_none()
                && self.ui.group_ask.is_none()
                && self.ui.layer_ask.is_none()
            {
                canvas::handle_keys(ctx, self);
            }
        }
        // the Part editor belongs to Design: a step switch made by a key, a menu or a button closes it
        self.part_edit_guard();

        let width = root.available_width();
        self.ui.place_panels(ctx, width);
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
        let (fit_left, fit_right) = self.ui.place_panels(ctx, width);
        // An action in a panel or canvas may request a different panel for next frame.
        let overlay = self.ui.overlay();
        // a floating panel covers only what the docked panels leave: a docked inspector stays live beside it
        let mut beside_docked = workspace;
        if fit_left {
            let r = self.show_left(root);
            tour::note(ctx, "left", r.response.rect);
            areas.left = Some(r.response.rect);
            csd::allow_tab(ctx, r.response.rect);
            beside_docked.min.x = beside_docked.min.x.max(r.response.rect.max.x);
        }
        if fit_right {
            let r = self.show_right(root);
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
        if self.ui.crash_report.is_some() {
            egui::Panel::top("crashbar")
                .frame(
                    bar_frame(ctx, self.ui.theme.header())
                        .inner_margin(egui::Margin::symmetric(9, 5)),
                )
                .show(root, |ui| {
                    crash::bar(ui, &mut self.ui.crash_report, self.ui.theme.dark)
                });
        }
        if self.ui.error.is_some() {
            egui::Panel::top("msgbar")
                .frame(
                    bar_frame(ctx, self.ui.theme.header())
                        .inner_margin(egui::Margin::symmetric(9, 5)),
                )
                .show(root, |ui| {
                    panels::message_bar(ui, &mut self.ui);
                    self.import_buttons(ui);
                });
        }
        // a clamp the toolpath runs into is the most serious warning: it has a bar of its own for as long as it is so
        if !self.tp.state.clamp_hits.is_empty() && self.tp.state.output.is_some() {
            egui::Panel::top("clampbar")
                .frame(
                    bar_frame(ctx, self.ui.theme.header())
                        .inner_margin(egui::Margin::symmetric(9, 5)),
                )
                .show(root, |ui| panels::clamp_bar(ui, &self.tp, &mut self.ui));
        }
        if !checkui::bar_findings(self).is_empty() {
            egui::Panel::top("checksbar")
                .frame(
                    bar_frame(ctx, self.ui.theme.header())
                        .inner_margin(egui::Margin::symmetric(9, 5)),
                )
                .show(root, |ui| checkui::bar(ui, &self.tp, &mut self.ui));
        }
        // dialogs may go anywhere in what the panels and bars leave, over the 3D half of the split view as well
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
        if let Some(overlay) = overlay {
            // a panel drawn over the canvas is still the left or right panel for where a click lands
            match self.panel_over_canvas(ctx, beside_docked, overlay) {
                Some((frame::Side::Left, r)) => areas.left = Some(r),
                Some((frame::Side::Right, r)) => areas.right = Some(r),
                None => {}
            }
        }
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
        self.ui.updater.poll();
        self.sync_prefs(ctx);
        update::window(ctx, &mut self.ui);
        self.one_tool_window();
        // the registered shape tools' window, then the tools with a window of their own (`app::tool_windows::WINDOWS`)
        toolhost::dialog(ctx, self);
        self.draw_tool_windows(ctx);
        shortcuts::window(ctx, &mut self.ui.win.shortcuts);
        about::window(ctx, &mut self.ui.win.about, &self.ui.gl_info);
        usageui::window(ctx, self);
        setup::window(ctx, self);
        tour::window(ctx, &mut self.ui);
        gallery::window(ctx);
        checkui::window(ctx, &mut self.doc, &self.tp, &mut self.ui);
        checkui::export_gate(ctx, self);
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
            }
        }
        if let Some(grouped) = groupask::window(ctx, &mut self.doc, &mut self.ui.group_ask) {
            self.doc.set_selection(grouped);
            self.after_doc_edit();
        }
        self.layer_edit_window(ctx);
        compareui::window(ctx, self);
        exportui::window(ctx, self);
        editpoints::dialog(ctx, self);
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
            self.doc.end_continuous();
        }
        self.report_dropped_steps();
        self.report_refusal();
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

/// Navigator and inspector widths before text scaling (workspace decisions W1 and W10).
const LEFT_W: f32 = 264.0;
const RIGHT_W: f32 = 360.0;
/// The panels' widths: the same in every language (only the windows widen), wider with a larger UI font (`theme::text_scale`).
fn left_w(ctx: &egui::Context) -> f32 {
    (LEFT_W * theme::text_scale(ctx)).round()
}
fn right_w(ctx: &egui::Context) -> f32 {
    (RIGHT_W * theme::text_scale(ctx)).round()
}
/// Smallest canvas that still fits the bottom toolbar (view toggles left and right) and the floating palette.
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

/// The side panels keep their width whatever the language, the units, the project and the operation being edited: a card that is too
/// wide for its panel would push the panel wider. The check runs the real panels without a window, once per language in a process of
/// its own (the language is a global setting).
#[cfg(test)]
mod layout_tests {
    use super::*;
    use patiocnc_core::backdrop::Backdrop;
    use patiocnc_core::model::{Clamp, Operation};

    /// Every kind of operation, the Inlay plug included.
    const KINDS: [patiocnc_core::opkind::OpKind; 14] = patiocnc_core::opkind::OpKind::ALL;

    /// Runs a few frames (layouts settle over two) and returns the panel and content widths of the last one.
    fn widths(ctx: &egui::Context, app: &mut App) -> [f32; 4] {
        let mut out = [0.0; 4];
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1876.0, 1500.0),
                )),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(ctx, input, |ui| {
                widgets::set_inches(ui.ctx(), app.ui.disp_in);
                let l = app.show_left(ui);
                let r = app.show_right(ui);
                out = [
                    l.response.rect.width(),
                    l.inner.width(),
                    r.response.rect.width(),
                    r.inner.width(),
                ];
            });
        }
        out
    }

    fn check(ctx: &egui::Context, app: &mut App, what: &str) {
        let w = widths(ctx, app);
        let lang = patiocnc_core::i18n::language();
        assert!((w[0] - LEFT_W).abs() < 0.5 && w[1] <= LEFT_W + 0.5, "left panel is {:.1} wide with content {:.1} (should be {LEFT_W}): {what} [{lang}, inches {}]", w[0], w[1], app.ui.disp_in);
        assert!((w[2] - RIGHT_W).abs() < 0.5 && w[3] <= RIGHT_W + 0.5, "right panel is {:.1} wide with content {:.1} (should be {RIGHT_W}): {what} [{lang}, inches {}]", w[2], w[3], app.ui.disp_in);
    }

    /// A busy project: clamps, a backdrop, and every kind of operation.
    fn busy(app: &mut App) {
        app.edit(None, |d| {
            for i in 0..3 {
                d.clamps.push(Clamp {
                    x: -30.0 - i as f64,
                    y: 60.0,
                    w: 30.0,
                    h: 30.0,
                    height: 20.0,
                });
            }
            d.backdrop = Some(Backdrop {
                name: "a long picture name for a backdrop.jpg".into(),
                x: 0.0,
                y: 0.0,
                w: 150.0,
                aspect: 0.7,
                opacity: 0.4,
                visible: true,
                locked: false,
                img: "".into(),
            });
            let tool = d.tools[0].id.clone();
            for k in KINDS {
                let mut p = patiocnc_core::shapes::default_op_params(&tool);
                p.kind = k;
                let id = d.new_operation_id();
                d.ops.push(Operation {
                    name: String::new(),
                    id,
                    p,
                });
            }
        });
    }

    fn run_language(code: &str) {
        patiocnc_core::i18n::set_language(code);
        let ctx = egui::Context::default();
        theme::apply_style(
            &ctx,
            &theme::Theme {
                dark: true,
                desktop_accent: egui::Color32::from_rgb(0x35, 0x84, 0xe4),
                size: 14.0,
                colours: theme::Colours::Brand,
            },
        );
        for inches in [false, true] {
            use patiocnc_core::sample::Kind;
            for kind in [
                None,
                Some(Kind::NamePlate),
                Some(Kind::Box),
                Some(Kind::Relief),
                Some(Kind::ShapedRelief),
                Some(Kind::Oval),
            ] {
                let mut app = App::new(None);
                app.ui.disp_in = inches;
                if let Some(k) = kind {
                    app.load_sample(k);
                }
                for busy_too in [false, true] {
                    if busy_too {
                        busy(&mut app);
                    }
                    let what = format!("{:?} sample, busy {busy_too}", kind.map(|k| k.title()));
                    // Job setup contains the imported placements and clamps. Selecting
                    // the drawing below replaces this entire subject.
                    app.ui.step = app::Step::Design;
                    app.doc.sel_mut().clear();
                    check(&ctx, &mut app, &format!("{what}, job setup"));
                    // every operation in turn, with all the shapes selected, in each step and on each tab of `Export`'s panel (the
                    // panels are drawn in every step here, so each one is measured with every content it can have)
                    let ops: Vec<patiocnc_core::ids::OperationId> =
                        app.doc.data().ops.iter().map(|o| o.id).collect();
                    app.doc
                        .set_selection(app.doc.data().loops.iter().map(|l| l.id).collect());
                    use app::{ExportTab, Step};
                    for tab in [
                        (Step::Design, ExportTab::Export),
                        (Step::Operations, ExportTab::Export),
                        (Step::Export, ExportTab::Export),
                        (Step::Export, ExportTab::Gcode),
                        (Step::Export, ExportTab::Notes),
                    ] {
                        (app.ui.step, app.ui.export_tab) = tab;
                        check(
                            &ctx,
                            &mut app,
                            &format!("{what}, no operation, tab {tab:?}"),
                        );
                        for id in &ops {
                            app.edit(None, |d| {
                                d.act = Some(*id);
                            });
                            check(
                                &ctx,
                                &mut app,
                                &format!("{what}, operation {id}, tab {tab:?}"),
                            );
                        }
                    }
                }
            }
        }
    }

    /// A Flute with its pattern on and the advanced settings shown: the maintainer's recorded session saw the right panel
    /// cut off on its left after ticking *Pattern*, for the rest of the session (U0 workspace audit H8).
    #[test]
    fn a_flute_pattern_keeps_the_panel_width() {
        patiocnc_core::i18n::set_language("en");
        let ctx = egui::Context::default();
        theme::apply_style(
            &ctx,
            &theme::Theme {
                dark: true,
                desktop_accent: egui::Color32::from_rgb(0x35, 0x84, 0xe4),
                size: 14.0,
                colours: theme::Colours::Brand,
            },
        );
        for inches in [false, true] {
            let mut app = App::new(None);
            app.ui.disp_in = inches;
            app.ui.show_op_advanced = true;
            app.ui.step = app::Step::Operations;
            app.edit(None, |d| {
                let tool = d.tools[0].id.clone();
                let mut p = patiocnc_core::shapes::default_op_params(&tool);
                p.kind = patiocnc_core::opkind::OpKind::Flute;
                let mut f = patiocnc_core::flute::Flute::default();
                (f.rise, f.side) = patiocnc_core::flute::Pattern::Zigzag.waves(3.0, 1.5);
                p.flute = Some(f);
                let id = d.new_operation_id();
                d.ops.push(Operation {
                    name: String::new(),
                    id,
                    p,
                });
                d.act = Some(id);
            });
            check(&ctx, &mut app, "a flute with a pattern");
        }
    }

    /// The child process of `panels_keep_their_width`: does nothing unless it is told which language to try.
    #[test]
    fn panel_width_in_one_language() {
        if let Ok(code) = std::env::var("PATIOCNC_LAYOUT_LANG") {
            run_language(&code);
        }
    }

    #[test]
    fn panels_keep_their_width() {
        let exe = std::env::current_exe().unwrap();
        for code in ["en", "it", "pseudo"] {
            let out = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "layout_tests::panel_width_in_one_language",
                    "--nocapture",
                ])
                .env("PATIOCNC_LAYOUT_LANG", code)
                .env(
                    "PATIOCNC_CONFIG_DIR",
                    std::env::temp_dir().join(format!("patio-layout-test-{code}")),
                )
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{code}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

mod opdrag;

mod presetui;

mod commands;
