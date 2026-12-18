//! Power-of-ten [`Bucket`]s for counts and the frame-time [`Histogram`].

use serde::{Deserialize, Serialize};

/// A count rounded to its power of ten: 0 is `0`, 1–9 is `1`, 10–99 is `2`, 100–999 is `3`, … (the number of decimal
/// digits). A project's shape or move count never identifies it; its order of magnitude is what a report needs.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Bucket(pub u8);

/// The bucket of `n`.
pub fn bucket(n: u64) -> Bucket {
    let mut digits = 0u8;
    let mut v = n;
    while v > 0 {
        digits += 1;
        v /= 10;
    }
    Bucket(digits)
}

impl Bucket {
    /// The smallest and largest count in the bucket.
    pub fn range(self) -> (u64, u64) {
        match self.0 {
            0 => (0, 0),
            d if d >= 20 => (10u64.pow(19), u64::MAX),
            d => (10u64.pow(u32::from(d) - 1), 10u64.pow(u32::from(d)) - 1),
        }
    }
}

impl std::fmt::Display for Bucket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (lo, hi) = self.range();
        if lo == hi {
            write!(f, "{lo}")
        } else {
            write!(f, "{lo}-{hi}")
        }
    }
}

/// The upper edges, in microseconds, of the frame-time histogram's bins; the last bin holds everything above the last
/// edge. 16.7 ms is one frame at 60 Hz, 50 ms the slow-frame limit.
pub const FRAME_EDGES_US: [u32; 9] = [
    2_000, 4_000, 8_000, 16_700, 33_300, 50_000, 100_000, 250_000, 1_000_000,
];

/// A histogram of frame CPU times: one count per bin of [`FRAME_EDGES_US`], plus one for longer frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Histogram(pub [u32; FRAME_EDGES_US.len() + 1]);

impl Histogram {
    /// Counts one frame of `us` microseconds.
    #[inline]
    pub fn add(&mut self, us: u32) {
        let i = FRAME_EDGES_US
            .iter()
            .position(|edge| us <= *edge)
            .unwrap_or(FRAME_EDGES_US.len());
        self.0[i] = self.0[i].saturating_add(1);
    }

    pub fn merge(&mut self, other: &Histogram) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a = a.saturating_add(b);
        }
    }

    pub fn total(&self) -> u64 {
        self.0.iter().map(|c| u64::from(*c)).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    /// The upper edge of the bin that holds the `p`th percentile (0–100), in microseconds: `None` with no frames, and
    /// `u32::MAX` when it falls past the last edge.
    pub fn percentile_us(&self, p: u32) -> Option<u32> {
        let total = self.total();
        if total == 0 {
            return None;
        }
        // the rank of the percentile, 1-based: the smallest rank whose share reaches p
        let rank = (total * u64::from(p.min(100))).div_ceil(100).max(1);
        let mut seen = 0u64;
        for (i, c) in self.0.iter().enumerate() {
            seen += u64::from(*c);
            if seen >= rank {
                return Some(FRAME_EDGES_US.get(i).copied().unwrap_or(u32::MAX));
            }
        }
        Some(u32::MAX)
    }
}
