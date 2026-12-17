//! What a new fitted set starts from. A shape that is a member of a fitted set was fitted already: its slots include the
//! clearance and its fingers have the stock's depth, so taking it as it is would make the fitted shape the "design as
//! drawn" and lose the drawing, the only copy of which is that set's record. So a shape of a set that is found where it
//! stands starts from the record's drawn shape, put where the set stands now; a shape that is in no set, or in a set that
//! was changed since it was fitted, is taken as it is.
use std::collections::BTreeMap;

use super::{params_of, stand, Frame};
use crate::fit_joints::Override;
use crate::model::{FitRecord, Generated, LoopData, ShapeGroup};

/// The start of a new fitted set.
#[derive(Clone, Debug, PartialEq)]
pub struct Seed {
    /// The design: each shape given, with its own data and the geometry it was drawn with.
    pub design: Vec<LoopData>,
    /// The per-feature settings of the fitted sets the shapes were in (by feature key; the first set's wins).
    pub overrides: BTreeMap<u64, Override>,
    /// How many of the shapes are members of a fitted set that was changed since it was fitted: taken as they are.
    pub changed: usize,
}

/// The drawn shape of member `l` in `rec`, where the set stands (`frame`).
fn drawn(l: &LoopData, rec: &FitRecord, frame: &Frame) -> Option<LoopData> {
    let s = rec.design.iter().find(|s| s.id == l.id)?;
    let d = LoopData {
        pts: s.pts.clone(),
        ..LoopData::default()
    };
    let square = frame.square();
    Some(LoopData {
        pts: frame.put(&d),
        rc: s.rc.filter(|_| square),
        el: s.el.filter(|_| square),
        cr: s.cr,
        fj: None,
        ..l.clone()
    })
}

/// The start of a fitted set made of `shapes` (closed shapes among `loops`, whose groups are `groups`).
pub fn seed(loops: &[LoopData], groups: &[ShapeGroup], shapes: &[&LoopData]) -> Seed {
    // each fitted set the shapes are in, found once: its record and where it stands
    let mut sets: BTreeMap<i64, Option<(&FitRecord, Frame)>> = BTreeMap::new();
    let mut out = Seed {
        design: Vec::with_capacity(shapes.len()),
        overrides: BTreeMap::new(),
        changed: 0,
    };
    for l in shapes {
        let set = l.grp.and_then(|key| {
            let g = groups.iter().find(|g| g.id == key)?;
            let Some(Generated::FitJoints(rec)) = &g.generated else {
                return None;
            };
            Some(
                *sets
                    .entry(key)
                    .or_insert_with(|| stand(loops, g, rec).ok().map(|(_, f)| (rec, f))),
            )
        });
        let from = match set {
            // in no fitted set
            None => None,
            Some(None) => {
                out.changed += 1;
                None
            }
            Some(Some((rec, frame))) => {
                for (k, o) in params_of(rec).overrides {
                    out.overrides.entry(k).or_insert(o);
                }
                drawn(l, rec, &frame)
            }
        };
        out.design.push(from.unwrap_or_else(|| LoopData {
            fj: None,
            ..(*l).clone()
        }));
    }
    out
}
