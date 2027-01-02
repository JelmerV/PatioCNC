//! Convert to curve: polylines become curve shapes, exactly, or with the arcs and curves recognised that they were flattened from
//! (curves everywhere AC2a, decision AD2). The work is `commands::curves::Converted`'s, shared with `convert_to_curves`.
use super::{
    reshape_refusal, Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId,
    ToolNote, Typed, TypedTool, Unavailable,
};
use crate::commands::curves::Converted;
use crate::curve::fit;
use crate::i18n::{n_, tr, tr_f, tr_n};
use crate::settings::{DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("to_curve");

/// Note ids: what became a curve, what was recognised in it, and the shapes that stay as they are.
pub const CONVERTED: &str = "to_curve.converted";
pub const RECOGNISED: &str = "to_curve.recognised";
pub const NOTHING_RECOGNISED: &str = "to_curve.nothing_recognised";
pub const REFUSED: &str = "to_curve.refused";

/// Field keys of the form.
pub const RECOGNISE: &str = "recognise";
pub const TOLERANCE: &str = "tolerance";

/// How many refused shapes the note names; the rest are counted.
const NAMED: usize = 3;

const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: RECOGNISE,
        label: n_("Recognise arcs and curves"),
        tip: Some(n_(
            "Find the arcs and curves that the short straight lines of an imported or traced outline stand for. Off: every point and line stays where it is",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(false),
        when: When::Always,
    },
    FieldSpec {
        key: TOLERANCE,
        label: n_("Curves within"),
        tip: Some(n_(
            "The most a recognised arc or curve may lie from the lines it replaces",
        )),
        kind: FieldKind::Length {
            min: *fit::TOLERANCE_MM.start(),
            max: *fit::TOLERANCE_MM.end(),
            speed: 0.002,
            decimals: 3,
        },
        default: DefaultValue::Length(0.02),
        when: When::Flag {
            key: RECOGNISE,
            is: true,
        },
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Convert to curve…"),
    title: n_("Convert to curve"),
    help: n_("Makes curve shapes of polylines, so that Edit points can bend their lines and the tools that keep curves work on them. A drawn rectangle, ellipse or circle from an older project gets its width, height and corner radius back in the inspector. Operations, tabs and the layer stay."),
    needs: n_("Select a polyline: the selected shapes are curves already, or cannot become one"),
    palette: "polyline arcs recognise smooth bezier",
    order: 55,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Once,
    scope: Scope::Selection,
    points: false,
    button: None,
};

/// Typed parameters: the tolerance (mm) to recognise arcs and curves within, when asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub recognise: Option<f64>,
}

pub struct ToCurve;

pub static TO_CURVE: Typed<ToCurve> = Typed::new();

impl TypedTool for ToCurve {
    type Params = Params;
    const THROUGH_GROUPS: bool = true;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        let on = v.flag(RECOGNISE).ok_or_else(|| missing(RECOGNISE))?;
        let tol = v.length(TOLERANCE).ok_or_else(|| missing(TOLERANCE))?;
        Ok(Params {
            recognise: on.then_some(tol),
        })
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if ctx.selection.is_empty() {
            return Err(Unavailable::NoSelection);
        }
        if let Some(why) = reshape_refusal(ctx.data, ctx.selection) {
            return Err(Unavailable::Refused(why));
        }
        match crate::why::to_curve(ctx) {
            Some(why) => Err(Unavailable::Needs(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        let mut done = Converted::default();
        let d = ctx.data;
        let chosen = (d.loops.iter()).filter(|l| ctx.selection.contains(&l.id));
        let edits: Vec<PlanEdit> = chosen
            .filter_map(|l| {
                let shape = done.convert(d, l, p.recognise)?;
                Some(PlanEdit::Replace { id: l.id, shape })
            })
            .collect();
        Planned::keep(edits, notes(&done, p.recognise.is_some()))
    }
}

/// What was done: how many shapes, what was recognised and how far it lies from the lines, and which shapes were refused and why.
fn notes(done: &Converted, recognise: bool) -> Vec<ToolNote> {
    let mut out = vec![];
    if done.shapes > 0 {
        let n = done.shapes as u64;
        let m = tr_n(n, "{n} shape is a curve now.", "{n} shapes are curves now.");
        out.push(ToolNote::info(CONVERTED, m));
    }
    if done.recognised > 0 {
        // rounded up, so that it is a bound still
        let off = (done.deviation * 1e4).ceil() / 1e4;
        let n = done.recognised as u64;
        let m = crate::i18n::tr_nf(
            n,
            "Arcs or curves were recognised in {n} shape, at most {d} mm from its lines.",
            "Arcs or curves were recognised in {n} shapes, at most {d} mm from their lines.",
            &[("d", &off)],
        );
        out.push(ToolNote::info(RECOGNISED, m));
    } else if recognise {
        let m = tr("No arcs or curves were recognised within this tolerance.");
        out.push(ToolNote::info(NOTHING_RECOGNISED, m));
    }
    for r in done.refused.iter().take(NAMED) {
        let m = tr_f(
            "{shape} stays as it is. {why}.",
            &[("shape", &r.name), ("why", &tr(r.why))],
        );
        out.push(ToolNote::warning(REFUSED, m));
    }
    if let more @ 1.. = done.refused.len().saturating_sub(NAMED) {
        let m = tr_n(
            more as u64,
            "{n} more shape stays as it is.",
            "{n} more shapes stay as they are.",
        );
        out.push(ToolNote::warning(REFUSED, m));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use crate::model::LoopData;
    use crate::selection::Selection;
    use crate::settings::{FieldContext, FieldValue};
    use crate::shapes;
    use crate::tools::{NoteLevel, ShapeTool, ToolPlan};

    fn doc(shapes: Vec<LoopData>) -> Document {
        let mut p = shapes::blank_project();
        p.data.loops = shapes;
        crate::ids::normalize(&mut p.data);
        let all: Selection = p.data.loops.iter().map(|l| l.id).collect();
        let mut d = Document::new(p, String::new());
        d.set_selection(all);
        d
    }

    fn plan(d: &Document, within: Option<f64>) -> ToolPlan {
        let mut v = Values::defaults(FIELDS);
        let fc = FieldContext::default();
        if let Some(t) = within {
            v.set(RECOGNISE, FieldValue::Bool(true), &fc).unwrap();
            v.set(TOLERANCE, FieldValue::Length(t), &fc).unwrap();
        }
        TO_CURVE.plan(&ToolContext::of(d), &v).unwrap()
    }

    /// A slot flattened to short lines, as a file without arcs brings it.
    fn slot() -> LoopData {
        let mut l = shapes::new_rect([0.0, 0.0], [60.0, 20.0], 10.0, None);
        shapes::make_polygon(&mut l);
        l
    }

    #[test]
    fn it_says_what_was_recognised_and_how_far_it_is() {
        let d = doc(vec![slot()]);
        let exact = plan(&d, None);
        assert_eq!(exact.note_ids(), [CONVERTED]);
        let found = plan(&d, Some(0.02));
        assert_eq!(found.note_ids(), [CONVERTED, RECOGNISED]);
        let m = &found.notes[1].text;
        assert!(
            m.starts_with("Arcs or curves were recognised in 1 shape, at most 0.0"),
            "{m}"
        );
        let square = shapes::new_poly(&[[0.0, 0.0], [9.0, 0.0], [9.0, 9.0]], true, None).unwrap();
        let none = plan(&doc(vec![square]), Some(0.02));
        assert_eq!(none.note_ids(), [CONVERTED, NOTHING_RECOGNISED]);
    }

    #[test]
    fn the_plan_makes_what_the_command_makes() {
        let mut a = doc(vec![slot()]);
        let mut b = doc(vec![slot()]);
        let p = plan(&a, Some(0.02));
        crate::commands::tools::commit(&mut a, &p).unwrap();
        let sel = b.selection().clone();
        crate::commands::curves::convert_to_curves(&mut b, &sel, Some(0.02)).unwrap();
        assert!(a.data().loops[0].is_native());
        assert_eq!(a.data().loops, b.data().loops);
    }

    #[test]
    fn a_refused_shape_is_named_with_its_reason_and_the_others_go_on() {
        let mut round = shapes::new_rect([80.0, 0.0], [120.0, 20.0], 0.0, None);
        round.fj = Some(crate::model::FingerSpec {
            id: 1,
            edges: [1; 4],
            width: 9.0,
            clearance: 0.1,
            depth: 6.0,
            dog: None,
            undercut: None,
        });
        round.name = "Lid".into();
        let mut d = doc(vec![slot(), round.clone()]);
        let p = plan(&d, None);
        assert_eq!(p.note_ids(), [CONVERTED, REFUSED]);
        assert_eq!(p.notes[1].level, NoteLevel::Warning);
        let m = &p.notes[1].text;
        assert!(
            m.starts_with("Lid stays as it is. Its finger joint can still"),
            "{m}"
        );
        crate::commands::tools::commit(&mut d, &p).unwrap();
        assert!(d.data().loops[0].is_native() && !d.data().loops[1].is_native());
        // more than a few are counted
        let many = doc((0..6).map(|_| round.clone()).chain([slot()]).collect());
        let p = plan(&many, None);
        assert_eq!(p.notes.len(), 1 + NAMED + 1);
        assert_eq!(p.notes[4].text, "3 more shapes stay as they are.");
    }

    #[test]
    fn a_selection_without_a_polyline_says_what_to_select() {
        let c = shapes::circle_shape([0.0, 0.0], 5.0).unwrap();
        let d = doc(vec![c]);
        let why = TO_CURVE.available(&ToolContext::of(&d)).unwrap_err();
        assert_eq!(why, Unavailable::Needs(DESCRIPTOR.needs));
        let none = doc(vec![]);
        let why = TO_CURVE.available(&ToolContext::of(&none)).unwrap_err();
        assert_eq!(why, Unavailable::NoSelection);
    }
}
