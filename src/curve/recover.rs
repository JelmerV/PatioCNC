//! The exact curve of a ring the polygon kernel made (curves everywhere plan, contract 4): the kernel decides what exists, the sources
//! decide where it is.
//!
//! The caller lays out every piece of exact curve the ring can run along, each with the part of the source it comes from
//! ([`Pieces`]): the offsets of a contour's segments and corners ([`super::beside::beside_of`]), or the contours themselves
//! ([`super::beside::along_of`]). [`Pieces::recover`] then
//! 1. says for every edge of the ring which pieces it lies on, and takes the way along them with the fewest changes;
//! 2. ends each piece where it meets the next: at the point they share, or at their exact crossing nearest the ring's own corner;
//! 3. checks the contour that gives against the ring, both ways, with its winding, its area and that it does not cross itself.
//!
//! What fails is a [`Why`], never a contour that is nearly right: the caller keeps the kernel's polyline then.
use super::beside::{foot, part_of};
use super::*;
use crate::clip::Path;

mod boxes;
mod check;
#[cfg(test)]
mod tests;
mod walk;

use boxes::{of_seg, Boxes};

/// What is shorter than this (mm) is no piece of an outline: a gap of it is closed.
pub const SPECK_MM: f64 = 0.001;

/// The part of a source that a piece comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// Beside (or on) the segment `seg` of the source `contour`, from the parameter `at[0]` to `at[1]`, in the direction of the result:
    /// the first is the larger one where that runs against the source. Outside 0 to 1 where a straight side runs on past its end.
    Side {
        contour: usize,
        seg: usize,
        at: [f64; 2],
    },
    /// About the node `node` of the source `contour`.
    Corner { contour: usize, node: usize },
}

/// One exact curve that a ring may run along, in its direction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Piece {
    pub from: Pt,
    pub seg: Seg,
    pub of: Source,
    /// Whether the next piece begins where this one ends.
    pub next: bool,
    /// How far (mm) it lies from the curve it stands for.
    pub off: f64,
}

/// Why a ring has no exact curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// The sources have too much, or something that could not be followed.
    Source,
    /// No piece runs along the ring at this point.
    Nothing(Pt),
    /// Two pieces that follow each other do not meet near this point.
    Joint(Pt),
    /// What was made is farther from the ring here than it may be.
    Far(Pt),
    /// What was made runs the other way round, has another area, or crosses itself.
    Shape,
    /// What was made is no valid contour.
    Invalid(CurveError),
}

/// The exact curve of a ring.
#[derive(Clone, Debug, PartialEq)]
pub struct Recovered {
    pub contour: Contour,
    /// For each segment of it the part of a source it comes from.
    pub of: Vec<Source>,
    /// How far (mm) it lies at most from the curve the sources define: 0 where every piece is exact.
    pub off: f64,
}

/// The pieces that a ring can run along, to recover one ring after another from.
pub struct Pieces {
    all: Vec<Piece>,
    /// The piece that begins where each ends.
    next: Vec<Option<usize>>,
    /// How long each is, about.
    length: Vec<f64>,
    boxes: Boxes,
    /// For an offset: the source and the distance. No point of the result is nearer to the source than that, but at a cut corner.
    beside: Option<(Contour, f64)>,
}

impl Pieces {
    /// Of the pieces along one closed source.
    pub(super) fn of(all: Vec<Piece>) -> Self {
        let n = all.len();
        let next = (0..n).map(|i| all[i].next.then_some((i + 1) % n)).collect();
        Self::with(all, next)
    }

    fn with(all: Vec<Piece>, next: Vec<Option<usize>>) -> Self {
        let length = all.iter().map(|p| length(p.from, &p.seg)).collect();
        let boxes = Boxes::of(all.iter().map(|p| of_seg(p.from, &p.seg)));
        Pieces {
            all,
            next,
            length,
            boxes,
            beside: None,
        }
    }

    /// These and the pieces of `other`.
    pub fn and(mut self, other: Pieces) -> Self {
        let by = self.all.len();
        self.all.extend(other.all);
        self.next
            .extend(other.next.iter().map(|n| n.map(|n| n + by)));
        let beside = self.beside;
        Pieces {
            beside,
            ..Self::with(self.all, self.next)
        }
    }

    /// These as the pieces beside `source` at the distance `by`.
    pub(super) fn at_distance(self, source: &Contour, by: f64) -> Self {
        let beside = Some((source.clone(), by.abs()));
        Pieces { beside, ..self }
    }

    /// The piece that lies over the point `p` of the result, where the ring was too coarse to show it, and by how much: the one beside the
    /// part of the source that is nearer to `p` than the distance.
    fn over(&self, p: Pt) -> Option<(usize, f64)> {
        let (source, by) = self.beside.as_ref()?;
        let near = source.nearest(p).filter(|n| n.dist < by - 1e-6)?;
        let node = match near.t {
            0.0 => Some(near.seg),
            1.0 => Some((near.seg + 1) % source.segs.len()),
            _ => None,
        };
        let of = |i: &usize| match (self.all[*i].of, node) {
            (Source::Corner { node, .. }, Some(n)) => {
                node == n && matches!(self.all[*i].seg, Seg::Arc { .. })
            }
            (Source::Side { seg, at, .. }, None) => {
                seg == near.seg && (near.t - at[0]) * (near.t - at[1]) <= 0.0
            }
            _ => false,
        };
        let all = (0..self.all.len()).filter(of).map(|i| (i, self.on(i, p).1));
        let (i, _) = all.min_by(|a, b| a.1.total_cmp(&b.1))?;
        Some((i, by - near.dist))
    }

    /// Where on piece `i` the point `p` belongs: the parameter of the nearest point and how far that is.
    fn on(&self, i: usize, p: Pt) -> (f64, f64) {
        let piece = &self.all[i];
        let (from, s) = (piece.from, &piece.seg);
        let t = match *s {
            Seg::Line { .. } | Seg::Arc { .. } => nodes::nearest_on(from, s, p).0,
            Seg::Cubic { .. } => foot(from, s, p),
        };
        (t, dist(seg_eval(from, s, t), p))
    }

    /// Whether piece `i` runs more along `d` than across it at the parameter `t`.
    fn ahead(&self, i: usize, t: f64, d: Pt) -> bool {
        let v = seg_deriv(self.all[i].from, &self.all[i].seg, t);
        v[0] * d[0] + v[1] * d[1] > 0.5 * len(v) * len(d)
    }

    /// The exact curve of `ring` (integer 1/1000 mm, closed). `tol` (mm) is how far the ring can lie from the pieces: what the sources
    /// and the kernel were approximated by together, with the rounding. The contour runs as the ring does and starts at the first of
    /// its nodes in the order of the sources, wherever the ring starts.
    pub fn recover(&self, ring: &Path, tol: f64) -> Result<Recovered, Why> {
        let ring: Vec<Pt> = ring.iter().map(|p| p.map(|v| v as f64 / 1000.0)).collect();
        if ring.len() < 3 {
            return Err(Why::Shape);
        }
        let (segs, slack) = walk::along(self, &ring, tol)?;
        let made = started(segs)?;
        check::same(&made.contour, &ring, tol, &slack)?;
        Ok(made)
    }
}

/// A segment of the result before it is put together: where it starts, and what [`Recovered`] says of it.
struct Run {
    from: Pt,
    seg: Seg,
    of: Source,
    off: f64,
}

/// The contour of these segments, started at the first in the order of the sources.
fn started(mut runs: Vec<Run>) -> Result<Recovered, Why> {
    let rank = |r: &Run| match r.of {
        Source::Side { contour, seg, at } => (contour, seg, 1, at[0].min(at[1])),
        Source::Corner { contour, node } => (contour, node, 0, 0.0),
    };
    // a corner that comes before the first side belongs to the end of the way round, so sides count first
    let first = (0..runs.len())
        .min_by(|&a, &b| {
            let (x, y) = (rank(&runs[a]), rank(&runs[b]));
            let key = |r: (usize, usize, i32, f64)| (r.2 == 0, r.0, r.1);
            key(x).cmp(&key(y)).then(x.3.total_cmp(&y.3))
        })
        .ok_or(Why::Shape)?;
    runs.rotate_left(first);
    let start = runs[0].from;
    let off = runs.iter().map(|r| r.off).fold(0.0, f64::max);
    let of = runs.iter().map(|r| r.of).collect();
    let mut segs: Vec<Seg> = runs.iter().map(|r| r.seg).collect();
    if let Some(last) = segs.last_mut() {
        last.set_to(start);
    }
    let contour = Contour::of(start, segs, true);
    contour.validate().map_err(Why::Invalid)?;
    Ok(Recovered { contour, of, off })
}

/// How long a segment is: exact for a line and an arc, within a few percent for a cubic.
fn length(from: Pt, s: &Seg) -> f64 {
    match *s {
        Seg::Line { to } => dist(from, to),
        Seg::Arc { to, bulge } => {
            let g = arc_geom(from, to, bulge);
            g.radius * g.sweep.abs()
        }
        Seg::Cubic { .. } => {
            let at = |k: usize| seg_eval(from, s, k as f64 / 8.0);
            (0..8).map(|k| dist(at(k), at(k + 1))).sum()
        }
    }
}
