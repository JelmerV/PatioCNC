//! Tabs, notches and tab rows refitted: the Box tool's boxes with one tab an edge, and a tab edge with its mortises.
use super::{box_loops, check_mates, feature_counts, refit, sizes};
use patiocnc_core::fit_joints::{self, DepthAnchor, Fit, Outcome, Settings};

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
