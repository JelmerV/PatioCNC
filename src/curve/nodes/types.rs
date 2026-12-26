//! What a node is (curves everywhere contract 5): a corner, smooth or symmetric.
//!
//! - **Stored or read.** A contour stores a type for every node, or none. With none, a node is what its handles say: smooth
//!   when they point in opposite directions within [`SMOOTH_TOL`] (or the one handle follows the line or arc on the other
//!   side), else a corner. A stored smooth or symmetric that the geometry contradicts is a corner; reading never moves a point.
//! - **A node behaves as the type it is**, stored or read. **Corner:** the handles are free. **Smooth:** they stay collinear through the node, each with its own length; beside a
//!   line or an arc the one handle stays on that segment's tangent. **Symmetric:** collinear and equally long.
//! - **No choice.** An end of an open contour, and a node where no cubic meets, have no two sides to line up: they are corners.
//!   When an edit gives such a node its handles or its second side, it is what the geometry then says.
//! - **Edits carry the types** with their nodes ([`Contour::carry_types`]). A symmetric node whose handles an edit made
//!   unequal, still on one line, is smooth afterwards.
use super::super::{cross, dist, len, sub, unit, Contour, CurveError, Handle, Pt, Seg, MIN_LEN_MM};
use super::{add, dot, scale, NodeHandle};
use std::collections::BTreeSet;

/// How far from opposite (radians, as the sine of the angle) two handles may point and still make a smooth node: about
/// half a degree, so a node read from a file written to six decimals is smooth when it was drawn so. The handles of a
/// symmetric node may differ in length by the same part.
pub const SMOOTH_TOL: f64 = 0.01;

/// The shortest handle (mm) a typed length gives, or a drag leaves at a smooth node beside a line or an arc: the grid the
/// points are derived on.
pub(super) const SHORTEST_HANDLE_MM: f64 = 1e-3;

/// The type of a node (see the module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeType {
    Corner,
    Smooth,
    Symmetric,
}

impl Contour {
    /// The stored types, one per node; empty when none are stored.
    pub fn types(&self) -> &[NodeType] {
        &self.types
    }

    /// The contour with these stored types, one per node ([`CurveError::NodeTypes`] otherwise), or with none for an empty
    /// list. One that the geometry contradicts is stored as a corner. No point moves.
    pub fn with_types(mut self, types: Vec<NodeType>) -> Result<Contour, CurveError> {
        if !types.is_empty() && types.len() != self.node_count() {
            return Err(CurveError::NodeTypes);
        }
        self.types = types;
        self.settle_types();
        Ok(self)
    }

    /// Forgets the stored types: every node is then what its handles say.
    pub(crate) fn forget_types(&mut self) {
        self.types.clear();
    }

    /// The type of node `n`: the stored one unless the geometry contradicts it, else what the geometry says.
    pub fn node_type(&self, n: usize) -> Option<NodeType> {
        (n < self.node_count()).then(|| match self.types.get(n) {
            Some(NodeType::Corner) => NodeType::Corner,
            Some(NodeType::Symmetric) if self.is_mirrored(n) => NodeType::Symmetric,
            Some(NodeType::Symmetric) => NodeType::Corner,
            Some(NodeType::Smooth) | None => self.read_type(n),
        })
    }

    /// Stored types the geometry contradicts become corners, as [`Contour::node_type`] reads them.
    pub(crate) fn settle_types(&mut self) {
        for n in 0..self.types.len() {
            self.types[n] = self.node_type(n).unwrap_or(NodeType::Corner);
        }
    }

    /// The type the geometry says node `n` is: smooth or a corner.
    pub(in crate::curve) fn read_type(&self, n: usize) -> NodeType {
        if self.is_tangent(n) {
            NodeType::Smooth
        } else {
            NodeType::Corner
        }
    }

    /// The stored type of node `n` when it is one that could be chosen: the node has two sides and a cubic at it.
    pub(in crate::curve) fn chosen_type(&self, n: usize) -> Option<NodeType> {
        let both = matches!(self.segs_of_node(n), (Some(_), Some(_)));
        let handle = self.handles_at(n) != (None, None);
        self.types.get(n).copied().filter(|_| both && handle)
    }

    /// Stores the types `chosen` (node, type) and what the geometry says for every other node.
    pub(in crate::curve) fn fill_types(&mut self, chosen: &[(usize, NodeType)]) {
        self.types.clear();
        let mut types: Vec<NodeType> = (0..self.node_count()).map(|n| self.read_type(n)).collect();
        for &(n, t) in chosen {
            let Some(slot) = types.get_mut(n) else {
                continue;
            };
            *slot = match t {
                // unequal handles still on one line
                NodeType::Symmetric if !self.is_mirrored(n) => *slot,
                NodeType::Smooth => *slot,
                t => t,
            };
        }
        self.types = types;
    }

    /// Gives `out`, made from this contour, the types of its nodes: node `from` went to `to` for each pair of `nodes`. A node
    /// that is in no pair, or whose type here was no choice, is what the geometry of `out` says. Nothing when no types are
    /// stored here.
    pub(in crate::curve) fn carry_types(
        &self,
        out: &mut Contour,
        nodes: impl IntoIterator<Item = (usize, usize)>,
    ) {
        out.types.clear();
        if self.types.is_empty() {
            return;
        }
        let chosen: Vec<(usize, NodeType)> = (nodes.into_iter())
            .filter_map(|(from, to)| Some((to, self.chosen_type(from)?)))
            .collect();
        out.fill_types(&chosen);
    }

    /// Stores `t` for node `n` when types are stored; else nothing.
    pub(in crate::curve) fn store_type(&mut self, n: usize, t: NodeType) {
        if let Some(slot) = self.types.get_mut(n) {
            *slot = t;
        }
    }

    /// Two cubics meet at node `n` with handles, off the node, pointing in opposite directions within [`SMOOTH_TOL`].
    fn is_aligned(&self, n: usize) -> bool {
        let (Some(p), (Some((_, hi)), Some((_, ho)))) = (self.node(n), self.handles_at(n)) else {
            return false;
        };
        let (a, b) = (sub(hi, p), sub(ho, p));
        let (la, lb) = (len(a), len(b));
        if la < MIN_LEN_MM || lb < MIN_LEN_MM {
            return false;
        }
        (cross(a, b) / (la * lb)).abs() <= SMOOTH_TOL && dot(a, b) < 0.0
    }

    /// [`Contour::is_aligned`] with handles of one length, within [`SMOOTH_TOL`] of the longer.
    fn is_mirrored(&self, n: usize) -> bool {
        let (Some(p), (Some((_, hi)), Some((_, ho)))) = (self.node(n), self.handles_at(n)) else {
            return false;
        };
        let (la, lb) = (dist(hi, p), dist(ho, p));
        self.is_aligned(n) && (la - lb).abs() <= SMOOTH_TOL * la.max(lb)
    }

    /// The direction in which the one handle at node `n` lies when it follows the line or arc on the other side; `None` when
    /// there is not exactly one handle, or no other side.
    pub(super) fn one_handle(&self, n: usize) -> Option<(NodeHandle, Pt)> {
        let (Some(a), Some(b)) = self.segs_of_node(n) else {
            return None;
        };
        match self.handles_at(n) {
            (None, Some(h)) => Some((h, self.tangent(a, 1.0)?)),
            (Some(h), None) => Some((h, scale(self.tangent(b, 0.0)?, -1.0))),
            _ => None,
        }
    }

    /// Whether the geometry makes node `n` smooth: [`Contour::is_aligned`], or its one handle, off the node, follows the line
    /// or arc on the other side within [`SMOOTH_TOL`].
    fn is_tangent(&self, n: usize) -> bool {
        if self.is_aligned(n) {
            return true;
        }
        let (Some(p), Some(((_, q), dir))) = (self.node(n), self.one_handle(n)) else {
            return false;
        };
        let h = sub(q, p);
        let l = len(h);
        l >= MIN_LEN_MM && (cross(h, dir) / l).abs() <= SMOOTH_TOL && dot(h, dir) > 0.0
    }

    /// Whether node `n` holds its handles in line ([`Contour::with_handle_smooth`]): its type is not a corner.
    pub fn is_smooth(&self, n: usize) -> bool {
        self.node_type(n).is_some_and(|t| t != NodeType::Corner)
    }

    /// Whether the one handle at node `n` follows the line or arc on the node's other side: only its length is free.
    pub fn handle_follows(&self, n: usize) -> bool {
        self.is_smooth(n) && self.one_handle(n).is_some()
    }

    /// The one type that the nodes `nodes` have; `None` when they differ, or there are none.
    pub fn common_type(&self, nodes: &BTreeSet<usize>) -> Option<NodeType> {
        let mut types = nodes.iter().map(|&n| self.node_type(n));
        let first = types.next()??;
        types.all(|t| t == Some(first)).then_some(first)
    }

    /// Cubic segment `i`'s handle `h` dragged to `to`, as the type of its node says. At a corner it moves alone. At a smooth
    /// node the other handle turns to point the opposite way, keeping its length, and at a symmetric one it mirrors this one.
    /// At a smooth node beside a line or an arc the handle slides along that segment's tangent. A handle moved onto its node
    /// leaves the other where it is, and the node is then a corner.
    pub fn with_handle_smooth(&self, i: usize, h: Handle, to: Pt) -> Result<Contour, CurveError> {
        let mut c = self.with_handle(i, h, to)?;
        let n = self.node_at(i, h);
        let kept = self.node_type(n).unwrap_or(NodeType::Corner);
        if kept != NodeType::Corner {
            self.place_handle(&mut c, i, h, to, kept);
            c.validate()?;
        }
        Ok(c)
    }

    /// The node handle `h` of segment `i` hangs from.
    pub(super) fn node_at(&self, i: usize, h: Handle) -> usize {
        match h {
            Handle::Start => i,
            Handle::End => self.node_after(i),
        }
    }

    /// Puts handle `h` of cubic segment `i` in `c` at `to`, with what a node of the type `kept` does with that. `self` is the
    /// contour before the drag, where that segment is a cubic too. Not checked.
    pub(super) fn place_handle(
        &self,
        c: &mut Contour,
        i: usize,
        h: Handle,
        to: Pt,
        kept: NodeType,
    ) {
        c.set_handle(i, h, to);
        let n = self.node_at(i, h);
        let Some(p) = self.node(n).filter(|_| kept != NodeType::Corner) else {
            return;
        };
        if let Some((_, dir)) = self.one_handle(n) {
            let l = dot(sub(to, p), dir).max(SHORTEST_HANDLE_MM);
            c.set_handle(i, h, add(p, scale(dir, l)));
            c.store_type(n, kept);
            return;
        }
        let d = sub(to, p);
        if len(d) < MIN_LEN_MM {
            return;
        }
        let (side, other) = match (h, self.handles_at(n)) {
            (Handle::Start, (other, _)) => (Handle::End, other),
            (Handle::End, (_, other)) => (Handle::Start, other),
        };
        let Some((seg, other)) = other else { return };
        let placed = if kept == NodeType::Symmetric {
            sub(p, d)
        } else {
            add(p, scale(d, -dist(other, p) / len(d)))
        };
        c.set_handle(seg, side, placed);
        c.store_type(n, kept);
    }

    /// Puts handle `h` of segment `i`, a cubic, at `to`. Not checked.
    pub(super) fn set_handle(&mut self, i: usize, h: Handle, to: Pt) {
        if let Some(Seg::Cubic { c1, c2, .. }) = self.segs.get_mut(i) {
            match h {
                Handle::Start => *c1 = to,
                Handle::End => *c2 = to,
            }
        }
    }

    /// After an edit that moved nodes but kept their numbers: the one handle of a node that is smooth beside a line or an arc
    /// turns with that segment's tangent, keeping its length. `before` is the contour before the edit.
    pub(in crate::curve) fn follow_tangents(&mut self, before: &Contour) {
        for n in 0..self.node_count() {
            if before.node_type(n) != Some(NodeType::Smooth) {
                continue;
            }
            let (Some((_, was)), Some(((i, q), dir))) = (before.one_handle(n), self.one_handle(n))
            else {
                continue;
            };
            let Some(p) = self.node(n).filter(|_| dist(was, dir) > 1e-12) else {
                continue;
            };
            let side = match self.segs_of_node(n) {
                (_, Some(b)) if b == i => Handle::Start,
                _ => Handle::End,
            };
            self.set_handle(i, side, add(p, scale(dir, dist(q, p))));
        }
        // an edit that collapsed a side leaves no tangent to follow
        self.settle_types();
    }

    /// Node `n` given the type `t`; with no types stored yet, every other node gets the one its geometry says. Only as much
    /// moves as the type needs: nothing for a corner, or when the handles are that already; for smooth as
    /// [`Contour::with_node_smooth`]; for symmetric the handles also get their mean length. An end of an open contour and a
    /// node without a handle are corners and stay as they are. Refused as with_node_smooth, and symmetric beside a line or
    /// an arc ([`CurveError::OneHandle`]).
    pub fn with_node_type(&self, n: usize, t: NodeType) -> Result<Contour, CurveError> {
        let mut c = self.clone();
        c.set_type(n, t)?;
        c.validate()?;
        Ok(c)
    }

    /// [`Contour::with_node_type`] of each node of `nodes`, in order, and the nodes that could not take the type, with why.
    pub fn with_node_types(
        &self,
        nodes: &BTreeSet<usize>,
        t: NodeType,
    ) -> (Contour, Vec<(usize, CurveError)>) {
        let (mut c, mut refused) = (self.clone(), vec![]);
        for &n in nodes {
            let sides = c.segs_of_node(n);
            let segs = [sides.0, sides.1].map(|i| Some((i?, c.segs[i?])));
            let was = c.types.get(n).copied();
            let set = c
                .set_type(n, t)
                .and_then(|()| (segs.iter().flatten()).try_for_each(|(i, _)| c.check_seg(*i)));
            if let Err(e) = set {
                for (i, s) in segs.into_iter().flatten() {
                    c.segs[i] = s;
                }
                match was {
                    Some(was) => c.store_type(n, was),
                    None => c.forget_types(),
                }
                refused.push((n, e));
            }
        }
        (c, refused)
    }

    /// Why node `n` cannot be given the type `t`, if so: what [`Contour::with_node_type`] is refused with, asked without making
    /// the contour.
    pub fn type_refused(&self, n: usize, t: NodeType) -> Option<CurveError> {
        let two = matches!(self.handles_at(n), (Some(_), Some(_)));
        match t {
            NodeType::Corner => None,
            NodeType::Smooth if self.is_tangent(n) => None,
            NodeType::Symmetric if self.is_aligned(n) => None,
            NodeType::Symmetric if !two && self.one_handle(n).is_some() => {
                Some(CurveError::OneHandle)
            }
            _ => self.smooth_direction(n).err(),
        }
    }

    /// [`Contour::with_node_type`] in place. Not checked.
    fn set_type(&mut self, n: usize, t: NodeType) -> Result<(), CurveError> {
        let p = self.node(n).ok_or(CurveError::NoSuchSeg)?;
        let ends = !matches!(self.segs_of_node(n), (Some(_), Some(_)));
        if t == NodeType::Corner && (ends || self.handles_at(n) == (None, None)) {
            return Ok(());
        }
        if let Some(e) = self.type_refused(n, t) {
            return Err(e);
        }
        match t {
            NodeType::Smooth if !self.is_tangent(n) => self.line_up(n)?,
            NodeType::Symmetric if !self.is_mirrored(n) => {
                if !self.is_aligned(n) {
                    self.line_up(n)?;
                }
                if let (Some((a, hi)), Some((b, ho))) = self.handles_at(n) {
                    let dir = unit(sub(unit(sub(ho, p)), unit(sub(hi, p))));
                    let l = (dist(hi, p) + dist(ho, p)) / 2.0;
                    self.set_handle(a, Handle::End, add(p, scale(dir, -l)));
                    self.set_handle(b, Handle::Start, add(p, scale(dir, l)));
                }
            }
            _ => {}
        }
        if self.types.is_empty() {
            self.fill_types(&[]);
        }
        self.store_type(n, t);
        Ok(())
    }

    /// Node `n` made smooth: its two handles collinear through the node, each keeping its own length. With
    /// a cubic on both sides the direction halves the angle between the outgoing handle and the incoming one turned round; a
    /// handle on its node takes a third of its segment's chord as its length and the other handle's direction (with both on
    /// the node, the direction from the node before to the node after). With a line or an arc on one side, the cubic's
    /// handle follows that segment's tangent, so the curve leaves it without a kink. A node that is smooth already comes
    /// back aligned exactly. Refused for an end of an open contour ([`CurveError::EndNode`]), a node with no cubic at it
    /// ([`CurveError::NoHandle`]) and a node whose direction is not defined ([`CurveError::NoDirection`]).
    pub fn with_node_smooth(&self, n: usize) -> Result<Contour, CurveError> {
        let mut c = self.clone();
        c.line_up(n)?;
        c.store_type(n, NodeType::Smooth);
        c.validate()?;
        Ok(c)
    }

    /// The direction the handles of node `n` get when it is made smooth ([`Contour::with_node_smooth`]).
    fn smooth_direction(&self, n: usize) -> Result<Pt, CurveError> {
        let p = self.node(n).ok_or(CurveError::NoSuchSeg)?;
        let (Some(a), Some(b)) = self.segs_of_node(n) else {
            return Err(CurveError::EndNode);
        };
        let (inc, out) = self.handles_at(n);
        let usable =
            |h: Option<NodeHandle>| h.map(|(_, q)| sub(q, p)).filter(|v| len(*v) >= MIN_LEN_MM);
        let dir = match (inc, out) {
            (None, None) => return Err(CurveError::NoHandle),
            // a line or an arc on one side: its tangent at the node
            (None, _) => self.tangent(a, 1.0),
            (_, None) => self.tangent(b, 0.0),
            _ => {
                let both = match (usable(inc), usable(out)) {
                    (Some(i), Some(o)) => {
                        let v = sub(unit(o), unit(i));
                        (len(v) > 1e-9).then_some(v)
                    }
                    (None, Some(o)) => Some(o),
                    (Some(i), None) => Some(scale(i, -1.0)),
                    (None, None) => None,
                };
                both.or_else(|| {
                    let v = sub(self.segs[b].to(), self.seg_from(a));
                    (len(v) >= MIN_LEN_MM).then_some(v)
                })
                .map(unit)
            }
        };
        dir.ok_or(CurveError::NoDirection)
    }

    /// Lines the handles of node `n` up through it ([`Contour::with_node_smooth`]). Not checked.
    fn line_up(&mut self, n: usize) -> Result<(), CurveError> {
        let p = self.node(n).ok_or(CurveError::NoSuchSeg)?;
        let dir = self.smooth_direction(n)?;
        let (inc, out) = self.handles_at(n);
        for (handle, side, way) in [(inc, Handle::End, -1.0), (out, Handle::Start, 1.0)] {
            let Some((i, q)) = handle else { continue };
            let mut l = dist(q, p);
            if l < MIN_LEN_MM {
                l = dist(self.seg_from(i), self.segs[i].to()) / 3.0;
            }
            self.set_handle(i, side, add(p, scale(dir, way * l)));
        }
        Ok(())
    }
}
