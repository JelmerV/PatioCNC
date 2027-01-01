//! Trim and extend. Trim removes the stretch of a shape between the places where other shapes (or the shape
//! itself) cross it, the way you click on the part of a line you do not want. Extend lengthens the end of an
//! open path in a straight line until it meets another shape.
use crate::model::LoopData;
use crate::shapes::S;

mod plan;
pub(crate) use plan::MEET_MM;
pub use plan::{plan_trim, NoTrim, TrimPlan};

type P = [f64; 2];

fn pts(l: &LoopData) -> Vec<P> {
    l.pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
        .collect()
}
fn to_i(v: f64) -> i64 {
    (v * S).round() as i64
}

fn nseg(n: usize, closed: bool) -> usize {
    if closed {
        n
    } else {
        n.saturating_sub(1)
    }
}

/// Where segment a->b meets c->d: the fractions along each.
fn cross(a: P, b: P, c: P, d: P) -> Option<(f64, f64)> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let (qp0, qp1) = (c[0] - a[0], c[1] - a[1]);
    let t = (qp0 * s[1] - qp1 * s[0]) / den;
    let u = (qp0 * r[1] - qp1 * r[0]) / den;
    let e = 1e-9;
    if t >= -e && t <= 1.0 + e && u >= -e && u <= 1.0 + e {
        Some((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
    } else {
        None
    }
}

fn usable(l: &LoopData) -> bool {
    l.pt.is_none() && l.pts.len() >= 4
}

/// What an extend click would do: the end moves from `from` to `to`.
pub struct ExtendPlan {
    pub from: P,
    pub to: P,
    pub at_end: bool,
}

pub fn plan_extend(loops: &[LoopData], target: usize, at: P) -> Option<ExtendPlan> {
    let l = loops.get(target).filter(|l| usable(l) && !l.closed())?;
    let p = pts(l);
    let n = p.len();
    if n < 2 {
        return None;
    }
    // the end nearer the click
    let at_end = (at[0] - p[n - 1][0]).hypot(at[1] - p[n - 1][1])
        <= (at[0] - p[0][0]).hypot(at[1] - p[0][1]);
    let (tip, mut back) = if at_end { (p[n - 1], n - 2) } else { (p[0], 1) };
    // direction of the last stretch of any length
    loop {
        if (p[back][0] - tip[0]).hypot(p[back][1] - tip[1]) > 1e-9 {
            break;
        }
        if at_end {
            if back == 0 {
                return None;
            }
            back -= 1;
        } else {
            if back + 1 >= n {
                return None;
            }
            back += 1;
        }
    }
    let (dx, dy) = (tip[0] - p[back][0], tip[1] - p[back][1]);
    let dl = dx.hypot(dy);
    // a curve goes on along its own tangent from its exact end (native curves CV4a), not along its last chord, which
    // can turn by a few hundredths of a radian at an arc's end
    let (tip, d) = match native_end(l, at_end) {
        Some(e) => e,
        None => (tip, [dx / dl, dy / dl]),
    };
    let far = [tip[0] + d[0] * 100000.0, tip[1] + d[1] * 100000.0];
    let mut best: Option<f64> = None;
    for (j, m) in loops.iter().enumerate() {
        if !usable(m) {
            continue;
        }
        let q = pts(m);
        let qn = q.len();
        for k in 0..nseg(qn, m.closed()) {
            // the segment the tip sits on is not an obstacle to itself
            if j == target && ((at_end && k + 2 >= qn) || (!at_end && k < 1)) {
                continue;
            }
            if let Some((t, _)) = cross(tip, far, q[k], q[(k + 1) % qn]) {
                let dist = t * 100000.0;
                if dist > 1e-6 && best.is_none_or(|b| dist < b) {
                    best = Some(dist);
                }
            }
        }
    }
    let dist = best?;
    Some(ExtendPlan {
        from: tip,
        to: [tip[0] + d[0] * dist, tip[1] + d[1] * dist],
        at_end,
    })
}

/// The exact end of an open curve and the unit direction it goes on in from there (outward), when `l` is one.
fn native_end(l: &LoopData, at_end: bool) -> Option<(P, P)> {
    let c = l.native()?.contour();
    if c.closed || c.segs.is_empty() {
        return None;
    }
    if at_end {
        Some((c.end(), c.tangent(c.segs.len() - 1, 1.0)?))
    } else {
        let t = c.tangent(0, 0.0)?;
        Some((c.start, [-t[0], -t[1]]))
    }
}

/// An open curve extended as `plan` says, kept a curve (native curves CV4a): an end segment that is a line gets longer,
/// any other gets a line that goes on along its tangent. `None` when `l` is not one or the result is not valid.
fn extended_curve(l: &LoopData, plan: &ExtendPlan) -> Option<LoopData> {
    let n = l.native()?;
    let c = n.contour();
    if c.closed || c.segs.is_empty() {
        return None;
    }
    let c = c.extended(plan.at_end, plan.to);
    let mut r = l.clone();
    r.set_native(c, n.error_bound()).ok()?;
    Some(r)
}

pub fn extended_shape(l: &LoopData, plan: &ExtendPlan) -> LoopData {
    if let Some(r) = extended_curve(l, plan) {
        return r;
    }
    let mut r = l.clone();
    r.drop_native();
    r.rc = None;
    r.cr = None;
    r.el = None;
    let to = [to_i(plan.to[0]), to_i(plan.to[1])];
    let n = r.pts.len() / 2;
    // the tip moves out along its own direction, so the last segment just gets longer
    let i = if plan.at_end { n - 1 } else { 0 };
    let pts = r.pts.moving();
    pts[i * 2] = to[0];
    pts[i * 2 + 1] = to[1];
    r
}

#[cfg(test)]
mod flat_tests;
#[cfg(test)]
mod tests;
