//! The prepare keys of the kinds ported in the later Ext 7c families (Inlay and Plug, Relief and Photo, Flute, Bore): a setting the kind does not use keeps the key, one it uses
//! changes it.
use super::super::*;
use crate::model::{CustomFeeds, OpParams, Operation};
use crate::opkind::OpKind;

/// One operation of `kind` with tool `main` (a library tool of that shape) and, when given, `tool2` of shape `second`, on a
/// 20 mm square.
pub(super) fn one_op_project(kind: OpKind, main: &str, second: Option<&str>) -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
    let id_of = |shape: &str| {
        d.tools
            .iter()
            .find(|t| t.shape == shape)
            .unwrap()
            .id
            .clone()
    };
    let mut p = crate::shapes::default_op_params(&id_of(main));
    p.kind = kind;
    p.tool2 = second.map(id_of);
    d.ops.push(Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p,
    });
    let mut l = crate::shapes::new_rect(
        [10.0, 10.0],
        [30.0, 30.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    );
    l.id = crate::ids::ObjectId::from_wire(1);
    d.loops.push(l);
    d
}

type Edit = Box<dyn Fn(&mut OpParams)>;

/// Asserts that each `unused` edit of operation 0 keeps its key and each `used` one changes it.
pub(super) fn assert_keyed_by(
    base: &ProjectData,
    unused: Vec<(&str, Edit)>,
    used: Vec<(&str, Edit)>,
) {
    let key = |d: &ProjectData| op_key(d, &Machine::default(), 0, Units::Metric);
    let k0 = key(base);
    for (what, edit) in unused {
        let mut d = base.clone();
        edit(&mut d.ops[0].p);
        assert_eq!(key(&d), k0, "{what} must keep the key");
    }
    for (what, edit) in used {
        let mut d = base.clone();
        edit(&mut d.ops[0].p);
        assert_ne!(key(&d), k0, "{what} must change the key");
    }
}

fn feeds(feed: f64) -> Option<CustomFeeds> {
    Some(CustomFeeds {
        feed: Some(feed),
        ..Default::default()
    })
}

/// An inlay pocket and a plug are keyed by their resolved settings: the room under the plug only for a plug, the flat end mill's feeds and
/// pass depth for both.
#[test]
fn an_inlay_and_a_plug_are_keyed_by_the_settings_they_use() {
    for kind in [OpKind::Inlay, OpKind::Plug] {
        let base = one_op_project(kind, "vbit", Some("flat"));
        let mut unused: Vec<(&str, Edit)> = vec![
            (
                "tabs, lead and corners",
                Box::new(|p| {
                    p.tabs = true;
                    p.lead = Some(1.0);
                    p.corners = Some("dogbone".into());
                }),
            ),
            (
                "helix, corner slowing and wall stock",
                Box::new(|p| {
                    p.helix = true;
                    p.cslow = Some(30.0);
                    p.w_leave = Some(0.2);
                }),
            ),
            ("pocket clearing", Box::new(|p| p.adaptive = true)),
            (
                "V-carve flat depth and clearing",
                Box::new(|p| {
                    p.flat = Some(1.0);
                    p.flat_pass = Some(0.3);
                }),
            ),
            (
                "a leftover cleanup tool",
                Box::new(|p| p.rest = Some(p.tool.clone())),
            ),
        ];
        let mut used: Vec<(&str, Edit)> = vec![
            ("flat end mill", Box::new(|p| p.tool2 = None)),
            (
                "flat end mill feeds",
                Box::new(|p| p.custom2 = feeds(321.0)),
            ),
            ("V-bit feeds", Box::new(|p| p.custom = feeds(321.0))),
            ("pass depth", Box::new(|p| p.pass_depth = Some(0.5))),
            ("V-bit pass depth", Box::new(|p| p.v_pass = Some(0.4))),
            ("cut direction", Box::new(|p| p.dir = "conv".into())),
            ("ramp", Box::new(|p| p.ramp = !p.ramp)),
            ("depth", Box::new(|p| p.depth += 0.5)),
            (
                "pocket or plug",
                Box::new(|p| {
                    p.kind = if p.kind == OpKind::Inlay {
                        OpKind::Plug
                    } else {
                        OpKind::Inlay
                    }
                }),
            ),
        ];
        let fit: (&str, Edit) = ("room under the plug", Box::new(|p| p.fit = Some(0.5)));
        if kind == OpKind::Plug {
            used.push(fit);
        } else {
            unused.push(fit);
        }
        assert_keyed_by(&base, unused, used);
    }
    // without a flat end mill its own feeds are not used
    let mut base = one_op_project(OpKind::Inlay, "vbit", None);
    base.ops[0].p.tool2 = None;
    assert_keyed_by(
        &base,
        vec![(
            "flat end mill feeds",
            Box::new(|p| p.custom2 = feeds(321.0)),
        )],
        vec![],
    );
}

/// A relief is keyed by its resolved settings: the roughing end mill's values only while roughing, the detail tool and the
/// finishing values only while finishing.
#[test]
fn a_relief_is_keyed_by_the_settings_it_uses() {
    let mut base = one_op_project(OpKind::Relief, "ball", Some("flat"));
    base.ops[0].p.rest = Some(base.ops[0].p.tool.clone());
    let unused: Vec<(&str, Edit)> = vec![
        (
            "tabs, lead and corners",
            Box::new(|p| {
                p.tabs = true;
                p.lead = Some(1.0);
                p.corners = Some("dogbone".into());
            }),
        ),
        ("pocket clearing", Box::new(|p| p.adaptive = true)),
        (
            "room under the plug and flat depth",
            Box::new(|p| {
                p.fit = Some(0.5);
                p.flat = Some(1.0);
            }),
        ),
        (
            "ramp and cut direction",
            Box::new(|p| {
                p.ramp = !p.ramp;
                p.dir = "conv".into();
            }),
        ),
        // (the depth as entered stays in the key while the model sets it: an air cut lifts by it, `Heights::z0`)
    ];
    let used: Vec<(&str, Edit)> = vec![
        ("roughing end mill", Box::new(|p| p.tool2 = None)),
        ("roughing feeds", Box::new(|p| p.custom2 = feeds(321.0))),
        ("finishing feeds", Box::new(|p| p.custom = feeds(321.0))),
        ("detail tool", Box::new(|p| p.rest = None)),
        ("pass depth", Box::new(|p| p.pass_depth = Some(0.5))),
        ("roughing stepover", Box::new(|p| p.r_so = Some(33.0))),
        ("finishing stepover", Box::new(|p| p.f_so = Some(9.0))),
        ("detail stepover", Box::new(|p| p.d_so = Some(9.0))),
        ("finishing lines", Box::new(|p| p.f_dir = Some("y".into()))),
        ("stock to leave", Box::new(|p| p.r_leave = Some(0.6))),
        ("depth by hand", Box::new(|p| p.d_man = true)),
        ("roughing off", Box::new(|p| p.r_off = true)),
        ("finishing off", Box::new(|p| p.f_off = true)),
        ("pause", Box::new(|p| p.pause = Some(String::new()))),
    ];
    assert_keyed_by(&base, unused, used);
    // roughing off: its end mill, feeds, pass depth and stepover are not used
    let mut off = base.clone();
    off.ops[0].p.r_off = true;
    assert_keyed_by(
        &off,
        vec![
            ("roughing end mill", Box::new(|p| p.tool2 = None)),
            ("roughing feeds", Box::new(|p| p.custom2 = feeds(321.0))),
            ("pass depth", Box::new(|p| p.pass_depth = Some(0.5))),
            ("roughing stepover", Box::new(|p| p.r_so = Some(33.0))),
        ],
        vec![],
    );
    // finishing off: the finishing feeds, stepover and lines and the detail tool are not used
    let mut off = base.clone();
    off.ops[0].p.f_off = true;
    assert_keyed_by(
        &off,
        vec![
            ("finishing feeds", Box::new(|p| p.custom = feeds(321.0))),
            ("finishing stepover", Box::new(|p| p.f_so = Some(9.0))),
            ("finishing lines", Box::new(|p| p.f_dir = Some("y".into()))),
            ("detail tool", Box::new(|p| p.rest = None)),
            ("detail stepover", Box::new(|p| p.d_so = Some(9.0))),
        ],
        vec![(
            "finishing tool (still sets the margins)",
            Box::new(|p| p.tool = "gone".into()),
        )],
    );
}

/// A photo V-carve is keyed by its resolved settings.
#[test]
fn a_photo_is_keyed_by_the_settings_it_uses() {
    let base = one_op_project(OpKind::Photo, "vbit", None);
    let unused: Vec<(&str, Edit)> = vec![
        (
            "a leftover second tool and its feeds",
            Box::new(|p| {
                p.tool2 = Some(p.tool.clone());
                p.custom2 = feeds(321.0);
            }),
        ),
        ("pass depth", Box::new(|p| p.pass_depth = Some(0.5))),
        (
            "relief stepovers and stock",
            Box::new(|p| {
                p.r_so = Some(33.0);
                p.d_so = Some(9.0);
                p.r_leave = Some(0.6);
            }),
        ),
        (
            "ramp and cut direction",
            Box::new(|p| {
                p.ramp = !p.ramp;
                p.dir = "conv".into();
            }),
        ),
    ];
    let used: Vec<(&str, Edit)> = vec![
        ("feeds", Box::new(|p| p.custom = feeds(321.0))),
        ("line spacing", Box::new(|p| p.f_so = Some(150.0))),
        ("lines", Box::new(|p| p.f_dir = Some("xy".into()))),
        ("depth", Box::new(|p| p.depth += 0.5)),
        ("air cut", Box::new(|p| p.air = true)),
        ("pause", Box::new(|p| p.pause = Some(String::new()))),
    ];
    assert_keyed_by(&base, unused, used);
}

/// A flute is keyed by its resolved settings.
#[test]
fn a_flute_is_keyed_by_the_settings_it_uses() {
    let base = one_op_project(OpKind::Flute, "ball", None);
    let unused: Vec<(&str, Edit)> = vec![
        (
            "a leftover second tool and its feeds",
            Box::new(|p| {
                p.tool2 = Some(p.tool.clone());
                p.custom2 = feeds(321.0);
            }),
        ),
        (
            "tabs, lead, corners and helix",
            Box::new(|p| {
                p.tabs = true;
                p.lead = Some(1.0);
                p.corners = Some("dogbone".into());
                p.helix = true;
            }),
        ),
        (
            "ramp and cut direction",
            Box::new(|p| {
                p.ramp = !p.ramp;
                p.dir = "conv".into();
            }),
        ),
        (
            "relief and photo settings",
            Box::new(|p| {
                p.f_so = Some(9.0);
                p.f_dir = Some("y".into());
            }),
        ),
    ];
    let used: Vec<(&str, Edit)> = vec![
        ("feeds", Box::new(|p| p.custom = feeds(321.0))),
        ("pass depth", Box::new(|p| p.pass_depth = Some(0.5))),
        ("depth", Box::new(|p| p.depth += 0.5)),
        ("air cut", Box::new(|p| p.air = true)),
        ("pause", Box::new(|p| p.pause = Some(String::new()))),
        (
            "profile",
            Box::new(|p| {
                p.flute = Some(crate::flute::Flute {
                    profile: crate::flute::Profile::Constant,
                    ..Default::default()
                })
            }),
        ),
    ];
    assert_keyed_by(&base, unused, used);
}

/// A bore is keyed by its resolved settings (the last kind ported).
#[test]
fn a_bore_is_keyed_by_the_settings_it_uses() {
    let mut base = one_op_project(OpKind::Bore, "flat", None);
    base.loops[0] =
        crate::shapes::new_circle([20.0, 20.0], 6.0, crate::ids::OperationId::from_wire(1));
    base.loops[0].id = crate::ids::ObjectId::from_wire(1);
    let unused: Vec<(&str, Edit)> = vec![
        (
            "tabs, lead and corners",
            Box::new(|p| {
                p.tabs = true;
                p.lead = Some(1.0);
                p.corners = Some("dogbone".into());
            }),
        ),
        (
            "a leftover second tool and its feeds",
            Box::new(|p| {
                p.tool2 = Some(p.tool.clone());
                p.custom2 = feeds(321.0);
            }),
        ),
        (
            "helix diameter and wall stock",
            Box::new(|p| {
                p.helix_d = Some(150.0);
                p.w_leave = Some(0.2);
            }),
        ),
    ];
    let used: Vec<(&str, Edit)> = vec![
        ("helix angle", Box::new(|p| p.helix_a = Some(8.0))),
        ("cut direction", Box::new(|p| p.dir = "conv".into())),
        ("feeds", Box::new(|p| p.custom = feeds(321.0))),
        ("pass depth", Box::new(|p| p.pass_depth = Some(0.5))),
        ("pause", Box::new(|p| p.pause = Some(String::new()))),
    ];
    assert_keyed_by(&base, unused, used);
}
