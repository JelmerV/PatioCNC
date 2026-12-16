//! The kinds ported to resolved settings in the later Ext 7c families: after an edit of any of their settings, used or not by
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
            .any(|n| n.contains("cut free of the stock")),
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
            ("glue gap", Box::new(move |d| d.ops[k].p.fit = Some(0.2))),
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
