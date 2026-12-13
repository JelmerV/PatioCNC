//! Sub-pixel outlines of a thresholded picture: marching squares on the brightness itself, so every edge lies where
//! the brightness crosses the threshold, between pixel centres, instead of on the pixel grid. An anti-aliased edge
//! (most logos and scans) is found to a fraction of a pixel; a hard edge comes out with its stair steps already cut
//! diagonally.

/// Closed outlines of the area where `field > 0`, in pixel coordinates (y down, `(0, 0)` the top-left corner of the
/// first pixel; pixel centres sit at `x + 0.5`). `field` holds `w * h` values, row by row; outside it everything
/// counts as empty, so shapes touching the edge are closed along it, half a pixel out from the last centre.
/// Outlines and holes run opposite ways round. Diagonal neighbours whose shared corner is filled on average are joined.
pub fn contours(field: &[f32], w: usize, h: usize) -> Vec<Vec<[f64; 2]>> {
    // samples on a grid padded by one empty sample on every side
    let (sw, sh) = (w + 2, h + 2);
    let inside = |i: usize, j: usize| i >= 1 && j >= 1 && i <= w && j <= h;
    let val = |i: usize, j: usize| -> f32 {
        if inside(i, j) {
            field[(j - 1) * w + (i - 1)]
        } else {
            -1.0
        }
    };
    let ink = |i: usize, j: usize| inside(i, j) && field[(j - 1) * w + (i - 1)] > 0.0;
    // an edge between two samples: horizontal (i, j)-(i+1, j) is 2 * (j * sw + i), vertical (i, j)-(i, j+1) is that + 1
    let hid = |i: usize, j: usize| ((j * sw + i) * 2) as u32;
    let vid = |i: usize, j: usize| ((j * sw + i) * 2 + 1) as u32;
    const NONE: u32 = u32::MAX;
    let mut next = vec![NONE; sw * sh * 2];
    let mut starts: Vec<u32> = vec![];
    for cy in 0..sh - 1 {
        for cx in 0..sw - 1 {
            // corners clockwise (y down): top-left, top-right, bottom-right, bottom-left; edge k runs from corner k to k+1
            let c = [
                ink(cx, cy),
                ink(cx + 1, cy),
                ink(cx + 1, cy + 1),
                ink(cx, cy + 1),
            ];
            if c.iter().all(|&v| v) || c.iter().all(|&v| !v) {
                continue;
            }
            let e = [hid(cx, cy), vid(cx + 1, cy), hid(cx, cy + 1), vid(cx, cy)];
            // the edges the outline crosses, clockwise, with true where it goes into the ink
            let mut cross: [(u32, bool); 4] = [(NONE, false); 4];
            let mut n = 0;
            for k in 0..4 {
                if c[k] != c[(k + 1) % 4] {
                    cross[n] = (e[k], c[(k + 1) % 4]);
                    n += 1;
                }
            }
            // every piece runs from where the boundary walk enters the ink to where it leaves; at a saddle the
            // centre decides whether the two filled corners join (pieces cut off the empty corners) or not
            let joined = n == 4 && {
                let s = val(cx, cy) + val(cx + 1, cy) + val(cx + 1, cy + 1) + val(cx, cy + 1);
                s > 0.0
            };
            for a in 0..n {
                let (ea, enter) = cross[a];
                if !enter {
                    continue;
                }
                // the leaving edge paired with this entry: the next crossing clockwise, or (when the filled corners
                // join) the one before it
                let b = if n == 2 || !joined {
                    (a + 1) % n
                } else {
                    (a + n - 1) % n
                };
                next[ea as usize] = cross[b].0;
                starts.push(ea);
            }
        }
    }
    let point = |id: u32| -> [f64; 2] {
        let id = id as usize;
        let (i, j) = ((id / 2) % sw, (id / 2) / sw);
        let (i2, j2) = if id.is_multiple_of(2) {
            (i + 1, j)
        } else {
            (i, j + 1)
        };
        let t = if inside(i, j) && inside(i2, j2) {
            let (a, b) = (val(i, j) as f64, val(i2, j2) as f64);
            (a / (a - b)).clamp(0.0, 1.0)
        } else {
            0.5 // against the padding: the edge of the picture
        };
        let (x0, y0) = (i as f64 - 0.5, j as f64 - 0.5);
        [
            x0 + t * (i2 as f64 - i as f64),
            y0 + t * (j2 as f64 - j as f64),
        ]
    };
    let mut out = vec![];
    for s in starts {
        if next[s as usize] == NONE {
            continue;
        }
        let mut path = vec![];
        let mut e = s;
        while next[e as usize] != NONE {
            path.push(point(e));
            let n = next[e as usize];
            next[e as usize] = NONE;
            e = n;
        }
        path.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9);
        if path.len() >= 3 {
            out.push(path);
        }
    }
    out
}

/// Signed area of a closed polygon (positive when it runs counter-clockwise with y up, so clockwise on screen).
pub fn area(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> Vec<f32> {
        (0..w * h).map(|i| f(i % w, i / w)).collect()
    }

    #[test]
    fn a_hard_square_with_a_hole_gives_two_loops_running_opposite_ways() {
        // filled 2..8 with a hole at 4..6, values +1 / -1: edges halfway between centres, on the pixel boundaries
        let f = grid(10, 10, |x, y| {
            let inr = (2..8).contains(&x) && (2..8).contains(&y);
            let hole = (4..6).contains(&x) && (4..6).contains(&y);
            if inr && !hole {
                1.0
            } else {
                -1.0
            }
        });
        let c = contours(&f, 10, 10);
        assert_eq!(c.len(), 2);
        let mut a: Vec<f64> = c.iter().map(|p| area(p)).collect();
        a.sort_by(|x, y| x.abs().total_cmp(&y.abs()));
        // the corners are cut by a quarter-pixel triangle each (0.125 px²)
        assert!((a[0].abs() - (4.0 - 0.5)).abs() < 1e-9, "{a:?}");
        assert!((a[1].abs() - (36.0 - 0.5)).abs() < 1e-9, "{a:?}");
        assert!(a[0].signum() != a[1].signum());
        for p in c.iter().flatten() {
            assert!(p[0] >= 2.0 - 1e-9 && p[0] <= 8.0 + 1e-9, "{p:?}");
        }
    }

    #[test]
    fn edges_sit_where_the_brightness_crosses_the_threshold() {
        // a ramp across x: the edge lies at x where the value is 0, between centres 4.5 and 5.5
        let f = grid(10, 6, |x, _| 4.75 - x as f32 + 0.0);
        let c = contours(&f, 10, 6);
        assert_eq!(c.len(), 1);
        let xs: Vec<f64> = c[0]
            .iter()
            .filter(|p| p[1] > 0.0 && p[1] < 6.0 && p[0] > 1.0)
            .map(|p| p[0])
            .collect();
        assert!(
            !xs.is_empty() && xs.iter().all(|x| (x - 5.25).abs() < 1e-6),
            "{xs:?}"
        );
    }

    #[test]
    fn shapes_on_the_edge_are_closed_and_diagonal_pixels_join_by_their_corner() {
        let all = contours(&[1.0; 12], 4, 3);
        assert_eq!(all.len(), 1);
        assert!((area(&all[0]).abs() - (12.0 - 0.5)).abs() < 1e-9);
        // two pixels touching at a corner: strongly filled, they join into one outline; barely, they stay two
        let strong = [3.0, -1.0, -1.0, 3.0];
        assert_eq!(contours(&strong, 2, 2).len(), 1);
        let weak = [0.5, -1.0, -1.0, 0.5];
        assert_eq!(contours(&weak, 2, 2).len(), 2);
    }
}
