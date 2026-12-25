//! The open project: the only writer of its data. Every edit is a batch of typed changes (`edit::Change`) applied through
//! the inverse journal (`history::journal`): [`Document::apply`] makes one undo step, [`Document::apply_continuous`] joins a
//! frame to the open gesture (a drag, a slider, typing), which [`Document::end_continuous`] closes into one step and
//! [`Document::cancel_continuous`] takes back. Each batch is validated against the state it produces, its inverse is
//! recorded, the edit version is bumped and the part of the project that changed is reported. Application commands
//! (`crate::commands`) build the batches. The results of linked features (`shapes::linked`) follow every edit in the same
//! journal entry (`Journal::record_followed`; an edit whose refresh is refused is refused); an undo or redo that would leave
//! one behind is refused.
//! There is no `&mut ProjectData` accessor and no mutation closure: view state (`act`, `hidden_ops`), the automatic
//! syncs with the tool library and the machine list, and the scratch copies of tool previews each have a narrow method.
//!
//! The GUI, the CLI, tests and fuzz runs all edit a project through it (`docs/architecture/document.md`).
use crate::history::journal::{Gesture, Selection, StepError};
use crate::history::{History, Scope};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Machine, ProjectData, ProjectFile, Tool};
use crate::sheets::Boards;
use crate::{ids, shapes};
use std::collections::BTreeSet;
use std::sync::Arc;

pub(crate) mod curves;
mod derive;
mod draft;
pub mod edit;
mod gesture_end;
pub mod journaled;
pub(crate) mod label;

pub(crate) use derive::changes as derive_changes;
pub use draft::Draft;
use edit::{Change, EditError};
pub use gesture_end::{GestureFailure, GesturesEnded};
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
    /// What changed in this or in `other`.
    pub fn or(self, other: Changed) -> Changed {
        Changed {
            drawing: self.drawing || other.drawing,
            rest: self.rest || other.rest,
        }
    }
}

/// Why [`Document::undo`] or [`Document::redo`] refuses a step that is on the list ([`Document::step_refusal`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepRefusal {
    /// The step would have to skip a later step it cannot commute with.
    Skips,
    /// The step would leave the result of a linked feature (`shapes::linked`) behind the shapes and operations it follows.
    Linked,
}

/// Why [`Document::try_undo`] or [`Document::try_redo`] took no step although one is on the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepFailure {
    /// The step is refused ([`Document::step_refusal`]); nothing changed.
    Refused(StepRefusal),
    /// The step's replay failed validation: nothing changed and the step stays on its list. Not expected; a project
    /// changed outside its history can cause it.
    Invalid(EditError),
}

/// The typed changes that bring the results of the linked features (`shapes::linked`) up to date with `data`: empty when
/// there is no linked feature or every result already follows its sources. The refresh runs on a private copy, which never
/// reaches the journal; a refused refresh refuses the edit it follows ([`EditError::FollowUp`]), so every state an edit
/// leaves has its results up to date.
fn linked_changes(data: &ProjectData, memo: &mut shapes::linked::Memo) -> Vec<Change> {
    #[cfg(test)]
    if tests::fail_linked_refresh() {
        // a refresh the journal refuses: the result names a shape that does not exist
        return vec![Change::Shape(edit::ListEdit::Remove {
            id: ObjectId::from_wire(999_999_999),
        })];
    }
    if !shapes::linked::any(data) {
        return Vec::new();
    }
    let mut refreshed = data.clone();
    shapes::linked::refresh_with(&mut refreshed, memo);
    let kept = crate::cut_order::keep_rest(data, &mut refreshed);
    debug_assert!(
        kept,
        "outlines are loose shapes, which the key can always name"
    );
    derive_changes(data, &refreshed)
}

/// Edit versions of a scratch copy start here, so the memos of a preview never match a version the real project reaches later.
const SCRATCH_VER: u64 = 1 << 63;

/// The open project with its undo history, selection and save state.
pub struct Document {
    /// Private, with no `&mut` accessor and no closure over it: typed batches ([`Document::apply`],
    /// [`Document::apply_continuous`]) are the way to change it (`tests/document_lint.rs` checks this file for others).
    file: ProjectFile,
    hist: History,
    sel: Selection,
    edit_ver: u64,
    edit_snap: Option<(u64, Arc<ProjectData>)>,
    /// An open typed gesture ([`Document::apply_continuous`]) and whether the project was dirty before it.
    gesture: Option<(Gesture, bool)>,
    /// Where the shapes lay when the open gesture first moved some, and what makes the sets for the sheet they end on
    /// ([`Document::follow_moves_at_end`]).
    moves: Option<(Boards, gesture_end::FollowMoves)>,
    /// Library syncs that arrived during a typed gesture: applied in order when it closes.
    deferred: Vec<LibrarySync>,
    /// Labels of the undo and redo steps library syncs discarded since [`Document::take_dropped_steps`] last asked.
    dropped: Vec<String>,
    /// The last batch refused since [`Document::take_refusal`] last asked.
    refused: Option<EditError>,
    /// What the shapes that follow an edit had to say about the last step or open gesture, since
    /// [`Document::take_follow_note`] last answered.
    followed: Option<String>,
    /// The curved shapes the steps since [`Document::take_follow_note`] last answered turned into polylines (CV2a).
    lost: Vec<curves::Lost>,
    /// The last gesture that could not be closed as asked, since [`Document::take_gesture_failure`] last asked.
    gesture_failure: Option<GestureFailure>,
    /// The gestures closed since [`Document::take_gestures_ended`] last asked.
    gestures_ended: GesturesEnded,
    /// A copy equal to the project, kept between frames for the commands that run a project helper on a working copy
    /// (`commands::derived`): a gesture of such frames then clones the project only after it changed, not every frame.
    /// Every write of the data drops it ([`Document::bump`]; the view setters keep it in step).
    working: Option<ProjectData>,
    path: String,
    modified: bool,
    /// The project as it was when last opened or saved (the comparison window); `None` for one never saved.
    saved: Option<ProjectData>,
    /// What the last refresh of the linked features found, so an edit that leaves a feature's inputs alone skips its geometry.
    linked: shapes::linked::Memo,
    /// The shapes of the selected groups as loose ones, for the tools that ask on every frame.
    lifts: crate::parts::lift::Memo,
}

impl Default for Document {
    fn default() -> Self {
        Document::new(shapes::blank_project(), String::new())
    }
}

impl Document {
    /// A document for a project just opened, made, recovered or loaded as a sample: ids normalized and references repaired (the
    /// loader's current-format stage, `persistence::validate_and_normalize`; a no-op on a project `load_project` gave), empty
    /// history, nothing selected, no unsaved changes.
    pub fn new(mut file: ProjectFile, path: String) -> Document {
        crate::persistence::validate_and_normalize(&mut file.data);
        let mut linked = shapes::linked::Memo::default();
        shapes::linked::refresh_with(&mut file.data, &mut linked);
        Document {
            file,
            hist: History::default(),
            sel: BTreeSet::new(),
            edit_ver: 0,
            edit_snap: None,
            gesture: None,
            moves: None,
            deferred: Vec::new(),
            dropped: Vec::new(),
            refused: None,
            followed: None,
            lost: Vec::new(),
            gesture_failure: None,
            gestures_ended: GesturesEnded::default(),
            working: None,
            path,
            modified: false,
            saved: None,
            linked,
            lifts: Default::default(),
        }
    }

    /// Replaces this document with a new one (open, new, recovery, sample) without lowering the edit version, so memos keyed on
    /// it never mistake the new project for the old one. A gesture still open (a value typed in a field that keeps the keyboard)
    /// ends with the old project, and counts ([`Document::take_gestures_ended`]).
    pub fn replace(&mut self, file: ProjectFile, path: String) {
        self.end_continuous();
        let (ver, ended) = (self.edit_ver, self.gestures_ended);
        *self = Document::new(file, path);
        (self.edit_ver, self.gestures_ended) = (ver, ended);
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
        self.working = None;
    }

    /// A copy equal to the project to run a helper on (`commands::derived`): the one kept from an earlier frame, or a new clone.
    pub(crate) fn take_working_copy(&mut self) -> ProjectData {
        match self.working.take() {
            Some(w) => {
                debug_assert!(
                    w == self.file.data,
                    "the kept working copy follows the project"
                );
                w
            }
            None => self.file.data.clone(),
        }
    }

    /// Keeps `w` for the next working-copy command when it equals the project (after a command applied its changes, or
    /// when it changed nothing); drops it otherwise.
    pub(crate) fn keep_working_copy(&mut self, w: ProjectData) {
        if w == self.file.data {
            self.working = Some(w);
        }
    }

    /// Keeps `w`, which the caller has just found equal to the project, without comparing again.
    pub(crate) fn keep_equal_working_copy(&mut self, w: ProjectData) {
        debug_assert!(
            w == self.file.data,
            "the kept working copy equals the project"
        );
        self.working = Some(w);
    }

    /// Whether a continuous gesture is open.
    pub fn in_continuous(&self) -> bool {
        self.gesture.is_some()
    }

    /// Closes the open continuous gesture, if any. One that ended exactly where it began leaves no undo step, keeps the redo list
    /// and puts the unsaved-changes flag back as it was; any other becomes one classified undo step.
    pub fn end_continuous(&mut self) {
        self.close_gesture();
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
        select: Option<Selection>,
    ) -> Result<Changed, EditError> {
        self.end_continuous();
        let mut changes = changes;
        curves::drop_stale(&mut changes);
        curves::check_points(&self.file.data, &changes)
            .inspect_err(|e| self.refused = Some(e.clone()))?;
        let lost = curves::lost_curves(&self.file.data, &changes);
        // the kept working copy follows only the writes that report a change: drop it before any other
        if !changes.is_empty() {
            self.working = None;
        }
        let mut sel = self.sel.clone();
        let memo = &mut self.linked;
        let changed = self
            .hist
            .record_followed(
                &mut self.file.data,
                &mut sel,
                label.map(str::to_string),
                changes,
                select,
                |data| linked_changes(data, memo),
            )
            .inspect_err(|e| self.refused = Some(e.clone()))?;
        self.sel = sel;
        if changed.any() {
            self.bump();
            self.modified = true;
        }
        self.lost.extend(lost);
        Ok(changed)
    }

    /// True when the next undo (or redo) of `scope` would leave a linked result behind its sources. Every state an edit
    /// left has its results up to date, so stepping back and forth in order never does. A step that reaches a state no
    /// edit left can: a drawing step that skips a later step of the rest which a result reads too (the layers an inlay
    /// pocket cuts), or the redo of such a step after the drawing changed. The results cannot follow there: the steps
    /// still on the lists name the outlines as they were recorded, and a refreshed result has others. A drawing undo that
    /// skips steps is checked along the way the Edit menu then takes them back as well, so the Edit menu's undo is never
    /// the one refused. The step is tried on a copy; projects without linked features pay nothing.
    fn step_strands_linked(&mut self, scope: Scope, undo: bool) -> bool {
        if !shapes::linked::any(&self.file.data) && !self.hist.next_writes_groups(scope, undo) {
            return false;
        }
        let memo = &mut self.linked;
        !self.hist.step_keeps(&self.file.data, scope, undo, |after| {
            if !shapes::linked::any(after) {
                return true;
            }
            let mut refreshed = after.clone();
            memo.looking(|memo| shapes::linked::refresh_with(&mut refreshed, memo));
            refreshed == *after
        })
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
        let mut changes = changes;
        curves::drop_stale(&mut changes);
        curves::check_points(&self.file.data, &changes)
            .inspect_err(|e| self.refused = Some(e.clone()))?;
        let lost = curves::lost_curves(&self.file.data, &changes);
        self.working = None;
        let mut sel = self.sel.clone();
        let (gesture, _) = self
            .gesture
            .get_or_insert_with(|| (Gesture::new(label.map(str::to_string), &sel), self.modified));
        // the linked results follow this frame inside the same gesture, so the whole drag stays one step; a refused
        // refresh refuses the frame
        let memo = &mut self.linked;
        let (changed, revised) = gesture
            .update(&mut self.file.data, &mut sel, changes, None, |data| {
                linked_changes(data, memo)
            })
            .inspect_err(|e| self.refused = Some(e.clone()))?;
        self.sel = sel;
        if revised {
            self.bump();
        }
        if changed.any() {
            self.modified = true;
        }
        self.lost.extend(lost);
        Ok(changed)
    }

    /// Cancels the open continuous gesture (Esc during a drag): the content and selection from before it come back, with no
    /// step and the unsaved-changes flag as it was. Ids it handed out are not handed out again. What came back is returned.
    /// A gesture that cannot be taken back is kept as one undo step if it can be recorded, and otherwise reported
    /// ([`Document::take_gesture_failure`]).
    pub fn cancel_continuous(&mut self) -> Changed {
        let mut changed = Changed::default();
        self.moves = None;
        if let Some((gesture, before_modified)) = self.gesture.take() {
            self.working = None;
            // what followed is taken back with the gesture: nothing to say about it
            self.followed = None;
            let mut sel = self.sel.clone();
            match gesture.cancel(&mut self.file.data, &mut sel) {
                Ok((c, revised)) => {
                    changed = c;
                    self.sel = sel;
                    if revised {
                        self.bump();
                    }
                    self.modified = before_modified;
                    self.gestures_ended.unchanged += 1;
                }
                // nothing came back: keep the change as one step if it can be recorded
                Err(error) => {
                    match gesture.commit(&mut self.hist, &mut self.file.data, &self.sel) {
                        Ok(true) => {
                            self.modified = true;
                            self.gesture_failure = Some(GestureFailure::Kept { error });
                        }
                        // it ended where it began: nothing to take back
                        Ok(false) => {
                            self.gestures_ended.unchanged += 1;
                            self.modified = before_modified;
                        }
                        Err(_) => self.strand_gesture(error),
                    }
                }
            }
            self.flush_syncs();
        }
        changed
    }

    /// Commits the open typed gesture, if any, then applies the syncs that waited for it.
    fn close_gesture(&mut self) {
        if self.commit_gesture() {
            self.flush_syncs();
        }
    }

    /// Commits the open typed gesture, if any, leaving the syncs that waited for it. True when one was open. A gesture
    /// whose net change cannot be recorded is taken back if it can be, and otherwise reported
    /// ([`Document::take_gesture_failure`]).
    fn commit_gesture(&mut self) -> bool {
        self.follow_moves();
        let Some((gesture, before_modified)) = self.gesture.take() else {
            return false;
        };
        self.working = None;
        let sel = self.sel.clone();
        match gesture.commit(&mut self.hist, &mut self.file.data, &sel) {
            Ok(true) => self.gestures_ended.steps += 1,
            // ended where it began: no step, and the unsaved-changes flag as it was
            Ok(false) => {
                self.gestures_ended.unchanged += 1;
                self.modified = before_modified;
            }
            // the net change could not be recorded: take the gesture back rather than keep a change no undo reaches
            Err(error) => {
                let mut sel = self.sel.clone();
                match gesture.cancel(&mut self.file.data, &mut sel) {
                    Ok(_) => {
                        self.sel = sel;
                        self.bump();
                        self.modified = before_modified;
                        self.gesture_failure = Some(GestureFailure::RolledBack { error });
                    }
                    Err(_) => self.strand_gesture(error),
                }
            }
        }
        true
    }

    /// A gesture that could be neither recorded nor taken back ([`GestureFailure::Stranded`]).
    fn strand_gesture(&mut self, error: EditError) {
        self.hist.clear();
        self.bump();
        self.modified = true;
        self.gesture_failure = Some(GestureFailure::Stranded { error });
    }

    fn flush_syncs(&mut self) {
        for sync in std::mem::take(&mut self.deferred) {
            self.apply_sync(sync);
        }
    }

    /// One undo step of `scope`. Closes an open continuous step first; afterwards the selection is pruned to shapes that
    /// still exist. `None` when there is nothing to undo and when no step was taken: [`Document::try_undo`] says why.
    pub fn undo(&mut self, scope: Scope) -> Option<Changed> {
        self.try_undo(scope).ok().flatten()
    }
    /// One redo step of `scope`, like [`Document::undo`].
    pub fn redo(&mut self, scope: Scope) -> Option<Changed> {
        self.try_redo(scope).ok().flatten()
    }

    /// [`Document::undo`] that tells an empty list (`Ok(None)`) from a step that was refused or whose replay failed. On an
    /// error nothing changed and the step stays on its list.
    pub fn try_undo(&mut self, scope: Scope) -> Result<Option<Changed>, StepFailure> {
        self.step(scope, true)
    }
    /// [`Document::redo`] like [`Document::try_undo`].
    pub fn try_redo(&mut self, scope: Scope) -> Result<Option<Changed>, StepFailure> {
        self.step(scope, false)
    }

    /// True when a step of `scope` is on the list but [`Document::undo`] (or redo) refuses it ([`Document::step_refusal`]).
    pub fn step_refused(&mut self, scope: Scope, undo: bool) -> bool {
        self.step_refusal(scope, undo).is_some()
    }

    /// Why [`Document::undo`] (or redo) refuses the step of `scope` that is on the list, if it does. The step would have
    /// to skip a later step it cannot commute with (`history::journal::StepError`): a drawing step that changed the rest
    /// too is refused while a later step of the rest is there (M1), and so is a step whose replay overlaps what a skipped
    /// step wrote or reads, such as taking away a shape a later manual tab points at. Or it would leave a linked result
    /// behind its sources ([`StepRefusal::Linked`]). The Edit menu (`Scope::All`) takes a skipping step in order.
    pub fn step_refusal(&mut self, scope: Scope, undo: bool) -> Option<StepRefusal> {
        self.end_continuous();
        if self.hist.blocked(scope, undo) {
            Some(StepRefusal::Skips)
        } else if self.step_strands_linked(scope, undo) {
            Some(StepRefusal::Linked)
        } else {
            None
        }
    }

    fn step(&mut self, scope: Scope, undo: bool) -> Result<Option<Changed>, StepFailure> {
        self.end_continuous();
        if self.hist.blocked(scope, undo) {
            return Err(StepFailure::Refused(StepRefusal::Skips));
        }
        if self.step_strands_linked(scope, undo) {
            return Err(StepFailure::Refused(StepRefusal::Linked));
        }
        let mut sel = self.sel.clone();
        let stepped = if undo {
            self.hist.undo(&mut self.file.data, &mut sel, scope)
        } else {
            self.hist.redo(&mut self.file.data, &mut sel, scope)
        };
        let changed = match stepped {
            Ok(Some(changed)) => changed,
            Ok(None) => return Ok(None),
            Err(StepError::Invalid(e)) => return Err(StepFailure::Invalid(e)),
            Err(StepError::MixedScope { .. } | StepError::Conflict { .. }) => {
                return Err(StepFailure::Refused(StepRefusal::Skips))
            }
        };
        self.sel = sel;
        self.bump();
        self.modified = true;
        Ok(Some(changed))
    }

    /// Whether Undo of `scope` has something to take back: a recorded step, or a gesture still open (a value being typed),
    /// which Undo closes and takes back.
    pub fn can_undo(&self, scope: Scope) -> bool {
        self.gesture.is_some() || self.hist.can_undo(scope)
    }

    /// Chooses the operation the panels show. View state: no undo step, no edit version, no unsaved change.
    pub fn set_active_op(&mut self, id: Option<OperationId>) {
        self.file.data.act = id;
        if let Some(w) = self.working.as_mut() {
            w.act = id;
        }
    }
    /// The operations hidden in the 3D view. View state, like [`Document::set_active_op`].
    pub fn set_hidden_ops(&mut self, ids: Vec<OperationId>) {
        if let Some(w) = self.working.as_mut() {
            w.hidden_ops.clone_from(&ids);
        }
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
        if let Some(w) = self.working.as_mut() {
            w.hidden_ops.clone_from(h);
        }
    }

    /// The automatic sync with the tool library: operations whose cutter is not in `tools` move to its first cutter
    /// (`toollib::reassign_missing`) and the project's cutter list becomes `tools`. Nothing else is touched and no undo step is
    /// recorded; history steps whose replay would overwrite the synced values are discarded ([`Document::take_dropped_steps`]). Bumps the edit version when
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

    /// The labels of the undo and redo steps that library syncs discarded since the last call (M16): a step whose replay
    /// would overwrite the synced cutters or machine, or put back a cutter that left the library, is dropped rather than
    /// replayed. Newest first within each sync; the app tells the person. Empties the list.
    pub fn take_dropped_steps(&mut self) -> Vec<String> {
        std::mem::take(&mut self.dropped)
    }

    /// The last batch [`Document::apply`], [`Document::apply_selecting`] or [`Document::apply_continuous`] refused since the
    /// last call, if any: the app tells the person why nothing changed. Empties it.
    pub fn take_refusal(&mut self) -> Option<EditError> {
        self.refused.take()
    }

    /// Keeps what the shapes that follow an edit said about it (`commands`: a text that no longer follows its shape, a
    /// font that is missing, a set that could not be made again), for the app to show. A frame of a gesture
    /// (`continuous`) replaces what the frame before said, so a gesture says what its last frame did; a step that has
    /// nothing to say keeps an earlier step's note.
    pub(crate) fn note_followed(&mut self, note: Option<String>, continuous: bool) {
        if continuous || note.is_some() {
            self.followed = note;
        }
    }

    /// The last lift of the shapes of selected groups ([`crate::parts::lift`]).
    pub(crate) fn lifts(&self) -> &crate::parts::lift::Memo {
        &self.lifts
    }

    pub(crate) fn linked_memo(&self) -> &shapes::linked::Memo {
        &self.linked
    }

    /// Adds what the step just made has to say itself to what [`Document::note_followed`] kept.
    pub(crate) fn add_note(&mut self, note: String) {
        self.followed = Some(match self.followed.take() {
            Some(first) => format!("{first}\n{note}"),
            None => note,
        });
    }

    /// Names the curved shapes `ids` (those of them that are curves now) as having become polylines when the next step
    /// removes them: for a shape tool whose results, made from them, are polylines (`commands::tools::commit_at`). Call
    /// [`Document::note_consumed_curves`] with the answer once the step is applied.
    pub(crate) fn consumed_curves(&self, ids: &[ObjectId]) -> Vec<curves::Lost> {
        curves::consumed(&self.file.data, ids)
    }

    /// Adds `lost` (from [`Document::consumed_curves`]) to the curved shapes the next follow note names.
    pub(crate) fn note_consumed_curves(&mut self, lost: Vec<curves::Lost>) {
        self.lost.extend(lost);
    }

    /// Forgets that the shapes in `ids` became polylines: for a command that converts them on purpose
    /// (`commands::curves::convert_to_polylines`); other shapes are still reported.
    pub fn forget_lost_curves(&mut self, ids: &Selection) {
        self.lost.retain(|(id, _, _)| !ids.contains(id));
    }

    /// What the shapes that follow an edit said since the last call, if anything, and which curved shapes became polylines
    /// (CV2a): one note per step. While a gesture is
    /// open it waits (`None`), so a drag says it once, when it ends. Empties it.
    pub fn take_follow_note(&mut self) -> Option<String> {
        if self.gesture.is_some() {
            return None;
        }
        let lost = curves::lost_note(&curves::still_lost(
            &self.file.data,
            std::mem::take(&mut self.lost),
        ));
        let unlinked = self.linked.unlinked_note(&self.file.data);
        let all = [self.followed.take(), lost, unlinked];
        let all: Vec<String> = all.into_iter().flatten().collect();
        (!all.is_empty()).then(|| all.join("\n"))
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
        self.working = None;
        let report = sync.apply(&mut self.file.data, &mut self.hist);
        self.dropped
            .extend(report.invalidated_steps.iter().cloned());
        if report.changed {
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
            gesture: None,
            moves: None,
            deferred: Vec::new(),
            dropped: Vec::new(),
            refused: None,
            followed: None,
            lost: Vec::new(),
            gesture_failure: None,
            gestures_ended: GesturesEnded::default(),
            working: None,
            path: self.path.clone(),
            modified: self.modified,
            saved: None,
            linked: self.linked.clone(),
            lifts: Default::default(),
        };
        std::mem::replace(self, scratch)
    }

    /// In-place Part editing: a document over `data` (`parts::edit_session`) with its own empty history and selection, the same path
    /// and save state, and an edit version past this one's, so memos keyed on it never mistake one project for the other. The real
    /// document waits beside it and takes the result back with [`Document::follow`] and one step
    /// (`commands::parts::commit_session`).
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
    pub fn selection(&self) -> &Selection {
        &self.sel
    }
    pub fn set_selection(&mut self, mut sel: Selection) {
        sel.retain(|id| id.get() < crate::ids::EXPANDED_ID);
        self.sel = sel;
    }
    /// The selection to change in place (it is not project data: no undo step).
    pub fn sel_mut(&mut self) -> &mut Selection {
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
        // a gesture still open is in the file: it becomes its step now, so ending or cancelling it later cannot put the flag
        // back to what it was before the save
        self.end_continuous();
        self.path = path.to_string();
        self.modified = false;
        self.capture_saved_data();
    }
    /// The project as it was at edit version `ver`, with this `data`, was written to `path` while editing could go on. Without a
    /// change since, it is saved ([`Document::mark_saved`]) and this says so. Otherwise the later changes stay unsaved.
    pub fn mark_written(&mut self, path: &str, data: ProjectData, ver: u64) -> bool {
        if self.edit_ver == ver {
            self.mark_saved(path);
            return true;
        }
        self.path = path.to_string();
        self.saved = Some(data);
        false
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

    /// True when something selected is locked (`crate::locks`), or is the result of a linked feature without its sources
    /// (`why::linked`): moving, resizing or turning it would not stick.
    pub fn sel_locked(&self) -> bool {
        sel_locked_in(&self.file.data, &self.sel)
    }

    /// True when shape `id`, loose or in a group, is locked (`locks::by_id`).
    pub fn loop_locked(&self, id: ObjectId) -> bool {
        crate::locks::by_id(&self.file.data, id)
    }

    /// True when shape `l` belongs to a locked imported drawing or is on a locked layer.
    pub fn loop_locked_ref(&self, l: &LoopData) -> bool {
        loop_locked_ref_in(&self.file.data, l)
    }

    /// A shape on a hidden layer: not drawn, not picked, not in a selection box.
    pub fn loop_hidden(&self, id: ObjectId) -> bool {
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

    /// The shape or placed Part whose visible outline is nearest to a point, within `tol`.
    pub fn pick_shape(&self, p: [f64; 2], tol: f64) -> Option<ObjectId> {
        crate::pick::edge(&self.file.data, p, tol, false, &Selection::new()).map(|h| h.id(false))
    }

    /// Like [`Document::pick_shape`] in Operations: a placed Part gives the feature touched (its Part shape's id).
    pub fn pick_feature(&self, p: [f64; 2], tol: f64) -> Option<ObjectId> {
        crate::pick::edge(&self.file.data, p, tol, true, &Selection::new()).map(|h| h.id(true))
    }

    /// Shape ids belonging to the same text or linked feature as `seed`.
    pub fn unit_of(&self, seed: &[ObjectId]) -> Vec<ObjectId> {
        crate::selection::unit_of(&self.file.data, seed)
    }

    /// [`Document::unit_of`] shape `id`.
    pub fn text_siblings(&self, id: ObjectId) -> Vec<ObjectId> {
        self.unit_of(&[id])
    }
}

/// [`Document::sel_locked`] for selection `sel` of project `d`.
pub fn sel_locked_in(d: &ProjectData, sel: &Selection) -> bool {
    !sel.is_empty() && (crate::shapes::linked::held(d, sel) || crate::locks::selection(d, sel))
}

/// [`Document::loop_locked_ref`] in `d`.
pub fn loop_locked_ref_in(d: &ProjectData, l: &LoopData) -> bool {
    crate::locks::shape(d, l)
}

/// [`Document::new_shape_layer`] in `d`.
pub fn new_shape_layer_in(d: &ProjectData) -> Option<ids::LayerId> {
    let active = d.active_layer;
    (active != ids::LayerId::FIRST && d.layers.iter().any(|l| l.id == active)).then_some(active)
}

/// [`Document::stamp_layer`] for use inside an edit, where only the data is at hand.
pub fn stamp_layer_in(d: &ProjectData, ls: &mut [LoopData]) {
    let lay = new_shape_layer_in(d);
    for l in ls {
        l.lay = lay;
    }
}

#[cfg(test)]
mod tests;
