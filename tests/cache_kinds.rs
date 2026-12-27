//! The kinds ported to resolved settings in the later Ext 7c families (Inlay and Plug, Relief and Photo, Flute, Bore): after an edit of any of their settings, used or not by
//! their kind, the cached generation equals one without a cache. Split from `cache_inputs.rs`, whose helpers it shares.
use super::cache::golden_machine;
use super::cache_inputs::{assert_cached_follows_each_edit, Edit};
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{CustomFeeds, Operation, ProjectData, Units};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{generate, machines, shapes};

/// The id of the first library tool of `shape`.
fn tool_id(d: &ProjectData, shape: &str) -> String {
    d.tools
        .iter()
        .find(|t| t.shape == shape)
        .unwrap()
        .id
        .clone()
}

/// An inlay pocket (op 0) and an inlay plug (op 1), each with a V-bit and a flat end mill, on their own shapes.
fn inlay_project() -> ProjectData {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    machines::apply_to_project(d, &golden_machine());
    d.stock.w = 200.0;
    d.stock.h = 100.0;
    let (flat, vbit) = (tool_id(d, "flat"), tool_id(d, "vbit"));
    for (k, kind) in [OpKind::Inlay, OpKind::Plug].into_iter().enumerate() {
        let mut p = shapes::default_op_params(&vbit);
        p.kind = kind;
        p.depth = 2.0;
        p.tool2 = Some(flat.clone());
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(k as i64 + 1).unwrap(),
            p,
        });
        let x = 10.0 + 60.0 * k as f64;
        let mut l = shapes::new_rect(
            [x, 10.0],
            [x + 40.0, 40.0],
            0.0,
            OperationId::from_wire(k as i64 + 1),
        );
        l.id = ObjectId::from_wire(k as u64 + 1);
        d.loops.push(l);
    }
    d.sid = 2;
    d.oid = 3;
    f.data
}

/// Inlay and Plug are keyed by their resolved settings (Ext 7c): after an edit of any of their settings, used or not, and of
/// their flat end mill, the cached generation equals the uncached one.
#[test]
fn cached_matches_uncached_when_each_inlay_and_plug_setting_changes() {
    let base = inlay_project();
    let out = generate(&base, Units::Metric).unwrap();
    assert!(
        out.notes
            .iter()
            .any(|n| n.contains("comes loose when it is cut out")),
        "the plug is cut out: {:?}",
        out.notes
    );
    for (k, label) in [(0, "inlay pocket"), (1, "inlay plug")] {
        let edits: Vec<(&str, Edit)> = vec![
            (
                "no flat end mill",
                Box::new(move |d| d.ops[k].p.tool2 = None),
            ),
            (
                "missing flat end mill",
                Box::new(move |d| d.ops[k].p.tool2 = Some("gone".into())),
            ),
            (
                "flat end mill is a V-bit",
                Box::new(move |d| d.ops[k].p.tool2 = Some(d.ops[k].p.tool.clone())),
            ),
            (
                "flat end mill feeds held by the machine",
                Box::new(move |d| {
                    d.ops[k].p.custom2 = Some(CustomFeeds {
                        feed: Some(90000.0),
                        ..Default::default()
                    });
                    d.machine.as_mut().unwrap().feed_max = Some(2000.0);
                }),
            ),
            (
                "flat end mill without a pass depth",
                Box::new(move |d| {
                    let id = d.ops[k].p.tool2.clone().unwrap();
                    d.tools.iter_mut().find(|t| t.id == id).unwrap().pd = 0.0;
                }),
            ),
            (
                "V-bit custom feeds",
                Box::new(move |d| {
                    d.ops[k].p.custom = Some(CustomFeeds {
                        feed: Some(321.0),
                        ..Default::default()
                    })
                }),
            ),
            (
                "pass depth",
                Box::new(move |d| d.ops[k].p.pass_depth = Some(0.5)),
            ),
            (
                "room under the plug",
                Box::new(move |d| d.ops[k].p.fit = Some(0.2)),
            ),
            (
                "direction",
                Box::new(move |d| d.ops[k].p.dir = "conv".into()),
            ),
            (
                "ramp",
                Box::new(move |d| d.ops[k].p.ramp = !d.ops[k].p.ramp),
            ),
            ("depth", Box::new(move |d| d.ops[k].p.depth = 2.5)),
            ("stock thickness", Box::new(|d| d.stock.t = 12.0)),
            ("safe height", Box::new(|d| d.job.safe = 0.5)),
            (
                "tabs, lead, corners and flat depth (unused)",
                Box::new(move |d| {
                    let p = &mut d.ops[k].p;
                    p.tabs = true;
                    p.lead = Some(1.0);
                    p.corners = Some("dogbone".into());
                    p.flat = Some(1.0);
                }),
            ),
            (
                "leftover cleanup tool (unused)",
                Box::new(move |d| d.ops[k].p.rest = d.ops[k].p.tool2.clone()),
            ),
            (
                "no tool",
                Box::new(move |d| d.ops[k].p.tool = "gone".into()),
            ),
            (
                "pocket to plug, plug to pocket",
                Box::new(move |d| {
                    d.ops[k].p.kind = if k == 0 { OpKind::Plug } else { OpKind::Inlay }
                }),
            ),
        ];
        assert_cached_follows_each_edit(label, &base, edits);
    }
}

/// Relief and Photo are keyed by their resolved settings (Ext 7c): after an edit of any of their settings, used or not, the cached
/// generation equals the uncached one.
#[test]
fn cached_matches_uncached_when_each_relief_and_photo_setting_changes() {
    use patiocnc_core::sample::Kind;
    let base = super::cache::sample_project(Kind::Relief);
    assert_eq!(base.ops.len(), 1);
    assert_eq!(base.ops[0].p.kind, OpKind::Relief);
    let edits: Vec<(&str, Edit)> = vec![
        ("no roughing", Box::new(|d| d.ops[0].p.r_off = true)),
        ("no finishing", Box::new(|d| d.ops[0].p.f_off = true)),
        (
            "no roughing end mill",
            Box::new(|d| d.ops[0].p.tool2 = None),
        ),
        (
            "roughing feeds held by the machine",
            Box::new(|d| {
                d.ops[0].p.custom2 = Some(CustomFeeds {
                    feed: Some(90000.0),
                    ..Default::default()
                });
                d.machine.as_mut().unwrap().feed_max = Some(2000.0);
            }),
        ),
        (
            "finishing feeds",
            Box::new(|d| {
                d.ops[0].p.custom = Some(CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
        ),
        (
            "detail tool",
            Box::new(|d| d.ops[0].p.rest = d.ops[0].p.tool2.clone()),
        ),
        (
            "pass depth",
            Box::new(|d| d.ops[0].p.pass_depth = Some(1.5)),
        ),
        (
            "roughing stepover",
            Box::new(|d| d.ops[0].p.r_so = Some(60.0)),
        ),
        (
            "finishing stepover",
            Box::new(|d| d.ops[0].p.f_so = Some(30.0)),
        ),
        (
            "finishing lines",
            Box::new(|d| d.ops[0].p.f_dir = Some("y".into())),
        ),
        (
            "stock to leave",
            Box::new(|d| d.ops[0].p.r_leave = Some(0.8)),
        ),
        (
            "depth by hand",
            Box::new(|d| {
                d.ops[0].p.d_man = true;
                d.ops[0].p.depth = 2.0;
            }),
        ),
        ("stock thickness", Box::new(|d| d.stock.t -= 2.0)),
        (
            "pause",
            Box::new(|d| d.ops[0].p.pause = Some("Check".into())),
        ),
        (
            "cut direction (unused)",
            Box::new(|d| d.ops[0].p.dir = "conv".into()),
        ),
        (
            "no finishing tool",
            Box::new(|d| d.ops[0].p.tool = "gone".into()),
        ),
    ];
    assert_cached_follows_each_edit("relief settings", &base, edits);

    let mut photo = base.clone();
    let vbit = tool_id(&photo, "vbit");
    let p = &mut photo.ops[0].p;
    p.kind = OpKind::Photo;
    p.tool = vbit;
    p.depth = 1.5;
    let edits: Vec<(&str, Edit)> = vec![
        ("line spacing", Box::new(|d| d.ops[0].p.f_so = Some(150.0))),
        ("lines", Box::new(|d| d.ops[0].p.f_dir = Some("xy".into()))),
        (
            "lines unknown",
            Box::new(|d| d.ops[0].p.f_dir = Some("z".into())),
        ),
        ("depth", Box::new(|d| d.ops[0].p.depth = 1.0)),
        ("air cut", Box::new(|d| d.ops[0].p.air = true)),
        (
            "feeds held by the machine",
            Box::new(|d| {
                d.ops[0].p.custom = Some(CustomFeeds {
                    feed: Some(90000.0),
                    ..Default::default()
                });
                d.machine.as_mut().unwrap().feed_max = Some(2000.0);
            }),
        ),
        (
            "pause",
            Box::new(|d| d.ops[0].p.pause = Some("Check".into())),
        ),
        (
            "relief settings (unused)",
            Box::new(|d| {
                d.ops[0].p.r_so = Some(60.0);
                d.ops[0].p.d_so = Some(10.0);
            }),
        ),
        (
            "not a V-bit",
            Box::new(|d| d.ops[0].p.tool = d.ops[0].p.tool2.clone().unwrap()),
        ),
        (
            "photo to relief",
            Box::new(|d| d.ops[0].p.kind = OpKind::Relief),
        ),
    ];
    assert_cached_follows_each_edit("photo settings", &photo, edits);
}

/// Flute is keyed by its resolved settings (Ext 7c): after an edit of any of its settings, used or not, the cached generation
/// equals the uncached one.
#[test]
fn cached_matches_uncached_when_each_flute_setting_changes() {
    use patiocnc_core::flute::{Flute, Profile, Wave};
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    machines::apply_to_project(d, &golden_machine());
    let ball = tool_id(d, "ball");
    let mut p = shapes::default_op_params(&ball);
    p.kind = OpKind::Flute;
    p.depth = 2.0;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    let mut l = shapes::new_rect([10.0, 10.0], [60.0, 40.0], 0.0, OperationId::from_wire(1));
    l.id = ObjectId::from_wire(1);
    d.loops.push(l);
    d.sid = 1;
    d.oid = 2;
    let base = f.data;
    assert!(generate(&base, Units::Metric).unwrap().lines.len() > 20);
    let edits: Vec<(&str, Edit)> = vec![
        (
            "a ramp deeper than the depth",
            Box::new(|d| {
                d.ops[0].p.flute = Some(Flute {
                    profile: Profile::Ramp {
                        start: 4.0,
                        curve: Default::default(),
                    },
                    ..Flute::default()
                })
            }),
        ),
        (
            "a rising pattern",
            Box::new(|d| {
                d.ops[0].p.flute = Some(Flute {
                    rise: Some(Wave {
                        shape: Default::default(),
                        amp: 0.5,
                        len: 10.0,
                        phase: 0.0,
                    }),
                    ..Flute::default()
                })
            }),
        ),
        (
            "pass depth",
            Box::new(|d| d.ops[0].p.pass_depth = Some(0.4)),
        ),
        ("depth", Box::new(|d| d.ops[0].p.depth = 3.0)),
        ("air cut", Box::new(|d| d.ops[0].p.air = true)),
        (
            "feeds held by the machine",
            Box::new(|d| {
                d.ops[0].p.custom = Some(CustomFeeds {
                    feed: Some(90000.0),
                    ..Default::default()
                });
                d.machine.as_mut().unwrap().feed_max = Some(2000.0);
            }),
        ),
        (
            "pause",
            Box::new(|d| d.ops[0].p.pause = Some("Check".into())),
        ),
        ("stock thickness", Box::new(|d| d.stock.t = 1.0)),
        (
            "cut direction and ramp (unused)",
            Box::new(|d| {
                d.ops[0].p.dir = "conv".into();
                d.ops[0].p.ramp = !d.ops[0].p.ramp;
            }),
        ),
        (
            "the tool is a pen",
            Box::new(|d| {
                let id = d.ops[0].p.tool.clone();
                d.tools.iter_mut().find(|t| t.id == id).unwrap().shape = "pen".into();
            }),
        ),
        ("no tool", Box::new(|d| d.ops[0].p.tool = "gone".into())),
        (
            "flute to on-line profile",
            Box::new(|d| d.ops[0].p.kind = OpKind::Online),
        ),
    ];
    assert_cached_follows_each_edit("flute settings", &base, edits);
}

/// Bore is keyed by its resolved settings (Ext 7c, the last kind ported): after an edit of any of its settings, used or not, the
/// cached generation equals the uncached one.
#[test]
fn cached_matches_uncached_when_each_bore_setting_changes() {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    machines::apply_to_project(d, &golden_machine());
    let flat = tool_id(d, "flat");
    let mut p = shapes::default_op_params(&flat);
    p.kind = OpKind::Bore;
    p.depth = 4.0;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    for (i, (c, r)) in [([20.0, 20.0], 6.0), ([50.0, 20.0], 2.0)]
        .into_iter()
        .enumerate()
    {
        let mut l = shapes::new_circle(c, r, OperationId::from_wire(1));
        l.id = ObjectId::from_wire(i as u64 + 1);
        d.loops.push(l);
    }
    d.sid = 2;
    d.oid = 2;
    let base = f.data;
    assert!(generate(&base, Units::Metric).unwrap().lines.len() > 20);
    let edits: Vec<(&str, Edit)> = vec![
        ("helix angle", Box::new(|d| d.ops[0].p.helix_a = Some(10.0))),
        ("direction", Box::new(|d| d.ops[0].p.dir = "conv".into())),
        (
            "pass depth",
            Box::new(|d| d.ops[0].p.pass_depth = Some(0.7)),
        ),
        (
            "pause",
            Box::new(|d| d.ops[0].p.pause = Some("Check".into())),
        ),
        (
            "feeds held by the machine",
            Box::new(|d| {
                d.ops[0].p.custom = Some(CustomFeeds {
                    feed: Some(90000.0),
                    ..Default::default()
                });
                d.machine.as_mut().unwrap().feed_max = Some(2000.0);
            }),
        ),
        (
            "helix diameter, tabs and corners (unused)",
            Box::new(|d| {
                let p = &mut d.ops[0].p;
                p.helix_d = Some(150.0);
                p.tabs = true;
                p.corners = Some("dogbone".into());
            }),
        ),
        (
            "a V-bit",
            Box::new(|d| d.ops[0].p.tool = tool_id(&d.clone(), "vbit")),
        ),
        (
            "bore to drill",
            Box::new(|d| d.ops[0].p.kind = OpKind::Drill),
        ),
    ];
    assert_cached_follows_each_edit("bore settings", &base, edits);
}
