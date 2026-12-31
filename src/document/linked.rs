//! The step a change of the drawing takes for the linked features that follow it.
use super::derive_changes;
use super::edit::Change;
use crate::model::ProjectData;
use crate::shapes;

/// The typed changes that bring the results of the linked features (`shapes::linked`) up to date with `data`: empty when
/// there is no linked feature or every result already follows its sources. The refresh runs on a private copy, which never
/// reaches the journal; a refused refresh refuses the edit it follows ([`super::edit::EditError::FollowUp`]), so every state an edit
/// leaves has its results up to date. `frame`: of the open gesture.
pub(super) fn linked_changes(
    data: &ProjectData,
    memo: &mut shapes::linked::Memo,
    frame: bool,
) -> Vec<Change> {
    #[cfg(test)]
    if super::tests::fail_linked_refresh() {
        // a refresh the journal refuses: the result names a shape that does not exist
        return vec![Change::Shape(super::edit::ListEdit::Remove {
            id: crate::ids::ObjectId::from_wire(999_999_999),
        })];
    }
    if !shapes::linked::any(data) && !(frame && memo.took()) {
        return Vec::new();
    }
    let mut refreshed = data.clone();
    if frame {
        memo.give_back(&mut refreshed);
    }
    shapes::linked::refresh_with(&mut refreshed, memo);
    derive_changes(data, &refreshed)
}
