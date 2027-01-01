//! The commands on sheets: a sheet is added, copied, taken away or made larger, and things go to another one.
use super::judge::Did;
use super::seen::{self, Seen, P};
use super::whole::each_moved;
use super::Stage;
use patiocnc_core::commands::{groups, sheets};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, ProjectData, Sheet};
use patiocnc_core::selection::{all_shown, Selection};
use patiocnc_core::settings::FieldValue;
use patiocnc_core::sheets::{all, holding, PlugPlace};
use patiocnc_core::tools::nest::{self, on_sheets};

/// Divides the drawing over two or three sheets that lie side by side, some shapes on the first and some on another.
pub fn divide(d: &mut ProjectData, seed: u64) {
    (d.stock.w, d.stock.h) = (285.0, 430.0);
    let sheet = |x, y, w| {
        let mut stock = d.stock.clone();
        stock.w = w;
        Sheet {
            id: ObjectId::NONE,
            x,
            y,
            stock,
            clamps: None,
        }
    };
    let mut more = vec![sheet(290.0, 0.0, 330.0)];
    if seed % 4 == 3 {
        more.push(sheet(660.0, 0.0, 330.0));
    }
    d.sheets = more;
}

impl Stage {
    /// Groups a shape of each of two sheets, when the drawing has such.
    fn across(&mut self) -> Option<()> {
        let d = self.doc.data();
        let loose: Vec<Vec<ObjectId>> = (all(d).iter())
            .map(|x| {
                let on = |l: &&LoopData| holding(d, &[l.id].into()) == [x.id];
                let plain = |l: &&LoopData| l.grp.is_none() && l.arr.is_none();
                d.loops
                    .iter()
                    .filter(plain)
                    .filter(on)
                    .map(|l| l.id)
                    .collect()
            })
            .collect();
        let of_each = loose.iter().filter_map(|v| self.r.of(v));
        let some: Selection = of_each.take(2).collect();
        let linked = made_from(self.doc.data());
        if some.len() == 2 && some.is_disjoint(&linked) {
            groups::group(&mut self.doc, &some).ok()?;
            self.settled();
        }
        Some(())
    }
    fn sheet(&mut self) -> Option<ObjectId> {
        let all: Vec<ObjectId> = all(self.doc.data()).iter().map(|s| s.id).collect();
        self.r.of(&all)
    }
}

/// The shapes that linked outlines follow.
fn made_from(d: &ProjectData) -> Selection {
    let linked = d.groups.iter().filter_map(|g| g.linked.as_ref());
    linked
        .flat_map(|f| f.sources().collect::<Vec<_>>())
        .collect()
}

/// The nodes of `a` are those of `b`, moved and turned: how.
pub fn moved_as_one(b: &Seen, a: &Seen) -> Option<impl Fn(P) -> P> {
    let n = b.line.nodes.len();
    if n < 2 || n != a.line.nodes.len() {
        return None;
    }
    let (from, to) = (b.line.node(0).0, a.line.node(0).0);
    let off = |k: &usize| seen::far(b.line.node(*k).0, from);
    let k = (1..n).max_by(|i, j| off(i).total_cmp(&off(j)))?;
    let (p, q) = (b.line.node(k).0, a.line.node(k).0);
    let angle = |o: P, p: P| (p[1] - o[1]).atan2(p[0] - o[0]);
    let turn = angle(to, q) - angle(from, p);
    // no turn at all, but for the rounding of the points
    let turn = if turn.abs() < 2e-4 { 0.0 } else { turn };
    let (sin, cos) = turn.sin_cos();
    let goes = move |p: P| {
        let d = [p[0] - from[0], p[1] - from[1]];
        [
            to[0] + d[0] * cos - d[1] * sin,
            to[1] + d[0] * sin + d[1] * cos,
        ]
    };
    (0..n)
        .all(|k| seen::far(goes(b.line.node(k).0), a.line.node(k).0) < 0.004)
        .then_some(goes)
}

pub fn added(s: &mut Stage) -> Option<Did> {
    let like = s.sheet()?;
    if s.r.chance(2) {
        sheets::add_here(&mut s.doc).ok()?;
    } else {
        sheets::add(&mut s.doc, like).ok()?;
    }
    Some(Did::edit())
}

pub fn duplicated(s: &mut Stage) -> Option<Did> {
    let id = s.sheet()?;
    sheets::duplicate(&mut s.doc, id).ok()?;
    Some(Did::copied())
}

/// The next sheet becomes the first when that goes, and everything moves with it.
pub fn removed(s: &mut Stage) -> Option<Did> {
    let id = s.sheet()?;
    sheets::remove(&mut s.doc, id).ok()?;
    each_moved(s, |_| true)
}

pub fn moved_to(s: &mut Stage) -> Option<Did> {
    let (sel, id) = (s.some(), s.sheet()?);
    sheets::move_to_sheet(&mut s.doc, &sel, id).ok()?;
    each_moved(s, |_| true)
}

/// The others move away from a larger sheet with what lies on them, each part of a group on its own. It stays as thick: a box on it is made
/// again otherwise (`regen::edit_box`).
pub fn larger(s: &mut Stage) -> Option<Did> {
    if s.r.chance(2) {
        s.across()?;
    }
    let id = s.sheet()?;
    let mut stock = all(s.doc.data()).iter().find(|x| x.id == id)?.stock.clone();
    stock.w += s.r.from(-40.0, 120.0).round();
    stock.h += s.r.from(-40.0, 120.0).round();
    sheets::set_stock(&mut s.doc, id, stock).ok()?;
    each_moved(s, |_| true)
}

/// Nest over the sheets and as many more as it takes, where each part of a group finds its own place.
pub fn nested_over(s: &mut Stage) -> Option<Did> {
    s.across()?;
    let sel = all_shown(s.doc.data());
    let margin = s.r.of(&[3.0, 60.0, 115.0])?;
    let set = [
        (on_sheets::SHEETS, FieldValue::Choice(on_sheets::MORE)),
        (on_sheets::KEEP_GROUPS, FieldValue::Bool(false)),
        (nest::STEP, FieldValue::Choice(nest::STEP_NONE)),
        (nest::TURN, FieldValue::Bool(false)),
        (nest::OUTLINES, FieldValue::Bool(s.r.chance(2))),
        // few things fit on one
        (nest::MARGIN, FieldValue::Length(margin)),
    ];
    s.tool(&nest::NEST, &set, sel);
    each_moved(s, |_| true)
}

/// Somewhere for the plug of an inlay.
pub fn plug_place(s: &mut Stage) -> Option<PlugPlace> {
    Some(match s.r.below(4) {
        0 => PlugPlace::BesidePocket,
        1 => PlugPlace::Sheet(s.sheet()?),
        2 => PlugPlace::OwnBoard,
        _ => {
            let mut stock = s.doc.data().stock.clone();
            (stock.w, stock.h) = (200.0, 200.0);
            PlugPlace::New(stock)
        }
    })
}
