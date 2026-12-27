//! SL1. Only regular cells have area. The drawing probes and the surface comparison's
//! point budget must never change a volume or the verdict on a small cutter.
use super::{
    gcode::{How, Step},
    goal::{Goal, Use},
    Grid, Log, Material, ProjectData, What, K,
};
use std::collections::{BTreeSet, HashMap, VecDeque};

const PIECE: f64 = 0.25;
const EPS: f64 = 0.01; // mm, including inch post rounding

#[derive(Default)]
struct Window {
    pieces: VecDeque<(f64, f64)>,
    length: f64,
    volume: f64,
}

impl Window {
    // Trim only the fraction beyond the requested length, even on a string of tiny arc chords.
    fn push(&mut self, length: f64, volume: f64, span: f64) -> Option<f64> {
        self.pieces.push_back((length, volume));
        self.length += length;
        self.volume += volume;
        while self.length > span {
            let (l, v) = self.pieces.pop_front().unwrap();
            let drop = (self.length - span).min(l);
            let take = v * (drop / l);
            self.volume -= take;
            self.length -= drop;
            if drop < l {
                self.pieces.push_front((l - drop, v - take));
                break;
            }
        }
        (self.length >= span - 1e-8).then_some(self.volume)
    }
}

#[derive(Default)]
struct Run {
    long: Window,
    short: Window,
    engaged: f64,
    // Preserve the surface before the cone's leading flank reached the centre line.
    before_tip: HashMap<usize, f64>,
    heading: [f64; 2],
    down: HashMap<usize, f64>,
}

pub(super) struct Replay {
    stock: Material,
    // At the start of a ramp the groove can be narrower than a cell.
    // Remember tip visits even when the flank missed the cell centre.
    tip_floor: HashMap<usize, f64>,
    active: Option<(usize, Option<usize>)>,
    run: Run,
    pub(super) unjudged: BTreeSet<(usize, String)>,
}

impl Replay {
    pub(super) fn new(d: &ProjectData, goals: &[Goal], start: [f64; 3]) -> Self {
        let s = &d.stock;
        let cell = goals
            .iter()
            .flat_map(|g| &g.uses)
            .map(|u| u.tool.dia / 12.0)
            .fold(0.2, f64::min);
        // Keep the first cut on a grid intersection. Translating the job
        // translates the samples with it, while the stock edges stay fixed.
        let x = start[0].rem_euclid(cell) - cell;
        let y = start[1].rem_euclid(cell) - cell;
        let grid = Grid::new([x, y, s.w + cell, s.h + cell], usize::MAX, cell);
        Self {
            tip_floor: HashMap::new(),
            stock: Material::new(grid, s.w, s.h, s.t),
            active: None,
            run: Run::default(),
            unjudged: BTreeSet::new(),
        }
    }

    pub(super) fn motion(
        &mut self,
        d: &ProjectData,
        st: &Step,
        u: &Use,
        a: [f64; 3],
        b: [f64; 3],
        log: &mut Log,
    ) {
        let op = st.op.unwrap();
        let p = &d.ops[op].p;
        let key = (op, st.tool);
        if self.active != Some(key) || st.how == How::Rapid || a[2].min(b[2]) >= 0. {
            self.run = Run::default();
            self.active = Some(key);
        }
        if a[2].min(b[2]) >= 0. || p.kind == K::Draw {
            return;
        }
        let c = &u.cutter;
        if st.how == How::Rapid || !u.step.is_finite() || u.step <= 0.0 {
            if st.how == How::Feed {
                self.unjudged.insert((op, u.tool.name.clone()));
            }
            self.stock.cut(c, a, b, |_| {});
            return;
        }

        let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        let xy = dx.hypot(dy);
        let dia = u.tool.dia;
        let cell = self.stock.grid.cell;
        let run = &mut self.run;
        let descending = xy < 1e-9 && dz < 0.;
        if !descending {
            run.down.clear();
        }
        if c.cone().is_some() {
            self.cone(st, u, a, b, log);
            return;
        }
        if xy < 1e-9 {
            run.long = Window::default();
            run.short = Window::default();
            run.engaged = 0.;
            let rim = (0.3 * c.r).max(0.5).min(c.r - cell);
            self.stock.cut(c, a, b, |t| {
                if t.depth_in > rim && dz < 0. {
                    let bite = run.down.entry(t.k).or_default();
                    *bite += t.before - t.edge;
                    if *bite > u.step + EPS {
                        log.add(What::LoadDown, st.op, st.line, *bite, t.at, || {
                            format!("{} plunge {:.2} mm, pass {:.2}", u.tool.name, *bite, u.step)
                        });
                    }
                }
            });
            return;
        }
        let raised =
            p.kind == K::Pocket && (p.adaptive || p.troch) && c.is_flat() && u.step > u.tool.pd;
        let length = xy.hypot(dz);
        let n = (length / PIECE).ceil() as usize;
        let mut start = a;
        for i in 1..=n {
            let distance = (i as f64 * PIECE).min(length);
            let piece = distance - (i - 1) as f64 * PIECE;
            let t = distance / length;
            let end = [0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * t);
            let at = [end[0], end[1]];
            if raised && engaged(&self.stock, start, [dx / xy, dy / xy], c.r, u.tool.pd) {
                run.engaged += piece * xy / length;
                if run.engaged > dia + 1e-8 {
                    log.add(What::Engagement, st.op, st.line, run.engaged, at, || {
                        format!(
                            "{} above 150° for {:.2} mm, diameter {dia:.2}",
                            u.tool.name, run.engaged
                        )
                    });
                }
            } else {
                run.engaged = 0.;
            }
            let mut depth = 0.;
            self.stock
                .cut(c, start, end, |t| depth += t.before - t.edge);
            let volume = depth * cell * cell;
            for (window, span, limit, what) in [
                (&mut run.long, dia, 1.5, What::LoadLong),
                (&mut run.short, 1., 3., What::LoadShort),
            ] {
                if let Some(v) = window.push(piece, volume, span) {
                    let factor = v / (span * dia * u.step);
                    if factor > limit + 1e-6 {
                        log.add(what, st.op, st.line, factor, at, || {
                            format!(
                                "{} ×{factor:.2} over {span:.2} mm, pass {:.2}",
                                u.tool.name, u.step
                            )
                        });
                    }
                }
            }
            start = end;
        }
    }

    fn cone(&mut self, st: &Step, u: &Use, a: [f64; 3], b: [f64; 3], log: &mut Log) {
        let c = &u.cutter;
        let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        let xy = dx.hypot(dy);
        let run = &mut self.run;
        let cell = self.stock.grid.cell;
        // Keep the pre-cut surface while approaching each sample, including
        // across short chords. Once the axis passes it, the cut flank is
        // available to the next pass, even without a retract.
        if dz > 0. && xy < 1e-9 {
            run.before_tip.clear();
            return;
        }
        // A reversal or a new axial plunge uses the floor just cut.
        // Consecutive axial steps, however, are still the same plunge.
        if (xy > 0. || run.heading != [0., 0.]) && dx * run.heading[0] + dy * run.heading[1] <= 0. {
            run.before_tip.clear();
        }
        run.heading = [dx, dy];
        let floors = &mut self.tip_floor;
        self.stock.cut(c, a, b, |t| {
            let floor = floors.get(&t.k).copied().unwrap_or(0.);
            run.before_tip.entry(t.k).or_insert(t.before.min(floor));
        });
        let g = &self.stock.grid;
        let reach = cell * std::f64::consts::FRAC_1_SQRT_2 + 1e-9;
        g.near([a[0], a[1]], [b[0], b[1]], cell, |k, q| {
            let t = if xy > 1e-9 {
                (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / (xy * xy)).clamp(0., 1.)
            } else if dz < 0. {
                1.
            } else {
                0.
            };
            let r = (q[0] - a[0] - dx * t).hypot(q[1] - a[1] - dy * t);
            if r > reach {
                return;
            }
            // A steep descent can finish between samples. Include the
            // endpoint even when the nearest projection falls short of it.
            let z = if dz < 0. && (q[0] - b[0]).hypot(q[1] - b[1]) <= reach {
                b[2]
            } else {
                a[2] + dz * t
            }
            .max(-self.stock.thick);
            let floor = floors.entry(k).or_insert(0.);
            let before = *run
                .before_tip
                .entry(k)
                .or_insert_with(|| (self.stock.top[k] as f64).min(*floor));
            *floor = floor.min(z);
            let bite = before - z;
            if bite > u.step + EPS {
                log.add(What::LoadTip, st.op, st.line, bite, q, || {
                    format!("{} tip {bite:.2} mm, pass {:.2}", u.tool.name, u.step)
                });
            }
        });
        if xy > 0. {
            run.before_tip.retain(|&k, _| {
                let [x, y] = g.at(k);
                (x - b[0]) * dx + (y - b[1]) * dy >= 0. || (x - b[0]).hypot(y - b[1]) <= reach
            });
        }
    }
}

// Probe just outside the already swept disc, before removing this piece.
// Count 5° sectors with more than the tool's normal pass still standing.
fn engaged(m: &Material, a: [f64; 3], dir: [f64; 2], r: f64, pd: f64) -> bool {
    let g = &m.grid;
    let radius = r + 0.71 * g.cell;
    let mut sectors = 0;
    for i in 0..36 {
        let (s, c) = (5. * i as f64 - 87.5).to_radians().sin_cos();
        let x = a[0] + radius * (dir[0] * c - dir[1] * s);
        let y = a[1] + radius * (dir[1] * c + dir[0] * s);
        if x >= 0. && y >= 0. && x < m.size[0] && y < m.size[1] {
            let k =
                ((y - g.from[1]) / g.cell) as usize * g.nx + ((x - g.from[0]) / g.cell) as usize;
            if m.top[k] as f64 > a[2] + pd + EPS {
                sectors += 1;
            }
        }
    }
    sectors > 30
}
