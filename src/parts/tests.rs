use super::*;
use crate::shapes::{add_operation, bbox, blank_project, new_circle, new_poly, new_rect};

fn inst(x: f64, y: f64, rot: f64, mirror: bool) -> PartInstance {
    PartInstance {
        id: ObjectId::from_wire(1),
        part: ObjectId::from_wire(1),
        x,
        y,
        rot_deg: rot,
        mirror,
        ..PartInstance::default()
    }
}
fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9
}

#[test]
fn to_world_and_to_local_round_trip_at_any_rotation_with_and_without_the_mirror() {
    for rot in [0.0, 30.0, 90.0, 137.5, 180.0, 270.0, 359.0] {
        for mirror in [false, true] {
            let i = inst(12.5, -4.0, rot, mirror);
            for p in [[0.0, 0.0], [10.0, 3.0], [-7.25, 22.0]] {
                assert!(
                    near(to_local(&i, to_world(&i, p)), p),
                    "rot {rot} mirror {mirror} {p:?}"
                );
            }
        }
    }
    // mirror first, then turn: (1, 0) mirrored is (-1, 0), turned 90° it is (0, -1)
    let w = to_world(&inst(0.0, 0.0, 90.0, true), [1.0, 0.0]);
    assert!(near(w, [0.0, -1.0]), "{w:?}");
}

#[test]
fn mirroring_a_placement_keeps_one_encoding_and_matches_mirroring_its_points() {
    for rot in [0.0, 45.0, 90.0, 200.0] {
        for mirror in [false, true] {
            for left_right in [true, false] {
                let a = inst(20.0, 10.0, rot, mirror);
                let mut b = a.clone();
                mirror_placement(&mut b, left_right, 50.0);
                assert!((0.0..360.0).contains(&b.rot_deg));
                for p in [[3.0, 4.0], [-6.0, 1.5]] {
                    let w = to_world(&a, p);
                    let want = if left_right {
                        [100.0 - w[0], w[1]]
                    } else {
                        [w[0], 100.0 - w[1]]
                    };
                    assert!(
                        near(to_world(&b, p), want),
                        "rot {rot} mirror {mirror} lr {left_right}: {:?} vs {want:?}",
                        to_world(&b, p)
                    );
                }
                // twice is the placement it started as
                mirror_placement(&mut b, left_right, 50.0);
                assert_eq!(b.mirror, a.mirror);
                assert!(
                    (b.rot_deg - canonical_rot(a.rot_deg)).abs() < 1e-9
                        && (b.x - a.x).abs() < 1e-9
                        && (b.y - a.y).abs() < 1e-9
                );
            }
        }
    }
    // a left-to-right flip then a top-to-bottom flip is a half turn: no mirror, rotation + 180
    let mut c = inst(0.0, 0.0, 30.0, false);
    mirror_placement(&mut c, true, 0.0);
    mirror_placement(&mut c, false, 0.0);
    assert!(!c.mirror && (c.rot_deg - 210.0).abs() < 1e-9, "{c:?}");
}

#[test]
fn a_mirrored_instance_reverses_closed_shapes_keeps_open_ones_and_measures_the_start_again() {
    let mut sq = new_poly(
        &[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]],
        true,
        None,
    )
    .unwrap();
    sq.start = shapes::places::round(&sq, 0.1);
    let line = new_poly(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]], false, None).unwrap();
    let area = |l: &LoopData| crate::clip::area(&l.path());
    let a = area(&sq);
    for (rot, mirror) in [(0.0, false), (90.0, false), (0.0, true), (33.0, true)] {
        let i = inst(50.0, 50.0, rot, mirror);
        let w = shape_world(&i, &sq);
        assert_eq!(
            area(&w).signum(),
            a.signum(),
            "closed shapes keep their winding sense (rot {rot}, mirror {mirror})"
        );
        // the start point is the placed image of the local one
        let want = to_world(&i, shapes::places::point_round(&sq, 0.1).unwrap());
        let got = shapes::places::start_point(&w).unwrap();
        assert!(
            (got[0] - want[0]).hypot(got[1] - want[1]) < 2e-3,
            "rot {rot} mirror {mirror}: {got:?} vs {want:?}"
        );
        let wl = shape_world(&i, &line);
        let first = to_world(&i, [0.0, 0.0]);
        assert!(
            ((wl.pts[0] as f64 / S) - first[0]).abs() < 1e-3
                && ((wl.pts[1] as f64 / S) - first[1]).abs() < 1e-3,
            "open paths keep their order"
        );
    }
}

#[test]
fn rectangles_and_ellipses_survive_only_quarter_turns() {
    let r = new_rect([-5.0, -3.0], [5.0, 3.0], 1.0, None);
    let c = new_circle([0.0, 0.0], 4.0, None);
    assert!(r.rc.is_some() && c.cr.is_some());
    for rot in [0.0, 90.0, 180.0, 270.0] {
        assert!(
            shape_world(&inst(0.0, 0.0, rot, true), &r).rc.is_some(),
            "{rot}"
        );
    }
    assert!(shape_world(&inst(0.0, 0.0, 30.0, false), &r).rc.is_none());
    assert!(
        shape_world(&inst(0.0, 0.0, 30.0, false), &c).cr.is_some(),
        "a circle stays a circle"
    );
}

/// Two rectangles in a profile with two manual tabs on the first, and a pocket on the second.
fn project() -> (ProjectData, Selection, OperationId, OperationId) {
    let mut d = blank_project().data;
    d.loops
        .push(new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None));
    d.loops
        .push(new_rect([20.0, 15.0], [30.0, 25.0], 0.0, None));
    d.loops.push(new_circle([100.0, 100.0], 3.0, None));
    crate::ids::normalize(&mut d);
    let (a, b) = (d.loops[0].id, d.loops[1].id);
    add_operation(&mut d, &Selection::from([a]), OpKind::Outside);
    let prof = crate::ids::OperationId::from_wire(d.oid).unwrap();
    add_operation(&mut d, &Selection::from([b]), OpKind::Pocket);
    let pocket = crate::ids::OperationId::from_wire(d.oid).unwrap();
    let o = d.ops.iter_mut().find(|o| o.id == prof).unwrap();
    o.p.tabs = true;
    o.p.tab_pts = Some(vec![
        TabPt {
            s: a,
            place: crate::model::Place::new(1, 0.5),
        },
        TabPt {
            s: a,
            place: crate::model::Place::new(2, 0.5),
        },
    ]);
    (d, Selection::from([a, b]), prof, pocket)
}

/// Where the tab `k` of a Part is, in the coordinates of the Part.
fn tab_at(p: &PartDef, k: usize) -> [f64; 2] {
    let t = &p.tabs[k];
    let l = p.loops.iter().find(|l| l.id == t.s).expect("its shape");
    shapes::places::point_at(l, &t.place).expect("a place").0
}

#[test]
fn make_part_moves_the_shapes_keeps_ids_and_operations_and_converts_the_tabs() {
    let (mut d, sel, prof, pocket) = project();
    let before: Vec<LoopData> = d.loops[..2].to_vec();
    let id = make_part(&mut d, &sel, "").unwrap();
    assert_eq!(d.loops.len(), 1, "the circle stays");
    assert_eq!((d.parts.len(), d.instances.len()), (1, 1));
    let (p, i) = (&d.parts[0], &d.instances[0]);
    assert_eq!(i.id, id);
    assert_eq!(p.name, "Part 1");
    assert_eq!(
        (i.x, i.y),
        (30.0, 20.0),
        "placed at the centre of the shapes"
    );
    assert_eq!(
        p.loops.iter().map(|l| l.id).collect::<BTreeSet<_>>(),
        sel,
        "the shapes keep their ids"
    );
    assert!(p.loops[0].uses_operation(prof) && p.loops[1].uses_operation(pocket));
    assert_eq!(
        bbox(&p.loops[0]).unwrap(),
        [-20.0, -10.0, 20.0, 10.0],
        "local coordinates"
    );
    for (pl, b) in p.loops.iter().zip(&before) {
        assert_eq!(
            shape_world(i, pl).pts,
            b.pts,
            "placed exactly where they were"
        );
    }
    assert_eq!(p.tabs.len(), 2);
    assert!(p.tabs.iter().all(|t| t.op == prof && t.s == before[0].id));
    assert!(
        near(tab_at(p, 0), [0.0, -10.0]) && near(tab_at(p, 1), [20.0, 0.0]),
        "{:?}",
        p.tabs
    );
    assert!(
        d.ops
            .iter()
            .find(|o| o.id == prof)
            .unwrap()
            .p
            .tab_pts
            .as_ref()
            .unwrap()
            .is_empty(),
        "the top-level tabs moved into the Part"
    );
    // ids stay unique across kinds
    let all = crate::ids::all_ids(&d);
    assert_eq!(all.len(), 1 + 1 + 2 + 1);
    assert!(make_part(&mut d, &BTreeSet::new(), "x").is_none());
}

#[test]
fn shape_local_undoes_shape_world_for_every_placement() {
    let l = new_poly(&[[1.0, 2.0], [11.0, 2.0], [6.0, 9.0]], true, None).unwrap();
    for (rot, mirror) in [
        (0.0, false),
        (90.0, false),
        (180.0, true),
        (270.0, true),
        (0.0, true),
    ] {
        let i = inst(40.0, -7.0, rot, mirror);
        let back = shape_local(&i, &shape_world(&i, &l));
        assert_eq!(back.pts, l.pts, "{rot} {mirror}");
    }
}

#[test]
fn moving_turning_deleting_and_picking_instances() {
    let (mut d, sel, _, _) = project();
    let a = make_part(&mut d, &sel, "Box").unwrap();
    let b = duplicate_instance(&mut d, a, 100.0, 0.0).unwrap();
    let both = BTreeSet::from([a, b]);
    assert_eq!(selection_bbox(&d, &both), Some([10.0, 10.0, 150.0, 30.0]));
    let circle = d.loops[0].id;
    let j = selection_bbox(&d, &BTreeSet::from([a, circle])).unwrap();
    assert!(
        near([j[0], j[1]], [10.0, 10.0])
            && near(
                [(j[2] * 10.0).round() / 10.0, (j[3] * 10.0).round() / 10.0],
                [103.0, 103.0]
            ),
        "shapes and instances together: {j:?}"
    );
    translate_selection(&mut d, &BTreeSet::from([a, circle]), 5.0, 1.0);
    assert_eq!((d.instances[0].x, d.instances[0].y), (35.0, 21.0));
    assert!((bbox(&d.loops[0]).unwrap()[0] - 102.0).abs() < 0.01);
    d.instances[1].lock = true;
    translate_selection(&mut d, &both, 1.0, 0.0);
    assert_eq!(d.instances[1].x, 130.0, "a locked instance stays");
    d.instances[1].lock = false;
    assert!(rotate_instances(
        &mut d,
        &BTreeSet::from([a]),
        [36.0, 21.0],
        90.0
    ));
    assert_eq!(d.instances[0].rot_deg, 90.0);
    assert!(
        near([d.instances[0].x, d.instances[0].y], [36.0, 21.0]),
        "turned about its own origin"
    );
    assert_eq!(
        pick_instance(&d, [130.0, 10.0], 0.5),
        Some(b),
        "on the outline of the second one"
    );
    assert_eq!(pick_instance(&d, [130.0, 50.0], 0.5), None);
    assert_eq!(
        crate::pick::in_box(&d, [100.0, 0.0, 200.0, 40.0], false, false),
        BTreeSet::from([b])
    );
    assert_eq!(
        crate::pick::in_box(&d, [0.0, 0.0, 38.0, 40.0], true, false),
        BTreeSet::from([a]),
        "touching"
    );
    assert!(
        set_skip(&mut d, &BTreeSet::from([b]), true)
            && !set_skip(&mut d, &BTreeSet::from([b]), true)
    );
    assert_eq!(
        pick_instance(&d, [130.0, 10.0], 0.5),
        Some(b),
        "a skipped instance is drawn, so picked"
    );
    d.instances[1].hide = true;
    assert_eq!(
        pick_instance(&d, [130.0, 10.0], 0.5),
        None,
        "a hidden one is not"
    );
    assert_eq!(duplicate_instances(&mut d, &both, 0.0, 50.0).len(), 2);
    let all: Selection = d.instances.iter().map(|i| i.id).collect();
    delete(&mut d, &all);
    assert!(d.parts.is_empty(), "the Part goes with its last instance");
}

#[test]
fn an_edit_session_writes_back_into_the_part_and_reaches_every_instance() {
    let (mut d, sel, prof, _) = project();
    let a = make_part(&mut d, &sel, "Box").unwrap();
    // the opened instance is turned and mirrored; a sibling sits elsewhere as drawn
    d.instances[0].rot_deg = 90.0;
    d.instances[0].mirror = true;
    let b = duplicate_instance(&mut d, a, 100.0, 50.0).unwrap();
    d.instances[1].rot_deg = 0.0;
    d.instances[1].mirror = false;
    let part0 = d.parts[0].clone();
    let mut s = edit_session(&d, a).unwrap();
    assert!(s.parts.is_empty() && s.instances.is_empty() && s.loops.len() == 2);
    assert_eq!(
        s.ops
            .iter()
            .find(|o| o.id == prof)
            .unwrap()
            .p
            .tab_pts
            .as_ref()
            .unwrap()
            .len(),
        2,
        "the Part's tabs, on the placed shapes"
    );
    // nothing changed: the Part stays as it was
    let mut same = d.clone();
    assert!(commit_session(&mut same, a, &s));
    assert_eq!(
        same.parts[0]
            .loops
            .iter()
            .map(|l| l.pts.clone())
            .collect::<Vec<_>>(),
        part0
            .loops
            .iter()
            .map(|l| l.pts.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(same.parts[0].tabs.len(), 2);
    for k in 0..2 {
        assert!(near(tab_at(&same.parts[0], k), tab_at(&part0, k)));
    }
    // move the pocket 2 mm up on the stock: in the opened (turned, mirrored) instance's Part that is a move along local x
    let pocket = s.loops[1].id;
    shapes::translate(&mut s.loops[1], 0.0, 2.0);
    s.loops.push(new_circle([0.0, 0.0], 1.0, None));
    let n = crate::ids::fresh(&mut s);
    s.loops.last_mut().unwrap().id = n;
    let g = session_ghosts(&d, a, &s);
    assert_eq!(
        g.len(),
        1 + 3,
        "the circle, and the sibling with its new hole"
    );
    assert!(commit_session(&mut d, a, &s));
    let pl = d.parts[0].loops.iter().find(|l| l.id == pocket).unwrap();
    let b0 = bbox(part0.loops.iter().find(|l| l.id == pocket).unwrap()).unwrap();
    let b1 = bbox(pl).unwrap();
    assert!(
        near([b1[0] - b0[0], b1[1] - b0[1]], [-2.0, 0.0]),
        "{b0:?} {b1:?}"
    );
    assert_eq!(d.parts[0].loops.len(), 3, "the new circle is the Part's");
    assert!(
        crate::ids::all_ids(&d).len()
            == crate::ids::all_ids(&d)
                .iter()
                .collect::<BTreeSet<_>>()
                .len()
    );
    // the sibling sees it too
    let e = crate::expand::cutting(&d);
    assert_eq!(e.loops.len(), 1 + 3 + 3);
    // an emptied Part goes with its instances
    let mut s2 = edit_session(&d, b).unwrap();
    s2.loops.clear();
    assert!(commit_session(&mut d, b, &s2));
    assert!(d.parts.is_empty() && d.instances.is_empty());
}

#[test]
fn duplicate_mirror_copy_and_make_unique() {
    let (mut d, sel, _, _) = project();
    let i0 = make_part(&mut d, &sel, "Side").unwrap();
    let i1 = duplicate_instance(&mut d, i0, 60.0, 0.0).unwrap();
    assert_eq!(d.instances.len(), 2);
    assert_eq!(d.instances[1].x, 90.0);
    let copies = mirror_copy_instances(&mut d, &BTreeSet::from([i1]), true, 10.0);
    assert_eq!(copies.len(), 1);
    let (b1, b2) = (
        part_bbox(&d, &d.instances[1]).unwrap(),
        part_bbox(&d, &d.instances[2]).unwrap(),
    );
    assert!(
        (b2[0] - (b1[2] + 10.0)).abs() < 1e-9 && d.instances[2].mirror,
        "{b1:?} {b2:?}"
    );
    assert!(mirror_instances(&mut d, &BTreeSet::from([i0]), false));
    assert!(d.instances[0].mirror && (d.instances[0].rot_deg - 180.0).abs() < 1e-9);
    // make unique detaches one instance onto a copy of the Part, with fresh ids and its tabs
    let p2 = make_unique(&mut d, &BTreeSet::from([i1])).unwrap();
    assert_eq!(d.parts.len(), 2);
    assert_eq!(d.parts[1].name, "Side (copy)");
    assert_eq!(d.instances.iter().find(|i| i.id == i1).unwrap().part, p2);
    let new_ids: Selection = d.parts[1].loops.iter().map(|l| l.id).collect();
    assert!(new_ids.is_disjoint(&sel));
    assert!(d.parts[1].tabs.iter().all(|t| new_ids.contains(&t.s)) && d.parts[1].tabs.len() == 2);
    assert_eq!(
        crate::ids::all_ids(&d).len(),
        1 + 2 + 2 * 2 + 3,
        "every id unique: the circle, two Parts, their shapes, three instances"
    );
}

#[test]
fn break_into_shapes_gives_placed_shapes_their_tabs_and_text_groups() {
    let (mut d, sel, prof, _) = project();
    let spec: crate::model::TextSpec = serde_json::from_str(r#"{"content":"ab","font":"Hack","size":10.0,"spacing":0.0,"align":"Left","path":[[10.0,10.0]]}"#).unwrap();
    d.groups.push(crate::model::ShapeGroup {
        id: 3,
        name: "Text: ab".into(),
        locked: false,
        linked: None,
        generated: None,
        text: Some(spec),
    });
    d.loops[1].grp = Some(3);
    let i0 = make_part(&mut d, &sel, "").unwrap();
    assert!(
        d.groups.is_empty() && d.parts[0].groups.len() == 1,
        "the text group moved into the Part"
    );
    let i1 = duplicate_instance(&mut d, i0, 0.0, 50.0).unwrap();
    mirror_instances(&mut d, &BTreeSet::from([i1]), true);
    let n = d.loops.len();
    let a = break_into_shapes(&mut d, i0);
    let b = break_into_shapes(&mut d, i1);
    assert_eq!((a.len(), b.len()), (2, 2));
    assert!(
        d.parts.is_empty() && d.instances.is_empty(),
        "the Part goes with its last instance"
    );
    assert_eq!(d.loops.len(), n + 4);
    assert_eq!(crate::ids::all_ids(&d).len(), d.loops.len());
    assert_eq!(
        bbox(&d.loops[n]).unwrap(),
        [10.0, 10.0, 50.0, 30.0],
        "back where it was made"
    );
    let tabs = d
        .ops
        .iter()
        .find(|o| o.id == prof)
        .unwrap()
        .p
        .tab_pts
        .clone()
        .unwrap();
    assert_eq!(tabs.iter().filter(|t| t.s == a[0]).count(), 2);
    assert_eq!(tabs.iter().filter(|t| t.s == b[0]).count(), 2);
    // the unmirrored copy keeps its text, the mirrored one is plain outlines; both groups are new and unlocked
    assert_eq!(d.groups.len(), 2);
    let ga = d.loops.iter().find(|l| l.id == a[1]).unwrap().grp.unwrap();
    let gb = d.loops.iter().find(|l| l.id == b[1]).unwrap().grp.unwrap();
    assert_ne!(ga, gb);
    let (ta, tb) = (
        d.groups.iter().find(|g| g.id == ga).unwrap(),
        d.groups.iter().find(|g| g.id == gb).unwrap(),
    );
    assert!(
        ta.text
            .as_ref()
            .is_some_and(|t| t.path == vec![[10.0, 10.0]])
            && !ta.locked
    );
    assert!(tb.text.is_none());
}

#[test]
fn repair_refs_drops_dangling_instances_tabs_and_orphan_parts() {
    let (mut d, sel, prof, _) = project();
    let i0 = make_part(&mut d, &sel, "").unwrap();
    d.parts.push(PartDef {
        id: ObjectId::from_wire(999),
        ..PartDef::default()
    });
    d.instances.push(PartInstance {
        id: ObjectId::from_wire(998),
        part: ObjectId::from_wire(12345),
        ..PartInstance::default()
    });
    d.ops.retain(|o| o.id != prof);
    let ops: Vec<OperationId> = d.ops.iter().map(|o| o.id).collect();
    repair_refs(&mut d, &ops);
    assert_eq!(
        d.instances.iter().map(|i| i.id).collect::<Vec<_>>(),
        vec![i0]
    );
    assert_eq!(d.parts.len(), 1);
    assert!(d.parts[0].tabs.is_empty() && !d.parts[0].loops[0].uses_operation(prof));
}

#[test]
fn inlays_need_one_placement() {
    let mut d = blank_project().data;
    d.loops
        .push(new_rect([10.0, 10.0], [30.0, 20.0], 0.0, None));
    crate::ids::normalize(&mut d);
    let s = d.loops[0].id;
    add_operation(&mut d, &Selection::from([s]), OpKind::Inlay);
    assert!(inlay_conflicts(&d).is_empty());
    // a one-instance Part is fine
    let i0 = make_part(&mut d, &Selection::from([s]), "Star").unwrap();
    assert!(inlay_conflicts(&d).is_empty() && inlay_refused(&d, &Selection::from([s])).is_none());
    let i1 = duplicate_instance(&mut d, i0, 40.0, 0.0).unwrap();
    let c = inlay_conflicts(&d);
    assert_eq!(c.len(), 1);
    assert!(c[0].1.contains("'Star', which is there 2 times"), "{c:?}");
    assert!(inlay_refused(&d, &Selection::from([s])).is_some());
    // a skipped instance is not cut, so one placement is left
    d.instances.iter_mut().find(|i| i.id == i1).unwrap().skip = true;
    assert!(inlay_conflicts(&d).is_empty());
    // a live array of more than one cell is refused
    let mut e = blank_project().data;
    e.loops
        .push(new_rect([10.0, 10.0], [30.0, 20.0], 0.0, None));
    crate::ids::normalize(&mut e);
    let s = e.loops[0].id;
    add_operation(&mut e, &Selection::from([s]), OpKind::Inlay);
    crate::arrays::create(
        &mut e,
        &[0],
        crate::model::GridArray {
            cols: 3,
            rows: 1,
            ..crate::model::GridArray::default()
        },
    );
    let c = inlay_conflicts(&e);
    assert_eq!(
        c.len(),
        1,
        "the pocket; the plug's shapes are not in the array {c:?}"
    );
    assert!(c[0].1.contains("live array (3 copies)"), "{c:?}");
}
#[test]
fn features_are_picked_attached_tabbed_and_started_on_every_instance() {
    let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
    let (mut d, sel, prof, pocket) = project();
    let (a, b) = (d.loops[0].id, d.loops[1].id);
    // the outline is 40 x 20 about the Part's origin; the first instance sits at (30, 20) as drawn
    let first = make_part(&mut d, &sel, "Box").unwrap();
    let second = duplicate_instance(&mut d, first, 0.0, 100.0).unwrap();
    // the second is mirrored and turned a quarter: local (x, y) lands at (30 - y, 120 - x)
    {
        let i = d.instances.iter_mut().find(|i| i.id == second).unwrap();
        i.rot_deg = 90.0;
        i.mirror = true;
    }
    let pid = d.parts[0].id;

    // picking: the feature and the instance it was picked on
    assert_eq!(pick_feature(&d, [30.0, 10.0], 0.5), Some((a, first)));
    assert_eq!(pick_feature(&d, [20.0, 120.0], 0.5), Some((a, second)));
    assert_eq!(pick_instance(&d, [20.0, 120.0], 0.5), Some(second));
    assert_eq!(feature_instances(&d, a), Some(2));
    assert_eq!(
        crate::pick::in_box(&d, [0.0, 0.0, 60.0, 40.0], false, true),
        BTreeSet::from([a, b])
    );
    assert_eq!(
        crate::pick::in_box(&d, [25.0, 0.0, 26.0, 40.0], true, true),
        BTreeSet::from([a, b]),
        "touching"
    );
    assert_eq!(
        feature_label(&d, &Selection::from([a])).as_deref(),
        Some("Shape in a group · 2 copies")
    );
    assert_eq!(
        feature_label(&d, &Selection::from([a, b])).as_deref(),
        Some("2 shapes in a group · 2 copies")
    );
    assert_eq!(feature_label(&d, &BTreeSet::from([first])), None);
    // of a group that is there once, and of two groups
    let mut two = d.clone();
    let lone = two.loops.first().unwrap().id;
    make_part(&mut two, &Selection::from([lone]), "Other").unwrap();
    let label = |sel| feature_label(&two, &sel);
    assert_eq!(label([lone].into()).as_deref(), Some("Shape in a group"));
    assert_eq!(
        label([a, lone].into()).as_deref(),
        Some("2 shapes in 2 groups")
    );

    // attaching and detaching a feature edits the Part, so every instance follows
    assert!(shapes::edit_operation_shapes(
        &mut d,
        &Selection::from([a]),
        pocket,
        shapes::Membership::Add
    ));
    assert!(d.parts[0]
        .loops
        .iter()
        .find(|l| l.id == a)
        .unwrap()
        .uses_operation(pocket));
    assert_eq!(
        crate::expand::cutting(&d)
            .loops
            .iter()
            .filter(|l| l.uses_operation(pocket))
            .count(),
        4
    );
    assert!(shapes::edit_operation_shapes(
        &mut d,
        &Selection::from([a]),
        pocket,
        shapes::Membership::Remove
    ));
    assert_eq!(
        crate::expand::cutting(&d)
            .loops
            .iter()
            .filter(|l| l.uses_operation(pocket))
            .count(),
        2
    );
    // a new operation on a selected instance takes every shape of its Part
    add_operation(&mut d, &BTreeSet::from([second]), OpKind::Online);
    let online = crate::ids::OperationId::from_wire(d.oid).unwrap();
    assert!(d.parts[0].loops.iter().all(|l| l.uses_operation(online)));

    // a tab placed on the second instance is held by the Part and shown on both
    let held = d.parts[0].tabs.len();
    assert_eq!(part_tab_count(&d, prof), held);
    assert!(add_part_tab(&mut d, prof, a, second, [20.0, 125.0]));
    let t = tab_at(&d.parts[0], held);
    assert!(close(t, [-5.0, 10.0]), "{t:?}");
    let shown: Vec<PlacedTab> = placed_tabs(&d, prof)
        .into_iter()
        .filter(|p| p.index == held)
        .collect();
    assert_eq!(shown.len(), 2);
    assert!(
        shown
            .iter()
            .any(|p| p.instance == first && close(p.at, [25.0, 30.0])),
        "{shown:?}"
    );
    assert!(
        shown
            .iter()
            .any(|p| p.instance == second && close(p.at, [20.0, 125.0])),
        "{shown:?}"
    );
    assert_eq!(
        nearest_feature(&d, prof, [36.0, 31.0]).map(|n| (n.0, n.1)),
        Some((a, first))
    );
    // dragged on the first instance: it moves on both
    assert!(move_part_tab(&mut d, pid, held, a, first, [35.0, 30.5]));
    let t = tab_at(&d.parts[0], held);
    assert!(close(t, [5.0, 10.0]), "{t:?}");
    assert!(
        !move_part_tab(&mut d, pid, held, a, first, [35.0, 30.5]),
        "no change, no edit"
    );
    // the cut has it on every placement: the expansion turns it into a tab of each placed outline
    let cut = crate::expand::cutting(&d);
    assert_eq!(
        cut.ops
            .iter()
            .find(|o| o.id == prof)
            .unwrap()
            .p
            .tab_pts
            .as_ref()
            .unwrap()
            .len(),
        2 * (held + 1)
    );
    assert!(remove_part_tab(&mut d, pid, held) && !remove_part_tab(&mut d, pid, 99));
    // switching to manual seeds the Part's shapes; back to automatic clears them
    assert!(clear_part_tabs(&mut d, prof));
    assert_eq!(part_tab_count(&d, prof), 0);
    assert!(seed_part_tabs(&mut d, prof, 4));
    assert_eq!(
        part_tab_count(&d, prof),
        4,
        "four on the outline, none on the pocket, which the profile does not cut"
    );

    // the start point, set where the pointer meets the outline on the mirrored, turned instance
    assert!(set_feature_start(&mut d, a, second, [20.0, 125.0]));
    let l = d.parts[0].loops.iter().find(|l| l.id == a).unwrap().clone();
    assert!(close(
        shapes::places::start_point(&l).unwrap(),
        [-5.0, 10.0]
    ));
    for (inst, at) in [(first, [25.0, 30.0]), (second, [20.0, 125.0])] {
        let w = feature_world(&d, a, inst).unwrap();
        assert!(
            close(shapes::places::start_point(&w).unwrap(), at),
            "every instance starts at the same place of its outline"
        );
    }
    assert!(
        !set_feature_start(&mut d, a, second, [20.0, 125.0]),
        "the same place: no change"
    );
    assert!(reset_feature_start(&mut d, a) && !reset_feature_start(&mut d, a));
}

#[test]
fn an_instance_box_reads_a_native_shape_by_its_curve() {
    // #258 review: as `shapes::bbox` does for a shape, so an array's pitch reads instances and shapes alike
    let mut d = blank_project().data;
    let mut l = LoopData::default();
    let circle = crate::curve::Contour::circle_of([40.0, 30.0], 10.0).unwrap();
    l.set_native(circle, None).unwrap();
    d.loops.push(l);
    crate::ids::normalize(&mut d);
    let sel = Selection::from([d.loops[0].id]);
    let i = make_part(&mut d, &sel, "Disc").unwrap();
    let inst = d.instances.iter_mut().find(|n| n.id == i).unwrap();
    (inst.rot_deg, inst.mirror) = (30.0, true);
    let inst = d.instances[0].clone();
    let b = part_bbox(&d, &inst).unwrap();
    let placed = shape_world(&inst, &part_of(&d, &inst).unwrap().loops[0]);
    let c = placed.native().unwrap().contour().bounds();
    assert!(
        (b[2] - b[0] - 20.0).abs() < 1e-9 && (b[3] - b[1] - 20.0).abs() < 1e-9,
        "{b:?}"
    );
    assert!(
        b.iter().zip(c).all(|(x, y)| (x - y).abs() < 1e-9),
        "{b:?} {c:?}"
    );
    // `shapes::bbox` reads the placed shape, which can round by a µm at some angles (#259 review): equal within that
    let s = bbox(&placed).unwrap();
    assert!(
        b.iter().zip(s).all(|(x, y)| (x - y).abs() <= 0.0005),
        "{b:?} {s:?}"
    );
}

/// Delete, as in the window.
fn delete(d: &mut ProjectData, ids: &Selection) {
    let file = crate::model::ProjectFile {
        data: d.clone(),
        ..shapes::blank_project()
    };
    let mut doc = crate::document::Document::new(file, String::new());
    let steps = doc.history().undo_len();
    crate::commands::delete_selection(&mut doc, ids).unwrap();
    assert_eq!(doc.history().undo_len(), steps + 1);
    *d = doc.data().clone();
    doc.undo(crate::history::Scope::Drawing).unwrap();
    doc.redo(crate::history::Scope::Drawing).unwrap();
    assert_eq!(doc.data(), d);
}
