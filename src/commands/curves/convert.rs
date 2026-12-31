//! Conversions of whole shapes (curves everywhere AC2a): to a curve, to a plain path, to a polyline, and the typed values of a
//! primitive. Each works on several shapes at once, those of groups included, as one undo step; a shape that cannot be converted
//! stays as it is and is named with its reason. Operations, layer, name, manual tabs and the chosen start stay.
use super::{each, CurveCommandError};
use crate::commands::{outcome, Outcome};
use crate::curve::primitive::PrimitiveValue;
use crate::document::{Document, FrameOf};
use crate::i18n;
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::selection::Selection;
use crate::shapes::keep::Kept;
use crate::shapes::{drawn_as, LiftError};
use crate::{objects, why};

/// A shape [`convert_to_curves`] left as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct NotConverted {
    pub id: ObjectId,
    /// What the object list calls it.
    pub name: String,
    /// Why, untranslated.
    pub why: &'static str,
}

/// What [`convert_to_curves`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Converted {
    /// How many shapes changed.
    pub shapes: usize,
    /// In how many of them arcs or curves were recognised.
    pub recognised: usize,
    /// How far (mm) a recognised outline lies from the lines it was made from at most; 0 when nothing was recognised.
    pub deviation: f64,
    pub refused: Vec<NotConverted>,
}

/// Makes curves of the polylines in `sel` ([`LoopData::lift_native`]). With a tolerance `recognise` (mm, held to
/// `curve::fit::TOLERANCE_MM`) the arcs and curves they were flattened from are recognised as well (`Contour::recognised`), also in a
/// curve of straight lines alone. How far they lie from the lines is added to the shape's bound `ce`. A curve that stays as it is is no
/// refusal.
pub fn convert_to_curves(
    doc: &mut Document,
    sel: &Selection,
    recognise: Option<f64>,
) -> Result<Outcome<Converted>, CurveCommandError> {
    let mut done = Converted::default();
    let label = i18n::tr("Convert to curve");
    let o = each(doc, sel, label, Kept::Nearest, None, |d, l| {
        Ok(done.convert(d, l, recognise))
    })?;
    Ok(outcome(doc, done, o.changed))
}

impl Converted {
    /// The curve that `l` in `d` becomes, counted here; `None` when it stays as it is, named here with its reason when it was refused.
    pub(crate) fn convert(
        &mut self,
        d: &ProjectData,
        l: &LoopData,
        recognise: Option<f64>,
    ) -> Option<LoopData> {
        let made = match why::made_from_settings(d, l) {
            Some(why) => Err(why),
            None => to_curve(l, recognise).map_err(|e| e.why()),
        };
        match made {
            Ok(Some((new, off))) => {
                self.shapes += 1;
                self.recognised += usize::from(off.is_some());
                self.deviation = self.deviation.max(off.unwrap_or(0.0));
                return Some(new);
            }
            Err(why) if !l.is_native() => {
                let name = objects::shape_label(d, l.id);
                let id = l.id;
                self.refused.push(NotConverted { id, name, why });
            }
            _ => {}
        }
        None
    }
}

/// `l` as a curve, with how far what was recognised lies from it; `None` when it stays as it is.
fn to_curve(
    l: &LoopData,
    recognise: Option<f64>,
) -> Result<Option<(LoopData, Option<f64>)>, LiftError> {
    let new = l.lifted()?;
    // a primitive is what it was drawn as: nothing is left to be recognised
    let plain = new.native().filter(|n| n.primitive().is_none());
    let found = plain.and_then(|n| Some((n.contour().recognised(recognise?)?, n.error_bound())));
    if let Some((r, ce)) = found {
        let mut curve = new.clone();
        let start = l.start.and_then(|f| crate::shapes::point_at_fraction(l, f));
        if (curve.set_native(r.contour, Some(ce.unwrap_or(0.0) + r.deviation))).is_ok() {
            curve.number_as(&new);
            if let Some(at) = start {
                curve.start = crate::shapes::fraction_at(&curve, at).map(|(f, _)| f);
            }
            return Ok(Some((curve, Some(r.deviation))));
        }
    }
    if l.is_native() {
        return Ok(None);
    }
    Ok(Some((new, None)))
}

/// Makes plain paths of the primitives in `sel`: the outline stays, the values it was drawn with go. A drawn legacy rectangle, ellipse
/// or circle becomes the curve it stands for, and a legacy fillet or finger joint that could still be changed becomes part of the
/// outline. A shape made from settings (`why::made_from_settings`) stays as it is. Returns how many shapes were changed.
pub fn convert_to_paths(
    doc: &mut Document,
    sel: &Selection,
) -> Result<Outcome<usize>, CurveCommandError> {
    let label = i18n::tr("Convert to path");
    let to_path = |d: &ProjectData, l: &LoopData| {
        let mut new = l.clone();
        if why::made_from_settings(d, l).is_some() {
            return Ok(None);
        }
        if new.drop_primitive() {
            return Ok(Some(new));
        }
        if new.is_native() || new.pt.is_some() {
            return Ok(None);
        }
        if drawn_as(l).is_some() {
            if new.lift_native().is_err() {
                return Ok(None);
            }
            new.drop_primitive();
            return Ok(Some(new));
        }
        let (fillet, fingers) = (new.fillet.take(), new.fj.take());
        Ok((fillet.is_some() || fingers.is_some()).then_some(new))
    };
    doc.on_purpose(|doc| each(doc, sel, label, Kept::Nearest, None, to_path))
}

/// Turns the curved shapes in `sel` into polylines of their current points: the deliberate conversion (within 0.005 mm of
/// the curve). Undo brings the curves back. Returns how many shapes were converted.
pub fn convert_to_polylines(
    doc: &mut Document,
    sel: &Selection,
) -> Result<Outcome<usize>, CurveCommandError> {
    let label = i18n::tr("Convert to polyline");
    let to_polyline = |_: &ProjectData, l: &LoopData| {
        let mut new = l.clone();
        new.drop_native();
        Ok(l.is_native().then_some(new))
    };
    doc.on_purpose(|doc| each(doc, sel, label, Kept::Nearest, None, to_polyline))
}

/// Sets one value of the primitives in `sel` ([`crate::curve::primitive::Primitive::with`]) and builds them again; a drawn legacy
/// rectangle, ellipse or circle becomes its primitive in the same step. A shape without such a value, or that cannot have this one,
/// stays as it is; when that is because all are made from settings, it is said. With `continuous`, a frame of the open gesture: while only
/// this value of these shapes changes, each frame counts from the shapes as they were before the first, so that a width dragged down and
/// up again gives the corner radius back; what another field changed in between stays. Returns how many shapes have the value now.
pub fn set_primitive_value(
    doc: &mut Document,
    sel: &Selection,
    value: PrimitiveValue,
    continuous: bool,
) -> Result<Outcome<usize>, CurveCommandError> {
    let label = match value {
        PrimitiveValue::Width(_) | PrimitiveValue::Height(_) => i18n::tr("Resize"),
        PrimitiveValue::Radius(_) => i18n::tr("Corner radius"),
        PrimitiveValue::Corners(_) => i18n::tr("Corners"),
        PrimitiveValue::Ratio(_) => i18n::tr("Star ratio"),
    };
    let mut settings = None;
    let with_value = |d: &ProjectData, l: &LoopData| {
        if let Some(why) = why::made_from_settings(d, l) {
            settings = Some(why);
            return Ok(None);
        }
        if drawn_as(l).is_none() {
            return Ok(None);
        }
        let Ok(mut new) = l.lifted() else {
            return Ok(None);
        };
        let Some(p) = l.drawn_primitive().and_then(|p| p.with(value)) else {
            return Ok(None);
        };
        new.set_primitive(p)?;
        Ok(Some(new))
    };
    let o = if continuous {
        let edit = FrameOf::Value(std::mem::discriminant(&value), sel.clone());
        doc.frame(edit, |doc, began| {
            each(doc, sel, label, Kept::Along, Some(began), with_value)
        })?
    } else {
        each(doc, sel, label, Kept::Along, None, with_value)?
    };
    match settings.filter(|_| o.value == 0) {
        Some(why) => Err(CurveCommandError::NotEditable(why)),
        None => Ok(o),
    }
}

/// Whether [`convert_to_curves`] has something to do in `d` for `l`: for the state of its button.
pub(crate) fn can_become_curve(d: &ProjectData, l: &LoopData) -> bool {
    let lines =
        |n: &crate::model::native::Native| n.primitive().is_none() && n.contour().only_lines();
    why::made_from_settings(d, l).is_none() && l.pt.is_none() && l.native().is_none_or(lines)
}
