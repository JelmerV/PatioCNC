//! Nesting: packing parts onto a sheet. Two ways:
//! - [`nest`]: the parts' boxes in rows ("shelves"), optionally with quarter turns. Simple and predictable: tallest first, in rows
//!   from the lower left, keeping the better of three ways of orienting them (as drawn, all lying flat, all standing up).
//! - [`pack`]: the tightest layout found by several packers, by the parts' outlines on a grid of cells (`outline`) and by their
//!   boxes at exact places (`rects`), each from several orders and filling the sheet from below or from the left. [`Search`] then
//!   goes on from each by changing the order and the turns, in rounds of a set amount of work, not of time: the same parts give the
//!   same layout after as many rounds on every computer. [`pack`] is its first round.
//!
//! [`spread`] divides parts over several sheets with either of them.
mod grid;
mod outline;
mod over;
mod rects;
mod search;
pub use over::{spread, Spread};
pub use search::Search;

/// Where one part goes: `x` and `y` are the lower left corner of its box on the sheet (after turning, if `turned`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub item: usize,
    pub x: f64,
    pub y: f64,
    pub turned: bool,
}

/// The result: where each part that fits goes, and the parts that do not fit (indices into the input).
#[derive(Debug, Clone, Default)]
pub struct Nesting {
    pub placed: Vec<Placed>,
    pub left_out: Vec<usize>,
}

fn shelves(
    dims: &[(f64, f64)],
    turned: &[bool],
    sheet: [f64; 4],
    gap: f64,
    blocked: &[[f64; 4]],
) -> Nesting {
    let size = |i: usize| {
        if turned[i] {
            (dims[i].1, dims[i].0)
        } else {
            dims[i]
        }
    };
    let mut order: Vec<usize> = (0..dims.len()).collect();
    // tallest first, then widest, then as given (so the result is the same every time)
    order.sort_by(|&a, &b| {
        size(b)
            .1
            .total_cmp(&size(a).1)
            .then(size(b).0.total_cmp(&size(a).0))
            .then(a.cmp(&b))
    });
    let (mut x, mut y, mut row_h) = (sheet[0], sheet[1], 0.0_f64);
    let mut out = Nesting::default();
    for i in order {
        let (w, h) = size(i);
        if w > sheet[2] - sheet[0] + 1e-9 || h > sheet[3] - sheet[1] + 1e-9 {
            out.left_out.push(i);
            continue;
        }
        // walk along the row, past anything in the way, and on to the next row when the row runs out
        loop {
            if x + w > sheet[2] + 1e-9 {
                if row_h > 0.0 {
                    y += row_h + gap;
                    row_h = 0.0;
                } else {
                    // nothing was placed in this row: the next row starts above whatever blocked it
                    let up = blocked
                        .iter()
                        .filter(|o| o[1] < y + h + gap && o[3] + gap > y)
                        .map(|o| o[3] + gap)
                        .fold(f64::INFINITY, f64::min);
                    y = if up.is_finite() { up } else { y + gap.max(1.0) };
                }
                x = sheet[0];
            }
            if y + h > sheet[3] + 1e-9 {
                break;
            }
            let hit = blocked.iter().find(|o| {
                x < o[2] + gap - 1e-9
                    && o[0] < x + w + gap - 1e-9
                    && y < o[3] + gap - 1e-9
                    && o[1] < y + h + gap - 1e-9
            });
            match hit {
                Some(o) => x = o[2] + gap,
                None => break,
            }
        }
        if y + h > sheet[3] + 1e-9 {
            out.left_out.push(i);
            continue;
        }
        out.placed.push(Placed {
            item: i,
            x,
            y,
            turned: turned[i],
        });
        x += w + gap;
        row_h = row_h.max(h);
    }
    out.left_out.sort_unstable();
    out
}

/// Packs boxes `(width, height)` onto `sheet` (`[x0, y0, x1, y1]`, mm) with `gap` mm between neighbouring boxes, keeping `gap` clear of
/// every rectangle in `blocked` (`[x0, y0, x1, y1]`, the clamps).
pub fn nest(
    items: &[(f64, f64)],
    sheet: [f64; 4],
    gap: f64,
    rotate: bool,
    blocked: &[[f64; 4]],
) -> Nesting {
    let n = items.len();
    let mut tries: Vec<Vec<bool>> = vec![vec![false; n]];
    if rotate {
        tries.push(items.iter().map(|&(w, h)| h > w).collect()); // lying flat: wider than tall
        tries.push(items.iter().map(|&(w, h)| w > h).collect()); // standing up: taller than wide
    }
    let gap = gap.max(0.0);
    let mut best: Option<(Nesting, f64)> = None;
    for t in &tries {
        let r = shelves(items, t, sheet, gap, blocked);
        // the most parts first, then the least sheet used up the side
        let top = r
            .placed
            .iter()
            .map(|p| {
                let (w, h) = if p.turned {
                    (items[p.item].1, items[p.item].0)
                } else {
                    items[p.item]
                };
                let _ = w;
                p.y + h
            })
            .fold(sheet[1], f64::max);
        let better = match &best {
            None => true,
            Some((b, bt)) => {
                r.placed.len() > b.placed.len()
                    || (r.placed.len() == b.placed.len() && top < *bt - 1e-9)
            }
        };
        if better {
            best = Some((r, top));
        }
    }
    best.map(|b| b.0).unwrap_or_default()
}

// ---- The tightest layout ----

/// One closed outline, in mm.
pub type Poly = Vec<[f64; 2]>;

/// One part: its outer outlines, the holes cut right through it (other parts may go into those) and anything standing inside a hole.
#[derive(Debug, Clone, Default)]
pub struct Part {
    pub outline: Vec<Poly>,
    pub holes: Vec<Poly>,
    pub islands: Vec<Poly>,
}

impl Part {
    /// A part without usable holes.
    pub fn solid(outline: Vec<Poly>) -> Part {
        Part {
            outline,
            holes: vec![],
            islands: vec![],
        }
    }

    /// The box `[x0, y0, x1, y1]`.
    pub fn from_box(b: [f64; 4]) -> Part {
        Part::solid(vec![vec![
            [b[0], b[1]],
            [b[2], b[1]],
            [b[2], b[3]],
            [b[0], b[3]],
        ]])
    }

    /// The box around its outlines.
    pub fn bbox(&self) -> Option<[f64; 4]> {
        bounds(&self.outline)
    }

    /// The area of its material: what its outlines enclose, less the holes, mm².
    pub fn area(&self) -> f64 {
        let sum = |ps: &[Poly]| ps.iter().map(search::area).sum::<f64>();
        (sum(&self.outline) - sum(&self.holes)).max(0.0)
    }

    fn map(&self, f: impl Fn(&[Poly]) -> Vec<Poly>) -> Part {
        Part {
            outline: f(&self.outline),
            holes: f(&self.holes),
            islands: f(&self.islands),
        }
    }
}

/// Where a part goes: turn it `angle` degrees (counter-clockwise, about the origin), then put the lower left corner of its box at `x`, `y`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fitted {
    pub item: usize,
    pub angle: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Fitting {
    pub placed: Vec<Fitted>,
    pub left_out: Vec<usize>,
}

/// What [`pack`] and [`Search`] have to do, mm.
#[derive(Debug, Clone, Copy)]
pub struct Problem<'a> {
    pub parts: &'a [Part],
    /// `[x0, y0, x1, y1]`.
    pub sheet: [f64; 4],
    /// Room kept between two parts, and between a part and what is in `blocked`.
    pub gap: f64,
    /// The turns every part may take, degrees; none = as drawn.
    pub angles: &'a [f64],
    /// What is on the sheet already: the clamps and the shapes that stay.
    pub blocked: &'a [Part],
}

/// Packs the parts onto the sheet: as many as it can, then using the smallest share of the sheet's height or of its width. A
/// [`Search`] goes on from there.
pub fn pack(p: &Problem) -> Fitting {
    let mut search = Search::new(p, Default::default());
    search.round();
    search.best()
}

/// `polys` turned `deg` degrees about the origin; quarter turns are exact.
fn turned(polys: &[Poly], deg: f64) -> Vec<Poly> {
    let (sn, cs) = match deg.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        d => d.to_radians().sin_cos(),
    };
    polys
        .iter()
        .map(|p| {
            p.iter()
                .map(|q| [q[0] * cs - q[1] * sn, q[0] * sn + q[1] * cs])
                .collect()
        })
        .collect()
}

fn bounds(polys: &[Poly]) -> Option<[f64; 4]> {
    polys
        .iter()
        .flatten()
        .map(|q| [q[0], q[1], q[0], q[1]])
        .reduce(|a, q| {
            [
                a[0].min(q[0]),
                a[1].min(q[1]),
                a[2].max(q[2]),
                a[3].max(q[3]),
            ]
        })
}

#[cfg(test)]
mod tests;
