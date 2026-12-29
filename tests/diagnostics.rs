//! The typed diagnostic model (R4.1a): every note and every failure carries a stable code, its operation (position and id) when it
//! has one, and the context a workspace needs to take the user to the operation and setting, without reading the sentence.
use patiocnc_core::opkind::Setting;
use patiocnc_core::toolpath::{
    generate_cached, Cache, Cancel, GenError, Note, NoteCode, NoteLevel, Remedy,
};
use patiocnc_core::{load_project, sample::Kind, ProjectData, Units};
use std::path::PathBuf;

fn project(name: &str) -> ProjectData {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{name}.project.json"));
    load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data
}

const FIXTURES: &[&str] = &[
    "outside_holes",
    "tx35_two_tools",
    "two_ops_toolchange",
    "tabs",
    "pocket_island",
    "flute_column",
    "imperial_center",
    "parts",
    "rack_two_tools",
];

fn failure(d: &ProjectData) -> Note {
    match generate_cached(d, Units::Metric, &Cache::new(), &Cancel::never()) {
        Err(GenError::Failed(n)) => *n,
        Err(GenError::Cancelled) => panic!("not cancelled"),
        Ok(_) => panic!("expected a failure"),
    }
}

/// A note about an operation names it twice, by position and by id, and the two agree with the project; the same generation gives
/// the same diagnostics, context included.
#[test]
fn notes_name_their_operation_by_position_and_id_deterministically() {
    let mut all: Vec<(&str, ProjectData)> = FIXTURES.iter().map(|n| (*n, project(n))).collect();
    let mut f = shapes::blank_project();
    patiocnc_core::sample::fill_kind(&mut f.data, false, Kind::TwoSheets).unwrap();
    let jobs = patiocnc_core::sheets::jobs(&f.data).into_iter();
    all.extend(jobs.map(|job| ("a sheet of the box", job.data.into_owned())));
    for (name, d) in all {
        let a = generate_cached(&d, Units::Metric, &Cache::new(), &Cancel::never())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let b = generate_cached(&d, Units::Metric, &Cache::new(), &Cancel::never()).unwrap();
        assert_eq!(a.notes, b.notes, "{name}: diagnostics are deterministic");
        for n in &a.notes {
            assert_ne!(
                n.level,
                NoteLevel::Error,
                "{name}: only failures are errors"
            );
            if let Some(k) = n.op {
                assert_eq!(
                    n.context().operation,
                    Some(d.ops[k].id),
                    "{name}: {n} names operation {k} by id"
                );
            } else {
                assert!(n.context().operation.is_none(), "{name}: {n}");
            }
            let j = serde_json::to_value(n).unwrap();
            assert_eq!(j["code"], n.code.id());
            assert_eq!(j["level"], n.level.id());
        }
    }
}

/// A warm generation (prepare and plan from the cache) says exactly what the cold one said.
#[test]
fn cached_generation_gives_the_same_diagnostics() {
    for name in ["tx35_two_tools", "tabs", "vcarve_circle"] {
        let d = project(name);
        let cache = Cache::new();
        let cold = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
        let warm = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
        assert!(
            cache.stats().prepare_hits > 0,
            "{name}: the second run hits"
        );
        assert_eq!(cold.notes, warm.notes, "{name}");
        assert_eq!(cold.lines, warm.lines, "{name}");
    }
}

/// A depth that is not positive is the operation's own depth row, not its tool: the refusal says so and leads there; a tool's
/// numbers lead to the tool.
#[test]
fn a_zero_depth_leads_to_the_depth_and_a_bad_tool_to_the_tool() {
    let mut d = project("two_ops_toolchange");
    d.ops[1].p.depth = 0.0;
    let n = failure(&d);
    assert_eq!(n.code, NoteCode::CutValues);
    assert_eq!(n.text, "Operation 2: check the depth");
    assert_eq!(
        n.remedy(),
        Remedy::Setting {
            op: Some(1),
            setting: Setting::Depth
        }
    );
    let mut d = project("two_ops_toolchange");
    let id = d.ops[1].p.tool.clone();
    d.tools.iter_mut().find(|t| t.id == id).unwrap().feed = 0.0;
    let n = failure(&d);
    assert_eq!(n.code, NoteCode::CutValues);
    assert_eq!(n.context().setting, None);
    assert!(
        matches!(n.remedy(), Remedy::Tool { .. }),
        "{:?}",
        n.remedy()
    );
}

/// An operation without a tool stops the generation with a coded failure about that operation's tool row; the sentence is the one
/// it has always been.
#[test]
fn a_missing_tool_is_a_coded_failure_naming_operation_and_setting() {
    let mut d = project("two_ops_toolchange");
    d.ops[1].p.tool = String::new();
    let n = failure(&d);
    assert_eq!(n.level, NoteLevel::Error);
    assert_eq!(n.code, NoteCode::NoTool);
    assert_eq!(n.op, Some(1));
    assert_eq!(n.context().operation, Some(d.ops[1].id));
    assert_eq!(n.context().setting, Some(Setting::Tool));
    assert_eq!(
        n.remedy(),
        Remedy::Setting {
            op: Some(1),
            setting: Setting::Tool
        }
    );
    assert_eq!(n.text, "Operation 2: choose a tool (Manage… to create one)");
    // the string wrappers keep the sentence
    assert_eq!(
        patiocnc_core::generate(&d, Units::Metric).unwrap_err(),
        n.text
    );
}

/// Nothing to cut is its own code, for the job as a whole.
#[test]
fn no_toolpath_is_a_coded_job_failure() {
    let mut d = project("outside_holes");
    d.loops.clear();
    let n = failure(&d);
    assert_eq!(n.code, NoteCode::NoToolpath);
    assert_eq!(n.op, None);
    assert!(n.text.starts_with("No toolpath"), "{n}");
}

/// A refusal about one operation is of that operation, so its row can say so, and names it once.
#[test]
fn a_refusal_about_one_operation_names_it() {
    let narrow = |d: &mut ProjectData| {
        let own = d.ops[1].id;
        d.loops.clear();
        d.ops[1].p.kind = OpKind::Pocket;
        (d.loops).push(shapes::new_rect([5.0, 5.0], [15.0, 6.0], 0.0, Some(own)));
    };
    for too_narrow in [false, true] {
        let mut d = project("two_ops_toolchange");
        let code = if too_narrow {
            narrow(&mut d);
            NoteCode::NoToolpath
        } else {
            d.ops[1].p.depth = f64::NAN;
            NoteCode::OutOfRange
        };
        let n = failure(&d);
        assert_eq!((n.code, n.op), (code, Some(1)), "{n}");
        assert_eq!(n.context().operation, Some(d.ops[1].id));
        assert_eq!(n.text.matches("Operation 2").count(), 1, "{n}");
    }
}

/// A number no machine could use is refused with its code before anything is prepared.
#[test]
fn out_of_range_input_is_coded() {
    let mut d = project("outside_holes");
    d.ops[0].p.depth = f64::NAN;
    let n = failure(&d);
    assert_eq!(n.code, NoteCode::OutOfRange, "{n}");
}

/// A cancelled generation is not a failure and has no diagnostic.
#[test]
fn cancellation_is_not_a_failure() {
    let d = project("outside_holes");
    let c = Cancel::new();
    c.cancel();
    let e = generate_cached(&d, Units::Metric, &Cache::new(), &c).unwrap_err();
    assert_eq!(e, GenError::Cancelled);
    assert!(e.note().is_none());
}

/// The linked-shape refusal has its code whichever entry point runs it: the sheets' preparation (the GUI and CLI path) checks it first.
#[test]
fn a_linked_shape_refusal_is_coded_on_every_entry_point() {
    use patiocnc_core::shapes::linked::Feature;
    let mut d = project("parts");
    let mut g: patiocnc_core::model::ShapeGroup =
        serde_json::from_value(serde_json::json!({"id": 900, "name": "g"})).unwrap();
    g.linked = Some(Feature::Fillet {
        source: patiocnc_core::ids::ObjectId::from_wire(1),
        radius_mm: 1.0,
        corners: None,
        point_count: None,
    });
    // a result in a placed group, cut there, whose source is gone
    d.parts[0].groups.push(g);
    let cut = d.parts[0].loops.iter_mut().find(|l| !l.ops.is_empty());
    cut.unwrap().grp = Some(900);
    let n = failure(&d);
    assert_eq!(n.code, NoteCode::LinkedShape, "{n}");
    match patiocnc_core::sheets::generate_cached(&d, Units::Metric, &Cache::new(), &Cancel::never())
    {
        Err(GenError::Failed(p)) => {
            assert_eq!(p.code, NoteCode::LinkedShape, "{p}");
            assert_eq!(p.text, n.text);
            assert_eq!(p.remedy(), Remedy::Shapes { op: None });
        }
        other => panic!("expected the linked refusal: {:?}", other.map(|_| ())),
    }
}

/// The serialized `setting` is the setting's name: external consumers key on it, so a rename is a contract change.
#[test]
fn setting_names_in_diagnostics_are_pinned() {
    let names: Vec<String> = Setting::ROWS.iter().map(|s| s.name()).collect();
    assert_eq!(
        names.join(" "),
        "Shapes Layers Preset Dir Tool Ramp Rest Corners WallLeave FinishPass CutThrough Depth PassDepth BoreAngle ChamferSide Overrun Lift Repeat Dwell Join \
         Hatch HatchLines Tool2 Fit Sheet SheetStock Flat FlatPass FlatStock FlatCusp VbitPass Tabs TabLayout Helix Clearing Adaptive \
         Trochoidal CornerSlow Lead Air Pause Custom Custom2 Rough RoughStepover RoughLeave Finish FinishStepover FinishLines \
         DetailStepover FluteProfile FlutePattern"
    );
    for s in [
        Setting::HelixCircle,
        Setting::HelixAngle,
        Setting::TabCount,
        Setting::TabWidth,
        Setting::TabHeight,
        Setting::HatchAngle,
        Setting::HatchGap,
        Setting::ThroughOffset,
    ] {
        assert!(!s.name().is_empty());
    }
}

// ---- strategies (R4.1a step 2) ----

use patiocnc_core::ids::OperationId;
use patiocnc_core::model::Operation;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::role::ToolRole;
use patiocnc_core::shapes;
use patiocnc_core::toolpath::{Output, Unit};

/// Every `*.project.json` file under `dir`, recursively.
fn project_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    entries.sort_by_key(|e| e.path());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            project_files(&p, out);
        } else if p.to_string_lossy().ends_with(".project.json") {
            out.push(p);
        }
    }
}

/// The projects the fixtures and the golden matrix generate: `tests/data/*.project.json` (the reference inputs of `tests/data/tx35/`
/// included, read only), every example and every built-in sample.
fn every_project() -> Vec<(String, ProjectData)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    project_files(&root.join("tests/data"), &mut files);
    project_files(&root.join("examples"), &mut files);
    let mut v: Vec<(String, ProjectData)> = files
        .into_iter()
        .filter_map(|p| {
            let d = load_project(&std::fs::read_to_string(&p).ok()?).ok()?.data;
            let name = p.strip_prefix(&root).unwrap_or(&p).display().to_string();
            Some((name, d))
        })
        .collect();
    use patiocnc_core::sample::{fill_kind, Kind};
    for k in [
        Kind::NamePlate,
        Kind::Box,
        Kind::Relief,
        Kind::ShapedRelief,
        Kind::Oval,
        Kind::DiamondSign,
        Kind::FlutedColumn,
    ] {
        let mut f = shapes::blank_project();
        fill_kind(&mut f.data, false, k).unwrap();
        v.push((format!("sample {k:?}"), f.data));
    }
    v
}

/// What every strategy note must be: coded, about its operation (by position and id) whenever it names a setting or a tool, and
/// at the level its sign says.
fn check_strategy_notes(name: &str, d: &ProjectData, notes: &[Note]) {
    for n in notes {
        if n.op.is_some() {
            assert_ne!(n.code, NoteCode::Other, "{name}: `{n}` has a code");
        }
        let c = n.context();
        if c.setting.is_some() || c.role.is_some() {
            let k =
                n.op.unwrap_or_else(|| panic!("{name}: `{n}` names its operation"));
            assert_eq!(c.operation, Some(d.ops[k].id), "{name}: `{n}`");
            // the setting is one the operation's card shows for its tools: the workspace can take the user to it
            if let Some(setting) = c.setting {
                let op = &d.ops[k];
                assert!(
                    patiocnc_core::opkind::visible(op.p.kind, setting.row(), &op.p, &d.tools),
                    "{name}: `{n}` names {setting:?}, which this {:?} card does not show",
                    op.p.kind
                );
            }
        }
        let warn = n.text.starts_with('⚠');
        assert_eq!(
            n.level == NoteLevel::Warning,
            warn,
            "{name}: `{n}` is a warning iff signed"
        );
        assert_ne!(n.level, NoteLevel::Error, "{name}: `{n}`");
    }
}

/// Every note of every fixture, example and sample that generates is typed; the failures of those that do not are coded too.
#[test]
fn every_strategy_note_is_typed() {
    let all = every_project();
    assert!(all.len() > 20, "{} projects", all.len());
    let mut generated = 0;
    for (name, d) in &all {
        match generate_cached(d, Units::Metric, &Cache::new(), &Cancel::never()) {
            Ok(out) => {
                generated += 1;
                check_strategy_notes(name, d, &out.notes);
            }
            Err(GenError::Failed(n)) => {
                assert_eq!(n.level, NoteLevel::Error, "{name}");
                if n.op.is_some() {
                    assert_ne!(n.code, NoteCode::Other, "{name}: `{n}` has a code");
                }
                // a refusal that names a setting names one the operation's form shows
                if let (Some(k), Some(setting)) = (n.op, n.context().setting) {
                    let op = &d.ops[k];
                    assert!(
                        patiocnc_core::opkind::shows(op.p.kind, setting.row(), &op.p),
                        "{name}: `{n}` names {setting:?}, which a {:?} does not show",
                        op.p.kind
                    );
                }
            }
            Err(GenError::Cancelled) => panic!("{name}: not cancelled"),
        }
    }
    assert!(generated > 20, "{generated} projects generated");
}

fn generate_ok(d: &ProjectData) -> Output {
    generate_cached(d, Units::Metric, &Cache::new(), &Cancel::never()).unwrap()
}

fn find(out: &Output, code: NoteCode) -> Note {
    out.notes
        .iter()
        .find(|n| n.code == code)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "no {}: {:?}",
                code.id(),
                out.notes.iter().map(|n| &n.text).collect::<Vec<_>>()
            )
        })
}

fn value(n: &Note, name: &str) -> f64 {
    n.context()
        .values
        .iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("`{n}` has no value {name}"))
        .value
}

/// One operation of `kind` with the bundled tool `tool` on a blank project, cutting `loops`.
fn one_op(
    kind: OpKind,
    tool: &str,
    depth: f64,
    loops: impl Fn(Option<OperationId>) -> Vec<patiocnc_core::model::LoopData>,
) -> ProjectData {
    let mut d = shapes::blank_project().data;
    let id = d
        .tools
        .iter()
        .find(|t| t.name == tool)
        .unwrap_or_else(|| panic!("no {tool}"))
        .id
        .clone();
    let mut p = shapes::default_op_params(&id);
    p.kind = kind;
    p.depth = depth;
    let oid = OperationId::from_wire(1).unwrap();
    d.ops.push(Operation {
        name: String::new(),
        id: oid,
        p,
    });
    d.oid = 1;
    d.act = Some(oid);
    d.loops.extend(loops(Some(oid)));
    d
}

/// A pocket's Corners tool that is not in the tool list: the note is about the Rest row and the second tool.
#[test]
fn pocket_rest_note_names_the_rest_row_and_the_second_tool() {
    let mut d = one_op(OpKind::Pocket, "6 mm flat end mill", 4.0, |op| {
        vec![shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, op)]
    });
    d.ops[0].p.rest = Some("no-such-tool".into());
    let n = find(&generate_ok(&d), NoteCode::PocketRestMissing);
    assert_eq!(n.level, NoteLevel::Warning);
    assert_eq!(n.op, Some(0));
    assert_eq!(n.context().operation, Some(d.ops[0].id));
    assert_eq!(n.context().setting, Some(Setting::Rest));
    assert_eq!(n.context().role, Some(ToolRole::Second));
    assert_eq!(
        n.text,
        "⚠ Op 1: the corners are not cleared: the Corners tool is not in the tool list. Choose another one."
    );

    // a Corners tool as large as the main tool: the note names that tool and both diameters, unrounded
    let big = d
        .tools
        .iter()
        .find(|t| t.name == "6 mm flat end mill")
        .unwrap()
        .id
        .clone();
    d.ops[0].p.rest = Some(big.clone());
    let n = find(&generate_ok(&d), NoteCode::PocketRestNotSmaller);
    assert_eq!(n.context().setting, Some(Setting::Rest));
    assert_eq!(
        (n.context().role, n.context().tool.as_deref()),
        (Some(ToolRole::Second), Some(big.as_str()))
    );
    assert_eq!(value(&n, "diameter"), 6.0);
    assert_eq!(n.context().values[0].unit, Unit::Mm);
}

/// Tabs at least as high as the cut is deep are skipped: the note points at the tab height and quotes both numbers.
#[test]
fn profile_tabs_skipped_note_names_the_tab_height() {
    let mut d = one_op(OpKind::Outside, "3 mm flat end mill", 3.0, |op| {
        vec![shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, op)]
    });
    d.ops[0].p.tabs = true;
    d.ops[0].p.tab_h = Some(5.0);
    let n = find(&generate_ok(&d), NoteCode::TabsSkipped);
    assert_eq!(n.op, Some(0));
    assert_eq!(n.context().setting, Some(Setting::TabHeight));
    assert_eq!(
        n.text,
        "Op 1: the holding tabs are left out: the cut is not deep enough for them, and does not go through the stock."
    );
    assert_eq!(value(&n, "depth"), 3.0);
    assert_eq!(value(&n, "height"), 5.0);

    // through the stock they are missed: what is cut out comes loose
    d.stock.t = 3.0;
    let n = find(&generate_ok(&d), NoteCode::TabsSkipped);
    assert_eq!(n.level, NoteLevel::Warning);
    assert!(n.text.contains("Make them lower."), "{n}");
}

/// A Drill on a shape that is not a circle drills its centre and says so, about the operation's shapes.
#[test]
fn drill_non_circle_note_is_coded() {
    let d = one_op(OpKind::Drill, "3 mm flat end mill", 3.0, |op| {
        vec![
            shapes::new_circle([20.0, 20.0], 1.5, op),
            shapes::new_rect([40.0, 40.0], [44.0, 43.0], 0.0, op),
        ]
    });
    let n = find(&generate_ok(&d), NoteCode::DrillNonCircle);
    assert_eq!(n.level, NoteLevel::Warning);
    assert_eq!(n.op, Some(0));
    assert_eq!(n.context().operation, Some(d.ops[0].id));
    assert_eq!(n.context().setting, Some(Setting::Shapes));
    assert_eq!(value(&n, "shapes"), 1.0);
    assert_eq!(
        n.text,
        "⚠ Op 1: 1 shape is not a circle: only a hole is drilled at its centre."
    );
}

/// A V-bit that sticks out less than it cuts deep, with the holder check on: the failure names the operation, the V-carve depth,
/// the tool and both numbers, and keeps its sentence.
#[test]
fn vcarve_holder_reach_is_a_coded_failure() {
    let mut d = project("vcarve_circle");
    let k = d
        .ops
        .iter()
        .position(|o| o.p.kind == OpKind::VCarve)
        .expect("a V-carve");
    let tool = d.ops[k].p.tool.clone();
    generate_ok(&d);
    let m = d.machine.get_or_insert_with(Default::default);
    m.holder_on = true;
    m.holder = Some(25.0);
    d.tools.iter_mut().find(|t| t.id == tool).unwrap().stick = 0.2;
    let n = failure(&d);
    assert_eq!(n.code, NoteCode::HolderReach, "{n}");
    assert_eq!(n.level, NoteLevel::Error);
    assert_eq!(n.op, Some(k));
    assert_eq!(n.context().operation, Some(d.ops[k].id));
    assert_eq!(n.context().setting, Some(Setting::Depth));
    assert_eq!(
        (n.context().role, n.context().tool.as_deref()),
        (Some(ToolRole::Main), Some(tool.as_str()))
    );
    assert_eq!(value(&n, "stick"), 0.2);
    assert!(value(&n, "depth") > 0.2, "{n}");
    assert!(n.text.contains("the holder would reach the stock"), "{n}");
    assert_eq!(n.code.id(), "tool.holder-reach");
}

// ---------- the independent read-back (R4.1a step 3) ----------

/// The TX-35 post with one template replaced: a post that writes something else than the program.
fn tx35_with(old: &str, new: &str) -> patiocnc_core::post::Package {
    tx35_with_all(&[(old, new)])
}
fn tx35_with_all(edits: &[(&str, &str)]) -> patiocnc_core::post::Package {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut src = std::fs::read_to_string(root.join("examples/machines/tx35/post.toml")).unwrap();
    for (old, new) in edits {
        assert!(src.contains(old), "{old}");
        src = src.replace(old, new);
    }
    patiocnc_core::post::Package::load("tx35/post.toml", &src).unwrap()
}

fn read_back_failure(post: &patiocnc_core::post::Package) -> Note {
    let props = std::collections::BTreeMap::new();
    match patiocnc_core::toolpath::generate_cached_with(
        &project("tx35_two_tools"),
        Units::Metric,
        post,
        &props,
        &Cache::new(),
        &Cancel::never(),
    ) {
        Err(GenError::Failed(n)) => *n,
        other => panic!("expected a refusal, got {:?}", other.map(|o| o.notes)),
    }
}

/// The text line a sentence names ("G-code line 12 (…)").
fn named_line(text: &str) -> Option<usize> {
    let rest = text.split("G-code line ").nth(1)?;
    rest.split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

#[test]
fn a_tool_change_refusal_names_its_text_line() {
    let n = read_back_failure(&tx35_with("G43H{tool.offset}\n", ""));
    assert_eq!(n.code, NoteCode::ToolChangeCheck, "{}", n.text);
    assert_eq!(n.level, NoteLevel::Error);
    assert_eq!(n.code.id(), "verification.tool-change");
    let line = n.context().line.expect("the line");
    assert_eq!(named_line(&n.text), Some(line), "{}", n.text);
    assert_eq!(n.remedy(), Remedy::Post);
}

#[test]
fn a_move_refusal_names_its_text_line_but_not_an_event_from_the_post() {
    // Z left out of every cutting move: the plunges are not in the text
    let n = read_back_failure(&tx35_with(
        r#"on_linear   = "{G}{X}{Y}{Z}{F}""#,
        r#"on_linear   = "{G}{X}{Y}{F}""#,
    ));
    assert_eq!(n.code, NoteCode::Crosscheck, "{}", n.text);
    let line = n.context().line.expect("the line");
    assert_eq!(named_line(&n.text), Some(line), "{}", n.text);
    // the event is the one the cross-check's own walk expected: a move of the program, not one read from the post's source map
    let d = project("tx35_two_tools");
    let program = patiocnc_core::toolpath::generate_cached(
        &d,
        Units::Metric,
        &Cache::new(),
        &Cancel::never(),
    )
    .unwrap()
    .program;
    let j = n
        .context()
        .event
        .expect("the event the text should have written");
    assert!(
        matches!(
            program.events.get(j),
            Some(
                patiocnc_core::program::Event::Feed { .. }
                    | patiocnc_core::program::Event::Rapid { .. }
                    | patiocnc_core::program::Event::Arc(_)
            )
        ),
        "{:?}",
        program.events.get(j)
    );
}

/// A note's line names the line of the text as exported: lines put in front of it (the summary header, split markers) move it.
#[test]
fn a_hazard_line_follows_lines_inserted_before_it() {
    let post = tx35_with("?spindle_on: {S}M03", "?spindle_on: M03");
    let props = std::collections::BTreeMap::new();
    let mut o = patiocnc_core::toolpath::generate_cached_with(
        &project("tx35_two_tools"),
        Units::Metric,
        &post,
        &props,
        &Cache::new(),
        &Cancel::never(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let line_of = |o: &patiocnc_core::toolpath::Output| {
        o.notes
            .iter()
            .find(|n| n.code == NoteCode::ReadbackNoSpeed)
            .and_then(|n| n.context().line)
            .unwrap()
    };
    let before = line_of(&o);
    assert!(
        o.lines[before - 1].contains("M03"),
        "{}",
        o.lines[before - 1]
    );
    let text_of = |o: &patiocnc_core::toolpath::Output| {
        o.notes
            .iter()
            .find(|n| n.code == NoteCode::ReadbackNoSpeed)
            .map(|n| n.text.clone())
            .unwrap()
    };
    assert!(
        text_of(&o).contains(&format!("line {before}:")),
        "{}",
        text_of(&o)
    );
    o.insert_lines(0, vec!["(a)".into(), "(b)".into()]);
    let after = line_of(&o);
    assert_eq!(after, before + 2);
    // the sentence names the line as exported too
    assert!(
        text_of(&o).contains(&format!("line {after}:")),
        "{}",
        text_of(&o)
    );
    assert!(o.lines[after - 1].contains("M03"), "{}", o.lines[after - 1]);
    // a line inserted after it leaves it where it is
    let end = o.lines.len();
    o.insert_lines(end, vec!["(c)".into()]);
    assert_eq!(line_of(&o), after);
}

/// Moves in the machine's own start or end code are fixed in the machine's settings, where that code is.
#[test]
fn unchecked_machine_moves_resolve_to_the_machine() {
    let n = Note::info("x").code(NoteCode::UncheckedMachineMoves);
    assert_eq!(n.remedy(), Remedy::Machine);
}

#[test]
fn a_hazard_in_the_text_is_a_coded_note_with_its_line() {
    // a spindle stop that does not stop it: the program ends with the spindle running
    let post = tx35_with_all(&[
        ("?spindle_off: M5\n", "?spindle_off: G4 P0\n"),
        ("M30\n\"\"\"", "\"\"\""),
    ]);
    // the tool changes are judged without the stop, as for a changer whose macro stops the spindle
    let props = std::collections::BTreeMap::from([(
        "stop_spindle_before_tool_change".to_string(),
        patiocnc_core::post::PropValue::Bool(false),
    )]);
    let o = patiocnc_core::toolpath::generate_cached_with(
        &project("tx35_two_tools"),
        Units::Metric,
        &post,
        &props,
        &Cache::new(),
        &Cancel::never(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let n = o
        .notes
        .iter()
        .find(|n| n.code == NoteCode::ReadbackSpindleRunning)
        .unwrap_or_else(|| panic!("{:?}", o.notes));
    assert_eq!(n.level, NoteLevel::Warning);
    assert_eq!(n.code.id(), "verification.spindle-left-running");
    // the program as a whole: no line
    assert_eq!(n.context().line, None);
    assert_eq!(n.remedy(), Remedy::Post);
    for n in &o.notes {
        if n.code.category() == patiocnc_core::toolpath::Category::Verification {
            if let Some(line) = n.context().line {
                assert_eq!(named_line(&n.text), Some(line), "{}", n.text);
            }
        }
    }
}

#[test]
fn a_hazard_on_a_line_names_it() {
    // the start of the spindle without its speed
    let post = tx35_with("?spindle_on: {S}M03", "?spindle_on: M03");
    let props = std::collections::BTreeMap::new();
    let r = patiocnc_core::toolpath::generate_cached_with(
        &project("tx35_two_tools"),
        Units::Metric,
        &post,
        &props,
        &Cache::new(),
        &Cancel::never(),
    );
    let notes = match r {
        Ok(o) => o.notes,
        Err(e) => panic!("{e}"),
    };
    let n = notes
        .iter()
        .find(|n| n.code == NoteCode::ReadbackNoSpeed)
        .unwrap_or_else(|| panic!("{notes:?}"));
    let line = n.context().line.expect("the line");
    assert_eq!(named_line(&n.text), Some(line), "{}", n.text);
    let lines = n
        .context()
        .values
        .iter()
        .find(|v| v.name == "lines")
        .unwrap();
    assert!(lines.value >= 2.0, "one start per tool: {lines:?}");
}

/// The flat end mill's custom feeds of an inlay are in the Custom row (its second block): the note names it and the tool role.
#[test]
fn the_flat_end_mills_custom_feeds_note_names_the_custom_row() {
    use patiocnc_core::shapes::{add_operation, blank_project, new_rect};
    let mut f = blank_project();
    let d = &mut f.data;
    d.loops
        .push(new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    assert!(add_operation(d, &sel, OpKind::Inlay).is_none());
    let mut m = d.machine.clone().unwrap_or_default();
    m.feed_max = Some(500.0);
    d.machine = Some(m);
    d.ops[0].p.custom2 = Some(patiocnc_core::model::CustomFeeds {
        feed: Some(5000.0),
        ..Default::default()
    });
    let d = f.data;
    let out = generate_ok(&d);
    let n = out
        .notes
        .iter()
        .find(|n| n.code == NoteCode::CustomFeedsHeld && n.text.contains("(flat end mill)"))
        .unwrap_or_else(|| panic!("{:?}", out.notes));
    assert_eq!(n.context().setting, Some(Setting::Custom));
    assert_eq!(n.context().role, Some(ToolRole::Second));
    assert_eq!(n.context().operation, Some(d.ops[0].id));
    assert!(patiocnc_core::opkind::shows(
        OpKind::Inlay,
        Setting::Custom,
        &d.ops[0].p
    ));
    assert_eq!(
        n.remedy(),
        Remedy::Setting {
            op: Some(0),
            setting: Setting::Custom
        }
    );
}

/// Rest machining with a ball-nose main tool: the card hides the Rest row (it needs a flat main tool), so the note points at the
/// main tool, whose shape is the cause, not at the hidden row or the cleanup tool.
#[test]
fn a_note_about_a_hidden_row_points_at_the_main_tool() {
    let mut d = one_op(OpKind::Pocket, "6 mm ball nose", 3.0, |op| {
        vec![shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, op)]
    });
    let flat = d
        .tools
        .iter()
        .find(|t| t.name == "2 mm flat end mill")
        .unwrap()
        .id
        .clone();
    d.ops[0].p.rest = Some(flat);
    let n = find(&generate_ok(&d), NoteCode::PocketRestNeedsFlat);
    let c = n.context();
    assert!(!patiocnc_core::opkind::visible(
        OpKind::Pocket,
        Setting::Rest,
        &d.ops[0].p,
        &d.tools
    ));
    assert_eq!(c.setting, Some(Setting::Tool));
    assert_eq!(c.role, Some(ToolRole::Main));
    assert_eq!(c.tool.as_deref(), Some(d.ops[0].p.tool.as_str()));
    // with a flat main tool and a ball cleanup tool the Rest row is on the card, and the note keeps it
    let mut e = d.clone();
    let ball = e.ops[0].p.tool.clone();
    e.ops[0].p.tool = e.ops[0].p.rest.take().unwrap();
    e.ops[0].p.rest = Some(ball);
    let n = find(&generate_ok(&e), NoteCode::PocketRestNeedsFlat);
    assert_eq!(n.context().setting, Some(Setting::Rest));
    assert_eq!(n.context().role, Some(ToolRole::Second));
}
