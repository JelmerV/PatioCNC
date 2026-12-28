//! What is under a set of shapes: the sheets they are cut from and how thick those are. The tools and generators that make shapes for
//! a thickness ask this instead of reading the first sheet's, and it tells when a set came to lie on another sheet.
use std::collections::HashMap;

use super::{all, layout, um, Places};
use crate::ids::ObjectId;
use crate::model::ProjectData;
use crate::{expand, i18n::tr_f, shapes};

/// How thick the sheets under some shapes are.
#[derive(Clone, Debug, PartialEq)]
pub enum Under {
    /// They lie beside every sheet, or are not cut.
    Nothing,
    /// One thickness, mm: one sheet, or several as thick as each other.
    One(f64),
    /// Sheets of different thickness, mm, in the order of the sheets.
    Mixed(Vec<f64>),
}

impl Under {
    /// The one thickness, if there is one.
    pub fn one(&self) -> Option<f64> {
        match self {
            Under::One(t) => Some(*t),
            Under::Nothing | Under::Mixed(_) => None,
        }
    }
}

/// How thick the sheets under the shapes `ids` of `d` are: with one sheet always that one.
pub fn under(d: &ProjectData, ids: &[ObjectId]) -> Under {
    if d.sheets.is_empty() {
        return Under::One(d.stock.t);
    }
    Boards::new(d).under(ids)
}

/// How thick the sheet is that the relief is carved from; `None` without a relief, or when it lies beside the sheets.
pub fn under_relief(d: &ProjectData) -> Option<f64> {
    let k = Places::new(d).of(layout::relief_box(d)?)?;
    all(d).get(k).map(|s| s.stock.t)
}

/// Why the shapes called `name` were not made again: they lie on sheets of the thicknesses `ts`.
pub(crate) fn mixed_note(name: &str, ts: &[f64]) -> String {
    tr_f(
        "{name}: the shapes lie on sheets of different thickness ({list} mm) and stay as they were made.",
        &[("name", &name), ("list", &list(ts))],
    )
}

/// The thicknesses `ts` as a list, for a text.
pub fn list(ts: &[f64]) -> String {
    let one = |t: &f64| ((t * 1000.0).round() / 1000.0).to_string();
    ts.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// The thicknesses `ts`, each once.
fn distinct(ts: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for t in ts {
        if !out.iter().any(|x| (x - t).abs() <= 1e-9) {
            out.push(t);
        }
    }
    out
}

/// One place a shape is cut: the sheet (its place in [`all`]) and its box from that sheet's corner, µm.
type Spot = (Option<usize>, [i64; 4]);

/// Where every shape of a project is cut, by the id of the shape it was drawn as: a shape of a Part has a place for each time the Part
/// is placed, and the original of a live array one for each copy as well.
pub struct Boards {
    /// Of each sheet, in the order of [`all`].
    ids: Vec<ObjectId>,
    t: Vec<f64>,
    spots: HashMap<ObjectId, Vec<Spot>>,
}

impl Boards {
    pub fn new(d: &ProjectData) -> Self {
        let sheets = all(d);
        let places = Places::new(d);
        let cut = expand::for_cutting(d);
        let mut spots: HashMap<ObjectId, Vec<Spot>> = HashMap::new();
        for (l, from) in cut.as_ref().loops.iter().zip(&cut.provenance) {
            let Some(b) = shapes::bbox(l) else { continue };
            let on = places.of(b);
            let (x, y) = on
                .and_then(|k| sheets.get(k))
                .map_or((0.0, 0.0), |s| (s.x, s.y));
            let from_corner = [um(b[0] - x), um(b[1] - y), um(b[2] - x), um(b[3] - y)];
            spots.entry(from.shape).or_default().push((on, from_corner));
        }
        Self {
            ids: sheets.iter().map(|s| s.id).collect(),
            t: sheets.iter().map(|s| s.stock.t).collect(),
            spots,
        }
    }

    fn spots<'a>(&'a self, shapes: &'a [ObjectId]) -> impl Iterator<Item = &'a Spot> {
        shapes.iter().filter_map(|id| self.spots.get(id)).flatten()
    }

    /// The sheets (places in [`all`]) that `shapes` are cut from, in order.
    pub fn sheets(&self, shapes: &[ObjectId]) -> Vec<usize> {
        let mut on: Vec<usize> = self.spots(shapes).filter_map(|s| s.0).collect();
        on.sort_unstable();
        on.dedup();
        on
    }

    /// How thick the sheets under `shapes` are. What lies beside the sheets has no say.
    pub fn under(&self, shapes: &[ObjectId]) -> Under {
        let ts = distinct(
            self.sheets(shapes)
                .iter()
                .filter_map(|k| self.t.get(*k).copied()),
        );
        match ts[..] {
            [] => Under::Nothing,
            [t] => Under::One(t),
            _ => Under::Mixed(ts),
        }
    }

    /// Whether `shapes` lie on other sheets, or elsewhere on them, than they did in `before`. A sheet that moved in the drawing with what
    /// is on it changes nothing.
    pub fn moved_since(&self, before: &Boards, shapes: &[ObjectId]) -> bool {
        let known = |b: &Boards, id: &ObjectId| -> Vec<(Option<ObjectId>, [i64; 4])> {
            let id_of = |k: Option<usize>| k.and_then(|k| b.ids.get(k).copied());
            (b.spots.get(id).into_iter().flatten())
                .map(|(k, at)| (id_of(*k), *at))
                .collect()
        };
        shapes.iter().any(|id| known(self, id) != known(before, id))
    }
}

/// The sheets each operation of a project cuts from, as places in [`all`], by the operation's place in the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cuts(Vec<Vec<usize>>);

impl Cuts {
    /// An operation that cuts nothing has the sheet its plug was put on, or the first.
    pub fn new(d: &ProjectData) -> Self {
        Self::with_active(d, ObjectId::NONE)
    }

    /// [`Cuts::new`] with the sheet `active` instead of the first, for a view that has an active sheet.
    pub fn with_active(d: &ProjectData, active: ObjectId) -> Self {
        if d.sheets.is_empty() {
            return Self(vec![vec![0]; d.ops.len()]);
        }
        let places = Places::new(d);
        let cut = expand::cutting(d);
        let on: Vec<(&crate::model::LoopData, usize)> = (cut.loops.iter())
            .filter_map(|l| Some((l, places.of(shapes::bbox(l)?)?)))
            .collect();
        let relief = layout::relief_box(d).and_then(|b| places.of(b));
        let active = super::index_of(d, active).unwrap_or(0);
        let of = |o: &crate::model::Operation| {
            let mut ks: Vec<usize> = if super::jobs::reads_relief(o.p.kind) {
                relief.into_iter().collect()
            } else {
                (on.iter().filter(|(l, _)| l.uses_operation(o.id)))
                    .map(|(_, k)| *k)
                    .collect()
            };
            ks.sort_unstable();
            ks.dedup();
            if ks.is_empty() {
                let put = super::of_plug(d, o).and_then(|s| super::index_of(d, s.id));
                ks.push(put.unwrap_or(active));
            }
            ks
        };
        Self(d.ops.iter().map(of).collect())
    }

    /// The sheets operation `k` cuts from: never none.
    pub fn sheets(&self, k: usize) -> &[usize] {
        self.0.get(k).map_or(&[0], |on| &on[..])
    }

    /// Whether operation `k` cuts from sheet `index`.
    pub fn on(&self, k: usize, index: usize) -> bool {
        self.sheets(k).contains(&index)
    }

    /// How thick they are, mm, each thickness once, in the order of the sheets: never none.
    pub fn thicknesses(&self, d: &ProjectData, k: usize) -> Vec<f64> {
        let sheets = all(d);
        distinct((self.sheets(k).iter()).filter_map(|k| Some(sheets.get(*k)?.stock.t)))
    }

    /// What they are made of (`Stock::cut`), each material once, in the order of the sheets: never none.
    pub fn materials<'a>(&self, d: &'a ProjectData, k: usize) -> Vec<&'a str> {
        let sheets = all(d);
        let mut out: Vec<&str> = Vec::new();
        for m in (self.sheets(k).iter()).filter_map(|k| Some(sheets.get(*k)?.stock.cut.as_str())) {
            if !out.contains(&m) {
                out.push(m);
            }
        }
        out
    }
}
