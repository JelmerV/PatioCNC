//! Packing by boxes at exact places: the free room is kept as the largest empty rectangles, which overlap (the "maximal
//! rectangles" method). For panels and other parts that fill their boxes this beats the grid: nothing is lost to rounding.
use super::outline::Spot;

type Rect = [f64; 4];

/// How a box picks its place among the free rectangles it fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rule {
    /// The lowest top edge, then the leftmost.
    Low,
    /// The least room left over beside it, on its tighter side.
    Snug,
    /// The smallest free rectangle.
    Small,
}
pub(super) const RULES: [Rule; 3] = [Rule::Low, Rule::Snug, Rule::Small];

const EPS: f64 = 1e-6;

/// The free rectangles once `taken` is in use, without those that lie inside another.
fn cut(free: &mut Vec<Rect>, taken: Rect, work: &mut u64) {
    let mut next: Vec<Rect> = Vec::with_capacity(free.len() + 4);
    let mut new: Vec<Rect> = vec![];
    for &f in free.iter() {
        if taken[0] >= f[2] - EPS
            || taken[2] <= f[0] + EPS
            || taken[1] >= f[3] - EPS
            || taken[3] <= f[1] + EPS
        {
            next.push(f);
            continue;
        }
        let parts = [
            [f[0], f[1], taken[0], f[3]],
            [taken[2], f[1], f[2], f[3]],
            [f[0], f[1], f[2], taken[1]],
            [f[0], taken[3], f[2], f[3]],
        ];
        new.extend(
            parts
                .into_iter()
                .filter(|r| r[2] - r[0] > EPS && r[3] - r[1] > EPS),
        );
    }
    let inside = |a: &Rect, b: &Rect| {
        a[0] >= b[0] - EPS && a[1] >= b[1] - EPS && a[2] <= b[2] + EPS && a[3] <= b[3] + EPS
    };
    *work += (free.len() * 4 + new.len() * (next.len() + new.len())) as u64;
    // only a new piece can lie inside another one
    for (i, r) in new.iter().enumerate() {
        let covered = next.iter().any(|o| inside(r, o))
            || new
                .iter()
                .enumerate()
                .any(|(j, o)| j != i && inside(r, o) && (!inside(o, r) || j < i));
        if !covered {
            next.push(*r);
        }
    }
    *free = next;
}

/// Places boxes in the order given. `ways[i]` are the sizes box `i` may take; `spots` gets, per box, the way and its lower
/// left corner. `sheet` is `[w, h]` with its corner at the origin; `blocked` is what is in the way.
#[allow(clippy::too_many_arguments)] // one call, and each argument is a different thing
pub(super) fn pack(
    order: &[usize],
    ways: &[Vec<[f64; 2]>],
    sheet: [f64; 2],
    gap: f64,
    blocked: &[Rect],
    rule: Rule,
    work: &mut u64,
    spots: &mut [Spot],
) {
    // every box takes the gap with it on its right and top, and the sheet is that much larger
    let mut free: Vec<Rect> = vec![[0.0, 0.0, sheet[0] + gap, sheet[1] + gap]];
    for b in blocked {
        cut(&mut free, [b[0], b[1], b[2] + gap, b[3] + gap], work);
    }
    for &i in order {
        let mut best: Option<([f64; 3], usize, [f64; 2])> = None;
        *work += (free.len() * ways[i].len() * 4) as u64;
        for f in &free {
            let (fw, fh) = (f[2] - f[0] + EPS, f[3] - f[1] + EPS);
            for (k, s) in ways[i].iter().enumerate() {
                let (w, h) = (s[0] + gap, s[1] + gap);
                if w > fw || h > fh {
                    continue;
                }
                let score = match rule {
                    Rule::Low => [f[1] + h, f[0], 0.0],
                    Rule::Snug => [(fw - w).min(fh - h), f[1] + h, f[0]],
                    Rule::Small => [fw * fh, f[1] + h, f[0]],
                };
                let better = best.as_ref().is_none_or(|b| {
                    score
                        .iter()
                        .zip(&b.0)
                        .find(|(a, b)| (*a - *b).abs() > EPS)
                        .is_some_and(|(a, b)| a < b)
                });
                if better {
                    best = Some((score, k, [f[0], f[1]]));
                }
            }
        }
        if let Some((_, k, at)) = best {
            let s = ways[i][k];
            cut(
                &mut free,
                [at[0], at[1], at[0] + s[0] + gap, at[1] + s[1] + gap],
                work,
            );
            spots[i] = Some((k, at));
        }
    }
}
