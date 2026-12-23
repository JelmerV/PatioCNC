//! Compact gesture inverses while retaining the order of positional edits.

use std::mem::discriminant;

use super::{Change, ListEdit};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Insert(u64),
    Remove(u64),
    Replace(u64),
    Move(u64),
}

fn action<Id: Copy, T>(
    edit: &ListEdit<Id, T>,
    key: impl Fn(Id) -> u64,
    id_of: impl Fn(&T) -> Id,
) -> Action {
    match edit {
        ListEdit::Insert { value, .. } => Action::Insert(key(id_of(value))),
        ListEdit::Remove { id } => Action::Remove(key(*id)),
        ListEdit::Replace { id, .. } => Action::Replace(key(*id)),
        ListEdit::Move { id, .. } => Action::Move(key(*id)),
    }
}

fn list_action(change: &Change) -> Option<Action> {
    Some(match change {
        Change::Shape(edit) => action(edit, |id| id.get(), |shape| shape.id),
        Change::Part(edit) => action(edit, |id| id.get(), |part| part.id),
        Change::Instance(edit) => action(edit, |id| id.get(), |instance| instance.id),
        Change::Sheet(edit) => action(edit, |id| id.get(), |sheet| sheet.id),
        Change::Layer(edit) => action(edit, |id| id.get() as u64, |layer| layer.id),
        Change::Group(edit) => action(edit, |id| id as u64, |group| group.id),
        Change::Array(edit) => action(edit, |id| id as u64, |array| array.id),
        Change::Operation(edit) => action(edit, |id| id.get() as u64, |op| op.id),
        Change::SetActiveLayer(_)
        | Change::SetCutOrder(_)
        | Change::SetBackdrop(_)
        | Change::SetRelief(_)
        | Change::SetStock(_)
        | Change::SetJob(_)
        | Change::SetMachine(_)
        | Change::SetTools(_)
        | Change::SetClamps(_)
        | Change::SetNotes(_)
        | Change::SetActiveOperation(_)
        | Change::SetHiddenOperations(_)
        | Change::SetShapeCounter(_)
        | Change::SetOpCounter(_) => return None,
    })
}

/// The newest inverses are applied first, so store them in reverse application
/// order. A value change can cross position changes, but a position change can
/// only coalesce before another structural change in the same list intervenes.
pub(crate) fn prepend_inverse(stored: &mut Vec<Change>, inverse: Vec<Change>) {
    for change in inverse.into_iter().rev() {
        let field = discriminant(&change);
        let mut same_field = stored
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, earlier)| discriminant(*earlier) == field);
        match list_action(&change) {
            None if same_field.next().is_some() => continue,
            Some(Action::Replace(id)) => {
                let previous = same_field
                    .filter_map(|(_, earlier)| list_action(earlier))
                    .find(|step| {
                        matches!(*step, Action::Replace(key) | Action::Remove(key) | Action::Insert(key) if key == id)
                    });
                // An earlier replacement has the original value. An earlier
                // removal already erases the item introduced during this gesture.
                if matches!(previous, Some(Action::Replace(_) | Action::Remove(_))) {
                    continue;
                }
            }
            Some(next @ (Action::Move(_) | Action::Insert(_))) => {
                let previous = same_field
                    .filter_map(|(index, earlier)| Some((index, list_action(earlier)?)))
                    .find(|(_, step)| !matches!(step, Action::Replace(_)));
                if let Some((index, step)) = previous {
                    if step == next && matches!(next, Action::Move(_)) {
                        continue;
                    }
                    if matches!((step, next), (Action::Remove(a), Action::Insert(b)) if a == b) {
                        stored.remove(index);
                        continue;
                    }
                }
            }
            _ => {}
        }
        stored.push(change);
    }
}
