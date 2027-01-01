//! Every way a job leaves the app holds the whole job, whatever the group editor is doing: findings 1 and 2 of the test of the
//! groups and layers sprint (PR 277), which `main` had for Parts.
//!
//! The project is the report's: a loose square with an outside profile, and two rectangles with a pocket, made into a Part.
use crate::app::{App, DlgKind, Step};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::split::Split;
use patiocnc_core::{shapes, Units};
use std::path::{Path, PathBuf};

/// The report's project A, in Design with its toolpath on hand; the instance of the Part.
fn project_a() -> (App, ObjectId) {
    let mut a = App::new(None);
    a.ui.imperial = false;
    a.ui.step = Step::Design;
    a.edit(None, |d| {
        (d.stock.w, d.stock.h, d.stock.t) = (400.0, 250.0, 12.0);
        d.loops.clear();
        d.ops.clear();
        for (p, q) in [
            ([30.0, 30.0], [70.0, 70.0]),
            ([120.0, 30.0], [160.0, 70.0]),
            ([200.0, 40.0], [250.0, 60.0]),
        ] {
            d.loops.push(shapes::new_rect(p, q, 0.0, None));
        }
        patiocnc_core::ids::normalize(d);
        let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(d, &Selection::from([ids[0]]), OpKind::Outside);
        shapes::add_operation(d, &Selection::from([ids[1], ids[2]]), OpKind::Pocket);
    });
    let pocketed = a.doc.data().loops[1..].iter().map(|l| l.id).collect();
    a.doc.set_selection(pocketed);
    a.make_part_from_selection();
    let part = a.selected_instance().unwrap();
    settle(&mut a);
    assert_eq!(cut_by(&a), [true, true]);
    (a, part)
}

/// What a pause does: the toolpath a change asked for is made and checked. Nothing when nothing was asked for, however wrong the
/// program on hand is.
fn settle(a: &mut App) {
    if a.tp.state.gen_pending {
        a.start_generation();
    }
    a.finish_generation();
    a.finish_checks();
    assert!(!a.gen_stale());
}

/// Which of the two operations the program on hand cuts.
fn cut_by(a: &App) -> [bool; 2] {
    let out = a.tp.state.output.as_ref().expect("a program");
    [0, 1].map(|op| out.moves.iter().any(|m| m.op == op && m.cut))
}

/// Moves the drawing of the open Part.
fn nudge_all(a: &mut App, dx: f64, dy: f64) {
    let all: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
    a.doc.set_selection(all);
    a.nudge(dx, dy);
}

/// The program of a project, made on its own.
fn program(d: &ProjectData) -> String {
    let made = patiocnc_core::sheets::generate(d, Units::Metric).unwrap();
    assert_eq!(made.len(), 1);
    made[0].out.program_text()
}

/// A fresh, empty folder for one test.
fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("patio-part-export-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// File → Export G-code…, a pause, then Export… and a name: the text of each file written, by name.
fn export(a: &mut App, dir: &Path) -> Vec<(String, String)> {
    a.export_gcode_dialog();
    assert!(a.ui.win.export || a.ui.win.export_warn, "a window opened");
    settle(a);
    write(a, dir)
}

/// What the export window's Export… button and the file dialog do.
fn write(a: &mut App, dir: &Path) -> Vec<(String, String)> {
    a.tp.export.export_snap = a.capture_export_snapshot();
    a.ui.win.export = false;
    a.finish_dialog(DlgKind::ExportGcode, dir.join("job.nc"));
    while a.poll_export() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut files: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap())
        .map(|e| {
            let text = std::fs::read_to_string(e.path()).unwrap();
            (e.file_name().to_string_lossy().into_owned(), text)
        })
        .collect();
    files.sort();
    std::fs::remove_dir_all(dir).unwrap();
    files
}

#[track_caller]
fn assert_whole(a: &App, files: &[(String, String)]) {
    let lines = |t: &str| t.lines().count();
    let want = program(a.doc.data());
    assert_eq!(files.len(), 1);
    assert!(
        files[0].1 == want,
        "the file has {} lines, the whole job {}",
        lines(&files[0].1),
        lines(&want)
    );
    assert_eq!(cut_by(a), [true, true]);
}

/// Finding 1: an edit undone in the editor leaves no step, and the program of the editor stayed.
#[test]
fn export_after_an_undone_part_edit_holds_the_whole_job() {
    for turned in [0.0, 33.0] {
        let (mut a, part) = project_a();
        a.doc.set_selection(Selection::from([part]));
        a.rotate_selection_by(turned);
        settle(&mut a);
        let before = a.doc.data().parts.clone();
        a.enter_part_edit(part);
        nudge_all(&mut a, 1.0, 0.0);
        a.do_undo_drawing();
        settle(&mut a);
        let made = a.tp.state.out_from.clone().unwrap();
        assert_eq!(made.parts, before, "to the last digit, turned {turned}");
        assert!(a.finish_part_edit());
        settle(&mut a);
        let files = export(&mut a, &temp("undone"));
        assert_whole(&a, &files);
    }
}

/// Finding 1 too: what the editor does not write back (the stock, a live array) was in the program all the same.
#[test]
fn export_after_the_editor_dropped_a_change_is_of_the_project() {
    type Edit = fn(&mut App);
    let edits: [(&str, Edit); 2] = [
        ("stock", |a| {
            a.edit(None, |d| d.stock.t = 18.0);
        }),
        ("array", |a| {
            let one = a.doc.data().loops[0].id;
            a.doc.set_selection(Selection::from([one]));
            a.tools.array.cols = 1.0;
            a.tools.array.rows = 3.0;
            a.tools.array.gap_y = 5.0;
            a.tools.array.virtual_array = true;
            a.tools.array.editing = None;
            assert!(a.array_selection().is_none());
            assert_eq!(a.doc.data().arrays.len(), 1);
        }),
    ];
    for (name, change) in edits {
        let (mut a, part) = project_a();
        a.enter_part_edit(part);
        change(&mut a);
        settle(&mut a);
        assert!(a.finish_part_edit());
        settle(&mut a);
        let files = export(&mut a, &temp(name));
        assert_whole(&a, &files);
    }
}

/// The tool library and the machine list are the project's, also with the editor open: a cutter or a machine changed there is in the
/// program of the editor and in the one after Done. Without a Part edit, and with one.
#[test]
fn a_cutter_or_machine_changed_in_the_part_editor_is_in_the_program() {
    for edited in [false, true] {
        let (mut a, part) = project_a();
        let old = program(a.doc.data());
        a.enter_part_edit(part);
        if edited {
            nudge_all(&mut a, 0.0, 20.0);
        }
        let mut tools = a.doc.data().tools.clone();
        let used = a.doc.data().ops[1].p.tool.clone();
        tools.iter_mut().find(|t| t.id == used).unwrap().dia /= 2.0;
        a.doc.sync_tools(tools.clone(), false);
        let mut machine = a.doc.data().machine.clone().unwrap_or_default();
        machine.name = "Another".into();
        machine.safe = Some(17.0);
        let set = patiocnc_core::commands::project::set_machine(&mut a.doc, &machine);
        a.command(set);
        a.tp.state.gen_pending = true;
        settle(&mut a);
        let shown = a.tp.state.output.clone().unwrap().program_text();
        let files = export(
            &mut a,
            &temp(if edited { "library-edited" } else { "library" }),
        );
        assert_whole(&a, &files);
        let d = a.doc.data();
        assert_eq!(d.tools, tools);
        assert_eq!(d.machine.as_ref().map(|m| m.name.as_str()), Some("Another"));
        assert_eq!(d.job.safe, 17.0);
        assert!(a.doc.dirty());
        assert_eq!(shown, files[0].1, "the editor showed what is exported");
        assert_ne!(old, shown);
    }
}

/// A Part turned and mirrored, with a manual tab, and one placed by a live array: the editor's program is the one after Done.
#[test]
fn a_turned_part_with_tabs_and_a_live_array_is_whole_in_the_editor() {
    for array in [false, true] {
        let (mut a, part) = project_a();
        a.doc.set_selection(Selection::from([part]));
        if array {
            a.tools.array.cols = 1.0;
            a.tools.array.rows = 2.0;
            a.tools.array.gap_y = 15.0;
            a.tools.array.virtual_array = true;
            a.tools.array.editing = None;
            assert!(a.array_selection().is_none());
        } else {
            a.edit(None, |d| {
                d.instances[0].mirror = true;
                d.instances[0].rot_deg = 33.0;
                let shape = d.parts[0].loops[0].clone();
                // the pocket becomes an outside profile, which has tabs
                d.ops[1].p.kind = OpKind::Outside;
                d.ops[1].p.tabs = true;
                d.ops[1].p.tab_pts = Some(vec![]);
                d.parts[0].tabs.push(patiocnc_core::model::PartTabPt {
                    op: d.ops[1].id,
                    s: shape.id,
                    x: shape.pts[0] as f64 / shapes::S,
                    y: shape.pts[1] as f64 / shapes::S,
                });
            });
        }
        settle(&mut a);
        let old = program(a.doc.data());
        a.enter_part_edit(part);
        nudge_all(&mut a, 0.0, 5.0);
        settle(&mut a);
        let shown = a.tp.state.output.clone().unwrap().program_text();
        let files = export(&mut a, &temp(if array { "array-kept" } else { "turned" }));
        assert_whole(&a, &files);
        assert_eq!(shown, files[0].1);
        assert_ne!(old, shown);
        assert_eq!(a.doc.data().parts[0].tabs.len(), usize::from(!array));
    }
}

/// Finding 2: Export while the editor is open.
#[test]
fn export_from_the_part_editor_holds_the_whole_job() {
    let (mut a, part) = project_a();
    a.enter_part_edit(part);
    nudge_all(&mut a, 0.0, 20.0);
    settle(&mut a);
    let files = export(&mut a, &temp("open"));
    assert_whole(&a, &files);
    assert!(
        !a.part_editing(),
        "Export closes the editor and keeps its changes, as Save does"
    );
    assert_eq!(a.doc.data().instances.len(), 1);
}

/// An edit Done cannot write back is refused with a message and stays in the editor, whatever was to come after it: a curve the Part
/// has room for, in a project whose curves are at the limit of what a file can hold.
#[test]
fn a_part_edit_that_is_refused_stays_open_and_the_program_is_the_project() {
    use crate::app::Action;
    use patiocnc_core::commands::curves::add_contour;
    // a circle of 100 m radius turned 24 times: about 240,000 points
    let mut coil = patiocnc_core::curve::Contour::new([0.0, 0.0]);
    for _ in 0..24 {
        coil = coil.arc([200_000.0, 0.0], 1.0).arc([0.0, 0.0], 1.0);
    }
    let coil = coil.close().unwrap();
    let (mut a, part) = project_a();
    while add_contour(&mut a.doc, coil.clone()).is_ok() {}
    a.after_doc_edit();
    let whole = a.doc.data().clone();
    let dir = temp("refused");
    let file = dir.join("job.patio");
    assert!(a.write_project(&file.display().to_string()));
    let saved = std::fs::read(&file).unwrap();
    a.enter_part_edit(part);
    add_contour(&mut a.doc, coil).unwrap();
    a.after_doc_edit();
    let drawn = a.doc.data().clone();
    settle(&mut a);
    assert_eq!(cut_by(&a), [true, true]);
    type Leave = fn(&mut App);
    let ways: [(&str, Leave); 10] = [
        ("Done", |a| assert!(!a.finish_part_edit())),
        ("leaving Design", |a| {
            a.ui.step = Step::Operations;
            a.part_edit_guard();
        }),
        ("Save", |a| a.save()),
        ("Save as", |a| a.save_as_dialog()),
        ("a Save dialog answered late", |a| {
            let path = a.doc.path().to_string();
            a.finish_dialog(DlgKind::SaveAs, path.into());
        }),
        ("Export G-code", |a| a.export_gcode_dialog()),
        ("the setup sheet", |a| a.setup_sheet_dialog()),
        ("Export drawing", |a| {
            a.export_drawing_dialog(patiocnc_core::drawing_export::Format::Dxf, false)
        }),
        ("Save in the question before quitting", |a| {
            a.save_then(Action::Quit)
        }),
        ("Save and quit", |a| {
            a.request(Action::Quit);
            assert!(a.ui.pending.is_some(), "it asks what to do with the edits");
            a.save();
        }),
    ];
    for (name, leave) in ways {
        a.ui.error = None;
        leave(&mut a);
        assert!(a.part_editing() && a.ui.step == Step::Design, "{name}");
        assert!(*a.doc.data() == drawn, "{name}");
        let said = a.ui.error.clone().unwrap_or_default();
        assert!(said.contains("The group was not changed"), "{name}: {said}");
        assert!(said.contains("Undo the ones that caused this"), "{name}");
        assert!(a.ui.dlg.is_none() && !a.ui.win.export && !a.ui.win.export_warn);
        assert!(a.ui.pending.is_none() && a.ui.after_save.is_none() && !a.ui.want_quit);
        assert!(std::fs::read(&file).unwrap() == saved, "{name}");
    }
    // the program on hand is the project's, without the edit
    assert!(*a.whole_job() == whole);
    a.do_undo_drawing();
    settle(&mut a);
    assert!(a.ui.error.is_some());
    let files = export(&mut a, &temp("refused-undone"));
    let said = a.ui.error.as_deref().unwrap_or_default();
    assert!(said.starts_with("Saved "), "the refusal is over: {said}");
    assert_whole(&a, &files);
    assert!(!a.part_editing());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Nor does another machine chosen meanwhile, with the safe height it brings.
#[test]
fn a_machine_changed_in_an_untouched_part_editor_does_not_write_the_part() {
    let (mut a, part) = project_a();
    let steps = a.doc.history().undo_len();
    a.enter_part_edit(part);
    let mut machine = a.doc.data().machine.clone().unwrap_or_default();
    machine.name = "Another".into();
    machine.safe = Some(17.0);
    assert!(a.doc.sync_machine(&machine, None, false));
    assert!(a.finish_part_edit());
    assert_eq!(a.doc.data().job.safe, 17.0);
    assert!(a.doc.history().undo_len() <= steps, "no step for the Part");
}

/// Discard gives up edits that were refused: the editor goes with them.
#[test]
fn discarding_leaves_the_part_editor() {
    let (mut a, part) = project_a();
    a.enter_part_edit(part);
    a.perform(crate::app::Action::New);
    assert!(!a.part_editing());
    assert!(a.doc.data().loops.is_empty());
}

/// A change of what is not the Part's is an edit too, whatever field it is in. It is one step, or none where the same change on the
/// project itself makes none (which operations are hidden).
#[test]
fn done_keeps_an_edit_of_the_project_alone() {
    type Edit = fn(&mut ProjectData);
    let edits: [(&str, Edit); 5] = [
        ("stock", |d| d.stock.t = 18.0),
        ("notes", |d| d.notes = "Oak".into()),
        ("job", |d| d.job.wcs = 2),
        ("clamps", |d| {
            d.clamps.push(patiocnc_core::model::Clamp {
                x: 1.0,
                y: 1.0,
                w: 20.0,
                h: 10.0,
                height: 20.0,
            })
        }),
        ("hidden operations", |d| d.hidden_ops = vec![d.ops[0].id]),
    ];
    for (name, change) in edits {
        let (mut a, part) = project_a();
        let mut want = a.doc.data().clone();
        change(&mut want);
        let steps = a.doc.history().undo_len();
        let (mut direct, _) = project_a();
        let direct_before = direct.doc.history().undo_len();
        direct.edit(None, change);
        let made = direct.doc.history().undo_len() - direct_before;
        assert_eq!(made, usize::from(name != "hidden operations"), "{name}");
        a.enter_part_edit(part);
        a.edit(None, change);
        let whole = a.whole_job().into_owned();
        assert!(a.finish_part_edit());
        assert!(*a.doc.data() == want, "{name}");
        assert!(whole == want, "{name}");
        assert_eq!(a.doc.history().undo_len(), steps + made, "{name}");
    }
}

/// The toolpath in the editor is made from exactly what Done then writes: a group and live arrays made there, and the stock.
#[test]
fn the_whole_job_is_what_done_writes() {
    for (turned, mirror) in [(0.0, false), (90.0, true), (33.0, false), (33.0, true)] {
        let (mut a, part) = project_a();
        a.edit(None, |d| {
            (d.instances[0].rot_deg, d.instances[0].mirror) = (turned, mirror);
        });
        a.enter_part_edit(part);
        a.edit(None, |d| {
            let [one, two] = [d.loops[0].id, d.loops[1].id];
            let inner = patiocnc_core::parts::make_part(d, &[two].into(), "").unwrap();
            for id in [one, inner] {
                let grid = patiocnc_core::model::GridArray {
                    cols: 1,
                    rows: 2,
                    sy: 5.0,
                    ..Default::default()
                };
                patiocnc_core::arrays::create_for(d, &[id].into(), grid);
            }
            d.stock.t = 15.0;
        });
        let whole = a.whole_job().into_owned();
        settle(&mut a);
        let shown = a.tp.state.output.clone().unwrap().program_text();
        assert!(a.finish_part_edit());
        let done = a.doc.data();
        assert!(whole == *done, "{turned} {mirror}");
        assert_eq!(
            done.parts.iter().map(|p| p.children.len()).sum::<usize>(),
            2
        );
        assert_eq!(patiocnc_core::expand::cutting(done).loops.len(), 5);
        assert_eq!(done.stock.t, 15.0);
        assert_eq!(shown, program(done));
    }
}

/// The export window may stay open while the drawing is edited; opening a Part puts it away, and its next opening is of the project.
#[test]
fn an_export_window_left_open_never_exports_one_part() {
    let (mut a, part) = project_a();
    a.export_gcode_dialog();
    a.ui.win.export = true;
    a.enter_part_edit(part);
    assert!(!a.ui.win.export);
    nudge_all(&mut a, 0.0, 20.0);
    settle(&mut a);
    // even a snapshot taken with the editor open is of the whole job
    let files = write(&mut a, &temp("window"));
    assert!(a.finish_part_edit());
    assert_whole(&a, &files);
}

/// One file per operation: every operation has its file, each as the project makes it.
#[test]
fn a_split_export_from_the_part_editor_has_a_file_for_every_operation() {
    for undone in [false, true] {
        let (mut a, part) = project_a();
        a.ui.export_split = Split::PerOperation;
        a.enter_part_edit(part);
        nudge_all(&mut a, 0.0, 20.0);
        if undone {
            a.do_undo_drawing();
        }
        settle(&mut a);
        if undone {
            assert!(a.finish_part_edit());
        }
        let files = export(&mut a, &temp(if undone { "split-undone" } else { "split" }));
        assert_eq!(a.ui.export_split, Split::PerOperation, "the choice stays");
        let want: Vec<(String, String)> =
            patiocnc_core::split::generate_files(a.doc.data(), Units::Metric, Split::PerOperation)
                .unwrap()
                .into_iter()
                .map(|f| (format!("job{}.nc", f.suffix), f.out.program_text()))
                .collect();
        assert_eq!(want.len(), 2);
        assert!(files == want, "{:?}", files.iter().map(|f| &f.0));
    }
}

/// While the editor is open the toolpath on screen, its warnings, its times and its G-code are the whole job's, with the Part as
/// edited so far; only the operation of the edited shapes is out of date after an edit.
#[test]
fn the_preview_checks_and_times_in_the_part_editor_are_of_the_whole_job() {
    let (mut a, part) = project_a();
    // the loose profile gives a warning, so a check of the Part alone would lose it
    let t = a.doc.data().stock.t;
    a.edit(None, |d| d.ops[0].p.depth = t + 2.0);
    settle(&mut a);
    let warned = |a: &App| {
        a.tp.state
            .checks
            .findings()
            .filter(|f| f.op == Some(0))
            .count()
    };
    let before = warned(&a);
    assert!(before > 0);
    a.enter_part_edit(part);
    assert_eq!(a.stale_ops(), None, "opening the editor changes nothing");
    nudge_all(&mut a, 0.0, 20.0);
    assert_eq!(a.stale_ops(), Some([1].into()));
    settle(&mut a);
    assert!(a.part_editing());
    assert_eq!(cut_by(&a), [true, true]);
    assert_eq!(warned(&a), before);
    let shown = a.tp.state.output.clone().unwrap();
    let times = crate::timeui::total_timing(&mut a.tp, &a.doc).unwrap();
    assert!(times.ops.iter().all(|o| o.cut > 0.0), "{times:?}");
    // the 3D preview and the setup sheet read the project the toolpath was made from
    let made = a.tp.state.out_from.clone().unwrap();
    assert!(a.finish_part_edit());
    assert_eq!(made.loops, a.doc.data().loops);
    assert_eq!(made.parts, a.doc.data().parts);
    assert_eq!(made.instances, a.doc.data().instances);
    assert_eq!(shown.program_text(), program(a.doc.data()));
}

/// The setup sheet closes the editor; its page names both operations with their shapes.
#[test]
fn the_setup_sheet_from_the_part_editor_is_of_the_whole_job() {
    let (mut a, part) = project_a();
    a.enter_part_edit(part);
    nudge_all(&mut a, 0.0, 20.0);
    settle(&mut a);
    a.setup_sheet_dialog();
    assert!(!a.part_editing());
    assert!(
        a.ui.dlg.is_none(),
        "the toolpath of the project comes first"
    );
    settle(&mut a);
    a.ui.export_split = Split::One;
    let snap = a.capture_export_snapshot().unwrap();
    assert_eq!(snap.data.loops, a.doc.data().loops);
    assert_eq!(snap.data.parts, a.doc.data().parts);
    assert_eq!(cut_by(&a), [true, true]);
}

/// Export drawing from the editor: the loose shape and the Part as edited. Export selection stays the shapes selected in it.
#[test]
fn export_drawing_from_the_part_editor_holds_every_shape() {
    use patiocnc_core::drawing_export::{encode, Format};
    let boxes = |d: &ProjectData, sel: Option<&Selection>| {
        let dxf = encode(d, sel, Format::Dxf).unwrap();
        let made = patiocnc_core::dxf::import(dxf.as_bytes()).unwrap().loops;
        made.iter()
            .map(|l| shapes::bbox(l).unwrap()[1].round())
            .collect::<Vec<_>>()
    };
    let (mut a, part) = project_a();
    a.enter_part_edit(part);
    nudge_all(&mut a, 0.0, 20.0);
    let one = a.doc.data().loops[0].id;
    a.doc.set_selection(Selection::from([one]));
    let (d, sel) = a.drawing_to_export(true).unwrap();
    assert!(a.part_editing());
    assert_eq!(boxes(&d, sel.as_ref()), [50.0]);
    let (d, sel) = a.drawing_to_export(false).unwrap();
    assert!(!a.part_editing() && sel.is_none());
    assert_eq!(boxes(&d, None), [30.0, 50.0, 60.0]);
}

/// What the command line gets: the file Save writes with the editor open makes the whole job, as Export does.
#[test]
fn a_project_saved_from_the_part_editor_makes_the_whole_job() {
    for undone in [false, true] {
        let (mut a, part) = project_a();
        let dir = temp(if undone { "saved-undone" } else { "saved" });
        let path = dir.join("a.patio");
        a.doc.set_path(path.display().to_string());
        a.enter_part_edit(part);
        nudge_all(&mut a, 0.0, 20.0);
        if undone {
            a.do_undo_drawing();
        }
        settle(&mut a);
        a.save();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let read = patiocnc_core::load_project(&text).unwrap().data;
        let files = export(&mut a, &dir);
        assert_whole(&a, &files);
        assert_eq!(files[0].1, program(&read));
    }
}

/// A change in the tool library takes away the undo steps that brought a cutter: the edits of those steps are still the Part's, in
/// the program and after Done.
#[test]
fn a_part_edit_whose_undo_step_a_library_change_dropped_is_kept() {
    let (mut a, part) = project_a();
    a.enter_part_edit(part);
    a.edit(None, |d| {
        let mut cutter = d.tools[0].clone();
        cutter.id = "new".into();
        cutter.dia = 3.0;
        d.tools.push(cutter);
        d.ops[1].p.tool = "new".into();
        d.ops[1].p.depth = 5.0;
    });
    let mut tools = a.doc.data().tools.clone();
    tools.last_mut().unwrap().dia = 2.0;
    a.doc.sync_tools(tools, false);
    assert_eq!(a.doc.history().undo_len(), 0, "the step went");
    a.tp.state.gen_pending = true;
    settle(&mut a);
    let shown = a.tp.state.output.clone().unwrap().program_text();
    let files = export(&mut a, &temp("step-dropped"));
    assert_whole(&a, &files);
    let op = &a.doc.data().ops[1].p;
    assert_eq!((op.tool.as_str(), op.depth), ("new", 5.0));
    assert_eq!(shown, files[0].1);
}

/// Deleting an operation's cutter from the library with an untouched Part open moves the operation, and does not write the Part.
#[test]
fn a_cutter_deleted_in_an_untouched_part_editor_does_not_write_the_part() {
    let (mut a, part) = project_a();
    a.edit(None, |d| {
        let mut spare = d.tools[0].clone();
        spare.id = "spare".into();
        d.tools.push(spare);
        d.ops[1].p.tool = "spare".into();
    });
    let steps = a.doc.history().undo_len();
    a.enter_part_edit(part);
    let mut tools = a.doc.data().tools.clone();
    tools.pop();
    let first = tools[0].id.clone();
    a.doc.sync_tools(tools, false);
    assert!(a.finish_part_edit());
    assert_eq!(a.doc.data().ops[1].p.tool, first);
    assert!(a.doc.history().undo_len() <= steps, "no step for the Part");
}
