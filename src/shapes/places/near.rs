//! The straight pieces of an outline by where they lie, to find those near a point without a walk along all of them.
use super::P;

/// How many pieces, one after another, are looked at together.
const TOGETHER: usize = 8;
/// More than the arithmetic is off by (mm).
const SLACK_MM: f64 = 1e-6;

/// The box around each few pieces, around each two of those boxes, and so on: the boxes `2 k` and `2 k + 1` lie in box `k`, and box 1
/// has the whole outline.
pub(super) struct Boxes(Vec<[f64; 4]>);

impl Boxes {
    /// Of the pieces between each two of `points`.
    pub(super) fn of(points: &[(f64, P)]) -> Self {
        const NONE: [f64; 4] = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let around = |a: [f64; 4], b: [f64; 4]| {
            let (low, high) = (|k: usize| a[k].min(b[k]), |k: usize| a[k].max(b[k]));
            [low(0), low(1), high(2), high(3)]
        };
        let leaves = (points.len().saturating_sub(1).div_ceil(TOGETHER)).next_power_of_two();
        let mut all = vec![NONE; 2 * leaves];
        for k in 0..points.len().saturating_sub(1) {
            for (_, p) in &points[k..k + 2] {
                let leaf = &mut all[leaves + k / TOGETHER];
                *leaf = around(*leaf, [p[0], p[1], p[0], p[1]]);
            }
        }
        for k in (1..leaves).rev() {
            all[k] = around(all[2 * k], all[2 * k + 1]);
        }
        Boxes(all)
    }

    /// Calls `look` with each few pieces of which one can be within `within` (mm) of `p`, in order.
    pub(super) fn near(&self, p: P, within: f64, look: &mut impl FnMut(std::ops::Range<usize>)) {
        let leaves = self.0.len() / 2;
        let by = within + SLACK_MM;
        // two boxes for each halving, and there are no more than the bits of a number
        let mut open = [1; 2 * usize::BITS as usize];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let k = open[count];
            let b = &self.0[k];
            let far = p[0] < b[0] - by || p[1] < b[1] - by || p[0] > b[2] + by || p[1] > b[3] + by;
            if far {
                continue;
            }
            match k.checked_sub(leaves) {
                Some(leaf) => look(leaf * TOGETHER..(leaf + 1) * TOGETHER),
                None => {
                    (open[count], open[count + 1]) = (2 * k + 1, 2 * k);
                    count += 2;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_piece_near_a_point_is_looked_at_and_few_others() {
        for n in [1usize, 2, 8, 9, 17, 1000, 10_000] {
            // a ring that waves, whose pieces have other lengths
            let point = |k: usize| {
                let a = k as f64 / n as f64 * std::f64::consts::TAU;
                let r = 500.0 + 40.0 * (7.0 * a).sin() + (k % 3) as f64;
                (0.0, [r * a.cos(), r * a.sin()])
            };
            let points: Vec<(f64, P)> = (0..=n).map(point).collect();
            let boxes = Boxes::of(&points);
            for k in (0..n).step_by(1 + n / 50) {
                let (a, b) = (points[k].1, points[k + 1].1);
                let p = [(a[0] + b[0]) / 2.0 + 0.3, (a[1] + b[1]) / 2.0];
                let mut seen: Vec<usize> = vec![];
                boxes.near(p, 0.5, &mut |some| seen.extend(some));
                assert!(seen.is_sorted() && seen.len() <= 200, "{n}: {}", seen.len());
                for (i, w) in points.windows(2).enumerate() {
                    let q = super::super::on_piece(w[0].1, w[1].1, p).1;
                    let near = (p[0] - q[0]).hypot(p[1] - q[1]) <= 0.5;
                    assert!(!near || seen.contains(&i), "{n}: piece {i} near {p:?}");
                }
            }
        }
    }
}
