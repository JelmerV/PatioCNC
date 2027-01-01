//! The tool libraries: the row that picks, adds and removes them, what it does to the project, and the ready-made ones.
use super::libs_path;
use crate::app::{file_work::Access, App};
use crate::icons::{icon_button, Icon};
use eframe::egui::{self, Align, Layout, Ui};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::toollib;

pub(super) enum LibAct {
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
        if let Err(e) = self.try_save_tool_libs() {
            self.libs.tool_msg = e;
        }
    }

    pub(crate) fn try_save_tool_libs(&mut self) -> Result<(), String> {
        self.libs.libs_dirty = false;
        let p = libs_path().ok_or_else(|| tr("Settings and libraries").to_string())?;
        let mut copy = self.libs.tool_libs_to_save();
        copy.repair();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = patiocnc_core::persist::write_if_changed(&p, copy.to_json().as_bytes()) {
            return Err(tr_f("Could not save the tool libraries: {e}", &[("e", &e)]));
        }
        Ok(())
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
    pub(super) fn tools_edited(&mut self) {
        let tools = self.libs.tool_libs.current().tools.clone();
        self.doc.sync_tools(tools, false);
        self.tp.state.gen_pending = true;
        self.libs.libs_dirty = true;
    }

    pub(super) fn lib_action(&mut self, act: LibAct) {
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
        let text = self.libs.tool_libs.export_current();
        let name = self.libs.tool_libs.current().name.clone();
        self.file_work(&p.clone(), Access::Write, move || {
            let r = patiocnc_core::persist::write_atomic(&p, text.as_bytes());
            Box::new(move |a: &mut App| {
                a.libs.tool_msg = match r {
                    Ok(()) => tr_f("Exported \"{name}\".", &[("name", &name)]),
                    Err(e) => {
                        a.ui.file_work.stay_open();
                        tr_f("Could not export: {e}", &[("e", &e)])
                    }
                };
            })
        });
    }

    pub fn finish_lib_import(&mut self, p: std::path::PathBuf) {
        self.file_work(&p.clone(), Access::Read, move || {
            let read = std::fs::read_to_string(&p).map_err(|e| e.to_string());
            Box::new(
                move |a: &mut App| match read.and_then(|s| a.libs.tool_libs.import(&s)) {
                    Ok((name, n)) => a.after_lib_switch(Some(patiocnc_core::i18n::tr_nf(
                        n as u64,
                        "Imported \"{name}\" ({n} tool).",
                        "Imported \"{name}\" ({n} tools).",
                        &[("name", &name)],
                    ))),
                    Err(e) => a.libs.tool_msg = e,
                },
            )
        });
    }

    pub(crate) fn after_lib_switch(&mut self, msg: Option<String>) {
        // it was about the library before
        self.libs.tool_question = None;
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
pub(super) fn ready_window(ctx: &egui::Context, libs: &mut crate::app::Libraries) -> Option<usize> {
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

pub(super) fn lib_row(ui: &mut Ui, libs: &mut crate::app::Libraries) -> Option<LibAct> {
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
        // in a narrow window the list and the name give up what the buttons need
        let short = (720.0 - ui.available_width()).clamp(0.0, 120.0) / 2.0;
        let list_w = 212.0 - short;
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
            list_w,
        );
        egui::ComboBox::from_id_salt("libsel")
            .width(list_w)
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
                    .desired_width(180.0 - short)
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
