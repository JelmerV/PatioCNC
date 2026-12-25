//! How an open gesture (`Document::apply_continuous`) ended, for the app to report and count.
use super::edit::{Change, EditError};
use super::Document;
use crate::model::ProjectData;
use crate::sheets::Boards;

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

/// The changes, and the note, that make the generated sets of a project for the sheets they lie on now, given where the shapes lay before.
pub(super) type FollowMoves = fn(&Boards, &ProjectData) -> (Vec<Change>, Option<String>);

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
        let (changes, note) = make(&was, &self.file.data);
        if self.apply_continuous(None, changes).is_ok() {
            if let Some(note) = note {
                self.add_note(note);
            }
        }
    }
}
