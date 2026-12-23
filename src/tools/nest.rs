//! Nest on the stock: packs the selected objects onto the stock to use less material, starting from the lower left corner. A
//! group, a placed text, a linked feature and a placed Part move as one part ([`super::align::units`]). By their outlines
//! (largest first; a part may go beside or inside another, and into a hole cut right through a part), or in rows of boxes.
//! Parts keep the gap's distance from each other and from the clamps; a part that does not fit stays where it is, and is
//! said so. The window stays open after Apply, to go again.
use super::{
    Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId, ToolNote, Typed,
    TypedTool, Unavailable,
};
use crate::commands::modify::Placement;
use crate::i18n::{n_, tr, tr_n};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::nesting::Defs;
use crate::opkind::OpKind;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::workflow::StepOf;
use crate::{nest, parts, shapes};

pub const ID: ToolId = ToolId("nest");

/// Note ids: nothing to nest, no room inside the margin, nothing fits, some parts left where they were.
pub const NOTHING: &str = "nest.nothing";
pub const NO_ROOM: &str = "nest.no_room";
pub const NO_TURNING: &str = "nest.no_turning";
pub const NONE_FITS: &str = "nest.none_fits";
pub const LEFT_OUT: &str = "nest.left_out";

/// Field keys of the form.
pub const GAP: &str = "gap";
pub const MARGIN: &str = "margin";
pub const OUTLINES: &str = "outlines";
pub const HOLES: &str = "holes";
pub const TURN: &str = "turn";
pub const STEP: &str = "step";
/// [`STEP`] choices: no turning, or turning in steps of 90, 45 or 15 degrees.
pub const STEP_NONE: &str = "none";
pub const STEP_90: &str = "90";
pub const STEP_45: &str = "45";
pub const STEP_15: &str = "15";

const STEPS: &[Choice] = &[
    Choice {
        key: STEP_NONE,
        label: n_("None"),
        tip: Some(n_("The parts keep their orientation")),
    },
    Choice {
        key: STEP_90,
        label: n_("90°"),
        tip: None,
    },
    Choice {
        key: STEP_45,
        label: n_("45°"),
        tip: None,
    },
    Choice {
        key: STEP_15,
        label: n_("15°"),
        tip: Some(n_("Finer steps fit better and take longer")),
    },
];

const SPACE: FieldKind = FieldKind::Length {
    min: 0.0,
    max: 10000.0,
    speed: 0.25,
    decimals: 2,
};

const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: GAP,
        label: n_("Gap"),
        tip: Some(n_(
            "Space between neighbouring parts, and between a part and a clamp: leave at least the width of the cutter",
        )),
        kind: SPACE,
        default: DefaultValue::Length(6.0),
        when: When::Always,
    },
    FieldSpec {
        key: MARGIN,
        label: n_("Margin"),
        tip: Some(n_("Space kept free along the edges of the stock")),
        kind: SPACE,
        default: DefaultValue::Length(3.0),
        when: When::Always,
    },
    FieldSpec {
        key: OUTLINES,
        label: n_("Follow the outlines (tighter fit)"),
        tip: Some(n_(
            "Fit parts by their real shape, so a small part can go beside a curve or into the corner of an L. Off: rows of boxes.",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
    },
    FieldSpec {
        key: HOLES,
        label: n_("Use the holes in parts"),
        tip: Some(n_(
            "Other parts may go into a hole that is cut right through a part (an Inside profile as deep as the stock is thick). Holes that are only pocketed or engraved are never used.",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Flag {
            key: OUTLINES,
            is: true,
        },
    },
    FieldSpec {
        key: STEP,
        label: n_("Turning"),
        tip: Some(n_(
            "How far a part may turn to fit: finer steps fit better and take longer",
        )),
        kind: FieldKind::Choice(STEPS),
        default: DefaultValue::Choice(STEP_90),
        when: When::Flag {
            key: OUTLINES,
            is: true,
        },
    },
    FieldSpec {
        key: TURN,
        label: n_("Allow turning by 90°"),
        tip: None,
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Flag {
            key: OUTLINES,
            is: false,
        },
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Nest on the stock…"),
    title: n_("Nest on the stock"),
    help: n_(
        "Packs the selected shapes onto the stock to use less material, starting from the lower left corner: by their outlines (largest first, a part may go into the space beside or inside another), or in rows of boxes, tallest first. A group or a placed text moves as one part. Leave a gap at least as wide as the cutter. Parts keep the gap's distance from the clamps. Parts that do not fit stay where they are. Holes cut right through a part (an Inside profile as deep as the stock) can take other parts.",
    ),
    needs: n_("Select the shapes to nest first"),
    palette: "pack layout",
    order: 60,
    step: StepOf::Any,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Repeat,
    apply: n_("Apply"),
    scope: Scope::Selection,
    points: false,
    button: None,
};

/// Typed parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// Space between parts (edge to edge) and from the clamps, mm.
    pub gap: f64,
    /// Space kept free along the stock's edges, mm.
    pub margin: f64,
    /// Fit by outlines (else by boxes).
    pub outlines: bool,
    /// By outlines: let parts go into holes cut right through a part.
    pub holes: bool,
    /// The angles a part may take, degrees: `[0.0]` when it keeps its orientation.
    pub angles: Vec<f64>,
}

pub struct Nest;

pub static NEST: Typed<Nest> = Typed::new();

impl TypedTool for Nest {
    type Params = Params;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        let len = |k: &str| v.length(k).ok_or_else(|| missing(k));
        let flag = |k: &str| v.flag(k).ok_or_else(|| missing(k));
        let outlines = flag(OUTLINES)?;
        let angles = if outlines {
            let step = match v.choice(STEP).ok_or_else(|| missing(STEP))? {
                STEP_45 => 45.0,
                STEP_15 => 15.0,
                STEP_90 => 90.0,
                _ => 0.0,
            };
            turns(step)
        } else if flag(TURN)? {
            vec![0.0, 90.0]
        } else {
            vec![0.0]
        };
        Ok(Params {
            gap: len(GAP)?,
            margin: len(MARGIN)?,
            outlines,
            holes: outlines && flag(HOLES)?,
            angles,
        })
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if ctx.selection.is_empty() {
            return Err(Unavailable::NoSelection);
        }
        // Nest only moves: a linked result may go along with its sources, but not without them
        let why = crate::why::linked(ctx.data, ctx.selection).or_else(|| {
            crate::document::sel_locked_in(ctx.data, ctx.selection).then_some(n_(
                "Some of the selected shapes are locked (their layer or drawing): unlock them first.",
            ))
        });
        let why = why.or_else(|| crate::why::group_shape(ctx.data, ctx.selection));
        match why {
            Some(why) => Err(Unavailable::Refused(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        // a tile fill or a linked inlay plug is made again from its turned sources without turning itself
        if p.angles.len() > 1 {
            if let Some(why) = crate::why::nest_turning(ctx.data, ctx.selection) {
                return Planned::nothing(ToolNote::warning(NO_TURNING, tr(why)));
            }
        }
        edits(ctx.data, &super::align::units(ctx.data, ctx.selection), p)
    }
}

/// The angles of a turn in steps of `step` degrees, from 0 up to a full turn; `[0.0]` for no turning.
pub fn turns(step: f64) -> Vec<f64> {
    if step <= 0.0 {
        return vec![0.0];
    }
    let step = step.clamp(5.0, 180.0);
    (0..(360.0 / step).floor() as usize)
        .map(|k| k as f64 * step)
        .collect()
}

/// The shapes of unit `u`: its own shapes, and the shapes of its placed Parts where they are placed.
fn unit_shapes(d: &ProjectData, u: &[ObjectId]) -> Vec<LoopData> {
    let defs = Defs::new(d);
    let placed = d
        .instances
        .iter()
        .filter(|i| u.contains(&i.id))
        .flat_map(|i| defs.levels(i))
        .flat_map(|level| {
            let shapes = level.part.loops.iter();
            shapes
                .map(|l| parts::shape_world(&level.place, l))
                .collect::<Vec<_>>()
        });
    d.loops
        .iter()
        .filter(|l| u.contains(&l.id))
        .cloned()
        .chain(placed)
        .collect()
}

/// A unit as the outline nester sees it. Each closed shape is an outline, a hole or an island by how many other closed shapes
/// of the unit hold it (none: an outline; odd: a hole; even: an island in a hole). Only a hole cut right through (an Inside
/// profile as deep as the stock is thick) can take another part, and only with `holes`; an open shape stands in as its box.
pub fn part_of_unit(d: &ProjectData, ls: &[LoopData], holes: bool) -> nest::Part {
    let closed: Vec<usize> = (0..ls.len())
        .filter(|&k| ls[k].closed() && ls[k].pts.len() >= 6)
        .collect();
    let mut part = nest::Part::default();
    for (k, l) in ls.iter().enumerate() {
        if !closed.contains(&k) {
            let b = shapes::bbox(l).unwrap_or([0.0; 4]);
            part.outline
                .push(vec![[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]);
            continue;
        }
        let poly = shapes::points(l);
        let Some(&p0) = poly.first() else {
            continue;
        };
        let depth = closed
            .iter()
            .filter(|&&j| j != k && shapes::point_in_loop(&ls[j], p0))
            .count();
        if depth == 0 {
            part.outline.push(poly);
        } else if depth % 2 == 1 {
            let through = holes
                && d.ops.iter().any(|o| {
                    l.uses_operation(o.id)
                        && o.p.kind == OpKind::Inside
                        && o.p.effective_depth(d.stock.t) >= d.stock.t - 1e-6
                });
            if through {
                part.holes.push(poly);
            }
        } else if holes {
            part.islands.push(poly);
        }
    }
    part
}

/// `part` moved so the centre of `b` is at the origin: a part turns about the middle of its box when it is placed, so it is
/// turned there for the fit as well.
fn centred(part: nest::Part, b: [f64; 4]) -> nest::Part {
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let mv = |ps: Vec<nest::Poly>| -> Vec<nest::Poly> {
        ps.into_iter()
            .map(|p| p.into_iter().map(|q| [q[0] - c[0], q[1] - c[1]]).collect())
            .collect()
    };
    nest::Part {
        outline: mv(part.outline),
        holes: mv(part.holes),
        islands: mv(part.islands),
    }
}

/// The placements that nest `units` on the stock of `d`, and what to say about them.
pub fn edits(d: &ProjectData, units: &[Vec<ObjectId>], p: &Params) -> Planned {
    let boxes: Vec<[f64; 4]> = units
        .iter()
        .filter_map(|u| parts::selection_bbox(d, &u.iter().copied().collect()))
        .collect();
    if units.is_empty() || boxes.len() != units.len() {
        return Planned::nothing(ToolNote::warning(NOTHING, tr("Nothing to nest.")));
    }
    let m = p.margin.max(0.0);
    let sheet = [m, m, d.stock.w - m, d.stock.h - m];
    if sheet[2] <= sheet[0] || sheet[3] <= sheet[1] {
        return Planned::nothing(ToolNote::warning(
            NO_ROOM,
            tr("The margin leaves no room on the stock."),
        ));
    }
    let clamps: Vec<[f64; 4]> = d
        .clamps
        .iter()
        .map(|c| [c.x, c.y, c.x + c.w, c.y + c.h])
        .collect();
    // each part is turned and put so the lower left corner of its box lands on (x, y)
    let (placed, left_out): (Vec<(usize, f64, f64, f64)>, usize) = if p.outlines {
        let fit: Vec<nest::Part> = units
            .iter()
            .zip(&boxes)
            .map(|(u, b)| centred(part_of_unit(d, &unit_shapes(d, u), p.holes), *b))
            .collect();
        let r = nest::nest_shapes(&fit, sheet, p.gap, &p.angles, &clamps);
        (
            r.placed
                .iter()
                .map(|q| (q.item, q.angle, q.x, q.y))
                .collect(),
            r.left_out.len(),
        )
    } else {
        let dims: Vec<(f64, f64)> = boxes.iter().map(|b| (b[2] - b[0], b[3] - b[1])).collect();
        let turn = p.angles.len() > 1;
        let r = nest::nest(&dims, sheet, p.gap, turn, &clamps);
        (
            r.placed
                .iter()
                .map(|q| (q.item, if q.turned { 90.0 } else { 0.0 }, q.x, q.y))
                .collect(),
            r.left_out.len(),
        )
    };
    if placed.is_empty() {
        return Planned::nothing(ToolNote::warning(
            NONE_FITS,
            tr("None of the shapes fits on the stock. Try a smaller gap or margin, or allow turning."),
        ));
    }
    let edits = placed
        .into_iter()
        .map(|(item, angle, x, y)| {
            PlanEdit::Place(Placement {
                unit: units[item].iter().copied().collect(),
                bbox: boxes[item],
                angle,
                at: [x, y],
            })
        })
        .collect();
    let notes = if left_out > 0 {
        vec![ToolNote::warning(
            LEFT_OUT,
            tr_n(
                left_out as u64,
                "{n} shape did not fit and was left where it was: allow turning, or use a smaller gap or margin.",
                "{n} shapes did not fit and were left where they were: allow turning, or use a smaller gap or margin.",
            ),
        )]
    } else {
        vec![]
    };
    Planned {
        label: Some(n_("Nest shapes")),
        ..Planned::keep(edits, notes)
    }
}
