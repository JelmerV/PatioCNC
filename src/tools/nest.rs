//! Nest on the stock: packs the selected objects onto the active sheet to use less material, starting from the lower left corner. A
//! closed outline moves with everything inside it, and a group, a placed text and a linked feature are one thing ([`whole`]). By
//! their outlines (a part may go beside or inside another, and into a hole cut right through a part), or in rows of boxes. Parts
//! keep the gap's distance from each other, from the clamps and from the shapes that are not selected. A part that does not fit
//! stays where it is, or goes beside the sheets when a nested part takes that place; a note says so. By outlines the tool looks for
//! a tighter layout for as long as it is let ([`Layouts`]). The tool stays open after Apply, to go again.
//!
//! [`over`] nests over several sheets, and [`on_sheets`] says which ones.
use super::{
    Finish, Improve, PlanEdit, Planned, Scope, StopFlag, ToolContext, ToolDescriptor, ToolId,
    ToolNote, Typed, TypedTool, Unavailable,
};
use crate::commands::modify::Placement;
use crate::i18n::{n_, tr, tr_f, tr_n};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::nesting::Defs;
use crate::selection::Selection;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::sheets::{self, SheetView};
use crate::workflow::StepOf;
use crate::{expand, nest, parts, shapes};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;
use unit::{part_of_unit, Guests};

pub mod on_sheets;
pub mod over;
mod unit;
mod whole;
use on_sheets::{Fill, OverSheets};
use over::STAYS;
use whole::Parts;

pub const ID: ToolId = ToolId("nest");
const LABEL: &str = n_("Nest shapes");

/// Note ids: nothing to nest, no room inside the margin, nothing fits, some parts left where they were.
pub const NOTHING: &str = "nest.nothing";
pub const NO_ROOM: &str = "nest.no_room";
pub const NO_TURNING: &str = "nest.no_turning";
pub const NONE_FITS: &str = "nest.none_fits";
pub const LEFT_OUT: &str = "nest.left_out";
pub const PUT_ASIDE: &str = "nest.put_aside";
/// The copies of a live array move along with a nested shape, wherever that puts them.
pub const COPIES: &str = "nest.copies";
/// A part that did not fit holds others, so its outline may be only a border drawn around them.
pub const BORDER: &str = "nest.border";
/// Something is worked into several parts, and goes with one of them at most.
pub const SHARED: &str = "nest.shared";
/// None of the parts that did not fit would fit on an empty sheet either.
pub const TOO_LARGE: &str = "nest.too_large";
/// Holes that are cut out took no part, as it would be cut on the wrong side of its line or after the hole has come loose.
pub const HOLES_NOT_USED: &str = "nest.holes_not_used";

/// Field keys of the form.
pub const GAP: &str = "gap";
pub const MARGIN: &str = "margin";
pub const OUTLINES: &str = "outlines";
pub const HOLES: &str = "holes";
pub const TURN: &str = "turn";
pub const STEP: &str = "step";
pub const CLEAR: &str = "clear";
/// [`STEP`] choices: no turning, or turning in steps of 180, 90, 45 or 15 degrees.
pub const STEP_NONE: &str = "none";
pub const STEP_180: &str = "180";
pub const STEP_90: &str = "90";
pub const STEP_45: &str = "45";
pub const STEP_15: &str = "15";

const STEPS: &[Choice] = &[
    Choice {
        key: STEP_NONE,
        label: n_("No turning"),
        tip: Some(n_("The parts keep their orientation")),
    },
    Choice {
        key: STEP_180,
        label: n_("180°"),
        tip: Some(n_(
            "Half turns only: the grain of the wood keeps its direction in every part",
        )),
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

/// The least distance between the parts put beside the stock, mm.
const ASIDE_GAP: f64 = 10.0;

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
            "Other parts may go into a hole that is cut right through a part (a profile as deep as the stock is thick). Holes that are only pocketed or engraved are never used.",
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
        key: CLEAR,
        label: n_("Keep clear of the other shapes"),
        tip: Some(n_(
            "Parts keep the gap from shapes that are not selected. Off: they may go on top of them.",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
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
    on_sheets::SHEETS_FIELD,
    on_sheets::KEEP_FIELD,
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Nest on the stock…"),
    title: n_("Nest on the stock"),
    help: n_(
        "Packs the selected shapes onto the stock to use less material, starting from the lower left corner: by their outlines (a part may go into the space beside or inside another), or in rows of boxes, tallest first. A part moves with everything selected inside its outline; a group or a placed text moves as one part. Leave a gap at least as wide as the cutter. Parts keep the gap's distance from the clamps and from shapes that are not selected. Parts that do not fit stay where they are, or go beside the stock when their place is taken. Holes cut right through a part (a profile as deep as the stock) can take other parts.",
    ),
    needs: n_("Select the shapes to nest first"),
    palette: "pack layout",
    order: 60,
    step: StepOf::Any,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Repeat,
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
    /// Keep the gap from the shapes that are not nested.
    pub clear: bool,
    /// The sheets to fill.
    pub fill: Fill,
    /// Over several sheets: nest every group as one part.
    pub keep_groups: bool,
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
                STEP_180 => 180.0,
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
            clear: flag(CLEAR)?,
            fill: Fill::of(
                v.choice(on_sheets::SHEETS)
                    .ok_or_else(|| missing(on_sheets::SHEETS))?,
            ),
            keep_groups: flag(on_sheets::KEEP_GROUPS)?,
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
        if let Some(why) = refused(ctx, p) {
            return why;
        }
        if let Some(over) = on_sheets::over(ctx, p) {
            let mut all = OverSheets::new(ctx, p, over, &StopFlag::default());
            all.round();
            return all.planned();
        }
        let (d, on) = (ctx.data, ctx.board());
        edits(
            d,
            &on,
            &parts_on(d, ctx.selection, &on, &StopFlag::default()).unwrap_or_default(),
            p,
        )
    }

    fn search(ctx: &ToolContext, p: &Params, stop: &StopFlag) -> Option<Box<dyn Improve>> {
        if refused(ctx, p).is_some() {
            return None;
        }
        if let Some(over) = on_sheets::over(ctx, p) {
            return Some(Box::new(OverSheets::new(ctx, p, over, stop)));
        }
        if !p.outlines {
            return None;
        }
        Some(Box::new(Layouts {
            data: ctx.data.clone(),
            sheet: ctx.sheet,
            selection: ctx.selection.clone(),
            units: vec![],
            params: p.clone(),
            stop: stop.clone(),
            step: Step::Start,
        }))
    }
}

/// Why nothing is nested, whatever fits.
fn refused(ctx: &ToolContext, p: &Params) -> Option<Planned> {
    no_turning(ctx, p).or_else(|| on_sheets::locked(ctx, p))
}

/// The parts of `sel` to put on sheet `on`: one with a plug that has its place on a sheet, or that lies on a locked one, is not among them.
/// `None` once `stop` is set.
fn parts_on(d: &ProjectData, sel: &Selection, on: &SheetView, stop: &StopFlag) -> Option<Parts> {
    let (free, plugs) = over::without_plugs(d, sel);
    let mut parts = whole::parts(d, &free, &plugs, |_| on.stock.t, stop)?;
    let locked = on_sheets::leave_locked(d, &mut parts.units, &sheets::nest_locked(d));
    parts.stays.extend(locked);
    let units = &parts.units;
    parts
        .shared
        .retain(|id| units.iter().any(|u| u.contains(id)));
    Some(parts)
}

/// A tile fill or a linked inlay plug is made again from its turned sources without turning itself.
fn no_turning(ctx: &ToolContext, p: &Params) -> Option<Planned> {
    let why = crate::why::nest_turning(ctx.data, ctx.selection).filter(|_| p.angles.len() > 1)?;
    Some(Planned::nothing(ToolNote::warning(NO_TURNING, tr(why))))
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

/// What is on the stock besides `units`, as it is cut: the other shapes, grouped as they move, and the copies of live arrays and
/// the shapes of placed Parts among them. The copies of a nested shape are left out, as they go where it goes. `t`: the thickness of
/// the sheet. `only`: just these, if given. Only some of them once `stop` is set.
fn others(
    d: &ProjectData,
    t: f64,
    units: &[Vec<ObjectId>],
    only: Option<&Selection>,
    guests: Option<&Guests>,
    stop: &StopFlag,
) -> Vec<(nest::Part, bool)> {
    let nested: Selection = units.iter().flatten().copied().collect();
    let rest: Selection = d
        .loops
        .iter()
        .map(|l| l.id)
        .chain(d.instances.iter().map(|i| i.id))
        .filter(|id| !nested.contains(id) && only.is_none_or(|these| these.contains(id)))
        .collect();
    if rest.is_empty() {
        return vec![];
    }
    let unit_of: HashMap<ObjectId, usize> = super::align::units(d, &rest)
        .into_iter()
        .enumerate()
        .flat_map(|(k, u)| u.into_iter().map(move |id| (id, k)))
        .collect();
    let cut = expand::for_cutting(d);
    let mut found: BTreeMap<(usize, Option<expand::CellId>), Vec<LoopData>> = BTreeMap::new();
    for (l, from) in cut.data.loops.iter().zip(&cut.provenance) {
        if let Some(&k) = unit_of.get(&from.instance.unwrap_or(from.shape)) {
            found.entry((k, from.cell)).or_default().push(l.clone());
        }
    }
    found
        .into_values()
        .take_while(|_| !stop.load(Ordering::Relaxed))
        .map(|ls| part_of_unit(d, t, &ls, guests, None))
        .collect()
}

/// Where the units `left_out` go that are in the way of the nested ones (`taken`, boxes): in a row to the right of the sheets and
/// of everything there. The others stay where they are.
fn aside(
    d: &ProjectData,
    boxes: &[[f64; 4]],
    left_out: &[usize],
    taken: &[[f64; 4]],
    gap: f64,
) -> Vec<(usize, [f64; 2])> {
    let hit = |a: &[f64; 4], b: &[f64; 4]| {
        a[0] < b[2] + gap && b[0] < a[2] + gap && a[1] < b[3] + gap && b[1] < a[3] + gap
    };
    let gap = gap.max(ASIDE_GAP);
    let all = expand::for_cutting(d);
    let sheets = sheets::all(d).into_iter().map(|s| s.rect()[2]);
    let drawn = shapes::bbox_many(all.data.loops.iter()).map(|b| b[2]);
    let mut x = sheets.chain(drawn).fold(0.0, f64::max) + gap;
    left_out
        .iter()
        .copied()
        .filter(|&i| taken.iter().any(|t| hit(&boxes[i], t)))
        .map(|i| {
            let at = [x, 0.0];
            x += boxes[i][2] - boxes[i][0] + gap;
            (i, at)
        })
        .collect()
}

/// A unit (its index), the turn it takes and where the lower left corner of its box goes.
type Put = (usize, f64, [f64; 2]);

/// The units as they are drawn with their boxes, and the room for them.
struct Room {
    drawn: Vec<Vec<LoopData>>,
    /// How many shapes are worked into several units ([`SHARED`]).
    shared: usize,
    /// Something of the selection stays where it is ([`STAYS`]).
    stays: bool,
    /// The units as the outline nester sees them (none for rows of boxes).
    parts: Vec<nest::Part>,
    /// Whether a hole is cut out but not used ([`HOLES_NOT_USED`]).
    refused: bool,
    boxes: Vec<[f64; 4]>,
    sheet: [f64; 4],
    /// The clamps, and the shapes that are not nested: without [`Params::clear`] only those of the selection.
    clamps: Vec<nest::Part>,
    others: Vec<nest::Part>,
}

/// The box around each of `units`; none when there is nothing to nest.
fn boxes(d: &ProjectData, units: &[Vec<ObjectId>]) -> Option<Vec<[f64; 4]>> {
    let of = |u: &Vec<ObjectId>| parts::selection_bbox(d, &u.iter().copied().collect());
    let boxes: Option<Vec<[f64; 4]>> = units.iter().map(of).collect();
    boxes.filter(|b| !b.is_empty())
}

/// Why nothing is nested when there is no part to nest. `stays`: something of the selection stays where it is.
fn nothing(stays: bool) -> ToolNote {
    match stays {
        true => ToolNote::warning(STAYS, on_sheets::stays_text()),
        false => ToolNote::warning(NOTHING, tr("Nothing to nest.")),
    }
}

/// What of `sheet` is inside the margin, if there is any.
fn inside_margin(sheet: &SheetView, p: &Params) -> Option<[f64; 4]> {
    let m = p.margin.max(0.0);
    let [x0, y0, x1, y1] = sheet.rect();
    let b = [x0 + m, y0 + m, x1 - m, y1 - m];
    (b[2] > b[0] && b[3] > b[1]).then_some(b)
}

/// The clamps on `sheet`, where they are in the drawing.
fn clamps(sheet: &SheetView) -> Vec<nest::Part> {
    let (x, y) = (sheet.x, sheet.y);
    (sheet.clamps.iter())
        .map(|c| [x + c.x, y + c.y, x + c.x + c.w, y + c.y + c.h])
        .map(nest::Part::from_box)
        .collect()
}

/// The room for `units` on `on`, or why there is none.
fn room(
    d: &ProjectData,
    on: &SheetView,
    parts: &Parts,
    p: &Params,
    stop: &StopFlag,
) -> Result<Room, ToolNote> {
    let units = &parts.units;
    let (shared, stays) = (parts.shared.len(), !parts.stays.is_empty());
    // what is selected and stays is never nested over
    let only = (!p.clear).then_some(&parts.stays);
    let Some(boxes) = boxes(d, units) else {
        return Err(nothing(stays));
    };
    let Some(sheet) = inside_margin(on, p) else {
        return Err(ToolNote::warning(
            NO_ROOM,
            tr("The margin leaves no room on the stock."),
        ));
    };
    let t = on.stock.t;
    let drawn: Vec<Vec<LoopData>> = units.iter().map(|u| unit_shapes(d, u)).collect();
    let guests = p.holes.then(|| Guests::new(d, &drawn, &boxes));
    let parts: Vec<(nest::Part, bool)> = (drawn.iter().enumerate())
        .filter(|_| p.outlines)
        .take_while(|_| !stop.load(Ordering::Relaxed))
        .map(|(k, ls)| part_of_unit(d, t, ls, guests.as_ref(), Some(k)))
        .collect();
    let others = others(d, t, units, only, guests.as_ref(), stop);
    let refused = parts.iter().chain(&others).any(|(_, refused)| *refused);
    Ok(Room {
        clamps: clamps(on),
        others: others.into_iter().map(|(part, _)| part).collect(),
        parts: parts.into_iter().map(|(part, _)| part).collect(),
        refused,
        drawn,
        shared,
        stays,
        boxes,
        sheet,
    })
}

impl Room {
    /// What is on the stock already.
    fn taken(&self) -> impl Iterator<Item = &nest::Part> {
        self.clamps.iter().chain(&self.others)
    }

    /// Whether shapes that are not nested take some of the room.
    fn is_shared(&self) -> bool {
        let r = self.sheet;
        self.others
            .iter()
            .filter_map(nest::Part::bbox)
            .any(|b| b[0] < r[2] && b[2] > r[0] && b[1] < r[3] && b[3] > r[1])
    }
}

/// The placements that nest `units` on sheet `on` of `d`, and what to say about them. By outlines: the first of [`Layouts`].
fn edits(d: &ProjectData, on: &SheetView, parts: &Parts, p: &Params) -> Planned {
    let units = &parts.units;
    let room = match room(d, on, parts, p, &StopFlag::default()) {
        Ok(r) => r,
        Err(note) => return Planned::nothing(note),
    };
    if p.outlines {
        let mut search = layouts(p, &room, &StopFlag::default());
        search.round();
        return fitted(d, units, p, &room, &search.best());
    }
    let dims: Vec<(f64, f64)> = room
        .boxes
        .iter()
        .map(|b| (b[2] - b[0], b[3] - b[1]))
        .collect();
    let blocked: Vec<[f64; 4]> = room.taken().filter_map(nest::Part::bbox).collect();
    let r = nest::nest(&dims, room.sheet, p.gap, p.angles.len() > 1, &blocked);
    let puts = r
        .placed
        .iter()
        .map(|q| (q.item, if q.turned { 90.0 } else { 0.0 }, [q.x, q.y]))
        .collect();
    placed(d, units, p, &room, puts, &r.left_out)
}

/// The search for a layout of `units` by their outlines. Each part is turned and put so the lower left corner of its box lands
/// where the layout says.
fn layouts(p: &Params, room: &Room, stop: &StopFlag) -> nest::Search {
    let parts: Vec<nest::Part> = (room.parts.iter().cloned())
        .zip(&room.boxes)
        .map(|(part, b)| centred(part, *b))
        .collect();
    let blocked: Vec<nest::Part> = room.taken().cloned().collect();
    let problem = nest::Problem {
        parts: &parts,
        sheet: room.sheet,
        gap: p.gap,
        angles: &p.angles,
        blocked: &blocked,
    };
    nest::Search::new(&problem, stop.clone())
}

/// The plan of one layout by outlines.
fn fitted(
    d: &ProjectData,
    units: &[Vec<ObjectId>],
    p: &Params,
    room: &Room,
    r: &nest::Fitting,
) -> Planned {
    let puts = r
        .placed
        .iter()
        .map(|q| (q.item, q.angle, [q.x, q.y]))
        .collect();
    placed(d, units, p, room, puts, &r.left_out)
}

/// The search for a tighter layout by outlines, as the open tool runs it: on a copy of the project, all of the work in its rounds.
struct Layouts {
    data: ProjectData,
    /// The sheet to nest on.
    sheet: ObjectId,
    selection: Selection,
    /// The parts of the selection, from the first round on.
    units: Vec<Vec<ObjectId>>,
    params: Params,
    stop: StopFlag,
    step: Step,
}

enum Step {
    Start,
    Search(Room, Box<nest::Search>),
    /// There is nothing to look for.
    Refused(ToolNote),
}

impl Improve for Layouts {
    fn round(&mut self) -> bool {
        if matches!(self.step, Step::Start) {
            let (d, p) = (&self.data, &self.params);
            let sheet = sheets::or_first(d, self.sheet);
            let Some(parts) = parts_on(d, &self.selection, &sheet, &self.stop) else {
                return true;
            };
            let room = room(d, &sheet, &parts, p, &self.stop);
            if self.stop.load(Ordering::Relaxed) {
                // it may have only some of them
                return true;
            }
            self.units = parts.units;
            self.step = match room {
                Ok(room) => {
                    let search = Box::new(layouts(p, &room, &self.stop));
                    Step::Search(room, search)
                }
                Err(note) => Step::Refused(note),
            };
        }
        match &mut self.step {
            Step::Search(_, search) => search.round(),
            _ => true,
        }
    }

    fn planned(&self) -> Planned {
        match &self.step {
            Step::Search(room, search) => {
                fitted(&self.data, &self.units, &self.params, room, &search.best())
            }
            Step::Refused(note) => Planned::nothing(note.clone()),
            Step::Start => Planned::keep(vec![], vec![]),
        }
    }

    fn done(&self) -> bool {
        match &self.step {
            Step::Search(_, search) => search.done(),
            Step::Refused(_) => true,
            Step::Start => false,
        }
    }

    fn only_one(&self) -> bool {
        match &self.step {
            Step::Search(_, search) => search.only_one(),
            Step::Refused(_) => true,
            Step::Start => false,
        }
    }

    fn status(&self) -> Option<String> {
        match &self.step {
            Step::Search(_, search) if search.used() > 0.0 => Some(tr_f(
                "Uses {p} % of the room on the stock.",
                &[("p", &format!("{:.1}", search.used() * 100.0))],
            )),
            _ => None,
        }
    }
}

/// Whether a live array repeats something of `units`, whose shapes are `drawn`.
fn copies_follow(d: &ProjectData, units: &[Vec<ObjectId>], drawn: &[Vec<LoopData>]) -> bool {
    d.arrays.iter().any(|a| {
        a.cols.saturating_mul(a.rows) > 1
            && (drawn.iter().flatten().any(|l| l.arr == Some(a.id))
                || (d.instances.iter())
                    .any(|i| i.arr == Some(a.id) && units.iter().any(|u| u.contains(&i.id))))
    })
}

fn copies_note() -> &'static str {
    tr("The copies of a live array move along with their shape and are not kept clear of anything: flatten the array first to nest them too.")
}

fn holes_not_used() -> &'static str {
    tr("No parts go into some of the holes: they would be cut on the wrong side of their line, or after the hole has come loose. Cut the holes and the parts with the same outside profile.")
}

/// What to do when one of the parts that did not fit, `left_out`, holds others.
fn border_note<'a>(
    d: &ProjectData,
    left_out: impl IntoIterator<Item = &'a Vec<LoopData>>,
) -> Option<ToolNote> {
    let mut parts = left_out.into_iter();
    let border = parts.any(|ls| whole::has_border(d, ls));
    border.then(|| ToolNote::info(
        BORDER,
        tr("An outline takes everything inside it along as one part, and one like that did not fit. If it is only a border around the parts, leave it out of the selection."),
    ))
}

/// Says that the parts that did not fit, `left_out`, are all larger than any sheet, however they may turn: more sheets would not help.
fn too_large_note<'a>(
    d: &ProjectData,
    p: &Params,
    left_out: impl IntoIterator<Item = &'a Vec<LoopData>>,
) -> Option<ToolNote> {
    let all = sheets::all(d);
    let rooms: Vec<[f64; 2]> = (all.iter())
        .filter_map(|s| inside_margin(s, p))
        .map(|b| [b[2] - b[0] + 1e-6, b[3] - b[1] + 1e-6])
        .collect();
    let fits = |points: &[[f64; 2]], angle: f64| {
        let (sin, cos) = angle.to_radians().sin_cos();
        let long = |x: f64, y: f64| {
            let at = points.iter().map(|q| q[0] * x + q[1] * y);
            let none = (f64::INFINITY, f64::NEG_INFINITY);
            let (from, to) = at.fold(none, |(a, b), v| (a.min(v), b.max(v)));
            to - from
        };
        let size = [long(cos, -sin), long(sin, cos)];
        rooms.iter().any(|r| size[0] <= r[0] && size[1] <= r[1])
    };
    let mut left_out = left_out.into_iter().peekable();
    left_out.peek()?;
    let large = left_out.all(|ls| {
        let points: Vec<[f64; 2]> = ls.iter().flat_map(shapes::points).collect();
        !p.angles.iter().any(|a| fits(&points, *a))
    });
    large.then(|| {
        ToolNote::info(
            TOO_LARGE,
            tr("What did not fit is larger than a sheet inside its margin: more sheets would not help."),
        )
    })
}

fn shared_note(n: usize) -> Option<ToolNote> {
    let text = || {
        tr_n(
            n as u64,
            "{n} shape is worked into several parts, such as a groove across two or a pocket around them. It goes with one of them at most: to keep those parts together, nest them as one group.",
            "{n} shapes are worked into several parts, such as a groove across two or a pocket around them. Each goes with one of them at most: to keep those parts together, nest them as one group.",
        )
    };
    (n > 0).then(|| ToolNote::warning(SHARED, text()))
}

fn left_note(n: u64) -> String {
    tr_n(
        n,
        "{n} shape did not fit and was left where it was: allow turning, or use a smaller gap or margin.",
        "{n} shapes did not fit and were left where they were: allow turning, or use a smaller gap or margin.",
    )
}

/// The plan that puts the units where `puts` says, with what to say about those `left_out`.
fn placed(
    d: &ProjectData,
    units: &[Vec<ObjectId>],
    p: &Params,
    room: &Room,
    puts: Vec<Put>,
    left_out: &[usize],
) -> Planned {
    let boxes = &room.boxes;
    let holes_note = (room.refused).then(|| ToolNote::warning(HOLES_NOT_USED, holes_not_used()));
    if puts.is_empty() {
        let why = if p.clear && room.is_shared() {
            tr("None of the shapes fits beside what is on the stock already. Turn off “Keep clear of the other shapes” to ignore the shapes that are not selected, or try a smaller gap or margin.")
        } else {
            tr("None of the shapes fits on the stock. Try a smaller gap or margin, or allow turning.")
        };
        let mut none = Planned::nothing(ToolNote::warning(NONE_FITS, why));
        none.notes.extend(holes_note);
        let left = || left_out.iter().map(|k| &room.drawn[*k]);
        none.notes.extend(border_note(d, left()));
        none.notes.extend(too_large_note(d, p, left()));
        return none;
    }
    let place = |item: usize, angle: f64, at: [f64; 2]| Placement {
        unit: units[item].iter().copied().collect(),
        bbox: boxes[item],
        angle,
        at,
    };
    let mut moves: Vec<Placement> = puts
        .into_iter()
        .map(|(item, angle, at)| place(item, angle, at))
        .collect();
    let mut notes = vec![];
    if copies_follow(d, units, &room.drawn) {
        notes.push(ToolNote::warning(COPIES, copies_note()));
    }
    notes.extend(holes_note);
    notes.extend(room.stays.then(on_sheets::stays_note));
    notes.extend(shared_note(room.shared));
    notes.extend(border_note(d, left_out.iter().map(|k| &room.drawn[*k])));
    if !left_out.is_empty() {
        let mut nested = d.clone();
        crate::commands::modify::place(&mut nested, &moves);
        let taken: Vec<[f64; 4]> = moves
            .iter()
            .filter_map(|m| parts::selection_bbox(&nested, &m.unit))
            .collect();
        let aside = aside(&nested, boxes, left_out, &taken, p.gap.max(0.0));
        let (put, stay) = (aside.len() as u64, (left_out.len() - aside.len()) as u64);
        moves.extend(aside.into_iter().map(|(i, at)| place(i, 0.0, at)));
        if stay > 0 {
            notes.push(ToolNote::warning(LEFT_OUT, left_note(stay)));
        }
        if put > 0 {
            notes.push(ToolNote::warning(
                PUT_ASIDE,
                tr_n(
                    put,
                    "{n} shape did not fit and goes beside the stock, as a nested shape takes its place.",
                    "{n} shapes did not fit and go beside the stock, as nested shapes take their places.",
                ),
            ));
        }
        notes.extend(too_large_note(
            d,
            p,
            left_out.iter().map(|k| &room.drawn[*k]),
        ));
    }
    let edits = moves.into_iter().map(PlanEdit::Place).collect();
    Planned {
        label: Some(LABEL),
        ..Planned::keep(edits, notes)
    }
}
