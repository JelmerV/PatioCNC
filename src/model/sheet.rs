//! A further sheet of material (`crate::sheets`).
use serde::{Deserialize, Serialize};

use super::{Clamp, Stock};
use crate::ids::ObjectId;

/// One more board of the project, beside the first (`ProjectData::stock`) in the same drawing. It is cut by its own program.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Sheet {
    /// From the one id space of shapes and groups (`ids`).
    #[serde(default, skip_serializing_if = "ObjectId::is_none")]
    pub id: ObjectId,
    /// The lower-left corner in the drawing, in whole mm.
    pub x: f64,
    pub y: f64,
    pub stock: Stock,
    /// From the sheet's corner; `None` = the same as on sheet 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clamps: Option<Vec<Clamp>>,
}
