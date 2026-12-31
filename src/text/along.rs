//! Text that was set straight, bent round a circle or along the edge of a shape.
use crate::model::{LoopData, Points};
use crate::shapes::S;

/// Wraps a straight-set outline round a circle of radius `r` mm. `origin` is where the baseline touches the circle, at
/// angle `phi` (radians, 0 = right, counter-clockwise, so pi/2 is the top). x along the baseline becomes distance along the
/// circle and height above the baseline becomes distance from it: outwards (reading clockwise) or, with `inside`, towards the
/// centre (reading counter-clockwise). Long edges are cut first so they bend too.
pub(crate) fn bend(
    c: &[[i64; 2]],
    origin: [f64; 2],
    r: f64,
    phi: f64,
    inside: bool,
    closed: bool,
) -> Vec<[i64; 2]> {
    let pts: Vec<[f64; 2]> = c
        .iter()
        .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
        .collect();
    let mut dense: Vec<[f64; 2]> = Vec::with_capacity(pts.len());
    // an open stroke has no edge from its last point back to its first
    let edges = if closed {
        pts.len()
    } else {
        pts.len().saturating_sub(1)
    };
    for i in 0..edges {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 0.3).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = k as f64 / n as f64;
            dense.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    if !closed {
        if let Some(&l) = pts.last() {
            dense.push(l);
        }
    }
    let centre = [origin[0] - r * phi.cos(), origin[1] - r * phi.sin()];
    dense
        .iter()
        .map(|p| {
            let (s, h) = (p[0] - origin[0], p[1] - origin[1]);
            let (th, rad) = if inside {
                (phi + s / r, r - h)
            } else {
                (phi - s / r, r + h)
            };
            let q = [centre[0] + rad * th.cos(), centre[1] + rad * th.sin()];
            [(q[0] * S).round() as i64, (q[1] * S).round() as i64]
        })
        .collect()
}

/// Sets text that was made straight (baseline at y = 0, centred or aligned on x = 0) along the inside of a closed shape, or round its
/// outside when `outside` is set (the outline is then moved outwards instead).
/// `path` is the outline of the shape in mm. The baseline follows the outline moved inwards by `gap` mm (the nearest the letters
/// come to the edge): letters that `face_in` stand towards the middle of the shape and read counter-clockwise (the bottom reads left to
/// right); the others stand outwards, towards the edge, and read clockwise (over the top). `deg` is where the text sits, seen from the middle of the shape
/// (0 is the right, 90 the top, 180 the left, 270 the bottom). Every point of every outline is moved: x along the baseline becomes
/// distance along the curve and the height becomes distance from it, like [`bend`] does for a circle.
pub fn along_shape(
    flat: &[LoopData],
    path: &[[f64; 2]],
    size: f64,
    gap: f64,
    deg: f64,
    face_in: bool,
    outside: bool,
) -> Result<Vec<LoopData>, String> {
    use crate::clip;
    if path.len() < 3 {
        return Err("Click a closed shape in the drawing to follow it.".into());
    }
    let ring: Vec<[i64; 2]> = path
        .iter()
        .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
        .collect();
    // the baseline is the foot of the letters: on the inside it is the nearer line to the edge for letters that stand towards the middle,
    // on the outside for letters that stand away from the shape
    let off = gap.max(0.0) + if face_in != outside { 0.0 } else { size };
    let inner = clip::offset(&[ring], if outside { off } else { -off } * S, S * 0.01);
    // the biggest piece, if the shape fell into several
    let Some(best) = inner
        .into_iter()
        .max_by(|a, b| area2(a).abs().total_cmp(&area2(b).abs()))
    else {
        return Err(
            "The shape is too small for the letters at this distance from its edge.".into(),
        );
    };
    let mut pts: Vec<[f64; 2]> = best
        .iter()
        .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
        .collect();
    // thinned a little, so that the walk along it is quick, and dense enough for a smooth curve
    pts = resample(&pts, 0.25);
    // outwards-facing letters read clockwise, inwards-facing ones counter-clockwise: orient the ring that way
    let ccw = signed_area(&pts) > 0.0;
    if ccw != face_in {
        pts.reverse();
    }
    let n = pts.len();
    let mut cum = vec![0.0_f64; n + 1];
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        cum[i + 1] = cum[i] + (b[0] - a[0]).hypot(b[1] - a[1]);
    }
    let total = cum[n];
    if total < 1e-6 {
        return Err(
            "The shape is too small for the letters at this distance from its edge.".into(),
        );
    }
    let at = |s: f64| -> ([f64; 2], [f64; 2]) {
        let s = s.rem_euclid(total);
        let k = match cum.binary_search_by(|c| c.total_cmp(&s)) {
            Ok(k) => k.min(n - 1),
            Err(k) => (k - 1).min(n - 1),
        };
        let (a, b) = (pts[k], pts[(k + 1) % n]);
        let seg = (cum[k + 1] - cum[k]).max(1e-12);
        let t = (s - cum[k]) / seg;
        (
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
            [(b[0] - a[0]) / seg, (b[1] - a[1]) / seg],
        )
    };
    // the direction of travel at a place, taken over a stretch of about a millimetre so a corner of the polygon does not turn the letter
    let tangent = |s: f64| -> [f64; 2] {
        let (p1, _) = at(s - 0.5);
        let (p2, _) = at(s + 0.5);
        let (dx, dy) = (p2[0] - p1[0], p2[1] - p1[1]);
        let l = dx.hypot(dy).max(1e-12);
        [dx / l, dy / l]
    };
    // where the text sits: the place of the baseline hit by a ray from the middle of the shape
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in path {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
    let (dx, dy) = (deg.to_radians().cos(), deg.to_radians().sin());
    let mut s0: Option<f64> = None;
    let mut best_t = f64::MAX;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let den = dx * ey - dy * ex;
        if den.abs() < 1e-12 {
            continue;
        }
        let (ax, ay) = (a[0] - mid[0], a[1] - mid[1]);
        let t = (ax * ey - ay * ex) / den; // along the ray
        let u = (ax * dy - ay * dx) / den; // along the edge
        if t > 0.0 && (0.0..=1.0).contains(&u) && t < best_t {
            best_t = t;
            s0 = Some(cum[i] + u * (cum[i + 1] - cum[i]));
        }
    }
    let Some(s0) = s0 else {
        return Err("The text cannot be put there on this shape.".into());
    };
    // text longer than the way round
    let (mut fx0, mut fx1) = (f64::MAX, f64::MIN);
    for l in flat {
        for c in l.pts.chunks_exact(2) {
            let x = c[0] as f64 / S;
            fx0 = fx0.min(x);
            fx1 = fx1.max(x);
        }
    }
    if fx1 > fx0 && fx1 - fx0 > total {
        return Err(format!(
            "The text is {:.0} mm long but the way round the shape is only {:.0} mm.",
            fx1 - fx0,
            total
        ));
    }
    let mut out = Vec::with_capacity(flat.len());
    for l in flat {
        let c: Vec<[f64; 2]> = l
            .pts
            .chunks_exact(2)
            .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
            .collect();
        // long edges are cut first so that they bend too
        let edges = if l.closed() {
            c.len()
        } else {
            c.len().saturating_sub(1)
        };
        let mut dense: Vec<[f64; 2]> = Vec::with_capacity(c.len());
        for i in 0..edges {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            let k = ((b[0] - a[0]).hypot(b[1] - a[1]) / 0.3).ceil().max(1.0) as usize;
            for j in 0..k {
                let t = j as f64 / k as f64;
                dense.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        if !l.closed() {
            if let Some(&e) = c.last() {
                dense.push(e);
            }
        }
        let mut m = l.clone();
        let pts = dense
            .iter()
            .flat_map(|p| {
                let s = s0 + p[0] - (fx0 + fx1) / 2.0;
                let (q, _) = at(s);
                let t = tangent(s);
                // the letters stand on the left of the direction of travel
                let up = [-t[1], t[0]];
                [
                    ((q[0] + up[0] * p[1]) * S).round() as i64,
                    ((q[1] + up[1] * p[1]) * S).round() as i64,
                ]
            })
            .collect();
        m.pts = Points::new(pts);
        out.push(m);
    }
    Ok(out)
}

fn area2(p: &[[i64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] as f64 * b[1] as f64 - b[0] as f64 * a[1] as f64
        })
        .sum()
}

fn signed_area(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

/// A closed ring with its points about `step` mm apart, so a coarse outline still gives a smooth walk.
fn resample(p: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let n = p.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let k = ((b[0] - a[0]).hypot(b[1] - a[1]) / step).ceil().max(1.0) as usize;
        for j in 0..k {
            let t = j as f64 / k as f64;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

#[cfg(test)]
mod tests;
