//! Fillet, chamfer and dogbone: rounds or bevels every sharp corner of the selected shapes, or cuts a relief into each inside
//! corner for a round cutter (`joints::exact`; `joints::reliefs_with_undercut` where shapes or reliefs meet). While the points of a shape are being edited
//! ([`ToolContext::points`]) a fillet or chamfer touches only the picked points. A rectangle keeps being a rectangle under a
//! fillet: only its corner radius changes. A placed text whose letters change becomes plain outlines.
use super::{
    reshape_refusal, Finish, PlanEdit, Planned, Points, Removed, Scope, ToolContext,
    ToolDescriptor, ToolId, ToolNote, Typed, TypedTool, Unavailable,
};
use crate::i18n::{n_, tr, tr_f, tr_n};
use crate::ids::{self, ObjectId};
use crate::joints::{self, Cut, Relief};
use crate::model::{LoopData, ProjectData};
use crate::parts::lift::made_from;
use crate::selection::Selection;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::shapes::{self, CornerKind};
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("corners");

/// Note ids.
pub const NO_CORNERS: &str = "corners.no_corners";
pub const LIMITED: &str = "corners.limited";
/// The code of the note that corners could not be cut at all.
pub const STAY_SHARP: &str = "corners.stay_sharp";
pub const TEXT_OUTLINES: &str = "corners.text_outlines";
pub const NO_CLOSED: &str = "corners.no_closed";
pub const NO_RELIEF_CORNERS: &str = "corners.no_relief_corners";
pub const MADE: &str = "corners.made";
pub const NO_CUTTER: &str = "corners.no_cutter";
pub const NO_TOOL: &str = "corners.no_tool";
pub const UNDERCUT_LIMITED: &str = "corners.undercut_limited";
pub const DOGBONE_POINTS: &str = "corners.dogbone_points";
pub const POINTS_NOT_CORNERS: &str = "corners.points_not_corners";
pub const POINTS_DONE: &str = "corners.points_done";

/// Field keys of the form.
pub const CORNER: &str = "corner";
pub const RADIUS: &str = "radius";
pub const DISTANCE: &str = "distance";
pub const CUTTER: &str = "cutter";
pub const TOOL: &str = "tool";
pub const DIAMETER: &str = "diameter";
pub const CUT: &str = "cut";
pub const RELIEF: &str = "relief";
pub const UNDERCUT: &str = "undercut";
/// [`CORNER`] choices.
pub const FILLET: &str = "fillet";
pub const CHAMFER: &str = "chamfer";
pub const DOGBONE: &str = "dogbone";
/// [`CUTTER`] choices: the tool of the operation the shapes are cut in, a tool of the project, or a typed diameter.
pub const FROM_OPERATION: &str = "operation";
pub const FROM_TOOL: &str = "tool";
pub const FROM_SIZE: &str = "size";
/// [`CUT`] choices.
pub const INSIDE: &str = "inside";
pub const AROUND: &str = "around";
/// [`RELIEF`] choices.
pub const DIAGONAL: &str = "dogbone";
pub const TBONE: &str = "tbone";

const CORNERS: &[Choice] = &[
    Choice {
        key: FILLET,
        label: n_("Fillet"),
        tip: Some(n_("Round the corners")),
    },
    Choice {
        key: CHAMFER,
        label: n_("Chamfer"),
        tip: Some(n_("Cut the corners off with a straight bevel")),
    },
    Choice {
        key: DOGBONE,
        label: n_("Dogbone"),
        tip: Some(n_(
            "Cut a small round relief into each inside corner so a square part fits a pocket the round cutter made",
        )),
    },
];

/// The cutter choices (Finger joint shares them).
pub(super) const CUTTERS: &[Choice] = &[
    Choice {
        key: FROM_OPERATION,
        label: n_("Operation"),
        tip: Some(n_(
            "Take the diameter from the tool of the operation these shapes are cut in, so the reliefs always match the cutter",
        )),
    },
    Choice {
        key: FROM_TOOL,
        label: n_("Tool"),
        tip: Some(n_("The diameter of one of the project's tools")),
    },
    Choice {
        key: FROM_SIZE,
        label: n_("Size"),
        tip: Some(n_("A diameter you type")),
    },
];

const CUTS: &[Choice] = &[
    Choice {
        key: INSIDE,
        label: n_("Inside"),
        tip: Some(n_("For pockets and cut-outs: the shape is the hole")),
    },
    Choice {
        key: AROUND,
        label: n_("Around"),
        tip: Some(n_(
            "For parts cut out around the outside, with a notch in them",
        )),
    },
];

/// The relief choices (Box shares them).
pub(super) const RELIEFS: &[Choice] = &[
    Choice {
        key: DIAGONAL,
        label: n_("Dogbone"),
        tip: Some(n_("Along the diagonal, into both walls")),
    },
    Choice {
        key: TBONE,
        label: n_("T-bone"),
        tip: Some(n_("Straight into the longer wall only")),
    },
];

const SIZE: FieldKind = FieldKind::Length {
    min: 0.01,
    max: 1000.0,
    speed: 0.25,
    decimals: 2,
};
const DOG: When = When::Choice {
    key: CORNER,
    any: &[DOGBONE],
};

const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: CORNER,
        label: n_("Corner"),
        tip: None,
        kind: FieldKind::Choice(CORNERS),
        default: DefaultValue::Choice(FILLET),
        when: When::Always,
    },
    FieldSpec {
        key: RADIUS,
        label: n_("Radius"),
        tip: None,
        kind: SIZE,
        default: DefaultValue::Length(2.0),
        when: When::Choice {
            key: CORNER,
            any: &[FILLET],
        },
    },
    FieldSpec {
        key: DISTANCE,
        label: n_("Distance"),
        tip: Some(n_(
            "A chamfer is measured as a distance along each edge from the corner.",
        )),
        kind: SIZE,
        default: DefaultValue::Length(2.0),
        when: When::Choice {
            key: CORNER,
            any: &[CHAMFER],
        },
    },
    FieldSpec {
        key: CUTTER,
        label: n_("Cutter"),
        tip: None,
        kind: FieldKind::Choice(CUTTERS),
        default: DefaultValue::Choice(FROM_OPERATION),
        when: DOG,
    },
    FieldSpec {
        key: TOOL,
        label: n_("Tool"),
        tip: None,
        kind: FieldKind::Tool,
        default: DefaultValue::NoTool,
        when: When::Choice {
            key: CUTTER,
            any: &[FROM_TOOL],
        },
    },
    FieldSpec {
        key: DIAMETER,
        label: n_("Diameter"),
        tip: Some(n_(
            "The size you type. Operation and Tool use it too while the shapes are in no operation with a cutter, or no tool is chosen",
        )),
        kind: FieldKind::Length {
            min: 0.1,
            max: 50.0,
            speed: 0.25,
            decimals: 3,
        },
        default: DefaultValue::Length(3.175),
        // every source falls back on it, so it is always there to see and change
        when: DOG,
    },
    FieldSpec {
        key: CUT,
        label: n_("Cut"),
        tip: None,
        kind: FieldKind::Choice(CUTS),
        default: DefaultValue::Choice(INSIDE),
        when: DOG,
    },
    FieldSpec {
        key: RELIEF,
        label: n_("Relief"),
        tip: None,
        kind: FieldKind::Choice(RELIEFS),
        default: DefaultValue::Choice(DIAGONAL),
        when: DOG,
    },
    FieldSpec {
        key: UNDERCUT,
        label: n_("Undercut"),
        tip: Some(n_(
            "How far the relief stops short of the corner. 0: a full relief, the square corner fits with room. A few tenths of a mm leave a little material in the corner for the part to press into: a tight press fit and much smaller gaps beside the joint",
        )),
        kind: FieldKind::Length {
            min: 0.0,
            max: 5.0,
            speed: 0.05,
            decimals: 2,
        },
        default: DefaultValue::Length(0.0),
        when: DOG,
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Fillet and chamfer…"),
    title: n_("Fillet and chamfer"),
    help: n_("Smooth curves, circles and ellipses are left alone; a curved shape stays one, with arcs in its corners, but it becomes a polyline where dogbones run into each other. While you are editing the points of a shape, it rounds or bevels only the corners you selected. A dogbone is a small round notch in each inside corner, as wide as the cutter, so a square corner can fit. Dogbones here change the drawing itself (useful for a DXF sent elsewhere). For a non-destructive relief that follows the cutter, use the Corners option on a Profile or Pocket operation instead."),
    needs: n_("Select an outline with sharp corners (a circle or an ellipse has none)"),
    palette: "round bevel corners dogbone",
    order: 30,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Repeat,
    scope: Scope::Selection,
    points: true,
    button: Some(n_("Round or bevel the corners of the selected shapes: fillet and chamfer (select a shape with corners)")),
};

/// Where the dogbones' cutter diameter comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum CutterFrom {
    /// The tool of the operation the shapes are cut in.
    Operation,
    /// The project tool with this id.
    Tool(Option<String>),
    /// A typed diameter, mm.
    Size,
}

/// Typed parameters.
#[derive(Clone, Debug, PartialEq)]
pub enum Params {
    /// Round (fillet) or bevel (chamfer) the corners by `size` mm.
    Corners { kind: CornerKind, size: f64 },
    /// Reliefs for a cutter; `diameter` is the typed size, the fallback of the other sources.
    Dogbones {
        cutter: CutterFrom,
        diameter: f64,
        cut: Cut,
        relief: Relief,
        undercut: f64,
    },
}

pub struct Corners;

pub static CORNERS_TOOL: Typed<Corners> = Typed::new();

impl TypedTool for Corners {
    type Params = Params;
    const THROUGH_GROUPS: bool = true;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        let len = |k: &str| v.length(k).ok_or_else(|| missing(k));
        let pick = |k: &str| v.choice(k).ok_or_else(|| missing(k));
        Ok(match pick(CORNER)? {
            DOGBONE => Params::Dogbones {
                cutter: cutter_from(v)?,
                diameter: len(DIAMETER)?,
                cut: if pick(CUT)? == AROUND {
                    Cut::Outside
                } else {
                    Cut::Inside
                },
                relief: if pick(RELIEF)? == TBONE {
                    Relief::TBone
                } else {
                    Relief::Dogbone
                },
                undercut: len(UNDERCUT)?,
            },
            CHAMFER => Params::Corners {
                kind: CornerKind::Chamfer,
                size: len(DISTANCE)?,
            },
            _ => Params::Corners {
                kind: CornerKind::Fillet,
                size: len(RADIUS)?,
            },
        })
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if let Some(p) = ctx.points {
            if !ctx.data.loops.iter().any(|l| l.id == p.shape) {
                return Err(Unavailable::NoSelection);
            }
            return match reshape_refusal(ctx.data, &Selection::from([p.shape])) {
                Some(why) => Err(Unavailable::Refused(why)),
                None => Ok(()),
            };
        }
        if ctx.selection.is_empty() {
            return Err(Unavailable::NoSelection);
        }
        if !has_corners(ctx.data, ctx.selection) {
            return Err(Unavailable::Needs(DESCRIPTOR.needs));
        }
        match reshape_refusal(ctx.data, ctx.selection) {
            Some(why) => Err(Unavailable::Refused(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        match (p, ctx.points) {
            (Params::Corners { kind, size }, Some(pts)) => points(ctx.data, pts, *kind, *size),
            (Params::Dogbones { .. }, Some(_)) => Planned::nothing(ToolNote::warning(
                DOGBONE_POINTS,
                tr("Dogbones work on whole shapes: stop editing points first."),
            )),
            (Params::Corners { kind, size }, None) => corners(ctx, *kind, *size),
            (
                Params::Dogbones {
                    cutter,
                    diameter,
                    cut,
                    relief,
                    undercut,
                },
                None,
            ) => {
                let (dia, notes) = cutter_dia(ctx, cutter, *diameter);
                let mut p = dogbones(ctx, dia, *cut, *relief, *undercut);
                p.notes.extend(notes);
                p
            }
        }
    }
}

/// True when a selected shape has a corner to round (circles and ellipses do not).
pub fn has_corners(d: &ProjectData, sel: &Selection) -> bool {
    d.loops.iter().any(|l| {
        sel.contains(&l.id) && (shapes::has_corners(l) || shapes::fillet_radius(l).is_some())
    })
}

/// Where the cutter of a form's [`CUTTER`] and [`TOOL`] fields comes from (Finger joint and Box use the same keys).
pub(super) fn cutter_from(v: &Values) -> Result<CutterFrom, FieldError> {
    let missing = |k: &str| FieldError::UnknownField(k.to_string());
    Ok(match v.choice(CUTTER).ok_or_else(|| missing(CUTTER))? {
        FROM_TOOL => CutterFrom::Tool(match v.get(TOOL) {
            Some(crate::settings::FieldValue::Tool(t)) => t.clone(),
            _ => return Err(missing(TOOL)),
        }),
        FROM_SIZE => CutterFrom::Size,
        _ => CutterFrom::Operation,
    })
}

/// The diameter `from` gives, with `operation` the diameter its [`CutterFrom::Operation`] stands for; `typed` when it is
/// [`CutterFrom::Size`], or when the source has no cutter (then the flag is true, for a note).
pub(super) fn diameter(
    d: &ProjectData,
    from: &CutterFrom,
    typed: f64,
    operation: Option<f64>,
) -> (f64, bool) {
    let found = match from {
        CutterFrom::Size => return (typed, false),
        CutterFrom::Operation => operation,
        CutterFrom::Tool(id) => id.as_deref().and_then(|id| tool_dia(d, id)),
    };
    match found {
        Some(dia) => (dia, false),
        None => (typed, true),
    }
}

/// The cutter diameter a new operation would start with: the last operation's tool, else the first cutter of the list.
pub fn new_operation_dia(d: &ProjectData) -> Option<f64> {
    d.ops
        .last()
        .and_then(|o| tool_dia(d, &o.p.tool))
        .or_else(|| {
            d.tools
                .iter()
                .find(|t| t.shape != "pen" && t.dia > 0.0)
                .map(|t| t.dia)
        })
}

/// The diameter (mm) of project tool `id`, when it is a cutter.
fn tool_dia(d: &ProjectData, id: &str) -> Option<f64> {
    d.tools
        .iter()
        .find(|t| t.id == id && t.shape != "pen" && t.dia > 0.0)
        .map(|t| t.dia)
}

/// The cutter diameter of the operation the selected shapes are in (the first shape that is in one with a cutter).
pub fn operation_dia(d: &ProjectData, sel: &Selection) -> Option<f64> {
    ids::positions(d, sel)
        .into_iter()
        .filter_map(|i| d.loops.get(i))
        .find_map(|l| {
            d.ops
                .iter()
                .find(|o| l.uses_operation(o.id))
                .and_then(|o| tool_dia(d, &o.p.tool))
        })
}

/// The diameter the reliefs are cut for, and a note when the source has none and the typed size stands in.
pub(super) fn cutter_dia(ctx: &ToolContext, from: &CutterFrom, typed: f64) -> (f64, Vec<ToolNote>) {
    let operation = operation_dia(ctx.data, ctx.selection);
    let note = match diameter(ctx.data, from, typed, operation) {
        (d, false) => return (d, vec![]),
        (d, true) => match from {
            CutterFrom::Tool(_) => ToolNote::warning(
                NO_TOOL,
                tr_f("No cutter is chosen: using {d} mm.", &[("d", &d)]),
            ),
            _ => ToolNote::warning(
                NO_CUTTER,
                tr_f(
                    "Not in an operation with a cutter yet: using {d} mm.",
                    &[("d", &d)],
                ),
            ),
        },
    };
    (typed, vec![note])
}

/// The groups of placed texts among `shapes`.
pub(super) fn texts<'a>(
    d: &ProjectData,
    shapes: impl Iterator<Item = &'a LoopData>,
) -> Vec<PlanEdit> {
    let mut g: Vec<i64> = shapes
        .filter_map(|l| l.grp)
        .filter(|g| d.groups.iter().any(|x| x.id == *g && x.text.is_some()))
        .collect();
    g.sort_unstable();
    g.dedup();
    g.into_iter()
        .map(|group| PlanEdit::PlainText { group })
        .collect()
}

/// Fillet or chamfer every sharp corner of the selected shapes by `size` mm.
pub fn corners(ctx: &ToolContext, kind: CornerKind, size: f64) -> Planned {
    let d = ctx.data;
    let mut changed: Vec<(usize, LoopData)> = vec![];
    let (mut limited, mut sharp) = (0, 0);
    for idx in ids::positions(d, ctx.selection) {
        let l = &d.loops[idx];
        // a plain rectangle keeps being a rectangle: only its corner radius changes
        if kind == CornerKind::Fillet && shapes::corner_radius(l).is_some() {
            let mut r = l.clone();
            shapes::set_corner_radius(&mut r, size);
            if shapes::corner_radius(&r).is_some_and(|v| v < size - 1e-9) {
                limited += 4;
            }
            changed.push((idx, r));
        } else {
            sharp += shapes::corners_to_cut(l, kind, None);
            if let Some((r, done, lim)) = shapes::round_corners(l, kind, size) {
                limited += lim;
                sharp = sharp.saturating_sub(done);
                changed.push((idx, r));
            }
        }
    }
    if changed.is_empty() {
        if sharp > 0 {
            return Planned::nothing(stay_sharp(sharp));
        }
        return Planned::nothing(ToolNote::warning(
            NO_CORNERS,
            tr("There are no sharp corners in the selection."),
        ));
    }
    // rounded letters are no longer what the font draws: a changed text becomes plain outlines
    let plain = texts(d, changed.iter().map(|(i, _)| &d.loops[*i]));
    let mut notes = vec![];
    if limited > 0 {
        notes.push(ToolNote::warning(
            LIMITED,
            tr_n(
                limited as u64,
                "{n} corner was too tight for that size and got the largest that fits.",
                "{n} corners were too tight for that size and got the largest that fits.",
            ),
        ));
    }
    if sharp > 0 {
        notes.push(stay_sharp(sharp));
    }
    if !plain.is_empty() {
        notes.push(text_outlines());
    }
    let edits = changed
        .into_iter()
        .map(|(i, shape)| PlanEdit::Replace {
            id: d.loops[i].id,
            shape,
        })
        .chain(plain)
        .collect();
    Planned::keep(edits, notes)
}

/// Fillet or chamfer the picked points of the shape being edited.
pub fn points(d: &ProjectData, p: Points, kind: CornerKind, size: f64) -> Planned {
    let Some(l) = d.loops.iter().find(|l| l.id == p.shape) else {
        return Planned::nothing(points_not_corners());
    };
    let repeat = kind == CornerKind::Fillet && p.picked.is_empty() && l.fillet().is_some();
    let picked = l.numbers_of_nodes(p.picked);
    let only = (!repeat).then_some(&picked);
    let all = shapes::corners_to_cut(l, kind, only);
    let Some((r, count, limited)) = shapes::round_corners_at(l, kind, size, only) else {
        return Planned::nothing(match all {
            0 => points_not_corners(),
            _ => stay_sharp(all),
        });
    };
    let mut notes = vec![ToolNote::info(
        POINTS_DONE,
        points_done(count, kind, limited),
    )];
    if all > count {
        notes.push(stay_sharp(all - count));
    }
    Planned::keep(vec![PlanEdit::Replace { id: l.id, shape: r }], notes)
}

/// A relief in each inside corner of the selected closed shapes, for a cutter of diameter `dia` mm. The shapes are replaced by
/// the results, which become the selection.
pub fn dogbones(ctx: &ToolContext, dia: f64, cut: Cut, relief: Relief, undercut: f64) -> Planned {
    let d = ctx.data;
    let idx: Vec<usize> = ids::positions(d, ctx.selection)
        .into_iter()
        .filter(|&i| d.loops[i].closed())
        .collect();
    if idx.is_empty() {
        return Planned::nothing(ToolNote::warning(
            NO_CLOSED,
            tr("Select one or more closed shapes."),
        ));
    }
    let refs: Vec<&LoopData> = idx.iter().map(|&i| &d.loops[i]).collect();
    let (edits, count) = relieved(&refs, dia, |l| {
        let op = l[0].first_operation();
        joints::exact::reliefs(l, dia, cut, relief, undercut).map_or_else(
            || {
                joints::reliefs_with_undercut(l, dia, cut, op, relief, undercut)
                    .map(|(made, n)| (joined(l, made, dia), n))
            },
            |(made, n)| Some((replaced(l, made), n)),
        )
    });
    if edits.is_empty() {
        return Planned::nothing(ToolNote::warning(
            NO_RELIEF_CORNERS,
            tr("There are no sharp inside corners that need a relief for this cutter."),
        ));
    }
    let changed = |l: &&&LoopData| {
        edits.iter().any(|e| match e {
            PlanEdit::Replace { id, .. } | PlanEdit::Remove { id, .. } => *id == l.id,
            _ => false,
        })
    };
    let plain = texts(d, refs.iter().filter(changed).copied());
    let tbone = relief == Relief::TBone;
    let made = if tbone {
        tr_n(count as u64, "{n} T-bone added.", "{n} T-bones added.")
    } else {
        tr_n(count as u64, "{n} dogbone added.", "{n} dogbones added.")
    };
    let mut notes = vec![ToolNote::info(MADE, made)];
    // the form takes any undercut up to its own limit; what a cutter allows depends on its size (`joints` holds it to that)
    let most = if tbone {
        0.8 * dia / 2.0
    } else {
        joints::max_undercut(dia)
    };
    if undercut > most + 1e-9 {
        notes.push(ToolNote::warning(
            UNDERCUT_LIMITED,
            tr_f(
                "A {d} mm cutter allows an undercut of about {m} mm at a square corner: a larger one does no more.",
                &[("d", &dia), ("m", &((most * 100.0).round() / 100.0))],
            ),
        ));
    }
    if !plain.is_empty() {
        notes.push(text_outlines());
    }
    Planned {
        label: Some(n_("Dog-bone corners")),
        ..Planned::results(edits.into_iter().chain(plain).collect(), notes)
    }
}

/// What `relieve` makes of the shapes, those that lie in each other's reach together: the edits, and how many reliefs there are.
fn relieved(
    shapes: &[&LoopData],
    dia: f64,
    relieve: impl Fn(&[&LoopData]) -> Option<(Vec<PlanEdit>, usize)>,
) -> (Vec<PlanEdit>, usize) {
    // (a relief goes less than twice the radius out of its corner)
    let reach =
        |l: &&LoopData| shapes::bbox(l).map(|b| [b[0] - dia, b[1] - dia, b[2] + dia, b[3] + dia]);
    let boxes: Vec<_> = shapes.iter().map(reach).collect();
    let near = |i: usize, j: usize| match (boxes[i], boxes[j]) {
        (Some(a), Some(b)) => a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3],
        _ => false,
    };
    let mut left: Vec<usize> = (0..shapes.len()).collect();
    let (mut edits, mut count) = (vec![], 0);
    while !left.is_empty() {
        let mut set = vec![left.remove(0)];
        let mut k = 0;
        while let Some(&i) = set.get(k) {
            let (with, apart) = left.iter().partition(|&&j| near(i, j));
            (k, left) = (k + 1, apart);
            set.extend::<Vec<usize>>(with);
        }
        set.sort_unstable();
        let set: Vec<&LoopData> = set.iter().map(|&i| shapes[i]).collect();
        if let Some((e, n)) = relieve(&set) {
            edits.extend(e);
            count += n;
        }
    }
    (edits, count)
}

/// Each of the shapes as its own new one.
fn replaced(of: &[&LoopData], made: Vec<Option<LoopData>>) -> Vec<PlanEdit> {
    let of = of.iter().zip(made);
    of.filter_map(|(l, shape)| {
        Some(PlanEdit::Replace {
            id: l.id,
            shape: shape?,
        })
    })
    .collect()
}

/// Whether the area has the shape `l` as it was, `made`: without a relief it stays what it is, a curve too.
fn untouched(l: &LoopData, made: &LoopData) -> bool {
    let (was, now) = (l.pts.as_chunks::<2>().0, made.pts.as_chunks::<2>().0);
    let all: std::collections::HashSet<&[i64; 2]> = was.iter().collect();
    // twice the area
    let area = |p: &[[i64; 2]]| -> i128 {
        let sides = p.iter().zip(p.iter().cycle().skip(1));
        let all = sides.map(|(a, b)| {
            i128::from(a[0]) * i128::from(b[1]) - i128::from(b[0]) * i128::from(a[1])
        });
        all.sum::<i128>().abs()
    };
    now.iter().all(|p| all.contains(p)) && area(was) == area(now)
}

/// The polylines an area with reliefs came to: one that is all that comes of one shape takes its place, and the others are new
/// ones that have what was on those they came of.
fn joined(of: &[&LoopData], made: Vec<LoopData>, dia: f64) -> Vec<PlanEdit> {
    let from: Vec<Vec<ObjectId>> = made.iter().map(|m| made_from(m, of)).collect();
    let (mut edits, mut kept) = (vec![], vec![]);
    for l in of {
        let mut with = (0..made.len()).filter(|&k| from[k].contains(&l.id));
        match (with.next(), with.next()) {
            (Some(k), None) if from[k].len() == 1 => {
                if untouched(l, &made[k]) {
                    kept.push(k);
                    continue;
                }
                let mut shape = (*l).clone();
                shape.drop_native();
                (shape.rc, shape.cr, shape.el, shape.fj) = (None, None, None, None);
                shape.pts = made[k].pts.clone();
                shape.number_as(l);
                shape.renumber(shape.numbers().clone().of_area(dia));
                edits.push(PlanEdit::Replace { id: l.id, shape });
                kept.push(k);
            }
            _ => edits.push(PlanEdit::Remove {
                id: l.id,
                to: Removed::Joined,
            }),
        }
    }
    let new = made.into_iter().zip(from).enumerate();
    let new = new.filter(|(k, _)| !kept.contains(k));
    edits.extend(new.map(|(_, (shape, from))| PlanEdit::Add { shape, from }));
    edits
}

/// A changed text became plain outlines.
pub(super) fn text_outlines() -> ToolNote {
    ToolNote::warning(
        TEXT_OUTLINES,
        tr("The text is now plain outlines, so it can no longer be edited as text."),
    )
}

/// Corners next to a side so short or so bent that not even the smallest cut fits.
fn stay_sharp(corners: usize) -> ToolNote {
    ToolNote::warning(
        STAY_SHARP,
        tr_n(
            corners as u64,
            "{n} corner stays sharp: there is no room for a cut beside it.",
            "{n} corners stay sharp: there is no room for a cut beside them.",
        ),
    )
}

fn points_not_corners() -> ToolNote {
    ToolNote::warning(
        POINTS_NOT_CORNERS,
        tr("The selected points are not sharp corners."),
    )
}

/// "Rounded 2 corners (1 too tight, made as large as fits)."
fn points_done(count: usize, kind: CornerKind, limited: usize) -> String {
    let what = if kind == CornerKind::Chamfer {
        tr_n(
            count as u64,
            "Chamfered {n} corner",
            "Chamfered {n} corners",
        )
    } else {
        tr_n(count as u64, "Rounded {n} corner", "Rounded {n} corners")
    };
    let lim = if limited > 0 {
        tr_f(
            " ({n} too tight, made as large as fits)",
            &[("n", &limited)],
        )
    } else {
        String::new()
    };
    format!("{what}{lim}.")
}
