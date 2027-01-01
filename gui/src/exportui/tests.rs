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
    assert_eq!(one[0].name, "job.nc");
    let per = file_list(&a.doc, &mut a.tp, Split::PerOperation, "job");
    assert_eq!(per.len(), 3, "{per:?}");
    assert!(
        per[0].name.starts_with("job-1-") && per[0].name.ends_with(".nc"),
        "{per:?}"
    );
    let one: Vec<(String, f64)> = one.into_iter().map(|f| (f.name, f.time.unwrap())).collect();
    let sum: f64 = per.iter().map(|f| f.time.unwrap()).sum();
    assert!(
        (sum - one[0].1).abs() < 0.05 * one[0].1.max(1.0),
        "{sum} vs {}",
        one[0].1
    );
    assert!(per.iter().all(|f| f.time > Some(0.0)));
}

fn stale(a: &mut App, change: impl FnOnce(&mut patiocnc_core::ProjectData)) {
    a.edit(None, change);
    assert!(a.gen_stale());
}

/// The times of a program go by the places its operations had: with the operations moved since, none is shown.
#[test]
fn an_older_program_gives_no_times_and_no_file_names() {
    let mut a = app("hardware_m0_aircut.project.json");
    a.edit(None, |d| {
        for x in [40., 90.] {
            d.loops
                .push(patiocnc_core::shapes::new_circle([x, 60.], 10., None));
            patiocnc_core::ids::normalize(d);
            let shape = d.loops.last().unwrap().id;
            patiocnc_core::shapes::add_inlay(d, &[shape].into_iter().collect());
            let n = d.ops.len();
            let (pocket, plug) = (d.ops[n - 2].id, d.ops[n - 1].id);
            let own = patiocnc_core::sheets::PlugPlace::OwnBoard;
            patiocnc_core::shapes::put_plug_on_sheet(d, pocket, plug, &own).unwrap();
        }
    });
    a.regenerate();
    let list = |a: &mut App| file_list(&a.doc, &mut a.tp, Split::One, "job");
    let plug = |l: &[File]| l[1..].iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    let made = list(&mut a);
    let names = ["job-sheet-2-plug.nc", "job-sheet-3-plug-2.nc"];
    assert_eq!(plug(&made), names);
    assert!(made.iter().all(|f| f.time > Some(0.)));
    stale(&mut a, |d| {
        let first = d.ops[0].id;
        patiocnc_core::shapes::remove_operation(d, first);
        d.sheets[0].stock.name = "Dark".into();
    });
    let old = list(&mut a);
    assert_eq!(plug(&old), ["job-sheet-2-dark.nc", "job-sheet-3-plug-2.nc"]);
    assert!(old.iter().all(|f| f.time.is_none()), "{old:?}");
    assert!(current_times(&a.doc, &mut a.tp).is_none());
    a.regenerate();
    assert!(list(&mut a).iter().all(|f| f.time > Some(0.)));
    assert!(current_times(&a.doc, &mut a.tp).is_some());
}

/// The review reads its times through the same door.
#[test]
fn the_review_shows_no_times_of_an_older_program() {
    let mut a = app("two_ops_toolchange.project.json");
    a.regenerate();
    let ctx = egui::Context::default();
    let times = |a: &mut App| {
        let (drawn, cuts) = (a.drawing_checks(), a.cuts());
        let out = crate::headless::run_ui(&ctx, Default::default(), |ui| {
            let _ = review(ui, &a.doc, &mut a.tp, &drawn, &cuts);
        });
        let rows = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        });
        rows.filter(|t| t.starts_with("1. ") || t.starts_with("2. "))
            .map(|t| t.rsplit(" · ").next().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let _ = times(&mut a);
    assert_eq!(times(&mut a), ["8 min 05 s", "23 s"]);
    stale(&mut a, |d| d.ops.swap(0, 1));
    assert_eq!(times(&mut a), ["…", "…"]);
}

/// What the review says about the post is of the machine the project has now, also between two programs.
#[test]
fn the_post_in_the_review_is_the_one_of_now() {
    let mut a = app("two_ops_toolchange.project.json");
    let ctx = egui::Context::default();
    let post = |a: &mut App, post: &str| {
        stale(a, |d| {
            d.machine.as_mut().unwrap().post = Some(format!("builtin:{post}"));
        });
        post_info(&ctx, a, false).unwrap().post_name
    };
    let (mach, marlin) = (post(&mut a, "mach"), post(&mut a, "marlin"));
    assert_ne!(mach, marlin);
    assert_eq!(post(&mut a, "mach"), mach);
}

/// The answer is kept per change of the project.
#[test]
fn whether_a_program_splits_is_asked_again_after_a_change() {
    let mut a = app("two_ops_toolchange.project.json");
    let ctx = egui::Context::default();
    assert!(can_split(&ctx, &a));
    a.edit(None, |d| d.ops.truncate(1));
    assert!(!can_split(&ctx, &a));
    a.run_action(&ctx, crate::app::actions::ActionId::Undo);
    assert!(can_split(&ctx, &a));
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
            listed.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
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
    let names: Vec<&str> = per.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(per.len(), 7, "{names:?}");
    assert_eq!(names[3], "job-sheet-2-copy-1-outside.nc");
    assert_eq!(names[6], "job-sheet-3-1-outside.nc");
    let sum = |v: &[File]| v.iter().map(|f| f.time.unwrap()).sum::<f64>();
    for (files, of) in [(0..3, 0), (3..6, 1), (6..7, 2)] {
        let (got, want) = (sum(&per[files]), whole[of].time.unwrap());
        assert!((got - want).abs() < 0.05 * want.max(1.0), "{got} vs {want}");
    }
}

#[test]
fn a_split_export_writes_every_file_complete() {
    let mut a = app("hardware_m0_aircut.project.json");
    a.ui.export_split = Split::PerOperation;
    let dir = std::env::temp_dir().join(format!("patio-split-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    a.export_to(dir.join("job.nc"));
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
    a.export_to(dir2.join("all.nc"));
    for _ in 0..200 {
        if !a.poll_export() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(dir2.join("all.nc").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// What some of the files warn of is said once, with their names, beside what every split asks for.
#[test]
fn a_warning_of_a_split_file_names_the_file() {
    use patiocnc_core::toolpath::NoteLevel;
    let mut a = app("hardware_m0_aircut.project.json");
    let through = a.doc.data().stock.t + 0.4;
    a.edit(None, |d| d.ops[0].p.depth = through);
    a.regenerate();
    let mut snap = a.capture_export_snapshot().expect("snapshot");
    snap.split = Split::PerOperation;
    // the one program did not say it
    (std::sync::Arc::make_mut(&mut snap.parts[0].output).notes)
        .retain(|n| n.level != NoteLevel::Warning);
    let dir = std::env::temp_dir().join(format!("patio-split-warns-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    a.tp.export.export_snap = Some(snap);
    a.finish_dialog(crate::app::DlgKind::ExportGcode, dir.join("job.nc"));
    while a.poll_export() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let _ = std::fs::remove_dir_all(&dir);
    let said = a.ui.error.as_ref().expect("a message");
    let text = format!("{said:?}");
    assert!(text.contains("check the note at its top"), "{text}");
    assert!(text.contains(".nc: Operation 1: the depth ("), "{text}");
    assert_eq!(
        text.matches("more than the stock is thick").count(),
        1,
        "{text}"
    );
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
    // the first file, which was ready, is not left without the second
    assert!(!partial.join(&done.names[0]).exists());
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
        per.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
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
    a.export_to(dir.join("plot.nc"));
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

/// The files add up to the job's time: a plug on a sheet of its own is in that sheet's file and not in the first one as well.
#[test]
fn a_plug_on_its_own_sheet_is_counted_once() {
    let mut a = app("two_ops_toolchange.project.json");
    a.edit(None, |d| {
        d.loops
            .push(patiocnc_core::shapes::new_circle([60., 60.], 10., None));
        patiocnc_core::ids::normalize(d);
        let shape = d.loops.last().unwrap().id;
        patiocnc_core::shapes::add_inlay(d, &[shape].into_iter().collect());
        let n = d.ops.len();
        let (pocket, plug) = (d.ops[n - 2].id, d.ops[n - 1].id);
        let own = patiocnc_core::sheets::PlugPlace::OwnBoard;
        patiocnc_core::shapes::put_plug_on_sheet(d, pocket, plug, &own).unwrap();
    });
    a.regenerate();
    let (n, job) = (a.doc.data().ops.len(), &mut a.tp);
    let t = job.total_timing(n).unwrap();
    let whole = t.ops.iter().map(|o| o.total()).sum::<f64>() + t.waits;
    for mode in [Split::One, Split::PerOperation, Split::PerTool] {
        let files = file_list(&a.doc, &mut a.tp, mode, "job");
        assert!(files.last().unwrap().name.contains("plug"), "{files:?}");
        let sum: f64 = files.iter().map(|f| f.time.unwrap()).sum();
        assert!(sum <= whole + 1e-9, "{mode:?}: {sum} of {whole}, {files:?}");
        assert!(sum > 0.95 * whole, "{mode:?}: {sum} of {whole}, {files:?}");
        if mode == Split::One {
            assert!((sum - whole).abs() < 1e-9, "{sum} of {whole}");
        }
    }
}

/// Another file dialog is open: the export window stays, and says why no file is asked for.
#[test]
fn export_waits_for_another_file_dialog() {
    let mut a = app("two_ops_toolchange.project.json");
    a.finish_checks();
    a.ui.win.export = true;
    a.ui.export_ack = Some(a.checks_key());
    a.save_as_dialog();
    assert!(a.ui.dlg.is_some());
    a.export_from_window();
    assert!(a.ui.win.export, "the window is still there");
    let said = a.ui.error.clone().unwrap_or_default();
    assert!(said.contains("another file dialog is open"), "{said}");
    assert!(a.tp.export.export_snap.is_none());
}

#[test]
fn split_returns_are_checked_before_any_file_is_written() {
    split_returns(false);
}

/// The files of a sheet are held to its own clamps, where that sheet lies.
#[test]
fn split_returns_of_another_sheet_are_checked_by_that_sheet() {
    split_returns(true);
}

/// Two lines around a clamp, on the first sheet or on the `second`: each file alone goes home over the clamp.
fn split_returns(second: bool) {
    use patiocnc_core::{
        ids::ObjectId,
        model::{Clamp, Sheet},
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
        if second {
            let (x, y) = (d.stock.w + 50., 20.);
            for l in &mut d.loops {
                shapes::translate(l, x, y);
            }
            d.sheets.push(Sheet {
                id: ObjectId::from_wire(9000),
                x,
                y,
                stock: d.stock.clone(),
                clamps: Some(std::mem::take(&mut d.clamps)),
            });
        }
        patiocnc_core::ids::normalize(d);
    });
    a.start_generation();
    a.finish_generation();
    let mut snap = a.capture_export_snapshot().unwrap();
    let whole = patiocnc_core::checks::obstructions(&snap.parts[0].data, &snap.parts[0].output);
    assert!(whole.is_empty(), "{whole:?}");
    let dir = std::env::temp_dir().join(format!(
        "patio-clamped-split-{second}-{}",
        std::process::id()
    ));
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
        let name = if second { "job-sheet-2-1-" } else { "job-1-" };
        assert!(note.text.contains(name), "{note:?}");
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
    let whole = patiocnc_core::checks::obstructions(&snap.parts[0].data, &snap.parts[0].output);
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

/// The project of the test three times on sheets of its own (the second is named), and a sheet that nothing is cut from.
pub(super) fn sheets() -> App {
    use patiocnc_core::{commands::sheets as cmd, ids::ObjectId};
    let mut a = app("hardware_m0_aircut.project.json");
    let second = cmd::duplicate(&mut a.doc, ObjectId::NONE).unwrap().value.id;
    cmd::rename(&mut a.doc, second, "Copy").unwrap();
    cmd::duplicate(&mut a.doc, ObjectId::NONE).unwrap();
    cmd::add(&mut a.doc, ObjectId::NONE).unwrap();
    a.after_doc_edit();
    a.regenerate();
    a.finish_checks();
    assert_eq!(a.tp.state.parts(), 3, "{:?}", a.tp.state.gen_error);
    a
}

/// All sheets but these have their tick.
fn untick(a: &mut App, sheets: impl IntoIterator<Item = patiocnc_core::ids::ObjectId>) {
    a.ui.export_ticks = Default::default();
    for id in sheets {
        a.ui.export_ticks.set(a.doc.data(), id, false);
    }
}

/// An export that cannot write one of its files leaves the folder as it was, and says which file.
#[test]
fn an_export_that_fails_half_way_changes_no_file() {
    let mut a = sheets();
    let dir = std::env::temp_dir().join(format!("patio-half-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("job-sheet-2-copy.nc")).unwrap();
    std::fs::write(dir.join("job-sheet-1.nc"), "old").unwrap();
    a.export_to(dir.join("job.nc"));
    while a.poll_export() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let said = a.ui.error.clone().expect("a message");
    assert!(
        said.contains("job-sheet-2-copy.nc") && said.contains("No file was written or changed"),
        "{said}"
    );
    let old = std::fs::read_to_string(dir.join("job-sheet-1.nc")).unwrap();
    assert_eq!(
        (old.as_str(), std::fs::read_dir(&dir).unwrap().count()),
        ("old", 2)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What an export to an empty folder writes, by name.
pub(super) fn written(a: &mut App, dir: &str) -> std::collections::BTreeMap<String, String> {
    let dir = std::env::temp_dir().join(format!("patio-{dir}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    a.export_to(dir.join("job.nc"));
    while a.poll_export() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let files = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap());
    let out = files
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(e.path()).unwrap())
        })
        .collect();
    std::fs::remove_dir_all(&dir).unwrap();
    out
}

/// The files of the ticked sheets, the same as in an export of all sheets, and no other. The message names what was left out.
#[test]
fn only_the_ticked_sheets_are_written() {
    let mut a = sheets();
    let ids: Vec<_> = patiocnc_core::sheets::all(a.doc.data())
        .iter()
        .map(|s| s.id)
        .collect();
    let names = |a: &App, k: usize| patiocnc_core::sheets::numbered(a.doc.data(), k);
    for mode in [Split::One, Split::PerTool, Split::PerOperation] {
        a.ui.export_split = mode;
        a.ui.export_ticks = Default::default();
        let all = written(&mut a, "ticked-all");
        let listed = file_list(&a.doc, &mut a.tp, mode, "job");
        assert_eq!(all.len(), listed.len(), "{mode:?}");
        let said = a.ui.error.clone().unwrap_or_default();
        assert!(!said.contains("Not exported"), "{said}");
        for skip in [vec![0], vec![1], vec![0, 2], vec![1, 2]] {
            untick(&mut a, skip.iter().map(|k| ids[*k]));
            let some = written(&mut a, "ticked-some");
            let want: std::collections::BTreeMap<_, _> = (listed.iter())
                .filter(|f| !skip.contains(&f.sheet))
                .map(|f| (f.name.clone(), all[&f.name].clone()))
                .collect();
            assert!(!want.is_empty() && some == want, "{mode:?} {skip:?}");
            let left: Vec<_> = skip.iter().map(|k| names(&a, *k)).collect();
            let said = a.ui.error.clone().expect("a message");
            let tail = format!("Not exported: {}.", left.join(", "));
            assert!(said.contains(&tail), "{said}");
        }
    }
}

/// One whole program says that it was saved, and under which name.
#[test]
fn one_program_says_that_it_was_saved() {
    let mut a = app("hardware_m0_aircut.project.json");
    a.regenerate();
    a.finish_checks();
    let files = written(&mut a, "one-program");
    assert_eq!(files.len(), 1, "{:?}", files.keys());
    let said = a.ui.error.clone().expect("a message");
    assert!(said.starts_with("Saved job"), "{said}");
    assert_eq!(a.banner_level_now(), crate::app::Level::Info);
}

/// A split that writes one file says so in the singular.
#[test]
fn one_file_of_a_split_is_one_file() {
    let mut a = sheets();
    let second = patiocnc_core::sheets::all(a.doc.data())[1].rect();
    a.edit(None, |d| {
        let op = d.ops[0].id;
        d.loops.retain(|l| {
            let b = patiocnc_core::shapes::bbox(l).unwrap();
            b[0] < second[0] || b[0] > second[2] || l.uses_operation(op)
        });
    });
    a.regenerate();
    a.finish_checks();
    let ids: Vec<_> = (patiocnc_core::sheets::all(a.doc.data()).iter())
        .map(|s| s.id)
        .collect();
    untick(&mut a, [ids[0], ids[2]]);
    a.ui.export_split = Split::PerOperation;
    let files = written(&mut a, "one-of-a-split");
    assert_eq!(files.len(), 1, "{:?}", files.keys());
    let said = a.ui.error.clone().expect("a message");
    assert!(said.starts_with("Saved job-sheet-2-copy"), "{said}");
}

/// Without a tick there is nothing to export, and the ticks are back when the window opens again.
#[test]
fn an_export_of_no_sheet_says_to_tick_one() {
    let mut a = sheets();
    let open = |a: &mut App| {
        a.export_gcode_dialog();
        if a.ui.win.export_warn {
            a.go_on_exporting();
        }
        assert!(a.ui.win.export);
    };
    open(&mut a);
    assert!(!a.none_ticked() && a.capture_export_snapshot().is_some());
    let parts = a.tp.state.first.iter().chain(&a.tp.state.others);
    let ids: Vec<_> = parts.map(|p| p.id).collect();
    untick(&mut a, ids);
    assert!(a.none_ticked() && a.capture_export_snapshot().is_none());
    a.ui.export_ack = Some(a.checks_key());
    a.export_from_window();
    let said = a.ui.error.clone().expect("a message");
    assert!(said.contains(tr(crate::app::NONE_TICKED)), "{said}");
    assert!(a.ui.dlg.is_none() && a.tp.export.export_snap.is_none());
    a.ui.win.export = false;
    open(&mut a);
    assert!(!a.none_ticked() && a.capture_export_snapshot().unwrap().left_out.is_empty());
}

/// The texts of the export window, drawn a few times.
pub(super) fn drawn(a: &mut App) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let mut texts = vec![];
    for _ in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1354.0, 1600.0),
            )),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| window(ui.ctx(), a));
        texts.clear();
        out.shapes.iter().for_each(|c| walk(&c.shape, &mut texts));
    }
    texts
}

/// Each sheet has a tick over its files; one that is not ticked is no longer in the count and the total. With one sheet the window
/// has nothing about sheets.
#[test]
fn the_window_lists_the_files_under_their_sheets() {
    let mut a = sheets();
    a.ui.win.export = true;
    let has = |said: &[String], t: &str| said.iter().any(|s| s == t);
    let stem = a.file_stem("output");
    let files = file_list(&a.doc, &mut a.tp, Split::One, &stem);
    let said = drawn(&mut a);
    assert!(
        has(&said, "3 files") && has(&said, tr("nothing is cut")),
        "{said:?}"
    );
    assert!(files.iter().all(|f| has(&said, &f.name)), "{said:?}");
    let time = |f: &[File]| fmt_time(f.iter().map(|f| f.time.unwrap()).sum());
    assert!(has(&said, &time(&files)), "{said:?}");
    let second = a.tp.state.others[0].id;
    untick(&mut a, [second]);
    let said = drawn(&mut a);
    assert!(has(&said, "2 files") && has(&said, tr("not exported")));
    assert!(!has(&said, &files[1].name), "{said:?}");
    assert!(has(
        &said,
        &fmt_time(files[0].time.unwrap() + files[2].time.unwrap())
    ));

    let mut one = app("hardware_m0_aircut.project.json");
    one.finish_checks();
    one.ui.win.export = true;
    let said = drawn(&mut one);
    assert!(has(&said, tr("File")), "{said:?}");
    assert!(
        !said
            .iter()
            .any(|s| s.contains("Sheet") || s.contains("sheet")),
        "{said:?}"
    );
}
