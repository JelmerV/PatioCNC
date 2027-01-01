//! `patio-gcode inspect` and `patio-gcode validate` as another program runs them: the JSON on stdout, the exit status, and that
//! nothing is written. The contract is `docs/reference/cli-json.md`.
use crate::common::vcarve_clamps;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::inspect::{run as report, Command as Ask, Request, Stage};
use patiocnc_core::model::{LoopData, PartDef, PartInstance, Points, ProjectFile};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{load_project, save_project, shapes, sheets, Units};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture(name: &str) -> String {
    let p = root().join(format!("tests/data/{name}.project.json"));
    p.display().to_string()
}

/// A fresh, empty folder of its own for one test.
fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("patio-cli-json-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Runs the CLI in an empty folder, which must still be empty afterwards.
fn cli(args: &[&str]) -> Output {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static RUN: AtomicUsize = AtomicUsize::new(0);
    let dir = temp(&format!("cwd-{}", RUN.fetch_add(1, Ordering::Relaxed)));
    let o = Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .args(args)
        .env("PATIOCNC_CONFIG_DIR", &dir)
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "{args:?}");
    let _ = std::fs::remove_dir(&dir);
    o
}

/// The exit status and the report; stderr stays empty when there is one.
fn json(args: &[&str]) -> (i32, Value) {
    let o = cli(args);
    assert_eq!(String::from_utf8_lossy(&o.stderr), "", "{args:?}");
    let v = serde_json::from_slice(&o.stdout).unwrap();
    (o.status.code().unwrap(), v)
}

fn save(f: &ProjectFile, dir: &Path) -> String {
    let p = dir.join("job.project.json");
    std::fs::write(&p, save_project(f).unwrap()).unwrap();
    p.display().to_string()
}

fn load(name: &str) -> ProjectFile {
    load_project(&std::fs::read_to_string(fixture(name)).unwrap()).unwrap()
}

fn codes(v: &Value, stage: &str) -> Vec<String> {
    let all = v["problems"].as_array().unwrap().iter();
    all.filter(|p| p["stage"] == stage)
        .map(|p| p["code"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn inspect_lists_shapes_operations_and_tools_that_refer_to_each_other() {
    let path = fixture("two_ops_toolchange");
    let before = std::fs::read(&path).unwrap();
    let (code, v) = json(&["inspect", &path]);
    assert_eq!(code, 0);
    assert_eq!(v["protocol"], 2);
    assert_eq!(
        (&v["command"], &v["outcome"]),
        (&"inspect".into(), &"ok".into())
    );
    assert_eq!(v["sha256"], patiocnc_core::sha256::hex(&before));
    assert!(v["programs"].is_null(), "inspect makes no program");

    let d = load("two_ops_toolchange").data;
    let p = &v["project"];
    assert_eq!(p["shapes"].as_array().unwrap().len(), d.loops.len());
    assert_eq!(p["operations"].as_array().unwrap().len(), d.ops.len());
    assert_eq!(p["tools"].as_array().unwrap().len(), d.tools.len());
    for (k, o) in p["operations"].as_array().unwrap().iter().enumerate() {
        assert_eq!(o["op"], k + 1);
        assert_eq!(o["kind"], d.ops[k].p.kind.as_str());
        let cuts = o["shapes"].as_array().unwrap();
        assert!(!cuts.is_empty());
        for s in p["shapes"].as_array().unwrap() {
            let back = s["operations"].as_array().unwrap().contains(&o["id"]);
            assert_eq!(cuts.contains(&s["id"]), back);
        }
        let used = &o["tools"][0];
        assert_eq!(
            (&used["role"], &used["missing"]),
            (&"main".into(), &false.into())
        );
        let tools = p["tools"].as_array().unwrap();
        let t = tools.iter().find(|t| t["id"] == used["tool"]).unwrap();
        assert!(t["operations"].as_array().unwrap().contains(&o["id"]));
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

/// Validate answers for the program the export writes: the same number of lines, and the `note:` lines of its stderr are
/// what the generator says for information.
#[test]
fn validate_reports_the_program_the_export_writes() {
    for (name, units) in [
        ("outside_holes", None),
        ("two_ops_toolchange", None),
        ("two_ops_toolchange", Some("--imperial")),
        ("tx35_two_tools", None),
        ("parts", None),
    ] {
        let path = fixture(name);
        let with = |first: &[&str]| -> Vec<String> {
            let all = first.iter().copied().chain([path.as_str()]).chain(units);
            all.map(String::from).collect()
        };
        let args = |v: &[String]| v.iter().map(String::as_str).collect::<Vec<_>>().join("\0");
        let (code, v) = json(&args(&with(&["validate"])).split('\0').collect::<Vec<_>>());
        assert_eq!((code, &v["outcome"]), (0, &"ok".into()), "{name}: {v:#}");
        let made = cli(&args(&with(&[])).split('\0').collect::<Vec<_>>());
        assert!(made.status.success());
        let text = String::from_utf8(made.stdout).unwrap();
        assert_eq!(v["programs"][0]["lines"], text.lines().count(), "{name}");
        let err = String::from_utf8(made.stderr).unwrap();
        let notes = err.lines().filter(|l| l.starts_with("note: ")).count();
        let info = |p: &&Value| p["stage"] == "generate" && p["level"] == "info";
        let news = v["problems"].as_array().unwrap().iter().filter(info);
        assert_eq!(news.count(), notes, "{name}: {err}");
    }
}

#[test]
fn a_project_that_cannot_be_read_is_reported_with_exit_code_1() {
    let dir = temp("unreadable");
    let file = |name: &str, bytes: &[u8]| {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.display().to_string()
    };
    let newer = std::fs::read_to_string(fixture("outside_holes")).unwrap();
    let newer = {
        let mut v: Value = serde_json::from_str(&newer).unwrap();
        v["v"] = 9999.into();
        v.to_string()
    };
    for (path, code, hashed) in [
        (
            dir.join("none").display().to_string(),
            "project.unreadable",
            false,
        ),
        (file("bytes", &[0xff, 0xfe]), "project.unreadable", true),
        (file("text", b"G0 X0"), "project.refused", true),
        (file("newer", newer.as_bytes()), "project.refused", true),
    ] {
        for ask in ["inspect", "validate"] {
            let (exit, v) = json(&[ask, &path]);
            assert_eq!((exit, &v["outcome"]), (1, &"unreadable".into()), "{path}");
            assert_eq!(
                (&v["errors"], codes(&v, "load")),
                (&1.into(), vec![code.into()])
            );
            assert_eq!(v["sha256"].is_string(), hashed);
            assert!(v["project"].is_null() && v["programs"].is_null());
        }
    }
    let good = fixture("outside_holes");
    let none = dir.join("no-machine").display().to_string();
    let (exit, v) = json(&["validate", &good, "--machine", &none]);
    assert_eq!(
        (exit, codes(&v, "load")),
        (1, vec!["machine.unreadable".into()])
    );
}

#[test]
fn a_wrong_command_line_has_no_report() {
    let good = fixture("outside_holes");
    for args in [
        vec!["inspect"],
        vec!["validate", &good, &good],
        vec!["validate", &good, "-o"],
        vec!["validate", &good, "--machine"],
        vec!["inspect", &good, "--imperial"],
    ] {
        let o = cli(&args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty() && !o.stderr.is_empty(), "{args:?}");
    }
}

/// Inspect answers with the problems it finds; validate says the project does not pass.
#[test]
fn a_missing_tool_is_an_error_on_every_operation_that_uses_it() {
    let mut f = load("two_ops_toolchange");
    f.data.tools.clear();
    let ids: Vec<Value> = f.data.ops.iter().map(|o| o.id.get().into()).collect();
    let path = save(&f, &temp("no-tool"));
    for (ask, exit, outcome) in [("inspect", 0, "ok"), ("validate", 3, "errors")] {
        let (code, v) = json(&[ask, &path]);
        assert_eq!((code, &v["outcome"]), (exit, &outcome.into()));
        let found: Vec<_> = v["problems"].as_array().unwrap().iter().collect();
        let found: Vec<_> = found
            .iter()
            .filter(|p| p["code"] == "operation.no-tool")
            .collect();
        assert_eq!(v["errors"], ids.len());
        assert_eq!(found.len(), ids.len(), "each once, whoever found it");
        for (p, id) in found.iter().zip(&ids) {
            assert_eq!(&p["operation"], id);
            assert_eq!(
                (&p["level"], &p["setting"]),
                (&"error".into(), &"Tool".into())
            );
        }
        assert!(v["programs"].is_null());
        assert_eq!(v["project"]["operations"][0]["tools"][0]["missing"], true);
    }
}

/// The export writes a profile that runs into a clamp (the app asks first); validate does not pass it.
#[test]
fn a_clamp_in_the_way_is_an_error() {
    let mut f = load("outside_holes");
    let (w, h) = (f.data.stock.w, f.data.stock.h);
    f.data.clamps.push(patiocnc_core::model::Clamp {
        x: 0.0,
        y: 0.0,
        w,
        h,
        height: 20.0,
    });
    let (code, v) = json(&["validate", &save(&f, &temp("clamp"))]);
    assert_eq!(code, 3, "{v:#}");
    assert!(codes(&v, "toolpath").contains(&"check.clamp".into()));
    assert!(v["programs"].is_array(), "a program was made");

    // a V-carve's generator refuses it itself
    let mut f = vcarve_clamps::project(false);
    vcarve_clamps::block_entry(&mut f);
    let (code, v) = json(&["validate", &save(&f, &temp("vcarve-clamp"))]);
    assert_eq!(
        (code, codes(&v, "generate")),
        (3, vec!["stock.clamp-collision".into()])
    );
    assert!(v["programs"].is_null());
}

/// The generator would carve the old relief; the export refuses it, and so does validate.
#[test]
fn a_relief_out_of_date_with_its_shapes_makes_no_program() {
    let (mut doc, sel) = crate::cli::relief_from_a_circle();
    let dir = temp("relief");
    let validate = |f: &ProjectFile| json(&["validate", &save(f, &dir)]);
    let (_, v) = validate(doc.file());
    assert!(v["programs"].is_array(), "{v:#}");
    patiocnc_core::commands::translate_selection(&mut doc, &sel, 5.0, 0.0).unwrap();
    let (code, v) = validate(doc.file());
    assert_eq!(code, 3, "{v:#}");
    assert_eq!(codes(&v, "setup"), ["geometry.relief-out-of-date"]);
    assert!(v["programs"].is_null() && codes(&v, "generate").is_empty());
}

/// `--machine` judges the project on the machine the export would use with it: here a tool changer without this tool in its rack.
#[test]
fn the_machine_folder_replaces_the_projects_machine() {
    let path = fixture("outside_holes");
    let folder = root().join("examples/machines/tx35").display().to_string();
    let (code, own) = json(&["validate", &path]);
    assert_eq!(code, 0);
    let (code, v) = json(&["validate", &path, "--machine", &folder]);
    assert_eq!(code, 3, "{v:#}");
    assert_eq!(codes(&v, "generate"), ["machine.tool-numbers"]);
    let (a, b) = (&own["project"]["machine"], &v["project"]["machine"]);
    assert_ne!(a["name"], b["name"]);
    assert_eq!(
        (&b["post"], &b["default"]),
        (&"local".into(), &false.into())
    );
}

/// An inlay pocket whose plug is cut from a sheet of its own, 8 mm thick.
fn inlay_on_two_sheets() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.loops
        .push(shapes::new_rect([30.0, 40.0], [60.0, 70.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let sel = [d.loops[0].id].into_iter().collect();
    shapes::add_operation(d, &sel, OpKind::Inlay);
    let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
    let board = patiocnc_core::model::Stock {
        t: 8.0,
        ..patiocnc_core::sheets::plug_stock(&d.stock)
    };
    shapes::put_plug_on_sheet(
        d,
        pocket,
        plug,
        &patiocnc_core::sheets::PlugPlace::New(board),
    )
    .unwrap();
    f
}

/// Each sheet is a program of its own, and the problems say which program they are about.
#[test]
fn each_sheet_is_its_own_program() {
    let f = inlay_on_two_sheets();
    let plug = f.data.ops[1].id;
    let (_, v) = json(&["validate", &save(&f, &temp("sheets"))]);
    let programs = v["programs"].as_array().unwrap();
    assert_eq!(programs.len(), 2, "{v:#}");
    assert_eq!(
        (&programs[0]["sheet"], &programs[1]["sheet"]),
        (&1.into(), &2.into())
    );
    assert_eq!(programs[0]["file_suffix"], "-sheet-1");
    assert_eq!(programs[1]["file_suffix"], "-sheet-2-plug");
    let ops = &v["project"]["operations"];
    assert!(ops[0]["sheet"].is_null());
    assert_eq!(ops[1]["sheet"], 2);
    let sheets = &v["project"]["sheets"];
    assert_eq!(sheets[0]["stock"], v["project"]["stock"]);
    assert_eq!(
        (&sheets[1]["sheet"], &sheets[1]["name"]),
        (&2.into(), &"Plug".into())
    );
    assert_eq!(sheets[1]["stock"]["thickness_mm"], 8.0);
    let about: Vec<_> = (v["problems"].as_array().unwrap().iter())
        .filter(|p| p["sheet"] == 2 && !p["operation"].is_null())
        .collect();
    assert!(
        about.iter().all(|p| p["operation"] == plug.get()),
        "{about:#?}"
    );
}

/// On every project in the repository: a program is there exactly when the export makes one, and nothing the setup stage calls an
/// error exports.
#[test]
fn validate_agrees_with_the_export_on_every_project() {
    let mut seen = 0;
    for dir in [
        "tests/data",
        "examples/projects",
        "docs/screenshot-projects",
    ] {
        for e in std::fs::read_dir(root().join(dir)).unwrap().flatten() {
            let path = e.path().display().to_string();
            // the two large V-carves take a minute each in a test build and add no other path
            if !path.ends_with(".project.json") || path.contains("oval") {
                continue;
            }
            seen += 1;
            let r = report(&Request {
                command: Ask::Validate,
                file: &path,
                machine: None,
                units: Units::Metric,
            });
            let text = std::fs::read_to_string(&path).unwrap();
            let made = load_project(&text).is_ok_and(|f| {
                patiocnc_core::why::relief_out_of_date(&f.data).is_none()
                    && sheets::generate(&f.data, Units::Metric).is_ok()
            });
            assert_eq!(r.programs.is_some(), made, "{path}: {:#?}", r.problems);
            let mut problems = r.problems.iter();
            let refused = problems.any(|p| p.stage == Stage::Setup && p.level() == "error");
            assert!(!(made && refused), "{path}: {:#?}", r.problems);
            assert!(made || r.exit_code() != 0, "{path}");
        }
    }
    assert!(seen > 10, "{seen} projects");
}

/// A group in a group is listed with the group it is in, placed in that group's coordinates.
#[test]
fn nested_groups_are_listed_in_the_group_that_holds_them() {
    let mut f = load("parts");
    f.data.instances.clear();
    f.data.parts.clear();
    let id = ObjectId::from_wire;
    let part = |n, x| PartDef {
        id: id(n),
        name: format!("P{n}"),
        loops: vec![LoopData {
            id: id(n + 1),
            ..shapes::new_rect([x, 0.0], [x + 5.0, 5.0], 0.0, None)
        }],
        ..Default::default()
    };
    let placed = |n, part, x| PartInstance {
        id: id(n),
        part: id(part),
        x,
        ..Default::default()
    };
    let inner = PartInstance {
        rot_deg: 90.0,
        lock: true,
        ..placed(720, 700, 12.5)
    };
    f.data.parts = vec![
        part(700, 0.0),
        PartDef {
            children: vec![inner],
            ..part(710, 30.0)
        },
    ];
    f.data.instances = vec![placed(721, 700, 50.0), placed(722, 710, 80.0)];
    let (_, v) = json(&["inspect", &save(&f, &temp("nested"))]);
    let parts = v["project"]["parts"].as_array().unwrap();
    assert_eq!(parts[0]["instances"].as_array().unwrap().len(), 0);
    let held = parts[1]["instances"].as_array().unwrap();
    assert_eq!(held.len(), 1);
    let h = &held[0];
    assert_eq!((&h["id"], &h["part"]), (&720.into(), &700.into()));
    assert_eq!((&h["name"], &h["locked"]), (&"P700".into(), &true.into()));
    assert_eq!(
        (&h["x_mm"], &h["rotation_deg"]),
        (&12.5.into(), &90.0.into())
    );
    assert_eq!(v["project"]["instances"].as_array().unwrap().len(), 2);
}

/// Every field of the report. Removing or renaming one breaks the programs that read it: that takes a new `inspect::PROTOCOL`.
#[test]
fn the_field_names_are_pinned() {
    fn walk(v: &Value, at: &str, out: &mut BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                for (k, v) in m {
                    let path = format!("{at}.{k}");
                    walk(v, &path, out);
                    out.insert(path);
                }
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, at, out)),
            _ => {}
        }
    }
    let mut f = load("parts");
    f.data.groups.push(patiocnc_core::model::ShapeGroup {
        id: 900,
        name: "G".into(),
        locked: false,
        // a group without a text goes when the file is opened
        text: serde_json::from_value(serde_json::json!({
            "content": "G", "font": "Hack", "size": 8.0, "spacing": 0.0, "align": "Left"
        }))
        .unwrap(),
        linked: None,
        generated: None,
    });
    f.data.arrays.push(patiocnc_core::model::GridArray {
        id: 901,
        ..Default::default()
    });
    f.data.clamps.push(patiocnc_core::model::Clamp {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
        height: 1.0,
    });
    // A placed text in a Part has its own group namespace.
    f.data.parts[0].groups.push(f.data.groups[0].clone());
    f.data.parts[0].loops[0].grp = Some(900);
    // a group in a Part
    let inner = PartDef {
        id: ObjectId::from_wire(902),
        loops: vec![shapes::new_circle([5.0, 5.0], 2.0, None)],
        ..Default::default()
    };
    f.data.parts[0].children.push(PartInstance {
        id: ObjectId::from_wire(903),
        part: inner.id,
        ..Default::default()
    });
    f.data.parts.push(inner);
    let mut got = BTreeSet::new();
    for f in [f, inlay_on_two_sheets()] {
        let (_, v) = json(&["validate", &save(&f, &temp("fields"))]);
        walk(&v, "", &mut got);
    }
    let got: Vec<_> = got
        .iter()
        .map(|k| k.trim_start_matches('.'))
        // what a diagnostic's numbers are called is the diagnostics' contract
        .filter(|k| !k.starts_with("problems.values"))
        .collect();
    let want: Vec<&str> = include_str!("data/cli_json_fields.txt").lines().collect();
    assert_eq!(got, want, "got:\n{}", got.join("\n"));
}

#[test]
fn validate_checks_the_return_to_work_zero_at_the_final_height() {
    let mut f = load("two_ops_toolchange");
    let d = &mut f.data;
    d.ops.truncate(1);
    d.ops[0].p.kind = OpKind::Online;
    d.loops.truncate(1);
    d.loops[0] = LoopData {
        id: d.loops[0].id,
        ops: vec![d.ops[0].id],
        pts: Points::new(vec![10000, 10000, 40000, 10000, 40000, 30000]),
        ..Default::default()
    };
    d.job.safe = 5.0;
    d.machine.as_mut().unwrap().park = Some(6.0);
    d.clamps.push(patiocnc_core::model::Clamp {
        x: 23.0,
        y: 17.0,
        w: 2.0,
        h: 2.0,
        height: 10.0,
    });
    let validate = |f: &ProjectFile| json(&["validate", &save(f, &temp("return"))]);
    let (code, v) = validate(&f);
    assert_eq!(code, 3, "{v:#}");
    let hit = v["problems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["code"] == "check.clamp")
        .unwrap();
    assert_eq!(hit["at"][2], 6.0);
    f.data.machine.as_mut().unwrap().park = Some(12.0);
    assert_eq!(validate(&f).0, 0);
    f.data.machine.as_mut().unwrap().park = None;
    assert_eq!(validate(&f).0, 3);
}
