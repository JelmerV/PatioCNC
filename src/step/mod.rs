//! STEP import of flat parts ([plan](../../docs/plans/step-import.md)): reads the exact solids of an AP203, AP214 or AP242 file.
//!
//! - `part21`: the text format (ISO 10303-21) as a table of numbered entities with typed accessors. No geometry.
//! - `solids`: the solids of that table in millimetres, with their names, counts, faces and flattened edges.
//!
//! Everything here is pure: bytes in, values out, no project and no file access. A file is untrusted input: whatever it holds,
//! reading it ends in a value or an error within the limits below, never in a panic, a loop or an allocation without bound.
//! What the reader does not support is refused by name, never approximated.
//!
//! The messages are plain English and not yet translated: nothing shows them until the import window exists (S5).
mod assembly;
pub mod curves;
pub mod geometry;
pub mod part21;
pub mod solids;
mod units;

/// The largest file that is read, in bytes.
pub const MAX_BYTES: usize = 64 << 20;
/// The most entities a file may hold.
pub const MAX_ENTITIES: usize = 2_000_000;
/// The most values (numbers, texts, references, lists and so on) a file may hold. A value takes 16 bytes.
pub const MAX_VALUES: usize = 16_000_000;
/// How deep lists may nest inside an entity, and how long a chain of references may be.
pub const MAX_DEPTH: usize = 64;

/// Curves are flattened to within this distance of the exact curve, in mm: half of it for the flattening itself, half for the
/// distance a vertex may lie off its curve.
pub const TOL_MM: f64 = 0.02;
/// The largest coordinate or radius that is read, in mm (1 km).
const MAX_MM: f64 = 1e6;
/// The most points, edges and faces that are kept, in units of about 32 bytes: a point is one unit.
const MAX_STORED: usize = 16_000_000;
/// The most steps the reading of the solids may take. Many solids may share one large curve in the file, so the size of the file
/// alone does not limit the work.
const MAX_WORK: usize = 200_000_000;

/// Why a solid was not read.
enum Fault {
    /// This solid is refused; the others are still read.
    Solid(String),
    /// The whole file is beyond a limit.
    File(String),
}

impl From<String> for Fault {
    fn from(s: String) -> Self {
        Fault::Solid(s)
    }
}

/// What is left of [`MAX_STORED`] and [`MAX_WORK`], over the whole file.
struct Budget {
    stored: usize,
    work: usize,
}

impl Budget {
    fn new() -> Self {
        Budget {
            stored: MAX_STORED,
            work: MAX_WORK,
        }
    }

    fn store(&mut self, n: usize) -> Result<(), Fault> {
        self.work(n)?;
        self.stored = Self::take(self.stored, n)?;
        Ok(())
    }

    fn work(&mut self, n: usize) -> Result<(), Fault> {
        self.work = Self::take(self.work, n)?;
        Ok(())
    }

    fn take(left: usize, n: usize) -> Result<usize, Fault> {
        left.checked_sub(n)
            .ok_or_else(|| Fault::File("the solids of this file are too large to read".into()))
    }
}
