//! History labels for typed batches. `changes::label` names a step by comparing the project before and after it; a typed step
//! has only the state after it and its inverse. Rather than rebuilding the whole earlier project, this compares two small
//! projections: the shapes the step touched, with every shape of the same text or user group (`selection::unit_of` names a
//! shape by its unit), and full copies of the small collections. Shapes the step did not touch are equal on both sides, so
//! leaving them out of both changes nothing `changes::label` reports.

use std::collections::{BTreeMap, BTreeSet};

use super::edit::{self, Change, ListEdit};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};

/// The label `changes::label` gives the step whose inverse is `inverse`, `after` being the project after it.
pub(crate) fn of(after: &ProjectData, inverse: &[Change]) -> String {
    // the value of each touched shape before the step: `None` for one the step added
    let mut before: BTreeMap<ObjectId, Option<&LoopData>> = BTreeMap::new();
    // ordered sets: each is probed once per shape of the project, and is small
    let mut touched = BTreeSet::new();
    for change in inverse {
        if let Change::Shape(e) = change {
            match e {
                ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. } => {
                    touched.insert(value.id);
                    before.insert(value.id, Some(value));
                }
                ListEdit::Remove { id } => {
                    touched.insert(*id);
                    before.insert(*id, None);
                }
                ListEdit::Move { id, .. } => {
                    touched.insert(*id);
                }
            }
        }
    }
    let (mut grp, mut ug) = (BTreeSet::new(), BTreeSet::new());
    let mut note = |l: &LoopData| {
        grp.extend(l.grp);
        ug.extend(l.ug);
    };
    for l in after.loops.iter().filter(|l| touched.contains(&l.id)) {
        note(l);
    }
    for l in before.values().flatten() {
        note(l);
    }
    let keep = |l: &&LoopData| {
        touched.contains(&l.id)
            || l.grp.is_some_and(|g| grp.contains(&g))
            || l.ug.is_some_and(|g| ug.contains(&g))
    };
    let a = projection(after, after.loops.iter().filter(keep).cloned().collect());
    let mut b = a.clone();
    for (id, value) in before {
        match value {
            Some(v) => match b.loops.iter_mut().find(|l| l.id == id) {
                Some(slot) => *slot = v.clone(),
                None => b.loops.push(v.clone()),
            },
            None => b.loops.retain(|l| l.id != id),
        }
    }
    let rest = inverse
        .iter()
        .filter(|c| !matches!(c, Change::Shape(_)))
        .cloned();
    // The inverse applied to the real project; on the projection only its non-shape part is replayed, which cannot fail
    // for want of a shape. Should it fail anyway, the label is named from the shapes alone.
    if edit::apply_unchecked(&mut b, rest).is_err() {
        b.ops.clone_from(&a.ops);
    }
    crate::changes::label(&b, &a)
}

/// `d` with `loops` in place of its shapes; every other field copied.
fn projection(d: &ProjectData, loops: Vec<LoopData>) -> ProjectData {
    let ProjectData {
        loops: _,
        groups,
        layers,
        active_layer,
        arrays,
        parts,
        instances,
        cut_order,
        stock,
        job,
        machine,
        ops,
        tools,
        clamps,
        sheets,
        backdrop,
        relief,
        notes,
        act,
        hidden_ops,
        sid,
        oid,
    } = d;
    ProjectData {
        loops,
        groups: groups.clone(),
        layers: layers.clone(),
        active_layer: *active_layer,
        arrays: arrays.clone(),
        parts: parts.clone(),
        instances: instances.clone(),
        cut_order: cut_order.clone(),
        stock: stock.clone(),
        job: job.clone(),
        machine: machine.clone(),
        ops: ops.clone(),
        tools: tools.clone(),
        clamps: clamps.clone(),
        sheets: sheets.clone(),
        backdrop: backdrop.clone(),
        relief: relief.clone(),
        notes: notes.clone(),
        act: *act,
        hidden_ops: hidden_ops.clone(),
        sid: *sid,
        oid: *oid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::derive;
    use crate::shapes;

    fn project() -> ProjectData {
        let mut d = shapes::blank_project().data;
        d.loops = (1..=4)
            .map(|i| {
                let mut l = shapes::new_circle([i as f64 * 20.0, 0.0], 5.0, None);
                l.id = ObjectId::from_wire(i);
                l.ug = (i <= 2).then_some(7);
                l
            })
            .collect();
        d.loops[3].name = "Knob".into();
        d.sid = 4;
        d
    }

    /// The projection names every step exactly as the full comparison does.
    #[test]
    fn the_projection_gives_the_full_label() {
        type Edit = (&'static str, fn(&mut ProjectData));
        let edits: Vec<Edit> = vec![
            ("move a grouped shape", |d| {
                shapes::translate(&mut d.loops[0], 3.0, 0.0)
            }),
            ("move the whole group", |d| {
                for l in &mut d.loops[..2] {
                    shapes::translate(l, 0.0, 2.0);
                }
            }),
            ("remove a named shape", |d| {
                d.loops.remove(3);
            }),
            ("add a shape", |d| {
                let mut l = shapes::new_rect([0.0, 0.0], [5.0, 5.0], 0.0, None);
                l.id = ObjectId::from_wire(5);
                d.loops.push(l);
                d.sid = 5;
            }),
            ("reorder and resize", |d| {
                d.loops.swap(2, 3);
                shapes::translate(&mut d.loops[2], 1.0, 1.0);
            }),
            ("stock", |d| d.stock.w += 5.0),
        ];
        for (name, f) in edits {
            let before = project();
            let mut after = before.clone();
            f(&mut after);
            let inverse = derive::changes(&after, &before);
            assert_eq!(
                of(&after, &inverse),
                crate::changes::label(&before, &after),
                "{name}"
            );
        }
    }
}
