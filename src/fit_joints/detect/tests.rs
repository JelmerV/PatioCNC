//! J2: each detector on small hand-made shapes, claims, statuses with their reasons, confidence and mates (slotfit's
//! `test_detect.py` and `test_joints.py` cases where they apply).
use super::super::{detect as detect_loops, Detection, Mate, MateKind, Settings};
use super::*;
use crate::model::{LoopData, Points};
use std::f64::consts::PI;

/// A closed shape through the points (mm).
fn poly(pts: &[P]) -> LoopData {
    LoopData {
        c: 1,
        pts: Points::new(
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

/// Points of an arc about `c` from angle `a0` to `a1` (radians, either way), flattened as the DXF importer does, both ends
/// included.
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

/// A plate `w` × `h` at `o` whose top edge is made of `pieces` (width, raised) read left to right: raised pieces at the
/// top, the others `depth` lower.
fn edge_plate(o: P, w: f64, h: f64, pieces: &[(f64, bool)], depth: f64) -> Vec<P> {
    let mut v = vec![o, [o[0] + w, o[1]]];
    let mut x = o[0] + w;
    for &(pw, raised) in pieces.iter().rev() {
        let y = o[1] + if raised { h } else { h - depth };
        v.push([x, y]);
        v.push([x - pw, y]);
        x -= pw;
    }
    v
}

/// A plate `w` × `h` at `o` with a slot `slot_w` wide and `depth` deep down from the top edge at `x`; `bottom` gives the
/// points between the walls' lower ends (right to left), none for a square bottom.
fn slotted(o: P, w: f64, h: f64, x: f64, slot_w: f64, depth: f64, bottom: Vec<P>) -> Vec<P> {
    let (r, l, top, low) = (
        x + slot_w / 2.0,
        x - slot_w / 2.0,
        o[1] + h,
        o[1] + h - depth,
    );
    let mut v = vec![o, [o[0] + w, o[1]], [o[0] + w, top], [r, top], [r, low]];
    v.extend(bottom);
    v.extend([[l, low], [l, top], [o[0], top]]);
    v.dedup();
    v
}

fn det(shapes: &[Vec<P>]) -> Detection {
    let loops: Vec<LoopData> = shapes.iter().map(|s| poly(s)).collect();
    let s = Settings {
        design_mm: Some(3.0),
        ..Settings::default()
    };
    detect_loops(&loops, &s)
}

fn kinds(d: &Detection) -> Vec<FeatureKind> {
    d.features.iter().map(|f| f.kind).collect()
}

#[test]
fn a_slot_is_found_with_its_walls_bottom_and_mouth() {
    let d = det(&[slotted([0.0, 0.0], 100.0, 40.0, 50.0, 3.0, 20.0, vec![])]);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot]);
    let f = &d.features[0];
    let c = d.analysis.parts[0].outline();
    let at = |ids: &[SegmentId]| {
        ids.iter()
            .map(|id| c.segs.iter().position(|s| s.id == *id))
            .collect::<Vec<_>>()
    };
    // outline segments from the lower-left corner: bottom, right side, top right, right wall, bottom, left wall, ...
    assert_eq!(at(&f.roles.walls), vec![Some(3), Some(5)]);
    assert_eq!(at(&f.roles.bottom), vec![Some(4)]);
    assert_eq!(at(&f.roles.mouth), vec![Some(2), Some(6)]);
    assert!((f.measure_mm - 3.0).abs() < 1e-9 && (f.length_mm - 20.0).abs() < 1e-9);
    assert_eq!(f.axis.direction, [0.0, -1.0], "into the slot");
    assert_eq!(f.status, Status::Ok);
    assert!(f.confidence > 0.9, "{}", f.confidence);
    assert!(f.mates.is_empty() && !f.enabled, "nothing crosses it: off");
}

#[test]
fn a_slot_in_a_tiny_part_is_off() {
    let mut shapes: Vec<Vec<P>> = [20.0, 40.0, 60.0, 80.0]
        .iter()
        .enumerate()
        .map(|(k, &x)| slotted([0.0, 100.0 * k as f64], 100.0, 40.0, x, 3.0, 20.0, vec![]))
        .collect();
    shapes.push(slotted([300.0, 0.0], 7.0, 20.0, 303.5, 3.0, 10.0, vec![]));
    let d = det(&shapes);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot; 5]);
    let tiny = d
        .features
        .iter()
        .find(|f| d.analysis.parts[f.part].bbox()[0] >= 300_000)
        .unwrap();
    assert!(
        !tiny.enabled && tiny.confidence < 0.5,
        "{}",
        tiny.confidence
    );
    // the others are sure, but nothing crosses them
    assert_eq!(d.features.iter().filter(|f| f.confidence >= 0.5).count(), 4);
}

#[test]
fn a_mated_slot_in_a_tiny_part_is_off_too() {
    // two strips 8 mm high that cross: open slots at the design width, square and mated, so every bonus, and the
    // penalty for a slot in a part less than three sheets across. 1.25 × 0.4 would be 0.5, the threshold.
    let d = det(&[
        slotted([0.0, 0.0], 30.0, 8.0, 15.0, 3.0, 4.0, vec![]),
        slotted([0.0, 100.0], 40.0, 8.0, 10.0, 3.0, 4.0, vec![]),
    ]);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot; 2]);
    assert_eq!(d.mates.len(), 1);
    for f in &d.features {
        assert!((f.confidence - 0.4).abs() < 1e-12, "{}", f.confidence);
        assert!(!f.enabled);
    }
}

#[test]
fn no_match_tolerance_gives_a_confidence_all_the_same() {
    let loops = [poly(&slotted(
        [0.0, 0.0],
        100.0,
        40.0,
        50.0,
        3.0,
        20.0,
        vec![],
    ))];
    let s = Settings {
        design_mm: Some(3.0),
        match_tolerance_mm: 0.0,
        match_tolerance_ratio: 0.0,
        ..Settings::default()
    };
    let d = detect_loops(&loops, &s);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot]);
    assert!((d.features[0].confidence - 1.0).abs() < 1e-12);
    // a slot that is not exactly the design width belongs to no group then
    let loops = [poly(&slotted(
        [0.0, 0.0],
        100.0,
        40.0,
        50.0,
        3.01,
        20.0,
        vec![],
    ))];
    assert!(detect_loops(&loops, &s).features.is_empty());
}

#[test]
fn crossing_slots_are_mates() {
    let d = det(&[
        slotted([0.0, 0.0], 100.0, 40.0, 50.0, 3.0, 20.0, vec![]),
        slotted([0.0, 100.0], 80.0, 40.0, 30.0, 3.0, 20.0, vec![]),
    ]);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot; 2]);
    assert_eq!(d.features[0].mates, vec![1]);
    assert_eq!(d.features[1].mates, vec![0]);
    assert_eq!(
        d.mates,
        vec![Mate {
            kind: MateKind::CrossLap,
            sides: [vec![0], vec![1]]
        }]
    );
    assert!(d.features.iter().all(|f| f.confidence > 0.9));
    // a slot too deep for the other part to cross it: no mate
    let d = det(&[
        slotted([0.0, 0.0], 100.0, 40.0, 50.0, 3.0, 25.0, vec![]),
        slotted([0.0, 100.0], 80.0, 40.0, 30.0, 3.0, 20.0, vec![]),
    ]);
    assert!(d.mates.is_empty() && d.features.iter().all(|f| f.mates.is_empty()));
}

#[test]
fn a_round_slot_bottom_moves_with_its_walls_and_another_curve_is_not_adjustable() {
    let (h, low) = (40.0, 20.0);
    let round = arc([50.0, low], 1.5, 0.0, -PI);
    let shallow = arc(
        [50.0, low + 1.5],
        1.5 * 2f64.sqrt(),
        -PI / 4.0,
        -3.0 * PI / 4.0,
    );
    let d = det(&[slotted([0.0, 0.0], 100.0, h, 50.0, 3.0, h - low, round)]);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot]);
    let f = &d.features[0];
    assert_eq!(f.status, Status::Ok);
    assert_eq!(f.roles.bottom.len(), 1);
    assert_eq!(
        f.roles.rigid, f.roles.bottom,
        "the round bottom moves with its walls"
    );
    assert!((f.measure_mm - 3.0).abs() < 0.01);

    let d = det(&[slotted([0.0, 0.0], 100.0, h, 50.0, 3.0, h - low, shallow)]);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot]);
    let f = &d.features[0];
    assert_eq!(f.status, Status::NotAdjustable(Reason::CurvedSlotBottom));
    assert!(Reason::CurvedSlotBottom.text().contains("half circle"));
    assert!(f.confidence >= 0.5, "found and sure, but not adjusted");
}

#[test]
fn mortises_rectangles_stadiums_and_their_statuses() {
    let plate = rect(0.0, 0.0, 100.0, 60.0);
    let mut stadium = vec![[30.0, 30.0]];
    stadium.extend(arc([50.0, 31.5], 1.5, -PI / 2.0, PI / 2.0));
    stadium.extend(arc([30.0, 31.5], 1.5, PI / 2.0, 1.5 * PI));
    stadium.pop();
    let r = 1.5 * 2f64.sqrt();
    let mut bulged = arc([48.5, 46.5], r, -PI / 4.0, PI / 4.0);
    bulged.extend(arc([31.5, 46.5], r, 0.75 * PI, 1.25 * PI));
    let d = det(&[
        plate,
        rect(10.0, 10.0, 30.0, 13.0),
        stadium,
        rect(70.0, 10.0, 73.05, 13.0),
        bulged,
    ]);
    assert_eq!(kinds(&d), vec![FeatureKind::Mortise; 4]);
    let by_contour = |k: usize| d.features.iter().find(|f| f.contour == k).unwrap();
    let holes = &d.analysis.parts[0].contours;
    let at = |b: [i64; 4]| {
        (1..holes.len())
            .find(|&k| holes[k].bbox()[0] == b[0])
            .unwrap()
    };
    let rectangle = by_contour(at([10_000, 0, 0, 0]));
    assert_eq!(rectangle.status, Status::Ok);
    assert_eq!(rectangle.roles.walls.len(), 2);
    assert_eq!(rectangle.roles.connectors.len(), 2);
    assert!((rectangle.measure_mm - 3.0).abs() < 1e-9 && (rectangle.length_mm - 20.0).abs() < 1e-9);
    let stadium = by_contour(at([28_500, 0, 0, 0]));
    assert_eq!(stadium.status, Status::Ok);
    assert_eq!(
        stadium.roles.rigid.len(),
        2,
        "round ends move with the walls"
    );
    assert!((stadium.measure_mm - 3.0).abs() < 0.01);
    let square = by_contour(at([70_000, 0, 0, 0]));
    assert_eq!(square.status, Status::Ambiguous(Reason::SquareMortise));
    let bulged = d
        .features
        .iter()
        .find(|f| f.roles.rigid.len() == 2 && f.status != Status::Ok)
        .unwrap();
    assert_eq!(
        bulged.status,
        Status::NotAdjustable(Reason::CurvedMortiseEnds)
    );
}

#[test]
fn a_long_hole_with_rounded_corners_is_no_slot_and_no_measure() {
    // 3 × 20 mm with corners of 0.5 mm: closed, so no slot (it was one, with "the slot opens onto a curve"), and not
    // one of the closed shapes read as mortises
    let plate = poly(&rect(0.0, 0.0, 100.0, 60.0));
    let hole = crate::shapes::new_rect([30.0, 10.0], [50.0, 13.0], 0.5, None);
    let s = Settings {
        design_mm: Some(3.0),
        ..Settings::default()
    };
    let d = detect_loops(&[plate.clone(), hole], &s);
    assert_eq!(d.analysis.parts.len(), 1);
    assert_eq!(d.analysis.parts[0].contours[1].segs.len(), 8);
    assert!(d.features.is_empty(), "{:?}", kinds(&d));
    assert!(d.analysis.measures.is_empty(), "{:?}", d.analysis.measures);
    // a slot cut from the side of a window is open: still a slot
    let window = vec![
        [20.0, 20.0],
        [80.0, 20.0],
        [80.0, 40.0],
        [51.5, 40.0],
        [51.5, 50.0],
        [48.5, 50.0],
        [48.5, 40.0],
        [20.0, 40.0],
    ];
    let d = detect_loops(&[plate, poly(&window)], &s);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot]);
    assert!(d
        .analysis
        .measures
        .iter()
        .any(|m| (m.value_mm - 3.0).abs() < 1e-9));
}

#[test]
fn notches_and_a_notch_as_wide_as_the_sheet() {
    let d = det(&[edge_plate(
        [0.0, 0.0],
        100.0,
        40.0,
        &[(40.0, true), (10.0, false), (50.0, true)],
        3.0,
    )]);
    assert_eq!(kinds(&d), vec![FeatureKind::Notch]);
    let f = &d.features[0];
    assert_eq!(
        (
            f.roles.outer.len(),
            f.roles.inner.len(),
            f.roles.connectors.len()
        ),
        (2, 1, 2)
    );
    assert!((f.measure_mm - 3.0).abs() < 1e-9 && (f.length_mm - 10.0).abs() < 1e-9);
    assert_eq!(f.status, Status::Ok);
    assert!(
        f.confidence >= 0.5 && !f.enabled,
        "no tab stands in it: off"
    );
    assert_eq!(f.axis.direction, [0.0, 1.0], "out of the edge");

    let d = det(&[edge_plate(
        [0.0, 0.0],
        100.0,
        40.0,
        &[(40.0, true), (3.0, false), (57.0, true)],
        3.0,
    )]);
    assert_eq!(kinds(&d), vec![FeatureKind::Notch]);
    assert_eq!(
        d.features[0].status,
        Status::Ambiguous(Reason::NotchAsWideAsSheet)
    );
}

#[test]
fn a_tab_edge_and_its_row_of_mortises_are_mates() {
    let tabs = [
        (20.0, false),
        (20.0, true),
        (20.0, false),
        (20.0, true),
        (20.0, false),
    ];
    let mut plate = rect(0.0, 100.0, 120.0, 160.0);
    let row = [
        rect(30.0, 120.0, 50.0, 123.0),
        rect(70.0, 120.0, 90.0, 123.0),
    ];
    let one = edge_plate([0.0, 0.0], 100.0, 40.0, &tabs, 3.0);
    plate.dedup();
    let d = det(&[one, plate, row[0].clone(), row[1].clone()]);
    let mut got = kinds(&d);
    got.sort();
    assert_eq!(
        got,
        vec![FeatureKind::Tab, FeatureKind::Mortise, FeatureKind::Mortise]
    );
    let t = d
        .features
        .iter()
        .position(|f| f.kind == FeatureKind::Tab)
        .unwrap();
    let ms: Vec<usize> = (0..3).filter(|&i| i != t).collect();
    let tab = &d.features[t];
    assert_eq!(
        (tab.count, tab.roles.outer.len(), tab.roles.inner.len()),
        (2, 2, 3)
    );
    assert!((tab.length_mm - 20.0).abs() < 1e-9, "the tab width");
    assert_eq!(tab.mates, ms);
    for &m in &ms {
        assert_eq!(d.features[m].mates, vec![t]);
    }
    assert_eq!(d.mates.len(), 1);
    assert_eq!(d.mates[0].kind, MateKind::TabRow);
    // without the mortises the same run is a finger edge (it has three steps and two pieces on each line)
    let d = det(&[edge_plate([0.0, 0.0], 100.0, 40.0, &tabs, 3.0)]);
    assert_eq!(kinds(&d), vec![FeatureKind::FingerEdge]);
    // one tab with shoulders is a tab without any mortise
    let d = det(&[edge_plate(
        [0.0, 0.0],
        100.0,
        40.0,
        &[(40.0, false), (20.0, true), (40.0, false)],
        3.0,
    )]);
    assert_eq!(kinds(&d), vec![FeatureKind::Tab]);
}

#[test]
fn complementary_finger_edges_are_mates() {
    let a = [
        (12.0, true),
        (12.0, false),
        (12.0, true),
        (12.0, false),
        (12.0, true),
    ];
    let b = a.map(|(w, raised)| (w, !raised));
    // parts are read top to bottom: `a` first
    let d = det(&[
        edge_plate([0.0, 0.0], 60.0, 40.0, &b, 3.0),
        edge_plate([0.0, 100.0], 60.0, 40.0, &a, 3.0),
    ]);
    assert_eq!(kinds(&d), vec![FeatureKind::FingerEdge; 2]);
    let (fa, fb) = (&d.features[0], &d.features[1]);
    assert_eq!((fa.count, fb.count), (3, 2));
    assert!((fa.length_mm - 60.0).abs() < 1e-9 && (fa.measure_mm - 3.0).abs() < 1e-9);
    assert_eq!((fa.mates.clone(), fb.mates.clone()), (vec![1], vec![0]));
    assert_eq!(d.mates[0].kind, MateKind::Fingers);
    assert!(fa.enabled && fa.confidence > 0.99);
    // the same pattern on both is no joint
    let d = det(&[
        edge_plate([0.0, 0.0], 60.0, 40.0, &a, 3.0),
        edge_plate([0.0, 100.0], 60.0, 40.0, &a, 3.0),
    ]);
    assert!(d.mates.is_empty());
    // nor are fingers whose steps do not line up
    let c = [
        (10.0, false),
        (14.0, true),
        (12.0, false),
        (12.0, true),
        (12.0, false),
    ];
    let d = det(&[
        edge_plate([0.0, 0.0], 60.0, 40.0, &a, 3.0),
        edge_plate([0.0, 100.0], 60.0, 40.0, &c, 3.0),
    ]);
    assert_eq!(kinds(&d), vec![FeatureKind::FingerEdge; 2]);
    assert!(d.mates.is_empty());
}

#[test]
fn a_tab_and_the_notch_it_stands_in_are_mates() {
    // one tab 20 wide in the middle of an edge 100 long, and a notch 20.1 wide in the middle of an edge 90 long
    let tab = [(40.0, false), (20.0, true), (40.0, false)];
    let notch = [(34.95, true), (20.1, false), (34.95, true)];
    let d = det(&[
        edge_plate([0.0, 100.0], 100.0, 40.0, &tab, 3.0),
        edge_plate([0.0, 0.0], 90.0, 40.0, &notch, 3.0),
    ]);
    assert_eq!(kinds(&d), vec![FeatureKind::Tab, FeatureKind::Notch]);
    assert_eq!(
        d.mates,
        vec![Mate {
            kind: MateKind::TabNotch,
            sides: [vec![0], vec![1]]
        }]
    );
    assert_eq!(d.features[0].mates, vec![1]);
    assert!(d.features.iter().all(|f| f.enabled));
    // a notch elsewhere on its edge, or of another width, takes no tab; nor do two tabs or two notches meet
    for other in [
        [(20.0, true), (20.1, false), (49.9, true)],
        [(30.0, true), (30.0, false), (30.0, true)],
    ] {
        let d = det(&[
            edge_plate([0.0, 100.0], 100.0, 40.0, &tab, 3.0),
            edge_plate([0.0, 0.0], 90.0, 40.0, &other, 3.0),
        ]);
        assert_eq!(kinds(&d), vec![FeatureKind::Tab, FeatureKind::Notch]);
        assert!(d.mates.is_empty());
        assert!(d.features.iter().all(|f| !f.enabled));
    }
    let d = det(&[
        edge_plate([0.0, 100.0], 100.0, 40.0, &tab, 3.0),
        edge_plate([0.0, 0.0], 90.0, 40.0, &tab, 3.0),
    ]);
    assert!(d.mates.is_empty());
}

#[test]
fn a_feature_without_a_mate_starts_off_and_can_be_switched_on() {
    // a plate with a 3 × 20 mm hole and a 3 mm step in its top edge, among parts that give a 3 mm group
    let stepped = edge_plate([0.0, 0.0], 100.0, 60.0, &[(50.0, true), (50.0, false)], 3.0);
    let hole = rect(30.0, 10.0, 50.0, 13.0);
    let d = det(&[stepped.clone(), hole.clone()]);
    let mut got = kinds(&d);
    got.sort();
    assert_eq!(got, vec![FeatureKind::Notch, FeatureKind::Mortise]);
    for f in &d.features {
        assert!(f.mates.is_empty() && f.status == Status::Ok);
        assert!(f.confidence >= 0.5 && !f.enabled, "{:?}", f.kind);
    }
    // the same hole with the tab that goes into it is on
    let tab = edge_plate(
        [0.0, 100.0],
        100.0,
        40.0,
        &[(40.0, false), (20.0, true), (40.0, false)],
        3.0,
    );
    let d = det(&[stepped, hole, tab]);
    let on: Vec<FeatureKind> = d
        .features
        .iter()
        .filter(|f| f.enabled)
        .map(|f| f.kind)
        .collect();
    assert_eq!(on.len(), 2, "{:?}", d.mates);
    assert!(on.contains(&FeatureKind::Tab) && on.contains(&FeatureKind::Mortise));
    assert_eq!(d.mates.len(), 1);
    assert_eq!(d.mates[0].kind, MateKind::TabRow);
    // the person switches the step on by its key
    let mut d = d;
    let step = d
        .features
        .iter()
        .find(|f| f.kind == FeatureKind::Notch)
        .unwrap()
        .key;
    d.switch_on(&[step].into_iter().collect());
    assert_eq!(d.features.iter().filter(|f| f.enabled).count(), 3);
}

#[test]
fn a_segment_claimed_by_a_finger_edge_is_not_used_again_by_a_slot() {
    // the notches are 3 mm wide and 3.1 mm deep: slots too, but the finger edge (detected first) claims their walls
    let fingers = [
        (5.0, true),
        (3.0, false),
        (5.0, true),
        (3.0, false),
        (5.0, true),
    ];
    let d = det(&[edge_plate([0.0, 0.0], 21.0, 40.0, &fingers, 3.1)]);
    assert_eq!(kinds(&d), vec![FeatureKind::FingerEdge]);
    let mut own: Vec<SegmentId> = d.features[0].roles.all();
    own.dedup();
    assert_eq!(own.len(), 9, "five pieces and four steps");
    // the same notches alone (no finger edge: one step on each side) are slots
    let d = det(&[edge_plate(
        [0.0, 0.0],
        30.0,
        40.0,
        &[(13.5, true), (3.0, false), (13.5, true)],
        3.1,
    )]);
    assert_eq!(kinds(&d), vec![FeatureKind::Slot]);
}

#[test]
fn no_thickness_group_means_no_features() {
    let d = detect_loops(&[poly(&rect(0.0, 0.0, 100.0, 50.0))], &Settings::default());
    assert!(d.analysis.thickness.groups.is_empty());
    assert!(d.features.is_empty() && d.mates.is_empty());
}
