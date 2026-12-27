//! Optional geometric fitting in image pixels, before curve flattening loses the
//! original samples. Unmatched stretches go through the ordinary curve fitter.
use super::{add, cross, dot, len, mul, open, sub, Fit, P};
use crate::bitmap::{contour, to_loop};
use crate::model::LoopData;
use std::f64::consts::PI;

/// Require a full turn, dense sampling and small radial error both in pixels
/// and relative to the radius. Preserve the opposite windings of ring edges.
pub(crate) fn circle(p: &[P], k: f64, height: f64) -> Option<LoopData> {
    if p.len() < 24 {
        return None;
    }
    let mut shape = to_loop(p.to_vec(), k, height, true)?;
    let (c, r) = crate::shapes::fit_circle(&shape.pts, k)?;
    let centre = [c[0] / k, (height - c[1]) / k];
    let radius = r / k;
    let area = contour::area(p);
    if radius < 5.0 || (area.abs() / (PI * radius * radius) - 1.0).abs() > 0.05 {
        return None;
    }
    let mut perimeter = 0.0;
    for (i, &q) in p.iter().enumerate() {
        let step = len(sub(q, p[(i + 1) % p.len()]));
        if step > 0.4 * radius || (len(sub(q, centre)) - radius).abs() > 0.06 * radius {
            return None;
        }
        perimeter += step;
    }
    if perimeter > 1.1 * 2.0 * PI * radius {
        return None;
    }
    let mut curve = crate::curve::Contour::circle_of(c, r).ok()?;
    // Image Y points down, drawing Y points up.
    if curve.signed_area().signum() == area.signum() {
        curve = curve.reversed().0;
    }
    shape.set_native(curve, None).ok()?;
    Some(shape)
}

const MAX_ERROR: f64 = 1.25;
const MIN_LENGTH: f64 = 12.0;

#[derive(Clone, Copy)]
struct Edge {
    start: usize,
    end: usize,
    mid: P,
    dir: P,
    length: f64,
}

fn mean(p: &[P]) -> P {
    mul(p.iter().copied().fold([0.0; 2], add), 1.0 / p.len() as f64)
}

fn distance(q: P, a: P, b: P) -> f64 {
    let v = sub(b, a);
    let t = (dot(sub(q, a), v) / dot(v, v).max(1e-12)).clamp(0.0, 1.0);
    len(sub(sub(q, a), mul(v, t)))
}

// Split at the worst deviation. Limit depth on very noisy outlines and
// leave any unresolved stretch to the standard fitter.
fn edges(p: &[P], start: usize, end: usize, depth: usize, out: &mut Vec<Edge>) {
    if end - start < 7 || depth == 0 {
        return;
    }
    let (a, b) = (p[start], p[end]);
    let length = len(sub(b, a));
    let mut worst = (0.0, start);
    for (i, &q) in p[start + 1..end].iter().enumerate() {
        let d = distance(q, a, b);
        if d > worst.0 {
            worst = (d, start + 1 + i);
        }
    }
    if worst.0 > MAX_ERROR {
        edges(p, start, worst.1, depth - 1, out);
        edges(p, worst.1, end, depth - 1, out);
    } else if length >= MIN_LENGTH && worst.0 <= 0.06 * length {
        // Orthogonal least squares, leaving out the rounded ends.
        let interior = &p[start + 2..end - 1];
        let mid = mean(interior);
        let (mut xx, mut xy, mut yy) = (0., 0., 0.);
        for &q in interior {
            let [x, y] = sub(q, mid);
            xx += x * x;
            xy += x * y;
            yy += y * y;
        }
        let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
        // A broad arc can pass the chord test. A consistent bow across
        // the middle half distinguishes it from small, alternating pixel noise.
        let dir = [angle.cos(), angle.sin()];
        let quarter = interior.len() / 4;
        let middle = mean(&interior[quarter..interior.len() - quarter]);
        if cross(dir, sub(middle, mid)).abs() > 0.18 {
            return;
        }
        out.push(Edge {
            start,
            end,
            mid,
            dir,
            length,
        });
    }
}

// A recursive split on a curve is not evidence of a corner. Look for
// a turn that persists at two scales, allowing a pixel of localisation error.
fn anchored(path: &super::Path<'_>, i: usize) -> bool {
    if !path.closed && (i == 0 || i + 1 == path.p.len()) {
        return true;
    }
    let threshold = 35.0_f64.to_radians();
    [-1.0, 0.0, 1.0].into_iter().any(|offset| {
        let t = path.s[i] + offset;
        let q = path.at(t);
        let turn = |r: f64| {
            let a = sub(q, path.at(t - r));
            let b = sub(path.at(t + r), q);
            cross(a, b).atan2(dot(a, b)).abs()
        };
        let near = turn(2.5);
        let far = turn(5.0);
        near >= threshold && far >= threshold && far <= 1.6 * near
    })
}

fn supported(path: &super::Path<'_>, e: &Edge) -> bool {
    let end = e.end % path.p.len();
    if anchored(path, e.start) && anchored(path, end) {
        return true;
    }
    // A long straight side can also end in a tangent arc (e.g. a slot).
    // Require a much closer fit away from the rounded transition at each end.
    e.length >= 60.0
        && e.end - e.start >= 24
        && path.p[e.start + 6..e.end - 5]
            .iter()
            .all(|&q| cross(e.dir, sub(q, e.mid)).abs() <= 0.1)
}

fn perpendicular(d: P) -> P {
    [-d[1], d[0]]
}

// Group near-parallel and perpendicular lines around the longest edge in
// each direction family. A small scan rotation should not skew a rectangle.
fn align(p: &[P], runs: &mut [Edge]) {
    runs.sort_by(|a, b| b.length.total_cmp(&a.length));
    let mut axes = Vec::<P>::new();
    for e in runs.iter_mut() {
        let mut d = e.dir;
        if d[0].abs().min(d[1].abs()) < 1.5_f64.to_radians().sin() {
            d = [1., 0.];
        } else if let Some(&axis) = axes.iter().find(|&&axis| {
            dot(axis, d).abs().min(cross(axis, d).abs()) < 3.0_f64.to_radians().sin()
        }) {
            d = axis;
        }
        if dot(d, e.dir).abs() < 0.5 {
            d = perpendicular(d);
        }
        if p[e.start..=e.end]
            .iter()
            .all(|&q| cross(d, sub(q, e.mid)).abs() <= MAX_ERROR)
        {
            e.dir = d;
        }
        if axes.len() < 32 {
            axes.push(e.dir);
        }
    }
    runs.sort_by_key(|e| e.start);
}

pub(crate) fn lines(samples: &[P], closed: bool, f: &Fit) -> Option<Vec<P>> {
    let mut p = samples.to_vec();
    if p.len() < 8 {
        return None;
    }
    if closed {
        // Start near a corner, never at the arbitrary marching-squares seam.
        let c = mean(&p);
        let radius = |i: usize| len(sub(p[i], c));
        let first = (0..p.len()).max_by(|&i, &j| radius(i).total_cmp(&radius(j)))?;
        p.rotate_left(first);
        p.push(p[0]);
    }
    let last = p.len() - 1;
    let mut runs = Vec::new();
    edges(&p, 0, last, 24, &mut runs);
    if runs.is_empty() {
        return None;
    }
    let path = super::Path::new(&p[..samples.len()], closed);
    runs.retain(|e| supported(&path, e));
    if runs.is_empty() {
        return None;
    }
    align(&p, &mut runs);
    let mut vertices = p.clone();
    for i in 0..runs.len() {
        let (a, b) = (runs[i], runs[(i + 1) % runs.len()]);
        if a.end != b.start && !(closed && a.end == last && b.start == 0) {
            continue;
        }
        let det = cross(a.dir, b.dir);
        if det.abs() < 0.25 {
            continue;
        }
        let corner = add(a.mid, mul(a.dir, cross(sub(b.mid, a.mid), b.dir) / det));
        if len(sub(corner, p[a.end])) <= 1.8 {
            vertices[a.end] = corner;
            vertices[b.start] = corner;
        }
    }
    let mut out = Vec::new();
    let mut cursor = 0;
    for e in runs {
        let (a, b) = (vertices[e.start], vertices[e.end]);
        if p[e.start..=e.end].iter().any(|&q| distance(q, a, b) > 1.8) {
            return None;
        }
        if cursor < e.start {
            out.extend(open(&p[cursor..=e.start], f));
            out.pop();
        }
        out.push(a);
        cursor = e.end;
    }
    if cursor < last {
        out.extend(open(&p[cursor..], f));
    } else {
        out.push(vertices[last]);
    }
    if closed {
        out.pop();
        if out.len() < 3 || contour::area(&out) * contour::area(&p) <= 0.0 {
            return None;
        }
    }
    // Straightening one side of a thin or pointed part can push it through the other side.
    // So can a curve through the few points left at its end.
    (!crosses(&out, closed)).then_some(out)
}

/// Whether a path crosses itself. Segments are taken from left to right, so each meets only those that overlap it.
fn crosses(p: &[P], closed: bool) -> bool {
    let mut all: Vec<(P, P)> = p.windows(2).map(|w| (w[0], w[1])).collect();
    if closed {
        all.push((p[p.len() - 1], p[0]));
    }
    all.sort_by(|a, b| a.0[0].min(a.1[0]).total_cmp(&b.0[0].min(b.1[0])));
    let split = |a: (P, P), b: (P, P)| {
        let d = sub(a.1, a.0);
        cross(d, sub(b.0, a.0)) * cross(d, sub(b.1, a.0)) < 0.0
    };
    all.iter().enumerate().any(|(i, &a)| {
        all[i + 1..]
            .iter()
            .take_while(|b| b.0[0].min(b.1[0]) <= a.0[0].max(a.1[0]))
            .any(|&b| split(a, b) && split(b, a))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::{Bitmap, Mode, Opts};

    fn settings() -> Fit {
        Fit {
            corner_rad: 0.6,
            tol_px: 0.4,
            smooth: true,
            flat_px: 0.01,
        }
    }

    #[test]
    fn crooked_rotated_box_gets_parallel_edges_and_square_corners() {
        let corners = [[0., 0.], [60., 20.], [49., 50.], [-10., 30.]];
        let mut p = Vec::new();
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            for j in 0..32 {
                let mut q = add(a, mul(sub(b, a), j as f64 / 32.));
                q[1] += 0.2 * (j as f64).sin();
                p.push(q);
            }
        }
        p.rotate_left(9);
        let q = lines(&p, true, &settings()).unwrap();
        assert_eq!(q.len(), 4);
        for i in 0..4 {
            let a = sub(q[(i + 1) % 4], q[i]);
            let b = sub(q[(i + 2) % 4], q[(i + 1) % 4]);
            assert!(dot(a, b).abs() < 1e-8);
            assert!(cross(a, sub(q[(i + 3) % 4], q[(i + 2) % 4])).abs() < 1e-8);
        }
    }

    #[test]
    fn straight_stroke_keeps_both_ends_and_tight_bends_are_left_alone() {
        let p: Vec<_> = (0..60)
            .map(|i| [i as f64, 0.3 * (i as f64).sin()])
            .collect();
        assert_eq!(lines(&p, false, &settings()).unwrap(), [p[0], p[59]]);
        let wave: Vec<_> = (0..60)
            .map(|i| [i as f64, 5. * (i as f64 * 0.45).sin()])
            .collect();
        assert!(lines(&wave, false, &settings()).is_none());
    }

    #[test]
    fn ring_and_hole_stay_native_and_oppositely_wound_even_after_simplify() {
        let mut b = Bitmap {
            w: 80,
            h: 80,
            luma: vec![255; 6400],
        };
        for i in 0..6400 {
            let r = ((i % 80) as f64 - 40.).hypot((i / 80) as f64 - 40.);
            if (20.0..26.0).contains(&r) {
                b.luma[i] = 0;
            }
        }
        let mut opts = Opts {
            width_mm: 80.,
            simplify_px: 1.,
            ..Opts::default()
        };
        assert!(b
            .trace(&opts)
            .unwrap()
            .loops
            .iter()
            .all(|l| l.native().is_none()));
        opts.smart_cleanup = true;
        let result = b.trace(&opts).unwrap();
        assert_eq!(result.loops.len(), 2);
        let mut signs = vec![];
        for l in &result.loops {
            let curve = l.native().unwrap().contour();
            let (centre, r) = curve.circle().unwrap();
            assert!(len(sub(centre, [40.5, 39.5])) < 0.1);
            assert!((r - 20.).abs().min((r - 26.).abs()) < 0.5);
            signs.push(curve.signed_area());
        }
        assert!(signs[0] * signs[1] < 0.);
        opts.mode = Mode::Centerline;
        let traced = b.trace(&opts).unwrap();
        assert_eq!(traced.loops.len(), 1);
        assert!(crate::shapes::is_circle(&traced.loops[0]));
    }

    #[test]
    fn raster_box_uses_four_sharp_corners_even_with_curve_smoothing() {
        let mut b = Bitmap {
            w: 100,
            h: 80,
            luma: vec![255; 8000],
        };
        for y in 10..70 {
            for x in 10..90 {
                if y != 10 || x < 50 {
                    b.luma[y * 100 + x] = 0;
                }
            }
        }
        let opts = Opts {
            smart_cleanup: true,
            corner_deg: 180.,
            ..Opts::default()
        };
        let r = b.trace(&opts).unwrap();
        assert_eq!(r.loops.len(), 1);
        let q = &r.loops[0].pts;
        assert_eq!(q.len(), 8, "{q:?}");
        for i in (0..8).step_by(2) {
            assert!(q[i] == q[(i + 2) % 8] || q[i + 1] == q[(i + 3) % 8]);
        }
    }

    #[test]
    fn sketch_wave_keeps_the_original_fit() {
        let bytes = include_bytes!("../../../tests/data/sketch.png");
        let b = Bitmap::load(bytes).unwrap();
        let wave = |smart_cleanup| {
            let opts = Opts {
                smart_cleanup,
                width_mm: 160.0,
                ..Opts::default()
            };
            let traced = b.trace(&opts).unwrap();
            assert_eq!(traced.loops.len(), 5);
            // The wave is the only shape in the bottom quarter.
            traced
                .loops
                .into_iter()
                .find(|l| crate::shapes::bbox(l).unwrap()[3] < 27.5)
                .unwrap()
                .pts
        };
        assert_eq!(wave(true), wave(false));
    }

    #[test]
    fn broad_waves_arcs_and_ovals_do_not_become_chords() {
        for period in [48, 96, 188, 360] {
            for amplitude in [3., 12., 25.] {
                let wave: Vec<_> = (0..=2 * period)
                    .map(|x| {
                        let t = x as f64 * 2.0 * PI / period as f64;
                        [x as f64, amplitude * t.sin()]
                    })
                    .collect();
                assert!(lines(&wave, false, &settings()).is_none());
            }
        }
        for radius in [30, 60, 120, 240, 480] {
            let r = radius as f64;
            let arc: Vec<_> = (0..=radius)
                .map(|i| {
                    let t = i as f64 / r;
                    [r * t.cos(), r * t.sin()]
                })
                .collect();
            let oval: Vec<_> = (0..6 * radius)
                .map(|i| {
                    let t = i as f64 * PI / (3.0 * r);
                    [r * t.cos(), 0.65 * r * t.sin()]
                })
                .collect();
            assert!(lines(&arc, false, &settings()).is_none());
            assert!(lines(&oval, true, &settings()).is_none());
        }
    }

    #[test]
    fn straight_sides_with_a_round_end_keep_the_arc() {
        let mut p: Vec<_> = (0..=60).map(|x| [x as f64, 0.0]).collect();
        for i in 1..=120 {
            let t = i as f64 * PI / 120.0;
            p.push([60.0 + 30.0 * t.sin(), 30.0 - 30.0 * t.cos()]);
        }
        p.extend((0..60).rev().map(|x| [x as f64, 60.0]));
        let q = lines(&p, true, &settings()).unwrap();
        assert!(q.iter().any(|v| v[0] > 89.5));
        assert!(q.len() > 8 && q.len() < p.len());
    }

    #[test]
    fn ellipse_is_not_replaced_by_a_circle() {
        let p: Vec<_> = (0..120)
            .map(|i| {
                let a = i as f64 * PI / 60.;
                [30. + 25. * a.cos(), 30. + 21. * a.sin()]
            })
            .collect();
        assert!(circle(&p, 1., 60.).is_none());
    }

    /// Long thin wedges, hard-edged as in a scan: the few points left at a tip, and a side straightened
    /// close to the other one, must not make the outline cross itself.
    #[test]
    fn thin_wedges_do_not_cross_themselves() {
        let mut crossed = vec![];
        for turn in 0..60 {
            for wide in [3.0, 5.0, 8.0] {
                let (sin, cos) = (turn as f64 * PI / 30. + 0.05).sin_cos();
                let mut b = Bitmap {
                    w: 90,
                    h: 90,
                    luma: vec![255; 8100],
                };
                for (i, v) in b.luma.iter_mut().enumerate() {
                    let (x, y) = ((i % 90) as f64 - 44.5, (i / 90) as f64 - 44.5);
                    let (along, across) = (x * cos + y * sin + 35., y * cos - x * sin);
                    if (0.0..70.0).contains(&along) && across.abs() < wide * (1. - along / 70.) {
                        *v = 0;
                    }
                }
                let opts = Opts {
                    width_mm: 90.,
                    smart_cleanup: true,
                    ..Opts::default()
                };
                for l in &b.trace(&opts).unwrap().loops {
                    let p: Vec<P> = l
                        .path()
                        .iter()
                        .map(|q| [q[0] as f64, q[1] as f64])
                        .collect();
                    if crosses(&p, true) {
                        crossed.push((turn, wide));
                    }
                }
            }
        }
        assert!(crossed.is_empty(), "{crossed:?}");
    }
}
