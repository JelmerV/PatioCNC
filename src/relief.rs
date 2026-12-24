//! 3D relief carving: an STL model reduced to a height map, and the planning of the roughing and
//! finishing passes over it. The G-code itself is written by `toolpath`.
//!
//! Split by stage: `b64` (the stored heights), `mesh` (STL and OBJ to a height map), `picture` (a picture to a height map),
//! `field` (the surface and the tool's footprint over it), `finish` (finishing lines, what the ball leaves, the detail pass) and
//! `rough` (the roughing plan and what it has cleared).
use crate::model::Relief;

mod b64;
mod field;
mod finish;
mod mesh;
mod picture;
mod rough;

pub(crate) use b64::{b64_decode, b64_encode};
pub use field::{Field, Footprint};
pub(crate) use finish::{
    cut_runs, detail_lines_cancel, finish_lines_cancel, leftover_mask_cancel, simplify, Piece,
};
pub use finish::{detail_lines, dilate, finish_lines, leftover_mask};
pub use mesh::{Mesh, Orient, Up};
pub use picture::{shrink_picture, PicParams};
pub use rough::{Cleared, Rough};

impl Relief {
    /// Model size on the stock, mm.
    pub fn size(&self) -> (f64, f64) {
        (
            self.nx as f64 * self.res * self.scale,
            self.ny as f64 * self.res * self.scale,
        )
    }

    /// Heights 0..1 (1 = the top of the model), row by row from the bottom.
    pub fn heights(&self) -> Vec<f32> {
        let b = b64_decode(&self.hm).unwrap_or_default();
        let mut v: Vec<f32> = b
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]) as f32 / 65535.0)
            .collect();
        v.resize(self.nx * self.ny, 0.0);
        v
    }
}

#[cfg(test)]
mod tests;
