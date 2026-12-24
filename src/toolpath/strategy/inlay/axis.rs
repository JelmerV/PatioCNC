//! The medial axis an inlay's V-bit follows: where the cone's point runs to cut a corner of the shape to its tip, and the
//! parts of the shape too narrow to reach the full depth.
//!
//! Each point of the axis is as far from two or more walls at once; that distance is its clearance, and a sharp cone lowered
//! to `clearance / tan(half angle)` there touches those walls at the surface and nowhere crosses the drawn line. The axis of
//! a polygon that follows a curve has a spur at every one of its vertices; a spur the cone at its far end already cuts, to
//! within [`SPUR_HEIGHT`], is left out.
use super::super::vcarve::{components, voronoi_curves, Boundary, Curve};
use crate::clip::Path;
use crate::toolpath::oppath::{Cancel, GenError};

/// One run of the axis: `[x, y, clearance]` (mm).
pub(super) type Chain = Vec<[f64; 3]>;

/// How far a chord of a sampled axis curve may be from the curve (mm).
const CHORD: f64 = 0.004;
/// How far the clearance between two samples may be from a straight line (mm).
const BOW: f64 = 0.002;
/// A spur is left out when the cone at its far end leaves no more than this standing along it (mm of height).
pub(super) const SPUR_HEIGHT: f64 = 0.004;
/// The most samples one axis may have; a shape that needs more is refused.
const MAX_SAMPLES: usize = 2_000_000;

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn xy(p: [f64; 3]) -> [f64; 2] {
    [p[0], p[1]]
}

struct Edge {
    a: usize,
    b: usize,
    pts: Chain,
}

/// The samples of `curve` from `lo` to `hi`, without the first, close enough that position and clearance are straight between them.
fn sample(curve: &Curve, walls: &Boundary, lo: f64, hi: f64, level: u32, out: &mut Chain) {
    let (a, b, m) = (curve.at(lo), curve.at(hi), curve.at((lo + hi) / 2.0));
    let ca = out.last().map_or_else(|| walls.clearance(a), |p| p[2]);
    let (cb, cm) = (walls.clearance(b), walls.clearance(m));
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    if level >= 14
        || (dist(m, mid) <= CHORD && (cm - (ca + cb) / 2.0).abs() <= BOW && dist(a, b) <= 2.0)
    {
        out.push([b[0], b[1], cb]);
        return;
    }
    sample(curve, walls, lo, (lo + hi) / 2.0, level + 1, out);
    sample(curve, walls, (lo + hi) / 2.0, hi, level + 1, out);
}

/// The axis of `region` where the clearance to `walls` is between `lo` and `cap`, as chains of `[x, y, clearance]`; a chain
/// runs on up to `over` past `cap`, for the caller to hold at the depth of `cap` (a floor a few hundredths wide is no floor).
/// `spur` is how far (mm, sideways) the cone at the far end of a spur may stay from the walls along it.
///
/// `walls` may be fewer than the walls of `region` (a plug's waste is a frame around the plug: only the plug's own walls
/// count). `None`: the axis could not be worked out.
pub(super) fn chains(
    region: &[Path],
    walls: &Boundary,
    lo: f64,
    cap: f64,
    over: f64,
    spur: f64,
    cancel: &Cancel,
) -> Result<Option<Vec<Chain>>, GenError> {
    let top = cap + over;
    let mut edges: Vec<Edge> = Vec::new();
    let mut nodes = 0usize;
    let mut total = 0usize;
    for component in components(region) {
        cancel.check()?;
        let Some((count, curves)) = voronoi_curves(component, cancel)? else {
            return Ok(None);
        };
        let inside = Boundary::new(component);
        for (i, (a, b, curve)) in curves.into_iter().enumerate() {
            cancel.check_every(i, 256)?;
            if !inside.contains(curve.at(0.5)) {
                continue;
            }
            let mut pts = vec![[curve.a[0], curve.a[1], walls.clearance(curve.a)]];
            sample(&curve, walls, 0.0, 1.0, 0, &mut pts);
            if pts.iter().all(|p| p[2] > top) {
                continue;
            }
            total += pts.len();
            if total > MAX_SAMPLES {
                return Ok(None);
            }
            edges.push(Edge {
                a: nodes + a,
                b: nodes + b,
                pts,
            });
        }
        nodes += count;
    }
    prune(&mut edges, nodes, cap, spur);
    let mut out = Vec::new();
    for chain in join(edges, nodes) {
        clip(&chain, lo, top, &mut out);
    }
    Ok(Some(out))
}

/// Leaves out the spurs the cone at their far end already cuts (see the module text), from the tips inward. What a left-out
/// spur leaves standing is carried to the end it hung on, so that leaving out the next one never adds up beyond `spur`.
fn prune(edges: &mut Vec<Edge>, nodes: usize, cap: f64, spur: f64) {
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); nodes];
    for (i, e) in edges.iter().enumerate() {
        at[e.a].push(i);
        at[e.b].push(i);
    }
    let mut left: Vec<usize> = at.iter().map(Vec::len).collect();
    let mut slack = vec![0.0f64; nodes];
    let mut gone = vec![false; edges.len()];
    let mut queue: Vec<usize> = (0..nodes).filter(|&n| left[n] == 1).collect();
    while let Some(n) = queue.pop() {
        if left[n] != 1 {
            continue;
        }
        let Some(&i) = at[n].iter().find(|&&i| !gone[i]) else {
            continue;
        };
        let e = &edges[i];
        if e.a == e.b {
            continue;
        }
        let far = if e.a == n { e.b } else { e.a };
        let pts: Chain = if e.a == n {
            e.pts.clone()
        } else {
            e.pts.iter().rev().copied().collect()
        };
        // the cone that has to cut the spur: where it reaches the full depth, or at its far end
        let reach = pts.iter().position(|p| p[2] >= cap);
        let end = match reach {
            Some(0) => continue,
            Some(j) => {
                let (p, q) = (pts[j - 1], pts[j]);
                let t = (cap - p[2]) / (q[2] - p[2]);
                [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1]), cap]
            }
            None => pts[pts.len() - 1],
        };
        let upto = reach.unwrap_or(pts.len());
        // past the full depth the spur must stay there, or its rest is a part of the axis of its own
        if reach.is_some() && pts[upto..].iter().any(|p| p[2] < cap) {
            continue;
        }
        if reach.is_none() && left[far] <= 1 {
            continue;
        }
        let stands = pts[..upto]
            .iter()
            .enumerate()
            .map(|(j, &p)| {
                dist(xy(p), xy(end)) + p[2] + if j == 0 { slack[n] } else { 0.0 } - end[2]
            })
            .fold(0.0, f64::max);
        if stands > spur {
            continue;
        }
        gone[i] = true;
        left[n] = 0;
        left[far] -= 1;
        if reach.is_none() {
            slack[far] = slack[far].max(stands);
        }
        if left[far] == 1 {
            queue.push(far);
        }
    }
    let mut keep = gone.iter().map(|g| !g);
    edges.retain(|_| keep.next().unwrap_or(true));
}

/// The edges joined end to end into as few chains as the axis allows.
fn join(edges: Vec<Edge>, nodes: usize) -> Vec<Chain> {
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); nodes];
    for (i, e) in edges.iter().enumerate() {
        at[e.a].push(i);
        at[e.b].push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    // start at the tips, so that a branch is one chain from its tip
    let mut order: Vec<usize> = (0..edges.len()).collect();
    order.sort_by_key(|&i| at[edges[i].a].len().min(at[edges[i].b].len()));
    for first in order {
        if used[first] {
            continue;
        }
        used[first] = true;
        let e = &edges[first];
        let mut chain: Chain = e.pts.clone();
        let (mut head, mut tail) = (e.a, e.b);
        if at[tail].len() == 1 && at[head].len() != 1 {
            chain.reverse();
            std::mem::swap(&mut head, &mut tail);
        }
        for grow_tail in [true, false] {
            loop {
                let node = if grow_tail { tail } else { head };
                let Some(&next) = at[node].iter().find(|&&i| !used[i]) else {
                    break;
                };
                used[next] = true;
                let e = &edges[next];
                let forward = e.a == node;
                let other = if forward { e.b } else { e.a };
                let pts: Chain = if forward {
                    e.pts.clone()
                } else {
                    e.pts.iter().rev().copied().collect()
                };
                if grow_tail {
                    chain.extend(pts.into_iter().skip(1));
                    tail = other;
                } else {
                    let mut pts: Chain = pts.into_iter().rev().collect();
                    pts.pop();
                    pts.extend(chain);
                    chain = pts;
                    head = other;
                }
            }
        }
        out.push(chain);
    }
    out
}

/// The parts of `chain` with a clearance from `lo` to `top`, cut where it crosses either.
fn clip(chain: &[[f64; 3]], lo: f64, top: f64, out: &mut Vec<Chain>) {
    let ok = |p: &[f64; 3]| p[2] >= lo && p[2] <= top;
    let cross = |p: [f64; 3], q: [f64; 3]| {
        let level = if p[2] < lo || q[2] < lo { lo } else { top };
        let t = ((level - p[2]) / (q[2] - p[2])).clamp(0.0, 1.0);
        [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1]), level]
    };
    let mut run: Chain = Vec::new();
    for (i, p) in chain.iter().enumerate() {
        if ok(p) {
            if run.is_empty() && i > 0 {
                run.push(cross(chain[i - 1], *p));
            }
            run.push(*p);
        } else if !run.is_empty() {
            run.push(cross(chain[i - 1], *p));
            out.push(std::mem::take(&mut run));
        } else if i > 0 && (chain[i - 1][2] < lo) != (p[2] < lo) {
            // from below the range to above it within one step: the piece between is still part of the axis
            let a = [chain[i - 1], *p];
            let (below, above) = if a[0][2] < lo {
                (a[0], a[1])
            } else {
                (a[1], a[0])
            };
            let at = |level: f64| {
                let t = (level - below[2]) / (above[2] - below[2]);
                [
                    below[0] + t * (above[0] - below[0]),
                    below[1] + t * (above[1] - below[1]),
                    level,
                ]
            };
            out.push(vec![at(lo), at(top)]);
        }
    }
    if run.len() > 1 || (run.len() == 1 && chain.len() == 1) {
        out.push(run);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::geom::S;

    fn ring(pts: &[[f64; 2]]) -> Path {
        pts.iter()
            .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
            .collect()
    }

    fn axis(region: &[Path], cap: f64) -> Vec<Chain> {
        let walls = Boundary::new(region);
        chains(region, &walls, 0.0, cap, 0.05, 0.002, &Cancel::default())
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_square_has_a_crease_from_every_corner_to_the_full_depth() {
        let square = vec![ring(&[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]])];
        let got = axis(&square, 2.0);
        assert_eq!(got.len(), 4, "{got:?}");
        for chain in got {
            let (a, b) = (chain[0], chain[chain.len() - 1]);
            let (tip, foot) = if a[2] < b[2] { (a, b) } else { (b, a) };
            assert!(tip[2].abs() < 1e-9, "starts at the corner: {tip:?}");
            assert!(
                (foot[2] - 2.05).abs() < 1e-9,
                "ends past the full depth: {foot:?}"
            );
            // on the diagonal, as far from both walls
            let from_corner = [tip[0].min(20.0 - tip[0]), tip[1].min(20.0 - tip[1])];
            assert!(from_corner[0].abs() < 1e-9 && from_corner[1].abs() < 1e-9);
            let d = [(foot[0] - tip[0]).abs(), (foot[1] - tip[1]).abs()];
            assert!(
                (d[0] - 2.05).abs() < 1e-6 && (d[1] - 2.05).abs() < 1e-6,
                "{foot:?}"
            );
        }
    }

    #[test]
    fn a_narrow_stroke_keeps_its_centre_line() {
        let stroke = vec![ring(&[[0.0, 0.0], [30.0, 0.0], [30.0, 2.0], [0.0, 2.0]])];
        let got = axis(&stroke, 5.0);
        let length: f64 = got
            .iter()
            .flat_map(|c| c.windows(2))
            .map(|w| dist(xy(w[0]), xy(w[1])))
            .sum();
        // 28 mm of centre line and four creases of a square root of two
        assert!(
            (length - (28.0 + 4.0 * 2f64.sqrt())).abs() < 1e-6,
            "{length}"
        );
        assert!(got.iter().flatten().all(|p| p[2] <= 1.0 + 1e-9));
    }

    #[test]
    fn a_circle_keeps_no_spur_at_its_vertices() {
        let n = 180;
        let circle: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / n as f64;
                [10.0 + 6.0 * a.cos(), 10.0 + 6.0 * a.sin()]
            })
            .collect();
        // a cap below the radius: the floor's edge cuts all of the wall
        assert!(axis(&[ring(&circle)], 2.0).is_empty());
        // a cap above it: all that is left is at the centre
        let got = axis(&[ring(&circle)], 8.0);
        assert!(!got.is_empty());
        for p in got.iter().flatten() {
            assert!(dist(xy(*p), [10.0, 10.0]) < 0.01 || p[2] > 5.9, "{p:?}");
        }
    }
}
