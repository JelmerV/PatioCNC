//! Text to outlines: the glyph contours of a font, flattened into closed polygons (one shape per contour,
//! so the holes of letters like O and A are separate shapes inside the outer one).
//!
//! Here: how a text is set (`TextStyle`). `outline` sets it, `along` bends it round a circle or along a shape, `affine` finds and
//! applies the move it has had since, `letters` finds the outlines that stay when it is set again, and `relay` sets the text of a group again.

mod affine;
mod along;
pub(crate) mod letters;
mod outline;
mod relay;

pub use affine::{apply_affine, fit_affine, Affine};
pub use along::along_shape;
pub(crate) use along::bend;
pub use letters::Letter;
pub use outline::{name_bitmap, pair_kerning, text_loops, with_shadow};
pub use relay::{relay_group, shape_path, RelayFont};

/// How the app gives the texts that regenerate (along a shape, `generators::text`) the fonts of the computer.
pub use crate::generators::{bundled_font, set_font_resolver, FontResolver};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// How the letters are laid out: along a straight baseline, around a circle (outside it, reading clockwise over the top,
/// or inside the bottom, reading left to right under it), stacked top to bottom, or along the edge of a shape (`Shape`, see
/// [`along_shape`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Flow {
    #[default]
    Straight,
    ArcTop,
    ArcBottom,
    Vertical,
    Arc,
    Shape,
}

#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    /// Height of capital letters, in mm.
    pub size_mm: f64,
    /// Extra space added after every letter, in mm.
    pub spacing_mm: f64,
    /// Extra space added after every space character, in mm (on top of the letter spacing).
    pub word_spacing_mm: f64,
    /// Move pairs of letters (AV, To...) together or apart as the font says.
    pub kerning: bool,
    pub align: Align,
    pub flow: Flow,
    /// Radius of the circle the baseline follows, mm (arc flows only).
    pub radius_mm: f64,
    /// Flow::Arc: where on the circle the text sits (degrees, 90 = top, 270 = bottom), and whether the letters stand towards the centre.
    pub arc_deg: f64,
    pub arc_in: bool,
    /// A second copy of the letters, moved by this much (mm); [0, 0] means none.
    pub shadow: [f64; 2],
}

impl TextStyle {
    pub fn plain(size_mm: f64, spacing_mm: f64, align: Align) -> Self {
        TextStyle {
            size_mm,
            spacing_mm,
            word_spacing_mm: 0.0,
            kerning: false,
            align,
            flow: Flow::Straight,
            radius_mm: 0.0,
            arc_deg: 90.0,
            arc_in: false,
            shadow: [0.0, 0.0],
        }
    }
}

#[cfg(test)]
mod tests;
