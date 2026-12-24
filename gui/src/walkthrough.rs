//! The machine manager's walk-through, as a user would do it, by driving the `App` (the calls the buttons make, with frames of the whole window
//! drawn in between): install the TX-35 by importing its `.patiomachine`, set its tool rack from the tool library, change `park_z`, open
//! Test post, export `tests/data/tx35_two_tools.project.json`, and check that the file is, byte for byte (CR LF), what `patio-gcode`
//! writes for the same machine folder.
use crate::app::{App, DlgKind};
use eframe::egui::{self, Pos2, Rect};
use patiocnc_core::ids::OperationId;
use patiocnc_core::machines::{self as machs, Store};
use patiocnc_core::post::{props, PropValue};
use patiocnc_core::selection::Selection;
use std::path::{Path, PathBuf};

mod panel_intents;
#[path = "../../tests/common/vcarve_clamps.rs"]
mod vcarve_clamps;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// A few frames of the whole window, as the person would see them (panics and egui's own checks would show here).
/// The tool library is never written: the tests of this process share one config folder, and a project's own tools merged into
/// the library (`sync_tools`) would lengthen the tool list the other tests draw.
fn frames(a: &mut App, ctx: &egui::Context, n: usize) {
    for i in 0..n {
        a.libs.libs_dirty = false;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1500.0, 1000.0))),
            time: Some(0.1 * (i + 1) as f64),
            ..Default::default()
        };
        let _ = crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui));
    }
}

/// Ask Cargo for the CLI artifact rather than deriving its path from the GUI test executable.
/// Cargo can place test executables under build/<package>/<hash>/out as well as under deps/.
/// `--workspace` resolves the dependencies' features as `cargo test --workspace` does, so after a workspace test build this is
/// already up to date; `-p patiocnc-core` selects fewer features and rebuilt part of the dependencies and the core.
fn patio_gcode() -> PathBuf {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = std::process::Command::new(cargo)
        .args([
            "build",
            "--workspace",
            "--bin",
            "patio-gcode",
            "--message-format=json",
        ])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "could not build patio-gcode: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find_map(|artifact| {
            if artifact["reason"] != "compiler-artifact"
                || artifact["target"]["name"] != "patio-gcode"
            {
                return None;
            }
            artifact["executable"].as_str().map(PathBuf::from)
        })
        .expect("Cargo did not report the patio-gcode executable")
}

#[test]
fn install_the_tx35_set_its_rack_and_park_height_test_its_post_and_export_as_the_cli_does() {
    let tmp = std::env::temp_dir().join(format!("patiocnc-walkthrough-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let mut a = App::new(None);
    // a config folder of its own: the other tests of this process share theirs
    let l = Store::load(&tmp.join("config"));
    a.libs.machines = l.machines;
    a.libs.mach_store = l.store;
    let ctx = egui::Context::default();
    frames(&mut a, &ctx, 2);

    // 1. File → Import machine…: the .patiomachine of examples/machines/tx35; the window shows what it holds, then Import
    let file = tmp.join("tx35.patiomachine");
    std::fs::write(
        &file,
        machs::export_folder(&root().join("examples/machines/tx35")).unwrap(),
    )
    .unwrap();
    a.finish_dialog(DlgKind::MachImport, file);
    let p = a
        .libs
        .mach_import
        .as_ref()
        .expect("the import window")
        .preview
        .clone();
    assert_eq!(
        (
            p.name.as_str(),
            p.post_name.as_deref(),
            p.post_error.as_ref(),
            p.same_id.as_ref(),
            p.rack.len()
        ),
        ("TX-35 ATC", Some("TX-35 ATC"), None, None, 2)
    );
    frames(&mut a, &ctx, 3);
    a.import_pending_machine(false);
    assert!(a.libs.mach_import.is_none() && a.ui.win.machines);
    assert_eq!(a.libs.mach_sel, "tx35");
    let folder = a
        .libs
        .mach_store
        .folder_of("tx35")
        .expect("installed in its folder");
    assert!(folder.join("post.toml").is_file() && folder.join("machine.json").is_file());
    frames(&mut a, &ctx, 3);

    // 2. the comparison project: its machine is the installed TX-35 (the same post: no question)
    a.open(
        root()
            .join("tests/data/tx35_two_tools.project.json")
            .to_str()
            .unwrap(),
    );
    assert!(
        a.libs.post_question.is_none(),
        "{:?}",
        a.libs.post_question.as_ref().map(|q| &q.diff)
    );
    assert_eq!(
        a.doc.data().machine.as_ref().map(|m| m.id.as_str()),
        Some("tx35")
    );

    // 3. the Tool rack tab: emptied, then two slots added and their tools picked from the library by name (the rack stores ids)
    a.libs.mach_sel = "tx35".into();
    a.libs.mach_tab = crate::machmgr::MachTab::Rack;
    a.libs.machines.get_mut("tx35").unwrap().tool_table.clear();
    a.machine_edited();
    frames(&mut a, &ctx, 2);
    // the library may have several tools of one name: the picker offers the job's own first, and those are the ones picked
    let lib = a.libs.tool_libs.current().tools.clone();
    let used: Vec<String> = a.doc.data().ops.iter().map(|o| o.p.tool.clone()).collect();
    let id_of = |name: &str| {
        lib.iter()
            .find(|t| t.name == name && used.contains(&t.id))
            .map(|t| t.id.clone())
            .unwrap_or_else(|| panic!("no {name} of the job in the library"))
    };
    for (name, slot) in [("6 mm flat end mill", 11u16), ("3 mm flat end mill", 10)] {
        let m = a.libs.machines.get_mut("tx35").unwrap();
        let n = patiocnc_core::toolnum::free_slot(&m.tool_table);
        m.tool_table.push(patiocnc_core::model::ToolSlot {
            tool_id: id_of(name),
            number: n,
            length_offset: None,
            note: String::new(),
        });
        m.tool_table.last_mut().unwrap().number = slot;
        a.machine_edited();
    }
    assert!(patiocnc_core::toolnum::rack_problems(
        &a.libs.machines.get("tx35").unwrap().tool_table,
        &lib
    )
    .iter()
    .all(|p| p.is_empty()));
    assert_eq!(
        a.doc
            .data()
            .machine
            .as_ref()
            .unwrap()
            .tool_table
            .iter()
            .map(|s| s.number)
            .collect::<Vec<_>>(),
        vec![11, 10],
        "the project's copy has the rack"
    );
    frames(&mut a, &ctx, 2);

    // 4. the Post tab: park_z typed as 31.5 (the form reads the field and checks it as the export does)
    a.libs.mach_tab = crate::machmgr::MachTab::Post;
    {
        let post = patiocnc_core::post::for_machine(a.libs.machines.get("tx35").unwrap()).unwrap();
        let def = patiocnc_core::post::Post::properties(&*post)
            .iter()
            .find(|d| d.key == "park_z")
            .unwrap()
            .clone();
        assert!(
            props::parse_input(&def, "high", 1.0)
                .and_then(|v| post.check_prop("park_z", &v))
                .is_err(),
            "a wrong value is not saved"
        );
        let v = props::parse_input(&def, "31.5", 1.0)
            .and_then(|v| post.check_prop("park_z", &v))
            .unwrap();
        machs::set_prop(a.libs.machines.get_mut("tx35").unwrap(), "park_z", v);
    }
    a.machine_edited();
    assert_eq!(
        a.doc
            .data()
            .machine
            .as_ref()
            .unwrap()
            .post_props
            .get("park_z"),
        Some(&PropValue::Number(31.5))
    );
    frames(&mut a, &ctx, 2);

    // 5. Test post: the window, and the report it shows (the --check-post report of the same machine)
    a.ui.win.test_post = true;
    frames(&mut a, &ctx, 3);
    assert!(a.ui.win.test_post);
    let r = patiocnc_core::post::check::check_machine(
        a.libs.machines.get("tx35").unwrap(),
        &folder.display().to_string(),
        patiocnc_core::Units::Metric,
    )
    .unwrap();
    assert!(
        r.summary
            .iter()
            .any(|l| l.starts_with("property park_z = 29.52, the machine's: 31.5")),
        "{:?}",
        r.summary
    );
    assert!(r.program.iter().any(|l| l == "G43H1"), "{:?}", r.program);
    a.ui.win.test_post = false;
    a.ui.win.machines = false;
    frames(&mut a, &ctx, 2);
    a.save_machines();

    // 6. Export G-code… as one file
    a.start_generation();
    a.finish_generation();
    assert!(a.tp.state.output.is_some(), "{:?}", a.tp.state.gen_error);
    a.ui.export_split = patiocnc_core::split::Split::One;
    let gui = tmp.join("gui.nc");
    a.finish_dialog(DlgKind::ExportGcode, gui.clone());
    for _ in 0..200 {
        if !a.poll_export() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let got = std::fs::read(&gui).expect("the app wrote the file");

    // 7. patio-gcode with the installed folder: the same bytes
    let cli = tmp.join("cli.nc");
    let out = std::process::Command::new(patio_gcode())
        .arg(root().join("tests/data/tx35_two_tools.project.json"))
        .arg("--machine")
        .arg(&folder)
        .arg("-o")
        .arg(&cli)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let want = std::fs::read(&cli).unwrap();
    assert_eq!(got, want, "the app's file and patio-gcode's differ");
    let text = String::from_utf8(got).unwrap();
    assert_eq!(
        text.matches("\r\n").count(),
        text.matches('\n').count(),
        "CR LF after every line"
    );
    assert!(
        text.ends_with("\r\n")
            && text.contains("M06T11\r\nG43H11\r\n")
            && text.contains("G0Z31.500\r\nG0X0.000Y0.000\r\nM30\r\n"),
        "{}",
        &text[text.len().saturating_sub(120)..]
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Export G-code… as one file, and the bytes written.
fn export_bytes(a: &mut App, path: &Path) -> Vec<u8> {
    a.start_generation();
    a.finish_generation();
    assert!(a.tp.state.output.is_some(), "{:?}", a.tp.state.gen_error);
    a.ui.export_split = patiocnc_core::split::Split::One;
    a.finish_dialog(DlgKind::ExportGcode, path.to_path_buf());
    for _ in 0..200 {
        if !a.poll_export() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::fs::read(path).expect("the app wrote the file")
}

#[test]
fn vcarve_clamps_prevent_gui_export_after_a_successful_export() {
    let tmp = std::env::temp_dir().join(format!(
        "patiocnc-walkthrough-clamps-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&tmp).unwrap();
    let input = tmp.join("vcarve.project.json");
    let mut a = App::new(None);
    let ctx = egui::Context::default();
    for flat in [false, true] {
        let project = vcarve_clamps::project(flat);
        std::fs::write(&input, patiocnc_core::save_project(&project).unwrap()).unwrap();
        a.open(input.to_str().unwrap());
        let baseline = export_bytes(&mut a, &tmp.join(format!("baseline-{flat}.nc")));
        assert!(!baseline.is_empty());
        frames(&mut a, &ctx, 1);

        let mut blocked = project.clone();
        vcarve_clamps::block_lateral_cut(&mut blocked, flat);
        assert_clamp_export_is_blocked(&mut a, &tmp, &blocked, &format!("cut-{flat}"), "clamp 1");

        if !flat {
            let mut mixed = project;
            vcarve_clamps::block_entry(&mut mixed);
            assert_clamp_export_is_blocked(&mut a, &tmp, &mixed, "entry", "clamp 1");
            vcarve_clamps::append_invalid(&mut mixed);
            assert_clamp_export_is_blocked(&mut a, &tmp, &mixed, "mixed", "clamp 2");
        }
    }
}

fn assert_clamp_export_is_blocked(
    a: &mut App,
    dir: &Path,
    project: &patiocnc_core::model::ProjectFile,
    name: &str,
    diagnostic: &str,
) {
    a.edit(None, |d| d.clamps.clone_from(&project.data.clamps));
    a.start_generation();
    a.finish_generation();
    let path = dir.join(format!("blocked-{name}.nc"));
    let _ = std::fs::remove_file(&path);
    a.export_gcode_dialog();
    assert!(!a.ui.win.export);
    assert!(!a.ui.win.export_warn);
    a.finish_dialog(DlgKind::ExportGcode, path.clone());
    assert!(a.tp.export.export_job.is_none());
    assert!(a.capture_export_snapshot().is_none());
    let error = a.tp.state.gen_error.as_deref().unwrap_or_default();
    assert!(error.contains(diagnostic), "{error}");
    assert!(!path.exists());
}

#[test]
fn make_a_part_place_it_twice_edit_it_in_place_skip_one_and_export_it_as_its_shapes() {
    use crate::app::Step;
    let tmp =
        std::env::temp_dir().join(format!("patiocnc-walkthrough-parts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.open(
        root()
            .join("tests/data/two_ops_toolchange.project.json")
            .to_str()
            .unwrap(),
    );
    a.ui.step = Step::Design;
    frames(&mut a, &ctx, 2);
    let shapes = a.doc.data().loops.len();

    // 1. select everything and Make part (Ctrl+Shift+P): one instance, selected, where the shapes were
    let all: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
    a.doc.set_selection(all);
    a.make_part_from_selection();
    let first = a.selected_instance().expect("the new instance is selected");
    assert!(a.doc.data().loops.is_empty() && a.doc.data().parts.len() == 1);
    frames(&mut a, &ctx, 2);

    // 2. Duplicate: a second instance, which the object list shows under the Part
    a.duplicate_selection();
    let second = a.selected_instance().expect("the copy is selected");
    assert_ne!(first, second);
    assert_eq!(a.doc.data().instances.len(), 2);
    frames(&mut a, &ctx, 2);

    // 3. double-click the first: the Part opens in place; nudge a shape 1 mm; Done
    a.enter_part_edit(first);
    assert!(a.part_editing());
    frames(&mut a, &ctx, 3);
    let one = a.doc.data().loops[0].id;
    a.doc.set_selection(Selection::from([one]));
    a.nudge(1.0, 0.0);
    frames(&mut a, &ctx, 2);
    a.finish_part_edit();
    assert!(!a.part_editing());
    assert_eq!(
        a.doc
            .history()
            .undo_step(a.doc.history().undo_len().wrapping_sub(1))
            .map(|s| s.0.to_string()),
        Some(format!("Edit part {}", a.doc.data().parts[0].name))
    );
    frames(&mut a, &ctx, 2);

    // 4. Skip cutting on the copy: it is left out of the cut, then put back
    a.doc.set_selection(Selection::from([second]));
    a.toggle_skip_selection();
    assert_eq!(
        patiocnc_core::expand::cutting(a.doc.data()).loops.len(),
        shapes,
        "only the first instance is cut"
    );
    frames(&mut a, &ctx, 2);
    a.toggle_skip_selection();

    // 5. Save as, open again: the Part and both instances come back
    a.finish_dialog(DlgKind::SaveAs, tmp.join("parts"));
    let mut b = App::new(None);
    b.open(tmp.join("parts.patio").to_str().unwrap());
    assert_eq!(
        (b.doc.data().parts.len(), b.doc.data().instances.len()),
        (1, 2)
    );
    assert_eq!(b.doc.data().parts, a.doc.data().parts);

    // 6. the exported G-code is, byte for byte, the G-code of the same instances broken into plain shapes
    a.ui.step = Step::Export;
    frames(&mut a, &ctx, 2);
    let with_parts = export_bytes(&mut a, &tmp.join("parts.nc"));
    a.ui.step = Step::Design;
    for i in [first, second] {
        a.doc.set_selection(Selection::from([i]));
        a.break_selection();
    }
    assert!(a.doc.data().parts.is_empty() && a.doc.data().loops.len() == 2 * shapes);
    a.ui.step = Step::Export;
    frames(&mut a, &ctx, 2);
    let plain = export_bytes(&mut a, &tmp.join("plain.nc"));
    assert!(!with_parts.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&with_parts),
        String::from_utf8_lossy(&plain)
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn in_operations_a_click_picks_a_part_feature_and_its_tabs_and_start_apply_to_every_instance() {
    use crate::app::Step;
    use patiocnc_core::{parts, shapes};
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.open(
        root()
            .join("tests/data/parts.project.json")
            .to_str()
            .unwrap(),
    );
    a.ui.step = Step::Operations;
    frames(&mut a, &ctx, 2);
    let generate = |a: &mut App| {
        a.start_generation();
        a.finish_generation();
        a.tp.state.output.clone().expect("a toolpath")
    };
    let outline = patiocnc_core::ids::ObjectId::from_wire(1);
    let cut_out = a
        .doc
        .data()
        .ops
        .iter()
        .position(|o| o.id == OperationId::from_wire(1).unwrap())
        .unwrap();
    // the four placements of the outline as they are cut: three instances and the grid's copy of the first
    let placed = |a: &App| -> Vec<patiocnc_core::model::LoopData> {
        patiocnc_core::expand::cutting(a.doc.data())
            .loops
            .iter()
            .filter(|l| l.uses_operation(OperationId::from_wire(1).unwrap()))
            .cloned()
            .collect()
    };
    assert_eq!(placed(&a).len(), 4);

    // 1. a click on the turned instance's outline picks the feature, not the instance; it is lit on every instance
    let turned = patiocnc_core::ids::ObjectId::from_wire(7);
    let w = shapes::point_at_fraction(
        &parts::feature_world(a.doc.data(), outline, turned).unwrap(),
        0.3,
    )
    .unwrap();
    let tol = 6.0 / a.canvas.scale as f64;
    assert_eq!(a.pick_shape(w, tol), Some(outline));
    a.doc.set_selection(Selection::from([outline]));
    a.canvas.feature_inst = Some(turned);
    assert_eq!(
        parts::feature_label(a.doc.data(), a.doc.selection()).as_deref(),
        Some("Part feature · 3 instances")
    );
    frames(&mut a, &ctx, 2);
    // with Arrange on, the same click picks the whole instance
    a.ui.arrange = true;
    assert_eq!(a.pick_shape(w, tol), Some(turned));
    a.ui.arrange = false;

    // 2. the start marker sits on the turned instance; dragged there, every placement starts at the same place of its outline
    assert_eq!(crate::startpt::target(&a), Some(outline));
    let to = shapes::point_at_fraction(
        &parts::feature_world(a.doc.data(), outline, turned).unwrap(),
        0.62,
    )
    .unwrap();
    assert!(crate::startpt::drag_to(
        &mut a.doc,
        outline,
        Some(turned),
        to
    ));
    a.doc.end_continuous();
    assert!(crate::startpt::position(&a, outline)
        .is_some_and(|p| (p[0] - to[0]).hypot(p[1] - to[1]) < 1e-3));
    frames(&mut a, &ctx, 2);
    let out = generate(&mut a);
    let dia = 6.0;
    let plunges: Vec<[f64; 2]> = out
        .moves
        .iter()
        .filter(|m| {
            m.op == cut_out
                && m.cut
                && m.from[2] > m.to[2] + 1e-6
                && (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) < 1e-6
        })
        .map(|m| [m.to[0], m.to[1]])
        .collect();
    for l in placed(&a) {
        let s =
            shapes::point_at_fraction(&l, l.start.expect("every placement has the start")).unwrap();
        assert!(
            plunges
                .iter()
                .any(|p| (p[0] - s[0]).hypot(p[1] - s[1]) < dia),
            "a plunge beside {s:?}: {plunges:?}"
        );
    }
    assert!(patiocnc_core::verify::hazards(&out.lines).is_empty());

    // 3. a tab placed on the turned instance: the Part holds it, so all four placements get it in the cut
    // a tab lifts the cutter on the passes through it: count the climbs while cutting, each a ramp of one or more moves
    let lifts = |out: &patiocnc_core::Output| {
        let climbs = |m: &patiocnc_core::toolpath::Move| {
            m.op == cut_out && m.cut && m.to[2] > m.from[2] + 1e-6
        };
        out.moves
            .windows(2)
            .filter(|m| climbs(&m[1]) && !climbs(&m[0]))
            .count()
    };
    let before = lifts(&out);
    // the middle of the Part's top edge, away from its two tabs, where the turned instance places it
    let at = parts::to_world(parts::instance(a.doc.data(), turned).unwrap(), [10.0, 20.0]);
    assert!(a.edit(None, |d| parts::add_part_tab(
        d,
        OperationId::from_wire(1).unwrap(),
        outline,
        turned,
        at
    )));
    frames(&mut a, &ctx, 2);
    let out = generate(&mut a);
    let more = lifts(&out) - before;
    assert!(
        more > 0 && more % 4 == 0,
        "the new tab lifts the cutter on each of the four placements alike: {before} → {}",
        lifts(&out)
    );
    assert_eq!(
        patiocnc_core::expand::cutting(a.doc.data()).ops[cut_out]
            .p
            .tab_pts
            .as_ref()
            .map(|v| v.len()),
        Some(3 * 4)
    );

    // 4. the pocket feature, picked on the mirrored instance and detached from its operation: no instance pockets it any more
    let mirrored = patiocnc_core::ids::ObjectId::from_wire(8);
    let pocket = patiocnc_core::ids::ObjectId::from_wire(2);
    let wp = shapes::point_at_fraction(
        &parts::feature_world(a.doc.data(), pocket, mirrored).unwrap(),
        0.5,
    )
    .unwrap();
    assert_eq!(a.pick_shape(wp, tol), Some(pocket));
    a.doc.set_selection(Selection::from([pocket]));
    let steps = a.doc.history().undo_len();
    assert!(a.edit(None, |d| patiocnc_core::deps::detach(
        d,
        &Selection::from([pocket]),
        OperationId::from_wire(2).unwrap()
    )));
    assert_eq!(a.doc.history().undo_len(), steps + 1);
    let out = generate(&mut a);
    let pocket_op = a
        .doc
        .data()
        .ops
        .iter()
        .position(|o| o.id == OperationId::from_wire(2).unwrap())
        .unwrap();
    assert!(
        !out.moves.iter().any(|m| m.op == pocket_op && m.cut),
        "nothing pocketed"
    );
    a.do_undo();
    let out = generate(&mut a);
    assert!(
        out.moves.iter().any(|m| m.op == pocket_op && m.cut),
        "undo brings the pockets back"
    );
    frames(&mut a, &ctx, 2);
}
