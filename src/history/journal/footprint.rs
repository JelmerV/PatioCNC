use crate::document::edit::{Change, ListEdit};
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{Generated, LoopData, ShapeGroup};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Collection {
    Shapes,
    Groups,
    Layers,
    Arrays,
    Parts,
    Instances,
    Operations,
    Sheets,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Object(ObjectId),
    Operation(OperationId),
    OperationExists(OperationId),
    Layer(LayerId),
    LayerExists(LayerId),
    Group(i64),
    Array(i64),
    // Final validation requires every Part and array to have a user. Changes
    // to their users can conflict even when they touch disjoint object ids.
    PartUsers(ObjectId),
    ArrayUsers(i64),
    Order(Collection),
    ActiveLayer,
    CutOrder,
    Backdrop,
    Relief,
    Stock,
    // Sheets may not overlap, so where one lies and how large it is depends on every other.
    SheetLayout,
    Job,
    Machine,
    Tools,
    Clamps,
    Notes,
    Selection,
}

#[derive(Default)]
pub(super) struct Footprint {
    reads: Vec<Key>,
    writes: Vec<Key>,
}

impl Footprint {
    pub(super) fn tool_sync(tools_changed: bool, reassigned: &[OperationId]) -> Self {
        let mut footprint = Self::default();
        footprint.writes.extend(tools_changed.then_some(Key::Tools));
        footprint
            .writes
            .extend(reassigned.iter().copied().map(Key::Operation));
        footprint.finish();
        footprint
    }

    pub(super) fn machine_sync(machine: bool, safe_z: bool) -> Self {
        let mut footprint = Self::default();
        footprint.writes.extend(machine.then_some(Key::Machine));
        footprint.writes.extend(safe_z.then_some(Key::Job));
        footprint.finish();
        footprint
    }

    pub(super) fn writes_overlap(&self, other: &Self) -> bool {
        self.writes
            .iter()
            .any(|key| other.writes.binary_search(key).is_ok())
    }

    pub(super) fn remove_synced_keys(&mut self, sync: &Self) {
        self.reads
            .retain(|key| sync.writes.binary_search(key).is_err());
        self.writes
            .retain(|key| sync.writes.binary_search(key).is_err());
    }

    pub(super) fn merge(&mut self, other: Self) {
        self.reads.extend(other.reads);
        self.writes.extend(other.writes);
    }

    pub(super) fn write_selection(&mut self) {
        self.writes.push(Key::Selection);
    }

    pub(super) fn add(&mut self, change: &Change) {
        use Collection::*;
        match change {
            Change::Shape(edit) => {
                if let Some(shape) = self.list(edit, Shapes, Key::Object, |s| s.id) {
                    self.shape_refs(shape, true);
                }
            }
            Change::Group(edit) => {
                if let Some(group) = self.list(edit, Groups, Key::Group, |g| g.id) {
                    self.group_refs(group);
                }
            }
            Change::Layer(edit) => {
                self.list(edit, Layers, Key::Layer, |l| l.id);
                self.existence(edit, Key::LayerExists, |l| l.id);
            }
            Change::Array(edit) => {
                self.list(edit, Arrays, Key::Array, |a| a.id);
            }
            Change::Part(edit) => {
                if let Some(part) = self.list(edit, Parts, Key::Object, |p| p.id) {
                    for shape in &part.loops {
                        self.writes.push(Key::Object(shape.id));
                        self.shape_refs(shape, false);
                    }
                    self.reads
                        .extend(part.tabs.iter().map(|tab| Key::OperationExists(tab.op)));
                    for group in &part.groups {
                        self.group_refs(group);
                    }
                    for child in &part.children {
                        self.writes.push(Key::Object(child.id));
                        self.reads.push(Key::Object(child.part));
                        self.writes.push(Key::PartUsers(child.part));
                    }
                }
            }
            Change::Instance(edit) => {
                if let Some(instance) = self.list(edit, Instances, Key::Object, |i| i.id) {
                    self.reads.push(Key::Object(instance.part));
                    self.writes.push(Key::PartUsers(instance.part));
                    self.array_use(instance.arr);
                }
            }
            Change::Sheet(edit) => {
                self.list(edit, Sheets, Key::Object, |s| s.id);
                self.writes.push(Key::SheetLayout);
                self.reads.push(Key::Stock);
            }
            Change::Operation(edit) => {
                self.existence(edit, Key::OperationExists, |o| o.id);
                if let Some(op) = self.list(edit, Operations, Key::Operation, |o| o.id) {
                    self.reads.push(Key::Tools);
                    self.reads
                        .extend(op.p.layers.iter().copied().map(Key::LayerExists));
                    if let Some(tabs) = &op.p.tab_pts {
                        self.reads.extend(tabs.iter().map(|tab| Key::Object(tab.s)));
                    }
                }
            }
            Change::SetActiveLayer(id) => {
                self.writes.push(Key::ActiveLayer);
                self.reads.push(Key::LayerExists(*id));
            }
            // the ids in it may name what is gone, so it reads nothing
            Change::SetCutOrder(_) => self.writes.push(Key::CutOrder),
            Change::SetBackdrop(_) => self.writes.push(Key::Backdrop),
            Change::SetRelief(_) => self.writes.push(Key::Relief),
            Change::SetStock(_) => self.writes.push(Key::Stock),
            Change::SetJob(_) => self.writes.push(Key::Job),
            Change::SetMachine(_) => {
                self.writes.push(Key::Machine);
                self.reads.push(Key::Tools);
            }
            Change::SetTools(_) => self.writes.push(Key::Tools),
            Change::SetClamps(_) => self.writes.push(Key::Clamps),
            Change::SetNotes(_) => self.writes.push(Key::Notes),
            Change::SetActiveOperation(_)
            | Change::SetHiddenOperations(_)
            | Change::SetShapeCounter(_)
            | Change::SetOpCounter(_) => {}
        }
    }

    fn list<'a, Id: Copy, T>(
        &mut self,
        edit: &'a ListEdit<Id, T>,
        collection: Collection,
        key: impl FnOnce(Id) -> Key,
        id_of: impl FnOnce(&T) -> Id,
    ) -> Option<&'a T> {
        let (id, value) = match edit {
            ListEdit::Insert { value, .. } => (id_of(value), Some(value)),
            ListEdit::Replace { id, value } => (*id, Some(value)),
            ListEdit::Remove { id } | ListEdit::Move { id, .. } => (*id, None),
        };
        if !matches!(edit, ListEdit::Move { .. }) {
            self.writes.push(key(id));
        }
        if !matches!(edit, ListEdit::Replace { .. }) {
            self.writes.push(Key::Order(collection));
        }
        value
    }

    fn existence<Id: Copy, T>(
        &mut self,
        edit: &ListEdit<Id, T>,
        key: impl FnOnce(Id) -> Key,
        id_of: impl FnOnce(&T) -> Id,
    ) {
        let id = match edit {
            ListEdit::Insert { value, .. } => id_of(value),
            ListEdit::Remove { id } => *id,
            _ => return,
        };
        self.writes.push(key(id));
    }

    fn shape_refs(&mut self, shape: &LoopData, top_level: bool) {
        self.reads
            .extend(shape.ops.iter().copied().map(Key::OperationExists));
        self.reads.extend(shape.lay.map(Key::LayerExists));
        if top_level {
            self.reads.extend(shape.grp.map(Key::Group));
            self.array_use(shape.arr);
        }
    }

    /// A box's record names the outside cut the box made: a step that puts the record there reads that the operation exists,
    /// so it cannot be undone or redone on its own around the operation's removal and bring back a record whose cut is gone.
    fn group_refs(&mut self, group: &ShapeGroup) {
        if let Some(Generated::Box(record)) = &group.generated {
            self.reads.extend(record.cut.map(Key::OperationExists));
        }
    }

    fn array_use(&mut self, id: Option<i64>) {
        self.reads.extend(id.map(Key::Array));
        self.writes.extend(id.map(Key::ArrayUsers));
    }

    pub(super) fn finish(&mut self) {
        self.reads.sort_unstable();
        self.reads.dedup();
        self.writes.sort_unstable();
        self.writes.dedup();
        self.reads.shrink_to_fit();
        self.writes.shrink_to_fit();
    }

    pub(super) fn conflicts(&self, other: &Self) -> bool {
        self.writes.iter().any(|key| {
            other.writes.binary_search(key).is_ok() || other.reads.binary_search(key).is_ok()
        }) || other
            .writes
            .iter()
            .any(|key| self.reads.binary_search(key).is_ok())
    }

    pub(super) fn heap_bytes(&self) -> usize {
        (self.reads.capacity() + self.writes.capacity()) * size_of::<Key>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PartDef, PartInstance};

    fn id(n: u64) -> ObjectId {
        ObjectId::from_wire(n)
    }

    fn of(change: Change) -> Footprint {
        let mut f = Footprint::default();
        f.add(&change);
        f.finish();
        f
    }

    #[test]
    fn a_group_that_holds_another_depends_on_it_and_owns_its_place() {
        let holds = |child: u64, part: u64| {
            of(Change::Part(ListEdit::Replace {
                id: id(1),
                value: PartDef {
                    id: id(1),
                    children: vec![PartInstance {
                        id: id(child),
                        part: id(part),
                        ..PartInstance::default()
                    }],
                    ..PartDef::default()
                },
            }))
        };
        let step = holds(5, 2);
        // the held definition changed or removed
        assert!(step.conflicts(&of(Change::Part(ListEdit::Remove { id: id(2) }))));
        // the child's own id used by another step
        assert!(step.conflicts(&of(Change::Shape(ListEdit::Remove { id: id(5) }))));
        // another instance of the held definition: either may be its last user
        let user = of(Change::Instance(ListEdit::Replace {
            id: id(8),
            value: PartInstance {
                id: id(8),
                part: id(2),
                ..PartInstance::default()
            },
        }));
        assert!(step.writes_overlap(&user));
        assert!(!step.conflicts(&of(Change::Part(ListEdit::Remove { id: id(3) }))));
    }
}
