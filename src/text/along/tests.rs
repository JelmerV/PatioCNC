use super::*;
use crate::shapes;

fn circle(cx: f64, cy: f64, r: f64) -> Vec<[f64; 2]> {
    (0..360)
        .map(|k| {
            let a = (k as f64).to_radians();
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}
/// A flat "word": a bar 20 long and 5 tall, centred on x = 0, standing on the baseline.
fn bar() -> Vec<LoopData> {
    vec![shapes::new_rect([-10.0, 0.0], [10.0, 5.0], 0.0, None)]
}
fn dists(ls: &[LoopData], c: [f64; 2]) -> (f64, f64, [f64; 2]) {
    let pts: Vec<[f64; 2]> = ls
        .iter()
        .flat_map(|l| {
            l.pts
                .chunks_exact(2)
                .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
                .collect::<Vec<_>>()
        })
        .collect();
    let d: Vec<f64> = pts
        .iter()
        .map(|p| (p[0] - c[0]).hypot(p[1] - c[1]))
        .collect();
    let n = pts.len() as f64;
    (
        d.iter().cloned().fold(f64::MAX, f64::min),
        d.iter().cloned().fold(0.0, f64::max),
        [
            pts.iter().map(|p| p[0]).sum::<f64>() / n,
            pts.iter().map(|p| p[1]).sum::<f64>() / n,
        ],
    )
}

#[test]
fn letters_facing_out_stand_between_the_edge_gap_and_the_baseline() {
    // a round shape of radius 50, the letters 5 tall, 5 mm from the edge: they fill the ring from radius 40 to 45
    let out = along_shape(
        &bar(),
        &circle(50.0, 50.0, 50.0),
        5.0,
        5.0,
        90.0,
        false,
        false,
    )
    .unwrap();
    let (lo, hi, mid) = dists(&out, [50.0, 50.0]);
    assert!(lo > 39.8 && hi < 45.2, "{lo} {hi}");
    assert!(
        mid[1] > 85.0 && (mid[0] - 50.0).abs() < 1.0,
        "at the top: {mid:?}"
    );
}

#[test]
fn letters_facing_in_sit_at_the_bottom_and_stand_towards_the_middle() {
    let out = along_shape(
        &bar(),
        &circle(50.0, 50.0, 50.0),
        5.0,
        5.0,
        270.0,
        true,
        false,
    )
    .unwrap();
    let (lo, hi, mid) = dists(&out, [50.0, 50.0]);
    assert!(lo > 39.8 && hi < 45.2, "{lo} {hi}");
    assert!(
        mid[1] < 15.0 && (mid[0] - 50.0).abs() < 1.0,
        "at the bottom: {mid:?}"
    );
}

#[test]
fn on_an_oval_the_letters_keep_their_distance_from_the_edge_all_along() {
    // a long oval: the middle of the text and its two ends are all about the same distance from the edge
    let oval: Vec<[f64; 2]> = (0..720)
        .map(|k| {
            let a = (k as f64 / 2.0).to_radians();
            [110.0 + 100.0 * a.cos(), 70.0 + 60.0 * a.sin()]
        })
        .collect();
    let long: Vec<LoopData> = vec![shapes::new_rect([-60.0, 0.0], [60.0, 5.0], 0.0, None)];
    let out = along_shape(&long, &oval, 5.0, 8.0, 90.0, false, false).unwrap();
    for l in &out {
        for p in l.pts.chunks_exact(2) {
            let (x, y) = (p[0] as f64 / S, p[1] as f64 / S);
            // the gap to the edge of the oval is at least 7.5 mm for every point (the top of the letters is 8 mm off)
            let e = oval
                .iter()
                .map(|q| (q[0] - x).hypot(q[1] - y))
                .fold(f64::MAX, f64::min);
            assert!(e > 7.5 && e < 14.0, "{e} at {x},{y}");
        }
    }
}

#[test]
fn round_the_outside_the_letters_keep_off_the_shape_and_read_left_to_right() {
    // a bar 5 mm high round a circle of radius 50, 5 mm off its edge: between 55 and 60 mm from the centre
    let whole: Vec<LoopData> = vec![shapes::new_rect([-10.0, 0.0], [10.0, 5.0], 0.0, None)];
    // two marks, one at each end of the text: the first must stay on the left
    let ends: Vec<LoopData> = vec![
        shapes::new_rect([-10.0, 0.0], [-8.0, 5.0], 0.0, None),
        shapes::new_rect([8.0, 0.0], [10.0, 5.0], 0.0, None),
    ];
    // over the top standing away from the shape, and under the bottom standing towards it: both upright, both read left to right
    for (deg, face_in) in [(90.0, false), (270.0, true)] {
        let out = along_shape(
            &whole,
            &circle(50.0, 50.0, 50.0),
            5.0,
            5.0,
            deg,
            face_in,
            true,
        )
        .unwrap();
        let (lo, hi, mid) = dists(&out, [50.0, 50.0]);
        assert!(lo > 54.8 && hi < 60.2, "{deg}: {lo} {hi}");
        assert!(
            (mid[0] - 50.0).abs() < 1.0
                && if deg == 90.0 {
                    mid[1] > 100.0
                } else {
                    mid[1] < 0.0
                },
            "{deg}: {mid:?}"
        );
        let out = along_shape(
            &ends,
            &circle(50.0, 50.0, 50.0),
            5.0,
            5.0,
            deg,
            face_in,
            true,
        )
        .unwrap();
        let (l, r) = (
            dists(&out[..1], [50.0, 50.0]).2,
            dists(&out[1..], [50.0, 50.0]).2,
        );
        assert!(l[0] < 45.0 && r[0] > 55.0, "{deg}: {l:?} {r:?}");
    }
    // a shape that is too small on the inside always has room on the outside
    assert!(along_shape(
        &bar(),
        &circle(50.0, 50.0, 8.0),
        5.0,
        5.0,
        90.0,
        false,
        true
    )
    .is_ok());
}

#[test]
fn text_too_long_or_a_shape_too_small_gives_a_message() {
    let long: Vec<LoopData> = vec![shapes::new_rect([-200.0, 0.0], [200.0, 5.0], 0.0, None)];
    assert!(along_shape(
        &long,
        &circle(50.0, 50.0, 50.0),
        5.0,
        5.0,
        90.0,
        false,
        false
    )
    .unwrap_err()
    .contains("long"));
    assert!(along_shape(
        &bar(),
        &circle(50.0, 50.0, 8.0),
        5.0,
        5.0,
        90.0,
        false,
        false
    )
    .is_err());
    assert!(along_shape(
        &bar(),
        &[[0.0, 0.0], [1.0, 1.0]],
        5.0,
        5.0,
        90.0,
        false,
        false
    )
    .is_err());
}
