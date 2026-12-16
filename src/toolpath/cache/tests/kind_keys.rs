//! The prepare keys of the kinds ported in the later Ext 7c families: a setting the kind does not use keeps the key, one it uses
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

/// An inlay pocket and a plug are keyed by their resolved settings: the glue gap only for a plug, the flat end mill's feeds and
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
        let fit: (&str, Edit) = ("glue gap", Box::new(|p| p.fit = Some(0.3)));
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
