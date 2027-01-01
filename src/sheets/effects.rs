//! What a change to the sheets did to what is cut, so the command that made it can say so.
use std::collections::BTreeMap;

use super::{all, Places};
use crate::i18n::{tr, tr_n};
use crate::ids::{ObjectId, OperationId};
use crate::model::ProjectData;
use crate::opkind::OpKind;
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
    /// The relief lay on none of several sheets and is carved from one now.
    pub relief_started: bool,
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

/// That a sheet of `d` with a new size takes in `n` objects that were not cut, and the relief (`relief`) when something carves it.
pub fn taken_in(d: &ProjectData, n: usize, relief: bool) -> Option<String> {
    let objects = (n > 0).then(|| {
        tr_n(
            n as u64,
            "{n} object that lay beside the sheets is now cut from this sheet.",
            "{n} objects that lay beside the sheets are now cut from this sheet.",
        )
    });
    let mut on = (d.ops.iter().map(|o| o.p.kind)).filter(|k| super::jobs::reads_relief(*k));
    let relief = on.next().filter(|_| relief).map(|k| {
        match k.is_photo() && on.all(OpKind::is_photo) {
            true => tr("The picture that lay beside the sheets is now carved from this sheet."),
            false => tr("The relief that lay beside the sheets is now carved from this sheet."),
        }
        .to_owned()
    });
    let all: Vec<String> = objects.into_iter().chain(relief).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

/// What the step from `before` to `after` changed in what is cut, when it made the second sheet: from then on that takes lying on one.
pub fn second_sheet(before: &ProjectData, after: &ProjectData) -> Option<Effects> {
    (!super::several(before) && super::several(after))
        .then(|| Standings::of(before).effects(&Standings::of(after), Some))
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
            (Some(None), Some(Some(_))) => (e.relief_started, e.relief_shifted) = (true, true),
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

/// What each sheet is cut into: the last check of a change to one sheet, which must leave the others alone.
pub(crate) struct Cuts {
    /// By the operations that cut them, the boxes of the shapes from the sheet's corner, µm, from left to right.
    shapes: BTreeMap<ObjectId, BTreeMap<Vec<OperationId>, Vec<[i64; 4]>>>,
    /// The sheet of the relief, and its place from the corner.
    relief: Option<Place>,
}

/// How far a turned shape may come to lie from its place by rounding, µm.
const NEAR: i64 = 3;

impl Cuts {
    pub(crate) fn of(d: &ProjectData) -> Self {
        let (places, sheets) = (Places::new(d), all(d));
        let mut shapes: BTreeMap<_, BTreeMap<_, Vec<_>>> =
            sheets.iter().map(|s| (s.id, BTreeMap::new())).collect();
        for l in crate::expand::cutting(d)
            .loops
            .iter()
            .filter(|l| !l.ops.is_empty())
        {
            let on = shapes::bbox(l).and_then(|b| Some((b, sheets.get(places.of(b)?)?)));
            let Some((b, s)) = on else { continue };
            let mut ops = l.ops.clone();
            ops.sort_unstable();
            let own = shapes.entry(s.id).or_default().entry(ops).or_default();
            own.push([b[0] - s.x, b[1] - s.y, b[2] - s.x, b[3] - s.y].map(to_i));
        }
        for v in shapes.values_mut().flat_map(|s| s.values_mut()) {
            v.sort_unstable();
        }
        Self {
            shapes,
            relief: Standings::of(d).relief.flatten(),
        }
    }

    /// Whether each sheet that was there, but for `changed`, is cut as it was.
    pub(crate) fn kept(&self, after: &Self, changed: Option<ObjectId>) -> bool {
        let others = |p: &&Place| Some(p.0) != changed;
        let near = |a: i64, b: i64| (a - b).abs() <= NEAR;
        let relief = match (
            self.relief.as_ref().filter(others),
            after.relief.as_ref().filter(others),
        ) {
            (Some(a), Some(b)) => a.0 == b.0 && near(a.1[0], b.1[0]) && near(a.1[1], b.1[1]),
            // a new sheet is no other
            (None, Some(b)) => !self.shapes.contains_key(&b.0),
            (was, _) => was.is_none(),
        };
        relief
            && (self.shapes.iter().filter(|(id, _)| Some(**id) != changed)).all(|(id, was)| {
                after.shapes.get(id).is_some_and(|now| {
                    was.len() == now.len()
                        && (was.iter()).all(|(ops, a)| now.get(ops).is_some_and(|b| same(a, b)))
                })
            })
    }

    /// Whether all that was cut from sheet `id` still is, in its place; more may be.
    pub(crate) fn still_on(&self, id: ObjectId, after: &Self) -> bool {
        let on = |c: &Self| c.relief.filter(|p| p.0 == id);
        let relief = match (on(self), on(after)) {
            (Some(a), Some(b)) => (0..2).all(|i| (a.1[i] - b.1[i]).abs() <= NEAR),
            (was, _) => was.is_none(),
        };
        let now = after.shapes.get(&id);
        relief
            && (self.shapes.get(&id).into_iter().flatten())
                .all(|(ops, a)| now.and_then(|n| n.get(ops)).is_some_and(|b| within(a, b)))
    }
}

/// Whether two lists, each from left to right, hold the same boxes.
fn same(a: &[[i64; 4]], b: &[[i64; 4]]) -> bool {
    a.len() == b.len() && within(a, b)
}

/// Whether `b` has a box for each of `a`, both from left to right.
fn within(a: &[[i64; 4]], b: &[[i64; 4]]) -> bool {
    let mut used = vec![false; b.len()];
    let mut from = 0;
    a.iter().all(|p| {
        while b.get(from).is_some_and(|q| q[0] < p[0] - NEAR) {
            from += 1;
        }
        let reach = (from..b.len()).take_while(|j| b[*j][0] <= p[0] + NEAR);
        let found = (reach.filter(|j| !used[*j]))
            .find(|j| p.iter().zip(&b[*j]).all(|(p, q)| (p - q).abs() <= NEAR));
        found.map(|j| used[j] = true).is_some()
    })
}
