//! Pen input (native curves plan, CV2d): the nodes a Path tool places, and the one contour they make.
//!
//! A node is a point with an optional outgoing handle. A node with a handle is smooth and symmetric: its incoming handle is
//! its point reflected through the outgoing one, so the curve passes through it without a corner. A node without one is a
//! corner. The segment between two nodes is a cubic when either end has a handle (the first node's outgoing handle, the
//! second's incoming one, each end point standing in for a missing handle), otherwise a straight line. Closing adds the
//! segment from the last node back to the first, with the last node's outgoing and the first node's incoming handle.
//!
//! [`contour`] is the only way from nodes to geometry: the tool's preview (the placed nodes plus the one the pointer would
//! place, [`with_live`]) and the shape it commits are the same call, so the preview is the committed geometry.
//!
//! Degenerate input is settled here, never left to the caller:
//! - a handle within [`MIN_LEN_MM`] of its node is no handle (the node is a corner);
//! - a node within [`MIN_LEN_MM`] of the one before it is merged into it: the earlier position stays, and the later node's
//!   handle, if it has one, replaces the earlier's (the person placed it last);
//! - when closing, a last node within [`MIN_LEN_MM`] of the first is merged into the first, which keeps its own handle;
//! - fewer than two nodes after merging make no shape ([`PenError::TooFewNodes`]);
//! - a closed shape needs an area of at least [`MIN_AREA_MM2`] ([`PenError::NoArea`]): two corner nodes closed are a
//!   line drawn there and back, not a shape;
//! - whatever else [`Contour::validate`] refuses (out of range, not finite) is [`PenError::Curve`].
use super::{dist, Contour, CurveError, Pt, Seg, MIN_LEN_MM};

/// The smallest area (mm²) a closed pen shape may enclose.
pub const MIN_AREA_MM2: f64 = 1e-6;

/// A placed node: its point and, for a smooth node, where its outgoing handle is (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub p: Pt,
    pub out: Option<Pt>,
}

impl Node {
    /// A corner node at `p`.
    pub fn corner(p: Pt) -> Self {
        Node { p, out: None }
    }

    /// A smooth node at `p` with its outgoing handle at `out` (a corner when `out` is on `p`).
    pub fn smooth(p: Pt, out: Pt) -> Self {
        Node { p, out: Some(out) }.tidy()
    }

    /// The outgoing handle, when it is one (not on the point).
    pub fn handle_out(&self) -> Option<Pt> {
        self.out.filter(|&h| dist(h, self.p) >= MIN_LEN_MM)
    }

    /// The incoming handle: the outgoing one reflected through the point.
    pub fn handle_in(&self) -> Option<Pt> {
        self.handle_out()
            .map(|h| [2.0 * self.p[0] - h[0], 2.0 * self.p[1] - h[1]])
    }

    /// The same node with a handle on its point dropped.
    fn tidy(self) -> Self {
        Node {
            p: self.p,
            out: self.handle_out(),
        }
    }
}

/// Why nodes make no shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PenError {
    /// Fewer than two distinct nodes.
    TooFewNodes,
    /// A closed shape with (almost) no area inside.
    NoArea,
    /// The contour is not valid (out of range, not finite).
    Curve(CurveError),
}

impl std::fmt::Display for PenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PenError::TooFewNodes => write!(f, "a path needs two points or more"),
            PenError::NoArea => write!(f, "the closed path encloses no area"),
            PenError::Curve(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PenError {}

/// The nodes with handles on their points dropped and coincident neighbours merged (see the module doc).
fn merged(nodes: &[Node], closed: bool) -> Vec<Node> {
    let mut v: Vec<Node> = Vec::with_capacity(nodes.len());
    for n in nodes.iter().map(|n| n.tidy()) {
        match v.last_mut() {
            Some(last) if dist(last.p, n.p) < MIN_LEN_MM => {
                if n.out.is_some() {
                    *last = Node {
                        p: last.p,
                        out: n.out,
                    }
                    .tidy();
                }
            }
            _ => v.push(n),
        }
    }
    if closed && v.len() > 1 && dist(v[0].p, v[v.len() - 1].p) < MIN_LEN_MM {
        v.pop();
    }
    v
}

/// The segment from node `a` to node `b`.
fn seg(a: &Node, b: &Node) -> Seg {
    match (a.handle_out(), b.handle_in()) {
        (None, None) => Seg::Line { to: b.p },
        (c1, c2) => Seg::Cubic {
            c1: c1.unwrap_or(a.p),
            c2: c2.unwrap_or(b.p),
            to: b.p,
        },
    }
}

/// The validated contour through `nodes`, open or closed. The preview and the commit of the Path tool both call this.
pub fn contour(nodes: &[Node], closed: bool) -> Result<Contour, PenError> {
    let v = merged(nodes, closed);
    if v.len() < 2 {
        return Err(PenError::TooFewNodes);
    }
    let mut c = Contour::new(v[0].p);
    c.segs = v.windows(2).map(|w| seg(&w[0], &w[1])).collect();
    if closed {
        c.segs.push(seg(&v[v.len() - 1], &v[0]));
        c = c.close().map_err(PenError::Curve)?;
    }
    c.validate().map_err(PenError::Curve)?;
    if closed && c.signed_area().abs() < MIN_AREA_MM2 {
        return Err(PenError::NoArea);
    }
    Ok(c)
}

/// The open contour of `nodes` and, after them, the node the pointer would place now (`live`): the preview while drawing,
/// identical to what [`contour`] makes once that node is placed.
pub fn with_live(nodes: &[Node], live: Option<Node>) -> Result<Contour, PenError> {
    let mut all = nodes.to_vec();
    all.extend(live);
    contour(&all, false)
}

#[cfg(test)]
mod tests;
