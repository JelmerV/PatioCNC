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
        outs.extend(app.tp.state.pieces.iter().map(|pp| &*pp.output));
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
    let times = crate::timeui::total_timing(tp, doc);
    let t = |ops: &[usize]| {
        times.as_ref().map_or(0.0, |t| {
            ops.iter()
                .filter_map(|&i| t.ops.get(i))
                .map(|o| o.total())
                .sum()
        })
    };
    let mut v: Vec<(String, f64)> = vec![];
    if mode == Split::One {
        v.push((
            format!("{name}.{ext}"),
            times.as_ref().map_or(0.0, |t| {
                t.ops.iter().map(|o| o.total()).sum::<f64>() + t.waits
            }),
        ));
    } else {
        for (ops, suffix, _) in split::plan(doc.data(), mode) {
            v.push((format!("{name}{suffix}.{ext}"), t(&ops)));
        }
    }
    for pp in &tp.state.pieces {
        let own = pp.output.timing(doc.data().ops.len());
        let suffix = if tp.state.pieces.len() == 1 {
            "-plug".to_string()
        } else {
            format!("-plug-{}", pp.job.op_index + 1)
        };
        v.push((
            format!("{name}{suffix}.{ext}"),
            own.ops.iter().map(|o| o.total()).sum::<f64>() + own.waits,
        ));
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
fn review(ui: &mut egui::Ui, doc: &crate::app::Document, tp: &mut crate::app::Toolpaths) -> bool {
    let mut fix = false;
    egui::CollapsingHeader::new(tr("Review job")).default_open(true).show(ui,|ui|{
        egui::ScrollArea::vertical().id_salt("export_review").max_height(220.0).show(ui,|ui|{
            let d=doc.data();let s=&d.stock;
            ui.label(format!("{}: {} × {} × {}",tr("Stock"),crate::widgets::fmt_len(ui,s.w),crate::widgets::fmt_len(ui,s.h),crate::widgets::fmt_len(ui,s.t)));
            use patiocnc_core::modes::XyZero;
            let xy=match s.xy_zero(){XyZero::LowerRight=>tr("Lower right"),XyZero::UpperLeft=>tr("Upper left"),XyZero::UpperRight=>tr("Upper right"),XyZero::Center=>tr("Centre"),XyZero::LowerLeft=>tr("Lower left")};
            let z=crate::panels::z_zero_label(ui,s);
            ui.label(tr_f("Work zero: {xy} · Z: {z} · {wcs}",&[("xy",&xy),("z",&z),("wcs",&d.wcs_name())]));
            ui.label(tr_f("Operations: {n}",&[("n",&d.ops.len())]));
            let times=tp.total_timing(d.ops.len());
            let numbers = (!tp.gen_stale()).then(|| tp.tool_numbers.get(tp.state.out_ver, || {
                tp.state.output.iter().flat_map(|out| out.program.tools_used())
                    .map(|used| (used.tool.id.clone(), used.tool.number)).collect()
            }));
            for(i,o)in d.ops.iter().enumerate(){
                let tool=o.p.roles().ids().filter_map(|id|d.tools.iter().find(|t|t.id==id)).map(|t|{
                    let prefix = numbers.and_then(|m| m.get(&t.id)).map_or_else(String::new, |n| format!("T{n} "));
                    format!("{prefix}{} (Ø{})",t.name,crate::widgets::fmt_len(ui,t.dia))
                }).collect::<Vec<_>>().join(", ");
                let t=times.as_ref().and_then(|t|t.ops.get(i)).map(|t|fmt_time(t.total())).unwrap_or_else(||"…".into());
                let eff_d=o.p.effective_depth(patiocnc_core::pieces::cut_thickness(o,s));
                ui.label(format!("{}. {} · {} · {} · {}",i+1,crate::panels::operation_name(o),tool,crate::widgets::fmt_len(ui,eff_d),t));
            }
            if !tp.state.pieces.is_empty(){ui.weak(tr("Separate plug stock and work zeros are included in the additional files below."));}
            ui.separator();
            if tp.state.checks_ver!=tp.state.out_ver || tp.jobs.checks_job.is_some(){ui.weak(tr("Toolpath checks pending…"));}
            else if tp.state.checks.is_empty(){ui.weak(tr("No unresolved toolpath warnings"));}
            else{ui.label(tr_f("Unresolved warnings: {n}",&[("n",&tp.state.checks.len())]));for f in tp.state.checks.findings(){ui.label(&f.msg);}if ui.button(tr("Review warnings…")).clicked(){fix=true;}}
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
            if review(ui,&app.doc,&mut app.tp){app.ui.win.checks=true;close=true;}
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
            }
        });
        ui.add_space(10.0);
        let checks_pending = app.tp.jobs.checks_job.is_some() || app.tp.state.checks_ver != app.tp.state.out_ver;
        let waiting = app.gen_stale() || (app.tp.state.output.is_some() && checks_pending);
        let exporting = app.tp.export.export_job.is_some() || app.ui.dlg.is_some();
        // the window may stay open while the drawing is edited: a relief that went out of date since holds the export
        let relief_why = crate::reliefgen::out_of_date(ui.ctx(), app.doc.edit_ver(), app.doc.data());
        let ready = app.tp.state.output.is_some() && !waiting && !exporting && relief_why.is_none();
        let why_not = if app.ui.dlg.is_some() {
            tr("Close the open file dialog first").to_owned()
        } else if exporting {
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
        app.choose_export_file();
    } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.ui.win.export = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(file: &str) -> App {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/{file}",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.start_generation();
        a.finish_generation();
        assert!(a.tp.state.output.is_some(), "{:?}", a.ui.error);
        a
    }

    #[test]
    fn split_returns_are_checked_before_any_file_is_written() {
        use patiocnc_core::{
            model::Clamp,
            opkind::OpKind,
            shapes,
            toolpath::{Cancel, GenError},
        };
        let mut a = app("two_ops_toolchange.project.json");
        a.edit(None, |d| {
            d.loops.clear();
            for (op, ends) in d
                .ops
                .iter_mut()
                .zip([[[10., 80.], [90., 80.]], [[90., 90.], [10., 90.]]])
            {
                op.p.kind = OpKind::Online;
                op.p.depth = 1.;
                op.p.ramp = false;
                d.loops
                    .push(shapes::new_poly(&ends, false, Some(op.id)).unwrap());
            }
            d.clamps = vec![Clamp {
                x: 43.,
                y: 38.,
                w: 4.,
                h: 4.,
                height: 15.,
            }];
            patiocnc_core::ids::normalize(d);
        });
        a.start_generation();
        a.finish_generation();
        let mut snap = a.capture_export_snapshot().unwrap();
        let whole = patiocnc_core::checks::obstructions(&snap.data, &snap.output);
        assert!(whole.is_empty(), "{whole:?}");
        let dir = std::env::temp_dir().join(format!("patio-clamped-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for mode in [Split::PerTool, Split::PerOperation] {
            snap.split = mode;
            let progress = crate::app::toolpaths::ExportProgress::default();
            let result = App::run_export(
                &snap,
                &dir.join("job.nc"),
                &a.tp.state.gen_cache,
                &Cancel::new(),
                &progress,
                &|| {},
            );
            let Err(GenError::Failed(note)) = result else {
                panic!("unsafe split {mode:?}")
            };
            assert!(note.text.contains("job-1-"), "{note:?}");
            assert!(!progress.get().2);
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        }
        std::fs::remove_dir(dir).unwrap();
    }

    /// The whole job leaves the work area and hits a clamp too: that is in the export window, and one file can be saved all the same.
    #[test]
    fn what_the_whole_job_runs_into_does_not_stop_a_split() {
        use patiocnc_core::{model::Clamp, toolpath::Cancel};
        let mut a = app("two_ops_toolchange.project.json");
        a.edit(None, |d| {
            let m = d.machine.get_or_insert_with(Default::default);
            (m.x, m.y, m.z) = (20., 20., 10.);
            d.clamps = vec![Clamp {
                x: 0.,
                y: 0.,
                w: d.stock.w,
                h: d.stock.h,
                height: 15.,
            }];
        });
        a.start_generation();
        a.finish_generation();
        let mut snap = a.capture_export_snapshot().unwrap();
        let whole = patiocnc_core::checks::obstructions(&snap.data, &snap.output);
        assert!(whole.len() > 3, "{whole:?}");
        let dir = std::env::temp_dir().join(format!("patio-known-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for mode in [Split::PerTool, Split::PerOperation] {
            snap.split = mode;
            let done = App::run_export(
                &snap,
                &dir.join("job.nc"),
                &a.tp.state.gen_cache,
                &Cancel::new(),
                &crate::app::toolpaths::ExportProgress::default(),
                &|| {},
            );
            assert_eq!(done.map(|d| d.names.len()).unwrap(), 2, "{mode:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A relief built from shapes that changed since, carved by an operation: the export window's own button and the
    /// snapshot it takes refuse, as the Export action does, also when the window was open before the shape moved.
    #[test]
    fn a_relief_out_of_date_holds_the_open_export_window_and_its_snapshot() {
        let mut a = app("two_ops_toolchange.project.json");
        a.edit(None, |d| {
            d.loops
                .push(patiocnc_core::shapes::new_circle([30.0, 30.0], 8.0, None));
            patiocnc_core::ids::normalize(d);
        });
        let circle = a.doc.data().loops.last().map(|l| l.id).unwrap();
        let one: patiocnc_core::selection::Selection = [circle].into_iter().collect();
        a.doc.set_selection(one.clone());
        a.make_relief(&Default::default()).unwrap();
        a.edit(None, |d| {
            let p = patiocnc_core::shapes::new_op_params(d, patiocnc_core::opkind::OpKind::Relief);
            let id = patiocnc_core::ids::OperationId::from_wire(d.oid + 1).unwrap();
            d.ops.push(patiocnc_core::model::Operation {
                id,
                name: String::new(),
                p,
            });
        });
        assert!(a.tp.state.output.is_some());
        assert_eq!(a.export_blocked(), None);
        assert!(a.capture_export_snapshot().is_some());
        let r = patiocnc_core::commands::translate_selection(&mut a.doc, &one, 5.0, 0.0);
        a.command(r);
        let why = a.export_blocked().unwrap_or_default();
        assert!(why.contains("rebuild it, or keep it as it is"), "{why}");
        assert!(a.capture_export_snapshot().is_none());
        assert_eq!(
            crate::reliefgen::out_of_date(&a.ctx, a.doc.edit_ver(), a.doc.data()),
            patiocnc_core::why::relief_out_of_date(a.doc.data())
        );
        // kept as it is: export goes on
        let r = patiocnc_core::commands::regen::keep_relief_as_built(&mut a.doc);
        a.command(r);
        assert_eq!(a.export_blocked(), None);
        assert!(a.capture_export_snapshot().is_some());
        assert_eq!(
            crate::reliefgen::out_of_date(&a.ctx, a.doc.edit_ver(), a.doc.data()),
            None
        );
    }

    /// On a short screen the export window's body scrolls and its Cancel and Export… buttons stay on screen, whatever the review,
    /// the split options and the file list add up to.
    #[test]
    fn the_export_buttons_stay_on_a_short_screen() {
        fn find(
            shapes: &[egui::epaint::ClippedShape],
            text: &str,
        ) -> Option<(egui::Rect, egui::Rect)> {
            fn walk(
                s: &egui::Shape,
                clip: egui::Rect,
                text: &str,
                out: &mut Option<(egui::Rect, egui::Rect)>,
            ) {
                match s {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        *out = Some((t.galley.rect.translate(t.pos.to_vec2()), clip));
                    }
                    egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, text, out)),
                    _ => {}
                }
            }
            let mut out = None;
            shapes
                .iter()
                .for_each(|c| walk(&c.shape, c.clip_rect, text, &mut out));
            out
        }
        for sh in [640.0, 480.0] {
            let mut a = App::new(None);
            crate::audit::tx35_project(&mut a);
            a.ui.export_split = Split::PerOperation;
            a.ui.win.export = true;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1354.0, sh));
            let ctx = egui::Context::default();
            let mut last = None;
            for i in 0..10 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(f64::from(i) * 0.1),
                    ..Default::default()
                };
                last = Some(crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)));
            }
            let out = last.unwrap();
            assert!(
                find(&out.shapes, tr("Split into")).is_some(),
                "the split options are shown"
            );
            // the window as a whole stays below the program's header: its own header is not pushed under it
            let layer = crate::audit::take_notes(&ctx)
                .into_iter()
                .find(|n| n.title == tr("Export G-code"))
                .expect("the window's header")
                .layer;
            let area = ctx.memory(|m| m.area_rect(layer)).expect("the window");
            assert!(
                area.min.y >= crate::csd::dialog_bounds(&ctx).min.y - 0.5,
                "the window starts at {:.1}, under the program's header (it ends at {:.1}) on a screen {sh} high",
                area.min.y,
                crate::csd::dialog_bounds(&ctx).min.y
            );
            for label in [tr("Export…"), tr("Cancel")] {
                let (r, clip) = find(&out.shapes, label)
                    .unwrap_or_else(|| panic!("{label} is drawn at height {sh}"));
                assert!(
                    screen.contains_rect(r) && clip.contains_rect(r),
                    "{label} at {r:?} (clip {clip:?}) is not fully shown on a screen {sh} high"
                );
            }
        }
    }

    #[test]
    fn every_project_opens_the_review_before_choosing_a_file() {
        let mut a = app("outside_holes.project.json");
        a.tp.state.checks.clear();
        a.tp.state.checks_ver = a.tp.state.out_ver;
        a.export_gcode_dialog();
        assert!(a.ui.win.export);
        let n = a.doc.data().ops.len();
        if n == 1 {
            assert!(!a.can_split());
            a.ui.win.export = false;
        }
        // two operations on the same tool: still two files in the per-operation mode
        let a2 = app("two_ops_toolchange.project.json");
        assert!(a2.can_split());
    }

    #[test]
    fn the_list_names_the_files_and_adds_the_times_up() {
        let mut a = app("hardware_m0_aircut.project.json");
        let one = file_list(&a.doc, &mut a.tp, Split::One, "job");
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].0, "job.nc");
        let per = file_list(&a.doc, &mut a.tp, Split::PerOperation, "job");
        assert_eq!(per.len(), 3, "{per:?}");
        assert!(
            per[0].0.starts_with("job-1-") && per[0].0.ends_with(".nc"),
            "{per:?}"
        );
        let sum: f64 = per.iter().map(|f| f.1).sum();
        assert!(
            (sum - one[0].1).abs() < 0.05 * one[0].1.max(1.0),
            "{sum} vs {}",
            one[0].1
        );
        assert!(per.iter().all(|f| f.1 > 0.0));
    }

    #[test]
    fn the_names_in_the_list_are_the_names_that_are_written() {
        let mut a = app("hardware_m0_aircut.project.json");
        for mode in [Split::PerTool, Split::PerOperation] {
            let listed = file_list(&a.doc, &mut a.tp, mode, "job");
            let made =
                split::generate_files(a.doc.data(), patiocnc_core::Units::Metric, mode).unwrap();
            let written: Vec<String> = made
                .iter()
                .map(|f| {
                    App::split_path(std::path::Path::new("job.nc"), &f.suffix)
                        .display()
                        .to_string()
                })
                .collect();
            assert_eq!(
                listed.iter().map(|f| f.0.clone()).collect::<Vec<_>>(),
                written
            );
        }
    }

    #[test]
    fn a_split_export_writes_every_file_complete() {
        let mut a = app("hardware_m0_aircut.project.json");
        a.ui.export_split = Split::PerOperation;
        let dir = std::env::temp_dir().join(format!("patio-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        a.finish_dialog(crate::app::DlgKind::ExportGcode, dir.join("job.nc"));
        for _ in 0..200 {
            if !a.poll_export() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names.len(), 3, "{names:?} {:?}", a.ui.error);
        for n in &names {
            let t = std::fs::read_to_string(dir.join(n)).unwrap();
            assert!(t.contains("M3"), "{n} starts the spindle");
            assert!(
                !t.lines().any(|l| l.trim_start().starts_with("M0")),
                "{n} has no pause inside"
            );
            assert!(
                t.trim_end().ends_with("M2") || t.trim_end().ends_with("M30"),
                "{n} ends the program"
            );
        }
        // one file again: a single file with the chosen name
        let dir2 = dir.join("one");
        std::fs::create_dir_all(&dir2).unwrap();
        a.ui.export_split = Split::One;
        a.finish_dialog(crate::app::DlgKind::ExportGcode, dir2.join("all.nc"));
        for _ in 0..200 {
            if !a.poll_export() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(dir2.join("all.nc").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A split export makes its files from the cache the toolpath on screen came from, reports each step, and a Cancel before
    /// writing leaves no file behind; the card's Cancel says so instead of reporting a failure.
    #[test]
    fn a_split_export_reports_progress_and_cancel_writes_nothing() {
        use patiocnc_core::toolpath::Cancel;
        let mut a = app("two_ops_toolchange.project.json");
        a.ui.export_split = Split::PerOperation;
        let snap = a.capture_export_snapshot().expect("snapshot");
        let dir = std::env::temp_dir().join(format!("patio-split-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let progress = crate::app::toolpaths::ExportProgress::default();
        let steps = std::cell::RefCell::new(vec![]);
        let wake = || steps.borrow_mut().push(progress.get());
        let hits = a.tp.state.gen_cache.stats().prepare_hits;
        let done = App::run_export(
            &snap,
            &dir.join("job.nc"),
            &a.tp.state.gen_cache,
            &Cancel::new(),
            &progress,
            &wake,
        )
        .unwrap();
        assert_eq!(done.names.len(), 2);
        // each file's own operation is the operation on screen: its prepared shapes are found, not worked out again
        assert!(
            a.tp.state.gen_cache.stats().prepare_hits >= hits + 2,
            "{:?}",
            a.tp.state.gen_cache.stats()
        );
        let steps = steps.into_inner();
        assert_eq!(steps.first(), Some(&(0, 2, false)), "{steps:?}");
        assert!(
            steps.contains(&(2, 2, false)) && steps.last() == Some(&(1, 2, true)),
            "{steps:?}"
        );

        // Simulate a stale Cancel click after the worker committed to writing.
        // An existing directory blocks only the second destination.
        let partial = dir.join("partial");
        std::fs::create_dir_all(partial.join(&done.names[1])).unwrap();
        let progress = crate::app::toolpaths::ExportProgress::default();
        let cancel = Cancel::new();
        let result = App::run_export(
            &snap,
            &partial.join("job.nc"),
            &a.tp.state.gen_cache,
            &cancel,
            &progress,
            &|| {
                if progress.get() == (0, 2, true) {
                    progress.cancel(&cancel);
                }
            },
        );
        assert!(!cancel.is_cancelled());
        assert!(partial.join(&done.names[0]).is_file());
        assert!(matches!(
            result,
            Err(patiocnc_core::toolpath::GenError::Failed(_))
        ));
        let (tx, job) = crate::jobs::Job::pending();
        a.tp.export.export_job = Some(job);
        a.tp.export.export_cancel = Some(cancel);
        tx.send(result).unwrap();
        assert!(!a.poll_export());
        assert_eq!(a.ui.banner_level_now(), crate::app::Level::Error);

        let progress = crate::app::toolpaths::ExportProgress::default();
        let dir2 = dir.join("cancelled");
        std::fs::create_dir_all(&dir2).unwrap();
        let cancel = Cancel::new();
        let r = App::run_export(
            &snap,
            &dir2.join("job.nc"),
            &a.tp.state.gen_cache,
            &cancel,
            &progress,
            &|| {
                if progress.get() == (2, 2, false) {
                    progress.cancel(&cancel);
                }
            },
        );
        assert!(matches!(
            r,
            Err(patiocnc_core::toolpath::GenError::Cancelled)
        ));
        assert_eq!(
            std::fs::read_dir(&dir2).unwrap().count(),
            0,
            "nothing is written"
        );

        // what the window says when the job comes back after Cancel
        let (tx, job) = crate::jobs::Job::pending();
        a.tp.export.export_job = Some(job);
        a.tp.export.export_cancel = Some(Cancel::new());
        a.cancel_export();
        tx.send(r).unwrap();
        assert!(!a.poll_export());
        assert!(a.tp.export.export_cancel.is_none());
        assert_eq!(
            a.ui.banner_level_now(),
            crate::app::Level::Info,
            "{:?}",
            a.ui.error
        );
        assert_eq!(
            a.ui.error.as_deref(),
            Some(tr("Export cancelled: no files were written."))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pen_project_lists_and_writes_its_files_without_a_spindle() {
        let mut a = app("hardware_pen_test.project.json");
        assert!(a.can_split());
        let per = file_list(&a.doc, &mut a.tp, Split::PerOperation, "plot");
        assert_eq!(
            per.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(),
            ["plot-1-draw.nc", "plot-2-draw.nc"]
        );
        assert_eq!(
            file_list(&a.doc, &mut a.tp, Split::PerTool, "plot").len(),
            1,
            "one pen, one file"
        );
        a.ui.export_split = Split::PerOperation;
        let dir = std::env::temp_dir().join(format!("patio-pen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        a.finish_dialog(crate::app::DlgKind::ExportGcode, dir.join("plot.nc"));
        for _ in 0..200 {
            if !a.poll_export() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for n in ["plot-1-draw.nc", "plot-2-draw.nc"] {
            let t = std::fs::read_to_string(dir.join(n))
                .unwrap_or_else(|e| panic!("{n}: {e} {:?}", a.ui.error));
            assert!(
                !t.lines()
                    .any(|l| l.starts_with("M3") || l.starts_with("M5") || l.starts_with("G4")),
                "{n}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cutting_operations_do_not_offer_a_pen_and_a_draw_operation_takes_one() {
        let mut a = app("hardware_pen_test.project.json");
        assert!(a.doc.data().tools.iter().any(|t| t.shape == "pen"));
        let mut cutter = patiocnc_core::shapes::blank_project().data.tools[0].clone();
        cutter.id = "tcutter".into();
        a.edit(None, |d| {
            d.tools.push(cutter);
        });
        a.edit(None, |d| {
            d.loops.push(patiocnc_core::shapes::new_rect(
                [5.0, 5.0],
                [9.0, 9.0],
                0.0,
                None,
            ));
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        let n = a.doc.data().loops.len();
        let sel: patiocnc_core::selection::Selection =
            [a.doc.data().loops[n - 1].id].into_iter().collect();
        let _ = a.edit(None, |d| {
            patiocnc_core::shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Pocket)
        });
        let o = a.doc.data().ops.last().unwrap();
        assert_eq!(o.p.kind, patiocnc_core::opkind::OpKind::Pocket);
        assert!(
            a.doc
                .data()
                .tools
                .iter()
                .any(|t| t.id == o.p.tool && t.shape != "pen"),
            "a cutter, not the pen"
        );
    }

    #[test]
    fn the_choice_is_remembered_in_the_settings() {
        let mut a = App::new(None);
        a.ui.export_split = Split::PerTool;
        let mut p = crate::prefs::Settings::default();
        p.export_split = Some(a.ui.export_split.id().to_string());
        let j = serde_json::to_string(&p).unwrap();
        let back: crate::prefs::Settings = serde_json::from_str(&j).unwrap();
        assert_eq!(
            Split::from_id(back.export_split.as_deref().unwrap()),
            Split::PerTool
        );
        // an old settings file without the choice keeps "one file"
        let old: crate::prefs::Settings = serde_json::from_str("{}").unwrap();
        assert!(old.export_split.is_none());
    }

    #[test]
    fn the_work_coordinate_choice_reaches_the_gcode() {
        let mut a = app("outside_holes.project.json");
        assert!(a.tp.state.output.as_ref().unwrap().gcode().contains("G54"));
        a.edit(None, |d| {
            d.job.wcs = 1;
        });
        a.start_generation();
        a.finish_generation();
        let g = a.tp.state.output.as_ref().unwrap().gcode();
        assert!(
            g.contains("G55") && !g.contains("G54"),
            "{}",
            g.lines().take(8).collect::<Vec<_>>().join(" | ")
        );
    }
}
