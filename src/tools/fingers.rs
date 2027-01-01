//! Finger joint: cuts tabs or slots into the edges of the selected rectangles, for plates that slot together. The fingers are
//! as deep as the stock is thick, and remember how they were cut (`FingerSpec`), so a new stock thickness cuts them again
//! (`commands::project::set_stock`). Each rectangle becomes its jointed outline (with its dogbone reliefs), which
//! is the selection then. The tool ends once the fingers are cut.
use super::corners::{self, CutterFrom};
use super::{
    reshape_refusal, Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId,
    ToolNote, Typed, TypedTool, Unavailable,
};
use crate::i18n::{n_, tr, tr_f, tr_nf};
use crate::ids;
use crate::joints::{self, Edge};
use crate::model::{FingerSpec, LoopData, ProjectData};
use crate::selection::Selection;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::shapes;
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("fingers");

/// Note ids: every edge flat, a rectangle too small for its fingers, the cutter's size typed in for want of one, what is cut.
pub const ALL_FLAT: &str = "fingers.all_flat";
pub const NO_FIT: &str = "fingers.no_fit";
pub const NO_CUTTER: &str = "fingers.no_cutter";
pub const MADE: &str = "fingers.made";
/// A rectangle whose copies lie on sheets of different thickness.
pub const MIXED: &str = "fingers.mixed";

/// Field keys of the form: the four edges, then the fingers and the dogbones (the cutter keys are Fillet and chamfer's).
pub const BOTTOM: &str = "bottom";
pub const RIGHT: &str = "right";
pub const TOP: &str = "top";
pub const LEFT: &str = "left";
pub const WIDTH: &str = "width";
pub const CLEARANCE: &str = "clearance";
pub const DOGBONE: &str = "dogbone";
pub use super::corners::{CUTTER, DIAMETER, TOOL, UNDERCUT};
/// Edge choices.
pub const FLAT: &str = "flat";
pub const TABS: &str = "tabs";
pub const SLOTS: &str = "slots";

const EDGES: &[Choice] = &[
    Choice {
        key: FLAT,
        label: n_("Flat"),
        tip: Some(n_("Leave the edge straight")),
    },
    Choice {
        key: TABS,
        label: n_("Tabs"),
        tip: Some(n_("Fingers stand out of the edge")),
    },
    Choice {
        key: SLOTS,
        label: n_("Slots"),
        tip: Some(n_("Notches go into the edge")),
    },
];

const fn edge(key: &'static str, label: &'static str, default: &'static str) -> FieldSpec {
    FieldSpec {
        key,
        label,
        tip: None,
        kind: FieldKind::Choice(EDGES),
        default: DefaultValue::Choice(default),
        when: When::Always,
    }
}

const DOG: When = When::Flag {
    key: DOGBONE,
    is: true,
};

/// The form. The cutter rows are Fillet and chamfer's dogbone rows, shown while dogbones are on.
pub const FIELDS: &[FieldSpec] = &[
    edge(BOTTOM, n_("Bottom"), TABS),
    edge(RIGHT, n_("Right"), FLAT),
    edge(TOP, n_("Top"), FLAT),
    edge(LEFT, n_("Left"), FLAT),
    FieldSpec {
        key: WIDTH,
        label: n_("Finger width"),
        tip: Some(n_(
            "Width of each finger; the count is odd and rounded to fit the edge",
        )),
        kind: FieldKind::Length {
            min: 0.5,
            max: 500.0,
            speed: 0.5,
            decimals: 2,
        },
        default: DefaultValue::Length(10.0),
        when: When::Always,
    },
    FieldSpec {
        key: CLEARANCE,
        label: n_("Clearance"),
        tip: Some(n_(
            "How much wider a slot is than its tab, for the cutting kerf and a sliding fit",
        )),
        kind: FieldKind::Length {
            min: 0.0,
            max: 2.0,
            speed: 0.01,
            decimals: 2,
        },
        default: DefaultValue::Length(0.05),
        when: When::Always,
    },
    FieldSpec {
        key: DOGBONE,
        label: n_("Dogbones in the slots"),
        tip: Some(n_(
            "A small round relief in each slot corner so a round cutter leaves room for the square tab",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(false),
        when: When::Always,
    },
    FieldSpec {
        key: CUTTER,
        label: n_("Cutter"),
        tip: None,
        kind: FieldKind::Choice(corners::CUTTERS),
        default: DefaultValue::Choice(corners::FROM_OPERATION),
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
            any: &[corners::FROM_TOOL],
        },
    },
    FieldSpec {
        key: DIAMETER,
        label: n_("Diameter"),
        tip: Some(n_(
            "Also used when the shapes are in no operation with a cutter, or no tool is chosen",
        )),
        kind: FieldKind::Length {
            min: 0.1,
            max: 50.0,
            speed: 0.25,
            decimals: 3,
        },
        default: DefaultValue::Length(3.175),
        when: When::Choice {
            key: CUTTER,
            any: &[corners::FROM_SIZE],
        },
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
    name: n_("Finger joint…"),
    title: n_("Finger joint"),
    help: n_(
        "Cuts tabs or slots into the edges of the selected rectangle. Give one plate Tabs and the plate it meets Slots on edges of the same length, and they slot together. The fingers are as deep as the stock is thick. The number of fingers is odd, so both ends of an edge match. Dogbones make room in the slot corners for a round cutter.",
    ),
    needs: n_("Select a rectangle"),
    palette: "joinery box",
    order: 70,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Once,
    scope: Scope::Selection,
    points: false,
    button: None,
};

/// Typed parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// Bottom, right, top, left.
    pub edges: [Edge; 4],
    pub width: f64,
    pub clearance: f64,
    /// The dogbones' cutter and the typed diameter (its fallback), when the slots get dogbones.
    pub dogbone: Option<(CutterFrom, f64)>,
    /// How far the dogbones stop short of the corners, mm.
    pub undercut: f64,
}

pub struct Fingers;

pub static FINGERS: Typed<Fingers> = Typed::new();

impl TypedTool for Fingers {
    type Params = Params;
    const THROUGH_GROUPS: bool = true;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        let len = |k: &str| v.length(k).ok_or_else(|| missing(k));
        let edge = |k: &str| -> Result<Edge, FieldError> {
            Ok(match v.choice(k).ok_or_else(|| missing(k))? {
                TABS => Edge::Tabs,
                SLOTS => Edge::Slots,
                _ => Edge::Flat,
            })
        };
        let dogbone = if v.flag(DOGBONE).ok_or_else(|| missing(DOGBONE))? {
            Some((corners::cutter_from(v)?, len(DIAMETER)?))
        } else {
            None
        };
        Ok(Params {
            edges: [edge(BOTTOM)?, edge(RIGHT)?, edge(TOP)?, edge(LEFT)?],
            width: len(WIDTH)?,
            clearance: len(CLEARANCE)?,
            dogbone,
            undercut: len(UNDERCUT)?,
        })
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if ctx.selection.is_empty() {
            return Err(Unavailable::NoSelection);
        }
        if !has_rect(ctx.data, ctx.selection) {
            return Err(Unavailable::Needs(DESCRIPTOR.needs));
        }
        match reshape_refusal(ctx.data, ctx.selection) {
            Some(why) => Err(Unavailable::Refused(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        let (dog, notes) = match &p.dogbone {
            Some((from, typed)) => {
                let op = corners::operation_dia(ctx.data, ctx.selection);
                match corners::diameter(ctx.data, from, *typed, op) {
                    (dia, false) => (Some(dia), vec![]),
                    (dia, true) => (
                        Some(dia),
                        vec![ToolNote::warning(
                            NO_CUTTER,
                            tr_f(
                                "Not in an operation with a cutter yet: using {d} mm.",
                                &[("d", &dia)],
                            ),
                        )],
                    ),
                }
            }
            None => (None, vec![]),
        };
        let mut planned = edits(ctx, p, dog);
        planned.notes.extend(notes);
        planned
    }
}

/// True when the selection holds a closed rectangle the fingers can be cut into.
pub fn has_rect(d: &ProjectData, sel: &Selection) -> bool {
    d.loops
        .iter()
        .any(|l| sel.contains(&l.id) && shapes::is_rect(l) && l.closed())
}

/// The fingers of `p` cut into every selected rectangle, as deep as the sheet it lies on is thick, the dogbones (if any) for a cutter of
/// `dog` mm.
fn edits(ctx: &ToolContext, p: &Params, dog: Option<f64>) -> Planned {
    let d = ctx.data;
    let rects: Vec<usize> = ids::positions(d, ctx.selection)
        .into_iter()
        .filter(|&i| shapes::is_rect(&d.loops[i]) && d.loops[i].closed())
        .collect();
    if p.edges.iter().all(|e| *e == Edge::Flat) {
        return Planned::nothing(ToolNote::warning(
            ALL_FLAT,
            tr("Choose Tabs or Slots for at least one edge."),
        ));
    }
    // over the groups as well, so that ungrouping mixes up no two
    let in_groups = d.parts.iter().flat_map(|p| &p.loops);
    let mut next = (d.loops.iter().chain(in_groups))
        .filter_map(|l| l.fj.as_ref().map(|s| s.id))
        .max()
        .unwrap_or(0);
    let mut edits = vec![];
    let mut dogs = 0;
    let mut depths: Vec<f64> = vec![];
    for i in rects {
        let l = &d.loops[i];
        let depth = match ctx.thickness(&[l.id]) {
            Ok(t) => t,
            // a live array with copies on sheets of another thickness
            Err(ts) => {
                return Planned::nothing(ToolNote::warning(
                    MIXED,
                    crate::sheets::mixed_note(tr(DESCRIPTOR.title), &ts),
                ))
            }
        };
        if !depths.contains(&depth) {
            depths.push(depth);
        }
        let Some(bx) = shapes::bbox(l) else { continue };
        next += 1;
        let spec = FingerSpec {
            id: next,
            edges: p.edges.map(Edge::code),
            width: p.width,
            clearance: p.clearance,
            depth,
            dog,
            undercut: (dog.is_some() && p.undercut > 0.0).then_some(p.undercut),
        };
        let Some((mut made, n)) = joints::make_fingers(bx, &spec, l.first_operation()) else {
            return Planned::nothing(ToolNote::warning(
                NO_FIT,
                tr_f(
                    "The fingers do not fit: the rectangle must be more than twice the material thickness ({depth} mm) in both directions.",
                    &[("depth", &depth)],
                ),
            ));
        };
        dogs += n;
        // the plate itself goes on as the shape it was; what the dogbones cut off is new
        let size = |s: &LoopData| shapes::bbox(s).map_or(0.0, |b| (b[2] - b[0]) * (b[3] - b[1]));
        let plate = (0..made.len()).max_by(|a, b| size(&made[*a]).total_cmp(&size(&made[*b])));
        let Some(mut plate) = plate.map(|k| made.remove(k)) else {
            continue;
        };
        joints::number_plate(&mut plate, l, bx, [0.0, depth]);
        edits.push(PlanEdit::Replace {
            id: l.id,
            shape: LoopData {
                pts: plate.pts,
                fj: plate.fj,
                c: 1,
                cv: None,
                rc: None,
                cr: None,
                el: None,
                fillet: None,
                ..l.clone()
            },
        });
        edits.extend(made.into_iter().map(|mut shape| {
            shape.ops = l.ops.clone();
            PlanEdit::Add {
                shape,
                from: vec![l.id],
            }
        }));
    }
    let depth = crate::sheets::thickness_list(&depths);
    let made = if dogs > 0 {
        tr_nf(
            dogs as u64,
            "Fingers {t} mm deep (the thickness of the stock), with {n} dogbone.",
            "Fingers {t} mm deep (the thickness of the stock), with {n} dogbones.",
            &[("t", &depth)],
        )
    } else {
        tr_f(
            "Fingers {t} mm deep: the thickness of the stock.",
            &[("t", &depth)],
        )
    };
    Planned {
        label: Some(n_("Finger joints")),
        ..Planned::results(edits, vec![ToolNote::info(MADE, made)])
    }
}
