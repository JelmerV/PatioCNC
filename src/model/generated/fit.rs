//! The record of a fitted set (fit-joints plan J4, `Generated::FitJoints`): the design as drawn, so every refit starts from the
//! drawing and never from an earlier refit (decision S2), the settings of its thickness groups and features, and what it takes
//! to recognise the shapes it last made. The enums mirror `fit_joints::{Fit, WidthAnchor, DepthAnchor}` with names of their
//! own, so the file format does not follow a rename in the algorithm.
//!
//! Version 2 (approved by the maintainer, 2026-12-17) adds `last`: the shapes as last fitted, so finding where a set stands
//! never depends on a later build fitting the old design to the same points. A version 1 record (no `last`) is still read;
//! the first refit that finds its set writes it as version 2.
use serde::{Deserialize, Serialize};

use super::{hex64, v1};
use crate::ids::ObjectId;

/// The version of the records this build writes.
pub const FIT_VERSION: u32 = 2;

/// A fitted set: its shapes are the group's shapes, one for each drawn shape.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FitRecord {
    #[serde(default = "v1")]
    pub v: u32,
    /// The design as drawn: each member as it was before the first fit, by the member's id.
    pub design: Vec<DrawnShape>,
    /// The design thickness the person gave (mm); none: detection estimates it from the drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_mm: Option<f64>,
    /// The settings of each thickness group, in the order detection finds the groups (`fit_joints::Thickness::groups`); a
    /// group without an entry is left as drawn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<FitGroup>,
    /// Features with settings of their own, by feature key (`fit_joints::Feature::key`), in rising key order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<FitOverride>,
    /// The stock's thickness (mm) the set was last fitted at: what the groups that follow the stock were fitted to.
    #[serde(default)]
    pub t: f64,
    /// A fingerprint of the shapes the set was last fitted to, in the design's frame (their points, in order): it tells a
    /// set made by another version of the fit from a set changed by hand. Saved as hex digits ([`hex64`]).
    #[serde(default, with = "hex64")]
    pub fp: u64,
    /// The shapes as last fitted, in the design's frame, one for each drawn shape in the design's order (since version 2;
    /// empty in a version 1 record).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last: Vec<FittedShape>,
}

/// One member as last fitted: its points in the design's frame.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FittedShape {
    pub id: ObjectId,
    pub pts: Vec<i64>,
}

/// One member as drawn: its points and what makes it a rectangle, a circle or an ellipse.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct DrawnShape {
    pub id: ObjectId,
    pub pts: Vec<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rc: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub el: Option<f64>,
}

/// The settings of one thickness group.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct FitGroup {
    /// The thickness (mm) its joints are fitted to; none: the stock's, followed when it changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_mm: Option<f64>,
    #[serde(default)]
    pub fit: FitChoice,
    #[serde(default)]
    pub width: FitWidth,
    #[serde(default)]
    pub depth: FitDepth,
    /// Added to finger, tab and notch depths (mm).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub depth_offset_mm: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// A feature's own settings; none takes its group's.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct FitOverride {
    /// Saved as hex digits ([`hex64`]).
    #[serde(with = "hex64")]
    pub key: u64,
    /// Left as drawn, and its joint with it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub off: bool,
    /// Fitted though it starts switched off (a feature that meets nothing on another part): the person's choice.
    #[serde(default, skip_serializing_if = "is_false")]
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<FitWidth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<FitDepth>,
}

/// The clearance of a slot over the sheet (`fit_joints::Fit`): `"snug"`, or `{"custom": 0.05}` (mm).
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FitChoice {
    Press,
    #[default]
    Snug,
    Slip,
    Loose,
    Custom(f64),
}

/// Which wall of a width feature stays (`fit_joints::WidthAnchor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FitWidth {
    #[default]
    Centre,
    Left,
    Right,
}

/// Which line of a depth feature stays (`fit_joints::DepthAnchor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FitDepth {
    #[default]
    KeepOutside,
    KeepInside,
}
