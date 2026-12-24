//! What each operation may take away and what it has to: two heights at every sample point, worked out from the drawing, the
//! operation's settings and the tools alone.
use super::cutter::Cutter;
use super::drawing::{self, Shapes, P2};
use super::field::{self, Grid};
use patiocnc_core::model::{CustomFeeds, OpParams, ProjectData, Tool};
use patiocnc_core::opkind::OpKind as K;

/// How far (mm) a cut may stray sideways from the drawing, and down.
pub const SIDE: f64 = 0.06;
pub const DOWN: f64 = 0.02;
/// Nothing has to be cut here.
pub const FREE: f32 = f32::INFINITY;

/// One tool of an operation, as the operation uses it.
#[derive(Clone, Debug)]
pub struct Use {
    pub tool: Tool,
    pub cutter: Cutter,
    /// Deepest single cut (mm), infinite when none is set for it.
    pub step: f64,
    pub feed: f64,
    pub plunge: f64,
    pub rpm: f64,
}

#[derive(Clone, Debug)]
pub struct Goal {
    pub kind: K,
    /// Deepest height the material may be cut to, tolerance included.
    pub floor: Vec<f32>,
    /// Highest height that may still stand when the job is done, tolerance included ([`FREE`]: any).
    pub need: Vec<f32>,
    /// The tip never goes below this.
    pub deepest: f64,
    pub uses: Vec<Use>,
    /// Where the holding tabs may stand: the middle of the cutter's path, and how high they reach.
    pub tabs: Option<Tabs>,
    pub air: bool,
    /// The layer a finishing pass takes, mm (0: there is none).
    pub skim: f64,
}

#[derive(Clone, Debug)]
pub struct Tabs {
    pub path: Vec<bool>,
    pub top: f64,
    pub width: f64,
    /// Tabs each closed outline must have at the least.
    pub count: usize,
}

fn pos(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && *x > 0.0)
}

/// The tools an operation asks for with the speeds that hold: the tool's own, the operation's, and the machine's limits.
fn uses(d: &ProjectData, p: &OpParams) -> Vec<Use> {
    let m = d.machine.clone().unwrap_or_default();
    let one = |id: &str, custom: &Option<CustomFeeds>, step: f64| -> Option<Use> {
        let t = d.tools.iter().find(|t| t.id == id)?.clone();
        // a pen has no feeds of the operation's own
        let c = custom
            .clone()
            .filter(|_| p.kind != K::Draw)
            .unwrap_or_default();
        let rpm = pos(c.rpm).unwrap_or(t.rpm);
        Some(Use {
            cutter: Cutter::new(&t),
            step: if step > 0.0 { step } else { t.pd },
            feed: pos(c.feed)
                .unwrap_or(t.feed)
                .min(pos(m.feed_max).unwrap_or(f64::MAX)),
            plunge: pos(c.plunge)
                .unwrap_or(t.plunge)
                .min(pos(m.plunge_max).unwrap_or(f64::MAX)),
            rpm: rpm
                .min(pos(m.rpm_max).unwrap_or(f64::MAX))
                .max(pos(m.rpm_min).unwrap_or(0.0)),
            tool: t,
        })
    };
    let pd = |id: &str| d.tools.iter().find(|t| t.id == id).map_or(0.0, |t| t.pd);
    let step = pos(p.pass_depth).unwrap_or(0.0);
    let mut v = vec![];
    // the lines of a photo go to their depth at once: the pass depth is not a setting of theirs
    let main = match p.kind {
        K::Photo | K::Draw => f64::INFINITY,
        // the V-bit of an inlay goes down in steps of its own pass depth: the operation's is the end mill's
        K::Inlay | K::Plug => 0.0,
        // a relief's pass depth is the roughing tool's; the finishing tool has its own, and takes the steps the roughing leaves
        K::Relief if p.r_off => 0.0,
        K::Relief => {
            let rough = p.tool2.as_deref().map_or(0.0, &pd);
            let cut = pos(p.pass_depth).map_or(rough, |s| s.min(rough));
            pd(&p.tool).max(cut + p.r_leave.unwrap_or(0.3).max(0.0))
        }
        _ => step,
    };
    v.extend(one(&p.tool, &p.custom, main));
    if let Some(id) = &p.tool2 {
        if matches!(p.kind, K::VCarve | K::Inlay | K::Plug | K::Relief) {
            let s = if p.kind == K::VCarve {
                pos(p.flat_pass).unwrap_or(f64::MAX).min(pd(id))
            } else {
                step
            };
            v.extend(one(id, &p.custom2, s));
        }
    }
    if let Some(id) = &p.rest {
        if matches!(p.kind, K::Pocket | K::Relief) {
            let s = if p.kind == K::Relief {
                pd(id)
            } else {
                pos(p.pass_depth).unwrap_or(f64::MAX).min(pd(id))
            };
            v.extend(one(id, &None, s));
        }
    }
    v
}

/// Corners of the outlines where the direction turns at once (more than 15 degrees), with half the angle between their edges.
fn corners(closed: &[Vec<P2>]) -> Vec<(P2, f64)> {
    let mut v = vec![];
    for l in closed {
        let n = l.len();
        for i in 0..n {
            let (a, b, c) = (l[(i + n - 1) % n], l[i], l[(i + 1) % n]);
            let (u, w) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            let turn = (u[0] * w[1] - u[1] * w[0]).atan2(u[0] * w[0] + u[1] * w[1]);
            if turn.abs() > 0.26 {
                v.push((b, (std::f64::consts::PI - turn.abs()) / 2.0));
            }
        }
    }
    v
}

/// What a flat, ball or cone tool leaves when its axis reaches every point of `centres` at one depth: the height it must get the
/// material down to around them. `wall` is how far a point is from the drawn edge the path runs along. `clear` tells whether the axis may stand at
/// a point: a probe asks it for the place that cuts the wall right there, so a wall left standing is seen however coarse the samples
/// are.
fn swept(
    g: &Grid,
    centres: &[bool],
    c: &Cutter,
    z: f64,
    wall: &[f32],
    clear: &dyn Fn(P2) -> bool,
) -> Vec<f32> {
    let e = g.to_set(|k| centres[k]);
    (0..g.len())
        .map(|k| {
            let e = e[k] as f64;
            let w = wall[k] as f64;
            let mut sure = None;
            if let Some(p) = k
                .checked_sub(g.regular())
                .filter(|_| w > SIDE + 0.01 && w < c.r)
            {
                let p = g.probes[p];
                let t = c.r - w;
                // a hair further off, so a cutter exactly as wide as the shape is not asked to fit
                let far = t + 0.012;
                if !clear([p.at[0] + p.away[0] * far, p.at[1] + p.away[1] * far]) {
                    return FREE;
                }
                sure = Some(t);
            }
            let d = sure.unwrap_or(e + 1.2 * g.cell);
            if d >= c.r {
                FREE
            } else {
                (z + c.rise(d) + DOWN) as f32
            }
        })
        .collect()
}

fn lower(a: &mut [f32], b: &[f32]) {
    for (a, b) in a.iter_mut().zip(b) {
        *a = a.min(*b);
    }
}

/// The surface a relief asks for at every sample: the lowest and the highest model height within `reach` of it.
fn model(d: &ProjectData, g: &Grid, depth: f64, reach: f64) -> Option<(Vec<f32>, Vec<f32>)> {
    let r = d.relief.as_ref()?;
    let h = r.heights();
    let res = r.res * r.scale;
    let z = |i: i64, j: i64| -> f64 {
        let (n, m) = (r.nx as i64, r.ny as i64);
        let out = i < 0 || j < 0 || i >= n || j >= m;
        if out && !r.edge {
            return -depth;
        }
        let (i, j) = (i.clamp(0, n - 1), j.clamp(0, m - 1));
        -(1.0 - h[j as usize * r.nx + i as usize] as f64) * depth
    };
    let (mut lo, mut hi) = (vec![], vec![]);
    for k in 0..g.len() {
        let p = g.at(k);
        let c =
            |v: f64, o: f64, s: f64| (((v - o + s * reach) / res) - 0.5 + s * 0.5).round() as i64;
        let (mut l, mut u) = (f64::MAX, f64::MIN);
        for j in c(p[1], r.y, -1.0)..=c(p[1], r.y, 1.0) {
            for i in c(p[0], r.x, -1.0)..=c(p[0], r.x, 1.0) {
                l = l.min(z(i, j));
                u = u.max(z(i, j));
            }
        }
        lo.push(l as f32);
        hi.push(u as f32);
    }
    Some((lo, hi))
}

/// How deep a relief goes: the depth typed in, else the model's own height at its size, never through the stock.
fn relief_depth(d: &ProjectData, p: &OpParams) -> f64 {
    match (&d.relief, p.d_man) {
        (Some(r), false) => (r.zmax * r.scale).max(0.1).min(d.stock.t),
        _ => p.depth,
    }
}

pub fn goal(d: &ProjectData, p: &OpParams, s: &Shapes, g: &Grid) -> Goal {
    let uses = uses(d, p);
    let none = Goal {
        kind: p.kind,
        floor: vec![0.0; g.len()],
        need: vec![FREE; g.len()],
        deepest: 0.0,
        tabs: None,
        air: p.air,
        skim: 0.0,
        uses,
    };
    let Some(u) = none.uses.first().cloned() else {
        return none;
    };
    let mut o = none;
    let depth = match p.kind {
        K::Relief => relief_depth(d, p),
        _ => drawing::depth(p, d.stock.t),
    };
    let (r, c) = (u.cutter.r, &u.cutter);
    o.deepest = -depth;
    let n = g.len();
    let at_depth = (-depth - DOWN) as f32;
    let lead = p.lead.unwrap_or(0.0).max(0.0);
    let helix = if p.helix {
        2.0 * r * p.helix_d.unwrap_or(100.0) / 100.0
    } else {
        0.0
    };
    let sharp = if p.corners.is_some() {
        corners(&s.closed)
    } else {
        vec![]
    };
    // a relief goes from where the cutter meets both edges into the corner: along there it cuts into them, by no more than its radius.
    // In a sharp point that is a long way: the report calls it a choice.
    let bite = |floor: &mut [f32], dist: &[f32]| {
        for (q, half) in &sharp {
            g.near(*q, *q, r + r / half.sin().max(0.04) + SIDE, |k, _| {
                if (dist[k] as f64) < r + SIDE {
                    floor[k] = at_depth;
                }
            });
        }
    };
    match p.kind {
        K::Outside | K::Inside => {
            // a ball that goes in less than its radius is narrower at the top, and runs that much closer to the wall (the app says so)
            let r = if depth < r && !c.is_flat() && c.cone().is_none() {
                c.half_width(depth)
            } else {
                r
            };
            let reach = 2.0 * r + 2.0 * lead + helix + 1.0;
            let dist = g.distance(&s.closed, &[], reach + 1.0);
            let inside = g.inside(&s.closed);
            let waste = p.kind == K::Inside;
            for k in 0..n {
                let e = dist[k] as f64;
                if e < SIDE || inside[k] == waste && e <= reach {
                    o.floor[k] = at_depth;
                }
            }
            bite(&mut o.floor, &dist);
            let path: Vec<bool> = (0..n)
                .map(|k| inside[k] == waste && (0.0..1.0 * g.cell).contains(&(dist[k] as f64 - r)))
                .collect();
            let mut need = swept(g, &path, c, -depth, &dist, &|p| {
                field::holds(&s.closed, p) == waste && field::gap(&s.closed, p) > r + 0.004
            });
            for k in 0..n {
                if inside[k] != waste {
                    need[k] = FREE;
                }
            }
            // a tab as high as the cut is deep would be the whole wall: the app says it skips those
            let tabs = p.tabs && p.tab_h.unwrap_or(2.0) < depth - 1e-6;
            if tabs && p.tab_pts.is_none() {
                let per = |l: &Vec<P2>| -> f64 {
                    (0..l.len())
                        .map(|i| {
                            let (a, b) = (l[i], l[(i + 1) % l.len()]);
                            (a[0] - b[0]).hypot(a[1] - b[1])
                        })
                        .sum()
                };
                let w = p.tab_w.unwrap_or(5.0);
                let many = p.tab_n.unwrap_or(4.0).round().max(1.0);
                // an inside path is shorter than its outline: eight radii shorter at the most for the shapes drawn here
                let count = s
                    .closed
                    .iter()
                    .map(|l| {
                        let len = per(l) - if waste { 8.0 * r } else { 0.0 };
                        many.min((len / (2.2 * (w + 2.0 * r))).floor()).max(0.0) as usize
                    })
                    .sum();
                o.tabs = Some(Tabs {
                    path: path.clone(),
                    top: -depth + p.tab_h.unwrap_or(2.0),
                    width: w,
                    count,
                });
            }
            o.need = need;
        }
        K::Online => {
            let dist = g.distance(&s.closed, &s.open, r + 1.0);
            for (k, dist) in dist.iter().enumerate() {
                let e = (*dist as f64 - SIDE).max(0.0);
                if e <= r {
                    o.floor[k] = (-depth + c.rise(e.min(r)) - DOWN) as f32;
                }
                let e = *dist as f64 + 0.03;
                if e < r {
                    o.need[k] = (-depth + c.rise(e) + DOWN) as f32;
                }
            }
            if p.tabs && p.tab_h.unwrap_or(2.0) < depth - 1e-6 {
                // the line runs along the kerf's middle
                let path: Vec<bool> = dist.iter().map(|e| *e as f64 <= 0.75 * g.cell).collect();
                o.tabs = Some(Tabs {
                    path,
                    top: -depth + p.tab_h.unwrap_or(2.0),
                    width: p.tab_w.unwrap_or(5.0),
                    count: 0,
                });
            }
        }
        K::Pocket | K::Bore => {
            let dist = g.distance(&s.closed, &[], 2.0 * r + 1.0);
            let inside = g.inside(&s.closed);
            for k in 0..n {
                if inside[k] || (dist[k] as f64) < SIDE {
                    o.floor[k] = at_depth;
                }
            }
            bite(&mut o.floor, &dist);
            for u in &o.uses {
                let r = u.cutter.r;
                let c: Vec<bool> = (0..n).map(|k| inside[k] && dist[k] as f64 >= r).collect();
                let mut need = swept(g, &c, &u.cutter, -depth, &dist, &|p| {
                    field::holds(&s.closed, p) && field::gap(&s.closed, p) > r + 0.004
                });
                // a ball leaves ridges between its rings
                let ridge = if u.cutter.is_flat() {
                    0.0
                } else {
                    let half = u.tool.so.max(1.0) / 100.0 * r;
                    u.cutter.rise(half.min(r)) as f32
                };
                for k in 0..n {
                    if inside[k] {
                        need[k] += ridge;
                    } else {
                        need[k] = FREE;
                    }
                }
                lower(&mut o.need, &need);
            }
        }
        K::VCarve | K::Inlay | K::Plug => sloped(d, p, s, g, &mut o),
        K::Chamfer => {
            let (h_of, e) = (
                |w: f64| c.cone().map_or(0.0, |(tan, _)| w / tan),
                p.overrun.unwrap_or(1.0),
            );
            let (h, off) = (h_of(depth), c.half_width(e));
            o.deepest = -(h + e);
            let dist = g.distance(&s.closed, &[], 2.0 * r + 2.0);
            let inside = g.inside(&s.closed);
            let part_inside = p.side.as_deref() != Some("inside");
            for k in 0..n {
                let m = dist[k] as f64;
                if inside[k] == part_inside {
                    // the part: only the chamfer itself
                    o.floor[k] = (-(h_of((depth - m + SIDE).max(0.0))) - DOWN).min(0.0) as f32;
                    if m > depth + SIDE {
                        o.floor[k] = 0.0;
                    }
                    if m < depth - SIDE {
                        o.need[k] = (-h_of(depth - m) + h_of(SIDE) + DOWN) as f32;
                    }
                } else if m <= 2.0 * off + depth + 0.2 {
                    o.floor[k] = (-(h + e) - DOWN) as f32;
                }
            }
            // where the tip cannot run beside the edge the chamfer cannot be there
            let path: Vec<bool> = (0..n)
                .map(|k| inside[k] != part_inside && (dist[k] as f64 - off).abs() <= 0.7 * g.cell)
                .collect();
            let near = g.to_set(|k| path[k]);
            for k in 0..n {
                if near[k] as f64 > off + dist[k] as f64 + 0.15 * g.cell {
                    o.need[k] = FREE;
                }
            }
        }
        K::Drill => {
            for q in &s.points {
                g.near(*q, *q, r + SIDE, |k, at| {
                    let e = (at[0] - q[0]).hypot(at[1] - q[1]);
                    let f = (-depth + c.rise((e - SIDE).max(0.0)) - DOWN) as f32;
                    o.floor[k] = o.floor[k].min(f);
                    if e + 0.03 < r {
                        o.need[k] = o.need[k].min((-depth + c.rise(e + 0.03) + DOWN) as f32);
                    }
                });
            }
        }
        K::Draw => {
            let dist = g.distance(&s.closed, &s.open, r + p.join.unwrap_or(0.0) + 1.0);
            let inside = g.inside(&s.closed);
            for k in 0..n {
                let e = dist[k] as f64;
                if e <= r + SIDE + p.join.unwrap_or(0.0) || p.hatch.is_some() && inside[k] {
                    o.floor[k] = at_depth;
                }
            }
        }
        K::Flute => {
            let f = p.flute.clone().unwrap_or_default();
            let side = f.side.as_ref().map_or(0.0, |w| w.amp.abs());
            let dist = g.distance(&s.closed, &s.open, r + side + 1.0);
            let plain = f.rise.is_none()
                && f.side.is_none()
                && matches!(f.profile, patiocnc_core::flute::Profile::Constant);
            for (k, dist) in dist.iter().enumerate() {
                let e = (*dist as f64 - SIDE - side).max(0.0);
                if e <= r {
                    o.floor[k] = (-depth + c.rise(e) - DOWN).min(0.0) as f32;
                }
                let e = *dist as f64 + 0.03;
                if plain && e < r {
                    o.need[k] = (-depth + c.rise(e) + DOWN) as f32;
                }
            }
        }
        K::Photo => {
            if let Some(m) = &d.relief {
                let (w, h) = m.size();
                let hw = c.half_width(depth) + SIDE;
                for (k, floor) in o.floor.iter_mut().enumerate() {
                    let q = g.at(k);
                    if q[0] > m.x - hw
                        && q[0] < m.x + w + hw
                        && q[1] > m.y - hw
                        && q[1] < m.y + h + hw
                    {
                        *floor = at_depth;
                    }
                }
            }
        }
        K::Relief => {
            if let (Some(m), Some((lo, _))) = (&d.relief, model(d, g, depth, SIDE)) {
                let (w, h) = m.size();
                let big = o.uses.iter().map(|u| u.cutter.r).fold(0.0, f64::max);
                // the ground around a model is cleared so the tools have room beside its walls
                let reach = 4.0 * big + 2.0;
                for (k, lo) in lo.iter().enumerate() {
                    let q = g.at(k);
                    let out = (m.x - q[0])
                        .max(q[0] - m.x - w)
                        .max(m.y - q[1])
                        .max(q[1] - m.y - h);
                    if out <= reach {
                        o.floor[k] = lo - 0.05;
                    }
                    if out < -r && !p.f_off {
                        o.need[k] = 0.0;
                    }
                }
                if !p.f_off {
                    let left = ball_leaves(g, m, d, depth, c);
                    for (need, left) in o.need.iter_mut().zip(&left) {
                        if *need < 1.0 {
                            let bed = 0.05
                                + ((p.f_so.unwrap_or(u.tool.so) / 100.0 * r).powi(2) / (2.0 * r))
                                    as f32;
                            *need = left + bed + 0.1;
                        }
                    }
                }
            }
        }
    }
    if matches!(p.kind, K::Outside | K::Inside | K::Pocket) {
        o.skim = p.w_leave.unwrap_or(0.0).max(0.0);
    }
    o
}

/// The surface a finishing tool leaves when it stands as low as the model lets it at every sample.
fn ball_leaves(
    g: &Grid,
    _m: &patiocnc_core::model::Relief,
    d: &ProjectData,
    depth: f64,
    c: &Cutter,
) -> Vec<f32> {
    let Some((_, hi)) = model(d, g, depth, 0.5 * g.cell) else {
        return vec![FREE; g.len()];
    };
    let w = (c.r / g.cell).ceil() as i64;
    let disc: Vec<(i64, i64, f32)> = (-w..=w)
        .flat_map(|j| (-w..=w).map(move |i| (i, j)))
        .filter_map(|(i, j)| {
            let e = ((i * i + j * j) as f64).sqrt() * g.cell;
            (e <= c.r).then(|| (i, j, c.rise(e) as f32))
        })
        .collect();
    let (nx, ny) = (g.nx as i64, g.ny as i64);
    let run = |f: &[f32], up: bool| -> Vec<f32> {
        (0..nx * ny)
            .map(|k| {
                let (x, y) = (k % nx, k / nx);
                let mut b = if up { f32::NEG_INFINITY } else { f32::INFINITY };
                for (i, j, r) in &disc {
                    let (u, v) = (x + i, y + j);
                    if u >= 0 && v >= 0 && u < nx && v < ny {
                        let f = f[(v * nx + u) as usize];
                        b = if up { b.max(f - r) } else { b.min(f + r) };
                    }
                }
                b
            })
            .collect()
    };
    let mut v = run(&run(&hi, true), false);
    v.resize(g.len(), FREE);
    v
}

/// The kinds a V-bit cuts to a slope: V-carve, the inlay's pocket and its plug.
fn sloped(d: &ProjectData, p: &OpParams, s: &Shapes, g: &Grid, o: &mut Goal) {
    let u = o.uses[0].clone();
    let Some((tan, tip)) = u.cutter.cone() else {
        return;
    };
    let full = u.cutter.rise(u.cutter.r);
    let mill = o.uses.get(1).map(|u| u.cutter.clone());
    let rf = mill.as_ref().map_or(0.0, |c| c.r);
    let depth = match (p.kind, p.flat) {
        (K::VCarve, Some(f)) if f > 0.0 => f.min(p.depth),
        (K::VCarve, _) => p.depth,
        _ => p.depth.min(full),
    };
    let total = depth * tan;
    let dist = g.distance(&s.closed, &[], total.max(2.0 * rf) + 2.0 * u.cutter.r + 2.0);
    let inside = g.inside(&s.closed);
    // a round tip cannot reach the line where two slopes meet
    let blunt = tip * (1.0 / tan.atan().sin() - 1.0);
    let n = g.len();
    o.deepest = -depth;
    if p.kind == K::Plug {
        // the plug wedges on its walls: `start` under the top of its blank it is as large as the drawing, above that it
        // narrows at the bit's angle, and the slope goes on `above` under it (docs/engineering/inlay-fit.md)
        let room = p.fit.unwrap_or(0.3).max(0.0);
        let start = depth - room;
        let round = tip * (1.0 - tan.atan().sin());
        let above = (blunt + round + 0.3).max(1.0).min(full - start + blunt);
        let foot = start + above - blunt;
        let through = d.stock.t;
        o.deepest = -through.max(foot);
        let sg: Vec<f64> = (0..n)
            .map(|k| {
                if inside[k] {
                    dist[k] as f64
                } else {
                    -(dist[k] as f64)
                }
            })
            .collect();
        for (k, &e) in sg.iter().enumerate() {
            let boss = |e: f64| -(start - e / tan).clamp(0.0, foot);
            if e >= SIDE {
                o.floor[k] = if e - SIDE > start * tan {
                    0.0
                } else {
                    (boss(e - SIDE) - DOWN) as f32
                };
            } else if e > -above * tan + SIDE {
                o.floor[k] = (boss(e - SIDE) - DOWN) as f32;
            } else if -e < above * tan + 2.0 * rf + 2.0 * u.cutter.r + 1.0 {
                o.floor[k] = (-through.max(foot) - DOWN) as f32;
            }
            if e > SIDE && e < start * tan - SIDE {
                o.need[k] = (boss(e) + SIDE / tan + DOWN + blunt) as f32;
            } else if e <= SIDE && e > -above * tan + SIDE + round * tan {
                // the wall goes on outside the line, to where the tip rounds its foot
                o.need[k] = (boss(e) + SIDE / tan + DOWN + blunt) as f32;
            }
        }
        if let Some(c) = &mill {
            // the end mill goes round the foot of the slope, outside everything that is drawn: a hole is no way through
            let out = |p: P2| {
                !s.closed
                    .iter()
                    .any(|l| field::holds(std::slice::from_ref(l), p))
            };
            let reach = above * tan + c.r;
            let path: Vec<bool> = (0..n)
                .map(|k| (0.0..g.cell).contains(&(-sg[k] - reach)) && out(g.at(k)))
                .collect();
            let wall: Vec<f32> = sg
                .iter()
                .map(|e| (-e - above * tan).max(0.0) as f32)
                .collect();
            let mut need = swept(g, &path, c, -through, &wall, &|p| {
                out(p) && field::gap(&s.closed, p) > reach + 0.004
            });
            for k in 0..n {
                if sg[k] > -above * tan - SIDE || !out(g.at(k)) {
                    need[k] = FREE;
                }
            }
            lower(&mut o.need, &need);
        }
        return;
    }
    let flat = p.kind == K::Inlay || p.flat.is_some_and(|f| f > 0.0);
    // the V-bit of an inlay clears what the end mill leaves of the floor in rings, with ridges the room under the plug holds
    let cusp = if p.kind == K::Inlay {
        0.2 + 0.02
    } else {
        p.flat_cusp.unwrap_or(0.12) + 0.03
    };
    for k in 0..n {
        let e = dist[k] as f64;
        if inside[k] {
            o.floor[k] = (-((e + SIDE) / tan).min(depth) - DOWN) as f32;
            if e < total.min(u.cutter.r) {
                o.need[k] = (-(e / tan).min(depth) + SIDE / tan + DOWN + blunt) as f32;
            } else if flat {
                o.need[k] = (-(e / tan).min(depth) + cusp + DOWN + blunt) as f32;
            }
        } else if e < SIDE {
            o.floor[k] = (-(SIDE - e) / tan - DOWN) as f32;
        }
    }
}
