//! compat(L-PROJ-07): see docs/legacy.md. The piece of stock a plug operation had of its own, read as a sheet.
//!
//! Up to project format 4 the piece belonged to the operation (`ops[].p.piece`) and only that plug was cut from it, wherever the plug
//! lay. As a sheet it takes what lies on it, so the plug has to be there and nothing else may be: the sheet goes where the piece was
//! when that place is free, else to a new one, and the plug moves with it. What the plug cuts on its board does not change.
use super::super::Note;
use super::Probe;
use crate::ids::{ObjectId, OperationId};
use crate::model::{Clamp, LoopData, ProjectData, Stock};
use crate::opkind::OpKind;
use crate::sheets::{self, layout, plugs, Places};
use crate::{expand, i18n::tr, ids, objects, shapes};
use serde::Deserialize;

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
    /// The pieces of the file's operations, by the operation's place in the list. Parsed from `data.ops` alone.
    fn blanks(&self) -> Vec<(usize, Blank)> {
        #[derive(Deserialize)]
        struct Op {
            #[serde(default)]
            p: Params,
        }
        #[derive(Deserialize, Default)]
        struct Params {
            #[serde(default)]
            piece: Option<Blank>,
        }
        (self.ops)
            .and_then(|o| serde_json::from_str::<Vec<Op>>(o.get()).ok())
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(k, o)| Some((k, o.p.piece?)))
            .collect()
    }
}

/// Reads the pieces as sheets, and says what is cut otherwise than before.
pub(crate) fn blanks_as_sheets(d: &mut ProjectData, probe: &Probe) -> Vec<Note> {
    let blanks: Vec<(OperationId, Blank)> = (probe.blanks().into_iter())
        .filter_map(|(k, b)| Some((d.ops.get(k)?, b)))
        .filter(|(o, _)| o.p.kind == OpKind::Plug && o.p.sheet.is_none())
        .map(|(o, b)| (o.id, b))
        .collect();
    if blanks.is_empty() {
        return vec![];
    }
    let mut unplaced = vec![];
    for (op, blank) in &blanks {
        if place(d, *op, blank).is_none() {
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
    split_shared(d, op);
    let stock = blank.stock(&d.stock);
    let want = [blank.x.round(), blank.y.round()];
    let at = if layout::free(d, op, want, &stock) {
        want
    } else {
        layout::room_for(d, stock.w, stock.h).ok()?
    };
    let id = layout::add(d, stock, at, blank.clamps(&d.clamps)).ok()?;
    let by = [at[0] - blank.x, at[1] - blank.y];
    for l in d.loops.iter_mut().filter(|l| l.uses_operation(op)) {
        shapes::translate(l, by[0], by[1]);
    }
    plugs::move_in_group(d, op, by);
    for o in d.ops.iter_mut().filter(|o| o.id == op) {
        o.p.sheet = Some(id);
    }
    Some(id)
}

/// A shape that the plug shares with another operation was cut from both boards: the plug gets a copy of its own.
fn split_shared(d: &mut ProjectData, op: OperationId) {
    let mut copies: Vec<LoopData> = vec![];
    for l in (d.loops.iter_mut()).filter(|l| l.uses_operation(op) && l.ops.len() > 1) {
        let mut own = l.clone();
        own.set_operation(Some(op));
        copies.push(own);
        l.remove_operation(op);
    }
    for mut l in copies {
        l.id = ids::fresh(d);
        d.loops.push(l);
    }
}
