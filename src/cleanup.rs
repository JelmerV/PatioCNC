//! Drawing cleanup for imported files: join paths that were drawn as separate pieces, drop duplicate
//! and degenerate shapes, and find the open contours that would stop a pocket from being cut.
use crate::model::{LoopData, ProjectData};
use crate::shapes::S;
use std::collections::HashMap;

mod join;
pub(crate) use join::{can_close, joined_segments};

type P = [f64; 2];

fn pts(l: &LoopData) -> Vec<P> {
    l.pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
        .collect()
}
fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A plain polyline that cleanup may change: not a rectangle, circle, ellipse or drill point, and not a curve (native
/// curves CV4a: Simplify leaves a curved shape as drawn, rather than make a polyline of it; Join takes curves as curves,
/// see [`join`]).
fn plain(l: &LoopData) -> bool {
    l.pt.is_none()
        && l.rc.is_none()
        && l.el.is_none()
        && !crate::shapes::is_circle(l)
        && !l.is_native()
}

/// Open paths (with at least two points) that are not drill points.
pub fn is_open_path(l: &LoopData) -> bool {
    l.pt.is_none() && !l.closed() && l.pts.len() >= 4
}

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Report {
    /// Open pieces that were merged into longer paths (counting each piece that disappeared).
    pub joined: usize,
    /// Paths that ended up closed.
    pub closed: usize,
    pub duplicates: usize,
    pub tiny: usize,
    /// Open contours left afterwards.
    pub open_left: usize,
    /// Curve shapes Join removed into a polyline (indices in the old list): a curve whose end met a polyline's. A curve
    /// in the first piece's place, made a polyline, is not listed: the edit replaces it, which names it already.
    pub to_polyline: Vec<usize>,
    /// The shapes that were joined into another one, each with that shape (both indices in the old list).
    pub into: Vec<(usize, usize)>,
    /// The shapes that were drawn twice and are gone, each with the same shape that stays. That one is as it was and may be outside
    /// the scope. A removed shape in neither list was tiny: nothing is left of it.
    pub copies: Vec<(usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub join: bool,
    pub duplicates: bool,
    pub tiny: bool,
    pub tol: f64,
}

/// The loose ends of the open paths among `loops`: `(shape index, first or last point, position, joinable)`,
/// where `joinable` means another open end lies within `tol` of it (so Join would connect them).
pub fn loose_ends(loops: &[LoopData], tol: f64) -> Vec<(usize, bool, P, bool)> {
    let mut ends: Vec<(usize, bool, P)> = Vec::new();
    for (i, l) in loops.iter().enumerate() {
        if !is_open_path(l) {
            continue;
        }
        let v = pts(l);
        ends.push((i, false, v[0]));
        ends.push((i, true, v[v.len() - 1]));
    }
    ends.iter()
        .enumerate()
        .map(|(k, &(i, last, p))| {
            let join = ends.iter().enumerate().any(|(m, &(j, jl, q))| {
                m != k
                    && loops[i].ops == loops[j].ops
                    && (i != j || (last != jl && join::can_close(loops[i].pts.len() / 2)))
                    && dist(p, q) <= tol
            });
            (i, last, p, join)
        })
        .collect()
}

/// Whether Join would do anything with some shapes: what `why::join` asks before the command runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meeting {
    /// Two ends meet, so at least one join or closed path comes of it.
    Joins,
    /// Ends meet, but only of paths that are not cut alike (`ProjectData::cut_alike`): Join leaves those apart.
    OtherOperations,
    /// Ends meet, but one path has copies in a live array that the other has not.
    LiveArray,
    /// Open paths, and no two ends within the tolerance.
    Apart,
    /// No open path Join may take.
    NoOpenPath,
}

/// What Join would find among `loops`, with ends up to `tol` mm apart. Sorted by x and swept, so a large selection stays
/// cheap enough to ask every frame a menu is open.
pub fn meeting(d: &ProjectData, loops: &[&LoopData], tol: f64) -> Meeting {
    let open: Vec<&LoopData> = (loops.iter().copied())
        .filter(|l| join::joinable(l))
        .collect();
    if open.is_empty() {
        return Meeting::NoOpenPath;
    }
    let mut ends: Vec<(P, usize)> = Vec::with_capacity(open.len() * 2);
    for (i, l) in open.iter().enumerate() {
        let (head, tail) = join::ends(l);
        ends.push((head, i));
        ends.push((tail, i));
    }
    ends.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let mut found = Meeting::Apart;
    for (k, &(p, i)) in ends.iter().enumerate() {
        for &(q, j) in ends[k + 1..].iter().take_while(|e| e.0[0] - p[0] <= tol) {
            if dist(p, q) > tol {
                continue;
            }
            if i == j && !join::can_close(open[i].pts.len() / 2) {
                continue;
            }
            if i == j || open[i].arr == open[j].arr && d.cut_by(open[i]) == d.cut_by(open[j]) {
                return Meeting::Joins;
            }
            found = if open[i].arr == open[j].arr {
                Meeting::OtherOperations
            } else {
                Meeting::LiveArray
            };
        }
    }
    found
}

/// Number of open contours among `loops`.
pub fn open_count(loops: &[LoopData]) -> usize {
    loops.iter().filter(|l| is_open_path(l)).count()
}

/// Simplify: drops the points of the plain outlines in `scope` that a straight line between their neighbours would stay within `tol` mm of
/// (Douglas-Peucker). The ends of an open path and every corner that matters stay where they are. Returns how many points were removed.
/// Rectangles, circles, ellipses and drill points are left alone.
pub fn simplify(
    loops: &mut [LoopData],
    scope: &std::collections::BTreeSet<usize>,
    tol: f64,
) -> usize {
    let mut removed = 0;
    for &i in scope {
        let Some(l) = loops.get_mut(i) else { continue };
        let closed = l.closed();
        // a curve shape of straight lines, which is what the Line tool draws, stays one
        let nodes = (l.primitive().is_none()).then(|| crate::shapes::line_nodes(l));
        let nodes = nodes.flatten();
        let curve = nodes.is_some();
        if !plain(l) && !curve {
            continue;
        }
        let v = nodes.unwrap_or_else(|| pts(l));
        let n = v.len();
        if n < if closed { 4 } else { 3 } {
            continue;
        }
        let keep = thin(&v, closed, tol);
        let k = keep.iter().filter(|&&b| b).count();
        if k < n && k >= if closed { 3 } else { 2 } {
            if curve {
                let kept: Vec<P> = v.iter().zip(&keep).filter(|k| *k.1).map(|k| *k.0).collect();
                if crate::shapes::set_line_nodes(l, &kept) {
                    removed += n - k;
                }
                continue;
            }
            let stay: Vec<usize> = (0..n).filter(|&k| keep[k]).collect();
            l.pts.keep(&stay);
            removed += n - k;
        }
    }
    removed
}

/// Which points of a polyline stay, so that no dropped point is more than `tol` from the line that replaces it.
fn thin(v: &[P], closed: bool, tol: f64) -> Vec<bool> {
    let n = v.len();
    let mut keep = vec![false; n];
    let seg = |a: usize, b: usize, keep: &mut Vec<bool>| {
        // iterative, so a long outline cannot overflow the stack
        let mut stack = vec![(a, b)];
        while let Some((a, b)) = stack.pop() {
            if b <= a + 1 {
                continue;
            }
            let (pa, pb) = (v[a % n], v[b % n]);
            let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
            let l = dx.hypot(dy);
            let mut worst = (0.0_f64, 0usize);
            for i in a + 1..b {
                let q = v[i % n];
                let d = if l < 1e-12 {
                    dist(pa, q)
                } else {
                    ((q[0] - pa[0]) * dy - (q[1] - pa[1]) * dx).abs() / l
                };
                if d > worst.0 {
                    worst = (d, i);
                }
            }
            if worst.0 > tol {
                keep[worst.1 % n] = true;
                stack.push((a, worst.1));
                stack.push((worst.1, b));
            }
        }
    };
    if closed {
        // split the ring at point 0 and the point farthest from it, and thin both halves
        let far = (1..n)
            .max_by(|&a, &b| dist(v[0], v[a]).total_cmp(&dist(v[0], v[b])))
            .unwrap_or(1);
        keep[0] = true;
        keep[far] = true;
        seg(0, far, &mut keep);
        seg(far, n, &mut keep);
    } else {
        keep[0] = true;
        keep[n - 1] = true;
        seg(0, n - 1, &mut keep);
    }
    keep
}

fn key(l: &LoopData) -> Vec<i64> {
    let n = l.pts.len() / 2;
    let p: Vec<[i64; 2]> = l.pts.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
    let flat = |v: &[[i64; 2]]| v.iter().flat_map(|q| [q[0], q[1]]).collect::<Vec<i64>>();
    let rev: Vec<[i64; 2]> = p.iter().rev().copied().collect();
    if l.closed() && n > 0 {
        // the same outline whichever point it starts at and whichever way it runs
        let norm = |v: &[[i64; 2]]| {
            let k = (0..v.len()).min_by_key(|&i| v[i]).unwrap_or(0);
            let r: Vec<[i64; 2]> = v[k..].iter().chain(v[..k].iter()).copied().collect();
            flat(&r)
        };
        let (a, b) = (norm(&p), norm(&rev));
        let mut k = vec![1];
        k.extend(if a <= b { a } else { b });
        k
    } else {
        let (a, b) = (flat(&p), flat(&rev));
        let mut k = vec![0];
        k.extend(if a <= b { a } else { b });
        k
    }
}

fn outline_length(l: &LoopData) -> f64 {
    let v = pts(l);
    let mut t: f64 = v.windows(2).map(|w| dist(w[0], w[1])).sum();
    if l.closed() && v.len() > 1 {
        t += dist(v[v.len() - 1], v[0]);
    }
    t
}

/// Cleans the shapes whose indices are in `scope` (all of them when `None`). Returns the new list of shapes and the
/// indices (in the old list) of the shapes that are gone, for fixing up references such as holding tabs. Two shapes linked to
/// different operations stay two; in a project with layers or live arrays, use [`clean_alike`].
pub fn clean(
    loops: &[LoopData],
    scope: Option<&std::collections::BTreeSet<usize>>,
    o: Options,
) -> (Vec<LoopData>, Vec<usize>, Report) {
    let mut seen = std::collections::HashMap::new();
    let alike: Vec<usize> = (loops.iter())
        .map(|l| {
            let next = seen.len();
            *seen.entry(&l.ops).or_insert(next)
        })
        .collect();
    clean_alike(loops, &alike, &[], scope, o)
}

/// [`clean`] in which two shapes only become one when they have the same number in `alike` (`ProjectData::cut_alike`).
/// `not_cut`: the shapes in a group that is not cut (none when empty), which are no duplicates of the others.
pub fn clean_alike(
    loops: &[LoopData],
    alike: &[usize],
    not_cut: &[bool],
    scope: Option<&std::collections::BTreeSet<usize>>,
    o: Options,
) -> (Vec<LoopData>, Vec<usize>, Report) {
    let n = loops.len();
    let in_scope = |i: usize| scope.is_none_or(|s| s.contains(&i));
    let mut out: Vec<Option<LoopData>> = loops.iter().cloned().map(Some).collect();
    let mut report = Report::default();

    // degenerate shapes: no length at all (or shorter than the tolerance), and repeated points
    if o.tiny {
        for i in 0..n {
            if !in_scope(i) {
                continue;
            }
            let Some(l) = out[i].as_mut() else { continue };
            if l.pt.is_some() {
                continue;
            }
            if plain(l) {
                // drop points that sit on top of the previous one
                let v = pts(l);
                let mut keep: Vec<usize> = Vec::with_capacity(v.len());
                for (k, q) in v.iter().enumerate() {
                    if keep.last().is_none_or(|&p| dist(v[p], *q) > 1e-6) {
                        keep.push(k);
                    }
                }
                if l.closed() && keep.len() > 1 && dist(v[keep[0]], v[keep[keep.len() - 1]]) <= 1e-6
                {
                    keep.pop();
                }
                if keep.len() * 2 != l.pts.len() {
                    l.pts.keep(&keep);
                }
            }
            let degenerate = l.pts.len() < 4
                || (l.closed() && l.pts.len() < 6)
                || outline_length(l) < o.tol.max(1e-6);
            if degenerate {
                out[i] = None;
                report.tiny += 1;
            }
        }
    }

    // the same shape drawn twice: the later copy goes
    // (two of which one is not cut both stay, and are not joined to each other either)
    let mut both = std::collections::BTreeSet::new();
    if o.duplicates {
        let mut seen: HashMap<(Vec<i64>, usize), [Option<usize>; 2]> = HashMap::new();
        for i in 0..n {
            let Some(l) = out[i].as_ref() else { continue };
            if l.pt.is_some() || l.pts.is_empty() {
                continue;
            }
            let there = seen.entry((key(l), alike[i])).or_default();
            let first = *there[usize::from(not_cut.get(i) == Some(&true))].get_or_insert(i);
            if let [Some(a), Some(b)] = *there {
                both.extend([a, b]);
            }
            if first != i && in_scope(i) {
                out[i] = None;
                report.duplicates += 1;
                report.copies.push((i, first));
            }
        }
    }

    // join open paths whose ends meet, curves as curves
    if o.join {
        let ids: Vec<usize> = (0..n)
            .filter(|&i| in_scope(i) && out[i].as_ref().is_some_and(join::joinable))
            .filter(|i| !both.contains(i))
            .collect();
        join::join(loops, alike, &mut out, &ids, o, &mut report);
    }

    // a copy of a path that was joined into another went there with it
    let joined: HashMap<usize, usize> = report.into.iter().copied().collect();
    let (gone, stays): (Vec<_>, _) =
        (report.copies.iter()).partition(|(_, first)| joined.contains_key(first));
    report.copies = stays;
    (report.into).extend(gone.iter().map(|(i, first)| (*i, joined[first])));
    let removed: Vec<usize> = (0..n).filter(|&i| out[i].is_none()).collect();
    let res: Vec<LoopData> = out.into_iter().flatten().collect();
    report.open_left = res.iter().filter(|l| is_open_path(l)).count();
    (res, removed, report)
}

#[cfg(test)]
mod tests {
    #[test]
    fn simplify_drops_points_on_straight_runs_but_keeps_corners_and_ends() {
        use std::collections::BTreeSet;
        // a closed square with five extra points on each side, and an open wiggle
        let mut sq: Vec<crate::model::LoopData> =
            vec![crate::shapes::new_rect([0.0, 0.0], [1.0, 1.0], 0.0, None)];
        sq[0].rc = None;
        sq[0].c = 1;
        let side = |a: [f64; 2], b: [f64; 2]| {
            (0..10).map(move |i| {
                let f = i as f64 / 10.0;
                [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
            })
        };
        let ring: Vec<[f64; 2]> = side([0.0, 0.0], [40.0, 0.0])
            .chain(side([40.0, 0.0], [40.0, 40.0]))
            .chain(side([40.0, 40.0], [0.0, 40.0]))
            .chain(side([0.0, 40.0], [0.0, 0.0]))
            .collect();
        sq[0].pts = Points::new(
            ring.iter()
                .flat_map(|q| [(q[0] * 1000.0) as i64, (q[1] * 1000.0) as i64])
                .collect(),
        );
        let n = super::simplify(&mut sq, &BTreeSet::from([0]), 0.01);
        assert_eq!(n, 36, "only the four corners stay");
        assert_eq!(sq[0].pts.len(), 8);
        // an open line keeps its ends, a gentle bend inside the tolerance goes
        let mut line = vec![crate::shapes::new_poly(
            &[[0.0, 0.0], [5.0, 0.004], [10.0, 0.0], [10.0, 10.0]],
            false,
            None,
        )
        .unwrap()];
        let n = super::simplify(&mut line, &BTreeSet::from([0]), 0.01);
        assert_eq!(n, 1);
        assert_eq!(
            (
                line[0].pts[0],
                line[0].pts[1],
                line[0].pts[line[0].pts.len() - 2],
                line[0].pts[line[0].pts.len() - 1]
            ),
            (0, 0, 10000, 10000)
        );
        // a rectangle is left as it is
        let mut r = vec![crate::shapes::new_rect([0.0, 0.0], [10.0, 5.0], 0.0, None)];
        assert_eq!(super::simplify(&mut r, &BTreeSet::from([0]), 1.0), 0);
    }

    use super::*;
    use crate::model::Points;
    use crate::shapes::{new_poly, new_rect};

    fn line(a: P, b: P) -> LoopData {
        new_poly(&[a, b], false, None).unwrap()
    }
    fn opts(tol: f64) -> Options {
        Options {
            join: true,
            duplicates: true,
            tiny: true,
            tol,
        }
    }

    #[test]
    fn four_lines_become_a_closed_rectangle() {
        // drawn in a jumble, with 0.02 mm gaps and one piece reversed
        let l = vec![
            line([0.0, 0.0], [50.0, 0.0]),
            line([50.02, 0.0], [50.0, 30.0]),
            line([0.0, 30.0], [50.0, 30.01]),
            line([0.01, 30.0], [0.0, 0.0]),
        ];
        assert_eq!(open_count(&l), 4);
        let (r, removed, rep) = clean(&l, None, opts(0.1));
        assert_eq!(r.len(), 1, "{:?}", rep);
        assert!(r[0].closed());
        assert_eq!(removed.len(), 3);
        assert_eq!((rep.joined, rep.closed, rep.open_left), (3, 1, 0));
        // 4 corners
        assert_eq!(r[0].pts.len() / 2, 4, "{:?}", pts(&r[0]));
    }

    #[test]
    fn gaps_wider_than_the_tolerance_stay_open() {
        let l = vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([10.5, 0.0], [20.0, 0.0]),
        ];
        let (r, _, rep) = clean(&l, None, opts(0.1));
        assert_eq!(r.len(), 2);
        assert_eq!(rep.open_left, 2);
        // with a wider tolerance they join into one path
        let (r, _, rep) = clean(&l, None, opts(1.0));
        assert_eq!(r.len(), 1);
        assert_eq!(rep.open_left, 1);
        assert_eq!(r[0].pts.len() / 2, 3); // the two ends within the tolerance are one point
    }

    #[test]
    fn duplicates_and_degenerate_shapes_go() {
        let rect = new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None);
        let mut again = rect.clone();
        // same outline, started elsewhere and run backwards
        let mut v = pts(&again);
        v.rotate_left(2);
        v.reverse();
        again.pts = Points::new(
            v.iter()
                .flat_map(|q| [(q[0] * S).round() as i64, (q[1] * S).round() as i64])
                .collect(),
        );
        let mut dot = line([5.0, 5.0], [6.0, 5.0]);
        dot.pts = Points::new(vec![5000, 5000, 5000, 5000]);
        let l = vec![
            rect,
            again,
            dot,
            line([0.0, 20.0], [10.0, 20.0]),
            line([10.0, 20.0], [0.0, 20.0]),
        ];
        let (r, removed, rep) = clean(&l, None, opts(0.05));
        assert_eq!((rep.duplicates, rep.tiny), (2, 1), "{:?}", rep);
        assert_eq!(r.len(), 2);
        assert_eq!(removed, vec![1, 2, 4]);
    }

    #[test]
    fn loose_ends_tell_joinable_from_lost() {
        let l = vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([10.05, 0.0], [10.0, 10.0]),
            new_rect([50.0, 50.0], [60.0, 60.0], 0.0, None),
        ];
        let e = loose_ends(&l, 0.1);
        assert_eq!(e.len(), 4); // closed shapes have no ends
        let joinable = e.iter().filter(|x| x.3).count();
        assert_eq!(joinable, 2);
    }

    #[test]
    fn scope_limits_the_cleanup() {
        let l = vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([10.0, 0.0], [10.0, 10.0]),
            line([100.0, 0.0], [110.0, 0.0]),
            line([110.0, 0.0], [110.0, 10.0]),
        ];
        let scope: std::collections::BTreeSet<usize> = [0usize, 1].into_iter().collect();
        let (r, removed, _) = clean(&l, Some(&scope), opts(0.1));
        assert_eq!(r.len(), 3);
        assert_eq!(removed, vec![1]);
    }
}
