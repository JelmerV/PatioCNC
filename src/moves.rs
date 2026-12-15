//! The move record: one straight piece of the machine's path with its time and what it belongs to. The generator (`toolpath`) makes a
//! list of them from the operations; the replay (`replay`) makes one from the G-code text. The timing (`motion`), the simulation, the
//! warnings and the 3D preview work on either.
//!
//! A neutral home for the type: the replay reads the text on its own and shares no code with `toolpath` or the posts (the independence
//! rule in `docs/architecture/cam.md`), so the type both build cannot live in `toolpath`. Plain data only: nothing here decides G-code or reads it,
//! and this module imports neither `toolpath` nor `post` (`tests/independence.rs` holds it to that).

use crate::role::ToolRole;

#[derive(Debug, Clone)]
pub struct Move {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub cut: bool,
    /// Minutes, including the machine's time correction.
    pub dt: f64,
    /// The speed it is programmed at, mm/min (the machine's rapid rate for a rapid).
    pub feed: f64,
    /// The machine stands still before this move (the spindle starting, a dwell, a tool change): it starts from rest.
    pub stop: bool,
    /// 1-based pass number inside the operation (0 = approach).
    pub pass: usize,
    pub op: usize,
    /// Which of the operation's tools cuts it: its tool, its second tool (the flat end mill of an inlay, a V-carve's clearing or a
    /// relief's roughing; a pocket's cleanup cutter) or its detail tool (the detail ball of a relief).
    pub role: ToolRole,
    /// The flat lap that levels the floor after the ramped passes: part of the last pass, not a pass of its own.
    pub lap: bool,
}

impl Move {
    /// The move's tool slot in the simulation (three per operation, in [`ToolRole`] order).
    pub fn slot(&self) -> usize {
        self.op * ToolRole::ALL.len() + self.role.index()
    }
}
