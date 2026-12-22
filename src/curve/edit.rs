//! Node edits on a contour (native curves CV2a, increment 3): move a node or a handle, change a segment's kind, open or close.
//! Each returns a new contour, checked with [`Contour::validate`], and leaves `self` as it is. Splitting and reversing are
//! in `ops` (CV1b).
use super::{arc_geom, dist, Contour, CurveError, Pt, Seg, MIN_LEN_MM};

/// The kind a segment can be changed to ([`Contour::with_kind`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegKind {
    Line,
    /// A circular arc with this bulge (`tan(sweep / 4)`, counter-clockwise positive).
    Arc(f64),
    /// A cubic Bézier: from a line, handles at a third and two thirds (the same straight segment); from an arc, the cubic
    /// within the given tolerance when the arc needs one piece, otherwise refused (split the arc first).
    Cubic,
}

/// Which handle of a cubic segment: the one at its start (`c1`) or at its end (`c2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Start,
    End,
}

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

impl Contour {
    /// Node `n` moved to `to`. A cubic's handle at that node moves with it, so its tangent is kept; an arc keeps its bulge
    /// (its sweep), so its radius follows. On a closed contour node 0 is both the start and the last segment's end.
    pub fn with_node(&self, n: usize, to: Pt) -> Result<Contour, CurveError> {
        let from = self.node(n).ok_or(CurveError::NoSuchSeg)?;
        let d = sub(to, from);
        let mut c = self.clone();
        let last = c.segs.len().checked_sub(1).ok_or(CurveError::Empty)?;
        // the segment that ends at node n, and the one that starts there
        let ending = if n == 0 {
            c.closed.then_some(last)
        } else {
            Some(n - 1)
        };
        let starting = (n < c.segs.len()).then_some(n);
        if n == 0 {
            c.start = to;
        }
        if let Some(i) = ending {
            c.segs[i].set_to(to);
            if let Seg::Cubic { c2, .. } = &mut c.segs[i] {
                *c2 = add(*c2, d);
            }
        }
        if let Some(i) = starting {
            if let Seg::Cubic { c1, .. } = &mut c.segs[i] {
                *c1 = add(*c1, d);
            }
        }
        c.validate()?;
        Ok(c)
    }

    /// Cubic segment `i`'s handle moved to `to`. A segment that is not a cubic is refused ([`CurveError::NoSuchSeg`]).
    pub fn with_handle(&self, i: usize, h: Handle, to: Pt) -> Result<Contour, CurveError> {
        let mut c = self.clone();
        match (c.segs.get_mut(i), h) {
            (Some(Seg::Cubic { c1, .. }), Handle::Start) => *c1 = to,
            (Some(Seg::Cubic { c2, .. }), Handle::End) => *c2 = to,
            _ => return Err(CurveError::NoSuchSeg),
        }
        c.validate()?;
        Ok(c)
    }

    /// Segment `i` as another kind, with the same end points. A line becomes the same straight cubic exactly; a cubic or an
    /// arc becomes the line between its ends. An arc becomes a cubic only when one piece stays within `tol_mm` (a quarter circle of
    /// radius r is about 0.00027·r off), so the shape does not change by more than that.
    pub fn with_kind(&self, i: usize, kind: SegKind, tol_mm: f64) -> Result<Contour, CurveError> {
        let from = self.seg_from(i);
        let mut c = self.clone();
        let seg = c.segs.get_mut(i).ok_or(CurveError::NoSuchSeg)?;
        let to = seg.to();
        *seg = match (kind, *seg) {
            (SegKind::Line, _) => Seg::Line { to },
            (SegKind::Arc(bulge), _) => Seg::Arc { to, bulge },
            (SegKind::Cubic, Seg::Cubic { .. }) => *seg,
            (SegKind::Cubic, Seg::Line { .. }) => {
                let d = sub(to, from);
                Seg::Cubic {
                    c1: add(from, [d[0] / 3.0, d[1] / 3.0]),
                    c2: add(from, [2.0 * d[0] / 3.0, 2.0 * d[1] / 3.0]),
                    to,
                }
            }
            (SegKind::Cubic, Seg::Arc { bulge, .. }) => {
                let (pieces, _) = super::arc_to_cubics(from, to, bulge, tol_mm)?;
                match pieces.as_slice() {
                    [one @ Seg::Cubic { .. }] => *one,
                    _ => return Err(CurveError::NeedsSplit { seg: i }),
                }
            }
        };
        c.validate()?;
        Ok(c)
    }

    /// The contour opened or closed. Closing an open contour whose end is not at its start adds a line back to the start;
    /// opening keeps every segment, so the open contour ends where it starts until a node is moved.
    pub fn with_closed(&self, closed: bool) -> Result<Contour, CurveError> {
        let mut c = self.clone();
        if closed && !c.closed {
            let end = c.end();
            if !c.start[0].is_finite() || !c.start[1].is_finite() {
                return Err(CurveError::NotFinite { seg: None });
            }
            if !end[0].is_finite() || !end[1].is_finite() {
                return Err(CurveError::NotFinite {
                    seg: c.segs.len().checked_sub(1),
                });
            }
            // an end within MIN_LEN_MM of the start is moved onto it by `close`; a line that short would be degenerate
            if dist(end, c.start) > MIN_LEN_MM {
                let start = c.start;
                c.segs.push(Seg::Line { to: start });
            }
            c = c.close()?;
        } else if !closed {
            c.closed = false;
        }
        c.validate()?;
        Ok(c)
    }

    /// The radius of arc segment `i` (mm), or `None` for another kind or a straight arc.
    pub fn arc_radius(&self, i: usize) -> Option<f64> {
        match self.segs.get(i)? {
            Seg::Arc { to, bulge } if *bulge != 0.0 => {
                Some(arc_geom(self.seg_from(i), *to, *bulge).radius)
            }
            _ => None,
        }
    }
}
