//! Combine: the union, difference, intersection or exclusion of the selected closed shapes (`shapes::combine`). The result is
//! added and selected; without *Keep the original shapes* the shapes it was made from go. Open shapes are left out and said so.
//! OK closes the window once it combined something.
use super::{
    reshape_refusal, Finish, PlanEdit, Planned, Removed, Scope, ToolContext, ToolDescriptor,
    ToolId, ToolNote, Typed, TypedTool, Unavailable,
};
use crate::i18n::{n_, tr, tr_n};
use crate::ids::{self, ObjectId};
use crate::model::LoopData;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::shapes::{self, BoolOp};
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("combine");

/// Note ids: fewer than two closed shapes, an empty result, open shapes left out.
pub const NEED_TWO: &str = "combine.need_two";
pub const NOTHING_LEFT: &str = "combine.nothing_left";
pub const OPEN_LEFT_OUT: &str = "combine.open_left_out";

/// Field keys of the form.
pub const OP: &str = "op";
pub const SWAP: &str = "swap";
pub const KEEP: &str = "keep";
/// [`OP`] choices.
pub const UNION: &str = "union";
pub const SUBTRACT: &str = "subtract";
pub const INTERSECT: &str = "intersect";
pub const EXCLUDE: &str = "exclude";

const OPS: &[Choice] = &[
    Choice {
        key: UNION,
        label: n_("Union"),
        tip: Some(n_("Merge the shapes into one outline")),
    },
    Choice {
        key: SUBTRACT,
        label: n_("Subtract"),
        tip: Some(n_("Cut the other shapes out of the base shape")),
    },
    Choice {
        key: INTERSECT,
        label: n_("Intersect"),
        tip: Some(n_("Keep only the part all the shapes share")),
    },
    Choice {
        key: EXCLUDE,
        label: n_("Exclude"),
        tip: Some(n_(
            "Keep the parts that belong to only one shape (overlaps are removed)",
        )),
    },
];

const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: OP,
        label: n_("Operation"),
        tip: None,
        kind: FieldKind::Choice(OPS),
        default: DefaultValue::Choice(UNION),
        when: When::Always,
    },
    FieldSpec {
        key: SWAP,
        label: n_("Use the shape drawn last as the base"),
        tip: Some(n_(
            "By default the shape drawn first is the one that gets cut by the others",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(false),
        when: When::Choice {
            key: OP,
            any: &[SUBTRACT],
        },
    },
    FieldSpec {
        key: KEEP,
        label: n_("Keep the original shapes"),
        tip: None,
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(false),
        when: When::Always,
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Combine shapes…"),
    title: n_("Combine shapes"),
    help: n_("The result takes the operation of the base shape. Open shapes are skipped. The result is a polyline, also where curved shapes go in."),
    needs: n_("Select two or more closed outlines"),
    palette: "boolean union subtract intersect",
    order: 10,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Once,
    apply: n_("OK"),
    scope: Scope::Selection,
    points: false,
    button: Some(n_(
        "Combine the selected shapes: union, subtract, intersect, exclude",
    )),
};

/// Typed parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub op: BoolOp,
    /// Subtract only: the shape drawn last is the base.
    pub swap: bool,
    pub keep: bool,
}

pub struct Combine;

pub static COMBINE: Typed<Combine> = Typed::new();

impl TypedTool for Combine {
    type Params = Params;
    const THROUGH_GROUPS: bool = true;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        let op = match v.choice(OP).ok_or_else(|| missing(OP))? {
            SUBTRACT => BoolOp::Subtract,
            INTERSECT => BoolOp::Intersect,
            EXCLUDE => BoolOp::Exclude,
            _ => BoolOp::Union,
        };
        Ok(Params {
            op,
            swap: v.shown(SWAP) && v.flag(SWAP).ok_or_else(|| missing(SWAP))?,
            keep: v.flag(KEEP).ok_or_else(|| missing(KEEP))?,
        })
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if ctx.selection.is_empty() {
            return Err(Unavailable::NoSelection);
        }
        if let Some(why) = crate::why::combine(ctx.data, ctx.selection) {
            return Err(Unavailable::Needs(why));
        }
        match reshape_refusal(ctx.data, ctx.selection) {
            Some(why) => Err(Unavailable::Refused(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        let (edits, notes) = edits(ctx, p.op, p.swap, p.keep);
        Planned::results(edits, notes)
    }
}

/// The edits for combining the selected closed shapes with `op`.
pub fn edits(
    ctx: &ToolContext,
    op: BoolOp,
    swap: bool,
    keep: bool,
) -> (Vec<PlanEdit>, Vec<ToolNote>) {
    let closed: Vec<&LoopData> = ids::positions(ctx.data, ctx.selection)
        .into_iter()
        .map(|i| &ctx.data.loops[i])
        .filter(|l| l.closed())
        .collect();
    let open = ctx.selection.len().saturating_sub(closed.len());
    if closed.len() < 2 {
        return (
            vec![],
            vec![ToolNote::warning(
                NEED_TWO,
                tr("Select at least two closed shapes."),
            )],
        );
    }
    let result = shapes::combine(&closed, op, swap);
    if result.is_empty() {
        return (
            vec![],
            vec![ToolNote::warning(
                NOTHING_LEFT,
                tr("Nothing is left: the shapes do not overlap that way."),
            )],
        );
    }
    let gone: Vec<ObjectId> = if keep {
        vec![]
    } else {
        closed.iter().map(|l| l.id).collect()
    };
    let edits = gone
        .into_iter()
        .map(|id| PlanEdit::Remove {
            id,
            to: Removed::Remade,
        })
        .chain(result.into_iter().map(|shape| PlanEdit::Add {
            shape,
            from: vec![],
        }))
        .collect();
    let notes = if open > 0 {
        vec![ToolNote::warning(
            OPEN_LEFT_OUT,
            tr_n(
                open as u64,
                "{n} open shape was left out.",
                "{n} open shapes were left out.",
            ),
        )]
    } else {
        vec![]
    };
    (edits, notes)
}
