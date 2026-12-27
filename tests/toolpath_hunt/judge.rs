//! Runs a program over a block of stock and says what went wrong, against the drawing and the settings only.
mod load;
use super::drawing;
use super::field::{Grid, Material, Probe};
use super::gcode::{self, How};
use super::goal::{self, Goal, Tabs, FREE};
use patiocnc_core::model::{Clamp, ProjectData};
use patiocnc_core::opkind::OpKind as K;
use std::collections::BTreeMap;

/// How many sample points a job gets at the most.
pub const POINTS: usize = 110_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum What {
    /// The tip went below the operation's depth.
    TooDeep,
    /// Material was taken that the drawing keeps.
    Gouge,
    /// A rapid move ran through material.
    RapidCut,
    /// The cutter ran into a clamp.
    Clamp,
    /// An air cut touched the stock.
    AirCut,
    /// The spindle stood still, or turned at another speed than asked.
    Spindle,
    /// The wrong tool, or none, for the operation.
    WrongTool,
    /// Down into material faster than the plunge rate.
    Plunge,
    /// Sideways faster than the feed.
    Feed,
    /// Section over one diameter or one millimetre, respectively.
    LoadLong,
    LoadShort,
    /// Depth into stock on a plunge or at a cone's tip.
    LoadDown,
    LoadTip,
    /// Sustained full engagement at a raised clearing depth.
    Engagement,
    /// A tab is missing or too thin.
    Tab,
    /// A finished part that nothing holds any more.
    Loose,
    /// Material still stands that had to go.
    Uncut,
    /// A controller refuses the line, or the person at the machine is led wrong.
    Fault,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub what: What,
    pub op: Option<usize>,
    /// First line of the text that does it (0: a result of the whole job).
    pub line: usize,
    /// How bad at its worst (mm, or mm/min, or a count), and where on the stock.
    pub amount: f64,
    pub at: [f64; 2],
    /// Sample points or moves.
    pub count: usize,
    pub text: String,
}

pub struct Verdict {
    pub events: Vec<Event>,
    pub material: Material,
    pub unjudged: std::collections::BTreeSet<(usize, String)>,
    /// Lowest the tip came below the stock's top while an operation ran.
    pub lowest: f64,
}

impl Verdict {
    pub fn worst(&self, w: What) -> Option<&Event> {
        self.events
            .iter()
            .filter(|e| e.what == w)
            .max_by(|a, b| a.amount.total_cmp(&b.amount))
    }
    pub fn has(&self, w: What) -> bool {
        self.events.iter().any(|e| e.what == w)
    }
}

/// The worst of each kind of event per operation. Faults of the text are told apart by their words, so that one does not hide another.
#[derive(Default)]
struct Log(BTreeMap<(What, Option<usize>, String), Event>);
impl Log {
    fn add(
        &mut self,
        what: What,
        op: Option<usize>,
        line: usize,
        amount: f64,
        at: [f64; 2],
        text: impl Fn() -> String,
    ) {
        let words = match what {
            What::Fault => super::slug(&text()),
            _ => String::new(),
        };
        match self.0.get_mut(&(what, op, words.clone())) {
            Some(e) => {
                e.count += 1;
                if amount > e.amount {
                    e.amount = amount;
                    e.at = at;
                    e.text = text();
                }
            }
            None => {
                self.0.insert(
                    (what, op, words),
                    Event {
                        what,
                        op,
                        line,
                        amount,
                        at,
                        count: 1,
                        text: text(),
                    },
                );
            }
        }
    }
}

/// Where the work zero is on the stock: X, Y, and the height of the stock's top above Z zero.
fn zero(d: &ProjectData) -> [f64; 3] {
    let s = &d.stock;
    let [x, y] = match s.zr.as_str() {
        "lr" => [s.w, 0.0],
        "ul" => [0.0, s.h],
        "ur" => [s.w, s.h],
        "c" => [s.w / 2.0, s.h / 2.0],
        _ => [0.0, 0.0],
    };
    [x, y, if s.zm == "top" { 0.0 } else { s.t - s.zh }]
}

/// Does the cutter, going from `a` to `b`, come into the box of a clamp?
fn hits(c: &Clamp, cut: &super::cutter::Cutter, a: [f64; 3], b: [f64; 3]) -> bool {
    if a[2].min(b[2]) >= c.height {
        return false;
    }
    let len = (b[0] - a[0]).hypot(b[1] - a[1]).max((b[2] - a[2]).abs());
    let n = (len / 0.2).ceil().max(1.0) as usize;
    (0..=n).any(|k| {
        let t = k as f64 / n as f64;
        let p = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
        let dx = (c.x - p[0]).max(p[0] - c.x - c.w).max(0.0);
        let dy = (c.y - p[1]).max(p[1] - c.y - c.h).max(0.0);
        let e = dx.hypot(dy);
        e < cut.r - 0.02 && p[2] + cut.rise(e) < c.height - 0.02
    })
}

/// The groups of samples (a step of two counts as together) that satisfy `f`, each as its members.
fn groups(g: &Grid, f: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let mut seen = vec![false; g.len()];
    let mut out: Vec<Vec<usize>> = (g.regular()..g.len())
        .filter(|k| f(*k))
        .map(|k| vec![k])
        .collect();
    for k in 0..g.regular() {
        if seen[k] || !f(k) {
            continue;
        }
        let (mut todo, mut all) = (vec![k], vec![]);
        seen[k] = true;
        while let Some(q) = todo.pop() {
            all.push(q);
            let (x, y) = ((q % g.nx) as i64, (q / g.nx) as i64);
            for j in -2..=2i64 {
                for i in -2..=2i64 {
                    let (u, v) = (x + i, y + j);
                    if u >= 0 && v >= 0 && u < g.nx as i64 && v < g.ny as i64 {
                        let w = v as usize * g.nx + u as usize;
                        if !seen[w] && f(w) {
                            seen[w] = true;
                            todo.push(w);
                        }
                    }
                }
            }
        }
        out.push(all);
    }
    out
}

/// The tabs an operation left, right after it: how many are missing and how thin the thinnest is.
fn tabs(g: &Grid, m: &Material, t: &Tabs, op: usize, log: &mut Log) {
    // a path that leaves the stock has nothing to hold there
    if (0..g.len()).any(|k| t.path[k] && !on_stock(g, m, k)) {
        return;
    }
    // the length of the cutter's path that still stands: two tabs that grew together in a narrow slot count as two, slivers beside a
    // tab's foot as nothing
    let up = groups(g, |k| {
        k < g.regular() && t.path[k] && m.top[k] as f64 >= t.top - 0.03
    });
    let long = |c: &Vec<usize>| c.len() as f64 * g.cell;
    let stands: f64 = up.iter().map(long).filter(|l| *l >= 0.3 * t.width).sum();
    // the tabs may take a part of the path, not most of it: then a pass is missing
    let path = (0..g.regular()).filter(|k| t.path[*k]).count() as f64;
    let share = up.iter().map(Vec::len).sum::<usize>() as f64 / path.max(1.0);
    let asked = 2.0 * t.count as f64 * t.width / (path * g.cell).max(1.0);
    if share > 0.9 && asked < 0.5 {
        log.add(What::Uncut, Some(op), 0, share, [0.0; 2], || {
            format!(
                "{:.0} % of the path stands as high as the tabs",
                share * 100.0
            )
        });
    }
    let good = (stands / (0.85 * t.width)) as usize;
    if good < t.count {
        let at = up.first().map_or([0.0; 2], |c| g.at(c[0]));
        log.add(What::Tab, Some(op), 0, (t.count - good) as f64, at, || {
            format!(
                "{stands:.1} mm of tabs stand, {} of {} mm asked for",
                t.count, t.width
            )
        });
    }
}

fn on_stock(g: &Grid, m: &Material, k: usize) -> bool {
    let p = g.at(k);
    p[0] > 0.0 && p[1] > 0.0 && p[0] < m.size[0] && p[1] < m.size[1]
}

/// Parts of an outside profile that no material connects to the edge of the stock at the end.
fn loose(d: &ProjectData, shapes: &[drawing::Shapes], goals: &[Goal], m: &Material, log: &mut Log) {
    let g = &m.grid;
    let cut: Vec<usize> = (0..goals.len())
        .filter(|k| goals[*k].kind == K::Outside && !goals[*k].air && goals[*k].deepest <= -m.thick)
        .collect();
    if cut.is_empty() {
        return;
    }
    // everything that hangs on the rim of the stock, through standing material
    let rim = |k: usize| {
        let p = g.at(k);
        p[0] < 1.5 * g.cell
            || p[1] < 1.5 * g.cell
            || p[0] > m.size[0] - 1.5 * g.cell
            || p[1] > m.size[1] - 1.5 * g.cell
    };
    let mut held = vec![false; g.len()];
    let mut todo: Vec<usize> = (0..g.regular())
        .filter(|k| m.stands(*k) && on_stock(g, m, *k) && rim(*k))
        .collect();
    for k in &todo {
        held[*k] = true;
    }
    while let Some(q) = todo.pop() {
        let x = q % g.nx;
        let mut go = |w: usize| {
            if m.stands(w) && !held[w] {
                held[w] = true;
                todo.push(w);
            }
        };
        if x > 0 {
            go(q - 1);
        }
        if x + 1 < g.nx {
            go(q + 1);
        }
        if q >= g.nx {
            go(q - g.nx);
        }
        if q + g.nx < g.regular() {
            go(q + g.nx);
        }
    }
    for k in cut {
        let inside = g.inside(&shapes[k].closed);
        for c in groups(g, |q| {
            q < g.regular() && inside[q] && m.stands(q) && on_stock(g, m, q)
        }) {
            let area = c.len() as f64 * g.cell * g.cell;
            if area > 4.0 && !c.iter().any(|q| held[*q]) {
                log.add(What::Loose, Some(k), 0, area, g.at(c[c.len() / 2]), || {
                    format!("{area:.0} mm² is held by nothing, tabs {}", d.ops[k].p.tabs)
                });
            }
        }
    }
}

/// Probes on both sides of every drawn line, a hair further off than a cut may stray.
fn probes(g: &mut Grid, d: &ProjectData, shapes: &[drawing::Shapes]) {
    let mut all: Vec<(Vec<[f64; 2]>, f64)> = vec![];
    for (o, s) in d.ops.iter().zip(shapes) {
        let r = d
            .tools
            .iter()
            .find(|t| t.id == o.p.tool)
            .map_or(0.0, |t| t.dia / 2.0);
        let close = |l: &Vec<[f64; 2]>| {
            let mut l = l.clone();
            l.extend(l.first().copied());
            l
        };
        match o.p.kind {
            // the wall of a cut on the line is a radius away
            K::Online => all.extend(
                s.closed
                    .iter()
                    .map(close)
                    .chain(s.open.iter().cloned())
                    .map(|l| (l, r)),
            ),
            _ => all.extend(s.closed.iter().map(close).map(|l| (l, 0.0))),
        }
    }
    let len = |l: &[[f64; 2]]| -> f64 {
        l.windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum()
    };
    let every = (all.iter().map(|(l, _)| len(l)).sum::<f64>() / 1500.0).max(0.7);
    for (l, off) in &all {
        let mut next = 0.3 * every;
        for w in l.windows(2) {
            let (x, y) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let n = x.hypot(y);
            while next < n {
                let t = next / n;
                let q = [w[0][0] + x * t, w[0][1] + y * t];
                for side in [1.0, -1.0] {
                    let away = [-y / n * side, x / n * side];
                    for e in [off - goal::SIDE - 0.02, off + goal::SIDE + 0.02] {
                        if e > 0.0 {
                            g.probe(Probe {
                                at: [q[0] + away[0] * e, q[1] + away[1] * e],
                                away,
                            });
                        }
                    }
                }
                next += every;
            }
            next -= n;
        }
    }
}

/// Judges a program for `d`. `d` holds only what this program cuts, on its own stock.
pub fn judge(d: &ProjectData, lines: &[String]) -> Verdict {
    judge_on(d, lines, POINTS)
}

pub fn judge_on(d: &ProjectData, lines: &[String], points: usize) -> Verdict {
    replay(d, lines, points, true)
}

/// The variant comparison reads only the resulting surface and lowest tip.
pub(super) fn surface(d: &ProjectData, lines: &[String], points: usize) -> Verdict {
    replay(d, lines, points, false)
}

fn replay(d: &ProjectData, lines: &[String], points: usize, measure_load: bool) -> Verdict {
    let text = gcode::read(lines);
    let s = &d.stock;
    let edge = d.tools.iter().map(|t| t.dia).fold(1.0, f64::max).min(14.0) + 2.0;
    let mut grid = Grid::new([-edge, -edge, s.w + edge, s.h + edge], points, 0.12);
    let shapes = drawing::shapes(d);
    probes(&mut grid, d, &shapes);
    let goals: Vec<Goal> = d
        .ops
        .iter()
        .zip(&shapes)
        .map(|(o, s)| goal::goal(d, &o.p, s, &grid))
        .collect();
    // what any operation may take is not a part of the finished work
    let mut any = vec![0.0f32; grid.len()];
    for g in &goals {
        for (a, b) in any.iter_mut().zip(&g.floor) {
            *a = a.min(*b);
        }
    }
    let mut m = Material::new(grid, s.w, s.h, s.t);
    let mut log = Log::default();
    for (line, f) in &text.faults {
        log.add(What::Fault, None, *line, 1.0, [0.0; 2], || f.clone());
    }
    let o = zero(d);
    let mut lowest = 0.0f64;
    let mut load = None;
    let mut ended: Option<usize> = None;
    for (i, st) in text.steps.iter().enumerate() {
        let put = |p: [f64; 3]| [p[0] + o[0], p[1] + o[1], p[2] - o[2]];
        let (a, b) = (put(st.a), put(st.b));
        let Some((k, goal)) = st.op.and_then(|k| goals.get(k).map(|g| (k, g))) else {
            if a[2].min(b[2]) < 0.0 {
                log.add(What::Fault, None, st.line, 1.0, [b[0], b[1]], || {
                    "below the stock's top outside any operation".into()
                });
            }
            continue;
        };
        if ended != Some(k) {
            if let Some(e) = ended {
                if let Some(t) = &goals[e].tabs {
                    tabs(&m.grid.clone(), &m, t, e, &mut log);
                }
            }
            ended = Some(k);
        }
        let name = st.tool.map(|t| text.tools[t].as_str());
        let Some(u) = goal
            .uses
            .iter()
            .find(|u| Some(u.tool.name.as_str()) == name)
        else {
            // up and away before the next operation begins says nothing yet
            if (a[0], a[1]) != (b[0], b[1]) || b[2] < 0.0 {
                log.add(What::WrongTool, Some(k), st.line, 1.0, [b[0], b[1]], || {
                    format!("{name:?} is not a tool of this operation")
                });
            }
            continue;
        };
        let op = Some(k);
        let here = [b[0], b[1]];
        for (ci, c) in d.clamps.iter().enumerate() {
            if hits(c, &u.cutter, a, b) {
                log.add(
                    What::Clamp,
                    op,
                    st.line,
                    c.height - a[2].min(b[2]),
                    here,
                    || format!("{:?} into clamp {}", st.how, ci + 1),
                );
            }
        }
        lowest = lowest.min(b[2]);
        if goal.air {
            if a[2].min(b[2]) < 0.0 {
                log.add(What::AirCut, op, st.line, -a[2].min(b[2]), here, || {
                    format!("an air cut at {:.3}", b[2])
                });
            }
            continue;
        }
        if b[2] < goal.deepest - 0.011 {
            log.add(
                What::TooDeep,
                op,
                st.line,
                goal.deepest - b[2],
                here,
                || format!("tip at {:.3}, asked {:.3}", b[2], goal.deepest),
            );
        }
        // A repeated coordinate has no physical effect, even on a rapid.
        if measure_load && a != b {
            if load.is_none() && a[2].min(b[2]) < 0. {
                load = Some(load::Replay::new(d, &goals, a));
            }
            if let Some(replay) = &mut load {
                replay.motion(d, st, u, a, b, &mut log);
            }
        }
        let mut touched = 0usize;
        m.cut(&u.cutter, a, b, |t| {
            let took = t.before - t.edge;
            if took > 0.02 && t.depth_in > 0.03 {
                touched += 1;
            }
            if st.how == How::Rapid && took > 0.03 && t.depth_in > 0.05 {
                log.add(What::RapidCut, op, st.line, took, t.at, || {
                    format!("a rapid takes {took:.3} mm")
                });
            }
            let floor = (goal.floor[t.k]).min(any[t.k]) as f64;
            if t.edge < floor - 1e-6 {
                log.add(What::Gouge, op, st.line, floor - t.edge, t.at, || {
                    format!("cut to {:.3}, the drawing keeps {:.3}", t.edge, floor)
                });
            }
        });
        if st.how == How::Rapid || touched == 0 {
            continue;
        }
        let pen = goal.kind == K::Draw;
        let down = st.feed * st.whole[1] / st.whole[0].max(1e-9);
        if down > u.plunge * 1.02 + 1.0 && !pen {
            log.add(What::Plunge, op, st.line, down / u.plunge, here, || {
                format!("{down:.0} mm/min down, {:.0} asked", u.plunge)
            });
        }
        if st.feed > u.feed.max(u.plunge) * 1.005 + 1.0 {
            log.add(What::Feed, op, st.line, st.feed / u.feed, here, || {
                format!("{:.0} mm/min, {:.0} asked", st.feed, u.feed)
            });
        }
        if !pen && (st.rpm - u.rpm).abs() > 1.0 {
            log.add(
                What::Spindle,
                op,
                st.line,
                (st.rpm - u.rpm).abs(),
                here,
                || format!("{} rpm, {} asked", st.rpm, u.rpm),
            );
        }
        let _ = i;
    }
    if let Some(t) = ended.and_then(|e| goals[e].tabs.as_ref().map(|t| (e, t))) {
        tabs(&m.grid.clone(), &m, t.1, t.0, &mut log);
    }
    loose(d, &shapes, &goals, &m, &mut log);
    for (k, goal) in goals.iter().enumerate() {
        if goal.air {
            continue;
        }
        let over = |q: usize| -> f64 {
            let mut need = goal.need[q];
            if need == FREE {
                return 0.0;
            }
            if let Some(t) = &goal.tabs {
                // over a tab the whole cutter runs higher, so its slopes do too
                need += (t.top - goal.deepest) as f32 + 0.03;
            }
            let v = (m.top[q] - need) as f64;
            // nothing to cut below the stock
            if m.stands(q) {
                v
            } else {
                0.0
            }
        };
        let proud: Vec<usize> = (m.grid.regular()..m.grid.len())
            .filter(|q| over(*q) > 0.0)
            .collect();
        for c in groups(&m.grid, |q| over(q) > 0.0) {
            let worst = c
                .iter()
                .copied()
                .max_by(|a, b| over(*a).total_cmp(&over(*b)))
                .unwrap_or(0);
            let (v, area) = (over(worst), c.len() as f64 * m.grid.cell * m.grid.cell);
            // crumbs in a corner; a probe counts when others along the same wall say so too
            let crumb = if worst < m.grid.regular() {
                area < 0.2
            } else {
                let at = m.grid.at(worst);
                let near = |q: &&usize| {
                    let p = m.grid.at(**q);
                    (p[0] - at[0]).hypot(p[1] - at[1]) < 3.0
                };
                proud.iter().filter(near).count() < 6
            };
            if crumb {
                continue;
            }
            log.add(What::Uncut, Some(k), 0, v, m.grid.at(worst), || {
                format!("{v:.3} mm too high, about {area:.2} mm²")
            });
        }
    }
    Verdict {
        events: log.0.into_values().collect(),
        material: m,
        unjudged: load.map(|l| l.unjudged).unwrap_or_default(),
        lowest,
    }
}

/// How far two finished pieces differ (mm) at the worst sample that has no like neighbour in the other: height and place.
pub fn differ(a: &Material, b: &Material) -> (f64, [f64; 2]) {
    let g = &a.grid;
    let mut worst = (0.0, [0.0; 2]);
    if a.top.len() != b.top.len() {
        return (f64::INFINITY, [0.0; 2]);
    }
    for k in 0..g.regular() {
        let v = a.top[k];
        if (v - b.top[k]).abs() < 0.02 {
            continue;
        }
        let (x, y) = (k % g.nx, k / g.nx);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for j in y.saturating_sub(1)..=(y + 1).min(g.ny - 1) {
            for i in x.saturating_sub(1)..=(x + 1).min(g.nx - 1) {
                let w = b.top[j * g.nx + i];
                lo = lo.min(w);
                hi = hi.max(w);
            }
        }
        let e = (lo - v).max(v - hi) as f64;
        if e > worst.0 {
            worst = (e, g.at(k));
        }
    }
    worst
}
