//! The finishing lines over the surface, what the finishing ball leaves behind, and the detail pass over that.
use super::{Field, Footprint};

/// Simplify a profile (x, z) so that no point is further than `tol` (in z) from the straight line.
pub(crate) fn simplify(pts: &[(f64, f32)], tol: f32) -> Vec<usize> {
    let n = pts.len();
    if n < 3 {
        return (0..n).collect();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (xa, za, xb, zb) = (pts[a].0, pts[a].1, pts[b].0, pts[b].1);
        let (mut worst, mut wi) = (0f32, a);
        for k in a + 1..b {
            let t = if (xb - xa).abs() < 1e-12 {
                0.0
            } else {
                ((pts[k].0 - xa) / (xb - xa)) as f32
            };
            let d = (pts[k].1 - (za + (zb - za) * t)).abs();
            if d > worst {
                worst = d;
                wi = k;
            }
        }
        if worst > tol {
            keep[wi] = true;
            stack.push((a, wi));
            stack.push((wi, b));
        }
    }
    (0..n).filter(|&k| keep[k]).collect()
}

/// Finishing passes: straight lines along X, `step_cells` rows apart, the tool tip following the surface.
/// Each line is a list of (x, y, z) from left to right over the model and a margin of `margin` cells.
pub fn finish_lines(
    f: &Field,
    fp: &Footprint,
    margin: usize,
    step_cells: usize,
    tol: f32,
) -> Vec<Vec<[f64; 3]>> {
    let never = std::sync::atomic::AtomicBool::new(false);
    finish_lines_cancel(f, fp, margin, step_cells, tol, &never).unwrap_or_default()
}

/// Cancellable variant of [`finish_lines`]; returns `None` when `cancel` is set.
pub(crate) fn finish_lines_cancel(
    f: &Field,
    fp: &Footprint,
    margin: usize,
    step_cells: usize,
    tol: f32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Vec<Vec<[f64; 3]>>> {
    use std::sync::atomic::Ordering;
    let (i0, i1) = (
        f.pad as i64 - margin as i64,
        (f.nx - f.pad + margin) as i64 - 1,
    );
    let (j0, j1) = (
        f.pad as i64 - margin as i64,
        (f.ny - f.pad + margin) as i64 - 1,
    );
    // the rows first (always ending exactly on the last one), then each row's line on whichever core is free; the lines come back in order
    let mut rows = Vec::new();
    let mut j = j0;
    while j <= j1 {
        rows.push(j);
        if j == j1 {
            break;
        }
        // a step wider than the field (a huge typed step-over) goes straight to the last row
        j = j
            .saturating_add(i64::try_from(step_cells.max(1)).unwrap_or(i64::MAX))
            .min(j1);
    }
    use rayon::prelude::*;
    let out: Vec<Vec<[f64; 3]>> = rows
        .par_iter()
        .map(|&j| {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let prof: Vec<(f64, f32)> = (i0..=i1).map(|i| (f.x(i), f.tip(i, j, fp, 0.0))).collect();
            let keep = simplify(&prof, tol);
            keep.iter()
                .map(|&k| [prof[k].0, f.y(j), prof[k].1 as f64])
                .collect()
        })
        .collect();
    if cancel.load(Ordering::Relaxed) {
        None
    } else {
        Some(out)
    }
}

/// The finishing cuts nothing where the tool tip stays this close to the top of the stock (mm): the light parts of a picture and the
/// margin around it. With the tolerance of the lines (0.01 mm) at most 0.03 mm stays there, as in a Photo V-carve.
const TOP: f64 = 0.02;

/// The part of one finishing line (`line`, counted from 0) that a run follows, in the direction it is cut.
#[derive(Debug)]
pub(crate) struct Piece {
    pub line: usize,
    pub pts: Vec<[f64; 3]>,
}

/// The finishing lines as they are cut: back and forth without lifting, but only where they cut. Where the path would run along the
/// top of the stock for more than `gap` mm (over the end of one line and the start of the next too), it goes straight across instead,
/// which at the top cuts nothing; when that is more than `gap` as well, the tool lifts and a new run starts. A stretch that cuts keeps
/// one point of the top at each end, to come down from and go up to. No runs: nothing reaches below the top.
pub(crate) fn cut_runs(lines: &[Vec<[f64; 3]>], gap: f64) -> Vec<Vec<Piece>> {
    let mut path: Vec<(usize, [f64; 3])> = Vec::with_capacity(lines.iter().map(Vec::len).sum());
    for (li, line) in lines.iter().enumerate() {
        if li % 2 == 1 {
            path.extend(line.iter().rev().map(|&p| (li, p)));
        } else {
            path.extend(line.iter().map(|&p| (li, p)));
        }
    }
    let dist = |i: usize, j: usize| {
        let (a, b) = (path[i].1, path[j].1);
        (b[0] - a[0]).hypot(b[1] - a[1])
    };
    // the runs, each a list of stretches: the first and the last low point
    let mut runs: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut along = 0.0; // the way along the top since the last low point
    for k in 0..path.len() {
        if path[k].1[2] >= -TOP {
            if k > 0 && path[k - 1].1[2] >= -TOP {
                along += dist(k - 1, k);
            }
            continue;
        }
        match runs.last_mut() {
            Some(run) => match run.last_mut() {
                Some(stretch) if along <= gap => stretch.1 = k,
                Some(&mut (_, end)) if dist(end + 1, k - 1) <= gap => run.push((k, k)),
                _ => runs.push(vec![(k, k)]),
            },
            None => runs.push(vec![(k, k)]),
        }
        along = 0.0;
    }
    let pieces = |&(first, last): &(usize, usize)| {
        let mut pieces: Vec<Piece> = Vec::new();
        for &(line, p) in &path[first.saturating_sub(1)..(last + 2).min(path.len())] {
            match pieces.last_mut() {
                Some(piece) if piece.line == line => piece.pts.push(p),
                _ => pieces.push(Piece { line, pts: vec![p] }),
            }
        }
        pieces
    };
    runs.iter()
        .map(|run| run.iter().flat_map(pieces).collect())
        .collect()
}

/// Where a finishing ball leaves material it could not reach (a groove narrower than the ball, the tip of a needle, an inside corner):
/// for each cell of the model, whether more than `tol` mm of material stays above the surface. The ball runs with its tip at the lowest
/// height `tip` allows everywhere, so what is left at a point is the lowest of the ball's surfaces over it.
pub fn leftover_mask(f: &Field, big: &Footprint, margin: usize, tol: f32) -> Vec<bool> {
    let never = std::sync::atomic::AtomicBool::new(false);
    leftover_mask_cancel(f, big, margin, tol, &never).unwrap_or_default()
}

/// Cancellable variant of [`leftover_mask`]; returns `None` when `cancel` is set.
pub(crate) fn leftover_mask_cancel(
    f: &Field,
    big: &Footprint,
    margin: usize,
    tol: f32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Vec<bool>> {
    use rayon::prelude::*;
    use std::sync::atomic::Ordering;
    let (i0, i1) = (
        f.pad.saturating_sub(margin),
        (f.nx - f.pad + margin).min(f.nx),
    );
    let (j0, j1) = (
        f.pad.saturating_sub(margin),
        (f.ny - f.pad + margin).min(f.ny),
    );
    let (w, h) = (i1 - i0, j1 - j0);
    let mut tb = vec![0f32; w * h];
    tb.par_chunks_mut(w).enumerate().for_each(|(j, row)| {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        for (i, out) in row.iter_mut().enumerate() {
            *out = f.tip((i0 + i) as i64, (j0 + j) as i64, big, 0.0);
        }
    });
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let mut m = vec![false; f.nx * f.ny];
    let rows: Vec<usize> = (f.pad..f.ny - f.pad).collect();
    let res: Vec<Vec<bool>> = rows
        .par_iter()
        .map(|&j| {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            (f.pad..f.nx - f.pad)
                .map(|i| {
                    let mut env = f32::MAX;
                    for &(di, dj, rise) in &big.0 {
                        let (a, b) = (
                            i as i64 + di as i64 - i0 as i64,
                            j as i64 + dj as i64 - j0 as i64,
                        );
                        if a < 0 || b < 0 || a >= w as i64 || b >= h as i64 {
                            continue;
                        }
                        env = env.min(tb[b as usize * w + a as usize] + rise);
                    }
                    env < f32::MAX && env - f.z[j * f.nx + i] > tol
                })
                .collect()
        })
        .collect();
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    for (r, &j) in rows.iter().enumerate() {
        for (c, &v) in res[r].iter().enumerate() {
            m[j * f.nx + f.pad + c] = v;
        }
    }
    Some(m)
}

/// `mask` grown by `r` cells in every direction (a square, which is a little generous).
pub fn dilate(mask: &[bool], nx: usize, ny: usize, r: usize) -> Vec<bool> {
    let pass = |src: &[bool], horizontal: bool| -> Vec<bool> {
        let mut out = vec![false; nx * ny];
        let (len, lines) = if horizontal { (nx, ny) } else { (ny, nx) };
        for l in 0..lines {
            let at = |k: usize| if horizontal { l * nx + k } else { k * nx + l };
            let mut pre = vec![0u32; len + 1];
            for k in 0..len {
                pre[k + 1] = pre[k] + src[at(k)] as u32;
            }
            for k in 0..len {
                let (a, b) = (k.saturating_sub(r), (k + r + 1).min(len));
                out[at(k)] = pre[b] > pre[a];
            }
        }
        out
    };
    pass(&pass(mask, true), false)
}

/// The detail pass: lines along X, `step_cells` rows apart, only over the stretches of `need` (cells to finish), nearby stretches
/// joined. Each row gives its stretches left to right, each a list of (x, y, z) with the small ball's tip on the surface.
pub fn detail_lines(
    f: &Field,
    small: &Footprint,
    need: &[bool],
    step_cells: usize,
    join: usize,
    tol: f32,
) -> Vec<Vec<Vec<[f64; 3]>>> {
    let never = std::sync::atomic::AtomicBool::new(false);
    detail_lines_cancel(f, small, need, step_cells, join, tol, &never).unwrap_or_default()
}

/// Cancellable variant of [`detail_lines`]; returns `None` when `cancel` is set.
pub(crate) fn detail_lines_cancel(
    f: &Field,
    small: &Footprint,
    need: &[bool],
    step_cells: usize,
    join: usize,
    tol: f32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Vec<Vec<Vec<[f64; 3]>>>> {
    use rayon::prelude::*;
    use std::sync::atomic::Ordering;
    let (j0, j1) = (f.pad, f.ny - f.pad - 1);
    let mut rows = Vec::new();
    let mut j = j0;
    while j <= j1 {
        rows.push(j);
        if j == j1 {
            break;
        }
        j = j.saturating_add(step_cells.max(1)).min(j1);
    }
    let out: Vec<Vec<Vec<[f64; 3]>>> = rows
        .par_iter()
        .map(|&j| {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let mut runs: Vec<(usize, usize)> = Vec::new();
            for i in f.pad..f.nx - f.pad {
                if !need[j * f.nx + i] {
                    continue;
                }
                match runs.last_mut() {
                    Some(r) if i <= r.1 + join + 1 => r.1 = i,
                    _ => runs.push((i, i)),
                }
            }
            runs.iter()
                .map(|&(a, b)| {
                    let prof: Vec<(f64, f32)> = (a..=b)
                        .map(|i| (f.x(i as i64), f.tip(i as i64, j as i64, small, 0.0)))
                        .collect();
                    let keep = simplify(&prof, tol);
                    keep.iter()
                        .map(|&k| [prof[k].0, f.y(j as i64), prof[k].1 as f64])
                        .collect()
                })
                .collect()
        })
        .collect();
    if cancel.load(Ordering::Relaxed) {
        None
    } else {
        Some(out)
    }
}
