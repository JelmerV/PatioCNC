//! Typed transactions over project data: the changes `Document` applies through the journal, validated against the
//! state they produce, each with its exact inverse.

use std::collections::{BTreeMap, BTreeSet};

use crate::backdrop::Backdrop;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{
    Clamp, GridArray, Job, Layer, LoopData, Machine, Operation, PartDef, PartInstance, ProjectData,
    Relief, ShapeGroup, Sheet, Stock, Tool,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    NoActiveGesture,
    InvalidId(&'static str),
    DuplicateId(&'static str),
    MissingId(&'static str),
    IdMismatch(&'static str),
    InvalidPosition {
        collection: &'static str,
        at: usize,
    },
    InvalidReference(&'static str),
    InvalidShapeCounter,
    /// A writer that follows every step (the refresh of linked features) was refused this reason, so the step was
    /// refused with it (`Journal::record_followed`).
    FollowUp(Box<EditError>),
    /// The curved shapes would need more points than a project can be opened with (`model::native::MAX_LOAD_POINTS`).
    TooManyCurvePoints,
    /// Groups inside groups that cannot be expanded (`nesting::check`).
    Nesting(crate::nesting::NestError),
    /// Sheets a project cannot be opened with (`sheets::check`).
    Sheets(crate::sheets::SheetError),
}

impl std::fmt::Display for EditError {
    /// A short technical reason, for a message that says the change was refused.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoActiveGesture => write!(f, "no open gesture"),
            Self::InvalidId(c) => write!(f, "an invalid id in {c}"),
            Self::DuplicateId(c) => write!(f, "a repeated id in {c}"),
            Self::MissingId(c) => write!(f, "a missing item in {c}"),
            Self::IdMismatch(c) => write!(f, "a replacement with another id in {c}"),
            Self::InvalidPosition { collection, at } => {
                write!(f, "position {at} outside {collection}")
            }
            Self::InvalidReference(what) => write!(f, "a broken reference ({what})"),
            Self::InvalidShapeCounter => write!(f, "a shape id above the id counter"),
            Self::TooManyCurvePoints => {
                write!(f, "curves needing more points than a saved file can hold")
            }
            Self::Nesting(e) => e.fmt(f),
            Self::Sheets(e) => e.fmt(f),
            Self::FollowUp(e) => write!(
                f,
                "a linked shape behind its sources (its update was refused: {e})"
            ),
        }
    }
}

impl std::error::Error for EditError {}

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

    /// A staged field is compared with its original when the batch finishes, so an edit's own verdict is not needed.
    fn note(&mut self, _changed: bool) {}
}

/// The shape list, edited in place: at 100k shapes a staged copy (and comparing it with the original) would cost more than
/// the edit. Each list edit records whether it changed anything; on an error, or when the batch is only inspected, the
/// batch's own inverse puts the list back ([`Staged::roll_back`]). A batch whose edits cancel out (a shape moved away and back,
/// inserted and removed, or replaced and restored) reports no change ([`Staged::settle_loops`]); nor does a replacement by an
/// equal value.
struct InPlace<'a, T> {
    items: &'a mut Vec<T>,
    dirty: bool,
}

impl<'a, T> InPlace<'a, T> {
    fn new(items: &'a mut Vec<T>) -> Self {
        Self {
            items,
            dirty: false,
        }
    }
    fn get(&self) -> &Vec<T> {
        self.items
    }
    fn get_mut(&mut self) -> &mut Vec<T> {
        self.items
    }
    fn changed(&self) -> bool {
        self.dirty
    }
    fn commit(self, _changed: bool) {}
    fn note(&mut self, changed: bool) {
        self.dirty |= changed;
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

/// Applies one list edit; returns its inverse and whether the list changed (a replacement by an equal value and a move
/// to the same place do not).
fn edit_list<Id: Copy + Eq, T: PartialEq>(
    items: &mut Vec<T>,
    edit: ListEdit<Id, T>,
    key: impl Fn(&T) -> Id,
    valid: impl Fn(Id) -> bool,
    collection: &'static str,
) -> Result<(ListEdit<Id, T>, bool), EditError> {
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
            (ListEdit::Remove { id }, true)
        }
        ListEdit::Remove { id } => {
            let at = index(id)?;
            let value = items.remove(at);
            (ListEdit::Insert { at, value }, true)
        }
        ListEdit::Replace { id, value } => {
            let at = index(id)?;
            if key(&value) != id {
                return Err(EditError::IdMismatch(collection));
            }
            let value = std::mem::replace(&mut items[at], value);
            let changed = value != items[at];
            (ListEdit::Replace { id, value }, changed)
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
            (ListEdit::Move { id, to: from }, from != to)
        }
    })
}

// Declare the vocabulary and its field mapping in one place. The exhaustive ProjectData
// pattern makes new persisted fields an explicit choice for the edit engine.
macro_rules! project_changes {
    (
        in_place { $( $inplace:ident: $inplace_ty:ty ),+ $(,)? }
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
            $( $inplace: InPlace<'a, $inplace_ty>, )+
            $( $drawing: Slot<'a, $drawing_ty>, )+
            $( $rest: Slot<'a, $rest_ty>, )+
            $( $other: Slot<'a, $other_ty>, )+
            /// The definitions of the group editor's drawing that the project has elsewhere too: no edit changes them.
            outside: Vec<ObjectId>,
        }

        impl<'a> Staged<'a> {
            fn new(data: &'a mut ProjectData) -> Self {
                let ProjectData { $( $inplace, )+ $( $drawing, )+ $( $rest, )+ $( $other, )+ opened } = data;
                Self {
                    $( $inplace: InPlace::new($inplace), )+
                    $( $drawing: Slot::new($drawing), )+
                    $( $rest: Slot::new($rest), )+
                    $( $other: Slot::new($other), )+
                    outside: opened.iter().flat_map(|o| o.outside.iter().copied()).collect(),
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
                self.settle_loops(&mut inverse);
                // Compare each staged field once, even for long batches. An unchanged
                // field must never be written back over a later, independent edit.
                $( let $inplace = self.$inplace.changed(); )+
                $( let $drawing = self.$drawing.changed(); )+
                $( let $rest = self.$rest.changed(); )+
                $( let $other = self.$other.changed(); )+
                let changed = Changed {
                    drawing: $( $inplace )||+ || $( $drawing )||+,
                    rest: $( $rest )||+,
                };
                if !changed.any() && !($( $other )||+) {
                    self.roll_back(&inverse);
                    inverse.clear();
                } else {
                    if check {
                        // only shapes (and counters) changed: check what the batch touched, not every shape
                        let shapes_only = !(self.groups.changed()
                            || self.layers.changed()
                            || self.active_layer.changed()
                            || self.arrays.changed()
                            || self.parts.changed()
                            || self.instances.changed()
                            || self.sheets.changed()
                            || self.ops.changed())
                            && (replay || !(self.act.changed() || self.hidden_ops.changed()));
                        let checked = if shapes_only {
                            validate::shapes(&self, &inverse)
                        } else {
                            validate::project(&self, !replay)
                        };
                        if let Err(e) = checked {
                            self.roll_back(&inverse);
                            return Err(e);
                        }
                    }
                    if !commit {
                        self.roll_back(&inverse);
                    }
                    inverse.retain(|change| match change {
                        $( Change::$variant(_) => $field, )+
                    });
                    inverse.reverse();
                    if commit {
                        $( self.$inplace.commit($inplace); )+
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
    (@apply $slot:expr, $value:expr, $key:expr, $valid:expr, $name:expr; boxed) => {{
        let (inverse, changed) = edit_list($slot.get_mut(), *$value, $key, $valid, $name)?;
        $slot.note(changed);
        Box::new(inverse)
    }};
    (@apply $slot:expr, $value:expr) => { $slot.replace($value) };
    (@apply $slot:expr, $value:expr, $key:expr, $valid:expr, $name:expr) => {{
        let (inverse, changed) = edit_list($slot.get_mut(), $value, $key, $valid, $name)?;
        $slot.note(changed);
        inverse
    }};
}

project_changes! {
    in_place { loops: LoopData }
    drawing {
        groups: Vec<ShapeGroup>, layers: Vec<Layer>, active_layer: LayerId,
        arrays: Vec<GridArray>, parts: Vec<PartDef>, instances: Vec<PartInstance>,
        cut_order: Vec<ObjectId>,
        backdrop: Option<Backdrop>, relief: Option<Relief>,
    }
    rest {
        stock: Stock, job: Job, machine: Option<Machine>, ops: Vec<Operation>, tools: Vec<Tool>,
        clamps: Vec<Clamp>, sheets: Vec<Sheet>, notes: String,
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
        SetCutOrder(Vec<ObjectId>) => cut_order;
        SetBackdrop(Option<Backdrop>) => backdrop;
        SetRelief(Option<Relief>) => relief;
        SetStock(Stock) => stock;
        SetJob(Job) => job;
        SetMachine(Box<Option<Machine>>) => machine => boxed;
        Operation(Box<ListEdit<OperationId, Operation>>) => ops, |op| op.id, |id| id.get() != 0 => boxed;
        SetTools(Vec<Tool>) => tools;
        SetClamps(Vec<Clamp>) => clamps;
        Sheet(ListEdit<ObjectId, Sheet>) => sheets, |sheet| sheet.id, ObjectId::is_real;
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
impl Staged<'_> {
    /// Puts the shape list (the one field edited in place) back as it was before the batch, from the inverses recorded so
    /// far; returns the edits that redo the batch, in order.
    fn roll_back(&mut self, inverse: &[Change]) -> Vec<ListEdit<ObjectId, LoopData>> {
        let mut redo = Vec::new();
        for change in inverse.iter().rev() {
            if let Change::Shape(edit) = change.clone() {
                if let Ok((back, _)) = edit_list(
                    self.loops.get_mut(),
                    edit,
                    |s: &LoopData| s.id,
                    ObjectId::is_real,
                    "loops",
                ) {
                    redo.push(back);
                }
            }
        }
        redo.reverse();
        redo
    }

    /// Positions and values of `ids` in the shape list now (`None` for an absent id).
    fn touched_state(&self, ids: &BTreeSet<ObjectId>) -> BTreeMap<ObjectId, (usize, &LoopData)> {
        self.loops
            .get()
            .iter()
            .enumerate()
            .filter(|(_, s)| ids.contains(&s.id))
            .map(|(i, s)| (s.id, (i, s)))
            .collect()
    }

    /// A batch that inserts, removes or moves shapes can end where it started (insert then remove, move away and back).
    /// Edit verdicts cannot see that, so compare the touched shapes' final positions and values with their originals; on
    /// a net-zero result the list is left as it was before the batch and its shape inverses are dropped.
    fn settle_loops(&mut self, inverse: &mut Vec<Change>) {
        if !self.loops.changed() {
            return;
        }
        let structural = inverse
            .iter()
            .any(|c| matches!(c, Change::Shape(e) if !matches!(e, ListEdit::Replace { .. })));
        if !structural {
            self.settle_replacements(inverse);
            return;
        }
        let ids: BTreeSet<ObjectId> = inverse
            .iter()
            .filter_map(|c| match c {
                Change::Shape(ListEdit::Insert { value, .. }) => Some(value.id),
                Change::Shape(
                    ListEdit::Remove { id }
                    | ListEdit::Replace { id, .. }
                    | ListEdit::Move { id, .. },
                ) => Some(*id),
                _ => None,
            })
            .collect();
        let after_len = self.loops.get().len();
        let after: BTreeMap<ObjectId, (usize, LoopData)> = self
            .touched_state(&ids)
            .into_iter()
            .map(|(id, (i, s))| (id, (i, s.clone())))
            .collect();
        let redo = self.roll_back(inverse);
        let same = self.loops.get().len() == after_len && {
            let before = self.touched_state(&ids);
            before.len() == after.len()
                && before
                    .iter()
                    .all(|(id, (i, s))| after.get(id).is_some_and(|(j, t)| i == j && *s == t))
        };
        if same {
            self.loops.dirty = false;
            inverse.retain(|c| !matches!(c, Change::Shape(_)));
        } else {
            for edit in redo {
                let _ = edit_list(
                    self.loops.get_mut(),
                    edit,
                    |s: &LoopData| s.id,
                    ObjectId::is_real,
                    "loops",
                );
            }
        }
    }
}

impl Staged<'_> {
    /// A batch that only replaces shapes reports a change when one of its replacements did, which is exact unless it
    /// replaced a shape more than once: then a later replacement can put back the value an earlier one took away (a shape
    /// replaced and restored in one batch). Only in that case the replaced shapes' values are compared with their originals,
    /// which the first inverse of each holds; positions cannot have changed. The cost is one pass over the shape list, as
    /// for one more replacement, and nothing for the usual batch that replaces each shape once. On a net-zero result the
    /// list is already as it was before the batch and its shape inverses are dropped.
    fn settle_replacements(&mut self, inverse: &mut Vec<Change>) {
        let mut originals: BTreeMap<ObjectId, &LoopData> = BTreeMap::new();
        let mut repeated = false;
        for change in inverse.iter() {
            if let Change::Shape(ListEdit::Replace { id, value }) = change {
                repeated |= originals.contains_key(id);
                originals.entry(*id).or_insert(value);
            }
        }
        if !repeated {
            return;
        }
        let mut left = originals.len();
        let mut same = true;
        for shape in self.loops.get() {
            if let Some(original) = originals.get(&shape.id) {
                if *original != shape {
                    same = false;
                    break;
                }
                left -= 1;
                if left == 0 {
                    break;
                }
            }
        }
        if same {
            self.loops.dirty = false;
            inverse.retain(|c| !matches!(c, Change::Shape(_)));
        }
    }
}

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
/// Checked like a history replay: the view fields (`act`, `hidden_ops`) may have changed
/// outside the gesture and are never restored, so a view choice of an operation the
/// gesture added does not fail the check.
pub(crate) fn inspect_inverse(
    data: &mut ProjectData,
    inverse: impl IntoIterator<Item = Change>,
) -> Result<Applied, EditError> {
    apply_batch(data, inverse, true, false, true)
}

fn apply_batch(
    data: &mut ProjectData,
    changes: impl IntoIterator<Item = Change>,
    replay: bool,
    commit: bool,
    check: bool,
) -> Result<Applied, EditError> {
    let mut staged = Staged::new(data);
    let mut inverse = Vec::new();
    for change in changes {
        match staged.apply(change) {
            Ok(back) => inverse.push(back),
            Err(e) => {
                staged.roll_back(&inverse);
                return Err(e);
            }
        }
    }
    staged.finish(inverse, replay, commit, check)
}

#[cfg(test)]
mod tests;
