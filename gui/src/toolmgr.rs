//! Tool manager: tool libraries (several named sets), tool list and tool editor, like the
//! browser app's "Tool library" dialog. Libraries live in the user's config directory.
use crate::app::App;
use crate::csd::ShowFollowing;
use crate::icons::{icon_button, paint_cutter, Icon};
use crate::widgets::Tip;
use eframe::egui::{self, Align, Color32, Layout, Sense, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::toollib::{self, has_angle, shape_label, ToolLibs, SHAPES, SPEED_UNITS};
use std::path::PathBuf;

/// The ink shown for a pen with no colour of its own.
pub const DEFAULT_INK: [u8; 3] = [24, 28, 48];

#[cfg(not(test))]
pub fn config_dir() -> Option<PathBuf> {
    patiocnc_core::machines::config_dir()
}

/// Tests never touch the user's real config folder, and never each other's: each test gets its own temporary one.
///
/// `cargo test` runs all the GUI's tests as threads of one process, each on a thread named after the test, while
/// nextest gives each test a process of its own. A folder per process let tests running side by side read the
/// settings, machines and tool libraries another test had just written (`App::new` loads them, every frame saves the
/// settings), which made layout and banner tests fail now and then under `cargo test` only. The folder is per process
/// and per test thread; a thread the test starts itself gets one of its own too, so pass a path to it instead.
///
/// The process part is the process id and the time the process first asked, not the id alone: ids come back (Linux counts to
/// 32768 by default and nextest starts a process per test), and the folders are left behind, so a test given the id of an earlier
/// run of itself read the settings that run had saved and failed now and then under nextest.
#[cfg(test)]
pub fn config_dir() -> Option<PathBuf> {
    static RUN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let run = RUN.get_or_init(|| {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        format!("{}-{t}", std::process::id())
    });
    let thread = std::thread::current();
    let name = match thread.name() {
        Some(n) => n
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>(),
        None => format!("{:?}", thread.id())
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect(),
    };
    Some(
        std::env::temp_dir()
            .join(format!("patiocnc-gui-test-{run}"))
            .join(name),
    )
}

/// The first start imports PutiaCNC's config folder into PatioCNC's (rebrand decision D5). Tests never import: they have folders
/// of their own.
#[cfg(not(test))]
pub fn import_legacy_config() -> Option<Result<patiocnc_core::legacy::ConfigImport, String>> {
    patiocnc_core::legacy::import_config_on_first_start()
}

#[cfg(test)]
pub fn import_legacy_config() -> Option<Result<patiocnc_core::legacy::ConfigImport, String>> {
    None
}

/// What the banner says after the first start imported (or failed to import) PutiaCNC's config folder.
pub fn legacy_import_message(
    r: &Result<patiocnc_core::legacy::ConfigImport, String>,
) -> (crate::app::Level, String) {
    use patiocnc_core::i18n::tr_f;
    match r {
        Ok(i) if i.left_out.is_empty() => (
            crate::app::Level::Info,
            tr_f("Imported your setup from PutiaCNC ({folder}). The PutiaCNC folder was not changed.", &[("folder", &i.from.display())]),
        ),
        Ok(i) => (
            crate::app::Level::Warning,
            tr_f("Imported your setup from PutiaCNC ({folder}). The PutiaCNC folder was not changed. Not imported: {list}", &[("folder", &i.from.display()), ("list", &i.left_out.join(" "))]),
        ),
        Err(e) => (
            crate::app::Level::Warning,
            tr_f("Could not import your setup from PutiaCNC: {e} PatioCNC starts with a new setup; the PutiaCNC folder was not changed.", &[("e", e)]),
        ),
    }
}

pub fn libs_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("tool-libraries.json"))
}

pub fn load_tool_libs() -> ToolLibs {
    libs_path()
        .and_then(|p| crate::prefs::read_config(&p, ToolLibs::from_json))
        .unwrap_or_default()
}

enum LibAct {
    Switch(String),
    New,
    Duplicate,
    Delete,
    Export,
    Import,
    ReadyOpen,
    Bundled(usize),
    Rename(String),
}

impl App {
    /// Write the libraries to disk (normalised copy; the live data keeps what the user is typing).
    pub fn save_tool_libs(&mut self) {
        self.libs.libs_dirty = false;
        let Some(p) = libs_path() else { return };
        let mut copy = self.libs.tool_libs.clone();
        copy.repair();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = patiocnc_core::persist::write_if_changed(&p, copy.to_json().as_bytes()) {
            self.libs.tool_msg = tr_f("Could not save the tool libraries: {e}", &[("e", &e)]);
        }
    }

    /// Make the project's tools match the current library: tools the project brings along are
    /// added to the library, operations whose tool is missing are pointed at the first tool.
    /// Returns how many operations were re-pointed.
    pub fn sync_tools(&mut self) -> usize {
        let lib = self.libs.tool_libs.current_mut();
        toollib::merge_project_tools(lib, &self.doc.data().tools);
        let tools = lib.tools.clone();
        // the project's tool list changed too, not only the operations that were re-pointed: either makes it dirty
        let n = self.doc.sync_tools(tools, true);
        self.tp.state.gen_pending = true;
        self.libs.libs_dirty = true;
        n
    }

    /// Force the project's tool list to the library's (used after undo/redo so the library stays the master).
    pub fn apply_lib_tools(&mut self) {
        let tools = self.libs.tool_libs.current().tools.clone();
        self.doc.sync_tools(tools, false);
    }

    /// Call after editing tools in the current library. The project's tool list changed, so the edit-keyed caches are
    /// invalidated and the toolpath is marked stale together (finding 1b: `gen_pending` alone left `edit_ver` behind).
    fn tools_edited(&mut self) {
        let tools = self.libs.tool_libs.current().tools.clone();
        self.doc.sync_tools(tools, false);
        self.tp.state.gen_pending = true;
        self.libs.libs_dirty = true;
    }

    fn lib_action(&mut self, act: LibAct) {
        match act {
            LibAct::Switch(id) => {
                self.libs.tool_libs.switch(&id);
                self.after_lib_switch(None);
            }
            LibAct::New => {
                self.libs.tool_libs.new_library();
                self.after_lib_switch(Some(
                    tr("Created a library with the common hobby tools.").into(),
                ));
            }
            LibAct::Duplicate => {
                self.libs.tool_libs.duplicate();
                self.after_lib_switch(Some(
                    tr("Saved a copy. You are now editing the copy.").into(),
                ));
            }
            LibAct::Delete => match self.libs.tool_libs.delete_current() {
                Ok(name) => {
                    self.after_lib_switch(Some(tr_f("Deleted \"{name}\".", &[("name", &name)])))
                }
                Err(e) => self.libs.tool_msg = e,
            },
            LibAct::Rename(name) => {
                self.libs.tool_libs.rename_current(&name);
                self.libs.tool_msg = tr("Renamed.").into();
                self.libs.libs_dirty = true;
            }
            LibAct::Export => {
                let l = self.libs.tool_libs.current();
                let fname = format!(
                    "{}-tools.json",
                    l.name
                        .chars()
                        .map(|c| if c.is_alphanumeric() || c == '.' || c == '-' {
                            c
                        } else {
                            '_'
                        })
                        .collect::<String>()
                );
                self.spawn_dialog(crate::app::DlgKind::LibExport, move || {
                    rfd::FileDialog::new()
                        .add_filter(tr("Tool library"), &["json"])
                        .set_file_name(fname)
                        .save_file()
                });
            }
            LibAct::ReadyOpen => self.libs.ready_open = true,
            LibAct::Bundled(i) => {
                let (name, json) = toollib::BUNDLED[i];
                if let Some(l) = self.libs.tool_libs.libs.iter().find(|l| l.name == name) {
                    let id = l.id.clone();
                    self.libs.tool_libs.switch(&id);
                    self.after_lib_switch(Some(tr_f(
                        "\"{name}\" is already in your libraries.",
                        &[("name", &name)],
                    )));
                } else {
                    match self.libs.tool_libs.import(json) {
                        Ok((name, n)) => self.after_lib_switch(Some(patiocnc_core::i18n::tr_nf(
                            n as u64,
                            "Added \"{name}\" ({n} tool).",
                            "Added \"{name}\" ({n} tools).",
                            &[("name", &name)],
                        ))),
                        Err(e) => self.libs.tool_msg = e,
                    }
                }
            }
            LibAct::Import => {
                self.spawn_dialog(crate::app::DlgKind::LibImport, || {
                    rfd::FileDialog::new()
                        .add_filter(tr("Tool library"), &["json"])
                        .pick_file()
                });
            }
        }
    }

    pub fn finish_lib_export(&mut self, p: std::path::PathBuf) {
        self.libs.tool_msg = match patiocnc_core::persist::write_atomic(
            &p,
            self.libs.tool_libs.export_current().as_bytes(),
        ) {
            Ok(()) => tr_f(
                "Exported \"{name}\".",
                &[("name", &self.libs.tool_libs.current().name)],
            ),
            Err(e) => tr_f("Could not export: {e}", &[("e", &e)]),
        };
    }

    pub fn finish_lib_import(&mut self, p: std::path::PathBuf) {
        match std::fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|s| self.libs.tool_libs.import(&s))
        {
            Ok((name, n)) => self.after_lib_switch(Some(patiocnc_core::i18n::tr_nf(
                n as u64,
                "Imported \"{name}\" ({n} tool).",
                "Imported \"{name}\" ({n} tools).",
                &[("name", &name)],
            ))),
            Err(e) => self.libs.tool_msg = e,
        }
    }

    pub(crate) fn after_lib_switch(&mut self, msg: Option<String>) {
        self.libs.keep_project_tools = false;
        self.libs.tool_sel = self.libs.tool_libs.current().tools[0].id.clone();
        self.libs.confirm_tool_del = false;
        self.libs.confirm_lib_del = false;
        let tools = self.libs.tool_libs.current().tools.clone();
        // operations whose cutter is not in the new library move to its first one: the person's choice, so an undoable edit;
        // the cutter list itself follows the library without a step
        let r = patiocnc_core::commands::project::reassign_missing_tools(&mut self.doc, &tools);
        let n = self.command(r).unwrap_or(0);
        self.doc.sync_tools(tools.clone(), false);
        let first = tools[0].name.clone();
        self.libs.tool_msg = if n > 0 {
            patiocnc_core::i18n::tr_nf(
                n as u64,
                "{n} operation switched to \"{first}\" because its tool is not in this library.",
                "{n} operations switched to \"{first}\" because their tool is not in this library.",
                &[("first", &first)],
            )
        } else {
            msg.unwrap_or_else(|| {
                tr_f(
                    "Loaded \"{name}\".",
                    &[("name", &self.libs.tool_libs.current().name)],
                )
            })
        };
        self.tp.state.gen_pending = true;
        self.libs.libs_dirty = true;
    }
}

/// The window. Call every frame; it draws nothing while closed.
/// The list of the maker libraries built into the app; clicking one adds it (or switches to it if it is already there).
fn ready_window(ctx: &egui::Context, libs: &mut crate::app::Libraries) -> Option<usize> {
    if !libs.ready_open {
        return None;
    }
    let mut close = false;
    let mut pick: Option<usize> = None;
    egui::Window::new("Add a ready-made library").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Add a ready-made library", ctx.content_rect().center()))
        .show(ctx, crate::csd::trapped(|ui| {
            if crate::csd::dialog_header(ui, tr("Add a ready-made library"), true) { close = true; }
            ui.set_min_width(340.0);
            ui.add_space(4.0);
            for (i, (name, json)) in toollib::BUNDLED.iter().enumerate() {
                let have = libs.tool_libs.libs.iter().any(|l| l.name == *name);
                let txt = (if json.contains("\"shape\": \"pen\"") { tr_f("{name}  ({n} pens)", &[("name", &name), ("n", &toollib::bundled_count(json))]) } else { tr_f("{name}  ({n} bits)", &[("name", &name), ("n", &toollib::bundled_count(json))]) }) + if have { tr("  \u{b7} added") } else { "" };
                if ui.add_sized([ui.available_width(), 26.0], egui::Button::new(txt)).clicked() { pick = Some(i); }
                ui.add_space(2.0);
            }
            ui.add_space(2.0);
            ui.weak(tr("\"added\" marks libraries you already have."));
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new(tr("Brand names are trademarks of their owners; PatioCNC is not affiliated with or endorsed by them. Dimensions come from the makers' published catalogs; speeds and feeds are generic starting values, not the makers' recommendations.")).small().weak()).wrap());
        }));
    if pick.is_some() {
        close = true;
    }
    if close {
        libs.ready_open = false;
    }
    pick
}

pub fn tool_manager(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.tools {
        return;
    }
    let mut open = true;
    let mut close = false;
    crate::csd::tall_dialog(
        ctx,
        "Tool library",
        egui::Window::new("Tool library")
            .frame(crate::csd::dialog_frame(ctx))
            .constrain_to(crate::csd::dialog_bounds(ctx))
            .title_bar(false)
            .collapsible(false)
            .movable(false)
            .resizable(true)
            .default_size([925.0, 650.0])
            .min_width(925.0)
            .max_width(925.0)
            .min_height(340.0),
        925.0,
        650.0,
    )
    .pivot(egui::Align2::CENTER_CENTER)
    .current_pos(crate::csd::spot(
        ctx,
        "Tool library",
        ctx.content_rect().center(),
    ))
    .show(
        ctx,
        crate::csd::trapped(|ui| {
            if crate::csd::dialog_header(ui, tr("Tool library"), true) {
                close = true;
            }
            let was = app.libs.ready_open;
            body(ui, app);
            if app.libs.ready_open && !was {
                ctx.request_repaint();
            } // draw the new window right away, not on the next mouse move
        }),
    );
    if let Some(i) = ready_window(ctx, &mut app.libs) {
        app.lib_action(LibAct::Bundled(i));
    }
    if close {
        open = false;
    }
    if !open {
        app.ui.win.tools = false;
        app.libs.tool_libs.repair();
        app.tools_edited();
        app.save_tool_libs();
    }
}

fn unit_k(app: &App) -> f64 {
    if app.ui.disp_in {
        25.4
    } else {
        1.0
    }
}

fn body(ui: &mut Ui, app: &mut App) {
    // make sure a valid tool is selected
    if !app
        .libs
        .tool_libs
        .current()
        .tools
        .iter()
        .any(|t| t.id == app.libs.tool_sel)
    {
        app.libs.tool_sel = app.libs.tool_libs.current().tools[0].id.clone();
    }

    // the list column is as tall as the form next to it (measured last frame), so its buttons stay at the bottom
    // each side scrolls on its own: the list inside tool_list, the form in its own scroll area, so wheeling over one never moves the other
    // The panes take what the window leaves after the footer. The footer's real height is measured (last frame's), because a guess that is
    // too small makes the window taller every frame: it grows to fit the content and the panes then grow to fill the window.
    let fkey = egui::Id::unique("toolmgr_footer_h");
    let footer = ui.ctx().data(|d| d.get_temp::<f32>(fkey)).unwrap_or(110.0);
    let room = (ui.available_height() - footer)
        .clamp(120.0, (ui.ctx().content_rect().height() - 140.0).max(160.0));
    let h = room.max(120.0);
    let y_start = ui.min_rect().max.y;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(305.0, h), Layout::top_down(Align::LEFT), |ui| {
            tool_list(ui, app, h)
        });
        // fixed-height divider (ui.separator() would stretch to the whole available height and make the window grow)
        let (sep, _) = ui.allocate_exact_size(egui::vec2(8.0, h), Sense::hover());
        ui.painter().line_segment(
            [
                egui::pos2(sep.center().x, sep.min.y),
                egui::pos2(sep.center().x, sep.max.y),
            ],
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
        let w = ui.available_width().max(380.0);
        ui.allocate_ui_with_layout(egui::vec2(w, h), Layout::top_down(Align::LEFT), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("toolform")
                .max_height(h)
                .min_scrolled_height(h)
                .auto_shrink([false, false])
                .show_following(ui, |ui| tool_form(ui, app));
        });
    });
    ui.add_space(6.0);
    let (ln, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [ln.left_center(), ln.right_center()],
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    ui.add_space(8.0);
    if let Some(a) = lib_row(ui, &mut app.libs) {
        app.lib_action(a);
    }
    ui.add_space(8.0);
    ui.weak(if app.libs.tool_msg.is_empty() {
        tr("Libraries are saved automatically.")
    } else {
        app.libs.tool_msg.as_str()
    });
    // everything below the nominal pane height: the footer, and any overshoot of the panes' own rows
    let foot = ui.min_rect().max.y - y_start - h;
    if (foot - footer).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(fkey, foot));
        ui.ctx().request_repaint();
    }
}

fn tool_list(ui: &mut Ui, app: &mut App, h: f32) {
    let groups: [(&str, &str); 2] = if app.ui.disp_in {
        [("in", tr("Imperial")), ("mm", tr("Metric"))]
    } else {
        [("mm", tr("Metric")), ("in", tr("Imperial"))]
    };
    let dark = app.ui.theme.dark;
    let lib = app.libs.tool_libs.current().clone();
    // each tool's slot in the tool rack of the project's machine (read only; the Tool rack tab of the machine edits it)
    let rack = rack_machine(app);
    let mut pick: Option<String> = None;
    let mut toggles: Vec<(String, bool)> = Vec::new(); // groups the user clicked: (key, now open)
    ui.horizontal(|ui| {
        let clear_w = if app.libs.tool_query.is_empty() {
            0.0
        } else {
            56.0
        };
        let r = crate::theme::components::field(
            ui,
            egui::TextEdit::singleline(&mut app.libs.tool_query)
                .hint_text(tr("Search tools (name, type, size)"))
                .desired_width(ui.available_width() - clear_w - 6.0),
        );
        if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.libs.tool_query.clear();
        }
        if !app.libs.tool_query.is_empty() && ui.button(tr("Clear")).clicked() {
            app.libs.tool_query.clear();
        }
    });
    ui.add_space(4.0);
    let words: Vec<String> = app
        .libs
        .tool_query
        .to_lowercase()
        .replace('\u{2033}', "\"")
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    let searching = !words.is_empty();
    let matches = |t: &patiocnc_core::model::Tool| -> bool {
        if !searching {
            return true;
        }
        let hay = format!(
            "{} {} {} {} {} {}",
            t.name,
            shape_label(&t.shape),
            toollib::category(&t.shape).1,
            toollib::fmt_dia(t.dia, &t.sys, false),
            t.dia,
            t.notes
        )
        .to_lowercase()
        .replace('\u{2033}', "\"");
        words.iter().all(|w| hay.contains(w.as_str()))
    };
    let mut shown = 0usize;
    egui::ScrollArea::vertical()
        .id_salt("toollist")
        .max_height(h - 44.0 - 30.0)
        .auto_shrink([false, false])
        .show_following(ui, |ui| {
            for (sys, label) in groups {
                let g: Vec<_> = lib
                    .tools
                    .iter()
                    .filter(|t| t.sys == sys && matches(t))
                    .collect();
                shown += g.len();
                if g.is_empty() {
                    continue;
                }
                // a group the user opened or closed stays that way (also after a restart); the others start open only around the selected tool
                let ukey = format!("{}|{}", lib.id, sys);
                let unit_open = searching
                    || app
                        .ui
                        .prefs
                        .tool_groups
                        .get(&ukey)
                        .copied()
                        .unwrap_or_else(|| g.iter().any(|t| t.id == app.libs.tool_sel));
                let ur = egui::CollapsingHeader::new(
                    egui::RichText::new(format!("{label}  ({})", g.len())).strong(),
                )
                .id_salt(("tgrp", lib.id.clone(), sys))
                .open(Some(unit_open))
                .show(ui, |ui| {
                    let mut kinds: Vec<(usize, &str)> =
                        g.iter().map(|t| toollib::category(&t.shape)).collect();
                    kinds.sort();
                    kinds.dedup();
                    for (ko, kname) in kinds {
                        let n = g
                            .iter()
                            .filter(|t| toollib::category(&t.shape).0 == ko)
                            .count();
                        let has_sel = g.iter().any(|t| {
                            t.id == app.libs.tool_sel && toollib::category(&t.shape).0 == ko
                        });
                        let tkey = format!("{}|{}|{}", lib.id, sys, ko);
                        let type_open = searching
                            || app
                                .ui
                                .prefs
                                .tool_groups
                                .get(&tkey)
                                .copied()
                                .unwrap_or(has_sel);
                        let tr = egui::CollapsingHeader::new(
                            egui::RichText::new(format!("{kname}  ({n})"))
                                .small()
                                .weak(),
                        )
                        .id_salt(("tgrp", lib.id.clone(), sys, ko))
                        .open(Some(type_open))
                        .show(ui, |ui| {
                            for t in g
                                .iter()
                                .filter(|t| toollib::category(&t.shape).0 == ko)
                                .copied()
                            {
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 30.0),
                                    Sense::click(),
                                );
                                let sel = t.id == app.libs.tool_sel;
                                let vis = ui.visuals().clone();
                                if sel {
                                    ui.painter().rect_filled(
                                        rect,
                                        crate::theme::radius::M,
                                        vis.selection.bg_fill,
                                    );
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        crate::theme::radius::M,
                                        vis.widgets.hovered.bg_fill,
                                    );
                                }
                                let col = if sel {
                                    vis.selection.stroke.color
                                } else {
                                    vis.text_color()
                                };
                                let ic = egui::Rect::from_center_size(
                                    egui::pos2(rect.min.x + 18.0, rect.center().y),
                                    egui::vec2(16.0, 24.0),
                                );
                                paint_cutter(
                                    ui.painter(),
                                    ic,
                                    &t.shape,
                                    t.angle,
                                    if t.shape == "pen" {
                                        t.dia
                                    } else {
                                        t.tip / (t.dia / 2.0).max(1e-6)
                                    },
                                    (t.arc / (t.dia / 2.0).max(1e-6), t.concave),
                                    if sel {
                                        vis.selection.stroke.color
                                    } else {
                                        vis.text_color()
                                    },
                                );
                                // the ink of a pen, as a dot at the foot of its picture
                                if let Some(c) = t.ink_rgb().filter(|_| t.shape == "pen") {
                                    let at = egui::pos2(ic.max.x + 2.0, ic.max.y - 4.0);
                                    ui.painter().circle(
                                        at,
                                        4.5,
                                        Color32::from_rgb(c[0], c[1], c[2]),
                                        egui::Stroke::new(1.0_f32, col.gamma_multiply(0.8)),
                                    );
                                }
                                let font = egui::TextStyle::Body.resolve(ui.style());
                                let slot = rack
                                    .as_ref()
                                    .and_then(|m| patiocnc_core::toolnum::slot_of(m, &t.id))
                                    .map(|s| format!("T{}  ", s.number))
                                    .unwrap_or_default();
                                let dia =
                                    format!("{slot}Ø{}", toollib::fmt_dia(t.dia, &t.sys, false));
                                let gd = ui.painter().layout_no_wrap(
                                    dia,
                                    font.clone(),
                                    col.gamma_multiply(0.7),
                                );
                                // the name is cut with an ellipsis where it would run into the diameter (the tooltip has the full name)
                                let room = rect.max.x - gd.size().x - 30.0 - (rect.min.x + 36.0);
                                let full = t.name.replace('″', "\"");
                                let mut chars: Vec<char> = full.chars().collect();
                                let mut gn =
                                    ui.painter().layout_no_wrap(full.clone(), font.clone(), col);
                                while gn.size().x > room && chars.len() > 1 {
                                    chars.pop();
                                    while chars.last() == Some(&' ') {
                                        chars.pop();
                                    }
                                    gn = ui.painter().layout_no_wrap(
                                        format!("{}\u{2026}", chars.iter().collect::<String>()),
                                        font.clone(),
                                        col,
                                    );
                                }
                                let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
                                    rect.min,
                                    egui::pos2(rect.max.x - gd.size().x - 30.0, rect.max.y),
                                ));
                                clip.galley(
                                    egui::pos2(
                                        rect.min.x + 36.0,
                                        rect.center().y - gn.size().y / 2.0,
                                    ),
                                    gn,
                                    col,
                                );
                                ui.painter().galley(
                                    egui::pos2(
                                        rect.max.x - gd.size().x - 8.0,
                                        rect.center().y - gd.size().y / 2.0,
                                    ),
                                    gd,
                                    col,
                                );
                                let resp = resp.tip(format!(
                                    "{}\n{} \u{b7} \u{00d8}{}",
                                    t.name,
                                    shape_label(&t.shape),
                                    toollib::fmt_dia(t.dia, &t.sys, false)
                                ));
                                if resp.clicked() {
                                    pick = Some(t.id.clone());
                                }
                            }
                        });
                        if tr.header_response.clicked() && !searching {
                            toggles.push((tkey, !type_open));
                        }
                    }
                });
                if ur.header_response.clicked() && !searching {
                    toggles.push((ukey, !unit_open));
                }
                ui.add_space(6.0);
            }
            if searching && shown == 0 {
                ui.add_space(6.0);
                ui.weak(tr("No tool in this library matches."));
            }
        });
    let _ = dark;
    for (k, v) in toggles {
        app.ui.prefs.tool_groups.insert(k, v);
    }
    ui.add_space(4.0);
    tool_buttons(ui, app);
    if let Some(id) = pick {
        app.libs.tool_sel = id;
        app.libs.confirm_tool_del = false;
        app.libs.tool_msg.clear();
    }
}

fn tool_buttons(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        if app.libs.confirm_tool_del {
            ui.colored_label(
                crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode),
                tr("Delete this tool?"),
            );
            if ui.button(tr("Delete")).clicked() {
                if app.libs.tool_libs.current().tools.len() < 2 {
                    app.libs.tool_msg = tr("Keep at least one tool in the library.").into();
                } else {
                    let id = app.libs.tool_sel.clone();
                    app.libs
                        .tool_libs
                        .current_mut()
                        .tools
                        .retain(|t| t.id != id);
                    let tools = app.libs.tool_libs.current().tools.clone();
                    // operations that used the deleted cutter move to the first one: an undoable edit
                    let r = patiocnc_core::commands::project::reassign_missing_tools(
                        &mut app.doc,
                        &tools,
                    );
                    let n = app.command(r).unwrap_or(0);
                    app.libs.tool_sel = tools[0].id.clone();
                    app.tools_edited();
                    if n > 0 {
                        app.libs.tool_msg = patiocnc_core::i18n::tr_nf(
                            n as u64,
                            "{n} operation now uses \"{name}\".",
                            "{n} operations now use \"{name}\".",
                            &[("name", &tools[0].name)],
                        );
                    }
                }
                app.libs.confirm_tool_del = false;
                return;
            }
            if ui.button(tr("Cancel")).clicked() {
                app.libs.confirm_tool_del = false;
            }
        } else {
            if icon_button(ui, Icon::Add, false, true, tr("New tool")).clicked() {
                let sel = app
                    .libs
                    .tool_libs
                    .current()
                    .tools
                    .iter()
                    .find(|t| t.id == app.libs.tool_sel)
                    .cloned();
                let sys = if app.ui.disp_in { "in" } else { "mm" };
                let mut t = toollib::new_tool_from(sel.as_ref(), false, sys);
                t.sys = sys.into();
                app.libs.tool_sel = t.id.clone();
                app.libs.tool_libs.current_mut().tools.push(t);
                app.tools_edited();
                app.libs.tool_msg.clear();
            }
            if icon_button(ui, Icon::Copy, false, true, tr("Duplicate tool")).clicked() {
                let sel = app
                    .libs
                    .tool_libs
                    .current()
                    .tools
                    .iter()
                    .find(|t| t.id == app.libs.tool_sel)
                    .cloned();
                let sys = if app.ui.disp_in { "in" } else { "mm" };
                let t = toollib::new_tool_from(sel.as_ref(), true, sys);
                app.libs.tool_sel = t.id.clone();
                app.libs.tool_libs.current_mut().tools.push(t);
                app.tools_edited();
                app.libs.tool_msg.clear();
            }
            if icon_button(ui, Icon::Trash, false, true, tr("Delete tool")).clicked() {
                if app.libs.tool_libs.current().tools.len() < 2 {
                    app.libs.tool_msg = tr("Keep at least one tool in the library.").into();
                } else {
                    app.libs.confirm_tool_del = true;
                }
            }
        }
    });
}

fn units_row(
    ui: &mut Ui,
    disp_in: &mut bool,
    tool_speed_mm: &mut usize,
    tool_speed_in: &mut usize,
) {
    let slot = if *disp_in {
        tool_speed_in
    } else {
        tool_speed_mm
    };
    let sname = SPEED_UNITS[(*slot).min(SPEED_UNITS.len() - 1)].0;
    ui.horizontal(|ui| {
        ui.set_max_width((ui.available_width() - 1.0).max(100.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("tspd")
                .width(
                    crate::widgets::combo_fit(
                        ui,
                        &patiocnc_core::toollib::SPEED_UNITS
                            .iter()
                            .map(|(n, _)| *n)
                            .collect::<Vec<_>>(),
                    )
                    .max(90.0),
                )
                .selected_text(sname)
                .show_ui(ui, |ui| {
                    for (i, (n, _)) in SPEED_UNITS.iter().enumerate() {
                        ui.selectable_value(slot, i, *n);
                    }
                });
            ui.label(tr("Speeds in"));
            ui.add_space(8.0);
            let (c, _) = crate::zoomcard::seg2(ui, ["mm", "in"], ["", ""], *disp_in as usize);
            if let Some(i) = c {
                *disp_in = i == 1;
            }
            ui.label(tr("Show lengths in"));
        });
    });
}

fn lib_row(ui: &mut Ui, libs: &mut crate::app::Libraries) -> Option<LibAct> {
    // The row is laid out 8 px wider than the window content so the glyph of the last icon (which has
    // padding inside its button) lines up with the field edges; the parent only reserves its real width.
    let avail = ui.available_width();
    let h = 36.0;
    let r = egui::Rect::from_min_size(
        ui.available_rect_before_wrap().min,
        egui::vec2(avail + 8.0, h),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(r)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(r.expand(1.0));
    let act = lib_row_inner(&mut child, libs);
    ui.allocate_space(egui::vec2(avail, h));
    act
}

fn lib_row_inner(ui: &mut Ui, libs: &mut crate::app::Libraries) -> Option<LibAct> {
    let mut act: Option<LibAct> = None;
    ui.horizontal(|ui| {
        ui.label(tr("Library"));
        let cur = libs.tool_libs.current().clone();
        // a long library name is shortened, so the box keeps its width
        let shown = crate::widgets::combo_elide(
            ui,
            &patiocnc_core::i18n::tr_nf(
                cur.tools.len() as u64,
                "{name} ({n} tool)",
                "{name} ({n} tools)",
                &[("name", &cur.name)],
            ),
            212.0,
        );
        egui::ComboBox::from_id_salt("libsel")
            .width(212.0)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for l in &libs.tool_libs.libs {
                    let txt = patiocnc_core::i18n::tr_nf(
                        l.tools.len() as u64,
                        "{name} ({n} tool)",
                        "{name} ({n} tools)",
                        &[("name", &l.name)],
                    );
                    if ui.selectable_label(l.id == cur.id, txt).clicked() && l.id != cur.id {
                        act = Some(LibAct::Switch(l.id.clone()));
                    }
                }
                ui.separator();
                if ui
                    .selectable_label(false, tr("Add a ready-made library\u{2026}"))
                    .clicked()
                {
                    act = Some(LibAct::ReadyOpen);
                }
            });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(
                ui,
                Icon::Import,
                false,
                true,
                tr("Import library from a file"),
            )
            .clicked()
            {
                act = Some(LibAct::Import);
            }
            if icon_button(
                ui,
                Icon::Export,
                false,
                true,
                tr("Export library to a file"),
            )
            .clicked()
            {
                act = Some(LibAct::Export);
            }
            ui.add_space(6.0);
            if libs.confirm_lib_del {
                if ui.button(tr("Cancel")).clicked() {
                    libs.confirm_lib_del = false;
                }
                if ui.button(tr("Delete")).clicked() {
                    act = Some(LibAct::Delete);
                }
                ui.colored_label(
                    crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode),
                    tr("Delete library?"),
                );
            } else if icon_button(ui, Icon::Trash, false, true, tr("Delete library")).clicked() {
                if libs.tool_libs.libs.len() < 2 {
                    libs.tool_msg = tr("Keep at least one library.").into();
                } else {
                    libs.confirm_lib_del = true;
                }
            }
            if icon_button(
                ui,
                Icon::Copy,
                false,
                true,
                tr("Duplicate library (edit the copy)"),
            )
            .clicked()
            {
                act = Some(LibAct::Duplicate);
            }
            if icon_button(
                ui,
                Icon::Add,
                false,
                true,
                tr("New library with the common hobby tools"),
            )
            .clicked()
            {
                act = Some(LibAct::New);
            }
            ui.add_space(6.0);
            let r = crate::theme::components::field(
                ui,
                egui::TextEdit::singleline(&mut libs.lib_name_buf)
                    .desired_width(180.0)
                    .hint_text(tr("Library name")),
            );
            if !r.has_focus() {
                libs.lib_name_buf = cur.name.clone();
            }
            if r.lost_focus() && libs.lib_name_buf.trim() != cur.name {
                act = Some(LibAct::Rename(libs.lib_name_buf.clone()));
            }
        });
    });
    act
}

fn tool_form(ui: &mut Ui, app: &mut App) {
    let uname = if app.ui.disp_in { "in" } else { "mm" };
    let k = unit_k(app);
    let (sname, fspd) = app.tool_speed();
    let Some(idx) = app
        .libs
        .tool_libs
        .current()
        .tools
        .iter()
        .position(|t| t.id == app.libs.tool_sel)
    else {
        return;
    };
    let mut t = app.libs.tool_libs.current().tools[idx].clone();
    let mut changed = false;

    // display units
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            let aw = ui.available_width() - 10.0;
            let lw = crate::panels::tw(ui, tr("Stepover")).max(crate::panels::tw(ui, tr("Diameter"))).max(crate::panels::tw(ui, tr("Max pass"))).max(crate::panels::tw(ui, tr("Tip radius"))).max(crate::panels::tw(ui, tr("Arc radius"))).max(crate::panels::tw(ui, tr("Line width"))).max(crate::panels::tw(ui, tr("Draw speed"))) + 2.0;
            // a pen has a line width and two speeds: no spindle, flutes, stepover or depth per pass
            let pen = t.shape == "pen";
            // wide enough for the longest shape name, or the dropdown pushes the form (and the window) wider every frame
            let fw = SHAPES.iter().map(|(_, l)| crate::panels::tw(ui, tr(l)) + 34.0).fold(120.0_f32, f32::max).max(crate::widgets::combo_fit(ui, &SHAPES.iter().map(|(_, l)| tr(l)).collect::<Vec<_>>()) + 4.0);
            // every number of the form is as wide as the widest of them needs (each as it is drawn below), its unit beside it
            let need = |lo: f64, hi: f64, dec: usize, v: f64| crate::fields::number::need_plain(ui, lo, hi, dec, v);
            let fpt = [t.dia, t.pd].map(|v| need(0.01 / k, 1000.0 / k, 4, v / k)).into_iter()
                .chain([t.flute, t.shank, t.stick].map(|v| need(0.0, 1000.0 / k, 3, v / k)))
                .chain([t.feed, t.plunge].map(|v| need(0.001, 100000.0, 3, v / fspd)))
                .chain([need(0.0, 100000.0, 0, t.rpm), need(0.0, 50.0 / k, 3, t.tip / k), need(0.1 / k, 100.0 / k, 3, t.arc / k), need(10.0, 150.0, 3, t.angle)])
                .fold(60.0_f32, f32::max);
            let unit_w = [uname, "rpm", sname, "%"].iter().map(|u| crate::panels::tw(ui, u)).fold(0.0_f32, f32::max);
            let fw = fw.max(fpt + 8.0 + unit_w);
            // (a field's own width is given at the default font size)
            let fu = fpt / crate::theme::text_scale(ui.ctx());
            let sp = 8.0_f32; // label-to-field gap
            let gap = (aw - 2.0 * (lw + fw) - 4.0 * sp).max(8.0); // space between the two column pairs
            // One pair per row where the window with two side by side would not fit the screen (large text in a small window); the
            // tool list and the window's margins take the rest of its width.
            const BESIDE_THE_FORM: f32 = 370.0;
            let screen = crate::csd::dialog_bounds(ui.ctx()).width();
            let per_row = if BESIDE_THE_FORM + 2.0 * (lw + fw) + 4.0 * sp + 8.0 > screen { 1 } else { 2 };
            egui::Grid::new("tool_form_top").num_columns(2).spacing([sp, 8.0]).show(ui, |ui| {
                rlabel(ui, lw, tr("Name"));
                changed |= crate::theme::components::field(ui, egui::TextEdit::singleline(&mut t.name).desired_width(aw - lw - sp).char_limit(60)).changed(); ui.end_row();
            });
            ui.add_space(2.0);
            // two columns of label + field pairs
            egui::Grid::new("tool_form").num_columns(5).spacing([sp, 8.0]).show(ui, |ui| {
                // shape block: picture in the right-hand columns of the first row, painted over the rows below
                macro_rules! side { ($first:expr) => {{
                    ui.allocate_exact_size(egui::vec2(gap, 1.0), Sense::hover());
                    if $first {
                        let (cell, _) = ui.allocate_exact_size(egui::vec2(10.0, 22.0), Sense::hover());
                        let rect = egui::Rect::from_min_size(egui::pos2(cell.min.x + if per_row == 2 { (lw + sp + fw) / 2.0 - 30.0 } else { 0.0 }, cell.min.y - 2.0), egui::vec2(60.0, if has_angle(&t.shape) { 128.0 } else if t.shape == "arc" { 98.0 } else { 62.0 }));
                        paint_cutter(ui.painter(), rect, &t.shape, t.angle, if t.shape == "pen" { t.dia } else { t.tip / (t.dia / 2.0).max(1e-6) }, (t.arc / (t.dia / 2.0).max(1e-6), t.concave), ui.visuals().text_color());
                    } else { ui.label(""); }
                    ui.label("");
                    ui.end_row();
                }}; }
                rlabel(ui, lw, tr("Shape"));
                egui::ComboBox::from_id_salt("tshape").width(fw - 4.0).selected_text(shape_label(&t.shape)).show_ui(ui, |ui| {
                    for (key, lab) in SHAPES { if ui.selectable_label(t.shape == key, tr(lab)).clicked() {
                        t.shape = key.into();
                        // a tapered ball nose has a rounded tip by definition
                        if key == "taper" && t.tip <= 0.0 { t.tip = 0.5; }
                        // an arc profile bit starts as a plain round-over (arc = half the diameter)
                        if key == "arc" && t.arc <= 0.0 { t.arc = t.dia / 2.0; }
                        changed = true;
                    } }
                });
                side!(true);
                if t.shape == "arc" {
                    rlabel(ui, lw, tr("Arc radius"));
                    let mut r = t.arc / k;
                    if ui.horizontal(|ui| { let c = crate::widgets::num(ui, [fu, 22.0], &mut r, if t.concave { t.dia / 2.0 / k } else { 0.1 / k }, 100.0 / k, 0.1 / k, 3, "").tip(tr("The radius of the bit's rounded edge")).changed(); ui.weak(uname); c }).inner { t.arc = (r * k).max(if t.concave { t.dia / 2.0 } else { 0.1 }); changed = true; }
                    side!(false);
                    rlabel(ui, lw, tr("Edge"));
                    let (c, _) = crate::zoomcard::seg2(ui, [tr("Convex"), tr("Concave")], ["", ""], t.concave as usize);
                    if let Some(i) = c { t.concave = i == 1; changed = true; }
                    side!(false);
                }
                if has_angle(&t.shape) {
                    rlabel(ui, lw, tr("Angle"));
                    changed |= ui.horizontal(|ui| { let c = crate::widgets::num_kind(ui, [fu, 22.0], &mut t.angle, 10.0, 150.0, 0.5, 3, "", crate::widgets::NumberKind::Angle).tip(tr("The included angle of the tip: 90° cuts a groove as wide as twice its depth")).changed(); ui.weak("°"); c }).inner;
                    side!(false);
                    rlabel(ui, lw, tr("Tip radius"));
                    let mut r = t.tip / k;
                    if ui.horizontal(|ui| { let c = crate::widgets::num(ui, [fu, 22.0], &mut r, 0.0, 50.0 / k, 0.05 / k, 3, "").tip(tr("The radius of the rounded tip; 0 for a sharp point")).changed(); ui.weak(uname); c }).inner { t.tip = (r * k).max(0.0); changed = true; }
                    side!(false);
                }
                if pen {
                    // the picture takes the two right-hand cells of this row and the one above: keep them free of fields
                    rlabel(ui, lw, tr("Ink colour"));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let mut rgb = t.ink_rgb().unwrap_or(DEFAULT_INK);
                        if crate::colorpick::button(ui, "ink", &mut rgb, tr("The colour of the ink: shown in the 3D preview and next to the pen in the lists. It does not change the G-code")).changed() { t.color = Some(patiocnc_core::model::hex_rgb(rgb)); changed = true; }
                        if t.color.is_some() && crate::panels::reset_button(ui, tr("Back to the usual dark ink")) { t.color = None; changed = true; }
                    });
                    side!(false);
                } else {
                    rlabel(ui, lw, tr("Flutes"));
                    let mut fl = t.flutes as f64;
                    if crate::widgets::num(ui, [fu, 22.0], &mut fl, 1.0, 12.0, 0.1, 0, "").tip(tr("The number of cutting edges: with the feed and spindle speed it gives the chip load")).changed() { t.flutes = fl.round() as u32; changed = true; }
                    side!(false);
                }
                let holder_on = app.doc.data().machine.as_ref().is_some_and(|m| m.holder_on);
                let mut n = 0;
                let uw = fw - fpt - 8.0;
                macro_rules! cell { ($label:expr, $unit:expr, $ui:ident, $body:block) => {{
                    rlabel($ui, lw, $label);
                    $ui.horizontal(|$ui| {
                        $ui.spacing_mut().item_spacing.x = 8.0;
                        $body;
                        let (r, _) = $ui.allocate_exact_size(egui::vec2(uw, 22.0), Sense::hover());
                        $ui.painter().text(egui::pos2(r.min.x, r.center().y), egui::Align2::LEFT_CENTER, $unit, egui::TextStyle::Body.resolve($ui.style()), $ui.visuals().weak_text_color());
                    });
                    n += 1; if n % per_row == 0 { $ui.end_row(); } else { $ui.allocate_exact_size(egui::vec2(gap, 1.0), Sense::hover()); }
                }}; }
                cell!(if pen { tr("Line width") } else { tr("Diameter") }, uname, ui, {
                    let mut d = t.dia / k;
                    if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.01 / k, 1000.0 / k, 0.05 / k, 4, "").tip(if pen { tr("How wide the pen's line is") } else { tr("The cutting diameter of the bit") }).changed() { t.dia = d * k; t.sys = if app.ui.disp_in { "in" } else { "mm" }.into(); changed = true; }
                });
                if !pen { cell!(tr("Spindle"), "rpm", ui, { changed |= crate::widgets::num_kind(ui, [fu, 22.0], &mut t.rpm, 0.0, 100000.0, 50.0, 0, "", crate::widgets::NumberKind::Rpm).tip(tr("How fast the spindle turns while this tool cuts")).changed(); }); }
                cell!(if pen { tr("Draw speed") } else { tr("Feed") }, sname, ui, {
                    let mut f = t.feed / fspd;
                    if crate::widgets::num_kind(ui, [fu, 22.0], &mut f, 0.001, 100000.0, 1.0 / fspd.max(1.0), 3, "", crate::widgets::NumberKind::Feed(fspd)).tip(if pen { tr("How fast the pen moves over the paper") } else { tr("How fast the tool moves sideways through the material") }).changed() { t.feed = f * fspd; changed = true; }
                });
                cell!(if pen { tr("Pen down") } else { tr("Plunge") }, sname, ui, {
                    let mut f = t.plunge / fspd;
                    if crate::widgets::num_kind(ui, [fu, 22.0], &mut f, 0.001, 100000.0, 1.0 / fspd.max(1.0), 3, "", crate::widgets::NumberKind::Feed(fspd)).tip(if pen { tr("How fast the pen lowers onto the paper") } else { tr("How fast the tool goes down into the material") }).changed() { t.plunge = f * fspd; changed = true; }
                });
                if !pen { cell!(tr("Stepover"), "%", ui, { changed |= crate::widgets::num(ui, [fu, 22.0], &mut t.so, 1.0, 100.0, 0.5, 1, "").tip(tr("How far apart the passes of a pocket are, as a share of the diameter")).changed(); }); }
                if !pen { cell!(tr("Max pass"), uname, ui, {
                    let mut d = t.pd / k;
                    if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.01 / k, 1000.0 / k, 0.05 / k, 4, "").tip(tr("The deepest cut this tool takes in one pass; an operation can ask for less")).changed() { t.pd = d * k; changed = true; }
                }); }
                if !pen {
                cell!(tr("Cut length"), uname, ui, {
                    let mut d = t.flute / k;
                    if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.0, 1000.0 / k, 0.5 / k, 3, "").tip(tr("How deep the flutes reach: a deeper cut is flagged. 0 = unknown")).changed() { t.flute = (d * k).max(0.0); changed = true; }
                });
                cell!(tr("Shank dia."), uname, ui, {
                    let mut d = t.shank / k;
                    if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.0, 1000.0 / k, 0.05 / k, 3, "").tip(tr("The diameter of the shank above the flutes, checked against narrow cuts. 0 = unknown")).changed() { t.shank = (d * k).max(0.0); changed = true; }
                });
                }
                if holder_on && !pen {
                    cell!(tr("Stick-out"), uname, ui, {
                        let mut d = t.stick / k;
                        if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.0, 1000.0 / k, 0.5 / k, 3, "").tip(tr("How far the tip sticks out below the holder. With the holder diameter in the machine settings, the holder is checked against the clamps.")).changed() { t.stick = (d * k).max(0.0); changed = true; }
                    });
                }
                if n % per_row != 0 { ui.end_row(); }
            });
            if pen {
                ui.add(egui::Label::new(egui::RichText::new(tr("A pen has no spindle. Line width is how wide its line is; draw speed is how fast it moves on the paper and pen down is how fast it lowers.")).weak()).wrap());
            } else {
            ui.add(egui::Label::new(egui::RichText::new(tr_f("Cut length is how deep the flutes reach and shank dia. the bit above them{stickout}; 0 means unknown and switches those checks off for this tool.", &[("stickout", &if app.doc.data().machine.as_ref().is_some_and(|m| m.holder_on) { tr(", stick-out how far the tip stands below the holder") } else { "" })])).small().weak()).wrap());
            if let Some(m) = &app.doc.data().machine {
                let warn = m.hold_text(&t);
                if !warn.is_empty() {
                    let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
                    ui.add_space(4.0);
                    crate::checkui::warn_line(ui, col, &tr_f("\"{machine}\" holds this tool to {warn}.", &[("machine", &m.name), ("warn", &warn)]))
                        .tip(tr("The G-code uses the machine's limits, not the tool's values. Change them in File → Machines."));
                }
            }
            ui.add_space(8.0);
            // what these numbers mean for the cut
            egui::Grid::new("tool_form_est").num_columns(2).spacing([sp, 4.0]).show(ui, |ui| {
                use patiocnc_core::toollib::{chip_load, chip_load_range, load_level, removal_rate, Load};
                let (unit_len, per) = if app.ui.disp_in { ("in", 25.4) } else { ("mm", 1.0) };
                rlabel(ui, lw, tr("Chip load"));
                match chip_load(&t) {
                    Some(c) => {
                        let (lo, hi) = chip_load_range(&t);
                        let dark = ui.visuals().dark_mode;
                        let (txt, col) = match load_level(&t) {
                            Some(Load::Light) => (tr("light: the cutter may rub and heat up"), crate::msg::colour(crate::app::Level::Warning, dark)),
                            Some(Load::Heavy) => (tr("heavy: risk of a rough cut or a broken bit"), crate::msg::colour(crate::app::Level::Error, dark)),
                            _ => (tr("in the usual range"), crate::theme::status(dark).success),
                        };
                        // the help sits on both texts: a row that holds them would not get the pointer, the texts do
                        let help = tr_f("Feed / (spindle speed x flutes). A usual range for wood and plastics at this size is {lo} to {hi} {unit}/tooth; adjust it for your material and machine.", &[("lo", &format!("{:.4}", lo / per)), ("hi", &format!("{:.4}", hi / per)), ("unit", &unit_len)]);
                        ui.horizontal(|ui| {
                            ui.label(tr_f("{v} {unit}/tooth", &[("v", &format!("{:.4}", c / per)), ("unit", &unit_len)])).tip(help.clone());
                            ui.label(egui::RichText::new(txt).color(col)).tip(help);
                        });
                    }
                    None => { ui.weak(tr("set the spindle speed to see it")); }
                }
                ui.end_row();
                rlabel(ui, lw, tr("Removal"));
                let r = removal_rate(&t);
                let txt = if app.ui.disp_in { format!("{:.2} in³/min", r / 16387.064) } else { format!("{:.1} cm³/min", r / 1000.0) };
                ui.weak(txt).tip(tr("Material removed per minute by a cut as wide as the stepover and as deep as the maximum pass"));
                ui.end_row();
            });
            }
            ui.add_space(8.0);
            // the tool's slot in the tool rack of the project's machine: shown here, set on the machine's Tool rack tab
            if let Some(m) = rack_machine(app) {
                let mut jump = false;
                egui::Grid::new("tool_form_slot").num_columns(2).spacing([sp, 8.0]).show(ui, |ui| {
                    rlabel(ui, lw, tr("Rack slot"));
                    ui.horizontal(|ui| {
                        let text = match patiocnc_core::toolnum::slot_of(&m, &t.id) {
                            Some(s) => tr_f("T{n}, H{h} on \"{machine}\"", &[("n", &s.number), ("h", &s.length_offset.unwrap_or(s.number)), ("machine", &m.name)]),
                            None => tr_f("not in the tool rack of \"{machine}\"", &[("machine", &m.name)]),
                        };
                        let room = (ui.available_width() - 110.0).max(60.0);
                        let tip = tr("The slot this tool sits in on the project's machine (T#) and its length offset (H#). Set it on the machine's Tool rack tab.");
                        let r = ui.add(egui::Label::new(crate::widgets::elide_text(ui, &text, room)).sense(egui::Sense::hover())).tip(tip);
                        let _ = r;
                        if ui.button(tr("Tool rack…")).on_hover_text(tr("Open the machine's Tool rack tab")).clicked() { jump = true; }
                    });
                    ui.end_row();
                });
                if jump { app.libs.mach_sel = m.id.clone(); app.libs.mach_tab = crate::machmgr::MachTab::Rack; app.ui.win.machines = true; }
                ui.add_space(8.0);
            }
            egui::Grid::new("tool_form_notes").num_columns(2).spacing([sp, 8.0]).show(ui, |ui| {
                rlabel(ui, lw, tr("Notes"));
                changed |= crate::theme::components::field(ui, egui::TextEdit::multiline(&mut t.notes).desired_rows(3).desired_width(aw - lw - sp)).changed(); ui.end_row();
            });
        });
    });

    if changed {
        app.libs.tool_libs.current_mut().tools[idx] = t;
        app.tools_edited();
        app.libs.tool_msg.clear();
    }
    ui.add_space((ui.available_height() - 56.0).max(0.0));
    // its own line, so it never runs into the unit selectors however narrow the window is
    let used = app
        .doc
        .data()
        .ops
        .iter()
        .filter(|o| o.p.tool == app.libs.tool_sel)
        .count();
    ui.weak(if used > 0 {
        tr_n(
            used as u64,
            "Used by {n} operation in this project.",
            "Used by {n} operations in this project.",
        )
    } else {
        " ".to_string()
    });
    units_row(
        ui,
        &mut app.ui.disp_in,
        &mut app.ui.tool_speed_mm,
        &mut app.ui.tool_speed_in,
    );
}

/// The machine whose tool rack the tool manager shows: the project's machine, as the list has it.
fn rack_machine(app: &App) -> Option<patiocnc_core::model::Machine> {
    let id = app.doc.data().machine.as_ref().map(|m| m.id.clone())?;
    app.libs.machines.get(&id).cloned()
}

/// Label right-aligned in a column of width `w`, so it sits next to its field.
pub fn rlabel(ui: &mut Ui, w: f32, text: impl Into<String>) -> egui::Response {
    crate::widgets::label_cell(ui, w, text)
}

#[cfg(test)]
mod config_dir_tests {
    /// A folder left behind by an earlier test process that had the same process id (ids come back) is not this test's: its
    /// saved settings must not reach the new run.
    #[test]
    fn a_folder_left_by_an_earlier_process_with_the_same_id_is_not_reused() {
        let name = "config_dir_tests_left_behind";
        let old = std::env::temp_dir()
            .join(format!("patiocnc-gui-test-{}", std::process::id()))
            .join(name);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), "{\"op_advanced\": true}").unwrap();
        let mine = std::thread::Builder::new()
            .name(name.into())
            .spawn(super::config_dir)
            .unwrap()
            .join()
            .unwrap()
            .expect("a folder");
        let _ = std::fs::remove_dir_all(&old);
        assert_ne!(mine, old);
        assert!(!mine.join("settings.json").exists(), "{mine:?}");
    }

    /// Two tests running side by side in one process (as `cargo test` runs them) never share a config folder, and one test
    /// keeps its folder: a folder per process let one test's saved machines and settings leak into another's `App::new`.
    #[test]
    fn each_test_thread_has_its_own_config_folder() {
        let here = super::config_dir().expect("a folder");
        assert_eq!(
            super::config_dir(),
            Some(here.clone()),
            "stable within a test"
        );
        let other = std::thread::Builder::new()
            .name("some::other::test".into())
            .spawn(super::config_dir)
            .unwrap()
            .join()
            .unwrap()
            .expect("a folder");
        assert_ne!(here, other);
        assert_eq!(
            here.parent(),
            other.parent(),
            "both under this process's folder"
        );
        assert!(other.ends_with("some__other__test"));
    }
}
