//! compat(L-PROJ-07): see docs/legacy.md. The piece of stock a plug operation had of its own, read as a sheet.
//!
//! Up to project format 4 the piece belonged to the operation (`ops[].p.piece`) and only that plug was cut from it, wherever the plug
//! lay. As a sheet it takes what lies on it, so the plug has to be there and nothing else may be: the sheet goes where the piece was
//! when that place is free, else to a new one, and the plug moves with it. What the plug cuts on its board does not change.
use super::super::Note;
use super::Probe;
use crate::ids::{Fresh, ObjectId, OperationId};
use crate::model::{Clamp, LoopData, Operation, ProjectData, ShapeGroup, Stock};
use crate::opkind::OpKind;
use crate::shapes::linked::Feature;
use crate::sheets::{self, layout, plugs, Places};
use crate::{expand, i18n::tr, objects, shapes};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::{HashMap, HashSet};

/// `ops[].p.piece` as it was written.
#[derive(Clone, Debug, Deserialize)]
pub struct Blank {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    t: f64,
    #[serde(default = "wood")]
    mat: String,
    #[serde(default = "lower_left")]
    zr: String,
    #[serde(default = "top")]
    zm: String,
    #[serde(default)]
    zh: f64,
    /// It took the main stock's place on the machine, with that stock's size and zero.
    #[serde(default)]
    same: bool,
}

fn wood() -> String {
    "wood".into()
}
fn lower_left() -> String {
    "ll".into()
}
fn top() -> String {
    "top".into()
}

impl Blank {
    fn stock(&self, main: &Stock) -> Stock {
        let own = Stock {
            w: self.w,
            h: self.h,
            t: self.t,
            mat: self.mat.clone(),
            cut: String::new(),
            zr: self.zr.clone(),
            zm: self.zm.clone(),
            zh: self.zh,
            name: tr("Plug").into(),
        };
        if !self.same {
            return own;
        }
        Stock {
            w: main.w,
            h: main.h,
            zr: main.zr.clone(),
            zm: main.zm.clone(),
            zh: main.zh,
            ..own
        }
    }

    /// The clamps the plug was checked against, from the piece's corner. `None`: the main stock's, whose place it took.
    fn clamps(&self, main: &[Clamp]) -> Option<Vec<Clamp>> {
        (!self.same).then(|| {
            (main.iter().cloned())
                .map(|mut c| {
                    c.x -= self.x;
                    c.y -= self.y;
                    c
                })
                .collect()
        })
    }
}

impl Probe<'_> {
    /// The pieces of the file's operations, by the operation's place in the list, each read by itself: `None` for one that cannot be
    /// read. Parsed from `data.ops` alone.
    fn blanks(&self) -> Vec<(usize, Option<Blank>)> {
        #[derive(Deserialize)]
        struct Op<'a> {
            #[serde(borrow, default)]
            p: Params<'a>,
        }
        #[derive(Deserialize, Default)]
        struct Params<'a> {
            #[serde(borrow, default)]
            piece: Option<&'a RawValue>,
        }
        (self.ops)
            .and_then(|o| serde_json::from_str::<Vec<&RawValue>>(o.get()).ok())
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(k, o)| {
                let piece = serde_json::from_str::<Op>(o.get()).ok()?.p.piece?;
                Some((k, serde_json::from_str(piece.get()).ok()))
            })
            .collect()
    }
}

/// Reads the pieces as sheets, and says what is cut otherwise than before.
pub(crate) fn blanks_as_sheets(d: &mut ProjectData, probe: &Probe) -> Vec<Note> {
    let blanks: Vec<(OperationId, Option<Blank>)> = (probe.blanks().into_iter())
        .filter_map(|(k, b)| Some((d.ops.get(k)?, b)))
        .filter(|(o, _)| o.p.kind == OpKind::Plug && o.p.sheet.is_none())
        .map(|(o, b)| (o.id, b))
        .collect();
    if blanks.is_empty() {
        return vec![];
    }
    let mut unplaced = vec![];
    for (op, blank) in &blanks {
        if (blank.as_ref().and_then(|b| place(d, *op, b))).is_none() {
            // a linked plug was placed from the piece's corner: from now on by its distance from the pocket
            shapes::linked::leave_sheet(d, *op);
            unplaced.push(name(d, *op));
        }
    }
    let mut notes = vec![];
    if !unplaced.is_empty() {
        notes.push(Note::LostBlanks(unplaced));
    }
    if !sheets::several(d) {
        return notes;
    }
    let plugs: Vec<OperationId> = blanks.iter().map(|b| b.0).collect();
    let all = sheets::all(d);
    let places = Places::new(d);
    let cut = expand::for_cutting(d);
    let (mut off, mut beside) = (vec![], vec![]);
    for l in &cut.as_ref().loops {
        let Some(b) = shapes::bbox(l) else { continue };
        for op in l.ops.iter().filter(|o| plugs.contains(o)) {
            let on = (d.ops.iter().find(|o| o.id == *op))
                .and_then(|o| o.p.sheet)
                .and_then(|id| sheets::index_of(d, id))
                .and_then(|k| all.get(k));
            // a hair over the edge is the rounding of its outline
            let inside = |r: [f64; 4]| {
                b[0] >= r[0] - 1e-3
                    && b[1] >= r[1] - 1e-3
                    && b[2] <= r[2] + 1e-3
                    && b[3] <= r[3] + 1e-3
            };
            let name = name(d, *op);
            if on.is_some_and(|s| !inside(s.rect())) && !off.contains(&name) {
                off.push(name);
            }
        }
        if places.of(b).is_none() {
            for op in l.ops.iter().filter(|o| !plugs.contains(o)) {
                let name = name(d, *op);
                if !beside.contains(&name) {
                    beside.push(name);
                }
            }
        }
    }
    if layout::relief_box(d).is_some_and(|b| places.of(b).is_none()) {
        let relief = |o: &&Operation| matches!(o.p.kind, OpKind::Relief | OpKind::Photo);
        for op in d.ops.iter().filter(relief) {
            beside.push(name(d, op.id));
        }
    }
    if !off.is_empty() {
        notes.push(Note::PlugsOffSheets(off));
    }
    if !beside.is_empty() {
        notes.push(Note::BesideSheets(beside));
    }
    notes
}

fn name(d: &ProjectData, op: OperationId) -> String {
    let k = d.ops.iter().position(|o| o.id == op);
    let label = k.and_then(|k| Some((k, d.ops.get(k)?)));
    label.map_or_else(String::new, |(k, o)| {
        if o.name.trim().is_empty() {
            format!("{} {}", objects::op_kind_label(o.p.kind.as_str()), k + 1)
        } else {
            o.name.trim().to_string()
        }
    })
}

/// Makes the sheet of one plug and moves the plug onto it. `None`: no project can have such a sheet.
fn place(d: &mut ProjectData, op: OperationId, blank: &Blank) -> Option<ObjectId> {
    own_shapes(d, op);
    let stock = blank.stock(&d.stock);
    let want = [blank.x.round(), blank.y.round()];
    let at = if layout::free(d, op, want, &stock) {
        want
    } else {
        layout::room_for(d, stock.w, stock.h).ok()?
    };
    let id = layout::add(d, plugs::named(d, stock), at, blank.clamps(&d.clamps)).ok()?;
    let by = [at[0] - blank.x, at[1] - blank.y];
    for l in d.loops.iter_mut().filter(|l| l.uses_operation(op)) {
        shapes::translate(l, by[0], by[1]);
    }
    plugs::move_in_groups(d, op, |_| by);
    for o in d.ops.iter_mut().filter(|o| o.id == op) {
        o.p.sheet = Some(id);
    }
    Some(id)
}

/// Gives the plug shapes that only it cuts. One that it shares with another operation was cut from both boards: the plug gets a copy, in
/// the same group. What it cuts by layer, and what another operation cuts of its shapes that way, are links from now on, as a layer
/// does not tell the two boards apart.
fn own_shapes(d: &mut ProjectData, op: OperationId) {
    let all = || (d.loops.iter()).chain(d.parts.iter().flat_map(|p| &p.loops));
    let Some(plug) = d.ops.iter().find(|o| o.id == op) else {
        return;
    };
    let its: Vec<&LoopData> = all().filter(|l| d.op_cuts(plug, l)).collect();
    let by_layer: Vec<OperationId> = (d.ops.iter())
        .filter(|o| !o.p.layers.is_empty())
        .filter(|o| o.id == op || its.iter().any(|l| d.op_cuts_by_layer(o, l)))
        .map(|o| o.id)
        .collect();
    let links: HashSet<(ObjectId, OperationId)> = (d.ops.iter())
        .filter(|o| by_layer.contains(&o.id))
        .flat_map(|o| {
            all()
                .filter(|l| d.op_cuts_by_layer(o, l))
                .map(|l| (l.id, o.id))
        })
        .collect();
    let every = (d.loops.iter_mut()).chain(d.parts.iter_mut().flat_map(|p| &mut p.loops));
    for l in every {
        for o in by_layer.iter().copied() {
            if links.contains(&(l.id, o)) {
                l.add_operation(o);
            }
        }
    }
    for o in d.ops.iter_mut().filter(|o| by_layer.contains(&o.id)) {
        o.p.layers.clear();
    }
    let mut ids = Fresh::new(d);
    let mut loops = std::mem::take(&mut d.loops);
    let groups = d.groups.clone();
    let copied = split_shared(&mut loops, &groups, op, || ids.next(d));
    d.loops = loops;
    let tabs = d.ops.iter_mut().filter(|o| o.id == op);
    for t in tabs.flat_map(|o| o.p.tab_pts.iter_mut().flatten()) {
        t.s = copied.get(&t.s).copied().unwrap_or(t.s);
    }
    for k in 0..d.parts.len() {
        let mut loops = std::mem::take(&mut d.parts[k].loops);
        let groups = d.parts[k].groups.clone();
        let copied = split_shared(&mut loops, &groups, op, || ids.next(d));
        d.parts[k].loops = loops;
        for t in d.parts[k].tabs.iter_mut().filter(|t| t.op == op) {
            t.s = copied.get(&t.s).copied().unwrap_or(t.s);
        }
    }
}

/// Gives plug operation `op` copies of the shapes of `loops` that it shares, and takes it off those. Returns the ids of the copies. A
/// copy of what a linked feature makes is no part of that feature.
fn split_shared(
    loops: &mut Vec<LoopData>,
    groups: &[ShapeGroup],
    op: OperationId,
    mut id: impl FnMut() -> ObjectId,
) -> HashMap<ObjectId, ObjectId> {
    let linked = |l: &LoopData| {
        let g = groups.iter().find(|g| Some(g.id) == l.grp)?;
        g.linked.as_ref()
    };
    let (mut copies, mut copied) = (vec![], HashMap::new());
    for l in (loops.iter_mut()).filter(|l| l.uses_operation(op) && l.ops.len() > 1) {
        let mut copy = l.clone();
        copy.id = id();
        if linked(l).is_some() {
            copy.grp = None;
        }
        if matches!(linked(l), Some(Feature::InlayPlug { plug, .. }) if *plug == op) {
            // the plug's own outline stays its own: the copy is for the others
            copy.remove_operation(op);
            l.set_operation(Some(op));
        } else {
            copied.insert(l.id, copy.id);
            copy.set_operation(Some(op));
            l.remove_operation(op);
        }
        copies.push(copy);
    }
    loops.extend(copies);
    copied
}
