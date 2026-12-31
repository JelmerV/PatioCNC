//! The picked corners of a linked fillet: one that its source no longer has goes, and the fillet goes on with the others, or is a plain
//! outline when none is left (rule 3 of contract 7 in `docs/plans/all-curves.md`).
use super::numbered::Before;
use super::{Feature, Memo};
use crate::ids::ObjectId;
use crate::model::{ProjectData, ShapeGroup};
use std::collections::HashMap;

/// A linked feature: the definition that holds it, none for the drawing, and its group.
type Key = (ObjectId, i64);

/// The fillets that lost corners since the gesture began, as they were before it and as the last frame left them. A value is dragged or
/// typed through others, and only the one it ends at decides.
#[derive(Clone, Debug, Default)]
pub(super) struct Taken(HashMap<Key, (Feature, Option<Feature>)>);

impl Taken {
    pub(super) fn note(&mut self, key: Key, was: &Feature, left: Option<Feature>) {
        self.0.entry(key).or_insert_with(|| (was.clone(), None)).1 = left;
    }
}

impl Memo {
    /// A gesture begins.
    pub(crate) fn begin(&mut self) {
        self.taken = Taken::default();
    }

    /// Whether the open gesture took corners.
    pub(crate) fn took(&self) -> bool {
        !self.taken.0.is_empty()
    }

    /// Gives the fillets of `d` the corners back that the frames before took, for the refresh to look again.
    pub(crate) fn give_back(&mut self, d: &mut ProjectData) {
        for (key, (was, left)) in &self.taken.0 {
            let groups = match key.0.is_real() {
                true => (d.parts.iter_mut().find(|p| p.id == key.0)).map(|p| &mut p.groups),
                false => Some(&mut d.groups),
            };
            let group = groups.and_then(|g| g.iter_mut().find(|g| g.id == key.1));
            if let Some(g) = group.filter(|g| g.linked == *left) {
                g.linked = Some(was.clone());
                self.fewer.retain(|k| k != key);
            }
        }
    }
}

/// The fillet `f` with only the picked corners its source still has; none when it has them all. `was`: it before the edit.
pub(super) fn left(d: &ProjectData, f: &Feature, was: Option<&Before>) -> Option<Feature> {
    let Feature::Fillet {
        source,
        corners: Some(corners),
        ..
    } = f
    else {
        return None;
    };
    let l = d.loops.iter().find(|l| l.id == *source)?;
    // An outline that was drawn anew has the same numbers for other nodes. (That of a feature is, and has them for the same ones.)
    let made = |g: &ShapeGroup| Some(g.id) == l.grp && g.linked.is_some();
    let was = was.and_then(|w| w.of.as_ref()).filter(|w| w.1 == *f);
    let anew =
        was.is_some_and(|w| !l.numbers().same_outline(w.0.numbers())) && !d.groups.iter().any(made);
    let there = |n: &u32| !anew && !crate::shapes::places::points_of(l, [*n]).is_empty();
    if corners.iter().all(there) {
        return None;
    }
    let mut left = f.clone();
    if let Feature::Fillet {
        corners: Some(c), ..
    } = &mut left
    {
        c.retain(there);
    }
    Some(left)
}
