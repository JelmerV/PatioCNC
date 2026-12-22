//! What a continuous gesture came to when it closed: an ending to count, or a failure to tell.
use super::edit::EditError;

/// An open gesture that could not be closed the way it was asked to ([`super::Document::take_gesture_failure`]). Not expected:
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

/// The continuous gestures closed since [`super::Document::take_gesture_ends`] last asked, by what they came to. One that could
/// not be closed as asked is a [`GestureFailure`] instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GestureEnds {
    /// Became one undo step.
    pub changed: u32,
    /// Ended where they began, or were cancelled: no step.
    pub unchanged: u32,
}
