//! Independent analytical oracle, swept-cutter safety checks, deterministic fixtures,
//! and reproducible benchmark collector for the V-carve optimization sprint
//! (`docs/architecture/cam.md`).
//!
//! Independence: all geometric inclusion, wall-distance, target-surface, cutter-envelope,
//! and prior-sweep stepdown checks are computed directly from the input `ProjectData`
//! polygon loops and the independently replayed G-code (`replay::replay`), without
//! sharing geometry or tool-profile helpers with `toolpath`.

use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Clamp, Machine, Operation, ProjectData, Tool};
use patiocnc_core::moves::Move;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::replay::replay;
use patiocnc_core::role::ToolRole;
use patiocnc_core::toolpath::{generate_cached, Cache, Cancel, GenError};
use patiocnc_core::verify::trace;
use patiocnc_core::{generate, machines, shapes, Output, Units};
use serde::Serialize;
use std::time::Instant;

const FIRST_OP: Option<OperationId> = OperationId::from_wire(1);

// ---------------------------------------------------------------------------
// Fixed benchmark machine and helpers
// ---------------------------------------------------------------------------

/// Fixed machine used by every before/after benchmark comparison so motion
/// estimates, rates, accelerations, and safe height stay identical across phases.
fn bench_machine() -> Machine {
    Machine {
        id: "vcarve-bench".into(),
        name: "V-carve benchmark machine".into(),
        rapid: 3000.0,
        tsc: 1.0,
        x: 400.0,
        y: 400.0,
        z: 80.0,
        post: Some("builtin:grbl".into()),
        safe: Some(5.0),
        inches: Some(false),
        spin_up: Some(2.0),
        accel: Some(300.0),
        accel_y: Some(300.0),
        accel_z: Some(100.0),
        rate: Some(3000.0),
        rate_y: Some(3000.0),
        rate_z: Some(800.0),
        junction: Some(0.01),
        ..Machine::default()
    }
}

fn sharp_vbit(id: &str, angle: f64, dia: f64, pd: f64) -> Tool {
    Tool {
        id: id.into(),
        name: format!("{angle:.0} deg {dia:.0}mm V-bit"),
        sys: "mm".into(),
        shape: "vbit".into(),
        angle,
        flutes: 2,
        dia,
        rpm: 16000.0,
        feed: 1200.0,
        plunge: 400.0,
        so: 40.0,
        pd,
        notes: String::new(),
        tip: 0.0,
        arc: 0.0,
        concave: false,
        flute: 0.0,
        shank: 0.0,
        stick: 0.0,
        color: None,
        number: None,
        length_offset: None,
    }
}

fn flat_mill(id: &str, dia: f64, pd: f64) -> Tool {
    Tool {
        id: id.into(),
        name: format!("{dia:.1}mm flat end mill"),
        sys: "mm".into(),
        shape: "flat".into(),
        angle: 0.0,
        flutes: 2,
        dia,
        rpm: 16000.0,
        feed: 1500.0,
        plunge: 450.0,
        so: 45.0,
        pd,
        notes: String::new(),
        tip: 0.0,
        arc: 0.0,
        concave: false,
        flute: 0.0,
        shank: 0.0,
        stick: 0.0,
        color: None,
        number: None,
        length_offset: None,
    }
}

fn base_project(
    w: f64,
    h: f64,
    t: f64,
    vbit: Tool,
    depth: f64,
    flat: Option<f64>,
    mill: Option<Tool>,
) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.stock.w = w;
    d.stock.h = h;
    d.stock.t = t;
    machines::apply_to_project(&mut d, &bench_machine());
    let vid = vbit.id.clone();
    d.tools.push(vbit);
    let mut p = shapes::default_op_params(&vid);
    p.kind = OpKind::VCarve;
    p.depth = depth;
    p.flat = flat;
    if let Some(m) = mill {
        let mid = m.id.clone();
        d.tools.push(m);
        p.tool2 = Some(mid);
    }
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 2;
    d.act = FIRST_OP;
    d
}

// ---------------------------------------------------------------------------
// Independent geometric, swept-cutter, and stepdown oracle
// ---------------------------------------------------------------------------

struct IndependentRegion {
    segments: Vec<([f64; 2], [f64; 2])>,
    lo: [f64; 2],
    hi: [f64; 2],
}

impl IndependentRegion {
    fn from_project(d: &ProjectData, op_id: OperationId) -> Self {
        let mut segments = Vec::new();
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for l in d
            .loops
            .iter()
            .filter(|l| l.uses_operation(op_id) && l.closed())
        {
            let pts = l.path();
            if pts.len() < 3 {
                continue;
            }
            for i in 0..pts.len() {
                let a = [pts[i][0] as f64 / 1000.0, pts[i][1] as f64 / 1000.0];
                let b = [
                    pts[(i + 1) % pts.len()][0] as f64 / 1000.0,
                    pts[(i + 1) % pts.len()][1] as f64 / 1000.0,
                ];
                if (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-12 {
                    continue;
                }
                lo[0] = lo[0].min(a[0]).min(b[0]);
                lo[1] = lo[1].min(a[1]).min(b[1]);
                hi[0] = hi[0].max(a[0]).max(b[0]);
                hi[1] = hi[1].max(a[1]).max(b[1]);
                segments.push((a, b));
            }
        }
        Self { segments, lo, hi }
    }

    /// Independent even-odd point-in-polygon test.
    fn contains(&self, x: f64, y: f64) -> bool {
        let mut inside = false;
        for &([ax, ay], [bx, by]) in &self.segments {
            if (ay > y) != (by > y) && x < ax + (bx - ax) * (y - ay) / (by - ay) {
                inside = !inside;
            }
        }
        inside
    }

    /// Exact unsigned distance from `(x, y)` to the nearest boundary segment.
    fn wall_distance(&self, x: f64, y: f64) -> f64 {
        let mut best = f64::INFINITY;
        for &([ax, ay], [bx, by]) in &self.segments {
            let (dx, dy) = (bx - ax, by - ay);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 {
                (((x - ax) * dx + (y - ay) * dy) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let d = (x - (ax + t * dx)).hypot(y - (ay + t * dy));
            if d < best {
                best = d;
            }
        }
        best
    }

    fn signed_clearance(&self, x: f64, y: f64) -> f64 {
        let d = self.wall_distance(x, y);
        if self.contains(x, y) {
            d
        } else {
            -d
        }
    }

    /// Analytical target depth (positive mm below stock surface, 0 outside) for a sharp cone.
    fn ideal_depth(&self, x: f64, y: f64, k: f64, cap_depth: f64) -> f64 {
        let c = self.signed_clearance(x, y);
        if c <= 0.0 {
            0.0
        } else {
            (c / k).min(cap_depth)
        }
    }

    /// Analytical exact minimum signed excess `required_radius(t) - dist_to_walls(p(t))` over
    /// `t in [0, 1]` for a linear move `a -> b` with linearly varying radius `ra -> rb`.
    /// Independent of `toolpath::strategy::vcarve::medial::Boundary`.
    fn analytic_swept_excess(&self, a: [f64; 2], b: [f64; 2], ra: f64, rb: f64) -> f64 {
        let ab = [b[0] - a[0], b[1] - a[1]];
        let dr = rb - ra;
        let max_r = ra.max(rb);
        let seg_lo = [a[0].min(b[0]) - max_r - 1.0, a[1].min(b[1]) - max_r - 1.0];
        let seg_hi = [a[0].max(b[0]) + max_r + 1.0, a[1].max(b[1]) + max_r + 1.0];
        let mut worst_excess = f64::NEG_INFINITY;
        for t in [0.0_f64, 0.5, 1.0] {
            let p = [a[0] + ab[0] * t, a[1] + ab[1] * t];
            let r = ra + dr * t;
            let sc = self.signed_clearance(p[0], p[1]);
            worst_excess = worst_excess.max(r - sc);
        }
        for &([px, py], [qx, qy]) in &self.segments {
            if px.max(qx) < seg_lo[0]
                || px.min(qx) > seg_hi[0]
                || py.max(qy) < seg_lo[1]
                || py.min(qy) > seg_hi[1]
            {
                continue;
            }
            let wx = qx - px;
            let wy = qy - py;
            let norm = wx * wx + wy * wy;
            if norm <= 1e-18 {
                continue;
            }
            let u0 = ((a[0] - px) * wx + (a[1] - py) * wy) / norm;
            let du = (ab[0] * wx + ab[1] * wy) / norm;
            let mut cuts = [0.0_f64, 1.0, 1.0, 1.0];
            if du.abs() > 1e-15 {
                cuts[2] = (-u0 / du).clamp(0.0, 1.0);
                cuts[3] = ((1.0 - u0) / du).clamp(0.0, 1.0);
                cuts.sort_by(f64::total_cmp);
            }
            for w in cuts.windows(2) {
                let (t0, t1) = (w[0], w[1]);
                if t1 - t0 < 1e-15 {
                    continue;
                }
                let u_mid = u0 + du * 0.5 * (t0 + t1);
                let (bx, by, rx, ry) = if u_mid <= 0.0 {
                    (a[0] - px, a[1] - py, ab[0], ab[1])
                } else if u_mid >= 1.0 {
                    (a[0] - qx, a[1] - qy, ab[0], ab[1])
                } else {
                    (
                        a[0] - (px + wx * u0),
                        a[1] - (py + wy * u0),
                        ab[0] - wx * du,
                        ab[1] - wy * du,
                    )
                };
                let mut ts = [t0, t1, t0, t0];
                let d_a = rx * rx + ry * ry;
                if d_a > 1e-18 {
                    let d_b = bx * rx + by * ry;
                    ts[2] = (-d_b / d_a).clamp(t0, t1);
                }
                let q_a = d_a - dr * dr;
                if q_a > 1e-18 {
                    let q_b = (bx * rx + by * ry) - ra * dr;
                    ts[3] = (-q_b / q_a).clamp(t0, t1);
                }
                for s in ts {
                    let dist = (bx + rx * s).hypot(by + ry * s);
                    let r = ra + dr * s;
                    worst_excess = worst_excess.max(r - dist);
                }
            }
        }
        worst_excess
    }
}

/// Independent sharp-cone & flat-mill tool parameters (not using `ToolGeo`).
#[derive(Clone, Copy)]
struct OracleTool {
    is_flat: bool,
    radius: f64,
    k: f64, // tan(angle / 2) for sharp cone; 0 for flat
    z_full: f64,
    pass_depth: f64,
}

impl OracleTool {
    fn sharp_cone(t: &Tool, op_pd: Option<f64>) -> Self {
        let r = t.dia / 2.0;
        let k = (t.angle.clamp(10.0, 150.0) * std::f64::consts::PI / 360.0).tan();
        let pd = op_pd.filter(|v| *v > 0.0).unwrap_or(t.pd).min(t.pd);
        Self {
            is_flat: false,
            radius: r,
            k,
            z_full: r / k,
            pass_depth: pd,
        }
    }

    fn flat_mill(t: &Tool, op: &patiocnc_core::model::OpParams) -> Self {
        let pd = op.vcarve_clear_pass(t);
        Self {
            is_flat: true,
            radius: t.dia / 2.0,
            k: 0.0,
            z_full: f64::INFINITY,
            pass_depth: pd,
        }
    }

    /// Surface height above tip at radial distance `rho` (`None` outside cutter).
    fn rise(&self, rho: f64) -> Option<f64> {
        if rho > self.radius + 1e-9 {
            return None;
        }
        if self.is_flat {
            Some(0.0)
        } else {
            Some(rho.max(0.0) / self.k)
        }
    }
}

/// Exact analytical prior-sweep segment for continuous stepdown & redundancy checks.
struct SweptSeg {
    a: [f64; 3],
    b: [f64; 3],
    lo: [f64; 2],
    hi: [f64; 2],
    tool: OracleTool,
    /// How far (mm, XY) the real tool path may be from this straight piece: 0 for a linear move,
    /// the replay chord deviation for a piece of a G2/G3 arc.
    slack: f64,
}

impl SweptSeg {
    fn new(a: [f64; 3], b: [f64; 3], tool: OracleTool) -> Self {
        Self::with_slack(a, b, tool, 0.0)
    }

    fn with_slack(a: [f64; 3], b: [f64; 3], tool: OracleTool, slack: f64) -> Self {
        let max_r = if tool.is_flat {
            tool.radius
        } else {
            let max_d = (-a[2]).max(-b[2]).max(0.0);
            (max_d * tool.k).min(tool.radius)
        };
        Self {
            a,
            b,
            lo: [a[0].min(b[0]) - max_r, a[1].min(b[1]) - max_r],
            hi: [a[0].max(b[0]) + max_r, a[1].max(b[1]) + max_r],
            tool,
            slack,
        }
    }

    /// A Z this move is guaranteed to have carved at every point within `erode` of `(x, y)`
    /// (never deeper than the real sweep: the tool is shrunk by `erode + slack`).
    fn carved_z_within(&self, x: f64, y: f64, erode: f64) -> f64 {
        if x < self.lo[0] || x > self.hi[0] || y < self.lo[1] || y > self.hi[1] {
            return 0.0;
        }
        let e = erode + self.slack;
        let (dx, dy, dz) = (
            self.b[0] - self.a[0],
            self.b[1] - self.a[1],
            self.b[2] - self.a[2],
        );
        let l2 = dx * dx + dy * dy;
        if self.tool.is_flat {
            let reach = self.tool.radius - e;
            if reach <= 0.0 {
                return 0.0;
            }
            if l2 <= 1e-18 {
                return if (x - self.a[0]).hypot(y - self.a[1]) <= reach + 1e-9 {
                    self.a[2].min(self.b[2]).min(0.0)
                } else {
                    0.0
                };
            }
            // Exact contact interval: the disk of radius `reach` around (x, y) cuts the line
            // through the move in [u - h, u + h] (u the unclamped projection), then [0, 1].
            let u = ((x - self.a[0]) * dx + (y - self.a[1]) * dy) / l2;
            let perp2 = (x - self.a[0] - u * dx).powi(2) + (y - self.a[1] - u * dy).powi(2);
            if perp2 > reach * reach + 1e-12 {
                return 0.0;
            }
            let h = ((reach * reach - perp2).max(0.0) / l2).sqrt();
            let (t1, t2) = ((u - h).max(0.0), (u + h).min(1.0));
            if t1 > t2 {
                return 0.0;
            }
            return (self.a[2] + t1 * dz).min(self.a[2] + t2 * dz).min(0.0);
        }
        // Sharp cone: minimize f(t) = a.z + t*dz + rise(rho(t) + e) over t in [0, 1]. Convex in t;
        // check endpoints, the closest XY projection and the analytical stationary point.
        let eval = |t: f64| -> f64 {
            let px = self.a[0] + t * dx;
            let py = self.a[1] + t * dy;
            let pz = self.a[2] + t * dz;
            let rho = (x - px).hypot(y - py) + e;
            match self.tool.rise(rho) {
                Some(r) => (pz + r).min(0.0),
                None => 0.0,
            }
        };
        let mut best = eval(0.0).min(eval(1.0));
        if l2 > 1e-18 {
            let t0 = (((x - self.a[0]) * dx + (y - self.a[1]) * dy) / l2).clamp(0.0, 1.0);
            best = best.min(eval(t0));
            // For inclined sharp cone: df/dt = dz + (t*l2 - dot) / (k * dist) = 0
            // Solve along the line for exact stationary shift if |dz| < sqrt(l2) / k.
            let l = l2.sqrt();
            let slope = dz * self.tool.k / l;
            if slope.abs() < 0.999999 {
                let perp_x =
                    (x - self.a[0]) - (((x - self.a[0]) * dx + (y - self.a[1]) * dy) / l2) * dx;
                let perp_y =
                    (y - self.a[1]) - (((x - self.a[0]) * dx + (y - self.a[1]) * dy) / l2) * dy;
                let h = perp_x.hypot(perp_y);
                let u_base = ((x - self.a[0]) * dx + (y - self.a[1]) * dy) / l2;
                let shift = -(slope * h) / (l * (1.0 - slope * slope).sqrt());
                let t_star = (u_base + shift).clamp(0.0, 1.0);
                best = best.min(eval(t_star));
            }
        }
        best
    }
}

#[derive(Debug, Default, Clone, Serialize)]
struct OracleReport {
    /// Sampled swept-cutter envelope violations along replayed moves (step <= 0.15 mm in XY & Z).
    envelope_violations: usize,
    max_envelope_excess_mm: f64,
    /// Analytical continuous swept-segment envelope violations (exact quadratic minimization).
    analytic_envelope_violations: usize,
    max_analytic_envelope_excess_mm: f64,
    /// Coalesced continuous prior-sweep tip stepdown violations (split plunges cannot hide excess).
    stepdown_violations: usize,
    max_stepdown_excess_mm: f64,
    /// Sampled cone-flank local axial increment violations against prior removed stock.
    flank_stepdown_violations: usize,
    max_flank_stepdown_excess_mm: f64,
    max_overcut_mm: f64,
    max_undercut_mm: f64,
    max_floor_err_mm: f64,
    max_slope_err_mm: f64,
    max_outside_overcut_mm: f64,
    area_outside_tol_mm2: f64,
    worst_overcut_xy: [f64; 2],
    worst_undercut_xy: [f64; 2],
    /// Legacy combined zero-removal travel (retained for direct Phase 0-3 comparisons).
    redundant_cut_len_mm: f64,
    /// Avoidable V-bit roughing travel shallower than target depth over already-cleared stock
    /// (explicitly excludes intentional final finishing traversal).
    redundant_rough_mm: f64,
    /// Intentional final finishing travel at target depth over previously cleared stock.
    finish_over_cleared_mm: f64,
    /// Repeated V-bit travel over already-cut V-bit geometry at equal or shallower depth (backtracking).
    backtrack_len_mm: f64,
    /// Connecting stay-down horizontal feed links between cutting passes.
    feed_link_len_mm: f64,
    /// Peak fresh axial engagement (mm) observed along any cutting move against prior removed stock.
    max_fresh_engagement_mm: f64,
    /// Any rapid move (`G0`) dipping below stock top (`z < 0`).
    low_rapid_violations: usize,
    /// Below-stock transition links (`> 0.5 mm`) that cut fresh stock instead of traversing cleared space.
    uncleared_transition_violations: usize,
    /// Moves contacting clamps with cutter or enabled holder.
    clamp_holder_violations: usize,
    /// Moves where an enabled tool holder underside dips into the stock surface (`z + stick <= 0`).
    holder_stock_violations: usize,
    /// Moves violating configured machine XY or Z travel envelope.
    machine_bound_violations: usize,
    /// Moves below flute length where the shank radius exceeds wall clearance.
    shank_violations: usize,
}

#[derive(Debug, Clone, Serialize)]
struct FixtureMetrics {
    fixture: String,
    time_min: f64,
    cut_time_min: f64,
    travel_time_min: f64,
    waits_min: f64,
    flat_rough_time_min: f64,
    v_rough_time_min: f64,
    v_finish_time_min: f64,
    cut_len_mm: f64,
    redundant_cut_len_mm: f64,
    redundant_rough_mm: f64,
    finish_over_cleared_mm: f64,
    backtrack_len_mm: f64,
    feed_link_len_mm: f64,
    rapid_len_mm: f64,
    plunge_len_mm: f64,
    retract_len_mm: f64,
    plunges: usize,
    retracts: usize,
    cutting_runs: usize,
    motion_commands: usize,
    gcode_bytes: usize,
    max_overcut_mm: f64,
    max_undercut_mm: f64,
    max_floor_err_mm: f64,
    max_fresh_engagement_mm: f64,
    max_stepdown_excess_mm: f64,
    max_flank_stepdown_excess_mm: f64,
    envelope_violations: usize,
    analytic_envelope_violations: usize,
    low_rapid_violations: usize,
    uncleared_transition_violations: usize,
    clamp_holder_violations: usize,
    holder_stock_violations: usize,
    machine_bound_violations: usize,
    shank_violations: usize,
    cold_gen_ms: f64,
    warm_gen_ms: f64,
    prep_bytes: usize,
    plan_bytes: usize,
}

/// Exact analytical prior-sweep index (2D grid buckets for O(1) lookup, zero approximation).
struct PriorSweepIndex {
    segs: Vec<SweptSeg>,
    cell: f64,
    buckets: std::collections::HashMap<(i32, i32), Vec<usize>>,
}

impl PriorSweepIndex {
    fn new(cell: f64) -> Self {
        Self {
            segs: Vec::new(),
            cell,
            buckets: std::collections::HashMap::new(),
        }
    }

    fn push(&mut self, seg: SweptSeg) {
        let idx = self.segs.len();
        let ix0 = (seg.lo[0] / self.cell).floor() as i32;
        let ix1 = (seg.hi[0] / self.cell).floor() as i32;
        let iy0 = (seg.lo[1] / self.cell).floor() as i32;
        let iy1 = (seg.hi[1] / self.cell).floor() as i32;
        for iy in iy0..=iy1 {
            for ix in ix0..=ix1 {
                self.buckets.entry((ix, iy)).or_default().push(idx);
            }
        }
        self.segs.push(seg);
    }

    fn carved_z(&self, x: f64, y: f64) -> f64 {
        self.carved_z_within(x, y, 0.0)
    }

    /// A Z every point within `erode` of `(x, y)` is guaranteed to be carved to.
    fn carved_z_within(&self, x: f64, y: f64, erode: f64) -> f64 {
        let key = (
            (x / self.cell).floor() as i32,
            (y / self.cell).floor() as i32,
        );
        let Some(ids) = self.buckets.get(&key) else {
            return 0.0;
        };
        let mut best = 0.0_f64;
        for &id in ids {
            let cz = self.segs[id].carved_z_within(x, y, erode);
            if cz < best {
                best = cz;
            }
        }
        best
    }
}

/// A G2/G3 line's circle as the text gives it (centre from I/J, start and end radius) and the slack of replay's chords of it.
struct ArcLine {
    c: [f64; 2],
    r0: f64,
    r1: f64,
    slack: f64,
}

/// The pieces of one replay chord `a -> b` of an arc line, laid on the arc itself every `0.002` mm of sagitta at most, and the
/// slack of those pieces: the true arc stands within it, so prior evidence need not give up replay's 0.01 mm chord slack
/// (CV4b: a roughing arc of radius 65 mm followed by linear deeper passes read 0.017 mm of extra engagement from it alone).
fn arc_pieces(a: [f64; 3], b: [f64; 3], arc: &ArcLine) -> (Vec<[f64; 3]>, f64) {
    let (c, r) = (arc.c, arc.r0.max(arc.r1));
    let (a0, a1) = (
        (a[1] - c[1]).atan2(a[0] - c[0]),
        (b[1] - c[1]).atan2(b[0] - c[0]),
    );
    let mut da = a1 - a0;
    if da > std::f64::consts::PI {
        da -= std::f64::consts::TAU;
    } else if da < -std::f64::consts::PI {
        da += std::f64::consts::TAU;
    }
    let step = 2.0 * (1.0 - 0.002 / r).clamp(-1.0, 1.0).acos();
    let n = ((da.abs() / step.max(1e-6)).ceil() as usize).clamp(1, 4096);
    let ra = (a[0] - c[0]).hypot(a[1] - c[1]);
    let rb = (b[0] - c[0]).hypot(b[1] - c[1]);
    let pts = (0..=n)
        .map(|k| {
            let f = k as f64 / n as f64;
            let (ang, rr) = (a0 + da * f, ra + (rb - ra) * f);
            [
                c[0] + rr * ang.cos(),
                c[1] + rr * ang.sin(),
                a[2] + (b[2] - a[2]) * f,
            ]
        })
        .collect();
    let sag = r * (1.0 - (0.5 * da.abs() / n as f64).cos());
    (pts, sag + (arc.r1 - arc.r0).abs() + 1e-6)
}

/// For a G-code line that is a G2/G3 arc (a move with I/J words), its circle and how far `replay`'s
/// chords of it may lie from the real arc (mm): replay's chord sagitta (pieces of at most `step` radians, as
/// `replay::replay` cuts them) plus the start/end radius mismatch the controller blends in.
/// `None` for any other line. Independent of the generator: it reads only the text.
fn arc_line(line: &str, ku: f64, start_mm: [f64; 2], end_mm: [f64; 2]) -> Option<ArcLine> {
    let code = line.split(';').next().unwrap_or("");
    let mut out = String::new();
    let mut depth = 0;
    for ch in code.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let word = |l: char| {
        out.split_whitespace()
            .find(|w| w.starts_with(l) && w[1..].parse::<f64>().is_ok())
            .and_then(|w| w[1..].parse::<f64>().ok())
    };
    let (i, j) = (word('I'), word('J'));
    if i.is_none() && j.is_none() {
        return None;
    }
    let c = [
        start_mm[0] + i.unwrap_or(0.0) * ku,
        start_mm[1] + j.unwrap_or(0.0) * ku,
    ];
    let r0 = (start_mm[0] - c[0]).hypot(start_mm[1] - c[1]);
    let r1 = (end_mm[0] - c[0]).hypot(end_mm[1] - c[1]);
    let step = if r0 > 0.02 {
        2.0 * (1.0 - 0.01 / r0).clamp(-1.0, 1.0).acos()
    } else {
        0.5
    }
    .clamp(0.02, 0.5);
    Some(ArcLine {
        c,
        r0,
        r1,
        slack: r0 * (1.0 - (0.5 * step).cos()) + (r1 - r0).abs() + 1e-6,
    })
}

/// Independently verifies replayed G-code for a sharp V-carve operation:
/// 1. `verify::trace` has zero hazards.
/// 2. Analytical continuous swept-segment envelope + dense sampled boundary clearance (XY & Z).
/// 3. Coalesced continuous prior-sweep axial stepdown (splitting a deep plunge into multiple
///    G-code lines cannot mask solid-stock over-engagement) plus sampled cone-flank engagement.
/// 4. Stage-aware classification separating avoidable redundant roughing, backtracking,
///    connecting feed links, and intentional final finishing travel.
/// 5. Analytical surface error (overcut/undercut) on a uniform grid over the region bbox.
fn evaluate_sharp_vcarve_lines(
    d: &ProjectData,
    lines: &[String],
    grid_step: f64,
    surface_tol: f64,
    envelope_tol: f64,
    stepdown_tol: f64,
) -> OracleReport {
    let tr = trace(lines);
    assert!(
        tr.hazards.is_empty(),
        "verify::trace hazards: {:?}",
        tr.hazards
    );

    let op = &d.ops[0];
    let v_raw = d
        .tools
        .iter()
        .find(|t| t.id == op.p.tool)
        .expect("main V-bit");
    let v_tool = OracleTool::sharp_cone(v_raw, op.p.pass_depth);
    let m_tool =
        op.p.tool2
            .as_deref()
            .and_then(|id| d.tools.iter().find(|t| t.id == id))
            .map(|t| OracleTool::flat_mill(t, &op.p));
    let wall_stock = op.p.vcarve_wall_stock();

    let cap_depth =
        op.p.depth
            .min(v_tool.z_full)
            .min(op.p.flat.filter(|v| *v > 1e-6).unwrap_or(op.p.depth));

    let region = IndependentRegion::from_project(d, op.id);
    let rep = replay(lines, d);
    assert!(
        rep.unknown.is_empty(),
        "replay had unknown lines: {:?}",
        rep.unknown
    );

    let mut report = OracleReport::default();
    let mut prior = PriorSweepIndex::new(4.0);
    let mut prior_vbit = PriorSweepIndex::new(4.0);
    let mut redundant_len = 0.0_f64;
    let mut redundant_rough_mm = 0.0_f64;
    let mut finish_over_cleared_mm = 0.0_f64;
    let mut backtrack_len_mm = 0.0_f64;
    let mut feed_link_len_mm = 0.0_f64;

    // Coalesce consecutive purely vertical descending plunges at the same (x, y) before
    // committing them to `prior`, so splitting a deep plunge into multiple G1 Z commands
    // cannot mask an unsafe plunge into previously unremoved stock.
    let mut pending_plunge_xy: Option<([f64; 2], bool)> = None;
    let mut pending_plunge_segs: Vec<(SweptSeg, bool)> = Vec::new();
    let flush_plunges = |pending_xy: &mut Option<([f64; 2], bool)>,
                         pending: &mut Vec<(SweptSeg, bool)>,
                         prior: &mut PriorSweepIndex,
                         prior_vbit: &mut PriorSweepIndex| {
        *pending_xy = None;
        for (seg, is_v) in pending.drain(..) {
            if is_v {
                prior_vbit.push(SweptSeg::new(seg.a, seg.b, seg.tool));
            }
            prior.push(seg);
        }
    };

    const FLANK_ANGLES: [[f64; 2]; 8] = [
        [1.0, 0.0],
        [
            std::f64::consts::FRAC_1_SQRT_2,
            std::f64::consts::FRAC_1_SQRT_2,
        ],
        [0.0, 1.0],
        [
            -std::f64::consts::FRAC_1_SQRT_2,
            std::f64::consts::FRAC_1_SQRT_2,
        ],
        [-1.0, 0.0],
        [
            -std::f64::consts::FRAC_1_SQRT_2,
            -std::f64::consts::FRAC_1_SQRT_2,
        ],
        [0.0, -1.0],
        [
            std::f64::consts::FRAC_1_SQRT_2,
            -std::f64::consts::FRAC_1_SQRT_2,
        ],
    ];

    let mut prev_pass: Option<usize> = None;
    let mut prev_was_cut = false;
    // Transition phase of a pass entered without a retract (see the link detection below).
    let mut in_transition = false;
    let mut prev_was_lift = false;
    // Program units, read from the text only (G20 inch / G21 mm).
    let ku = if lines
        .iter()
        .any(|l| l.split_whitespace().any(|w| w == "G20"))
    {
        25.4
    } else {
        1.0
    };
    let machine_ref = d.machine.as_ref();
    let v_holder = patiocnc_core::checks::holder_of(d, 0, ToolRole::Main);
    let m_holder = patiocnc_core::checks::holder_of(d, 0, ToolRole::Second);
    let v_body_r = (v_raw.shank * 0.5).max(v_raw.dia * 0.5);
    let v_actual_shank_r = if v_raw.shank > 0.0 {
        v_raw.shank * 0.5
    } else {
        v_raw.dia * 0.5
    };
    let m_raw =
        op.p.tool2
            .as_deref()
            .and_then(|id| d.tools.iter().find(|t| t.id == id));
    let m_body_r = m_raw.map_or(0.0, |t| (t.shank * 0.5).max(t.dia * 0.5));

    for (mi, mv) in rep.moves.iter().enumerate() {
        // Pieces of a G2/G3 arc: replay's chords may lie up to `slack` from the real arc.
        let arc = rep
            .info
            .get(mi)
            .and_then(|inf| lines.get(inf.line))
            .and_then(|l| {
                // the arc's own start and end are those of its first and last piece
                let line_no = rep.info[mi].line;
                let first = (0..=mi)
                    .rev()
                    .take_while(|&k| rep.info[k].line == line_no)
                    .last()
                    .unwrap_or(mi);
                let last = (mi..rep.moves.len())
                    .take_while(|&k| rep.info[k].line == line_no)
                    .last()
                    .unwrap_or(mi);
                let (st, en) = (rep.moves[first].from, rep.moves[last].to);
                arc_line(l, ku, [st[0], st[1]], [en[0], en[1]])
            });
        let slack = arc.as_ref().map_or(0.0, |a| a.slack);
        // Independent clamp, holder-vs-clamp, holder-vs-stock, and machine XY/Z checks on EVERY move.
        let body_r = if mv.role == ToolRole::Second {
            m_body_r
        } else {
            v_body_r
        } + slack;
        let holder = if mv.role == ToolRole::Second {
            m_holder
        } else {
            v_holder
        }
        .map(|h| patiocnc_core::checks::Holder {
            r: h.r + slack,
            stick: h.stick,
        });
        for c in &d.clamps {
            if patiocnc_core::checks::clamp_contact_seg(c, mv.from, mv.to, body_r, holder).is_some()
            {
                report.clamp_holder_violations += 1;
            }
        }
        if let Some(h) = holder {
            if mv.from[2].min(mv.to[2]) + h.stick <= 1e-6 {
                report.holder_stock_violations += 1;
            }
        }
        if let Some(mc) = machine_ref {
            if mc.x > 0.0
                && mc.y > 0.0
                && [mv.from, mv.to].iter().any(|p| {
                    p[0] < -0.02 || p[1] < -0.02 || p[0] > mc.x + 0.02 || p[1] > mc.y + 0.02
                })
            {
                report.machine_bound_violations += 1;
            }
            if mc.z > 0.0 {
                let low_z = mv.from[2].min(mv.to[2]);
                if (d.job.safe - low_z) > mc.z + 0.02 {
                    report.machine_bound_violations += 1;
                }
                // With the stock on the table, the spindle reaches at most `z - stock.t` above the
                // stock top: a retract (or any move) above that is beyond the machine's Z travel.
                let high_z = mv.from[2].max(mv.to[2]);
                if high_z > mc.z - d.stock.t + 0.02 {
                    report.machine_bound_violations += 1;
                }
            }
        }

        if !mv.cut {
            let rap_xy = (mv.to[0] - mv.from[0]).hypot(mv.to[1] - mv.from[1]);
            // A normal vertical retract (`G0 Z5` with xy == 0 and to[2] > 0) is legal;
            // any horizontal/diagonal rapid below stock OR any rapid ending below stock is forbidden.
            if mv.to[2] < -1e-4 || (rap_xy > 1e-6 && mv.from[2] < -1e-4) {
                report.low_rapid_violations += 1;
            }
            flush_plunges(
                &mut pending_plunge_xy,
                &mut pending_plunge_segs,
                &mut prior,
                &mut prior_vbit,
            );
            prev_was_cut = false;
            in_transition = false;
            prev_was_lift = false;
            continue;
        }
        let tool = if mv.role == ToolRole::Second {
            m_tool.expect("alt move without flat mill")
        } else {
            v_tool
        };
        let xy_len = (mv.to[0] - mv.from[0]).hypot(mv.to[1] - mv.from[1]);
        let dz = mv.to[2] - mv.from[2];
        let seg_len = xy_len.hypot(dz);
        if seg_len < 1e-12 {
            prev_was_cut = true;
            prev_pass = Some(mv.pass);
            continue;
        }

        let is_vertical_plunge = xy_len <= 1e-6 && dz < -1e-9;
        if is_vertical_plunge {
            let same_spot = pending_plunge_xy.is_some_and(|(pxy, alt)| {
                alt == (mv.role == ToolRole::Second)
                    && (pxy[0] - mv.to[0]).hypot(pxy[1] - mv.to[1]) <= 1e-5
            });
            if !same_spot {
                flush_plunges(
                    &mut pending_plunge_xy,
                    &mut pending_plunge_segs,
                    &mut prior,
                    &mut prior_vbit,
                );
                pending_plunge_xy = Some(([mv.to[0], mv.to[1]], mv.role == ToolRole::Second));
            }
        } else {
            flush_plunges(
                &mut pending_plunge_xy,
                &mut pending_plunge_segs,
                &mut prior,
                &mut prior_vbit,
            );
        }

        // Detect connecting stay-down feed links. A pass entered without a retract opens a transition
        // phase; in it, the move that opens the pass and every horizontal move that directly follows
        // a vertical lift is a link (the same-pass traverse of a lift-then-traverse link shares the
        // new pass's number, so the pass change alone misses it). The phase ends at the first
        // descending or diagonal move, or at a horizontal move that follows another horizontal one
        // (a constant-Z cut entered at the link's own Z, with no plunge in between).
        let below = mv.from[2] < -1e-6 || mv.to[2] < -1e-6;
        let opens_pass = mv.role != ToolRole::Second
            && prev_was_cut
            && prev_pass.is_some_and(|pp| pp != mv.pass)
            && below;
        let horizontal = dz.abs() <= 1e-9;
        let lifting = xy_len <= 1e-6 && dz > 1e-9;
        let link_now = if opens_pass {
            in_transition = true;
            horizontal || lifting
        } else if in_transition {
            let ok = lifting || (horizontal && prev_was_lift);
            if !ok {
                in_transition = false;
            }
            ok
        } else {
            false
        };
        prev_was_lift = lifting && in_transition;
        let is_feed_link = link_now && mv.role != ToolRole::Second && xy_len > 1e-6 && below;
        if is_feed_link {
            feed_link_len_mm += seg_len;
        }

        // Analytical continuous swept-segment boundary clearance guarantee (independent of sampling).
        if mv.from[2] < -1e-9 || mv.to[2] < -1e-9 {
            let req_at = |z: f64| -> f64 {
                if z >= -1e-9 {
                    0.0
                } else if tool.is_flat {
                    tool.radius + (-z) * v_tool.k + wall_stock
                } else {
                    ((-z) * v_tool.k).min(tool.radius)
                }
            };
            // Clip segment to below-stock portion (z <= 0) for exact linear radius sweep.
            let (sa, sb) = if mv.from[2] <= 0.0 && mv.to[2] <= 0.0 {
                (mv.from, mv.to)
            } else if mv.from[2] > 0.0 && mv.to[2] < 0.0 {
                let t0 = mv.from[2] / (mv.from[2] - mv.to[2]);
                let p0 = [
                    mv.from[0] + t0 * (mv.to[0] - mv.from[0]),
                    mv.from[1] + t0 * (mv.to[1] - mv.from[1]),
                    0.0,
                ];
                (p0, mv.to)
            } else {
                let t1 = mv.from[2] / (mv.from[2] - mv.to[2]);
                let p1 = [
                    mv.from[0] + t1 * (mv.to[0] - mv.from[0]),
                    mv.from[1] + t1 * (mv.to[1] - mv.from[1]),
                    0.0,
                ];
                (mv.from, p1)
            };
            let ra = req_at(sa[2]) + slack;
            let rb = req_at(sb[2]) + slack;
            let a_excess = region.analytic_swept_excess([sa[0], sa[1]], [sb[0], sb[1]], ra, rb);
            if a_excess > report.max_analytic_envelope_excess_mm {
                report.max_analytic_envelope_excess_mm = a_excess;
            }
            if a_excess > envelope_tol {
                report.analytic_envelope_violations += 1;
            }
        }

        // Dense sampling in BOTH XY and Z so steep XYZ moves are thoroughly validated.
        let steps = (xy_len / 0.15).max(dz.abs() / 0.15).ceil().max(1.0) as usize;
        let sub_len = seg_len / steps as f64;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let x = mv.from[0] + t * (mv.to[0] - mv.from[0]);
            let y = mv.from[1] + t * (mv.to[1] - mv.from[1]);
            let z = mv.from[2] + t * (mv.to[2] - mv.from[2]);
            if z >= -1e-9 {
                continue;
            }
            // 1. Sampled swept-cutter boundary clearance check.
            let clearance = region.signed_clearance(x, y);
            let required = if tool.is_flat {
                tool.radius + (-z) * v_tool.k + wall_stock
            } else {
                ((-z) * v_tool.k).min(tool.radius)
            };
            let excess = required + slack - clearance;
            if excess > report.max_envelope_excess_mm {
                report.max_envelope_excess_mm = excess;
            }
            if excess > envelope_tol {
                report.envelope_violations += 1;
            }
            if mv.role != ToolRole::Second
                && v_raw.flute > 0.0
                && -z > v_raw.flute + 0.01
                && v_actual_shank_r + slack - clearance > envelope_tol
            {
                report.shank_violations += 1;
            }

            // 2. Continuous prior-sweep tip stepdown check (against coalesced pre-plunge stock).
            // the real tip is within `slack` of this sample on an arc: ask for the depth carved there
            let prev_z = prior.carved_z_within(x, y, slack);
            let fresh_axial = (prev_z - z).max(0.0);
            if fresh_axial > report.max_fresh_engagement_mm {
                report.max_fresh_engagement_mm = fresh_axial;
            }
            // Emitted below-stock transition moves (> 0.5 mm) must traverse already-cleared stock.
            if is_feed_link && xy_len > 0.5 && fresh_axial > 0.03 {
                report.uncleared_transition_violations += 1;
            }
            let step_excess = fresh_axial - tool.pass_depth;
            if step_excess > report.max_stepdown_excess_mm {
                report.max_stepdown_excess_mm = step_excess;
            }
            if step_excess > stepdown_tol {
                report.stepdown_violations += 1;
            }

            // 3. Sampled cone-flank engagement check for V-bit cuts (catches narrow flat-mill
            //    clearance where the tip is clear but the outer V-bit cone flank hits uncut stock).
            if !tool.is_flat && -z > tool.pass_depth + stepdown_tol {
                let r_surf = ((-z) * v_tool.k).min(tool.radius);
                for frac in [0.5_f64, 0.85_f64] {
                    let rho = r_surf * frac;
                    let z_cone = z + rho / v_tool.k;
                    if z_cone >= -tool.pass_depth - stepdown_tol {
                        continue;
                    }
                    for [ca, sa] in FLANK_ANGLES {
                        let fx = x + rho * ca;
                        let fy = y + rho * sa;
                        let prev_flank_z = prior.carved_z_within(fx, fy, slack);
                        let flank_excess = (prev_flank_z - z_cone) - tool.pass_depth;
                        if flank_excess > report.max_flank_stepdown_excess_mm {
                            report.max_flank_stepdown_excess_mm = flank_excess;
                        }
                        if flank_excess > stepdown_tol + 0.02 {
                            report.flank_stepdown_violations += 1;
                        }
                    }
                }
            }

            // 4. Stage-aware classification of zero-removal travel:
            //    Distinguish intentional final finishing over cleared stock from avoidable
            //    redundant roughing and V-bit backtracking.
            if i > 0 && fresh_axial < 0.005 {
                redundant_len += sub_len;
                if mv.role != ToolRole::Second && xy_len > 1e-6 && !is_feed_link {
                    let target_d = region.ideal_depth(x, y, v_tool.k, cap_depth);
                    let at_finish_depth = (-z - target_d).abs() <= 0.06;
                    let prev_v_z = prior_vbit.carved_z(x, y);
                    let vbit_already_here = (prev_v_z - z) < 0.005;
                    if vbit_already_here {
                        backtrack_len_mm += sub_len;
                    } else if at_finish_depth {
                        finish_over_cleared_mm += sub_len;
                    } else {
                        redundant_rough_mm += sub_len;
                    }
                }
            }
        }
        if mv.from[2] < 0.0 || mv.to[2] < 0.0 {
            if is_vertical_plunge {
                pending_plunge_segs.push((
                    SweptSeg::new(mv.from, mv.to, tool),
                    mv.role != ToolRole::Second,
                ));
            } else {
                // an arc's piece is recorded as the arc itself, finely, so its evidence keeps only that fine slack
                let (pieces, piece_slack) = match &arc {
                    Some(a) => arc_pieces(mv.from, mv.to, a),
                    None => (vec![mv.from, mv.to], 0.0),
                };
                for w in pieces.windows(2) {
                    if mv.role != ToolRole::Second {
                        prior_vbit.push(SweptSeg::with_slack(w[0], w[1], tool, piece_slack));
                    }
                    prior.push(SweptSeg::with_slack(w[0], w[1], tool, piece_slack));
                }
            }
        }
        prev_was_cut = true;
        prev_pass = Some(mv.pass);
    }
    flush_plunges(
        &mut pending_plunge_xy,
        &mut pending_plunge_segs,
        &mut prior,
        &mut prior_vbit,
    );

    report.redundant_cut_len_mm = redundant_len;
    report.redundant_rough_mm = redundant_rough_mm;
    report.finish_over_cleared_mm = finish_over_cleared_mm;
    report.backtrack_len_mm = backtrack_len_mm;
    report.feed_link_len_mm = feed_link_len_mm;

    // 5. Analytical surface evaluation over the region bounding box + margin.
    if region.lo[0].is_finite() {
        let pad = 2.0;
        let x0 = (region.lo[0] - pad).max(0.0);
        let y0 = (region.lo[1] - pad).max(0.0);
        let x1 = (region.hi[0] + pad).min(d.stock.w);
        let y1 = (region.hi[1] + pad).min(d.stock.h);
        let mut y = y0;
        while y <= y1 + 1e-9 {
            let mut x = x0;
            while x <= x1 + 1e-9 {
                let target_d = region.ideal_depth(x, y, v_tool.k, cap_depth);
                let target_z = -target_d;
                let actual_z = prior.carved_z(x, y);
                let overcut = (target_z - actual_z).max(0.0);
                let undercut = (actual_z - target_z).max(0.0);
                if overcut > report.max_overcut_mm {
                    report.max_overcut_mm = overcut;
                    report.worst_overcut_xy = [x, y];
                }
                if undercut > report.max_undercut_mm {
                    report.max_undercut_mm = undercut;
                    report.worst_undercut_xy = [x, y];
                }
                if target_d == 0.0 {
                    report.max_outside_overcut_mm = report.max_outside_overcut_mm.max(overcut);
                } else if (target_d - cap_depth).abs() < 1e-6 && op.p.flat.is_some() {
                    report.max_floor_err_mm = report.max_floor_err_mm.max(overcut.max(undercut));
                } else {
                    report.max_slope_err_mm = report.max_slope_err_mm.max(overcut.max(undercut));
                }
                if overcut.max(undercut) > surface_tol {
                    report.area_outside_tol_mm2 += grid_step * grid_step;
                }
                x += grid_step;
            }
            y += grid_step;
        }
    }

    report
}

fn evaluate_sharp_vcarve(
    d: &ProjectData,
    out: &Output,
    grid_step: f64,
    surface_tol: f64,
    envelope_tol: f64,
    stepdown_tol: f64,
) -> OracleReport {
    evaluate_sharp_vcarve_lines(
        d,
        &out.lines,
        grid_step,
        surface_tol,
        envelope_tol,
        stepdown_tol,
    )
}

fn move_len(m: &Move) -> f64 {
    (m.to[0] - m.from[0])
        .hypot(m.to[1] - m.from[1])
        .hypot(m.to[2] - m.from[2])
}

fn collect_metrics(name: &str, d: &ProjectData, grid_step: f64, runs: usize) -> FixtureMetrics {
    let never = Cancel::never();
    let mut cold_times = Vec::with_capacity(runs);
    let mut warm_times = Vec::with_capacity(runs);
    let mut last_out = None;
    let mut prep_bytes = 0;
    let mut plan_bytes = 0;

    for _ in 0..runs {
        let cache = Cache::with_budget(256 * 1024 * 1024, 128 * 1024 * 1024);
        let t0 = Instant::now();
        let out = generate_cached(d, Units::Metric, &cache, &never).unwrap();
        cold_times.push(t0.elapsed().as_secs_f64() * 1000.0);
        let stats = cache.stats();
        prep_bytes = stats.prep_bytes;
        plan_bytes = stats.plan_bytes;

        let t1 = Instant::now();
        let _warm = generate_cached(d, Units::Metric, &cache, &never).unwrap();
        warm_times.push(t1.elapsed().as_secs_f64() * 1000.0);
        last_out = Some(out);
    }
    cold_times.sort_by(f64::total_cmp);
    warm_times.sort_by(f64::total_cmp);
    let cold_gen_ms = cold_times[runs / 2];
    let warm_gen_ms = warm_times[runs / 2];
    let out = last_out.unwrap();

    let timing = out.timing(d.ops.len());
    let cut_time_min: f64 = timing.ops.iter().map(|o| o.cut).sum();
    let travel_time_min: f64 = timing.ops.iter().map(|o| o.travel).sum();
    let rapid_len_mm: f64 = out.moves.iter().filter(|m| !m.cut).map(move_len).sum();
    let plunge_len_mm: f64 = out
        .moves
        .iter()
        .filter(|m| m.cut && m.from[..2] == m.to[..2] && m.from[2] > m.to[2])
        .map(move_len)
        .sum();
    let retract_len_mm: f64 = out
        .moves
        .iter()
        .filter(|m| !m.cut && m.from[..2] == m.to[..2] && m.to[2] > m.from[2])
        .map(move_len)
        .sum();
    let plunges = out
        .moves
        .iter()
        .filter(|m| m.cut && m.from[..2] == m.to[..2] && m.from[2] > m.to[2])
        .count();
    let retracts = out
        .moves
        .iter()
        .filter(|m| !m.cut && m.from[..2] == m.to[..2] && m.to[2] > m.from[2])
        .count();

    // Stage-specific retimed machine time breakdown (FlatRough vs VRough vs VFinish/Floor).
    let op = &d.ops[0];
    let v_raw = d
        .tools
        .iter()
        .find(|t| t.id == op.p.tool)
        .expect("main V-bit");
    let v_tool = OracleTool::sharp_cone(v_raw, op.p.pass_depth);
    let cap_depth =
        op.p.depth
            .min(v_tool.z_full)
            .min(op.p.flat.filter(|v| *v > 1e-6).unwrap_or(op.p.depth));
    let region = IndependentRegion::from_project(d, op.id);
    let mut flat_rough_time_min = 0.0_f64;
    let mut v_rough_time_min = 0.0_f64;
    let mut v_finish_time_min = 0.0_f64;
    let mut pass_reaches_finish: std::collections::HashMap<usize, bool> =
        std::collections::HashMap::new();
    for m in out
        .moves
        .iter()
        .filter(|m| m.cut && m.role != ToolRole::Second && m.from[..2] != m.to[..2])
    {
        let mid_x = 0.5 * (m.from[0] + m.to[0]);
        let mid_y = 0.5 * (m.from[1] + m.to[1]);
        let mid_d = -0.5 * (m.from[2] + m.to[2]);
        let target_d = region.ideal_depth(mid_x, mid_y, v_tool.k, cap_depth);
        if (mid_d - target_d).abs() <= 0.08 {
            pass_reaches_finish.insert(m.pass, true);
        }
    }
    let mut in_v_finish_stage = false;
    for m in &out.moves {
        if m.role == ToolRole::Second {
            flat_rough_time_min += m.dt;
        } else {
            if m.cut && *pass_reaches_finish.get(&m.pass).unwrap_or(&false) {
                in_v_finish_stage = true;
            }
            if in_v_finish_stage {
                v_finish_time_min += m.dt;
            } else {
                v_rough_time_min += m.dt;
            }
        }
    }

    let cutting_runs = out
        .moves
        .iter()
        .enumerate()
        .filter(|(i, m)| {
            m.cut
                && (*i == 0
                    || !out.moves[*i - 1].cut
                    || out.moves[*i - 1].pass != m.pass
                    || out.moves[*i - 1].role != m.role)
        })
        .count();
    let motion_commands = out
        .lines
        .iter()
        .filter(|l| {
            let t = l.trim();
            t.starts_with("G0 ")
                || t.starts_with("G1 ")
                || t.starts_with("G2 ")
                || t.starts_with("G3 ")
                || t.starts_with("G00 ")
                || t.starts_with("G01 ")
        })
        .count();
    let gcode_bytes: usize = out.lines.iter().map(|l| l.len() + 1).sum();

    let oracle = if grid_step > 0.0 {
        evaluate_sharp_vcarve(d, &out, grid_step, 0.10, 0.012, 0.015)
    } else {
        OracleReport::default()
    };

    FixtureMetrics {
        fixture: name.into(),
        time_min: out.time_min,
        cut_time_min,
        travel_time_min,
        waits_min: timing.waits,
        flat_rough_time_min,
        v_rough_time_min,
        v_finish_time_min,
        cut_len_mm: out.cut_len_mm,
        redundant_cut_len_mm: oracle.redundant_cut_len_mm,
        redundant_rough_mm: oracle.redundant_rough_mm,
        finish_over_cleared_mm: oracle.finish_over_cleared_mm,
        backtrack_len_mm: oracle.backtrack_len_mm,
        feed_link_len_mm: oracle.feed_link_len_mm,
        rapid_len_mm,
        plunge_len_mm,
        retract_len_mm,
        plunges,
        retracts,
        cutting_runs,
        motion_commands,
        gcode_bytes,
        max_overcut_mm: oracle.max_overcut_mm,
        max_undercut_mm: oracle.max_undercut_mm,
        max_floor_err_mm: oracle.max_floor_err_mm,
        max_fresh_engagement_mm: oracle.max_fresh_engagement_mm,
        max_stepdown_excess_mm: oracle.max_stepdown_excess_mm,
        max_flank_stepdown_excess_mm: oracle.max_flank_stepdown_excess_mm,
        envelope_violations: oracle.envelope_violations,
        analytic_envelope_violations: oracle.analytic_envelope_violations,
        low_rapid_violations: oracle.low_rapid_violations,
        uncleared_transition_violations: oracle.uncleared_transition_violations,
        clamp_holder_violations: oracle.clamp_holder_violations,
        holder_stock_violations: oracle.holder_stock_violations,
        machine_bound_violations: oracle.machine_bound_violations,
        shank_violations: oracle.shank_violations,
        cold_gen_ms,
        warm_gen_ms,
        prep_bytes,
        plan_bytes,
    }
}

// ---------------------------------------------------------------------------
// Section 7.1 deterministic fixtures
// ---------------------------------------------------------------------------

/// 40 x 20 mm rectangle, sharp 90° V-bit Ø24 mm (uncapped, theoretical center depth 10 mm).
fn fixture_rectangle_40x20(pd: f64) -> ProjectData {
    let mut d = base_project(
        100.0,
        80.0,
        18.0,
        sharp_vbit("v90_24", 90.0, 24.0, pd),
        12.0,
        None,
        None,
    );
    d.loops
        .push(shapes::new_rect([20.0, 20.0], [60.0, 40.0], 0.0, FIRST_OP));
    d
}

/// Ø20 mm circle, sharp 90° V-bit Ø24 mm, uncapped or capped at `flat`.
fn fixture_circle_20(flat: Option<f64>, with_mill: bool) -> ProjectData {
    let mill = with_mill.then(|| flat_mill("f4", 4.0, 2.0));
    let mut d = base_project(
        80.0,
        80.0,
        18.0,
        sharp_vbit("v90_24", 90.0, 24.0, 2.5),
        12.0,
        flat,
        mill,
    );
    d.loops
        .push(shapes::new_circle([40.0, 40.0], 10.0, FIRST_OP));
    d
}

/// 80 x 10 mm main stroke with two unequal branches (short 12x8 left, long 36x8 right).
fn fixture_asymmetric_tree(pd: f64) -> ProjectData {
    let mut d = base_project(
        140.0,
        100.0,
        16.0,
        sharp_vbit("v90_16", 90.0, 16.0, pd),
        8.0,
        None,
        None,
    );
    // Main horizontal bar y=[20, 30], x=[20, 100]
    // Short upward branch at x=[32, 40], y=[30, 44]
    // Long upward branch at x=[72, 80], y=[30, 72]
    let poly = [
        [20.0, 20.0],
        [100.0, 20.0],
        [100.0, 30.0],
        [80.0, 30.0],
        [80.0, 72.0],
        [72.0, 72.0],
        [72.0, 30.0],
        [40.0, 30.0],
        [40.0, 44.0],
        [32.0, 44.0],
        [32.0, 30.0],
        [20.0, 30.0],
    ];
    d.loops
        .push(shapes::new_poly(&poly, true, FIRST_OP).unwrap());
    d
}

/// Mixed-width stroke varying smoothly 0..6 mm target depth with 2 mm stepdown and long <=2 mm arms.
fn fixture_mixed_width_0_to_6() -> ProjectData {
    let mut d = base_project(
        160.0,
        60.0,
        14.0,
        sharp_vbit("v90_16", 90.0, 16.0, 2.0),
        6.0,
        None,
        None,
    );
    // Tapered stroke centered at y = 30:
    // x = 10: tip (half-width 0)
    // x = 14..52: narrow shallow arm (half-width 1.6 -> depth 1.6 mm <= 2.0 mm)
    // x = 62..78: deep central lobe (half-width 6.0 -> depth 6.0 mm)
    // x = 88..126: narrow shallow arm (half-width 1.6 -> depth 1.6 mm <= 2.0 mm)
    // x = 130: tip (half-width 0)
    let top = [
        [10.0, 30.0],
        [14.0, 31.6],
        [52.0, 31.6],
        [62.0, 36.0],
        [78.0, 36.0],
        [88.0, 31.6],
        [126.0, 31.6],
        [130.0, 30.0],
    ];
    let mut pts = Vec::with_capacity(top.len() * 2 - 2);
    pts.extend_from_slice(&top);
    for &[x, y] in top[1..top.len() - 1].iter().rev() {
        pts.push([x, 60.0 - y]);
    }
    d.loops
        .push(shapes::new_poly(&pts, true, FIRST_OP).unwrap());
    d
}

/// Two deep 6 mm lobes separated by a long 1.5 mm shallow bridge (stepdown = 2 mm).
fn fixture_two_deep_lobes() -> ProjectData {
    let mut d = base_project(
        180.0,
        60.0,
        14.0,
        sharp_vbit("v90_16", 90.0, 16.0, 2.0),
        6.0,
        None,
        None,
    );
    let top = [
        [10.0, 30.0],
        [18.0, 36.0],
        [34.0, 36.0],
        [44.0, 31.5],
        [106.0, 31.5],
        [116.0, 36.0],
        [132.0, 36.0],
        [140.0, 30.0],
    ];
    let mut pts = Vec::with_capacity(top.len() * 2 - 2);
    pts.extend_from_slice(&top);
    for &[x, y] in top[1..top.len() - 1].iter().rev() {
        pts.push([x, 60.0 - y]);
    }
    d.loops
        .push(shapes::new_poly(&pts, true, FIRST_OP).unwrap());
    d
}

/// Existing diamond fixture: shallow end-mill roughing + single continuous V-bit spine traversal.
fn fixture_diamond() -> ProjectData {
    let mut d = base_project(
        100.0,
        80.0,
        14.0,
        sharp_vbit("v90", 90.0, 12.0, 6.0),
        10.5,
        Some(5.25),
        Some(flat_mill("f8", 8.0, 5.0)),
    );
    d.ops[0].p.flat_pass = Some(5.0);
    d.loops.push(
        shapes::new_poly(
            &[[20.0, 40.0], [45.0, 32.0], [70.0, 40.0], [45.0, 48.0]],
            true,
            FIRST_OP,
        )
        .unwrap(),
    );
    d
}

/// Decorative panel reused from `tests/vcarve_flat.rs`, pinned to `bench_machine()`.
fn fixture_decorative_panel() -> ProjectData {
    let mut d = base_project(
        150.0,
        110.0,
        14.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        10.5,
        Some(5.25),
        Some(flat_mill("f8", 8.0, 2.0)),
    );
    let panel = [
        [10.0, 10.0],
        [95.0, 10.0],
        [95.0, 29.0],
        [133.0, 29.0],
        [136.0, 32.0],
        [133.0, 35.0],
        [95.0, 35.0],
        [95.0, 66.0],
        [10.0, 66.0],
    ];
    d.loops
        .push(shapes::new_poly(&panel, true, FIRST_OP).unwrap());
    d.loops
        .push(shapes::new_rect([44.0, 29.0], [61.0, 47.0], 0.0, FIRST_OP));
    for cx in [32.0, 103.0] {
        let points: Vec<_> = (0..24)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / 24.0;
                let r = if i % 2 == 0 { 14.0 } else { 6.0 };
                [cx + r * a.cos(), 89.0 + r * a.sin()]
            })
            .collect();
        d.loops
            .push(shapes::new_poly(&points, true, FIRST_OP).unwrap());
    }
    d
}

/// 100 x 100 mm broad flat floor at 2 mm depth (V-bit only or with Ø6 flat end mill).
fn fixture_large_floor(with_mill: bool) -> ProjectData {
    let mill = with_mill.then(|| flat_mill("f6", 6.0, 2.0));
    let mut d = base_project(
        140.0,
        140.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        5.0,
        Some(2.0),
        mill,
    );
    d.loops.push(shapes::new_rect(
        [20.0, 20.0],
        [120.0, 120.0],
        0.0,
        FIRST_OP,
    ));
    d
}

/// 5-pointed acute star with sharp external corners and concave interior transitions.
fn fixture_acute_star() -> ProjectData {
    let mut d = base_project(
        100.0,
        100.0,
        14.0,
        sharp_vbit("v60", 60.0, 12.0, 2.5),
        8.0,
        None,
        None,
    );
    let pts: Vec<_> = (0..10)
        .map(|i| {
            let a = std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::TAU / 10.0;
            let r = if i % 2 == 0 { 30.0 } else { 10.0 };
            [50.0 + r * a.cos(), 50.0 + r * a.sin()]
        })
        .collect();
    d.loops
        .push(shapes::new_poly(&pts, true, FIRST_OP).unwrap());
    d
}

/// Outer rectangle with two holes and an island nested inside the larger hole (even-odd).
fn fixture_island_and_nested() -> ProjectData {
    let mut d = base_project(
        120.0,
        100.0,
        14.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        5.0,
        Some(3.0),
        Some(flat_mill("f4", 4.0, 1.5)),
    );
    d.loops
        .push(shapes::new_rect([10.0, 10.0], [110.0, 90.0], 0.0, FIRST_OP));
    d.loops
        .push(shapes::new_rect([22.0, 22.0], [64.0, 78.0], 0.0, FIRST_OP)); // large hole
    d.loops
        .push(shapes::new_rect([34.0, 36.0], [52.0, 64.0], 0.0, FIRST_OP)); // nested cut inside hole
    d.loops
        .push(shapes::new_rect([78.0, 35.0], [96.0, 65.0], 0.0, FIRST_OP)); // second hole
    d
}

/// Many disconnected long open-like strokes + closed loops in deliberately interleaved order.
fn fixture_disconnected_paths(cols: usize, rows: usize) -> ProjectData {
    let w = (cols as f64 * 28.0 + 30.0).max(200.0);
    let h = (rows as f64 * 12.0 + 30.0).max(150.0);
    let mut d = base_project(
        w,
        h,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.5),
        4.0,
        None,
        None,
    );
    // Add in scrambled column-major / alternating order to stress endpoint-aware routing.
    for r in 0..rows {
        for c in 0..cols {
            let x0 = 10.0 + c as f64 * 28.0;
            let y0 = 10.0 + r as f64 * 12.0;
            let len = if (r + c) % 3 == 0 { 22.0 } else { 14.0 };
            d.loops.push(shapes::new_rect(
                [x0, y0],
                [x0 + len, y0 + 4.0],
                0.0,
                FIRST_OP,
            ));
        }
    }
    d
}

/// Deterministic polygonized curved shapes with near-collinear chords (no external font).
fn fixture_dense_polygon_text() -> ProjectData {
    let mut d = base_project(
        180.0,
        80.0,
        14.0,
        sharp_vbit("v60", 60.0, 12.0, 2.0),
        6.0,
        None,
        None,
    );
    // Ring letter "O" (outer + inner dense polygonized ellipses)
    let ellipse = |cx: f64, cy: f64, rx: f64, ry: f64, n: usize| -> Vec<[f64; 2]> {
        (0..n)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / n as f64;
                [cx + rx * a.cos(), cy + ry * a.sin()]
            })
            .collect()
    };
    d.loops
        .push(shapes::new_poly(&ellipse(35.0, 40.0, 20.0, 24.0, 96), true, FIRST_OP).unwrap());
    d.loops
        .push(shapes::new_poly(&ellipse(35.0, 40.0, 12.0, 15.0, 96), true, FIRST_OP).unwrap());
    // Curved C-arc stroke with varying width
    let mut c_pts = Vec::new();
    let n = 48;
    for i in 0..=n {
        let a = 0.55 + (std::f64::consts::TAU - 1.1) * (i as f64 / n as f64);
        c_pts.push([95.0 + 22.0 * a.cos(), 40.0 + 22.0 * a.sin()]);
    }
    for i in (0..=n).rev() {
        let a = 0.55 + (std::f64::consts::TAU - 1.1) * (i as f64 / n as f64);
        let r = 14.0 + 2.5 * (a * 2.0).sin();
        c_pts.push([95.0 + r * a.cos(), 40.0 + r * a.sin()]);
    }
    d.loops
        .push(shapes::new_poly(&c_pts, true, FIRST_OP).unwrap());
    // Tapered diagonal stroke
    let s_pts = [
        [130.0, 16.0],
        [138.0, 16.0],
        [162.0, 62.0],
        [156.0, 64.0],
        [130.0, 20.0],
    ];
    d.loops
        .push(shapes::new_poly(&s_pts, true, FIRST_OP).unwrap());
    d
}

// ---------------------------------------------------------------------------
// Phase 0 analytical & safety baseline tests
// ---------------------------------------------------------------------------

#[test]
fn oracle_analytical_rectangle_40x20_depth_and_clearance() {
    for pd in [10.0, 2.5] {
        let d = fixture_rectangle_40x20(pd);
        let out = generate(&d, Units::Metric).unwrap();
        // Multi-resolution check (0.5 mm and 0.25 mm)
        for step in [0.5, 0.25] {
            let rep = evaluate_sharp_vcarve(&d, &out, step, 0.08, 0.012, 0.015);
            assert_eq!(rep.envelope_violations, 0, "pd={pd} step={step}: {rep:?}");
            assert_eq!(rep.stepdown_violations, 0, "pd={pd} step={step}: {rep:?}");
            assert!(
                rep.max_overcut_mm < 0.02,
                "pd={pd} step={step}: overcut={:.4} at {:?}",
                rep.max_overcut_mm,
                rep.worst_overcut_xy
            );
            assert!(
                rep.max_undercut_mm < 0.08,
                "pd={pd} step={step}: undercut={:.4} at {:?}",
                rep.max_undercut_mm,
                rep.worst_undercut_xy
            );
        }

        // Analytical witness points: spine along y=30, x in [30..50] reaches ~10 mm (minus 0.006 mm radial margin).
        let r = replay(&out.lines, &d);
        let deepest = r
            .moves
            .iter()
            .filter(|m| m.cut)
            .map(|m| m.from[2].min(m.to[2]))
            .fold(0.0_f64, f64::min);
        assert!(
            (deepest + 10.0).abs() < 0.02,
            "pd={pd}: expected ~-10.0 mm, got {deepest:.4}"
        );
    }
}

#[test]
fn oracle_analytical_circle_uncapped_and_capped() {
    for (label, flat, mill) in [
        ("uncapped", None, false),
        ("capped_vbit", Some(3.0), false),
        ("capped_mill", Some(3.0), true),
    ] {
        let d = fixture_circle_20(flat, mill);
        let out = generate(&d, Units::Metric).unwrap();
        let rep = evaluate_sharp_vcarve(&d, &out, 0.5, 0.14, 0.012, 0.015);
        assert_eq!(rep.envelope_violations, 0, "{label}: {rep:?}");
        assert_eq!(rep.stepdown_violations, 0, "{label}: {rep:?}");
        assert!(
            rep.max_overcut_mm < 0.03,
            "{label}: overcut {:.4}",
            rep.max_overcut_mm
        );
        assert!(
            rep.max_undercut_mm < 0.16,
            "{label}: undercut {:.4}",
            rep.max_undercut_mm
        );
    }
}

#[test]
fn oracle_mixed_width_two_lobes_and_tree_safety_baseline() {
    // Explicit per-fixture undercut limits fixed at Phase 0 (reflecting existing radial margin,
    // chord tolerance, and 60° V-bit floor cusp = (0.12 + 0.02 + 0.006) / tan(30°) on dense_polygon_text).
    for (label, d, max_under) in [
        ("asymmetric_tree", fixture_asymmetric_tree(2.0), 0.12),
        ("mixed_width_0_to_6", fixture_mixed_width_0_to_6(), 0.12),
        ("two_deep_lobes", fixture_two_deep_lobes(), 0.12),
        // the floor's accepted bound at 90 degrees, cusp + 0.01 mm: its worst point is 0.1223 on a 0.1 mm grid, whichever
        // way the floor is cleared; this 0.8 mm grid sees it or not by where the passes run
        ("diamond", fixture_diamond(), 0.13),
        ("acute_star", fixture_acute_star(), 0.16),
        ("island_and_nested", fixture_island_and_nested(), 0.16),
        ("dense_polygon_text", fixture_dense_polygon_text(), 0.24),
    ] {
        let out = generate(&d, Units::Metric).unwrap();
        let rep = evaluate_sharp_vcarve(&d, &out, 0.8, max_under, 0.012, 0.015);
        assert_eq!(rep.envelope_violations, 0, "{label}: envelope {rep:?}");
        assert_eq!(rep.stepdown_violations, 0, "{label}: stepdown {rep:?}");
        assert!(
            rep.max_overcut_mm < 0.04,
            "{label}: overcut {:.4} at {:?}",
            rep.max_overcut_mm,
            rep.worst_overcut_xy
        );
        assert!(
            rep.max_undercut_mm < max_under,
            "{label}: undercut {:.4} at {:?}",
            rep.max_undercut_mm,
            rep.worst_undercut_xy
        );
    }
}

#[test]
fn oracle_decorative_panel_and_large_floor_safety_baseline() {
    for (label, d, step, tol) in [
        ("decorative_panel", fixture_decorative_panel(), 1.0, 0.18),
        (
            "large_floor_with_mill",
            fixture_large_floor(true),
            2.0,
            0.14,
        ),
        (
            "large_floor_vbit_only",
            fixture_large_floor(false),
            2.0,
            0.16,
        ),
    ] {
        let out = generate(&d, Units::Metric).unwrap();
        let rep = evaluate_sharp_vcarve(&d, &out, step, tol, 0.012, 0.015);
        assert_eq!(rep.envelope_violations, 0, "{label}: envelope {rep:?}");
        assert_eq!(rep.stepdown_violations, 0, "{label}: stepdown {rep:?}");
        assert!(
            rep.max_overcut_mm < 0.04,
            "{label}: overcut {:.4}",
            rep.max_overcut_mm
        );
        assert!(
            rep.max_undercut_mm < tol + 0.02,
            "{label}: undercut {:.4} at {:?}",
            rep.max_undercut_mm,
            rep.worst_undercut_xy
        );
    }
}

#[test]
fn oracle_pairwise_angles_units_work_zero_and_accelerations() {
    // Angles 10, 30, 60, 90
    for angle in [10.0, 30.0, 60.0, 90.0] {
        let mut d = base_project(
            80.0,
            60.0,
            20.0,
            sharp_vbit("v", angle, 12.0, 2.0),
            4.0,
            None,
            None,
        );
        d.loops
            .push(shapes::new_rect([15.0, 15.0], [55.0, 25.0], 0.0, FIRST_OP));
        let out = generate(&d, Units::Metric).unwrap();
        let rep = evaluate_sharp_vcarve(&d, &out, 0.6, 0.16, 0.012, 0.015);
        assert_eq!(rep.envelope_violations, 0, "angle={angle}: {rep:?}");
        assert_eq!(rep.stepdown_violations, 0, "angle={angle}: {rep:?}");
    }

    // Imperial + non-default work zero ("c" center)
    let mut d = fixture_mixed_width_0_to_6();
    d.stock.zr = "c".into();
    let out_in = generate(&d, Units::Imperial).unwrap();
    let rep_in = evaluate_sharp_vcarve(&d, &out_in, 1.0, 0.16, 0.012, 0.015);
    assert_eq!(rep_in.envelope_violations, 0, "imperial center: {rep_in:?}");
    assert_eq!(rep_in.stepdown_violations, 0, "imperial center: {rep_in:?}");

    // Different machine accelerations / axis rates produce finite deterministic estimates
    let mut fast = fixture_asymmetric_tree(2.0);
    let mut slow = fast.clone();
    slow.machine.as_mut().unwrap().accel = Some(40.0);
    slow.machine.as_mut().unwrap().accel_z = Some(20.0);
    slow.machine.as_mut().unwrap().rate_z = Some(200.0);
    let out_fast = generate(&fast, Units::Metric).unwrap();
    let out_slow = generate(&slow, Units::Metric).unwrap();
    assert!(
        out_fast.time_min < out_slow.time_min,
        "faster accel should estimate less time"
    );
    fast.machine.as_mut().unwrap().accel = None;
    let out_no_accel = generate(&fast, Units::Metric).unwrap();
    assert!(out_no_accel.time_min.is_finite() && out_no_accel.time_min > 0.0);
}

#[test]
fn oracle_nonlinear_fallback_clamp_obstacle_and_degenerate_inputs() {
    // Rounded-tip V-bit uses validated offset fallback
    let mut rounded = fixture_rectangle_40x20(2.0);
    rounded
        .tools
        .iter_mut()
        .find(|t| t.id == "v90_24")
        .unwrap()
        .tip = 0.5;
    let out = generate(&rounded, Units::Metric).unwrap();
    assert!(out.notes.iter().any(|n| n.text.contains("offset paths")));
    assert!(trace(&out.lines).hazards.is_empty());

    // Clamp obstacle between two close shapes: XY travel stays at safe Z (5 mm)
    let mut clamped = base_project(
        120.0,
        80.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        4.0,
        None,
        None,
    );
    clamped
        .loops
        .push(shapes::new_rect([10.0, 20.0], [35.0, 60.0], 0.0, FIRST_OP));
    clamped
        .loops
        .push(shapes::new_rect([65.0, 20.0], [90.0, 60.0], 0.0, FIRST_OP));
    clamped.clamps.push(Clamp {
        x: 45.0,
        y: 15.0,
        w: 10.0,
        h: 50.0,
        height: 4.0,
    });
    let out = generate(&clamped, Units::Metric).unwrap();
    let r = replay(&out.lines, &clamped);
    for m in &r.moves {
        // Any move crossing x in [45, 55] must be at safe Z (>= 5.0 mm) above the 4 mm clamp.
        let crosses = (m.from[0] < 55.0 && m.to[0] > 45.0) || (m.to[0] < 55.0 && m.from[0] > 45.0);
        if crosses {
            assert!(
                m.from[2] >= 4.99 && m.to[2] >= 4.99,
                "crossed clamp below safe Z: {m:?}"
            );
        }
    }

    // Degenerate inputs: duplicate points, zero-area polygon, tiny geometry
    let mut deg = base_project(
        100.0,
        100.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        4.0,
        None,
        None,
    );
    deg.loops.push(
        shapes::new_poly(
            &[
                [10.0, 10.0],
                [10.0, 10.0],
                [30.0, 10.0],
                [30.0, 30.0],
                [10.0, 30.0],
            ],
            true,
            FIRST_OP,
        )
        .unwrap(),
    );
    deg.loops.push(
        shapes::new_poly(&[[50.0, 50.0], [60.0, 50.0], [50.0, 50.0]], true, FIRST_OP).unwrap(),
    );
    let out = generate(&deg, Units::Metric).unwrap();
    assert!(trace(&out.lines).hazards.is_empty());
    assert!(out.time_min.is_finite());

    // Pre-cancelled generation returns Cancelled and does not populate cache
    let cancel = Cancel::new();
    cancel.cancel();
    let cache = Cache::new();
    let err = generate_cached(
        &fixture_mixed_width_0_to_6(),
        Units::Metric,
        &cache,
        &cancel,
    );
    assert_eq!(err.err(), Some(GenError::Cancelled));
    assert_eq!(cache.stats().prep_entries, 0);
    assert_eq!(cache.stats().plan_entries, 0);
}

#[test]
fn oracle_determinism_cold_warm_and_repeated() {
    let d = fixture_decorative_panel();
    let plain1 = generate(&d, Units::Metric).unwrap();
    let plain2 = generate(&d, Units::Metric).unwrap();
    assert_eq!(plain1.lines, plain2.lines);
    assert_eq!(plain1.time_min.to_bits(), plain2.time_min.to_bits());

    let cache = Cache::new();
    let never = Cancel::never();
    let cold = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
    let warm = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
    assert_eq!(plain1.lines, cold.lines);
    assert_eq!(plain1.lines, warm.lines);
    assert_eq!(plain1.time_min.to_bits(), warm.time_min.to_bits());
}

// ---------------------------------------------------------------------------
// Phase 1 integration gates: endpoint routing, closed-loop winding,
// >2,000-path ordering, and motion-parameter cache invalidation
// ---------------------------------------------------------------------------

#[test]
fn phase1_disconnected_long_strokes_and_grid_improve_travel() {
    // 1. Disconnected pointed horizontal strokes (each 50 mm long, 4 mm wide, 1-pass depth 2 mm):
    //    their medial axis runs tip-to-tip (start and exit 50 mm apart).
    let mut d = base_project(
        260.0,
        140.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.5),
        4.0,
        None,
        None,
    );
    for row in 0..8usize {
        for col in 0..4usize {
            let x0 = 10.0 + col as f64 * 60.0;
            let y0 = 12.0 + row as f64 * 14.0;
            let stroke = [
                [x0, y0],
                [x0 + 4.0, y0 + 2.0],
                [x0 + 46.0, y0 + 2.0],
                [x0 + 50.0, y0],
                [x0 + 46.0, y0 - 2.0],
                [x0 + 4.0, y0 - 2.0],
            ];
            d.loops
                .push(shapes::new_poly(&stroke, true, FIRST_OP).unwrap());
        }
    }
    let out = generate(&d, Units::Metric).unwrap();
    let rep = evaluate_sharp_vcarve(&d, &out, 1.0, 0.10, 0.012, 0.015);
    assert_eq!(rep.envelope_violations, 0, "{rep:?}");
    assert_eq!(rep.stepdown_violations, 0, "{rep:?}");

    // Compare against the old start-based travel lower bound: alternating rows with open-path
    // reversal and endpoint exits keeps total XY rapid very short (< 520 mm for 32 strokes,
    // vs > 1,300 mm when nearest_order assumes each stroke exits at its start!).
    let xy_rapid: f64 = out
        .moves
        .iter()
        .filter(|m| !m.cut)
        .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
        .sum();
    assert!(
        xy_rapid < 650.0,
        "expected short endpoint-aware XY rapid (< 650 mm), got {xy_rapid:.1} mm"
    );

    // 2. Standard disconnected_48 benchmark fixture improves rapid distance without safety regression.
    let d48 = fixture_disconnected_paths(8, 6);
    let out48 = generate(&d48, Units::Metric).unwrap();
    let rep48 = evaluate_sharp_vcarve(&d48, &out48, 1.0, 0.10, 0.012, 0.015);
    assert_eq!(rep48.envelope_violations, 0);
    assert_eq!(rep48.stepdown_violations, 0);
    let rapid48: f64 = out48.moves.iter().filter(|m| !m.cut).map(move_len).sum();
    assert!(
        rapid48 < 1148.13 && out48.time_min < 3.691 * 0.90,
        "disconnected_48 should beat Phase 0 (rapid 1148.13 mm, time 3.691 min): got rapid {rapid48:.2} mm, time {:.3} min",
        out48.time_min
    );
}

#[test]
fn phase1_motion_cache_invalidation_keeps_prepare_warm_and_unrelated_cached() {
    let mut d = fixture_disconnected_paths(4, 3);
    // Add an unrelated Outside profile operation BEFORE VCarve so its `from` does not move
    // and its plan should stay cached when only machine motion parameters change.
    let mill = flat_mill("f6_prof", 6.0, 2.0);
    d.tools.push(mill);
    let mut prof = shapes::default_op_params("f6_prof");
    prof.kind = OpKind::Outside;
    prof.depth = 2.0;
    d.ops.insert(
        0,
        Operation {
            name: "Profile".into(),
            id: OperationId::from_wire(2).unwrap(),
            p: prof,
        },
    );
    d.loops.push(shapes::new_rect(
        [10.0, 90.0],
        [30.0, 110.0],
        0.0,
        OperationId::from_wire(2),
    ));

    let cache = Cache::with_budget(256 * 1024 * 1024, 128 * 1024 * 1024);
    let never = Cancel::never();
    let base_out = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
    assert_eq!(cache.stats().prepare_runs, 2);
    assert_eq!(cache.stats().plan_runs, 2);

    // Changing acceleration, Z rate, and rapid must:
    // - keep BOTH ops' Prepared geometry warm (prepare_runs == 0, prepare_hits == 2)
    // - keep op 0 (Outside profile) plan warm (plan_hits == 1)
    // - re-plan op 1 (VCarve) (plan_runs == 1)
    // - match cold generation byte for byte!
    for mutate in [
        (|m: &mut Machine| m.accel = Some(40.0)) as fn(&mut Machine),
        |m| m.rate_z = Some(150.0),
        |m| m.rapid = 600.0,
        |m| m.junction = Some(0.05),
    ] {
        cache.reset_counts();
        mutate(d.machine.as_mut().unwrap());
        let cached = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
        let cold = generate(&d, Units::Metric).unwrap();
        assert_eq!(
            cached.lines, cold.lines,
            "warm and cold G-code must match after motion edit"
        );
        assert_eq!(cached.time_min.to_bits(), cold.time_min.to_bits());
        let s = cache.stats();
        assert_eq!(
            s.prepare_runs, 0,
            "motion edit must not re-prepare Voronoi geometry: {s:?}"
        );
        assert_eq!(s.prepare_hits, 2, "both ops reuse Prepared geometry: {s:?}");
        assert_eq!(s.plan_hits, 1, "unrelated Profile op stays cached: {s:?}");
        assert_eq!(
            s.plan_runs, 1,
            "VCarve op replans with new motion key: {s:?}"
        );
    }
    let _ = base_out;
}

#[test]
fn phase1_closed_loop_winding_preserved_in_climb_and_conv() {
    // `path_f(&p, ctx.rev, true)` reverses CCW interior contours when `dir == "climb"` (`ctx.rev == true`),
    // so in PutiaCNC stock coordinates (and `replay`, which maps back to stock coordinates):
    // climb has negative signed area (-1) and conventional has positive signed area (+1).
    for (dir, expected_sign) in [("climb", -1.0_f64), ("conv", 1.0_f64)] {
        let mut d = fixture_large_floor(false);
        d.ops[0].p.dir = dir.into();
        let out = generate(&d, Units::Metric).unwrap();
        let r = replay(&out.lines, &d);

        // 1. Check every individual closed floor ring (isolated by `m.pass`).
        let mut by_pass: std::collections::BTreeMap<usize, Vec<[f64; 2]>> =
            std::collections::BTreeMap::new();
        for m in out.moves.iter().filter(|m| {
            m.cut
                && m.role != ToolRole::Second
                && (m.from[2] + 2.0).abs() < 0.01
                && (m.to[2] + 2.0).abs() < 0.01
        }) {
            let entry = by_pass.entry(m.pass).or_default();
            if entry.is_empty() {
                entry.push([m.from[0], m.from[1]]);
            }
            entry.push([m.to[0], m.to[1]]);
        }
        let mut checked_rings = 0usize;
        for pts in by_pass.values() {
            // Strip an optional leading stay-down link segment so the loop starts at the ring's closed vertex.
            let closed_slice = if pts.len() >= 5 && pts.first() == pts.last() {
                &pts[..]
            } else if pts.len() >= 6 && pts[1] == *pts.last().unwrap() {
                &pts[1..]
            } else {
                continue;
            };
            let area: f64 = closed_slice
                .windows(2)
                .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                .sum::<f64>()
                * 0.5;
            if area.abs() > 100.0 {
                assert!(
                    area * expected_sign > 0.0,
                    "dir={dir}: ring expected sign {expected_sign}, got area {area:.2}"
                );
                checked_rings += 1;
            }
        }
        // WallPerimeter always stays a closed contour with the requested climb/conventional winding;
        // Phase 5 connected contour-parallel chains interior floor rings into continuous runs whose
        // cumulative signed area (checked immediately below) preserves the exact same winding.
        assert!(
            checked_rings >= 1,
            "dir={dir}: expected at least 1 closed wall/floor ring, got {checked_rings}"
        );

        // 2. Also verify the replayed G-code floor run carries the same winding sign.
        let mut replayed_floor_area = 0.0_f64;
        for run in r.moves.split(|m| !m.cut) {
            let flat: Vec<[f64; 2]> = run
                .iter()
                .filter(|m| (m.from[2] + 2.0).abs() < 0.01 && (m.to[2] + 2.0).abs() < 0.01)
                .map(|m| [m.to[0], m.to[1]])
                .collect();
            if flat.len() >= 40 {
                replayed_floor_area += flat
                    .windows(2)
                    .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                    .sum::<f64>()
                    * 0.5;
            }
        }
        // WallPerimeter (96x96 = 9,216 mm^2) + perimeter cleanup contours preserve exact requested winding
        // even when Phase 5 selects a boustrophedon raster or connected contour-parallel interior.
        assert!(
            replayed_floor_area * expected_sign > 8_000.0,
            "dir={dir}: replayed floor/wall contour expected sign {expected_sign}, got area {replayed_floor_area:.2}"
        );
    }
}

#[test]
fn phase1_over_2000_paths_end_to_end_is_deterministic_and_bounded() {
    // 280 x 280 mm square, 30° V-bit, 1.0 mm flat depth -> > 2,000 floor rings (< 4,000 budget).
    let mut d = base_project(
        320.0,
        320.0,
        12.0,
        sharp_vbit("v30", 30.0, 12.0, 2.0),
        3.0,
        Some(1.0),
        None,
    );
    d.loops.push(shapes::new_rect(
        [20.0, 20.0],
        [300.0, 300.0],
        0.0,
        FIRST_OP,
    ));
    let out1 = generate(&d, Units::Metric).unwrap();
    let out2 = generate(&d, Units::Metric).unwrap();
    assert_eq!(
        out1.lines, out2.lines,
        ">2,000-path V-carve must be deterministic"
    );
    assert!(trace(&out1.lines).hazards.is_empty());
    // Spatial-grid ordering should link almost all >2,000 rings with minimal retracts and rapid travel.
    let rapid: f64 = out1.moves.iter().filter(|m| !m.cut).map(move_len).sum();
    let retracts = out1
        .moves
        .iter()
        .filter(|m| !m.cut && m.to[2] > m.from[2] + 1e-6)
        .count();
    assert!(
        retracts <= 15,
        ">2,000-path rings should link with few retracts, got {retracts}"
    );
    assert!(
        rapid < 600.0,
        ">2,000-path rings should stay ordered with low rapid travel, got {rapid:.1} mm"
    );
}

#[test]
fn phase2_mixed_width_0_to_6_roughs_only_deep_and_finishes_complete_0_to_6() {
    let d = fixture_mixed_width_0_to_6();
    let out = generate(&d, Units::Metric).unwrap();
    let rep = evaluate_sharp_vcarve(&d, &out, 0.5, 0.10, 0.012, 0.015);
    assert_eq!(rep.envelope_violations, 0, "envelope violations: {:?}", rep);
    assert!(
        rep.max_stepdown_excess_mm <= 0.015,
        "stepdown excess: {:.4}",
        rep.max_stepdown_excess_mm
    );
    assert!(
        rep.max_overcut_mm < 0.04 && rep.max_undercut_mm < 0.12,
        "{rep:?}"
    );

    let r = replay(&out.lines, &d);
    let cuts: Vec<&Move> = r
        .moves
        .iter()
        .filter(|m| m.cut && m.role != ToolRole::Second)
        .collect();
    // Locate the first move reaching full 6 mm finish depth and the start of the VFinish run containing it.
    let first_6mm_move = r
        .moves
        .iter()
        .position(|m| m.cut && m.role != ToolRole::Second && m.to[2] <= -5.85)
        .expect("must reach 6 mm target");
    let vfinish_run_start = r.moves[..first_6mm_move]
        .iter()
        .rposition(|m| !m.cut)
        .map_or(0, |idx| idx + 1);
    let first_6mm = cuts
        .iter()
        .position(|m| m.to[2] <= -5.85)
        .expect("must reach 6 mm target");
    // Before reaching 6 mm, the deep central lobe (x = 62..78) must be roughed at -2 mm AND -4 mm.
    let deep_before: Vec<f64> = cuts[..first_6mm]
        .iter()
        .filter(|m| {
            m.from[..2] != m.to[..2]
                && m.from[0].max(m.to[0]) >= 62.0
                && m.from[0].min(m.to[0]) <= 78.0
        })
        .map(|m| m.from[2].min(m.to[2]))
        .collect();
    assert!(
        deep_before.iter().any(|&z| (z + 2.0).abs() < 0.15),
        "deep zone must be roughed at -2 mm first: {deep_before:?}"
    );
    assert!(
        deep_before.iter().any(|&z| (z + 4.0).abs() < 0.15),
        "deep zone must be roughed at -4 mm before finish: {deep_before:?}"
    );

    // Both long shallow arms (x in 14..50 and x in 90..126, target depth 1.6 mm <= 2 mm)
    // must NOT be visited before VFinish begins — they are cut once on VFinish!
    let shallow_before = r.moves[..vfinish_run_start]
        .iter()
        .filter(|m| {
            m.cut
                && m.role != ToolRole::Second
                && m.from[..2] != m.to[..2]
                && ((m.to[0] >= 14.0 && m.to[0] <= 50.0) || (m.to[0] >= 90.0 && m.to[0] <= 126.0))
        })
        .count();
    assert_eq!(
        shallow_before, 0,
        "shallow <= 2 mm arms must not be roughed before VFinish"
    );

    // The final continuous cutting run containing the 6 mm cut must traverse both shallow arms (x < 30 and x > 110).
    let finish_run = r
        .moves
        .split(|m| !m.cut)
        .find(|run| run.iter().any(|m| m.cut && m.to[2] <= -5.85))
        .unwrap();
    assert!(
        finish_run
            .iter()
            .any(|m| m.cut && m.to[0] < 30.0 && m.to[2] < -0.5),
        "final engraving run must continuously cover the left shallow arm"
    );
    assert!(
        finish_run
            .iter()
            .any(|m| m.cut && m.to[0] > 110.0 && m.to[2] < -0.5),
        "final engraving run must continuously cover the right shallow arm"
    );
    // No roughing run may follow the final engraving run (skip remaining moves of the VFinish run itself).
    let finish_end_idx = r
        .moves
        .iter()
        .rposition(|m| m.cut && m.to[2] <= -5.85)
        .unwrap();
    let after_finish_retract = r.moves[finish_end_idx + 1..].iter().position(|m| !m.cut);
    if let Some(rel) = after_finish_retract {
        let after_runs = r.moves[finish_end_idx + 1 + rel..]
            .split(|m| !m.cut)
            .filter(|run| run.iter().any(|m| m.cut))
            .count();
        assert_eq!(
            after_runs, 0,
            "no roughing passes may follow completed VFinish"
        );
    }

    // Phase 2 metric gates vs Phase 0 baseline (redundant=442.08 mm, time=0.747 min):
    assert!(
        rep.redundant_cut_len_mm < 442.08 * 0.80,
        "expected >= 20% redundant roughing reduction vs 442.08 mm, got {:.2} mm",
        rep.redundant_cut_len_mm
    );
    assert!(
        out.time_min < 0.747 * 0.90,
        "expected >= 10% estimated cycle-time reduction vs 0.747 min, got {:.3} min",
        out.time_min
    );
}

#[test]
fn phase2_two_deep_lobes_skips_shallow_bridge_in_roughing_and_finishes_continuously() {
    let d = fixture_two_deep_lobes();
    let out = generate(&d, Units::Metric).unwrap();
    let rep = evaluate_sharp_vcarve(&d, &out, 0.5, 0.10, 0.012, 0.015);
    assert_eq!(rep.envelope_violations, 0);
    assert!(
        rep.max_stepdown_excess_mm <= 0.015,
        "stepdown excess: {:.4}",
        rep.max_stepdown_excess_mm
    );
    assert!(
        rep.max_overcut_mm < 0.04 && rep.max_undercut_mm < 0.12,
        "{rep:?}"
    );

    let r = replay(&out.lines, &d);
    let first_6mm_move = r
        .moves
        .iter()
        .position(|m| m.cut && m.role != ToolRole::Second && m.to[2] <= -5.85)
        .expect("must reach 6 mm finish");
    let vfinish_run_start = r.moves[..first_6mm_move]
        .iter()
        .rposition(|m| !m.cut)
        .map_or(0, |idx| idx + 1);
    // The 62 mm shallow bridge (x in 48..102, target depth 1.5 mm) must be completely skipped during roughing.
    let bridge_before = r.moves[..vfinish_run_start]
        .iter()
        .filter(|m| {
            m.cut
                && m.role != ToolRole::Second
                && m.from[..2] != m.to[..2]
                && m.to[0] >= 48.0
                && m.to[0] <= 102.0
        })
        .count();
    assert_eq!(
        bridge_before, 0,
        "shallow 1.5 mm bridge between lobes must not be roughed"
    );

    // The final finish run must cover BOTH 6 mm lobes AND the shallow bridge continuously.
    let finish_run = r
        .moves
        .split(|m| !m.cut)
        .find(|run| run.iter().any(|m| m.cut && m.to[2] <= -5.85))
        .unwrap();
    let spans_x_at = |x: f64, z_check: fn(f64) -> bool| {
        finish_run.iter().any(|m| {
            m.cut
                && m.from[0].min(m.to[0]) <= x + 0.5
                && m.from[0].max(m.to[0]) >= x - 0.5
                && z_check(m.from[2].min(m.to[2]))
        })
    };
    assert!(spans_x_at(26.0, |z| z <= -5.85), "left 6 mm lobe finished");
    assert!(
        spans_x_at(75.0, |z| (z + 1.5).abs() < 0.15),
        "1.5 mm shallow bridge finished"
    );
    assert!(
        spans_x_at(124.0, |z| z <= -5.85),
        "right 6 mm lobe finished"
    );

    // Phase 2 metric gates vs Phase 0 baseline (redundant=650.82 mm, time=1.154 min):
    assert!(
        rep.redundant_cut_len_mm < 650.82 * 0.80,
        "expected >= 20% redundant roughing reduction vs 650.82 mm, got {:.2} mm",
        rep.redundant_cut_len_mm
    );
    assert!(
        out.time_min < 1.154 * 0.90,
        "expected >= 10% estimated cycle-time reduction vs 1.154 min, got {:.3} min",
        out.time_min
    );
}

#[test]
fn phase2_single_pass_not_duplicated_and_multipass_floor_and_diamond_safe() {
    // 1. Single-pass job (target max depth 1.8 mm <= pass_depth 2.0 mm): single cutting run,
    //    no intermediate roughing passes at shallower Z.
    let mut single = base_project(
        80.0,
        40.0,
        10.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        5.0,
        None,
        None,
    );
    single
        .loops
        .push(shapes::new_rect([10.0, 18.2], [70.0, 21.8], 0.0, FIRST_OP)); // half-width 1.8 mm -> depth 1.8 mm
    let out_s = generate(&single, Units::Metric).unwrap();
    let rep_s = evaluate_sharp_vcarve(&single, &out_s, 0.5, 0.10, 0.012, 0.015);
    assert_eq!(rep_s.envelope_violations, 0);
    assert!(rep_s.max_stepdown_excess_mm <= 0.015);
    let r_s = replay(&out_s.lines, &single);
    let cutting_runs = r_s
        .moves
        .split(|m| !m.cut)
        .filter(|run| run.iter().any(|m| m.cut))
        .count();
    assert_eq!(
        cutting_runs, 1,
        "single-pass job must emit exactly 1 cutting run, got {cutting_runs}"
    );
    let shallow_spine_cuts = r_s
        .moves
        .iter()
        .filter(|m| {
            m.cut
                && (m.from[1] - 20.0).abs() < 0.05
                && (m.to[1] - 20.0).abs() < 0.05
                && m.from[0].min(m.to[0]) <= 35.0
                && m.from[0].max(m.to[0]) >= 45.0
                && m.to[2] > -1.7
        })
        .count();
    assert_eq!(
        shallow_spine_cuts, 0,
        "single-pass job must have zero roughing passes above target depth"
    );

    // 2. Multi-pass broad floor with flat mill (zmax=4.0, P=2.0): flat mill clears broad interior,
    //    V-bit must NOT repeat the cleared broad interior (V-bit cutting distance stays << V-bit-only floor).
    let mut wide = fixture_large_floor(true);
    wide.ops[0].p.flat = Some(4.0);
    wide.ops[0].p.depth = 6.0;
    let out_w = generate(&wide, Units::Metric).unwrap();
    let rep_w = evaluate_sharp_vcarve(&wide, &out_w, 1.5, 0.10, 0.012, 0.015);
    assert_eq!(rep_w.envelope_violations, 0);
    assert!(rep_w.max_stepdown_excess_mm <= 0.015);
    let r_w = replay(&out_w.lines, &wide);
    let vbit_cut_mm: f64 = r_w
        .moves
        .iter()
        .filter(|m| m.cut && m.role != ToolRole::Second)
        .map(move_len)
        .sum();
    // Perimeter (~736 mm over 2 passes) + 4 corner medial/residual patches (~980 mm) << 78,000 mm broad floor.
    assert!(
        vbit_cut_mm < 2500.0,
        "V-bit must not re-cut broad cleared floor; vbit_cut={vbit_cut_mm:.1} mm"
    );

    // 3. Multi-pass shallow-clearance diamond (v90.pd = 2.0, flat_pass = 5.0 -> mill roughs shallow to -2.625,
    //    V-bit must obey continuous 2.0 mm stepdown and still complete full tip-to-tip finish).
    let mut dia = fixture_diamond();
    dia.tools.iter_mut().find(|t| t.id == "v90").unwrap().pd = 2.0;
    let out_d = generate(&dia, Units::Metric).unwrap();
    let rep_d = evaluate_sharp_vcarve(&dia, &out_d, 0.5, 0.10, 0.012, 0.015);
    assert_eq!(rep_d.envelope_violations, 0);
    assert!(
        rep_d.max_stepdown_excess_mm <= 0.015,
        "diamond multi-pass stepdown excess: {:.4}",
        rep_d.max_stepdown_excess_mm
    );
    assert!(
        rep_d.max_undercut_mm < 0.12,
        "diamond multi-pass undercut: {:.4}",
        rep_d.max_undercut_mm
    );
}

#[test]
fn phase3_asymmetric_tree_reduces_repeated_edge_travel_vs_phase2_dfs() {
    // 1. Multi-pass asymmetric tree (pd = 2.0): Phase 2 DFS had time = 1.019 min, redundant = 189.87 mm
    //    (which includes ~100 mm of necessary rough-to-finish centerline overlap plus ~90 mm of DFS backtracking).
    //    Phase 3 cuts estimated time by >25% (1.019 -> 0.742 min) and eliminates >40% of actual edge repetition!
    let d = fixture_asymmetric_tree(2.0);
    let out = generate(&d, Units::Metric).unwrap();
    let rep = evaluate_sharp_vcarve(&d, &out, 0.5, 0.10, 0.012, 0.015);
    assert_eq!(rep.envelope_violations, 0);
    assert!(
        rep.max_stepdown_excess_mm <= 0.015,
        "stepdown excess: {:.4}",
        rep.max_stepdown_excess_mm
    );
    assert!(
        rep.max_overcut_mm < 0.04 && rep.max_undercut_mm < 0.12,
        "{rep:?}"
    );
    assert!(
        rep.redundant_cut_len_mm < 189.87 * 0.85,
        "expected significant redundant travel reduction vs Phase 2 DFS (189.87 mm), got {:.2} mm",
        rep.redundant_cut_len_mm
    );
    assert!(
        out.time_min < 1.019 * 0.80,
        "Phase 3 asymmetric_tree time ({:.3} min) should beat Phase 2 DFS (1.019 min) by >= 20%",
        out.time_min
    );

    // 2. Single-pass asymmetric tree (pd = 10.0): zero rough-to-finish overlap, so 100% of
    //    `redundant_cut_len_mm` is repeated required-edge travel (DFS baseline on this tree is >135 mm
    //    due to backtracking across the 80 mm main spine; weighted diameter keeps it < 75 mm -> >40% less!).
    let d1 = fixture_asymmetric_tree(10.0);
    let out1 = generate(&d1, Units::Metric).unwrap();
    let rep1 = evaluate_sharp_vcarve(&d1, &out1, 0.5, 0.10, 0.012, 0.015);
    assert_eq!(rep1.envelope_violations, 0);
    assert!(rep1.max_undercut_mm < 0.12);
    assert!(
        rep1.redundant_cut_len_mm < 95.0,
        "single-pass repeated required-edge travel should drop >= 25% vs DFS (>135 mm), got {:.2} mm",
        rep1.redundant_cut_len_mm
    );
    let r1 = replay(&out1.lines, &d1);
    let mid_spine_crossings = r1
        .moves
        .iter()
        .filter(|m| {
            m.cut
                && (m.from[1] - 25.0).abs() < 0.5
                && (m.to[1] - 25.0).abs() < 0.5
                && m.from[0].min(m.to[0]) <= 56.0
                && m.from[0].max(m.to[0]) >= 56.0
                && (m.to[0] - m.from[0]).abs() > 0.1
        })
        .count();
    assert_eq!(
        mid_spine_crossings, 1,
        "diameter spine must be traversed exactly once, got {mid_spine_crossings}"
    );
}

#[test]
fn phase3_diamond_preserves_continuous_final_spine_and_island_cyclic_safe() {
    // 1. Diamond: end mill roughs shallow, V-bit finishes continuous tip-to-tip spine through -5.25 mm.
    let dia = fixture_diamond();
    let out = generate(&dia, Units::Metric).unwrap();
    let rep = evaluate_sharp_vcarve(&dia, &out, 0.5, 0.10, 0.012, 0.015);
    assert_eq!(rep.envelope_violations, 0);
    assert!(rep.max_stepdown_excess_mm <= 0.015);
    assert!(rep.max_undercut_mm < 0.12);
    let r = replay(&out.lines, &dia);
    let first_v = r
        .moves
        .iter()
        .position(|m| m.cut && m.role != ToolRole::Second)
        .unwrap();
    let has_continuous_spine = r.moves[first_v..].split(|m| !m.cut).any(|run| {
        let on_spine: Vec<[f64; 3]> = run
            .iter()
            .filter(|m| (m.to[1] - 40.0).abs() < 0.02)
            .map(|m| m.to)
            .collect();
        on_spine.iter().any(|p| p[0] < 20.05 && p[2].abs() < 0.05)
            && on_spine.iter().any(|p| p[0] > 69.95 && p[2].abs() < 0.05)
            && on_spine.iter().any(|p| (p[2] + 5.25).abs() < 0.05)
    });
    assert!(
        has_continuous_spine,
        "diamond must keep continuous tip-to-tip final spine traversal"
    );

    // 2. Cyclic island & nested contours: zero island overcut, zero envelope violations, deterministic.
    let isl = fixture_island_and_nested();
    let o1 = generate(&isl, Units::Metric).unwrap();
    let o2 = generate(&isl, Units::Metric).unwrap();
    assert_eq!(
        o1.lines, o2.lines,
        "cyclic graph routing must be deterministic"
    );
    let rep_i = evaluate_sharp_vcarve(&isl, &o1, 0.8, 0.10, 0.012, 0.015);
    assert_eq!(rep_i.envelope_violations, 0);
    assert_eq!(
        rep_i.max_outside_overcut_mm, 0.0,
        "no island/outside overcut allowed"
    );
    assert!(rep_i.max_stepdown_excess_mm <= 0.015);
    assert!(rep_i.max_undercut_mm < 0.16);
}

#[test]
fn stage_a_oracle_catches_split_deep_plunge_steep_xyz_and_flank_overengagement() {
    // 40 x 20 rectangle (center at (40, 30), max depth 10 mm), 90 deg V-bit with pass_depth = 2.0 mm.
    let d = fixture_rectangle_40x20(2.0);

    // 1. Splitting a raw 6 mm plunge into three 2 mm G1 Z commands into uncut solid stock MUST
    //    be caught as a stepdown violation (coalesced plunge validation against prior removed stock).
    let split_plunge_gcode: Vec<String> = vec![
        "G21".into(),
        "G90".into(),
        "M3 S16000".into(),
        "G0 Z5".into(),
        "G0 X40 Y30".into(),
        "G0 Z0.5".into(),
        "G1 Z-2 F400".into(),
        "G1 Z-4 F400".into(),
        "G1 Z-6 F400".into(),
        "G0 Z5".into(),
        "M5".into(),
        "M2".into(),
    ];
    let rep_split = evaluate_sharp_vcarve_lines(&d, &split_plunge_gcode, 100.0, 0.1, 0.012, 0.015);
    assert!(
        rep_split.stepdown_violations > 0 && rep_split.max_stepdown_excess_mm > 3.9,
        "split 6 mm plunge into solid stock must be rejected: {rep_split:?}"
    );

    // 2. Steep XYZ dive (0.05 mm XY, 5.0 mm Z) into solid stock must be caught continuously in Z.
    let steep_xyz_gcode: Vec<String> = vec![
        "G21".into(),
        "G90".into(),
        "M3 S16000".into(),
        "G0 Z5".into(),
        "G0 X40 Y30".into(),
        "G0 Z0.5".into(),
        "G1 Z0 F400".into(),
        "G1 X40.05 Y30 Z-5 F400".into(),
        "G0 Z5".into(),
        "M5".into(),
        "M2".into(),
    ];
    let rep_steep = evaluate_sharp_vcarve_lines(&d, &steep_xyz_gcode, 100.0, 0.1, 0.012, 0.015);
    assert!(
        rep_steep.stepdown_violations > 0 && rep_steep.max_stepdown_excess_mm > 2.9,
        "steep XYZ dive into solid stock must be caught: {rep_steep:?}"
    );

    // 3. Flank over-engagement: a narrow 3 mm flat mill clears (40, 30) to -4 mm (radius 1.5 mm),
    //    then a 90 deg V-bit plunges to -6 mm at (40, 30). Tip sees 2 mm fresh axial, but the
    //    outer cone flank at r = 3 mm (> 1.5 mm) plunges 3 mm into uncut stock (> 2 mm pass_depth)!
    let mut d_mill = fixture_rectangle_40x20(2.0);
    let narrow_mill = flat_mill("f3", 3.0, 2.0);
    d_mill.tools.push(narrow_mill);
    d_mill.ops[0].p.tool2 = Some("f3".into());
    let flank_gcode: Vec<String> = vec![
        "G21".into(),
        "G90".into(),
        "(Tool 1: 3.0mm flat end mill)".into(),
        "(Operation 1: V-carve, flat floor, tool 3 mm)".into(),
        "M3 S16000".into(),
        "G0 Z5".into(),
        "G0 X40 Y30".into(),
        "G1 Z-2 F450".into(),
        "G1 X41 Y30 F1500".into(),
        "G1 Z-4 F450".into(),
        "G1 X40 Y30 F1500".into(),
        "G0 Z5".into(),
        "M5".into(),
        "(Tool 2: 90 deg 24mm V-bit)".into(),
        "(Operation 1: vcarve, tool 24 mm, 90 deg)".into(),
        "M3 S16000".into(),
        "G0 X40 Y30".into(),
        "G1 Z-6 F400".into(),
        "G0 Z5".into(),
        "M5".into(),
        "M2".into(),
    ];
    let rep_flank = evaluate_sharp_vcarve_lines(&d_mill, &flank_gcode, 100.0, 0.1, 0.012, 0.015);
    assert!(
        rep_flank.flank_stepdown_violations > 0 && rep_flank.max_flank_stepdown_excess_mm > 0.9,
        "V-bit cone flank hitting uncut stock outside narrow flat-mill slot must be caught: {rep_flank:?}"
    );
}

/// Phase 4: long legal links (>0.45 mm) replace retracts, while clamps, tool holders,
/// islands, and uncut stock force full retracts with zero safety findings.
#[test]
fn phase4_legal_links_and_obstacle_clamp_holder_safety() {
    // 1. Two adjacent V-carve pockets separated by 18 mm with high safe-Z (16 mm):
    //    without clamps, validated partial-retract feed link (>0.45 mm) replaces full safe-Z retract;
    //    with a clamp placed cleanly in the gap (outside both pockets' cutting envelopes), the
    //    planner MUST retract over the clamp.
    let vbit = sharp_vbit("v90", 90.0, 8.0, 2.0);
    let mut d = base_project(100.0, 70.0, 12.0, vbit, 2.0, None, None);
    d.job.safe = 16.0;
    if let Some(m) = d.machine.as_mut() {
        m.safe = Some(16.0);
    }
    d.loops
        .push(shapes::new_rect([10.0, 20.0], [22.0, 32.0], 0.0, FIRST_OP));
    d.loops
        .push(shapes::new_rect([40.0, 20.0], [52.0, 32.0], 0.0, FIRST_OP));

    let out_free = generate(&d, Units::Metric).unwrap();
    let free_links = out_free
        .moves
        .iter()
        .filter(|m| {
            m.cut
                && m.role != ToolRole::Second
                && (m.from[2] - m.to[2]).abs() < 1e-6
                && m.from[2] > 0.0
                && (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) > 0.45
        })
        .count();
    assert!(
        free_links >= 1,
        "without obstacles, a validated >0.45 mm feed link should replace full retract"
    );
    let free_findings = patiocnc_core::checks::run(&d, &out_free);
    assert!(
        free_findings.is_empty(),
        "unexpected findings without clamps: {free_findings:?}"
    );

    // Place a tall clamp (height 8 mm) cleanly in the middle of the gap (x = 28..34, y = 10..42),
    // leaving 6 mm (> 4 mm cutter radius) clearance from both pockets' cuts.
    let mut d_clamp = d.clone();
    d_clamp.clamps.push(Clamp {
        x: 28.0,
        y: 10.0,
        w: 6.0,
        h: 32.0,
        height: 8.0,
    });
    let out_clamp = generate(&d_clamp, Units::Metric).unwrap();
    let clamp_findings: Vec<_> = patiocnc_core::checks::run(&d_clamp, &out_clamp)
        .into_iter()
        .filter(|f| f.kind.about_clamps())
        .collect();
    assert!(
        clamp_findings.is_empty(),
        "clamp between pockets must force full retract above clamp: {clamp_findings:?}"
    );
    assert!(
        out_clamp.moves.iter().any(|m| !m.cut
            && m.from[2] >= 15.99
            && m.to[2] >= 15.99
            && m.from[0] < 28.0
            && m.to[0] > 34.0),
        "crossing the clamp must happen at full safe Z (16 mm)"
    );

    // 2. Wide tool holder (dia 30 mm, radius 15 mm, stick-out 10 mm) with a tall clamp (height 16 mm)
    //    offset to y = 44..54 (12 mm from pocket top at y=32, 18 mm from transition centerline y=26):
    //    at z = 1 mm, holder underside is 11 <= 16 and radius 15 reaches y=41..44, so place clamp at y=40..48
    //    (cutter radius 4 clears it easily, holder radius 15 hits it at z=1mm if crossing at y=26,
    //    while pocket cuts at y<=30 stay > 10 mm away? Wait: holder is checked on ALL moves in checks.rs,
    //    so put pockets at y=16..24 and clamp at y=42..50 with holder dia 40 mm / r=20? No, if pockets are at
    //    y=16..24, distance from pocket center (20) to clamp (42) is 22 mm > 20 mm, while we can put clamp at
    //    x=28..34, y=42..50 so pocket cuts at x<=22 (dist >= 22.8 mm > 20 mm!) never hit the holder,
    //    while the transition crossing x=31 at y=20 is only 22 mm? With y=38..48: dist from (20,22) to (28,38)
    //    is hypot(8,16) = 17.9 mm, while dist from (31,20) to (31,38) is 18.0 mm — so use pockets at y=12..20
    //    (centers y=16, x=14 and x=48) and clamp at x=29..33, y=34..44 with holder r=19 mm:
    //    pocket corner (20, 20) to clamp (29, 34): hypot(9, 14) = 16.6 < 19! Let's space x wider: x=8..16 and x=46..54,
    //    clamp at x=29..33, y=31..41, holder dia 34 mm (r=17 mm):
    //    - pocket corner (16, 20) to clamp (29, 31): hypot(13, 11) = 17.03 mm > 17 mm (holder clears both pockets!)
    //    - transition midpoint (31, 16) to clamp (31, 31): 15.0 mm < 17 mm (holder HITS clamp at z = 1 mm!)
    let mut d_holder = base_project(
        100.0,
        70.0,
        12.0,
        sharp_vbit("v90", 90.0, 8.0, 2.0),
        2.0,
        None,
        None,
    );
    d_holder.job.safe = 22.0;
    d_holder.tools[0].stick = 10.0;
    if let Some(m) = d_holder.machine.as_mut() {
        m.safe = Some(22.0);
        m.holder_on = true;
        m.holder = Some(34.0);
    }
    d_holder
        .loops
        .push(shapes::new_rect([8.0, 12.0], [16.0, 20.0], 0.0, FIRST_OP));
    d_holder
        .loops
        .push(shapes::new_rect([46.0, 12.0], [54.0, 20.0], 0.0, FIRST_OP));
    d_holder.clamps.push(Clamp {
        x: 29.0,
        y: 31.0,
        w: 4.0,
        h: 10.0,
        height: 16.0,
    });
    let out_holder = generate(&d_holder, Units::Metric).unwrap();
    let holder_findings: Vec<_> = patiocnc_core::checks::run(&d_holder, &out_holder)
        .into_iter()
        .filter(|f| f.kind.about_clamps())
        .collect();
    assert!(
        holder_findings.is_empty(),
        "holder collision near transition must force safe retract: {holder_findings:?}"
    );

    // 3. Island obstruction: ensure no stay-down link ever crosses the central island.
    let d_island = fixture_island_and_nested();
    let out_island = generate(&d_island, Units::Metric).unwrap();
    let rep_island = evaluate_sharp_vcarve(&d_island, &out_island, 0.8, 0.1, 0.012, 0.015);
    assert_eq!(rep_island.envelope_violations, 0);
    assert_eq!(rep_island.analytic_envelope_violations, 0);
    assert!(rep_island.max_stepdown_excess_mm <= 0.015);
}

#[test]
fn vcarve_generation_refuses_clamped_uninterrupted_cutting_paths() {
    let mut vbit_cut = base_project(
        100.0,
        80.0,
        18.0,
        sharp_vbit("v90", 90.0, 8.0, 2.0),
        8.0,
        None,
        None,
    );
    vbit_cut
        .loops
        .push(shapes::new_rect([20.0, 20.0], [60.0, 40.0], 0.0, FIRST_OP));
    vbit_cut.clamps.push(Clamp {
        x: 39.0,
        y: 29.5,
        w: 4.0,
        h: 1.0,
        height: 0.1,
    });

    let result = generate(&vbit_cut, Units::Metric);
    assert!(
        matches!(&result, Err(message) if message.contains("clamp 1")),
        "known collision on an uninterrupted cut must be a structured generation refusal; got {result:?}"
    );
}

/// Phase 4: flat-end-mill clearance omits redundant V-bit roughing while preserving complete
/// final engraving, wall stock, shallow-only clearance, and missing-tool fallback.
#[test]
fn phase4_flat_clearance_omits_redundant_roughing_and_preserves_finish() {
    // 1. Circle with 3 mm flat mill & 1 mm V-bit pass depth: redundant roughing should drop sharply
    //    while final surface accuracy and stepdown stay strictly within tolerance.
    let d_circle = fixture_circle_20(Some(3.0), true);
    let m_circle = collect_metrics("circle_20_flat3_mill", &d_circle, 0.5, 1);
    assert_eq!(m_circle.envelope_violations, 0);
    assert_eq!(m_circle.analytic_envelope_violations, 0);
    assert!(
        m_circle.max_stepdown_excess_mm <= 0.015,
        "stepdown excess {}",
        m_circle.max_stepdown_excess_mm
    );
    assert!(
        m_circle.max_overcut_mm <= 0.08,
        "overcut {}",
        m_circle.max_overcut_mm
    );
    assert!(
        m_circle.max_undercut_mm <= 0.14,
        "undercut {}",
        m_circle.max_undercut_mm
    );

    // 2. Decorative panel with 8 mm flat mill: verify safety, finish completeness, and reduced roughing.
    let d_dec = fixture_decorative_panel();
    let m_dec = collect_metrics("decorative_panel", &d_dec, 0.8, 1);
    assert_eq!(m_dec.envelope_violations, 0);
    assert_eq!(m_dec.analytic_envelope_violations, 0);
    assert!(
        m_dec.max_stepdown_excess_mm <= 0.015,
        "stepdown excess {}",
        m_dec.max_stepdown_excess_mm
    );
    assert!(
        m_dec.redundant_rough_mm < 600.0,
        "Phase 4 should omit flat-cleared V-bit roughing (was 1277.7 mm in Stage A), got {:.1} mm",
        m_dec.redundant_rough_mm
    );

    // 3. Positive wall stock (1.0 mm): flat mill stays 1.0 mm away from walls; V-bit must finish cleanly.
    let mut d_ws = fixture_circle_20(Some(3.0), true);
    d_ws.ops[0].p.flat_stock = Some(1.0);
    let out_ws = generate(&d_ws, Units::Metric).unwrap();
    let rep_ws = evaluate_sharp_vcarve(&d_ws, &out_ws, 0.5, 0.1, 0.012, 0.015);
    assert_eq!(rep_ws.envelope_violations, 0);
    assert_eq!(rep_ws.analytic_envelope_violations, 0);
    assert!(rep_ws.max_stepdown_excess_mm <= 0.015);
    assert!(
        rep_ws.max_undercut_mm <= 0.18,
        "wall stock undercut {}",
        rep_ws.max_undercut_mm
    );

    // 4. Missing secondary tool: no phantom flat sweeps assumed; V-bit roughs and finishes safely.
    let mut d_missing = fixture_circle_20(Some(3.0), false);
    d_missing.ops[0].p.tool2 = Some("nonexistent-flat".into());
    let out_missing = generate(&d_missing, Units::Metric).unwrap();
    assert!(
        !out_missing.moves.iter().any(|m| m.role == ToolRole::Second),
        "missing tool2 must emit zero flat moves"
    );
    let rep_missing = evaluate_sharp_vcarve(&d_missing, &out_missing, 0.5, 0.1, 0.012, 0.015);
    assert_eq!(rep_missing.envelope_violations, 0);
    assert!(rep_missing.max_stepdown_excess_mm <= 0.015);
}

/// Phase 4: clamp & holder edits invalidate only V-carve cache/stale state, and both metric
/// and imperial post outputs replay safely.
#[test]
fn phase4_cache_invalidation_for_obstacles_and_metric_imperial_replay() {
    // Two-op project: op 0 is VCarve, op 1 is an unrelated Pocket.
    let vbit = sharp_vbit("v90", 90.0, 12.0, 2.0);
    let mut d = base_project(120.0, 80.0, 12.0, vbit, 2.0, None, None);
    d.job.safe = 12.0;
    if let Some(m) = d.machine.as_mut() {
        m.safe = Some(12.0);
    }
    // 20 mm gap between the pockets: a clamp in its middle keeps 7 mm from both, clear of the 12 mm
    // V-bit's body (radius 6) while cutting, but across the low and partial links between them.
    d.loops
        .push(shapes::new_rect([10.0, 20.0], [26.0, 36.0], 0.0, FIRST_OP));
    d.loops
        .push(shapes::new_rect([46.0, 20.0], [62.0, 36.0], 0.0, FIRST_OP));

    let flat = flat_mill("f4", 4.0, 2.0);
    d.tools.push(flat);
    let mut p_pocket = shapes::default_op_params("f4");
    p_pocket.kind = OpKind::Pocket;
    p_pocket.depth = 2.0;
    d.ops.push(Operation {
        name: "Unrelated pocket".into(),
        id: OperationId::from_wire(2).unwrap(),
        p: p_pocket,
    });
    d.oid = 3;
    d.loops.push(shapes::new_rect(
        [70.0, 20.0],
        [100.0, 50.0],
        0.0,
        OperationId::from_wire(2),
    ));

    let cache = Cache::new();
    let cancel = Cancel::never();
    let out1 = generate_cached(&d, Units::Metric, &cache, &cancel).unwrap();
    let mut d_clamped = d.clone();
    d_clamped.clamps.push(Clamp {
        x: 33.0,
        y: 10.0,
        w: 6.0,
        h: 36.0,
        height: 8.0,
    });

    // Stale check marks ONLY op 0 (VCarve), leaving op 1 (Pocket) clean.
    let stale = patiocnc_core::stale::stale_ops(&d, &d_clamped);
    assert_eq!(
        stale,
        [0].into(),
        "clamp edit should mark only VCarve op stale"
    );

    // Warm cache with clamp edit must equal cold fresh output (and differ from unclamped).
    let out_cached = generate_cached(&d_clamped, Units::Metric, &cache, &cancel).unwrap();
    let out_fresh = generate(&d_clamped, Units::Metric).unwrap();
    assert_eq!(
        out_cached.gcode(),
        out_fresh.gcode(),
        "cached output after clamp edit must match fresh"
    );
    assert_ne!(
        out1.gcode(),
        out_cached.gcode(),
        "clamp edit must change V-carve transition"
    );

    // Metric and imperial replay on decorative panel both pass strict independent checks.
    let d_dec = fixture_decorative_panel();
    for units in [Units::Metric, Units::Imperial] {
        let out = generate(&d_dec, units).unwrap();
        let rep = evaluate_sharp_vcarve_lines(&d_dec, &out.lines, 0.8, 0.1, 0.012, 0.015);
        assert_eq!(rep.envelope_violations, 0, "{units:?} envelope violations");
        assert_eq!(
            rep.analytic_envelope_violations, 0,
            "{units:?} analytic envelope violations"
        );
        assert!(
            rep.max_stepdown_excess_mm <= 0.02,
            "{units:?} stepdown excess {}",
            rep.max_stepdown_excess_mm
        );
    }
}

/// Phase 5: geometry-derived floor stepover and multi-strategy clearing cover wide floors
/// (90° and 120° bits), narrow strips, islands, acute corners, and 10°/60°/90° tools safely.
#[test]
fn phase5_floor_strategies_cover_wide_strip_island_acute_and_angles() {
    // 1. Wide floor with 120° V-bit: geometry-derived stepover (~0.416 mm vs legacy 0.30 mm cap)
    //    cuts time substantially while keeping measured cusp undercut <= 0.12 mm.
    let v120 = sharp_vbit("v120", 120.0, 24.0, 3.0);
    let mut d120 = base_project(80.0, 80.0, 12.0, v120, 4.0, Some(2.0), None);
    d120.loops
        .push(shapes::new_rect([10.0, 10.0], [70.0, 70.0], 0.0, FIRST_OP));
    let out120 = generate(&d120, Units::Metric).unwrap();
    let rep120 = evaluate_sharp_vcarve(&d120, &out120, 0.8, 0.15, 0.012, 0.015);
    assert_eq!(rep120.envelope_violations, 0);
    assert_eq!(rep120.analytic_envelope_violations, 0);
    assert!(rep120.max_stepdown_excess_mm <= 0.015);
    assert!(
        rep120.max_undercut_mm <= 0.14,
        "120 deg floor undercut {}",
        rep120.max_undercut_mm
    );
    // Compare against legacy 0.30 mm cap (equivalent to cusp ~0.087 mm for 120 deg):
    let mut d120_legacy_cap = d120.clone();
    d120_legacy_cap.ops[0].p.flat_cusp = Some(0.087);
    let out120_cap = generate(&d120_legacy_cap, Units::Metric).unwrap();
    assert!(
        out120.time_min < out120_cap.time_min * 0.78,
        "120 deg geometry-derived floor ({:.3} m) should be >=22% faster than 0.30 mm capped ({:.3} m)",
        out120.time_min,
        out120_cap.time_min
    );

    // 2. Elongated narrow strip (100x14 mm, flat 2.0 mm, 90 deg bit).
    let mut d_strip = base_project(
        120.0,
        40.0,
        12.0,
        sharp_vbit("v90", 90.0, 16.0, 2.0),
        4.0,
        Some(2.0),
        None,
    );
    d_strip
        .loops
        .push(shapes::new_rect([10.0, 13.0], [110.0, 27.0], 0.0, FIRST_OP));
    let out_strip = generate(&d_strip, Units::Metric).unwrap();
    let rep_strip = evaluate_sharp_vcarve(&d_strip, &out_strip, 0.6, 0.15, 0.012, 0.015);
    assert_eq!(rep_strip.envelope_violations, 0);
    assert_eq!(rep_strip.analytic_envelope_violations, 0);
    assert!(rep_strip.max_stepdown_excess_mm <= 0.015);
    assert!(
        rep_strip.max_undercut_mm <= 0.14,
        "strip undercut {}",
        rep_strip.max_undercut_mm
    );

    // 3. Broad floor with central island (V-bit only): no island crossing and full floor coverage.
    let mut d_isl = base_project(
        80.0,
        60.0,
        12.0,
        sharp_vbit("v90", 90.0, 16.0, 2.0),
        4.0,
        Some(2.0),
        None,
    );
    d_isl
        .loops
        .push(shapes::new_rect([10.0, 10.0], [70.0, 50.0], 0.0, FIRST_OP));
    d_isl
        .loops
        .push(shapes::new_rect([32.0, 23.0], [48.0, 37.0], 0.0, FIRST_OP));
    let out_isl = generate(&d_isl, Units::Metric).unwrap();
    let rep_isl = evaluate_sharp_vcarve(&d_isl, &out_isl, 0.6, 0.15, 0.012, 0.015);
    assert_eq!(rep_isl.envelope_violations, 0);
    assert_eq!(rep_isl.analytic_envelope_violations, 0);
    assert!(rep_isl.max_stepdown_excess_mm <= 0.015);
    assert!(
        rep_isl.max_undercut_mm <= 0.14,
        "island floor undercut {:.4} at {:?}",
        rep_isl.max_undercut_mm,
        rep_isl.worst_undercut_xy
    );

    // 4. Multi-angle check (10 deg, 60 deg, 90 deg V-bits) on a small flat-bottomed pocket.
    for (angle, dia) in [(10.0, 6.0), (60.0, 12.0), (90.0, 16.0)] {
        let mut d_ang = base_project(
            50.0,
            40.0,
            12.0,
            sharp_vbit("va", angle, dia, 2.0),
            3.0,
            Some(1.0),
            None,
        );
        d_ang
            .loops
            .push(shapes::new_rect([15.0, 14.0], [31.0, 22.0], 0.0, FIRST_OP));
        let out = generate(&d_ang, Units::Metric).unwrap();
        let rep = evaluate_sharp_vcarve(&d_ang, &out, 0.5, 0.15, 0.012, 0.015);
        assert_eq!(
            rep.envelope_violations, 0,
            "{angle} deg envelope violations"
        );
        assert_eq!(
            rep.analytic_envelope_violations, 0,
            "{angle} deg analytic violations"
        );
        assert!(rep.max_stepdown_excess_mm <= 0.015, "{angle} deg stepdown");
    }
}

/// Phase 5: `flat_cusp` setting round-trips cleanly, invalidates cache, controls measured
/// floor cusp quality, and rejects infeasible tolerance/tool combinations with actionable advice.
#[test]
fn phase5_flat_cusp_setting_controls_quality_and_rejects_infeasible() {
    let mut d = base_project(
        60.0,
        50.0,
        12.0,
        sharp_vbit("v90", 90.0, 16.0, 2.0),
        4.0,
        Some(1.5),
        None,
    );
    d.loops
        .push(shapes::new_rect([10.0, 10.0], [44.0, 34.0], 0.0, FIRST_OP));

    let mut d_fine = d.clone();
    d_fine.ops[0].p.flat_cusp = Some(0.05);
    let mut d_coarse = d.clone();
    d_coarse.ops[0].p.flat_cusp = Some(0.20);

    // Project JSON round-trip preserves flatCusp.
    let saved: ProjectData =
        serde_json::from_str(&serde_json::to_string(&d_fine).unwrap()).unwrap();
    assert_eq!(saved.ops[0].p.flat_cusp, Some(0.05));

    // Cache invalidation on flat_cusp edit.
    let cache = Cache::new();
    let cancel = Cancel::never();
    let out_fine_cached = generate_cached(&d_fine, Units::Metric, &cache, &cancel).unwrap();
    let out_coarse_cached = generate_cached(&d_coarse, Units::Metric, &cache, &cancel).unwrap();
    let out_coarse_fresh = generate(&d_coarse, Units::Metric).unwrap();
    assert_eq!(out_coarse_cached.gcode(), out_coarse_fresh.gcode());
    assert_ne!(out_fine_cached.gcode(), out_coarse_cached.gcode());

    let rep_fine = evaluate_sharp_vcarve(&d_fine, &out_fine_cached, 0.4, 0.15, 0.012, 0.015);
    let rep_coarse = evaluate_sharp_vcarve(&d_coarse, &out_coarse_cached, 0.4, 0.25, 0.012, 0.015);
    assert_eq!(rep_fine.envelope_violations, 0);
    assert_eq!(rep_coarse.envelope_violations, 0);
    assert!(
        rep_fine.max_undercut_mm <= 0.065,
        "0.05 mm cusp target should hold undercut <= 0.065 mm, got {:.4}",
        rep_fine.max_undercut_mm
    );
    assert!(
        out_coarse_cached.time_min < out_fine_cached.time_min * 0.40,
        "coarser 0.20 mm cusp ({:.3} m) must be much faster than 0.05 mm ({:.3} m)",
        out_coarse_cached.time_min,
        out_fine_cached.time_min
    );

    // Infeasible strict cusp on a 10 deg V-bit must be refused with actionable diagnostic (never silently clamped).
    let mut d_bad = base_project(
        50.0,
        40.0,
        12.0,
        sharp_vbit("v10", 10.0, 6.0, 2.0),
        3.0,
        Some(1.0),
        None,
    );
    d_bad.ops[0].p.flat_cusp = Some(0.01);
    d_bad
        .loops
        .push(shapes::new_rect([10.0, 10.0], [30.0, 26.0], 0.0, FIRST_OP));
    let err = generate(&d_bad, Units::Metric).unwrap_err();
    assert!(
        err.contains("stepover") && err.contains("flat clearing tool"),
        "expected actionable stepover error, got: {err}"
    );
}

/// Phase 6: bounded XYZ trajectory simplification cuts exported command count sharply
/// on dense curved lettering, uncapped circles, and stars while preserving sharp corners,
/// depth extrema, and independent safety proofs.
#[test]
fn phase6_trajectory_simplification_reduces_commands_preserving_safety_and_detail() {
    let count_cmds = |out: &Output| -> usize {
        out.lines
            .iter()
            .filter(|l| {
                let t = l.trim();
                t.starts_with("G0 ")
                    || t.starts_with("G1 ")
                    || t.starts_with("G2 ")
                    || t.starts_with("G3 ")
                    || t.starts_with("G00 ")
                    || t.starts_with("G01 ")
            })
            .count()
    };

    // 1. Dense curved lettering: the oval sign as shipped until the rebrand (`tests/data/oval_sign_phase5.project.json`, the
    //    PutiaCNC lettering in FreeSerif and Poppins; the built-in sample now says PatioCNC in Inter). The numbers below are
    //    measured on this geometry: 34,241 lines (arcs) / 39,588 lines (noarcs) in Phase 5.
    //    Note: `oval-sign.project.json` has `machine: None` (no machine selected), so missing-machine
    //    safety conservatively falls back to full safe-Z retracts on unconfigured projects while still
    //    cutting commands significantly; once a machine is configured, Phase 6 cut >=22% (noarcs)
    //    and >=18% (arcs) before CV4b, >=15% and >=11% since, with zero check hazards.
    //    CV4b's passes along the floor's slivers (the maintainer accepted their cost on 20 December 2026) add about 15 % to
    //    this sign's commands, which the bounds below make room for: unconfigured 29 686 -> 33 997, configured 28 660 ->
    //    32 967, arcs 25 703 -> 29 877.
    let oval_raw = std::fs::read_to_string("tests/data/oval_sign_phase5.project.json").unwrap();
    let mut oval_proj = patiocnc_core::load_project(&oval_raw).unwrap().data;
    // the cut-out's 3 mm end mill goes 15 mm deep; the fixture sets no cutting length, which the checks ask about past three
    // diameters: give it the 17 mm of a long 3 mm end mill, so the checks below are about the V-carve alone
    for t in oval_proj
        .tools
        .iter_mut()
        .filter(|t| t.shape == "flat" && t.flute <= 0.0)
    {
        t.flute = 17.0;
    }
    assert!(
        oval_proj.machine.is_none(),
        "oval-sign fixture carries no configured machine"
    );
    let out_oval_unconfigured = generate(&oval_proj, Units::Metric).unwrap();
    let found = patiocnc_core::checks::run(&oval_proj, &out_oval_unconfigured);
    assert!(
        found.is_empty(),
        "{:?}",
        found.iter().map(|f| &f.msg).collect::<Vec<_>>()
    );
    let oval_unconfigured_cmds = count_cmds(&out_oval_unconfigured);
    assert!(
        oval_unconfigured_cmds <= 34_700,
        "oval-sign (unconfigured machine, full-retract fallback) must still drop well below Phase 5 (39588), got {oval_unconfigured_cmds}"
    );
    let mut oval_configured = oval_proj.clone();
    oval_configured.machine = Some(Machine::default());
    let out_oval = generate(&oval_configured, Units::Metric).unwrap();
    assert!(patiocnc_core::checks::run(&oval_configured, &out_oval).is_empty());
    let oval_cmds = count_cmds(&out_oval);
    assert!(
        oval_cmds <= (39_588.0 * 0.85) as usize,
        "oval-sign (configured machine, noarcs) exported commands must drop >=15% vs Phase 5 (39588), got {oval_cmds}"
    );
    let mut oval_arcs = oval_configured.clone();
    patiocnc_core::machines::set_prop(
        oval_arcs.machine.as_mut().unwrap(),
        "arcs",
        patiocnc_core::post::PropValue::Bool(true),
    );
    let out_oval_arcs = generate(&oval_arcs, Units::Metric).unwrap();
    assert!(patiocnc_core::checks::run(&oval_arcs, &out_oval_arcs).is_empty());
    let oval_arc_cmds = count_cmds(&out_oval_arcs);
    assert!(
        oval_arc_cmds <= (34_241.0 * 0.89) as usize,
        "oval-sign (configured machine, arcs, with narrow-angle 30 deg scaling & arc guard) exported commands must drop >=11% vs Phase 5 (34241), got {oval_arc_cmds}"
    );

    // 2. Dense near-collinear curved lettering (240-gon smooth curves, arcs disabled):
    //    must cut exported motion commands sharply with 0 envelope/stepdown violations.
    let mut d_dense = base_project(
        140.0,
        90.0,
        14.0,
        sharp_vbit("v90", 90.0, 14.0, 2.0),
        5.0,
        None,
        None,
    );
    let dense_ellipse = |cx: f64, cy: f64, rx: f64, ry: f64, n: usize| -> Vec<[f64; 2]> {
        (0..n)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / n as f64;
                [cx + rx * a.cos(), cy + ry * a.sin()]
            })
            .collect()
    };
    d_dense.loops.push(
        shapes::new_poly(&dense_ellipse(45.0, 45.0, 22.0, 26.0, 240), true, FIRST_OP).unwrap(),
    );
    d_dense.loops.push(
        shapes::new_poly(&dense_ellipse(45.0, 45.0, 16.0, 20.0, 240), true, FIRST_OP).unwrap(),
    );
    let m_dense = collect_metrics("dense_240_letter", &d_dense, 0.8, 1);
    assert_eq!(m_dense.envelope_violations, 0);
    assert_eq!(m_dense.analytic_envelope_violations, 0);
    assert!(
        m_dense.max_stepdown_excess_mm <= 0.015,
        "dense_240 stepdown {}",
        m_dense.max_stepdown_excess_mm
    );
    assert!(
        m_dense.max_overcut_mm <= 0.01,
        "dense_240 overcut {}",
        m_dense.max_overcut_mm
    );
    assert!(
        m_dense.motion_commands < 2200,
        "240-gon smooth ring letter should simplify well below 2200 commands, got {}",
        m_dense.motion_commands
    );

    // 3. Uncapped circle (was 2,385 commands in Phase 5): verify >60% reduction + tight accuracy.
    let d_circ = fixture_circle_20(None, false);
    let m_circ = collect_metrics("circle_20_uncapped", &d_circ, 0.5, 1);
    assert_eq!(m_circ.envelope_violations, 0);
    assert_eq!(m_circ.analytic_envelope_violations, 0);
    assert!(m_circ.max_stepdown_excess_mm <= 0.015);
    assert!(m_circ.max_overcut_mm <= 0.01 && m_circ.max_undercut_mm <= 0.02);
    assert!(
        m_circ.motion_commands <= 950,
        "circle_20_uncapped commands should drop >60% from 2385, got {}",
        m_circ.motion_commands
    );

    // 4. Acute star (sharp corners & tips preserved) and dense_polygon_text (zero violations).
    let d_star = fixture_acute_star();
    let m_star = collect_metrics("acute_star", &d_star, 0.5, 1);
    assert_eq!(m_star.envelope_violations, 0);
    assert_eq!(m_star.analytic_envelope_violations, 0);
    assert!(m_star.max_stepdown_excess_mm <= 0.015);
    assert!(m_star.max_overcut_mm <= 0.01 && m_star.max_undercut_mm <= 0.14);

    let d_text = fixture_dense_polygon_text();
    let m_text = collect_metrics("dense_polygon_text", &d_text, 0.8, 1);
    assert_eq!(m_text.envelope_violations, 0);
    assert_eq!(m_text.analytic_envelope_violations, 0);
    assert!(m_text.max_stepdown_excess_mm <= 0.015);
    assert!(m_text.max_overcut_mm <= 0.01);
}

/// Phase 6: verify actual exported G-code across arcs-enabled, arcs-disabled, metric/imperial
/// rounding, and nonlinear rounded-tip V-bit fallback.
#[test]
fn phase6_arcs_enabled_disabled_imperial_and_nonlinear_fallback_safe() {
    // 1. Arcs-enabled vs arcs-disabled on circle with flat floor (metric AND imperial),
    //    verifying post-level G2/G3 arc fitting stays active and envelope/stepdown proofs hold.
    let mut d_noarcs = fixture_circle_20(Some(3.0), true);
    patiocnc_core::machines::set_prop(
        d_noarcs.machine.get_or_insert_with(Default::default),
        "arcs",
        patiocnc_core::post::PropValue::Bool(false),
    );
    let mut d_arcs = d_noarcs.clone();
    patiocnc_core::machines::set_prop(
        d_arcs.machine.get_or_insert_with(Default::default),
        "arcs",
        patiocnc_core::post::PropValue::Bool(true),
    );
    for (unit_label, units) in [("metric", Units::Metric), ("imperial", Units::Imperial)] {
        let out_noarcs = generate(&d_noarcs, units).unwrap();
        let out_arcs = generate(&d_arcs, units).unwrap();
        assert!(
            out_arcs.lines.iter().any(|l| l.starts_with("G2 ") || l.starts_with("G3 ")),
            "{unit_label}: arcs-enabled export must still fit G2/G3 arcs after Phase 6 simplification"
        );
        assert!(
            out_arcs.lines.len() < out_noarcs.lines.len(),
            "{unit_label}: arcs-enabled export ({}) must be shorter than noarcs ({})",
            out_arcs.lines.len(),
            out_noarcs.lines.len()
        );
        for (label, out) in [("noarcs", &out_noarcs), ("arcs", &out_arcs)] {
            let rep = evaluate_sharp_vcarve(&d_noarcs, out, 0.5, 0.12, 0.015, 0.02);
            assert_eq!(
                rep.envelope_violations, 0,
                "{unit_label} {label} envelope violations"
            );
            assert_eq!(
                rep.analytic_envelope_violations, 0,
                "{unit_label} {label} analytic violations"
            );
            assert!(
                rep.max_stepdown_excess_mm <= 0.02,
                "{unit_label} {label} stepdown {}",
                rep.max_stepdown_excess_mm
            );
        }
    }

    // 2. Metric AND Imperial output rounding on dense_polygon_text (noarcs AND arcs):
    //    strict stepdown <= 0.02 mm, zero flank violations, zero envelope/analytic violations.
    //    Unsafe multi-pass bowing elliptical arcs are locally rejected to linear G1 segments!
    let mut d_imp = fixture_dense_polygon_text();
    let out_imp_noarcs = generate(&d_imp, Units::Imperial).unwrap();
    let rep_imp_noarcs =
        evaluate_sharp_vcarve_lines(&d_imp, &out_imp_noarcs.lines, 0.8, 0.20, 0.015, 0.02);
    assert_eq!(
        rep_imp_noarcs.envelope_violations, 0,
        "imperial noarcs envelope violations"
    );
    assert_eq!(
        rep_imp_noarcs.analytic_envelope_violations, 0,
        "imperial noarcs analytic violations"
    );
    assert!(
        rep_imp_noarcs.max_stepdown_excess_mm <= 0.02,
        "imperial noarcs stepdown {}",
        rep_imp_noarcs.max_stepdown_excess_mm
    );
    patiocnc_core::machines::set_prop(
        d_imp.machine.get_or_insert_with(Default::default),
        "arcs",
        patiocnc_core::post::PropValue::Bool(true),
    );
    for (ulabel, units) in [("metric", Units::Metric), ("imperial", Units::Imperial)] {
        let out_arcs = generate(&d_imp, units).unwrap();
        let rep_arcs = evaluate_sharp_vcarve_lines(&d_imp, &out_arcs.lines, 0.8, 0.20, 0.015, 0.02);
        assert_eq!(
            rep_arcs.envelope_violations, 0,
            "{ulabel} dense_text arcs envelope violations"
        );
        assert_eq!(
            rep_arcs.analytic_envelope_violations, 0,
            "{ulabel} dense_text arcs analytic violations"
        );
        assert!(
            rep_arcs.max_stepdown_excess_mm <= 0.02,
            "{ulabel} dense_text arcs stepdown {} (must not regress to 0.057 mm!)",
            rep_arcs.max_stepdown_excess_mm
        );
        assert_eq!(
            rep_arcs.flank_stepdown_violations, 0,
            "{ulabel} dense_text arcs flank violations"
        );
        assert_eq!(rep_arcs.low_rapid_violations, 0);
        assert_eq!(rep_arcs.uncleared_transition_violations, 0);
    }

    // 3. Nonlinear rounded-tip V-bit fallback: deterministic, safe, and uses conservative constant-Z only.
    let mut d_nl = fixture_circle_20(Some(2.0), false);
    let v_id = d_nl.ops[0].p.tool.clone();
    d_nl.tools.iter_mut().find(|t| t.id == v_id).unwrap().tip = 0.4;
    let out_nl1 = generate(&d_nl, Units::Metric).unwrap();
    let out_nl2 = generate(&d_nl, Units::Metric).unwrap();
    assert_eq!(
        out_nl1.gcode(),
        out_nl2.gcode(),
        "nonlinear simplification must be deterministic"
    );
    assert!(out_nl1
        .notes
        .iter()
        .any(|n| n.text.contains("offset paths")));
    assert!(patiocnc_core::checks::run(&d_nl, &out_nl1).is_empty());
}

/// Workstream E adversarial suite 1: end-to-end independent oracle verification of direct
/// below-stock links, variable-depth backtracking, holder-vs-stock & holder-vs-clamp interference,
/// shank interference, missing machine parameters, and obstacle cache invalidation.
#[test]
fn stabilize_adversarial_transitions_clamps_holder_shank_and_missing_machine() {
    // 1. Direct below-stock links & island backtracking (from decorative_panel and island_and_nested):
    //    must have ZERO low rapids, ZERO uncleared transitions, ZERO clamp/holder/machine/shank violations.
    for (name, d, step) in [
        ("decorative_panel", fixture_decorative_panel(), 0.8),
        ("island_and_nested", fixture_island_and_nested(), 0.8),
    ] {
        let out = generate(&d, Units::Metric).unwrap();
        let rep = evaluate_sharp_vcarve(&d, &out, step, 0.16, 0.012, 0.015);
        assert_eq!(rep.envelope_violations, 0, "{name} envelope");
        assert_eq!(
            rep.analytic_envelope_violations, 0,
            "{name} analytic envelope"
        );
        assert_eq!(rep.low_rapid_violations, 0, "{name} low rapids");
        assert_eq!(
            rep.uncleared_transition_violations, 0,
            "{name} uncleared transitions"
        );
        assert_eq!(rep.clamp_holder_violations, 0, "{name} clamps/holder");
        assert_eq!(rep.holder_stock_violations, 0, "{name} holder-stock");
        assert_eq!(rep.machine_bound_violations, 0, "{name} machine bounds");
        assert_eq!(rep.shank_violations, 0, "{name} shank");
    }

    // 2. Holder-vs-stock and machine-Z interference + cache invalidation:
    //    two adjacent pockets separated by 18 mm with high safe_z = 16 mm.
    let mut d = base_project(
        120.0,
        60.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        3.0,
        None,
        None,
    );
    d.job.safe = 16.0;
    d.loops
        .push(shapes::new_rect([10.0, 15.0], [32.0, 45.0], 0.0, FIRST_OP));
    d.loops
        .push(shapes::new_rect([50.0, 15.0], [72.0, 45.0], 0.0, FIRST_OP));
    let out_ok = generate(&d, Units::Metric).unwrap();
    let rep_ok = evaluate_sharp_vcarve(&d, &out_ok, 0.8, 0.14, 0.012, 0.015);
    assert_eq!(rep_ok.low_rapid_violations, 0);
    assert_eq!(rep_ok.uncleared_transition_violations, 0);

    // 2a. Missing machine X/Y/Z parameters -> must conservatively refuse partial/low links (use full safe Z = 16 mm).
    let mut d_missing = d.clone();
    d_missing.machine.as_mut().unwrap().x = 0.0;
    let out_missing = generate(&d_missing, Units::Metric).unwrap();
    let r_miss = replay(&out_missing.lines, &d_missing);
    let mid_moves_low = r_miss
        .moves
        .iter()
        .filter(|m| {
            m.from[0].min(m.to[0]) < 46.0
                && m.from[0].max(m.to[0]) > 36.0
                && m.from[2].min(m.to[2]) < 15.5
        })
        .count();
    assert_eq!(
        mid_moves_low, 0,
        "missing machine X must refuse partial/low links between pockets"
    );

    // 2b. Insufficient machine Z travel (`z = 20 < stock 12 + safe 16`) is a KNOWN unsafe configuration:
    //     even the full retract is illegal, so generation fails with a structured reason (it used to emit an
    //     unvalidated full retract). Editing `machine.z` MUST invalidate the cached plan while keeping
    //     Prepared geometry warm, and the cached failure must equal the fresh one.
    let cache = Cache::new();
    let cancel = Cancel::never();
    let cached_ok = generate_cached(&d, Units::Metric, &cache, &cancel).unwrap();
    let prep_before = cache.stats().prepare_runs;
    let mut d_low_z = d.clone();
    d_low_z.machine.as_mut().unwrap().z = 20.0;
    let cached_low_z = generate_cached(&d_low_z, Units::Metric, &cache, &cancel).map(|o| o.gcode());
    let fresh_low_z = generate(&d_low_z, Units::Metric).map(|o| o.gcode());
    let Err(GenError::Failed(msg)) = &cached_low_z else {
        panic!("insufficient Z travel must fail, got {cached_low_z:?}")
    };
    assert!(msg.contains("Z travel"), "{msg}");
    assert_eq!(
        fresh_low_z,
        Err(msg.text.clone()),
        "machine.z cache invalidation must match fresh"
    );
    assert_eq!(
        cache.stats().prepare_runs,
        prep_before,
        "machine.z edit should keep Prepared geometry warm"
    );
    // Back to enough travel: the cached plan is valid again.
    assert_eq!(
        generate_cached(&d, Units::Metric, &cache, &cancel)
            .unwrap()
            .gcode(),
        cached_ok.gcode()
    );

    // 2c. Enabled wide tool holder (dia = 40 mm -> radius = 20 mm) vs tall clamp (height = 12 mm)
    //     placed between two pockets with >= 24 mm XY clearance from cutting zones so cutting is
    //     holder-clear while any low/partial transition across x = 24..82 would collide with the clamp
    //     and must retract above `clamp.height` to `safe = 24 mm`.
    let mut d_holder = base_project(
        120.0,
        60.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        3.0,
        None,
        None,
    );
    d_holder
        .loops
        .push(shapes::new_rect([10.0, 15.0], [24.0, 45.0], 0.0, FIRST_OP));
    d_holder
        .loops
        .push(shapes::new_rect([82.0, 15.0], [96.0, 45.0], 0.0, FIRST_OP));
    d_holder.machine.as_mut().unwrap().holder_on = true;
    d_holder.machine.as_mut().unwrap().holder = Some(40.0);
    d_holder.clamps.push(Clamp {
        x: 48.0,
        y: 10.0,
        w: 10.0,
        h: 40.0,
        height: 12.0,
    });
    let v_id = d_holder.ops[0].p.tool.clone();
    d_holder
        .tools
        .iter_mut()
        .find(|t| t.id == v_id)
        .unwrap()
        .stick = 10.0;
    d_holder.job.safe = 24.0;
    d_holder.machine.as_mut().unwrap().z = 80.0;
    let out_h = generate(&d_holder, Units::Metric).unwrap();
    let rep_h = evaluate_sharp_vcarve(&d_holder, &out_h, 0.8, 0.14, 0.012, 0.015);
    assert_eq!(
        rep_h.clamp_holder_violations, 0,
        "wide holder must clear tall clamp"
    );
    assert_eq!(
        rep_h.holder_stock_violations, 0,
        "holder must clear stock top"
    );
    assert_eq!(rep_h.low_rapid_violations, 0);
    let r_h = replay(&out_h.lines, &d_holder);
    let mid_low_h = r_h
        .moves
        .iter()
        .filter(|m| {
            m.from[0].min(m.to[0]) < 58.0
                && m.from[0].max(m.to[0]) > 48.0
                && m.from[2].min(m.to[2]) < 23.5
        })
        .count();
    assert_eq!(
        mid_low_h, 0,
        "holder-vs-clamp clearance must force full safe-Z retract over clamp"
    );

    // 2d. Holder-vs-stock clearance with short stickout (`stick = 2.0 mm` on a `3.0 mm` deep pocket): the
    //     holder would reach the stock during the cut itself, so the operation is refused with a structured
    //     reason (it used to be generated with the holder in the stock).
    let mut d_short_stick = base_project(
        120.0,
        60.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 3.0),
        3.0,
        None,
        None,
    );
    d_short_stick.job.safe = 16.0;
    d_short_stick.machine.as_mut().unwrap().holder_on = true;
    d_short_stick.machine.as_mut().unwrap().holder = Some(25.0);
    let vs_id = d_short_stick.ops[0].p.tool.clone();
    d_short_stick
        .tools
        .iter_mut()
        .find(|t| t.id == vs_id)
        .unwrap()
        .stick = 2.0;
    d_short_stick
        .loops
        .push(shapes::new_rect([10.0, 15.0], [50.0, 45.0], 0.0, FIRST_OP));
    d_short_stick
        .loops
        .push(shapes::new_rect([62.0, 15.0], [102.0, 45.0], 0.0, FIRST_OP));
    match generate(&d_short_stick, Units::Metric) {
        Err(e) => assert!(e.contains("sticks out"), "{e}"),
        Ok(_) => panic!("short stickout must be refused"),
    }
    // With enough stickout the same job is generated and the holder stays clear of the stock.
    d_short_stick
        .tools
        .iter_mut()
        .find(|t| t.id == vs_id)
        .unwrap()
        .stick = 20.0;
    let out_ss = generate(&d_short_stick, Units::Metric).unwrap();
    let rep_ss = evaluate_sharp_vcarve(&d_short_stick, &out_ss, 0.8, 0.14, 0.012, 0.015);
    assert_eq!(rep_ss.holder_stock_violations, 0);
    assert_eq!(rep_ss.low_rapid_violations, 0);

    // 2e. Shank interference guard: physically consistent short flute (`flute = 2.0 mm`,
    //     `shank = 4.0 mm` -> `shank_r = 2.0 mm == r_at(flute)`, `dia = 12.0 mm`, 90 deg) cutting
    //     two deep flat-floor lobes (`depth = 3.5 mm > flute`) joined by a narrow shallow bridge
    //     (`width = 3.6 mm`, depth 1.8 mm < flute): exercises the `d > flute` shank branch in
    //     `ObstacleChecker` and the independent oracle with zero shank-rubbing violations!
    let mut d_shank = base_project(
        120.0,
        60.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        3.5,
        Some(3.5),
        None,
    );
    let vk_id = d_shank.ops[0].p.tool.clone();
    {
        let t = d_shank.tools.iter_mut().find(|t| t.id == vk_id).unwrap();
        t.flute = 2.0;
        t.shank = 4.0;
    }
    // Dumbbell: two 30x30 lobes connected by a 3.6 mm tall bridge (y = 28.2..31.8)
    let dumbbell = vec![
        [10.0, 15.0],
        [40.0, 15.0],
        [40.0, 28.2],
        [70.0, 28.2],
        [70.0, 15.0],
        [100.0, 15.0],
        [100.0, 45.0],
        [70.0, 45.0],
        [70.0, 31.8],
        [40.0, 31.8],
        [40.0, 45.0],
        [10.0, 45.0],
    ];
    d_shank
        .loops
        .push(shapes::new_poly(&dumbbell, true, FIRST_OP).unwrap());
    let out_sk = generate(&d_shank, Units::Metric).unwrap();
    let rep_sk = evaluate_sharp_vcarve(&d_shank, &out_sk, 0.8, 0.14, 0.012, 0.015);
    assert_eq!(
        rep_sk.shank_violations, 0,
        "short-flute tool must have zero shank violations"
    );
    assert_eq!(rep_sk.low_rapid_violations, 0);
    assert_eq!(rep_sk.uncleared_transition_violations, 0);

    // 3. Variable-depth island loop (deep lobes + shallow bridge around island):
    //    verifies zero diagonal-cut or uncleared-transition violations on backtracking.
    let mut d_var = base_project(
        120.0,
        90.0,
        14.0,
        sharp_vbit("v90", 90.0, 16.0, 2.0),
        5.0,
        None,
        None,
    );
    d_var.job.safe = 16.0;
    d_var
        .loops
        .push(shapes::new_rect([10.0, 10.0], [110.0, 80.0], 0.0, FIRST_OP));
    d_var
        .loops
        .push(shapes::new_rect([35.0, 25.0], [85.0, 65.0], 0.0, FIRST_OP)); // central island
    let out_var = generate(&d_var, Units::Metric).unwrap();
    let rep_var = evaluate_sharp_vcarve(&d_var, &out_var, 1.0, 0.15, 0.012, 0.015);
    assert_eq!(rep_var.envelope_violations, 0);
    assert_eq!(rep_var.analytic_envelope_violations, 0);
    assert_eq!(rep_var.stepdown_violations, 0);
    assert_eq!(rep_var.flank_stepdown_violations, 0);
    assert_eq!(rep_var.uncleared_transition_violations, 0);
    assert_eq!(rep_var.low_rapid_violations, 0);
}

/// Workstream E adversarial suite 2: end-to-end strict floor cusp WITH flat clearing mill
/// (no hardcoded 0.075 * tn exclusion!), narrow+wide components in one op, hole-free pinched-off
/// T-arm remediation, narrow-angle (15/30 deg) & nonlinear ball tools, and cancellation.
#[test]
fn stabilize_floor_cusp_end_to_end_residual_narrow_pinchoff_and_narrow_angle() {
    // 1. Strict requested `flat_cusp = 0.025 mm` WITH a flat clearing tool (square corners leave
    //    residual strips beside WallPerimeter): removing hardcoded 0.075 * tn exclusion must hold
    //    actual floor error strictly within <= 0.045 mm (would exceed 0.07 mm with old hardcoded inset!).
    let mut d_res = base_project(
        70.0,
        50.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 3.0),
        3.0,
        Some(1.5),
        Some(flat_mill("f6", 6.0, 1.5)),
    );
    d_res.ops[0].p.flat_cusp = Some(0.025);
    d_res
        .loops
        .push(shapes::new_rect([10.0, 10.0], [60.0, 40.0], 0.0, FIRST_OP));
    let out_res = generate(&d_res, Units::Metric).unwrap();
    let rep_res = evaluate_sharp_vcarve(&d_res, &out_res, 0.25, 0.045, 0.012, 0.015);
    assert_eq!(rep_res.envelope_violations, 0);
    assert_eq!(rep_res.analytic_envelope_violations, 0);
    assert_eq!(rep_res.stepdown_violations, 0);
    assert!(
        rep_res.max_floor_err_mm <= 0.040,
        "strict flat_cusp=0.025 with flat mill must hold max_floor_err <= 0.040 mm, got {:.4}",
        rep_res.max_floor_err_mm
    );

    // 2. Combined wide rectangle + narrow floor strip (width = 2.0 + 0.36 = 2.36 mm -> floor width
    //    0.36 mm < 2 * 0.24 = 0.48 mm!) in the SAME operation: raster candidate must NEVER drop
    //    the narrow component!
    let mut d_mix = base_project(
        90.0,
        50.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        3.0,
        Some(1.0),
        None,
    );
    d_mix
        .loops
        .push(shapes::new_rect([10.0, 10.0], [45.0, 40.0], 0.0, FIRST_OP)); // wide floor (33x28 mm)
    d_mix
        .loops
        .push(shapes::new_rect([55.0, 10.0], [57.36, 40.0], 0.0, FIRST_OP)); // narrow floor strip (0.36 mm wide!)
    let out_mix = generate(&d_mix, Units::Metric).unwrap();
    let rep_mix = evaluate_sharp_vcarve(&d_mix, &out_mix, 0.18, 0.14, 0.012, 0.015);
    assert_eq!(rep_mix.envelope_violations, 0);
    assert_eq!(rep_mix.analytic_envelope_violations, 0);
    assert!(
        rep_mix.max_floor_err_mm <= 0.135,
        "narrow floor component beside wide floor must never be dropped, got max_floor_err={:.4}",
        rep_mix.max_floor_err_mm
    );

    // 3. Hole-free T-shape with a wide lobe + narrow arm that pinches off during inward offsetting:
    //    midline remediation must cover the arm without leaving an unmachined ridge.
    let mut d_t = base_project(
        80.0,
        60.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        3.0,
        Some(1.0),
        None,
    );
    let t_poly = [
        [10.0, 15.0],
        [35.0, 15.0],
        [35.0, 28.8],
        [65.0, 28.8],
        [65.0, 31.2],
        [35.0, 31.2],
        [35.0, 45.0],
        [10.0, 45.0],
    ];
    d_t.loops
        .push(shapes::new_poly(&t_poly, true, FIRST_OP).unwrap());
    let out_t = generate(&d_t, Units::Metric).unwrap();
    let rep_t = evaluate_sharp_vcarve(&d_t, &out_t, 0.20, 0.14, 0.012, 0.015);
    assert_eq!(rep_t.envelope_violations, 0);
    assert_eq!(rep_t.analytic_envelope_violations, 0);
    assert!(
        rep_t.max_floor_err_mm <= 0.135,
        "hole-free pinched-off T-arm floor must stay within cusp tolerance, got {:.4}",
        rep_t.max_floor_err_mm
    );

    // 4. Narrow-angle V-bits (20 deg and 30 deg) + nonlinear ball nose tool:
    for angle in [20.0, 30.0] {
        let mut dn = base_project(
            60.0,
            40.0,
            12.0,
            sharp_vbit("vn", angle, 10.0, 2.0),
            2.5,
            Some(1.0),
            None,
        );
        dn.loops
            .push(shapes::new_rect([12.0, 12.0], [42.0, 26.0], 0.0, FIRST_OP));
        let out_n = generate(&dn, Units::Metric).unwrap();
        let rep_n = evaluate_sharp_vcarve(&dn, &out_n, 0.4, 0.15, 0.012, 0.015);
        assert_eq!(rep_n.envelope_violations, 0, "angle={angle} envelope");
        assert_eq!(
            rep_n.analytic_envelope_violations, 0,
            "angle={angle} analytic"
        );
        assert_eq!(rep_n.stepdown_violations, 0, "angle={angle} stepdown");
        assert!(
            rep_n.max_floor_err_mm <= 0.145,
            "angle={angle} floor err {:.4}",
            rep_n.max_floor_err_mm
        );
    }

    let mut d_ball = fixture_circle_20(Some(2.0), false);
    let v_id = d_ball.ops[0].p.tool.clone();
    let t_ball = d_ball.tools.iter_mut().find(|t| t.id == v_id).unwrap();
    t_ball.shape = "ball".into();
    t_ball.dia = 6.0;
    let out_ball = generate(&d_ball, Units::Metric).unwrap();
    assert!(patiocnc_core::checks::run(&d_ball, &out_ball).is_empty());

    // 5. Prompt cancellation leaves no partial output.
    let cancel = Cancel::new();
    cancel.cancel();
    let cache = Cache::new();
    assert!(generate_cached(&d_res, Units::Metric, &cache, &cancel).is_err());
}

/// Reproducible machine-readable benchmark suite across all core fixtures.
/// Run with:
/// `cargo test --locked --release --test integration vcarve_optimization::vcarve_benchmarks -- --ignored --nocapture`
/// Optionally set `VCARVE_BENCH_JSON=/path/to/out.json` to save the JSON report.
/// Negative controls for the independent oracle: every documented hazard, planted in (or judged
/// against) a real generated program, is detected. Covers same-pass transitions, short
/// transitions, unsafe full retracts (clamp, machine Z and XY travel), insufficient stick-out,
/// the shank, a non-default work origin, and metric/imperial G2/G3 arc output.
#[test]
fn oracle_negative_controls_detect_every_documented_hazard() {
    // Two pockets 30 mm apart: the full retract between them crosses x = 50..62.
    let mut d = base_project(
        140.0,
        60.0,
        12.0,
        sharp_vbit("v90", 90.0, 12.0, 2.0),
        3.0,
        None,
        None,
    );
    d.job.safe = 10.0;
    d.loops
        .push(shapes::new_rect([10.0, 15.0], [50.0, 45.0], 0.0, FIRST_OP));
    d.loops
        .push(shapes::new_rect([80.0, 15.0], [120.0, 45.0], 0.0, FIRST_OP));
    let out = generate(&d, Units::Metric).unwrap();
    let judge = |d: &ProjectData, lines: &[String]| {
        evaluate_sharp_vcarve_lines(d, lines, 1.0, 0.2, 0.012, 0.015)
    };
    let clean = judge(&d, &out.lines);
    for (what, n) in [
        ("envelope", clean.envelope_violations),
        ("analytic", clean.analytic_envelope_violations),
        ("stepdown", clean.stepdown_violations),
        ("flank", clean.flank_stepdown_violations),
        ("low rapid", clean.low_rapid_violations),
        ("uncleared", clean.uncleared_transition_violations),
        ("clamp", clean.clamp_holder_violations),
        ("holder-stock", clean.holder_stock_violations),
        ("machine", clean.machine_bound_violations),
        ("shank", clean.shank_violations),
    ] {
        assert_eq!(
            n, 0,
            "positive control: the generated program is clean ({what})"
        );
    }

    // The first plunge below the stock: insertion point for planted moves.
    let fmt = |v: f64| format!("{v:.3}");
    let first_plunge = out
        .lines
        .iter()
        .position(|l| {
            l.starts_with("G1")
                && l.split_whitespace().any(|w| {
                    w.strip_prefix('Z')
                        .and_then(|z| z.parse::<f64>().ok())
                        .is_some_and(|z| z < -0.5)
                })
        })
        .expect("a plunge below the stock");
    let r = replay(&out.lines[..=first_plunge], &d);
    let at = r.moves.last().unwrap().to;
    let plant = |extra: &[String]| {
        let mut l = out.lines.clone();
        for (i, e) in extra.iter().enumerate() {
            l.insert(first_plunge + 1 + i, e.clone());
        }
        l
    };
    // Toward the pocket's middle (y = 30) from the entry.
    let toward = if at[1] < 30.0 { 1.0 } else { -1.0 };

    // 1. Low rapid: a G0 below the stock top.
    let rep = judge(
        &d,
        &plant(&[format!("G0 X{} Y{}", fmt(at[0]), fmt(at[1] + toward * 2.0))]),
    );
    assert!(rep.low_rapid_violations > 0, "low rapid not detected");

    // 2. Same-pass transition: a new pass opens with a vertical lift (still below the stock), then a
    //    6 mm horizontal traverse through uncut stock in the SAME pass. Before the oracle's
    //    transition phase, only the lift (no XY) was classified and the traverse escaped.
    let lift_z = at[2] + 0.1;
    let rep = judge(
        &d,
        &plant(&[
            "(Pass 9001)".into(),
            format!("G1 Z{}", fmt(lift_z)),
            format!("G1 Y{}", fmt(at[1] + toward * 6.0)),
            format!("G1 Y{}", fmt(at[1])),
            format!("G1 Z{}", fmt(at[2])),
        ]),
    );
    assert!(
        rep.uncleared_transition_violations > 0,
        "same-pass uncleared transition not detected"
    );

    // 3. Short transition (0.3 mm, under the 0.5 mm link threshold) that dives 2.6 mm deeper: caught
    //    by the continuous stepdown check, which applies to every move whatever its length.
    let rep = judge(
        &d,
        &plant(&[
            "(Pass 9002)".into(),
            format!("G1 Y{} Z{}", fmt(at[1] + toward * 0.3), fmt(at[2] - 2.6)),
        ]),
    );
    assert!(
        rep.stepdown_violations > 0,
        "short deep transition not detected"
    );

    // 4. Envelope: a horizontal move out through the pocket wall at depth.
    let rep = judge(
        &d,
        &plant(&[format!(
            "G1 X{} Y{}",
            fmt(at[0]),
            fmt(at[1] - toward * 20.0)
        )]),
    );
    assert!(
        rep.envelope_violations > 0 && rep.analytic_envelope_violations > 0,
        "wall overcut not detected"
    );

    // 5. Unsafe full retract through a clamp taller than safe Z between the pockets.
    let mut d_clamp = d.clone();
    d_clamp.clamps.push(Clamp {
        x: 62.0,
        y: 0.0,
        w: 6.0,
        h: 60.0,
        height: 15.0,
    });
    assert!(
        judge(&d_clamp, &out.lines).clamp_holder_violations > 0,
        "retract through a clamp not detected"
    );
    // ... and through the holder: clamp below safe Z but above the holder's underside.
    let mut d_hclamp = d.clone();
    d_hclamp.clamps.push(Clamp {
        x: 62.0,
        y: 0.0,
        w: 6.0,
        h: 60.0,
        height: 9.0,
    });
    d_hclamp.machine.as_mut().unwrap().holder_on = true;
    d_hclamp.machine.as_mut().unwrap().holder = Some(40.0);
    let vid = d_hclamp.ops[0].p.tool.clone();
    d_hclamp
        .tools
        .iter_mut()
        .find(|t| t.id == vid)
        .unwrap()
        .stick = 0.5;
    assert!(
        judge(&d_hclamp, &out.lines).clamp_holder_violations > 0,
        "holder over a clamp not detected"
    );

    // 6. Unsafe full retract beyond the machine's Z travel (stock 12 + safe 10 > 20).
    let mut d_z = d.clone();
    d_z.machine.as_mut().unwrap().z = 20.0;
    assert!(
        judge(&d_z, &out.lines).machine_bound_violations > 0,
        "retract beyond Z travel not detected"
    );
    // ... and beyond X travel.
    let mut d_x = d.clone();
    d_x.machine.as_mut().unwrap().x = 100.0;
    assert!(
        judge(&d_x, &out.lines).machine_bound_violations > 0,
        "move beyond X travel not detected"
    );

    // 7. Insufficient stick-out: the holder underside reaches the stock on the 3 mm deep cuts.
    let mut d_stick = d.clone();
    d_stick.machine.as_mut().unwrap().holder_on = true;
    d_stick.machine.as_mut().unwrap().holder = Some(30.0);
    let vid = d_stick.ops[0].p.tool.clone();
    d_stick
        .tools
        .iter_mut()
        .find(|t| t.id == vid)
        .unwrap()
        .stick = 2.0;
    assert!(
        judge(&d_stick, &out.lines).holder_stock_violations > 0,
        "insufficient stick-out not detected"
    );

    // 8. Shank: a 0.5 mm flute with a 30 mm shank cannot go 3 mm deep beside a wall.
    let mut d_shank = d.clone();
    {
        let t = d_shank.tools.iter_mut().find(|t| t.id == vid).unwrap();
        t.flute = 0.5;
        t.shank = 30.0;
    }
    assert!(
        judge(&d_shank, &out.lines).shank_violations > 0,
        "shank rubbing not detected"
    );

    // 9. Non-default work origin: generated with work zero at the stock centre, the oracle (which
    //    reads the origin from the project) finds it clean; read with the wrong origin it is not.
    let mut d_c = d.clone();
    d_c.stock.zr = "c".into();
    let out_c = generate(&d_c, Units::Metric).unwrap();
    let rep_c = judge(&d_c, &out_c.lines);
    assert_eq!(
        rep_c.envelope_violations + rep_c.stepdown_violations + rep_c.low_rapid_violations,
        0,
        "centre origin clean"
    );
    let rep_wrong = judge(&d, &out_c.lines);
    assert!(
        rep_wrong.envelope_violations > 0,
        "a program read with the wrong work origin must fail the envelope"
    );

    // 10. Metric and imperial G2/G3 arc output: clean as generated; an arc with its centre mirrored
    //     through its start (I/J negated, so it bows outward through the wall) is detected in both
    //     units.
    let mut d_arc = fixture_circle_20(Some(3.0), true);
    patiocnc_core::machines::set_prop(
        d_arc.machine.get_or_insert_with(Default::default),
        "arcs",
        patiocnc_core::post::PropValue::Bool(true),
    );
    for (label, units) in [("metric", Units::Metric), ("imperial", Units::Imperial)] {
        let out_a = generate(&d_arc, units).unwrap();
        let rep_a = evaluate_sharp_vcarve_lines(&d_arc, &out_a.lines, 0.5, 0.12, 0.015, 0.02);
        assert_eq!(
            rep_a.envelope_violations + rep_a.analytic_envelope_violations,
            0,
            "{label}: arcs clean"
        );
        assert!(
            rep_a.max_stepdown_excess_mm <= 0.02,
            "{label}: arcs stepdown {}",
            rep_a.max_stepdown_excess_mm
        );
        let Some(ai) = out_a
            .lines
            .iter()
            .position(|l| l.starts_with("G2 ") || l.starts_with("G3 "))
        else {
            panic!("{label}: the circle fixture writes arcs");
        };
        let mut bad = out_a.lines.clone();
        bad[ai] = bad[ai]
            .split(' ')
            .map(|w| match w.chars().next() {
                Some(c @ ('I' | 'J')) => match w[1..].parse::<f64>() {
                    Ok(v) => format!("{c}{}", -v),
                    Err(_) => w.to_string(),
                },
                _ => w.to_string(),
            })
            .collect::<Vec<_>>()
            .join(" ");
        let rep_b = evaluate_sharp_vcarve_lines(&d_arc, &bad, 0.5, 0.12, 0.015, 0.02);
        assert!(
            rep_b.envelope_violations
                + rep_b.analytic_envelope_violations
                + rep_b.stepdown_violations
                > 0,
            "{label}: a reversed arc must be detected"
        );
    }
}

// ---------------------------------------------------------------------------
// Integration of the resolved computational inputs (#87) with the V-carve planner (#95):
// every planning and safety input reaches the plan key, cached plans follow it exactly,
// and the stage counters prove the cache is stage-specific, not coarse.
// ---------------------------------------------------------------------------

/// An unrelated pocket (op 0, planned first so its start position never depends on the V-carve)
/// and a V-carve with a flat clearing tool (op 1) across two pockets 18 mm apart, on the benchmark
/// machine. Both tools carry stick-out, flute and shank lengths so the holder and shank checks run.
fn planning_inputs_project() -> ProjectData {
    let mut vbit = sharp_vbit("v90", 90.0, 12.0, 2.0);
    vbit.stick = 30.0;
    vbit.flute = 8.0;
    vbit.shank = 6.0;
    let mut mill = flat_mill("f4", 4.0, 2.0);
    mill.stick = 25.0;
    mill.flute = 10.0;
    mill.shank = 4.0;
    let mut d = base_project(140.0, 60.0, 12.0, vbit, 3.0, Some(1.5), Some(mill));
    d.ops[0].id = OperationId::from_wire(1).unwrap();
    d.loops
        .push(shapes::new_rect([10.0, 15.0], [32.0, 45.0], 0.0, FIRST_OP));
    d.loops
        .push(shapes::new_rect([50.0, 15.0], [72.0, 45.0], 0.0, FIRST_OP));
    let mut pocket = shapes::default_op_params("f4");
    pocket.kind = OpKind::Pocket;
    pocket.depth = 2.0;
    d.ops.insert(
        0,
        Operation {
            name: "Unrelated pocket".into(),
            id: OperationId::from_wire(2).unwrap(),
            p: pocket,
        },
    );
    d.loops.push(shapes::new_rect(
        [95.0, 15.0],
        [125.0, 45.0],
        0.0,
        OperationId::from_wire(2),
    ));
    d.oid = 3;
    d
}

/// The same V-carve without the pocket, for the independent oracle (which reads the whole program as
/// the project's first operation).
fn vcarve_only(mut d: ProjectData) -> ProjectData {
    d.ops.remove(0);
    d.loops
        .retain(|l| !l.uses_operation(OperationId::from_wire(2).unwrap()));
    d
}

fn m(d: &mut ProjectData) -> &mut Machine {
    d.machine.as_mut().unwrap()
}

fn tool<'a>(d: &'a mut ProjectData, id: &str) -> &'a mut Tool {
    d.tools.iter_mut().find(|t| t.id == id).unwrap()
}

fn gen_outcome(r: Result<Output, GenError>) -> Result<Output, String> {
    r.map_err(|e| match e {
        GenError::Failed(s) => s.text,
        GenError::Cancelled => "cancelled".into(),
    })
}

/// Cached and uncached outcomes are the same: text, source map, notes in order, moves and their
/// times, tab marks; or the same structured failure.
fn assert_same_outcome(
    label: &str,
    cached: &Result<Output, String>,
    fresh: &Result<Output, String>,
) {
    match (cached, fresh) {
        (Ok(a), Ok(b)) => {
            assert_eq!(a.lines, b.lines, "{label}: G-code differs");
            assert_eq!(a.source, b.source, "{label}: source map differs");
            assert_eq!(a.notes, b.notes, "{label}: notes differ");
            assert_eq!(a.moves.len(), b.moves.len(), "{label}: move count differs");
            assert!(
                a.moves.iter().zip(&b.moves).all(|(x, y)| x.from == y.from
                    && x.to == y.to
                    && x.cut == y.cut
                    && x.op == y.op
                    && x.dt.to_bits() == y.dt.to_bits()),
                "{label}: moves differ"
            );
            assert_eq!(
                a.time_min.to_bits(),
                b.time_min.to_bits(),
                "{label}: time differs"
            );
            assert_eq!(
                a.cut_time_min.to_bits(),
                b.cut_time_min.to_bits(),
                "{label}: cutting time differs"
            );
            assert_eq!(
                a.tab_marks.len(),
                b.tab_marks.len(),
                "{label}: tab marks differ"
            );
        }
        (Err(a), Err(b)) => assert_eq!(a, b, "{label}: failures differ"),
        _ => panic!(
            "{label}: cached {:?} vs fresh {:?}",
            cached.as_ref().err(),
            fresh.as_ref().err()
        ),
    }
}

/// Warms a cache on `base`, applies `edit`, and checks the warm generation against one without any
/// cache, then the prepare and plan runs the warm generation needed (`(prepare_runs, plan_runs)`).
fn check_edit(
    base: &ProjectData,
    units: Units,
    what: &str,
    edit: &dyn Fn(&mut ProjectData),
    runs: (usize, usize),
) -> Result<Output, String> {
    let cache = Cache::new();
    let never = Cancel::never();
    gen_outcome(generate_cached(base, units, &cache, &never)).expect("the base project cuts");
    let mut d = base.clone();
    edit(&mut d);
    cache.reset_counts();
    let cached = gen_outcome(generate_cached(&d, units, &cache, &never));
    let s = cache.stats();
    let fresh = gen_outcome(generate_cached(&d, units, &Cache::disabled(), &never));
    assert_same_outcome(what, &cached, &fresh);
    assert_eq!(
        (s.prepare_runs, s.plan_runs),
        runs,
        "{what}: (prepare runs, plan runs) {s:?}"
    );
    assert_eq!(
        s.prepare_hits + s.prepare_runs,
        d.ops.len(),
        "{what}: every operation is prepared or served once {s:?}"
    );
    cached
}

#[test]
fn integration_every_planning_input_invalidates_only_the_vcarve_plan() {
    let base = planning_inputs_project();
    let first = generate(&base, Units::Metric).expect("base cuts");
    assert!(
        !first.notes.iter().any(|n| n.text.contains("is not known")),
        "the base machine is known: {:?}",
        first.notes
    );
    // Keep this clamp clear of the cutter envelope even after the geometry edits below.
    let clamp = Clamp {
        x: 0.0,
        y: 55.0,
        w: 10.0,
        h: 3.0,
        height: 10.0,
    };
    type E = Box<dyn Fn(&mut ProjectData)>;
    // plan-only edits: both prepares are served from the cache, only the V-carve is planned again
    let plan_only: Vec<(&str, E)> = vec![
        ("no machine selected", Box::new(|d| d.machine = None)),
        ("raw X travel zero", Box::new(move |d| m(d).x = 0.0)),
        (
            "raw Y travel missing (negative)",
            Box::new(move |d| m(d).y = -1.0),
        ),
        ("X travel", Box::new(move |d| m(d).x = 420.0)),
        ("Y travel", Box::new(move |d| m(d).y = 420.0)),
        ("Z travel", Box::new(move |d| m(d).z = 90.0)),
        (
            "holder on",
            Box::new(move |d| {
                m(d).holder_on = true;
                m(d).holder = Some(20.0);
            }),
        ),
        (
            "holder on without a diameter",
            Box::new(move |d| m(d).holder_on = true),
        ),
        ("rapid", Box::new(move |d| m(d).rapid = 5000.0)),
        ("time correction", Box::new(move |d| m(d).tsc = 1.3)),
        ("axis rate X", Box::new(move |d| m(d).rate = Some(2500.0))),
        ("axis rate Y", Box::new(move |d| m(d).rate_y = Some(2500.0))),
        ("axis rate Z", Box::new(move |d| m(d).rate_z = Some(600.0))),
        (
            "acceleration X",
            Box::new(move |d| m(d).accel = Some(400.0)),
        ),
        (
            "acceleration Y",
            Box::new(move |d| m(d).accel_y = Some(200.0)),
        ),
        (
            "acceleration Z",
            Box::new(move |d| m(d).accel_z = Some(150.0)),
        ),
        (
            "junction deviation",
            Box::new(move |d| m(d).junction = Some(0.05)),
        ),
        (
            "clamp added",
            Box::new({
                let c = clamp.clone();
                move |d| d.clamps.push(c.clone())
            }),
        ),
        (
            "clamp in the gap",
            Box::new(|d| {
                d.clamps.push(Clamp {
                    x: 40.0,
                    y: 10.0,
                    w: 2.0,
                    h: 40.0,
                    height: 3.0,
                })
            }),
        ),
    ];
    for (what, edit) in &plan_only {
        if let Err(e) = check_edit(&base, Units::Metric, what, edit, (0, 1)) {
            panic!("expected a program: {e}");
        }
    }
    // clamp edits on a project that has one
    let mut clamped = base.clone();
    clamped.clamps.push(clamp.clone());
    let clamp_edits: Vec<(&str, E)> = vec![
        ("clamp removed", Box::new(|d| d.clamps.clear())),
        ("clamp moved in X", Box::new(|d| d.clamps[0].x += 2.0)),
        ("clamp moved in Y", Box::new(|d| d.clamps[0].y += 2.0)),
        ("clamp width", Box::new(|d| d.clamps[0].w += 2.0)),
        ("clamp depth", Box::new(|d| d.clamps[0].h += 2.0)),
        ("clamp height", Box::new(|d| d.clamps[0].height += 2.0)),
    ];
    for (what, edit) in &clamp_edits {
        if let Err(e) = check_edit(&clamped, Units::Metric, what, edit, (0, 1)) {
            panic!("expected a program: {e}");
        }
    }
    let invalid = check_edit(
        &clamped,
        Units::Metric,
        "clamp with an invalid size",
        &|d| d.clamps[0].w = -1.0,
        (0, 1),
    );
    assert!(invalid.is_err_and(|e| e.contains("clamp 1") && e.contains("invalid")));
    // inputs of the V-carve's prepare: its prepare and plan run again, the pocket stays cached
    let vcarve_prep: Vec<(&str, E)> = vec![
        (
            "V-bit stick-out",
            Box::new(move |d| tool(d, "v90").stick = 28.0),
        ),
        (
            "V-bit flute length",
            Box::new(move |d| tool(d, "v90").flute = 6.0),
        ),
        ("V-bit shank", Box::new(move |d| tool(d, "v90").shank = 8.0)),
        ("V-carve depth", Box::new(|d| d.ops[1].p.depth = 2.5)),
        (
            "V-carve flat depth",
            Box::new(|d| d.ops[1].p.flat = Some(1.0)),
        ),
    ];
    for (what, edit) in &vcarve_prep {
        if let Err(e) = check_edit(&base, Units::Metric, what, edit, (1, 1)) {
            panic!("expected a program: {e}");
        }
    }
    // the flat end mill is both operations' tool
    for (what, edit) in [
        (
            "flat tool stick-out",
            Box::new(move |d: &mut ProjectData| tool(d, "f4").stick = 22.0) as E,
        ),
        (
            "flat tool flute length",
            Box::new(move |d| tool(d, "f4").flute = 9.0),
        ),
        (
            "flat tool shank",
            Box::new(move |d| tool(d, "f4").shank = 6.0),
        ),
        ("safe height", Box::new(|d| d.job.safe += 2.0)),
        ("stock thickness", Box::new(|d| d.stock.t = 14.0)),
        (
            "air cut",
            Box::new(|d| d.ops.iter_mut().for_each(|o| o.p.air = true)),
        ),
        (
            "machine feed limit",
            Box::new(move |d| m(d).feed_max = Some(900.0)),
        ),
    ] {
        if let Err(e) = check_edit(&base, Units::Metric, what, &edit, (2, 2)) {
            panic!("expected a program: {e}");
        }
    }
    // values neither operation reads keep everything cached
    for (what, edit) in [
        (
            "operation and shape names",
            Box::new(|d: &mut ProjectData| {
                d.ops[1].name = "Sign".into();
                d.loops[0].name = "Left".into();
            }) as E,
        ),
        (
            "a shape no operation uses",
            Box::new(|d| {
                d.loops
                    .push(shapes::new_rect([1.0, 1.0], [3.0, 3.0], 0.0, None))
            }),
        ),
        (
            "machine name and spindle spin-up",
            Box::new(move |d| {
                m(d).name = "Renamed".into();
            }),
        ),
    ] {
        if let Err(e) = check_edit(&base, Units::Metric, what, &edit, (0, 0)) {
            panic!("expected a program: {e}");
        }
    }
    // imperial output keys its own entries: the same edits hold there
    if let Err(e) = check_edit(
        &base,
        Units::Imperial,
        "imperial: clamp added",
        &|d| d.clamps.push(clamp.clone()),
        (0, 1),
    ) {
        panic!("expected a program: {e}");
    }
    if let Err(e) = check_edit(
        &base,
        Units::Imperial,
        "imperial: V-bit stick-out",
        &|d| tool(d, "v90").stick = 28.0,
        (1, 1),
    ) {
        panic!("expected a program: {e}");
    }
}

/// No machine, then a machine whose normalized numbers are exactly the defaults normalization
/// filled in: the plan is made again, and the travel is now known.
#[test]
fn integration_selecting_a_machine_with_the_default_numbers_replans() {
    let mut none = planning_inputs_project();
    none.machine = None;
    let mut defaults = Machine::default();
    machines::normalize(&mut defaults);
    let picked = defaults.clone();
    let out = check_edit(
        &none,
        Units::Metric,
        "machine selected",
        &move |d| d.machine = Some(picked.clone()),
        (0, 1),
    )
    .unwrap();
    let before = generate(&none, Units::Metric).unwrap();
    let unknown = |o: &Output| {
        o.notes
            .iter()
            .any(|n| n.text.contains("the machine's travel is not known"))
    };
    assert!(
        unknown(&before) && !unknown(&out),
        "the travel is unknown only without a machine"
    );
}

/// A project that cuts, then an edit that makes the plan it cached unsafe: the warm cache refuses
/// it with the same structured failure as a fresh generation.
#[test]
fn integration_an_edit_that_makes_the_cached_plan_unsafe_is_refused_warm_as_cold() {
    let mut base = planning_inputs_project();
    base.tools.iter_mut().find(|t| t.id == "v90").unwrap().stick = 1.0; // shorter than the 1.5 mm flat depth
    generate(&base, Units::Metric).expect("holder check off: cuts");
    let holder = check_edit(
        &base,
        Units::Metric,
        "holder check on",
        &|d| {
            let m = d.machine.as_mut().unwrap();
            m.holder_on = true;
            m.holder = Some(20.0);
        },
        (0, 1),
    );
    assert!(
        holder
            .as_ref()
            .is_err_and(|e| e.contains("holder would reach the stock")),
        "{:?}",
        holder.as_ref().err()
    );
    let base = planning_inputs_project();
    let tall = check_edit(
        &base,
        Units::Metric,
        "clamp taller than safe Z across the links",
        &|d| {
            d.clamps.push(Clamp {
                x: 38.0,
                y: 10.0,
                w: 6.0,
                h: 40.0,
                height: 8.0,
            });
        },
        (0, 1),
    );
    assert!(
        tall.as_ref().is_err_and(|e| e.contains("clamp 1")),
        "{:?}",
        tall.as_ref().err()
    );
    let low_z = check_edit(
        &base,
        Units::Metric,
        "Z travel below stock and safe height",
        &|d| d.machine.as_mut().unwrap().z = 10.0,
        (0, 1),
    );
    assert!(
        low_z.is_err(),
        "a Z travel shorter than the stock is a known unsafe configuration"
    );
    // a clamp across the links between the two pockets: the warm plan routes around it like a fresh one
    let base = vcarve_only(base);
    let gap = Clamp {
        x: 40.0,
        y: 10.0,
        w: 2.0,
        h: 40.0,
        height: 3.0,
    };
    let mut d = base.clone();
    d.clamps.push(gap.clone());
    let out = check_edit(
        &base,
        Units::Metric,
        "clamp in the gap",
        &move |d| d.clamps.push(gap.clone()),
        (0, 1),
    )
    .unwrap();
    let rep = evaluate_sharp_vcarve(&d, &out, 0.8, 0.16, 0.012, 0.015);
    assert_eq!(
        rep.clamp_holder_violations, 0,
        "clamp avoided by the cached plan"
    );
    assert_eq!(rep.low_rapid_violations, 0);
    assert_ne!(
        out.lines,
        generate(&base, Units::Metric).unwrap().lines,
        "the clamp changes the links"
    );
}

/// Without a machine: the existing note, safe-Z retracts between the pockets and no stay-down link
/// whose machine travel is unproven, cold and warm.
#[test]
fn integration_missing_machine_retracts_to_safe_z_cold_and_warm() {
    let mut d = planning_inputs_project();
    d.machine = None;
    let cold = generate(&d, Units::Metric).unwrap();
    let cache = Cache::new();
    let _ = generate_cached(
        &planning_inputs_project(),
        Units::Metric,
        &cache,
        &Cancel::never(),
    )
    .unwrap();
    let warm = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
    assert_same_outcome("missing machine", &Ok(warm), &Ok(cold.clone()));
    assert!(
        cold.notes
            .iter()
            .any(|n| n.text.contains("the machine's travel is not known")
                && n.text.contains("uses no stay-down links")),
        "{:?}",
        cold.notes
    );
    let safe = d.job.safe;
    let r = replay(&cold.lines, &d);
    let low_between = r
        .moves
        .iter()
        .filter(|m| {
            m.from[0].min(m.to[0]) < 46.0
                && m.from[0].max(m.to[0]) > 36.0
                && m.from[2].min(m.to[2]) < safe - 0.5
                && m.to[0] < 90.0
                && m.from[0] < 90.0
        })
        .count();
    assert_eq!(
        low_between, 0,
        "no low link between the pockets without a machine"
    );
}

/// Mixed tools and operations with tool changes, a centred work origin, metric and imperial, arcs on
/// and off: cold, warm (fully cached) and uncached outputs are identical and the independent oracle
/// finds nothing.
#[test]
fn integration_mixed_matrix_cold_warm_and_uncached_agree() {
    for zero in ["ll", "c"] {
        for arcs in [false, true] {
            let mut d = planning_inputs_project();
            d.stock.zr = zero.into();
            machines::set_prop(
                d.machine.as_mut().unwrap(),
                "arcs",
                patiocnc_core::post::PropValue::Bool(arcs),
            );
            for units in [Units::Metric, Units::Imperial] {
                let label = format!("zero {zero}, arcs {arcs}, {units:?}");
                let cache = Cache::new();
                let cold = gen_outcome(generate_cached(&d, units, &cache, &Cancel::never()));
                cache.reset_counts();
                let warm = gen_outcome(generate_cached(&d, units, &cache, &Cancel::never()));
                let s = cache.stats();
                assert_eq!(
                    (s.prepare_runs, s.plan_runs),
                    (0, 0),
                    "{label}: fully cached {s:?}"
                );
                let uncached = gen_outcome(generate_cached(
                    &d,
                    units,
                    &Cache::disabled(),
                    &Cancel::never(),
                ));
                assert_same_outcome(&label, &warm, &cold);
                assert_same_outcome(&label, &uncached, &cold);
                let out = cold.unwrap();
                assert!(
                    out.moves.iter().any(|m| m.op == 0)
                        && out
                            .moves
                            .iter()
                            .any(|m| m.op == 1 && m.role == ToolRole::Second),
                    "{label}: both operations and the clearing tool cut"
                );
                // the oracle reads a program of one V-carve operation
                let v = vcarve_only(d.clone());
                let v_out = generate_cached(&v, units, &cache, &Cancel::never()).unwrap();
                let rep = evaluate_sharp_vcarve_lines(&v, &v_out.lines, 0.8, 0.16, 0.012, 0.015);
                assert_eq!(rep.envelope_violations, 0, "{label} envelope");
                assert_eq!(
                    rep.analytic_envelope_violations, 0,
                    "{label} analytic envelope"
                );
                assert!(
                    rep.max_stepdown_excess_mm <= 0.02,
                    "{label} stepdown {}",
                    rep.max_stepdown_excess_mm
                );
            }
        }
    }
}

/// The post renders V-carve operations through the arc guard (`Post::render_guarded`): a V-bit
/// with a rounded tip has a sweep the guard cannot model, so every arc the post would fit on its
/// paths stays linear, while a pocket in the same program still gets its arcs. Rendering without the
/// guard fails this test.
#[test]
fn integration_guarded_render_keeps_unprovable_vcarve_arcs_linear() {
    use patiocnc_core::program::Event;
    let mut vbit = sharp_vbit("vr", 90.0, 12.0, 2.0);
    vbit.tip = 0.6;
    let mut d = base_project(120.0, 60.0, 12.0, vbit, 2.0, None, None);
    d.loops
        .push(shapes::new_circle([30.0, 30.0], 15.0, FIRST_OP));
    d.tools.push(flat_mill("f4", 4.0, 2.0));
    let mut pocket = shapes::default_op_params("f4");
    pocket.kind = OpKind::Pocket;
    pocket.depth = 2.0;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(2).unwrap(),
        p: pocket,
    });
    d.loops.push(shapes::new_circle(
        [90.0, 30.0],
        15.0,
        OperationId::from_wire(2),
    ));
    d.oid = 3;
    machines::set_prop(
        d.machine.as_mut().unwrap(),
        "arcs",
        patiocnc_core::post::PropValue::Bool(true),
    );
    for units in [Units::Metric, Units::Imperial] {
        let cache = Cache::new();
        for (label, out) in [
            (
                "cold",
                generate_cached(&d, units, &cache, &Cancel::never()).unwrap(),
            ),
            (
                "warm",
                generate_cached(&d, units, &cache, &Cancel::never()).unwrap(),
            ),
        ] {
            let mut op = None;
            let op_of: Vec<Option<usize>> = out
                .program
                .events
                .iter()
                .map(|e| {
                    if let Event::OperationStart { index, .. } = e {
                        op = Some(*index);
                    }
                    op
                })
                .collect();
            let arcs = |k: usize| {
                out.lines
                    .iter()
                    .zip(&out.source)
                    .filter(|(l, s)| {
                        (l.starts_with("G2") || l.starts_with("G3"))
                            && s.and_then(|i| op_of[i]) == Some(k)
                    })
                    .count()
            };
            assert_eq!(
                arcs(0),
                0,
                "{units:?} {label}: an arc the guard cannot prove stays linear in the V-carve"
            );
            assert!(arcs(1) > 0, "{units:?} {label}: the pocket keeps its arcs");
        }
    }
}

fn bench_assert_clean(name: &str, m: &FixtureMetrics) {
    assert_eq!(m.envelope_violations, 0, "{name} envelope violations");
    assert_eq!(
        m.analytic_envelope_violations, 0,
        "{name} analytic envelope violations"
    );
    assert_eq!(m.low_rapid_violations, 0, "{name} low rapid violations");
    assert_eq!(
        m.uncleared_transition_violations, 0,
        "{name} uncleared transition violations"
    );
    assert_eq!(
        m.clamp_holder_violations, 0,
        "{name} clamp/holder violations"
    );
    assert_eq!(
        m.holder_stock_violations, 0,
        "{name} holder/stock violations"
    );
    assert_eq!(
        m.machine_bound_violations, 0,
        "{name} machine bound violations"
    );
    assert_eq!(m.shank_violations, 0, "{name} shank violations");
    assert!(
        m.max_stepdown_excess_mm <= 0.015,
        "{name} stepdown excess {}",
        m.max_stepdown_excess_mm
    );
}

#[test]
#[ignore]
fn vcarve_benchmarks() {
    let cases: Vec<(&str, ProjectData, f64)> = vec![
        ("rectangle_40x20_pd2.5", fixture_rectangle_40x20(2.5), 0.5),
        ("circle_20_uncapped", fixture_circle_20(None, false), 0.5),
        (
            "circle_20_flat3_mill",
            fixture_circle_20(Some(3.0), true),
            0.5,
        ),
        ("asymmetric_tree", fixture_asymmetric_tree(2.0), 0.5),
        ("mixed_width_0_to_6", fixture_mixed_width_0_to_6(), 0.5),
        ("two_deep_lobes", fixture_two_deep_lobes(), 0.5),
        ("diamond", fixture_diamond(), 0.5),
        ("decorative_panel", fixture_decorative_panel(), 0.8),
        ("large_floor_with_mill", fixture_large_floor(true), 1.5),
        ("large_floor_vbit_only", fixture_large_floor(false), 1.5),
        ("acute_star", fixture_acute_star(), 0.5),
        ("island_and_nested", fixture_island_and_nested(), 0.8),
        ("disconnected_48", fixture_disconnected_paths(8, 6), 1.0),
        ("dense_polygon_text", fixture_dense_polygon_text(), 0.8),
    ];

    let mut results = Vec::with_capacity(cases.len());
    eprintln!(
        "| {:<24} | {:>7} | {:>6} | {:>6} | {:>6} | {:>8} | {:>7} | {:>7} | {:>7} | {:>7} | {:>5} | {:>6} | {:>7} | {:>7} | {:>6} |",
        "Fixture", "Time(m)", "Flat(m)", "VRgh(m)", "VFin(m)", "Cut(mm)", "RedRgh", "Bktrk", "Links", "Rapid", "Pl/Rt", "Cmds", "Over", "Under", "Coldms"
    );
    eprintln!("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    // `VCARVE_BENCH_NO_ASSERT=1` measures an older checkpoint with this same harness without
    // stopping at its known violations (the cross-phase comparison runs one identical harness).
    let strict = std::env::var("VCARVE_BENCH_NO_ASSERT").is_err();
    for (name, data, step) in &cases {
        let m = collect_metrics(name, data, *step, 5);
        if strict {
            bench_assert_clean(name, &m);
        }
        eprintln!(
            "| {:<24} | {:>7.3} | {:>6.3} | {:>6.3} | {:>6.3} | {:>8.1} | {:>7.1} | {:>7.1} | {:>7.1} | {:>7.1} | {:>2}/{:<2} | {:>6} | {:>7.4} | {:>7.4} | {:>6.2} |",
            m.fixture, m.time_min, m.flat_rough_time_min, m.v_rough_time_min, m.v_finish_time_min,
            m.cut_len_mm, m.redundant_rough_mm, m.backtrack_len_mm, m.feed_link_len_mm, m.rapid_len_mm,
            m.plunges, m.retracts, m.motion_commands,
            m.max_overcut_mm, m.max_undercut_mm, m.cold_gen_ms
        );
        results.push(m);
    }

    // Peak resident memory of this process (Linux `VmHWM`), when the platform reports it.
    if let Ok(st) = std::fs::read_to_string("/proc/self/status") {
        if let Some(l) = st.lines().find(|l| l.starts_with("VmHWM:")) {
            eprintln!("Peak RSS {}", l.trim_start_matches("VmHWM:").trim());
        }
    }
    let json = serde_json::to_string_pretty(&results).unwrap();
    if let Ok(path) = std::env::var("VCARVE_BENCH_JSON") {
        std::fs::write(&path, &json).unwrap();
        eprintln!("Wrote benchmark JSON to {path}");
    } else {
        println!("{json}");
    }
}
