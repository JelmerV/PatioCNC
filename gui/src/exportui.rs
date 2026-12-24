//! The export window: how to split the program into files, and the files that will be written, with their times.
use crate::app::{fmt_time, App};
use eframe::egui;
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::split::{self, Split};

const OPTIONS: [(Split, &str, &str); 3] = [
    (Split::One, n_("One file"), n_("The whole program, as it is shown in the G-code tab.")),
    (Split::PerTool, n_("One file per tool"), n_("A file for each run of operations with the same tool: change the tool between files, not in the middle.")),
    (Split::PerOperation, n_("One file per operation"), n_("Run each operation on its own, check the result, then start the next.")),
];

/// The file extension of the project's post ("nc" for the built-ins).
pub fn post_extension(app: &App) -> String {
    patiocnc_core::post::for_machine(&app.doc.data().machine_or_default())
        .map(|p| p.extension().to_string())
        .unwrap_or_else(|_| "nc".into())
}

/// What the export window says about the post (its name, extension and line ending, and the warnings its capabilities call for:
/// `post::describe::export_info`), for the program as it is now and the split chosen; worked out once per output and split.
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
        app.doc.data().machine.as_ref().map(|m| m.post_props.len()),
    ));
    if let Some(v) =
        ctx.data(|d| d.get_temp::<Result<patiocnc_core::post::describe::ExportInfo, String>>(key))
    {
        return v;
    }
    let mut outs = Vec::new();
    if !stale {
        outs.extend(app.tp.state.output.as_deref());
        outs.extend(app.tp.state.others.iter().map(|pp| &*pp.output));
    }
    let v = patiocnc_core::post::describe::export_info(app.doc.data(), &outs, split);
    ctx.data_mut(|d| d.insert_temp(key, v.clone()));
    v
}

/// The names and times of the files a split would write for `name` (the project name), without generating anything.
pub fn file_list(
    doc: &crate::app::Document,
    tp: &mut crate::app::Toolpaths,
    mode: Split,
    name: &str,
) -> Vec<(String, f64)> {
    let ext = patiocnc_core::post::for_machine(&doc.data().machine_or_default())
        .map(|p| p.extension().to_string())
        .unwrap_or_else(|_| "nc".into());
    let n_ops = doc.data().ops.len();
    let parts = tp.state.first.iter().chain(&tp.state.others);
    let mut v: Vec<(String, f64)> = vec![];
    if mode == Split::One {
        v.extend(parts.map(|p| {
            let own = p.output.timing(n_ops);
            let suffix = patiocnc_core::sheets::file_suffix(doc.data(), p.index);
            (
                format!("{name}{suffix}.{ext}"),
                own.ops.iter().map(|o| o.total()).sum::<f64>() + own.waits,
            )
        }));
        if v.is_empty() {
            v.push((format!("{name}.{ext}"), 0.0));
        }
    } else {
        let times: Vec<_> = parts.map(|p| (p.index, p.output.timing(n_ops))).collect();
        for f in split::plan(doc.data(), mode) {
            let own = times.iter().find(|(sheet, _)| *sheet == f.sheet);
            let time = own.map_or(0.0, |(_, t)| {
                (f.ops.iter().filter_map(|&i| t.ops.get(i)))
                    .map(|o| o.total())
                    .sum()
            });
            v.push((format!("{name}{}.{ext}", f.suffix), time));
        }
    }
    v
}

/// The work coordinate system the program runs in (G54 to G59): the drop-down at the top of the G-code tab, a setting of the job. Returns `true` when changed.
pub fn wcs_pick(ui: &mut egui::Ui, doc: &mut crate::app::Document) -> bool {
    const TIP: &str = n_("The work coordinate system the program runs in: the one where you set the zero on the machine (G54 is the first, G55 the second, and so on). The G-code starts with it, so a job whose zero is in G55 cannot run in G54 by mistake. PatioCNC does not set the zero: do that on the machine or in your sender (for G55, `G10 L20 P2 X0 Y0 Z0` at the point the stock's zero corner sits).");
    // a controller with one fixed system (Marlin) has nothing to choose
    let (n, cur) = (doc.data().wcs_count(), doc.data().wcs_name());
    if n <= 1 {
        return false;
    }
    let mut pick: Option<usize> = None;
    ui.horizontal(|ui| {
        let label = ui.add(egui::Label::new(tr("Work coordinates")).sense(egui::Sense::hover()));
        crate::widgets::wait_for_field(ui.ctx(), &label, tr("Work coordinates"));
        let r = egui::ComboBox::from_id_salt("wcs_pick")
            .width(70.0)
            .selected_text(cur)
            .show_ui(ui, |ui| {
                for (i, name) in patiocnc_core::model::WCS.iter().enumerate().take(n) {
                    if ui.selectable_label(*name == cur, *name).clicked() {
                        pick = Some(i);
                    }
                }
            });
        {
            use crate::widgets::Tip;
            r.response.tip(tr(TIP));
        }
    });
    if let Some(i) = pick.filter(|&i| i != doc.data().job.wcs as usize) {
        return patiocnc_core::commands::set_job_wcs(doc, i as u8).is_ok_and(|o| o.value);
    }
    false
}

/// Review the current project and generated result without changing export acknowledgements.
fn review(
    ui: &mut egui::Ui,
    doc: &crate::app::Document,
    tp: &mut crate::app::Toolpaths,
    cuts: &patiocnc_core::sheets::Cuts,
) -> bool {
    let mut fix = false;
    egui::CollapsingHeader::new(tr("Review job"))
        .default_open(true)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("export_review")
                .max_height(220.0)
                .show(ui, |ui| {
                    let d = doc.data();
                    let s = &d.stock;
                    ui.label(format!(
                        "{}: {} × {} × {}",
                        tr("Stock"),
                        crate::widgets::fmt_len(ui, s.w),
                        crate::widgets::fmt_len(ui, s.h),
                        crate::widgets::fmt_len(ui, s.t)
                    ));
                    use patiocnc_core::modes::{XyZero, ZZero};
                    let xy = match s.xy_zero() {
                        XyZero::LowerRight => tr("Lower right"),
                        XyZero::UpperLeft => tr("Upper left"),
                        XyZero::UpperRight => tr("Upper right"),
                        XyZero::Center => tr("Centre"),
                        XyZero::LowerLeft => tr("Lower left"),
                    };
                    let z = match s.z_zero() {
                        ZZero::Top => tr("Stock top").to_string(),
                        ZZero::Height => crate::widgets::fmt_len(ui, s.zh),
                    };
                    ui.label(tr_f(
                        "Work zero: {xy} · Z: {z} · {wcs}",
                        &[("xy", &xy), ("z", &z), ("wcs", &d.wcs_name())],
                    ));
                    ui.label(tr_f("Operations: {n}", &[("n", &d.ops.len())]));
                    let times = tp.total_timing(d.ops.len());
                    let numbers = (!tp.gen_stale()).then(|| {
                        tp.tool_numbers.get(tp.state.out_ver, || {
                            tp.state
                                .output
                                .iter()
                                .flat_map(|out| out.program.tools_used())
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
                    if patiocnc_core::sheets::several(d) {
                        ui.weak(tr(
                            "Each sheet has its own file below, with its own stock and work zero.",
                        ));
                    }
                    ui.separator();
                    if tp.state.checks_ver != tp.state.out_ver || tp.jobs.checks_job.is_some() {
                        ui.weak(tr("Toolpath checks pending…"));
                    } else if tp.state.checks.is_empty() {
                        ui.weak(tr("No unresolved toolpath warnings"));
                    } else {
                        ui.label(tr_f(
                            "Unresolved warnings: {n}",
                            &[("n", &tp.state.checks.len())],
                        ));
                        for i in 0..tp.state.checks.len() {
                            ui.label(tp.state.warning_text(i));
                        }
                        if ui.button(tr("Review warnings…")).clicked() {
                            fix = true;
                        }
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

pub fn window(ctx: &egui::Context, app: &mut App) {
    // an export being written: its Job wakes the window as soon as the files are written, and its card shows how far it has got
    if app.tp.export.export_job.is_some() && app.poll_export() && progress_card(ctx, app) {
        app.cancel_export();
    }
    if !app.ui.win.export {
        return;
    }
    let name = app.file_stem("output");
    let (mut close, mut go) = (false, false);
    egui::Window::new("Export G-code").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Export G-code", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(480.0));
        if crate::csd::dialog_header(ui, tr("Export G-code"), true) { close = true; }
        // everything between the header and the buttons scrolls when the window is too short for it, so Export… and Cancel stay
        // on screen at 1354 × 640 (U0 audit P1-1); the buttons' row, its spinner and the space around it take 60 points (with 40
        // the window came out 2 points taller than the room below the program's header and its top went under it)
        crate::csd::scroll(ui, 96.0 + 60.0, |ui| {
            ui.add_space(8.0);
            let cuts = app.cuts();
            if review(ui,&app.doc,&mut app.tp,&cuts){app.ui.win.checks=true;close=true;}
            // the post that writes the file, and what to know about it before saving
            let can_split = app.can_split();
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
                    if !info.warnings.is_empty() {
                        ui.add_space(4.0);
                        for w in &info.warnings { crate::msg::line(ui, crate::app::Level::Warning, w); }
                    }
                }
                Err(e) => { crate::msg::line(ui, crate::app::Level::Error, &e); }
            }
            ui.add_space(8.0);
            if can_split {
                ui.label(egui::RichText::new(tr("Split into")).strong());
                ui.add_space(4.0);
                for (mode, label, sub) in OPTIONS {
                    crate::theme::components::input_scope(ui, |ui| ui.radio_value(&mut app.ui.export_split, mode, tr(label)));
                    ui.indent(label, |ui| { ui.add(egui::Label::new(egui::RichText::new(tr(sub)).color(ui.visuals().weak_text_color()).small())); });
                    ui.add_space(3.0);
                }
                ui.add_space(10.0);
            }
            let files = file_list(&app.doc, &mut app.tp, if can_split { app.ui.export_split } else { Split::One }, &name);
            ui.label(egui::RichText::new(if files.len() == 1 { tr("File").to_string() } else { tr_f("{n} files", &[("n", &files.len())]) }).strong());
            ui.add_space(4.0);
            let total: f64 = files.iter().map(|f| f.1).sum();
            egui::Grid::new("export_files").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                for (n, t) in &files {
                    ui.label(egui::RichText::new(n).monospace());
                    ui.label(egui::RichText::new(fmt_time(*t)).monospace());
                    ui.end_row();
                }
                if files.len() > 1 {
                    ui.label(egui::RichText::new(tr("Total")).strong());
                    ui.label(egui::RichText::new(fmt_time(total)).monospace().strong());
                    ui.end_row();
                }
            });
            if split {
                ui.add_space(6.0);
                ui.add(egui::Label::new(egui::RichText::new(tr("Each file starts the spindle, goes to the safe height and ends safely on its own. Files after the first say at the top what to do before you start them. A tool change or pause between files is the end of a file, not an M0.")).color(ui.visuals().weak_text_color()).small()));
                if patiocnc_core::sheets::several(app.doc.data()) {
                    ui.add(egui::Label::new(egui::RichText::new(tr("The first file of each sheet names that sheet at the top: put it on the machine, set the zero again and fit the file's first tool.")).color(ui.visuals().weak_text_color()).small()));
                }
            }
        });
        ui.add_space(10.0);
        let checks_pending = app.tp.jobs.checks_job.is_some() || app.tp.state.checks_ver != app.tp.state.out_ver;
        let waiting = app.gen_stale() || (app.tp.state.output.is_some() && checks_pending);
        let exporting = app.tp.export.export_job.is_some();
        // the window may stay open while the drawing is edited: a relief that went out of date since holds the export
        let relief_why = crate::reliefgen::out_of_date(ui.ctx(), app.doc.edit_ver(), app.doc.data());
        let ready = app.tp.state.output.is_some() && !waiting && !exporting && relief_why.is_none();
        let why_not = if exporting {
            tr("An export is still being written").to_owned()
        } else if let Some(why) = relief_why {
            tr(why).to_owned()
        } else if app.gen_stale() {
            tr("The toolpath is still being worked out").to_owned()
        } else if checks_pending {
            tr("Toolpath checks are still running").to_owned()
        } else {
            // a refused generation (an outdated linked feature, say) says what to fix. The check makes every linked
            // feature again, so its answer is kept until the project changes
            let key = egui::Id::unique("export_blocked");
            let now = (app.doc.edit_ver(), app.tp.state.gen_error.clone());
            type Kept = ((u64, Option<String>), Option<String>);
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
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(ready, crate::theme::components::primary(ui, tr("Export…"))).on_disabled_hover_text(why_not).clicked() { go = true; }
                if ui.button(tr("Cancel")).clicked() { close = true; }
            });
        });
        ui.add_space(4.0);
    }));
    if go {
        app.tp.export.export_snap = app.capture_export_snapshot();
        app.ui.win.export = false;
        app.choose_export_file();
    } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.ui.win.export = false;
    }
}

#[cfg(test)]
mod tests;
