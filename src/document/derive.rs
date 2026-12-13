//! The private delta adapter of the writer migration (editing plan, "Coexistence during migration"): a writer that still
//! mutates a transient copy of the project through [`super::Document::edit`] or [`super::Document::edit_continuous`] has its
//! effect turned into typed [`Change`]s by comparing the state before and after it. Only the derived inverse is retained by the
//! history; the `before` clone is dropped once the step is recorded.
//!
//! Collections are matched by their stable ids, so a shape that moved in its list is a `Move`, not a remove and an insert. The
//! result applies in order to `before` and gives `after` exactly (`tests` checks this for every field).

use std::collections::HashMap;
use std::hash::Hash;

use super::edit::{Change, ListEdit};
use super::Changed;
use crate::model::ProjectData;

/// The changes that turn `before` into `after`, in an order [`super::edit::apply`] accepts. Empty when they are equal.
pub(crate) fn changes(before: &ProjectData, after: &ProjectData) -> Vec<Change> {
    // Every field is named, so a new persisted field does not compile until the adapter covers it.
    let ProjectData {
        loops,
        groups,
        layers,
        active_layer,
        arrays,
        parts,
        instances,
        stock,
        job,
        machine,
        ops,
        tools,
        clamps,
        backdrop,
        relief,
        notes,
        act,
        hidden_ops,
        sid,
        oid,
    } = after;
    let b = before;
    let mut out = Vec::new();
    list(&b.loops, loops, |s| s.id, &mut out, Change::Shape);
    list(&b.groups, groups, |g| g.id, &mut out, Change::Group);
    list(&b.layers, layers, |l| l.id, &mut out, Change::Layer);
    if b.active_layer != *active_layer {
        out.push(Change::SetActiveLayer(*active_layer));
    }
    list(&b.arrays, arrays, |a| a.id, &mut out, Change::Array);
    list(&b.parts, parts, |p| p.id, &mut out, Change::Part);
    list(
        &b.instances,
        instances,
        |i| i.id,
        &mut out,
        Change::Instance,
    );
    if b.backdrop != *backdrop {
        out.push(Change::SetBackdrop(backdrop.clone()));
    }
    if b.relief != *relief {
        out.push(Change::SetRelief(relief.clone()));
    }
    if b.stock != *stock {
        out.push(Change::SetStock(stock.clone()));
    }
    if b.job != *job {
        out.push(Change::SetJob(job.clone()));
    }
    if b.machine != *machine {
        out.push(Change::SetMachine(Box::new(machine.clone())));
    }
    list(
        &b.ops,
        ops,
        |o| o.id,
        &mut out,
        |e| Change::Operation(Box::new(e)),
    );
    if b.tools != *tools {
        out.push(Change::SetTools(tools.clone()));
    }
    if b.clamps != *clamps {
        out.push(Change::SetClamps(clamps.clone()));
    }
    if b.notes != *notes {
        out.push(Change::SetNotes(notes.clone()));
    }
    if b.act != *act {
        out.push(Change::SetActiveOperation(*act));
    }
    if b.hidden_ops != *hidden_ops {
        out.push(Change::SetHiddenOperations(hidden_ops.clone()));
    }
    if b.sid != *sid {
        out.push(Change::SetShapeCounter(*sid));
    }
    if b.oid != *oid {
        out.push(Change::SetOpCounter(*oid));
    }
    out
}

/// Which history part a batch touches. View fields and id counters are in neither.
pub(crate) fn changed(changes: &[Change]) -> Changed {
    let mut c = Changed::default();
    for change in changes {
        match change {
            Change::Shape(_)
            | Change::Group(_)
            | Change::Layer(_)
            | Change::SetActiveLayer(_)
            | Change::Array(_)
            | Change::Part(_)
            | Change::Instance(_)
            | Change::SetBackdrop(_)
            | Change::SetRelief(_) => c.drawing = true,
            Change::SetStock(_)
            | Change::SetJob(_)
            | Change::SetMachine(_)
            | Change::Operation(_)
            | Change::SetTools(_)
            | Change::SetClamps(_)
            | Change::SetNotes(_) => c.rest = true,
            Change::SetActiveOperation(_)
            | Change::SetHiddenOperations(_)
            | Change::SetShapeCounter(_)
            | Change::SetOpCounter(_) => {}
        }
    }
    c
}

/// The list edits that turn `before` into `after`: removals, then replacements, then inserts and moves walking `after` from
/// the front. Ids are expected to be unique within each list (the import boundary and the typed engine both require it).
pub(super) fn list<Id, T>(
    before: &[T],
    after: &[T],
    key: impl Fn(&T) -> Id,
    out: &mut Vec<Change>,
    wrap: impl Fn(ListEdit<Id, T>) -> Change,
) where
    Id: Copy + Eq + Hash,
    T: Clone + PartialEq,
{
    // The common case: the same items in the same order, some of them changed.
    if before.len() == after.len() && before.iter().zip(after).all(|(b, a)| key(b) == key(a)) {
        for (b, a) in before.iter().zip(after) {
            if b != a {
                out.push(wrap(ListEdit::Replace {
                    id: key(a),
                    value: a.clone(),
                }));
            }
        }
        return;
    }
    let in_after: HashMap<Id, usize> = after.iter().enumerate().map(|(i, t)| (key(t), i)).collect();
    let in_before: HashMap<Id, usize> = before
        .iter()
        .enumerate()
        .map(|(i, t)| (key(t), i))
        .collect();
    let mut order = Vec::with_capacity(before.len());
    for item in before {
        let id = key(item);
        if in_after.contains_key(&id) {
            order.push(id);
        } else {
            out.push(wrap(ListEdit::Remove { id }));
        }
    }
    for item in after {
        let id = key(item);
        if let Some(&i) = in_before.get(&id) {
            if before[i] != *item {
                out.push(wrap(ListEdit::Replace {
                    id,
                    value: item.clone(),
                }));
            }
        }
    }
    for (to, item) in after.iter().enumerate() {
        let id = key(item);
        if order.get(to) == Some(&id) {
            continue;
        }
        if in_before.contains_key(&id) {
            if let Some(from) = order.iter().position(|x| *x == id) {
                order.remove(from);
                order.insert(to, id);
                out.push(wrap(ListEdit::Move { id, to }));
            }
        } else {
            order.insert(to, id);
            out.push(wrap(ListEdit::Insert {
                at: to,
                value: item.clone(),
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::edit;
    use crate::ids::{ObjectId, OperationId};
    use crate::model::Operation;
    use crate::shapes;

    fn project() -> ProjectData {
        let mut d = shapes::blank_project().data;
        d.loops = (1..=5)
            .map(|i| {
                let mut l = shapes::new_circle([i as f64 * 10.0, 0.0], 2.0, None);
                l.id = ObjectId::from_wire(i);
                l
            })
            .collect();
        d.sid = 5;
        d
    }

    fn round_trip(before: &ProjectData, after: &ProjectData) {
        let forward = changes(before, after);
        let mut d = before.clone();
        edit::apply(&mut d, forward).expect("forward applies");
        assert_eq!(&d, after);
        let back = changes(after, before);
        edit::apply(&mut d, back).expect("inverse applies");
        assert_eq!(&d, before);
    }

    #[test]
    fn equal_projects_have_no_changes() {
        let d = project();
        assert!(changes(&d, &d).is_empty());
    }

    #[test]
    fn list_edits_round_trip_in_every_shape() {
        let b = project();
        let mut a = b.clone();
        a.loops.swap(0, 4);
        a.loops.remove(2);
        let mut n = shapes::new_circle([0.0, 30.0], 1.0, None);
        n.id = ObjectId::from_wire(6);
        a.loops.insert(1, n);
        a.loops[3].name = "moved".into();
        a.sid = 6;
        round_trip(&b, &a);

        let mut r = b.clone();
        r.loops.reverse();
        round_trip(&b, &r);
    }

    #[test]
    fn scalar_and_operation_changes_round_trip_and_classify() {
        let b = project();
        let mut a = b.clone();
        a.stock.w += 1.0;
        a.notes = "n".into();
        let p = shapes::default_op_params(&a.tools[0].id);
        a.ops.push(Operation {
            id: OperationId::from_wire(1).expect("non-zero"),
            name: String::new(),
            p,
        });
        a.oid = 1;
        a.act = OperationId::from_wire(1);
        round_trip(&b, &a);
        let c = changed(&changes(&b, &a));
        assert!(c.rest && !c.drawing);
        let mut m = b.clone();
        m.loops[0].pts[0] += 1000;
        assert_eq!(
            changed(&changes(&b, &m)),
            Changed {
                drawing: true,
                rest: false
            }
        );
    }
}
