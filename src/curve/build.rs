//! A contour assembled from segments read one at a time, as an importer reads a drawing: shared by the curve-keeping
//! DXF and SVG imports.
use super::{Contour, CurveError, NodeType, Pt, Seg, MIN_LEN_MM};

/// Gaps up to this (mm) are floating-point rounding, a millionth of the µm grid: they spend nothing.
pub const NOISE_MM: f64 = 1e-9;

/// Segments with their start, joined end to start: a gap too short for a segment is closed by moving the next start
/// (its effect is added to the bound `ce`), a longer one by a straight line, as the polyline imports join points. A gap
/// of at most [`NOISE_MM`] is the rounding of the file's own numbers (an arc's end from its angle meeting a line's end)
/// and spends nothing. The node types of a contour appended ([`Builder::extend`]) stay with its nodes; the nodes the joining
/// makes are what the geometry says.
#[derive(Clone, Debug)]
pub struct Builder {
    start: Option<Pt>,
    segs: Vec<Seg>,
    /// The nodes with a stored type, by index, in order.
    types: Vec<(usize, NodeType)>,
    typed: bool,
    /// How far the contour can be from what was pushed (mm, or drawing units before a map): the sum of every move.
    pub ce: f64,
    min_len: f64,
    noise: f64,
    not_finite: bool,
}

impl Default for Builder {
    fn default() -> Self {
        Builder {
            start: None,
            segs: Vec::new(),
            types: Vec::new(),
            typed: false,
            ce: 0.0,
            min_len: MIN_LEN_MM,
            noise: NOISE_MM,
            not_finite: false,
        }
    }
}

fn finite_pt(p: Pt) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

fn finite_seg(s: &Seg) -> bool {
    match *s {
        Seg::Line { to } => finite_pt(to),
        Seg::Arc { to, bulge } => finite_pt(to) && bulge.is_finite(),
        Seg::Cubic { c1, c2, to } => finite_pt(c1) && finite_pt(c2) && finite_pt(to),
    }
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far a segment's points can move when its start moves by `gap` and its end stays: at most the gap for a line or
/// a cubic (a Bernstein weight is at most 1); for an arc the shape turns and scales about its end, so a point moves at
/// most its distance from the end times gap / chord, and that distance is at most the chord times max(1, |bulge|).
fn moved(seg: &Seg, gap: f64) -> f64 {
    match seg {
        Seg::Arc { bulge, .. } => gap * bulge.abs().max(1.0),
        _ => gap,
    }
}

impl Builder {
    /// An empty builder that already carries the bound `ce`.
    pub fn with_bound(ce: f64) -> Self {
        Builder {
            ce,
            ..Builder::default()
        }
    }

    /// An empty builder whose coordinates will be scaled into millimetres by `mm_per_unit`: applies
    /// [`MIN_LEN_MM`] and [`NOISE_MM`] in raw drawing units corresponding to those millimetre thresholds.
    pub fn with_unit_scale(mm_per_unit: f64) -> Self {
        if mm_per_unit.is_finite() && mm_per_unit > 0.0 {
            Builder {
                min_len: MIN_LEN_MM / mm_per_unit,
                noise: NOISE_MM / mm_per_unit,
                ..Builder::default()
            }
        } else {
            Builder::default()
        }
    }

    /// Nothing drawable pushed yet.
    pub fn is_empty(&self) -> bool {
        self.start.is_none()
    }

    /// Where the contour starts, once something is pushed.
    pub fn start(&self) -> Option<Pt> {
        self.start
    }

    /// Where the contour ends so far.
    pub fn end(&self) -> Option<Pt> {
        self.segs.last().map(Seg::to).or(self.start)
    }

    /// Add `seg`, drawn from `from`. A segment too short to be valid is left out; the next one then starts where this
    /// one would have, within its length.
    pub fn push(&mut self, from: Pt, seg: Seg) {
        self.add(from, seg);
    }

    /// [`Builder::push`], and which segment of the contour it is, when it is one.
    fn add(&mut self, from: Pt, seg: Seg) -> Option<usize> {
        if !finite_pt(from) || !finite_seg(&seg) {
            self.not_finite = true;
            return None;
        }
        let extent = match seg {
            Seg::Cubic { c1, c2, to } => dist(from, c1).max(dist(from, c2)).max(dist(from, to)),
            s => dist(from, s.to()),
        };
        if extent < self.min_len {
            return None;
        }
        match self.end() {
            None => self.start = Some(from),
            Some(end) => {
                let gap = dist(end, from);
                if gap >= self.min_len {
                    self.segs.push(Seg::Line { to: from });
                } else if gap > self.noise {
                    self.ce += moved(&seg, gap);
                }
            }
        }
        self.segs.push(seg);
        Some(self.segs.len() - 1)
    }

    /// Append every segment of `c`. Returns which segment each of them is.
    pub fn extend(&mut self, c: &Contour) -> Vec<Option<usize>> {
        self.typed |= !c.types().is_empty();
        let mut at = Vec::with_capacity(c.segs.len());
        for (i, s) in c.segs.iter().enumerate() {
            at.push(self.add(c.seg_from(i), *s));
            // the node this segment ends at, when it is an inner one with a type of its own
            if let Some(t) = c.chosen_type(i + 1) {
                self.types.push((self.segs.len(), t));
            }
        }
        at
    }

    /// The validated contour and its bound, closed if asked: an end short of the start gets a line back, or its last
    /// segment moved onto it.
    pub fn finish(self, closed: bool) -> Result<(Contour, f64), CurveError> {
        let (c, ce) = self.unchecked(closed)?;
        c.validate()?;
        Ok((c, ce))
    }

    /// [`Builder::finish`] without validating: for a contour still in drawing units, to be validated once mapped to
    /// millimetres (a range in drawing units means nothing). [`CurveError::Empty`] when nothing was pushed.
    pub fn unchecked(mut self, closed: bool) -> Result<(Contour, f64), CurveError> {
        if self.not_finite || !self.ce.is_finite() {
            return Err(CurveError::NotFinite { seg: None });
        }
        let start = self.start.ok_or(CurveError::Empty)?;
        if closed {
            let end = self.end().unwrap_or(start);
            let gap = dist(end, start);
            if !gap.is_finite() {
                return Err(CurveError::NotFinite {
                    seg: self.segs.len().checked_sub(1),
                });
            }
            if gap >= self.min_len {
                self.segs.push(Seg::Line { to: start });
            } else if let Some(last) = self.segs.last_mut() {
                if gap > self.noise {
                    self.ce += moved(last, gap);
                }
                last.set_to(start);
            }
        }
        let mut c = Contour::of(start, self.segs, closed);
        if self.typed {
            c.fill_types(&self.types);
        }
        Ok((c, self.ce))
    }
}
