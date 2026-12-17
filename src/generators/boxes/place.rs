//! Where the plates of a box made again stand: a new plate (a lid or a divider more) is put clear of every shape of the
//! scope, and plates that came to lie over one another are found so the plan can say so. Bounding boxes only: a plate is a
//! rectangle but for its fingers.

/// A bounding box: left, bottom, right, top, mm.
pub(super) type Bb = [f64; 4];

/// The most places a new plate is tried in before it is left where it is.
const MAX_STEPS: usize = 256;

/// True when `a`, grown by `margin` on every side, and `b` share more than an edge.
pub(super) fn overlap(a: &Bb, b: &Bb, margin: f64) -> bool {
    const EPS: f64 = 1e-6;
    a[0] - margin < b[2] - EPS
        && b[0] < a[2] + margin - EPS
        && a[1] - margin < b[3] - EPS
        && b[1] < a[3] + margin - EPS
}

/// How far right of `dx` the plate with bounding box `plate` (before it is moved) goes so that it stays `gap` clear of
/// every box of `taken`: it steps past the shapes in its way, at most [`MAX_STEPS`] times.
pub(super) fn clear_dx(plate: &Bb, mut dx: f64, taken: &[Bb], gap: f64) -> f64 {
    for _ in 0..taken.len().min(MAX_STEPS) {
        let at = [plate[0] + dx, plate[1], plate[2] + dx, plate[3]];
        let right = taken
            .iter()
            .filter(|o| overlap(&at, o, gap))
            .map(|o| o[2])
            .fold(f64::NEG_INFINITY, f64::max);
        if !right.is_finite() {
            break;
        }
        dx = right + gap - plate[0];
    }
    dx
}

/// True when two plates lie over one another now that did not before: each entry is a plate's box before the run (`None`
/// for a new plate) and after it.
pub(super) fn came_to_overlap(plates: &[(Option<Bb>, Bb)]) -> bool {
    plates.iter().enumerate().any(|(i, (was_a, a))| {
        plates[i + 1..].iter().any(|(was_b, b)| {
            let before = matches!((was_a, was_b), (Some(x), Some(y)) if overlap(x, y, 0.0));
            overlap(a, b, 0.0) && !before
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plate_steps_past_what_is_in_its_way_and_keeps_the_gap() {
        let plate = [0.0, 0.0, 50.0, 30.0];
        let taken = [
            [100.0, 0.0, 140.0, 30.0],
            [150.0, 10.0, 200.0, 20.0],
            // above the row: not in the way
            [0.0, 500.0, 900.0, 600.0],
        ];
        assert_eq!(clear_dx(&plate, 60.0, &taken, 12.0), 212.0);
        assert_eq!(clear_dx(&plate, 300.0, &taken, 12.0), 300.0, "free already");
        assert_eq!(clear_dx(&plate, 10.0, &[], 12.0), 10.0);
    }

    #[test]
    fn only_plates_that_did_not_overlap_before_count() {
        let (a, b) = ([0.0, 0.0, 10.0, 10.0], [10.0, 0.0, 20.0, 10.0]);
        let wide = [0.0, 0.0, 15.0, 10.0];
        assert!(!came_to_overlap(&[(Some(a), a), (Some(b), b)]), "touching");
        assert!(came_to_overlap(&[(Some(a), wide), (Some(b), b)]));
        assert!(!came_to_overlap(&[(Some(wide), wide), (Some(b), b)]));
        assert!(came_to_overlap(&[(Some(a), wide), (None, b)]));
    }
}
