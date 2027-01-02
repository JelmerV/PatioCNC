//! The check of a recovered contour against the ring it was made for: it knows nothing of how the contour was made.
use super::walk::Slack;
use super::*;

/// How many points of each segment are looked at.
const LOOKS: usize = 8;

/// Whether `made` is `ring` as an exact curve: every point of each within `tol` of the other, the same winding and area, and no
/// crossing with itself. At a `slack` two pieces meet at a sharp angle, and there the exact corner can be farther from the ring's.
pub(super) fn same(made: &Contour, ring: &[Pt], tol: f64, slack: &[Slack]) -> Result<(), Why> {
    let more = |p: Pt| {
        let near = slack
            .iter()
            .filter(|s| s.reach > tol && dist(s.at, p) <= s.reach + tol);
        near.count() > 0
    };
    let n = ring.len();
    let edge = |i: usize| {
        (
            ring[i],
            Seg::Line {
                to: ring[(i + 1) % n],
            },
        )
    };
    // from the contour to the ring
    let edges = Boxes::of((0..n).map(|i| of_seg(edge(i).0, &edge(i).1)));
    let by = tol + QUANT_ERR_MM;
    for (i, s) in made.segs.iter().enumerate() {
        let from = made.seg_from(i);
        let looks = if matches!(s, Seg::Line { .. }) {
            2
        } else {
            LOOKS
        };
        for k in 0..looks {
            let p = seg_eval(from, s, k as f64 / looks as f64);
            let mut found = false;
            edges.near(p, by, |j| {
                let (a, e) = edge(j);
                found = found || lower::seg_dist(p, a, e.to()) <= by;
            });
            if !found && !more(p) {
                return Err(Why::Far(p));
            }
        }
    }
    // and from the ring to the contour
    let segs = Boxes::of((0..made.segs.len()).map(|i| of_seg(made.seg_from(i), &made.segs[i])));
    for p in ring {
        let mut found = false;
        segs.near(*p, by, |i| {
            let (from, s) = (made.seg_from(i), &made.segs[i]);
            // any point of it that near will do: the quick look at a cubic first
            let quick = || dist(seg_eval(from, s, foot(from, s, *p)), *p) <= by;
            found = found
                || (matches!(s, Seg::Cubic { .. }) && quick())
                || dist(nodes::nearest_on(from, s, *p).1, *p) <= by;
        });
        if !found && !more(*p) {
            return Err(Why::Far(*p));
        }
    }
    let twice: f64 = (0..n)
        .map(|i| cross(sub(ring[i], ring[0]), sub(ring[(i + 1) % n], ring[0])))
        .sum();
    let (was, is) = (twice / 2.0, made.signed_area());
    let round: f64 = (0..n).map(|i| dist(ring[i], ring[(i + 1) % n])).sum();
    let corners: f64 = slack.iter().map(|s| s.reach * 2.0 * tol).sum();
    if was.signum() != is.signum() || (was - is).abs() > round * by + corners + 1e-4 {
        return Err(Why::Shape);
    }
    if crosses_itself(made, &segs) {
        return Err(Why::Shape);
    }
    Ok(())
}

/// Whether two segments of the closed contour `c` cross, or that could not be told. `boxes`: those of its segments.
fn crosses_itself(c: &Contour, boxes: &Boxes) -> bool {
    let n = c.segs.len();
    let limits = CrossLimits { max_work: 200_000 };
    let mut found = false;
    for i in 0..n {
        let (from, s) = (c.seg_from(i), &c.segs[i]);
        boxes.meet(i, |j, shared| {
            // the ones after it only, and next to each other only when they share more than their node
            let next = j == i + 1 || (i == 0 && j == n - 1);
            let bent = !matches!((s, &c.segs[j]), (Seg::Line { .. }, Seg::Line { .. }));
            if found || j <= i || (next && !(bent && shared > HIT_TOL_MM)) {
                return;
            }
            let (x, node) = if j == i + 1 { (1.0, 0.0) } else { (0.0, 1.0) };
            found = match seg_crossings(from, s, c.seg_from(j), &c.segs[j], limits, &|| false) {
                Ok(hits) => hits.iter().any(|h| {
                    let joint = next && (h.ta - x).abs() < 1e-6 && (h.tb - node).abs() < 1e-6;
                    h.kind == Meet::Cross && !joint
                }),
                Err(_) => true,
            };
        });
    }
    found
}
