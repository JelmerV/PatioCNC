use super::*;
use crate::model::{GridArray, OpParams, Operation, TabPt};
use crate::opkind::OpKind;

mod kind_keys;

#[test]
fn lru_evicts_least_recently_used_and_respects_budget() {
    let mut lru: LruMap<u32, u32> = LruMap::new(100);
    lru.insert(1, 40, 10);
    lru.insert(2, 40, 20);
    // touch 1 so 2 becomes the least recently used
    assert_eq!(lru.get(&1), Some(10));
    lru.insert(3, 40, 30);
    assert_eq!(lru.get(&2), None, "2 should have been evicted");
    assert_eq!(lru.get(&1), Some(10));
    assert_eq!(lru.get(&3), Some(30));
    assert!(lru.bytes <= 100);
    // an oversized item is skipped rather than clearing valid entries
    lru.insert(4, 150, 40);
    assert_eq!(lru.get(&4), None);
    assert_eq!(lru.get(&1), Some(10));
}

/// A profile operation on a 10 x 4 rectangle at (10, 10) (shape id 1), plus an unrelated shape (id 2).
fn tab_project(tabs: Option<Vec<TabPt>>) -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
    let tool = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .unwrap()
        .id
        .clone();
    let mut p = crate::shapes::default_op_params(&tool);
    p.kind = OpKind::Outside;
    p.tabs = true;
    p.tab_pts = tabs;
    d.ops.push(Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p,
    });
    let mut cut = crate::shapes::new_rect(
        [10.0, 10.0],
        [20.0, 14.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    );
    cut.id = crate::ids::ObjectId::from_wire(1);
    d.loops.push(cut);
    let mut other = crate::shapes::new_rect([40.0, 40.0], [50.0, 44.0], 0.0, None);
    other.id = crate::ids::ObjectId::from_wire(2);
    d.loops.push(other);
    d
}

fn tab(node: u32, at: f64) -> TabPt {
    TabPt {
        s: crate::ids::ObjectId::from_wire(1),
        place: crate::model::Place::new(node, at),
    }
}

fn key(d: &ProjectData) -> OpKey {
    op_key(d, &Machine::default(), 0, Units::Metric)
}

#[test]
fn typed_id_migration_preserves_fixture_fingerprints() {
    let project = crate::load_project(include_str!(
        "../../../tests/data/two_ops_toolchange.project.json"
    ))
    .unwrap();
    let data = &project.data;
    let fingerprints = crate::history::part_fingerprints(data);
    let operation = op_key(data, data.machine.as_ref().unwrap(), 0, Units::Metric);
    // re-pinned when the hashed data changes on purpose (slice 8.4: the job has no air-cut switch, so its fingerprint changed;
    // native curves CV2a: a shape serializes through `LoopWireRef`, whose two new optional fields `cv` and `ce` leave skip marks
    // (the value lives in memory only, for continuous edits); Chamfer: two new operation keys, `side` and `overrun`, each hashed
    // as a skipped field; the operation key below is unchanged; native curves CV3a: the job's optional accuracy `acc`, hashed as a
    // skipped field, changes the part holding the job, and the operation key below is unchanged again; Cut through: two new
    // operation keys, `through` and `throughOff`, each hashed as a skipped field; the optional saved `fillet`; the machine's optional
    // parking height `park`, hashed as a skipped field, changes the part holding the machine; an inlay's `vPass`, hashed as a skipped
    // field, changes the part holding the operations; one project format: a shape has no `ug`, whose skip mark is gone; curves everywhere AC2a: a
    // shape's optional primitive record `pr`, hashed as a skipped field, changes the part holding the shapes, and the operation key
    // below is unchanged; sheets: the stock's optional `name`, hashed as a skipped field, changes the part holding the stock, and no
    // operation key; a plug's sheet in place of its piece, hashed as a skipped field, changes the part holding the operations; a sheet's optional
    // `nestLock` like the name; curves everywhere AC2b: the numbers of a shape's nodes `ids` and the `letter` an outline of a text is, hashed
    // as skipped fields, change the part holding the shapes)
    assert_eq!(fingerprints, (7068918231400405143, 1810339384328182609));
    // re-pinned when the key's content changes on purpose (Ext 7c: a ported kind is keyed by its resolved settings; slice 8.4:
    // the operation environment has no air-cut switch)
    assert_eq!(
        operation,
        OpKey([15917613837966314575, 2208436566292335445])
    );
}

#[test]
fn op_key_is_id_and_order_invariant_with_manual_tabs() {
    let base = tab_project(Some(vec![tab(1, 0.5)]));
    let k = key(&base);

    let mut reordered = base.clone();
    reordered.loops.swap(0, 1);
    assert_eq!(key(&reordered), k, "reordering shapes");

    let mut deleted = base.clone();
    deleted.loops.retain(|l| l.id.get() != 2);
    assert_eq!(key(&deleted), k, "deleting an unrelated shape");

    let mut added = base.clone();
    let mut extra = crate::shapes::new_rect([60.0, 60.0], [70.0, 64.0], 0.0, None);
    extra.id = crate::ids::ObjectId::from_wire(3);
    added.loops.push(extra);
    assert_eq!(key(&added), k, "adding an unrelated shape");

    // an unrelated live array, and its copy count
    let mut arrayed = base.clone();
    arrayed.loops[1].arr = Some(1);
    arrayed.arrays.push(GridArray {
        id: 1,
        cols: 3,
        rows: 2,
        ..GridArray::default()
    });
    assert_eq!(key(&arrayed), k, "an unrelated live array");
    arrayed.arrays[0].cols = 5;
    arrayed.arrays[0].rows = 4;
    assert_eq!(key(&arrayed), k, "an unrelated live array's copy count");

    // the shape and its tab renamed together: ids never enter the key
    let mut renamed = base.clone();
    renamed.loops[0].id = crate::ids::ObjectId::from_wire(99);
    renamed.ops[0].p.tab_pts.as_mut().unwrap()[0].s = crate::ids::ObjectId::from_wire(99);
    assert_eq!(key(&renamed), k, "renaming the shape and its tab id");
}

#[test]
fn op_key_tracks_the_operations_manual_tabs() {
    let base = tab_project(Some(vec![tab(1, 0.5), tab(2, 0.5)]));
    let k = key(&base);

    let mut moved = base.clone();
    moved.ops[0].p.tab_pts.as_mut().unwrap()[0].place.at = 0.3;
    assert_ne!(key(&moved), k, "moving a tab");

    let mut added = base.clone();
    added.ops[0].p.tab_pts.as_mut().unwrap().push(tab(3, 0.0));
    assert_ne!(key(&added), k, "adding a tab");

    let mut removed = base.clone();
    removed.ops[0].p.tab_pts.as_mut().unwrap().pop();
    assert_ne!(key(&removed), k, "removing a tab");
}

#[test]
fn op_key_tells_none_from_empty_manual_tabs() {
    let auto = tab_project(None);
    let empty = tab_project(Some(vec![]));
    assert_ne!(
        key(&auto),
        key(&empty),
        "None (auto) differs from Some(vec![]) (manual, none placed)"
    );
}

/// Two profile operations: one on shape 1 (at x=10..20), one on shape 2 (at x=40..50) with manual tabs.
/// `tabs_first` places the manual-tab op at index 0 so its starting position `from` is unaffected when the
/// other op changes (testing both `prepare_hits` and `plan_hits`); `false` places it at index 1 so the
/// edited op precedes it in `ops` (testing `op_key` invariance and `prepare_hits` even when `from` moves).
fn two_op_manual_tab_project(tabs_first: bool) -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
    d.stock.w = 200.0;
    d.stock.h = 150.0;
    let tool = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .unwrap()
        .id
        .clone();
    let mut p_plain = crate::shapes::default_op_params(&tool);
    p_plain.kind = OpKind::Outside;
    let mut p_tabs = crate::shapes::default_op_params(&tool);
    p_tabs.kind = OpKind::Outside;
    p_tabs.tabs = true;
    p_tabs.tab_pts = Some(vec![
        TabPt {
            s: crate::ids::ObjectId::from_wire(2),
            place: crate::model::Place::new(1, 0.5),
        },
        TabPt {
            s: crate::ids::ObjectId::from_wire(2),
            place: crate::model::Place::new(3, 0.5),
        },
    ]);
    if tabs_first {
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(2).unwrap(),
            p: p_tabs,
        });
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p: p_plain,
        });
    } else {
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p: p_plain,
        });
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(2).unwrap(),
            p: p_tabs,
        });
    }
    let mut s1 = crate::shapes::new_rect(
        [10.0, 10.0],
        [20.0, 20.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    );
    s1.id = crate::ids::ObjectId::from_wire(1);
    let mut s2 = crate::shapes::new_rect(
        [40.0, 10.0],
        [50.0, 20.0],
        0.0,
        crate::ids::OperationId::from_wire(2),
    );
    s2.id = crate::ids::ObjectId::from_wire(2);
    d.loops = vec![s1, s2];
    d.sid = 2;
    d
}

#[test]
fn editing_op1_or_array1_keeps_op2_manual_tab_cache_warm() {
    use crate::toolpath::{generate_cached_with, Cancel};
    let post = crate::post::for_machine(&Machine::default()).unwrap();
    let props = std::collections::BTreeMap::new();

    for (tabs_first, tab_op_idx) in [(true, 0usize), (false, 1usize)] {
        // 1. Plain shapes: adding, reordering, or deleting shapes of the other op keeps the manual-tab op cached.
        let mut base = two_op_manual_tab_project(tabs_first);
        let cache = Cache::new();
        generate_cached_with(
            &base,
            Units::Metric,
            &*post,
            &props,
            &cache,
            &Cancel::never(),
        )
        .unwrap();

        let mut added = base.clone();
        let mut extra = crate::shapes::new_rect(
            [10.0, 30.0],
            [20.0, 40.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        );
        extra.id = crate::ids::ObjectId::from_wire(3);
        added.loops.insert(0, extra);
        added.sid = 3;
        assert_eq!(
            op_key(&added, &Machine::default(), tab_op_idx, Units::Metric),
            op_key(&base, &Machine::default(), tab_op_idx, Units::Metric)
        );
        cache.reset_counts();
        generate_cached_with(
            &added,
            Units::Metric,
            &*post,
            &props,
            &cache,
            &Cancel::never(),
        )
        .unwrap();
        let s = cache.stats();
        assert!(
            s.prepare_hits >= 1,
            "manual-tab op should hit prepare cache after adding other op's shape: {s:?}"
        );
        if tabs_first {
            assert!(
                s.plan_hits >= 1,
                "manual-tab op should also hit plan cache when its `from` is unchanged: {s:?}"
            );
        }

        let mut reordered = added.clone();
        reordered.loops.reverse();
        assert_eq!(
            op_key(&reordered, &Machine::default(), tab_op_idx, Units::Metric),
            op_key(&base, &Machine::default(), tab_op_idx, Units::Metric)
        );
        cache.reset_counts();
        generate_cached_with(
            &reordered,
            Units::Metric,
            &*post,
            &props,
            &cache,
            &Cancel::never(),
        )
        .unwrap();
        let s = cache.stats();
        assert!(
            s.prepare_hits >= 1,
            "manual-tab op should hit prepare cache after reordering shapes: {s:?}"
        );
        if tabs_first {
            assert!(
                s.plan_hits >= 1,
                "manual-tab op should hit plan cache after reordering shapes: {s:?}"
            );
        }

        let mut deleted = added.clone();
        deleted.loops.retain(|l| l.id.get() != 1);
        assert_eq!(
            op_key(&deleted, &Machine::default(), tab_op_idx, Units::Metric),
            op_key(&base, &Machine::default(), tab_op_idx, Units::Metric)
        );
        cache.reset_counts();
        generate_cached_with(
            &deleted,
            Units::Metric,
            &*post,
            &props,
            &cache,
            &Cancel::never(),
        )
        .unwrap();
        let s = cache.stats();
        assert!(
            s.prepare_hits >= 1,
            "manual-tab op should hit prepare cache after deleting other op's shape: {s:?}"
        );
        if tabs_first {
            assert!(
                s.plan_hits >= 1,
                "manual-tab op should hit plan cache after deleting other op's shape: {s:?}"
            );
        }

        // 2. Live arrays: growing live array 1's copy count keeps the manual-tab op on live array 2 cached.
        base.loops[0].arr = Some(1);
        base.loops[1].arr = Some(2);
        base.arrays.push(GridArray {
            id: 1,
            cols: 2,
            rows: 1,
            sx: 5.0,
            sy: 5.0,
            ..GridArray::default()
        });
        base.arrays.push(GridArray {
            id: 2,
            cols: 2,
            rows: 1,
            sx: 5.0,
            sy: 5.0,
            ..GridArray::default()
        });
        let cache = Cache::new();
        generate_cached_with(
            &base,
            Units::Metric,
            &*post,
            &props,
            &cache,
            &Cancel::never(),
        )
        .unwrap();

        let mut grown = base.clone();
        grown.arrays[0].cols = 3;
        grown.arrays[0].rows = 2;
        assert_eq!(
            op_key(
                &crate::expand::cutting(&grown),
                &Machine::default(),
                tab_op_idx,
                Units::Metric
            ),
            op_key(
                &crate::expand::cutting(&base),
                &Machine::default(),
                tab_op_idx,
                Units::Metric
            ),
            "changing live array 1's copy count must not change manual-tab op's key"
        );
        cache.reset_counts();
        generate_cached_with(
            &grown,
            Units::Metric,
            &*post,
            &props,
            &cache,
            &Cancel::never(),
        )
        .unwrap();
        let s = cache.stats();
        assert!(
            s.prepare_hits >= 1,
            "manual-tab op on live array 2 should hit prepare cache when array 1 grows: {s:?}"
        );
        if tabs_first {
            assert!(
                s.plan_hits >= 1,
                "manual-tab op on live array 2 should hit plan cache when array 1 grows: {s:?}"
            );
        }
    }
}

/// A V-carve with a flat clearing tool (op 0) and a pocket (op 1) on their own shapes, plus a shape no operation uses.
fn input_project() -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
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
    let mut v = crate::shapes::default_op_params(&vbit);
    v.kind = OpKind::VCarve;
    v.flat = Some(2.0);
    v.tool2 = Some(flat.clone());
    d.ops.push(Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p: v,
    });
    let mut p = crate::shapes::default_op_params(&flat);
    p.kind = OpKind::Pocket;
    d.ops.push(Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(2).unwrap(),
        p,
    });
    for (id, op, x) in [(1, 1, 10.0), (2, 2, 40.0), (3, 0, 80.0)] {
        let mut l = crate::shapes::new_rect(
            [x, 10.0],
            [x + 20.0, 30.0],
            0.0,
            crate::ids::OperationId::from_wire(op),
        );
        l.id = crate::ids::ObjectId::from_wire(id);
        d.loops.push(l);
    }
    d
}

fn keys(d: &ProjectData) -> Vec<OpKey> {
    (0..d.ops.len())
        .map(|k| op_key(d, &Machine::default(), k, Units::Metric))
        .collect()
}

#[test]
fn op_keys_resolves_the_same_keys_as_op_key() {
    let d = input_project();
    assert_eq!(op_keys(&d, &Machine::default(), Units::Metric), keys(&d));
    let mut arrayed = d.clone();
    arrayed.loops[0].arr = Some(1);
    arrayed.arrays.push(GridArray {
        id: 1,
        cols: 3,
        rows: 2,
        sx: 5.0,
        sy: 5.0,
        ..GridArray::default()
    });
    assert_eq!(
        op_keys(&arrayed, &Machine::default(), Units::Metric),
        keys(&arrayed)
    );
    assert_ne!(
        keys(&arrayed)[0],
        keys(&d)[0],
        "the array's copies are the V-carve's shapes"
    );
    assert_eq!(keys(&arrayed)[1], keys(&d)[1], "the pocket has no copies");
}

/// Every value an operation's strategy reads changes that operation's key (and only its own when it is not shared).
#[test]
fn every_resolved_input_changes_the_key() {
    let base = input_project();
    let k0 = keys(&base);
    let tool_of = |d: &ProjectData, k: usize| d.ops[k].p.tool.clone();
    type Edit = Box<dyn Fn(&mut ProjectData)>;
    let edits: Vec<(&str, Edit, [bool; 2])> = vec![
        (
            "V-bit angle",
            Box::new(move |d| {
                let t = tool_of(d, 0);
                d.tools.iter_mut().find(|x| x.id == t).unwrap().angle += 10.0;
            }),
            [true, false],
        ),
        (
            "flat depth",
            Box::new(|d| d.ops[0].p.flat = Some(1.0)),
            [true, false],
        ),
        (
            "clearing pass depth",
            Box::new(|d| d.ops[0].p.flat_pass = Some(0.5)),
            [true, false],
        ),
        (
            "clearing stock",
            Box::new(|d| d.ops[0].p.flat_stock = Some(0.2)),
            [true, false],
        ),
        (
            "wall stock",
            Box::new(|d| d.ops[1].p.w_leave = Some(0.3)),
            [false, true],
        ),
        (
            "pocket clearing",
            Box::new(|d| d.ops[1].p.adaptive = true),
            [false, true],
        ),
        (
            "pocket corners, helix and corner slowing",
            Box::new(|d| {
                d.ops[1].p.corners = Some("dogbone".into());
                d.ops[1].p.helix = true;
                d.ops[1].p.cslow = Some(50.0);
            }),
            [false, true],
        ),
        (
            "ramp and cut direction",
            Box::new(|d| {
                d.ops[1].p.ramp = !d.ops[1].p.ramp;
                d.ops[1].p.dir = "conv".into();
            }),
            [false, true],
        ),
        (
            "the pocket's cleanup tool",
            Box::new(|d| d.ops[1].p.rest = Some("missing".into())),
            [false, true],
        ),
        (
            "custom feeds",
            Box::new(|d| {
                d.ops[1].p.custom = Some(crate::model::CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
            [false, true],
        ),
        (
            "second custom feeds",
            Box::new(|d| {
                d.ops[0].p.custom2 = Some(crate::model::CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
            [true, false],
        ),
        (
            "selected geometry",
            Box::new(|d| crate::shapes::translate(&mut d.loops[1], 1.0, 0.0)),
            [false, true],
        ),
        (
            "start point",
            Box::new(|d| d.loops[1].start = crate::shapes::places::round(&d.loops[1], 0.25)),
            [false, true],
        ),
        // the flat end mill is the V-carve's clearing tool and the pocket's tool
        (
            "shared tool diameter",
            Box::new(move |d| {
                let t = tool_of(d, 1);
                d.tools.iter_mut().find(|x| x.id == t).unwrap().dia += 0.5;
            }),
            [true, true],
        ),
        ("safe height", Box::new(|d| d.job.safe += 1.0), [true, true]),
        (
            "air cut",
            Box::new(|d| d.ops.iter_mut().for_each(|o| o.p.air = true)),
            [true, true],
        ),
        (
            "stock thickness",
            Box::new(|d| d.stock.t += 1.0),
            [true, true],
        ),
        (
            "machine feed limit",
            Box::new(|d| {
                d.machine = Some(Machine {
                    feed_max: Some(500.0),
                    ..Machine::default()
                })
            }),
            [true, true],
        ),
        // the pocket's too-wide-tool advice may name any flat end mill of the library
        (
            "a flat end mill added to the library",
            Box::new(|d| {
                let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
                t.id = "spare".into();
                t.dia = 0.8;
                t.name = "Spare 0.8".into();
                d.tools.push(t);
            }),
            [false, true],
        ),
    ];
    for (what, edit, changes) in edits {
        let mut d = base.clone();
        edit(&mut d);
        let m = d.machine.clone().unwrap_or_default();
        let k1: Vec<OpKey> = (0..d.ops.len())
            .map(|k| op_key(&d, &m, k, Units::Metric))
            .collect();
        for k in 0..2 {
            assert_eq!(
                k1[k] != k0[k],
                changes[k],
                "{what}: op {k} key {}",
                if changes[k] {
                    "should change"
                } else {
                    "should not change"
                }
            );
        }
    }
}

/// Values no strategy reads never invalidate a cached operation.
#[test]
fn values_no_strategy_reads_keep_the_key() {
    let base = input_project();
    let k0 = keys(&base);
    type Edit = Box<dyn Fn(&mut ProjectData, &mut Machine)>;
    let edits: Vec<(&str, Edit)> = vec![
        (
            "a shape's name and lock",
            Box::new(|d, _| {
                d.loops[0].name = "Sign".into();
                d.loops[0].lock = true;
            }),
        ),
        (
            "a shape's id, layer, group and eye",
            Box::new(|d, _| {
                d.loops[0].id = crate::ids::ObjectId::from_wire(77);
                d.loops[0].lay = Some(crate::ids::LayerId::from_wire(4));
                d.loops[0].grp = Some(2);
                d.loops[0].hide = true;
            }),
        ),
        (
            "a used tool's notes, colour and unit system",
            Box::new(|d, _| {
                let id = d.ops[1].p.tool.clone();
                let t = d.tools.iter_mut().find(|t| t.id == id).unwrap();
                t.notes = "sharpen".into();
                t.sys = "in".into();
            }),
        ),
        (
            "the unused shape",
            Box::new(|d, _| crate::shapes::translate(&mut d.loops[2], 5.0, 5.0)),
        ),
        (
            "the operation's name",
            Box::new(|d, _| d.ops[1].name = "Clear".into()),
        ),
        (
            "the operation's preset link",
            Box::new(|d, _| d.ops[1].p.preset = Some("x".into())),
        ),
        // a ported kind (the pocket) is keyed by its resolved settings: what its kind does not use is not in them
        (
            "the pocket's tab, lead and V-carve settings",
            Box::new(|d, _| {
                let p = &mut d.ops[1].p;
                p.tabs = true;
                p.tab_w = Some(9.0);
                p.lead = Some(2.0);
                p.flat = Some(1.0);
                p.tool2 = Some(p.tool.clone());
            }),
        ),
        (
            "the pocket's finishing step without stock to leave, and trochoidal settings under adaptive",
            Box::new(|d, _| {
                let p = &mut d.ops[1].p;
                p.f_pass = Some(0.5);
                p.troch_so = Some(30.0);
            }),
        ),
        (
            "a ball nose added to the library",
            Box::new(|d, _| {
                let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
                t.id = "ball".into();
                t.shape = "ball".into();
                t.dia = 0.8;
                d.tools.push(t);
            }),
        ),
        (
            "work zero and WCS",
            Box::new(|d, _| {
                d.stock.zr = "c".into();
                d.job.wcs = 2;
            }),
        ),
        // the rapid rate and the travel are V-carve planning inputs (`planning_inputs_change_only_the_plan_key`)
        (
            "machine rigidity and post",
            Box::new(|_, m| {
                m.rigid = "heavy".into();
                m.post = Some("builtin:mach3".into());
            }),
        ),
    ];
    for (what, edit) in edits {
        let mut d = base.clone();
        let mut m = Machine::default();
        edit(&mut d, &mut m);
        let k1: Vec<OpKey> = (0..d.ops.len())
            .map(|k| op_key(&d, &m, k, Units::Metric))
            .collect();
        assert_eq!(k1, k0, "{what} must not change any operation's key");
    }
}

/// A profile is keyed by its resolved settings: a setting a profile does not use, or that its kind (on the line) turns off,
/// keeps the key; one it uses changes it.
#[test]
fn a_profile_is_keyed_by_the_settings_it_uses() {
    let mut base = tab_project(None);
    base.ops[0].p.tabs = false;
    assert_eq!(base.ops[0].p.kind, OpKind::Outside);
    let k0 = key(&base);
    type Edit = Box<dyn Fn(&mut OpParams)>;
    let unused: Vec<(&str, Edit)> = vec![
        ("clearing", Box::new(|p| p.adaptive = true)),
        ("trochoidal", Box::new(|p| p.troch = true)),
        (
            "a leftover second tool",
            Box::new(|p| p.tool2 = Some(p.tool.clone())),
        ),
        (
            "a leftover cleanup tool",
            Box::new(|p| p.rest = Some("x".into())),
        ),
        ("tab sizes without tabs", Box::new(|p| p.tab_w = Some(8.0))),
        (
            "a finishing step without stock to leave",
            Box::new(|p| p.f_pass = Some(0.4)),
        ),
        ("a V-carve's flat depth", Box::new(|p| p.flat = Some(1.0))),
    ];
    for (what, edit) in unused {
        let mut d = base.clone();
        edit(&mut d.ops[0].p);
        assert_eq!(key(&d), k0, "{what} must keep the key");
    }
    let used: Vec<(&str, Edit)> = vec![
        ("tabs", Box::new(|p| p.tabs = !p.tabs)),
        ("lead", Box::new(|p| p.lead = Some(1.0))),
        ("corners", Box::new(|p| p.corners = Some("tbone".into()))),
        ("helix", Box::new(|p| p.helix = true)),
        ("corner slowing", Box::new(|p| p.cslow = Some(30.0))),
        ("stock to leave", Box::new(|p| p.w_leave = Some(0.2))),
        ("kind", Box::new(|p| p.kind = OpKind::Inside)),
        ("pause", Box::new(|p| p.pause = Some(String::new()))),
    ];
    for (what, edit) in used {
        let mut d = base.clone();
        edit(&mut d.ops[0].p);
        assert_ne!(key(&d), k0, "{what} must change the key");
    }
    // on the line, the walls are off: their settings keep the key
    let mut online = base.clone();
    online.ops[0].p.kind = OpKind::Online;
    let k1 = key(&online);
    online.ops[0].p.helix = true;
    online.ops[0].p.corners = Some("dogbone".into());
    online.ops[0].p.lead = Some(1.0);
    assert_eq!(key(&online), k1);
}

/// A V-carve is keyed by its resolved settings (Ext 7c): a setting a V-carve does not use, or one its flat end mill uses while no
/// flat depth puts it to work, keeps the key; one it uses changes it.
#[test]
fn a_vcarve_is_keyed_by_the_settings_it_uses() {
    let base = input_project();
    let k0 = |d: &ProjectData| keys(d)[0];
    let key0 = k0(&base);
    type Edit = Box<dyn Fn(&mut OpParams)>;
    let unused: Vec<(&str, Edit)> = vec![
        (
            "tabs and their sizes",
            Box::new(|p| {
                p.tabs = true;
                p.tab_w = Some(8.0);
            }),
        ),
        (
            "lead and corners",
            Box::new(|p| {
                p.lead = Some(1.0);
                p.corners = Some("dogbone".into());
            }),
        ),
        (
            "helix and corner slowing",
            Box::new(|p| {
                p.helix = true;
                p.cslow = Some(30.0);
            }),
        ),
        (
            "wall stock and finishing step",
            Box::new(|p| {
                p.w_leave = Some(0.2);
                p.f_pass = Some(0.4);
            }),
        ),
        ("pocket clearing", Box::new(|p| p.adaptive = true)),
        (
            "a leftover cleanup tool",
            Box::new(|p| p.rest = Some("x".into())),
        ),
        (
            "a non-positive floor cusp",
            Box::new(|p| p.flat_cusp = Some(0.0)),
        ),
    ];
    for (what, edit) in unused {
        let mut d = base.clone();
        edit(&mut d.ops[0].p);
        assert_eq!(k0(&d), key0, "{what} must keep the key");
    }
    let used: Vec<(&str, Edit)> = vec![
        ("flat depth", Box::new(|p| p.flat = Some(1.0))),
        ("no flat depth", Box::new(|p| p.flat = None)),
        ("clearing tool", Box::new(|p| p.tool2 = None)),
        ("clearing pass", Box::new(|p| p.flat_pass = Some(0.5))),
        ("clearing stock", Box::new(|p| p.flat_stock = Some(0.2))),
        ("floor cusp", Box::new(|p| p.flat_cusp = Some(0.05))),
        ("pass depth", Box::new(|p| p.pass_depth = Some(0.5))),
        ("cut direction", Box::new(|p| p.dir = "conv".into())),
        ("ramp", Box::new(|p| p.ramp = !p.ramp)),
        ("pause", Box::new(|p| p.pause = Some(String::new()))),
        (
            "the end mill's custom feeds",
            Box::new(|p| {
                p.custom2 = Some(crate::model::CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
        ),
    ];
    for (what, edit) in used {
        let mut d = base.clone();
        edit(&mut d.ops[0].p);
        assert_ne!(k0(&d), key0, "{what} must change the key");
    }
    // with a flat depth the end mill clears the floor: its own values are read
    type ToolEdit = Box<dyn Fn(&mut crate::model::Tool)>;
    let mill: Vec<(&str, ToolEdit)> = vec![
        ("the end mill's feed", Box::new(|t| t.feed += 100.0)),
        ("the end mill's plunge", Box::new(|t| t.plunge += 50.0)),
        ("the end mill's diameter", Box::new(|t| t.dia += 0.5)),
        ("the end mill's stepover", Box::new(|t| t.so += 0.05)),
        ("the end mill's pass depth", Box::new(|t| t.pd += 0.25)),
    ];
    let second = base.ops[0].p.tool2.clone().unwrap();
    for (what, edit) in mill {
        let mut d = base.clone();
        edit(d.tools.iter_mut().find(|t| t.id == second).unwrap());
        assert_ne!(k0(&d), key0, "{what} must change the key");
    }
    // without a flat depth the end mill does not clear: its own pass, stock and feeds keep the key
    let mut idle = base.clone();
    idle.ops[0].p.flat = None;
    let k1 = k0(&idle);
    idle.ops[0].p.flat_pass = Some(0.5);
    idle.ops[0].p.flat_stock = Some(0.2);
    idle.ops[0].p.custom2 = Some(crate::model::CustomFeeds {
        feed: Some(321.0),
        ..Default::default()
    });
    assert_eq!(k0(&idle), k1);
}

/// What a V-carve's plan and safety proofs read (travel, raw machine, holder, clamps, stock, motion) changes its plan key and
/// fingerprint and never its prepare key; operations of other kinds keep every key.
#[test]
fn planning_inputs_change_only_the_plan_key() {
    use super::super::input::{resolve_all, OpEnv, PlanEnv};
    use crate::model::Clamp;
    fn all(d: &ProjectData, m: &Machine) -> Vec<(OpKey, OpKey, OpKey)> {
        let d = crate::expand::cutting(d);
        resolve_all(
            &d,
            OpEnv::of(&d, m),
            &PlanEnv::of(&d, m),
            Units::Metric,
            &super::super::input::Reading::at(Default::default()),
        )
        .iter()
        .map(|i| (prep_key(i), plan_key(i), fingerprint(i)))
        .collect()
    }
    let known = Machine {
        x: 400.0,
        y: 300.0,
        z: 80.0,
        ..Machine::default()
    };
    let mut base = input_project();
    base.machine = Some(known.clone());
    let k0 = all(&base, &known);
    type Edit = Box<dyn Fn(&mut ProjectData, &mut Machine)>;
    let both = |d: &mut ProjectData, m: &mut Machine, f: &dyn Fn(&mut Machine)| {
        f(m);
        d.machine = Some(m.clone());
    };
    let edits: Vec<(&str, Edit)> = vec![
        (
            "no machine selected, same effective numbers",
            Box::new(|d, _| d.machine = None),
        ),
        (
            "X travel",
            Box::new(move |d, m| both(d, m, &|m| m.x = 410.0)),
        ),
        (
            "Y travel",
            Box::new(move |d, m| both(d, m, &|m| m.y = 310.0)),
        ),
        (
            "Z travel",
            Box::new(move |d, m| both(d, m, &|m| m.z = 90.0)),
        ),
        (
            "raw zero travel",
            Box::new(|d, _| d.machine.as_mut().unwrap().x = 0.0),
        ),
        (
            "holder on",
            Box::new(move |d, m| {
                both(d, m, &|m| {
                    m.holder_on = true;
                    m.holder = Some(20.0);
                })
            }),
        ),
        (
            "holder diameter",
            Box::new(move |d, m| both(d, m, &|m| m.holder = Some(22.0))),
        ),
        (
            "rapid",
            Box::new(move |d, m| both(d, m, &|m| m.rapid = 9000.0)),
        ),
        (
            "time correction",
            Box::new(move |d, m| both(d, m, &|m| m.tsc = 1.5)),
        ),
        (
            "axis rate X",
            Box::new(move |d, m| both(d, m, &|m| m.rate = Some(3000.0))),
        ),
        (
            "axis rate Y",
            Box::new(move |d, m| {
                both(d, m, &|m| {
                    m.rate = Some(3000.0);
                    m.rate_y = Some(2000.0);
                })
            }),
        ),
        (
            "axis rate Z",
            Box::new(move |d, m| {
                both(d, m, &|m| {
                    m.rate = Some(3000.0);
                    m.rate_z = Some(800.0);
                })
            }),
        ),
        (
            "acceleration X",
            Box::new(move |d, m| both(d, m, &|m| m.accel = Some(500.0))),
        ),
        (
            "acceleration Y",
            Box::new(move |d, m| {
                both(d, m, &|m| {
                    m.accel = Some(500.0);
                    m.accel_y = Some(300.0);
                })
            }),
        ),
        (
            "acceleration Z",
            Box::new(move |d, m| {
                both(d, m, &|m| {
                    m.accel = Some(500.0);
                    m.accel_z = Some(200.0);
                })
            }),
        ),
        (
            "junction deviation",
            Box::new(move |d, m| {
                both(d, m, &|m| {
                    m.accel = Some(500.0);
                    m.junction = Some(0.05);
                })
            }),
        ),
        (
            "clamp added",
            Box::new(|d, _| {
                d.clamps.push(Clamp {
                    x: -30.0,
                    y: 0.0,
                    w: 20.0,
                    h: 20.0,
                    height: 15.0,
                })
            }),
        ),
    ];
    for (what, edit) in edits {
        let mut d = base.clone();
        let mut m = known.clone();
        edit(&mut d, &mut m);
        let k1 = all(&d, &m);
        assert_eq!(
            k1[0].0, k0[0].0,
            "{what}: the V-carve's prepare key must not change"
        );
        assert_ne!(
            k1[0].1, k0[0].1,
            "{what}: the V-carve's plan key must change"
        );
        assert_ne!(
            k1[0].2, k0[0].2,
            "{what}: the V-carve's fingerprint must change"
        );
        assert_eq!(k1[1], k0[1], "{what}: the pocket keeps every key");
    }
    // an acceleration on Y without one on X leaves the motion model (and so the plan) unchanged
    let mut d = base.clone();
    d.machine.as_mut().unwrap().accel_y = Some(300.0);
    assert_eq!(
        all(&d, d.machine.as_ref().unwrap()),
        k0,
        "accel_y alone is not read"
    );
    // a clamp edit is the clamp's position, size or height, or its removal
    let mut with = base.clone();
    with.clamps.push(Clamp {
        x: -30.0,
        y: 0.0,
        w: 20.0,
        h: 20.0,
        height: 15.0,
    });
    let kc = all(&with, &known);
    type ClampEdit = (&'static str, fn(&mut Clamp));
    let clamp_edits: [ClampEdit; 5] = [
        ("x", |c| c.x += 1.0),
        ("y", |c| c.y += 1.0),
        ("w", |c| c.w += 1.0),
        ("h", |c| c.h += 1.0),
        ("height", |c| c.height += 1.0),
    ];
    for (what, f) in clamp_edits {
        let mut d = with.clone();
        f(&mut d.clamps[0]);
        let k1 = all(&d, &known);
        assert!(
            k1[0].0 == kc[0].0 && k1[0].1 != kc[0].1 && k1[1] == kc[1],
            "clamp {what}"
        );
    }
    assert_eq!(
        all(&base, &known),
        k0,
        "removing the clamp gives the old keys back"
    );
}

#[test]
fn the_relief_model_is_keyed_only_for_relief_operations() {
    let mut d = input_project();
    let k0 = keys(&d);
    d.relief = Some(crate::model::Relief {
        name: "m".into(),
        nx: 2,
        ny: 2,
        res: 1.0,
        zmax: 3.0,
        hm: "AAAAAAAAAAA=".into(),
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        edge: false,
    });
    assert_eq!(
        keys(&d),
        k0,
        "a V-carve and a pocket do not read the relief"
    );
    d.ops[1].p.kind = OpKind::Relief;
    let k1 = keys(&d)[1];
    d.relief.as_mut().unwrap().name = "renamed".into();
    assert_eq!(keys(&d)[1], k1, "the model's name is not read");
    d.ops[1].p.kind = OpKind::Pocket;
    d.ops[1].p.kind = OpKind::Relief;
    let k1 = keys(&d)[1];
    d.relief.as_mut().unwrap().scale = 2.0;
    assert_ne!(keys(&d)[1], k1, "a relief operation reads the model");
}
