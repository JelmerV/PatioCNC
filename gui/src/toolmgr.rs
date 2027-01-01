//! Tool manager: tool libraries (several named sets), tool list and tool editor, like the
//! browser app's "Tool library" dialog. Libraries live in the user's config directory.
//!
//! By part: `config` (the config folder and the libraries file), `library` (the library row and what it does), `list` (the tool list
//! and its buttons) and `form` (the tool editor), and `wanted` (a tool added for
//! the list that opened the library). Here: the window that holds them.
use crate::app::App;
use crate::csd::ShowFollowing;
use eframe::egui::{self, Align, Layout, Sense, Ui};
use patiocnc_core::i18n::tr;

mod config;
mod form;
mod library;
mod list;
mod wanted;

pub use config::{
    config_dir, import_legacy_config, legacy_import_message, libs_path, load_tool_libs,
};
use form::tool_form;
use library::{lib_row, ready_window, LibAct};
use list::tool_list;
pub use wanted::Wanted;

/// The ink shown for a pen with no colour of its own.
pub const DEFAULT_INK: [u8; 3] = [24, 28, 48];

pub fn tool_manager(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.tools {
        return;
    }
    let mut open = true;
    let mut close = false;
    let bounds = crate::csd::dialog_bounds(ctx);
    // the frame's margins and border, and a point to spare on both sides
    let width = (bounds.width() - 34.0).min(925.0);
    crate::csd::tall_dialog(
        ctx,
        "Tool library",
        egui::Window::new("Tool library")
            .frame(crate::csd::dialog_frame(ctx))
            .constrain_to(bounds)
            .title_bar(false)
            .collapsible(false)
            .movable(false)
            .resizable(true)
            .default_size([width, 650.0])
            .min_width(width)
            .max_width(width)
            .min_height(340.0),
        width,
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
        app.choose_added_tool();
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
        let w = ui.available_width().max(300.0);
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

/// The machine whose tool rack the tool manager shows: the project's machine, as the list has it.
fn rack_machine(app: &App) -> Option<patiocnc_core::model::Machine> {
    let id = app.doc.data().machine.as_ref().map(|m| m.id.clone())?;
    app.libs.machines.get(&id).cloned()
}

/// Label right-aligned in a column of width `w`, so it sits next to its field.
pub fn rlabel(ui: &mut Ui, w: f32, text: impl Into<String>) -> egui::Response {
    crate::widgets::label_cell(ui, w, text)
}
