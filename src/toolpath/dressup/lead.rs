//! Lead-in and lead-out tangent arc dressup on the waste side of a closed profile cut.
use super::super::geom::inside_eo;
use super::super::oppath::{MoveKind, PathBuilder};
use super::DressupSettings;
use crate::clip::Path;

/// A tangent arc to enter the cut and one to leave it, on the waste side of the toolpath.
pub(in crate::toolpath) struct Lead {
    pub(in crate::toolpath) s: [f64; 2],
    pub(in crate::toolpath) arc_in: Vec<[f64; 2]>,
    pub(in crate::toolpath) arc_out: Vec<[f64; 2]>,
}

/// `guard` is the set of toolpath outlines of the operation: the tool centre is on the waste side of them
/// where the even-odd test gives `waste_inside`. The radius shrinks until the arcs fit; None if even a small one does not.
pub(in crate::toolpath) fn make_lead(
    pts: &[[f64; 2]],
    guard: &[Path],
    waste_inside: bool,
    r_max: f64,
) -> Option<Lead> {
    let n = pts.len();
    if n < 4 {
        return None;
    }
    let p0 = pts[0];
    let dir = |a: [f64; 2], b: [f64; 2]| -> Option<[f64; 2]> {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        if l < 1e-6 {
            None
        } else {
            Some([dx / l, dy / l])
        }
    };
    let mut t_out = (1..n).find_map(|i| dir(p0, pts[i]))?;
    let mut t_in = (0..n - 1).rev().find_map(|i| dir(pts[i], p0))?;
    // on a smooth curve (a polygon with short edges) both arcs follow the true tangent; at a real corner each follows its own edge
    if t_in[0] * t_out[0] + t_in[1] * t_out[1] > 0.9 {
        let m = [t_in[0] + t_out[0], t_in[1] + t_out[1]];
        let l = m[0].hypot(m[1]);
        t_out = [m[0] / l, m[1] / l];
        t_in = t_out;
    }
    let ok = |q: [f64; 2]| inside_eo(guard, q[0], q[1]) == waste_inside;
    // the normal that points into the waste
    let side = |t: [f64; 2]| -> [f64; 2] {
        let l = [-t[1], t[0]];
        if ok([p0[0] + l[0] * 0.2, p0[1] + l[1] * 0.2]) {
            l
        } else {
            [-l[0], -l[1]]
        }
    };
    let (n_in, n_out) = (side(t_out), side(t_in));
    let mut r = r_max;
    while r >= 0.3 {
        let c_in = [p0[0] + n_in[0] * r, p0[1] + n_in[1] * r];
        let c_out = [p0[0] + n_out[0] * r, p0[1] + n_out[1] * r];
        let steps = 12;
        let mut arc_in = Vec::new();
        let mut arc_out = Vec::new();
        for i in 0..=steps {
            let a = std::f64::consts::FRAC_PI_2 * i as f64 / steps as f64;
            let (ca, sa) = (a.cos(), a.sin());
            arc_in.push([
                c_in[0] - t_out[0] * r * ca - n_in[0] * r * sa,
                c_in[1] - t_out[1] * r * ca - n_in[1] * r * sa,
            ]);
            arc_out.push([
                c_out[0] - n_out[0] * r * ca + t_in[0] * r * sa,
                c_out[1] - n_out[1] * r * ca + t_in[1] * r * sa,
            ]);
        }
        let (s, e) = (arc_in[0], arc_out[steps]);
        // right at the join the arcs hug the outline, within the polygon's own error, so those points are not judged
        let far = |q: &[f64; 2]| (q[0] - p0[0]).hypot(q[1] - p0[1]) > 0.3;
        let fits = arc_in[..steps]
            .iter()
            .chain(arc_out[1..].iter())
            .filter(|q| far(q))
            .all(|&q| ok(q))
            && (1..4).all(|i| {
                let u = i as f64 / 4.0;
                ok([e[0] + (s[0] - e[0]) * u, e[1] + (s[1] - e[1]) * u])
            });
        if fits {
            arc_out.remove(0);
            arc_in.remove(0);
            return Some(Lead { s, arc_in, arc_out });
        }
        r /= 2.0;
    }
    None
}

/// Emits the move back to the arc start at `pz`, plunge to `z`, and lead-in arc onto the path. `pz` is the depth the lead itself was cut
/// at last (0 before the first), which is not the last pass's where the lead ran on a tab or its ramp: below it lies uncut stock.
pub(in crate::toolpath) fn emit_in(
    b: &mut PathBuilder,
    l: &Lead,
    s: &DressupSettings,
    pz: f64,
    z: f64,
) {
    b.feed(
        Some(l.s[0]),
        Some(l.s[1]),
        Some(s.z0 + pz),
        s.feed,
        MoveKind::LeadIn,
    );
    b.feed(None, None, Some(s.z0 + z), s.plunge, MoveKind::Plunge);
    for q in &l.arc_in {
        b.feed(
            Some(q[0]),
            Some(q[1]),
            Some(s.z0 + z),
            s.feed,
            MoveKind::LeadIn,
        );
    }
}

/// Emits the tangent lead-out arc off the path into the waste at depth `z`.
pub(in crate::toolpath) fn emit_out(b: &mut PathBuilder, l: &Lead, s: &DressupSettings, z: f64) {
    for q in &l.arc_out {
        b.feed(
            Some(q[0]),
            Some(q[1]),
            Some(s.z0 + z),
            s.feed,
            MoveKind::LeadOut,
        );
    }
}
