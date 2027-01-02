//! Cache keys follow every input the resolver hands a strategy (`toolpath::input`): after an edit of any of them, used or not,
//! the cached generation equals one without a cache. Split from `cache.rs`, whose helpers it shares.
use super::cache::{assert_outputs_identical, golden_machine, sample_project};
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{Operation, ProjectData, Tool, Units};
use patiocnc_core::sample::Kind;
use patiocnc_core::toolpath::{generate_cached, Cache, Cancel, GenError};
use patiocnc_core::{generate, machines, shapes};

/// A V-carve with a flat clearing tool, a pocket whose tool is too wide for its shape (so the advice names library tools), and an
/// outside profile with manual tabs and a start point: the operations whose inputs the resolver hands out.
fn resolved_inputs_project() -> ProjectData {
    use patiocnc_core::model::TabPt;
    use patiocnc_core::opkind::OpKind;
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    machines::apply_to_project(d, &golden_machine());
    d.stock.w = 200.0;
    d.stock.h = 100.0;
    let flat = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .unwrap()
        .id
        .clone();
    let vbit = d
        .tools
        .iter()
        .find(|t| t.shape == "vbit")
        .unwrap()
        .id
        .clone();
    let mut v = shapes::default_op_params(&vbit);
    v.kind = OpKind::VCarve;
    v.depth = 3.0;
    v.flat = Some(1.0);
    v.tool2 = Some(flat.clone());
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p: v,
    });
    let mut p = shapes::default_op_params(&flat);
    p.kind = OpKind::Pocket;
    p.depth = 2.0;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(2).unwrap(),
        p,
    });
    let mut o = shapes::default_op_params(&flat);
    o.kind = OpKind::Outside;
    o.depth = 6.0;
    o.tabs = true;
    o.tab_pts = Some(vec![
        TabPt {
            s: ObjectId::from_wire(3),
            place: patiocnc_core::model::Place::new(1, 0.5),
        },
        TabPt {
            s: ObjectId::from_wire(3),
            place: patiocnc_core::model::Place::new(3, 0.5),
        },
    ]);
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(3).unwrap(),
        p: o,
    });
    for (id, op, a, b) in [
        (1, 1, [10.0, 10.0], [50.0, 30.0]),
        (2, 2, [60.0, 10.0], [61.5, 40.0]),
        (3, 3, [80.0, 10.0], [120.0, 40.0]),
    ] {
        let mut l = shapes::new_rect(a, b, 0.0, OperationId::from_wire(op));
        l.id = ObjectId::from_wire(id);
        d.loops.push(l);
    }
    d.loops[2].start = shapes::places::round(&d.loops[2], 0.1);
    d.sid = 3;
    d.oid = 4;
    f.data
}

fn outcome(r: Result<patiocnc_core::Output, GenError>) -> Result<patiocnc_core::Output, String> {
    r.map_err(|e| match e {
        GenError::Failed(s) => s.text,
        GenError::Cancelled => "cancelled".into(),
    })
}

/// With the cache warm from the project before an edit, the cached generation after the edit equals a generation without any cache,
/// for every input the resolver hands a strategy (and for the values it leaves out).
pub(super) fn assert_cached_follows_each_edit(
    label: &str,
    base: &ProjectData,
    edits: Vec<(&str, Edit)>,
) {
    let never = Cancel::never();
    for (what, edit) in edits {
        let cache = Cache::new();
        let _ = generate_cached(base, Units::Metric, &cache, &never);
        let mut d = base.clone();
        edit(&mut d);
        let cached = outcome(generate_cached(&d, Units::Metric, &cache, &never));
        let uncached = outcome(generate_cached(
            &d,
            Units::Metric,
            &Cache::disabled(),
            &never,
        ));
        match (&cached, &uncached) {
            (Ok(a), Ok(b)) => assert_outputs_identical(&format!("{label}: {what}"), b, a),
            (Err(a), Err(b)) => assert_eq!(a, b, "{label}: {what}: errors differ"),
            _ => panic!(
                "{label}: {what}: cached {:?} vs uncached {:?}",
                cached.as_ref().err(),
                uncached.as_ref().err()
            ),
        }
    }
}

pub(super) type Edit = Box<dyn Fn(&mut ProjectData)>;

fn tool_mut(d: &mut ProjectData, op: usize) -> &mut Tool {
    let id = d.ops[op].p.tool.clone();
    d.tools.iter_mut().find(|t| t.id == id).unwrap()
}

#[test]
fn cached_matches_uncached_when_each_resolved_input_changes() {
    use patiocnc_core::model::CustomFeeds;
    let base = resolved_inputs_project();
    let first = generate(&base, Units::Metric).expect("the base project cuts");
    assert!(
        first
            .notes
            .iter()
            .any(|n| n.code == patiocnc_core::toolpath::NoteCode::ToolTooWideForShape),
        "the pocket's tool is too wide: {:?}",
        first.notes
    );
    let edits: Vec<(&str, Edit)> = vec![
        ("V-bit angle", Box::new(|d| tool_mut(d, 0).angle = 90.0)),
        (
            "shared flat end mill diameter",
            Box::new(|d| tool_mut(d, 1).dia += 0.5),
        ),
        (
            "tool notes, colour and unit system",
            Box::new(|d| {
                let t = tool_mut(d, 1);
                t.notes = "sharpen".into();
                t.sys = "in".into();
            }),
        ),
        ("flat depth", Box::new(|d| d.ops[0].p.flat = Some(0.5))),
        (
            "clearing pass depth",
            Box::new(|d| d.ops[0].p.flat_pass = Some(0.3)),
        ),
        (
            "clearing stock",
            Box::new(|d| d.ops[0].p.flat_stock = Some(0.2)),
        ),
        ("wall stock", Box::new(|d| d.ops[2].p.w_leave = Some(0.3))),
        (
            "custom feeds",
            Box::new(|d| {
                d.ops[2].p.custom = Some(CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
        ),
        (
            "second custom feeds",
            Box::new(|d| {
                d.ops[0].p.custom2 = Some(CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
        ),
        (
            "shape moved",
            Box::new(|d| shapes::translate(&mut d.loops[0], 2.0, 1.0)),
        ),
        (
            "start point",
            Box::new(|d| d.loops[2].start = shapes::places::round(&d.loops[2], 0.6)),
        ),
        (
            "manual tab moved",
            Box::new(|d| d.ops[2].p.tab_pts.as_mut().unwrap()[0].place.at = 0.25),
        ),
        (
            "manual tabs removed (manual, none placed)",
            Box::new(|d| d.ops[2].p.tab_pts = Some(vec![])),
        ),
        (
            "evenly spaced tabs",
            Box::new(|d| d.ops[2].p.tab_pts = None),
        ),
        (
            "shape renamed, locked, on another layer",
            Box::new(|d| {
                d.loops[2].name = "Frame".into();
                d.loops[2].lock = true;
                d.loops[2].lay = Some(patiocnc_core::ids::LayerId::from_wire(7));
            }),
        ),
        (
            "shape ids renumbered with their tabs",
            Box::new(|d| {
                d.loops[2].id = ObjectId::from_wire(9);
                for t in d.ops[2].p.tab_pts.as_mut().unwrap() {
                    t.s = ObjectId::from_wire(9);
                }
            }),
        ),
        ("safe height", Box::new(|d| d.job.safe += 2.0)),
        (
            "air cut",
            Box::new(|d| d.ops.iter_mut().for_each(|o| o.p.air = true)),
        ),
        ("stock thickness", Box::new(|d| d.stock.t = 5.0)),
        (
            "machine feed and spindle limits",
            Box::new(|d| {
                let m = d.machine.as_mut().unwrap();
                m.feed_max = Some(400.0);
                m.rpm_max = Some(9000.0);
            }),
        ),
        (
            "machine rapid and size",
            Box::new(|d| {
                let m = d.machine.as_mut().unwrap();
                m.rapid = 5000.0;
                m.x = 600.0;
            }),
        ),
        (
            "a small flat end mill added to the library",
            Box::new(|d| {
                let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
                t.id = "spare".into();
                t.name = "Spare 1.2".into();
                t.dia = 1.2;
                d.tools.push(t);
            }),
        ),
        (
            "a library flat end mill renamed",
            Box::new(|d| {
                let t = d
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|t| t.shape == "flat")
                    .unwrap();
                t.name = "Renamed".into();
                t.dia = 0.4;
            }),
        ),
    ];
    assert_cached_follows_each_edit("resolved inputs", &base, edits);

    // the advice really reads the library: the added tool is named
    let mut d = base.clone();
    let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
    t.id = "spare".into();
    t.name = "Spare 1.2".into();
    t.dia = 1.2;
    d.tools.push(t);
    let cache = Cache::new();
    let _ = generate_cached(&base, Units::Metric, &cache, &Cancel::never());
    let out = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
    assert!(
        out.notes.iter().any(|n| n.contains("Spare 1.2")),
        "{:?}",
        out.notes
    );
}

/// Profile and Pocket are keyed by their resolved settings (Ext 7c), not by their whole `OpParams`: after an edit of any of their
/// settings, used or not by their kind, the cached generation equals the uncached one.
#[test]
fn cached_matches_uncached_when_each_profile_and_pocket_setting_changes() {
    use patiocnc_core::opkind::OpKind;
    let base = resolved_inputs_project();
    // (operation index, setting, edit): op 1 is the pocket whose tool is too wide, op 2 the outside profile with manual tabs
    let small_rest = |d: &mut ProjectData| {
        let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
        t.id = "small".into();
        t.dia = 0.5;
        d.tools.push(t);
        "small".to_string()
    };
    let edits: Vec<(&str, Edit)> = vec![
        (
            "pocket: cleanup tool",
            Box::new(move |d| d.ops[1].p.rest = Some(small_rest(d))),
        ),
        (
            "pocket: missing cleanup tool",
            Box::new(|d| d.ops[1].p.rest = Some("gone".into())),
        ),
        ("pocket: adaptive", Box::new(|d| d.ops[1].p.adaptive = true)),
        ("pocket: trochoidal", Box::new(|d| d.ops[1].p.troch = true)),
        (
            "pocket: tabs (unused)",
            Box::new(|d| d.ops[1].p.tabs = true),
        ),
        (
            "pocket: lead (unused)",
            Box::new(|d| d.ops[1].p.lead = Some(2.0)),
        ),
        (
            "pocket: ramp",
            Box::new(|d| d.ops[1].p.ramp = !d.ops[1].p.ramp),
        ),
        (
            "pocket: direction",
            Box::new(|d| d.ops[1].p.dir = "conv".into()),
        ),
        (
            "pocket: pause",
            Box::new(|d| d.ops[1].p.pause = Some("Check".into())),
        ),
        ("profile: tabs off", Box::new(|d| d.ops[2].p.tabs = false)),
        (
            "profile: tab height",
            Box::new(|d| d.ops[2].p.tab_h = Some(1.0)),
        ),
        (
            "profile: evenly spaced tab width and count",
            Box::new(|d| {
                d.ops[2].p.tab_pts = None;
                d.ops[2].p.tab_w = Some(8.0);
                d.ops[2].p.tab_n = Some(2.0);
            }),
        ),
        ("profile: lead", Box::new(|d| d.ops[2].p.lead = Some(1.5))),
        (
            "profile: corners",
            Box::new(|d| d.ops[2].p.corners = Some("dogbone".into())),
        ),
        (
            "profile: helix",
            Box::new(|d| {
                d.ops[2].p.helix = true;
                d.ops[2].p.helix_d = Some(150.0);
            }),
        ),
        (
            "profile: corner slowing",
            Box::new(|d| d.ops[2].p.cslow = Some(40.0)),
        ),
        (
            "profile: stock to leave and finishing step",
            Box::new(|d| {
                d.ops[2].p.w_leave = Some(0.5);
                d.ops[2].p.f_pass = Some(1.0);
            }),
        ),
        (
            "profile: finishing step only (unused)",
            Box::new(|d| d.ops[2].p.f_pass = Some(1.0)),
        ),
        (
            "profile: clearing (unused)",
            Box::new(|d| d.ops[2].p.adaptive = true),
        ),
        (
            "profile: leftover second tool (unused)",
            Box::new(|d| d.ops[2].p.tool2 = d.ops[0].p.tool2.clone()),
        ),
        (
            "profile: inside",
            Box::new(|d| d.ops[2].p.kind = OpKind::Inside),
        ),
        (
            "profile: on the line",
            Box::new(|d| d.ops[2].p.kind = OpKind::Online),
        ),
        (
            "profile: pass depth",
            Box::new(|d| d.ops[2].p.pass_depth = Some(1.0)),
        ),
        (
            "profile: no tool",
            Box::new(|d| d.ops[2].p.tool = "gone".into()),
        ),
        (
            "profile to pocket",
            Box::new(|d| d.ops[2].p.kind = OpKind::Pocket),
        ),
    ];
    assert_cached_follows_each_edit("profile and pocket settings", &base, edits);

    // the cleanup tool cuts the pocket its main tool is too wide for
    let mut d = base.clone();
    d.ops[1].p.rest = Some(small_rest(&mut d));
    let out = generate(&d, Units::Metric).unwrap();
    assert!(
        out.notes.iter().any(|n| n.contains("Corners tool")),
        "{:?}",
        out.notes
    );
}

/// V-carve is keyed by its resolved settings (Ext 7c), not by its whole `OpParams`: after an edit of any of its settings, used or
/// not, and of its flat end mill, the cached generation equals the uncached one.
#[test]
fn cached_matches_uncached_when_each_vcarve_setting_changes() {
    use patiocnc_core::model::CustomFeeds;
    use patiocnc_core::opkind::OpKind;
    let base = resolved_inputs_project();
    // op 0 is the V-carve with a flat depth and a flat end mill to clear it
    let edits: Vec<(&str, Edit)> = vec![
        ("no flat depth", Box::new(|d| d.ops[0].p.flat = None)),
        (
            "deeper flat depth",
            Box::new(|d| d.ops[0].p.flat = Some(2.0)),
        ),
        ("no clearing tool", Box::new(|d| d.ops[0].p.tool2 = None)),
        (
            "missing clearing tool",
            Box::new(|d| d.ops[0].p.tool2 = Some("gone".into())),
        ),
        (
            "clearing tool is not a flat end mill",
            Box::new(|d| d.ops[0].p.tool2 = Some(d.ops[0].p.tool.clone())),
        ),
        (
            "clearing tool without a flat depth",
            Box::new(|d| {
                d.ops[0].p.flat = None;
                d.ops[0].p.flat_pass = Some(0.4);
            }),
        ),
        (
            "clearing pass and stock",
            Box::new(|d| {
                d.ops[0].p.flat_pass = Some(0.4);
                d.ops[0].p.flat_stock = Some(0.3);
            }),
        ),
        (
            "floor cusp",
            Box::new(|d| d.ops[0].p.flat_cusp = Some(0.05)),
        ),
        (
            "clearing feeds held by the machine",
            Box::new(|d| {
                d.ops[0].p.custom2 = Some(CustomFeeds {
                    feed: Some(90000.0),
                    ..Default::default()
                });
                d.machine.as_mut().unwrap().feed_max = Some(2000.0);
            }),
        ),
        (
            "V-bit custom feeds",
            Box::new(|d| {
                d.ops[0].p.custom = Some(CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
        ),
        (
            "pass depth",
            Box::new(|d| d.ops[0].p.pass_depth = Some(0.5)),
        ),
        ("direction", Box::new(|d| d.ops[0].p.dir = "conv".into())),
        ("ramp", Box::new(|d| d.ops[0].p.ramp = !d.ops[0].p.ramp)),
        (
            "pause",
            Box::new(|d| d.ops[0].p.pause = Some("Check".into())),
        ),
        (
            "tabs, lead and corners (unused)",
            Box::new(|d| {
                let p = &mut d.ops[0].p;
                p.tabs = true;
                p.lead = Some(1.0);
                p.corners = Some("dogbone".into());
            }),
        ),
        (
            "pocket clearing and wall stock (unused)",
            Box::new(|d| {
                d.ops[0].p.adaptive = true;
                d.ops[0].p.w_leave = Some(0.2);
            }),
        ),
        (
            "leftover cleanup tool (unused)",
            Box::new(|d| d.ops[0].p.rest = d.ops[0].p.tool2.clone()),
        ),
        ("no tool", Box::new(|d| d.ops[0].p.tool = "gone".into())),
        (
            "V-carve to pocket",
            Box::new(|d| d.ops[0].p.kind = OpKind::Pocket),
        ),
    ];
    assert_cached_follows_each_edit("V-carve settings", &base, edits);

    // the flat end mill really clears, and its held custom feeds are reported
    let out = generate(&base, Units::Metric).unwrap();
    assert!(
        out.notes.iter().any(|n| n.contains("flat end mill clears")),
        "{:?}",
        out.notes
    );
    let mut d = base.clone();
    d.ops[0].p.custom2 = Some(CustomFeeds {
        feed: Some(90000.0),
        ..Default::default()
    });
    d.machine.as_mut().unwrap().feed_max = Some(2000.0);
    let out = generate(&d, Units::Metric).unwrap();
    let held: Vec<&str> = out
        .notes
        .iter()
        .filter(|n| n.code == patiocnc_core::toolpath::NoteCode::CustomFeedsHeld)
        .map(|n| n.text.as_str())
        .collect();
    assert_eq!(
        held,
        ["Op 1: the machine's limits change the custom feeds and speeds (flat end mill): feed 2000 mm/min (tool: 90000)."],
        "{:?}",
        out.notes
    );
    // held, the end mill cuts as if it had asked for the machine's limit, and only the note tells them apart
    d.ops[0].p.custom2.as_mut().unwrap().feed = Some(2000.0);
    let at_limit = generate(&d, Units::Metric).unwrap();
    assert_eq!(out.lines, at_limit.lines);
    assert!(!at_limit.notes.iter().any(|n| n.contains("limits")));
}

#[test]
fn cached_matches_uncached_when_the_relief_model_changes() {
    let base = sample_project(Kind::Relief);
    assert!(base.relief.is_some());
    let edits: Vec<(&str, Edit)> = vec![
        (
            "model scale",
            Box::new(|d| d.relief.as_mut().unwrap().scale *= 0.8),
        ),
        (
            "model placement",
            Box::new(|d| d.relief.as_mut().unwrap().x += 3.0),
        ),
        (
            "model height",
            Box::new(|d| d.relief.as_mut().unwrap().zmax *= 0.5),
        ),
        (
            "model name",
            Box::new(|d| d.relief.as_mut().unwrap().name = "Renamed".into()),
        ),
        (
            "depth typed in",
            Box::new(|d| {
                for o in &mut d.ops {
                    o.p.d_man = true;
                    o.p.depth = 2.0;
                }
            }),
        ),
        (
            "stock thickness under the model",
            Box::new(|d| d.stock.t = 3.0),
        ),
    ];
    assert_cached_follows_each_edit("relief", &base, edits);
}
