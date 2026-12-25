//! Align: moves the selection to an edge or the centre of the stock, lines the selected objects up with each other, or spreads
//! them with equal gaps. A placed text, a linked feature and a group move as one object, and a linked result goes with its
//! selected sources ([`units`]). The GUI offers it as a row of buttons under the palette rather than a window: each button
//! commits one plan with its values.
use super::{
    Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId, ToolNote, Typed,
    TypedTool, Unavailable,
};
use crate::i18n::{n_, tr};
use crate::ids::ObjectId;
use crate::model::ProjectData;
use crate::parts::selection_bbox;
use crate::selection::Selection;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("align");

/// Note ids: aligning to each other needs two objects, distributing three.
pub const NEEDS_TWO: &str = "align.needs_two";
pub const NEEDS_THREE: &str = "align.needs_three";

/// Field keys of the form.
pub const TO: &str = "to";
pub const HOW: &str = "how";
/// [`TO`] choices.
pub const STOCK: &str = "stock";
pub const EACH_OTHER: &str = "each_other";
/// [`HOW`] choices: an edge or centre line, both centres, or equal gaps (which ignores [`TO`]).
pub const LEFT: &str = "left";
pub const CENTER_X: &str = "center_x";
pub const RIGHT: &str = "right";
pub const TOP: &str = "top";
pub const CENTER_Y: &str = "center_y";
pub const BOTTOM: &str = "bottom";
pub const CENTER: &str = "center";
pub const SPREAD_X: &str = "spread_x";
pub const SPREAD_Y: &str = "spread_y";

const TOS: &[Choice] = &[
    Choice {
        key: STOCK,
        label: n_("To the stock"),
        tip: None,
    },
    Choice {
        key: EACH_OTHER,
        label: n_("To each other"),
        tip: None,
    },
];

const HOWS: &[Choice] = &[
    Choice {
        key: LEFT,
        label: n_("Left edges"),
        tip: None,
    },
    Choice {
        key: CENTER_X,
        label: n_("Centre horizontally"),
        tip: None,
    },
    Choice {
        key: RIGHT,
        label: n_("Right edges"),
        tip: None,
    },
    Choice {
        key: TOP,
        label: n_("Top edges"),
        tip: None,
    },
    Choice {
        key: CENTER_Y,
        label: n_("Centre vertically"),
        tip: None,
    },
    Choice {
        key: BOTTOM,
        label: n_("Bottom edges"),
        tip: None,
    },
    Choice {
        key: CENTER,
        label: n_("Centre"),
        tip: None,
    },
    Choice {
        key: SPREAD_X,
        label: n_("Distribute left to right"),
        tip: None,
    },
    Choice {
        key: SPREAD_Y,
        label: n_("Distribute bottom to top"),
        tip: None,
    },
];

const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: TO,
        label: n_("Align"),
        tip: None,
        kind: FieldKind::Choice(TOS),
        default: DefaultValue::Choice(STOCK),
        when: When::Always,
    },
    FieldSpec {
        key: HOW,
        label: n_("How"),
        tip: None,
        kind: FieldKind::Choice(HOWS),
        default: DefaultValue::Choice(CENTER),
        when: When::Always,
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Align…"),
    title: n_("Align"),
    help: n_("Align the selection to the stock or to each other, or distribute shapes evenly"),
    needs: n_("Select a shape first"),
    palette: "centre distribute",
    order: 20,
    step: StepOf::Any,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Repeat,
    apply: n_("Apply"),
    scope: Scope::Selection,
    points: false,
    button: Some(n_(
        "Align the selection to the stock or to each other, or distribute shapes evenly",
    )),
};

/// Typed parameters: to the stock or to each other (`each`), and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub each: bool,
    pub how: &'static str,
}

pub struct Align;

pub static ALIGN: Typed<Align> = Typed::new();

impl TypedTool for Align {
    type Params = Params;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        Ok(Params {
            each: v.choice(TO).ok_or_else(|| missing(TO))? == EACH_OTHER,
            how: v.choice(HOW).ok_or_else(|| missing(HOW))?,
        })
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if ctx.selection.is_empty() {
            return Err(Unavailable::NoSelection);
        }
        if crate::document::sel_locked_in(ctx.data, ctx.selection) {
            return Err(Unavailable::Needs(crate::why::LOCKED));
        }
        match crate::why::group_shape(ctx.data, ctx.selection) {
            Some(why) => Err(Unavailable::Needs(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        edits(ctx.data, ctx.selection, p.each, p.how, ctx.board().rect())
    }
}

/// The selection as things that move as one: a placed text, a linked feature and a group are single things (their parts keep
/// their places), a linked result goes with its selected sources (`selection::join_linked`), anything else is one object per
/// entry. Shapes and placed Part instances count; other ids are ignored.
pub fn units(d: &ProjectData, sel: &Selection) -> Vec<Vec<ObjectId>> {
    let mut out: Vec<Vec<ObjectId>> = Vec::new();
    let mut seen = Selection::new();
    for id in sel
        .iter()
        .copied()
        .filter(|&id| d.loops.iter().any(|l| l.id == id) || d.instances.iter().any(|i| i.id == id))
    {
        if seen.contains(&id) {
            continue;
        }
        let u = crate::selection::unit_of(d, &[id]);
        seen.extend(u.iter().copied());
        out.push(u);
    }
    crate::selection::join_linked(d, out)
}

/// The moves for aligning `sel` (see the module comment), to the sheet `board` (its rectangle in the drawing) or to each other; a note
/// instead when there are too few objects.
fn edits(d: &ProjectData, sel: &Selection, each: bool, how: &str, board: [f64; 4]) -> Planned {
    let units = units(d, sel);
    let spread = matches!(how, SPREAD_X | SPREAD_Y);
    if (each || spread) && units.len() < 2 {
        return Planned::nothing(ToolNote::warning(
            NEEDS_TWO,
            tr("Select two or more objects to align to each other"),
        ));
    }
    if spread && units.len() < 3 {
        return Planned::nothing(ToolNote::warning(
            NEEDS_THREE,
            tr("Select three or more objects to distribute"),
        ));
    }
    let Some(b) = selection_bbox(d, sel) else {
        return Planned::keep(vec![], vec![]);
    };
    let ubox = |u: &[ObjectId]| selection_bbox(d, &u.iter().copied().collect());
    let mut moves: Vec<(Selection, f64, f64)> = vec![];
    if spread {
        // equal gaps between the objects, keeping the outermost two where they are
        let horiz = how == SPREAD_X;
        let ax = |bb: [f64; 4]| {
            if horiz {
                (bb[0], bb[2])
            } else {
                (bb[1], bb[3])
            }
        };
        let mut items: Vec<(usize, f64, f64)> = units
            .iter()
            .enumerate()
            .filter_map(|(n, u)| {
                ubox(u).map(|bb| {
                    let (lo, hi) = ax(bb);
                    (n, lo, hi)
                })
            })
            .collect();
        items.sort_by(|p, q| (p.1 + p.2).total_cmp(&(q.1 + q.2)));
        let (lo, hi) = ax(b);
        let total: f64 = items.iter().map(|t| t.2 - t.1).sum();
        let gap = (hi - lo - total) / (items.len().max(2) - 1) as f64;
        let mut pos = lo;
        for (n, l0, l1) in items {
            let delta = pos - l0;
            let set: Selection = units[n].iter().copied().collect();
            moves.push(if horiz {
                (set, delta, 0.0)
            } else {
                (set, 0.0, delta)
            });
            pos += (l1 - l0) + gap;
        }
    } else if !each {
        // to the stock: the selection moves as one
        let [x0, y0, x1, y1] = board;
        let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        let dx = match how {
            LEFT => x0 - b[0],
            CENTER_X | CENTER => (x0 + x1) / 2.0 - cx,
            RIGHT => x1 - b[2],
            _ => 0.0,
        };
        let dy = match how {
            TOP => y1 - b[3],
            CENTER_Y | CENTER => (y0 + y1) / 2.0 - cy,
            BOTTOM => y0 - b[1],
            _ => 0.0,
        };
        for u in &units {
            moves.push((u.iter().copied().collect(), dx, dy));
        }
    } else {
        for u in &units {
            let Some(lb) = ubox(u) else { continue };
            let dx = match how {
                LEFT => b[0] - lb[0],
                CENTER_X | CENTER => (b[0] + b[2]) / 2.0 - (lb[0] + lb[2]) / 2.0,
                RIGHT => b[2] - lb[2],
                _ => 0.0,
            };
            let dy = match how {
                TOP => b[3] - lb[3],
                CENTER_Y | CENTER => (b[1] + b[3]) / 2.0 - (lb[1] + lb[3]) / 2.0,
                BOTTOM => b[1] - lb[1],
                _ => 0.0,
            };
            moves.push((u.iter().copied().collect(), dx, dy));
        }
    }
    let edits = moves
        .into_iter()
        .map(|(ids, dx, dy)| PlanEdit::Move { ids, dx, dy })
        .collect();
    Planned::keep(edits, vec![])
}
