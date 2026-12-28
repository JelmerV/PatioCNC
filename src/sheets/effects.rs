//! What a change to the sheets did to what is cut, so the command that made it can say so.
use std::collections::BTreeMap;

use super::{all, Places};
use crate::ids::ObjectId;
use crate::model::ProjectData;
use crate::selection::Selection;
use crate::shapes::{self, to_i};

/// The drawn shapes and placed groups for which a change to the sheets changed what is cut. Only what has an operation counts. An array
/// or group is named when any shape of it is concerned. What the linked features and generated sets redraw after the command is not in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Effects {
    /// Was cut from a sheet and now lies on none.
    pub stopped: Selection,
    /// Lay on no sheet and is cut now.
    pub started: Selection,
    /// Is cut from another sheet, or from another place on its sheet.
    pub shifted: Selection,
    /// The relief was carved from a sheet and now lies on none.
    pub relief_stopped: bool,
    /// The relief is carved from another sheet or place than before, or was not carved.
    pub relief_shifted: bool,
}

/// One cut shape: what a click on it selects, and its sheet's id with its place from the sheet's corner (µm).
type Standing = (ObjectId, Option<Place>);
type Place = (ObjectId, [i64; 2]);

/// What has an operation and lies on none of several sheets, so it is not cut: what a click selects, with the box of what of it is not.
pub fn waiting(d: &ProjectData) -> Vec<(ObjectId, [f64; 4])> {
    if !super::several(d) {
        return vec![];
    }
    let places = Places::new(d);
    let x = crate::expand::for_cutting(d);
    let mut out: BTreeMap<ObjectId, [f64; 4]> = BTreeMap::new();
    for (l, from) in x.data.loops.iter().zip(&x.provenance) {
        let Some(b) = shapes::bbox(l).filter(|_| !l.ops.is_empty()) else {
            continue;
        };
        if places.of(b).is_none() {
            let who = out.entry(from.instance.unwrap_or(from.shape)).or_insert(b);
            *who = super::layout::join(*who, b);
        }
    }
    out.into_iter().collect()
}

/// Where everything that has an operation stands.
pub(crate) struct Standings {
    shapes: BTreeMap<ObjectId, Standing>,
    /// Of the relief, when there is one.
    relief: Option<Option<Place>>,
}

impl Standings {
    pub(crate) fn of(d: &ProjectData) -> Self {
        let places = Places::new(d);
        let sheets = all(d);
        let x = crate::expand::for_cutting(d);
        let standing = |b: [f64; 4]| {
            places.of(b).map(|k| {
                let s = &sheets[k];
                (s.id, [to_i(b[0] - s.x), to_i(b[1] - s.y)])
            })
        };
        let shapes = (x.data.loops.iter().zip(&x.provenance))
            .filter(|(l, _)| !l.ops.is_empty())
            .filter_map(|(l, from)| {
                let at = standing(shapes::bbox(l)?);
                Some((l.id, (from.instance.unwrap_or(from.shape), at)))
            })
            .collect();
        let relief = d.relief.as_ref().map(|r| {
            let (w, h) = r.size();
            standing([r.x, r.y, r.x + w, r.y + h])
        });
        Self { shapes, relief }
    }

    /// What changed from `self` to `after`. `renamed` gives the id a sheet of before has after; `None` when it is gone.
    pub(crate) fn effects(
        &self,
        after: &Self,
        renamed: impl Fn(ObjectId) -> Option<ObjectId>,
    ) -> Effects {
        let moved =
            |(sheet, at): &Place, now: &Place| renamed(*sheet).map(|s| (s, *at)) != Some(*now);
        let mut e = Effects::default();
        match (&self.relief, &after.relief) {
            (Some(Some(_)), Some(None) | None) => e.relief_stopped = true,
            (Some(None), Some(Some(_))) => e.relief_shifted = true,
            (Some(Some(was)), Some(Some(now))) => e.relief_shifted = moved(was, now),
            _ => {}
        }
        for (id, (who, was)) in &self.shapes {
            let Some((_, is)) = after.shapes.get(id) else {
                continue;
            };
            match (was, is) {
                (Some(_), None) => e.stopped.insert(*who),
                (None, Some(_)) => e.started.insert(*who),
                (Some(was), Some(now)) if moved(was, now) => e.shifted.insert(*who),
                _ => continue,
            };
        }
        e
    }
}
