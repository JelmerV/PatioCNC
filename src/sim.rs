//! Material-removal simulation on a height field: the stock top is z = 0, the bottom z = -thickness.
//! Each cutting move is stamped into the grid with the tool's radial profile, so the result shows
//! what the finished part looks like (flat pockets, ball and V-bit grooves, through cuts).
use crate::model::{ProjectData, Tool};
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::toolpath::{Move, ToolGeo};

mod band;
use band::{union, Band, Grid};

/// Height of the cutter surface above its tip at radial distance `rho` (infinity outside the tool).
fn rise(g: &ToolGeo, rho: f64) -> f64 {
    g.rise(rho)
}

/// The height a grid point at distance `rho` from the cutter's axis is cut to, with the tip at `z` (`None`: not lowered).
/// `tab` is the rise table (step `step`), `r` the cutter's radius and `cell` the grid spacing.
///
/// A grid point stands for the cell around it, so the rim is drawn as an edge band one cell wide centred on the rim: the height
/// blends from the rim's cut height (`z` plus the rise there) half a cell inside to the stock top half a cell outside. The wall then
/// comes out where the cutter really is, at most about two cells wide whatever its depth. A band reaching only outwards (as this once
/// was, 1.5 cells wide) moves every wall that far out and turns a shallow pass into a wide chamfer on a coarse grid.
/// The height never gets lower further from the axis (when the table does not), which the level sweep relies on.
/// Precomputed per-slot cutter table used during simulation.
#[derive(Clone)]
struct SimTool {
    r: f64,
    /// Rise above tip at step `cell / 2`. The last entry lies beyond the rim, in line with the entry before it and the rim.
    tab: Vec<f32>,
    /// True when `tab` never decreases with radius, so `stamp_move` can sweep level stretches.
    monotonic: bool,
    /// Radius inside which `tab` equals `tab[0]` (flat bottom fast path).
    flat_r: f64,
    /// Rise at the rim.
    rim_rise: f64,
}

impl SimTool {
    /// The rise at `k` table steps from the axis, between the entries on a straight line: rounding to the nearest entry instead left
    /// ripples of up to a quarter of a cell on the walls of V-bits and ball noses.
    fn rise_at(&self, k: f64) -> f64 {
        let last = self.tab.len().saturating_sub(1);
        let i = (k as usize).min(last);
        let a = self.tab.get(i).copied().unwrap_or(0.0) as f64;
        let b = self.tab.get(i + 1).copied().unwrap_or(a as f32) as f64;
        a + (b - a) * (k - i as f64).clamp(0.0, 1.0)
    }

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
            let cut = z + self.rise_at(rho * inv_step);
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

/// About how many grid points a cutting move visits on a grid of cells `c` mm, the way `Band::stamp_move` sweeps it: each piece is a
/// stretch with the cutter's reach around it. `r` is the cutter's radius, `horiz` the length across and `dz` the depth change.
fn move_work((r, horiz, dz): (f64, f64, f64), c: f64) -> f64 {
    let n = ((dz / 0.01).ceil().min((horiz / (c * 0.7)).ceil())).max(1.0);
    let ext = r + c / 2.0;
    n * (2.0 * ext * horiz / n + std::f64::consts::PI * ext * ext) / (c * c)
}

fn sweep_work(cuts: &[(f64, f64, f64)], c: f64) -> f64 {
    cuts.iter().map(|&k| move_work(k, c)).sum()
}

/// A move's length across and its depth change, mm.
fn spans(m: &Move) -> (f64, f64) {
    (
        (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]),
        (m.to[2] - m.from[2]).abs(),
    )
}

/// How many threads cut a long program: the cores but one, which is left for the window, and at most eight.
pub fn cutting_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get().saturating_sub(1))
        .clamp(1, 8)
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

/// Moves that visit at least this many grid points (`move_work`) are cut on several threads; fewer are done before the threads have
/// started.
const PARALLEL_WORK: f64 = 200e3;
/// The grid points a time slice (`Sim::advance_for`) starts with, before it looks at the clock again: a few milliseconds on one core.
const FIRST_WORK: f64 = 1e6;
/// What a move costs that cuts nothing, in grid points, so a run of them is not taken for free.
const MOVE_WORK: f64 = 100.0;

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
            let (horiz, dz) = spans(m);
            cuts.push((r, horiz, dz));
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

    /// The same grid with nothing cut yet.
    pub fn uncut(&self) -> Sim {
        Sim {
            z: vec![0.0; self.z.len()],
            tools: self.tools.clone(),
            skip: self.skip.clone(),
            draws: self.draws.clone(),
            checkpoints: Vec::new(),
            done: 0,
            part: 0.0,
            replayed: 0,
            every: 0,
            tip: [0.0, 0.0, 10.0],
            dirty: None,
            ..*self
        }
    }

    /// The tool of every slot (three per operation, `Move::slot`), as cutter geometry.
    pub(crate) fn slot_tools(data: &ProjectData) -> impl Iterator<Item = Option<ToolGeo>> + '_ {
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
                    let n = ((g.r / step).ceil() as usize).max(1);
                    let mut tab: Vec<f32> =
                        (0..n).map(|k| rise(&g, k as f64 * step) as f32).collect();
                    // the rim lies between the last two entries, on the line through them
                    let rim_rise = rise(&g, g.r);
                    let (inner, before) = ((n - 1) as f64 * step, tab[n - 1] as f64);
                    let past = (rim_rise - before) * step / (g.r - inner).max(1e-9);
                    tab.push((before + past) as f32);
                    let monotonic = tab.windows(2).all(|w| w[1] >= w[0]);
                    let base = tab.first().copied().unwrap_or(0.0);
                    let flat_k = tab.iter().take_while(|&&h| h == base).count();
                    let flat_r = if flat_k >= tab.len() {
                        g.r
                    } else if flat_k > 0 {
                        ((flat_k as f64 - 1.0) * step).min(g.r)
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
        // the work done at a time, in grid points: a move of a big cutter on a fine grid can take thousands of times as long as a short
        // one, so it is not a number of moves. More while a batch takes less than half of the budget: the larger the batch, the better
        // the threads share it (a few moves of a raster all lie on the same rows).
        let mut most = if budget.is_some() {
            FIRST_WORK
        } else {
            f64::INFINITY
        };
        while self.done < upto {
            let before = start.elapsed();
            if budget.is_some_and(|b| before >= b) {
                return false;
            }
            // never past the place for the next copy
            let stop = upto.min(self.done + self.every - self.done % self.every);
            let (mut end, mut work) = (self.done, 0.0);
            while end < stop {
                let w = self.work_of(&moves[end]);
                if end > self.done && work + w > most {
                    break;
                }
                (end, work) = (end + 1, work + w);
            }
            let cut = &moves[self.done..end];
            self.stamp_moves(cut, work);
            self.replayed += cut.len() as u64;
            self.rev += cut.len() as u64;
            self.tip = moves[end - 1].to;
            self.done = end;
            self.part = 0.0;
            self.keep_checkpoint();
            if let Some(b) = budget {
                let took = start.elapsed() - before;
                if took * 2 < b {
                    most *= 2.0;
                } else if took > b {
                    most *= 0.5;
                }
            }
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

    /// The whole surface, to cut into.
    fn band(&mut self) -> Band<'_> {
        self.bands(0..self.ny, self.ny).swap_remove(0)
    }

    /// The rows `span` of the surface in strips of `rows` rows, each of which can be cut on its own thread.
    fn bands(&mut self, span: std::ops::Range<usize>, rows: usize) -> Vec<Band<'_>> {
        let grid = Grid {
            nx: self.nx,
            ny: self.ny,
            cell: self.cell,
            ox: self.ox,
            oy: self.oy,
            t: self.t,
            tools: &self.tools,
            skip: &self.skip,
            draws: &self.draws,
        };
        self.z[span.start * self.nx..span.end * self.nx]
            .chunks_mut(rows.max(1) * self.nx)
            .enumerate()
            .map(|(i, z)| Band {
                grid,
                row0: span.start + i * rows.max(1),
                z,
                dirty: None,
            })
            .collect()
    }

    /// About how many grid points cutting this move visits.
    fn work_of(&self, m: &Move) -> f64 {
        let r = self.tool_radius(m.slot());
        if !m.cut || r <= 0.0 {
            return MOVE_WORK;
        }
        let (horiz, dz) = spans(m);
        MOVE_WORK + move_work((r, horiz, dz), self.cell)
    }

    /// Cuts whole moves, on all the cores when they are enough `work` (`work_of`). Every grid point sees the moves in their order whichever
    /// thread cuts it, so the surface is the same, bit for bit, as cutting on one.
    fn stamp_moves(&mut self, moves: &[Move], work: f64) {
        let threads = if work < PARALLEL_WORK {
            1
        } else {
            cutting_threads()
        };
        let mut dirty = None;
        if threads == 1 {
            let mut band = self.band();
            moves.iter().for_each(|m| band.stamp_move(m, 0.0, 1.0));
            dirty = band.dirty;
        } else {
            // only the rows these moves reach are shared out (a raster's moves lie close together), in more strips than threads
            // because the cutting is rarely spread evenly over them
            let row = |y: f64| ((y - self.oy) / self.cell).clamp(0.0, self.ny as f64);
            let (mut lo, mut hi) = (self.ny, 0);
            for m in moves.iter().filter(|m| m.cut) {
                let reach = self.tool_radius(m.slot()) + 2.0 * self.cell;
                lo = lo.min(row(m.from[1].min(m.to[1]) - reach).floor() as usize);
                hi = hi.max(row(m.from[1].max(m.to[1]) + reach).ceil() as usize);
            }
            if lo >= hi {
                return;
            }
            let rows = (hi - lo).div_ceil(threads * 6);
            let queue = std::sync::Mutex::new(self.bands(lo..hi, rows));
            let next = || queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
            let work = || {
                let mut dirty = None;
                while let Some(mut band) = next() {
                    moves.iter().for_each(|m| band.stamp_move(m, 0.0, 1.0));
                    dirty = union(dirty, band.dirty);
                }
                dirty
            };
            std::thread::scope(|s| {
                let helpers: Vec<_> = (1..threads).map(|_| s.spawn(work)).collect();
                dirty = work();
                for h in helpers {
                    match h.join() {
                        Ok(d) => dirty = union(dirty, d),
                        Err(e) => std::panic::resume_unwind(e),
                    }
                }
            });
        }
        self.dirty = union(self.dirty, dirty);
    }

    fn stamp_part(&mut self, m: &Move, f0: f64, f1: f64) {
        let mut band = self.band();
        band.stamp_move(m, f0, f1);
        let dirty = band.dirty;
        self.dirty = union(self.dirty, dirty);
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
            self.stamp_part(m, self.part, f);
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
            worst = worst.max(s as f64 - (z + tool.rise_at(rho / step)));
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
