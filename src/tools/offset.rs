//! Offset, the registry's pilot tool: grows or shrinks the selected closed shapes by a distance (inlays, clearances). With
//! *Keep the original shapes* the results are added as new shapes without operations; otherwise the nearest result takes the place of
//! its original, with its operations, tabs and start, and further ones are added. Open shapes are skipped, and a shape that vanishes
//! when shrunk is left alone; both are reported in one [`ToolNote`] ([`note`]). The geometry is `shapes::offset_beside`.
use super::{
    corners, reshape_refusal, Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor,
    ToolId, ToolNote, Typed, TypedTool, Unavailable,
};
use crate::commands::modify::OffsetSkips;
use crate::curve::Sides;
use crate::i18n::{n_, tr_f, tr_n, tr_nf};
use crate::ids;
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::shapes::{self, places::among, Beside};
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
    help: n_("Open shapes are skipped. The offset of a curve is a curve. Without the originals, the nearest offset takes the place of its shape, with its operations and tabs."),
    needs: n_("Select the shapes to offset first"),
    palette: "grow shrink outline both",
    order: 40,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Repeat,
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
    const THROUGH_GROUPS: bool = true;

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
        let made = plan_with(ctx, p.direction, p.distance_mm, p.copies, p.join, p.keep);
        let notes = note(made.skips, p.distance_mm).into_iter();
        Planned::results(made.edits, notes.chain(made.notes).collect())
    }
}

/// What the tool makes of a selection.
#[derive(Default)]
pub(crate) struct Made {
    pub(crate) edits: Vec<PlanEdit>,
    pub(crate) skips: OffsetSkips,
    notes: Vec<ToolNote>,
}

/// The edits for offsetting the selection by `dist` mm (negative shrinks), keeping the originals or not. Also used by
/// `commands::modify::offset`, which takes any distance (the limits are the form's).
pub fn edits(ctx: &ToolContext, dist: f64, keep: bool) -> (Vec<PlanEdit>, OffsetSkips) {
    if dist < 0.0 {
        edits_for(ctx, Direction::Inward, -dist, keep)
    } else {
        edits_for(ctx, Direction::Outward, dist, keep)
    }
}

/// [`edits`] with what the tool says of them.
pub(crate) fn plan_dist(ctx: &ToolContext, dist: f64, keep: bool) -> Made {
    let dir = if dist < 0.0 {
        Direction::Inward
    } else {
        Direction::Outward
    };
    plan_with(
        ctx,
        dir,
        dist.abs(),
        1,
        crate::clip::OffsetJoin::Round,
        keep,
    )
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
    let made = plan_with(ctx, direction, distance_mm, copies, join, keep);
    (made.edits, made.skips)
}

fn plan_with(
    ctx: &ToolContext,
    direction: Direction,
    distance_mm: f64,
    copies: usize,
    join: crate::clip::OffsetJoin,
    keep: bool,
) -> Made {
    let mut out = Made::default();
    let (mut changed, mut straight) = (vec![], vec![]);
    for pos in ids::positions(ctx.data, ctx.selection) {
        let l = &ctx.data.loops[pos];
        if !l.closed() {
            out.skips.open += 1;
            continue;
        }
        let out_to = matches!(direction, Direction::Outward | Direction::Both);
        let in_to = matches!(direction, Direction::Inward | Direction::Both);
        // the shapes at each distance, the nearest first
        let mut res: Vec<(f64, Beside)> = vec![];
        for (sign, _) in [(1.0, out_to), (-1.0, in_to)].iter().filter(|x| x.1) {
            for step in 1..=copies.max(1) {
                let dist = sign * distance_mm * step as f64;
                let r = shapes::offset_beside(l, dist, join);
                if r.shapes.is_empty() && *sign < 0.0 {
                    out.skips.vanished += usize::from(step == 1);
                    break;
                }
                res.push((dist, r));
            }
        }
        res.retain(|(_, r)| !r.shapes.is_empty());
        let curved = l.native().is_some_and(|n| !n.contour().only_lines());
        let mut lost = curved && res.iter().any(|(_, r)| r.why.is_some());
        let mut res = res.into_iter();
        // what a linked feature made is made again where it is, and stays
        let keep = keep || shapes::linked::is_result(ctx.data, l);
        if let Some((dist, first)) = res.as_slice().first().filter(|_| !keep).cloned() {
            res.next();
            changed.push(l);
            // (the document says it of a shape that is a polyline now)
            lost &= first.why.is_none();
            out.edits.push(PlanEdit::Beside {
                id: l.id,
                shapes: in_place(ctx.data, l, first, dist.abs()),
                by: dist.abs(),
            });
        }
        if lost {
            straight.push(l);
        }
        let more = res.flat_map(|(_, r)| r.shapes);
        out.edits.extend(more.map(|shape| PlanEdit::Add {
            shape,
            from: vec![l.id],
        }));
    }
    let plain = corners::texts(ctx.data, changed.into_iter());
    if !plain.is_empty() {
        out.edits.extend(plain);
        out.notes.push(corners::text_outlines());
    }
    out.notes.extend(polylines(&straight));
    out
}

/// The outlines `made` at the distance `by` (mm) beside `l`, in its place: with everything it has but its outline. The one with its chosen
/// start comes first and keeps its id, or else the largest, the first of equal ones.
fn in_place(d: &ProjectData, l: &LoopData, made: Beside, by: f64) -> Vec<LoopData> {
    let named = |g: &&ShapeGroup| Some(g.id) == l.grp;
    let plain = |g: &ShapeGroup| g.text.is_none() && g.linked.is_none() && g.generated.is_none();
    let grp = l
        .grp
        .filter(|_| d.groups.iter().find(named).is_some_and(plain));
    let mut shapes = made.shapes;
    for (shape, of) in shapes.iter_mut().zip(made.of) {
        if let Some(source) = &made.source {
            shape.set_beside(Sides {
                sources: vec![source.clone()],
                of,
                by,
            });
        }
    }
    let all: Vec<&LoopData> = shapes.iter().collect();
    let first = l.start.and_then(|s| among(l, &all, by, s)).map(|f| f.0);
    let largest = || {
        // (equal ones differ in the last digits)
        let area = |k: &usize| (shapes::twice_area(&shapes[*k]).abs() * 1e6).round();
        (0..shapes.len())
            .rev()
            .max_by(|a, b| area(a).total_cmp(&area(b)))
    };
    let first = first.or_else(largest).unwrap_or(0);
    shapes.swap(0, first);
    let with = |(k, shape): (usize, LoopData)| LoopData {
        id: shape.id,
        grp: if k == 0 { l.grp } else { grp },
        ops: l.ops.clone(),
        name: l.name.clone(),
        hide: l.hide,
        lock: l.lock,
        arr: l.arr,
        ..shape
    };
    shapes.into_iter().enumerate().map(with).collect()
}

/// The note's id: curves whose offset is a polyline.
pub const POLYLINES: &str = "offset.polylines";

/// Names the curves `of` that have an offset as a polyline beside them.
fn polylines(of: &[&LoopData]) -> Option<ToolNote> {
    let text = match of {
        [] => return None,
        [l] if !l.name.is_empty() => tr_f(
            "An offset of \"{name}\" is a polyline: it could not be made as an exact curve.",
            &[("name", &l.name)],
        ),
        _ => tr_n(
            of.len() as u64,
            "The offset of {n} curved shape is a polyline: it could not be made as an exact curve.",
            "Offsets of {n} curved shapes are polylines: they could not be made as exact curves.",
        ),
    };
    Some(ToolNote::warning(POLYLINES, text))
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
