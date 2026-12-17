//! Fit joints: find the joints of a flat-pack design (slots, fingers, tabs, notches, mortises) and fit them to the stock.
//!
//! A downloaded design is drawn for one sheet thickness; its slots and fingers must follow the thickness of the stock it is
//! cut from. Detection and adjustment are ported from slotfit, the maintainer's own Python program, following its
//! specification (§5, §6); the plan is `docs/plans/fit-joints.md`.
//!
//! Detection ([`detect`](fn@detect)): closed shapes become parts made of segments ([`segments`](mod@segments), [`parts`]), the parts
//! give candidate measures ([`measures`](mod@measures)), the measures give the design thickness ([`thickness`](mod@thickness)) (J1); the detectors
//! find the features of each thickness group, each with its roles, measure, status and key ([`detect`](mod@detect)), and the
//! features get their confidence and mates ([`mates`]) (J2).
//!
//! Adjustment ([`adjust`](fn@adjust), J3): each thickness group gets a target, a fit and anchors ([`Fitting`]), a feature
//! may have its own by key; width features become `target + clearance` wide and depth features `target + depth_offset`
//! deep by edge moves (`moves`): lines move along their normals and the contours are regenerated
//! ([`adjust`](mod@adjust)). A joint (features linked by mates) adjusts as a whole or keeps its geometry with the reason;
//! points no move reaches stay exactly as drawn, and each shape keeps its order, direction and start.
//!
//! A fitted set (J4) keeps its drawn design and settings in its group's record and follows the stock's thickness through
//! the generator `generators::fit_joints`; the commands that make and change one are in `commands::fit_joints`.
//!
//! Keys ([`parts::key`]) differ from slotfit's in one way: slotfit takes points relative to the part's bounding box, so a
//! turned part gets new keys. Here the part is first brought into a canonical frame (the quarter turn whose view of the
//! part is the smallest), so a part keeps its keys when it is moved, turned by quarter turns or copied. Turns by other
//! angles, and mirrors, give new keys.
//!
//! Mates also go further than slotfit's: slotfit records a mate only between two features that are each other's only
//! candidate, so the copies in a design (a box's two ends, an egg-crate's strips) are never mated. Here a group of
//! candidates that splits into two equal, fully matching sides is one joint (see [`mates`]).
pub mod adjust;
pub mod detect;
pub mod mates;
pub mod measures;
mod moves;
pub mod parts;
pub mod segments;
pub mod thickness;

use crate::model::LoopData;
pub use adjust::{
    DepthAnchor, Fit, Fitted, Fitting, GroupFit, Outcome, Override, Refusal, Skip, WidthAnchor,
};
pub use detect::{Axis, Feature, FeatureKind, Reason, Roles, Status};
pub use mates::{Mate, MateKind};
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
    /// A measure belongs to a thickness group when it is within max(this (mm), `match_tolerance_ratio` × design) of it.
    pub match_tolerance_mm: f64,
    pub match_tolerance_ratio: f64,
    /// Features less sure than this start switched off (as do features without a mate, however sure).
    pub min_confidence: f64,
}

impl Settings {
    /// How far (mm) a measure may lie from a group's design thickness `design` and still belong to it.
    pub fn match_tolerance(&self, design: f64) -> f64 {
        self.match_tolerance_mm
            .max(self.match_tolerance_ratio * design)
    }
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
            match_tolerance_mm: 0.15,
            match_tolerance_ratio: 0.05,
            min_confidence: 0.5,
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

/// What detection found: the analysis, the features and the joints between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Detection {
    pub analysis: Analysis,
    /// Ordered by part, contour, first and last segment, kind.
    pub features: Vec<Feature>,
    /// Ordered by kind, then by their first feature.
    pub mates: Vec<Mate>,
}

impl Detection {
    /// Switches on the features with these keys (every copy of each): the person's choice for a feature that starts off,
    /// one without a mate or one detection is not sure of. A fit of this detection then adjusts them.
    pub fn switch_on(&mut self, keys: &std::collections::BTreeSet<u64>) {
        for f in self.features.iter_mut().filter(|f| keys.contains(&f.key)) {
            f.enabled = true;
        }
    }
}

/// The features of the parts in the thickness groups, with their keys, confidence and mates.
pub fn features(
    parts: &[Part],
    groups: &[ThicknessGroup],
    s: &Settings,
) -> (Vec<Feature>, Vec<Mate>) {
    let drafts = detect::detect(parts, groups, s);
    let mates = mates::find(parts, &drafts, s);
    let of_each = mates::of_each(&drafts, &mates);
    let features = drafts
        .into_iter()
        .zip(of_each)
        .map(|(d, m)| {
            let c = mates::confidence(parts, groups, &d, !m.is_empty(), s);
            let part = &parts[d.part];
            d.finish(part, c, m, s)
        })
        .collect();
    (features, mates)
}

/// Everything detection finds in `loops`: the analysis ([`analyse`]), then the features and their mates.
pub fn detect(loops: &[LoopData], s: &Settings) -> Detection {
    let analysis = analyse(loops, s);
    let (features, mates) = features(&analysis.parts, &analysis.thickness.groups, s);
    Detection {
        analysis,
        features,
        mates,
    }
}

/// The shapes `loops` with the features `d` found in them fitted as `fitting` asks: width features `target + clearance`
/// wide, depth features `target + depth_offset` deep, a joint as a whole or not at all ([`adjust`](mod@adjust)). `d` is
/// the detection of `loops` with the settings `s`.
pub fn adjust(loops: &[LoopData], d: &Detection, fitting: &Fitting, s: &Settings) -> Fitted {
    adjust::fit(loops, d, fitting, s)
}

#[cfg(test)]
mod tests;
