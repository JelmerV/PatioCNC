//! Re-export of the neutral [`Program`] intermediate representation from `patio-verify`.
pub use patio_verify::program::{
    ArcTo, CommentKind, DwellWhy, Event, Meta, NumberFrom, Program, ToolRef, Xyz,
};
// Generator-side only (the setup sheet and the post's description): public in `patio-verify` because it crosses the crate
// boundary, but not part of core's API.
pub(crate) use patio_verify::program::ToolUse;
