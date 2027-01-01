//! What the frames of an open gesture (`Document::apply_continuous`) count from, for the commands that work each frame out from where
//! an edit began, and how a gesture ended, for the app to report and count.
use super::edit::{Change, EditError};
use super::Document;
use crate::curve::primitive::PrimitiveValue;
use crate::generators::Remade;
use crate::ids::ObjectId;
use crate::model::ProjectData;
use crate::selection::Selection;
use crate::sheets::Boards;
use std::mem::Discriminant;
use std::sync::Arc;

/// What the frames of one edit change. A gesture can hold several edits: Tab goes from one field to the next and the keyboard
/// stays in the window, so what was typed in both is one step.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FrameOf {
    /// The outline of this shape.
    Outline(ObjectId),
    /// This value of these drawn shapes.
    Value(Discriminant<PrimitiveValue>, Selection),
}

/// An edit of the open gesture that may go on with the next frame.
pub(super) struct Run {
    edit: FrameOf,
    began: Arc<ProjectData>,
    /// The version its last frame left.
    ver: u64,
}

/// An open gesture that could not be closed the way it was asked to ([`Document::take_gesture_failure`]). Not expected:
/// its net change, or the replay that takes it back, failed validation against the project, which only a project changed
/// outside its history can cause. Never silent, and never a change left in the project that the history does not account
/// for without saying so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GestureFailure {
    /// Its net change could not be recorded as one undo step, so it was taken back: the project, the selection and the
    /// unsaved-changes flag are as they were before the gesture.
    RolledBack { error: EditError },
    /// Cancelled, but it could not be taken back, so its change was kept as one undo step.
    Kept { error: EditError },
    /// Neither recorded nor taken back (the replay that takes it back checks the same state, so the two usually fail
    /// together). The change stays in the project, which is unsaved, and the undo and redo lists are cleared: their steps
    /// were recorded against the project without the change and could no longer be replayed faithfully over it.
    Stranded { error: EditError },
}

/// How the gestures closed since [`Document::take_gestures_ended`] last asked. One that could not be closed as asked is a
/// [`GestureFailure`] instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GesturesEnded {
    /// Became one undo step each.
    pub steps: u32,
    /// Left nothing to undo: ended where they began, or cancelled.
    pub unchanged: u32,
}

impl Document {
    /// Runs `f` for one frame of `edit` with the project as it was when that edit began: at its first frame in a row. When the
    /// open gesture changed anything else since the last one, the edit begins again here, so a frame that is worked out from there
    /// takes nothing back that is not its own. Outlines of several shapes may be changed in turn: each frame changes its own shape
    /// only. The only way to look back in a gesture.
    pub(crate) fn frame<R>(
        &mut self,
        edit: FrameOf,
        f: impl FnOnce(&mut Self, &ProjectData) -> R,
    ) -> R {
        let mut runs = std::mem::take(&mut self.runs);
        runs.retain(|r| self.gesture.is_some() && r.ver == self.edit_ver);
        let began = match runs.iter().position(|r| r.edit == edit) {
            Some(i) => runs.swap_remove(i).began,
            None => self.edit_snapshot(),
        };
        let r = f(self, &began);
        if self.gesture.is_some() {
            let outline = |e: &FrameOf| matches!(e, FrameOf::Outline(_));
            runs.retain(|r| outline(&r.edit) && outline(&edit));
            runs.push(Run {
                edit,
                began,
                ver: 0,
            });
            runs.iter_mut().for_each(|r| r.ver = self.edit_ver);
            self.runs = runs;
        }
        r
    }

    /// The last gesture that could not be closed as asked since the last call, if any ([`GestureFailure`]): the app tells
    /// the person, and treats the project as changed. Empties it.
    pub fn take_gesture_failure(&mut self) -> Option<GestureFailure> {
        self.gesture_failure.take()
    }

    /// How many gestures closed since the last call, and how: the usage recorder counts each as one edit. Empties it.
    pub fn take_gestures_ended(&mut self) -> GesturesEnded {
        std::mem::take(&mut self.gestures_ended)
    }
}

/// The changes, the note and what was made again, that make the generated sets of a project for the sheets they lie on now, given where the shapes lay before.
pub(super) type FollowMoves = fn(&Boards, &ProjectData) -> (Vec<Change>, Option<String>, Remade);

impl Document {
    /// With several sheets: when the gesture the next frame belongs to ends, `make` says what becomes of the sets it moved over them. That is
    /// the gesture's last frame, so a set is made for the sheet it ends on and never for one it only passes: that could undo what a
    /// person changed by hand in it.
    pub(crate) fn follow_moves_at_end(&mut self, make: FollowMoves) {
        if self.moves.is_none() && crate::sheets::several(&self.file.data) {
            self.moves = Some((Boards::new(&self.file.data), make));
        }
    }

    /// The last frame of the open gesture ([`Document::follow_moves_at_end`]). A refused one leaves the sets as they are.
    pub(super) fn follow_moves(&mut self) {
        let Some((was, make)) = self.moves.take().filter(|_| self.gesture.is_some()) else {
            return;
        };
        let (changes, note, remade) = make(&was, &self.file.data);
        let last = self.remaking(remade, |doc| doc.apply_continuous(None, changes));
        if last.is_ok() {
            if let Some(note) = note {
                self.add_note(note);
            }
        }
    }
}
