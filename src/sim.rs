//! Material-removal simulation on a height field: the stock top is z = 0, the bottom z = -thickness.
//! Each cutting move is stamped into the grid with the tool's radial profile, so the result shows
//! what the finished part looks like (flat pockets, ball and V-bit grooves, through cuts).
use crate::model::{ProjectData, Tool};
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::toolpath::{Move, ToolGeo};

/// Height of the cutter surface above its tip at radial distance `rho` (infinity outside the tool).
fn rise(g: &ToolGeo, rho: f64) -> f64 {
    g.rise(rho)
}

/// The height a grid point at distance `rho` from the cutter's axis is cut to, with the tip at `z` (`None`: not lowered).
/// `tab` is the rise table (step `step`, last entry the rise at the rim), `r` the cutter's radius and `cell` the grid spacing.
///
/// A grid point stands for the cell around it, so the rim is drawn as an edge band one cell wide centred on the rim: the height
/// blends from the rim's cut height (`z` plus the rise there) half a cell inside to the stock top half a cell outside. The wall then
/// comes out where the cutter really is, at most about two cells wide whatever its depth. A band reaching only outwards (as this once
/// was, 1.5 cells wide) moves every wall that far out and turns a shallow pass into a wide chamfer on a coarse grid.
/// The height never gets lower further from the axis (when the table does not), which the level sweep relies on.
/// Precomputed per-slot cutter table used during simulation.
struct SimTool {
    r: f64,
    /// Rise above tip at step `cell / 2`, last entry at the rim.
    tab: Vec<f32>,
    /// True when `tab` never decreases with radius, so `stamp_move` can sweep level stretches.
    monotonic: bool,
    /// Radius inside which `tab` equals `tab[0]` (flat bottom fast path).
    flat_r: f64,
    /// Rise at the rim (`*tab.last()`).
    rim_rise: f64,
}

impl SimTool {
    fn cut_height(
        &self,
        inv_step: f64,
        inv_cell: f64,
        half: f64,
        b: f64,
        z: f64,
        rho: f64,
    ) -> Option<f32> {
        if rho > self.r + half {
            return None;
        }
        // a rim above the stock (a shallow V-carve) leaves no wall to draw
        let edge = if b < 0.0 {
            b * ((self.r + half - rho) * inv_cell).clamp(0.0, 1.0)
        } else {
            f64::NEG_INFINITY
        };
        let v = if rho <= self.r {
            let k = ((rho * inv_step).round() as usize).min(self.tab.len().saturating_sub(1));
            let cut = z + self.tab.get(k).copied().unwrap_or(0.0) as f64;
            // further in, a ball or V-bit is lower than its rim: only the outer half cell is part of the wall
            if rho > self.r - half {
                cut.max(edge)
            } else {
                cut
            }
        } else {
            edge
        };
        (v < 0.0 && v.is_finite()).then_some(v as f32)
    }
}

/// How fine a grid may be: at most `cells` grid points, at most `side` on either side (a texture's limit), no finer than `finest` mm,
/// and (`Sim::for_moves`) no finer than lets the whole program be cut in about `work` grid point visits (`f64::INFINITY`: no limit).
#[derive(Clone, Copy, Debug)]
pub struct GridLimits {
    pub cells: usize,
    pub side: usize,
    pub finest: f64,
    pub work: f64,
}

/// About how many grid points cutting moves visit on a grid of cells `c` mm, the way `Sim::stamp_move` sweeps them: each piece is
/// a stretch with the cutter's reach around it. `cuts` holds each cutting move's cutter radius, length across and depth change.
fn sweep_work(cuts: &[(f64, f64, f64)], c: f64) -> f64 {
    cuts.iter()
        .map(|&(r, horiz, dz)| {
            let n = ((dz / 0.01).ceil().min((horiz / (c * 0.7)).ceil())).max(1.0);
            let ext = r + c / 2.0;
            n * (2.0 * ext * horiz / n + std::f64::consts::PI * ext * ext) / (c * c)
        })
        .sum()
}

pub struct Sim {
    pub nx: usize,
    pub ny: usize,
    pub cell: f64,
    /// Where grid point (0, 0) is on the stock, mm. The grid covers `ox..ox + (nx - 1) * cell` (and the same in y); the stock outside it is
    /// never cut, so it stays at the top (0).
    pub ox: f64,
    pub oy: f64,
    /// Stock size in mm and thickness.
    pub w: f64,
    pub h: f64,
    pub t: f64,
    /// Surface height per cell (row-major, y up), between -t and 0.
    pub z: Vec<f32>,
    /// Number of moves applied so far.
    pub done: usize,
    tools: Vec<SimTool>, // three per operation (tool, second tool, detail tool)
    pub tip: [f64; 3],
    /// Bumped whenever the surface changes (the GUI uploads it again when this moves).
    pub rev: u64,
    /// How far into the move at `done` the cutter has been stamped (0..1), see `advance_into`.
    part: f64,
    /// Per operation: its moves are left out of the replay.
    pub skip: Vec<bool>,
    /// Operations that draw with a pen: they take nothing off the stock.
    draws: Vec<bool>,
    /// Copies of the surface after whole moves (`done`, heights), in order of `done`: going back in the replay starts from the nearest
    /// one before the place asked for instead of from the uncut stock, so moving back and forth along the timeline stays quick.
    checkpoints: Vec<(usize, Vec<f32>)>,
    /// How many moves have been cut in all, going back and forth included: the work the replay has done (for tests and timing).
    pub replayed: u64,
    /// A copy is kept every this many moves (set from the length of the program on the first advance; 0 = not yet).
    every: usize,
    /// The grid points changed since `take_dirty` was last called: `[ix0, iy0, ix1, iy1]`, inclusive.
    dirty: Option<[usize; 4]>,
}

/// The memory all the copies of the surface (`Sim::checkpoints`) may take together, bytes.
const CHECKPOINT_BYTES: usize = 96 << 20;

impl Sim {
    /// A grid over the whole stock; `max_cells` bounds the grid size (each side gets about sqrt of it at most).
    pub fn new(data: &ProjectData, max_cells: usize) -> Sim {
        let st = &data.stock;
        let lim = GridLimits {
            cells: max_cells,
            side: usize::MAX,
            finest: 0.05,
            work: f64::INFINITY,
        };
        Sim::over(data, [0.0, 0.0, st.w, st.h], lim)
    }

    /// A grid over only the part of the stock that `moves` can cut (the reach of each non-skipped cutting move's tool, and a margin),
    /// so a small design on a big sheet gets fine cells. The whole stock when nothing is cut.
    pub fn for_moves(data: &ProjectData, moves: &[Move], skip: &[bool], lim: GridLimits) -> Sim {
        let st = &data.stock;
        let radii = Sim::slot_tools(data)
            .map(|t| t.map_or(0.0, |g| g.r))
            .collect::<Vec<_>>();
        let draws: Vec<bool> = data.ops.iter().map(|o| o.p.kind == OpKind::Draw).collect();
        let mut cuts = Vec::new();
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for m in moves {
            if !m.cut
                || m.from[2].min(m.to[2]) > 0.0
                || draws.get(m.op).copied().unwrap_or(false)
                || skip.get(m.op).copied().unwrap_or(false)
            {
                continue;
            }
            let r = radii.get(m.slot()).copied().unwrap_or(0.0);
            if !r.is_finite() || r <= 0.0 {
                continue;
            }
            b[0] = b[0].min(m.from[0].min(m.to[0]) - r);
            b[1] = b[1].min(m.from[1].min(m.to[1]) - r);
            b[2] = b[2].max(m.from[0].max(m.to[0]) + r);
            b[3] = b[3].max(m.from[1].max(m.to[1]) + r);
            cuts.push((
                r,
                (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]),
                (m.to[2] - m.from[2]).abs(),
            ));
        }
        // a margin of a millimetre (and a few cells of the coarsest grid the stock could get) leaves the edge band and the walls
        // inside the grid, with uncut stock all round
        let pad0 = 1.0 + 3.0 * ((st.w * st.h).max(1.0) / lim.cells.max(1000) as f64).sqrt();
        let bounded = |pad: f64| {
            [
                (b[0] - pad).max(0.0),
                (b[1] - pad).max(0.0),
                (b[2] + pad).min(st.w),
                (b[3] + pad).min(st.h),
            ]
        };
        let area = bounded(pad0);
        let mut sim = if area[2] > area[0] && area[3] > area[1] {
            // the cells the memory and the texture allow, coarser where cutting the program on them would take too long
            let mut c = Sim::cell_for(area, lim);
            if sweep_work(&cuts, c) > lim.work {
                let (mut lo, mut hi) = (c, c * 2.0);
                while sweep_work(&cuts, hi) > lim.work && hi < 1e4 {
                    (lo, hi) = (hi, hi * 2.0);
                }
                for _ in 0..30 {
                    let mid = 0.5 * (lo + hi);
                    if sweep_work(&cuts, mid) > lim.work {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                c = hi;
            }
            // keep the margin wide enough for the edge band and walls even if the work budget coarsened `c`
            let area = bounded(pad0.max(1.0 + 2.0 * c));
            Sim::over(
                data,
                area,
                GridLimits {
                    finest: lim.finest.max(c),
                    ..lim
                },
            )
        } else {
            Sim::over(data, [0.0, 0.0, st.w, st.h], lim)
        };
        sim.skip = skip.to_vec();
        sim
    }

    /// The tool of every slot (three per operation, `Move::slot`), as cutter geometry.
    fn slot_tools(data: &ProjectData) -> impl Iterator<Item = Option<ToolGeo>> + '_ {
        data.ops
            .iter()
            .flat_map(|o| ToolRole::ALL.map(|role| o.p.roles().id(role)))
            .map(|id| {
                let t: Option<&Tool> = id.and_then(|id| data.tools.iter().find(|t| t.id == id));
                t.map(ToolGeo::new)
            })
    }

    /// The cells of a grid over `area` within the memory, texture and `finest` limits.
    fn cell_for(area: [f64; 4], lim: GridLimits) -> f64 {
        let (aw, ah) = ((area[2] - area[0]).max(0.0), (area[3] - area[1]).max(0.0));
        // leave 3 cells of headroom for floor(origin), ceil(end), endpoint +1, and float rounding
        let side = lim.side.max(4) as f64 - 3.0;
        (aw * ah / lim.cells.max(1000) as f64)
            .sqrt()
            .max(aw.max(ah) / side)
            .max(lim.finest)
            .max(1e-3)
    }

    /// A grid over `area` (`[x0, y0, x1, y1]` on the stock, mm).
    fn over(data: &ProjectData, area: [f64; 4], lim: GridLimits) -> Sim {
        let st = &data.stock;
        let cell = Sim::cell_for(area, lim);
        // the origin on a whole number of cells: the grid points are those of a grid over the whole stock with the same cells
        let (ox, oy) = (
            (area[0] / cell).floor() * cell,
            (area[1] / cell).floor() * cell,
        );
        let nx = (((area[2] - ox) / cell).ceil() as usize).max(2) + 1;
        let ny = (((area[3] - oy) / cell).ceil() as usize).max(2) + 1;
        // three slots per operation, one per role (`Move::slot`): its tool, its second tool (inlays, roughing) and its detail tool
        let empty_tool = || SimTool {
            r: 0.0,
            tab: vec![0.0],
            monotonic: true,
            flat_r: 0.0,
            rim_rise: 0.0,
        };
        let tools = Sim::slot_tools(data)
            .map(|g| match g {
                Some(g) => {
                    let step = cell / 2.0;
                    // the rim is drawn as an edge band one cell wide (`cut_height`)
                    // a cutter metres wide would need a table of millions of entries: it is not drawn
                    if !(g.r.is_finite() && g.r / step < 200_000.0) {
                        return empty_tool();
                    }
                    let n = (g.r / step).ceil() as usize + 1;
                    let tab: Vec<f32> = (0..=n)
                        .map(|k| rise(&g, (k as f64 * step).min(g.r)) as f32)
                        .collect();
                    let monotonic = tab.windows(2).all(|w| w[1] >= w[0]);
                    let rim_rise = *tab.last().unwrap_or(&0.0) as f64;
                    let base = tab.first().copied().unwrap_or(0.0);
                    let flat_k = tab.iter().take_while(|&&h| h == base).count();
                    let flat_r = if flat_k >= tab.len() {
                        g.r
                    } else if flat_k > 0 {
                        ((flat_k as f64 - 0.5 - 1e-6).max(0.0) * step).min(g.r)
                    } else {
                        0.0
                    };
                    SimTool {
                        r: g.r,
                        tab,
                        monotonic,
                        flat_r,
                        rim_rise,
                    }
                }
                None => empty_tool(),
            })
            .collect();
        Sim {
            nx,
            ny,
            cell,
            ox,
            oy,
            w: st.w,
            h: st.h,
            t: st.t,
            z: vec![0.0; nx * ny],
            done: 0,
            tools,
            tip: [0.0, 0.0, 10.0],
            rev: 0,
            part: 0.0,
            skip: vec![],
            draws: data.ops.iter().map(|o| o.p.kind == OpKind::Draw).collect(),
            checkpoints: vec![],
            replayed: 0,
            every: 0,
            dirty: Some([0, 0, nx - 1, ny - 1]),
        }
    }

    /// The grid points changed since the last call (`[ix0, iy0, ix1, iy1]`, inclusive), for sending only those to a picture of it.
    pub fn take_dirty(&mut self) -> Option<[usize; 4]> {
        self.dirty.take()
    }

    /// The heights of the grid points in `rect` (`[ix0, iy0, ix1, iy1]`, inclusive), row by row.
    pub fn heights_in(&self, rect: [usize; 4]) -> Vec<f32> {
        let (x1, y1) = (rect[2].min(self.nx - 1), rect[3].min(self.ny - 1));
        let mut out = Vec::with_capacity((x1 + 1 - rect[0]) * (y1 + 1 - rect[1]));
        for iy in rect[1]..=y1 {
            out.extend_from_slice(&self.z[iy * self.nx + rect[0]..=iy * self.nx + x1]);
        }
        out
    }

    fn mark(&mut self, ix0: usize, iy0: usize, ix1: usize, iy1: usize) {
        self.dirty = Some(match self.dirty {
            Some(d) => [d[0].min(ix0), d[1].min(iy0), d[2].max(ix1), d[3].max(iy1)],
            None => [ix0, iy0, ix1, iy1],
        });
    }

    fn mark_all(&mut self) {
        self.dirty = Some([0, 0, self.nx - 1, self.ny - 1]);
    }

    /// Back to the uncut stock. The copies kept along the way stay: they belong to the same program.
    pub fn reset(&mut self) {
        self.z.iter_mut().for_each(|v| *v = 0.0);
        self.done = 0;
        self.part = 0.0;
        self.rev += 1;
        self.mark_all();
    }

    /// How many copies of the surface are kept (`checkpoints`).
    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// Goes back to the surface after `upto` moves, or the nearest kept copy before it (then `done` is that copy's): never further back
    /// than needed, and never to the uncut stock when a copy will do.
    fn rewind(&mut self, upto: usize) {
        let k = self.checkpoints.partition_point(|c| c.0 <= upto);
        match k.checked_sub(1).map(|i| &self.checkpoints[i]) {
            Some((done, z)) => {
                self.z.copy_from_slice(z);
                self.done = *done;
                self.part = 0.0;
                self.rev += 1;
                self.tip = [0.0, 0.0, 10.0];
                self.mark_all();
            }
            None => self.reset(),
        }
    }

    /// Keeps a copy of the surface after `done` moves when it is time for one and there is none yet.
    fn keep_checkpoint(&mut self) {
        if self.every == 0 || self.done == 0 || !self.done.is_multiple_of(self.every) {
            return;
        }
        let k = self.checkpoints.partition_point(|c| c.0 < self.done);
        if self.checkpoints.get(k).is_some_and(|c| c.0 == self.done) {
            return;
        }
        self.checkpoints.insert(k, (self.done, self.z.clone()));
    }

    fn stamp(&mut self, op: usize, x: f64, y: f64, z: f64) {
        let (x, y) = (x - self.ox, y - self.oy);
        let Some(tool) = self.tools.get(op) else {
            return;
        };
        let mut changed = false;
        let half_cell = self.cell * 0.5;
        let (r, ext) = (tool.r, tool.r + half_cell);
        if r <= 0.0 {
            return;
        }
        let inv_cell = 1.0 / self.cell;
        let inv_step = 2.0 * inv_cell;
        let b_rim = z + tool.rim_rise;
        let bottom = -self.t as f32;
        let (ix0, ix1) = (
            (((x - ext) * inv_cell).floor().max(0.0)) as usize,
            (((x + ext) * inv_cell).ceil().max(0.0) as usize).min(self.nx - 1),
        );
        let (iy0, iy1) = (
            (((y - ext) * inv_cell).floor().max(0.0)) as usize,
            (((y + ext) * inv_cell).ceil().max(0.0) as usize).min(self.ny - 1),
        );
        for iy in iy0..=iy1 {
            let dy = iy as f64 * self.cell - y;
            for ix in ix0..=ix1 {
                let dx = ix as f64 * self.cell - x;
                let rho = (dx * dx + dy * dy).sqrt();
                let Some(v) = tool.cut_height(inv_step, inv_cell, half_cell, b_rim, z, rho) else {
                    continue;
                };
                let c = &mut self.z[iy * self.nx + ix];
                if v < *c {
                    *c = v.max(bottom);
                    changed = true;
                }
            }
        }
        if changed {
            self.mark(ix0, iy0, ix1, iy1);
        }
    }

    /// Apply moves up to (not including) index `upto`; moving backwards starts again from the nearest kept copy of the surface before it.
    pub fn advance(&mut self, moves: &[Move], upto: usize) {
        self.advance_for(moves, upto, None);
    }

    /// Like `advance`, but gives up after `budget` so a window can keep answering; returns true once `upto` is reached.
    pub fn advance_for(
        &mut self,
        moves: &[Move],
        upto: usize,
        budget: Option<std::time::Duration>,
    ) -> bool {
        let upto = upto.min(moves.len());
        if self.every == 0 && !moves.is_empty() {
            // as many copies as the memory allows (at most 48, at least 4), spread evenly over the program
            let n = (CHECKPOINT_BYTES / (self.z.len() * 4).max(1)).clamp(4, 48);
            self.every = moves.len().div_ceil(n).max(1);
        }
        // a move half cut (`advance_into`) is cut whole below; going back starts from a copy of the surface
        if upto < self.done || (upto == self.done && self.part > 0.0) {
            self.rewind(upto);
        }
        let start = std::time::Instant::now();
        while self.done < upto {
            if let Some(b) = budget {
                if start.elapsed() >= b {
                    return false;
                }
            }
            let m = &moves[self.done];
            self.stamp_move(m, 0.0, 1.0);
            self.replayed += 1;
            self.tip = m.to;
            self.done += 1;
            self.part = 0.0;
            self.rev += 1;
            self.keep_checkpoint();
        }
        if upto == 0 {
            self.tip = [0.0, 0.0, 10.0];
        }
        true
    }

    /// Goes to the place a playback position names: `upto` whole moves, then fraction `f` of the next one. Gives up after `budget` like
    /// `advance_for`; returns true once there. A move already cut part of the way is carried on, not rewound: a paused or slow playback
    /// asks for the same move every frame, and starting it again from a kept copy each time sent the view back to catching up for ever.
    pub fn seek(
        &mut self,
        moves: &[Move],
        upto: usize,
        f: f64,
        budget: Option<std::time::Duration>,
    ) -> bool {
        let resume = upto.min(moves.len()) == self.done && f >= self.part - 1e-9;
        if !resume && !self.advance_for(moves, upto, budget) {
            return false;
        }
        self.advance_into(moves, f);
        true
    }

    /// Cuts the part of a move between fractions `f0` and `f1` of its length.
    /// Cuts a level stretch from `a` to `b` at height `z` in one sweep: every cell takes the cutter's height at its distance from the
    /// stretch. The same as stamping the cutter all along it, because the cutter (and its edge band) never gets lower further out.
    fn stamp_level(&mut self, slot: usize, a: [f64; 2], b: [f64; 2], z: f64) {
        let (a, b) = (
            [a[0] - self.ox, a[1] - self.oy],
            [b[0] - self.ox, b[1] - self.oy],
        );
        let Some(tool) = self.tools.get(slot) else {
            return;
        };
        let mut changed = false;
        let half_cell = self.cell * 0.5;
        let (r, ext) = (tool.r, tool.r + half_cell);
        if r <= 0.0 {
            return;
        }
        let inv_cell = 1.0 / self.cell;
        let inv_step = 2.0 * inv_cell;
        let b_rim = z + tool.rim_rise;
        let bottom = -self.t as f32;
        // the cutter only lowers cells where its surface is below the stock top: past the first table entry that reaches z = 0 (and with
        // no edge band above the stock) nothing changes, so the sweep is cut down to that radius (a shallow V-carve ring needs a few mm, not the whole cone)
        let step = half_cell;
        let ext = if b_rim >= 0.0 {
            let k = tool.tab.partition_point(|&h| z + (h as f64) < 0.0);
            ext.min((k as f64 + 1.0) * step)
        } else {
            ext
        };
        let (x0, x1, y0, y1) = (
            a[0].min(b[0]) - ext,
            a[0].max(b[0]) + ext,
            a[1].min(b[1]) - ext,
            a[1].max(b[1]) + ext,
        );
        let (sx0, sx1, sy0, sy1) = (
            a[0].min(b[0]),
            a[0].max(b[0]),
            a[1].min(b[1]),
            a[1].max(b[1]),
        );
        let (ix0, ix1) = (
            ((x0 * inv_cell).floor().max(0.0)) as usize,
            ((x1 * inv_cell).ceil().max(0.0) as usize).min(self.nx - 1),
        );
        let (iy0, iy1) = (
            ((y0 * inv_cell).floor().max(0.0)) as usize,
            ((y1 * inv_cell).ceil().max(0.0) as usize).min(self.ny - 1),
        );
        let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = ux * ux + uy * uy;
        let inv_l2 = if l2 > 0.0 { 1.0 / l2 } else { 0.0 };
        let ext2 = ext * ext;
        // for diagonal stretches, intersect each scanline with the infinite strip of perpendicular distance `ext`
        let (inv_uy, strip_w) = if uy.abs() > 1e-9 {
            (1.0 / uy, ext * l2.sqrt() / uy.abs())
        } else {
            (0.0, f64::INFINITY)
        };
        // no grid point gets lower than the cutter's tip: one already that deep is left at once (passes overlap, so most are)
        let deepest = (z + tool.tab.first().copied().unwrap_or(0.0) as f64).max(-self.t) as f32;
        // inside the flat bottom and clear of the edge band, every cell gets `deepest` without `sqrt` or `cut_height`
        let flat_in = tool.flat_r.min(r - half_cell).max(0.0);
        let flat_in2 = if flat_in > 0.0 {
            flat_in * flat_in
        } else {
            -1.0
        };
        for iy in iy0..=iy1 {
            let py = iy as f64 * self.cell;
            // the cells of this row that can be within `ext` of the stretch
            let dyc = if py < sy0 {
                sy0 - py
            } else if py > sy1 {
                py - sy1
            } else {
                0.0
            };
            if dyc > ext {
                continue;
            }
            let half = (ext2 - dyc * dyc).sqrt();
            let (mut lo, mut hi) = (sx0 - half, sx1 + half);
            if inv_uy != 0.0 {
                let xc = a[0] + ux * (py - a[1]) * inv_uy;
                lo = lo.max(xc - strip_w);
                hi = hi.min(xc + strip_w);
            }
            if lo > hi || hi < 0.0 {
                continue;
            }
            let rx0 = ((lo * inv_cell).floor().max(0.0) as usize).max(ix0);
            let rx1 = ((hi * inv_cell).ceil().max(0.0) as usize).min(ix1);
            if rx0 > rx1 {
                continue;
            }
            let row = iy * self.nx;
            let (qy, ay) = (py - a[1], (py - a[1]) * uy);
            for ix in rx0..=rx1 {
                let c = &mut self.z[row + ix];
                if *c <= deepest {
                    continue;
                }
                let qx = ix as f64 * self.cell - a[0];
                let t = ((qx * ux + ay) * inv_l2).clamp(0.0, 1.0);
                let (dx, dy) = (qx - ux * t, qy - uy * t);
                let d2 = dx * dx + dy * dy;
                if d2 > ext2 {
                    continue;
                }
                if d2 <= flat_in2 {
                    *c = deepest;
                    changed = true;
                    continue;
                }
                let Some(v) = tool.cut_height(inv_step, inv_cell, half_cell, b_rim, z, d2.sqrt())
                else {
                    continue;
                };
                if v < *c {
                    *c = v.max(bottom);
                    changed = true;
                }
            }
        }
        if changed {
            self.mark(ix0, iy0, ix1, iy1);
        }
    }

    fn stamp_move(&mut self, m: &Move, f0: f64, f1: f64) {
        if !m.cut
            || f1 <= f0
            || self.skip.get(m.op).copied().unwrap_or(false)
            || self.draws.get(m.op).copied().unwrap_or(false)
        {
            return;
        }
        let slot = m.slot();
        // when the cutter never gets lower further out (almost every tool), the move is swept in level pieces: one piece for a level move,
        // pieces at most 0.01 mm apart in height for a ramp (each cut at its lower end, so a ramp is never left too high), and one piece at
        // the bottom for a plunge. Much faster than stamping the cutter every 0.7 cell, above all for big cutters.
        if self.tools.get(slot).is_some_and(|t| t.monotonic) {
            let at = |f: f64| {
                [
                    m.from[0] + (m.to[0] - m.from[0]) * f,
                    m.from[1] + (m.to[1] - m.from[1]) * f,
                    m.from[2] + (m.to[2] - m.from[2]) * f,
                ]
            };
            let horiz = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) * (f1 - f0);
            let dz = (m.to[2] - m.from[2]).abs() * (f1 - f0);
            let n = ((dz / 0.01).ceil().min((horiz / (self.cell * 0.7)).ceil()) as usize).max(1);
            for i in 0..n {
                let (a, b) = (
                    at(f0 + (f1 - f0) * i as f64 / n as f64),
                    at(f0 + (f1 - f0) * (i + 1) as f64 / n as f64),
                );
                let z = a[2].min(b[2]);
                if z > 0.0 {
                    continue;
                }
                self.stamp_level(slot, [a[0], a[1]], [b[0], b[1]], z);
            }
            return;
        }
        let d = ((m.to[0] - m.from[0]).powi(2)
            + (m.to[1] - m.from[1]).powi(2)
            + (m.to[2] - m.from[2]).powi(2))
        .sqrt()
            * (f1 - f0);
        let n = ((d / (self.cell * 0.7)).ceil() as usize).max(1);
        for i in 0..=n {
            let f = f0 + (f1 - f0) * i as f64 / n as f64;
            if i == 0 && f0 > 0.0 {
                continue;
            }
            // skip samples clearly above the stock
            let z = m.from[2] + (m.to[2] - m.from[2]) * f;
            if z > 0.0 {
                continue;
            }
            self.stamp(
                m.slot(),
                m.from[0] + (m.to[0] - m.from[0]) * f,
                m.from[1] + (m.to[1] - m.from[1]) * f,
                z,
            );
        }
    }

    /// Cuts the move at `done` up to fraction `f` of its length, so the material goes away under the
    /// cutter instead of a whole move at a time. Call after `advance` has reached `done`.
    /// Going back within the move goes back to the start of the move (from the nearest kept copy of the surface) and cuts it again.
    pub fn advance_into(&mut self, moves: &[Move], f: f64) {
        let f = f.clamp(0.0, 1.0);
        if f < self.part - 1e-9 {
            let at = self.done;
            self.rewind(at);
            self.advance_for(moves, at, None);
        }
        let Some(m) = moves.get(self.done) else {
            return;
        };
        if f > self.part + 1e-9 {
            self.stamp_move(m, self.part, f);
            self.part = f;
            self.rev += 1;
        }
    }

    /// Radius of the cutter in this tool slot (three per operation), 0 if there is none.
    pub fn tool_radius(&self, slot: usize) -> f64 {
        self.tools.get(slot).map_or(0.0, |t| t.r)
    }

    /// How far (mm) the stock stands inside the cutter when its tip is at (x, y, z): the largest height of the
    /// surface above the cutter's own surface, over the cutter's footprint. The outer 1.5 cells and 0.05 mm are
    /// left out: the walls of earlier cuts are an edge band reaching half a cell inside the cutter's rim, plus a cell of slack.
    pub fn inside_cutter(&self, slot: usize, x: f64, y: f64, z: f64) -> f64 {
        let Some(tool) = self.tools.get(slot) else {
            return 0.0;
        };
        // below the stock's bottom there is the table, not stock: the surface cannot be lower than that
        let z = z.max(-self.t);
        let r_in = (tool.r - self.cell * 1.5 - 0.05).max(0.0);
        let step = self.cell / 2.0;
        let mut worst = 0.0_f64;
        self.for_cells(x, y, r_in, |rho, s| {
            let k = ((rho / step).round() as usize).min(tool.tab.len() - 1);
            worst = worst.max(s as f64 - (z + tool.tab[k] as f64));
        });
        worst
    }

    /// The largest height (mm) the surface has above `top` in the ring between radius `r_in` and `r_out` around (x, y).
    pub fn above_in_ring(&self, x: f64, y: f64, r_in: f64, r_out: f64, top: f64) -> f64 {
        let mut worst = f64::NEG_INFINITY;
        self.for_cells(x, y, r_out, |rho, s| {
            if rho > r_in {
                worst = worst.max(s as f64 - top);
            }
        });
        worst
    }

    /// Calls `f(distance, surface height)` for every stock grid point within `r` of (x, y); stock outside the simulated sub-grid is uncut (0).
    fn for_cells(&self, x: f64, y: f64, r: f64, mut f: impl FnMut(f64, f32)) {
        let (x, y) = (x - self.ox, y - self.oy);
        let min_ix = (-self.ox / self.cell).ceil() as isize;
        let max_ix = ((self.w - self.ox) / self.cell).floor() as isize;
        let min_iy = (-self.oy / self.cell).ceil() as isize;
        let max_iy = ((self.h - self.oy) / self.cell).floor() as isize;
        let ix0 = (((x - r) / self.cell).floor() as isize).max(min_ix);
        let ix1 = (((x + r) / self.cell).ceil() as isize).min(max_ix);
        let iy0 = (((y - r) / self.cell).floor() as isize).max(min_iy);
        let iy1 = (((y + r) / self.cell).ceil() as isize).min(max_iy);
        for iy in iy0..=iy1 {
            let dy = iy as f64 * self.cell - y;
            let in_y = iy >= 0 && (iy as usize) < self.ny;
            for ix in ix0..=ix1 {
                let dx = ix as f64 * self.cell - x;
                let rho = (dx * dx + dy * dy).sqrt();
                if rho <= r {
                    let h = if in_y && ix >= 0 && (ix as usize) < self.nx {
                        self.z[iy as usize * self.nx + ix as usize]
                    } else {
                        0.0
                    };
                    f(rho, h);
                }
            }
        }
    }

    pub fn at(&self, ix: usize, iy: usize) -> f32 {
        self.z[iy * self.nx + ix]
    }
    pub fn through(&self, ix: usize, iy: usize) -> bool {
        self.at(ix, iy) <= -self.t as f32 + 1e-4
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod skip_tests {
    use super::*;
    use crate::{generate, shapes, Units};

    #[test]
    fn a_skipped_operation_leaves_the_stock_uncut() {
        let mut f = shapes::blank_project();
        let d = &mut f.data;
        d.stock.w = 60.0;
        d.stock.h = 40.0;
        d.stock.t = 12.0;
        d.ops.push(crate::model::Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p: shapes::default_op_params(&d.tools[0].id),
        });
        d.ops[0].p.kind = OpKind::Pocket;
        d.ops[0].p.depth = 3.0;
        d.oid = 1;
        d.act = crate::ids::OperationId::from_wire(1);
        d.loops.push(shapes::new_rect(
            [15.0, 10.0],
            [45.0, 30.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        ));
        let o = generate(d, Units::Metric).unwrap();
        let mut a = Sim::new(d, 20000);
        a.advance(&o.moves, o.moves.len());
        assert!(a.z.iter().any(|&z| z < -1.0), "the pocket is cut");
        let mut b = Sim::new(d, 20000);
        b.skip = vec![true];
        b.advance(&o.moves, o.moves.len());
        assert!(
            b.z.iter().all(|&z| z == 0.0),
            "a hidden operation cuts nothing"
        );
    }
}
