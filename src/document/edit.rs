//! Headless typed transactions over detached project data. The live Document continues to
//! use its existing edit entry points until the journal pilot.

use crate::backdrop::Backdrop;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{
    Clamp, GridArray, Job, Layer, LoopData, Machine, Operation, PartDef, PartInstance, ProjectData,
    Relief, ShapeGroup, Stock, Tool,
};

use super::Changed;

mod coalesce;
mod validate;

pub(crate) use coalesce::prepend_inverse;

/// An edit in an ordered collection addressed by stable identity. Positions are zero-based
/// in the staged collection. A move's position is the final index after removal.
#[derive(Clone, Debug)]
pub enum ListEdit<Id, T> {
    Insert { at: usize, value: T },
    Remove { id: Id },
    Replace { id: Id, value: T },
    Move { id: Id, to: usize },
}

#[derive(Debug, PartialEq, Eq)]
pub enum EditError {
    NoActiveGesture,
    InvalidId(&'static str),
    DuplicateId(&'static str),
    MissingId(&'static str),
    IdMismatch(&'static str),
    InvalidPosition { collection: &'static str, at: usize },
    InvalidReference(&'static str),
    InvalidShapeCounter,
}

/// The drawing/rest change and the inverse batch in application order.
/// A net no-op returns an empty inverse. View and counter changes can have a nonempty
/// inverse with neither history scope set.
#[derive(Debug)]
pub struct Applied {
    pub changed: Changed,
    pub inverse: Vec<Change>,
}

/// Tracks edits to one field without replacing it until the batch has passed validation.
/// Only touched fields are cloned and their original values stay available for comparison.
struct Slot<'a, T> {
    original: &'a mut T,
    staged: Option<T>,
}

impl<'a, T: PartialEq> Slot<'a, T> {
    fn new(original: &'a mut T) -> Self {
        Self {
            original,
            staged: None,
        }
    }

    fn get(&self) -> &T {
        self.staged.as_ref().unwrap_or(self.original)
    }

    fn changed(&self) -> bool {
        self.staged
            .as_ref()
            .is_some_and(|staged| staged != self.original)
    }

    fn commit(self, changed: bool) {
        if changed {
            if let Some(value) = self.staged {
                *self.original = value;
            }
        }
    }
}

impl<T: Clone> Slot<'_, T> {
    fn get_mut(&mut self) -> &mut T {
        self.staged.get_or_insert_with(|| self.original.clone())
    }

    fn replace(&mut self, value: T) -> T {
        self.staged
            .replace(value)
            .unwrap_or_else(|| self.original.clone())
    }
}

fn edit_list<Id: Copy + Eq, T>(
    items: &mut Vec<T>,
    edit: ListEdit<Id, T>,
    key: impl Fn(&T) -> Id,
    valid: impl Fn(Id) -> bool,
    collection: &'static str,
) -> Result<ListEdit<Id, T>, EditError> {
    let index = |id| {
        if !valid(id) {
            return Err(EditError::InvalidId(collection));
        }
        items
            .iter()
            .position(|item| key(item) == id)
            .ok_or(EditError::MissingId(collection))
    };
    Ok(match edit {
        ListEdit::Insert { at, value } => {
            let id = key(&value);
            if !valid(id) {
                return Err(EditError::InvalidId(collection));
            }
            if at > items.len() {
                return Err(EditError::InvalidPosition { collection, at });
            }
            if items.iter().any(|item| key(item) == id) {
                return Err(EditError::DuplicateId(collection));
            }
            items.insert(at, value);
            ListEdit::Remove { id }
        }
        ListEdit::Remove { id } => {
            let at = index(id)?;
            let value = items.remove(at);
            ListEdit::Insert { at, value }
        }
        ListEdit::Replace { id, value } => {
            let at = index(id)?;
            if key(&value) != id {
                return Err(EditError::IdMismatch(collection));
            }
            let value = std::mem::replace(&mut items[at], value);
            ListEdit::Replace { id, value }
        }
        ListEdit::Move { id, to } => {
            let from = index(id)?;
            if to >= items.len() {
                return Err(EditError::InvalidPosition { collection, at: to });
            }
            if from != to {
                let item = items.remove(from);
                items.insert(to, item);
            }
            ListEdit::Move { id, to: from }
        }
    })
}

// Declare the vocabulary and its field mapping in one place. The exhaustive ProjectData
// pattern makes new persisted fields an explicit choice for the edit engine.
macro_rules! project_changes {
    (
        drawing { $( $drawing:ident: $drawing_ty:ty ),+ $(,)? }
        rest { $( $rest:ident: $rest_ty:ty ),+ $(,)? }
        other { $( $other:ident: $other_ty:ty ),+ $(,)? }
        changes { $( $variant:ident($ty:ty) => $field:ident $(, $key:expr, $valid:expr)? $(=> $boxed:ident)?; )+ }
    ) => {
        #[derive(Clone, Debug)]
        pub enum Change {
            $( $variant($ty), )+
        }

        struct Staged<'a> {
            $( $drawing: Slot<'a, $drawing_ty>, )+
            $( $rest: Slot<'a, $rest_ty>, )+
            $( $other: Slot<'a, $other_ty>, )+
        }

        impl<'a> Staged<'a> {
            fn new(data: &'a mut ProjectData) -> Self {
                let ProjectData { $( $drawing, )+ $( $rest, )+ $( $other, )+ } = data;
                Self {
                    $( $drawing: Slot::new($drawing), )+
                    $( $rest: Slot::new($rest), )+
                    $( $other: Slot::new($other), )+
                }
            }

            fn apply(&mut self, change: Change) -> Result<Change, EditError> {
                Ok(match change {
                    $( Change::$variant(value) => Change::$variant(
                        project_changes!(@apply self.$field, value $(, $key, $valid, stringify!($field))? $(; $boxed)?)
                    ), )+
                })
            }

            fn finish(mut self, mut inverse: Vec<Change>, replay: bool, commit: bool, check: bool) -> Result<Applied, EditError> {
                if replay && self.ops.changed() {
                    // View choices are never restored from history. Repair only those
                    // whose operation disappeared, as Document does after snapshot undo.
                    let ops = self.ops.get();
                    if self.act.get().is_some_and(|id| !ops.iter().any(|op| op.id == id)) {
                        self.act.replace(ops.first().map(|op| op.id));
                    }
                    if self.hidden_ops.get().iter().any(|id| !ops.iter().any(|op| op.id == *id)) {
                        self.hidden_ops.get_mut().retain(|id| ops.iter().any(|op| op.id == *id));
                    }
                }
                // Compare each staged field once, even for long batches. An unchanged
                // field must never be written back over a later, independent edit.
                $( let $drawing = self.$drawing.changed(); )+
                $( let $rest = self.$rest.changed(); )+
                $( let $other = self.$other.changed(); )+
                let changed = Changed {
                    drawing: $( $drawing )||+,
                    rest: $( $rest )||+,
                };
                if !changed.any() && !($( $other )||+) {
                    inverse.clear();
                } else {
                    if check {
                        validate::project(&self, !replay)?;
                    }
                    inverse.retain(|change| match change {
                        $( Change::$variant(_) => $field, )+
                    });
                    inverse.reverse();
                    if commit {
                        $( self.$drawing.commit($drawing); )+
                        $( self.$rest.commit($rest); )+
                        $( self.$other.commit($other); )+
                    }
                }
                Ok(Applied { changed, inverse })
            }
        }
    };
    (@apply $slot:expr, $value:expr; boxed) => { Box::new($slot.replace(*$value)) };
    (@apply $slot:expr, $value:expr, $key:expr, $valid:expr, $name:expr; boxed) => {
        Box::new(edit_list($slot.get_mut(), *$value, $key, $valid, $name)?)
    };
    (@apply $slot:expr, $value:expr) => { $slot.replace($value) };
    (@apply $slot:expr, $value:expr, $key:expr, $valid:expr, $name:expr) => {
        edit_list($slot.get_mut(), $value, $key, $valid, $name)?
    };
}

project_changes! {
    drawing {
        loops: Vec<LoopData>, groups: Vec<ShapeGroup>, layers: Vec<Layer>, active_layer: LayerId,
        arrays: Vec<GridArray>, parts: Vec<PartDef>, instances: Vec<PartInstance>,
        backdrop: Option<Backdrop>, relief: Option<Relief>,
    }
    rest {
        stock: Stock, job: Job, machine: Option<Machine>, ops: Vec<Operation>, tools: Vec<Tool>,
        clamps: Vec<Clamp>, notes: String,
    }
    other { act: Option<OperationId>, hidden_ops: Vec<OperationId>, sid: u64, oid: i64 }
    changes {
        Shape(ListEdit<ObjectId, LoopData>) => loops, |shape| shape.id, ObjectId::is_real;
        Group(ListEdit<i64, ShapeGroup>) => groups, |group| group.id, |_| true;
        Layer(ListEdit<LayerId, Layer>) => layers, |layer| layer.id, |_| true;
        SetActiveLayer(LayerId) => active_layer;
        Array(ListEdit<i64, GridArray>) => arrays, |array| array.id, |_| true;
        Part(ListEdit<ObjectId, PartDef>) => parts, |part| part.id, ObjectId::is_real;
        Instance(ListEdit<ObjectId, PartInstance>) => instances, |instance| instance.id, ObjectId::is_real;
        SetBackdrop(Option<Backdrop>) => backdrop;
        SetRelief(Option<Relief>) => relief;
        SetStock(Stock) => stock;
        SetJob(Job) => job;
        SetMachine(Box<Option<Machine>>) => machine => boxed;
        Operation(Box<ListEdit<OperationId, Operation>>) => ops, |op| op.id, |id| id.get() != 0 => boxed;
        SetTools(Vec<Tool>) => tools;
        SetClamps(Vec<Clamp>) => clamps;
        SetNotes(String) => notes;
        SetActiveOperation(Option<OperationId>) => act;
        SetHiddenOperations(Vec<OperationId>) => hidden_ops;
        SetShapeCounter(u64) => sid;
        SetOpCounter(i64) => oid;
    }
}

/// Apply a batch to detached project data. References are validated against the final
/// state, so a compound edit can temporarily leave them unresolved. Include any
/// reference repairs as edits in the batch so their old values are captured in the inverse.
/// The returned inverse is exact. Journal policy for view fields and monotonic counters
/// belongs to the history layer.
pub fn apply(
    data: &mut ProjectData,
    changes: impl IntoIterator<Item = Change>,
) -> Result<Applied, EditError> {
    apply_batch(data, changes, false, true, true)
}

pub(crate) fn replay(data: &mut ProjectData, changes: &[Change]) -> Result<Applied, EditError> {
    apply_batch(data, changes.iter().cloned(), true, true, true)
}

/// Apply a batch without the final reference checks, to a partial read-only projection (history labels). Never on a
/// document's data.
pub(crate) fn apply_unchecked(
    data: &mut ProjectData,
    changes: impl IntoIterator<Item = Change>,
) -> Result<Applied, EditError> {
    apply_batch(data, changes, true, true, false)
}

/// Stage a gesture's accumulated inverse without modifying the live state. The
/// result describes the net effect and retains forward writes only for changed fields.
pub(crate) fn inspect_inverse(
    data: &mut ProjectData,
    inverse: impl IntoIterator<Item = Change>,
) -> Result<Applied, EditError> {
    apply_batch(data, inverse, false, false, true)
}

fn apply_batch(
    data: &mut ProjectData,
    changes: impl IntoIterator<Item = Change>,
    replay: bool,
    commit: bool,
    check: bool,
) -> Result<Applied, EditError> {
    let mut staged = Staged::new(data);
    let inverse = changes
        .into_iter()
        .map(|change| staged.apply(change))
        .collect::<Result<Vec<_>, _>>()?;
    staged.finish(inverse, replay, commit, check)
}

#[cfg(test)]
mod tests;
