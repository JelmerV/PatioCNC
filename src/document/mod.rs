//! The open project: the only writer of its data. Every user edit goes through [`Document::edit`] (one undo step) or
//! [`Document::edit_continuous`] (one undo step for a whole drag or typing session), which run `ids::normalize` and
//! `shapes::repair_refs` after the change, record the step, bump the edit version and say which part of the project changed.
//! There is no `&mut ProjectData` accessor and no other mutation closure: view state (`act`, `hidden_ops`), the automatic
//! syncs with the tool library and the machine list, and the scratch copies of tool previews each have a narrow method.
//!
//! The GUI, the CLI, tests and fuzz runs all edit a project through it (`docs/architecture/document.md`).
use crate::history::{self, History, Scope};
use crate::ids::OperationId;
use crate::model::{LoopData, Machine, ProjectData, ProjectFile, Tool};
use crate::{ids, machines, shapes, toollib};
use std::collections::BTreeSet;
use std::sync::Arc;

pub mod edit;
pub mod journaled;
mod delta;

/// Which part of the project an edit (or an undo/redo step) changed ("Drawing, rest and view" in the spec).
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed {
    /// The drawing: shapes, groups, layers, the active layer, live arrays, relief, backdrop.
    pub drawing: bool,
    /// The rest: stock, job, machine, operations, cutters, clamps, notes. (The id counters `sid` and `oid` are in neither part: undo never lowers them.)
    pub rest: bool,
}

impl Changed {
    /// Whether anything changed.
    pub fn any(self) -> bool {
        self.drawing || self.rest
    }
}

/// An open continuous gesture: its undo snapshot is the open entry on top of `hist.undo`.
struct ContinuousEdit {
    /// Whether the project had unsaved changes before the gesture: a gesture that ends where it began puts this back.
    before_modified: bool,
}

/// Edit versions of a scratch copy start here, so the memos of a preview never match a version the real project reaches later.
const SCRATCH_VER: u64 = 1 << 63;

/// The open project with its undo history, selection and save state.
pub struct Document {
    /// Private, with no `&mut` accessor and no unrestricted closure: [`Document::edit`] and [`Document::edit_continuous`] are the
    /// way to change it (`tests/document_lint.rs` checks this file for others).
    file: ProjectFile,
    hist: History,
    sel: BTreeSet<u64>,
    edit_ver: u64,
    edit_snap: Option<(u64, Arc<ProjectData>)>,
    /// `history::part_fingerprints` of the data at an edit version, so a continuous frame hashes the project once, not twice.
    edit_fp: Option<(u64, (u64, u64))>,
    continuous: Option<ContinuousEdit>,
    path: String,
    modified: bool,
    /// The project as it was when last opened or saved (the comparison window); `None` for one never saved.
    saved: Option<ProjectData>,
}

impl Default for Document {
    fn default() -> Self {
        Document::new(shapes::blank_project(), String::new())
    }
}

impl Document {
    /// A document for a project just opened, made, recovered or loaded as a sample: ids normalized, references repaired, empty
    /// history, nothing selected, no unsaved changes.
    pub fn new(mut file: ProjectFile, path: String) -> Document {
        ids::normalize(&mut file.data);
        shapes::repair_refs(&mut file.data);
        Document {
            file,
            hist: History::default(),
            sel: BTreeSet::new(),
            edit_ver: 0,
            edit_snap: None,
            edit_fp: None,
            continuous: None,
            path,
            modified: false,
            saved: None,
        }
    }

    /// Replaces this document with a new one (open, new, recovery, sample) without lowering the edit version, so memos keyed on
    /// it never mistake the new project for the old one.
    pub fn replace(&mut self, file: ProjectFile, path: String) {
        let ver = self.edit_ver;
        *self = Document::new(file, path);
        self.edit_ver = ver;
        self.bump();
    }

    pub fn file(&self) -> &ProjectFile {
        &self.file
    }
    pub fn data(&self) -> &ProjectData {
        &self.file.data
    }

    /// A shared snapshot of the data for the current edit version, cloned at most once per edit.
    pub fn edit_snapshot(&mut self) -> Arc<ProjectData> {
        if let Some((ver, snap)) = &self.edit_snap {
            if *ver == self.edit_ver {
                return Arc::clone(snap);
            }
        }
        let snap = Arc::new(self.file.data.clone());
        self.edit_snap = Some((self.edit_ver, Arc::clone(&snap)));
        snap
    }

    fn bump(&mut self) {
        self.edit_ver = self.edit_ver.wrapping_add(1);
        self.edit_snap = None;
        self.edit_fp = None;
    }

    /// The fingerprints of the data as it is now, worked out at most once per edit version (every change of the fingerprinted
    /// data bumps the version, as the memos keyed on it rely on; view state is not fingerprinted).
    fn fingerprints(&mut self) -> (u64, u64) {
        match self.edit_fp {
            Some((v, fp)) if v == self.edit_ver => fp,
            _ => {
                let fp = history::part_fingerprints(&self.file.data);
                self.edit_fp = Some((self.edit_ver, fp));
                fp
            }
        }
    }

    fn fix_up(d: &mut ProjectData) {
        ids::normalize(d);
        shapes::repair_refs(d);
    }

    fn changed_between(a: (u64, u64), b: (u64, u64)) -> Changed {
        Changed {
            drawing: a.0 != b.0,
            rest: a.1 != b.1,
        }
    }

    /// One discrete undo step named `label` (or, when `None`, by `changes::label`). Closes an open continuous step first.
    /// When nothing changed there is no step, the edit version stays and `Changed::default()` comes back.
    pub fn edit<R>(
        &mut self,
        label: Option<&str>,
        f: impl FnOnce(&mut ProjectData) -> R,
    ) -> (R, Changed) {
        self.end_continuous();
        let before = self.file.data.clone();
        let r = f(&mut self.file.data);
        Self::fix_up(&mut self.file.data);
        let changed = Changed {
            drawing: !history::drawing_eq(&before, &self.file.data),
            rest: !history::rest_eq(&before, &self.file.data),
        };
        if changed.any() {
            let changes = delta::derive(&before, &self.file.data);
            let label = label
                .map(|l| l.to_string())
                .unwrap_or_else(|| crate::changes::label(&before, &self.file.data));
            let mut selection = self.sel.iter().copied().map(crate::ids::ObjectId::from_wire).collect();
            let _ = self
                .hist
                .record_changes(&mut self.file.data, &mut selection, label, changes);
            self.sel = selection.into_iter().map(|id| id.get()).collect();
            self.bump();
            self.modified = true;
        }
        (r, changed)
    }

    /// One frame of a continuous edit (a drag, a slider, typing a value): joins the open gesture or opens one, which takes the
    /// only undo snapshot of the gesture. `Changed` says what this frame changed (a frame that moves a shape back towards where it
    /// started is a change too), and every frame that changed something bumps the edit version. [`Document::end_continuous`]
    /// closes the gesture into one undo step, or none when it ended where it began.
    ///
    /// The gesture opens at its first frame that changes something, so a panel can run its widgets through this every frame: a
    /// frame that changes nothing costs one fingerprint (the one from before the frame is kept per edit version), takes no
    /// snapshot and opens no gesture. The snapshot of the state before the gesture is the shared [`Document::edit_snapshot`] when
    /// it is current, so it is cloned at most once per edit version.
    pub fn edit_continuous<R>(
        &mut self,
        label: Option<&str>,
        f: impl FnOnce(&mut ProjectData) -> R,
    ) -> (R, Changed) {
        let ver = self.edit_ver;
        // the state before this frame, kept only when this frame may open the gesture
        let before = if self.continuous.is_none() {
            Some(self.take_snapshot())
        } else {
            None
        };
        let fp0 = self.fingerprints();
        let r = f(&mut self.file.data);
        let mut fp1 = history::part_fingerprints(&self.file.data);
        if fp1 != fp0 {
            Self::fix_up(&mut self.file.data);
            fp1 = history::part_fingerprints(&self.file.data);
        }
        let changed = Self::changed_between(fp0, fp1);
        match before {
            Some(snap) if changed.any() => {
                let before_data = Arc::try_unwrap(snap).unwrap_or_else(|a| (*a).clone());
                let changes = delta::derive(&before_data, &self.file.data);
                let label = label
                    .map(|l| l.to_string())
                    .unwrap_or_else(|| crate::changes::label(&before_data, &self.file.data));
                let mut selection = self.sel.iter().copied().map(crate::ids::ObjectId::from_wire).collect();
                let _ = self
                    .hist
                    .record_changes(&mut self.file.data, &mut selection, label, changes);
                self.sel = selection.into_iter().map(|id| id.get()).collect();
                self.hist.open = true;
                self.continuous = Some(ContinuousEdit {
                    before_modified: self.modified,
                });
            }
            // nothing changed: the snapshot is still the current one
            Some(snap) => self.edit_snap = Some((ver, snap)),
            None => {}
        }
        if changed.any() {
            self.bump();
            self.modified = true;
            self.edit_fp = Some((self.edit_ver, fp1));
        }
        (r, changed)
    }

    /// The current snapshot, taken out of the cache (cloned from the data when the cache is stale).
    fn take_snapshot(&mut self) -> Arc<ProjectData> {
        match self.edit_snap.take() {
            Some((v, snap)) if v == self.edit_ver => snap,
            _ => Arc::new(self.file.data.clone()),
        }
    }

    /// Whether a continuous gesture is open.
    pub fn in_continuous(&self) -> bool {
        self.continuous.is_some()
    }

    /// Closes the open continuous gesture, if any. One that ended exactly where it began leaves no undo step, keeps the redo list
    /// and puts the unsaved-changes flag back as it was; any other becomes one classified undo step.
    pub fn end_continuous(&mut self) {
        let Some(c) = self.continuous.take() else {
            return;
        };
        self.hist.open = false;
        // With the journal, the continuous gesture is recorded on each frame.
        // Net-zero gestures are handled by the journal's gesture coalescing.
        self.modified = c.before_modified || self.modified;
    }

    /// One undo step of `scope`. Closes an open continuous step first; afterwards ids are normalized (the id counters are
    /// never lowered), dangling references repaired and the selection pruned to shapes that still exist. `None` when there is
    /// nothing to undo and when the step is refused ([`Document::step_refused`]).
    pub fn undo(&mut self, scope: Scope) -> Option<Changed> {
        self.step(scope, true)
    }
    /// One redo step of `scope`, like [`Document::undo`].
    pub fn redo(&mut self, scope: Scope) -> Option<Changed> {
        self.step(scope, false)
    }

    /// True when a step of `scope` is on the list but [`Document::undo`] (or redo) refuses it: [`History::next`] refuses it, or it
    /// is a drawing step after which the reference repair would change the rest. Such a step takes away a shape that a manual tab
    /// or another reference of the rest points at; the repair would drop that reference, and since a drawing redo puts back only
    /// the drawing, it would not come back. The Edit menu (`Scope::All`) takes such a step back together with the rest.
    pub fn step_refused(&mut self, scope: Scope, undo: bool) -> bool {
        self.end_continuous();
        self.hist.blocked(scope, undo) || self.repair_touches_rest(scope, undo)
    }

    fn repair_touches_rest(&mut self, scope: Scope, undo: bool) -> bool {
        if scope != Scope::Drawing {
            return false;
        }
        let selection = self.sel.iter().copied().map(crate::ids::ObjectId::from_wire).collect();
        let Some(stepped) = self.hist.preview(&self.file.data, &selection, scope, undo) else {
            return false;
        };
        let mut repaired = stepped.clone();
        Self::fix_up(&mut repaired);
        !history::rest_eq(&repaired, &stepped)
    }

    fn step(&mut self, scope: Scope, undo: bool) -> Option<Changed> {
        self.end_continuous();
        if self.repair_touches_rest(scope, undo) {
            return None;
        }
        let fp0 = self.fingerprints();
        let mut selection = self.sel.iter().copied().map(crate::ids::ObjectId::from_wire).collect();
        let changed = self
            .hist
            .step(&mut self.file.data, &mut selection, scope, undo)
            .ok()??;
        self.sel = selection.into_iter().map(|id| id.get()).collect();
        Self::fix_up(&mut self.file.data);
        // shapes, Part shapes and instances share one id space, so a selection of any of them survives while it exists
        let live = crate::ids::all_ids(&self.file.data);
        self.sel
            .retain(|id| live.contains(&crate::ids::ObjectId::from_wire(*id)));
        self.bump();
        self.modified = true;
        let fp1 = self.fingerprints();
        Some(Self::changed_between(fp0, fp1))
    }

    /// Chooses the operation the panels show. View state: no undo step, no edit version, no unsaved change.
    pub fn set_active_op(&mut self, id: Option<OperationId>) {
        self.file.data.act = id;
    }
    /// The operations hidden in the 3D view. View state, like [`Document::set_active_op`].
    pub fn set_hidden_ops(&mut self, ids: Vec<OperationId>) {
        self.file.data.hidden_ops = ids;
    }
    /// Hides or shows one operation in the 3D view. View state.
    pub fn toggle_hidden_op(&mut self, id: OperationId) {
        let h = &mut self.file.data.hidden_ops;
        if let Some(i) = h.iter().position(|x| *x == id) {
            h.remove(i);
        } else {
            h.push(id);
        }
    }

    /// The automatic sync with the tool library: operations whose cutter is not in `tools` move to its first cutter
    /// (`toollib::reassign_missing`) and the project's cutter list becomes `tools`. Nothing else is touched and no undo step is
    /// recorded. Bumps the edit version when anything changed; marks the project dirty only when `mark_dirty_if_changed`.
    /// Returns how many operations moved.
    pub fn sync_tools(&mut self, tools: Vec<Tool>, mark_dirty_if_changed: bool) -> usize {
        let d = &mut self.file.data;
        let n = toollib::reassign_missing(&mut d.ops, &tools);
        let changed = n > 0 || d.tools != tools;
        d.tools = tools;
        if changed {
            self.bump();
            if mark_dirty_if_changed {
                self.modified = true;
            }
        }
        n
    }

    /// The automatic sync with the machine list: the project's machine copy and safe Z follow `machine`
    /// (`machines::apply_to_project`), keeping the post of `keep_post` when given (`machines::apply_keeping_post`). Nothing else is
    /// touched and no undo step is recorded. Bumps the edit version when anything changed; marks the project dirty only when
    /// `mark_dirty_if_changed`. True when anything changed.
    pub fn sync_machine(
        &mut self,
        machine: &Machine,
        keep_post: Option<&Machine>,
        mark_dirty_if_changed: bool,
    ) -> bool {
        let d = &mut self.file.data;
        let before = (d.machine.clone(), d.job.safe);
        match keep_post {
            Some(k) => machines::apply_keeping_post(d, machine, k),
            None => machines::apply_to_project(d, machine),
        }
        let changed =
            (d.machine.as_ref(), d.job.safe.to_bits()) != (before.0.as_ref(), before.1.to_bits());
        if changed {
            self.bump();
            if mark_dirty_if_changed {
                self.modified = true;
            }
        }
        changed
    }

    /// Swaps in a scratch copy (the same project and selection, an empty history) for a tool preview and returns the real
    /// document; [`Document::restore_scratch`] puts it back untouched.
    pub fn take_scratch(&mut self) -> Document {
        let scratch = Document {
            file: self.file.clone(),
            hist: History::default(),
            sel: self.sel.clone(),
            edit_ver: self.edit_ver | SCRATCH_VER,
            edit_snap: None,
            edit_fp: None,
            continuous: None,
            path: self.path.clone(),
            modified: self.modified,
            saved: None,
        };
        std::mem::replace(self, scratch)
    }

    /// In-place Part editing: a document over `data` (`parts::edit_session`) with its own empty history and selection, the same path
    /// and save state, and an edit version past this one's, so memos keyed on it never mistake one project for the other. The real
    /// document waits beside it and takes the result back with [`Document::follow`] and one `edit`.
    pub fn session(&self, data: ProjectData) -> Document {
        let mut file = self.file.clone();
        file.data = data;
        let mut d = Document::new(file, self.path.clone());
        d.edit_ver = self.edit_ver;
        d.modified = self.modified;
        d.bump();
        d
    }

    /// Moves this document's edit version past `other`'s (a session document coming back), so nothing keyed on the session's
    /// versions is taken for this project.
    pub fn follow(&mut self, other: &Document) {
        self.edit_ver = self.edit_ver.max(other.edit_ver & !SCRATCH_VER);
        self.bump();
    }

    /// Puts back the document [`Document::take_scratch`] returned and gives the data the preview left in the scratch copy.
    pub fn restore_scratch(&mut self, orig: Document) -> ProjectData {
        std::mem::replace(self, orig).file.data
    }

    /// The undo history (its labels, for the History window).
    pub fn history(&self) -> &History {
        &self.hist
    }
    /// The selected shapes, by id.
    pub fn selection(&self) -> &BTreeSet<u64> {
        &self.sel
    }
    pub fn set_selection(&mut self, mut sel: BTreeSet<u64>) {
        sel.retain(|&id| id < crate::ids::EXPANDED_ID);
        self.sel = sel;
    }
    /// The selection to change in place (it is not project data: no undo step).
    pub fn sel_mut(&mut self) -> &mut BTreeSet<u64> {
        &mut self.sel
    }
    /// Counts up whenever the data changes: edits, undo/redo, open, new, syncs.
    pub fn edit_ver(&self) -> u64 {
        self.edit_ver
    }
    /// Whether the project has unsaved changes.
    pub fn dirty(&self) -> bool {
        self.modified
    }
    /// Forgets unsaved changes without pretending the data changed (after saving, or opening).
    pub fn clear_dirty(&mut self) {
        self.modified = false;
    }
    /// Marks the project changed without an edit (recovery, scenes, tests): bumps the edit version and sets the flag.
    pub fn mark_dirty(&mut self) {
        self.bump();
        self.modified = true;
    }
    /// The project was saved to `path`: the path is kept, the flag cleared and the saved copy taken.
    pub fn mark_saved(&mut self, path: &str) {
        self.path = path.to_string();
        self.modified = false;
        self.capture_saved_data();
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn set_path(&mut self, path: String) {
        self.path = path;
    }
    /// The project as it was when last opened or saved.
    pub fn saved_data(&self) -> Option<&ProjectData> {
        self.saved.as_ref()
    }
    /// Takes the current data as the saved copy.
    pub fn capture_saved_data(&mut self) {
        self.saved = Some(self.file.data.clone());
    }

    // ----------------------------------------------------------------------------------------------------------- queries

    /// True when a selected shape belongs to a locked imported drawing or is on a locked layer.
    pub fn sel_locked(&self) -> bool {
        if self.sel.is_empty() {
            return false;
        }
        let d = &self.file.data;
        d.loops
            .iter()
            .filter(|l| self.sel.contains(&l.id.get()))
            .any(|l| loop_locked_ref_in(d, l))
            || d.instances
                .iter()
                .any(|i| self.sel.contains(&i.id.get()) && i.lock)
    }

    /// True when shape `id` belongs to a locked imported drawing or is on a locked layer.
    pub fn loop_locked(&self, id: u64) -> bool {
        let d = &self.file.data;
        d.loops
            .iter()
            .find(|l| l.id.get() == id)
            .is_some_and(|l| loop_locked_ref_in(d, l))
    }

    /// True when shape `l` belongs to a locked imported drawing or is on a locked layer.
    pub fn loop_locked_ref(&self, l: &LoopData) -> bool {
        loop_locked_ref_in(&self.file.data, l)
    }

    /// A shape on a hidden layer: not drawn, not picked, not in a selection box.
    pub fn loop_hidden(&self, id: u64) -> bool {
        let d = &self.file.data;
        d.loops
            .iter()
            .find(|l| l.id.get() == id)
            .is_some_and(|l| d.shape_hidden(l))
    }

    /// The layer a new shape goes on (none = the first layer).
    pub fn new_shape_layer(&self) -> Option<ids::LayerId> {
        new_shape_layer_in(&self.file.data)
    }

    /// Puts new shapes on the layer new shapes go on.
    pub fn stamp_layer(&self, ls: &mut [LoopData]) {
        stamp_layer_in(&self.file.data, ls)
    }

    /// The shape under a point of the drawing, hidden layers left out; else the placed Part instance there.
    pub fn pick_shape(&self, p: [f64; 2], tol: f64) -> Option<u64> {
        let d = &self.file.data;
        shapes::pick_where(&d.loops, p, tol, |l| !d.shape_hidden(l))
            .and_then(|i| d.loops.get(i))
            .map(|l| l.id.get())
            .or_else(|| crate::parts::pick_instance(d, p, tol))
    }

    /// The shape under `p` in Operations: a top-level shape, else a feature of a placed Part (its Part shape's id).
    pub fn pick_feature(&self, p: [f64; 2], tol: f64) -> Option<u64> {
        let d = &self.file.data;
        shapes::pick_where(&d.loops, p, tol, |l| !d.shape_hidden(l))
            .and_then(|i| d.loops.get(i))
            .map(|l| l.id.get())
            .or_else(|| crate::parts::pick_feature(d, p, tol).map(|(s, _)| s))
    }

    /// Shape ids belonging to the same text or user group as `seed`.
    pub fn unit_of(&self, seed: &[u64]) -> Vec<u64> {
        crate::selection::unit_of(&self.file.data, seed)
    }

    /// All shapes belonging to the same unit (text or group) as shape `id`.
    pub fn text_siblings(&self, id: u64) -> Vec<u64> {
        self.unit_of(&[id])
    }
}

/// Whether `l` is locked, by its own flag or by its group's.
pub fn loop_locked_ref_in(d: &ProjectData, l: &LoopData) -> bool {
    d.shape_locked(l)
        || l.grp
            .is_some_and(|g| d.groups.iter().any(|x| x.id == g && x.locked))
}

/// The layer a new shape goes on in `d` (none = the first layer).
pub fn new_shape_layer_in(d: &ProjectData) -> Option<ids::LayerId> {
    let active = d.active_layer;
    (active != ids::LayerId::FIRST && d.layers.iter().any(|l| l.id == active)).then_some(active)
}

/// Puts new shapes on the layer new shapes go on in `d`: for use inside an edit, where only the data is at hand.
pub fn stamp_layer_in(d: &ProjectData, ls: &mut [LoopData]) {
    let lay = new_shape_layer_in(d);
    for l in ls {
        l.lay = lay;
    }
}

#[cfg(test)]
mod tests;
