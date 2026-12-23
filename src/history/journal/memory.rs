use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use crate::document::edit::{Change, ListEdit};
use crate::model::{
    Generated, LoopData, Machine, Operation, PartDef, SavedValue, ShapeGroup, Stock,
};
use crate::post::PropValue;
use crate::shapes::linked::Feature;
use crate::shapes::tile_fill::Pattern;

use super::Entry;

pub(super) fn retained_bytes(undo: &[Entry], redo: &[Entry]) -> usize {
    let mut blobs = HashSet::new();
    undo.iter()
        .chain(redo)
        .map(|entry| {
            size_of::<Entry>()
                + entry.label.capacity()
                + entry.footprint.heap_bytes()
                + entry.selection.as_ref().map_or(0, |s| {
                    size_of_val(s.before.as_ref()) + size_of_val(s.after.as_ref())
                })
                + size_of_val(entry.changes.as_ref())
                + entry
                    .changes
                    .iter()
                    .map(|change| change_bytes(change, &mut blobs))
                    .sum::<usize>()
        })
        .sum()
}

fn buffer_bytes<T>(values: &Vec<T>) -> usize {
    values.capacity() * size_of::<T>()
}

fn items_bytes<T>(values: &Vec<T>, heap_bytes: impl Fn(&T) -> usize) -> usize {
    buffer_bytes(values) + values.iter().map(heap_bytes).sum::<usize>()
}

fn arc_bytes(seen: &mut HashSet<*const u8>, blob: &Arc<str>) -> usize {
    if seen.insert(blob.as_ptr()) {
        blob.len() + 2 * size_of::<usize>()
    } else {
        0
    }
}

fn strings(values: &[&String]) -> usize {
    values.iter().map(|value| value.capacity()).sum()
}

fn optional_strings(values: &[&Option<String>]) -> usize {
    values
        .iter()
        .filter_map(|value| value.as_ref())
        .map(String::capacity)
        .sum()
}

fn list_bytes<Id, T>(edit: &ListEdit<Id, T>, heap_bytes: impl FnOnce(&T) -> usize) -> usize {
    match edit {
        ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. } => heap_bytes(value),
        ListEdit::Remove { .. } | ListEdit::Move { .. } => 0,
    }
}

fn shape_bytes(shape: &LoopData) -> usize {
    buffer_bytes(&shape.pts)
        + buffer_bytes(&shape.ops)
        + shape.name.capacity()
        + shape.fillet.as_ref().map_or(0, |f| {
            std::mem::size_of_val(&**f)
                + buffer_bytes(&f.source)
                + f.corners.as_ref().map_or(0, buffer_bytes)
        })
}

fn group_bytes(group: &ShapeGroup) -> usize {
    group.name.capacity()
        + group.text.as_ref().map_or(0, |text| {
            strings(&[&text.content, &text.font]) + buffer_bytes(&text.path)
        })
        + group.linked.as_ref().map_or(0, linked_bytes)
        + group.generated.as_ref().map_or(0, generated_bytes)
}

/// What the saved record of a generated set keeps on the heap: a box's settings and plates, a relief's sources, a fitted
/// set's drawn shapes with their points, its groups and overrides.
fn generated_bytes(record: &Generated) -> usize {
    match record {
        Generated::Box(b) => {
            map_bytes(&b.settings)
                + b.settings
                    .iter()
                    .map(|(key, value)| {
                        key.capacity()
                            + match value {
                                SavedValue::Text(text) => text.capacity(),
                                _ => 0,
                            }
                    })
                    .sum::<usize>()
                + items_bytes(&b.plates, |plate| buffer_bytes(&plate.holes))
        }
        Generated::ReliefShapes(r) => buffer_bytes(&r.sources),
        Generated::FitJoints(r) => {
            items_bytes(&r.design, |shape| buffer_bytes(&shape.pts))
                + items_bytes(&r.last, |shape| buffer_bytes(&shape.pts))
                + buffer_bytes(&r.groups)
                + buffer_bytes(&r.overrides)
        }
    }
}

/// The source lists a linked feature keeps on the heap.
fn linked_bytes(feature: &Feature) -> usize {
    match feature {
        Feature::InlayPlug { sources, .. } => buffer_bytes(sources),
        Feature::Tile { fill } => {
            buffer_bytes(&fill.keep_outs)
                + match &fill.pattern {
                    Pattern::Custom { shapes, .. } => buffer_bytes(shapes),
                    Pattern::Preset { .. } => 0,
                }
        }
        Feature::Offset { .. } => 0,
        Feature::Fillet { corners, .. } => corners
            .as_ref()
            .map_or(0, |corners| corners.len() * size_of::<usize>()),
    }
}

fn part_bytes(part: &PartDef) -> usize {
    part.name.capacity()
        + items_bytes(&part.loops, shape_bytes)
        + items_bytes(&part.groups, group_bytes)
        + buffer_bytes(&part.tabs)
        + items_bytes(&part.children, |child| child.name.capacity())
}

fn operation_bytes(op: &Operation) -> usize {
    let p = &op.p;
    strings(&[&op.name, &p.dir, &p.tool])
        + optional_strings(&[&p.rest, &p.corners, &p.tool2, &p.f_dir, &p.pause, &p.preset])
        + buffer_bytes(&p.layers)
        + p.tab_pts.as_ref().map_or(0, buffer_bytes)
        + p.flute.as_ref().map_or(0, |f| buffer_bytes(&f.flip))
        + p.piece
            .as_ref()
            .map_or(0, |piece| strings(&[&piece.mat, &piece.zm, &piece.zr]))
}

fn stock_bytes(s: &Stock) -> usize {
    strings(&[&s.mat, &s.cut, &s.zr, &s.zm, &s.name])
}

fn map_bytes<K, V>(map: &BTreeMap<K, V>) -> usize {
    // Estimate node and edge overhead per occupied slot. BTreeMap does not
    // expose node occupancy or capacity.
    map.len() * (size_of::<(K, V)>() + 3 * size_of::<usize>())
}

fn machine_bytes(machine: &Machine) -> usize {
    strings(&[&machine.id, &machine.name, &machine.notes, &machine.rigid])
        + optional_strings(&[&machine.post])
        + items_bytes(&machine.tool_table, |slot| slot.tool_id.capacity())
        + map_bytes(&machine.post_props)
        + machine
            .post_props
            .iter()
            .map(|(key, value)| {
                key.capacity()
                    + match value {
                        PropValue::Text(value) => value.capacity(),
                        _ => 0,
                    }
            })
            .sum::<usize>()
        + machine.post_package.as_ref().map_or(0, |pkg| {
            strings(&[&pkg.folder, &pkg.hash])
                + map_bytes(&pkg.files)
                + pkg
                    .files
                    .iter()
                    .map(|(name, source)| name.capacity() + source.capacity())
                    .sum::<usize>()
        })
}

fn change_bytes(change: &Change, blobs: &mut HashSet<*const u8>) -> usize {
    match change {
        Change::Shape(edit) => list_bytes(edit, shape_bytes),
        Change::Group(edit) => list_bytes(edit, group_bytes),
        Change::Layer(edit) => list_bytes(edit, |layer| strings(&[&layer.name, &layer.color])),
        Change::Part(edit) => list_bytes(edit, part_bytes),
        Change::Instance(edit) => list_bytes(edit, |instance| instance.name.capacity()),
        Change::Operation(edit) => size_of_val(edit.as_ref()) + list_bytes(edit, operation_bytes),
        Change::SetBackdrop(backdrop) => backdrop.as_ref().map_or(0, |backdrop| {
            backdrop.name.capacity() + arc_bytes(blobs, &backdrop.img)
        }),
        Change::SetRelief(relief) => relief.as_ref().map_or(0, |relief| {
            relief.name.capacity() + arc_bytes(blobs, &relief.hm)
        }),
        Change::SetStock(stock) => stock_bytes(stock),
        Change::Sheet(edit) => list_bytes(edit, |sheet| {
            stock_bytes(&sheet.stock) + sheet.clamps.as_ref().map_or(0, buffer_bytes)
        }),
        Change::SetMachine(machine) => {
            size_of_val(machine.as_ref()) + machine.as_ref().as_ref().map_or(0, machine_bytes)
        }
        Change::SetTools(tools) => items_bytes(tools, |tool| {
            strings(&[&tool.id, &tool.name, &tool.sys, &tool.shape, &tool.notes])
                + optional_strings(&[&tool.color])
        }),
        Change::SetClamps(clamps) => buffer_bytes(clamps),
        Change::SetCutOrder(order) => buffer_bytes(order),
        Change::SetNotes(notes) => notes.capacity(),
        Change::SetHiddenOperations(ops) => buffer_bytes(ops),
        Change::Array(_)
        | Change::SetActiveLayer(_)
        | Change::SetJob(_)
        | Change::SetActiveOperation(_)
        | Change::SetShapeCounter(_)
        | Change::SetOpCounter(_) => 0,
    }
}
