//! Commands on native curve shapes (native curves CV2a, increment 3): add a contour, set a shape's contour (the commit of a
//! node or handle drag, a split, a change of segment kind, open or close), reverse, and the deliberate conversion to a
//! polyline. Each is one undo step, or with `continuous` a frame of the open gesture; the shape's undo record is the whole
//! shape, contour included, so Undo and Redo bring back the exact curve. A shape that is locked, linked, generated or placed
//! by a Part instance is refused with its reason (`why::editable`). A batch that would take the project past the points a
//! file can be opened with is refused by the document (`EditError::TooManyCurvePoints`).
use crate::curve::{Contour, CurveError};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::ids::ObjectId;
use crate::model::native::NativeError;
use crate::model::LoopData;
use crate::selection::Selection;
use crate::shapes;
use crate::{i18n, why};

use super::Outcome;

/// Why a curve command did nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum CurveCommandError {
    /// The shape cannot be edited: locked, linked, generated, placed by a Part instance, or not there.
    NotEditable(&'static str),
    /// The shape is not there, or has no current curve geometry (it is a polyline).
    NotCurved,
    /// The contour is not valid, or its points cannot be derived.
    Geometry(NativeError),
    /// The document refused the batch.
    Edit(EditError),
}

impl std::fmt::Display for CurveCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotEditable(why) => f.write_str(why),
            Self::NotCurved => f.write_str(i18n::tr("This shape is a polyline, not a curve")),
            Self::Geometry(e) => e.fmt(f),
            Self::Edit(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for CurveCommandError {}

impl From<EditError> for CurveCommandError {
    fn from(e: EditError) -> Self {
        Self::Edit(e)
    }
}

impl From<NativeError> for CurveCommandError {
    fn from(e: NativeError) -> Self {
        Self::Geometry(e)
    }
}

impl From<CurveError> for CurveCommandError {
    fn from(e: CurveError) -> Self {
        Self::Geometry(NativeError::Geometry(e.to_string()))
    }
}

fn editable(doc: &Document, sel: &Selection) -> Result<(), CurveCommandError> {
    match why::editable(doc.data(), sel) {
        Some(why) => Err(CurveCommandError::NotEditable(why)),
        None => Ok(()),
    }
}

/// The shape `id`'s contour, when it is a current native shape.
pub fn contour_of(doc: &Document, id: ObjectId) -> Option<&Contour> {
    doc.data()
        .loops
        .iter()
        .find(|l| l.id == id)
        .and_then(LoopData::native)
        .map(|n| n.contour())
}

/// Adds a shape whose geometry is `c` (exact: no approximation bound), on the layer new shapes go on
/// (`document::new_shape_layer_in`: the active layer, or none for the first, as every drawn shape), with a new id that
/// becomes the selection.
pub fn add_contour(doc: &mut Document, c: Contour) -> Result<Outcome<ObjectId>, CurveCommandError> {
    let mut l = LoopData::default();
    l.set_native(c, None)?;
    l.lay = crate::document::new_shape_layer_in(doc.data());
    Ok(super::modify::add_shape(doc, l)?)
}

/// Sets the shape `id`'s contour to `c`, keeping its bound already spent: the commit of a node, handle or segment edit
/// (`Contour::with_node`, `with_handle`, `with_kind`, `with_closed`, `split`). Its chosen start stays at the nearest point to
/// where it was; manual tabs keep their place in the shape's box, as for every shape. With `continuous`, a frame of the open
/// gesture (a drag), which `Document::end_continuous` records as one step.
pub fn set_contour(
    doc: &mut Document,
    id: ObjectId,
    c: Contour,
    continuous: bool,
) -> Result<Outcome<()>, CurveCommandError> {
    let sel: Selection = [id].into_iter().collect();
    editable(doc, &sel)?;
    let old = doc
        .data()
        .loops
        .iter()
        .find(|l| l.id == id)
        .ok_or(CurveCommandError::NotCurved)?;
    let ce = old
        .native()
        .ok_or(CurveCommandError::NotCurved)?
        .error_bound();
    let start = old.start.and_then(|f| shapes::point_at_fraction(old, f));
    let mut new = old.clone();
    new.set_native(c, ce)?;
    if let Some(p) = start {
        new.start = shapes::fraction_at(&new, p).map(|(f, _)| f).or(new.start);
    }
    let label = i18n::tr("Edit curve");
    Ok(super::edit_shapes(
        doc,
        Some(label),
        &sel,
        continuous,
        |l| *l = new.clone(),
    )?)
}

/// Reverses the direction of the curved shapes in `sel` (polylines in it are left as they are). A chosen start stays at the
/// same place: the fraction `f` of the way round becomes `1 - f`. Returns how many shapes were reversed.
pub fn reverse_curves(
    doc: &mut Document,
    sel: &Selection,
) -> Result<Outcome<usize>, CurveCommandError> {
    editable(doc, sel)?;
    // every reversed shape is made first, so a failure changes nothing
    let mut done = std::collections::HashMap::new();
    for l in doc.data().loops.iter().filter(|l| sel.contains(&l.id)) {
        let Some(nat) = l.native() else { continue };
        let mut r = l.clone();
        r.set_native(nat.contour().reversed().0, nat.error_bound())?;
        r.start = r.start.map(|f| if f > 0.0 { 1.0 - f } else { 0.0 });
        done.insert(l.id, r);
    }
    let n = done.len();
    let label = i18n::tr("Reverse curve");
    let o = super::edit_shapes(doc, Some(label), sel, false, |l| {
        if let Some(r) = done.get(&l.id) {
            *l = r.clone();
        }
    })?;
    Ok(Outcome {
        value: n,
        changed: o.changed,
        revision: o.revision,
    })
}

/// Turns the curved shapes in `sel` into polylines of their current points: the deliberate conversion (within 0.005 mm of
/// the curve). Undo brings the curves back. Returns how many shapes were converted.
pub fn convert_to_polylines(
    doc: &mut Document,
    sel: &Selection,
) -> Result<Outcome<usize>, CurveCommandError> {
    editable(doc, sel)?;
    let mut n = 0;
    let label = i18n::tr("Convert to polyline");
    let o = super::edit_shapes(doc, Some(label), sel, false, |l| {
        if l.is_native() {
            l.drop_native();
            n += 1;
        }
    })?;
    // the person asked for it: no note that curves became polylines
    doc.forget_lost_curves(sel);
    Ok(Outcome {
        value: n,
        changed: o.changed,
        revision: o.revision,
    })
}
