//! The whole-outline check: outlines that would cross themselves, holes that would leave their part or meet another
//! hole, what is not a crossing, and what the check costs.
use super::super::super::{detect, FeatureKind, Settings};
use super::super::tests::{edge_plate, fitted, poly, rect, sample, slotted};
use super::super::{DepthAnchor, Fit, Fitting, Outcome, Refusal, WidthAnchor};
use super::*;
use crate::model::LoopData;

fn ring(pts: &[[i64; 2]]) -> Ring {
    Ring::new(pts.iter().map(|p| Some(*p)), true)
}

fn refused(out: &super::super::Fitted, drawn: &[LoopData]) {
    assert!(!out.outcomes.is_empty());
    for o in &out.outcomes {
        assert!(
            matches!(
                o,
                Outcome::Refused {
                    reason: Refusal::Crossing,
                    ..
                }
            ),
            "{:?}",
            out.outcomes
        );
    }
    assert_eq!(out.loops, drawn, "kept as drawn");
    assert!(out.changed.is_empty());
}

#[test]
fn a_finger_edge_deeper_than_its_plate_is_refused() {
    // a plate 10 mm high: at 12 mm the inner lines would lie at y = -2, below the bottom edge
    let pieces = [
        (15.0, true),
        (10.0, false),
        (10.0, true),
        (10.0, false),
        (15.0, true),
    ];
    let drawn = [poly(&edge_plate([0.0, 0.0], 60.0, 10.0, &pieces, 3.0))];
    let out = fitted(
        &drawn,
        12.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    refused(&out, &drawn);
    assert!(Refusal::Crossing.text().contains("cross itself"));
    // 9 mm leaves 1 mm of plate
    let out = fitted(
        &drawn,
        9.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 9.0 }]);
}

#[test]
fn a_mortise_that_would_leave_its_plate_is_refused() {
    let drawn = [
        poly(&rect(0.0, 0.0, 100.0, 60.0)),
        poly(&rect(30.0, 10.0, 50.0, 13.0)),
    ];
    // 30 mm about the centre line: y from -3.5 to 26.5, through the bottom edge
    let out = fitted(
        &drawn,
        30.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    refused(&out, &drawn);
}

#[test]
fn a_mortise_that_would_run_into_another_hole_is_refused() {
    let plate = poly(&rect(0.0, 0.0, 100.0, 60.0));
    // two mortises 3 mm apart: at 8 mm they would overlap, and neither moves
    let drawn = [
        plate.clone(),
        poly(&rect(30.0, 10.0, 50.0, 13.0)),
        poly(&rect(30.0, 16.0, 50.0, 19.0)),
    ];
    let out = fitted(
        &drawn,
        8.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes.len(), 2);
    refused(&out, &drawn);
    // at 5 mm there is 1 mm between them
    let out = fitted(
        &drawn,
        5.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert!(out
        .outcomes
        .iter()
        .all(|o| *o == Outcome::Adjusted { measure_mm: 5.0 }));
    // a hole that is no feature (10 mm square) in the way of one mortise: the other, far away, still fits
    let drawn = [
        plate,
        poly(&rect(30.0, 10.0, 50.0, 13.0)),
        poly(&rect(35.0, 15.0, 45.0, 25.0)),
        poly(&rect(30.0, 40.0, 50.0, 43.0)),
    ];
    let out = fitted(
        &drawn,
        8.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    let d = super::super::tests::det(&drawn);
    assert_eq!(out.outcomes.len(), 2);
    for (f, o) in d.features.iter().zip(&out.outcomes) {
        let low = d.analysis.parts[f.part].contours[f.contour].bbox()[1] < 20_000;
        if low {
            assert!(matches!(
                o,
                Outcome::Refused {
                    reason: Refusal::Crossing,
                    ..
                }
            ));
        } else {
            assert_eq!(*o, Outcome::Adjusted { measure_mm: 8.0 });
        }
    }
    assert_eq!(out.loops[1], drawn[1]);
    assert_eq!(out.changed, vec![3]);
}

#[test]
fn a_notch_that_would_reach_a_mortise_is_refused() {
    // a notch 3 mm deep in the top edge (y = 60) above a mortise at y = 50 to 53
    let pieces = [(40.0, true), (20.0, false), (40.0, true)];
    let drawn = [
        poly(&edge_plate([0.0, 0.0], 100.0, 60.0, &pieces, 3.0)),
        poly(&rect(42.0, 50.0, 58.0, 53.0)),
    ];
    let d = super::super::tests::det(&drawn);
    let notch = d
        .features
        .iter()
        .position(|f| f.kind == FeatureKind::Notch)
        .unwrap();
    let mut f = Fitting::to(8.0, d.analysis.thickness.groups.len());
    f.groups.iter_mut().for_each(|g| g.fit = Fit::Press);
    // the mortise kept as drawn: only the notch moves, to y = 52, into the mortise
    for (_, x) in d.features.iter().enumerate().filter(|(i, _)| *i != notch) {
        f.overrides.insert(
            x.key,
            super::super::Override {
                off: true,
                ..Default::default()
            },
        );
    }
    let out = super::super::fit(&drawn, &d, &f, &super::super::tests::settings());
    assert!(
        matches!(
            out.outcomes[notch],
            Outcome::Refused {
                reason: Refusal::Crossing,
                ..
            }
        ),
        "{:?}",
        out.outcomes
    );
    assert_eq!(out.loops, drawn);
}

#[test]
fn outlines_already_in_each_others_way_as_drawn_do_not_stop_a_fit() {
    // a hole drawn on the plate's bottom edge; the slot in the top edge still adjusts
    let drawn = [
        poly(&slotted([0.0, 0.0], 100.0, 40.0, 50.0, 3.0, 20.0, vec![])),
        poly(&rect(10.0, 0.0, 20.0, 5.0)),
    ];
    let out = fitted(
        &drawn,
        4.0,
        Fit::Press,
        WidthAnchor::Centre,
        DepthAnchor::KeepOutside,
    );
    assert_eq!(out.outcomes, vec![Outcome::Adjusted { measure_mm: 4.0 }]);
    assert_eq!(out.changed, vec![0]);
}

#[test]
fn the_samples_fit_as_before_and_their_outlines_are_clear() {
    for name in ["box-3mm.svg", "egg-crate-3mm.dxf"] {
        let loops = sample(name);
        let s = Settings::default();
        let d = detect(&loops, &s);
        for target in [2.0, 4.0, 6.0] {
            let out = super::super::fit(&loops, &d, &Fitting::to(target, 1), &s);
            assert!(
                out.outcomes
                    .iter()
                    .all(|o| matches!(o, Outcome::Adjusted { .. })),
                "{name} at {target}"
            );
            // the fitted shapes on their own: nothing in the way of anything
            let again = detect(&out.loops, &s);
            for part in &again.analysis.parts {
                let rings: Vec<Ring> = part.contours.iter().map(|c| ring(&c.pts)).collect();
                assert!(hits(&rings).is_empty(), "{name} at {target}");
            }
        }
    }
}

#[test]
fn neighbours_share_a_corner_and_anything_else_that_touches_is_a_hit() {
    let square = ring(&[[0, 0], [10, 0], [10, 10], [0, 10]]);
    assert!(hits(&[square]).is_empty());
    let triangle = ring(&[[0, 0], [10, 0], [0, 10]]);
    assert!(hits(&[triangle]).is_empty());
    // a bow tie crosses itself between its first and third edge
    let bow = ring(&[[0, 0], [10, 10], [10, 0], [0, 10]]);
    let h: Vec<Hit> = hits(&[bow]).into_iter().collect();
    assert_eq!(
        h,
        vec![Hit {
            a: 0,
            b: 0,
            at: Some((0, 2))
        }]
    );
    // a corner that only touches a far edge
    let touch = ring(&[[0, 0], [20, 0], [20, 10], [10, 0], [0, 10]]);
    assert!(!hits(&[touch]).is_empty());
    // points cut away and repeated points are not edges
    let r = Ring::new(
        [
            Some([0, 0]),
            Some([0, 0]),
            None,
            Some([10, 0]),
            Some([10, 10]),
            Some([0, 0]),
        ]
        .into_iter(),
        true,
    );
    assert_eq!((r.pts.len(), r.from.clone()), (3, vec![0, 3, 4]));
    assert!(hits(&[r]).is_empty());
    // holes: inside and apart, outside the outline, one in the other, crossing; unchanged pairs are not looked at
    let outline = || ring(&[[0, 0], [100, 0], [100, 100], [0, 100]]);
    let hole = |x: i64, y: i64, w: i64| ring(&[[x, y], [x + w, y], [x + w, y + w], [x, y + w]]);
    assert!(hits(&[outline(), hole(10, 10, 10), hole(30, 10, 10)]).is_empty());
    let pairs = |rings: &[Ring]| -> Vec<(usize, usize, bool)> {
        hits(rings)
            .iter()
            .map(|h| (h.a, h.b, h.at.is_some()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    assert_eq!(pairs(&[outline(), hole(200, 10, 10)]), vec![(0, 1, false)]);
    assert_eq!(
        pairs(&[outline(), hole(10, 10, 50), hole(20, 20, 10)]),
        vec![(1, 2, false)]
    );
    assert_eq!(
        pairs(&[outline(), hole(10, 10, 20), hole(20, 20, 20)]),
        vec![(1, 2, true)]
    );
    assert_eq!(pairs(&[outline(), hole(95, 10, 10)]), vec![(0, 1, true)]);
    let mut still = [outline(), hole(10, 10, 20), hole(20, 20, 20)];
    still.iter_mut().for_each(|r| r.changed = false);
    assert!(hits(&still).is_empty());
    still[0].changed = true;
    assert!(hits(&still).is_empty(), "only the outline changed");
}

/// A comb: `teeth` teeth 1 mm wide and 5 mm long on a bar, 4 points a tooth.
fn comb(teeth: i64) -> Vec<[i64; 2]> {
    let mut v = vec![[0, -5000], [teeth * 2000, -5000]];
    for k in (0..teeth).rev() {
        let x = k * 2000;
        v.extend([[x + 2000, 0], [x + 1000, 0], [x + 1000, 5000], [x, 5000]]);
    }
    v
}

#[test]
fn a_long_outline_is_checked_without_comparing_every_pair() {
    // 2 000 teeth: 8 002 edges, 32 million pairs. Counting the comparisons is not possible from outside, so this only
    // checks the answer; the time is measured by `cost` below.
    let mut v = comb(2000);
    assert!(hits(&[ring(&v)]).is_empty());
    // one tooth bent across its neighbour
    v[4][0] -= 2500;
    assert!(!hits(&[ring(&v)]).is_empty());
}

/// Run with `cargo test --release --lib fit_joints::adjust::crossing -- --ignored --nocapture` to measure.
#[test]
#[ignore = "a measurement, not a check"]
fn cost() {
    let circle: Vec<[i64; 2]> = (0..4000)
        .map(|k| {
            let a = k as f64 / 4000.0 * std::f64::consts::TAU;
            [
                (a.cos() * 2e5).round() as i64,
                (a.sin() * 2e5).round() as i64,
            ]
        })
        .collect();
    for (name, pts) in [
        ("circle of 4000 points", circle),
        ("comb of 8002 points", comb(2000)),
    ] {
        let r = [ring(&pts)];
        let t = std::time::Instant::now();
        let mut n = 0;
        for _ in 0..100 {
            n += hits(&r).len();
        }
        println!("{name}: {:?} a check ({n} hits)", t.elapsed() / 100);
    }
}
