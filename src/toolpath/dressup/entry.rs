//! Cut entry dressups: helical entry, ramp entry, linking at depth between pocket rings, and plunge approach.
use super::super::geom::{inside_eo, nearest_on_ring, ring_from, start_mid_edge};
use super::super::oppath::{MoveKind, PathBuilder};
use super::super::plan::descent_feed;
use super::{DressupSettings, Role};
use crate::clip::Path;

/// A helix to enter a closed toolpath: a circle the tool centre follows, on the waste side and touching the path at its start, so the
/// spiral ends where the cut goes on. `guard` and `waste_inside` say where the tool centre may be, as for `make_lead`. The radius shrinks
/// until the circle fits; None if even `r_min` does not.
pub(in crate::toolpath) struct Helix {
    pub(in crate::toolpath) c: [f64; 2],
    pub(in crate::toolpath) r: f64,
    pub(in crate::toolpath) th0: f64,
    pub(in crate::toolpath) sign: f64,
}

fn make_helix(
    pts: &[[f64; 2]],
    guard: &[Path],
    waste_inside: bool,
    r_max: f64,
    r_min: f64,
) -> Option<Helix> {
    let p0 = pts[0];
    let t = pts.iter().skip(1).find_map(|q| {
        let (dx, dy) = (q[0] - p0[0], q[1] - p0[1]);
        let l = dx.hypot(dy);
        (l > 1e-6).then(|| [dx / l, dy / l])
    })?;
    let ok = |q: [f64; 2]| inside_eo(guard, q[0], q[1]) == waste_inside;
    let l = [-t[1], t[0]];
    let n = if ok([p0[0] + l[0] * 0.2, p0[1] + l[1] * 0.2]) {
        l
    } else if ok([p0[0] - l[0] * 0.2, p0[1] - l[1] * 0.2]) {
        [-l[0], -l[1]]
    } else {
        return None;
    };
    let mut r = r_max;
    while r >= r_min {
        // straight in from the path, or tilted away from it, for a start at a corner of the shape
        for deg in [0.0f64, 30.0, -30.0, 50.0, -50.0, 70.0, -70.0] {
            let (sn, cs) = deg.to_radians().sin_cos();
            let d = [n[0] * cs - n[1] * sn, n[0] * sn + n[1] * cs];
            let c = [p0[0] + d[0] * r, p0[1] + d[1] * r];
            // the circle passes through the start of the path, where the join is not judged, as in make_lead
            let fits = ok(c)
                && (0..32).all(|i| {
                    let a = std::f64::consts::TAU * i as f64 / 32.0;
                    let q = [c[0] + r * a.cos(), c[1] + r * a.sin()];
                    (q[0] - p0[0]).hypot(q[1] - p0[1]) <= 0.3 || ok(q)
                });
            if fits {
                let rv = [p0[0] - c[0], p0[1] - c[1]];
                // turn the way the path goes on from the start
                let sign = if rv[0] * t[1] - rv[1] * t[0] > 0.0 {
                    1.0
                } else {
                    -1.0
                };
                return Some(Helix {
                    c,
                    r,
                    th0: rv[1].atan2(rv[0]),
                    sign,
                });
            }
        }
        r /= 2.0;
    }
    None
}

/// Tries to place a helix at the start of `pts`, falling back to the middle of the longest edge (updating `pts` if that fits).
pub(in crate::toolpath) fn fit_helix(
    pts: &mut Vec<[f64; 2]>,
    guard: &[Path],
    waste_inside: bool,
    dia: f64,
    pct: f64,
) -> Option<Helix> {
    let (r_max, r_min) = (dia * pct / 200.0, (0.1 * dia).max(0.3));
    if let Some(h) = make_helix(pts, guard, waste_inside, r_max, r_min) {
        return Some(h);
    }
    let moved = start_mid_edge(pts);
    if let Some(h2) = make_helix(&moved, guard, waste_inside, r_max, r_min) {
        *pts = moved;
        return Some(h2);
    }
    None
}

/// Points per turn of a circle of radius `r` mm, so the chords stay within 0.01 mm of it.
fn helix_steps(r: f64) -> usize {
    ((std::f64::consts::TAU
        / (2.0 * (1.0 - 0.01 / r.max(0.02)).clamp(-1.0, 1.0).acos()).clamp(0.1, 0.5))
    .ceil() as usize)
        .max(12)
}

pub(in crate::toolpath) type LinkCheck<'a> = dyn Fn([f64; 2], [f64; 2]) -> bool + 'a;

/// Attempts to link at depth from the previous pocket ring directly into `pts` (rotating `pts` to the arrival point).
/// Returns `true` when the link move was emitted.
pub(in crate::toolpath) fn try_link(
    b: &mut PathBuilder,
    s: &DressupSettings,
    pts: &mut Vec<[f64; 2]>,
    z: f64,
    all_zs: &[f64],
    guard: &[Path],
    link_check: Option<&LinkCheck<'_>>,
) -> bool {
    let Some((lz, lp)) = &b.last_ring else {
        return false;
    };
    let here = [b.cur[0], b.cur[1]];
    let (q, seg, d) = nearest_on_ring(pts, here);
    let chip = s.dia * s.so / 100.0 * 1.25 + 0.05;
    let n = ((d / 0.4).ceil() as usize).max(1);
    let ok = *lz == z
        && (b.cur[2] - (s.z0 + z)).abs() < 1e-9
        && d <= 2.0 * chip
        && (0..=n).all(|k| {
            let u = k as f64 / n as f64;
            let t = [
                here[0] + (q[0] - here[0]) * u,
                here[1] + (q[1] - here[1]) * u,
            ];
            (k == 0 || k == n || inside_eo(guard, t[0], t[1])) && nearest_on_ring(lp, t).2 <= chip
        });
    if ok && link_check.is_none_or(|check| check(here, q)) {
        *pts = ring_from(pts, seg, q);
        b.pn = all_zs
            .iter()
            .position(|&x| x == z)
            .map(|i| i + 1)
            .unwrap_or(0) as u32;
        b.feed(Some(q[0]), Some(q[1]), None, s.feed, MoveKind::Link);
        return true;
    }
    false
}

/// Depth of the pass above the first depth of a ramped pocket ring (`0.0` for all other cuts).
pub(in crate::toolpath) fn initial_prev_z(
    role: Role,
    ramp: bool,
    depths: &[f64],
    all_zs: &[f64],
) -> f64 {
    if matches!(role, Role::PocketRing { .. }) && ramp {
        depths
            .first()
            .and_then(|z| all_zs.iter().position(|q| q == z))
            .and_then(|i| i.checked_sub(1))
            .map(|i| all_zs[i])
            .unwrap_or(0.0)
    } else {
        0.0
    }
}

/// Standard rapid-to-safe, move over `start`, rapid to 0.5 mm above stock, and plunge to stock top (and `pz` if below 0). Where the
/// tool has cut this path before (`cleared`, below the top) the rapid goes on down through the air, to 0.5 mm above that floor.
pub(in crate::toolpath) fn emit_approach(
    b: &mut PathBuilder,
    s: &DressupSettings,
    start: [f64; 2],
    pz: f64,
    cleared: Option<f64>,
) {
    b.rapid(None, None, Some(s.sz), MoveKind::Retract);
    b.rapid(Some(start[0]), Some(start[1]), None, MoveKind::Approach);
    b.pn = 0;
    if let Some(floor) = cleared.filter(|z| *z < 0.0) {
        b.rapid(None, None, Some(s.z0 + floor + 0.5), MoveKind::Approach);
        b.feed(None, None, Some(s.z0 + floor), s.plunge, MoveKind::Plunge);
        return;
    }
    b.rapid(None, None, Some(s.z0 + 0.5), MoveKind::Approach);
    b.feed(None, None, Some(s.z0), s.plunge, MoveKind::Plunge);
    if pz < 0.0 {
        b.feed(None, None, Some(s.z0 + pz), s.plunge, MoveKind::Plunge);
    }
}

/// Emits the helical spiral down from `pz` to `z` and one flat turn at `z` to clear the floor of the entry hole.
pub(in crate::toolpath) fn emit_helix(
    b: &mut PathBuilder,
    s: &DressupSettings,
    h: &Helix,
    ang: f64,
    p0: [f64; 2],
    pz: f64,
    z: f64,
) {
    let per_turn = std::f64::consts::TAU * h.r * ang.to_radians().tan();
    let turns = ((pz - z) / per_turn).ceil().max(1.0);
    let sp = helix_steps(h.r);
    let n = (turns * sp as f64) as usize;
    // every chord goes down as much, so the spiral has one feed: slower where its way down would beat the plunge feed
    let chord = 2.0 * h.r * (std::f64::consts::PI * turns / n as f64).sin();
    let drop = (pz - z) / n as f64;
    let down = descent_feed(s.feed, s.plunge, chord.hypot(drop), drop);
    for k in 1..=n {
        let th = h.th0 + h.sign * std::f64::consts::TAU * turns * k as f64 / n as f64;
        let q = if k == n {
            p0
        } else {
            [h.c[0] + h.r * th.cos(), h.c[1] + h.r * th.sin()]
        };
        b.feed(
            Some(q[0]),
            Some(q[1]),
            Some(s.z0 + pz + (z - pz) * k as f64 / n as f64),
            down,
            MoveKind::Helix,
        );
    }
    for k in 1..=sp {
        let th = h.th0 + h.sign * std::f64::consts::TAU * k as f64 / sp as f64;
        let q = if k == sp {
            p0
        } else {
            [h.c[0] + h.r * th.cos(), h.c[1] + h.r * th.sin()]
        };
        b.feed(
            Some(q[0]),
            Some(q[1]),
            Some(s.z0 + z),
            s.feed,
            MoveKind::Helix,
        );
    }
}

/// The steepest way down (degrees) round the first of a string of loops, unless the operation has an angle for a helical entry.
const LOOP_ENTRY_ANGLE: f64 = 3.0;

/// The way down for a ring cut as trochoidal loops of radius `rl`: a spiral round the first loop, so the slot is opened no wider than
/// the loops do and the tool never goes along the ring in solid material.
pub(in crate::toolpath) fn emit_loop_entry(
    b: &mut PathBuilder,
    s: &DressupSettings,
    pts: &[[f64; 2]],
    rl: f64,
    pz: f64,
    z: f64,
) {
    let Some(&c) = pts.first() else { return };
    let ahead = pts
        .iter()
        .find(|q| (q[0] - c[0]).hypot(q[1] - c[1]) > 1e-6)
        .copied()
        .unwrap_or([c[0], c[1] + 1.0]);
    // where the loop starts (`trochoid`): on the right of the path
    let th0 = (ahead[1] - c[1]).atan2(ahead[0] - c[0]) - std::f64::consts::FRAC_PI_2;
    let h = Helix {
        c,
        r: rl,
        th0,
        sign: 1.0,
    };
    let start = [c[0] + rl * th0.cos(), c[1] + rl * th0.sin()];
    b.feed(
        Some(start[0]),
        Some(start[1]),
        None,
        s.feed,
        MoveKind::Helix,
    );
    let ang = s.helix.map_or(LOOP_ENTRY_ANGLE, |(_, a)| a);
    emit_helix(b, s, &h, ang, start, pz, z);
}

/// Emits one ramped pass around `pts` from `pz` down to `z`, inserting horizontal corner-relief
/// moves at each relieved corner's ramp height so deep ramped cuts step down gradually in corners too.
pub(in crate::toolpath) fn emit_ramp(
    b: &mut PathBuilder,
    s: &DressupSettings,
    pts: &[[f64; 2]],
    pz: f64,
    z: f64,
    reliefs: &[Option<[f64; 2]>],
) {
    let mut lc = vec![0.0];
    let mut t = 0.0;
    for i in 1..pts.len() {
        t += (pts[i][0] - pts[i - 1][0]).hypot(pts[i][1] - pts[i - 1][1]);
        lc.push(t);
    }
    // one slope all the way round, so one feed: slower where its way down would beat the plunge feed
    let down = descent_feed(s.feed, s.plunge, t.hypot(pz - z), pz - z);
    for (i, q) in pts.iter().enumerate() {
        let zi = s.z0 + pz + (z - pz) * lc[i] / t;
        b.feed(Some(q[0]), Some(q[1]), Some(zi), down, MoveKind::Ramp);
        if i > 0 {
            if let Some(target) = reliefs.get(i).copied().flatten() {
                b.feed(
                    Some(target[0]),
                    Some(target[1]),
                    Some(zi),
                    s.feed,
                    MoveKind::Relief,
                );
                b.feed(Some(q[0]), Some(q[1]), Some(zi), s.feed, MoveKind::Relief);
            }
        }
    }
}
