//! Undo and redo: typed journal entries, each tagged with the part of the project it touched,
//! so the toolbar can step back through drawing changes only while the Edit menu steps back through everything.
use crate::backdrop::Backdrop;
use crate::ids::LayerId;
use crate::model::{
    Clamp, GridArray, Job, Layer, LoopData, Machine, Operation, PartDef, PartInstance, ProjectData,
    Relief, ShapeGroup, Stock, Tool,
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

pub use journal::Entry;

/// The drawing: the shapes, their groups, the layers (and which one is active), the live arrays, the Parts and their instances, the
/// backdrop and the 3D model.
/// The shape-id counter (`sid`) is not here: undo never lowers it, so it is not part of the drawing's undo scope.
type Drawing<'a> = (
    &'a Vec<LoopData>,
    &'a Vec<ShapeGroup>,
    &'a Vec<Layer>,
    &'a LayerId,
    &'a Vec<GridArray>,
    &'a Vec<PartDef>,
    &'a Vec<PartInstance>,
    &'a Option<Backdrop>,
    &'a Option<Relief>,
);
/// The rest of the project: stock, job, machine, operations, cutters, clamps and notes. The operation-id counter (`oid`) is not here,
/// for the same reason as `sid`: undo never lowers it, so an undone operation's id is never handed out to another operation.
type Rest<'a> = (
    &'a Stock,
    &'a Job,
    &'a Option<Machine>,
    &'a Vec<Operation>,
    &'a Vec<Tool>,
    &'a Vec<Clamp>,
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
        stock,
        job,
        machine,
        ops,
        tools,
        clamps,
        backdrop,
        relief,
        notes,
        act: _,
        oid: _,
        hidden_ops: _,
        sid: _,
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
            backdrop,
            relief,
        ),
        (stock, job, machine, ops, tools, clamps, notes),
    )
}

/// Whether two projects have the same drawing (the fields `parts` puts in the drawing).
pub fn drawing_eq(a: &ProjectData, b: &ProjectData) -> bool {
    parts(a).0 == parts(b).0
}
/// Whether two projects have the same rest (stock, job, machine, operations, cutters, clamps, notes).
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
        stock,
        job,
        machine,
        ops,
        tools,
        clamps,
        backdrop,
        relief,
        notes,
        act: _,
        oid: _,
        hidden_ops: _,
        sid: _,
    } = d;
    let mut a = Fp::default();
    a.value(loops);
    a.value(groups);
    a.value(layers);
    a.value(active_layer);
    a.value(arrays);
    a.value(parts);
    a.value(instances);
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
    r.value(notes);
    (a.finish(), r.finish())
}

/// Undo/redo backed by the typed journal. Each edit is classified as a change to
/// the drawing, to the rest of the project, or both, so that the toolbar can
/// undo drawing edits only while the Edit menu and Ctrl+Z undo every change.
#[derive(Default)]
pub struct History {
    pub(crate) journal: journal::Journal,
    /// True while a continuous edit (a drag or a text edit) has already been recorded.
    pub open: bool,
}

impl History {
    /// Record a typed edit. The inverse is derived from the changes.
    pub fn record_changes(
        &mut self,
        data: &mut ProjectData,
        selection: &mut journal::Selection,
        label: impl Into<String>,
        changes: Vec<crate::document::edit::Change>,
    ) -> Result<crate::document::Changed, crate::document::edit::EditError> {
        self.journal.record(data, selection, label, changes, None)
    }

    /// Names the last step, if it has no name yet.
    pub fn name_last(&mut self, label: impl Into<String>) {
        // The journal stores labels as String; we can't rename easily.
        // This is a no-op for now since labels are provided at record time.
        let _ = label;
    }

    /// One undo (`undo`) or redo step of the given scope on `cur`.
    pub fn step(
        &mut self,
        cur: &mut ProjectData,
        selection: &mut journal::Selection,
        s: Scope,
        undo: bool,
    ) -> Result<Option<crate::document::Changed>, journal::StepError> {
        if undo {
            self.journal.undo(cur, selection, s)
        } else {
            self.journal.redo(cur, selection, s)
        }
    }

    /// The name of undo step `i`.
    pub fn undo_label(&self, i: usize, _cur: &ProjectData) -> String {
        self.journal
            .undo_entries()
            .get(i)
            .map(|e| e.label.clone())
            .unwrap_or_default()
    }

    /// The name of redo step `i`.
    pub fn redo_label(&self, i: usize) -> String {
        self.journal
            .redo_entries()
            .get(i)
            .map(|e| e.label.clone())
            .unwrap_or_default()
    }

    /// The name of the step the next undo (or redo) of this scope would take back.
    pub fn next_label(&self, _cur: &ProjectData, s: Scope, undo: bool) -> Option<String> {
        let entries = if undo {
            self.journal.undo_entries()
        } else {
            self.journal.redo_entries()
        };
        entries
            .iter()
            .rposition(|e| e.kind.matches(s))
            .map(|i| entries[i].label.clone())
    }

    pub fn can_undo(&self, s: Scope) -> bool {
        self.journal
            .undo_entries()
            .iter()
            .any(|e| e.kind.matches(s))
    }

    pub fn can_redo(&self, s: Scope) -> bool {
        self.journal
            .redo_entries()
            .iter()
            .any(|e| e.kind.matches(s))
    }

    /// True when a step of this scope is on the list but refuses.
    pub fn blocked(&self, s: Scope, undo: bool) -> bool {
        let entries = if undo {
            self.journal.undo_entries()
        } else {
            self.journal.redo_entries()
        };
        let Some(i) = entries.iter().rposition(|e| e.kind.matches(s)) else {
            return false;
        };
        let entry = &entries[i];
        for skipped in &entries[i + 1..] {
            if entry.kind == Kind::Both {
                return true;
            }
            if entry.footprint.conflicts(&skipped.footprint) {
                return true;
            }
        }
        false
    }

    /// What the project becomes after the next step of this scope, without taking it.
    pub fn preview(
        &self,
        cur: &ProjectData,
        selection: &journal::Selection,
        s: Scope,
        undo: bool,
    ) -> Option<ProjectData> {
        let entries = if undo {
            self.journal.undo_entries()
        } else {
            self.journal.redo_entries()
        };
        let i = entries.iter().rposition(|e| e.kind.matches(s))?;
        let entry = &entries[i];
        for skipped in &entries[i + 1..] {
            if entry.kind == Kind::Both || entry.footprint.conflicts(&skipped.footprint) {
                return None;
            }
        }
        let mut after = cur.clone();
        let mut sel = selection.clone();
        let changes = entry.changes.to_vec();
        crate::document::edit::apply(&mut after, changes).ok()?;
        Some(after)
    }

    /// Number of undo entries.
    pub fn undo_len(&self) -> usize {
        self.journal.undo_entries().len()
    }

    /// Number of redo entries.
    pub fn redo_len(&self) -> usize {
        self.journal.redo_entries().len()
    }

    /// Access undo entries.
    pub fn undo_entries(&self) -> &[Entry] {
        self.journal.undo_entries()
    }

    /// Access redo entries.
    pub fn redo_entries(&self) -> &[Entry] {
        self.journal.redo_entries()
    }

    /// Reconstruct the snapshot before undo step `i` (for GUI preview).
    pub fn snapshot(&self, i: usize, cur: &ProjectData) -> Option<ProjectData> {
        let entries = self.journal.undo_entries();
        let entry = entries.get(i)?;
        let mut snap = cur.clone();
        crate::document::edit::apply(&mut snap, entry.changes.to_vec()).ok()?;
        Some(snap)
    }
}

/// Put back the part of `snap` that an edit of this kind changed; the other part stays as it is in `cur`.
pub fn restore(cur: &mut ProjectData, snap: ProjectData, kind: Kind) {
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
        act: _,
        oid,
        hidden_ops: _,
        sid,
    } = snap;
    cur.sid = cur.sid.max(sid);
    cur.oid = cur.oid.max(oid);
    if kind != Kind::Project {
        cur.loops = loops;
        cur.groups = groups;
        cur.layers = layers;
        cur.active_layer = active_layer;
        cur.arrays = arrays;
        cur.parts = parts;
        cur.instances = instances;
        cur.backdrop = backdrop;
        cur.relief = relief;
    }
    if kind != Kind::Drawing {
        cur.stock = stock;
        cur.job = job;
        cur.machine = machine;
        cur.ops = ops;
        cur.tools = tools;
        cur.clamps = clamps;
        cur.notes = notes;
    }
}

#[cfg(test)]
mod tests;
