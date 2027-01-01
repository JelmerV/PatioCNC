//! The commands on sheets: a sheet is added, copied, taken away or made larger, and things go to another one.
use super::judge::Did;
use super::seen::{self, Seen, P};
use super::whole::each_moved;
use super::Stage;
use patiocnc_core::commands::{self, generate, groups, scripted, sheets};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{Generated, LoopData, ProjectData, Sheet};
use patiocnc_core::selection::{all_shown, Selection};
use patiocnc_core::settings::FieldValue;
use patiocnc_core::sheets::{all, holding, or_first, PlugPlace};
use patiocnc_core::surface;
use patiocnc_core::tools::nest::{self, on_sheets};
use std::collections::BTreeMap;

/// Where the first sheet ends.
pub const EDGE: f64 = 285.0;

/// Divides the drawing over two or three sheets that lie side by side, some shapes on the first and some on another. With a box and
/// other sets in it the sheets are higher, as those lie above the rest, and the second has another thickness.
pub fn divide(d: &mut ProjectData, seed: u64) {
    let boxed = seed.is_multiple_of(4);
    (d.stock.w, d.stock.h) = (EDGE, if boxed { 1600.0 } else { 430.0 });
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
    if boxed {
        // (thin enough for the smallest box)
        more[0].stock.t += if d.stock.t > 6.0 { -5.0 } else { 4.0 };
    }
    if seed % 4 == 3 {
        more.push(sheet(660.0, 0.0, 330.0));
    }
    d.sheets = more;
}

/// How thick the sheet is that each shape of a generated set was made for.
pub fn made_for(d: &ProjectData) -> BTreeMap<ObjectId, f64> {
    let mut out = BTreeMap::new();
    let parts = d.parts.iter().map(|p| (&p.loops, &p.groups));
    for (loops, groups) in parts.chain([(&d.loops, &d.groups)]) {
        for l in loops {
            let of = groups.iter().find(|g| l.grp == Some(g.id));
            let set = match of.and_then(|g| g.generated.as_ref()) {
                Some(Generated::Box(r)) => Some(r.t),
                Some(Generated::FitJoints(r)) => Some(r.t),
                _ => l.fj.as_ref().map(|f| f.depth),
            };
            out.extend(set.map(|t| (l.id, t)));
        }
    }
    out
}

/// The shapes that `after` has for another thickness than `before`: those of a set that came to another sheet, or whose sheet got another
/// thickness. A copy counts when nothing was made for its thickness.
pub fn made_otherwise(before: &ProjectData, after: &ProjectData) -> Selection {
    let (a, b) = (made_for(before), made_for(after));
    let same = |id: &ObjectId, t: f64| match a.get(id) {
        Some(was) => *was == t,
        None => a.values().any(|was| *was == t),
    };
    (b.iter().filter(|(id, t)| !same(id, **t)))
        .map(|x| *x.0)
        .collect()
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

/// Brings a set that follows the thickness under it to another sheet, in one step or by a drag, or gives its sheet another thickness.
pub fn set_over(s: &mut Stage) -> Option<Did> {
    let d = s.doc.data();
    let loose: Vec<ObjectId> = (made_for(d).into_keys())
        .filter(|id| d.loops.iter().any(|l| l.id == *id))
        .collect();
    let one = s.r.of(&loose)?;
    // all of it: on sheets of different thickness it stays as it was
    let loops = &s.doc.data().loops;
    let set = loops.iter().find(|l| l.id == one)?.grp;
    let sel: Selection = (loops.iter())
        .filter(|l| l.id == one || set.is_some() && l.grp == set)
        .map(|l| l.id)
        .collect();
    let here = *holding(s.doc.data(), &sel).first()?;
    let way = s.r.below(5);
    if way == 0 {
        let mut stock = or_first(s.doc.data(), here).stock.clone();
        stock.t += s.r.of(&[-3.0, 4.0])?;
        sheets::set_stock(&mut s.doc, here, stock).ok()?;
        return each_moved(s, |_| true);
    }
    let views = all(s.doc.data());
    let from = views.iter().find(|v| v.id == here)?;
    let from = [from.x, from.y];
    let others: Vec<(ObjectId, P)> = (views.iter().filter(|v| v.id != here))
        .map(|v| (v.id, [v.x, v.y]))
        .collect();
    let (there, to) = s.r.of(&others)?;
    let by = [to[0] - from[0], to[1] - from[1]];
    match way {
        1 => {
            sheets::move_to_sheet(&mut s.doc, &sel, there).ok()?;
        }
        2 => {
            for d in [0.4, 0.6].map(|k| by.map(|v| v * k)) {
                commands::drag_selection(&mut s.doc, &sel, d[0], d[1]).ok()?;
            }
            // (it is made for that sheet at the end)
            s.doc.end_continuous();
        }
        _ => {
            commands::translate_selection(&mut s.doc, &sel, by[0], by[1]).ok()?;
        }
    }
    each_moved(s, |_| true)
}

pub fn moved_to(s: &mut Stage) -> Option<Did> {
    let (sel, id) = (s.some(), s.sheet()?);
    sheets::move_to_sheet(&mut s.doc, &sel, id).ok()?;
    each_moved(s, |_| true)
}

/// The others move away from a larger sheet with what lies on them, each part of a group on its own. Now and then it gets another
/// thickness as well, for which the sets on it are made again ([`made_otherwise`]).
pub fn larger(s: &mut Stage) -> Option<Did> {
    if s.r.chance(2) {
        s.across()?;
    }
    let id = s.sheet()?;
    let mut stock = all(s.doc.data()).iter().find(|x| x.id == id)?.stock.clone();
    stock.w += s.r.from(-40.0, 120.0).round();
    stock.h += s.r.from(-40.0, 120.0).round();
    if s.r.chance(3) {
        stock.t += s.r.of(&[-6.0, -3.0, 4.0])?;
    }
    sheets::set_stock(&mut s.doc, id, stock).ok()?;
    each_moved(s, |_| true)
}

/// Surfaces a sheet, which takes the whole area of the machine: the others make room, and what lay beside them can come on it.
pub fn surfaced(s: &mut Stage) -> Option<Did> {
    let sheet = s.sheet()?;
    let stock = all(s.doc.data())
        .iter()
        .find(|x| x.id == sheet)?
        .stock
        .clone();
    let area = [stock.w, stock.h].map(|v| (v + s.r.from(-40.0, 400.0)).round());
    scripted::run(&mut s.doc, None, |d| {
        let m = d.machine.get_or_insert_with(Default::default);
        [m.x, m.y] = area;
    })
    .ok()?;
    s.settled();
    let tool = surface::suggest_tool(&s.doc.data().tools)?;
    let spec = surface::SurfaceSpec {
        sheet,
        ..surface::defaults(tool, false)
    };
    let done = generate::add_surfacing(&mut s.doc, &spec, true).ok()?;
    done.value.ok()?;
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
