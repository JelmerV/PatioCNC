//! The edits that change no outline: transforms, copies, groups and arrays, operations and layers, the tabs and starts themselves, and
//! undo, save and open.
use super::boards;
use super::did::{Did, To};
use super::drawing::{self, assign, mark};
use super::made;
use super::seen::{self, far, Line, Seen, P};
use super::Stage;
use patiocnc_core::commands::arrays::{self, Step};
use patiocnc_core::commands::{
    self, generate, groups, modify, panel, parts as part, project, tabs,
};
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::nesting::Defs;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, Membership};
use patiocnc_core::sheets::all;
use patiocnc_core::tools::align;
use patiocnc_core::tools::nest::{self, on_sheets};
use patiocnc_core::{load_project, multiop, parts, save_project};
use std::rc::Rc;

/// Whether `s` goes along when `sel` is moved: it is selected, is in a group that is, or follows only shapes that are.
fn goes(sel: &Selection, s: &Seen) -> bool {
    sel.contains(&s.shape)
        || s.top.is_some_and(|t| sel.contains(&t))
        || !s.from.is_empty() && s.from.iter().all(|f| sel.contains(f))
}

fn moved(sel: &Selection, to: impl Fn(P) -> P + 'static) -> Did {
    let sel = sel.clone();
    Did::moved(move |s| goes(&sel, s), to)
}

fn turned(c: P, deg: f64) -> impl Fn(P) -> P {
    let (s, k) = deg.to_radians().sin_cos();
    move |p| {
        let d = [p[0] - c[0], p[1] - c[1]];
        [c[0] + d[0] * k - d[1] * s, c[1] + d[0] * s + d[1] * k]
    }
}

fn mirrored(c: P, left_right: bool) -> impl Fn(P) -> P {
    move |p| match left_right {
        true => [2.0 * c[0] - p[0], p[1]],
        false => [p[0], 2.0 * c[1] - p[1]],
    }
}

fn fitted(a: [f64; 4], b: [f64; 4]) -> impl Fn(P) -> P {
    move |p| {
        let one = |k: usize| b[k] + (p[k] - a[k]) / (a[k + 2] - a[k]) * (b[k + 2] - b[k]);
        [one(0), one(1)]
    }
}

impl Stage {
    fn bbox(&self, sel: &Selection) -> Option<[f64; 4]> {
        parts::selection_bbox(self.doc.data(), sel)
    }
    fn centre(&self, sel: &Selection) -> Option<P> {
        let b = self.bbox(sel)?;
        Some([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])
    }
    fn group(&mut self) -> Option<ObjectId> {
        let all: Vec<_> = self.doc.data().instances.iter().map(|i| i.id).collect();
        self.r.of(&all)
    }
    /// Another box of `sel`, with the same lower left corner.
    fn resized(&mut self, sel: &Selection) -> Option<([f64; 4], [f64; 4])> {
        let a = self.bbox(sel)?;
        let k = [self.r.from(0.6, 1.5), self.r.from(0.6, 1.5)];
        let to = [a[0] + (a[2] - a[0]) * k[0], a[1] + (a[3] - a[1]) * k[1]];
        (a[2] - a[0] > 1.0 && a[3] - a[1] > 1.0).then_some((a, [a[0], a[1], to[0], to[1]]))
    }
    fn grid(&mut self) -> GridArray {
        GridArray {
            cols: 2,
            rows: 1,
            sx: 700.0,
            sy: 10.0,
            mir_col_x: self.r.chance(2),
            ..GridArray::default()
        }
    }
    fn op(&mut self) -> Option<Operation> {
        let holds = |o: &&Operation| o.p.tab_pts.is_some();
        let all: Vec<_> = self.doc.data().ops.iter().filter(holds).cloned().collect();
        self.r.of(&all)
    }
    fn answered(&mut self, a: groups::Answer) -> Option<groups::Done> {
        let done = a.ok()?.value;
        self.said |= !done.notices.is_empty();
        Some(done)
    }
}

pub fn translate(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let d = [s.r.from(-9.0, 9.0), s.r.from(-9.0, 9.0)].map(|v| (v * 1000.0).round() / 1000.0);
    match s.r.below(3) {
        0 => {
            commands::translate_selection(&mut s.doc, &sel, d[0], d[1]).ok()?;
        }
        1 => {
            commands::translate_each(&mut s.doc, None, &[(sel.clone(), d[0], d[1])]).ok()?;
        }
        _ => {
            commands::drag_selection(&mut s.doc, &sel, 1.0, 1.0).ok()?;
            commands::drag_selection(&mut s.doc, &sel, d[0] - 1.0, d[1] - 1.0).ok()?;
            s.doc.end_continuous();
        }
    }
    Some(moved(&sel, move |p| [p[0] + d[0], p[1] + d[1]]))
}

pub fn mirror(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    mirror_these(s, &sel)
}

pub fn mirror_these(s: &mut Stage, sel: &Selection) -> Option<Did> {
    let c = s.centre(sel)?;
    let left_right = s.r.chance(2);
    modify::mirror(&mut s.doc, sel, left_right).ok()?;
    Some(on_its_sheet(s, moved(sel, mirrored(c, left_right))))
}

/// The same where a set came to lie on another sheet by it, and was made again for that one.
fn on_its_sheet(s: &Stage, did: Did) -> Did {
    let other = boards::made_otherwise(s.before(), s.doc.data());
    let Some((of, cut)) = cut_again(s, |id| other.contains(&id), false).again else {
        return did;
    };
    let to = Rc::new(did.to);
    let there = to.clone();
    // (the sides are those of the plate where it lies now)
    let how = move |old: &Seen, new: &Line| {
        let mut old = old.clone();
        old.line = old.line.moved(|p| there(&old, p));
        cut(&old, new)
    };
    let to = move |s: &Seen, p| to(s, p);
    let did = Did {
        to: Box::new(to),
        ..Did::edit()
    };
    match of.is_empty() {
        true => did,
        false => did.again(of, how).fewer(),
    }
}

pub fn rotate(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let c = s.centre(&sel)?;
    let deg = s.r.of(&[90.0, 180.0, 37.0, -61.5])?;
    let doc = &mut s.doc;
    match s.r.below(3) {
        0 => {
            modify::rotate(doc, &sel, c, deg).ok()?;
        }
        1 => {
            modify::rotate_frame(doc, &sel, c, deg).ok()?;
        }
        _ => {
            let start = modify::TurnStart::of(doc.data(), &sel);
            modify::rotate_drag(doc, &sel, &start, c, 11.0).ok()?;
            modify::rotate_drag(doc, &sel, &start, c, deg).ok()?;
        }
    }
    doc.end_continuous();
    Some(on_its_sheet(s, moved(&sel, turned(c, deg))))
}

pub fn resize(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let (a, b) = s.resized(&sel)?;
    let doc = &mut s.doc;
    if s.r.chance(2) {
        let shapes = doc.data().loops.iter().filter(|l| sel.contains(&l.id));
        let orig: Vec<_> = shapes.map(|l| (l.id, l.clone())).collect();
        let more = [a[0], a[1], b[2] + 7.0, b[3] + 3.0];
        modify::resize_drag(doc, &sel, &orig, a, more).ok()?;
        modify::resize_drag(doc, &sel, &orig, a, b).ok()?;
    } else {
        let edit = modify::BarEdit {
            fit: Some((a, b)),
            ..Default::default()
        };
        modify::selection_bar_frame(doc, &sel, edit).ok()?;
    }
    doc.end_continuous();
    Some(moved(&sel, fitted(a, b)))
}

pub fn resize_groups(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let (a, b) = s.resized(&sel)?;
    let answer = if s.r.chance(2) {
        groups::resize_unlinked(&mut s.doc, &sel, a, b)
    } else {
        let start = s.doc.data().clone();
        let answer = groups::resize_drag(&mut s.doc, &start, &sel, a, b);
        s.doc.end_continuous();
        answer
    };
    s.answered(answer)?;
    Some(moved(&sel, fitted(a, b)))
}

pub fn fit_to_stock(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let a = s.bbox(&sel)?;
    let answer = groups::fit_to_stock(&mut s.doc, &sel);
    s.answered(answer)?;
    let b = s.bbox(&sel)?;
    Some(moved(&sel, fitted(a, b)))
}

pub fn aligned(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let set = [
        (align::TO, FieldValue::Choice(align::STOCK)),
        (align::HOW, FieldValue::Choice(align::LEFT)),
    ];
    s.tool(&align::ALIGN, &set, sel.clone());
    each_moved(s, move |b| goes(&sel, b))
}

/// On one sheet or all of them, with and without taking groups apart.
pub fn nested(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let fill = s.r.of(&[on_sheets::THIS, on_sheets::ALL])?;
    let turning = s.r.of(&[nest::STEP_NONE, nest::STEP_90])?;
    let set = [
        (on_sheets::SHEETS, FieldValue::Choice(fill)),
        (on_sheets::KEEP_GROUPS, FieldValue::Bool(s.r.chance(2))),
        (nest::STEP, FieldValue::Choice(turning)),
    ];
    s.tool(&nest::NEST, &set, sel);
    each_moved(s, |_| true)
}

/// Each thing `of` accepts went its own way: where its shapes are now says where, and the middle of what was made again there.
pub fn each_moved(s: &Stage, of: impl Fn(&Seen) -> bool) -> Option<Did> {
    type Key = (ObjectId, Option<ObjectId>, usize);
    let key = |x: &Seen| -> Key { (x.shape, x.within, x.nth) };
    let after = seen::seen(s.doc.data());
    let again = boards::made_otherwise(s.before(), s.doc.data());
    let mut to: Vec<(Key, To)> = vec![];
    for b in seen::seen(s.before()).into_iter().filter(|b| of(b)) {
        // (a slot for a divider can go with the other thickness)
        let Some(a) = after.iter().find(|a| key(a) == key(&b)) else {
            continue;
        };
        if again.contains(&b.shape) {
            let (from, at) = (b.line.middle(), a.line.middle());
            let by = [at[0] - from[0], at[1] - from[1]];
            to.push((key(&b), Box::new(move |_, p| [p[0] + by[0], p[1] + by[1]])));
            continue;
        }
        let goes = boards::moved_as_one(&b, a)?;
        to.push((key(&b), Box::new(move |_, p| goes(p))));
    }
    Some(Did {
        to: Box::new(move |s, p| {
            let own = to.iter().find(|t| t.0 == key(s));
            own.map_or(p, |t| t.1(s, p))
        }),
        ..cut_again(s, |id| again.contains(&id), false).fewer()
    })
}

pub fn duplicate(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    modify::duplicate(&mut s.doc, &sel).ok()?;
    Some(Did::copied())
}

pub fn mirror_copy(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    modify::mirror_copy(&mut s.doc, &sel, s.r.chance(2), 400.0).ok()?;
    Some(Did::copied())
}

pub fn copy_grid(s: &mut Stage) -> Option<Did> {
    let (sel, g) = (s.some(), s.grid());
    arrays::copy_grid(&mut s.doc, &sel, &g).ok()?;
    Some(Did::copied())
}

pub fn copy_steps(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let c = s.centre(&sel)?;
    let steps = [
        Step::Turn(40.0),
        Step::Shift(300.0, 20.0),
        Step::Place(0.0, 350.0, 90.0),
    ];
    arrays::copy_steps(&mut s.doc, &sel, &steps, [500.0, 500.0], c).ok()?;
    Some(Did::copied())
}

/// A live array made, laid out again, and flattened or taken away.
pub fn array(s: &mut Stage) -> Option<Did> {
    let (sel, g) = (s.some(), s.grid());
    let made = match s.r.chance(2) {
        true => arrays::create_for(&mut s.doc, &sel, g.clone(), false).is_ok(),
        false => groups::array(&mut s.doc, &sel, g.clone()).is_ok(),
    };
    let id = s.doc.data().arrays.last().filter(|_| made)?.id;
    match s.r.below(4) {
        0 => {
            let wider = GridArray { sx: 720.0, ..g };
            arrays::update(&mut s.doc, id, wider, false).ok()?;
        }
        1 => {
            arrays::remove(&mut s.doc, id).ok()?;
        }
        _ => {
            arrays::flatten(&mut s.doc, id).ok()?;
        }
    }
    Some(Did::copied())
}

pub fn copy_groups(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    let by = [500.0, 41.0];
    let answer = match s.r.chance(2) {
        true => groups::duplicate_independent(&mut s.doc, &sel, by),
        false => groups::duplicate_linked(&mut s.doc, &sel, by),
    };
    s.answered(answer)?;
    Some(Did::copied())
}

pub fn group(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    if s.r.chance(4) {
        part::make_part(&mut s.doc, &sel).ok()?;
    } else {
        let answer = groups::group(&mut s.doc, &sel);
        s.answered(answer)?;
    }
    Some(Did::regrouped())
}

pub fn ungroup(s: &mut Stage) -> Option<Did> {
    let sel = Selection::from([s.group()?]);
    if s.r.chance(3) {
        part::break_into_shapes(&mut s.doc, &sel).ok()?;
    } else {
        let answer = groups::ungroup(&mut s.doc, &sel);
        s.answered(answer)?;
    }
    Some(Did::regrouped())
}

pub fn unlink(s: &mut Stage) -> Option<Did> {
    let sel = Selection::from([s.group()?]);
    if s.r.chance(3) {
        part::make_unique(&mut s.doc, &sel).ok()?;
    } else {
        let answer = groups::unlink(&mut s.doc, &sel);
        s.answered(answer)?;
    }
    Some(Did::regrouped())
}

pub fn add_to_group(s: &mut Stage) -> Option<Did> {
    let (sel, to) = (s.some(), s.group()?);
    let answer = groups::add_to_group(&mut s.doc, &sel, to);
    s.answered(answer)?;
    Some(Did::regrouped())
}

pub fn remove_from_group(s: &mut Stage) -> Option<Did> {
    let all: Vec<Vec<ObjectId>> = (s.doc.data().parts.iter())
        .map(|p| p.loops.iter().map(|l| l.id).collect())
        .collect();
    let of_one = s.r.of(&all)?;
    let one = s.r.of(&of_one)?;
    let answer = groups::remove_from_group(&mut s.doc, &[one].into());
    s.answered(answer)?;
    Some(Did::regrouped())
}

/// A shape of an opened group is moved, which moves it in every copy.
pub fn session(s: &mut Stage) -> Option<Did> {
    let top = s.group()?;
    let mut sub = parts::edit_session(s.doc.data(), top)?;
    let plain = |l: &&LoopData| l.grp.is_none();
    let ids: Vec<ObjectId> = sub.loops.iter().filter(plain).map(|l| l.id).collect();
    let id = s.r.of(&ids)?;
    let l = sub.loops.iter_mut().find(|l| l.id == id)?;
    shapes::translate(l, 0.5, 0.25);
    let mut opened = drawing::document(sub);
    let sub = std::mem::replace(&mut opened, drawing::document(shapes::blank_project().data));
    if s.r.chance(2) {
        part::commit_session(&mut s.doc, top, "Group", sub.data()).ok()?;
    } else {
        let tabs = parts::even_tabs::Tabs::Known;
        part::commit_session_with(&mut s.doc, top, "Group", sub.data(), tabs).ok()?;
    }
    let d = s.before();
    let at = d.instances.iter().find(|i| i.id == top)?.clone();
    let (o, by) = ([at.x, at.y], [at.x + 0.5, at.y + 0.25]);
    let local = [parts::to_local(&at, o), parts::to_local(&at, by)];
    let by = [local[1][0] - local[0][0], local[1][1] - local[0][1]];
    let defs = Defs::new(d);
    let places: Vec<(ObjectId, PartInstance)> = (d.instances.iter())
        .flat_map(|i| {
            defs.levels(i)
                .into_iter()
                .map(|l| (i.id, l.place.into_owned()))
        })
        .collect();
    Some(Did {
        to: Box::new(move |s, p| {
            let at = places
                .iter()
                .find(|(t, i)| Some(*t) == s.top && Some(i.id) == s.within);
            let Some((_, at)) = at.filter(|_| s.shape == id || s.from == [id]) else {
                return p;
            };
            let q = parts::to_local(at, p);
            parts::to_world(at, [q[0] + by[0], q[1] + by[1]])
        }),
        ..Did::edit()
    })
}

pub fn delete(s: &mut Stage) -> Option<Did> {
    let sel = s.some();
    commands::delete_selection(&mut s.doc, &sel).ok()?;
    let gone = &s.gone() | &sel;
    Some(Did::regrouped().gone(gone))
}

pub fn skip(s: &mut Stage) -> Option<Did> {
    let sel = Selection::from([s.group()?]);
    let skip = s.r.chance(2);
    part::set_skip(&mut s.doc, &sel, skip).ok()?;
    Some(Did::edit())
}

pub fn import(s: &mut Stage) -> Option<Did> {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="40mm" viewBox="0 0 40 40"><path fill="none" stroke="#000" d="M5 5 H 30 V 30 Z"/></svg>"##;
    let drawing = patiocnc_core::svg::import(svg.as_bytes()).ok()?;
    let answer = groups::import(&mut s.doc, drawing, "Drawing", [900.0, 900.0]);
    s.answered(answer)?;
    Some(Did::edit())
}

pub fn inlay(s: &mut Stage) -> Option<Did> {
    let closed = |l: &&LoopData| l.closed() && l.grp.is_none();
    let all: Vec<_> = (s.doc.data().loops.iter())
        .filter(closed)
        .map(|l| l.id)
        .collect();
    let sel = Selection::from([s.r.of(&all)?]);
    if s.r.chance(2) {
        commands::linked::add_inlay(&mut s.doc, &sel, None).ok()?;
    } else {
        project::add_inlay(&mut s.doc, &sel).ok()?;
    }
    let op = |f: &Feature| match f {
        Feature::InlayPlug { pocket, plug, .. } => Some((*pocket, *plug)),
        _ => None,
    };
    let linked = s.doc.data().groups.iter().filter_map(|g| g.linked.as_ref());
    if let Some((pocket, plug)) = linked.filter_map(op).next() {
        let place = boards::plug_place(s)?;
        let _ = project::put_plug_on_sheet(&mut s.doc, pocket, plug, &place);
    }
    Some(Did::edit())
}

/// An inlay whose plug is not linked is put somewhere else.
pub fn plug_moved(s: &mut Stage) -> Option<Did> {
    let ops = &s.doc.data().ops;
    let pair = |w: &[Operation]| {
        let kinds = [w[0].p.kind, w[1].p.kind];
        (kinds == [OpKind::Inlay, OpKind::Plug]).then_some((w[0].id, w[1].id))
    };
    let all: Vec<_> = ops.windows(2).filter_map(pair).collect();
    let linked = |id| {
        let is = |g: &ShapeGroup| matches!(&g.linked, Some(Feature::InlayPlug { plug, .. }) if *plug == id);
        let d = s.doc.data();
        d.groups.iter().any(is) || d.parts.iter().any(|p| p.groups.iter().any(is))
    };
    let all: Vec<_> = all.into_iter().filter(|x| !linked(x.1)).collect();
    let (pocket, plug) = s.r.of(&all)?;
    let place = boards::plug_place(s)?;
    let was = seen::seen(s.doc.data());
    project::put_plug_on_sheet(&mut s.doc, pocket, plug, &place).ok()?;
    let (mut by, mut changed) = (std::collections::BTreeMap::new(), false);
    let now = seen::seen(s.doc.data());
    for (b, a) in was.iter().filter_map(|b| {
        let same = |a: &&Seen| (a.shape, a.within, a.nth) == (b.shape, b.within, b.nth);
        now.iter().find(same).map(|a| (b, a))
    }) {
        let (p, q) = (b.line.middle(), a.line.middle());
        let way = [q[0] - p[0], q[1] - p[1]];
        let there = |(p, q): (&P, &P)| far([p[0] + way[0], p[1] + way[1]], *q) < 0.005;
        let same = a.line.pts.len() == b.line.pts.len();
        // (its pocket can have changed since it was made)
        changed |= !same || !b.line.pts.iter().zip(&a.line.pts).all(there);
        by.insert((b.shape, b.within), way);
    }
    let of = move |s: &Seen| by.get(&(s.shape, s.within)).copied().unwrap_or([0.0; 2]);
    let did = Did {
        to: Box::new(move |s, p| [p[0] + of(s)[0], p[1] + of(s)[1]]),
        ..Did::edit()
    };
    Some(did.named(match changed {
        true => "a plug not linked, of a changed pocket",
        false => "a plug not linked",
    }))
}

pub fn detach(s: &mut Stage) -> Option<Did> {
    let (sel, op) = (s.some(), s.op()?.id);
    // a shape in a group is cut in all its copies or in none
    let all = seen::seen(s.doc.data());
    let of = |x: &&Seen| goes(&sel, x);
    let shapes: Selection = all.iter().filter(of).map(|x| x.shape).collect();
    let on: usize = (all.iter().filter(|x| shapes.contains(&x.shape)))
        .map(|x| x.tabs.iter().filter(|t| t.0 == op).count())
        .sum();
    if s.r.chance(2) {
        points_detach(s, &sel, op)?;
    } else {
        let intent = panel::Intent::UseShapes(sel, op, Membership::Remove);
        panel::apply(&mut s.doc, &intent).ok()?;
    }
    Some(Did::edit().sets(on))
}

fn points_detach(s: &mut Stage, sel: &Selection, op: OperationId) -> Option<bool> {
    Some(commands::drawing::detach(&mut s.doc, sel, op).ok()?.value)
}

/// The operations panel: what changes no shape and no tab.
pub fn operations(s: &mut Stage) -> Option<Did> {
    use panel::Intent;
    let (sel, o) = (s.some(), s.op()?);
    let deeper = Operation {
        p: OpParams {
            depth: o.p.depth + 0.1,
            ..o.p.clone()
        },
        ..o.clone()
    };
    let layer = s.doc.data().all_layers()[0].clone();
    let ids: Vec<ObjectId> = sel.iter().copied().collect();
    let mut stock = s.doc.data().stock.clone();
    stock.w -= 1.0;
    // (the deepest fingers that fit the smallest plates)
    stock.t = s.r.from(3.0, 10.0);
    let sheet = all(s.doc.data()).last().map(|x| (x.id, x.stock.clone()))?;
    let sheet = (
        sheet.0,
        Stock {
            h: sheet.1.h + 1.0,
            ..sheet.1
        },
    );
    let intent = match s.r.below(13) {
        0 => Intent::AddOperation(sel, OpKind::Pocket),
        1 => Intent::AddLayerOperation(layer.id, OpKind::Pocket),
        2 => Intent::Operation(Box::new(deeper)),
        3 => Intent::Operations(vec![o.id], multiop::Edit::Depth(2.0)),
        4 => Intent::ActivateOperation(o.id),
        5 => Intent::ReorderOperation(o.id, 0),
        6 => Intent::ShiftOperation(o.id, 1),
        7 => Intent::Hidden(ids, s.r.chance(2)),
        8 => Intent::Name(ids, "Name".into()),
        9 => Intent::Stock(stock),
        10 => Intent::UseShapes(sel, o.id, Membership::Add),
        // as wide as it can be without the others in its way
        11 => Intent::Sheet(sheet.0, sheet.1),
        _ => Intent::AddLayer,
    };
    panel::apply(&mut s.doc, &intent).ok()?;
    s.doc.end_continuous();
    let did = cut_again(s, |_| true, false);
    Some(if matches!(intent, Intent::Stock(_)) {
        // (a slot for a divider can go with it)
        did.named("project::set_stock").fewer()
    } else {
        did
    })
}

/// The stock in another thickness: typed, or dragged through others and back to what it was. A slot for a divider can go with it.
pub fn thickness(s: &mut Stage) -> Option<Did> {
    let was = s.doc.data().stock.clone();
    let of = |t: f64| Stock { t, ..was.clone() };
    let some = |s: &mut Stage| s.r.of(&[3.0, 4.0, 5.0, 6.0, 9.0, 12.0]);
    if s.r.chance(2) {
        let t = some(s)?;
        project::set_stock(&mut s.doc, of(t), false).ok()?;
        return Some(cut_again(s, |_| true, false).fewer());
    }
    let mut at = was.t;
    let to = [some(s)?, some(s)?, was.t];
    for to in to {
        while at != to {
            at += (to - at).clamp(-0.7, 0.7);
            project::set_stock(&mut s.doc, of(at), true).ok()?;
        }
    }
    s.doc.end_continuous();
    Some(cut_again(s, |_| true, true).fewer())
}

/// Another thickness made the boxes and finger joints among the shapes `of` again.
fn cut_again(s: &Stage, of: impl Fn(ObjectId) -> bool, dragged: bool) -> Did {
    let d = s.doc.data();
    let boxes = |g: &[ShapeGroup]| -> Vec<i64> {
        let made = g.iter().filter(|g| g.generated.is_some());
        made.map(|g| g.id).collect()
    };
    // (one that could not be cut again has no fingers now)
    let had = |id| {
        s.before()
            .loops
            .iter()
            .any(|l| l.id == id && l.fj.is_some())
    };
    let drawing = std::iter::once((&d.loops, &d.groups));
    let plates = drawing.chain(d.parts.iter().map(|p| (&p.loops, &p.groups)));
    let plates = plates.flat_map(|(loops, groups)| {
        let made = boxes(groups);
        let in_box = move |l: &LoopData| l.grp.is_some_and(|g| made.contains(&g));
        let is = move |l: &&LoopData| l.fj.is_some() || had(l.id) || in_box(l);
        loops.iter().filter(is).map(|l| l.id)
    });
    let plates = plates.filter(|id| of(*id));
    Did::edit().again(plates.collect(), made::plates(s.before(), d, dragged))
}

pub fn more_operations(s: &mut Stage) -> Option<Did> {
    let o = s.op()?;
    match s.r.below(4) {
        0 => {
            project::duplicate_operation(&mut s.doc, o.id).ok()?;
        }
        1 => {
            let sel = s.some();
            commands::add_operation(&mut s.doc, &sel, OpKind::Pocket).ok()?;
        }
        2 => {
            commands::edit_operation(&mut s.doc, None, o.id, false, |o| o.p.depth += 0.1).ok()?;
        }
        _ => {
            let p = patiocnc_core::op_presets::Preset::capture("One".into(), &o, s.doc.data())?;
            let sel = s.some();
            project::apply_preset(&mut s.doc, &p, &sel).ok()?;
        }
    }
    Some(Did::edit())
}

pub fn layers(s: &mut Stage) -> Option<Did> {
    let ids: Vec<ObjectId> = s.some().into_iter().collect();
    let layer = s.doc.data().all_layers().last()?.id;
    if s.doc.data().layers.is_empty() {
        panel::apply(&mut s.doc, &panel::Intent::AddLayer).ok()?;
    } else if s.r.chance(4) {
        project::delete_layer(&mut s.doc, layer).ok()?;
    }
    project::move_to_layer(&mut s.doc, &ids, layer).ok()?;
    Some(Did::edit())
}

/// A tab is added, moved and taken away again, and one more is added.
pub fn tab(s: &mut Stage) -> Option<Did> {
    let op = s.op()?;
    let id = {
        let on = |l: &&LoopData| l.closed() && l.pt.is_none() && l.uses_operation(op.id);
        let all: Vec<_> = s.doc.data().loops.iter().filter(on).map(|l| l.id).collect();
        s.r.of(&all)?
    };
    let line = seen::Line::of(seen::shape(s.doc.data(), id)?);
    let n = op.p.tab_pts.as_ref().map_or(0, Vec::len);
    let at = |s: &mut Stage| {
        let p = line.at(s.r.unit() * line.len());
        shapes::tab_anchor(&s.doc.data().loops, id, p)
    };
    let (a, b) = (at(s)?, at(s)?);
    tabs::add(&mut s.doc, op.id, a).ok()?;
    tabs::drag(&mut s.doc, op.id, n, b).ok()?;
    s.doc.end_continuous();
    if s.r.chance(2) {
        tabs::remove(&mut s.doc, op.id, n).ok()?;
        return Some(Did::edit());
    }
    // on every copy of an array
    let copies = seen::seen(s.doc.data())
        .iter()
        .filter(|x| x.shape == id)
        .count();
    Some(Did::edit().sets(copies))
}

/// Tabs and a start on an outline that follows another.
pub fn made_tabs(s: &mut Stage) -> Option<Did> {
    let op = s.op()?.id;
    let made = seen::made(s.doc.data());
    let loose = |l: &&LoopData| made.contains(&l.id) && l.closed();
    let all: Vec<_> = s
        .doc
        .data()
        .loops
        .iter()
        .filter(loose)
        .map(|l| l.id)
        .collect();
    let id = s.r.of(&all)?;
    assign(&mut s.doc, &[id], op);
    s.settled();
    mark(&mut s.doc, &mut s.r, id);
    // three tabs for each operation, and the start that was there and the new one
    let ops = drawing::holding(s.doc.data()).len();
    Some(Did::edit().sets(3 * ops + 2))
}

/// The same on a shape in a group, in all its copies.
pub fn group_tab(s: &mut Stage) -> Option<Did> {
    let op = s.op()?.id;
    let all: Vec<Seen> = seen::seen(s.doc.data())
        .into_iter()
        .filter(|x| x.line.closed && x.top.is_some() && x.top == x.within)
        .collect();
    let x = s.r.of(&all)?;
    if !seen::shape(s.doc.data(), x.shape)?.uses_operation(op) {
        return None;
    }
    let copies = all.iter().filter(|y| y.shape == x.shape).count();
    let part = (s.doc.data().parts.iter()).find(|p| p.loops.iter().any(|l| l.id == x.shape))?;
    let (id, n) = (part.id, part.tabs.len());
    let (a, b) = (s.r.unit(), s.r.unit());
    let at = |f: f64| x.line.at(f * x.line.len());
    if !tabs::add_part_tab(&mut s.doc, op, x.shape, x.top?, at(a))
        .ok()?
        .value
    {
        return Some(Did::edit());
    }
    tabs::drag_part_tab(&mut s.doc, id, n, x.shape, x.top?, at(b)).ok()?;
    s.doc.end_continuous();
    if s.r.chance(2) {
        tabs::remove_part_tab(&mut s.doc, id, n).ok()?;
        return Some(Did::edit());
    }
    // a group that is in another group too has more
    Some(Did::edit().sets(copies.max(1) * 4))
}

pub fn start(s: &mut Stage) -> Option<Did> {
    let all: Vec<Seen> = (seen::seen(s.doc.data()).into_iter())
        .filter(|x| x.line.closed && x.top == x.within)
        .collect();
    let x = s.r.of(&all)?;
    let p = x.line.at(s.r.unit() * x.line.len());
    let copies = seen::seen(s.doc.data())
        .iter()
        .filter(|y| y.shape == x.shape)
        .count();
    match x.top {
        None => {
            let l = seen::shape(s.doc.data(), x.shape)?;
            let at = Some(seen::place_on(l, p)?);
            generate::drag_start(&mut s.doc, x.shape, at, true).ok()?;
            s.doc.end_continuous();
        }
        Some(top) => {
            generate::drag_feature_start(&mut s.doc, x.shape, top, p).ok()?;
            s.doc.end_continuous();
            if s.r.chance(2) {
                generate::reset_feature_start(&mut s.doc, x.shape).ok()?;
            }
        }
    }
    Some(Did::edit().sets(copies))
}

/// Undo and redo bring back what was there, to the bit.
pub fn undone(s: &mut Stage) -> Option<Did> {
    let now = s.doc.data().clone();
    let n = 1 + s.r.below(3);
    let steps = (0..n)
        .take_while(|_| s.doc.undo(Scope::All).is_some())
        .count();
    for _ in 0..steps {
        s.doc.redo(Scope::All)?;
    }
    // which operation is open is no step
    let now = ProjectData {
        act: s.doc.data().act,
        ..now
    };
    assert!(*s.doc.data() == now, "undone and redone otherwise");
    Some(Did::edit())
}

pub fn reopened(s: &mut Stage) -> Option<Did> {
    let text = save_project(s.doc.file()).expect("saves");
    let file = load_project(&text).expect("opens");
    assert!(file.data == *s.doc.data(), "opened otherwise");
    s.doc = patiocnc_core::document::Document::new(file, String::new());
    Some(Did::edit())
}
