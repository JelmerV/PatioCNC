//! Offset, the registry's pilot tool: grows or shrinks the selected closed shapes by a distance (inlays, clearances). With
//! *Keep the original shapes* the results are added; otherwise a result replaces its original. Open shapes are skipped, and a
//! shape that vanishes when shrunk is left alone; both are reported as [`ToolNote`]s. The geometry is `shapes::offset_loop`.
use super::{
    reshape_refusal, Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId,
    ToolNote, Typed, TypedTool, Unavailable,
};
use crate::i18n::n_;
use crate::ids;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::shapes;
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("offset");

/// Field keys of the form.
pub const DIRECTION: &str = "direction";
pub const DISTANCE: &str = "distance";
pub const KEEP: &str = "keep";
/// [`DIRECTION`] choices.
pub const OUTWARD: &str = "outward";
pub const INWARD: &str = "inward";

const DIRECTIONS: &[Choice] = &[
    Choice {
        key: OUTWARD,
        label: n_("Outward"),
        tip: Some(n_("Grow the shapes")),
    },
    Choice {
        key: INWARD,
        label: n_("Inward"),
        tip: Some(n_("Shrink the shapes")),
    },
];

const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: DIRECTION,
        label: n_("Direction"),
        tip: None,
        kind: FieldKind::Choice(DIRECTIONS),
        default: DefaultValue::Choice(OUTWARD),
        when: When::Always,
    },
    FieldSpec {
        key: DISTANCE,
        label: n_("Distance"),
        tip: None,
        kind: FieldKind::Length {
            min: 0.01,
            max: 500.0,
            speed: 0.05,
            decimals: 2,
        },
        default: DefaultValue::Length(1.0),
        when: When::Always,
    },
    FieldSpec {
        key: KEEP,
        label: n_("Keep the original shapes"),
        tip: None,
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Offset…"),
    title: n_("Offset"),
    help: n_("Open shapes are skipped. Outer corners come out rounded."),
    needs: n_("Select the shapes to offset first"),
    palette: "grow shrink outline",
    order: 40,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Repeat,
    apply: n_("Apply"),
    scope: Scope::Selection,
    points: false,
    button: Some(n_(
        "Offset: a copy of the selection grown or shrunk by a distance",
    )),
};

/// Typed parameters: the signed distance (negative shrinks) and whether the originals stay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub distance_mm: f64,
    pub keep: bool,
}

/// The tool, for the registry.
pub struct Offset;

pub static OFFSET: Typed<Offset> = Typed::new();

impl TypedTool for Offset {
    type Params = Params;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        let mm = v.length(DISTANCE).ok_or_else(|| missing(DISTANCE))?;
        let inward = v.choice(DIRECTION).ok_or_else(|| missing(DIRECTION))? == INWARD;
        let keep = v.flag(KEEP).ok_or_else(|| missing(KEEP))?;
        Ok(Params {
            distance_mm: if inward { -mm } else { mm },
            keep,
        })
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if ctx.selection.is_empty() {
            return Err(Unavailable::NoSelection);
        }
        if let Some(why) = crate::why::offset(ctx.data, ctx.selection) {
            return Err(Unavailable::Needs(why));
        }
        match reshape_refusal(ctx.data, ctx.selection) {
            Some(why) => Err(Unavailable::Refused(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        let (edits, notes) = edits(ctx, p.distance_mm, p.keep);
        Planned::results(edits, notes)
    }
}

/// The edits for offsetting the selection by `dist` mm (negative shrinks), keeping the originals or not. Also used by
/// `commands::modify::offset`, which takes any distance (the form's limits are the window's).
pub fn edits(ctx: &ToolContext, dist: f64, keep: bool) -> (Vec<PlanEdit>, Vec<ToolNote>) {
    let (mut open, mut vanished) = (0, 0);
    let mut out = vec![];
    for pos in ids::positions(ctx.data, ctx.selection) {
        let l = &ctx.data.loops[pos];
        if !l.closed() {
            open += 1;
            continue;
        }
        let mut res = shapes::offset_loop(l, dist);
        if res.is_empty() {
            vanished += 1;
            continue;
        }
        if keep {
            out.extend(res.into_iter().map(|shape| PlanEdit::Add { shape }));
        } else if res.len() == 1 {
            out.push(PlanEdit::Replace {
                id: l.id,
                shape: res.swap_remove(0),
            });
        } else {
            out.push(PlanEdit::Remove { id: l.id });
            out.extend(res.into_iter().map(|shape| PlanEdit::Add { shape }));
        }
    }
    let mut notes = vec![];
    if open > 0 {
        notes.push(ToolNote::OpenSkipped(open));
    }
    if vanished > 0 {
        notes.push(ToolNote::TooSmall {
            count: vanished,
            distance_mm: dist.abs(),
        });
    }
    (out, notes)
}
