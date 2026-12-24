//! Outlines drawn twice: the same closed outline again in the same place, and one that lies almost on top of another.
use crate::clip::{self, BoolKind, Path};
use crate::shapes::S;

/// How far (mm) the outlines of a near double are apart at most.
const NEAR: f64 = 0.1;

/// What a closed outline's points (flat `x, y, …`) are, whatever point it starts at and whichever way round it goes: two outlines with
/// the same key are the same.
pub(crate) fn key(pts: &[i64]) -> Vec<[i64; 2]> {
    let fwd: Vec<[i64; 2]> = pts.chunks_exact(2).map(|q| [q[0], q[1]]).collect();
    let mut back = fwd.clone();
    back.reverse();
    let Some(first) = fwd.iter().min().copied() else {
        return fwd;
    };
    // from the lowest point; an outline that comes through it more than once has more than one such start
    let from = |p: &[[i64; 2]]| {
        (0..p.len())
            .filter(|&i| p[i] == first)
            .take(8)
            .map(|i| [&p[i..], &p[..i]].concat())
            .min()
    };
    from(&fwd).min(from(&back)).unwrap_or(fwd)
}

/// The outlines (closed, scaled) that lie within [`NEAR`] of an earlier one all the way round: a point of each, mm.
pub(crate) fn near_doubles(outlines: &[Path]) -> Vec<[f64; 2]> {
    let near = (NEAR * S) as i64;
    let bounds = |p: &Path| {
        p.iter().fold(
            [i64::MAX, i64::MAX, i64::MIN, i64::MIN],
            |[x0, y0, x1, y1], q| [x0.min(q[0]), y0.min(q[1]), x1.max(q[0]), y1.max(q[1])],
        )
    };
    let mut boxes: Vec<([i64; 4], usize)> = outlines
        .iter()
        .enumerate()
        .map(|(i, p)| (bounds(p), i))
        // an outline hardly larger than the gap is near everything it touches
        .filter(|(b, _)| b[2].saturating_sub(b[0]).max(b[3].saturating_sub(b[1])) > 10 * near)
        .collect();
    boxes.sort_unstable();
    let mut out = Vec::new();
    for (k, (b, i)) in boxes.iter().enumerate() {
        let double = boxes[..k]
            .iter()
            .rev()
            .take_while(|(a, _)| b[0] - a[0] <= near)
            .filter(|(a, _)| (1..4).all(|s| (a[s] - b[s]).abs() <= near))
            .any(|(_, j)| {
                let one = |n: usize| clip::simplify_even_odd(std::slice::from_ref(&outlines[n]));
                let between = clip::boolean(BoolKind::Xor, &one(*i), &one(*j));
                clip::offset(&between, -NEAR / 2.0 * S, S * 0.01).is_empty()
            });
        if double {
            if let Some(q) = outlines[*i].first() {
                out.push([q[0] as f64 / S, q[1] as f64 / S]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: i64, y: i64, w: i64) -> Path {
        vec![[x, y], [x + w, y], [x + w, y + w], [x, y + w]]
    }
    fn flat(p: &Path) -> Vec<i64> {
        p.iter().flatten().copied().collect()
    }

    #[test]
    fn the_same_outline_has_one_key_wherever_it_starts_and_whichever_way_it_goes() {
        let a = square(1000, 2000, 30_000);
        let mut b = a.clone();
        b.rotate_left(3);
        let mut c = b.clone();
        c.reverse();
        assert_eq!(key(&flat(&a)), key(&flat(&b)));
        assert_eq!(key(&flat(&a)), key(&flat(&c)));
        assert_ne!(key(&flat(&a)), key(&flat(&square(1000, 2001, 30_000))));
        // a figure of eight goes through its lowest point twice
        let eight = [0, 0, 10, 5, 10, -5, 0, 0, 20, 8, 20, -8];
        let other = [0, 0, 20, 8, 20, -8, 0, 0, 10, 5, 10, -5];
        assert_eq!(key(&eight), key(&other));
        assert!(key(&[]).is_empty());
    }

    #[test]
    fn a_copy_a_hair_off_is_a_near_double_and_a_ring_is_not() {
        let a = square(1000, 2000, 30_000);
        let near = |b: Path| near_doubles(&[a.clone(), square(90_000, 0, 9_000), b]).len();
        assert_eq!(near(square(1001, 2000, 30_000)), 1);
        assert_eq!(near(square(1040, 2040, 29_950)), 1);
        // a frame 0.5 mm wide, a neighbour, and a shape as large as the first in the same box
        assert_eq!(near(square(1500, 2500, 29_000)), 0);
        assert_eq!(near(square(40_000, 2000, 30_000)), 0);
        let diamond = vec![
            [16_000, 2000],
            [31_000, 17_000],
            [16_000, 32_000],
            [1000, 17_000],
        ];
        assert_eq!(near(diamond), 0);
    }
}
