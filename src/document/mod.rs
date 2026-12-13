//! The open project: the only writer of its data. Every user edit goes through [`Document::edit`] (one undo step) or
//! [`Document::edit_continuous`] (one undo step for a whole drag or typing session), which run `ids::normalize` and
//! `shapes::repair_refs` after the change, record the step, bump the edit version and say which part of the project changed.
//! The history is the inverse journal (`history::journal`): these two writers are the private delta adapter of the writer
//! migration (`derive`), which compares a transient copy of the state before the edit with the state after it and keeps only
//! the typed inverse.
//! There is no `&mut ProjectData` accessor and no other mutation closure: view state (`act`, `hidden_ops`), the automatic
//! syncs with the tool library and the machine list, and the scratch copies of tool previews each have a narrow method.
//!
//! The GUI, the CLI, tests and fuzz runs all edit a project through it (`docs/architecture/document.md`).
use crate::history::journal::{prune_selection, Gesture, Selection};
use crate::history::{self, History, Scope};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Machine, ProjectData, ProjectFile, Tool};
use crate::{ids, shapes};
use std::collections::BTreeSet;
use std::sync::Arc;

mod derive;
mod draft;
pub mod edit;
pub mod journaled;
pub(crate) mod label;

#[cfg(test)]
pub(crate) use derive::changes as derive_changes;
pub use draft::Draft;
use edit::{Change, EditError};
use journaled::LibrarySync;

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

/// An open continuous gesture. Its transient copy of the state before it becomes one journal entry when it closes.
struct ContinuousEdit {
    /// The project before the gesture's first changing frame. Silent syncs during the gesture are applied to it too, so
    /// they never become part of the step.
    before: Arc<ProjectData>,
    /// The selection before the gesture.
    before_sel: Selection,
    /// The label given by the frame that opened the gesture.
    label: Option<String>,
    /// Whether the project had unsaved changes before the gesture: a gesture that ends where it began puts this back.
    before_modified: bool,
}

fn typed(sel: &BTreeSet<u64>) -> Selection {
    sel.iter().map(|id| ObjectId::from_wire(*id)).collect()
}

fn untyped(sel: Selection) -> BTreeSet<u64> {
    sel.into_iter().map(ObjectId::get).collect()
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
    /// An open typed gesture ([`Document::apply_continuous`]) and whether the project was dirty before it.
    gesture: Option<(Gesture, bool)>,
    /// Library syncs that arrived during a typed gesture: applied in order when it closes.
    deferred: Vec<LibrarySync>,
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
            gesture: None,
            deferred: Vec::new(),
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
        let sel = typed(&self.sel);
        let changed = self.record_since(&before, sel, label);
        if changed.any() {
            self.bump();
            self.modified = true;
        }
        (r, changed)
    }

    /// The adapter: records the difference between `before` and the current data as one journal step (none when only view
    /// fields or id counters changed) and prunes deleted objects from the selection (M7). `sel_before` is the selection
    /// before the edit.
    fn record_since(
        &mut self,
        before: &ProjectData,
        sel_before: Selection,
        label: Option<&str>,
    ) -> Changed {
        let forward = derive::changes(before, &self.file.data);
        let changed = derive::changed(&forward);
        if !changed.any() {
            return changed;
        }
        let inverse = derive::changes(&self.file.data, before);
        let label = label.map_or_else(
            || crate::changes::label(before, &self.file.data),
            str::to_string,
        );
        let mut sel = typed(&self.sel);
        prune_selection(&self.file.data, &mut sel);
        self.hist
            .push_derived(label, changed, inverse, &forward, &sel_before, &sel);
        self.sel = untyped(sel);
        changed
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
        // A frame that changes something during a typed gesture starts a gesture of its own: the typed one ends at the
        // state before this frame. Panels run their widgets through here every frame, so a frame that changes nothing
        // leaves it open.
        let typed_open = changed.any() && self.gesture.is_some();
        if let (true, Some(snap)) = (typed_open, &before) {
            let after = std::mem::replace(&mut self.file.data, (**snap).clone());
            self.commit_gesture();
            self.file.data = after;
        }
        match before {
            Some(snap) if changed.any() => {
                self.continuous = Some(ContinuousEdit {
                    before: snap,
                    before_sel: typed(&self.sel),
                    label: label.map(str::to_string),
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
        if typed_open {
            // syncs that waited for the typed gesture: applied now, and to the new gesture's starting copy
            self.flush_syncs();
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
        self.continuous.is_some() || self.gesture.is_some()
    }

    /// Closes the open continuous gesture, if any. One that ended exactly where it began leaves no undo step, keeps the redo list
    /// and puts the unsaved-changes flag back as it was; any other becomes one classified undo step.
    pub fn end_continuous(&mut self) {
        self.close_gesture();
        let Some(c) = self.continuous.take() else {
            return;
        };
        let changed = self.record_since(&c.before, c.before_sel, c.label.as_deref());
        if !changed.any() {
            self.modified = c.before_modified;
        }
    }

    /// One discrete typed step: applies `changes` atomically through the journal, validated against the final state, and
    /// records their inverse (none when nothing in the drawing or the rest changed). `label` names the step; `None` names it
    /// from the change (`changes::label`). Closes an open continuous step first. Objects the step deletes leave the selection
    /// (M7). On an error nothing changes.
    pub fn apply(
        &mut self,
        label: Option<&str>,
        changes: Vec<Change>,
    ) -> Result<Changed, EditError> {
        self.apply_selecting(label, changes, None)
    }

    /// [`Document::apply`] that also makes `select` the selection, as part of the step (undo puts the earlier one back).
    pub fn apply_selecting(
        &mut self,
        label: Option<&str>,
        changes: Vec<Change>,
        select: Option<BTreeSet<u64>>,
    ) -> Result<Changed, EditError> {
        self.end_continuous();
        let mut sel = typed(&self.sel);
        let changed = self.hist.record_labelled(
            &mut self.file.data,
            &mut sel,
            label.map(str::to_string),
            changes,
            select.as_ref().map(typed),
        )?;
        self.sel = untyped(sel);
        if changed.any() {
            self.bump();
            self.modified = true;
        }
        Ok(changed)
    }

    /// One frame of a typed continuous gesture (a drag, a slider): applies `changes` now and joins them to the open gesture,
    /// opening one named `label` (`None`: named from its net change) when none is open. [`Document::end_continuous`] records
    /// the net change as one step, none when it ended where it began; [`Document::cancel_continuous`] puts back the state from
    /// before it. Library syncs that arrive meanwhile wait until it closes. On an error this frame changes nothing.
    pub fn apply_continuous(
        &mut self,
        label: Option<&str>,
        changes: Vec<Change>,
    ) -> Result<Changed, EditError> {
        // a widget drawn every frame passes an empty batch when nothing moved: it must not close a drag
        if changes.is_empty() {
            return Ok(Changed::default());
        }
        if self.continuous.is_some() {
            self.end_continuous();
        }
        let mut sel = typed(&self.sel);
        let (gesture, _) = self
            .gesture
            .get_or_insert_with(|| (Gesture::new(label.map(str::to_string), &sel), self.modified));
        let (changed, revised) = gesture.update(&mut self.file.data, &mut sel, changes, None)?;
        self.sel = untyped(sel);
        if revised {
            self.bump();
        }
        if changed.any() {
            self.modified = true;
        }
        Ok(changed)
    }

    /// Cancels the open continuous gesture (Esc during a drag): the content and selection from before it come back, with no
    /// step and the unsaved-changes flag as it was. Ids it handed out are not handed out again. What came back is returned.
    pub fn cancel_continuous(&mut self) -> Changed {
        let mut changed = Changed::default();
        if let Some((gesture, before_modified)) = self.gesture.take() {
            let mut sel = typed(&self.sel);
            if let Ok((c, revised)) = gesture.cancel(&mut self.file.data, &mut sel) {
                changed = c;
                if revised {
                    self.bump();
                }
            }
            self.sel = untyped(sel);
            self.modified = before_modified;
            self.flush_syncs();
        }
        if let Some(c) = self.continuous.take() {
            let back: Vec<Change> = derive::changes(&self.file.data, &c.before)
                .into_iter()
                .filter(|c| !matches!(c, Change::SetShapeCounter(_) | Change::SetOpCounter(_)))
                .collect();
            if let Ok(applied) = edit::apply(&mut self.file.data, back) {
                changed = applied.changed;
                if !applied.inverse.is_empty() {
                    self.bump();
                }
            }
            self.sel = untyped(c.before_sel);
            self.modified = c.before_modified;
        }
        changed
    }

    /// Commits the open typed gesture, if any, then applies the syncs that waited for it.
    fn close_gesture(&mut self) {
        if self.commit_gesture() {
            self.flush_syncs();
        }
    }

    /// Commits the open typed gesture, if any, leaving the syncs that waited for it. True when one was open.
    fn commit_gesture(&mut self) -> bool {
        let Some((gesture, before_modified)) = self.gesture.take() else {
            return false;
        };
        let sel = typed(&self.sel);
        match gesture.commit(&mut self.hist, &mut self.file.data, &sel) {
            Ok(true) => {}
            // ended where it began, or its net change could not be validated: no step
            Ok(false) | Err(_) => self.modified = before_modified,
        }
        true
    }

    fn flush_syncs(&mut self) {
        for sync in std::mem::take(&mut self.deferred) {
            self.apply_sync(sync);
        }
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

    /// True when a step of `scope` is on the list but [`Document::undo`] (or redo) refuses it: the step would have to skip a
    /// later step it cannot commute with (`history::journal::StepError`). A drawing step that changed the rest too is refused
    /// while a later step of the rest is there (M1), and so is a step whose replay overlaps what a skipped step wrote or reads,
    /// such as taking away a shape a later manual tab points at. The Edit menu (`Scope::All`) takes such a step in order.
    pub fn step_refused(&mut self, scope: Scope, undo: bool) -> bool {
        self.end_continuous();
        self.hist.blocked(scope, undo)
    }

    fn step(&mut self, scope: Scope, undo: bool) -> Option<Changed> {
        self.end_continuous();
        let mut sel = typed(&self.sel);
        let stepped = if undo {
            self.hist.undo(&mut self.file.data, &mut sel, scope)
        } else {
            self.hist.redo(&mut self.file.data, &mut sel, scope)
        };
        let changed = stepped.ok()??;
        self.sel = untyped(sel);
        self.bump();
        self.modified = true;
        Some(changed)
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
    /// recorded; history steps whose replay would overwrite the synced values are discarded. Bumps the edit version when
    /// anything changed; marks the project dirty only when `mark_dirty_if_changed`. Returns how many operations moved.
    pub fn sync_tools(&mut self, tools: Vec<Tool>, mark_dirty_if_changed: bool) -> usize {
        self.apply_sync(LibrarySync::tools(tools, mark_dirty_if_changed))
            .reassigned_operations
    }

    /// The automatic sync with the machine list: the project's machine copy and safe Z follow `machine`
    /// (`machines::apply_to_project`), keeping the post of `keep_post` when given (`machines::apply_keeping_post`). Nothing else is
    /// touched and no undo step is recorded, as for [`Document::sync_tools`]. True when anything changed.
    pub fn sync_machine(
        &mut self,
        machine: &Machine,
        keep_post: Option<&Machine>,
        mark_dirty_if_changed: bool,
    ) -> bool {
        self.apply_sync(LibrarySync::machine(
            machine,
            keep_post,
            mark_dirty_if_changed,
        ))
        .changed
    }

    fn apply_sync(&mut self, sync: LibrarySync) -> journaled::SyncReport {
        if self.gesture.is_some() {
            // a typed gesture's inverse cannot be rebased: the sync waits until it closes (editing plan, phase 1c)
            self.deferred.push(sync);
            return journaled::SyncReport {
                changed: false,
                reassigned_operations: 0,
                invalidated_steps: Vec::new(),
            };
        }
        let report = sync.apply(&mut self.file.data, &mut self.hist);
        if report.changed {
            if let Some(c) = &mut self.continuous {
                sync.rebase(Arc::make_mut(&mut c.before));
            }
            self.bump();
            if sync.mark_dirty_if_changed {
                self.modified = true;
            }
        }
        report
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
            gesture: None,
            deferred: Vec::new(),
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
