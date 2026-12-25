//! The search for a tight layout: every packer from several orders, filling the sheet from below and from the left, and from each
//! of those a walk of small changes to the order and the turns. The walks run side by side, each with its own fixed random numbers
//! and its own share of the work, so the result depends on the number of rounds and not on the computer.
use super::outline::{By, Plan, Shop, Spot};
use super::rects::{self, Rule};
use super::{bounds, Fitted, Fitting, Part, Poly, Problem};
use rayon::prelude::*;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// The work of the first round, in the units of [`Shop::place`] (a tenth of a second on four cores). Every round after it does
/// twice as much, up to [`ROUND`] (about half a second).
const FIRST: u64 = 30_000_000;
const ROUND: u64 = 480_000_000;
/// The search is done when it found nothing better in as much work as it took to get there, and at least in this much.
const QUIET: u64 = 2_000_000_000;
/// It is done after this much work in any case: a few minutes.
const MOST: u64 = 100_000_000_000;
/// From this round on the walks that are furthest behind stop, until this many are left on each side.
const CULL_FROM: u32 = 3;
const KEEP: usize = 4;
/// A walk goes on from a layout that is no worse than the one it was at this many steps ago, which leads it out of dead ends.
const LATE: usize = 30;

/// The least work of a layout for each of its parts: one in which nothing finds a place takes time too.
const LAYOUT_WORK: u64 = 20;
/// Filling the sheet from the left has to save this share of what filling it from below uses.
const WORTH_IT: f64 = 0.005;
/// A layout takes the place of the best one when it uses this much less of the sheet (a share of it).
const TIGHTER: f64 = 0.0005;
/// An outline that encloses less than this counts as its box, a hair wider, mm² and mm.
const FLAT: f64 = 1e-3;
const HAIR: f64 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Packer {
    Outline { by: By, quarters: bool },
    Boxes(Rule),
}

/// How good a layout is: how many parts it places and how large those are (the other way round for a search that
/// [fills](Search::filling) the sheet), the share of the sheet's height it uses, and how low
/// the parts lie in it.
#[derive(Clone, Copy, Debug)]
struct Score {
    placed: usize,
    area: f64,
    by_area: bool,
    used: f64,
    weight: f64,
}

impl Score {
    /// Whether what it places is better, or worse; `None`: as good.
    fn places_better(&self, o: &Score) -> Option<bool> {
        let number = (self.placed != o.placed).then_some(self.placed > o.placed);
        let area = ((self.area - o.area).abs() > o.area * 1e-9).then_some(self.area > o.area);
        if self.by_area {
            area.or(number)
        } else {
            number.or(area)
        }
    }

    fn better_than(&self, o: &Score) -> bool {
        if let Some(better) = self.places_better(o) {
            better
        } else if (self.used - o.used).abs() > 1e-6 {
            self.used < o.used
        } else {
            self.weight < o.weight * (1.0 - 1e-9)
        }
    }
}

impl Score {
    /// Better by more than which parts lie lower: more parts, larger ones, or less of the sheet by `margin`.
    fn clearly_better_than(&self, o: &Score, margin: f64) -> bool {
        self.places_better(o).unwrap_or(self.used < o.used - margin)
    }
}

#[derive(Clone)]
struct Layout {
    spots: Vec<Spot>,
    score: Score,
}

/// The search for the tightest layout of one problem. Each [`Search::round`] takes at most about half a second (with many hundreds
/// of parts as long as one layout takes); [`Search::best`] is there from the first one on.
pub struct Search {
    parts: usize,
    /// Filling the sheet from below, and from the left: the same problem with x and y exchanged. None when there is no sheet.
    sides: Option<[Side; 2]>,
    best: Option<(Score, Fitting)>,
    rounds: u32,
    work: u64,
    /// The work done when the best layout was found.
    found: u64,
}

impl Search {
    /// A search for the layout of `p`. Once `stop` is set a round ends early and the search is of no more use.
    pub fn new(p: &Problem, stop: Arc<AtomicBool>) -> Search {
        Search::with(p, stop, false)
    }

    /// The same for one of several sheets: it looks for the most area of parts on the sheet and not for the most parts, so that the large
    /// ones are not left for a sheet of their own.
    pub fn filling(p: &Problem, stop: Arc<AtomicBool>) -> Search {
        Search::with(p, stop, true)
    }

    fn with(p: &Problem, stop: Arc<AtomicBool>, by_area: bool) -> Search {
        let sheet = p.sheet[2] > p.sheet[0] && p.sheet[3] > p.sheet[1];
        Search {
            parts: p.parts.len(),
            sides: sheet.then(|| Search::sides(p, &stop, by_area)),
            best: None,
            rounds: 0,
            work: 0,
            found: 0,
        }
    }

    fn sides(p: &Problem, stop: &Arc<AtomicBool>, by_area: bool) -> [Side; 2] {
        let sound = |ps: &[Part]| ps.iter().map(sound).collect::<Vec<Part>>();
        let parts = sound(p.parts);
        let gap = p.gap.max(0.0);
        // only what is on the sheet is in the way
        let blocked: Vec<Part> = sound(p.blocked)
            .into_iter()
            .filter(|b| {
                bounds(&b.outline).is_some_and(|b| {
                    b[0] < p.sheet[2] + gap
                        && b[2] > p.sheet[0] - gap
                        && b[1] < p.sheet[3] + gap
                        && b[3] > p.sheet[1] - gap
                })
            })
            .collect();
        let below = Problem {
            parts: &parts,
            blocked: &blocked,
            gap,
            ..*p
        };
        // the parts are mirrored in the problem with x and y exchanged, and mirrored back after it
        let mirror = |ps: &[Part]| ps.iter().map(|q| q.map(exchanged)).collect::<Vec<Part>>();
        let (parts, blocked) = (mirror(&parts), mirror(&blocked));
        let angles: Vec<f64> = p.angles.iter().map(|&a| back(a)).collect();
        let left = Problem {
            parts: &parts,
            blocked: &blocked,
            angles: &angles,
            sheet: [p.sheet[1], p.sheet[0], p.sheet[3], p.sheet[2]],
            gap,
        };
        let (below, left) = rayon::join(
            || Side::new(&below, stop.clone(), by_area),
            || Side::new(&left, stop.clone(), by_area),
        );
        [below, left]
    }

    /// Looks on for a while; true when [`Search::best`] changed.
    pub fn round(&mut self) -> bool {
        let work = (FIRST << self.rounds.min(16)).min(ROUND);
        let first = self.rounds == 0;
        self.rounds += 1;
        self.work += work;
        let Some([below, left]) = &mut self.sides else {
            return first;
        };
        let cull = self.rounds > CULL_FROM;
        rayon::join(
            || below.round(work / 2, cull),
            || left.round(work / 2, cull),
        );
        let (a, b) = (below.best(), left.best());
        let (Some(a), Some(b)) = (a, b) else {
            return false;
        };
        let turn_over = b
            .score
            .clearly_better_than(&a.score, a.score.used * WORTH_IT);
        let (side, layout) = if turn_over { (left, b) } else { (below, a) };
        if self
            .best
            .as_ref()
            .is_some_and(|(s, _)| !layout.score.clearly_better_than(s, TIGHTER))
        {
            return false;
        }
        let mut fitting = side.fitting(layout.spots);
        if turn_over {
            for f in &mut fitting.placed {
                (f.x, f.y, f.angle) = (f.y, f.x, back(f.angle));
            }
        }
        self.best = Some((layout.score, fitting));
        self.found = self.work;
        true
    }

    /// The best layout so far; before the first round no part is placed.
    pub fn best(&self) -> Fitting {
        match &self.best {
            Some((_, f)) => f.clone(),
            None => Fitting {
                placed: vec![],
                left_out: (0..self.parts).collect(),
            },
        }
    }

    /// The share of the sheet's height, or of its width when it is filled from the left, that the best layout uses.
    pub fn used(&self) -> f64 {
        self.best.as_ref().map_or(0.0, |(s, _)| s.used)
    }

    /// Whether looking on has little point any more.
    pub fn done(&self) -> bool {
        let quiet = self.work - self.found >= QUIET.max(self.found);
        self.rounds > 0 && (quiet || self.work >= MOST || self.only_one())
    }

    /// Whether there is no other layout to look for.
    pub fn only_one(&self) -> bool {
        let sides = self.sides.as_ref();
        !sides.is_some_and(|[below, _]| below.bench.can_change())
    }
}

/// A turn in the problem with x and y exchanged, and the other way round.
fn back(angle: f64) -> f64 {
    (360.0 - angle).rem_euclid(360.0)
}

fn exchanged(polys: &[Poly]) -> Vec<Poly> {
    polys
        .iter()
        .map(|p| p.iter().map(|q| [q[1], q[0]]).collect())
        .collect()
}

/// `part` with a line or a point (an outline without an inside) a hair wide, so that others keep the gap from it too. A line keeps its
/// direction: a box around it would not turn with it.
fn sound(part: &Part) -> Part {
    let mut out = part.clone();
    for p in out.outline.iter_mut().chain(&mut out.islands) {
        if area(p) >= FLAT {
            continue;
        }
        let Some(&a) = p.first() else { continue };
        let from = |a: [f64; 2]| move |q: &[f64; 2]| (q[0] - a[0]).hypot(q[1] - a[1]);
        let far = |a: [f64; 2]| {
            p.iter()
                .copied()
                .max_by(|q, r| from(a)(q).total_cmp(&from(a)(r)))
                .unwrap_or(a)
        };
        let a = far(a);
        let b = far(a);
        let l = from(a)(&b);
        let (x, y) = if l > 0.0 {
            (HAIR * (b[0] - a[0]) / l, HAIR * (b[1] - a[1]) / l)
        } else {
            (HAIR, 0.0)
        };
        *p = vec![
            [a[0] - x + y, a[1] - y - x],
            [b[0] + x + y, b[1] + y - x],
            [b[0] + x - y, b[1] + y + x],
            [a[0] - x - y, a[1] - y + x],
        ];
    }
    out.outline.retain(|p| !p.is_empty());
    out
}

pub(super) fn area(p: &Poly) -> f64 {
    let n = p.len();
    let twice: f64 = (0..n)
        .map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1])
        .sum();
    twice.abs() / 2.0
}

/// The orders to start from: largest first, by what the size of a part is taken to be. Only the parts `fits`.
fn orders(parts: &[Part], fits: &[usize]) -> Vec<Vec<usize>> {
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
            let mut o = fits.to_vec();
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

/// The search for the best layout that fills the sheet from below.
struct Side {
    bench: Bench,
    corner: [f64; 2],
    orders: Vec<Vec<usize>>,
    /// The starts there was no time for yet, the most promising one last, each with the seed of its random numbers.
    starts: Vec<(u64, (Packer, usize))>,
    walks: Vec<Walk>,
}

impl Side {
    fn new(p: &Problem, stop: Arc<AtomicBool>, by_area: bool) -> Side {
        let corner = [p.sheet[0], p.sheet[1]];
        let shop = Shop::new(p, stop);
        let mut bench = Bench {
            shop,
            fits: vec![],
            gap: p.gap,
            by_area,
            blocked: (p.blocked.iter())
                .filter_map(|b| bounds(&b.outline))
                .map(|b| [0, 1, 2, 3].map(|k| b[k] - corner[k % 2]))
                .collect(),
        };
        bench.fits = bench.with_a_place();
        let orders = orders(p.parts, &bench.fits);
        let fine = p.angles.iter().any(|a| a % 90.0 != 0.0);
        let mut starts: Vec<_> = (0..).zip(starts(orders.len(), fine)).collect();
        starts.reverse();
        Side {
            bench,
            corner,
            orders,
            starts,
            walks: vec![],
        }
    }

    fn round(&mut self, budget: u64, cull: bool) {
        let bench = &self.bench;
        let begin = |(seed, (packer, o)): (u64, (Packer, usize))| {
            Walk::new(bench, packer, &self.orders[o], seed)
        };
        if self.walks.is_empty() {
            self.walks.extend(self.starts.pop().map(begin));
        }
        // the first walk says what one layout takes, and with that how many starts there is time for
        let one = self.walks.first().map_or(1, |w| w.one.max(1));
        let room = ((budget / one) as usize).saturating_sub(self.walks.len());
        let more = self
            .starts
            .split_off(self.starts.len().saturating_sub(room));
        let more: Vec<Walk> = more.into_par_iter().rev().map(begin).collect();
        self.walks.extend(more);
        let share = budget / self.walks.len().max(1) as u64;
        self.walks.par_iter_mut().for_each(|w| w.go(bench, share));
        if cull && self.walks.len() > KEEP {
            // the best first; those as good as each other stay in order
            self.walks.sort_by(|a, b| {
                let better =
                    |a: &Walk, b: &Walk| a.best.as_ref().is_some_and(|l| b.is_beaten_by(l));
                better(b, a).cmp(&better(a, b))
            });
            self.walks.truncate((self.walks.len() * 2 / 3).max(KEEP));
        }
    }

    fn best(&self) -> Option<Layout> {
        let best = self
            .walks
            .iter()
            .filter_map(|w| w.best.as_ref())
            .reduce(|a, b| if b.score.better_than(&a.score) { b } else { a });
        best.cloned()
    }

    fn fitting(&self, spots: Vec<Spot>) -> Fitting {
        let mut out = Fitting::default();
        for (item, s) in self.bench.in_turn(spots).into_iter().enumerate() {
            match s {
                Some((k, at)) => out.placed.push(Fitted {
                    item,
                    angle: self.bench.shop.turns_of(item)[k].angle,
                    x: at[0] + self.corner[0],
                    y: at[1] + self.corner[1],
                }),
                None => out.left_out.push(item),
            }
        }
        out
    }
}

/// Makes and scores layouts of one problem.
struct Bench {
    shop: Shop,
    /// The parts that have a place when they are the only one. The others, too large or with too much on the sheet already, take no part
    /// in the search: that would go on for ever over layouts with nothing in them.
    fits: Vec<usize>,
    gap: f64,
    by_area: bool,
    /// The boxes of what is on the sheet already.
    blocked: Vec<[f64; 4]>,
}

impl Bench {
    fn with_a_place(&self) -> Vec<usize> {
        let outline = Packer::Outline {
            by: By::Centre,
            quarters: false,
        };
        let places = |i: usize| {
            let alone = |packer| self.layout(packer, &self.plan(packer, &[i]), &mut 0);
            !self.shop.turns_of(i).is_empty()
                && [outline, Packer::Boxes(Rule::Low)]
                    .into_iter()
                    .any(|packer| alone(packer).score.placed > 0)
        };
        // one answer for all equal parts
        let mut known: Vec<Option<bool>> = vec![None; self.shop.kinds.len()];
        (0..self.shop.kind.len())
            .filter(|&i| *known[self.shop.kind[i]].get_or_insert_with(|| places(i)))
            .collect()
    }

    fn plan(&self, packer: Packer, order: &[usize]) -> Plan {
        let (by, quarters) = match packer {
            Packer::Outline { by, quarters } => (by, quarters),
            Packer::Boxes(_) => (By::Centre, false),
        };
        Plan {
            order: order.to_vec(),
            turn: vec![None; self.shop.kind.len()],
            by,
            quarters,
        }
    }

    fn layout(&self, packer: Packer, plan: &Plan, work: &mut u64) -> Layout {
        let mut spots = vec![None; self.shop.kind.len()];
        *work += LAYOUT_WORK * plan.order.len() as u64;
        match packer {
            _ if self.shop.stopped() => {}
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
            by_area: self.by_area,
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

    /// Whether another order or other turns can make another layout.
    fn can_change(&self) -> bool {
        self.fits.len() > 1 && (self.shop.kinds.len() > 1 || self.can_turn())
    }

    fn can_turn(&self) -> bool {
        self.shop.kinds.iter().any(|t| t.len() > 1)
    }
}

/// Small changes to the order and the turns, one after the other, from one start.
struct Walk {
    packer: Packer,
    plan: Plan,
    now: Layout,
    /// The best layout yet and its plan. With boxes, what they leave free is filled by outline in `best`.
    top: (Plan, Layout),
    best: Option<Layout>,
    /// The scores of the last [`LATE`] steps.
    past: Vec<Score>,
    step: usize,
    rng: Rng,
    /// The work of its first layout, and what of it was not taken off a budget yet.
    one: u64,
    owed: u64,
}

impl Walk {
    fn new(bench: &Bench, packer: Packer, order: &[usize], seed: u64) -> Walk {
        let plan = bench.plan(packer, order);
        let mut one = 0;
        let now = bench.layout(packer, &plan, &mut one);
        Walk {
            packer,
            top: (plan.clone(), now.clone()),
            best: None,
            past: vec![now.score; LATE],
            step: 0,
            rng: Rng::new(seed),
            plan,
            now,
            one,
            owed: one,
        }
    }

    /// Goes on from the best layout for `budget` work.
    fn go(&mut self, bench: &Bench, budget: u64) {
        (self.plan, self.now) = self.top.clone();
        let outlines = matches!(self.packer, Packer::Outline { .. });
        let turn = outlines && bench.can_turn();
        let reorder = bench.shop.kinds.len() > 1;
        let mut work = std::mem::take(&mut self.owed);
        let was = self.top.1.score;
        while work < budget && self.plan.order.len() > 1 && (reorder || turn) {
            if bench.shop.stopped() {
                return;
            }
            let next = self.changed(bench, reorder, turn);
            let tried = bench.layout(self.packer, &next, &mut work);
            if tried.score.better_than(&self.top.1.score) {
                self.top = (next.clone(), tried.clone());
            }
            let past = &mut self.past[self.step % LATE];
            if !self.now.score.better_than(&tried.score) || !past.better_than(&tried.score) {
                (self.plan, self.now) = (next, tried);
            }
            *past = self.now.score;
            self.step += 1;
        }
        let (plan, top) = &self.top;
        if self.best.is_some() && !top.score.better_than(&was) {
            return;
        }
        let mut found = top.clone();
        if !outlines && found.score.placed < plan.order.len() {
            // the boxes leave room beside their parts, and in the holes of them
            let plan = bench.plan(self.packer, &plan.order);
            bench.shop.place(&plan, &mut found.spots, &mut work);
            found = bench.scored(found.spots);
        }
        if self.is_beaten_by(&found) {
            self.best = Some(found);
        }
    }

    fn is_beaten_by(&self, layout: &Layout) -> bool {
        let best = self.best.as_ref();
        best.is_none_or(|b| layout.score.better_than(&b.score))
    }

    fn changed(&mut self, bench: &Bench, reorder: bool, turn: bool) -> Plan {
        let (mut next, rng) = (self.plan.clone(), &mut self.rng);
        let n = next.order.len();
        if turn {
            for _ in 0..rng.below(3) {
                let i = bench.fits[rng.below(n)];
                let turns = bench.shop.turns_of(i).len();
                next.turn[i] = (turns > 0 && rng.below(3) > 0).then(|| rng.below(turns));
            }
        }
        if reorder {
            for _ in 0..1 + rng.below(3) {
                let mut i = rng.below(n);
                // half of the time a part that is left out gets another chance
                if self.now.score.placed < n && rng.below(2) == 0 {
                    let out: Vec<usize> = (0..n)
                        .filter(|&k| self.now.spots[next.order[k]].is_none())
                        .collect();
                    i = out.get(rng.below(out.len().max(1))).copied().unwrap_or(i);
                }
                let part = next.order.remove(i);
                next.order.insert(rng.below(n), part);
            }
        }
        next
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
