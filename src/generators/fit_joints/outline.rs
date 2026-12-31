//! The outline a fit gives a shape, on a curve shape (curves everywhere AC2a). Detection and fitting work on points. A shape whose
//! points they leave alone keeps its curve, a rectangle that only changes size stays a rectangle with its radius, and one of straight
//! lines stays a curve of straight lines. Any other curve shape a fit changes becomes a polyline.
use super::Frame;
use crate::curve::Seg;
use crate::model::native::affine;
use crate::model::LoopData;
use crate::shapes::{corner_radius, rect_along, S};

/// How far (µm, each coordinate) a point derived from the curve may be from the point the fit put there.
const SAME: i64 = 2;

fn same_points(a: &LoopData, b: &LoopData) -> bool {
    a.pts.len() == b.pts.len()
        && (a.pts.iter().zip(&b.pts)).all(|(p, q)| p.saturating_sub(*q).saturating_abs() <= SAME)
}

/// `member` with the outline of `fitted`, in the frame that one is in. The points are those of `fitted`, to a rounding for a curve.
pub(super) fn with_outline(member: &LoopData, fitted: &LoopData) -> LoopData {
    if member.is_native() && member.pts[..] == fitted.pts[..] {
        return member.clone();
    }
    remade(member, fitted).unwrap_or_else(|| polyline(member, fitted))
}

fn polyline(member: &LoopData, fitted: &LoopData) -> LoopData {
    let mut l = member.clone();
    l.drop_native();
    l.pts.redrawn(fitted.pts.to_vec());
    (l.rc, l.cr, l.el) = (fitted.rc, fitted.cr, fitted.el);
    l
}

/// The curve shape that the curve shape `member` becomes with the points of `fitted`: a rectangle or one of straight lines.
pub(super) fn remade(member: &LoopData, fitted: &LoopData) -> Option<LoopData> {
    let n = member.native()?;
    let polyline = polyline(member, fitted);
    let mut curve = polyline.clone();
    let rect = corner_radius(member).and_then(|r| rect_along(&polyline, r));
    if rect.is_some_and(|p| curve.set_primitive(p).is_ok()) && same_points(&curve, &polyline) {
        return Some(curve);
    }
    if (n.contour().segs.iter()).all(|s| matches!(s, Seg::Line { .. })) {
        let mut curve = polyline.clone();
        if curve.lift_native().is_ok() && same_points(&curve, &polyline) {
            return Some(curve);
        }
    }
    None
}

/// The place in a member's points of point `k` of the `n` the set's last shapes have. A mirrored member runs the other way round.
pub(crate) fn point_on(member: &LoopData, reversed: bool, n: usize, k: usize) -> usize {
    match reversed {
        false => k,
        // a polyline lists its points from the last back to the first, a curve keeps its first node
        true => match member.is_native() {
            true => (n - k) % n,
            false => n - 1 - k,
        },
    }
}

impl Frame {
    /// `l` (in the design's frame) laid where the set stands.
    pub(super) fn lay(&self, l: LoopData) -> LoopData {
        let square = self.square();
        if l.is_native() {
            let k = if self.mirror { -1.0 } else { 1.0 };
            let [e, f] = self.t.map(|v| v / S);
            let m = affine(self.c * k, self.s * k, -self.s, self.c, e, f);
            let mut curve = l.clone();
            // a mirrored set's members run the way the drawn shapes do
            if curve.transform_native(&m, self.reversed) {
                return curve;
            }
        }
        LoopData {
            pts: self.put(&l),
            rc: l.rc.filter(|_| square),
            el: l.el.filter(|_| square),
            cv: None,
            ..l
        }
    }
}
