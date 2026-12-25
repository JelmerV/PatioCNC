//! Box: the plates of a finger-jointed box (`joints::box_panels`), laid out ready to cut to the right of the drawing, in rows
//! no wider than the stock ([`edits`]). The sizes are outside sizes and the material is the stock's thickness. The plates go
//! on the layer new shapes go on and become the selection; with *Create the outside cut* one Outside operation goes round
//! every plate, [`CUT_BELOW`] deeper than the material so they come free. It works on nothing selected: OK adds the box and
//! closes the window.
use super::corners::{self, CutterFrom};
use super::{
    Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId, ToolNote, Typed,
    TypedTool, Unavailable,
};
use crate::i18n::{n_, tr, tr_f};
use crate::joints::{self, BoxSpec, Relief};
use crate::model::{LoopData, ProjectData};
use crate::opkind::OpKind;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::shapes;
use crate::sheets::{self, Places};
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("box");

/// How far the outside cut goes below the material, mm, so the plates come free.
pub const CUT_BELOW: f64 = 0.2;

/// Note ids: the box cannot be made (the reason is `joints::box_panels`'), nothing to add, what is added, the outside cut
/// that goes round the plates or why there is none, the cutter's size typed in for want of one.
pub const NO_BOX: &str = "box.no_box";
pub const NOTHING: &str = "box.nothing";
pub const PLATES: &str = "box.plates";
/// The plates lie beside the sheets, for want of room on the active one.
pub const BESIDE: &str = "box.beside";
pub const CUT_MADE: &str = "box.cut";
pub const NO_CUT_TOOL: &str = "box.no_cut_tool";
pub const NO_CUTTER: &str = "box.no_cutter";

/// Field keys of the form (the relief and cutter keys are Fillet and chamfer's).
pub const WIDTH: &str = "width";
pub const DEPTH: &str = "depth";
pub const HEIGHT: &str = "height";
pub const FINGER: &str = "finger";
pub const CLEARANCE: &str = "clearance";
pub const DIV_W: &str = "div_w";
pub const DIV_D: &str = "div_d";
pub const LID: &str = "lid";
pub const DOGBONE: &str = "dogbone";
pub const CUT: &str = "cut";
pub const FOLLOW: &str = "follow";
pub use super::corners::{CUTTER, DIAMETER, RELIEF, TOOL};

/// [`CUTTER`] choices: the keys of Fillet and chamfer's, but nothing is selected, so "Operation" is the cutter a new operation
/// starts with.
const CUTTERS: &[Choice] = &[
    Choice {
        key: corners::FROM_OPERATION,
        label: n_("Operation"),
        tip: Some(n_(
            "The cutter a new operation starts with: the last operation's tool, else the first cutter of the list",
        )),
    },
    Choice {
        key: corners::FROM_TOOL,
        label: n_("Tool"),
        tip: Some(n_("The diameter of one of the project's tools")),
    },
    Choice {
        key: corners::FROM_SIZE,
        label: n_("Size"),
        tip: Some(n_("A diameter you type")),
    },
];

const fn size(key: &'static str, label: &'static str, tip: &'static str, v: f64) -> FieldSpec {
    FieldSpec {
        key,
        label,
        tip: Some(tip),
        kind: FieldKind::Length {
            min: 1.0,
            max: 2000.0,
            speed: 1.0,
            decimals: 1,
        },
        default: DefaultValue::Length(v),
        when: When::Always,
    }
}

const fn dividers(key: &'static str, label: &'static str, tip: &'static str) -> FieldSpec {
    FieldSpec {
        key,
        label,
        tip: Some(tip),
        kind: FieldKind::Count { min: 0, max: 10 },
        default: DefaultValue::Count(0),
        when: When::Always,
    }
}

const DOG: When = When::Flag {
    key: DOGBONE,
    is: true,
};

pub(crate) const FIELDS: &[FieldSpec] = &[
    size(WIDTH, n_("Width"), n_("Outside size, left to right"), 120.0),
    size(DEPTH, n_("Depth"), n_("Outside size, front to back"), 80.0),
    size(HEIGHT, n_("Height"), n_("Outside size, bottom to top"), 50.0),
    FieldSpec {
        key: FINGER,
        label: n_("Finger width"),
        tip: Some(n_(
            "Width of each finger; the count is rounded to fit the edge",
        )),
        kind: FieldKind::Length {
            min: 0.5,
            max: 500.0,
            speed: 0.05,
            decimals: 2,
        },
        default: DefaultValue::Length(10.0),
        when: When::Always,
    },
    FieldSpec {
        key: CLEARANCE,
        label: n_("Clearance"),
        tip: Some(n_(
            "Room added to each slot so the plates go together; 0 is a press fit",
        )),
        kind: FieldKind::Length {
            min: 0.0,
            max: 2.0,
            speed: 0.05,
            decimals: 2,
        },
        default: DefaultValue::Length(0.05),
        when: When::Always,
    },
    dividers(
        DIV_W,
        n_("Width dividers"),
        n_("How many plates parallel to the left and right plates, splitting the width"),
    ),
    dividers(
        DIV_D,
        n_("Depth dividers"),
        n_("How many plates parallel to the front and back plates, splitting the depth; where they cross the others each is slotted halfway"),
    ),
    FieldSpec {
        key: LID,
        label: n_("Lid (a top plate)"),
        tip: Some(n_("Without it the box is open at the top")),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(false),
        when: When::Always,
    },
    FieldSpec {
        key: DOGBONE,
        label: n_("Dogbones in the slots"),
        tip: Some(n_(
            "A small round relief in each inside corner so a round cutter leaves room for the square corners",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(false),
        when: When::Always,
    },
    FieldSpec {
        key: RELIEF,
        label: n_("Relief"),
        tip: None,
        kind: FieldKind::Choice(corners::RELIEFS),
        default: DefaultValue::Choice(corners::DIAGONAL),
        when: DOG,
    },
    FieldSpec {
        key: CUTTER,
        label: n_("Cutter"),
        tip: None,
        kind: FieldKind::Choice(CUTTERS),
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
            "Also used when the project has no cutter yet, or no tool is chosen",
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
        key: FOLLOW,
        label: n_("Follow the stock's thickness"),
        tip: Some(n_(
            "When the stock's thickness changes, the box is made again for it, each plate where it stands. Off: the box stays as it was made.",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
    },
    FieldSpec {
        key: CUT,
        label: n_("Create the outside cut"),
        tip: Some(n_(
            "Adds an operation that cuts round the outside of every plate, right through the material. Choose its tool and tabs in the project panel.",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Box with finger joints…"),
    title: n_("Box"),
    help: n_(
        "Adds the plates of a box with finger joints to the drawing, side by side, ready to cut. The sizes are the outside sizes. The material thickness is the stock's. Fingers alternate from plate to plate; each corner belongs to one plate.",
    ),
    needs: n_("Add the box to the drawing"),
    palette: "joinery plates",
    order: 80,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Once,
    apply: n_("OK"),
    scope: Scope::Adds,
    points: false,
    button: None,
};

/// Typed parameters: the box (its thickness is the stock's, filled in when planned), its reliefs and the outside cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub w: f64,
    pub d: f64,
    pub h: f64,
    pub finger: f64,
    pub clearance: f64,
    pub lid: bool,
    pub div_w: usize,
    pub div_d: usize,
    /// The reliefs' style, cutter and typed diameter (the cutter's fallback), when the slots get them.
    pub dogbone: Option<(Relief, CutterFrom, f64)>,
    pub cut: bool,
    /// The box is made again when the stock's thickness changes (Ext 5h, O2).
    pub follow: bool,
    /// The form's values as the box's record saves them (Ext 5h).
    pub saved: crate::model::SavedSettings,
}

pub struct Boxes;

pub static BOX: Typed<Boxes> = Typed::new();

impl TypedTool for Boxes {
    type Params = Params;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        let len = |k: &str| v.length(k).ok_or_else(|| missing(k));
        let flag = |k: &str| v.flag(k).ok_or_else(|| missing(k));
        let count = |k: &str| match v.get(k) {
            Some(crate::settings::FieldValue::Count(n)) => Ok((*n).max(0) as usize),
            _ => Err(missing(k)),
        };
        let dogbone = if flag(DOGBONE)? {
            let relief = match v.choice(RELIEF).ok_or_else(|| missing(RELIEF))? {
                corners::TBONE => Relief::TBone,
                _ => Relief::Dogbone,
            };
            Some((relief, corners::cutter_from(v)?, len(DIAMETER)?))
        } else {
            None
        };
        Ok(Params {
            w: len(WIDTH)?,
            d: len(DEPTH)?,
            h: len(HEIGHT)?,
            finger: len(FINGER)?,
            clearance: len(CLEARANCE)?,
            lid: flag(LID)?,
            div_w: count(DIV_W)?,
            div_d: count(DIV_D)?,
            dogbone,
            cut: flag(CUT)?,
            follow: flag(FOLLOW)?,
            saved: v.saved(),
        })
    }

    fn available(_: &ToolContext) -> Result<(), Unavailable> {
        Ok(())
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        let d = ctx.data;
        let mut notes = vec![];
        let dogbone = p.dogbone.as_ref().map(|(relief, from, typed)| {
            let (dia, stood_in) = cutter(d, from, *typed);
            if stood_in {
                notes.push(ToolNote::warning(
                    NO_CUTTER,
                    tr_f(
                        "The project has no cutter yet: using {d} mm.",
                        &[("d", &dia)],
                    ),
                ));
            }
            (dia, *relief)
        });
        let mut planned = edits(ctx, p, dogbone);
        planned.notes.extend(notes);
        planned
    }
}

/// Where the plates go: right of what is drawn on the active sheet, from its corner when there is nothing.
fn origin(ctx: &ToolContext) -> [f64; 2] {
    let (d, board) = (ctx.data, ctx.board());
    let places = Places::new(d);
    let k = sheets::index_of(d, board.id);
    let here =
        |l: &&LoopData| !sheets::several(d) || shapes::bbox(l).is_some_and(|b| places.of(b) == k);
    shapes::bbox_many(d.loops.iter().filter(here))
        .map(|b| [b[2] + 10.0, b[1]])
        .unwrap_or([board.x, board.y])
}

/// The plates of box `p` for the thickness of the active sheet, laid out there to the right of the drawing (in rows no wider than the
/// sheet), their reliefs for a cutter (`dogbone`: diameter and style), and the outside cut. With several sheets, when a plate would reach
/// another one or lie on none, they all go beside the sheets, where nothing is cut, with a note.
fn edits(ctx: &ToolContext, p: &Params, dogbone: Option<(f64, Relief)>) -> Planned {
    let (d, stock) = (ctx.data, ctx.board().stock);
    let t = stock.t;
    let spec = spec_of(p, t);
    let panels = match joints::box_panels(spec) {
        Ok(panels) => panels,
        Err(why) => return Planned::nothing(ToolNote::warning(NO_BOX, why)),
    };
    let max_w = if stock.w > 0.0 {
        stock.w.max(p.w.max(p.d) + 1.0)
    } else {
        600.0
    };
    let gap = gap(dogbone);
    let at = joints::layout(&panels, gap, max_w);
    let from = |origin: [f64; 2]| {
        let placed: Vec<[f64; 2]> = (at.iter())
            .map(|o| [o[0] + origin[0], o[1] + origin[1]])
            .collect();
        plates(&panels, dogbone, &placed)
    };
    let (mut upright, mut dogs) = from(origin(ctx));
    let board = ctx.board().id;
    let places = Places::new(d);
    let off = |l: &LoopData| {
        sheets::several(d)
            && shapes::bbox(l).and_then(|b| places.of(b)) != sheets::index_of(d, board)
    };
    let beside = sheets::meets_another(d, board, upright.iter().flatten())
        || upright.iter().flatten().any(off);
    if beside {
        (upright, dogs) = from(sheets::beside_all(d));
    }
    let mut made: Vec<LoopData> = vec![];
    // the record names each plate's shapes by their place among the added shapes (`PlanEdit::Record`)
    let mut refs: Vec<crate::model::PlateRef> = vec![];
    for (k, shapes_k) in upright.into_iter().enumerate() {
        let mut ids = vec![];
        for l in shapes_k {
            ids.push(crate::tools::added_handle(made.len()));
            made.push(l);
        }
        if let Some((outline, holes)) = ids.split_first() {
            refs.push(crate::model::PlateRef {
                panel: k,
                outline: *outline,
                holes: holes.to_vec(),
            });
        }
    }
    if made.is_empty() {
        return Planned::nothing(ToolNote::warning(NOTHING, tr("Nothing to add.")));
    }
    crate::document::stamp_layer_in(d, &mut made);
    let n = panels.len();
    let plates = match dogbone {
        _ if dogs == 0 => tr_f(
            "{n} plates of material {t} mm thick (the stock).",
            &[("n", &n), ("t", &t)],
        ),
        Some((_, Relief::TBone)) => tr_f(
            "{n} plates of material {t} mm thick (the stock), with {dogs} T-bones.",
            &[("n", &n), ("t", &t), ("dogs", &dogs)],
        ),
        _ => tr_f(
            "{n} plates of material {t} mm thick (the stock), with {dogs} dogbones.",
            &[("n", &n), ("t", &t), ("dogs", &dogs)],
        ),
    };
    let mut notes = vec![ToolNote::info(PLATES, plates)];
    if beside {
        notes.push(ToolNote::warning(
            BESIDE,
            tr("There is no room for them on the sheet: they lie beside the sheets, where nothing is cut, until you put them on one."),
        ));
    }
    let mut edits: Vec<PlanEdit> = made
        .into_iter()
        .map(|shape| PlanEdit::Add {
            shape,
            from: vec![],
        })
        .collect();
    edits.push(PlanEdit::Record {
        name: tr("Box").to_string(),
        record: crate::model::Generated::Box(crate::model::BoxRecord {
            v: crate::model::generated::V1,
            settings: p.saved.clone(),
            plates: refs,
            cut: None,
            follow: p.follow,
            t,
            dia: dogbone.map(|(dia, _)| dia),
        }),
    });
    if p.cut {
        if shapes::tool_missing(d, OpKind::Outside).is_some() {
            notes.push(ToolNote::warning(
                NO_CUT_TOOL,
                tr("No outside cut: the tool list has only pens."),
            ));
        } else {
            let depth = t + CUT_BELOW;
            edits.push(PlanEdit::OutsideCut { depth });
            notes.push(ToolNote::info(
                CUT_MADE,
                tr_f(
                    "An outside cut {depth} mm deep goes round every plate.",
                    &[("depth", &((depth * 1000.0).round() / 1000.0))],
                ),
            ));
        }
    }
    Planned {
        label: Some(n_("Add box")),
        ..Planned::results(edits, notes)
    }
}

/// The room between two plates, mm: for the cutter, the dogbone reliefs (`dogbone`: the cutter's diameter and the style) and
/// a strip of stock. With the plates 6 mm apart two cuts side by side left a sliver, and the holding tabs had nothing to
/// hold to.
pub(crate) fn gap(dogbone: Option<(f64, Relief)>) -> f64 {
    12.0_f64.max(dogbone.map_or(0.0, |(dia, _)| dia * 4.0))
}

/// The box of `p` for material `t` mm thick.
pub(crate) fn spec_of(p: &Params, t: f64) -> BoxSpec {
    BoxSpec {
        w: p.w,
        d: p.d,
        h: p.h,
        t,
        finger: p.finger,
        clearance: p.clearance,
        lid: p.lid,
        div_w: p.div_w,
        div_d: p.div_d,
    }
}

/// The diameter of the reliefs' cutter for `from` in `d` (`typed` when there is none), and whether the typed one stood in.
pub(crate) fn cutter(d: &ProjectData, from: &CutterFrom, typed: f64) -> (f64, bool) {
    corners::diameter(d, from, typed, corners::new_operation_dia(d))
}

/// The shapes of each of `panels` placed with its lower left corner at `at[k]` (the origin when `at` is shorter): the outline
/// first, then the slots through it, with reliefs for a cutter (`dogbone`: diameter and style); and the number of reliefs.
/// Shared by the Box tool and the box generator (`generators::boxes`), so a box made again matches the one made.
pub(crate) fn plates(
    panels: &[joints::Panel],
    dogbone: Option<(f64, Relief)>,
    at: &[[f64; 2]],
) -> (Vec<Vec<LoopData>>, usize) {
    let mut out = Vec::with_capacity(panels.len());
    let mut dogs = 0;
    for (k, panel) in panels.iter().enumerate() {
        let o = at.get(k).copied().unwrap_or([0.0, 0.0]);
        let mv = |pts: &[[f64; 2]]| -> Vec<[f64; 2]> {
            pts.iter().map(|q| [q[0] + o[0], q[1] + o[1]]).collect()
        };
        let Some(outline) = shapes::new_poly(&mv(&panel.outline), true, None) else {
            out.push(Vec::new());
            continue;
        };
        // the slots for divider tabs are holes: shapes inside the plate
        let mut loops = vec![outline];
        loops.extend(
            panel
                .holes
                .iter()
                .filter_map(|h| shapes::new_poly(&mv(h), true, None)),
        );
        let refs: Vec<&LoopData> = loops.iter().collect();
        match dogbone
            .and_then(|(dia, style)| joints::reliefs(&refs, dia, joints::Cut::Outside, None, style))
        {
            Some((ls, n)) => {
                dogs += n;
                out.push(ls);
            }
            None => out.push(loops),
        }
    }
    (out, dogs)
}
