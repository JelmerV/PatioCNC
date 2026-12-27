//! What the gestures of Edit points make of a contour (curves everywhere AC4a): a handle dragged on its own, a pair of handles
//! pulled out of a node, a segment bent by a point of it, and a handle given by its length and angle. The nodes stay where
//! they are in all of them, every other node keeps its type, and a gesture that ends where it began gives the same contour
//! back.
//!
//! **Bending** moves the point that was grabbed ([`Contour::with_seg_bent`]):
//! - a line becomes a cubic, and stays a line while the point is on it;
//! - a cubic changes its two handles by as little as brings its point there. Its nodes keep their type: at a smooth one the
//!   other handle turns along, and beside a line or an arc only the length of the handle is free, so the point may then
//!   not reach the pointer. Near its ends a cubic is bent as if grabbed at [`END_T`], as its handles would shoot away;
//! - an arc gets the radius that brings its circle through the point. Pulled flat it is a line.
use super::super::{cross, dist, len, sub, unit, Contour, CurveError, Handle, Pt, Seg};
use super::super::{MIN_LEN_MM, SMOOTH_TOL};
use super::types::SHORTEST_HANDLE_MM;
use super::{add, bulge_through, dot, scale, NodeType, MIN_AREA_MM2};
use std::collections::BTreeSet;

/// The nearest to an end of a cubic (as a parameter) that it is bent at.
const END_T: f64 = 0.1;

/// The handles of a line made a cubic that is the same line.
fn thirds(from: Pt, to: Pt) -> (Pt, Pt) {
    let d = scale(sub(to, from), 1.0 / 3.0);
    (add(from, d), sub(to, d))
}

impl Contour {
    /// Cubic segment `i`'s handle `h` dragged to `to` on its own, whatever the type of its node, which is a corner from then on:
    /// that is stored, as the handles can still be in line. A handle that did not move changes nothing.
    pub fn with_handle_alone(&self, i: usize, h: Handle, to: Pt) -> Result<Contour, CurveError> {
        let mut c = self.with_handle(i, h, to)?;
        if c.segs == self.segs {
            return Ok(self.clone());
        }
        if c.types.is_empty() {
            c.fill_types(&[(self.node_at(i, h), NodeType::Corner)]);
        }
        Ok(c)
    }

    /// Whether node `n` shows no handle and can be given some ([`Contour::with_handles_pulled`]): it has none, or they lie on
    /// it, and a line or a cubic meets there.
    pub fn is_bare(&self, n: usize) -> bool {
        let (Some(p), (a, b)) = (self.node(n), self.segs_of_node(n)) else {
            return false;
        };
        let (inc, out) = self.handles_at(n);
        let on_it = |h: Option<super::NodeHandle>| h.is_none_or(|(_, q)| dist(q, p) < MIN_LEN_MM);
        let can = |i: Option<usize>| i.is_some_and(|i| !matches!(self.segs[i], Seg::Arc { .. }));
        a != b && on_it(inc) && on_it(out) && (can(a) || can(b))
    }

    /// Which handle of the bare node `n` a drag from it in the direction `d` pulls: the one of the segment that leaves more in
    /// that direction ([`Handle::Start`] of the segment after the node, else [`Handle::End`] of the one before it).
    pub fn handle_towards(&self, n: usize, d: Pt) -> Handle {
        let Some(p) = self.node(n) else {
            return Handle::Start;
        };
        let way = |q: Pt| dot(d, scale(sub(q, p), 1.0 / dist(q, p).max(MIN_LEN_MM)));
        match self.segs_of_node(n) {
            (Some(a), Some(b)) if way(self.seg_from(a)) > way(self.segs[b].to()) => Handle::End,
            _ => Handle::Start,
        }
    }

    /// A pair of handles pulled out of the bare node `n`: the one `h` names goes to `to` and the other mirrors it, which makes
    /// the node symmetric. A line there becomes a cubic. At an end of an open contour, and beside an arc, there is one handle,
    /// which goes to `to`. With `to` on the node nothing changes. Refused for a node that is not bare ([`Contour::is_bare`]).
    pub fn with_handles_pulled(&self, n: usize, h: Handle, to: Pt) -> Result<Contour, CurveError> {
        let p = self.node(n).ok_or(CurveError::NoSuchSeg)?;
        if !self.is_bare(n) {
            return Err(CurveError::NoHandle);
        }
        if dist(to, p) < MIN_LEN_MM {
            return Ok(self.clone());
        }
        let mut c = self.clone();
        let sides = self.segs_of_node(n);
        for i in [sides.0, sides.1].into_iter().flatten() {
            let from = self.seg_from(i);
            if let Seg::Line { to } = self.segs[i] {
                let (c1, c2) = thirds(from, to);
                c.segs[i] = Seg::Cubic { c1, c2, to };
            }
        }
        let (inc, out) = c.handles_at(n);
        let mirrored = sub(p, sub(to, p));
        let (at_end, at_start) = match (inc, out, h) {
            (Some(_), Some(_), Handle::Start) => (mirrored, to),
            (Some(_), Some(_), Handle::End) => (to, mirrored),
            _ => (to, to),
        };
        if let Some((i, _)) = inc {
            c.set_handle(i, Handle::End, at_end);
        }
        if let Some((i, _)) = out {
            c.set_handle(i, Handle::Start, at_start);
        }
        self.carry_types(
            &mut c,
            (0..self.node_count()).filter(|k| *k != n).map(|k| (k, k)),
        );
        if inc.is_some() && out.is_some() {
            if c.types.is_empty() {
                c.fill_types(&[]);
            }
            c.store_type(n, NodeType::Symmetric);
        }
        c.validate()?;
        Ok(c)
    }

    /// Segment `i` bent by its point at the parameter `t`, which is dragged by `d` (see the module doc).
    pub fn with_seg_bent(&self, i: usize, t: f64, d: Pt) -> Result<Contour, CurveError> {
        let seg = *self.segs.get(i).ok_or(CurveError::NoSuchSeg)?;
        let (a, b) = (self.seg_from(i), seg.to());
        if !(t > 0.0 && t < 1.0) {
            return Err(CurveError::BadParam);
        }
        if len(d) < MIN_LEN_MM {
            return Ok(self.clone());
        }
        match seg {
            Seg::Arc { bulge, .. } => {
                let m = add(self.eval(i, t).ok_or(CurveError::NoSuchSeg)?, d);
                self.with_arc_through(i, m, bulge)
            }
            Seg::Line { .. } => {
                if (cross(sub(b, a), d) / dist(a, b)).abs() < MIN_LEN_MM {
                    return Ok(self.clone());
                }
                let (c1, c2) = thirds(a, b);
                let mut curved = self.clone();
                curved.segs[i] = Seg::Cubic { c1, c2, to: b };
                let mut c = curved.bent(i, t, d, self);
                self.carry_types(&mut c, (0..self.node_count()).map(|k| (k, k)));
                c.validate()?;
                Ok(c)
            }
            Seg::Cubic { c1, c2, .. } => {
                let mut c = if self.node_after(i) == i && self.is_smooth(i) {
                    self.bent_loop(i, t, d, (c1, c2))
                } else {
                    self.bent(i, t, d, self)
                };
                c.settle_types();
                c.validate()?;
                Ok(c)
            }
        }
    }

    /// Arc segment `i`, of the bulge `was`, made the one between its nodes that passes through `m`, or the line between them
    /// when `m` lies on that, or so near that no circle in range passes there.
    fn with_arc_through(&self, i: usize, m: Pt, was: f64) -> Result<Contour, CurveError> {
        let (a, b) = (self.seg_from(i), self.segs[i].to());
        let mut c = self.clone();
        match bulge_through(a, m, b) {
            // dragged along the arc itself
            Some(bulge) if (bulge - was).abs() < 1e-12 * was.abs() => return Ok(c),
            Some(bulge) => c.segs[i] = Seg::Arc { to: b, bulge },
            None => {
                let (v, w) = (sub(b, a), sub(m, a));
                let (along, l) = (dot(v, w), len(v));
                let flat = (cross(v, w) / l).abs() < SMOOTH_TOL * l;
                if !flat || along <= 0.0 || along >= l * l {
                    return Err(CurveError::OutOfRange { seg: Some(i) });
                }
                c.segs[i] = Seg::Line { to: b };
                if c.closed && c.signed_area().abs() < MIN_AREA_MM2 {
                    return Err(CurveError::NoArea);
                }
            }
        }
        // two arcs between the same two nodes, one on the other: nothing between them
        if let (true, [Seg::Arc { bulge: x, .. }, Seg::Arc { bulge: y, .. }]) =
            (c.closed, &c.segs[..])
        {
            if (x + y).abs() * dist(a, b) / 2.0 < MIN_LEN_MM {
                return Err(CurveError::NoArea);
            }
        }
        c.follow_tangents(self);
        c.validate()?;
        Ok(c)
    }

    /// Cubic segment `i` with its point at `t` moved by `d` (see the module doc): the smallest change of its two handles that the
    /// types its nodes have in `types_of` leave free. Not checked.
    fn bent(&self, i: usize, t: f64, d: Pt, types_of: &Contour) -> Contour {
        let mut c = self.clone();
        let Seg::Cubic { c1, c2, .. } = self.segs[i] else {
            return c;
        };
        let t = t.clamp(END_T, 1.0 - END_T);
        let u = 1.0 - t;
        let one_node = self.node_at(i, Handle::Start) == self.node_at(i, Handle::End);
        let ends = [
            (Handle::Start, c1, 3.0 * u * u * t),
            (Handle::End, c2, 3.0 * u * t * t),
        ]
        .map(|(h, at, w)| {
            let n = self.node_at(i, h);
            let kept = types_of
                .node_type(n)
                .filter(|_| !one_node)
                .unwrap_or(NodeType::Corner);
            // the only way it can go
            let along = (self.one_handle(n))
                .filter(|_| kept != NodeType::Corner)
                .map(|(_, dir)| dir);
            (h, at, w, kept, along)
        });
        // the point moves by M·x for the handle moves w·P·x, P the projection on the way each can go
        let mut m = [0.0; 3];
        for (_, _, w, _, along) in &ends {
            let p = along.map_or([1.0, 0.0, 1.0], |v| [v[0] * v[0], v[0] * v[1], v[1] * v[1]]);
            for k in 0..3 {
                m[k] += w * w * p[k];
            }
        }
        let x = solve_within_reach(m, d);
        for (h, at, w, kept, along) in ends {
            let step = along.map_or(x, |v| scale(v, dot(x, v)));
            self.place_handle(&mut c, i, h, add(at, scale(step, w)), kept);
        }
        c
    }

    /// The one segment of a closed contour, whose node is smooth: both handles `c1` and `c2` lie on one line through the node, and
    /// all of the curve with them. The line turns and the handles grow or shrink together so that the point goes along; near the
    /// place where the two pull equally hard they cannot move it, and nothing changes.
    fn bent_loop(&self, i: usize, t: f64, d: Pt, (c1, c2): (Pt, Pt)) -> Contour {
        let mut c = self.clone();
        let (t, p) = (t.clamp(END_T, 1.0 - END_T), self.seg_from(i));
        let (a, b) = (dist(c1, p), dist(c2, p));
        let (a_w, b_w) = (a * (1.0 - t), b * t);
        let pull = 3.0 * t * (1.0 - t) * (a_w - b_w);
        let to = add(scale(unit(sub(c1, p)), pull), d);
        if (a_w - b_w).abs() < 0.2 * (a_w + b_w) || len(to) < SHORTEST_HANDLE_MM {
            return c;
        }
        let way = scale(to, 1.0 / pull);
        c.set_handle(i, Handle::Start, add(p, scale(way, a)));
        c.set_handle(i, Handle::End, add(p, scale(way, -b)));
        c
    }

    /// Handle `h` of cubic segment `i` as its length (mm) and its angle (degrees, counter-clockwise from the right, over
    /// -180 to 180). The angle of a handle on its node is the one the curve leaves the node with.
    pub fn handle_polar(&self, i: usize, h: Handle) -> Option<(f64, f64)> {
        let (p, q) = self.handle_from(i, h)?;
        let d = sub(q, p);
        let l = len(d);
        let dir = if l < MIN_LEN_MM {
            self.handle_dir(i, h)?
        } else {
            d
        };
        let deg = dir[1].atan2(dir[0]).to_degrees();
        Some((l, if deg <= -180.0 { 180.0 } else { deg }))
    }

    /// Handle `h` of cubic segment `i` given a length (mm), an angle (degrees), or both; what is not given stays as it is
    /// ([`Contour::handle_polar`]). The node does with it what its type says ([`Contour::with_handle_smooth`]). A length
    /// is at least [`SHORTEST_HANDLE_MM`]: a handle on its node has no direction. One that lies there and gets only an angle
    /// becomes a third of its segment's chord long.
    pub fn with_handle_polar(
        &self,
        i: usize,
        h: Handle,
        length: Option<f64>,
        angle: Option<f64>,
    ) -> Result<Contour, CurveError> {
        let (p, q) = self.handle_from(i, h).ok_or(CurveError::NoSuchSeg)?;
        let was = dist(p, q);
        let n = self.node_at(i, h);
        let follows = self.one_handle(n).filter(|_| self.is_smooth(n));
        let dir = match angle {
            // the line or arc beside the node decides
            _ if follows.is_some() => follows.map_or([0.0, 0.0], |(_, dir)| dir),
            Some(a) => [a.to_radians().cos(), a.to_radians().sin()],
            None if was < MIN_LEN_MM => self.handle_dir(i, h).ok_or(CurveError::NoDirection)?,
            None => unit(sub(q, p)),
        };
        let length = match length {
            Some(l) => l.max(SHORTEST_HANDLE_MM),
            None if was < MIN_LEN_MM => dist(self.seg_from(i), self.segs[i].to()) / 3.0,
            None => was,
        };
        self.with_handle_smooth(i, h, add(p, scale(dir, length)))
    }

    /// The node of handle `h` of cubic segment `i`, and the handle.
    fn handle_from(&self, i: usize, h: Handle) -> Option<(Pt, Pt)> {
        match (self.segs.get(i)?, h) {
            (Seg::Cubic { c1, .. }, Handle::Start) => Some((self.seg_from(i), *c1)),
            (Seg::Cubic { c2, to, .. }, Handle::End) => Some((*to, *c2)),
            _ => None,
        }
    }

    /// The way segment `i` leaves the node of its handle `h`.
    fn handle_dir(&self, i: usize, h: Handle) -> Option<Pt> {
        match h {
            Handle::Start => self.tangent(i, 0.0),
            Handle::End => Some(scale(self.tangent(i, 1.0)?, -1.0)),
        }
    }

    /// Where node `n`, dragged to near `w` with the nodes `moving` (it is one of them), can go to be on another node of the same
    /// contour: the nearest within `reach` that stays where it is, is not joined to `n` by a segment and leaves a valid
    /// contour; with that contour. `None` when there is none.
    pub fn with_nodes_onto_another(
        &self,
        moving: &BTreeSet<usize>,
        n: usize,
        w: Pt,
        reach: f64,
    ) -> Option<(Pt, Contour)> {
        let base = self.node(n)?;
        let (before, after) = self.segs_of_node(n);
        let beside = [before, after.map(|i| self.node_after(i))];
        let still = (0..self.node_count()).filter(|k| !beside.contains(&Some(*k)));
        let still = still.filter(|k| !moving.contains(k));
        let mut near: Vec<(f64, Pt)> = still
            .filter_map(|k| self.node(k))
            .map(|p| (dist(p, w), p))
            .filter(|(d, _)| *d <= reach)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(TRIES);
        near.into_iter()
            .find_map(|(_, p)| Some((p, self.with_nodes_moved(moving, sub(p, base)).ok()?)))
    }
}

/// How many of the nearest nodes a dragged node is tried on: another node that moves along can make one impossible.
const TRIES: usize = 4;

/// The least `x` with `m·x = d` for the symmetric matrix `m` (xx, xy, yy). In a direction in which `m` moves next to nothing (the
/// handles go across it only, or the one that is free is at the far end) nothing is asked, rather than a very long handle.
fn solve_within_reach(m: [f64; 3], d: Pt) -> Pt {
    let (mean, diff) = ((m[0] + m[2]) / 2.0, (m[0] - m[2]) / 2.0);
    let r = diff.hypot(m[1]);
    let turn = 0.5 * m[1].atan2(diff);
    let (major, minor) = ([turn.cos(), turn.sin()], [-turn.sin(), turn.cos()]);
    let mut x = scale(major, dot(d, major) / (mean + r));
    if mean - r > 0.05 * (mean + r) {
        x = add(x, scale(minor, dot(d, minor) / (mean - r)));
    }
    x
}
