//! THROWAWAY PROTOTYPE for docs/plans/stock-aware-planning.md. Not for main.
//!
//! A stock ledger: the height of the material on a grid, cut by the generator's own moves (`Output::moves`) in order. Before a move
//! is stamped, it is measured against what stands: how much it takes at once (axial), how far in from the rim that goes (radial), the
//! volume, and for a flat end mill the engagement angle on the leading half of the tool. It answers the plan's questions on cost
//! (time, memory), on what a check on finished moves sees, and on what a planner could ask.
//!
//! `CELL=0.25 cargo test --release --test integration toolpath_hunt::probe::samples -- --ignored --nocapture`
use super::goal;
use patiocnc_core::checks::tool_of;
use patiocnc_core::model::{ProjectData, Units};
use patiocnc_core::opkind::OpKind as K;
use patiocnc_core::role::ToolRole;
use patiocnc_core::toolpath::{generate, Move, ShapeKind, ToolGeo};
use std::time::Instant;

/// A cutter as a table of its rise.
pub struct Bit {
    pub r: f64,
    pub flat: bool,
    step: f64,
    tab: Vec<f32>,
}

impl Bit {
    pub fn new(g: &ToolGeo, c: f64) -> Bit {
        let step = (c / 4.0).min(g.r / 64.0).max(1e-3);
        let n = (g.r / step).ceil() as usize + 2;
        let tab = (0..n)
            .map(|k| {
                let v = g.rise((k as f64 * step).min(g.r));
                if v.is_finite() {
                    v as f32
                } else {
                    0.0
                }
            })
            .collect();
        Bit {
            r: g.r,
            flat: matches!(g.shape, ShapeKind::Flat | ShapeKind::Bull),
            step,
            tab,
        }
    }
    #[inline]
    fn rise(&self, d: f64) -> f64 {
        if self.flat {
            return 0.0;
        }
        let k = d / self.step;
        let i = (k as usize).min(self.tab.len() - 2);
        let (a, b) = (self.tab[i] as f64, self.tab[i + 1] as f64);
        a + (b - a) * (k - i as f64).clamp(0.0, 1.0)
    }
    /// The cross-section (mm²) a fresh groove `pd` deep has.
    fn slot_area(&self, pd: f64) -> f64 {
        let n = 400;
        let dx = self.r / n as f64;
        (0..n)
            .map(|k| (pd - self.rise((k as f64 + 0.5) * dx)).max(0.0) * dx)
            .sum::<f64>()
            * 2.0
    }
}

pub struct Ledger {
    pub ox: f64,
    pub oy: f64,
    pub c: f64,
    pub nx: usize,
    pub ny: usize,
    pub t: f64,
    pub top: Vec<f32>,
}

/// What one move met.
#[derive(Default, Clone, Copy, Debug)]
pub struct Met {
    /// mm³ taken.
    pub vol: f64,
    /// The most taken at once (mm) at a cell more than the rim inside the tool.
    pub took: f64,
    /// How far inside the tool (mm from its rim) the cells lie that lost more than `over`.
    pub rad_over: f64,
    /// mm² of cells that lost more than `over`.
    pub area_over: f64,
    pub at: [f64; 2],
}

const RIM: f64 = 0.3;
const AIR: f32 = -1.0e6;

impl Ledger {
    pub fn new(d: &ProjectData, c: f64) -> Ledger {
        let s = &d.stock;
        let pad = d.tools.iter().map(|t| t.dia / 2.0).fold(1.0, f64::max).min(15.0) + 2.0 * c;
        let (ox, oy) = (-pad, -pad);
        let nx = ((s.w + 2.0 * pad) / c).ceil() as usize + 1;
        let ny = ((s.h + 2.0 * pad) / c).ceil() as usize + 1;
        let mut top = vec![AIR; nx * ny];
        for j in 0..ny {
            let y = oy + j as f64 * c;
            if y < 0.0 || y > s.h {
                continue;
            }
            for i in 0..nx {
                let x = ox + i as f64 * c;
                if x >= 0.0 && x <= s.w {
                    top[j * nx + i] = 0.0;
                }
            }
        }
        Ledger {
            ox,
            oy,
            c,
            nx,
            ny,
            t: s.t,
            top,
        }
    }
    pub fn bytes(&self) -> usize {
        self.top.len() * 4
    }
    #[inline]
    fn span(&self, a: f64, b: f64, o: f64, n: usize) -> (usize, usize) {
        let lo = ((a - o) / self.c).ceil().max(0.0) as usize;
        let hi = (((b - o) / self.c).floor() + 1.0).max(0.0) as usize;
        (lo.min(n), hi.min(n))
    }
    #[inline]
    pub fn at(&self, x: f64, y: f64) -> f32 {
        let i = ((x - self.ox) / self.c).round();
        let j = ((y - self.oy) / self.c).round();
        if i < 0.0 || j < 0.0 || i as usize >= self.nx || j as usize >= self.ny {
            return AIR;
        }
        self.top[j as usize * self.nx + i as usize]
    }

    /// Cuts `a`→`b`. With `over` (mm): measures first what is taken; cells losing more than `over` count as too deep.
    pub fn cut(&mut self, a: [f64; 3], b: [f64; 3], bit: &Bit, over: Option<f64>) -> Met {
        let mut m = Met::default();
        let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        let l2 = dx * dx + dy * dy;
        let len = l2.sqrt();
        let r = bit.r;
        let r2 = r * r;
        let (j0, j1) = self.span(a[1].min(b[1]) - r, a[1].max(b[1]) + r, self.oy, self.ny);
        let c2 = self.c * self.c;
        let bottom = -self.t;
        for j in j0..j1 {
            let y = self.oy + j as f64 * self.c;
            let (mut x0, mut x1) = (a[0].min(b[0]) - r, a[0].max(b[0]) + r);
            if dy.abs() > 1e-9 {
                let mid = a[0] + (y - a[1]) * dx / dy;
                let half = r * len / dy.abs() + 1e-9;
                x0 = x0.max(mid - half);
                x1 = x1.min(mid + half);
            }
            let (i0, i1) = self.span(x0, x1, self.ox, self.nx);
            for i in i0..i1 {
                let x = self.ox + i as f64 * self.c;
                let (ex, ey) = (x - a[0], y - a[1]);
                let (zc, dn) = if l2 < 1e-18 {
                    let d2 = ex * ex + ey * ey;
                    if d2 > r2 {
                        continue;
                    }
                    let d = d2.sqrt();
                    (a[2].min(b[2]) + bit.rise(d), d)
                } else {
                    let mid = (ex * dx + ey * dy) / l2;
                    let tn = mid.clamp(0.0, 1.0);
                    let d2 = (ex - tn * dx).powi(2) + (ey - tn * dy).powi(2);
                    if d2 > r2 {
                        continue;
                    }
                    let dn = d2.sqrt();
                    if dz.abs() < 1e-9 {
                        (a[2] + bit.rise(dn), dn)
                    } else {
                        let off2 = (ex * ex + ey * ey - mid * mid * l2).max(0.0);
                        let half = ((r2 - off2).max(0.0) / l2).sqrt();
                        let (lo, hi) = ((mid - half).max(0.0), (mid + half).min(1.0));
                        if bit.flat {
                            (a[2] + dz * if dz < 0.0 { hi } else { lo }, dn)
                        } else {
                            let z = |t: f64| {
                                let d = (ex - t * dx).hypot(ey - t * dy).min(r);
                                a[2] + t * dz + bit.rise(d)
                            };
                            let mut best = z(tn);
                            for k in 0..=6 {
                                best = best.min(z(lo + (hi - lo) * k as f64 / 6.0));
                            }
                            (best, dn)
                        }
                    }
                };
                let cell = &mut self.top[j * self.nx + i];
                let before = *cell as f64;
                if zc >= before {
                    continue;
                }
                if let Some(over) = over {
                    let took = before - zc.max(bottom);
                    if took > 0.0 && before > bottom {
                        m.vol += took * c2;
                        let din = r - dn;
                        if din > RIM && took > m.took {
                            m.took = took;
                            m.at = [x, y];
                        }
                        if took > over {
                            m.area_over += c2;
                            if din > m.rad_over {
                                m.rad_over = din;
                            }
                        }
                    }
                }
                *cell = zc as f32;
            }
        }
        m
    }

    /// Degrees of the leading half of a flat tool at `p` (heading `dir`, a unit vector) that stand in material.
    pub fn engagement(&self, p: [f64; 3], dir: [f64; 2], r: f64) -> f64 {
        let rr = (r - 0.5 * self.c).max(0.5 * r);
        const N: usize = 36;
        let mut n = 0;
        for k in 0..N {
            let a = -std::f64::consts::FRAC_PI_2 + (k as f64 + 0.5) / N as f64 * std::f64::consts::PI;
            let (s, c) = a.sin_cos();
            let (ux, uy) = (dir[0] * c - dir[1] * s, dir[0] * s + dir[1] * c);
            if self.at(p[0] + rr * ux, p[1] + rr * uy) as f64 > p[2] + 0.05 {
                n += 1;
            }
        }
        180.0 * n as f64 / N as f64
    }

    /// The highest material under the tool at `p` (its tip would have to be this high to take nothing), the planner's question.
    pub fn highest_under(&self, p: [f64; 2], bit: &Bit) -> f64 {
        let (j0, j1) = self.span(p[1] - bit.r, p[1] + bit.r, self.oy, self.ny);
        let (i0, i1) = self.span(p[0] - bit.r, p[0] + bit.r, self.ox, self.nx);
        let mut z = f64::NEG_INFINITY;
        for j in j0..j1 {
            let y = self.oy + j as f64 * self.c;
            for i in i0..i1 {
                let d = (self.ox + i as f64 * self.c - p[0]).hypot(y - p[1]);
                if d <= bit.r {
                    z = z.max(self.top[j * self.nx + i] as f64 - bit.rise(d));
                }
            }
        }
        z
    }
}

/// A move that took more than it may.
#[derive(Clone, Debug)]
pub struct Ev {
    pub mv: usize,
    pub pass: usize,
    pub took: f64,
    pub rad: f64,
    pub area: f64,
    pub len: f64,
    pub at: [f64; 2],
    pub z: f64,
    pub down: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Use {
    pub op: usize,
    pub role: usize,
    pub kind: String,
    pub tool: String,
    pub dia: f64,
    pub flat: bool,
    pub asked: f64,
    pub cut_len: f64,
    pub air_len: f64,
    pub cut_min: f64,
    pub air_min: f64,
    pub vol: f64,
    pub events: Vec<Ev>,
    /// mm of cutting by engagement angle: 0-30, 30-60, ... 150-180.
    pub eng: [f64; 6],
    pub eng_max: f64,
    /// The largest cross-section a move of some length took, as a multiple of a fresh groove at the pass depth.
    pub load_max: f64,
    pub slot_max: f64,
    pub load_at: [f64; 2],
    /// Per pass: lowest z, mm cut, mm³, most taken at once.
    pub passes: std::collections::BTreeMap<usize, (f64, f64, f64, f64)>,
}

pub struct Report {
    pub cells: usize,
    pub bytes: usize,
    pub ms: f64,
    pub uses: Vec<Use>,
    /// Rapids that took material: (move, mm³).
    pub rapid_hits: Vec<(usize, f64)>,
}

/// The pass depth asked of each tool of each operation (the hunt's reading of the settings; infinite: none applies).
pub fn asked(d: &ProjectData) -> Vec<[f64; 3]> {
    (0..d.ops.len())
        .map(|op| {
            let us = goal::uses(d, &d.ops[op].p);
            let mut v = [f64::INFINITY; 3];
            for role in ToolRole::ALL {
                if let Some(t) = tool_of(d, op, role) {
                    if let Some(u) = us.iter().find(|u| u.tool.id == t.id) {
                        v[role.index()] = u.step;
                    }
                }
            }
            v
        })
        .collect()
}

/// Replays `moves` on a ledger of `c` mm cells. `measure`: also judge every move; otherwise only stamp (the cost of keeping a ledger).
pub fn replay(d: &ProjectData, moves: &[Move], c: f64, measure: bool, eng: bool) -> Report {
    let t0 = Instant::now();
    let mut led = Ledger::new(d, c);
    let asked = asked(d);
    let bits: Vec<Option<Bit>> = (0..d.ops.len())
        .flat_map(|op| ToolRole::ALL.map(move |r| (op, r)))
        .map(|(op, role)| {
            if d.ops[op].p.kind == K::Draw {
                return None;
            }
            tool_of(d, op, role).map(|t| Bit::new(&ToolGeo::new(t), c))
        })
        .collect();
    let slot_areas: Vec<f64> = bits
        .iter()
        .enumerate()
        .map(|(s, b)| {
            let a = asked[s / 3][s % 3];
            b.as_ref().filter(|_| a.is_finite()).map_or(1.0, |b| b.slot_area(a))
        })
        .collect();
    let mut uses: Vec<Use> = (0..d.ops.len())
        .flat_map(|op| ToolRole::ALL.map(move |r| (op, r)))
        .map(|(op, role)| {
            let t = tool_of(d, op, role);
            Use {
                op,
                role: role.index(),
                kind: format!("{:?}", d.ops[op].p.kind),
                tool: t.map_or(String::new(), |t| format!("{} {}", t.shape, t.dia)),
                dia: t.map_or(0.0, |t| t.dia),
                flat: bits[op * 3 + role.index()].as_ref().is_some_and(|b| b.flat),
                asked: asked[op][role.index()],
                ..Use::default()
            }
        })
        .collect();
    let mut rapid_hits = vec![];
    // the last stretch of level cutting: (mm, mm³) of each move, for the load over a length of the tool's radius
    let mut win: std::collections::VecDeque<(f64, f64)> = Default::default();
    let (mut wlen, mut wvol, mut wslot) = (0.0f64, 0.0f64, usize::MAX);
    for (i, m) in moves.iter().enumerate() {
        let slot = m.slot();
        let Some(bit) = bits.get(slot).and_then(|b| b.as_ref()) else {
            continue;
        };
        if m.from[2].min(m.to[2]) > 0.0 {
            continue;
        }
        let u = &mut uses[slot];
        let lxy = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
        let dz = m.to[2] - m.from[2];
        let l3 = lxy.hypot(dz);
        if !measure {
            led.cut(m.from, m.to, bit, None);
            continue;
        }
        let pd = if u.asked.is_finite() { u.asked } else { 1e9 };
        // the leading half of the tool, before this move is cut
        if eng && m.cut && bit.flat && lxy > 1e-6 && dz.abs() < 0.2 * lxy {
            let dir = [(m.to[0] - m.from[0]) / lxy, (m.to[1] - m.from[1]) / lxy];
            let n = ((lxy / (bit.r / 2.0).max(c)).ceil() as usize).max(1);
            for k in 0..n {
                let f = (k as f64 + 0.5) / n as f64;
                let p = [
                    m.from[0] + f * (m.to[0] - m.from[0]),
                    m.from[1] + f * (m.to[1] - m.from[1]),
                    m.from[2] + f * dz,
                ];
                let e = led.engagement(p, dir, bit.r);
                if e > 0.0 {
                    u.eng[((e / 30.0) as usize).min(5)] += lxy / n as f64;
                    u.eng_max = u.eng_max.max(e);
                }
            }
        }
        let met = led.cut(m.from, m.to, bit, Some(pd + 0.05));
        if !m.cut {
            if met.vol > 0.5 {
                rapid_hits.push((i, met.vol));
            }
            win.clear();
            (wlen, wvol) = (0.0, 0.0);
            continue;
        }
        u.cut_len += l3;
        u.cut_min += m.dt;
        if met.vol <= 1e-6 {
            u.air_len += l3;
            u.air_min += m.dt;
        }
        u.vol += met.vol;
        let pp = u.passes.entry(m.pass).or_insert((0.0, 0.0, 0.0, 0.0));
        pp.0 = pp.0.min(m.from[2].min(m.to[2]));
        pp.1 += l3;
        pp.2 += met.vol;
        pp.3 = pp.3.max(met.took);
        if lxy > 1e-9 && dz.abs() < 0.2 * lxy && u.asked.is_finite() {
            if wslot != slot {
                win.clear();
                (wlen, wvol, wslot) = (0.0, 0.0, slot);
            }
            win.push_back((lxy, met.vol));
            wlen += lxy;
            wvol += met.vol;
            let w = bit.r.max(1.0);
            while let Some(&(l, v)) = win.front() {
                if wlen - l < w {
                    break;
                }
                win.pop_front();
                wlen -= l;
                wvol -= v;
            }
            if wlen >= w {
                let load = wvol / wlen / slot_areas[slot].max(1e-9);
                if load > u.load_max {
                    u.load_max = load;
                    u.load_at = [m.to[0], m.to[1]];
                }
                // the same section against a slot of the tool's full diameter at the pass depth: one reference for every tool shape
                u.slot_max = u.slot_max.max(wvol / wlen / (u.asked * u.dia).max(1e-9));
            }
        } else {
            win.clear();
            (wlen, wvol) = (0.0, 0.0);
        }
        if met.took > pd + 0.05 {
            u.events.push(Ev {
                mv: i,
                pass: m.pass,
                took: met.took,
                rad: met.rad_over,
                area: met.area_over,
                len: l3,
                at: met.at,
                z: m.from[2].min(m.to[2]),
                down: dz < -1e-6,
            });
        }
    }
    Report {
        cells: led.top.len(),
        bytes: led.bytes(),
        ms: t0.elapsed().as_secs_f64() * 1e3,
        uses,
        rapid_hits,
    }
}

impl Use {
    /// The worst event that is not a skim: more than `thin` mm in from the rim.
    pub fn worst(&self, thin: f64) -> Option<&Ev> {
        self.events
            .iter()
            .filter(|e| e.rad > thin)
            .max_by(|a, b| a.took.total_cmp(&b.took))
    }
    pub fn over_len(&self, thin: f64) -> f64 {
        self.events.iter().filter(|e| e.rad > thin).map(|e| e.len).sum()
    }
}

fn cell() -> f64 {
    std::env::var("CELL").ok().and_then(|v| v.parse().ok()).unwrap_or(0.25)
}

fn gen_ms(d: &ProjectData) -> (Option<patiocnc_core::toolpath::Output>, f64) {
    let t = Instant::now();
    let out = generate(d, Units::Metric).ok();
    (out, t.elapsed().as_secs_f64() * 1e3)
}

/// One line per project, then one per tool of an operation that cut.
pub fn describe(name: &str, d: &ProjectData, c: f64, verbose: bool) {
    let (out, gms) = gen_ms(d);
    let Some(out) = out else {
        println!("{name}: refused");
        return;
    };
    let t = Instant::now();
    let mut sim = patiocnc_core::sim::Sim::new(d, 250_000);
    sim.advance(&out.moves, out.moves.len());
    let sim_ms = t.elapsed().as_secs_f64() * 1e3;
    let sim_cell = sim.cell;
    let t = Instant::now();
    let found = patiocnc_core::checks::run(d, &out).len();
    let chk_ms = t.elapsed().as_secs_f64() * 1e3;
    println!("{name}: app today: sim 250k cells (cell {sim_cell:.2}) {sim_ms:.0} ms; checks::run {chk_ms:.0} ms, {found} findings");
    if let Some(n) = std::env::var("DUMP").ok().and_then(|v| v.parse::<usize>().ok()) {
        let mut led = Ledger::new(d, c);
        for m in &out.moves {
            let Some(t) = tool_of(d, m.op, m.role) else { continue };
            let bit = Bit::new(&ToolGeo::new(t), c);
            let met = led.cut(m.from, m.to, &bit, Some(0.0));
            if m.pass >= n {
                println!("      p{} {} ({:.2},{:.2},{:.2})->({:.2},{:.2},{:.2}) took {:.2} vol {:.1}", m.pass, if m.cut { "F" } else { "R" },
                    m.from[0], m.from[1], m.from[2], m.to[0], m.to[1], m.to[2], met.took, met.vol);
            }
        }
    }
    if let Ok(l) = std::env::var("LINE") {
        let v: Vec<f64> = l.split(',').filter_map(|x| x.parse().ok()).collect();
        let upto: usize = std::env::var("UPTO_OP").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
        let mut led = Ledger::new(d, c);
        for m in out.moves.iter().filter(|m| m.op < upto) {
            if let Some(t) = tool_of(d, m.op, m.role) {
                if d.ops[m.op].p.kind != K::Draw {
                    led.cut(m.from, m.to, &Bit::new(&ToolGeo::new(t), c), None);
                }
            }
        }
        let n = v.get(4).copied().unwrap_or(20.0) as usize;
        let hs: Vec<String> = (0..=n).map(|k| {
            let f = k as f64 / n as f64;
            format!("{:.2}", led.at(v[0] + f * (v[2] - v[0]), v[1] + f * (v[3] - v[1])))
        }).collect();
        println!("   line {l} (ops before {upto}): {}", hs.join(" "));
    }
    if std::env::var("WHERE").is_ok() {
        // mm of cutting at 150 degrees or more, per 10 mm of x
        let mut led = Ledger::new(d, c);
        let mut bins = std::collections::BTreeMap::<i64, f64>::new();
        for m in &out.moves {
            let Some(t) = tool_of(d, m.op, m.role) else { continue };
            let bit = Bit::new(&ToolGeo::new(t), c);
            let lxy = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            if m.cut && bit.flat && lxy > 1e-6 && m.from[2].min(m.to[2]) < 0.0 {
                let dir = [(m.to[0] - m.from[0]) / lxy, (m.to[1] - m.from[1]) / lxy];
                let mid = [(m.from[0] + m.to[0]) / 2.0, (m.from[1] + m.to[1]) / 2.0, (m.from[2] + m.to[2]) / 2.0];
                if led.engagement(mid, dir, bit.r) >= 150.0 {
                    *bins.entry((mid[0] / 10.0).floor() as i64 * 10).or_default() += lxy;
                }
            }
            led.cut(m.from, m.to, &bit, None);
        }
        println!("   full width by x: {:?}", bins.iter().map(|(k, v)| format!("{k}:{v:.0}")).collect::<Vec<_>>());
    }
    let stamp = replay(d, &out.moves, c, false, false);
    let judge = replay(d, &out.moves, c, true, false);
    let full = replay(d, &out.moves, c, true, true);
    println!(
        "{name}: stock {:.0}x{:.0}x{:.0} moves {} gen {:.0} ms | cell {c} cells {:.2}M {:.1} MB | stamp {:.0} ms judge {:.0} ms +engagement {:.0} ms | rapid hits {}",
        d.stock.w,
        d.stock.h,
        d.stock.t,
        out.moves.len(),
        gms,
        stamp.cells as f64 / 1e6,
        stamp.bytes as f64 / 1048576.0,
        stamp.ms,
        judge.ms,
        full.ms,
        full.rapid_hits.len()
    );
    for u in full.uses.iter().filter(|u| u.cut_len > 0.0) {
        let thin = (0.15 * u.dia).max(0.5);
        let w = u.worst(thin);
        let skim = u.worst(RIM);
        if !verbose && w.is_none() && skim.is_none() {
            continue;
        }
        let e = |e: Option<&Ev>| {
            e.map_or("-".to_string(), |e| {
                format!(
                    "{:.2}mm rad {:.2} pass {} z {:.2} at {:.1},{:.1}{}",
                    e.took,
                    e.rad,
                    e.pass,
                    e.z,
                    e.at[0],
                    e.at[1],
                    if e.down { " down" } else { "" }
                )
            })
        };
        println!(
            "   op{} {} r{} {} asked {:.2} | cut {:.0} mm air {:.0}% (time {:.0}%) | deep {} ({:.0} mm) | any {} | load x{:.1} slot x{:.2} at {:.1},{:.1} | eng max {:.0} hist {:?}",
            u.op + 1,
            u.kind,
            u.role,
            u.tool,
            u.asked,
            u.cut_len,
            100.0 * u.air_len / u.cut_len,
            100.0 * u.air_min / u.cut_min.max(1e-9),
            e(w),
            u.over_len(thin),
            e(skim),
            u.load_max,
            u.slot_max,
            u.load_at[0],
            u.load_at[1],
            u.eng_max,
            u.eng.map(|v| v.round())
        );
        if std::env::var("PASSES").is_ok() {
            for (k, p) in &u.passes {
                println!("      pass {k}: z {:.2} len {:.0} vol {:.0} took {:.2}", p.0, p.1, p.2, p.3);
            }
        }
    }
}

/// Every project the golden matrix cuts.
#[test]
#[ignore = "prototype"]
fn samples() {
    let only = std::env::var("ONLY").ok();
    for (name, d) in crate::golden::matrix::probe_projects() {
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) {
            continue;
        }
        describe(&name, &d, cell(), std::env::var("VERBOSE").is_ok());
    }
}

/// The hunt's jobs: which still take too much at once, by kind.
#[test]
#[ignore = "prototype"]
fn jobs() {
    let get = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (seed, count) = (get("SEED", 0), get("COUNT", 280));
    let c = cell();
    let mut by: std::collections::BTreeMap<String, (usize, usize, f64, u64)> = Default::default();
    let mut ops: std::collections::BTreeMap<String, usize> = Default::default();
    let mut loads: std::collections::BTreeMap<String, [usize; 6]> = Default::default();
    let mut slots: std::collections::BTreeMap<String, [usize; 6]> = Default::default();
    let (mut tgen, mut tled, mut n) = (0.0, 0.0, 0);
    for s in seed..seed + count {
        let j = super::jobs::job(s);
        let t = Instant::now();
        let Ok(out) = generate(&j.data, j.units) else {
            continue;
        };
        tgen += t.elapsed().as_secs_f64() * 1e3;
        let rep = replay(&j.data, &out.moves, c, true, false);
        tled += rep.ms;
        n += 1;
        if !rep.rapid_hits.is_empty() {
            println!("seed {s}: {} rapids take material, worst {:.1} mm³", rep.rapid_hits.len(),
                rep.rapid_hits.iter().map(|h| h.1).fold(0.0, f64::max));
        }
        for u in rep.uses.iter().filter(|u| u.cut_len > 0.0) {
            let key = format!("{} r{}", u.kind, u.role);
            *ops.entry(key.clone()).or_default() += 1;
            // the section rule: the worst section against a fresh groove at the pass depth, and the fix's own rim (0.4 r)
            let l = loads.entry(format!("{key} {}", u.tool.split(' ').next().unwrap_or(""))).or_insert([0usize; 6]);
            l[0] += 1;
            for (i, f) in [1.25, 1.5, 2.0, 3.0].iter().enumerate() {
                if u.load_max > *f {
                    l[i + 1] += 1;
                }
            }
            if u.worst(0.4 * u.dia / 2.0).is_some() {
                l[5] += 1;
            }
            let l2 = slots.entry(format!("{key} {}", u.tool.split(' ').next().unwrap_or(""))).or_insert([0usize; 6]);
            l2[0] += 1;
            for (i, f) in [1.1, 1.25, 1.5, 2.0, 3.0].iter().enumerate() {
                if u.slot_max > *f {
                    l2[i + 1] += 1;
                }
            }
            if std::env::var("LIST").is_ok() && u.slot_max > 1.1 {
                println!("slot seed {s} op{} {key} {}: x{:.2} (pass {:.2}) at {:.1},{:.1}", u.op + 1, u.tool, u.slot_max, u.asked, u.load_at[0], u.load_at[1]);
            }
            if std::env::var("LIST").is_ok() && u.load_max > 1.5 {
                println!("load seed {s} op{} {key} {}: x{:.1} at {:.1},{:.1}", u.op + 1, u.tool, u.load_max, u.load_at[0], u.load_at[1]);
            }
            let thin = (0.15 * u.dia).max(0.5);
            if let Some(e) = u.worst(thin) {
                let ratio = e.took / u.asked;
                let b = by.entry(key.clone()).or_insert((0, 0, 0.0, 0));
                b.0 += 1;
                if ratio > 1.5 {
                    b.1 += 1;
                }
                if ratio > b.2 {
                    (b.2, b.3) = (ratio, s);
                }
                if std::env::var("LIST").is_ok() && ratio > 1.25 {
                    println!(
                        "seed {s} op{} {key} {}: {:.2} of {:.2} (x{:.1}) rad {:.2} pass {} z {:.2} at {:.1},{:.1} over {:.0} mm{}",
                        u.op + 1, u.tool, e.took, u.asked, ratio, e.rad, e.pass, e.z, e.at[0], e.at[1], u.over_len(thin),
                        if e.down { " down" } else { "" }
                    );
                }
            }
        }
    }
    println!("{n} jobs, cell {c}: generation {tgen:.0} ms, ledger {tled:.0} ms");
    println!("kind role shape: uses | section over x1.25 | x1.5 | x2 | x3 | bite past 0.4 r");
    println!("kind role shape: uses | section over a slot at the pass depth x1.1 | x1.25 | x1.5 | x2 | x3");
    for (k, l) in &slots {
        println!("S {k}: {} | {} | {} | {} | {} | {}", l[0], l[1], l[2], l[3], l[4], l[5]);
    }
    for (k, l) in &loads {
        println!("L {k}: {} | {} | {} | {} | {} | {}", l[0], l[1], l[2], l[3], l[4], l[5]);
    }
    println!("kind role: uses | over the pass depth past a skim | over 1.5x | worst ratio (seed)");
    for (k, n) in &ops {
        let b = by.get(k).copied().unwrap_or_default();
        println!("{k}: {n} | {} | {} | x{:.1} ({})", b.0, b.1, b.2, b.3);
    }
}

/// One hunt job in words.
#[test]
#[ignore = "prototype"]
fn one() {
    let s: u64 = std::env::var("SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let j = super::jobs::job(s);
    for (k, o) in j.data.ops.iter().enumerate() {
        println!("op{} {:?} tool {} depth {} pd {:?} ramp {} tabs {} w_leave {:?} adaptive {} troch {} corners {:?} lead {:?} helix {}",
            k + 1, o.p.kind, o.p.tool, o.p.depth, o.p.pass_depth, o.p.ramp, o.p.tabs, o.p.w_leave, o.p.adaptive, o.p.troch, o.p.corners, o.p.lead, o.p.helix);
    }
    describe(&format!("seed {s}"), &j.data, cell(), true);
}

/// A project file.
#[test]
#[ignore = "prototype"]
fn file() {
    let p = std::env::var("FILE").expect("FILE=");
    let raw = std::fs::read_to_string(&p).unwrap();
    let d: ProjectData = match patiocnc_core::load_project(&raw) {
        Ok(f) => f.data,
        Err(_) => serde_json::from_str(&raw).unwrap(),
    };
    describe(&p, &d, cell(), true);
}

// ---------------------------------------------------------------------------------------------------------------
// Scale, caching and planner-query measurements
// ---------------------------------------------------------------------------------------------------------------

/// A sheet of cabinet panels: per panel an outside profile with tabs, two dados (pockets) and a row of shelf-pin holes.
pub fn panels(w: f64, h: f64, nx: usize, ny: usize) -> ProjectData {
    use patiocnc_core::model::Operation;
    use patiocnc_core::shapes;
    let mut d = super::jobs::plain(K::Outside, "f6", 18.0, vec![]);
    (d.stock.w, d.stock.h, d.stock.t) = (w, h, 18.0);
    if let Some(m) = &mut d.machine {
        (m.x, m.y) = (w + 100.0, h + 100.0);
    }
    d.ops[0].p.tabs = true;
    d.ops[0].p.ramp = true;
    let profile = d.ops[0].id;
    let mut add = |d: &mut ProjectData, kind: K, tool: &str, depth: f64| {
        let id = d.new_operation_id();
        let mut p = shapes::default_op_params(tool);
        (p.kind, p.depth) = (kind, depth);
        d.ops.insert(d.ops.len() - 1, Operation { id, name: String::new(), p });
        id
    };
    let dado = add(&mut d, K::Pocket, "f6", 8.0);
    let pins = add(&mut d, K::Drill, "f3", 10.0);
    let (pw, ph) = ((w - 40.0) / nx as f64, (h - 40.0) / ny as f64);
    for j in 0..ny {
        for i in 0..nx {
            let (x0, y0) = (20.0 + i as f64 * pw + 10.0, 20.0 + j as f64 * ph + 10.0);
            let (x1, y1) = (x0 + pw - 20.0, y0 + ph - 20.0);
            d.loops.push(shapes::new_rect([x0, y0], [x1, y1], 0.0, Some(profile)));
            for f in [0.3, 0.7] {
                let y = y0 + f * (y1 - y0);
                d.loops.push(shapes::new_rect([x0 + 15.0, y - 9.0], [x1 - 15.0, y + 9.0], 0.0, Some(dado)));
            }
            for k in 0..12 {
                let x = x0 + 40.0 + k as f64 * 32.0;
                if x < x1 - 30.0 {
                    d.loops.push(shapes::new_circle([x, y0 + 30.0], 2.5, Some(pins)));
                    d.loops.push(shapes::new_circle([x, y1 - 30.0], 2.5, Some(pins)));
                }
            }
        }
    }
    patiocnc_core::ids::normalize(&mut d);
    d
}

fn rss_mb() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse::<f64>().ok()))
        })
        .map_or(0.0, |k| k / 1024.0)
}

/// A full sheet at several cell sizes: time and memory of the ledger, against generation and the app's own simulation.
#[test]
#[ignore = "prototype"]
fn scale() {
    let d = panels(2440.0, 1220.0, 4, 3);
    let (out, gms) = gen_ms(&d);
    let out = out.expect("panels generate");
    let cut_len: f64 = out.moves.iter().filter(|m| m.cut).map(|m| {
        ((m.to[0] - m.from[0]).powi(2) + (m.to[1] - m.from[1]).powi(2) + (m.to[2] - m.from[2]).powi(2)).sqrt()
    }).sum();
    println!("panels 2440x1220x18: {} loops, {} moves, {:.0} m of cutting, generation {gms:.0} ms, rss {:.0} MB", d.loops.len(), out.moves.len(), cut_len / 1000.0, rss_mb());
    for cells in [250_000usize, 4_000_000] {
        let t = Instant::now();
        let mut sim = patiocnc_core::sim::Sim::new(&d, cells);
        sim.advance(&out.moves, out.moves.len());
        println!("  app Sim::new({cells}): cell {:.2} mm, {:.0} ms", sim.cell, t.elapsed().as_secs_f64() * 1e3);
    }
    let t = Instant::now();
    let n = patiocnc_core::checks::run(&d, &out).len();
    println!("  checks::run: {:.0} ms, {n} findings", t.elapsed().as_secs_f64() * 1e3);
    for c in [2.0, 1.0, 0.5, 0.25, 0.1] {
        let before = rss_mb();
        let stamp = replay(&d, &out.moves, c, false, false);
        let judge = replay(&d, &out.moves, c, true, true);
        // how much of the sheet a tiled ledger would have to hold: tiles of 64 x 64 cells that any cut touches
        let mut led = Ledger::new(&d, c);
        let alloc = rss_mb() - before;
        for m in &out.moves {
            if let Some(t) = tool_of(&d, m.op, m.role) {
                if m.from[2].min(m.to[2]) <= 0.0 {
                    led.cut(m.from, m.to, &Bit::new(&ToolGeo::new(t), c), None);
                }
            }
        }
        let (tx, ty) = (led.nx.div_ceil(64), led.ny.div_ceil(64));
        let mut touched = vec![false; tx * ty];
        for j in 0..led.ny {
            for i in 0..led.nx {
                let v = led.top[j * led.nx + i];
                if v < 0.0 && v > AIR {
                    touched[(j / 64) * tx + i / 64] = true;
                }
            }
        }
        let nt = touched.iter().filter(|t| **t).count();
        let worst = judge.uses.iter().filter_map(|u| u.worst(0.5).map(|e| e.took / u.asked)).fold(0.0, f64::max);
        println!(
            "  cell {c}: {:.1}M cells, {:.0} MB dense (rss +{alloc:.0}), tiled {:.0} MB ({nt} of {} tiles) | stamp {:.0} ms, judge+engagement {:.0} ms | worst x{worst:.2}",
            stamp.cells as f64 / 1e6,
            stamp.bytes as f64 / 1048576.0,
            nt as f64 * 64.0 * 64.0 * 4.0 / 1048576.0,
            tx * ty,
            stamp.ms,
            judge.ms
        );
    }
}

/// What a plan that depends on the stock would cost the cache: everything after an edited operation is planned again. Measured by
/// putting a drilled hole in front of a project: the prepared geometry of every operation is still cached, every plan starts from
/// another place and is made anew.
#[test]
#[ignore = "prototype"]
fn replan() {
    use patiocnc_core::model::Operation;
    use patiocnc_core::shapes;
    use patiocnc_core::toolpath::{generate_cached, Cache, Cancel};
    let only = std::env::var("ONLY").ok();
    let mut all = crate::golden::matrix::probe_projects();
    all.push(("panels-2440".into(), panels(2440.0, 1220.0, 4, 3)));
    for (name, d) in all {
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) {
            continue;
        }
        let cache = Cache::with_budget(512 << 20, 256 << 20);
        let never = Cancel::never();
        let time = |d: &ProjectData| {
            let t = Instant::now();
            let ok = generate_cached(d, Units::Metric, &cache, &never).is_ok();
            (t.elapsed().as_secs_f64() * 1e3, ok)
        };
        let (cold, ok) = time(&d);
        if !ok || cold < 20.0 {
            continue;
        }
        let (warm, _) = time(&d);
        let mut e = d.clone();
        let Some(tool) = e.tools.iter().find(|t| t.shape == "flat").map(|t| t.id.clone()) else { continue };
        let id = e.new_operation_id();
        let mut p = shapes::default_op_params(&tool);
        (p.kind, p.depth) = (K::Drill, 1.0);
        e.ops.insert(0, Operation { id, name: String::new(), p });
        e.loops.push(shapes::new_circle([e.stock.w - 6.0, e.stock.h - 6.0], 1.0, Some(id)));
        patiocnc_core::ids::normalize(&mut e);
        let s0 = cache.stats();
        let (re, ok2) = time(&e);
        let s1 = cache.stats();
        let (warm2, _) = time(&e);
        println!("{name}: cold {cold:.0} ms, warm {warm:.1} ms | a hole in front: {re:.1} ms (ok {ok2}), then warm {warm2:.1} ms | {s0:?} -> {s1:?}");
    }
}

/// What a planner's question costs: the highest stock under a tool at a point, on a ledger of the oval sign.
#[test]
#[ignore = "prototype"]
fn query() {
    let d = crate::golden::matrix::probe_projects().into_iter().find(|p| p.0 == "sample-oval").unwrap().1;
    let out = generate(&d, Units::Metric).unwrap();
    for c in [0.5, 0.25, 0.1] {
        let mut led = Ledger::new(&d, c);
        for m in &out.moves {
            if let Some(t) = tool_of(&d, m.op, m.role) {
                led.cut(m.from, m.to, &Bit::new(&ToolGeo::new(t), c), None);
            }
        }
        for dia in [3.0, 6.0, 12.7] {
            let bit = Bit { r: dia / 2.0, flat: true, step: 1.0, tab: vec![0.0; 4] };
            let n = 200_000;
            let t = Instant::now();
            let mut acc = 0.0;
            let mut r = super::jobs::Rng::new(7);
            for _ in 0..n {
                let p = [r.unit() * d.stock.w, r.unit() * d.stock.h];
                acc += led.highest_under(p, &bit);
            }
            let q = t.elapsed().as_secs_f64() * 1e9 / n as f64;
            let t = Instant::now();
            for _ in 0..n {
                let p = [r.unit() * d.stock.w, r.unit() * d.stock.h, -3.0];
                acc += led.engagement(p, [1.0, 0.0], bit.r);
            }
            let e = t.elapsed().as_secs_f64() * 1e9 / n as f64;
            println!("cell {c} tool {dia}: highest_under {q:.0} ns, engagement {e:.0} ns ({acc:.0})");
        }
        // hashing the ledger, whole, for a cache key
        let t = Instant::now();
        let h = patiocnc_core::sha256::hex(unsafe { std::slice::from_raw_parts(led.top.as_ptr() as *const u8, led.top.len() * 4) });
        println!("cell {c}: sha256 of {:.1} MB {:.1} ms ({})", led.bytes() as f64 / 1048576.0, t.elapsed().as_secs_f64() * 1e3, &h[..8]);
    }
}
