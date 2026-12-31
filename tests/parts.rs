//! Linked Parts (three-step workflow, phase 7): the fixture `tests/data/parts.project.json` (a Part with a profile, a pocket and two
//! holes; three instances, normal, turned 90° and mirrored; a live grid of the first) is cut exactly as its instances broken into
//! shapes; the mirrored instance cuts the mirror image of the normal one; unrelated operations keep their cache when instances change;
//! `make_part` and `break_into_shapes` undo and redo as one step under both scopes; reserved ids load clean; inlays need one placement.
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::ids::{self, EXPANDED_ID};
use patiocnc_core::model::{PartInstance, ProjectData, ProjectFile, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::toolpath::{generate_cached, op_key, Cache, Cancel};
use patiocnc_core::{changes, deps, expand, generate, parts, shapes, verify, Units};
use std::collections::BTreeSet;

fn fixture() -> ProjectFile {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/parts.project.json");
    patiocnc_core::load_project(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn drawn_and_placed_paths_round_half_grid_coordinates_away_from_zero() {
    let origin = shapes::new_poly(&[[0.0, 0.0], [1.0, -1.0]], false, None).unwrap();
    let placed = parts::shape_world(
        &PartInstance {
            x: 0.0625,
            y: -0.0625,
            ..Default::default()
        },
        &origin,
    );
    let drawn = shapes::new_poly(&[[0.0625, -0.0625], [1.0625, -1.0625]], false, None).unwrap();
    assert_eq!(drawn.pts, [63, -63, 1063, -1063]);
    assert_eq!(placed.pts, drawn.pts);
}

#[test]
fn the_fixture_cuts_exactly_as_its_instances_broken_into_shapes() {
    let d = fixture().data;
    let out = generate(&d, Units::Metric).unwrap();
    assert!(
        verify::hazards(&out.lines).is_empty(),
        "{:?}",
        verify::hazards(&out.lines)
    );
    assert!(
        !out.notes.iter().any(|n| n.text.contains("no shapes")),
        "every operation has shapes: {:?}",
        out.notes
    );
    // flatten the grid into a real instance, then break every instance into shapes: the same cuts, line for line
    let mut b = d.clone();
    patiocnc_core::arrays::flatten(&mut b, 1);
    assert_eq!(b.instances.len(), 4);
    for id in b.instances.iter().map(|i| i.id).collect::<Vec<_>>() {
        parts::break_into_shapes(&mut b, id);
    }
    assert!(b.parts.is_empty() && b.instances.is_empty());
    assert_eq!(b.loops.len(), 4 * 4);
    let flat = generate(&b, Units::Metric).unwrap();
    assert_eq!(out.lines, flat.lines, "a Part cuts as its shapes would");
    // four placements of each shape are cut: the profile, the pocket and the two holes
    let e = expand::cutting(&d);
    for (op, n) in [(1, 4), (2, 4), (3, 8)] {
        assert_eq!(
            e.loops
                .iter()
                .filter(|l| l.uses_operation(OperationId::from_wire(op).unwrap()))
                .count(),
            n,
            "op {op}"
        );
    }
}

/// The cutting moves of operation `op` (0-based) below the top whose end lies inside the box `b`.
fn cuts(out: &patiocnc_core::Output, op: usize, b: [f64; 4]) -> Vec<&patiocnc_core::moves::Move> {
    out.moves
        .iter()
        .filter(|mv| mv.cut && mv.op == op && mv.to[2] < -1e-6)
        .filter(|mv| mv.to[0] >= b[0] && mv.to[0] <= b[2] && mv.to[1] >= b[1] && mv.to[1] <= b[3])
        .collect()
}

/// The distance in XY from `p` to the segment of `m`, when `m` cuts level at the depth of `p` or ends at `p`.
fn dist(p: [f64; 3], m: &patiocnc_core::moves::Move) -> f64 {
    if (m.to[2] - p[2]).abs() < 1e-6 && (m.to[0] - p[0]).hypot(m.to[1] - p[1]) < 1e-6 {
        return 0.0;
    } // a plunge, such as a peck
    if (m.from[2] - p[2]).abs() > 1e-6 || (m.to[2] - p[2]).abs() > 1e-6 {
        return f64::INFINITY;
    }
    let (dx, dy) = (m.to[0] - m.from[0], m.to[1] - m.from[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 {
        0.0
    } else {
        (((p[0] - m.from[0]) * dx + (p[1] - m.from[1]) * dy) / l2).clamp(0.0, 1.0)
    };
    (p[0] - m.from[0] - t * dx).hypot(p[1] - m.from[1] - t * dy)
}

#[test]
fn the_mirrored_instance_cuts_the_mirror_image_of_the_normal_one() {
    let d = fixture().data;
    let out = generate(&d, Units::Metric).unwrap();
    let (a, m) = (&d.instances[0], &d.instances[2]);
    assert!(!a.mirror && m.mirror && a.rot_deg == 0.0 && m.rot_deg == 0.0);
    let grow = |b: [f64; 4]| [b[0] - 10.0, b[1] - 10.0, b[2] + 10.0, b[3] + 10.0];
    let (ba, bm) = (
        grow(parts::part_bbox(&d, a).unwrap()),
        grow(parts::part_bbox(&d, m).unwrap()),
    );
    // the mirrored instance is the normal one flipped about its own origin's vertical, then moved
    let flip = |p: [f64; 3]| [m.x - (p[0] - a.x), p[1] - a.y + m.y, p[2]];
    for op in 0..3 {
        let want: Vec<[f64; 3]> = cuts(&out, op, ba).iter().map(|mv| flip(mv.to)).collect();
        let got = cuts(&out, op, bm);
        assert!(
            !want.is_empty() && !got.is_empty(),
            "op {op} cuts both instances"
        );
        // climb milling runs the mirror image the other way round, so arcs are split from the other end: every mirrored point
        // lies on a cut of the mirrored instance (within the arc tolerance), not on one of its end points
        let missing: Vec<_> = want
            .iter()
            .filter(|p| !got.iter().any(|q| dist(**p, q) <= 0.02))
            .collect();
        assert!(
            missing.is_empty(),
            "op {op}: {} of {} mirrored points not cut: {:?}",
            missing.len(),
            want.len(),
            &missing[..missing.len().min(5)]
        );
        // and the other way round: nothing is cut on the mirrored instance that the normal one does not cut
        let back: Vec<[f64; 3]> = got.iter().map(|mv| flip(mv.to)).collect();
        let normal = cuts(&out, op, ba);
        assert!(
            back.iter()
                .all(|p| normal.iter().any(|q| dist(*p, q) <= 0.02)),
            "op {op}: the mirrored instance cuts more"
        );
    }
}

#[test]
fn changing_part_a_keeps_the_cache_of_an_operation_on_part_b() {
    let mut d = fixture().data;
    // Part B: a copy of the Part for the fixture's second instance, with its own profile operation (manual tabs from the copy)
    let b_inst = d.instances[1].id;
    let b_part =
        parts::make_unique(&mut d, &patiocnc_core::selection::Selection::from([b_inst])).unwrap();
    let mut p = d.ops[0].p.clone();
    p.tab_pts = Some(vec![]);
    d.oid += 1;
    let op2 = OperationId::from_wire(d.oid).unwrap();
    // first in the order: a plan is kept per start point, and the first operation starts at home whatever the others cut
    d.ops.insert(
        0,
        patiocnc_core::model::Operation {
            name: "B cut out".into(),
            id: op2,
            p,
        },
    );
    let pb = d.parts.iter_mut().find(|p| p.id == b_part).unwrap();
    pb.loops[0].ops = vec![op2];
    for t in pb.tabs.iter_mut() {
        t.op = op2;
    }
    let k2 = 0;
    let machine = || {
        let mut m = d.machine_or_default().into_owned();
        patiocnc_core::machines::normalize(&mut m);
        m
    };
    let key = |d: &ProjectData| op_key(d, &machine(), k2, Units::Metric);
    let base = key(&d);
    let cache = Cache::new();
    generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
    let a = d.instances[0].id;
    type Edit = Box<dyn Fn(&mut ProjectData)>;
    let edits: Vec<(&str, Edit)> = vec![
        (
            "add an instance of A",
            Box::new(move |d| {
                parts::duplicate_instance(d, a, 0.0, 100.0);
            }),
        ),
        (
            "move an instance of A",
            Box::new(|d| {
                d.instances[0].x += 3.0;
            }),
        ),
        (
            "skip an instance of A",
            Box::new(|d| {
                d.instances[2].skip = true;
            }),
        ),
        (
            "delete an instance of A",
            Box::new(|d| {
                d.instances.remove(2);
            }),
        ),
    ];
    for (what, f) in edits {
        let mut e = d.clone();
        f(&mut e);
        assert_eq!(
            key(&e),
            base,
            "{what}: the key of the operation on Part B stays"
        );
        cache.reset_counts();
        generate_cached(&e, Units::Metric, &cache, &Cancel::never()).unwrap();
        let s = cache.stats();
        assert!(
            s.prepare_hits >= 1 && s.plan_hits >= 1,
            "{what}: Part B's operation is reused ({s:?})"
        );
    }
    // and its tabs are cut: two per instance of B
    let x = expand::cutting(&d);
    assert_eq!(x.ops[k2].p.tab_pts.as_ref().unwrap().len(), 2);
}

/// The undo steps of `make_part` and `break_into_shapes` on shapes with manual tabs: one step each, under both scopes, with no tab lost,
/// no orphan Part and no doubled shape.
#[test]
fn make_part_and_break_into_shapes_undo_and_redo_as_one_step() {
    for scope in [Scope::Drawing, Scope::All] {
        let mut f = fixture();
        // start from plain shapes: break everything first
        f.data.arrays.clear();
        f.data.instances.iter_mut().for_each(|i| i.arr = None);
        for id in f.data.instances.iter().map(|i| i.id).collect::<Vec<_>>() {
            parts::break_into_shapes(&mut f.data, id);
        }
        f.data.loops.truncate(4);
        let mut doc = Document::new(f, String::new());
        let start = doc.data().clone();
        let tabs = |d: &ProjectData| {
            d.ops[0].p.tab_pts.as_ref().map_or(0, Vec::len)
                + d.parts.iter().map(|p| p.tabs.len()).sum::<usize>()
        };
        assert_eq!(tabs(&start), 2);
        let sel: patiocnc_core::selection::Selection = start.loops.iter().map(|l| l.id).collect();
        let patiocnc_core::commands::Outcome { value: inst, .. } =
            patiocnc_core::commands::scripted::run(&mut doc, Some("Make Part"), |d| {
                parts::make_part(d, &sel, "Bracket")
            })
            .unwrap();
        let inst = inst.unwrap();
        let made = doc.data().clone();
        assert_eq!((made.loops.len(), made.parts.len(), tabs(&made)), (0, 1, 2));
        patiocnc_core::commands::scripted::run(&mut doc, Some("Break into shapes"), |d| {
            parts::break_into_shapes(d, inst)
        })
        .unwrap();
        let broken = doc.data().clone();
        assert_eq!(
            (
                broken.loops.len(),
                broken.parts.len(),
                broken.instances.len(),
                tabs(&broken)
            ),
            (4, 0, 0, 2)
        );
        doc.undo(scope).unwrap();
        assert_eq!(
            doc.data().parts,
            made.parts,
            "{scope:?}: undo brings the Part back whole"
        );
        assert_eq!((doc.data().loops.len(), tabs(doc.data())), (0, 2));
        doc.undo(scope).unwrap();
        assert_eq!(
            doc.data().loops,
            start.loops,
            "{scope:?}: and the shapes before it"
        );
        assert!(
            doc.data().parts.is_empty() && doc.data().instances.is_empty() && tabs(doc.data()) == 2
        );
        doc.redo(scope).unwrap();
        assert_eq!(
            (
                doc.data().loops.len(),
                doc.data().parts.len(),
                doc.data().instances.len(),
                tabs(doc.data())
            ),
            (0, 1, 1, 2)
        );
        doc.redo(scope).unwrap();
        assert_eq!(doc.data().loops.len(), 4);
        assert!(doc.data().parts.is_empty() && tabs(doc.data()) == 2);
        assert_eq!(ids::all_ids(doc.data()).len(), 4);
    }
}

#[test]
fn reserved_and_repeated_ids_of_parts_and_instances_load_clean() {
    let mut json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/parts.project.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let d = &mut json["data"];
    d["parts"][0]["id"] = 0.into();
    d["parts"][0]["loops"][0]["id"] = serde_json::json!(EXPANDED_ID);
    d["parts"][0]["loops"][1]["id"] = serde_json::json!(u64::MAX);
    d["instances"][0]["id"] = serde_json::json!(EXPANDED_ID + 5);
    d["instances"][1]["id"] = d["instances"][2]["id"].clone();
    d["sid"] = serde_json::json!(EXPANDED_ID);
    let f = patiocnc_core::load_project(&json.to_string()).unwrap();
    let d = &f.data;
    let all = ids::all_ids(d);
    let n = d.parts.iter().map(|p| 1 + p.loops.len()).sum::<usize>() + d.instances.len();
    assert_eq!(all.len(), n, "every id unique");
    assert!(
        all.iter()
            .all(|&id| id > ObjectId::NONE && id < ObjectId::from_wire(EXPANDED_ID))
            && d.sid < EXPANDED_ID
            && all.iter().all(|&id| id <= ObjectId::from_wire(d.sid))
    );
    // an instance whose Part id was renumbered no longer finds it, and goes with the Part's other references repaired
    assert!(d
        .instances
        .iter()
        .all(|i| d.parts.iter().any(|p| p.id == i.part)));
}

#[test]
fn an_inlay_on_a_one_instance_part_makes_its_plug_beside_it_and_on_a_piece() {
    let mut d = shapes::blank_project().data;
    d.stock.w = 300.0;
    d.loops
        .push(shapes::new_poly(&[[10.0, 10.0], [40.0, 10.0], [25.0, 35.0]], true, None).unwrap());
    ids::normalize(&mut d);
    let s = d.loops[0].id;
    let inst = parts::make_part(
        &mut d,
        &patiocnc_core::selection::Selection::from([s]),
        "Triangle",
    )
    .unwrap();
    // turn the instance, so the plug must come from its placed shape, not the Part's local one
    d.instances[0].rot_deg = 90.0;
    assert!(patiocnc_core::why::add_operation(
        &d,
        &patiocnc_core::selection::Selection::from([s]),
        OpKind::Inlay
    )
    .is_none());
    shapes::add_operation(
        &mut d,
        &patiocnc_core::selection::Selection::from([s]),
        OpKind::Inlay,
    );
    let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
    assert!(
        d.parts[0].loops[0].uses_operation(pocket),
        "the pocket is the Part's"
    );
    assert_eq!(d.loops.len(), 1, "the plug is a top-level shape");
    let placed = parts::part_bbox(&d, &d.instances[0]).unwrap();
    let pb = shapes::bbox(&d.loops[0]).unwrap();
    let w = placed[2] - placed[0];
    assert!(
        (pb[0] - (placed[0] + w + 10.0)).abs() < 1e-3
            && ((pb[3] - pb[1]) - (placed[3] - placed[1])).abs() < 1e-3,
        "beside the turned instance: {placed:?} {pb:?}"
    );
    assert!(d.loops[0].uses_operation(plug));
    generate(&d, Units::Metric).unwrap();
    // on a separate piece: rebuilt from the instance's placed pocket
    shapes::put_plug_on_piece(
        &mut d,
        pocket,
        plug,
        Some(patiocnc_core::model::PlugPiece {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 100.0,
            t: 6.0,
            mat: "wood".into(),
            zr: "ll".into(),
            zm: "top".into(),
            zh: 0.0,
            same: false,
        }),
    );
    assert_eq!(d.loops.len(), 1);
    let pb2 = shapes::bbox(&d.loops[0]).unwrap();
    assert!(((pb2[2] - pb2[0]) - w).abs() < 1e-3);
    // a second instance that is cut makes the inlay refused, for the button and for the export
    parts::duplicate_instance(&mut d, inst, 0.0, 60.0);
    assert!(patiocnc_core::why::add_operation(
        &d,
        &patiocnc_core::selection::Selection::from([s]),
        OpKind::Inlay
    )
    .is_some());
    let e = generate(&d, Units::Metric).unwrap_err();
    assert!(
        e.contains("group 'Triangle', which is there 2 times"),
        "{e}"
    );
    assert!(patiocnc_core::pieces::generate_parts(&d, Units::Metric).is_err());
}

#[test]
fn steps_on_parts_are_named_and_deleting_instances_says_what_it_takes() {
    let d = fixture().data;
    let mut e = d.clone();
    let i = e.instances[1].id;
    parts::duplicate_instance(&mut e, i, 0.0, 80.0);
    assert_eq!(changes::label(&d, &e), "Place Bracket #4");
    let mut s = d.clone();
    s.instances[1].skip = true;
    assert_eq!(changes::label(&d, &s), "Skip cutting Bracket #2");
    let mut m = d.clone();
    m.instances[0].x += 5.0;
    assert_eq!(changes::label(&d, &m), "Move Bracket #1");
    let mut b = d.clone();
    parts::break_into_shapes(&mut b, i);
    assert_eq!(changes::label(&d, &b), "Ungroup");
    let mut p = d.clone();
    p.parts[0].loops[1]
        .pts
        .moving()
        .iter_mut()
        .for_each(|v| *v += 1000);
    assert_eq!(changes::label(&d, &p), "Edit group Bracket");
    let ids: Vec<ObjectId> = d.instances.iter().map(|i| i.id).collect();
    let one = deps::instance_impact(&d, &patiocnc_core::selection::Selection::from([ids[0]]));
    assert_eq!(one.len(), 3, "each operation of the Part: {one:?}");
    assert!(
        one[0].text.contains("loses 1 group (2 remain)") && one[0].linked,
        "{one:?}"
    );
    let all = deps::instance_impact(&d, &ids.iter().copied().collect());
    assert!(
        all[0].text.contains("loses the group Bracket") && !all[0].linked,
        "{all:?}"
    );
    // a group just made is named so
    let mut f = shapes::blank_project().data;
    f.loops
        .push(shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None));
    ids::normalize(&mut f);
    let g0 = f.clone();
    let sel = BTreeSet::from([f.loops[0].id]);
    parts::make_part(&mut f, &sel, "");
    assert_eq!(changes::label(&g0, &f), "Group");
    let _ = (
        PartInstance::default(),
        TabPt {
            s: ObjectId::NONE,
            place: patiocnc_core::model::Place::new(1, 0.0),
        },
    );
}

#[test]
fn design_counts_the_shapes_of_placed_parts_as_shapes_of_their_operations() {
    // the operations of the fixture use only Part shapes: none of them is empty, and no shape lacks an operation
    let d = fixture().data;
    let kinds: Vec<_> = patiocnc_core::checks::drawing(&d)
        .into_iter()
        .map(|f| f.kind)
        .collect();
    assert!(kinds.is_empty(), "{kinds:?}");
    // skipping every instance leaves the operations without anything to cut
    let mut s = d.clone();
    s.instances.iter_mut().for_each(|i| i.skip = true);
    let found = patiocnc_core::checks::drawing(&s);
    let empty = found
        .iter()
        .filter(|f| f.kind == patiocnc_core::checks::Kind::EmptyOperation)
        .count();
    assert_eq!(empty, 3);
    // and says once that the Part is not cut, by name
    let skipped: Vec<_> = found
        .iter()
        .filter(|f| f.kind == patiocnc_core::checks::Kind::AllSkipped)
        .collect();
    assert_eq!(skipped.len(), 1);
    assert!(skipped[0].msg.contains("Bracket"), "{}", skipped[0].msg);
    // one instance cut again: no finding
    s.instances[0].skip = false;
    assert!(patiocnc_core::checks::drawing(&s)
        .iter()
        .all(|f| f.kind != patiocnc_core::checks::Kind::AllSkipped));
}
