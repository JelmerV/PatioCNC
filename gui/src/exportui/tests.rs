//! The export window: its files, names and times, and what it asks.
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
        let p = patiocnc_core::shapes::new_op_params(
            d,
            &Default::default(),
            patiocnc_core::opkind::OpKind::Relief,
        );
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
    fn find(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<(egui::Rect, egui::Rect)> {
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
        let made = split::generate_files(a.doc.data(), patiocnc_core::Units::Metric, mode).unwrap();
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

/// With several sheets each is split by itself, a sheet with one operation is one file, and the times are those of its own program.
#[test]
fn every_sheet_is_split_and_the_times_add_up() {
    use patiocnc_core::{commands::sheets as cmd, ids::ObjectId, shapes};
    let mut a = app("hardware_m0_aircut.project.json");
    let first = cmd::duplicate(&mut a.doc, ObjectId::NONE).unwrap().value.id;
    cmd::rename(&mut a.doc, first, "Copy").unwrap();
    cmd::add(&mut a.doc, first).unwrap();
    let (x, y, id) = {
        let d = a.doc.data();
        (d.sheets[1].x, d.sheets[1].y, d.ops[0].id)
    };
    a.edit(None, |d| {
        let r = shapes::new_rect([x + 20.0, y + 20.0], [x + 50.0, y + 50.0], 0.0, Some(id));
        d.loops.push(r);
        patiocnc_core::ids::normalize(d);
    });
    a.after_doc_edit();
    a.start_generation();
    a.finish_generation();
    assert_eq!(a.tp.state.parts(), 3, "{:?}", a.tp.state.gen_error);
    assert!(a.can_split());
    let whole = file_list(&a.doc, &mut a.tp, Split::One, "job");
    let per = file_list(&a.doc, &mut a.tp, Split::PerOperation, "job");
    let names: Vec<&str> = per.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(per.len(), 7, "{names:?}");
    assert_eq!(names[3], "job-sheet-2-copy-1-outside.nc");
    assert_eq!(names[6], "job-sheet-3-1-outside.nc");
    let sum = |v: &[(String, f64)]| v.iter().map(|f| f.1).sum::<f64>();
    for (files, of) in [(0..3, 0), (3..6, 1), (6..7, 2)] {
        let (got, want) = (sum(&per[files]), whole[of].1);
        assert!((got - want).abs() < 0.05 * want.max(1.0), "{got} vs {want}");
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
