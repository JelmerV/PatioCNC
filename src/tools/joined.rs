//! The manual tabs and starts of the shapes a plan joins into ones it adds ([`Removed::Joined`]): the ids of these are known only when
//! they are in the drawing.
use super::Removed;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, ProjectData, TabPt};
use crate::shapes::keep::{Became, Succession};
use std::collections::HashMap;

/// The shapes that go, with their manual tabs.
pub(super) struct Joined {
    shapes: Vec<LoopData>,
    tabs: Vec<(OperationId, Vec<TabPt>)>,
}

impl Joined {
    pub(super) fn of(d: &ProjectData, gone: &HashMap<ObjectId, Removed>) -> Self {
        let is = |id: &ObjectId| gone.get(id) == Some(&Removed::Joined);
        let tabs = |o: &Operation| {
            let own = o.p.tab_pts.iter().flatten().filter(|t| is(&t.s));
            (o.id, own.copied().collect::<Vec<_>>())
        };
        Joined {
            shapes: d.loops.iter().filter(|l| is(&l.id)).cloned().collect(),
            tabs: (d.ops.iter().map(tabs))
                .filter(|t| !t.1.is_empty())
                .collect(),
        }
    }

    /// Puts the tabs and starts on the shapes from `start` on, which were made from the shapes `from`.
    pub(super) fn carry(self, d: &mut ProjectData, start: usize, from: &[&[ObjectId]]) {
        let mut became = Succession::default();
        for l in self.shapes {
            let new = d.loops[start..].iter().zip(from);
            let of_it = new.filter(|(_, from)| from.contains(&l.id));
            let pieces = of_it.map(|(new, _)| new.id).collect();
            became.say(l, Became::Pieces(pieces));
        }
        for (op, tabs) in self.tabs {
            if let Some(o) = d.ops.iter_mut().find(|o| o.id == op) {
                o.p.tab_pts.get_or_insert_default().extend(tabs);
            }
        }
        became.carry(d);
    }
}

/// A shape that became others beside it ([`super::PlanEdit::Beside`]): as it was, which of the added shapes are of it, and the distance.
pub(super) type Beside = (LoopData, std::ops::Range<usize>, f64);

/// Puts the tabs and starts of the shapes `all` on those beside them; the added shapes are those from `start` on.
pub(super) fn beside(d: &mut ProjectData, start: usize, all: Vec<Beside>) {
    let mut became = Succession::default();
    for (old, more, by) in all {
        let more = d.loops[start..][more].iter().map(|l| l.id);
        let ids = std::iter::once(old.id).chain(more).collect();
        became.say(old, Became::Beside(ids, by));
    }
    became.carry(d);
}
