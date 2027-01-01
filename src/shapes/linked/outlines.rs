//! The outlines a linked feature makes, and whether those on the drawing are the same. A fillet makes a curve: the exact one, known by
//! its nodes and segments. The other features make points on the 1/1000 mm grid.
use super::{placed, Feature, Frame};
use crate::clip::Path;
use crate::curve::{dist, seg_eval, Contour, Numbers};
use crate::i18n::tr;
use crate::ids::ObjectId;
use crate::model::{LoopData, Points, ProjectData};
use crate::shapes::{corners_to_cut, round_corners_at, CornerKind, S};
use std::collections::BTreeSet;

/// How far (mm) two curves made of the same numbers by another way may lie apart: the source moved and made again, or the result moved.
const HAIR_MM: f64 = 1e-6;

/// The outline of the points `path`, and nothing else.
pub(super) fn bare(path: Path) -> LoopData {
    LoopData {
        c: 1,
        pts: Points::new(path.into_iter().flatten().collect()),
        ..LoopData::default()
    }
}

/// The outline of the source `source` with its corners `corners` rounded, or all of them.
pub(super) fn fillet(
    d: &ProjectData,
    source: ObjectId,
    radius_mm: f64,
    corners: Option<&BTreeSet<u32>>,
) -> Result<LoopData, &'static str> {
    let mut outlines = (d.loops.iter()).filter(|l| source.is_real() && l.id == source);
    let l = outlines
        .next()
        .filter(|l| l.closed() && l.pt.is_none() && l.pts.len().is_multiple_of(2))
        .ok_or_else(|| tr("The fillet source needs a closed outline."))?;
    if outlines.next().is_some() {
        return Err(tr("The fillet source needs a closed outline."));
    }
    if !radius_mm.is_finite() || !(0.001..=1_000_000.0).contains(&radius_mm) {
        return Err(tr("The fillet radius is out of range."));
    }
    let all = corners_to_cut(l, CornerKind::Fillet, corners);
    let (l, done, limited) = round_corners_at(l, CornerKind::Fillet, radius_mm, corners)
        .ok_or_else(|| tr("The selected corners can no longer be rounded."))?;
    if done == 0 {
        return Err(tr("The fillet source has no sharp corner to round."));
    }
    if limited != 0 || done != all || corners.is_some_and(|c| c.len() != done) {
        return Err(tr(
            "A selected corner is missing or the fillet radius no longer fits.",
        ));
    }
    let n = l
        .native()
        .ok_or_else(|| tr("The fillet source needs a closed outline."))?;
    // the feature holds what it was made with, and the numbers of its nodes are its own
    let mut c = n.contour().clone();
    c.renumber(Numbers::default());
    let mut out = LoopData::default();
    out.set_native(c, n.error_bound())
        .map_err(|_| tr("The fillet radius is out of range."))?;
    Ok(out)
}

/// Whether `l` is the outline `made`, each point or node at most `off` (1/1000 mm) away. None: nothing may be different.
fn same(made: &LoopData, l: &LoopData, off: Option<i64>) -> bool {
    let plain = l.closed()
        && l.pt.is_none()
        && l.cr.is_none()
        && l.el.is_none()
        && l.rc.is_none()
        && l.fj.is_none();
    if !plain {
        return false;
    }
    if let Some(m) = made.native() {
        let most = off.unwrap_or(0) as f64 / S + HAIR_MM;
        return (l.native()).is_some_and(|n| same_curve(m.contour(), n.contour(), most));
    }
    let off = off.unwrap_or(0);
    l.pts.len() == made.pts.len()
        && (l.pts.iter().zip(&made.pts)).all(|(a, b)| (a - b).abs() <= off)
}

/// Whether two closed curves have the same segments, wherever they begin: one that was turned round begins at the other end of the arc
/// it began with.
fn same_curve(a: &Contour, b: &Contour, off: f64) -> bool {
    let n = a.segs.len();
    if n != b.segs.len() || a.closed != b.closed {
        return false;
    }
    let first = a.node(0);
    (0..n)
        .filter(|&k| (first.zip(b.node(k))).is_some_and(|(p, q)| dist(p, q) <= off))
        .any(|k| {
            (0..n).all(|i| {
                let j = (i + k) % n;
                let point = |c: &Contour, i: usize, u: f64| seg_eval(c.seg_from(i), &c.segs[i], u);
                let at = |u: f64| dist(point(a, i, u), point(b, j, u)) <= off;
                [0.25, 0.5, 0.75, 1.0].into_iter().all(at)
            })
        })
}

/// Whether `shapes` are the outlines `made`, in their order.
pub(super) fn matches<'a>(
    made: &[LoopData],
    mut shapes: impl Iterator<Item = &'a LoopData>,
    off: Option<i64>,
) -> bool {
    (made.iter()).all(|m| shapes.next().is_some_and(|l| same(m, l, off))) && shapes.next().is_none()
}

/// Whether the outlines `shapes` are the outlines `made` that the feature `f` makes: up to `off` point for point, or for a plug that
/// came out of a turned group up to its own rounding. None: nothing may be different.
pub(super) fn up_to_date<'a>(
    f: &Feature,
    made: &[LoopData],
    shapes: impl Iterator<Item = &'a LoopData> + Clone,
    off: Option<i64>,
) -> bool {
    if off.is_none() || !placed::is_placed(f) {
        return matches(made, shapes, off);
    }
    let paths = |of: &[LoopData]| -> Vec<Path> { of.iter().map(LoopData::path).collect() };
    let own: Vec<LoopData> = shapes.clone().map(|l| bare(l.path())).collect();
    matches(&own, shapes, None) && placed::same_outlines(&paths(made), &paths(&own))
}

impl Feature {
    /// The outlines the feature has now, from the sources on the drawing of `d`.
    pub fn contours(&self, d: &ProjectData) -> Result<Vec<Path>, &'static str> {
        Ok(self.made(d)?.iter().map(LoopData::path).collect())
    }

    /// [`Feature::contours`] as shapes, which for a fillet are curves.
    pub(super) fn made(&self, d: &ProjectData) -> Result<Vec<LoopData>, &'static str> {
        let opened = d.opened.as_ref().map(|o| &o.at);
        match (self, opened.filter(|i| i.mirror || i.rot_deg != 0.0)) {
            (Self::Tile { .. }, Some(at)) => super::scope::in_opened(self, d, at),
            _ => self.made_at(d, &Frame::Drawing),
        }
    }

    /// [`Feature::made`] with where the drawing of `d` is placed: a plug put on a sheet stays in its place there,
    /// however its group is placed.
    pub(super) fn made_at(
        &self,
        d: &ProjectData,
        frame: &Frame,
    ) -> Result<Vec<LoopData>, &'static str> {
        match self {
            Self::Fillet {
                source,
                radius_mm,
                corners,
            } => Ok(vec![fillet(d, *source, *radius_mm, corners.as_ref())?]),
            _ => Ok(self.paths_at(d, frame)?.into_iter().map(bare).collect()),
        }
    }
}
