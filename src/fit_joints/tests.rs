//! J1: segments (straight and rigid runs, canonical start), parts, measures (slotfit §5.2 step 1), the thickness estimate
//! (steps 2–5) and keys. Shapes are built here as the importers leave them: integer polylines with arcs in short chords.
use super::*;
use crate::ids::ObjectId;
use std::f64::consts::PI;

type P = [f64; 2];

/// A closed shape through the points (mm).
fn poly(pts: &[P]) -> LoopData {
    LoopData {
        c: 1,
        pts: crate::model::Points::new(
            pts.iter()
                .flat_map(|p| {
                    [
                        (p[0] * 1000.0).round() as i64,
                        (p[1] * 1000.0).round() as i64,
                    ]
                })
                .collect(),
        ),
        ..LoopData::default()
    }
}

/// Points of an arc about `c` from angle `a0` to `a1` (radians, either way), flattened as the DXF importer does (sagitta
/// 0.02 mm), both ends included.
fn arc(c: P, r: f64, a0: f64, a1: f64) -> Vec<P> {
    let step = (2.0 * (1.0 - 0.02 / r).acos()).clamp(0.02, 0.5);
    let n = ((a1 - a0).abs() / step).ceil().max(1.0) as usize;
    (0..=n)
        .map(|k| {
            let a = a0 + (a1 - a0) * k as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// A plate `w` × `h` with a slot `slot_w` wide and `depth` deep down from the top edge at `x` (slotfit's `slotted`).
fn slotted(w: f64, h: f64, x: f64, slot_w: f64, depth: f64) -> Vec<P> {
    vec![
        [0.0, 0.0],
        [w, 0.0],
        [w, h],
        [x + slot_w / 2.0, h],
        [x + slot_w / 2.0, h - depth],
        [x - slot_w / 2.0, h - depth],
        [x - slot_w / 2.0, h],
        [0.0, h],
    ]
}

/// A stadium `len` long between its centres and `w` wide, lying along X from `a`.
fn stadium(a: P, len: f64, w: f64) -> Vec<P> {
    let r = w / 2.0;
    let mut v = vec![[a[0], a[1] - r]];
    v.extend(arc([a[0] + len, a[1]], r, -PI / 2.0, PI / 2.0));
    v.extend(arc([a[0], a[1]], r, PI / 2.0, 1.5 * PI));
    v.pop(); // the last point is the first
    v
}

fn one_part(loops: &[LoopData]) -> Part {
    let parts = segments(loops, &Settings::default());
    assert_eq!(parts.len(), 1);
    parts[0].clone()
}

fn kinds(c: &Contour) -> Vec<SegmentKind> {
    c.segs.iter().map(|s| s.kind).collect()
}

#[test]
fn a_rectangle_drawn_clockwise_from_any_corner_is_four_lines_from_its_lower_left_corner() {
    let mut pts = rect(10.0, 20.0, 50.0, 40.0);
    pts.reverse();
    pts.rotate_left(1);
    // extra points on a side and integer noise do not split a straight run
    pts.push([30.0, 40.0005]);
    let mut l = poly(&pts);
    l.id = ObjectId::from_wire(7);
    let p = one_part(&[l]);
    let c = p.outline();
    assert_eq!(kinds(c), vec![SegmentKind::Line; 4]);
    assert_eq!(c.pts[0], [10_000, 20_000]);
    assert_eq!(c.segs[0].a, [10.0, 20.0]);
    assert_eq!(
        c.segs[0].b,
        [50.0, 20.0],
        "counter-clockwise: along the bottom first"
    );
    assert_eq!(
        c.segs.iter().map(|s| s.id.first).collect::<Vec<_>>(),
        vec![0, 1, 2, 4]
    );
    assert!(c.segs.iter().all(|s| s.id.shape == ObjectId::from_wire(7)));
}

#[test]
fn flattened_arcs_become_rigid_runs_with_their_sweep() {
    let p = one_part(&[poly(&stadium([30.0, 11.5], 20.0, 3.0))]);
    let c = p.outline();
    assert_eq!(
        kinds(c),
        vec![
            SegmentKind::Line,
            SegmentKind::Rigid,
            SegmentKind::Line,
            SegmentKind::Rigid
        ]
    );
    for s in c.segs.iter().filter(|s| !s.is_line()) {
        assert!((s.sweep_rad - PI).abs() < 0.01, "{}", s.sweep_rad);
        assert!((s.length_mm - 1.5 * PI).abs() < 0.03, "{}", s.length_mm); // along the chords
                                                                           // the tangents at its ends run on with the lines
        assert!(
            s.start_dir[0] > 0.9999 || s.start_dir[0] < -0.9999,
            "{:?}",
            s.start_dir
        );
    }
    // a circle is one rigid run all the way round
    let p = one_part(&[crate::shapes::new_circle([5.0, 5.0], 4.0, None)]);
    assert_eq!(kinds(p.outline()), vec![SegmentKind::Rigid]);
    assert!((p.outline().segs[0].sweep_rad - 2.0 * PI).abs() < 1e-6);
    // a rounded rectangle: four lines and four corners
    let p = one_part(&[crate::shapes::new_rect([0.0, 0.0], [40.0, 20.0], 3.0, None)]);
    assert_eq!(p.outline().segs.iter().filter(|s| s.is_line()).count(), 4);
    assert_eq!(p.outline().segs.iter().filter(|s| !s.is_line()).count(), 4);
    // a polygon of a few sharp corners is lines only
    let hex: Vec<P> = (0..6)
        .map(|k| {
            let a = k as f64 * PI / 3.0;
            [10.0 * a.cos(), 10.0 * a.sin()]
        })
        .collect();
    assert_eq!(
        kinds(one_part(&[poly(&hex)]).outline()),
        vec![SegmentKind::Line; 6]
    );
}

#[test]
fn shapes_inside_a_shape_are_its_holes_and_a_part_in_a_hole_is_a_part_again() {
    let loops = [
        poly(&rect(0.0, 0.0, 100.0, 100.0)),
        poly(&rect(10.0, 10.0, 90.0, 90.0)),  // a big hole
        poly(&rect(20.0, 20.0, 40.0, 40.0)),  // a part standing in the hole
        poly(&rect(25.0, 25.0, 28.0, 35.0)),  // a mortise of that part
        poly(&rect(200.0, 0.0, 250.0, 30.0)), // a part on its own
        LoopData {
            c: 0,
            ..poly(&rect(300.0, 0.0, 310.0, 10.0))
        }, // an open path: left out
    ];
    let parts = segments(&loops, &Settings::default());
    let shape = |p: &Part| p.contours.iter().map(|c| c.source).collect::<Vec<_>>();
    // reading order: top to bottom by the centre's 10 mm row, then left to right
    assert_eq!(
        parts.iter().map(shape).collect::<Vec<_>>(),
        vec![vec![0, 1], vec![2, 3], vec![4]]
    );
    assert!(parts[0].contours[1].hole && parts[1].contours[1].hole && !parts[1].contours[0].hole);
}

#[test]
fn notches_slots_protrusions_and_closed_shapes_give_measures_as_slotfit() {
    let s = Settings::default();
    let m = |loops: &[LoopData]| {
        let mut v: Vec<(MeasureKind, i64)> = measures(&segments(loops, &s), &s)
            .iter()
            .map(|m| (m.kind, (m.value_mm * 1000.0).round() as i64))
            .collect();
        v.sort();
        v
    };
    // a slot deeper than wide: its width is a gap
    assert_eq!(
        m(&[poly(&slotted(100.0, 40.0, 50.0, 3.0, 20.0))]),
        vec![(MeasureKind::Gap, 3000)]
    );
    // a notch wider than deep: its depth is a step
    assert_eq!(
        m(&[poly(&slotted(100.0, 40.0, 50.0, 20.0, 3.0))]),
        vec![(MeasureKind::Step, 3000)]
    );
    // a square notch: both
    assert_eq!(
        m(&[poly(&slotted(100.0, 40.0, 50.0, 4.0, 4.0))]),
        vec![(MeasureKind::Gap, 4000), (MeasureKind::Step, 4000)]
    );
    // a tab standing on an edge: its depth is a step, its width is not a measure
    let tab = vec![
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 40.0],
        [60.0, 40.0],
        [60.0, 43.0],
        [40.0, 43.0],
        [40.0, 40.0],
        [0.0, 40.0],
    ];
    assert_eq!(m(&[poly(&tab)]), vec![(MeasureKind::Step, 3000)]);
    // measures outside 0.8–30 mm are not a thickness
    assert_eq!(m(&[poly(&slotted(100.0, 80.0, 50.0, 0.5, 20.0))]), vec![]);
    assert_eq!(m(&[poly(&slotted(100.0, 80.0, 50.0, 40.0, 50.0))]), vec![]);
    // as slotfit's own test: a stadium mortise, a round-bottom slot and three rectangular mortises, each 3 mm
    let mut round_slot = vec![[0.0, 100.0], [100.0, 100.0], [100.0, 160.0], [51.5, 160.0]];
    round_slot.extend(arc([50.0, 140.0], 1.5, 0.0, -PI));
    round_slot.extend([[48.5, 160.0], [0.0, 160.0]]);
    let mut loops = vec![
        poly(&rect(0.0, 0.0, 100.0, 60.0)),
        poly(&stadium([30.0, 11.5], 20.0, 3.0)),
        poly(&round_slot),
    ];
    loops.extend((0..3).map(|k| {
        poly(&rect(
            10.0,
            30.0 + 5.0 * k as f64,
            25.0,
            33.0 + 5.0 * k as f64,
        ))
    }));
    assert_eq!(m(&loops), vec![(MeasureKind::Gap, 3000); 5]);
}

#[test]
fn a_mortise_in_a_part_is_found_whichever_way_and_wherever_it_was_drawn() {
    let s = Settings::default();
    for start in 0..4 {
        for flip in [false, true] {
            let mut hole = rect(20.0, 10.0, 50.0, 13.0);
            hole.rotate_left(start);
            if flip {
                hole.reverse();
            }
            let parts = segments(&[poly(&hole), poly(&rect(0.0, 0.0, 100.0, 60.0))], &s);
            let ms = measures(&parts, &s);
            assert_eq!(ms.len(), 1);
            assert_eq!(
                (ms[0].kind, ms[0].contour, ms[0].segment),
                (MeasureKind::Gap, 1, 0)
            );
            assert!((ms[0].value_mm - 3.0).abs() < 1e-9);
            assert_eq!(parts[0].contours[1].pts[0], [20_000, 10_000]);
        }
    }
}

fn values(gaps: &[f64], steps: &[f64]) -> Vec<Measure> {
    let m = |value_mm: f64, kind: MeasureKind| Measure {
        value_mm,
        kind,
        part: 0,
        contour: 0,
        segment: 0,
        id: SegmentId {
            shape: ObjectId::NONE,
            first: 0,
        },
    };
    gaps.iter()
        .map(|&v| m(v, MeasureKind::Gap))
        .chain(steps.iter().map(|&v| m(v, MeasureKind::Step)))
        .collect()
}

#[test]
fn clusters_follow_the_bandwidth_and_a_close_gap_and_step_cluster_pair_into_a_built_in_fit() {
    let s = Settings::default();
    // slots 0.15 mm narrower than the fingers are deep: one group, a built-in fit (slotfit's narrower mortises)
    let t = thickness(&values(&[2.85; 8], &[3.0; 12]), &s, None);
    assert_eq!(t.clusters.len(), 1);
    assert_eq!((t.groups[0].design, t.groups[0].design_gap), (3.0, 2.85));
    assert!((t.clusters[0].score - 20.0 * 1.5 * 1.1).abs() < 1e-9);
    // values within the bandwidth of each other chain into one cluster with their median
    let c = thickness::cluster(&values(&[], &[2.9, 2.98, 3.06, 3.13, 3.5]), &s);
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].steps.len(), 4);
    assert!((c[0].design - 3.02).abs() < 1e-12);
}

#[test]
fn the_best_cluster_is_the_first_group_others_above_the_ratio_are_groups_and_the_rest_alternatives()
{
    let s = Settings::default();
    // 20 steps of 3 mm (score 20 × 1.1 = 22), 10 gaps of 6 mm (11 ≥ 0.3 × 22), 3 steps of 7.3 mm (3 < 6.6, no stock
    // near), 2 of 12 mm (too few to count)
    let ms = values(
        &[6.0; 10],
        &[[3.0; 20].as_slice(), &[7.3; 3], &[12.0; 2]].concat(),
    );
    let t = thickness(&ms, &s, None);
    assert_eq!(
        t.groups.iter().map(|g| g.design).collect::<Vec<_>>(),
        vec![3.0, 6.0]
    );
    assert_eq!(
        t.clusters.iter().map(|c| c.design).collect::<Vec<_>>(),
        vec![3.0, 6.0, 7.3]
    );
    assert_eq!(t.alternatives, vec![2]);
    assert_eq!(t.clusters[0].near_stock, vec![3.0]);
    // on a tie the thinner wins
    let t = thickness(
        &values(&[], &[[4.0; 5].as_slice(), &[8.0; 5]].concat()),
        &s,
        None,
    );
    assert_eq!(t.groups[0].design, 4.0);
    // a typed design thickness is the only group
    let t = thickness(&ms, &s, Some(4.0));
    assert_eq!(
        t.groups,
        vec![ThicknessGroup {
            design: 4.0,
            design_gap: 4.0,
            cluster: None
        }]
    );
    assert!(t.alternatives.is_empty() && !t.clusters.is_empty());
    // nothing found: no group
    assert!(thickness(&[], &s, None).groups.is_empty());
}

/// Every point turned a quarter turn `k` times about the origin, then moved by `d` (µm, exact).
fn turned(l: &LoopData, k: u8, d: [i64; 2]) -> LoopData {
    let mut out = l.clone();
    for c in out.pts.moving().chunks_exact_mut(2) {
        let mut p = [c[0], c[1]];
        for _ in 0..k {
            p = [-p[1], p[0]];
        }
        c[0] = p[0] + d[0];
        c[1] = p[1] + d[1];
    }
    out
}

/// The keys of a part's segments by their end points, so the same segment can be found on a moved or turned copy.
fn keys_by_ends(p: &Part) -> Vec<([[i64; 2]; 2], u64)> {
    p.contours
        .iter()
        .flat_map(|c| {
            c.segs
                .iter()
                .map(move |s| (c.ends(s), parts::segment_key(p, c, s)))
        })
        .collect()
}

#[test]
fn keys_survive_a_move_a_quarter_turn_and_a_copy() {
    // an asymmetric plate: a slot near one end, a tab, a mortise and a round hole
    let mut outline = slotted(80.0, 40.0, 20.0, 3.0, 15.0);
    outline.splice(1..1, [[30.0, 0.0], [30.0, -3.0], [50.0, -3.0], [50.0, 0.0]]);
    let loops = [
        poly(&outline),
        poly(&rect(55.0, 20.0, 70.0, 23.0)),
        crate::shapes::new_circle([65.0, 32.0], 2.0, None),
    ];
    let base = segments(&loops, &Settings::default());
    assert_eq!(base.len(), 1);
    let ks = keys_by_ends(&base[0]);
    let all: std::collections::BTreeSet<u64> = ks.iter().map(|k| k.1).collect();
    assert_eq!(
        all.len(),
        ks.len(),
        "every segment of an asymmetric part has its own key"
    );
    for (k, d) in [
        (0u8, [123_456, -7_890]),
        (1, [0, 0]),
        (1, [500_000, 3]),
        (2, [-1, 2]),
        (3, [40_000, 40_000]),
    ] {
        let moved: Vec<LoopData> = loops.iter().map(|l| turned(l, k, d)).collect();
        // the copy stands beside the moved part
        let copy: Vec<LoopData> = moved.iter().map(|l| turned(l, 0, [300_000, 0])).collect();
        let parts = segments(&[moved, copy].concat(), &Settings::default());
        assert_eq!(parts.len(), 2);
        for (dk, p) in [(0, &parts[0]), (300_000, &parts[1])] {
            assert_eq!(parts::part_key(p), parts::part_key(&base[0]));
            let theirs = keys_by_ends(p);
            for (ends, key) in &ks {
                let map = |q: [i64; 2]| {
                    let l = turned(
                        &LoopData {
                            pts: crate::model::Points::new(vec![q[0], q[1]]),
                            ..LoopData::default()
                        },
                        k,
                        d,
                    );
                    [l.pts[0] + dk, l.pts[1]]
                };
                let want = [map(ends[0]), map(ends[1])];
                // a round hole has no ends of its own (it starts at its canonical start): find it as the ring
                let ring = |e: &[[i64; 2]; 2]| e[0] == e[1];
                let found = theirs
                    .iter()
                    .find(|(e, _)| if ring(ends) { ring(e) } else { *e == want })
                    .map(|t| t.1);
                assert_eq!(found, Some(*key), "turn {k} move {d:?}: segment {ends:?}");
            }
        }
    }
}

#[test]
fn segments_a_symmetry_swaps_share_a_key() {
    // a square plate with the same notch in the middle of every side looks the same turned
    let notch = |x: f64| {
        [
            [x - 1.5, 0.0],
            [x - 1.5, 3.0],
            [x + 1.5, 3.0],
            [x + 1.5, 0.0],
        ]
    };
    let side: Vec<P> = [[[0.0, 0.0]].as_slice(), &notch(20.0)].concat();
    let mut pts: Vec<P> = vec![];
    for k in 0..4 {
        for p in &side {
            let mut q = [p[0] - 20.0, p[1] - 20.0];
            for _ in 0..k {
                q = [-q[1], q[0]];
            }
            pts.push([q[0] + 20.0, q[1] + 20.0]);
        }
    }
    let p = one_part(&[poly(&pts)]);
    assert_eq!(p.turns, vec![0, 1, 2, 3]);
    let keys: std::collections::BTreeSet<u64> = keys_by_ends(&p).iter().map(|k| k.1).collect();
    // per side: the side's two pieces, the notch's two walls and its bottom, one key each after the symmetry
    assert_eq!(keys.len(), 5);
}

#[test]
fn two_arcs_that_meet_do_not_share_a_chord() {
    // a long edge, then seven 1 mm chords turning 10°, 10°, 10°, then 20°, 20°, 20° (two arcs of different radius), then
    // back round with long edges
    let mut pts: Vec<P> = vec![[0.0, 0.0], [20.0, 0.0]];
    let mut heading = 10.0_f64;
    let turns = [10.0, 10.0, 10.0, 20.0, 20.0, 20.0, 0.0];
    for t in turns {
        let [x, y] = pts[pts.len() - 1];
        let a = heading.to_radians();
        pts.push([x + a.cos(), y + a.sin()]);
        heading += t;
    }
    let [x, y] = pts[pts.len() - 1];
    pts.extend([[x, y + 10.0], [0.0, y + 10.0]]);
    let p = one_part(&[poly(&pts)]);
    let c = p.outline();
    let rigid: Vec<usize> = c
        .segs
        .iter()
        .filter(|s| !s.is_line())
        .map(|s| s.edges)
        .collect();
    assert_eq!(rigid, vec![4, 3], "{:?}", kinds(c));
    assert_eq!(c.segs.iter().map(|s| s.edges).sum::<usize>(), c.pts.len());
    // each run starts where the one before it ends
    let n = c.pts.len();
    for w in c.segs.windows(2) {
        assert_eq!((w[0].first + w[0].edges) % n, w[1].first);
    }
}

#[test]
fn keys_from_the_kept_frames_equal_keys_read_from_the_outline() {
    // slotfit's samples as the import and Clean up leave them, and turned a quarter (other frames)
    for name in ["box-3mm.svg", "egg-crate-3mm.dxf"] {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/fit_joints")
            .join(name);
        let data = std::fs::read(path).unwrap();
        let loops = if name.ends_with(".svg") {
            crate::svg::import(&data).unwrap().loops
        } else {
            crate::dxf::import(&data).unwrap().loops
        };
        let o = crate::cleanup::Options {
            join: true,
            duplicates: true,
            tiny: true,
            tol: 0.05,
        };
        let loops = crate::cleanup::clean(&loops, None, o).0;
        let quarter: Vec<LoopData> = loops.iter().map(|l| turned(l, 1, [7, -3])).collect();
        for loops in [loops, quarter] {
            let d = detect(&loops, &Settings::default());
            let mut n = 0;
            for part in &d.analysis.parts {
                for c in &part.contours {
                    for s in &c.segs {
                        let ends = c.ends(s);
                        assert_eq!(
                            parts::key(part, "edge", &ends),
                            parts::key_from_outline(part, "edge", &ends)
                        );
                        n += 1;
                    }
                }
                let all: Vec<[i64; 2]> = part.contours.iter().flat_map(|c| c.pts.clone()).collect();
                assert_eq!(
                    parts::part_key(part),
                    parts::key_from_outline(part, "part", &all)
                );
            }
            for f in &d.features {
                let part = &d.analysis.parts[f.part];
                let c = &part.contours[f.contour];
                let pts: Vec<[i64; 2]> = f
                    .roles
                    .all()
                    .iter()
                    .flat_map(|id| c.ends(c.segs.iter().find(|s| s.id == *id).unwrap()))
                    .collect();
                assert_eq!(
                    f.key,
                    parts::key_from_outline(part, f.kind.as_str(), &pts),
                    "{name}"
                );
                n += 1;
            }
            assert!(n > 100, "{name}: {n}");
        }
    }
}
