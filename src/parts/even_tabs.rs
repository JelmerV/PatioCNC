//! The even tabs of an operation as tabs placed by hand, for what is outside the opened group: an operation places all its tabs one
//! way, so when the group editor switches one to tabs placed by hand, the shapes it does not show need theirs where they were cut.
use super::{shape_world, to_local, to_world};
use crate::expand::for_cutting;
use crate::ids::{ObjectId, OperationId};
use crate::model::{
    GridArray, LoopData, Operation, PartDef, PartInstance, PartTabPt, ProjectData, TabPt, Tool,
};
use crate::moves::Move;
use crate::nesting::{self, Defs};
use crate::shapes::{self, places::nearest as nearest_place};
use crate::sheets;
use crate::toolpath::{Cache, Cancel, TabMark};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// Most points of the shapes of an operation for which its tabs are looked up in its toolpath. Above it they are spread along the
/// outlines, as the switch in the drawing does.
const MAX_POINTS: usize = 200_000;
/// A tab this near (mm) to where it was is in the same place.
const SAME: f64 = 0.01;

/// The tabs of one operation outside the opened group.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Outside {
    loose: Vec<TabPt>,
    parts: Vec<(ObjectId, Vec<PartTabPt>)>,
    /// The definitions with copies on which the tabs were not all in the same places, as on a turned one. They have one set now.
    pub moved: Vec<ObjectId>,
    /// They could not be looked up, and are spread along the outlines instead.
    pub spread: bool,
}

/// A line piece (mm).
type Edge = [[f64; 2]; 2];

/// What the tabs are worked out from.
#[derive(Debug, Clone, PartialEq)]
struct From {
    op: Operation,
    tools: Vec<Tool>,
    loops: Vec<LoopData>,
    parts: Vec<PartDef>,
    instances: Vec<PartInstance>,
    arrays: Vec<GridArray>,
    opened: ObjectId,
}

/// The tabs and what they were worked out from.
type Known = (From, Arc<Outside>);

/// What to do about the tabs outside the opened group when its drawing is written back.
#[derive(Clone, Copy)]
pub enum Tabs<'a> {
    /// They are not asked for: an operation that places its tabs by hand since the group was opened has none there. Never for a program
    /// or a file.
    Leave,
    /// Those found before. Any other are spread along the outlines.
    Known,
    /// Look them up and remember them; not when it was cancelled.
    Find(&'a Cancel),
    /// Look no further: any not found by now are spread along the outlines, and that is remembered.
    GiveUp,
}

/// What of the group editor's drawing decides where the tabs outside the group are: as long as it stays the same, so do they.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    ops: Vec<Operation>,
    tools: Vec<Tool>,
}

/// See [`Asked`]; `sub` is the group editor's drawing.
pub fn asked(sub: &ProjectData) -> Asked {
    let by_hand = sub.ops.iter().filter(|o| o.p.tab_pts.is_some());
    Asked {
        ops: by_hand.map(evenly).collect(),
        tools: sub.tools.clone(),
    }
}

/// `o` with even tabs: only where they are is asked, not whether they are placed now, nor how high they are.
fn evenly(o: &Operation) -> Operation {
    let mut op = o.clone();
    (op.p.tab_pts, op.p.tabs, op.p.tab_h) = (None, true, Some(0.1));
    op
}

/// The tabs last worked out for an open group, by operation: the project around it does not change while it is open, but it is asked
/// for after every edit there.
#[derive(Debug, Clone, Default)]
pub struct Memo(Arc<Mutex<HashMap<OperationId, Known>>>);

impl Memo {
    /// Whether it is the same one: each opened group has its own.
    pub fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// The tabs to go by for `from`: `found`, or those already known. The first answer stays, whatever a lookup given up on still finds.
    /// What a lookup finds that was `stopped` is not remembered: the one in its place may be done already, and that is the one asked for.
    fn keep(
        &self,
        op: OperationId,
        from: From,
        found: Arc<Outside>,
        stopped: impl Fn() -> bool,
    ) -> Arc<Outside> {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, first)) = known.get(&op).filter(|(was, _)| *was == from) {
            return Arc::clone(first);
        }
        // asked with the lock held: it is stopped before the next one starts
        if !stopped() {
            known.insert(op, (from, Arc::clone(&found)));
        }
        found
    }
}

/// It holds nothing that is not worked out from the project.
impl PartialEq for Memo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The operations that the group editor's drawing `sub`, opened at `inst` of `d`, switched from even tabs to tabs placed by hand, with
/// the tabs of what is outside the group.
pub(crate) fn switched(
    d: &ProjectData,
    inst: &PartInstance,
    sub: &ProjectData,
    tabs: Tabs,
) -> Vec<(OperationId, Arc<Outside>)> {
    let done = Cancel::new();
    let cancel = match tabs {
        Tabs::Leave => return vec![],
        Tabs::Find(cancel) => cancel,
        Tabs::Known | Tabs::GiveUp => {
            done.cancel();
            &done
        }
    };
    let memo = sub.opened.as_ref().map(|o| o.tabs.clone());
    let memo = memo.unwrap_or_default();
    by_hand_now(d, sub)
        .map(|o| {
            let from = From {
                op: evenly(o),
                tools: sub.tools.clone(),
                loops: d.loops.clone(),
                parts: d.parts.clone(),
                instances: d.instances.clone(),
                arrays: d.arrays.clone(),
                opened: inst.part,
            };
            // not held while it works: the window asks too
            let known = || memo.0.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, tabs)) = known().get(&o.id).filter(|(was, _)| *was == from) {
                return (o.id, Arc::clone(tabs));
            }
            let found = Arc::new(outside(d, &from, cancel));
            let stopped = || cancel.is_cancelled() && !matches!(tabs, Tabs::GiveUp);
            (o.id, memo.keep(o.id, from, found, stopped))
        })
        .collect()
}

/// The operations that place their tabs evenly in `d` and by hand in the group editor's drawing `sub`.
fn by_hand_now<'a>(
    d: &'a ProjectData,
    sub: &'a ProjectData,
) -> impl Iterator<Item = &'a Operation> {
    let listed = |o: &&Operation| o.p.tab_pts.is_some();
    let was = move |id| d.ops.iter().filter(listed).any(|o| o.id == id);
    sub.ops.iter().filter(listed).filter(move |o| !was(o.id))
}

/// Whether writing `sub` back into `d` looks up where the even tabs of an operation are, which takes as long as its toolpath: the
/// window has that done beside it first.
pub fn asks(d: &ProjectData, sub: &ProjectData) -> bool {
    by_hand_now(d, sub).next().is_some()
}

/// Gives `d` the tabs of operation `op` outside the group that was opened. `own`: the definitions that the editor wrote.
pub(crate) fn place(
    d: &mut ProjectData,
    op: OperationId,
    tabs: &Outside,
    own: impl Fn(ObjectId) -> bool,
) {
    for o in d.ops.iter_mut().filter(|o| o.id == op) {
        o.p.tab_pts = Some(tabs.loose.clone());
    }
    for (id, made) in tabs.parts.iter().filter(|(id, _)| !own(*id)) {
        for p in d.parts.iter_mut().filter(|p| p.id == *id) {
            p.tabs.retain(|t| t.op != op);
            p.tabs.extend(made);
        }
    }
}

/// One cut placement of a shape: the group's placement and definition, none for a loose shape.
type Placed = (ObjectId, Option<(PartInstance, ObjectId)>);
/// The tabs on one of them (mm on the stock).
type Held = (Placed, Vec<[f64; 2]>);

fn outside(d: &ProjectData, from: &From, cancel: &Cancel) -> Outside {
    let op = from.op.id;
    let n = from.op.p.tab_n.unwrap_or(4.0).round().max(1.0) as usize;
    let mut d = d.clone();
    (d.ops, d.tools) = (vec![from.op.clone()], from.tools.clone());
    let holds = |l: &LoopData| l.uses_operation(op) && l.closed() && l.pt.is_none();
    let inside = nesting::reachable_from(&d, [from.opened]);
    let parts: Vec<&PartDef> = (d.parts.iter())
        .filter(|p| !inside.contains(&p.id) && p.loops.iter().any(holds))
        .collect();
    if parts.is_empty() && !d.loops.iter().any(holds) {
        return Outside::default();
    }
    let found = cut(&d, op, cancel);
    let mut out = Outside {
        spread: found.is_none(),
        ..Outside::default()
    };
    let mut by_shape: HashMap<ObjectId, Vec<&Held>> = HashMap::new();
    for one in found.iter().flatten() {
        by_shape.entry(one.0 .0).or_default().push(one);
    }
    let of_shape = |id: ObjectId| by_shape.get(&id).into_iter().flatten().copied();
    for l in d.loops.iter().filter(|l| holds(l)) {
        let at = of_shape(l.id).find(|((_, of), _)| of.is_none());
        let at = at.map(|(_, at)| at.clone());
        let one = std::slice::from_ref(l);
        let at = at.unwrap_or_else(|| shapes::auto_tab_points(one, op, n));
        out.loose
            .extend((at.into_iter()).filter_map(|p| shapes::tab_anchor(one, l.id, p)));
    }
    for p in parts {
        let mut tabs = vec![];
        let mut moved = false;
        for l in p.loops.iter().filter(|l| holds(l)) {
            let of = |((_, of), at): &Held| {
                let (place, part) = of.as_ref()?;
                (*part == p.id).then(|| (place.clone(), at.clone()))
            };
            let mut copies = of_shape(l.id).filter_map(of);
            let at: Vec<[f64; 2]> = match copies.next() {
                Some((place, at)) => {
                    let near = |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < SAME;
                    let own: Vec<_> = at.iter().map(|q| to_local(&place, *q)).collect();
                    moved |= copies.any(|(place, at)| {
                        let there: Vec<_> = own.iter().map(|q| to_world(&place, *q)).collect();
                        at.len() != there.len()
                            || !at.iter().all(|q| there.iter().any(|t| near(q, t)))
                    });
                    own
                }
                None => shapes::auto_tab_points(std::slice::from_ref(l), op, n),
            };
            let on = |p| {
                Some(PartTabPt {
                    op,
                    s: l.id,
                    place: nearest_place(l, p)?,
                })
            };
            tabs.extend(at.into_iter().filter_map(on));
        }
        if moved {
            out.moved.push(p.id);
        }
        out.parts.push((p.id, tabs));
    }
    out
}

/// Where the only operation of `d` leaves its even tabs (mm on the stock), by the shape they are on; the copies of a live array are
/// left out. None when it has no toolpath, or too large a one to try, or when cancelled.
fn cut(d: &ProjectData, op: OperationId, cancel: &Cancel) -> Option<Vec<Held>> {
    cancel.check().ok()?;
    let e = for_cutting(d);
    let (mut plain, from) = (e.data.into_owned(), e.provenance);
    // what lies beside several sheets is not cut
    let places = sheets::Places::new(d);
    let lies_on = |l: &LoopData| places.of(shapes::bbox(l)?);
    let used: HashSet<usize> = (plain.loops.iter().enumerate())
        .filter(|(_, l)| l.uses_operation(op) && lies_on(l).is_some())
        .map(|(k, _)| k)
        .collect();
    let points: usize = used.iter().map(|&k| plain.loops[k].pts.len() / 2).sum();
    if points > MAX_POINTS {
        return None;
    }
    // what they are made from is not asked here
    plain.loops.iter_mut().for_each(|l| l.grp = None);
    plain.groups.clear();
    let units = crate::model::Units::Metric;
    let made = sheets::generate_cached(&plain, units, &Cache::new(), cancel).ok()?;
    let boxes: Vec<(usize, [f64; 4])> = (plain.loops.iter().enumerate())
        .filter(|(k, l)| used.contains(k) && l.closed())
        .filter_map(|(k, l)| Some((k, shapes::bbox(l)?)))
        .collect();
    let mut on: HashMap<usize, Vec<[f64; 2]>> = HashMap::new();
    for sheet in &made {
        // its program counts from its own corner
        let corner = sheets::all(d).get(sheet.index).map(|s| [s.x, s.y])?;
        // the tabs are made in the order of the moves, so the pass of each is looked for from that of the one before
        let mut from_move = 0;
        for m in &sheet.out.tab_marks {
            cancel.check().ok()?;
            let mid = [m.mid[0] + corner[0], m.mid[1] + corner[1]];
            let mut best: Option<(usize, f64)> = None;
            for (k, b) in &boxes {
                let gap = |i: usize| (b[i] - mid[i]).max(mid[i] - b[i + 2]).max(0.0);
                if best.is_some_and(|(_, d)| gap(0).hypot(gap(1)) >= d) {
                    continue;
                }
                if let Some((_, d, _)) = shapes::nearest_on_loop(&plain.loops[*k], mid) {
                    if best.is_none_or(|(_, was)| d < was) {
                        best = Some((*k, d));
                    }
                }
            }
            if let Some((k, _)) = best {
                let mut there = plain.loops[k].clone();
                shapes::translate(&mut there, -corner[0], -corner[1]);
                let [x, y] = held_at(&there, &sheet.out.moves, m, &mut from_move);
                on.entry(k)
                    .or_default()
                    .push([x + corner[0], y + corner[1]]);
            }
        }
    }
    let defs = Defs::new(d);
    let mut levels = HashMap::new();
    let placed = |(k, l): (usize, &LoopData)| {
        let r = from.get(k).filter(|r| r.cell.is_none())?;
        let of = match r.instance {
            None => None,
            Some(id) => {
                let i = d.instances.iter().find(|i| i.id == id)?;
                let levels = levels.entry(id).or_insert_with(|| defs.levels(i));
                // a nested group in linked copies is there more than once by the same id
                let level = levels.iter().find(|level| {
                    let own = level.part.loops.iter().find(|q| q.id == r.shape);
                    Some(level.place.id) == r.within
                        && own.is_some_and(|q| shape_world(&level.place, q).pts == l.pts)
                })?;
                Some((level.place.clone().into_owned(), level.part.id))
            }
        };
        Some(((r.shape, of), on.remove(&k).unwrap_or_default()))
    };
    let shapes = plain.loops.iter().enumerate();
    Some(
        shapes
            .filter(|(k, _)| used.contains(k))
            .filter_map(placed)
            .collect(),
    )
}

/// The point of the outline of `l` for a tab placed by hand that the generator cuts at the mark `m`, or as near to it as it goes: it
/// puts such a tab at the point of the toolpath nearest to it. Straight beside the mark is right but for near a corner of the path.
fn held_at(l: &LoopData, moves: &[Move], m: &TabMark, from: &mut usize) -> [f64; 2] {
    let path = around(moves, m.mid, from);
    let miss = |p: [f64; 2]| {
        let foot = path.iter().map(|e| nearest(e, p));
        let foot = foot.min_by(|(_, a), (_, b)| a.total_cmp(b));
        foot.map_or(0.0, |(q, _)| (q[0] - m.mid[0]).hypot(q[1] - m.mid[1]))
    };
    let mut best = beside(l, m.mid, m.dir).unwrap_or(m.mid);
    let mut off = miss(best);
    // looked for along the outline
    let long = m.dir[0].hypot(m.dir[1]).max(1e-9);
    for k in (1..=40).flat_map(|k| [k, -k]) {
        if off < 0.001 {
            break;
        }
        let t = f64::from(k) * 0.025 / long;
        let by = [m.mid[0] + t * m.dir[0], m.mid[1] + t * m.dir[1]];
        let Some((q, _, _)) = shapes::nearest_on_loop(l, by) else {
            continue;
        };
        let there = miss(q);
        if there < off {
            (best, off) = (q, there);
        }
    }
    best
}

/// The straight moves of a pass from 3 mm before to 3 mm after the point `mid` of it, looked for from the move `from` on, which it
/// becomes.
fn around(moves: &[Move], mid: [f64; 2], from: &mut usize) -> Vec<Edge> {
    let edge = |k: usize| -> Option<Edge> {
        let m = moves.get(k).filter(|m| m.cut)?;
        Some([[m.from[0], m.from[1]], [m.to[0], m.to[1]]])
    };
    let long = |e: &Edge| (e[1][0] - e[0][0]).hypot(e[1][1] - e[0][1]);
    let on = |k: &usize| edge(*k).is_some_and(|e| long(&e) > 0.0 && nearest(&e, mid).1 < 0.002);
    let Some(at) = (*from..moves.len()).chain(0..*from).find(on) else {
        return vec![];
    };
    *from = at;
    let walk = |ks: &mut dyn Iterator<Item = usize>| {
        let mut left = 3.0;
        let mut out = vec![];
        for e in ks.map_while(edge) {
            if left <= 0.0 {
                break;
            }
            left -= long(&e);
            out.push(e);
        }
        out
    };
    let mut out = walk(&mut (0..at).rev());
    out.extend(edge(at));
    out.extend(walk(&mut (at + 1..moves.len())));
    out
}

/// The point of the line piece `e` nearest to `p`, and how far away it is.
fn nearest(e: &Edge, p: [f64; 2]) -> ([f64; 2], f64) {
    let d = [e[1][0] - e[0][0], e[1][1] - e[0][1]];
    let long = d[0] * d[0] + d[1] * d[1];
    let t = match long > 0.0 {
        true => (((p[0] - e[0][0]) * d[0] + (p[1] - e[0][1]) * d[1]) / long).clamp(0.0, 1.0),
        false => 0.0,
    };
    let q = [e[0][0] + t * d[0], e[0][1] + t * d[1]];
    (q, (p[0] - q[0]).hypot(p[1] - q[1]))
}

/// The point of the outline of `l` straight beside the point `mid` of the toolpath, which runs along `dir` there.
fn beside(l: &LoopData, mid: [f64; 2], dir: [f64; 2]) -> Option<[f64; 2]> {
    let pts: Vec<[f64; 2]> = (l.pts.chunks_exact(2))
        .map(|c| [c[0] as f64 / shapes::S, c[1] as f64 / shapes::S])
        .collect();
    let long = dir[0].hypot(dir[1]);
    if long < 1e-9 {
        return None;
    }
    // each corner in a frame at `mid`: along the path and beside it
    let (c, s) = (dir[0] / long, dir[1] / long);
    let turned = |p: &[f64; 2]| {
        let (x, y) = (p[0] - mid[0], p[1] - mid[1]);
        [x * c + y * s, y * c - x * s]
    };
    let mut best: Option<f64> = None;
    for k in 0..pts.len() {
        let (a, b) = (turned(&pts[k]), turned(&pts[(k + 1) % pts.len()]));
        if a[0] * b[0] > 0.0 || a[0] == b[0] {
            continue;
        }
        let off = a[1] + (b[1] - a[1]) * a[0] / (a[0] - b[0]);
        if best.is_none_or(|was| off.abs() < was.abs()) {
            best = Some(off);
        }
    }
    let off = best?;
    Some([mid[0] - off * s, mid[1] + off * c])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lookup that was stopped can still end, after the one that took its place: what that found stays.
    #[test]
    fn a_stopped_lookup_does_not_replace_the_answer_of_the_next() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![shapes::new_circle([50.0, 50.0], 20.0, None)];
        let all = [d.loops[0].id].into_iter().collect();
        shapes::add_operation(&mut d, &all, crate::opkind::OpKind::Outside);
        let op = |tab_w| {
            let mut op = d.ops[0].clone();
            op.p.tab_w = Some(tab_w);
            op
        };
        let from = |op: Operation| From {
            op,
            tools: vec![],
            loops: vec![],
            parts: vec![],
            instances: vec![],
            arrays: vec![],
            opened: ObjectId::NONE,
        };
        let found = |spread| {
            Arc::new(Outside {
                spread,
                ..Outside::default()
            })
        };
        let (memo, id) = (Memo::default(), op(3.0).id);
        let next = memo.keep(id, from(op(4.0)), found(false), || false);
        memo.keep(id, from(op(3.0)), found(true), || true);
        let kept = |w| memo.keep(id, from(op(w)), found(false), || true);
        assert!(Arc::ptr_eq(&next, &kept(4.0)));
        assert!(!kept(3.0).spread, "not known itself either");
    }
}
