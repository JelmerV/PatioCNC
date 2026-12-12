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
            self.hist.push(before);
            if let (Some(l), Some(e)) = (label, self.hist.undo.last_mut()) {
                e.label = Some(l.to_string());
            }
            self.hist.classify(&self.file.data);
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
                self.hist
                    .push(Arc::try_unwrap(snap).unwrap_or_else(|a| (*a).clone()));
                if let (Some(l), Some(e)) = (label, self.hist.undo.last_mut()) {
                    e.label = Some(l.to_string());
                }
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
        let same = self.hist.undo.last().is_some_and(|e| {
            e.kind.is_none()
                && history::drawing_eq(&e.snap, &self.file.data)
                && history::rest_eq(&e.snap, &self.file.data)
        });
        if same {
            self.hist.undo.pop();
            self.modified = c.before_modified;
        } else {
            self.hist.classify(&self.file.data);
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
        let Some(stepped) = self.hist.preview(&self.file.data, scope, undo) else {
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
        if !self.hist.step(&mut self.file.data, scope, undo) {
            return None;
        }
        Self::fix_up(&mut self.file.data);
        // shapes, Part shapes and instances share one id space, so a selection of any of them survives while it exists
        let live = crate::ids::all_ids(&self.file.data);
        self.sel.retain(|id| live.contains(id));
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
    pub fn set_selection(&mut self, sel: BTreeSet<u64>) {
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
            .filter(|l| self.sel.contains(&l.id))
            .any(|l| loop_locked_ref_in(d, l))
            || d.instances
                .iter()
                .any(|i| self.sel.contains(&i.id) && i.lock)
    }

    /// True when shape `id` belongs to a locked imported drawing or is on a locked layer.
    pub fn loop_locked(&self, id: u64) -> bool {
        let d = &self.file.data;
        d.loops
            .iter()
            .find(|l| l.id == id)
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
            .find(|l| l.id == id)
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
            .map(|l| l.id)
            .or_else(|| crate::parts::pick_instance(d, p, tol))
    }

    /// The shape under `p` in Operations: a top-level shape, else a feature of a placed Part (its Part shape's id).
    pub fn pick_feature(&self, p: [f64; 2], tol: f64) -> Option<u64> {
        let d = &self.file.data;
        shapes::pick_where(&d.loops, p, tol, |l| !d.shape_hidden(l))
            .and_then(|i| d.loops.get(i))
            .map(|l| l.id)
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
mod tests {
    use super::*;
    use crate::model::Operation;

    fn doc() -> Document {
        let mut f = shapes::blank_project();
        f.data
            .loops
            .push(shapes::new_circle([20.0, 20.0], 5.0, None));
        f.data
            .loops
            .push(shapes::new_rect([40.0, 10.0], [60.0, 30.0], 0.0, None));
        Document::new(f, String::new())
    }

    fn first_id(d: &Document) -> u64 {
        d.data().loops[0].id
    }

    #[test]
    #[ignore = "release performance gate for the phase 2 document"]
    fn a_5000_shape_drag_is_one_snapshot_and_one_undo_step() {
        let mut file = shapes::blank_project();
        file.data.loops = (0..5000)
            .map(|i| shapes::new_rect([i as f64, 0.0], [i as f64 + 0.5, 0.5], 0.0, None))
            .collect();
        let mut d = Document::new(file, String::new());
        let original = d.data().clone();
        let started = std::time::Instant::now();
        let mut snapshot = std::ptr::null();
        for frame in 0..20 {
            let (_, changed) = d.edit_continuous(Some("Move"), |data| {
                for shape in &mut data.loops {
                    shapes::translate(shape, 1.0, 0.0);
                }
            });
            assert!(changed.drawing && !changed.rest);
            assert_eq!(d.history().undo.len(), 1);
            let current = d.history().undo[0].snap.loops.as_ptr();
            if frame == 0 {
                snapshot = current;
            }
            assert_eq!(
                snapshot, current,
                "the gesture retains its original undo snapshot"
            );
        }
        d.end_continuous();
        eprintln!(
            "5000 shapes, 20 continuous frames: {:.2} ms total; one retained snapshot",
            started.elapsed().as_secs_f64() * 1000.0
        );
        assert_eq!(d.history().undo.len(), 1);
        d.undo(Scope::All);
        assert!(history::drawing_eq(&original, d.data()));
        assert!(history::rest_eq(&original, d.data()));
        d.redo(Scope::All);
        assert_eq!(d.data().loops[0].pts[0], original.loops[0].pts[0] + 20_000);
    }

    #[test]
    fn a_continuous_frame_that_changes_nothing_opens_no_gesture() {
        let mut d = doc();
        let original = d.data().clone();
        let ver = d.edit_ver();
        let snap = d.edit_snapshot();
        // a panel drawn every frame: nothing typed, nothing dragged
        for _ in 0..3 {
            let (_, c) = d.edit_continuous(None, |p| {
                let _ = p.loops.len();
            });
            assert!(!c.any());
        }
        assert!(
            !d.in_continuous() && d.history().undo.is_empty() && !d.dirty() && d.edit_ver() == ver
        );
        assert!(
            Arc::ptr_eq(&snap, &d.edit_snapshot()),
            "the shared snapshot survives frames that change nothing"
        );
        drop(snap);
        // the first frame that changes something opens the gesture, with the state from before it as its undo step
        let (_, c) = d.edit_continuous(Some("Move"), |p| {
            shapes::translate(&mut p.loops[0], 5.0, 0.0)
        });
        assert!(c.drawing && d.in_continuous());
        d.edit_continuous(None, |p| shapes::translate(&mut p.loops[0], 5.0, 0.0));
        d.end_continuous();
        assert_eq!(d.history().undo.len(), 1);
        assert_eq!(d.history().undo[0].label.as_deref(), Some("Move"));
        d.undo(Scope::All);
        assert_eq!(*d.data(), original, "one undo takes the whole gesture back");
    }

    #[test]
    fn the_kept_fingerprint_follows_every_kind_of_change() {
        // after any write, a continuous frame must still see exactly what it changed (the kept fingerprint is never stale)
        fn frame_sees(d: &mut Document, f: impl FnOnce(&mut ProjectData)) -> Changed {
            let before = d.data().clone();
            let (_, c) = d.edit_continuous(None, f);
            assert_eq!(
                c.drawing,
                !history::drawing_eq(&before, d.data()),
                "drawing"
            );
            assert_eq!(c.rest, !history::rest_eq(&before, d.data()), "rest");
            d.end_continuous();
            c
        }
        let nudge = |p: &mut ProjectData| shapes::translate(&mut p.loops[0], 1.0, 0.0);
        let mut d = doc();
        assert!(!frame_sees(&mut d, |_| {}).any());
        assert!(frame_sees(&mut d, nudge).drawing);
        d.edit(None, |p| p.stock.t += 1.0);
        assert!(frame_sees(&mut d, |p| p.stock.t -= 1.0).rest);
        d.undo(Scope::All);
        assert!(!frame_sees(&mut d, |_| {}).any());
        d.redo(Scope::All);
        assert!(frame_sees(&mut d, nudge).drawing);
        let tools = d.data().tools.iter().skip(1).cloned().collect::<Vec<_>>();
        d.sync_tools(tools, false);
        assert!(!frame_sees(&mut d, |_| {}).any());
        d.set_active_op(OperationId::from_wire(7));
        d.toggle_hidden_op(OperationId::from_wire(3).unwrap());
        assert!(
            !frame_sees(&mut d, |_| {}).any(),
            "view state is not fingerprinted"
        );
        let orig = d.take_scratch();
        assert!(frame_sees(&mut d, nudge).drawing);
        d.restore_scratch(orig);
        assert!(!frame_sees(&mut d, |_| {}).any());
        assert!(frame_sees(&mut d, nudge).drawing);
        let mut f = d.file().clone();
        f.data.loops.truncate(1);
        d.replace(f, String::new());
        assert!(frame_sees(&mut d, nudge).drawing);
        assert!(!frame_sees(&mut d, |_| {}).any());
    }

    #[test]
    fn a_new_document_is_normalized_clean_and_has_no_history() {
        let d = doc();
        assert!(d
            .data()
            .loops
            .iter()
            .all(|l| l.id > 0 && l.id < ids::EXPANDED_ID));
        assert!(!d.dirty());
        assert!(!d.history().can_undo(Scope::All));
    }

    #[test]
    fn an_edit_that_changes_nothing_records_no_step_and_keeps_the_version() {
        let mut d = doc();
        let v = d.edit_ver();
        let (_, c) = d.edit(None, |_| ());
        assert_eq!(c, Changed::default());
        assert_eq!(d.edit_ver(), v);
        assert!(!d.dirty());
        assert!(d.history().undo.is_empty());
        // a change put straight back is no change either
        let (_, c) = d.edit(None, |p| {
            p.stock.w += 1.0;
            p.stock.w -= 1.0;
        });
        assert!(!c.any());
        assert!(d.history().undo.is_empty());
    }

    #[test]
    fn an_edit_is_one_named_step_and_says_what_changed() {
        let mut d = doc();
        let v = d.edit_ver();
        let (_, c) = d.edit(Some("Widen stock"), |p| p.stock.w += 10.0);
        assert_eq!(
            c,
            Changed {
                drawing: false,
                rest: true
            }
        );
        assert!(d.edit_ver() > v && d.dirty());
        assert_eq!(d.history().undo.len(), 1);
        assert_eq!(d.history().undo_label(0, d.data()), "Widen stock");
        let (_, c) = d.edit(None, |p| shapes::translate(&mut p.loops[0], 5.0, 0.0));
        assert_eq!(
            c,
            Changed {
                drawing: true,
                rest: false
            }
        );
        assert_eq!(
            d.history().undo_label(1, d.data()),
            "Move circle",
            "unnamed steps are named by changes::label"
        );
        let w = d.data().stock.w;
        assert!(d.undo(Scope::Drawing).is_some_and(|c| c.drawing && !c.rest));
        assert_eq!(d.data().stock.w, w);
        assert!(d.undo(Scope::All).is_some_and(|c| c.rest));
        assert_eq!(d.data().stock.w, w - 10.0);
    }

    #[test]
    fn edits_normalize_ids_and_repair_references() {
        let mut d = doc();
        d.edit(None, |p| {
            p.loops.push(shapes::new_circle([80.0, 20.0], 3.0, None));
            p.loops[0].ops.push(OperationId::from_wire(99).unwrap()); // no such operation
        });
        let ls = &d.data().loops;
        assert!(ls[2].id > 0 && ls[2].id != ls[0].id && ls[2].id != ls[1].id);
        assert!(
            ls[0].ops.is_empty(),
            "a dangling operation reference is dropped"
        );
    }

    #[test]
    fn a_drag_that_ends_moved_is_one_step() {
        let mut d = doc();
        let orig = d.data().clone();
        for _ in 0..5 {
            let (_, c) = d.edit_continuous(None, |p| shapes::translate(&mut p.loops[0], 1.0, 0.0));
            assert!(c.drawing && !c.rest);
        }
        d.end_continuous();
        assert!(d.dirty());
        assert_eq!(d.history().undo.len(), 1);
        d.undo(Scope::Drawing);
        assert_eq!(d.data(), &orig);
    }

    #[test]
    fn a_drag_away_and_back_leaves_no_step_keeps_redo_and_restores_the_flag() {
        let mut d = doc();
        // a redo entry that must survive
        d.edit(None, |p| p.stock.w += 10.0);
        d.undo(Scope::All);
        d.clear_dirty();
        assert_eq!(d.history().redo.len(), 1);
        let mut vers = vec![d.edit_ver()];
        for dx in [3.0, 3.0, -3.0, -3.0] {
            let (_, c) = d.edit_continuous(None, |p| shapes::translate(&mut p.loops[0], dx, 0.0));
            assert!(
                c.drawing,
                "every frame that moves the shape is a change, the way back too"
            );
            vers.push(d.edit_ver());
        }
        assert!(
            vers.windows(2).all(|w| w[1] > w[0]),
            "the version grows on every frame: {vers:?}"
        );
        assert!(d.dirty(), "dirty while the gesture is in flight");
        d.end_continuous();
        assert!(d.history().undo.is_empty(), "no empty step");
        assert_eq!(d.history().redo.len(), 1, "the redo list is kept");
        assert!(
            !d.dirty(),
            "a clean project dragged away and back stays clean"
        );
        assert!(
            d.edit_ver() >= *vers.last().unwrap_or(&0),
            "the version never goes back"
        );
    }

    #[test]
    fn a_frame_that_changes_nothing_says_so() {
        let mut d = doc();
        let v = d.edit_ver();
        let (_, c) = d.edit_continuous(None, |_| ());
        assert!(!c.any());
        assert_eq!(d.edit_ver(), v);
        d.end_continuous();
        assert!(d.history().undo.is_empty());
    }

    #[test]
    fn a_discrete_edit_or_undo_closes_an_open_gesture_first() {
        let mut d = doc();
        d.edit_continuous(None, |p| shapes::translate(&mut p.loops[0], 2.0, 0.0));
        d.edit(None, |p| p.stock.w += 1.0);
        assert!(!d.in_continuous());
        assert_eq!(
            d.history().undo.len(),
            2,
            "the drag and the stock change are two steps"
        );
        assert!(d.history().undo.iter().all(|e| e.kind.is_some()));

        let mut d = doc();
        let orig = d.data().clone();
        d.edit_continuous(None, |p| shapes::translate(&mut p.loops[0], 2.0, 0.0));
        assert!(d.undo(Scope::All).is_some());
        assert!(!d.in_continuous());
        assert_eq!(d.data(), &orig, "undo takes back the gesture it closed");
    }

    /// Two shapes, each with a manual tab, used by one profile operation.
    fn doc_with_manual_tabs() -> Document {
        let mut d = doc();
        d.edit(None, |p| {
            let o = shapes::default_op_params(&p.tools[0].id);
            p.ops.push(Operation {
                id: OperationId::from_wire(1).unwrap(),
                name: String::new(),
                p: o,
            });
            p.loops.clear();
            p.loops.push(shapes::new_rect(
                [10.0, 10.0],
                [50.0, 40.0],
                0.0,
                OperationId::from_wire(1),
            ));
            p.loops.push(shapes::new_rect(
                [60.0, 10.0],
                [100.0, 40.0],
                0.0,
                OperationId::from_wire(1),
            ));
        });
        d.edit(None, |p| {
            let mut tabs = vec![];
            for (i, along) in [(0usize, 0.25), (1, 0.75)] {
                let b = shapes::bbox(&p.loops[i]).unwrap_or([0.0; 4]);
                let id = p.loops[i].id;
                tabs.extend(shapes::tab_anchor(
                    &p.loops,
                    id,
                    [b[0] + along * (b[2] - b[0]), b[1]],
                ));
            }
            p.ops[0].p.tab_pts = Some(tabs);
        });
        assert_eq!(d.data().ops[0].p.tab_pts.as_ref().map(Vec::len), Some(2));
        d
    }

    #[test]
    fn tab_carrying_edits_undo_and_redo_whole_through_the_document_under_both_scopes() {
        type Edit = (&'static str, fn(&mut ProjectData));
        let edits: [Edit; 3] = [
            ("delete", |p| {
                let sel: BTreeSet<u64> = [p.loops[1].id].into_iter().collect();
                shapes::delete_shapes(p, &sel);
            }),
            ("mirror", |p| {
                let sel: BTreeSet<u64> = p.loops.iter().map(|l| l.id).collect();
                let tabs0 = shapes::tab_positions(&p.loops, &p.ops, &sel);
                shapes::mirror_selection(&mut p.loops, &mut p.ops, &sel, true, &tabs0);
            }),
            ("rotate", |p| {
                let sel: BTreeSet<u64> = p.loops.iter().map(|l| l.id).collect();
                let tabs0 = shapes::tab_positions(&p.loops, &p.ops, &sel);
                shapes::rotate_selection(
                    &mut p.loops,
                    &mut p.ops,
                    &sel,
                    [55.0, 25.0],
                    90.0,
                    &tabs0,
                );
            }),
        ];
        for (name, edit) in edits {
            for scope in [Scope::Drawing, Scope::All] {
                let mut d = doc_with_manual_tabs();
                let old = d.data().clone();
                d.edit(None, edit);
                let new = d.data().clone();
                assert!(d.undo(scope).is_some(), "{name}/{scope:?}");
                assert_eq!(
                    d.data(),
                    &old,
                    "{name}/{scope:?}: shapes and tabs back together"
                );
                assert_eq!(
                    d.history().redo.len(),
                    1,
                    "{name}/{scope:?}: one whole redo entry"
                );
                assert!(d.redo(scope).is_some(), "{name}/{scope:?}");
                assert_eq!(d.data(), &new, "{name}/{scope:?}: forward together");
                assert!(
                    d.history().redo.is_empty(),
                    "{name}/{scope:?}: no split entry left"
                );
            }
        }
    }

    #[test]
    fn undo_and_redo_repair_references_and_prune_the_selection() {
        let mut d = doc_with_manual_tabs();
        let (a, b) = (d.data().loops[0].id, d.data().loops[1].id);
        // a drawing step: a third shape on the operation
        d.edit(None, |p| {
            let mut l = shapes::new_circle([120.0, 20.0], 4.0, None);
            l.ops = vec![OperationId::from_wire(1).unwrap()];
            p.loops.push(l);
        });
        let c = d.data().loops[2].id;
        d.set_selection([a, b, c].into_iter().collect());
        d.set_active_op(OperationId::from_wire(1));
        d.set_hidden_ops(vec![OperationId::from_wire(1).unwrap()]);
        // then the operation goes (a rest step that also drops its links and tabs)
        d.edit(None, |p| p.ops.clear());
        assert!(d.data().loops.iter().all(|l| l.ops.is_empty()));
        // the drawing undo skips nothing it may not: the op deletion is Kind::Both (links on shapes changed), so take it back,
        // then undo the drawing step: shape c goes and leaves the selection
        assert!(d.undo(Scope::All).is_some());
        assert!(d.undo(Scope::Drawing).is_some());
        assert!(!d.data().loops.iter().any(|l| l.id == c));
        assert!(
            !d.selection().contains(&c),
            "the selection is pruned to surviving shapes"
        );
        assert!(d.selection().contains(&a) && d.selection().contains(&b));
        // redo the drawing step, then the deletion: references stay valid and the view fields follow the live operations
        assert!(d.redo(Scope::Drawing).is_some());
        assert!(d.redo(Scope::All).is_some());
        let p = d.data();
        assert!(p.ops.is_empty());
        assert!(
            p.loops.iter().all(|l| l.ops.is_empty()),
            "no shape keeps a link to the deleted operation"
        );
        assert!(
            p.hidden_ops.is_empty() && p.act.is_none(),
            "view fields name no deleted operation"
        );
    }

    #[test]
    fn a_drawing_undo_keeps_the_view_fields() {
        let mut d = doc_with_manual_tabs();
        d.edit(None, |p| shapes::translate(&mut p.loops[0], 5.0, 0.0));
        d.set_active_op(OperationId::from_wire(1));
        d.set_hidden_ops(vec![OperationId::from_wire(1).unwrap()]);
        d.undo(Scope::Drawing);
        assert_eq!(
            (d.data().act, d.data().hidden_ops.clone()),
            (
                OperationId::from_wire(1),
                vec![OperationId::from_wire(1).unwrap()]
            )
        );
    }

    #[test]
    fn the_shape_id_counter_is_never_lowered() {
        let mut d = doc();
        d.edit(None, |p| {
            p.loops.push(shapes::new_circle([80.0, 20.0], 3.0, None))
        });
        let sid = d.data().sid;
        d.undo(Scope::All);
        assert!(d.data().sid >= sid);
        d.edit(None, |p| {
            p.loops.push(shapes::new_circle([90.0, 20.0], 3.0, None))
        });
        assert!(
            d.data().loops.last().is_some_and(|l| l.id > sid),
            "an id is never handed out twice"
        );
    }

    #[test]
    fn view_changes_are_no_step_and_leave_the_version_and_flag() {
        let mut d = doc_with_manual_tabs();
        d.clear_dirty();
        let (v, n) = (d.edit_ver(), d.history().undo.len());
        d.set_active_op(OperationId::from_wire(1));
        d.toggle_hidden_op(OperationId::from_wire(1).unwrap());
        assert_eq!(
            d.data().hidden_ops,
            vec![OperationId::from_wire(1).unwrap()]
        );
        d.toggle_hidden_op(OperationId::from_wire(1).unwrap());
        assert!(d.data().hidden_ops.is_empty());
        d.set_hidden_ops(vec![OperationId::from_wire(1).unwrap()]);
        assert_eq!(
            (d.edit_ver(), d.history().undo.len(), d.dirty()),
            (v, n, false)
        );
    }

    #[test]
    fn tool_and_machine_syncs_bump_only_when_changed_and_record_no_step() {
        let mut d = doc_with_manual_tabs();
        d.clear_dirty();
        let n0 = d.history().undo.len();
        let v = d.edit_ver();
        let same = d.data().tools.clone();
        assert_eq!(d.sync_tools(same, true), 0);
        assert_eq!(
            (d.edit_ver(), d.dirty()),
            (v, false),
            "no change: nothing bumps"
        );

        let mut other = d.data().tools.clone();
        other.retain(|t| t.id != d.data().ops[0].p.tool);
        let n = d.sync_tools(other.clone(), false);
        assert_eq!(n, 1, "the operation moves to the first cutter");
        assert!(
            d.edit_ver() > v && !d.dirty(),
            "a change bumps the version; the flag only when asked"
        );
        assert_eq!(d.data().tools, other);
        assert_eq!(d.history().undo.len(), n0, "no undo step");

        let v = d.edit_ver();
        let m = Machine {
            id: "m".into(),
            name: "M".into(),
            safe: Some(12.0),
            ..Machine::default()
        };
        assert!(d.sync_machine(&m, None, true));
        assert!(d.edit_ver() > v && d.dirty());
        assert_eq!(d.data().job.safe, 12.0);
        let v = d.edit_ver();
        assert!(
            !d.sync_machine(&m, None, true),
            "the same machine again changes nothing"
        );
        assert_eq!(d.edit_ver(), v);
        assert_eq!(d.history().undo.len(), n0, "no undo step");
    }

    #[test]
    fn a_scratch_run_leaves_the_document_untouched() {
        let mut d = doc_with_manual_tabs();
        d.edit(None, |p| p.stock.w += 1.0);
        d.set_selection([first_id(&d)].into_iter().collect());
        let (data, sel, v, dirty, n) = (
            d.data().clone(),
            d.selection().clone(),
            d.edit_ver(),
            d.dirty(),
            d.history().undo.len(),
        );
        let orig = d.take_scratch();
        assert!(
            d.history().undo.is_empty(),
            "the scratch copy has no history"
        );
        d.edit(None, |p| p.loops.clear());
        d.set_selection(BTreeSet::new());
        let previewed = d.restore_scratch(orig);
        assert!(
            previewed.loops.is_empty(),
            "the preview's result comes back"
        );
        assert_eq!(d.data(), &data);
        assert_eq!(
            (
                d.selection(),
                d.edit_ver(),
                d.dirty(),
                d.history().undo.len()
            ),
            (&sel, v, dirty, n)
        );
    }

    #[test]
    fn replacing_the_document_never_lowers_the_version() {
        let mut d = doc();
        d.edit(None, |p| p.stock.w += 1.0);
        let v = d.edit_ver();
        d.replace(shapes::blank_project(), "x.json".into());
        assert!(d.edit_ver() > v);
        assert!(!d.dirty() && d.history().undo.is_empty() && d.path() == "x.json");
    }

    #[test]
    fn saving_keeps_the_path_clears_the_flag_and_takes_the_saved_copy() {
        let mut d = doc();
        d.edit(None, |p| p.stock.w += 1.0);
        d.mark_saved("a.project.json");
        assert!(!d.dirty());
        assert_eq!(d.path(), "a.project.json");
        assert_eq!(d.saved_data(), Some(d.data()));
    }
}
