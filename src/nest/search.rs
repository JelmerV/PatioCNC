//! The search for a tight layout: every packer from several orders, filling the sheet from below and from the left, and from each
//! of those a walk of small changes to the order and the turns that keeps what is not worse. The walks run side by side, each with
//! its own fixed random numbers and its own share of the work, so the result does not depend on the computer.
use super::outline::{By, Plan, Shop, Spot};
use super::rects::{self, Rule};
use super::{bounds, Effort, Fitted, Fitting, Part, Poly, Problem};
use rayon::prelude::*;

/// The work of one search, in the units of [`Shop::place`]. Both ways of filling the sheet share it.
fn budget(effort: Effort) -> u64 {
    match effort {
        Effort::Quick => 30_000_000,
        Effort::Thorough => 1_000_000_000,
    }
}

/// Filling the sheet from the left has to save this share of what filling it from below uses.
const WORTH_IT: f64 = 0.005;
/// An outline that encloses less than this counts as its box, a hair wider, mm² and mm.
const FLAT: f64 = 1e-3;
const HAIR: f64 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Packer {
    Outline { by: By, quarters: bool },
    Boxes(Rule),
}

/// How good a layout is: how many parts it places and how large those are, the share of the sheet's height it uses, and how low
/// the parts lie in it.
#[derive(Clone, Copy, Debug)]
struct Score {
    placed: usize,
    area: f64,
    used: f64,
    weight: f64,
}

impl Score {
    fn better_than(&self, o: &Score) -> bool {
        if self.placed != o.placed {
            self.placed > o.placed
        } else if (self.area - o.area).abs() > o.area * 1e-9 {
            self.area > o.area
        } else if (self.used - o.used).abs() > 1e-6 {
            self.used < o.used
        } else {
            self.weight < o.weight * (1.0 - 1e-9)
        }
    }
}

struct Layout {
    spots: Vec<Spot>,
    score: Score,
}

pub(super) fn pack(p: &Problem, effort: Effort) -> Fitting {
    let nothing = || Fitting {
        placed: vec![],
        left_out: (0..p.parts.len()).collect(),
    };
    if p.sheet[2] <= p.sheet[0] || p.sheet[3] <= p.sheet[1] {
        return nothing();
    }
    let sound = |ps: &[Part]| ps.iter().map(sound).collect::<Vec<Part>>();
    let parts = sound(p.parts);
    let g = p.gap.max(0.0);
    // only what is on the sheet is in the way
    let blocked: Vec<Part> = sound(p.blocked)
        .into_iter()
        .filter(|b| {
            bounds(&b.outline).is_some_and(|b| {
                b[0] < p.sheet[2] + g
                    && b[2] > p.sheet[0] - g
                    && b[1] < p.sheet[3] + g
                    && b[3] > p.sheet[1] - g
            })
        })
        .collect();
    let p = Problem {
        parts: &parts,
        blocked: &blocked,
        gap: g,
        ..*p
    };
    // Filled from the left is the same problem with x and y exchanged: the parts are mirrored in it, and mirrored back after it.
    let mirror = |ps: &[Part]| ps.iter().map(|q| q.map(exchanged)).collect::<Vec<Part>>();
    let (parts, blocked) = (mirror(p.parts), mirror(p.blocked));
    let back = |angle: f64| (360.0 - angle).rem_euclid(360.0);
    let angles: Vec<f64> = p.angles.iter().map(|&a| back(a)).collect();
    let side = Problem {
        parts: &parts,
        blocked: &blocked,
        angles: &angles,
        sheet: [p.sheet[1], p.sheet[0], p.sheet[3], p.sheet[2]],
        gap: g,
    };
    let work = budget(effort) / 2;
    let (below, left) = rayon::join(|| fill(&p, work), || fill(&side, work));
    match (below, left) {
        (Some((a, below)), Some((b, left))) => {
            let turn_over =
                b.placed > a.placed || (b.placed == a.placed && b.used < a.used * (1.0 - WORTH_IT));
            if !turn_over {
                return below;
            }
            Fitting {
                placed: left
                    .placed
                    .into_iter()
                    .map(|f| Fitted {
                        item: f.item,
                        angle: back(f.angle),
                        x: f.y,
                        y: f.x,
                    })
                    .collect(),
                left_out: left.left_out,
            }
        }
        _ => nothing(),
    }
}

fn exchanged(polys: &[Poly]) -> Vec<Poly> {
    polys
        .iter()
        .map(|p| p.iter().map(|q| [q[1], q[0]]).collect())
        .collect()
}

/// `part` with a line or a point (an outline without an inside) as a box, so that others keep the gap from it too.
fn sound(part: &Part) -> Part {
    let mut out = part.clone();
    for p in out.outline.iter_mut().chain(&mut out.islands) {
        if area(p) >= FLAT {
            continue;
        }
        if let Some(b) = bounds(std::slice::from_ref(p)) {
            let b = [b[0] - HAIR, b[1] - HAIR, b[2] + HAIR, b[3] + HAIR];
            *p = Part::from_box(b).outline.remove(0);
        }
    }
    out.outline.retain(|p| !p.is_empty());
    out
}

fn area(p: &Poly) -> f64 {
    let n = p.len();
    let twice: f64 = (0..n)
        .map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1])
        .sum();
    twice.abs() / 2.0
}

/// The orders to start from: largest first, by what the size of a part is taken to be.
fn orders(parts: &[Part]) -> Vec<Vec<usize>> {
    let sizes: Vec<[f64; 4]> = parts
        .iter()
        .map(|q| {
            let b = bounds(&q.outline).unwrap_or([0.0; 4]);
            let (w, h) = (b[2] - b[0], b[3] - b[1]);
            [q.outline.iter().map(area).sum(), w.max(h), w.min(h), w * h]
        })
        .collect();
    (0..4)
        .map(|k| {
            let mut o: Vec<usize> = (0..parts.len()).collect();
            o.sort_by(|&a, &b| sizes[b][k].total_cmp(&sizes[a][k]).then(a.cmp(&b)));
            o
        })
        .collect()
}

/// The packers and orders to start from, the most promising first: with many parts there is only time for some.
fn starts(orders: usize, fine: bool) -> Vec<(Packer, usize)> {
    let outline = |by, quarters| Packer::Outline { by, quarters };
    let mut out = vec![
        (outline(By::Centre, false), 0),
        (outline(By::Top, false), 0),
    ];
    if fine {
        // finer turns do not always lead to a tighter layout
        out.push((outline(By::Centre, true), 0));
        out.push((outline(By::Top, true), 0));
    }
    out.extend(rects::RULES.map(|r| (Packer::Boxes(r), 0)));
    for o in 1..orders {
        out.push((outline(By::Centre, false), o));
        out.push((outline(By::Top, false), o));
        out.push((Packer::Boxes(Rule::Low), o));
    }
    out
}

/// The best layout that fills the sheet from below, within `budget`.
fn fill(p: &Problem, budget: u64) -> Option<(Score, Fitting)> {
    let bench = Bench {
        shop: Shop::new(p),
        gap: p.gap,
        blocked: p
            .blocked
            .iter()
            .filter_map(|b| bounds(&b.outline))
            .map(|b| {
                [
                    b[0] - p.sheet[0],
                    b[1] - p.sheet[1],
                    b[2] - p.sheet[0],
                    b[3] - p.sheet[1],
                ]
            })
            .collect(),
    };
    let orders = orders(p.parts);
    let fine = p.angles.iter().any(|a| a % 90.0 != 0.0);
    let starts = starts(orders.len(), fine);
    // the first start says what one layout takes, and with that how many starts there is time for
    let from = |&(packer, o): &(Packer, usize)| {
        let plan = bench.plan(packer, &orders[o]);
        let mut work = 0;
        let layout = bench.layout(packer, &plan, &mut work);
        (packer, plan, layout, work)
    };
    let first = from(&starts[0]);
    let n = ((budget / first.3.max(1)) as usize).clamp(1, starts.len());
    let share = budget / n as u64;
    let (first, tried) = rayon::join(
        || bench.walk(first, 0, share),
        || {
            starts[1..n]
                .par_iter()
                .enumerate()
                .map(|(i, start)| bench.walk(from(start), i as u64 + 1, share))
                .collect::<Vec<Layout>>()
        },
    );
    let best = tried.into_iter().fold(
        first,
        |a, b| {
            if b.score.better_than(&a.score) {
                b
            } else {
                a
            }
        },
    );
    let mut out = Fitting::default();
    for (item, s) in bench.in_turn(best.spots).into_iter().enumerate() {
        match s {
            Some((k, at)) => out.placed.push(Fitted {
                item,
                angle: bench.shop.turns_of(item)[k].angle,
                x: at[0] + p.sheet[0],
                y: at[1] + p.sheet[1],
            }),
            None => out.left_out.push(item),
        }
    }
    Some((best.score, out))
}

/// Makes and scores layouts of one problem.
struct Bench {
    shop: Shop,
    gap: f64,
    /// The boxes of what is on the sheet already.
    blocked: Vec<[f64; 4]>,
}

impl Bench {
    fn plan(&self, packer: Packer, order: &[usize]) -> Plan {
        let (by, quarters) = match packer {
            Packer::Outline { by, quarters } => (by, quarters),
            Packer::Boxes(_) => (By::Centre, false),
        };
        Plan {
            order: order.to_vec(),
            turn: vec![None; order.len()],
            by,
            quarters,
        }
    }

    fn layout(&self, packer: Packer, plan: &Plan, work: &mut u64) -> Layout {
        let mut spots = vec![None; plan.order.len()];
        match packer {
            Packer::Outline { .. } => self.shop.place(plan, &mut spots, work),
            Packer::Boxes(rule) => {
                let size = |i: usize| self.shop.turns_of(i).iter().map(|t| t.size).collect();
                let ways: Vec<Vec<[f64; 2]>> = (0..spots.len()).map(size).collect();
                rects::pack(
                    &plan.order,
                    &ways,
                    self.shop.sheet,
                    self.gap,
                    &self.blocked,
                    rule,
                    work,
                    &mut spots,
                );
            }
        }
        self.scored(spots)
    }

    /// The same layout with equal parts in the order they were given: the first ones placed, from the bottom row up.
    fn in_turn(&self, spots: Vec<Spot>) -> Vec<Spot> {
        let mut of_kind: Vec<Vec<(usize, [f64; 2])>> = vec![vec![]; self.shop.kinds.len()];
        for (i, s) in spots.iter().enumerate() {
            of_kind[self.shop.kind[i]].extend(*s);
        }
        for v in &mut of_kind {
            v.sort_by(|(_, a), (_, b)| b[1].total_cmp(&a[1]).then(b[0].total_cmp(&a[0])));
        }
        (0..spots.len())
            .map(|i| of_kind[self.shop.kind[i]].pop())
            .collect()
    }

    fn scored(&self, spots: Vec<Spot>) -> Layout {
        let mut score = Score {
            placed: 0,
            area: 0.0,
            used: 0.0,
            weight: 0.0,
        };
        for (i, s) in spots.iter().enumerate() {
            if let Some((k, at)) = s {
                let [w, h] = self.shop.turns_of(i)[*k].size;
                score.placed += 1;
                score.area += self.shop.turns_of(i)[*k].area;
                score.used = score.used.max((at[1] + h) / self.shop.sheet[1]);
                score.weight += (at[1] + h / 2.0) * w * h;
            }
        }
        Layout { spots, score }
    }

    /// From one start (a packer, a plan, its layout and the work that took), small changes to the plan for as long as `budget`
    /// lasts, keeping each that is not worse.
    fn walk(
        &self,
        (packer, mut plan, mut best, mut work): (Packer, Plan, Layout, u64),
        seed: u64,
        budget: u64,
    ) -> Layout {
        let n = plan.order.len();
        let outlines = matches!(packer, Packer::Outline { .. });
        let reorder = self.shop.kinds.len() > 1;
        let turn = outlines && self.shop.kinds.iter().any(|t| t.len() > 1);
        let mut rng = Rng::new(seed);
        // few parts have few layouts: there is no point in going over them for ever
        for _ in 0..n.saturating_mul(n).saturating_mul(8) {
            if work >= budget || n < 2 || !(reorder || turn) {
                break;
            }
            let mut next = plan.clone();
            if turn {
                for _ in 0..rng.below(3) {
                    let i = rng.below(n);
                    let turns = self.shop.turns_of(i).len();
                    next.turn[i] = (turns > 0 && rng.below(3) > 0).then(|| rng.below(turns));
                }
            }
            if reorder {
                for _ in 0..1 + rng.below(3) {
                    let mut i = rng.below(n);
                    // half of the time a part that is left out gets another chance
                    if best.score.placed < n && rng.below(2) == 0 {
                        let out: Vec<usize> = (0..n)
                            .filter(|&k| best.spots[next.order[k]].is_none())
                            .collect();
                        i = out.get(rng.below(out.len().max(1))).copied().unwrap_or(i);
                    }
                    let part = next.order.remove(i);
                    next.order.insert(rng.below(n), part);
                }
            }
            let tried = self.layout(packer, &next, &mut work);
            if !best.score.better_than(&tried.score) {
                (best, plan) = (tried, next);
            }
        }
        if !outlines && best.score.placed < n {
            // the boxes leave room beside their parts, and in the holes of them
            let mut spots = best.spots.clone();
            self.shop
                .place(&self.plan(packer, &plan.order), &mut spots, &mut work);
            best = self.scored(spots);
        }
        best
    }
}

/// Repeatable random numbers (SplitMix64).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    /// From 0 up to `n`, which is not 0.
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }
}
