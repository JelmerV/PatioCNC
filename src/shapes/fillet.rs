//! Round and bevel the corners of a shape. The result is a curve shape: an arc tangent to both sides, or a line (`curve::corners`). A
//! polyline is lifted to a curve first. A rounded shape keeps the outline it was made from, so its radius can be changed later
//! ([`Fillet`]).
use super::{corner_radius, is_round, CornerKind};
use crate::curve::{Contour, CornerCut, Cornered, Route};
use crate::model::{Fillet, LoopData};
use std::collections::BTreeSet;

/// The radius of the corners of `l`: that of a rectangle, or of a fillet that can still be changed.
pub fn fillet_radius(l: &LoopData) -> Option<f64> {
    let own = corner_radius(l).filter(|r| *r > 0.);
    own.or_else(|| l.fillet().map(Fillet::radius))
}

/// Rounds (fillet, `size` = radius) or bevels (chamfer, `size` = distance along each side) every sharp corner.
/// A corner too tight for the size gets the largest one that fits. Returns the new shape, the number of
/// corners done and how many of them had to be made smaller; `None` when there is no corner.
pub fn round_corners(
    l: &LoopData,
    kind: CornerKind,
    size: f64,
) -> Option<(LoopData, usize, usize)> {
    round_corners_at(l, kind, size, None)
}

/// Like `round_corners`, but only the corners at the nodes with the numbers `only` (`None` = all of them).
pub fn round_corners_at(
    l: &LoopData,
    kind: CornerKind,
    size: f64,
    only: Option<&BTreeSet<u32>>,
) -> Option<(LoopData, usize, usize)> {
    // a fillet made with another radius is one of the outline it was made from
    let again = l
        .fillet()
        .filter(|_| kind == CornerKind::Fillet && only.is_none());
    if let Some((f, n)) = again.zip(l.native()) {
        let mut out = l.clone();
        let made = out.set_fillet(f.resized(n.contour(), size)).ok()??;
        return Some((out, made.done, made.limited));
    }
    let (mut out, made) = cut(l, kind, size, only)?;
    if kind == CornerKind::Chamfer {
        let n = out.native()?;
        let route = Route {
            source: n.contour().clone(),
            knots: made.knots,
            near: false,
        };
        let ce = n.error_bound();
        out.set_cut(made.contour, ce, route).ok()?;
        return Some((out, made.done, made.limited));
    }
    let corners = only.map(|c| c.iter().copied().collect());
    let f = Fillet::of(&out, size, corners)?;
    let made = out.set_fillet(f).ok()??;
    Some((out, made.done, made.limited))
}

/// How many corners [`round_corners_at`] goes for, with the same arguments; one it cannot cut stays sharp.
pub fn corners_to_cut(l: &LoopData, kind: CornerKind, only: Option<&BTreeSet<u32>>) -> usize {
    let count = |c: &Contour, chosen: &dyn Fn(u32) -> bool| {
        (0..c.node_count())
            .filter(|&n| chosen(c.numbers().at(n)) && c.corner_angle(n).is_some())
            .count()
    };
    if let Some(f) = l
        .fillet()
        .filter(|_| kind == CornerKind::Fillet && only.is_none())
    {
        return count(f.source(), &|n| f.corners().is_none_or(|c| c.contains(&n)));
    }
    let curve = curve_of(l);
    curve.as_ref().and_then(LoopData::native).map_or(0, |n| {
        count(n.contour(), &|n| only.is_none_or(|o| o.contains(&n)))
    })
}

/// `l` as a curve shape, when it is not a round one or a rectangle with round corners already: the nodes of a small round corner can
/// look like corners themselves.
fn curve_of(l: &LoopData) -> Option<LoopData> {
    if is_round(l) || corner_radius(l).is_some_and(|r| r > 0.) {
        return None;
    }
    l.curve_to_change()
}

/// The curve shape of `l`, and that with the corners `only` cut.
pub(super) fn cut(
    l: &LoopData,
    kind: CornerKind,
    size: f64,
    only: Option<&BTreeSet<u32>>,
) -> Option<(LoopData, Cornered)> {
    let curve = curve_of(l)?;
    let c = curve.native()?.contour();
    let chosen = |n: usize| only.is_none_or(|o| o.contains(&c.numbers().at(n)));
    let how = match kind {
        CornerKind::Fillet => CornerCut::Round,
        CornerKind::Chamfer => CornerCut::Bevel,
    };
    let made = c.with_corners(how, size, chosen)?;
    Some((curve, made))
}

#[cfg(test)]
mod tests;
