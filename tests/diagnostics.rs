//! The typed diagnostic model (R4.1a): every note and every failure carries a stable code, its operation (position and id) when it
//! has one, and the context a workspace needs to take the user to the operation and setting, without reading the sentence.
use patiocnc_core::opkind::Setting;
use patiocnc_core::toolpath::{
    generate_cached, Cache, Cancel, GenError, Note, NoteCode, NoteLevel, Remedy,
};
use patiocnc_core::{load_project, ProjectData, Units};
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
    for name in FIXTURES {
        let d = project(name);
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

/// The linked-shape refusal has its code whichever entry point runs it: the pieces split (the GUI and CLI path) checks it first.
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
    d.parts[0].groups.push(g);
    let n = failure(&d);
    assert_eq!(n.code, NoteCode::LinkedShape, "{n}");
    match patiocnc_core::pieces::generate_parts_cached(
        &d,
        Units::Metric,
        &Cache::new(),
        &Cancel::never(),
    ) {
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
        "Shapes Layers Preset Dir Tool Ramp Rest Corners WallLeave FinishPass Depth PassDepth BoreAngle Lift Repeat Dwell Join \
         Hatch HatchLines Tool2 Fit Piece PieceStock Flat FlatPass FlatStock FlatCusp Tabs TabLayout Helix Clearing Adaptive \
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
    ] {
        assert!(!s.name().is_empty());
    }
}
