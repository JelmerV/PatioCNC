//! Offset, the registry's pilot tool: grows or shrinks the selected closed shapes by a distance (inlays, clearances). With
//! *Keep the original shapes* the results are added; otherwise a result replaces its original. Open shapes are skipped, and a
//! shape that vanishes when shrunk is left alone; both are reported in one [`ToolNote`] ([`note`]). The geometry is `shapes::offset_loop`.
use super::{
    reshape_refusal, Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId,
    ToolNote, Typed, TypedTool, Unavailable,
};
use crate::commands::modify::OffsetSkips;
use crate::i18n::{n_, tr_n, tr_nf};
use crate::ids;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::shapes;
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("offset");

/// Field keys of the form.
pub const DIRECTION: &str = "direction";
pub const DISTANCE: &str = "distance";
pub const COPIES: &str = "copies";
pub const CORNERS: &str = "corners";
pub const KEEP: &str = "keep";
/// [`DIRECTION`] choices.
pub const OUTWARD: &str = "outward";
pub const INWARD: &str = "inward";
pub const BOTH: &str = "both";
/// [`CORNERS`] choices.
pub const ROUND: &str = "round";
pub const SHARP: &str = "sharp";
pub const BEVEL: &str = "bevel";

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
    Choice {
        key: BOTH,
        label: n_("Both"),
        tip: Some(n_("Grow and shrink the shapes at the same time")),
    },
];

const CORNER_STYLES: &[Choice] = &[
    Choice {
        key: ROUND,
        label: n_("Round"),
        tip: Some(n_("Round outer corners with an arc")),
    },
    Choice {
        key: SHARP,
        label: n_("Sharp"),
        tip: Some(n_("Keep outer corners sharp (mitered)")),
    },
    Choice {
        key: BEVEL,
        label: n_("Bevel"),
        tip: Some(n_("Cut outer corners flat")),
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
        key: COPIES,
        label: n_("Copies"),
        tip: Some(n_(
            "Number of concentric offsets at multiples of the distance",
        )),
        kind: FieldKind::Count { min: 1, max: 50 },
        default: DefaultValue::Count(1),
        when: When::Always,
    },
    FieldSpec {
        key: CORNERS,
        label: n_("Corners"),
        tip: Some(n_("How outer corners of the offset are joined")),
        kind: FieldKind::Choice(CORNER_STYLES),
        default: DefaultValue::Choice(ROUND),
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
    help: n_("Open shapes are skipped. A circle drawn as a curve stays one, whatever the corners; the offset of another curved shape is a polyline."),
    needs: n_("Select the shapes to offset first"),
    palette: "grow shrink outline both",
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

/// Which side(s) of each selected closed shape to offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Outward,
    Inward,
    Both,
}

/// Typed parameters: direction, positive distance in mm, concentric copy count, outer-corner join style, and whether the originals stay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub direction: Direction,
    pub distance_mm: f64,
    pub copies: usize,
    pub join: crate::clip::OffsetJoin,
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
        let copies = match v.get(COPIES) {
            Some(crate::settings::FieldValue::Count(n)) => (*n).max(1) as usize,
            _ => return Err(missing(COPIES)),
        };
        let direction = match v.choice(DIRECTION).ok_or_else(|| missing(DIRECTION))? {
            OUTWARD => Direction::Outward,
            INWARD => Direction::Inward,
            BOTH => Direction::Both,
            other => {
                return Err(FieldError::UnknownChoice {
                    field: DIRECTION,
                    key: other.to_string(),
                });
            }
        };
        let join = match v.choice(CORNERS).ok_or_else(|| missing(CORNERS))? {
            ROUND => crate::clip::OffsetJoin::Round,
            SHARP => crate::clip::OffsetJoin::Miter,
            BEVEL => crate::clip::OffsetJoin::Bevel,
            other => {
                return Err(FieldError::UnknownChoice {
                    field: CORNERS,
                    key: other.to_string(),
                });
            }
        };
        let keep = v.flag(KEEP).ok_or_else(|| missing(KEEP))?;
        Ok(Params {
            direction,
            distance_mm: mm,
            copies,
            join,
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
        let (edits, skips, kept_native) =
            plan_with(ctx, p.direction, p.distance_mm, p.copies, p.join, p.keep);
        Planned {
            kept_native,
            ..Planned::results(edits, note(skips, p.distance_mm).into_iter().collect())
        }
    }
}

/// The edits for offsetting the selection by `dist` mm (negative shrinks), keeping the originals or not. Also used by
/// `commands::modify::offset`, which takes any distance (the form's limits are the window's).
pub fn edits(ctx: &ToolContext, dist: f64, keep: bool) -> (Vec<PlanEdit>, OffsetSkips) {
    if dist < 0.0 {
        edits_for(ctx, Direction::Inward, -dist, keep)
    } else {
        edits_for(ctx, Direction::Outward, dist, keep)
    }
}

/// [`edits`] also returning removed native shapes whose results all stayed native.
pub(crate) fn plan_dist(
    ctx: &ToolContext,
    dist: f64,
    keep: bool,
) -> (Vec<PlanEdit>, OffsetSkips, Vec<crate::ids::ObjectId>) {
    let (dir, d) = if dist < 0.0 {
        (Direction::Inward, -dist)
    } else {
        (Direction::Outward, dist)
    };
    plan_with(ctx, dir, d, 1, crate::clip::OffsetJoin::Round, keep)
}

/// The edits for offsetting the selection in `direction` by positive `distance_mm` with rounded corners.
pub fn edits_for(
    ctx: &ToolContext,
    direction: Direction,
    distance_mm: f64,
    keep: bool,
) -> (Vec<PlanEdit>, OffsetSkips) {
    edits_with(
        ctx,
        direction,
        distance_mm,
        1,
        crate::clip::OffsetJoin::Round,
        keep,
    )
}

/// The edits for offsetting the selection in `direction` by `copies` multiples of positive `distance_mm` with the chosen `join` style.
pub fn edits_with(
    ctx: &ToolContext,
    direction: Direction,
    distance_mm: f64,
    copies: usize,
    join: crate::clip::OffsetJoin,
    keep: bool,
) -> (Vec<PlanEdit>, OffsetSkips) {
    let (edits, skips, _) = plan_with(ctx, direction, distance_mm, copies, join, keep);
    (edits, skips)
}

fn plan_with(
    ctx: &ToolContext,
    direction: Direction,
    distance_mm: f64,
    copies: usize,
    join: crate::clip::OffsetJoin,
    keep: bool,
) -> (Vec<PlanEdit>, OffsetSkips, Vec<crate::ids::ObjectId>) {
    let copies = copies.max(1);
    let (mut open, mut vanished) = (0, 0);
    let mut out = vec![];
    let mut kept_native = vec![];
    for pos in ids::positions(ctx.data, ctx.selection) {
        let l = &ctx.data.loops[pos];
        if !l.closed() {
            open += 1;
            continue;
        }
        let mut res = vec![];
        if matches!(direction, Direction::Outward | Direction::Both) {
            for step in 1..=copies {
                res.extend(shapes::offset_loop_with_join(
                    l,
                    distance_mm * step as f64,
                    join,
                ));
            }
        }
        if matches!(direction, Direction::Inward | Direction::Both) {
            for step in 1..=copies {
                let r = shapes::offset_loop_with_join(l, -distance_mm * step as f64, join);
                if r.is_empty() {
                    if step == 1 {
                        vanished += 1;
                    }
                    break;
                }
                res.extend(r);
            }
        }
        if res.is_empty() {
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
            if l.is_native() && res.iter().all(|s| s.is_native()) {
                kept_native.push(l.id);
            }
            out.push(PlanEdit::Remove { id: l.id });
            out.extend(res.into_iter().map(|shape| PlanEdit::Add { shape }));
        }
    }
    (out, OffsetSkips { open, vanished }, kept_native)
}

/// The note's id: shapes left alone (open, or too small to shrink).
pub const SKIPPED: &str = "offset.skipped";

/// What Offset says about the shapes it left alone, offsetting by `dist` mm: "1 open shape cannot be offset; 1 shape is too
/// small to shrink by 3 mm."
pub fn note(skips: OffsetSkips, dist: f64) -> Option<ToolNote> {
    let mut parts: Vec<String> = vec![];
    if skips.open > 0 {
        parts.push(tr_n(
            skips.open as u64,
            "{n} open shape cannot be offset",
            "{n} open shapes cannot be offset",
        ));
    }
    if skips.vanished > 0 {
        parts.push(tr_nf(
            skips.vanished as u64,
            "{n} shape is too small to shrink by {d} mm",
            "{n} shapes are too small to shrink by {d} mm",
            &[("d", &dist.abs())],
        ));
    }
    (!parts.is_empty()).then(|| ToolNote::warning(SKIPPED, parts.join("; ") + "."))
}
