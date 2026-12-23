//! Nest on the stock: packs the selected objects onto the stock to use less material, starting from the lower left corner. A
//! group, a placed text, a linked feature and a placed Part move as one part ([`super::align::units`]). By their outlines
//! (a part may go beside or inside another, and into a hole cut right through a part), or in rows of boxes. Parts keep the
//! gap's distance from each other, from the clamps and from the shapes that are not selected. A part that
//! does not fit stays where it is, or goes beside the stock when a nested part takes that place; a note says so. By outlines the
//! tool looks for a tighter layout for as long as it is let ([`Layouts`]). The window stays open after Apply, to go again.
use super::{
    Finish, Improve, PlanEdit, Planned, Scope, StopFlag, ToolContext, ToolDescriptor, ToolId,
    ToolNote, Typed, TypedTool, Unavailable,
};
use crate::commands::modify::Placement;
use crate::i18n::{n_, tr, tr_f, tr_n};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, ProjectData};
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::settings::{Choice, DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::workflow::StepOf;
use crate::{clip, expand, nest, parts, shapes};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const ID: ToolId = ToolId("nest");

/// Note ids: nothing to nest, no room inside the margin, nothing fits, some parts left where they were.
pub const NOTHING: &str = "nest.nothing";
pub const NO_ROOM: &str = "nest.no_room";
pub const NO_TURNING: &str = "nest.no_turning";
pub const NONE_FITS: &str = "nest.none_fits";
pub const LEFT_OUT: &str = "nest.left_out";
pub const PUT_ASIDE: &str = "nest.put_aside";
/// The copies of a live array move along with a nested shape, wherever that puts them.
pub const COPIES: &str = "nest.copies";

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
        label: n_("None"),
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
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Nest on the stock…"),
    title: n_("Nest on the stock"),
    help: n_(
        "Packs the selected shapes onto the stock to use less material, starting from the lower left corner: by their outlines (a part may go into the space beside or inside another), or in rows of boxes, tallest first. A group or a placed text moves as one part: group a part with its holes first. Leave a gap at least as wide as the cutter. Parts keep the gap's distance from the clamps and from shapes that are not selected. Parts that do not fit stay where they are, or go beside the stock when their place is taken. Holes cut right through a part (a profile as deep as the stock) can take other parts.",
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
    /// Keep the gap from the shapes that are not nested.
    pub clear: bool,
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
        match why {
            Some(why) => Err(Unavailable::Refused(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        match no_turning(ctx, p) {
            Some(why) => why,
            None => edits(ctx.data, &super::align::units(ctx.data, ctx.selection), p),
        }
    }

    fn search(ctx: &ToolContext, p: &Params, stop: &StopFlag) -> Option<Box<dyn Improve>> {
        if !p.outlines || no_turning(ctx, p).is_some() {
            return None;
        }
        Some(Box::new(Layouts {
            data: ctx.data.clone(),
            units: super::align::units(ctx.data, ctx.selection),
            params: p.clone(),
            stop: stop.clone(),
            step: Step::Start,
        }))
    }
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
    let placed = d
        .instances
        .iter()
        .filter(|i| u.contains(&i.id))
        .flat_map(|i| {
            parts::part_of(d, i)
                .map(|p| {
                    p.loops
                        .iter()
                        .map(|l| parts::shape_world(i, l))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        });
    d.loops
        .iter()
        .filter(|l| u.contains(&l.id))
        .cloned()
        .chain(placed)
        .collect()
}

/// Whether an operation of this kind cuts by the area its shapes enclose together, so that a shape inside another one is a hole.
fn by_area(kind: OpKind) -> bool {
    !matches!(kind, OpKind::Online | OpKind::Drill | OpKind::Draw)
}

/// A closed shape of a unit: its points in mm and in the drawing's units, the box around those, and the operations that cut it.
struct Shape {
    poly: nest::Poly,
    path: clip::Path,
    bbox: [i64; 4],
    ops: BTreeSet<OperationId>,
}

impl Shape {
    fn new(l: &LoopData) -> Shape {
        let path = l.path();
        let none = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
        Shape {
            poly: shapes::points(l),
            bbox: path.iter().fold(none, |b, q| {
                [
                    b[0].min(q[0]),
                    b[1].min(q[1]),
                    b[2].max(q[0]),
                    b[3].max(q[1]),
                ]
            }),
            path,
            ops: l.ops.iter().copied().collect(),
        }
    }

    /// Whether all of `o` lies in (or on) this shape.
    fn encloses(&self, o: &Shape) -> bool {
        // whole micrometres: a hair of rounding does not make a shape stick out
        const HAIR: i64 = 10;
        let (a, b) = (self.bbox, o.bbox);
        b[0] >= a[0] - HAIR
            && b[1] >= a[1] - HAIR
            && b[2] <= a[2] + HAIR
            && b[3] <= a[3] + HAIR
            && {
                let grown = clip::offset(std::slice::from_ref(&self.path), HAIR as f64, 1.0);
                let inner = std::slice::from_ref(&o.path);
                clip::boolean(clip::BoolKind::Difference, inner, &grown).is_empty()
            }
    }

    /// Whether the two have some area in common.
    fn meets(&self, o: &Shape) -> bool {
        let (a, b) = (self.bbox, o.bbox);
        b[0] < a[2] && a[0] < b[2] && b[1] < a[3] && a[1] < b[3] && {
            let [x, y] = [&self.path, &o.path].map(std::slice::from_ref);
            !clip::boolean(clip::BoolKind::Intersect, x, y).is_empty()
        }
    }
}

/// The convex outline around points: it turns with them, where a box would not.
fn hull(mut ps: nest::Poly) -> nest::Poly {
    ps.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    ps.dedup();
    if ps.len() < 3 {
        return ps;
    }
    let half = |it: &mut dyn Iterator<Item = &[f64; 2]>| {
        let mut out: nest::Poly = vec![];
        for &q in it {
            while let [.., a, b] = out[..] {
                if (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]) > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(q);
        }
        out.pop();
        out
    };
    let mut out = half(&mut ps.iter());
    out.extend(half(&mut ps.iter().rev()));
    out
}

/// A unit as the outline nester sees it. A closed shape that lies wholly inside others of the unit is a hole or an island by how
/// many those are (odd: a hole; even: an island in a hole); every other shape is an outline, one that sticks out of another
/// included. A shape drawn twice counts once. Only a hole cut right through can take another part, and only with `holes`: with an
/// Inside profile as deep as the stock is thick, or an Outside one that cuts the outline around the hole as well (it cuts what
/// lies inside a shape as its hole). `guests` are the operations of the parts that could go into it: an operation cuts all its
/// shapes as one drawing, so a part in a hole would be cut on the wrong side of its line when that operation also cuts an odd
/// number of the shapes around the hole. An open shape stands in as the convex outline around it.
pub fn part_of_unit(
    d: &ProjectData,
    ls: &[LoopData],
    holes: bool,
    guests: &BTreeSet<OperationId>,
) -> nest::Part {
    let mut part = nest::Part::default();
    let mut closed: Vec<Shape> = vec![];
    let mut open: Vec<nest::Poly> = vec![];
    for l in ls {
        if !l.closed() || l.pts.len() < 6 {
            open.push(hull(shapes::points(l)));
            continue;
        }
        let s = Shape::new(l);
        match closed.iter_mut().find(|t| t.encloses(&s) && s.encloses(t)) {
            Some(twin) => twin.ops.extend(s.ops),
            None => closed.push(s),
        }
    }
    let around: Vec<Vec<usize>> = closed
        .iter()
        .enumerate()
        .map(|(k, s)| {
            (0..closed.len())
                .filter(|&j| j != k && closed[j].encloses(s))
                .collect()
        })
        .collect();
    let goes_through =
        |o: &crate::model::Operation| o.p.effective_depth(d.stock.t) >= d.stock.t - 1e-6;
    for (k, s) in closed.iter().enumerate() {
        if around[k].is_empty() {
            part.outline.push(s.poly.clone());
        }
        if !holes || around[k].len() % 2 == 0 {
            continue;
        }
        // how many of the shapes an operation cuts have the room in this hole inside them
        let rings = |o: OperationId| {
            around[k]
                .iter()
                .chain([&k])
                .filter(|&&j| closed[j].ops.contains(&o))
                .count()
        };
        let through = d.ops.iter().any(|o| {
            s.ops.contains(&o.id)
                && goes_through(o)
                && match o.p.kind {
                    OpKind::Inside => true,
                    OpKind::Outside => rings(o.id) % 2 == 0,
                    _ => false,
                }
        });
        let wrong_side = d
            .ops
            .iter()
            .any(|o| guests.contains(&o.id) && by_area(o.p.kind) && rings(o.id) % 2 == 1);
        if !through || wrong_side {
            continue;
        }
        part.holes.push(s.poly.clone());
        // whatever else is drawn in the hole, or over its edge, stays clear of the parts that go into it
        for (j, other) in closed.iter().enumerate() {
            if j != k && !around[k].contains(&j) && other.meets(s) {
                part.islands.push(other.poly.clone());
            }
        }
        part.islands.extend(open.iter().cloned());
    }
    part.outline.extend(open);
    part
}

/// The operations that cut the shapes of these units.
fn operations_of(units: &[Vec<LoopData>], but: Option<usize>) -> BTreeSet<OperationId> {
    units
        .iter()
        .enumerate()
        .filter(|(k, _)| Some(*k) != but)
        .flat_map(|(_, u)| u.iter().flat_map(|l| l.ops.iter().copied()))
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
/// the shapes of placed Parts among them. The copies of a nested shape are left out, as they go where it goes.
fn others(
    d: &ProjectData,
    units: &[Vec<ObjectId>],
    holes: bool,
    guests: &BTreeSet<OperationId>,
) -> Vec<nest::Part> {
    let nested: Selection = units.iter().flatten().copied().collect();
    let rest: Selection = d
        .loops
        .iter()
        .map(|l| l.id)
        .chain(d.instances.iter().map(|i| i.id))
        .filter(|id| !nested.contains(id))
        .collect();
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
        .map(|ls| part_of_unit(d, &ls, holes, guests))
        .collect()
}

/// Where the units `left_out` go that are in the way of the nested ones (`taken`, boxes): in a row to the right of the stock and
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
    let mut x =
        shapes::bbox_many(all.data.loops.iter()).map_or(d.stock.w, |b| b[2].max(d.stock.w)) + gap;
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
    boxes: Vec<[f64; 4]>,
    sheet: [f64; 4],
    /// The clamps, and with [`Params::clear`] the shapes that are not nested.
    clamps: Vec<nest::Part>,
    others: Vec<nest::Part>,
}

/// The room for `units` on the stock of `d`, or why there is none.
fn room(d: &ProjectData, units: &[Vec<ObjectId>], p: &Params) -> Result<Room, ToolNote> {
    let boxes: Vec<[f64; 4]> = units
        .iter()
        .filter_map(|u| parts::selection_bbox(d, &u.iter().copied().collect()))
        .collect();
    if units.is_empty() || boxes.len() != units.len() {
        return Err(ToolNote::warning(NOTHING, tr("Nothing to nest.")));
    }
    let m = p.margin.max(0.0);
    let sheet = [m, m, d.stock.w - m, d.stock.h - m];
    if sheet[2] <= sheet[0] || sheet[3] <= sheet[1] {
        return Err(ToolNote::warning(
            NO_ROOM,
            tr("The margin leaves no room on the stock."),
        ));
    }
    let drawn: Vec<Vec<LoopData>> = units.iter().map(|u| unit_shapes(d, u)).collect();
    let clamps = d.clamps.iter().map(|c| [c.x, c.y, c.x + c.w, c.y + c.h]);
    let others = if p.clear {
        others(d, units, p.holes, &operations_of(&drawn, None))
    } else {
        vec![]
    };
    Ok(Room {
        clamps: clamps.map(nest::Part::from_box).collect(),
        others,
        drawn,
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

/// The placements that nest `units` on the stock of `d`, and what to say about them. By outlines: the first of [`Layouts`].
pub fn edits(d: &ProjectData, units: &[Vec<ObjectId>], p: &Params) -> Planned {
    let room = match room(d, units, p) {
        Ok(r) => r,
        Err(note) => return Planned::nothing(note),
    };
    if p.outlines {
        let mut search = layouts(d, p, &room, &StopFlag::default());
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
fn layouts(d: &ProjectData, p: &Params, room: &Room, stop: &StopFlag) -> nest::Search {
    let parts: Vec<nest::Part> = room
        .drawn
        .iter()
        .zip(&room.boxes)
        .enumerate()
        .map(|(k, (ls, b))| {
            let guests = operations_of(&room.drawn, Some(k));
            centred(part_of_unit(d, ls, p.holes, &guests), *b)
        })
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

/// The search for a tighter layout by outlines, as the window runs it: on a copy of the project, all of the work in its rounds.
struct Layouts {
    data: ProjectData,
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
            let (d, units, p) = (&self.data, &self.units, &self.params);
            self.step = match room(d, units, p) {
                Ok(room) => {
                    let search = Box::new(layouts(d, p, &room, &self.stop));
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
    if puts.is_empty() {
        let why = if room.is_shared() {
            tr("None of the shapes fits beside what is on the stock already. Turn off “Keep clear of the other shapes” to ignore the shapes that are not selected, or try a smaller gap or margin.")
        } else {
            tr("None of the shapes fits on the stock. Try a smaller gap or margin, or allow turning.")
        };
        return Planned::nothing(ToolNote::warning(NONE_FITS, why));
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
    let copied = d.arrays.iter().any(|a| {
        a.cols.saturating_mul(a.rows) > 1
            && (room.drawn.iter().flatten().any(|l| l.arr == Some(a.id))
                || (d.instances.iter())
                    .any(|i| i.arr == Some(a.id) && units.iter().any(|u| u.contains(&i.id))))
    });
    if copied {
        notes.push(ToolNote::warning(
            COPIES,
            tr("The copies of a live array move along with their shape and are not kept clear of anything: flatten the array first to nest them too."),
        ));
    }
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
            notes.push(ToolNote::warning(
                LEFT_OUT,
                tr_n(
                    stay,
                    "{n} shape did not fit and was left where it was: allow turning, or use a smaller gap or margin.",
                    "{n} shapes did not fit and were left where they were: allow turning, or use a smaller gap or margin.",
                ),
            ));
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
    }
    let edits = moves.into_iter().map(PlanEdit::Place).collect();
    Planned {
        label: Some(n_("Nest shapes")),
        ..Planned::keep(edits, notes)
    }
}
