//! Node edits on a contour (native curves CV2a, increment 3): move a node or a handle, change a segment's kind, open or close.
//! Each returns a new contour, checked with [`Contour::validate`], and leaves `self` as it is. Splitting and reversing are
//! in `ops` (CV1b).
use super::{arc_geom, dist, sub, Contour, CurveError, Pt, Seg, MIN_LEN_MM};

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

impl Contour {
    /// Node `n` moved to `to`. A cubic's handle at that node moves with it, so its tangent is kept; an arc keeps its bulge
    /// (its sweep), so its radius follows. On a closed contour node 0 is both the start and the last segment's end. A node
    /// stored smooth beside a line or an arc that turns with the move keeps its handle on that segment's tangent.
    pub fn with_node(&self, n: usize, to: Pt) -> Result<Contour, CurveError> {
        self.node(n).ok_or(CurveError::NoSuchSeg)?;
        let mut c = self.clone();
        if c.segs.is_empty() {
            return Err(CurveError::Empty);
        }
        c.move_node_unchecked(n, to);
        c.follow_tangents(self);
        c.validate()?;
        Ok(c)
    }

    /// Cubic segment `i`'s handle moved to `to`, alone: with stored types, its node is a corner from then on. A segment that is
    /// not a cubic is refused ([`CurveError::NoSuchSeg`]).
    pub fn with_handle(&self, i: usize, h: Handle, to: Pt) -> Result<Contour, CurveError> {
        let mut c = self.clone();
        match (c.segs.get_mut(i), h) {
            (Some(Seg::Cubic { c1, .. }), Handle::Start) => *c1 = to,
            (Some(Seg::Cubic { c2, .. }), Handle::End) => *c2 = to,
            _ => return Err(CurveError::NoSuchSeg),
        }
        let node = match h {
            Handle::Start => i,
            Handle::End => c.node_after(i),
        };
        c.store_type(node, super::NodeType::Corner);
        c.validate()?;
        Ok(c)
    }

    /// An open contour made longer at its end (`at_end`) or its start, to `to`: a line there gets longer, anything else gets a
    /// line on to it. Not checked, as only the caller knows where `to` lies.
    pub(crate) fn extended(&self, at_end: bool, to: Pt) -> Contour {
        let mut c = self.clone();
        match (at_end, c.segs.first(), c.segs.last()) {
            (true, _, Some(Seg::Line { .. })) => c.move_node_unchecked(self.segs.len(), to),
            (true, ..) => c = c.line(to),
            (false, Some(Seg::Line { .. }), _) => c.start = to,
            (false, ..) => {
                c.start = to;
                c.segs.insert(0, Seg::Line { to: self.start });
                self.carry(&mut c, (0..self.node_count()).map(|k| (k, k + 1)));
            }
        }
        c
    }

    /// Segment `i` as another kind, with the same end points. A line becomes the same straight cubic exactly; a cubic or an
    /// arc becomes the line between its ends. An arc becomes a cubic only when one piece stays within `tol_mm` (a quarter circle of
    /// radius r is about 0.00027·r off), so the shape does not change by more than that. The two nodes of a segment that becomes
    /// a line or an arc are what the geometry then says.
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
        let reread = kind != SegKind::Cubic && self.segs[i] != c.segs[i];
        let ends = [i, self.node_after(i)];
        let keep = (0..self.node_count()).filter(|k| !(reread && ends.contains(k)));
        self.carry_types(&mut c, keep.map(|k| (k, k)));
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
                c = c.line(start);
            }
            c = c.close()?;
            self.carry_numbers(&mut c, (0..self.node_count()).map(|k| (k, k)));
        } else if !closed && c.closed {
            c.closed = false;
            self.carry_numbers(&mut c, (0..self.node_count()).map(|k| (k, k)));
            self.carry_types(&mut c, (1..self.node_count()).map(|k| (k, k)));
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
