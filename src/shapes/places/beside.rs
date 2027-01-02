//! Places on an outline that was made beside the one they were on, as an offset is: what made it says which part of it lies beside which
//! ([`Sides`]), so none is looked for by where it lies.
use super::rounded::to_source;
use super::{far, nearest, point_at, Now, Place, REACH_MM};
use crate::curve::Sides;
use crate::model::LoopData;

/// The sides of an outline an edit just made, when it was made beside one other.
fn sides(l: &LoopData) -> Option<&Sides> {
    l.native()?.sides().filter(|s| s.sources.len() == 1)
}

/// Takes places of `old` to `new`, which was made beside it: where, and how far (mm) along `old` that is from the place.
fn way(old: &LoopData, new: &LoopData) -> Option<impl Fn(Place) -> Option<(Place, f64)>> {
    let (sides, made) = (sides(new)?.clone(), new.native()?.contour().clone());
    let on = to_source(old, &sides.sources[0])?;
    Some(move |place| {
        let place: Place = on(place)?;
        let source = &sides.sources[0];
        let seg = source.numbers().find(place.node, source.node_count());
        let seg = seg.filter(|k| *k < source.segs.len())?;
        let (at, off) = sides.place(&made, 0, source.at_share(seg, place.at))?;
        let now = Place::new(made.numbers().at(at.seg), made.share_at(at));
        Some((now, off))
    })
}

/// [`super::following`] for an outline made beside `old`. A corner between two sides that are shorter now has what was on their ends,
/// which at a square one is as much as the distance; what was farther from there is on a part that is gone.
pub(super) fn follow(old: &LoopData, new: &LoopData) -> Option<Box<dyn Fn(Place) -> Now>> {
    let most = sides(new)?.by + REACH_MM;
    let to = way(old, new)?;
    Some(Box::new(move |place| match to(place) {
        Some((now, off)) if off <= most => Now::At(now),
        Some((now, _)) => Now::Moved(now),
        None => Now::Gone,
    }))
}

/// Which of `all`, the outlines made beside `old` at the distance `by` (mm), has the place `place` of it, and where. Of several, one that
/// has nothing there does not take it; a polyline, which does not say what it was made beside, never does.
pub(crate) fn among(
    old: &LoopData,
    all: &[&LoopData],
    by: f64,
    place: Place,
) -> Option<(usize, Place)> {
    let most = by + REACH_MM;
    let p = point_at(old, &place)?.0;
    let one = |(k, l): (usize, &&LoopData)| {
        let on = match way(old, l) {
            Some(to) => {
                let (now, off) = to(place)?;
                (now, off, all.len() == 1)
            }
            None => {
                let now = nearest(l, p)?;
                (now, far(point_at(l, &now)?.0, p), false)
            }
        };
        let (now, off, any) = on;
        (any || off <= most).then_some((k, now, off))
    };
    let near = all.iter().enumerate().filter_map(one);
    near.min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(k, now, _)| (k, now))
}
