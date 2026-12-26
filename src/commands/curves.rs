//! Commands on native curve shapes (native curves CV2a, increment 3): add a contour, set a shape's contour (the commit of a
//! node or handle drag, a split, a change of segment kind, open or close), the node edits ([`nodes`]), reverse, and the
//! conversions ([`convert`]). An edit of a polyline lifts it to a curve in the same step (curves everywhere AC2a). Each is one
//! undo step, or with `continuous` a frame of the open gesture; the shape's undo record is the whole shape, contour included,
//! so Undo and Redo bring back the exact curve. A shape that is locked, linked, generated or placed by a Part instance is
//! refused with its reason (`why::editable`). A batch that would take the project past the points a file can be opened with is
//! refused by the document (`EditError::TooManyCurvePoints`).
use crate::curve::{Contour, CurveError, Remap, Seg, SegType};
use crate::document::edit::EditError;
use crate::document::{Document, FrameOf};
use crate::ids::ObjectId;
use crate::model::native::NativeError;
use crate::model::{LoopData, ProjectData};
use crate::parts::lift;
use crate::selection::Selection;
use crate::shapes::keep::{Kept, Succession};
use crate::shapes::{Drawing, LiftError};
use crate::toolpath::accuracy::Budget;
use crate::{i18n, why};
use std::collections::BTreeSet;

use super::reshape::reshape;
use super::Outcome;

mod convert;
mod nodes;
pub(crate) use convert::can_become_curve;
pub use convert::{
    convert_to_curves, convert_to_paths, convert_to_polylines, set_primitive_value, Converted,
    NotConverted,
};
pub use nodes::{
    break_at_node, delete_nodes, delete_segment, join_nodes, set_node_types, TypesSet,
};

/// Why a curve command did nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum CurveCommandError {
    /// The shape cannot be edited: locked, linked, generated, placed by a Part instance, or not there.
    NotEditable(&'static str),
    /// The shape is not there.
    NotCurved,
    /// The shape is a polyline that cannot be lifted to a curve.
    Lift(LiftError),
    /// The contour is not valid, or its points cannot be derived.
    Geometry(NativeError),
    /// The node or segment edit is refused (too few nodes, no area, a radius too small...): `why::curve_edit` says why.
    Curve(CurveError),
    /// The document refused the batch.
    Edit(EditError),
}

impl std::fmt::Display for CurveCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotEditable(why) => f.write_str(i18n::tr(why)),
            Self::Curve(e) => f.write_str(i18n::tr(why::curve_edit(e))),
            Self::NotCurved => f.write_str(i18n::tr("This shape is a polyline, not a curve")),
            Self::Lift(e) => e.fmt(f),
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

impl From<LiftError> for CurveCommandError {
    fn from(e: LiftError) -> Self {
        Self::Lift(e)
    }
}

impl From<CurveError> for CurveCommandError {
    fn from(e: CurveError) -> Self {
        Self::Geometry(NativeError::Geometry(e.to_string()))
    }
}

fn editable(doc: &Document, sel: &Selection) -> Result<(), CurveCommandError> {
    let d = doc.data();
    match why::editable(d, sel).or_else(|| why::in_part(d, sel)) {
        Some(why) => Err(CurveCommandError::NotEditable(why)),
        None => Ok(()),
    }
}

/// Why the nodes and segments of the loose shape `id` cannot be edited, if so ([`why::edit_points`]).
fn nodes_editable(doc: &Document, id: ObjectId) -> Result<(), CurveCommandError> {
    editable(doc, &Selection::from([id]))?;
    let d = doc.data();
    let l = d.loops.iter().find(|l| l.id == id);
    match l.and_then(|l| why::edit_points(d, l)) {
        Some(why) => Err(CurveCommandError::NotEditable(why)),
        None => Ok(()),
    }
}

/// Gives each shape of `sel`, those of groups included, the outline `f` makes for it, as one step called `label` or, with
/// `began`, a frame of the open gesture that is worked out from there ([`Document::frame`]); the value is how many it made one for.
/// `f` gets the project it looks at, where the shapes of groups are loose, and an error of it changes nothing. Manual tabs and
/// chosen starts go along as `how` says.
fn each(
    doc: &mut Document,
    sel: &Selection,
    label: &str,
    how: Kept,
    began: Option<&ProjectData>,
    mut f: impl FnMut(&ProjectData, &LoopData) -> Result<Option<LoopData>, CurveCommandError>,
) -> Result<Outcome<usize>, CurveCommandError> {
    if !lift::needs(doc.data(), sel) {
        editable(doc, sel)?;
        let d = began.unwrap_or(doc.data());
        let mut done = vec![];
        for l in d.loops.iter().filter(|l| sel.contains(&l.id)) {
            done.extend(f(d, l)?);
        }
        let n = done.len();
        let o = reshape(doc, Some(label), done, how, began)?;
        return Ok(super::outcome(doc, n, o.changed));
    }
    let from = began.unwrap_or(doc.data());
    let lifted = lift::lift(from, sel).map_err(CurveCommandError::NotEditable)?;
    if let Some(why) = why::editable(&lifted.data, &lifted.selection) {
        return Err(CurveCommandError::NotEditable(why));
    }
    let mut done = std::collections::HashMap::new();
    for l in (lifted.data.loops.iter()).filter(|l| lifted.selection.contains(&l.id)) {
        if let Some(new) = f(&lifted.data, l)? {
            done.insert(l.id, new);
        }
    }
    let n = done.len();
    let mut working = from.clone();
    let tool = |d: &mut ProjectData, _: &Selection| {
        let mut became = Succession::default();
        for l in &mut d.loops {
            if let Some(new) = done.remove(&l.id) {
                became.replace_as(l, new, how);
            }
        }
        became.carry(d);
        Ok((Selection::new(), lift::Made::new()))
    };
    lift::through(&mut working, sel, tool, sel).map_err(CurveCommandError::NotEditable)?;
    let o = if began.is_some() {
        super::run_continuous(doc, Some(label), |d| *d = working)?
    } else {
        super::run(doc, Some(label), |d| *d = working)?
    };
    Ok(super::outcome(doc, n, o.changed))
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

/// Adds what a drawing tool drew, the very shape its preview is ([`Drawing::shape`]), as [`add_contour`] adds a drawn contour. One undo
/// step; the new shape becomes the selection.
pub fn add_drawn(
    doc: &mut Document,
    drawing: &Drawing,
) -> Result<Outcome<ObjectId>, CurveCommandError> {
    let mut l = drawing.shape().ok_or(NativeError::BadRecord)?;
    l.lay = crate::document::new_shape_layer_in(doc.data());
    Ok(super::modify::add_shape(doc, l)?)
}

/// The shape `id` as the curve commands edit it: a polyline is lifted ([`LoopData::lift_native`], decision AD2), and the edit that
/// follows puts both changes in one undo step. Its contour is what an edit starts from.
pub fn shape_to_edit(doc: &Document, id: ObjectId) -> Result<LoopData, CurveCommandError> {
    let l = doc.data().loops.iter().find(|l| l.id == id);
    Ok(l.ok_or(CurveCommandError::NotCurved)?.lifted()?)
}

/// The contour of [`shape_to_edit`].
fn contour_to_edit(doc: &Document, id: ObjectId) -> Result<Contour, CurveCommandError> {
    let l = shape_to_edit(doc, id)?;
    let n = l.native().ok_or(CurveCommandError::NotCurved)?;
    Ok(n.contour().clone())
}

/// Sets the shape `id`'s contour to `c`, keeping its bound already spent: the commit of a node, handle or segment edit
/// (`Contour::with_node`, `with_handle`, `with_kind`, `with_closed`, `split`). Its manual tabs and chosen start keep their
/// place on the outline (`shapes::keep`): on a segment that is as it was they do not move, on one that changed they stay at
/// the same parameter, and where the segments are others they go to the nearest place. An opened curve has no chosen start.
/// A polyline becomes a curve in the same step. A primitive becomes a plain path. A shape whose contour is as it was, or in a gesture is
/// again as it was before, stays what it was: a primitive keeps its record and a polyline is no curve. With `continuous`, a frame of the open gesture (a drag), which `Document::end_continuous` records as one step.
pub fn set_contour(
    doc: &mut Document,
    id: ObjectId,
    c: Contour,
    continuous: bool,
) -> Result<Outcome<()>, CurveCommandError> {
    nodes_editable(doc, id)?;
    let label = i18n::tr("Edit curve");
    if continuous {
        return doc.frame(FrameOf::Outline(id), |doc, began| {
            put_contour(doc, id, c, label, Some(began))
        });
    }
    put_contour(doc, id, c, label, None)
}

/// [`set_contour`] of a curve that may be edited, as the step called `label` or a frame of the edit that `began` there.
fn put_contour(
    doc: &mut Document,
    id: ObjectId,
    c: Contour,
    label: &str,
    began: Option<&ProjectData>,
) -> Result<Outcome<()>, CurveCommandError> {
    let old = doc.data().loops.iter().find(|l| l.id == id);
    let old = old.ok_or(CurveCommandError::NotCurved)?;
    let before = began.and_then(|b| b.loops.iter().find(|l| l.id == id));
    let same = |l: &&LoopData| match l.native() {
        Some(n) => *n.contour() == c,
        // a look at the box first: lifting is work, and this is asked for every frame of a drag
        None => {
            in_box_of(l, &c)
                && (l.lifted().ok()).is_some_and(|l| l.native().is_some_and(|n| *n.contour() == c))
        }
    };
    let new = match before.into_iter().chain([old]).find(same) {
        Some(was) => LoopData {
            c: was.c,
            pts: was.pts.clone(),
            cv: was.cv.clone(),
            rc: was.rc,
            cr: was.cr,
            el: was.el,
            fillet: was.fillet.clone(),
            ..old.clone()
        },
        None => {
            let mut new = old.lifted()?;
            let ce = new.native().and_then(|n| n.error_bound());
            new.set_native(c, ce)?;
            new
        }
    };
    let put = |doc: &mut Document| reshape(doc, Some(label), vec![new], Kept::Along, began);
    Ok(doc.on_purpose(put)?)
}

/// Whether every node of `c` is in the box of the polyline `l`, a rounding of the points apart.
fn in_box_of(l: &LoopData, c: &Contour) -> bool {
    let near = |p: crate::curve::Pt, b: [f64; 4]| {
        let e = 0.01;
        p[0] >= b[0] - e && p[1] >= b[1] - e && p[0] <= b[2] + e && p[1] <= b[3] + e
    };
    crate::shapes::bbox(l).is_some_and(|b| {
        (0..c.node_count())
            .filter_map(|k| c.node(k))
            .all(|p| near(p, b))
    })
}

/// Makes the nodes `nodes` of the curve `id` smooth, as one step: each that can be gets its handles aligned
/// ([`Contour::with_node_smooth`]), in order; one it is not defined for (an end, a node without a curve at it) is left as it
/// is. The value is how many of them are smooth now. A curve they leave as it was is no edit and no step.
pub fn make_smooth(
    doc: &mut Document,
    id: ObjectId,
    nodes: &BTreeSet<usize>,
) -> Result<Outcome<usize>, CurveCommandError> {
    nodes_editable(doc, id)?;
    let c = contour_to_edit(doc, id)?;
    let (mut m, mut done) = (c.clone(), 0);
    for &n in nodes {
        if m.is_tangent_smooth(n) {
            done += 1; // left as it is: aligning it again would only move its handles by a rounding
        } else if let Ok(next) = m.with_node_smooth(n) {
            m = next;
            done += 1;
        }
    }
    if m == c {
        return Ok(super::outcome(
            doc,
            done,
            crate::document::Changed::default(),
        ));
    }
    let o = set_contour(doc, id, m, false)?;
    Ok(super::outcome(doc, done, o.changed))
}

/// How far (mm) the cubics an arc becomes on purpose ([`set_seg_kinds`] to [`SegType::Cubic`]) may lie from it: the source
/// share of the project's job accuracy ([`Budget::source`], 0.005 mm at the default 0.02 mm; the default's share when the
/// project's value is out of range). The conversion is the person's choice, so the shape's bound `ce` does not grow: the
/// cubics are the design from then on. Keeping them within the source share means the design moves by no more than CAM
/// would allow an import to be off by.
pub fn arc_to_cubic_tolerance(data: &ProjectData) -> f64 {
    Budget::of(data).unwrap_or_default().source()
}

/// What [`set_seg_kinds`] did.
#[derive(Clone, Debug, PartialEq)]
pub struct KindsSet {
    /// Where each old node of the curve went (an arc that became several cubics adds nodes).
    pub remap: Remap,
    /// When an arc became cubics, the farthest (mm) they lie from it (within [`arc_to_cubic_tolerance`]); to be said.
    pub arc_err: Option<f64>,
    /// How many arcs became cubics (0 when none did), for a message that counts them.
    pub arcs: usize,
}

/// The segments of the curve `id` that touch a node of `nodes` become `kind` (`Contour::with_seg_kinds`), an arc becoming
/// cubics within [`arc_to_cubic_tolerance`]: one undo step, the bound `ce` kept as it was. A refused edit is
/// [`CurveCommandError::Curve`].
pub fn set_seg_kinds(
    doc: &mut Document,
    id: ObjectId,
    nodes: &BTreeSet<usize>,
    kind: SegType,
) -> Result<Outcome<KindsSet>, CurveCommandError> {
    nodes_editable(doc, id)?;
    let tol = arc_to_cubic_tolerance(doc.data());
    let c = contour_to_edit(doc, id)?;
    let (n, remap, arc_err) = c
        .with_seg_kinds(nodes, kind, tol)
        .map_err(CurveCommandError::Curve)?;
    let count = |c: &Contour| {
        c.segs
            .iter()
            .filter(|s| matches!(s, Seg::Arc { .. }))
            .count()
    };
    // only arcs that became cubics: a kind change to lines or arcs counts none
    let arcs = if arc_err.is_some() {
        count(&c).saturating_sub(count(&n))
    } else {
        0
    };
    let o = set_contour(doc, id, n, false)?;
    Ok(Outcome {
        value: KindsSet {
            remap,
            arc_err,
            arcs,
        },
        changed: o.changed,
        revision: o.revision,
    })
}

/// Reverses the direction of the curved shapes in `sel` (polylines in it are left as they are). A primitive stays one. A chosen start
/// stays at the same place. Returns how many shapes were reversed.
pub fn reverse_curves(
    doc: &mut Document,
    sel: &Selection,
) -> Result<Outcome<usize>, CurveCommandError> {
    let label = i18n::tr("Reverse curve");
    each(doc, sel, label, Kept::Nearest, None, |_, l| {
        if !l.is_native() {
            return Ok(None);
        }
        let mut r = l.clone();
        r.reverse_native()?;
        Ok(Some(r))
    })
}
