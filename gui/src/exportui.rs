//! The export window: how to split the program into files, and the files that will be written, with their times.
use crate::app::{fmt_time, App};
use crate::checkui::gate::Question;
use eframe::egui;
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::split::{self, Split};

pub mod ticks;

/// The ways to split the program, each with its name and what it means.
pub const OPTIONS: [(Split, &str, &str); 3] = [
    (Split::One, n_("One file"), n_("The whole program, as it is shown in the G-code tab.")),
    (Split::PerTool, n_("One file per tool"), n_("A file for each run of operations with the same tool: change the tool between files, not in the middle.")),
    (Split::PerOperation, n_("One file per operation"), n_("Run each operation on its own, check the result, then start the next.")),
];

/// What way `split` of [`OPTIONS`] means for project `d`: with several sheets each has a program of its own.
pub fn about(d: &patiocnc_core::model::ProjectData, split: Split) -> &'static str {
    if split == Split::One && patiocnc_core::sheets::several(d) {
        return tr("The whole program of each sheet, in a file of its own.");
    }
    (OPTIONS.iter().find(|o| o.0 == split)).map_or("", |o| tr(o.2))
}

/// What the export window says about the post (its name, extension and line ending, and the warnings its capabilities call for:
/// `post::describe::export_info`), for the program as it is now and the split chosen; worked out once per output, project and split.
pub fn post_info(
    ctx: &egui::Context,
    app: &App,
    split: bool,
) -> Result<patiocnc_core::post::describe::ExportInfo, String> {
    let stale = app.gen_stale();
    let key = egui::Id::unique((
        "export_post_info",
        app.tp.state.out_ver,
        split,
        stale,
        app.doc.edit_ver(),
        &app.ui.export_ticks,
        patiocnc_core::i18n::language(),
    ));
    if let Some(v) =
        ctx.data(|d| d.get_temp::<Result<patiocnc_core::post::describe::ExportInfo, String>>(key))
    {
        return v;
    }
    let mut outs = Vec::new();
    if !stale {
        let parts = app.tp.state.first.iter().chain(&app.tp.state.others);
        let parts = parts.filter(|p| !app.ui.export_ticks.skips(app.doc.data(), p.id));
        outs.extend(parts.map(|p| &*p.output));
    }
    let v = patiocnc_core::post::describe::export_info(app.doc.data(), &outs, split);
    ctx.data_mut(|d| d.insert_temp(key, v.clone()));
    v
}

/// The time per operation, when the toolpath on hand is of the project as it is now: its times go by the operations' places in it.
fn current_times(
    doc: &crate::app::Document,
    tp: &mut crate::app::Toolpaths,
) -> Option<patiocnc_core::toolpath::Timing> {
    (!tp.gen_stale())
        .then(|| crate::timeui::total_timing(tp, doc))
        .flatten()
}

/// One file an export writes.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub name: String,
    /// Minutes. `None` while the toolpath is not of the project as it is now.
    pub time: Option<f64>,
    /// The place of its sheet in `sheets::all`.
    pub sheet: usize,
}

/// The files a split would write for `name` (the project name), without generating anything.
pub fn file_list(
    doc: &crate::app::Document,
    tp: &mut crate::app::Toolpaths,
    mode: Split,
    name: &str,
) -> Vec<File> {
    let ext = patiocnc_core::post::for_machine(&doc.data().machine_or_default())
        .map(|p| p.extension().to_string())
        .unwrap_or_else(|_| "nc".into());
    let n_ops = doc.data().ops.len();
    let current = !tp.gen_stale();
    let parts = (tp.state.first.iter().chain(&tp.state.others)).filter(|_| current);
    let times: Vec<_> = parts.map(|p| (p.index, p.output.timing(n_ops))).collect();
    let mut v = vec![];
    for f in split::plan(doc.data(), mode) {
        let own = times.iter().find(|(sheet, _)| *sheet == f.sheet);
        let time = own.map(|(_, t)| match mode {
            Split::One => t.total(),
            _ => (f.ops.iter().filter_map(|&i| t.ops.get(i)))
                .map(|o| o.total())
                .sum(),
        });
        v.push(File {
            name: format!("{name}{}.{ext}", f.suffix),
            time,
            sheet: f.sheet,
        });
    }
    if v.is_empty() {
        v.push(File {
            name: format!("{name}.{ext}"),
            time: None,
            sheet: 0,
        });
    }
    v
}

/// What the work coordinate system of the job (G54 to G59) is.
pub const WCS_TIP: &str = n_("The work coordinate system the program runs in: the one where you set the zero on the machine (G54 is the first, G55 the second, and so on). The G-code starts with it, so a job whose zero is in G55 cannot run in G54 by mistake. PatioCNC does not set the zero: do that on the machine or in your sender (for G55, `G10 L20 P2 X0 Y0 Z0` at the point the stock's zero corner sits).");

/// Whether there is more than one file to make ([`App::can_split`]), worked out once per change of the project.
pub fn can_split(ctx: &egui::Context, app: &App) -> bool {
    let (id, ver) = (egui::Id::unique("can_split"), app.doc.edit_ver());
    if let Some((of, can)) = ctx.data(|d| d.get_temp::<(u64, bool)>(id)) {
        if of == ver {
            return can;
        }
    }
    let can = app.can_split();
    ctx.data_mut(|d| d.insert_temp(id, (ver, can)));
    can
}

/// Review the current project and generated result without changing export acknowledgements.
fn review(
    ui: &mut egui::Ui,
    doc: &crate::app::Document,
    tp: &mut crate::app::Toolpaths,
    drawn: &crate::checkui::Drawn,
    cuts: &patiocnc_core::sheets::Cuts,
) -> bool {
    // before the operations, which can be more than there is room for
    let fix = crate::checkui::counts::line(ui, tp, drawn);
    ui.add_space(4.0);
    egui::CollapsingHeader::new(tr("Review job"))
        .default_open(true)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("export_review")
                .max_height(220.0)
                .show(ui, |ui| {
                    let d = doc.data();
                    let several = patiocnc_core::sheets::several(d);
                    for (k, on) in patiocnc_core::sheets::all(d).iter().enumerate() {
                        let s = on.stock;
                        let what = match several {
                            true => patiocnc_core::sheets::numbered(d, k),
                            false => tr("Stock").to_owned(),
                        };
                        ui.label(format!(
                            "{what}: {} × {} × {}",
                            crate::widgets::fmt_len(ui, s.w),
                            crate::widgets::fmt_len(ui, s.h),
                            crate::widgets::fmt_len(ui, s.t)
                        ));
                        let xy = crate::panels::xy_zero_label(s);
                        let z = crate::panels::z_zero_label(ui, s);
                        ui.label(tr_f(
                            "Work zero: {xy} · Z: {z} · {wcs}",
                            &[("xy", &xy), ("z", &z), ("wcs", &d.wcs_name())],
                        ));
                    }
                    ui.label(tr_f("Operations: {n}", &[("n", &d.ops.len())]));
                    let times = current_times(doc, tp);
                    let numbers = (!tp.gen_stale()).then(|| {
                        tp.tool_numbers.get(tp.state.out_ver, || {
                            tp.state
                                .first
                                .iter()
                                .chain(&tp.state.others)
                                .flat_map(|p| p.output.program.tools_used())
                                .map(|used| (used.tool.id.clone(), used.tool.number))
                                .collect()
                        })
                    });
                    for (i, o) in d.ops.iter().enumerate() {
                        let tool =
                            o.p.roles()
                                .ids()
                                .filter_map(|id| d.tools.iter().find(|t| t.id == id))
                                .map(|t| {
                                    let prefix = numbers
                                        .and_then(|m| m.get(&t.id))
                                        .map_or_else(String::new, |n| format!("T{n} "));
                                    format!(
                                        "{prefix}{} (Ø{})",
                                        t.name,
                                        crate::widgets::fmt_len(ui, t.dia)
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                        let t = times
                            .as_ref()
                            .and_then(|t| t.ops.get(i))
                            .map(|t| fmt_time(t.total()))
                            .unwrap_or_else(|| "…".into());
                        let mut depths: Vec<String> = Vec::new();
                        for t in cuts.thicknesses(d, i) {
                            let text = crate::widgets::fmt_len(ui, o.p.effective_depth(t));
                            if !depths.contains(&text) {
                                depths.push(text);
                            }
                        }
                        ui.label(format!(
                            "{}. {} · {} · {} · {}",
                            i + 1,
                            crate::panels::operation_name(o),
                            tool,
                            depths.join(", "),
                            t
                        ));
                    }
                });
        });
    fix
}

/// While an export runs: what it is doing, how far it has got, and (until it starts writing) a Cancel button. The window stays
/// usable behind it; the worker repaints the window each time it gets further. True when Cancel was pressed.
fn progress_card(ctx: &egui::Context, app: &App) -> bool {
    let (done, total, writing) = app.tp.export.export_progress.get();
    let cancelling = app
        .tp
        .export
        .export_cancel
        .as_ref()
        .is_some_and(|c| c.is_cancelled());
    let mut cancel = false;
    egui::Window::new("Exporting G-code")
        .frame(crate::csd::dialog_frame(ctx))
        .title_bar(false)
        .collapsible(false)
        .movable(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
        .show(ctx, |ui| {
            ui.set_width(crate::csd::dialog_w(340.0));
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.strong(tr("Exporting G-code…"));
            });
            ui.add_space(4.0);
            let what = if cancelling {
                tr("Cancelling…").to_string()
            } else if writing {
                tr_f(
                    "Writing file {i} of {n}",
                    &[("i", &(done + 1).min(total.max(1))), ("n", &total.max(1))],
                )
            } else if total > 0 {
                tr_f(
                    "Making file {i} of {n}",
                    &[("i", &(done + 1).min(total)), ("n", &total)],
                )
            } else {
                tr("Preparing the files").to_string()
            };
            let frac = if total == 0 {
                0.0
            } else if writing {
                (done as f32 / total as f32) * 0.2 + 0.8
            } else {
                done as f32 / total as f32 * 0.8
            };
            ui.add(egui::ProgressBar::new(frac).text(what));
            if !writing && !cancelling {
                ui.add_space(4.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            }
        });
    cancel
}

fn time_of(t: Option<f64>) -> egui::RichText {
    egui::RichText::new(t.map_or_else(|| "…".into(), fmt_time)).monospace()
}

/// The files, with several sheets each under its own with a tick to leave it out.
fn files_section(
    ui: &mut egui::Ui,
    d: &patiocnc_core::ProjectData,
    ticks: &mut ticks::Ticks,
    files: &[File],
) {
    let several = patiocnc_core::sheets::several(d);
    let sheets: Vec<_> = (patiocnc_core::sheets::all(d).iter().enumerate())
        .map(|(k, s)| (s.id, patiocnc_core::sheets::numbered(d, k)))
        .collect();
    let skipped = |f: &File| (sheets.get(f.sheet)).is_some_and(|s| ticks.skips(d, s.0));
    let written: Vec<&File> = files.iter().filter(|f| !skipped(f)).collect();
    let title = match written.len() {
        1 => tr("File").to_owned(),
        n => tr_f("{n} files", &[("n", &n)]),
    };
    let total: Option<f64> = written.iter().map(|f| f.time).sum();
    let lines = written.len();
    ui.label(egui::RichText::new(title).strong());
    ui.add_space(4.0);
    if several && ticks.again() {
        let say = tr("The sheets changed, so all of them are ticked again.");
        crate::msg::line(ui, crate::app::Level::Warning, say);
        ui.add_space(4.0);
    }
    let wide = ui.available_width() - 130.0 * crate::theme::text_scale(ui.ctx());
    egui::Grid::new("export_files")
        .num_columns(2)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            let line = |ui: &mut egui::Ui, f: &File| {
                ui.label(egui::RichText::new(&f.name).monospace());
                ui.label(time_of(f.time));
                ui.end_row();
            };
            if !several {
                files.iter().for_each(|f| line(ui, f));
            }
            for (k, (id, name)) in sheets.iter().enumerate().filter(|_| several) {
                let text = crate::panels::elide(ui, name, wide);
                let own: Vec<_> = files.iter().filter(|f| f.sheet == k).collect();
                if own.is_empty() {
                    ui.weak(text).on_hover_text(name);
                    ui.weak(tr("nothing is cut"));
                    ui.end_row();
                    continue;
                }
                let mut on = !ticks.skips(d, *id);
                let tick = crate::theme::components::input_scope(ui, |ui| {
                    ui.checkbox(&mut on, text).on_hover_text(name)
                });
                if tick.changed() {
                    ticks.set(d, *id, on);
                }
                if !on {
                    ui.weak(tr("not exported"));
                }
                ui.end_row();
                if on {
                    own.into_iter().for_each(|f| line(ui, f));
                }
            }
            if lines > 1 {
                ui.label(egui::RichText::new(tr("Total")).strong());
                ui.label(time_of(total).strong());
                ui.end_row();
            }
        });
}

pub fn window(ctx: &egui::Context, app: &mut App) {
    // an export being written: its Job wakes the window as soon as the files are written, and its card shows how far it has got
    if app.tp.export.export_job.is_some() && app.poll_export() && progress_card(ctx, app) {
        app.cancel_export();
    }
    // the question before the export stands in its place
    if app.ui.win.export {
        app.ui.export_ticks.renew(app.doc.data());
    }
    if !app.ui.win.export || app.ui.win.export_warn {
        return;
    }
    let question = app.export_question();
    let name = app.file_stem("output");
    let (mut close, mut go) = (false, false);
    egui::Window::new("Export G-code").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Export G-code", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(480.0));
        if crate::csd::dialog_header(ui, tr("Export G-code"), true) { close = true; }
        // everything between the header and the buttons scrolls when the window is too short for it, so Export… and Cancel stay
        // on screen at 1354 × 640; the buttons' row, its spinner and the space around it take 66 points (with less
        // the window comes out taller than the room below the program's header and its top goes over it)
        crate::csd::scroll(ui, 96.0 + 66.0, |ui| {
            ui.add_space(8.0);
            let drawn=app.drawing_checks();
            let cuts=app.cuts();
            if review(ui,&app.doc,&mut app.tp,&drawn,&cuts){app.ui.open_checks();close=true;}
            // the post that writes the file, and what to know about it before saving
            let can_split = can_split(ui.ctx(), app);
            let split = can_split && app.ui.export_split != Split::One;
            match post_info(ui.ctx(), app, split) {
                Ok(info) => {
                    egui::Grid::new("export_post").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                        ui.label(egui::RichText::new(tr("Post")).strong());
                        ui.label(&info.post_name);
                        ui.end_row();
                        ui.label(egui::RichText::new(tr("File type")).strong());
                        let ext = if info.extension.is_empty() { tr("no extension").to_string() } else { format!(".{}", info.extension) };
                        ui.label(tr_f("{ext}, {ending} line endings", &[("ext", &ext), ("ending", &patiocnc_core::post::describe::line_ending_name(info.line_ending))]));
                        ui.end_row();
                    });
                    if !(info.notes.is_empty() && info.warnings.is_empty()) { ui.add_space(4.0); }
                    for w in &info.warnings { crate::msg::line(ui, crate::app::Level::Warning, w); }
                    for n in &info.notes { crate::msg::line(ui, crate::app::Level::Info, n); }
                }
                Err(e) => { crate::msg::line(ui, crate::app::Level::Error, &e); }
            }
            ui.add_space(8.0);
            if can_split {
                ui.label(egui::RichText::new(tr("Split into")).strong());
                ui.add_space(4.0);
                for (mode, label, _) in OPTIONS {
                    let sub = about(app.doc.data(), mode);
                    crate::theme::components::input_scope(ui, |ui| ui.radio_value(&mut app.ui.export_split, mode, tr(label)));
                    ui.indent(label, |ui| { ui.add(egui::Label::new(egui::RichText::new(sub).color(ui.visuals().weak_text_color()).small())); });
                    ui.add_space(3.0);
                }
                ui.add_space(10.0);
            }
            let mode = if can_split { app.ui.export_split } else { Split::One };
            let files = file_list(&app.doc, &mut app.tp, mode, &name);
            files_section(ui, app.doc.data(), &mut app.ui.export_ticks, &files);
            if split {
                ui.add_space(6.0);
                ui.add(egui::Label::new(egui::RichText::new(tr("Each file starts the spindle, goes to the safe height and ends safely on its own. Files after the first say at the top what to do before you start them. A tool change or pause between files is the end of a file, not an M0.")).color(ui.visuals().weak_text_color()).small()));
                if patiocnc_core::sheets::several(app.doc.data()) {
                    ui.add(egui::Label::new(egui::RichText::new(tr("The first file of each sheet names that sheet at the top: put it on the machine, set the zero again and fit the file's first tool.")).color(ui.visuals().weak_text_color()).small()));
                }
            }
        });
        ui.add_space(10.0);
        let have = app.tp.state.output.is_some();
        let waiting = app.gen_stale() || (have && matches!(question, Question::Wait(_)));
        let exporting = app.tp.export.export_job.is_some();
        // the window may stay open while the drawing is edited: a relief that went out of date since holds the export
        let relief_why = crate::reliefgen::out_of_date(ui.ctx(), app.doc.edit_ver(), app.doc.data());
        let none = app.none_ticked();
        let ready = have && !waiting && !exporting && !none && relief_why.is_none();
        let why_not = if exporting {
            tr("An export is still being written").to_owned()
        } else if let Some(why) = relief_why {
            tr(why).to_owned()
        } else if app.gen_stale() {
            tr("The toolpath is still being worked out").to_owned()
        } else if waiting {
            tr("Toolpath checks are still running").to_owned()
        } else if none {
            tr(crate::app::NONE_TICKED).to_owned()
        } else {
            // a refused generation (an outdated linked feature, say) says what to fix. The check makes every linked
            // feature again, so its answer is kept until the project changes
            let key = egui::Id::unique("export_blocked");
            let now = (app.doc.edit_ver(), app.tp.state.gen_error.as_ref().map(|e| e.text.clone()), patiocnc_core::i18n::language());
            type Kept = ((u64, Option<String>, &'static str), Option<String>);
            let kept: Option<Kept> = ui.ctx().data(|d| d.get_temp(key));
            let blocked = match kept {
                Some((was, b)) if was == now => b,
                _ => {
                    let b = app.export_blocked();
                    ui.ctx().data_mut(|d| d.insert_temp(key, (now, b.clone())));
                    b
                }
            };
            blocked.unwrap_or_else(|| tr("There is no toolpath to export").to_owned())
        };
        ui.horizontal(|ui| {
            if waiting {
                ui.add(egui::Spinner::new().size(14.0));
                ui.weak(&why_not);
                // On-screen spinner animation while Export waits for generation or checks.
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            go = ready && crate::csd::enter(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(ready, crate::theme::components::primary(ui, tr("Export…"))).on_disabled_hover_text(why_not).clicked() { go = true; }
                if ui.button(tr("Cancel")).clicked() { close = true; }
            });
        });
        ui.add_space(4.0);
    }));
    if go {
        app.export_from_window();
    } else if close || crate::csd::escape(ctx) {
        app.ui.win.export = false;
    }
}

#[cfg(test)]
mod tests;
