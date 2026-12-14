//! Undo and redo: snapshots of the project, each tagged with the part of it the edit touched, so the toolbar can step
//! back through drawing changes only while the Edit menu steps back through everything.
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
    fn matches(self, s: Scope) -> bool {
        s == Scope::All || self != Kind::Project
    }
}

pub struct Entry {
    /// The project as it was before the edit (undo) or after it (redo).
    pub snap: ProjectData,
    /// Worked out once the edit is finished; `None` while it may still be going on.
    pub kind: Option<Kind>,
    /// What the step did, as the history shows it ("Resize rectangle"): given by the command that made it, or worked out from the
    /// change itself when the step is classified (`changes::label`). It goes with the step to the redo list and back.
    pub label: Option<String>,
}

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

/// Undo/redo as whole-project snapshots (projects are small, this is simple and robust). Each edit is
/// classified as a change to the drawing, to the rest of the project, or both, so that the toolbar can
/// undo drawing edits only while the Edit menu and Ctrl+Z undo every change.
#[derive(Default)]
pub struct History {
    pub undo: Vec<Entry>,
    pub redo: Vec<Entry>,
    /// True while a continuous edit (a drag or a text edit) has already been recorded.
    pub open: bool,
}

impl History {
    pub fn record(&mut self, d: &ProjectData) {
        self.push(d.clone());
    }
    /// Record a snapshot taken before an edit.
    pub fn push(&mut self, before: ProjectData) {
        self.undo.push(Entry {
            snap: before,
            kind: None,
            label: None,
        });
        if self.undo.len() > 60 {
            self.undo.remove(0);
        }
    }
    /// Record a snapshot taken before an edit, with the name the command gives it.
    pub fn push_named(&mut self, before: ProjectData, label: impl Into<String>) {
        self.push(before);
        if let Some(e) = self.undo.last_mut() {
            e.label = Some(label.into());
        }
    }
    pub fn record_named(&mut self, d: &ProjectData, label: impl Into<String>) {
        self.push_named(d.clone(), label);
    }
    /// Names the last step, if it has no name yet (a command that recorded its snapshot through a helper names it afterwards).
    pub fn name_last(&mut self, label: impl Into<String>) {
        if let Some(e) = self.undo.last_mut().filter(|e| e.label.is_none()) {
            e.label = Some(label.into());
        }
    }
    /// Record once per continuous edit gesture.
    pub fn record_once(&mut self, d: &ProjectData) {
        if !self.open {
            self.record(d);
            self.open = true;
        }
    }

    /// Work out what each recorded edit changed by comparing it with the state after it. Edits that
    /// changed nothing are dropped, and a new edit forgets the redo steps of the same scope.
    pub fn classify(&mut self, cur: &ProjectData) {
        if self.undo.iter().all(|e| e.kind.is_some()) {
            return;
        }
        let n = self.undo.len();
        let mut drop = vec![];
        for i in 0..n {
            if self.undo[i].kind.is_some() {
                continue;
            }
            let after = if i + 1 < n {
                &self.undo[i + 1].snap
            } else {
                cur
            };
            let before = &self.undo[i].snap;
            let (d, p) = (!drawing_eq(before, after), !rest_eq(before, after));
            let label = (self.undo[i].label.is_none() && (d || p))
                .then(|| crate::changes::label(before, after));
            match (d, p) {
                (false, false) => drop.push(i),
                (true, false) => self.undo[i].kind = Some(Kind::Drawing),
                (false, true) => self.undo[i].kind = Some(Kind::Project),
                (true, true) => self.undo[i].kind = Some(Kind::Both),
            }
            if label.is_some() {
                self.undo[i].label = label;
            }
            if let Some(k) = self.undo[i].kind {
                self.redo.retain(|r| match k {
                    Kind::Both => false,
                    Kind::Drawing => r.kind == Some(Kind::Project),
                    Kind::Project => r.kind == Some(Kind::Drawing),
                });
            }
        }
        for i in drop.into_iter().rev() {
            self.undo.remove(i);
        }
    }

    /// One undo (`undo`) or redo step of the given scope on `cur`: puts back the part of the project that the step's edit
    /// touched and records the state it replaced on the opposite list. False when there was nothing to step to.
    pub fn step(&mut self, cur: &mut ProjectData, s: Scope, undo: bool) -> bool {
        self.classify(cur);
        let list = if undo { &mut self.undo } else { &mut self.redo };
        let Some(i) = Self::next(list, s) else {
            return false;
        };
        let e = list.remove(i);
        let kind = e.kind.unwrap_or(Kind::Both);
        let before = cur.clone();
        restore(cur, e.snap, kind);
        let other = if undo { &mut self.redo } else { &mut self.undo };
        other.push(Entry {
            snap: before,
            kind: Some(kind),
            label: e.label,
        });
        true
    }

    /// The name of undo step `i` (an index into `undo`), worked out now if the step is still open. `cur` is the project as it is.
    pub fn undo_label(&self, i: usize, cur: &ProjectData) -> String {
        let Some(e) = self.undo.get(i) else {
            return String::new();
        };
        if let Some(l) = &e.label {
            return l.clone();
        }
        let after = self.undo.get(i + 1).map_or(cur, |n| &n.snap);
        crate::changes::label(&e.snap, after)
    }
    /// The name of redo step `i` (an index into `redo`).
    pub fn redo_label(&self, i: usize) -> String {
        self.redo
            .get(i)
            .and_then(|e| e.label.clone())
            .unwrap_or_default()
    }

    /// The name of the step the next undo (or redo) of this scope would take back, if there is one.
    pub fn next_label(&self, cur: &ProjectData, s: Scope, undo: bool) -> Option<String> {
        if undo {
            Self::next(&self.undo, s).map(|i| self.undo_label(i, cur))
        } else {
            Self::next(&self.redo, s).map(|i| self.redo_label(i))
        }
    }

    /// The last entry of `list` that a step of this scope may take back, whether or not taking it back is allowed (see [`History::next`]).
    pub fn find(list: &[Entry], s: Scope) -> Option<usize> {
        list.iter()
            .rposition(|e| e.kind.is_none_or(|k| k.matches(s)))
    }
    /// The entry the next step of this scope takes back. `None` when there is none, and when the step would undo more than its scope:
    /// a drawing step skips the later steps of the rest, so it refuses a step that changed both parts while such a later step is
    /// still on the list, because putting back that step's rest would revert the later one too. The Edit menu (`Scope::All`) takes
    /// it back in order.
    pub fn next(list: &[Entry], s: Scope) -> Option<usize> {
        let i = Self::find(list, s)?;
        let both = list[i].kind == Some(Kind::Both);
        let later_rest = list[i + 1..].iter().any(|e| e.kind != Some(Kind::Drawing));
        (s == Scope::All || !(both && later_rest)).then_some(i)
    }
    pub fn can_undo(&self, s: Scope) -> bool {
        Self::next(&self.undo, s).is_some()
    }
    pub fn can_redo(&self, s: Scope) -> bool {
        Self::next(&self.redo, s).is_some()
    }
    /// True when a step of this scope is on the list but [`History::next`] refuses it.
    pub fn blocked(&self, s: Scope, undo: bool) -> bool {
        let list = if undo { &self.undo } else { &self.redo };
        Self::find(list, s).is_some() && Self::next(list, s).is_none()
    }
    /// What the project becomes after the next step of this scope, without taking it. `None` when [`History::step`] would not step.
    pub fn preview(&mut self, cur: &ProjectData, s: Scope, undo: bool) -> Option<ProjectData> {
        self.classify(cur);
        let list = if undo { &self.undo } else { &self.redo };
        let e = &list[Self::next(list, s)?];
        let mut after = cur.clone();
        restore(&mut after, e.snap.clone(), e.kind.unwrap_or(Kind::Both));
        Some(after)
    }
}

/// Put back the part of `snap` that an edit of this kind changed; the other part stays as it is in `cur`. The parts are the ones
/// `parts` compares. Every field is named (no `..`), so a new field of `ProjectData` does not compile until it is placed. `sid`,
/// the shape-id counter, and `oid`, the operation-id counter, are not restored: they only ever grow, so undo does not lower them
/// (ids are never handed out again).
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
    // Ids are never handed out again: undo does not lower the counter, even when it puts back the shapes it counted.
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
mod tests {
    use super::*;
    use crate::{arrays, shapes};

    fn project_with_a_circle() -> ProjectData {
        let mut d = shapes::blank_project().data;
        d.loops.clear();
        d.loops.push(shapes::new_circle([20.0, 20.0], 5.0, None));
        d
    }

    type FieldEdit = (&'static str, Kind, fn(&mut ProjectData));

    /// One edit for every compared field, each changing only that field, with the part of the project it belongs to.
    fn one_field_edits() -> Vec<FieldEdit> {
        vec![
            ("loops", Kind::Drawing, |d| {
                d.loops.push(shapes::new_circle([50.0, 20.0], 5.0, None))
            }),
            ("groups", Kind::Drawing, |d| {
                d.groups.push(ShapeGroup {
                    id: 1,
                    name: "logo.svg".into(),
                    locked: false,
                    linked: None,
                    text: None,
                })
            }),
            ("layers", Kind::Drawing, |d| {
                d.add_layer("Cut");
            }),
            ("active_layer", Kind::Drawing, |d| {
                d.active_layer = LayerId::from_wire(1)
            }),
            ("arrays", Kind::Drawing, |d| {
                d.arrays.push(GridArray {
                    id: 1,
                    ..GridArray::default()
                })
            }),
            ("backdrop", Kind::Drawing, |d| {
                d.backdrop = Some(Backdrop {
                    name: "photo.png".into(),
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    aspect: 0.5,
                    opacity: 0.4,
                    visible: true,
                    locked: false,
                    img: "".into(),
                })
            }),
            ("relief", Kind::Drawing, |d| {
                d.relief = Some(Relief {
                    name: "model.stl".into(),
                    nx: 1,
                    ny: 1,
                    res: 1.0,
                    zmax: 1.0,
                    hm: std::sync::Arc::from(""),
                    x: 0.0,
                    y: 0.0,
                    scale: 1.0,
                    edge: false,
                })
            }),
            ("stock", Kind::Project, |d| d.stock.w += 10.0),
            ("job", Kind::Project, |d| d.job.safe += 1.0),
            ("machine", Kind::Project, |d| {
                d.machine = Some(Machine::default())
            }),
            ("ops", Kind::Project, |d| {
                let p = shapes::default_op_params(&d.tools[0].id);
                d.ops.push(Operation {
                    id: crate::ids::OperationId::from_wire(1).unwrap(),
                    name: String::new(),
                    p,
                });
            }),
            ("tools", Kind::Project, |d| d.tools[0].dia += 1.0),
            ("clamps", Kind::Project, |d| {
                d.clamps.push(Clamp {
                    x: 0.0,
                    y: 0.0,
                    w: 10.0,
                    h: 10.0,
                    height: 20.0,
                })
            }),
            ("notes", Kind::Project, |d| {
                d.notes = "Use the 6 mm cutter".into()
            }),
        ]
    }

    type ViewEdit = (&'static str, fn(&mut ProjectData));

    /// The view fields: not compared and not restored, so a change to one is not an undo step. `sid` and `oid` are the id counters: undo
    /// never lowers them, so they are not part of either scope.
    fn view_edits() -> Vec<ViewEdit> {
        vec![
            ("act", |d| d.act = crate::ids::OperationId::from_wire(7)),
            ("hidden_ops", |d| {
                d.hidden_ops = vec![crate::ids::OperationId::from_wire(1).unwrap()]
            }),
            ("sid", |d| d.sid += 1),
            ("oid", |d| d.oid += 1),
        ]
    }

    #[test]
    fn an_edit_of_any_one_compared_field_is_one_undo_step_and_undoing_it_puts_the_old_value_back() {
        for (name, kind, edit) in one_field_edits() {
            let mut d = project_with_a_circle();
            let old = d.clone();
            let mut h = History::default();
            h.record(&d);
            edit(&mut d);
            assert_ne!(d, old, "{name}: the edit changes the project");
            let new = d.clone();
            h.classify(&d);
            assert_eq!(h.undo.len(), 1, "{name}: one undo step");
            assert_eq!(h.undo[0].kind, Some(kind), "{name}: the part it belongs to");
            assert_eq!(
                h.can_undo(Scope::Drawing),
                kind == Kind::Drawing,
                "{name}: the toolbar undoes drawing edits only"
            );
            let s = if kind == Kind::Drawing {
                Scope::Drawing
            } else {
                Scope::All
            };
            assert!(h.step(&mut d, s, true), "{name}: undone");
            assert_eq!(d, old, "{name}: the undo puts the old value back");
            assert!(h.step(&mut d, s, false), "{name}: redone");
            assert_eq!(d, new, "{name}: the redo puts the new value back");
        }
    }

    #[test]
    fn restore_puts_back_the_part_of_its_kind_and_keeps_the_other_part_as_it_is() {
        let edits = one_field_edits();
        let cur = project_with_a_circle();
        let mut snap = cur.clone();
        for (_, _, edit) in &edits {
            edit(&mut snap);
        }
        for (_, edit) in view_edits() {
            edit(&mut snap);
        }
        for kind in [Kind::Drawing, Kind::Project, Kind::Both] {
            let mut want = cur.clone();
            for (_, part, edit) in &edits {
                if kind == Kind::Both || kind == *part {
                    edit(&mut want);
                }
            }
            // the view fields are never restored: they stay as `cur` has them. `sid` is not restored either, but it only ever
            // grows: restoring never lowers the shape-id counter.
            want.sid = want.sid.max(snap.sid);
            want.oid = want.oid.max(snap.oid);
            let mut d = cur.clone();
            restore(&mut d, snap.clone(), kind);
            assert_eq!(d, want, "{kind:?}");
        }
        // undo never lowers the counter, even when the snapshot's is smaller
        let mut d = cur.clone();
        d.sid = snap.sid + 3;
        restore(&mut d, snap.clone(), Kind::Both);
        assert_eq!(
            d.sid,
            snap.sid + 3,
            "restore never lowers the shape-id counter"
        );
        let mut d = cur.clone();
        d.oid = snap.oid + 3;
        restore(&mut d, snap.clone(), Kind::Both);
        assert_eq!(
            d.oid,
            snap.oid + 3,
            "restore never lowers the operation-id counter"
        );
    }

    #[test]
    fn a_view_field_change_is_no_undo_step_and_undo_leaves_it_alone() {
        for (name, edit) in view_edits() {
            let mut d = project_with_a_circle();
            let mut h = History::default();
            h.record(&d);
            edit(&mut d);
            h.classify(&d);
            assert!(
                h.undo.is_empty(),
                "{name}: changing only a view field leaves no step"
            );
            assert!(
                !h.can_undo(Scope::All) && !h.can_undo(Scope::Drawing),
                "{name}: nothing to undo"
            );

            // a view change made before an earlier step stays as it is through that step's undo and redo
            let mut e = project_with_a_circle();
            let mut h = History::default();
            h.record(&e);
            e.loops.push(shapes::new_circle([60.0, 20.0], 3.0, None));
            h.classify(&e);
            edit(&mut e);
            let view = (e.act, e.hidden_ops.clone(), e.sid);
            assert!(h.step(&mut e, Scope::All, true));
            assert_eq!(
                (e.act, e.hidden_ops.clone(), e.sid),
                view,
                "{name}: undo does not touch a view field"
            );
            assert_eq!(e.loops.len(), 1, "{name}: the drawing step goes back");
            assert!(h.step(&mut e, Scope::All, false));
            assert_eq!(
                (e.act, e.hidden_ops.clone(), e.sid),
                view,
                "{name}: redo does not touch it either"
            );
        }
    }

    #[test]
    fn undoing_a_drawing_step_that_changed_shapes_and_layers_puts_both_back() {
        let mut d = project_with_a_circle();
        let old = d.clone();
        let mut h = History::default();
        h.record(&d);
        let id = d.add_layer("Engrave");
        d.active_layer = id;
        d.loops.push(LoopData {
            lay: Some(id),
            ..shapes::new_circle([50.0, 20.0], 5.0, None)
        });
        arrays::create(&mut d, &[1], GridArray::default());
        h.classify(&d);
        assert_eq!(h.undo[0].kind, Some(Kind::Drawing));
        assert!(h.step(&mut d, Scope::Drawing, true));
        assert_eq!(
            d, old,
            "shapes, layers, the active layer and the array all go back"
        );
    }

    /// A step that changed the drawing and the rest atomically: the toolbar (Scope::Drawing) takes back both halves and pushes one
    /// Kind::Both redo entry; the opposite stack never holds a split entry.
    #[test]
    fn an_undo_and_redo_of_a_step_that_changed_both_is_atomic_under_either_scope() {
        for scope in [Scope::Drawing, Scope::All] {
            let mut d = project_with_a_circle();
            let old = d.clone();
            let mut h = History::default();
            h.record(&d);
            let id = d.add_layer("Engrave");
            d.loops[0].lay = Some(id);
            d.stock.w += 10.0;
            let new = d.clone();
            h.classify(&d);
            assert_eq!(h.undo[0].kind, Some(Kind::Both), "{scope:?}");
            assert!(h.step(&mut d, scope, true), "{scope:?}: undone");
            assert_eq!(d, old, "{scope:?}: the drawing and the rest both go back");
            assert!(
                h.undo.is_empty(),
                "{scope:?}: no half of the step stays behind"
            );
            assert_eq!(h.redo.len(), 1, "{scope:?}: one redo entry");
            assert_eq!(
                h.redo[0].kind,
                Some(Kind::Both),
                "{scope:?}: and it is a Kind::Both entry, not a split one"
            );
            assert!(h.step(&mut d, scope, false), "{scope:?}: redone");
            assert_eq!(d, new, "{scope:?}: both halves come back");
            assert!(h.redo.is_empty(), "{scope:?}: nothing left to redo");
            assert_eq!(
                h.undo[0].kind,
                Some(Kind::Both),
                "{scope:?}: the step is whole again"
            );
        }
    }

    /// A pure project step is still skipped by the toolbar, even next to a mixed step.
    #[test]
    fn the_drawing_scope_skips_a_pure_project_step_but_takes_a_mixed_one_whole() {
        let mut d = project_with_a_circle();
        let mut h = History::default();
        h.record(&d);
        d.stock.w += 10.0; // pure project
        let after_stock = d.clone();
        h.record(&d);
        let id = d.add_layer("Engrave");
        d.loops[0].lay = Some(id);
        d.job.safe += 1.0; // mixed
        h.classify(&d);
        assert_eq!(
            h.undo.iter().map(|e| e.kind).collect::<Vec<_>>(),
            vec![Some(Kind::Project), Some(Kind::Both)]
        );
        assert!(h.step(&mut d, Scope::Drawing, true));
        assert_eq!(
            d, after_stock,
            "the mixed step went back whole, and the stock change stayed"
        );
        assert_eq!(
            h.undo.len(),
            1,
            "the pure project step is still there and was not touched"
        );
        assert_eq!(h.undo[0].kind, Some(Kind::Project));
        assert!(
            !h.can_undo(Scope::Drawing),
            "only a pure project step is left, which the toolbar skips"
        );
    }

    /// A project with two shapes, each carrying a manual tab at a different place along its bottom edge, and a profile
    /// operation that uses both. The tabs are anchored to the shapes (`OpParams::tab_pts`), so they live in the rest of the
    /// project while the shapes live in the drawing: every edit here changes both parts.
    fn project_with_manual_tabs() -> ProjectData {
        let mut d = project_with_a_circle();
        d.loops.clear();
        let p = shapes::default_op_params(&d.tools[0].id);
        d.ops.push(Operation {
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            name: String::new(),
            p,
        });
        d.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [50.0, 40.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_rect(
            [60.0, 10.0],
            [100.0, 40.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        ));
        crate::ids::normalize(&mut d);
        let mut tabs = vec![];
        for (i, along) in [(0usize, 0.25), (1, 0.75)] {
            let b = shapes::bbox(&d.loops[i]).unwrap();
            let id = d.loops[i].id;
            tabs.push(
                shapes::tab_anchor(&d.loops, id, [b[0] + along * (b[2] - b[0]), b[1]]).unwrap(),
            );
        }
        d.ops[0].p.tab_pts = Some(tabs);
        d
    }

    /// The manual tabs resolved to points on their shapes, in the order they are stored.
    fn tab_points(d: &ProjectData) -> Vec<[f64; 2]> {
        d.ops[0]
            .p
            .tab_pts
            .as_ref()
            .unwrap()
            .iter()
            .map(|t| {
                shapes::tab_resolve(&d.loops, crate::ids::OperationId::from_wire(1).unwrap(), t)
                    .unwrap()
                    .0
            })
            .collect()
    }

    /// Delete, Mirror and Rotate of shapes with manual tabs: undo and redo under both scopes, with the tabs following the shapes
    /// exactly (never lost, never left on a stale shape) and no split entry left on either stack.
    #[test]
    fn tab_carrying_edits_undo_and_redo_atomically_under_both_scopes() {
        type Edit = (&'static str, fn(&mut ProjectData));
        let edits: [Edit; 3] = [
            ("delete", |d| {
                let gone = d.loops.remove(1).id;
                for o in &mut d.ops {
                    if let Some(v) = o.p.tab_pts.as_mut() {
                        v.retain(|t| t.s != gone);
                    }
                }
            }),
            ("mirror", |d| {
                let sel: std::collections::BTreeSet<u64> =
                    d.loops.iter().map(|l| l.id.get()).collect();
                let tabs0 = shapes::tab_positions(&d.loops, &d.ops, &sel);
                assert!(shapes::mirror_selection(
                    &mut d.loops,
                    &mut d.ops,
                    &sel,
                    true,
                    &tabs0
                ));
            }),
            ("rotate", |d| {
                let sel: std::collections::BTreeSet<u64> =
                    d.loops.iter().map(|l| l.id.get()).collect();
                let b = shapes::bbox_many(d.loops.iter().filter(|l| sel.contains(&l.id.get())))
                    .unwrap();
                let pivot = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                let tabs0 = shapes::tab_positions(&d.loops, &d.ops, &sel);
                shapes::rotate_selection(&mut d.loops, &mut d.ops, &sel, pivot, 90.0, &tabs0);
            }),
        ];
        for (name, edit) in edits {
            for scope in [Scope::Drawing, Scope::All] {
                let mut d = project_with_manual_tabs();
                let old = d.clone();
                let mut h = History::default();
                h.record(&d);
                edit(&mut d);
                let new = d.clone();
                h.classify(&d);
                assert_eq!(h.undo.len(), 1, "{name}/{scope:?}: one step");
                assert_eq!(
                    h.undo[0].kind,
                    Some(Kind::Both),
                    "{name}/{scope:?}: shapes and their tabs changed together"
                );
                assert_eq!(
                    tab_points(&d).len(),
                    tab_points(&new).len(),
                    "{name}/{scope:?}: the edit keeps every tab"
                );

                // undo: every tab is back exactly where it was, on the shape it belongs to
                assert!(h.step(&mut d, scope, true), "{name}/{scope:?}: undone");
                assert_eq!(
                    d, old,
                    "{name}/{scope:?}: the shapes and their tabs are back"
                );
                assert_eq!(
                    tab_points(&d),
                    tab_points(&old),
                    "{name}/{scope:?}: the tabs sit where they started"
                );
                assert_eq!(
                    h.undo.iter().filter(|e| e.kind == Some(Kind::Both)).count(),
                    0,
                    "{name}/{scope:?}: no half step stays"
                );
                assert_eq!(h.redo.len(), 1, "{name}/{scope:?}: one redo entry");
                assert_eq!(
                    h.redo[0].kind,
                    Some(Kind::Both),
                    "{name}/{scope:?}: and it is the whole step"
                );

                // redo: the tabs follow the shapes the same way they did the first time
                assert!(h.step(&mut d, scope, false), "{name}/{scope:?}: redone");
                assert_eq!(
                    d, new,
                    "{name}/{scope:?}: the shapes and their tabs are forward again"
                );
                assert_eq!(
                    tab_points(&d),
                    tab_points(&new),
                    "{name}/{scope:?}: the tabs moved with their shapes"
                );
                assert!(
                    h.redo.is_empty() && h.undo.len() == 1,
                    "{name}/{scope:?}: no split entry on either stack"
                );
                assert_eq!(
                    h.undo[0].kind,
                    Some(Kind::Both),
                    "{name}/{scope:?}: the step is whole"
                );
            }
        }
    }

    #[test]
    fn the_drawing_scope_skips_project_changes_and_the_all_scope_does_not() {
        let mut d = project_with_a_circle();
        let mut h = History::default();
        h.record(&d);
        d.loops.push(shapes::new_circle([50.0, 20.0], 5.0, None)); // a drawing edit
        h.record(&d);
        d.stock.w += 10.0; // then a project edit
        let w = d.stock.w;
        assert!(h.step(&mut d, Scope::Drawing, true));
        assert_eq!(d.loops.len(), 1, "the drawing edit is undone");
        assert_eq!(d.stock.w, w, "the stock change stays");
        assert!(h.step(&mut d, Scope::All, true));
        assert_eq!(
            d.stock.w,
            w - 10.0,
            "the all-scope step goes back through the stock change"
        );
    }

    #[test]
    fn redo_puts_the_undone_edit_back() {
        let mut d = project_with_a_circle();
        let mut h = History::default();
        h.record(&d);
        d.loops.push(shapes::new_circle([50.0, 20.0], 5.0, None));
        assert!(h.step(&mut d, Scope::All, true));
        assert_eq!(d.loops.len(), 1);
        assert!(h.can_redo(Scope::All));
        assert!(h.step(&mut d, Scope::All, false));
        assert_eq!(d.loops.len(), 2);
        assert!(!h.step(&mut d, Scope::All, false), "nothing left to redo");
    }

    #[test]
    fn an_edit_that_changed_nothing_leaves_no_step() {
        let mut d = project_with_a_circle();
        let mut h = History::default();
        h.record(&d);
        assert!(!h.step(&mut d, Scope::All, true));
        assert!(!h.can_undo(Scope::All));
    }

    #[test]
    fn steps_carry_their_names_to_redo_and_back() {
        let mut d = project_with_a_circle();
        let mut h = History::default();
        h.record(&d);
        shapes::translate(&mut d.loops[0], 5.0, 0.0);
        assert_eq!(
            h.next_label(&d, Scope::All, true).as_deref(),
            Some("Move circle"),
            "named while the step is still open"
        );
        h.record_named(&d, "Mirror horizontally");
        shapes::translate(&mut d.loops[0], 0.0, 1.0);
        assert_eq!(
            h.undo_label(1, &d),
            "Mirror horizontally",
            "a command's own name wins"
        );
        assert!(h.step(&mut d, Scope::All, true));
        assert_eq!(h.redo_label(0), "Mirror horizontally");
        assert_eq!(
            h.next_label(&d, Scope::All, true).as_deref(),
            Some("Move circle")
        );
        assert!(h.step(&mut d, Scope::All, false));
        assert_eq!(h.undo_label(1, &d), "Mirror horizontally");
        assert_eq!(
            h.undo[0].label.as_deref(),
            Some("Move circle"),
            "classified with its name"
        );
    }

    #[test]
    fn only_the_last_sixty_steps_are_kept() {
        let mut d = project_with_a_circle();
        let mut h = History::default();
        for _ in 0..70 {
            h.record(&d);
            d.stock.w += 1.0;
        }
        assert_eq!(h.undo.len(), 60);
    }

    #[test]
    fn a_new_drawing_edit_forgets_the_redo_of_drawing_edits_but_keeps_project_redo() {
        let mut d = project_with_a_circle();
        let mut h = History::default();
        h.record(&d);
        d.stock.w += 5.0; // project edit
        assert!(h.step(&mut d, Scope::All, true)); // undone: a project redo exists
        h.record(&d);
        d.loops.push(shapes::new_circle([60.0, 20.0], 3.0, None)); // a new drawing edit
        h.classify(&d);
        assert!(
            h.can_redo(Scope::All),
            "the stock redo survives a drawing edit"
        );
        assert!(!h.can_redo(Scope::Drawing));
    }
}
