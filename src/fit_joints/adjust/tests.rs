//! J3: anchors, round ends, rigid corners, curves beside a moved line, joints that roll back, skips, overrides and what a
//! changed shape keeps, on small hand-made shapes; untouched segments of slotfit's samples.
use super::super::moves::{Move, Place, Request, Table};
use super::super::segments::{order, P};
use super::super::{detect, Detection, FeatureKind, Settings};
use super::*;
use crate::shapes;
use std::f64::consts::PI;

/// A closed shape through the points (mm).
pub(in crate::fit_joints) fn poly(pts: &[P]) -> LoopData {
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

/// Points of an arc about `c` from angle `a0` to `a1` (radians, either way), flattened as the DXF importer does, both ends
/// included.
pub(in crate::fit_joints) fn arc(c: P, r: f64, a0: f64, a1: f64) -> Vec<P> {
    let step = (2.0 * (1.0 - 0.02 / r).acos()).clamp(0.02, 0.5);
    let n = ((a1 - a0).abs() / step).ceil().max(1.0) as usize;
    (0..=n)
        .map(|k| {
            let a = a0 + (a1 - a0) * k as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

pub(in crate::fit_joints) fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// A plate `w` × `h` at `o` with a slot `slot_w` wide and `depth` deep down from the top edge at `x`; `bottom` gives the
/// points between the walls' lower ends (right to left), none for a square bottom.
pub(in crate::fit_joints) fn slotted(
    o: P,
    w: f64,
    h: f64,
    x: f64,
    slot_w: f64,
    depth: f64,
    bottom: Vec<P>,
) -> Vec<P> {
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

/// A plate `w` × `h` at `o` whose top edge is made of `pieces` (width, raised) read left to right: raised pieces at the
/// top, the others `depth` lower.
pub(in crate::fit_joints) fn edge_plate(
    o: P,
    w: f64,
    h: f64,
    pieces: &[(f64, bool)],
    depth: f64,
) -> Vec<P> {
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

const FINGERS: [(f64, bool); 5] = [
    (12.0, true),
    (12.0, false),
    (12.0, true),
    (12.0, false),
    (12.0, true),
];

pub(in crate::fit_joints) fn settings() -> Settings {
    Settings {
        design_mm: Some(3.0),
        ..Settings::default()
    }
}

/// Switches on the features without a mate that detection is sure of: they start off, and these tests fit single shapes.
pub(in crate::fit_joints) fn lone_on(d: &mut Detection) {
    let min = settings().min_confidence;
    let keys = d
        .features
        .iter()
        .filter(|f| f.mates.is_empty() && f.confidence >= min)
        .map(|f| f.key)
        .collect();
    d.switch_on(&keys);
}

pub(in crate::fit_joints) fn det(loops: &[LoopData]) -> Detection {
    let mut d = detect(loops, &settings());
    lone_on(&mut d);
    d
}

/// Detection of fitted shapes, for their new thickness.
pub(in crate::fit_joints) fn redetect(loops: &[LoopData], design: f64) -> Detection {
    let s = Settings {
        design_mm: Some(design),
        ..Settings::default()
    };
    detect(loops, &s)
}

/// The shapes fitted to `target` with `fit` and the anchors.
pub(in crate::fit_joints) fn fitted(
    loops: &[LoopData],
    target: f64,
    fit: Fit,
    w: WidthAnchor,
    d: DepthAnchor,
) -> Fitted {
    let det = det(loops);
    let mut f = Fitting::to(target, det.analysis.thickness.groups.len());
    for g in &mut f.groups {
        g.fit = fit;
        g.width_anchor = w;
        g.depth_anchor = d;
    }
    super::fit(loops, &det, &f, &settings())
}

pub(in crate::fit_joints) fn um(pts: &[P]) -> Vec<i64> {
    poly(pts).pts.to_vec()
}

#[test]
fn a_slot_widens_about_its_centre_or_keeps_its_left_or_right_wall() {
    let drawn = poly(&slotted([0.0, 0.0], 100.0, 40.0, 50.0, 3.0, 20.0, vec![]));
    // looking into the slot from its mouth (down), the left wall is the one at the larger x
    for (anchor, x) in [
        (WidthAnchor::Centre, 50.0),
        (WidthAnchor::Left, 49.5),
        (WidthAnchor::Right, 50.5),
    ] {
        let out = fitted(
            std::slice::from_ref(&drawn),
            4.0,
            Fit::Press,
            anchor,
            DepthAnchor::KeepOutside,
        );
        assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 4.0 }]);
        assert_eq!(out.changed, vec![0]);
        assert_eq!(
            out.loops[0].pts,
            um(&slotted([0.0, 0.0], 100.0, 40.0, x, 4.0, 20.0, vec![])),
            "{anchor:?}"
        );
    }
    // the fit adds its clearance to the width
    let out = fitted(
        std::slice::from_ref(&drawn),
        4.0,
        Fit::Snug,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 4.1 }]);
    assert_eq!(
        out.loops[0].pts,
        um(&slotted([0.0, 0.0], 100.0, 40.0, 50.0, 4.1, 20.0, vec![]))
    );
}

#[test]
fn a_finger_edge_moves_its_inner_line_or_its_outer_line() {
    let drawn = [poly(&edge_plate([0.0, 0.0], 60.0, 40.0, &FINGERS, 3.0))];
    let d = det(&drawn);
    assert_eq!(d.features.len(), 1);
    assert_eq!(d.features[0].kind, FeatureKind::FingerEdge);
    for (anchor, want) in [
        (
            DepthAnchor::KeepOutside,
            edge_plate([0.0, 0.0], 60.0, 40.0, &FINGERS, 4.0),
        ),
        (
            DepthAnchor::KeepInside,
            edge_plate([0.0, 0.0], 60.0, 41.0, &FINGERS, 4.0),
        ),
    ] {
        let out = fitted(&drawn, 4.0, Fit::Snug, WidthAnchor::Centre, anchor);
        assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 4.0 }]);
        assert_eq!(out.loops[0].pts, um(&want), "{anchor:?}");
    }
    // a depth offset leaves the fingers proud
    let det = det(&drawn);
    let mut f = Fitting::to(4.0, 1);
    f.groups[0].depth_offset_mm = 0.5;
    let out = super::fit(&drawn, &det, &f, &settings());
    assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 4.5 }]);
    assert_eq!(
        out.loops[0].pts,
        um(&edge_plate([0.0, 0.0], 60.0, 40.0, &FINGERS, 4.5))
    );
}

/// The points of a fitted shape as its contour keeps them (mm).
pub(in crate::fit_joints) fn contour_mm(l: &LoopData) -> Vec<P> {
    order(l)
        .map(|o| {
            o.pts
                .iter()
                .map(|p| [p[0] as f64 / 1e3, p[1] as f64 / 1e3])
                .collect()
        })
        .unwrap_or_default()
}

pub(in crate::fit_joints) fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[test]
fn a_round_slot_bottom_and_stadium_ends_are_rebuilt_with_half_the_new_width() {
    let round = arc([50.0, 20.0], 1.5, 0.0, -PI);
    let drawn = [poly(&slotted(
        [0.0, 0.0],
        100.0,
        40.0,
        50.0,
        3.0,
        20.0,
        round.clone(),
    ))];
    let out = fitted(
        &drawn,
        4.0,
        Fit::Press,
        WidthAnchor::Left,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 4.0 }]);
    let pts = contour_mm(&out.loops[0]);
    assert_eq!(pts.len(), contour_mm(&drawn[0]).len(), "{pts:?}");
    // the left wall (x = 51.5) stays: the bottom is a half circle of radius 2 about (49.5, 20)
    let bottom: Vec<P> = pts
        .iter()
        .copied()
        .filter(|p| p[1] > 10.0 && p[1] < 20.0 - 1e-3)
        .collect();
    assert_eq!(bottom.len(), round.len() - 2, "{pts:?} {round:?}");
    assert!(bottom
        .iter()
        .all(|p| (dist(*p, [49.5, 20.0]) - 2.0).abs() < 2e-3));
    assert!(pts.contains(&[51.5, 20.0]) && pts.contains(&[47.5, 20.0]));
    assert!(pts.contains(&[51.5, 40.0]) && pts.contains(&[47.5, 40.0]));

    // a stadium mortise in a plate
    let mut stadium = vec![[30.0, 30.0]];
    stadium.extend(arc([50.0, 31.5], 1.5, -PI / 2.0, PI / 2.0));
    stadium.extend(arc([30.0, 31.5], 1.5, PI / 2.0, 1.5 * PI));
    stadium.pop();
    let drawn = [poly(&rect(0.0, 0.0, 100.0, 60.0)), poly(&stadium)];
    let out = fitted(
        &drawn,
        4.0,
        Fit::Snug,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 4.1 }]);
    assert_eq!(out.changed, vec![1], "the plate is untouched");
    assert_eq!(out.loops[0], drawn[0]);
    let pts = contour_mm(&out.loops[1]);
    let r = 4.1 / 2.0;
    for p in &pts {
        let on_end = if p[0] > 50.0 + 1e-3 {
            (dist(*p, [50.0, 31.5]) - r).abs()
        } else if p[0] < 30.0 - 1e-3 {
            (dist(*p, [30.0, 31.5]) - r).abs()
        } else {
            ((p[1] - 31.5).abs() - r).abs()
        };
        assert!(on_end < 2e-3, "{p:?}");
    }
    let again = redetect(&out.loops, 4.1);
    assert!((again.features[0].measure_mm - 4.1).abs() < 2e-3);
    assert_eq!(again.features[0].roles.rigid.len(), 2);
}

#[test]
fn rounded_corners_at_a_slot_bottom_move_with_their_walls() {
    let mut bottom = arc([51.0, 20.5], 0.5, 0.0, -PI / 2.0);
    bottom.extend(arc([49.0, 20.5], 0.5, -PI / 2.0, -PI));
    let drawn = [poly(&slotted(
        [0.0, 0.0],
        100.0,
        40.0,
        50.0,
        3.0,
        19.5,
        bottom.clone(),
    ))];
    let d = det(&drawn);
    assert_eq!(d.features[0].status, super::super::Status::Ok);
    assert_eq!(d.features[0].roles.rigid.len(), 2);
    let out = fitted(
        &drawn,
        4.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 4.0 }]);
    let mut want = bottom.clone();
    for p in &mut want {
        p[0] += if p[0] > 50.0 { 0.5 } else { -0.5 };
    }
    assert_eq!(
        out.loops[0].pts,
        um(&slotted([0.0, 0.0], 100.0, 40.0, 50.0, 4.0, 19.5, want))
    );
}

#[test]
fn a_curve_beside_a_moved_line_is_cut_back_along_its_circle() {
    // a finger edge whose first piece (an inner one) meets the rounded top-left corner of its plate
    let pieces = [
        (12.0, false),
        (12.0, true),
        (12.0, false),
        (12.0, true),
        (12.0, false),
    ];
    let mut v = edge_plate([0.0, 0.0], 60.0, 40.0, &pieces, 3.0);
    v.pop(); // the corner (0, 37)
    v.extend(arc([2.0, 35.0], 2.0, PI / 2.0, PI));
    let drawn = [poly(&v)];
    let d = det(&drawn);
    assert_eq!(d.features.len(), 1);
    assert_eq!(d.features[0].kind, FeatureKind::FingerEdge);
    let out = fitted(
        &drawn,
        3.5,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 3.5 }]);
    let pts = contour_mm(&out.loops[0]);
    // the inner line is at 36.5 now and meets the arc where it crosses that height, on the arc's side
    let x = 2.0 - (4.0f64 - 1.5 * 1.5).sqrt();
    assert!(pts.iter().any(|p| dist(*p, [x, 36.5]) < 2e-3), "{pts:?}");
    let on_arc: Vec<&P> = pts
        .iter()
        .filter(|p| p[0] < 2.0 - 1e-3 && p[1] > 35.0 + 1e-3)
        .collect();
    assert!(on_arc.iter().all(|p| p[1] <= 36.5 + 1e-3));
    assert!(on_arc
        .iter()
        .all(|p| (dist(**p, [2.0, 35.0]) - 2.0).abs() < 2e-3));
    assert!(
        pts.len() < contour_mm(&drawn[0]).len(),
        "points beyond the cut are dropped"
    );
    let again = redetect(&out.loops, 3.5);
    assert_eq!(again.features.len(), 1);
    assert!((again.features[0].measure_mm - 3.5).abs() < 2e-3);
}

/// Two cross-lap pairs: plates 100 × 40 and 80 × 40 with slots 20 deep, plates 120 × 50 and 90 × 50 with slots 25 deep.
/// The first plate's slot stands `edge` mm from its right end.
fn two_joints(edge: f64) -> Vec<LoopData> {
    [
        slotted([0.0, 0.0], 100.0, 40.0, 100.0 - edge, 3.0, 20.0, vec![]),
        slotted([0.0, 100.0], 80.0, 40.0, 30.0, 3.0, 20.0, vec![]),
        slotted([200.0, 0.0], 120.0, 50.0, 260.0, 3.0, 25.0, vec![]),
        slotted([200.0, 100.0], 90.0, 50.0, 245.0, 3.0, 25.0, vec![]),
    ]
    .iter()
    .map(|v| poly(v))
    .collect()
}

#[test]
fn a_slot_that_would_cut_through_the_edge_beside_it_rolls_back_its_whole_joint() {
    let drawn = two_joints(2.0);
    let d = det(&drawn);
    assert_eq!(d.features.len(), 4);
    assert_eq!(d.mates.len(), 2, "{:?}", d.mates);
    // the slot 2 mm from the end: 0.5 mm of edge beside it, and each wall moves 1 mm
    let near = d
        .features
        .iter()
        .position(|f| {
            let b = d.analysis.parts[f.part].bbox();
            b[2] - b[0] == 100_000
        })
        .unwrap_or(0);
    let partner = d.features[near].mates[0];
    let out = fitted(
        &drawn,
        5.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    for (i, o) in out.outcomes.iter().enumerate() {
        if i == near || i == partner {
            assert_eq!(
                *o,
                Outcome::Refused {
                    reason: Refusal::TooShort,
                    by: near
                }
            );
        } else {
            assert_eq!(*o, Outcome::Adjusted { measure_mm: 5.0 });
        }
    }
    let sources: Vec<usize> = [near, partner]
        .iter()
        .map(|&i| d.analysis.parts[d.features[i].part].outline().source)
        .collect();
    for s in &sources {
        assert_eq!(out.loops[*s], drawn[*s], "kept as drawn");
    }
    assert_eq!(out.changed.len(), 2);
    assert!(Refusal::TooShort.text().contains("shorter than the move"));
    // further from the end it fits
    let out = fitted(
        &two_joints(4.0),
        5.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert!(out
        .outcomes
        .iter()
        .all(|o| *o == Outcome::Adjusted { measure_mm: 5.0 }));
}

#[test]
fn a_feature_switched_off_or_not_adjustable_leaves_its_joint_as_drawn() {
    let drawn = two_joints(10.0);
    let d = det(&drawn);
    let s = settings();
    let mut f = Fitting::to(4.0, 1);
    f.overrides.insert(
        d.features[0].key,
        Override {
            off: true,
            ..Override::default()
        },
    );
    let out = super::fit(&drawn, &d, &f, &s);
    let partner = d.features[0].mates[0];
    assert_eq!(out.outcomes[0], Outcome::Unchanged(Skip::Off));
    assert_eq!(out.outcomes[partner], Outcome::Unchanged(Skip::Joint));
    assert_eq!(
        out.outcomes
            .iter()
            .filter(|o| matches!(o, Outcome::Adjusted { .. }))
            .count(),
        2
    );
    // an own fit for one feature
    let mut f = Fitting::to(4.0, 1);
    f.overrides.insert(
        d.features[0].key,
        Override {
            fit: Some(Fit::Custom(0.3)),
            ..Override::default()
        },
    );
    let out = super::fit(&drawn, &d, &f, &s);
    assert_eq!(out.outcomes[0], Outcome::Adjusted { measure_mm: 4.3 });
    assert_eq!(out.outcomes[partner], Outcome::Adjusted { measure_mm: 4.1 });
    // no settings for the group
    let out = super::fit(&drawn, &d, &Fitting::default(), &s);
    assert!(out
        .outcomes
        .iter()
        .all(|o| *o == Outcome::Unchanged(Skip::NoGroup)));
    assert_eq!(out.loops, drawn);
    // an ambiguous (square) mortise
    let drawn = [
        poly(&rect(0.0, 0.0, 100.0, 60.0)),
        poly(&rect(70.0, 10.0, 73.05, 13.0)),
    ];
    let out = fitted(
        &drawn,
        4.0,
        Fit::Snug,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes, vec![Outcome::Unchanged(Skip::NotOk)]);
    assert_eq!(out.loops, drawn);
}

#[test]
fn shapes_changed_since_detection_are_left_alone() {
    let drawn = two_joints(10.0);
    let d = det(&drawn);
    let mut moved = drawn.clone();
    shapes::translate(&mut moved[0], 1.0, 0.0);
    let out = super::fit(&moved, &d, &Fitting::to(4.0, 1), &settings());
    let first = d
        .features
        .iter()
        .position(|f| d.analysis.parts[f.part].outline().source == 0)
        .unwrap();
    assert_eq!(out.outcomes[first], Outcome::Unchanged(Skip::Stale));
    let partner = d.features[first].mates[0];
    assert_eq!(out.outcomes[partner], Outcome::Unchanged(Skip::Joint));
    assert_eq!(out.loops[0], moved[0]);
}

#[test]
fn two_different_moves_for_one_segment_are_a_conflict() {
    let at = Place {
        part: 0,
        contour: 0,
        seg: 3,
    };
    let line = |feature: usize, disp_mm: f64| Request {
        at,
        feature,
        mv: Move::Line { disp_mm, dir: None },
    };
    let mut t = Table::default();
    t.add(line(0, 0.5));
    t.add(line(1, 0.5 + 1e-12));
    assert!(t.conflicts.is_empty(), "the same move");
    t.add(line(2, 0.0));
    t.add(Request {
        at,
        feature: 3,
        mv: Move::Translate([0.5, 0.0]),
    });
    assert_eq!(t.conflicts, vec![(0, 2, at), (0, 3, at)]);
    assert_eq!(t.items[&at].feature, 0, "the first request stays");
}

#[test]
fn the_points_keep_their_order_direction_and_start() {
    // the slot drawn clockwise from its top-left corner
    let mut pts = slotted([0.0, 0.0], 100.0, 40.0, 50.0, 3.0, 20.0, vec![]);
    pts.reverse();
    pts.rotate_left(3);
    let mut want = slotted([0.0, 0.0], 100.0, 40.0, 50.0, 4.0, 20.0, vec![]);
    want.reverse();
    want.rotate_left(3);
    // with the first point repeated at the end, and one point twice
    pts.push(pts[0]);
    want.push(want[0]);
    pts.insert(2, pts[2]);
    want.insert(2, want[2]);
    let drawn = [poly(&pts)];
    let out = fitted(
        &drawn,
        4.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.loops[0].pts, um(&want));
}

#[test]
fn a_rectangle_keeps_rc_while_it_is_one_and_other_shape_data_goes() {
    let mut plate = shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None);
    plate.name = "plate".into();
    let mut mortise = shapes::new_rect([30.0, 30.0], [50.0, 33.0], 0.0, None);
    mortise.name = "mortise".into();
    mortise.start = shapes::places::round(&mortise, 0.25);
    let start = mortise.start;
    let mut stadium = shapes::new_rect([30.0, 10.0], [50.0, 13.0], 1.5, None);
    stadium.el = Some(1.0);
    let drawn = [plate, mortise, stadium];
    let out = fitted(
        &drawn,
        4.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes.len(), 2);
    assert_eq!(out.changed, vec![1, 2]);
    assert_eq!(out.loops[0], drawn[0]);
    let m = &out.loops[1];
    assert_eq!(
        (m.rc, m.start, m.name.as_str()),
        (Some(0.0), start, "mortise")
    );
    assert_eq!(m.pts, um(&rect(30.0, 29.5, 50.0, 33.5)));
    // the stadium is 4 mm wide now: no longer a rounded rectangle of radius 1.5
    assert_eq!((out.loops[2].rc, out.loops[2].el), (None, None));
}

/// slotfit's samples as the import and Clean up leave them.
pub(in crate::fit_joints) fn sample(name: &str) -> Vec<LoopData> {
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
    crate::cleanup::clean(&loops, None, o).0
}

#[test]
fn segments_of_the_samples_that_no_feature_holds_or_touches_keep_their_points() {
    for name in ["box-3mm.svg", "egg-crate-3mm.dxf"] {
        let loops = sample(name);
        let s = Settings::default();
        let d = detect(&loops, &s);
        let out = super::fit(&loops, &d, &Fitting::to(4.0, 1), &s);
        assert!(out
            .outcomes
            .iter()
            .all(|o| matches!(o, Outcome::Adjusted { .. })));
        let mut kept = 0;
        for (pi, part) in d.analysis.parts.iter().enumerate() {
            for (ci, c) in part.contours.iter().enumerate() {
                let n = c.segs.len();
                let mut held = vec![false; n];
                for f in d
                    .features
                    .iter()
                    .filter(|f| f.part == pi && f.contour == ci)
                {
                    for id in f.roles.all() {
                        let k = c.segs.iter().position(|s| s.id == id).unwrap();
                        for j in [k + n - 1, k, k + 1] {
                            held[j % n] = true;
                        }
                    }
                }
                let o = order(&loops[c.source]).unwrap();
                let new = &out.loops[c.source].pts;
                assert_eq!(new.len(), loops[c.source].pts.len());
                for (k, seg) in c.segs.iter().enumerate().filter(|(k, _)| !held[*k]) {
                    let points: Vec<usize> = (0..=seg.edges)
                        .map(|i| (seg.first + i) % c.pts.len())
                        .collect();
                    for (raw, j) in o.of_raw.iter().enumerate() {
                        if points.contains(j) {
                            assert_eq!(
                                new[2 * raw..2 * raw + 2],
                                loops[c.source].pts[2 * raw..2 * raw + 2],
                                "{name}: segment {k}"
                            );
                            kept += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(
            kept > 0,
            name.starts_with("egg"),
            "{name}: the box's edges are all finger edges"
        );
    }
}

#[test]
fn a_mortise_keeps_the_wall_nearest_the_edge_with_the_left_anchor() {
    // looking from the plate's bottom edge, the near wall (y = 10) is the left one
    let drawn = [
        poly(&rect(0.0, 0.0, 100.0, 60.0)),
        poly(&rect(30.0, 10.0, 50.0, 13.0)),
    ];
    for (anchor, want) in [
        (WidthAnchor::Centre, rect(30.0, 9.5, 50.0, 13.5)),
        (WidthAnchor::Left, rect(30.0, 10.0, 50.0, 14.0)),
        (WidthAnchor::Right, rect(30.0, 9.0, 50.0, 13.0)),
    ] {
        let out = fitted(&drawn, 4.0, Fit::Press, anchor, DepthAnchor::KeepOutside);
        assert_eq!(out.loops[1].pts, um(&want), "{anchor:?}");
    }
}

#[test]
fn a_thickness_fit_or_offset_that_is_no_size_leaves_everything_as_drawn() {
    let drawn = vec![
        poly(&slotted([0.0, 0.0], 100.0, 40.0, 50.0, 3.0, 20.0, vec![])),
        // a round slot bottom: its width is rebuilt from the walls, whatever they are
        poly(&slotted(
            [0.0, 60.0],
            100.0,
            40.0,
            50.0,
            3.0,
            20.0,
            arc([50.0, 80.0], 1.5, PI, 2.0 * PI),
        )),
    ];
    let det = det(&drawn);
    let groups = det.analysis.thickness.groups.len();
    assert!(groups > 0 && !det.features.is_empty());
    let asks: [(f64, Fit, f64); 7] = [
        (f64::NAN, Fit::Snug, 0.0),
        (f64::INFINITY, Fit::Snug, 0.0),
        (0.0, Fit::Snug, 0.0),
        (-3.0, Fit::Snug, 0.0),
        (3.0, Fit::Custom(f64::NAN), 0.0),
        (3.0, Fit::Custom(-5.0), 0.0),
        (3.0, Fit::Snug, f64::NEG_INFINITY),
    ];
    for (target, fit, offset) in asks {
        let mut f = Fitting::to(target, groups);
        for g in &mut f.groups {
            g.fit = fit;
            g.depth_offset_mm = offset;
        }
        let out = super::fit(&drawn, &det, &f, &settings());
        assert_eq!(out.loops, drawn, "{target} {fit:?} {offset}");
        assert!(out.changed.is_empty());
        assert!(
            out.outcomes
                .iter()
                .all(|o| matches!(o, Outcome::Unchanged(_))),
            "{target} {fit:?} {offset}: {:?}",
            out.outcomes
        );
    }
}

#[test]
fn mortises_in_a_row_keep_the_same_wall_whatever_steps_the_outline_has() {
    // the top edge steps down 7 mm at x = 40: the line of that short step passes through the first mortise, nearer its
    // walls than any edge is. Both mortises are nearest the bottom edge and keep the wall towards it.
    let plate = vec![
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 60.0],
        [40.0, 60.0],
        [40.0, 53.0],
        [0.0, 53.0],
    ];
    let drawn = [
        poly(&plate),
        poly(&rect(30.0, 10.0, 50.0, 13.0)),
        poly(&rect(60.0, 10.0, 80.0, 13.0)),
    ];
    for (anchor, y) in [(WidthAnchor::Left, 10.0), (WidthAnchor::Right, 8.0)] {
        let out = fitted(&drawn, 5.0, Fit::Press, anchor, DepthAnchor::KeepOutside);
        assert_eq!(out.changed, vec![1, 2]);
        assert_eq!(
            out.loops[1].pts,
            um(&rect(30.0, y, 50.0, y + 5.0)),
            "{anchor:?}"
        );
        assert_eq!(
            out.loops[2].pts,
            um(&rect(60.0, y, 80.0, y + 5.0)),
            "{anchor:?}"
        );
    }
}

#[test]
fn a_round_slot_bottom_and_a_stadium_that_fit_already_keep_their_points() {
    let mut stadium = vec![[30.0, 30.0]];
    stadium.extend(arc([50.0, 31.5], 1.5, -PI / 2.0, PI / 2.0));
    stadium.extend(arc([30.0, 31.5], 1.5, PI / 2.0, 1.5 * PI));
    stadium.pop();
    // drawn at odd places, so that rebuilding the round ends would round their points differently
    let mut drawn = vec![
        poly(&slotted(
            [0.0, 0.0],
            100.0,
            60.0,
            50.0,
            3.0,
            20.0,
            arc([50.0, 40.0], 1.5, 0.0, -PI),
        )),
        poly(&stadium),
    ];
    // as drawn, at the design thickness with a press fit: nothing moves
    for anchor in [WidthAnchor::Centre, WidthAnchor::Left] {
        let out = fitted(&drawn, 3.0, Fit::Press, anchor, DepthAnchor::KeepOutside);
        assert_eq!(out.outcomes, vec![Outcome::Unchanged(Skip::Fits); 2]);
        assert_eq!(out.loops, drawn);
        assert!(out.changed.is_empty());
    }
    // turned and moved, so that a rebuilt round end would round its points differently: each fitted to the width it has
    for l in &mut drawn {
        shapes::rotate_about(l, 0.0, 0.0, 17.0);
        shapes::translate(l, 0.1234, 0.5678);
    }
    let d = det(&drawn);
    assert_eq!(d.features.len(), 2);
    for (i, x) in d.features.iter().enumerate() {
        assert!(!x.roles.rigid.is_empty());
        let mut f = Fitting::to(x.measure_mm, d.analysis.thickness.groups.len());
        f.groups.iter_mut().for_each(|g| g.fit = Fit::Press);
        let out = super::fit(&drawn, &d, &f, &settings());
        assert_eq!(out.outcomes[i], Outcome::Unchanged(Skip::Fits));
        let source = d.analysis.parts[x.part].contours[x.contour].source;
        assert_eq!(out.loops[source], drawn[source], "{:?}", x.kind);
    }
}

#[test]
fn a_kept_wall_with_a_rounded_corner_stays_as_drawn_when_the_walls_are_not_quite_parallel() {
    let mut bottom = arc([51.0, 20.5], 0.5, 0.0, -PI / 2.0);
    bottom.extend(arc([49.0, 20.5], 0.5, -PI / 2.0, -PI));
    let mut pts = slotted([0.0, 0.0], 100.0, 40.0, 50.0, 3.0, 19.5, bottom);
    // the mouth 0.02 mm wider than the bottom: each wall leans 0.03 degrees
    assert_eq!(pts[3], [51.5, 40.0]);
    pts[3][0] += 0.01;
    let last = pts.len() - 2;
    assert_eq!(pts[last], [48.5, 40.0]);
    pts[last][0] -= 0.01;
    let drawn = [poly(&pts)];
    let d = det(&drawn);
    assert_eq!(d.features.len(), 1);
    assert_eq!(d.features[0].roles.rigid.len(), 2);
    let before = contour_mm(&drawn[0]);
    for anchor in [WidthAnchor::Left, WidthAnchor::Right] {
        let out = fitted(&drawn, 4.0, Fit::Press, anchor, DepthAnchor::KeepOutside);
        assert_eq!(
            out.outcomes,
            vec![Outcome::Adjusted { measure_mm: 4.0 }],
            "{anchor:?}"
        );
        let after = contour_mm(&out.loops[0]);
        assert_eq!(after.len(), before.len(), "{anchor:?}");
        // one wall with its corner stays exactly; the other wall, its corner and the ends of the bottom and of the
        // edge beside it move about 1 mm (the wall is 3.01 mm from the kept one at its middle, and is made parallel)
        let moved: Vec<f64> = before
            .iter()
            .zip(&after)
            .map(|(p, q)| dist(*p, *q))
            .collect();
        let kept = moved.iter().filter(|m| **m == 0.0).count();
        let shifted = moved.iter().filter(|m| (**m - 0.99).abs() < 0.011).count();
        assert_eq!(kept + shifted, before.len(), "{anchor:?}: {moved:?}");
        assert!(
            kept > before.len() / 2 - 2 && shifted > before.len() / 2 - 4,
            "{anchor:?}: {moved:?}"
        );
        let again = redetect(&out.loops, 4.0);
        // the moved wall's lower end goes with its corner, which only translates: within the 0.005 mm the wall leaned
        assert!((again.features[0].measure_mm - 4.0).abs() < 6e-3);
    }
}
