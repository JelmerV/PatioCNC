//! Tabs, notches and tab rows refitted: the Box tool's boxes with one tab an edge, and a tab edge with its mortises.
use super::{box_loops, check_mates, feature_counts, refit, sizes};
use patiocnc_core::fit_joints::{self, DepthAnchor, FeatureKind, Fit, MateKind, Outcome, Settings};
use patiocnc_core::model::{LoopData, Points};

#[test]
fn boxes_from_the_box_tool_have_every_joint_on_and_refit_as_wholes() {
    // 6 mm: finger edges all round; 12 mm: finger edges, and a tab in a notch at each corner; 18 mm: tabs and notches only
    for (t, to) in [(6.0, 9.0), (12.0, 9.0), (18.0, 15.0)] {
        let loops = box_loops(t, 2.0 * t);
        let (d, out) = refit(&loops, to, Fit::Snug, DepthAnchor::KeepOutside);
        assert_eq!(d.features.len(), 16, "{t} mm");
        assert!(d.features.iter().all(|f| f.enabled), "{t} mm");
        assert!(
            out.outcomes
                .iter()
                .all(|o| *o == Outcome::Adjusted { measure_mm: to }),
            "{t} mm: {:?}",
            out.outcomes
        );
        assert_eq!(out.changed.len(), 5, "{t} mm: every plate");
        let s = Settings {
            design_mm: Some(to),
            ..Settings::default()
        };
        let again = fit_joints::detect(&out.loops, &s);
        assert_eq!(feature_counts(&again), feature_counts(&d), "{t} mm");
        // every tab, notch and finger is as deep as the new sheet, and still meets its partner
        for f in &again.features {
            assert!((f.measure_mm - to).abs() < 0.002, "{t} mm: {f:?}");
            assert!(f.enabled && !f.mates.is_empty(), "{t} mm: {f:?}");
        }
        check_mates(&again);
        assert_eq!(again.mates.len(), d.mates.len(), "{t} mm");
        // keep outside: the plates keep their size
        assert_eq!(sizes(&again.analysis), sizes(&d.analysis), "{t} mm");
    }
}

/// A closed shape through the points (mm).
fn poly(pts: &[[f64; 2]]) -> LoopData {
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

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> LoopData {
    poly(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

#[test]
fn a_tab_edge_and_its_mortises_still_fit_each_other_after_a_refit() {
    // a strip whose top edge has two tabs 20 wide and 3 high, and a plate with the two mortises 20 × 3 they go into
    let strip = poly(&[
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 37.0],
        [80.0, 37.0],
        [80.0, 40.0],
        [60.0, 40.0],
        [60.0, 37.0],
        [40.0, 37.0],
        [40.0, 40.0],
        [20.0, 40.0],
        [20.0, 37.0],
        [0.0, 37.0],
    ]);
    let loops = [
        strip,
        rect(0.0, 100.0, 120.0, 160.0),
        rect(30.0, 120.0, 50.0, 123.0),
        rect(70.0, 120.0, 90.0, 123.0),
    ];
    let s = Settings {
        design_mm: Some(3.0),
        ..Settings::default()
    };
    let d = fit_joints::detect(&loops, &s);
    assert_eq!(d.mates.len(), 1);
    assert_eq!(d.mates[0].kind, MateKind::TabRow);
    check_mates(&d);
    assert!(d.features.iter().all(|f| f.enabled));
    // (a loose fit, +0.4 mm, is outside what a typed 4 mm design takes for a 4 mm gap when the result is read again)
    for (fit, clearance) in [
        (Fit::Press, 0.0),
        (Fit::Snug, 0.1),
        (Fit::Custom(0.15), 0.15),
    ] {
        let mut f = fit_joints::Fitting::to(4.0, 1);
        f.groups[0].fit = fit;
        let out = fit_joints::adjust(&loops, &d, &f, &s);
        for (x, o) in d.features.iter().zip(&out.outcomes) {
            let want = if x.kind == FeatureKind::Tab {
                4.0
            } else {
                4.0 + clearance
            };
            assert_eq!(*o, Outcome::Adjusted { measure_mm: want }, "{fit:?}");
        }
        assert_eq!(
            out.changed,
            vec![0, 2, 3],
            "{fit:?}: the plate's outline stays"
        );
        // read again as a 4 mm design: the tabs are a sheet high, the mortises a sheet and the clearance wide, and they
        // are still one joint
        let s4 = Settings {
            design_mm: Some(4.0),
            ..Settings::default()
        };
        let again = fit_joints::detect(&out.loops, &s4);
        assert_eq!(feature_counts(&again), feature_counts(&d), "{fit:?}");
        for x in &again.features {
            let want = if x.kind == FeatureKind::Tab {
                4.0
            } else {
                4.0 + clearance
            };
            assert!((x.measure_mm - want).abs() < 1e-9, "{fit:?}: {x:?}");
            assert!(
                (x.length_mm - 20.0).abs() < 1e-9,
                "{fit:?}: tab and mortise lengths stay"
            );
        }
        assert_eq!(again.mates.len(), 1, "{fit:?}");
        assert_eq!(again.mates[0].kind, MateKind::TabRow);
        check_mates(&again);
        // keep outside: the strip is as high as it was, its shoulders 4 mm under the tab tips
        assert_eq!(sizes(&again.analysis), sizes(&d.analysis), "{fit:?}");
    }
}
