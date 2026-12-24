//! Steps down before a line of the relief's finishing or detail tool, where more stock stands in its way than it may take at once.
//!
//! The roughing leaves such stock where its cutter does not go: beside its outermost lines, in channels narrower than the cutter, and
//! everywhere when it is switched off. The stock is followed on a grid of its own: the roughing first, then every line as
//! it is cut. Next to a line already cut the stock is a thin sliver at the side of the tool, which finishing is for; what counts is what
//! stands in front of the middle of the tool.
use super::super::{passes_refused, MAX_PASSES};
use super::follow;
use crate::model::{Tool, Units};
use crate::opkind::Setting;
use crate::relief::Field;
use crate::role::ToolRole;
use crate::toolpath::oppath::{Cancel, GenError, MoveKind, PathBuilder};

/// A line of the finishing or detail tool, or the part of one that a run follows, in the direction it is cut.
pub(super) struct Line {
    /// Cuts before it, where more stock stands in its way than the tool may take at once.
    pub(super) steps: Vec<Vec<[f64; 3]>>,
    pub(super) pts: Vec<[f64; 3]>,
}

impl Line {
    pub(super) fn bytes(&self) -> usize {
        let pts = self.pts.len() + self.steps.iter().map(Vec::len).sum::<usize>();
        56 + 24 * self.steps.len() + pts * std::mem::size_of::<[f64; 3]>()
    }
}

/// The part of the tool's radius that counts as its middle.
const MIDDLE: f64 = 0.6;

/// The cells are at most this part of the smallest tool's radius, as far as `MAX_CELLS` allows.
const CELL: f64 = 1.0 / 8.0;
const MAX_CELLS: f64 = 1.2e7;

/// The height of the stock (mm, 0 = its top) over a [`Field`] and some way round it, while the relief is cut.
pub(super) struct Stock {
    ox: f64,
    oy: f64,
    g: f64,
    nx: usize,
    ny: usize,
    top: Vec<f32>,
    /// Where the roughing has not been.
    fresh: Vec<bool>,
}

/// The most stock (mm) that may stand in front of the middle of the tool: where the roughing has been, and where it has not.
#[derive(Clone, Copy)]
pub(super) struct Most {
    pub(super) roughed: f64,
    pub(super) fresh: f64,
}

/// A tool on the stock: its radius, and how high its edge is above its tip at a distance from its axis.
pub(super) struct Bit<'a> {
    pub(super) r: f64,
    pub(super) rise: &'a dyn Fn(f64) -> f64,
}

impl Stock {
    /// `reach`: how far (mm) a tool may cut past the edge of the field; `r`: the radius of the smallest tool that follows it.
    pub(super) fn new(f: &Field, reach: f64, r: f64) -> Self {
        let [w, h] = [f.nx, f.ny].map(|n| n as f64 * f.g + 2.0 * reach);
        let g = f.g.min((r * CELL).max((w * h / MAX_CELLS).sqrt()));
        let [nx, ny] = [w, h].map(|side| (side / g).ceil() as usize + 1);
        Stock {
            ox: f.ox - reach,
            oy: f.oy - reach,
            g,
            nx,
            ny,
            top: vec![0.0; nx * ny],
            fresh: vec![true; nx * ny],
        }
    }

    /// The cells (first, last) along one axis within `r` of the span `a`..`b`.
    fn cells(&self, a: f64, b: f64, r: f64, o: f64, n: usize) -> std::ops::Range<usize> {
        let lo = ((a.min(b) - r - o) / self.g).ceil().max(0.0) as usize;
        let hi = ((a.max(b) + r - o) / self.g).floor() + 1.0;
        lo..(hi.max(0.0) as usize).min(n)
    }

    /// Cuts from `a` to `b` in a straight line; `rough`: with the roughing cutter.
    pub(super) fn cut(&mut self, a: [f64; 3], b: [f64; 3], bit: &Bit, rough: bool) {
        // the middle of the tool downhill of a cell, in parts of how far it can be: on a slope the edge is lowest from there
        const DOWN: [f64; 7] = [0.0, 0.3, 0.55, 0.75, 0.88, 0.96, 1.0];
        let (a, b) = if a[2] < b[2] { (b, a) } else { (a, b) };
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        let (ux, uy) = if l > 1e-9 {
            (dx / l, dy / l)
        } else {
            (1.0, 0.0)
        };
        let fall = if l > 1e-9 { (a[2] - b[2]) / l } else { 0.0 };
        // a move straight down leaves the hole of its lower end
        let top = if l > 1e-9 { a[2] } else { b[2] };
        let down = if fall > 1e-6 { &DOWN[..] } else { &DOWN[..1] };
        let is = self.cells(a[0], b[0], bit.r, self.ox, self.nx);
        for j in self.cells(a[1], b[1], bit.r, self.oy, self.ny) {
            let y = self.oy + j as f64 * self.g - a[1];
            for i in is.clone() {
                let x = self.ox + i as f64 * self.g - a[0];
                let (along, off) = (x * ux + y * uy, y * ux - x * uy);
                let half2 = bit.r * bit.r - off * off;
                if half2 < 0.0 {
                    continue;
                }
                let half = half2.sqrt();
                if along + half < 0.0 || along - half > l {
                    continue;
                }
                let k = j * self.nx + i;
                self.fresh[k] &= !rough;
                // nothing to take where the stock is below the lowest the tool gets here already: that saves most of the work, as the
                // lines lie close together
                let deep = top - (along + half).clamp(0.0, l) * fall;
                let was = f64::from(self.top[k]);
                if was <= deep || was <= deep + (bit.rise)(off.abs().min(bit.r)) {
                    continue;
                }
                let mut low = f64::INFINITY;
                for part in down {
                    let s = (along + part * half).clamp(0.0, l);
                    let d = off.hypot(s - along).min(bit.r);
                    low = low.min(top - s * fall + (bit.rise)(d));
                }
                self.top[k] = self.top[k].min(low as f32);
            }
        }
    }

    /// The highest the tip can be at `p` with no more than `most` of stock in front of the middle of the tool, or `p`'s own height
    /// when that is not more anyway.
    fn first_level(&self, p: [f64; 3], most: Most, bit: &Bit) -> f64 {
        let r = bit.r * MIDDLE;
        let mut z = p[2];
        let is = self.cells(p[0], p[0], r, self.ox, self.nx);
        for j in self.cells(p[1], p[1], r, self.oy, self.ny) {
            let y = self.oy + j as f64 * self.g;
            for i in is.clone() {
                let d = (self.ox + i as f64 * self.g - p[0]).hypot(y - p[1]);
                if d <= r {
                    let k = j * self.nx + i;
                    let most = if self.fresh[k] {
                        most.fresh
                    } else {
                        most.roughed
                    };
                    z = z.max(f64::from(self.top[k]) - most - (bit.rise)(d));
                }
            }
        }
        z
    }

    /// How low every point of a line can go when no more than `most` is taken at the points that need it (`needs`: more is in their way):
    /// each point is raised to the highest of those within the radius of the tool along the line, so that the way down to a lower part is
    /// where nothing is in the way any more.
    fn held(&self, pts: &[[f64; 3]], needs: &[bool], most: Most, bit: &Bit) -> Vec<f64> {
        let own: Vec<f64> = pts
            .iter()
            .zip(needs)
            .map(|(p, n)| {
                if *n {
                    self.first_level(*p, most, bit)
                } else {
                    p[2]
                }
            })
            .collect();
        (0..pts.len())
            .map(|i| {
                let near = |k: &usize| {
                    (pts[*k][0] - pts[i][0]).hypot(pts[*k][1] - pts[i][1]) <= bit.r + 1e-9
                };
                let back = (0..i).rev().take_while(near);
                let on = (i..pts.len()).take_while(near);
                back.chain(on)
                    .filter(|k| needs[*k])
                    .map(|k| own[k])
                    .fold(pts[i][2], f64::max)
            })
            .collect()
    }

    /// The cuts to make before `line`, each no deeper than `pass`, so that the line itself meets no more than `most`; the stock is cut
    /// by them and by the line.
    pub(super) fn steps(
        &mut self,
        line: &[[f64; 3]],
        bit: &Bit,
        pass: f64,
        roughed: f64,
        cancel: &Cancel,
    ) -> Result<Vec<Vec<[f64; 3]>>, GenError> {
        // each run with where it starts and ends along the line (mm)
        let mut out: Vec<(Vec<[f64; 3]>, [f64; 2])> = Vec::new();
        let pts = self.sampled(line, bit.r / 4.0);
        let mut along = vec![0.0; pts.len()];
        for i in 1..pts.len() {
            let (p, q) = (pts[i - 1], pts[i]);
            along[i] = along[i - 1] + (q[0] - p[0]).hypot(q[1] - p[1]);
        }
        // a tool without a pass depth of its own: its radius
        let pass = if pass > 0.0 { pass } else { bit.r };
        let most = Most {
            roughed: roughed.max(pass),
            fresh: pass + 0.05,
        };
        let each = Most {
            roughed: pass,
            fresh: pass,
        };
        // the cuts stay this far above what they could take, so that leaving out points never brings them under the line
        let ease = (pass * 0.2).min(0.04);
        let mut needs = vec![true; pts.len()];
        // every round takes at least the pass depth off what is in the way
        for _ in 0..MAX_PASSES {
            cancel.check()?;
            // cutting only takes stock away: a point that has nothing in its way keeps nothing in it
            for (need, p) in needs.iter_mut().zip(&pts) {
                *need = *need && self.first_level(*p, most, bit) > p[2] + 1e-3;
            }
            if !needs.contains(&true) {
                break;
            }
            let short: Vec<bool> = self
                .held(&pts, &needs, most, bit)
                .iter()
                .zip(&pts)
                .map(|(z, p)| *z > p[2] + 1e-3)
                .collect();
            let down = self.held(&pts, &needs, each, bit);
            // the runs to cut once more
            let mut k = 0;
            let round = out.len();
            while k < pts.len() {
                if !short[k] {
                    k += 1;
                    continue;
                }
                let start = k;
                while k < pts.len() && short[k] {
                    k += 1;
                }
                let run: Vec<[f64; 3]> = (start..k)
                    .map(|i| [pts[i][0], pts[i][1], down[i] + ease])
                    .collect();
                out.push((lean(run, ease), [start, k - 1].map(|i| along[i])));
            }
            for (run, _) in &out[round..] {
                for s in run.windows(2) {
                    self.cut(s[0], s[1], bit, false);
                }
                if let [p] = run[..] {
                    self.cut(p, p, bit, false);
                }
            }
        }
        for s in line.windows(2) {
            self.cut(s[0], s[1], bit, false);
        }
        // two cuts further apart than the tool is wide have nothing to do with each other
        Ok(one_place_at_a_time(out, 2.0 * bit.r + self.g))
    }

    /// The line with points at most `apart` (or a cell) from each other.
    fn sampled(&self, line: &[[f64; 3]], apart: f64) -> Vec<[f64; 3]> {
        let mut out: Vec<[f64; 3]> = line.first().copied().into_iter().collect();
        for s in line.windows(2) {
            let (a, b) = (s[0], s[1]);
            let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / apart.max(self.g))
                .ceil()
                .max(1.0) as usize;
            out.extend((1..=n).map(|k| {
                let t = k as f64 / n as f64;
                [0, 1, 2].map(|c| a[c] + t * (b[c] - a[c]))
            }));
        }
        out
    }
}

/// The cuts in an order that finishes one place before the next: each is followed by the next one in the same place, but never cut
/// before one above it.
fn one_place_at_a_time(cuts: Vec<(Vec<[f64; 3]>, [f64; 2])>, apart: f64) -> Vec<Vec<[f64; 3]>> {
    let meet = |a: [f64; 2], b: [f64; 2]| a[0] <= b[1] + apart && b[0] <= a[1] + apart;
    let mut left: Vec<Option<Vec<[f64; 3]>>> = Vec::with_capacity(cuts.len());
    let mut at = Vec::with_capacity(cuts.len());
    for (run, span) in cuts {
        left.push(Some(run));
        at.push(span);
    }
    let mut out = Vec::with_capacity(left.len());
    let mut first = 0;
    while first < left.len() {
        let mut next = Some(first);
        while let Some(k) = next {
            out.extend(left[k].take());
            while first < left.len() && left[first].is_none() {
                first += 1;
            }
            // the first cut below this one that has nothing left above it
            next = (k + 1..left.len())
                .filter(|n| left[*n].is_some())
                .find(|n| meet(at[k], at[*n]))
                .filter(|n| (first..*n).all(|m| left[m].is_none() || !meet(at[m], at[*n])));
        }
    }
    out
}

/// Refuses a pass depth so small that the steps down to `depth` would be millions of moves.
pub(super) fn steps_allowed(
    k: usize,
    units: Units,
    tool: &Tool,
    role: ToolRole,
    depth: f64,
) -> Result<(), GenError> {
    let n = (depth / tool.pd).ceil();
    if tool.pd > 0.0 && n > MAX_PASSES as f64 {
        let n = passes_refused(k, units, Setting::Tool, tool.pd, depth, n as usize);
        return Err(n.tool(role, Some(&tool.id)).into());
    }
    Ok(())
}

/// The cuts before a line (`Line::steps`): there and back along it, each one down from where the last one ended, or from a little way
/// back along it where that is quicker than a lift.
pub(super) fn step_down(b: &mut PathBuilder, line: &Line, z0: f64, up: f64, tool: &Tool) {
    let apart = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[1] - b[1]);
    // the last cut, from its end back to its start
    let mut last: Vec<[f64; 3]> = Vec::new();
    for step in &line.steps {
        let mut way = step.clone();
        if let ([a, .., z], Some(&at)) = (&way[..], last.first()) {
            if apart(at, *z) < apart(at, *a) {
                way.reverse();
            }
        }
        let Some(&start) = way.first() else { continue };
        let back = way_back(&last, start).filter(|_| {
            let lift = up - z0 - start[2];
            apart(last[0], start) * tool.plunge < lift * tool.feed
        });
        if let Some(back) = back {
            for p in back {
                follow(b, z0, p, tool, MoveKind::Relief);
            }
            follow(b, z0, start, tool, MoveKind::Plunge);
        } else {
            b.rapid(None, None, Some(up), MoveKind::Retract);
            b.rapid(Some(start[0]), Some(start[1]), None, MoveKind::Approach);
            b.feed(
                None,
                None,
                Some(z0 + start[2]),
                tool.plunge,
                MoveKind::Plunge,
            );
        }
        for p in &way[1..] {
            follow(b, z0, *p, tool, MoveKind::Relief);
        }
        way.reverse();
        last = way;
    }
}

/// The points along the cut `last` (from its end back to its start, straight when seen from above) to the one over `to`, when it lies
/// on it and is no higher than that.
fn way_back(last: &[[f64; 3]], to: [f64; 3]) -> Option<Vec<[f64; 3]>> {
    let mut out = Vec::new();
    if let [only] = last {
        return ((only[0] - to[0]).hypot(only[1] - to[1]) < 1e-6 && to[2] <= only[2])
            .then_some(out);
    }
    for s in last.windows(2) {
        let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let l2 = dx * dx + dy * dy;
        if l2 <= 0.0 {
            continue;
        }
        let (ex, ey) = (to[0] - s[0][0], to[1] - s[0][1]);
        let t = (ex * dx + ey * dy) / l2;
        if (ex - t * dx).hypot(ey - t * dy) > 1e-6 || t < -1e-9 {
            return None;
        }
        if t <= 1.0 + 1e-9 {
            let z = s[0][2] + t * (s[1][2] - s[0][2]);
            out.push([to[0], to[1], z]);
            return (to[2] <= z).then_some(out);
        }
        out.push(s[1]);
    }
    None
}

/// The points of a run along one line without those that lie straight between their neighbours (within `tol` mm of height).
fn lean(run: Vec<[f64; 3]>, tol: f64) -> Vec<[f64; 3]> {
    if run.len() < 3 {
        return run;
    }
    let o = run[0];
    let prof: Vec<(f64, f32)> = run
        .iter()
        .map(|p| ((p[0] - o[0]).hypot(p[1] - o[1]), p[2] as f32))
        .collect();
    crate::relief::simplify(&prof, tol as f32)
        .into_iter()
        .map(|k| run[k])
        .collect()
}
