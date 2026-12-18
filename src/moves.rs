//! Re-export of the neutral [`Move`] record from `patio-verify`.
//!
//! Plain data only: `moves` lives in `patio-verify` so the independent readers and the generator share
//! the move record without coupling to `toolpath` or `post`.
pub use patio_verify::moves::Move;
