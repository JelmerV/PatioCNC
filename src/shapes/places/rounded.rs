//! Places on an outline whose corners were cut and on the one it was made from. What made it says what each part of it is: what is left of
//! a side lies where it lay, and the two halves of a corner that was cut off are the halves of its arc. So a radius that is changed, or
//! corners that are picked or let go, take every place there and back, and none is looked for by where it lies. Rounded corners say it
//! as long as the shape has them ([`crate::model::Fillet`]), others while the edit is written ([`Route`]).
use super::{carried, following, same_edges, Now};
use crate::curve::{Along, Contour, Knots};
use crate::model::{Fillet, LoopData, Place};

/// An outline with cut corners, the one it was made from, and how the two go along with each other.
struct Rounded {
    source: Contour,
    made: Contour,
    knots: Knots,
    /// See [`crate::curve::Route`].
    near: bool,
}

impl Rounded {
    fn of(l: &LoopData) -> Option<Self> {
        let n = l.native()?;
        let made = n.contour().clone();
        let (source, knots, near) = match (l.fillet(), n.route()) {
            (Some(f), _) => (f.source().clone(), f.built_as(&made)?.knots, false),
            (None, Some(r)) => (r.source.clone(), r.knots.clone(), r.near),
            (None, None) => return None,
        };
        Some(Rounded {
            source,
            made,
            knots,
            near,
        })
    }

    /// Takes places of the outline it was made from to this one, or back when `back` is set.
    fn way(&self, back: bool) -> impl Fn(Place) -> Now + '_ {
        let way = self.knots.way([&self.source, &self.made], back);
        let (from, to) = match back {
            true => (&self.made, &self.source),
            false => (&self.source, &self.made),
        };
        move |place| {
            let seg = from.numbers().find(place.node, from.node_count());
            let Some(seg) = seg.filter(|k| *k < from.segs.len()) else {
                return Now::Gone;
            };
            let at = from.at_share(seg, place.at);
            let (at, gone): (Along, bool) = match self.near && !back {
                true => way.place_near(at),
                false => way.place(at),
            };
            let now = Place::new(to.numbers().at(at.seg), to.share_at(at));
            match gone {
                true => Now::Moved(now),
                false => Now::At(now),
            }
        }
    }
}

/// Takes places of `old` to `source`, when that is its outline, or the curve that an edit of it begins with.
pub(super) fn to_source(
    old: &LoopData,
    source: &Contour,
) -> Option<impl Fn(Place) -> Option<Place>> {
    let is = |l: &LoopData| {
        l.native().is_some_and(|n| {
            let c = n.contour();
            let (a, b) = (c.numbers(), source.numbers());
            let same = c.closed == source.closed && c.node_count() == source.node_count();
            same && a == b && a.same_outline(b) && !a.turned_from(b)
        })
    };
    let drawn = (!old.is_native()).then(|| carried::curve(old)).flatten();
    is(drawn.as_ref().unwrap_or(old)).then(|| {
        let old = old.clone();
        move |place| match &drawn {
            Some(curve) => carried::on_curve(&old, curve, place),
            None => Some(place),
        }
    })
}

/// `now`, and where `to` takes that.
fn then(now: Now, to: impl Fn(Place) -> Now) -> Now {
    match now {
        Now::At(p) => to(p),
        Now::Moved(p) => match to(p) {
            Now::At(p) => Now::Moved(p),
            other => other,
        },
        Now::Gone => Now::Gone,
    }
}

/// [`following`] for an edit that cut the corners of `old`, or cut them otherwise. None: it is no such edit.
pub(super) fn follow(old: &LoopData, new: &LoopData) -> Option<Box<dyn Fn(Place) -> Now>> {
    let to = Rounded::of(new)?;
    if let Some(on) = to_source(old, &to.source) {
        return Some(Box::new(move |place| {
            on(place).map_or(Now::Gone, |place| to.way(false)(place))
        }));
    }
    let source = new.fillet()?.shape()?;
    let from = Rounded::of(old).filter(|_| old.fillet().is_some());
    let from = from.filter(|from| to.source.numbers().same_outline(from.source.numbers()));
    let was = match &from {
        Some(_) => old.fillet()?.shape()?,
        None => old.clone(),
    };
    Some(Box::new(move |place| {
        let on = match &from {
            Some(from) => from.way(true)(place),
            None => Now::At(place),
        };
        let on = then(on, |place| match same_edges(&was, &source) {
            true => Now::At(place),
            false => following(&was, &source, |now| now(place)),
        });
        then(on, |place| to.way(false)(place))
    }))
}

impl Fillet {
    /// The outline it rounds, as a shape.
    fn shape(&self) -> Option<LoopData> {
        let mut l = LoopData::default();
        l.set_native(self.source().clone(), self.error_bound())
            .ok()?;
        Some(l)
    }
}
