//! The "Test post" window of the machine manager: the fixed test program (`post::test_program`: two tools, every kind of
//! event, an arc, a stop) as the machine's post writes it, beside the post's own file, both read-only with line numbers, and above them
//! what the check found: the capabilities, the settings with the machine's values, the post's notes and its errors. It is the report of
//! `post::check::check_machine`, the function `patio-gcode --check-post <folder>` prints, so the two always agree.
use crate::app::Libraries;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::post::check::{check_machine, post_source};

/// Lines with their numbers, read-only, in the monospace font; a long line wraps under itself (the number stays on its first row).
fn code_view(ui: &mut Ui, id: &str, lines: &[String], h: f32) {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let (col, weak) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
    let digits = lines.len().max(1).to_string().len();
    let gutter = ui.fonts_mut(|f| {
        f.layout_no_wrap("0".repeat(digits), font.clone(), weak)
            .size()
            .x
    }) + 10.0;
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(h)
        .min_scrolled_height(h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let w = ui.available_width();
            for (i, l) in lines.iter().enumerate() {
                let g = ui.painter().layout(
                    if l.is_empty() { " ".into() } else { l.clone() },
                    font.clone(),
                    col,
                    (w - gutter - 4.0).max(40.0),
                );
                let (r, _) =
                    ui.allocate_exact_size(egui::vec2(w, g.size().y), egui::Sense::hover());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let n = ui
                    .painter()
                    .layout_no_wrap(format!("{}", i + 1), font.clone(), weak);
                ui.painter().galley(
                    egui::pos2(r.min.x + gutter - 10.0 - n.size().x, r.min.y),
                    n,
                    weak,
                );
                ui.painter()
                    .galley(egui::pos2(r.min.x + gutter, r.min.y), g, col);
            }
        });
}

pub fn window(ctx: &egui::Context, libs: &Libraries, open: &mut bool) {
    if !*open {
        return;
    }
    let Some(m) = libs.machines.get(&libs.mach_sel).cloned() else {
        *open = false;
        return;
    };
    let imperial = m.inches == Some(true);
    let units = if imperial {
        patiocnc_core::Units::Imperial
    } else {
        patiocnc_core::Units::Metric
    };
    // the folder as patio-gcode --check-post would be given it
    let label = libs
        .mach_store
        .folder_of(&m.id)
        .map(|d| d.display().to_string())
        .or_else(|| m.post_package.as_ref().map(|p| p.folder.clone()))
        .unwrap_or_else(|| m.name.clone());
    let report = check_machine(&m, &label, units);
    let source = post_source(&m);
    let scr = ctx.content_rect();
    let w = (scr.width() - 60.0).min(1100.0);
    let pane_h = (scr.height() - 390.0).clamp(110.0, 520.0);
    let mut close = false;
    egui::Window::new("Test post").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Test post", scr.center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(w);
        if crate::csd::dialog_header(ui, &tr_f("Test post: {name}", &[("name", &m.name)]), true) { close = true; }
        let cmd = format!("patio-gcode --check-post {label}{}", if imperial { " --imperial" } else { "" });
        ui.add(egui::Label::new(egui::RichText::new(tr_f("The test program as this machine's post writes it: what {command} prints.", &[("command", &cmd)])).weak()).wrap());
        ui.add_space(4.0);
        // what the check found: the capabilities and settings, the notes, or the error
        egui::ScrollArea::vertical().id_salt("testpost_report").max_height(96.0).auto_shrink([false, true]).show(ui, |ui| {
            match &report {
                Ok(r) => {
                    for l in &r.summary { ui.add(egui::Label::new(egui::RichText::new(l).monospace().small().weak()).wrap()); }
                    for n in &r.notes { crate::msg::line(ui, crate::app::Level::Info, n); }
                }
                Err(e) => { ui.add(egui::Label::new(egui::RichText::new(e).color(crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode))).wrap()); }
            }
        });
        ui.add_space(6.0);
        let half = (w - 16.0) / 2.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(half, pane_h + 24.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_width(half);
                let (file, text) = source.clone().unwrap_or_else(|| ("post.toml".into(), String::new()));
                ui.label(egui::RichText::new(crate::widgets::elide_text(ui, &file, half - 8.0)).strong());
                let lines: Vec<String> = text.lines().map(String::from).collect();
                if lines.is_empty() { ui.weak(tr("This machine has no post file.")); } else { code_view(ui, "testpost_source", &lines, pane_h); }
            });
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(egui::vec2(half, pane_h + 24.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_width(half);
                match &report {
                    Ok(r) => {
                        ui.label(egui::RichText::new(tr_f("Test program ({n} lines)", &[("n", &r.program.len())])).strong());
                        code_view(ui, "testpost_program", &r.program, pane_h);
                    }
                    Err(_) => { ui.label(egui::RichText::new(tr("Test program")).strong()); ui.weak(tr("The post cannot write it: see the error above.")); }
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr("Close")).clicked() { close = true; }
                if ui.button(tr("Copy test program")).on_hover_text(tr("Copy the test program to the clipboard")).clicked() {
                    if let Ok(r) = &report { ui.ctx().copy_text(r.program.join("\n")); }
                }
            });
        });
        ui.add_space(4.0);
    }));
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
    }
}
