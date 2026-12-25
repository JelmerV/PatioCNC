//! Undo and redo scopes and the drawing/rest comparison. The history itself is the inverse [`journal`]: each step stores the
//! typed changes that undo it, tagged with the part of the project the edit touched, so the toolbar can step back through
//! drawing changes only while the Edit menu steps back through everything.
use crate::backdrop::Backdrop;
use crate::ids::{LayerId, ObjectId};
use crate::model::{
    Clamp, GridArray, Job, Layer, LoopData, Machine, Operation, PartDef, PartInstance, ProjectData,
    Relief, ShapeGroup, Sheet, Stock, Tool,
};

pub mod journal;

/// Which part of the project an edit touched.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Drawing,
    Project,
    Both,
}

/// What an undo or redo command works on: the drawing (the shapes) only, or every change.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Drawing,
    All,
}

impl Kind {
    pub(crate) fn matches(self, s: Scope) -> bool {
        s == Scope::All || self != Kind::Project
    }
}

/// The drawing: the shapes, their groups, the layers (and which one is active), the live arrays, the Parts and their instances,
/// the cutting order of their shapes, the backdrop and the 3D model.
/// The shape-id counter (`sid`) is not here: undo never lowers it, so it is not part of the drawing's undo scope.
type Drawing<'a> = (
    &'a Vec<LoopData>,
    &'a Vec<ShapeGroup>,
    &'a Vec<Layer>,
    &'a LayerId,
    &'a Vec<GridArray>,
    &'a Vec<PartDef>,
    &'a Vec<PartInstance>,
    &'a Vec<ObjectId>,
    &'a Option<Backdrop>,
    &'a Option<Relief>,
);
/// The rest of the project: stock, job, machine, operations, cutters, clamps, the other sheets and notes. The operation-id counter (`oid`) is not here,
/// for the same reason as `sid`: undo never lowers it, so an undone operation's id is never handed out to another operation.
type Rest<'a> = (
    &'a Stock,
    &'a Job,
    &'a Option<Machine>,
    &'a Vec<Operation>,
    &'a Vec<Tool>,
    &'a Vec<Clamp>,
    &'a Vec<Sheet>,
    &'a String,
);

/// The project taken apart into the two parts an edit can touch. Every field is named (no `..`), so a new field of `ProjectData` does
/// not compile until it is placed here, and in `restore`. The view fields (`act`, `hidden_ops`) are in neither part: changing them is
/// not an undo step of its own and undo leaves them as they are. `sid` and `oid`, the shape-id and operation-id counters, are the same:
/// they are never lowered by undo and are not part of either undo scope.
fn parts(d: &ProjectData) -> (Drawing<'_>, Rest<'_>) {
    let ProjectData {
        loops,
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
        act: _,
        oid: _,
        hidden_ops: _,
        sid: _,
        opened: _,
    } = d;
    (
        (
            loops,
            groups,
            layers,
            active_layer,
            arrays,
            parts,
            instances,
            cut_order,
            backdrop,
            relief,
        ),
        (stock, job, machine, ops, tools, clamps, sheets, notes),
    )
}

/// Whether two projects have the same drawing (the fields `parts` puts in the drawing).
pub fn drawing_eq(a: &ProjectData, b: &ProjectData) -> bool {
    parts(a).0 == parts(b).0
}
/// Whether two projects have the same rest (stock, job, machine, operations, cutters, clamps, sheets, notes).
pub fn rest_eq(a: &ProjectData, b: &ProjectData) -> bool {
    parts(a).1 == parts(b).1
}

/// A 64-bit fingerprint of the drawing and one of the rest, worked out without allocating (floats by their bits). A continuous
/// edit compares them before and after each frame to say what that frame changed without cloning the project. Big pictures
/// (the relief's height map and the backdrop's image) are taken by address and length, not read: a frame never rewrites them in
/// place, and a new one that happens to be equal only costs a needless redraw. Every field is named (no `..`), here and in the
/// two pictures, so a new field does not compile until it is placed.
pub fn part_fingerprints(d: &ProjectData) -> (u64, u64) {
    use crate::fingerprint::Fp;
    let ProjectData {
        loops,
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
        act: _,
        oid: _,
        hidden_ops: _,
        sid: _,
        opened: _,
    } = d;
    let mut a = Fp::default();
    a.value(loops);
    a.value(groups);
    a.value(layers);
    a.value(active_layer);
    a.value(arrays);
    a.value(parts);
    a.value(instances);
    // left out when empty, as in the file, so a project without it has the fingerprint it always had
    if !cut_order.is_empty() {
        a.value(cut_order);
    }
    match backdrop {
        None => a.u64(0),
        Some(Backdrop {
            name,
            x,
            y,
            w,
            aspect,
            opacity,
            visible,
            locked,
            img,
        }) => {
            a.u64(1);
            a.value(name);
            for v in [x, y, w, aspect, opacity] {
                a.f64(*v);
            }
            a.u64(*visible as u64);
            a.u64(*locked as u64);
            a.u64(img.as_ptr() as u64);
            a.u64(img.len() as u64);
        }
    }
    match relief {
        None => a.u64(0),
        Some(Relief {
            name,
            nx,
            ny,
            res,
            zmax,
            hm,
            x,
            y,
            scale,
            edge,
        }) => {
            a.u64(1);
            a.value(name);
            a.u64(*nx as u64);
            a.u64(*ny as u64);
            for v in [res, zmax, x, y, scale] {
                a.f64(*v);
            }
            a.u64(*edge as u64);
            a.u64(hm.as_ptr() as u64);
            a.u64(hm.len() as u64);
        }
    }
    let mut r = Fp::default();
    r.value(stock);
    r.value(job);
    r.value(machine);
    r.value(ops);
    r.value(tools);
    r.value(clamps);
    if !sheets.is_empty() {
        r.value(sheets);
    }
    r.value(notes);
    (a.finish(), r.finish())
}

/// The production undo history: inverse journal entries, one per edit, classified by the part of the project they changed. The
/// toolbar steps through drawing changes only while the Edit menu steps through everything ([`journal::Journal`]).
pub type History = journal::Journal;
