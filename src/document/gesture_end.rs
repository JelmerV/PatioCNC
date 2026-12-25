//! How an open gesture (`Document::apply_continuous`) began, for the commands that work each frame out from there, and how it
//! ended, for the app to report and count.
use super::edit::EditError;
use super::Document;
use crate::history::journal::Gesture;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation};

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
    fn open_gesture(&self) -> Option<&Gesture> {
        self.gesture.as_ref().map(|(g, _)| g)
    }

    /// Shape `id` as it was when the open gesture began, when the gesture changed it.
    pub(crate) fn shape_before_gesture(&self, id: ObjectId) -> Option<&LoopData> {
        self.open_gesture()?.shape_before(id)
    }

    /// Operation `id` as it was when the open gesture began, when the gesture changed it.
    pub(crate) fn operation_before_gesture(&self, id: OperationId) -> Option<&Operation> {
        self.open_gesture()?.operation_before(id)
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
