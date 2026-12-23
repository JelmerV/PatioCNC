//! A copy-on-write draft of a project for typed commands that are easiest to write as "change these collections": it borrows
//! the current data, copies a field only when the command asks to change it, and turns each changed field into typed
//! [`Change`]s by comparing it with the original (collections matched by stable id). Fields the command only reads are never
//! copied. Commands on a handful of entities should build their `ListEdit`s directly instead.

use super::derive;
use super::edit::{Change, ListEdit};
use crate::backdrop::Backdrop;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{
    Clamp, GridArray, Job, Layer, LoopData, Machine, Operation, PartDef, PartInstance, ProjectData,
    Relief, ShapeGroup, Sheet, Stock, Tool,
};

macro_rules! draft {
    (
        lists { $( $list:ident, $list_mut:ident: $lty:ty, $key:expr, $wrap:expr; )+ }
        values { $( $val:ident, $val_mut:ident: $vty:ty, $vwrap:expr; )+ }
    ) => {
        /// See the module documentation.
        pub struct Draft<'a> {
            base: &'a ProjectData,
            $( $list: Option<Vec<$lty>>, )+
            $( $val: Option<$vty>, )+
        }

        impl<'a> Draft<'a> {
            pub fn new(base: &'a ProjectData) -> Self {
                Self { base, $( $list: None, )+ $( $val: None, )+ }
            }

            /// The project as it was before the draft.
            pub fn base(&self) -> &'a ProjectData {
                self.base
            }

            $(
                pub fn $list(&self) -> &Vec<$lty> {
                    self.$list.as_ref().unwrap_or(&self.base.$list)
                }
                pub fn $list_mut(&mut self) -> &mut Vec<$lty> {
                    self.$list.get_or_insert_with(|| self.base.$list.clone())
                }
            )+
            $(
                pub fn $val(&self) -> &$vty {
                    self.$val.as_ref().unwrap_or(&self.base.$val)
                }
                pub fn $val_mut(&mut self) -> &mut $vty {
                    self.$val.get_or_insert_with(|| self.base.$val.clone())
                }
            )+

            /// The typed changes from the original to the draft, in an order [`super::edit::apply`] accepts.
            pub fn finish(self) -> Vec<Change> {
                let mut out = Vec::new();
                $(
                    if let Some(after) = &self.$list {
                        derive::list(&self.base.$list, after, $key, &mut out, $wrap);
                    }
                )+
                $(
                    if let Some(after) = self.$val {
                        if after != self.base.$val {
                            out.push($vwrap(after));
                        }
                    }
                )+
                out
            }
        }
    };
}

draft! {
    lists {
        loops, loops_mut: LoopData, |s: &LoopData| s.id, Change::Shape;
        groups, groups_mut: ShapeGroup, |g: &ShapeGroup| g.id, Change::Group;
        layers, layers_mut: Layer, |l: &Layer| l.id, Change::Layer;
        arrays, arrays_mut: GridArray, |a: &GridArray| a.id, Change::Array;
        parts, parts_mut: PartDef, |p: &PartDef| p.id, Change::Part;
        instances, instances_mut: PartInstance, |i: &PartInstance| i.id, Change::Instance;
        sheets, sheets_mut: Sheet, |s: &Sheet| s.id, Change::Sheet;
        ops, ops_mut: Operation, |o: &Operation| o.id, |e: ListEdit<OperationId, Operation>| Change::Operation(Box::new(e));
    }
    values {
        active_layer, active_layer_mut: LayerId, Change::SetActiveLayer;
        cut_order, cut_order_mut: Vec<ObjectId>, Change::SetCutOrder;
        backdrop, backdrop_mut: Option<Backdrop>, Change::SetBackdrop;
        relief, relief_mut: Option<Relief>, Change::SetRelief;
        stock, stock_mut: Stock, Change::SetStock;
        job, job_mut: Job, Change::SetJob;
        machine, machine_mut: Option<Machine>, |m| Change::SetMachine(Box::new(m));
        tools, tools_mut: Vec<Tool>, Change::SetTools;
        clamps, clamps_mut: Vec<Clamp>, Change::SetClamps;
        notes, notes_mut: String, Change::SetNotes;
        act, act_mut: Option<OperationId>, Change::SetActiveOperation;
        hidden_ops, hidden_ops_mut: Vec<OperationId>, Change::SetHiddenOperations;
        sid, sid_mut: u64, Change::SetShapeCounter;
        oid, oid_mut: i64, Change::SetOpCounter;
    }
}

impl Draft<'_> {
    /// A new object id, above every id handed out so far.
    pub fn new_object_id(&mut self) -> ObjectId {
        let n = self.sid().saturating_add(1);
        *self.sid_mut() = n;
        ObjectId::from_wire(n)
    }

    /// A new operation id, above every id handed out so far.
    /// A new operation id, above every id handed out so far (as `ProjectData::new_operation_id`).
    pub fn new_operation_id(&mut self) -> OperationId {
        let highest = self.ops().iter().map(|op| op.id.get()).max().unwrap_or(0);
        let n = (*self.oid()).max(highest).saturating_add(1);
        *self.oid_mut() = n;
        OperationId::allocated(n)
    }
}
