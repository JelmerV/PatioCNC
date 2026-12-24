//! Packing by the true shape. Each part goes to the first free spot on the grid of cells (`grid`), and then slides down and to the
//! left until it touches what is there, so the grid costs no room between parts. Everything here is in mm from the lower left
//! corner of the sheet.
use super::grid::{Footprint, Grid};
use super::{bounds, turned, Part, Poly, Problem};
use crate::clip;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The sheet is divided into about this many cells, but no smaller ones than [`MIN_CELL`] mm.
const CELLS: f64 = 300_000.0;
const MIN_CELL: f64 = 0.25;
/// What the gap is made larger by, for the chords in its round corners and for whole micrometres, mm.
const ARC: f64 = 0.02;
/// An overlap up to this counts as touching, mm.
const TOUCH: f64 = 2e-3;
/// Lengths closer than this are the same, mm.
const SAME: f64 = 1e-6;

/// One part in one turn, with the lower left corner of its box at the origin.
pub(super) struct Turn {
    pub angle: f64,
    pub size: [f64; 2],
    pub area: f64,
    /// How high the middle of its area lies.
    centre: f64,
    footprint: Footprint,
    outline: Vec<Poly>,
    keep_out: KeepOut,
}

/// What other parts keep out of around a part, the gap included.
struct KeepOut {
    outline: Vec<Poly>,
    /// The room inside its holes, which is free again.
    room: Vec<Poly>,
    /// What stands in that room.
    islands: Vec<Poly>,
}

impl KeepOut {
    fn new(part: &Part, gap: f64) -> KeepOut {
        let by = if gap > 0.0 { gap + ARC } else { 0.0 };
        KeepOut {
            outline: widened(&part.outline, by),
            room: widened(&part.holes, -by),
            islands: widened(&part.islands, by),
        }
    }

    /// Takes its cells of `taken` when it is at `at`, and adds its outlines there to `walls`.
    fn put(&self, taken: &mut Grid, walls: &mut Vec<Wall>, at: [f64; 2], cell: f64) {
        if self.room.is_empty() {
            taken.fill(&moved(&self.outline, at, cell));
        } else {
            let mut g = Grid::new(taken.w, taken.h);
            g.fill(&moved(&self.outline, at, cell));
            g.free_inside(&moved(&self.room, at, cell));
            g.fill(&moved(&self.islands, at, cell));
            taken.join(&g);
        }
        for polys in [&self.outline, &self.room, &self.islands] {
            for p in moved(polys, at, 1.0) {
                if let Some(b) = bounds(std::slice::from_ref(&p)) {
                    walls.push((b, p));
                }
            }
        }
    }
}

/// One outline that parts do not cross, where it is, with its box.
type Wall = ([f64; 4], Poly);

/// Which turn of a part is best, of those that fit somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    /// The one whose top edge stays lowest.
    Top,
    /// The one whose middle of area lies lowest: a triangle turns over to fill the notch between two others.
    Centre,
}

/// How to place the parts: in what order, which turn each has to take (none = the best one), and what is best.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub order: Vec<usize>,
    pub turn: Vec<Option<usize>>,
    pub by: By,
    /// Quarter turns only, whatever else the parts may do.
    pub quarters: bool,
}

/// Where one part is: its turn and the lower left corner of its box; `None` while it is left out.
pub(super) type Spot = Option<(usize, [f64; 2])>;

/// Everything about a problem that does not depend on the order of the parts.
pub(super) struct Shop {
    pub sheet: [f64; 2],
    cell: f64,
    /// The cells and outlines of what is on the sheet already.
    taken: Grid,
    walls: Vec<Wall>,
    /// The turns of each different part, and which of those every part is.
    pub kinds: Vec<Vec<Turn>>,
    pub kind: Vec<usize>,
    /// Set when nobody wants the layout any more.
    stop: Arc<AtomicBool>,
}

fn moved(polys: &[Poly], by: [f64; 2], scale: f64) -> Vec<Poly> {
    polys
        .iter()
        .map(|p| {
            p.iter()
                .map(|q| [(q[0] + by[0]) / scale, (q[1] + by[1]) / scale])
                .collect()
        })
        .collect()
}

/// The outlines wider by `by` mm (round corners), or narrower.
fn widened(polys: &[Poly], by: f64) -> Vec<Poly> {
    if by == 0.0 || polys.is_empty() {
        return polys.to_vec();
    }
    let paths: Vec<clip::Path> = polys.iter().map(|p| ring(p, [0.0; 2])).collect();
    clip::offset(&paths, by * 1000.0, ARC * 1000.0)
        .iter()
        .map(|p| {
            p.iter()
                .map(|q| [q[0] as f64 / 1000.0, q[1] as f64 / 1000.0])
                .collect()
        })
        .collect()
}

/// An outline in whole micrometres from `corner`, counter-clockwise.
fn ring(p: &Poly, corner: [f64; 2]) -> clip::Path {
    let whole = |v: f64| (v * 1000.0).round() as i64;
    let mut v: clip::Path = p
        .iter()
        .map(|c| [whole(c[0] - corner[0]), whole(c[1] - corner[1])])
        .collect();
    if clip::area(&v) < 0.0 {
        v.reverse();
    }
    v
}

/// The outlines of a part from the corner of its box, each from its lowest left point: the same for two parts, or two turns of
/// one, that are the same shape.
type Key = [Vec<clip::Path>; 3];

fn key(p: &Part) -> Key {
    let b = bounds(&p.outline).unwrap_or([0.0; 4]);
    [&p.outline, &p.holes, &p.islands].map(|ps| {
        ps.iter()
            .map(|q| {
                let mut v = ring(q, [b[0], b[1]]);
                let first = (0..v.len()).min_by_key(|&i| (v[i][1], v[i][0]));
                v.rotate_left(first.unwrap_or(0));
                v
            })
            .collect()
    })
}

impl Shop {
    pub fn new(p: &Problem, stop: Arc<AtomicBool>) -> Shop {
        let sheet = [p.sheet[2] - p.sheet[0], p.sheet[3] - p.sheet[1]];
        let cell = (sheet[0] * sheet[1] / CELLS).sqrt().max(MIN_CELL);
        let count = |v: f64| (v / cell).ceil().max(1.0) as usize;
        let mut taken = Grid::new(count(sheet[0]), count(sheet[1]));
        let mut walls = vec![];
        for b in p.blocked {
            KeepOut::new(b, p.gap).put(&mut taken, &mut walls, [-p.sheet[0], -p.sheet[1]], cell);
        }
        let mut kinds: Vec<Vec<Turn>> = vec![];
        let mut known: HashMap<Key, usize> = HashMap::new();
        let kind = p
            .parts
            .iter()
            .map(|part| {
                *known.entry(key(part)).or_insert_with(|| {
                    kinds.push(turns(part, p, sheet, cell));
                    kinds.len() - 1
                })
            })
            .collect();
        Shop {
            sheet,
            cell,
            taken,
            walls,
            kinds,
            kind,
            stop,
        }
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn turns_of(&self, part: usize) -> &[Turn] {
        &self.kinds[self.kind[part]]
    }

    /// Places the parts `plan` names that `placed` does not have yet, one by one, until it is told to stop. `work` grows by about one for every nanosecond
    /// or two this takes.
    pub fn place(&self, plan: &Plan, placed: &mut [Spot], work: &mut u64) {
        let mut taken = self.taken.clone();
        // the outlines of the parts, beside those of the shop
        let mut walls = vec![];
        for (i, s) in placed.iter().enumerate() {
            if let Some((k, at)) = *s {
                let t = &self.turns_of(i)[k];
                t.keep_out.put(&mut taken, &mut walls, at, self.cell);
            }
        }
        // Where the last part of each kind went, in each turn; none = it has no room any more. Nothing before that has come free
        // since: room is only ever taken.
        let mut from: Vec<Vec<Option<[usize; 2]>>> = self
            .kinds
            .iter()
            .map(|t| vec![Some([0, 0]); t.len()])
            .collect();
        for &i in &plan.order {
            if placed[i].is_some() {
                continue;
            }
            if self.stopped() {
                return;
            }
            let turns = self.turns_of(i);
            let from = &mut from[self.kind[i]];
            let mut best: Option<([f64; 2], usize, [f64; 2])> = None;
            for (k, t) in turns.iter().enumerate() {
                if plan.turn[i].is_some_and(|only| only != k)
                    || (plan.quarters && t.angle % 90.0 != 0.0)
                {
                    continue;
                }
                let Some(start) = from[k] else { continue };
                let height = match plan.by {
                    By::Top => t.size[1],
                    By::Centre => t.centre,
                };
                // the last column and row, and the last row where it can still be the best one
                let last = |room: f64| (room.max(0.0) / self.cell + SAME).floor() as usize;
                let (max_x, top) = (
                    last(self.sheet[0] - t.size[0]),
                    last(self.sheet[1] - t.size[1]),
                );
                let max_y = match &best {
                    Some((b, _, _)) if b[0] < height - SAME => continue,
                    Some((b, _, _)) => top.min(last(b[0] - height)),
                    None => top,
                };
                match t.footprint.first_free(&taken, start, max_x, max_y, work) {
                    Some(c) => {
                        from[k] = Some(c);
                        let at = [c[0] as f64 * self.cell, c[1] as f64 * self.cell];
                        let score = [at[1] + height, at[0]];
                        if best.as_ref().is_none_or(|(b, _, _)| {
                            score[0] < b[0] - SAME
                                || (score[0] < b[0] + SAME && score[1] < b[1] - SAME)
                        }) {
                            best = Some((score, k, at));
                        }
                    }
                    None if max_y == top => from[k] = None,
                    None if max_y >= start[1] => from[k] = Some([0, max_y + 1]),
                    None => {}
                }
            }
            if let Some((_, k, at)) = best {
                let t = &turns[k];
                let at = self.settle(t, at, &walls, work);
                t.keep_out.put(&mut taken, &mut walls, at, self.cell);
                *work += 20 * (t.footprint.h as u64 + 100);
                placed[i] = Some((k, at));
            }
        }
    }

    /// `at` moved down and to the left as far as the part goes, by turns.
    fn settle(&self, t: &Turn, mut at: [f64; 2], walls: &[Wall], work: &mut u64) -> [f64; 2] {
        for _ in 0..4 {
            let was = at;
            for axis in [1, 0] {
                let mut free = at[axis];
                for w in self.walls.iter().chain(walls) {
                    free = slide(t, at, w, axis, free, work);
                }
                at[axis] -= free;
            }
            if was[0] - at[0] < TOUCH && was[1] - at[1] < TOUCH {
                break;
            }
        }
        at
    }
}

/// How far the part, at `at`, can go towards 0 along `axis` before it meets `wall`: at most `most`.
fn slide(t: &Turn, at: [f64; 2], wall: &Wall, axis: usize, most: f64, work: &mut u64) -> f64 {
    let across = 1 - axis;
    let (b, wall) = wall;
    let mut free = most;
    if b[across] >= at[across] + t.size[across]
        || b[across + 2] <= at[across]
        || b[axis] >= at[axis] + t.size[axis]
        || b[axis + 2] <= at[axis] - free
    {
        return free;
    }
    // an edge from left to right, as (across, along) pairs
    let edge = |p: &Poly, i: usize, by: [f64; 2]| {
        let c = |q: [f64; 2]| [q[across] + by[across], q[axis] + by[axis]];
        let (q, r) = (c(p[i]), c(p[(i + 1) % p.len()]));
        if q[0] < r[0] {
            [q, r]
        } else {
            [r, q]
        }
    };
    let height = |e: &[[f64; 2]; 2], x: f64| {
        e[0][1] + (e[1][1] - e[0][1]) * (x - e[0][0]) / (e[1][0] - e[0][0])
    };
    for p in &t.outline {
        for i in 0..p.len() {
            let e = edge(p, i, at);
            if e[1][0] <= b[across]
                || e[0][0] >= b[across + 2]
                || e[0][1].min(e[1][1]) - b[axis + 2] >= free
            {
                continue;
            }
            *work += wall.len() as u64;
            for j in 0..wall.len() {
                let w = edge(wall, j, [0.0; 2]);
                let (lo, hi) = (e[0][0].max(w[0][0]), e[1][0].min(w[1][0]));
                if hi - lo < SAME {
                    continue;
                }
                // the two do not cross, so the least room is at an end of the stretch they share
                let room = (height(&e, lo) - height(&w, lo)).min(height(&e, hi) - height(&w, hi));
                if room > -TOUCH {
                    free = free.min(room.max(0.0));
                }
            }
        }
    }
    free
}

/// The different turns of `part` that fit the sheet.
fn turns(part: &Part, p: &Problem, sheet: [f64; 2], cell: f64) -> Vec<Turn> {
    let mut seen: Vec<Key> = vec![];
    let mut out = vec![];
    for &angle in if p.angles.is_empty() {
        &[0.0]
    } else {
        p.angles
    } {
        let rot = part.map(|ps| turned(ps, angle));
        let Some(b) = bounds(&rot.outline) else {
            continue;
        };
        let size = [b[2] - b[0], b[3] - b[1]];
        let key = key(&rot);
        if size[0] > sheet[0] + SAME || size[1] > sheet[1] + SAME || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let at0 = rot.map(|ps| moved(ps, [-b[0], -b[1]], 1.0));
        let (area, centre) = area_and_centre(&at0.outline);
        out.push(Turn {
            angle,
            size,
            area,
            centre,
            footprint: Footprint::new(
                &moved(&at0.outline, [0.0; 2], cell),
                size[0] / cell,
                size[1] / cell,
            ),
            keep_out: KeepOut::new(&at0, p.gap),
            outline: at0.outline,
        });
    }
    out
}

/// The area of `polys`, and the height of the middle of it.
fn area_and_centre(polys: &[Poly]) -> (f64, f64) {
    let (mut area, mut sum) = (0.0, 0.0);
    for p in polys {
        let (mut a, mut m) = (0.0, 0.0);
        for i in 0..p.len() {
            let (q, r) = (p[i], p[(i + 1) % p.len()]);
            let c = q[0] * r[1] - r[0] * q[1];
            a += c / 2.0;
            m += (q[1] + r[1]) * c / 6.0;
        }
        area += a.abs();
        sum += m * a.signum();
    }
    (area, if area > 0.0 { sum / area } else { 0.0 })
}
