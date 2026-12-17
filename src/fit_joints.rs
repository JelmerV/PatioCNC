//! Fit joints: find the joints of a flat-pack design (slots, fingers, tabs, notches, mortises) and fit them to the stock.
//!
//! A downloaded design is drawn for one sheet thickness; its slots and fingers must follow the thickness of the stock it is
//! cut from. Detection and adjustment are ported from slotfit, the maintainer's own Python program, following its
//! specification (§5, §6); the plan is `docs/plans/fit-joints.md`.
//!
//! This first step (J1) is the detection front end: closed shapes become parts made of segments ([`segments`],
//! [`parts`]), the parts give candidate measures ([`measures`]), and the measures give the design thickness ([`thickness`]).
//! The detectors, keys of features and mates (J2) and the adjustment (J3) build on these.
//!
//! Keys ([`parts::key`]) differ from slotfit's in one way: slotfit takes points relative to the part's bounding box, so a
//! turned part gets new keys. Here the part is first brought into a canonical frame (the quarter turn whose view of the
//! part is the smallest), so a part keeps its keys when it is moved, turned by quarter turns or copied. Turns by other
//! angles, and mirrors, give new keys.
pub mod measures;
pub mod parts;
pub mod segments;
pub mod thickness;

use crate::model::LoopData;
pub use measures::{Measure, MeasureKind};
pub use parts::Part;
pub use segments::{Contour, Segment, SegmentId, SegmentKind};
pub use thickness::{Cluster, Thickness, ThicknessGroup};

/// Sheet thicknesses that are common stock (mm): metric sheet, then inch fractions. A cluster near one scores higher.
pub const DEFAULT_STOCK_MM: [f64; 24] = [
    1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 9.0, 10.0, 12.0, 15.0, 16.0, 18.0, 19.0, 22.0, 25.0, 1.5875,
    3.175, 4.7625, 6.35, 9.525, 12.7, 15.875, 19.05,
];

/// Detection settings, with slotfit's defaults for a drawing of normal quality.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Lines this close to parallel (degrees) count as parallel; points this close to a line stay in its straight run.
    pub parallel_tolerance_deg: f64,
    /// Sorted measures further apart than this (mm) start a new cluster.
    pub cluster_bandwidth_mm: f64,
    /// Measures outside this range (mm) are not a sheet thickness.
    pub thickness_min_mm: f64,
    pub thickness_max_mm: f64,
    /// Short chamfers at a slot mouth up to this long (mm) are skipped when matching walls.
    pub lead_in_max_mm: f64,
    /// Clusters with fewer measures do not count.
    pub min_cluster_size: usize,
    /// A gap-only and a step-only cluster this close (mm) are one; 0 = max(0.3 mm, 2 × cluster bandwidth).
    pub fit_pairing_mm: f64,
    /// Other clusters scoring at least this share of the best become thickness groups too.
    pub group_score_ratio: f64,
    /// Common stock thicknesses (mm).
    pub stock_mm: Vec<f64>,
    /// The design thickness the person typed (mm), instead of the estimate.
    pub design_mm: Option<f64>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            parallel_tolerance_deg: 0.5,
            cluster_bandwidth_mm: 0.1,
            thickness_min_mm: 0.8,
            thickness_max_mm: 30.0,
            lead_in_max_mm: 1.5,
            min_cluster_size: 3,
            fit_pairing_mm: 0.0,
            group_score_ratio: 0.3,
            stock_mm: DEFAULT_STOCK_MM.to_vec(),
            design_mm: None,
        }
    }
}

/// What detection found so far: the parts, their measures and the thickness estimate.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub parts: Vec<Part>,
    pub measures: Vec<Measure>,
    pub thickness: Thickness,
}

/// The parts of the closed shapes among `loops` (open paths and drill points are left out).
pub fn segments(loops: &[LoopData], s: &Settings) -> Vec<Part> {
    parts::build(loops, s.parallel_tolerance_deg)
}

/// The gap and step measures of the parts.
pub fn measures(parts: &[Part], s: &Settings) -> Vec<Measure> {
    measures::collect(parts, s)
}

/// The thickness groups of the measures, or the `given` design thickness as the only group.
pub fn thickness(measures: &[Measure], s: &Settings, given: Option<f64>) -> Thickness {
    thickness::estimate(measures, s, given)
}

/// Parts, measures and thickness of `loops`; `s.design_mm` replaces the estimate when set.
pub fn analyse(loops: &[LoopData], s: &Settings) -> Analysis {
    let parts = segments(loops, s);
    let measures = measures(&parts, s);
    let thickness = thickness(&measures, s, s.design_mm);
    Analysis {
        parts,
        measures,
        thickness,
    }
}

#[cfg(test)]
mod tests;
