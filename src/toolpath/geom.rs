//! Shared geometry helpers for toolpath generation (offsets, thinning, polylines, nearest points and component grouping).
use crate::clip::{self, Path};

pub(super) const S: f64 = 1000.0;

/// Offset without cleaning. To offset a ring again and again (pocket rings), use [`off_lean`]: thinning at the 0.02 mm of
/// [`clean_paths`] would add up over the rings, but the raw points pile up and slow every further offset.
pub(super) fn off_raw(region: &[Path], d: f64) -> Vec<Path> {
    clip::offset(region, d, S * 0.01)
}
/// Points closer than this (0.5 µm, half a unit of the integer grid) to the chord that replaces them are dropped by [`off_lean`].
pub(super) const LEAN_TOL: f64 = S * 0.0005;
/// [`off_raw`] of a ring first thinned to [`LEAN_TOL`]. A raw offset leaves runs of near-collinear points a few microns apart,
/// and each further offset adds more; the engine outlines every edge with a band as wide as the distance, so its time grows
/// with the points times the distance over the edge length. Chained over the rings of a pocket on a smooth curve (a
/// 1500-point ellipse) the rings grew to 5000 points and an offset took 80 ms against 0.2 ms thinned; the raw chain also left
/// zero-area sliver rings. Thinning does not add up the way a reader might fear: each raw offset rounds a little inward, and
/// against the true erosion (one offset of the shape by the whole distance) the thinned chain stays closer than the raw one
/// (0.033 mm against 0.042 mm after 45 rings). The `adaptive-ellipse`, `pocket-ellipse` and `trochoidal-ellipse` fixtures of
/// `examples/bench_baseline.rs` measure it.
pub(super) fn off_lean(region: &[Path], d: f64) -> Vec<Path> {
    off_raw(&clip::thin(region, LEAN_TOL), d)
}
// Thinned to 0.02 mm of the true offset with Douglas-Peucker (judging each vertex by its current neighbours lets the error add up: chords
// 0.23 mm inside a large ellipse, so the tool cut into the part).
pub(super) fn clean_paths(o: &[Path]) -> Vec<Path> {
    clip::thin(o, S * 0.02)
}

/// How a wall is offset and thinned for an operation (CV3c). Legacy: [`off_raw`]'s 0.01 mm round joins and [`clean_paths`]'
/// 0.02 mm thinning, as always. For an operation that cuts native shapes, the kernel share `k` of the job accuracy (mm): the
/// joins and the thinning each get half of what the µm grid leaves of it (`QUANT_ERR_MM`), so the three together stay within
/// `k`; never finer than [`LEAN_TOL`] (at the smallest job accuracy that floor takes the three a little over `k`, 0.0017
/// against 0.00125 mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Kernel {
    /// Round-join tolerance, µm.
    join: f64,
    /// Thinning tolerance, µm.
    thin: f64,
}

impl Kernel {
    pub(super) fn of(kern: Option<f64>) -> Self {
        match kern {
            None => Kernel {
                join: S * 0.01,
                thin: S * 0.02,
            },
            Some(k) => {
                let half = (S * (k - crate::curve::QUANT_ERR_MM) / 2.0).max(LEAN_TOL);
                Kernel {
                    join: half,
                    thin: half,
                }
            }
        }
    }
    /// [`off_raw`] with these joins.
    pub(super) fn off_raw(&self, region: &[Path], d: f64) -> Vec<Path> {
        clip::offset(region, d, self.join)
    }
    /// [`clean_paths`] at this thinning.
    pub(super) fn clean(&self, o: &[Path]) -> Vec<Path> {
        clip::thin(o, self.thin)
    }
    /// An offset by `d` (µm) with these joins, thinned at this thinning.
    pub(super) fn off(&self, region: &[Path], d: f64) -> Vec<Path> {
        self.clean(&self.off_raw(region, d))
    }
}

pub(super) fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// The order in which to visit places so that each next one is the nearest to where the tool is (nearest neighbour). Returns indices.
pub(super) fn nearest_order(starts: &[[f64; 2]], from: [f64; 2]) -> Vec<usize> {
    let mut left: Vec<usize> = (0..starts.len()).collect();
    let (mut out, mut at) = (Vec::with_capacity(starts.len()), from);
    while !left.is_empty() {
        let k = (0..left.len())
            .min_by(|&a, &b| {
                dist2(starts[left[a]], at)
                    .partial_cmp(&dist2(starts[left[b]], at))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap();
        let i = left.remove(k);
        at = starts[i];
        out.push(i);
    }
    out
}

/// Which separate piece of the region each point lies in: the smallest region path that contains it (so rings of an island inside a hole
/// belong to the island, rings around a hole belong to the outline).
pub(super) fn component_of(region: &[Path], pts: &[[f64; 2]]) -> Vec<usize> {
    let mut by_size: Vec<usize> = (0..region.len()).collect();
    by_size.sort_by(|&a, &b| {
        clip::area(&region[a])
            .abs()
            .partial_cmp(&clip::area(&region[b]).abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    pts.iter()
        .map(|p| {
            by_size
                .iter()
                .copied()
                .find(|&i| inside_eo(std::slice::from_ref(&region[i]), p[0], p[1]))
                .unwrap_or(usize::MAX)
        })
        .collect()
}

/// Groups of consecutive indices that share a component, each group in its original order, groups in order of first appearance.
pub(super) fn group_by_component(comp: &[usize]) -> Vec<Vec<usize>> {
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for (i, &c) in comp.iter().enumerate() {
        match groups.iter_mut().find(|g| g.0 == c) {
            Some(g) => g.1.push(i),
            None => groups.push((c, vec![i])),
        }
    }
    groups.into_iter().map(|g| g.1).collect()
}

/// The points (mm) a path is cut along, a closed one back to its first point. `rev`: a closed path the other way round, from the same
/// first point (where the wall starts, or the start point someone placed).
pub(super) fn path_f(p: &Path, rev: bool, closed: bool) -> Vec<[f64; 2]> {
    let mut v: Vec<[f64; 2]> = p
        .iter()
        .map(|q| [q[0] as f64 / S, q[1] as f64 / S])
        .collect();
    if rev && closed {
        v[1..].reverse();
    }
    if closed {
        let a = v[0];
        v.push(a);
    }
    v
}

/// Point and direction at distance `s` along a polyline.
pub(super) fn point_at(pts: &[[f64; 2]], s: f64) -> Option<([f64; 2], [f64; 2])> {
    let mut cum = 0.0;
    for i in 1..pts.len() {
        let (a, b) = (pts[i - 1], pts[i]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        if l > 0.0 && cum + l >= s - 1e-9 {
            let u = ((s - cum) / l).clamp(0.0, 1.0);
            return Some((
                [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u],
                [(b[0] - a[0]) / l, (b[1] - a[1]) / l],
            ));
        }
        cum += l;
    }
    None
}

/// Even-odd test of a point (mm) against a set of closed paths.
pub(crate) fn inside_eo(paths: &[Path], x: f64, y: f64) -> bool {
    let (xi, yi) = (x * S, y * S);
    let mut c = false;
    for p in paths {
        let n = p.len();
        if n < 3 {
            continue;
        }
        let mut j = n - 1;
        for i in 0..n {
            let (a, b) = (
                [p[i][0] as f64, p[i][1] as f64],
                [p[j][0] as f64, p[j][1] as f64],
            );
            if (a[1] > yi) != (b[1] > yi) && xi < a[0] + (yi - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
            {
                c = !c;
            }
            j = i;
        }
    }
    c
}

/// A closed path (last point = first) started at the middle of its longest edge instead.
pub(super) fn start_mid_edge(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = pts.len() - 1;
    let long = (0..n)
        .max_by(|&i, &j| {
            let l = |k: usize| (pts[k + 1][0] - pts[k][0]).hypot(pts[k + 1][1] - pts[k][1]);
            l(i).total_cmp(&l(j))
        })
        .unwrap_or(0);
    let m = [
        (pts[long][0] + pts[long + 1][0]) / 2.0,
        (pts[long][1] + pts[long + 1][1]) / 2.0,
    ];
    let mut v = vec![m];
    v.extend((1..=n).map(|k| pts[(long + k) % n]));
    v.push(m);
    v
}

/// The point of a closed path (last point = first) nearest to `p`, with the number of the edge it lies on.
pub(super) fn nearest_on_ring(pts: &[[f64; 2]], p: [f64; 2]) -> ([f64; 2], usize, f64) {
    let mut best = (pts[0], 0, f64::INFINITY);
    for (i, w) in pts.windows(2).enumerate() {
        let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 {
            (((p[0] - w[0][0]) * dx + (p[1] - w[0][1]) * dy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = [w[0][0] + dx * t, w[0][1] + dy * t];
        let d = dist2(p, q).sqrt();
        if d < best.2 {
            best = (q, i, d);
        }
    }
    best
}

/// A closed path started at `q`, a point on its edge number `seg`.
pub(super) fn ring_from(pts: &[[f64; 2]], seg: usize, q: [f64; 2]) -> Vec<[f64; 2]> {
    let n = pts.len() - 1;
    let mut v = vec![q];
    for k in 1..=n {
        v.push(pts[(seg + k) % n]);
    }
    v.push(q);
    v
}

/// The separate shapes of a region: each outer outline with the holes in it.
pub(super) fn separate(region: &[Path]) -> Vec<Vec<Path>> {
    let (outer, holes): (Vec<&Path>, Vec<&Path>) = region.iter().partition(|p| clip::area(p) > 0.0);
    let mut shapes: Vec<Vec<Path>> = outer.into_iter().map(|p| vec![p.clone()]).collect();
    // the smallest first: a hole belongs to the innermost outline round it
    shapes.sort_by(|a, b| clip::area(&a[0]).total_cmp(&clip::area(&b[0])));
    for h in holes {
        let [x, y] = h[0].map(|v| v as f64 / S);
        let own = shapes.iter_mut().find(|s| inside_eo(&s[..1], x, y));
        if let Some(s) = own {
            s.push(h.clone());
        }
    }
    shapes
}

/// How wide the shape is where it is widest, up to `max_dia`: the biggest tool diameter that fits in it anywhere, found by halving.
pub(super) fn widest_fit(region: &[Path], max_dia: f64) -> f64 {
    let (mut lo, mut hi) = (0.0_f64, max_dia / 2.0);
    for _ in 0..14 {
        let mid = (lo + hi) / 2.0;
        if off_raw(region, -mid * S).is_empty() {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    2.0 * lo
}

#[cfg(test)]
mod tests;
