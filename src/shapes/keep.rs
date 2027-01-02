//! What stays with a shape that an edit takes apart, or makes one of several: its manual tabs and its chosen start (rules 1 and 2 of
//! contract 7, `docs/plans/all-curves.md`). Such an edit says what each old shape became ([`Became`]) in a [`Succession`] and then
//! calls [`Succession::carry`]. What a place becomes on the same shape with another outline is worked out in [`super::places`]; a shape
//! on the drawing that goes on under its id needs nothing here, as the document follows it (`document::places`).
use super::nearest_on_loop;
use super::places::{
    among, as_curve_of, cut, following, moved_to, nearest, one_pass, point_at, Now, REACH_MM,
};
use crate::curve::Moves;
use crate::ids::ObjectId;
use crate::model::{LoopData, Operation, Place, ProjectData, TabPt};
use std::collections::{HashMap, HashSet};

type P = [f64; 2];
/// What became of places on shapes that go on under their ids.
type Went = HashMap<ObjectId, Vec<(Place, Now)>>;

/// Two tabs this near each other (mm) are at one place.
const ON_MM: f64 = 0.01;

fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// What became of the manual tabs that did not stay, in a step that says for each of them where it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Carried {
    /// How many went with the part of the outline they were on.
    pub(crate) gone: usize,
    /// How many came where another one was.
    pub(crate) merged: usize,
}

impl std::ops::AddAssign for Carried {
    fn add_assign(&mut self, more: Self) {
        self.gone += more.gone;
        self.merged += more.merged;
    }
}

/// The tabs `tabs` of one operation, each with whether an edit gave it its place: such a tab at the place of an earlier one is
/// that one, as is one an edit left alone where it put another.
fn once<'a>(
    tabs: impl Iterator<Item = (TabPt, bool)>,
    shape: impl Fn(&TabPt) -> Option<&'a LoopData>,
) -> Vec<TabPt> {
    let mut kept: Vec<(TabPt, bool, Option<P>)> = vec![];
    for (t, put) in tabs {
        let l = shape(&t);
        let p = l.and_then(|l| point_at(l, &t.place)).map(|p| p.0);
        let same = |(k, by, q): &(TabPt, bool, Option<P>)| {
            let near = || p.zip(*q).is_some_and(|(p, q)| far(p, q) <= ON_MM);
            let one = |l| one_pass(l, k.place, t.place);
            k.s == t.s && (put || *by) && near() && l.is_some_and(one)
        };
        if !kept.iter().any(same) {
            kept.push((t, put, p));
        }
    }
    kept.into_iter().map(|(t, ..)| t).collect()
}

/// What an edit made of a shape whose outline it replaced or took away. The edit knows it and says it; it is never found by looking
/// which shape is near.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Became {
    /// The same shape with another outline: it goes on under its id.
    Itself,
    /// These outlines, each made from it and others as an area, so that only where they lie says what they have of it. A part that none
    /// of them has was cut away.
    Pieces(Vec<ObjectId>),
    /// The same outline with more nodes, under its id: each of these segments was cut at this share of its length, in order.
    Cut(Vec<(usize, f64)>),
    /// Its segments went to these shapes, as the moves say (their pieces are the shapes here), among which the one with its id may be. A
    /// segment that went nowhere was cut away.
    Moved(Vec<ObjectId>, Moves),
    /// These outlines beside it at this distance (mm), among which the one with its id is. What had nothing of it beside it any more was
    /// cut away.
    Beside(Vec<ObjectId>, f64),
    /// It was joined into this shape, or was the same outline.
    Into(ObjectId),
    /// It was the same outline as this shape. The edit does not change that one, which may be locked or not selected: it takes the tabs
    /// of the operations it is linked to, which are kept in the operation, and nothing else.
    CopyOf(ObjectId),
    /// Nothing, or new shapes that do not take its tabs and start over.
    Gone,
}

/// What an edit made of every shape it replaced or took away.
#[derive(Clone, Debug, Default)]
#[must_use = "the manual tabs and starts are carried only by `carry`"]
pub(crate) struct Succession(Vec<(LoopData, Became)>);

impl Succession {
    /// The shape `old` became `became`.
    pub(crate) fn say(&mut self, old: LoopData, became: Became) {
        self.0.push((old, became));
    }

    /// Puts `new` in the place of the shape in `slot`, which goes on under its id.
    pub(crate) fn replace(&mut self, slot: &mut LoopData, new: LoopData) {
        let id = slot.id;
        let old = std::mem::replace(slot, LoopData { id, ..new });
        self.say(old, Became::Itself);
    }

    /// Puts the manual tabs and chosen starts of the old shapes on what became of them. `d` holds the new shapes with their final ids; whether it still holds the ones that go does not matter.
    /// Returns what became of the tabs that are on none of them.
    pub(crate) fn carry(self, d: &mut ProjectData) -> Carried {
        let mut out = Carried::default();
        if self.0.is_empty() {
            return out;
        }
        let at = places(&d.loops);
        let went = self.went(d, &at);
        self.starts(&mut d.loops, &at, &went);
        let olds: HashMap<ObjectId, &(LoopData, Became)> =
            self.0.iter().map(|s| (s.0.id, s)).collect();
        let mut lists = vec![];
        let mut linked = vec![];
        for (k, o) in d.ops.iter().enumerate() {
            let tabs = o.p.tab_pts.iter().flatten();
            if !tabs.clone().any(|t| olds.contains_key(&t.s)) {
                continue;
            }
            let place = |t: &TabPt| match olds.get(&t.s) {
                Some((old, became)) => {
                    let (i, t) = tab_to(d, &at, &went, o, t, old, became)?;
                    // (a tab of an operation that does not cut its shape waits there)
                    if !d.loops[i].uses_operation(o.id) && d.loops[i].id != old.id {
                        linked.push((i, o.id));
                    }
                    Some((t, true))
                }
                None => Some((*t, false)),
            };
            let of = |t: &TabPt| at.get(&t.s).map(|&i| &d.loops[i]);
            let had = tabs.clone().count();
            let there: Vec<_> = tabs.filter_map(place).collect();
            let stay = there.len();
            let list = once(there.into_iter(), of);
            out += Carried {
                gone: had - stay,
                merged: stay - list.len(),
            };
            lists.push((k, list));
        }
        for (k, list) in lists {
            d.ops[k].p.tab_pts = Some(list);
        }
        // its layer has the operation cut it already: the link is what lets it hold the tab
        for (i, op) in linked {
            d.loops[i].add_operation(op);
        }
        out
    }

    /// Where the places on each shape that goes on under its id are now.
    fn went(&self, d: &ProjectData, at: &HashMap<ObjectId, usize>) -> Went {
        let mut had: HashMap<ObjectId, Vec<Place>> = HashMap::new();
        for t in d.ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten()) {
            had.entry(t.s).or_default().push(t.place);
        }
        let itself = self.0.iter().filter(|s| s.1 == Became::Itself);
        let went = itself.filter_map(|(old, _)| {
            let had = had.remove(&old.id).unwrap_or_default();
            let had: Vec<Place> = had.into_iter().chain(old.start).collect();
            let new = &d.loops[*at.get(&old.id).filter(|_| !had.is_empty())?];
            let to = |now: &dyn Fn(Place) -> Now| had.iter().map(|p| (*p, now(*p))).collect();
            Some((old.id, following(old, new, to)))
        });
        went.collect()
    }

    fn starts(&self, loops: &mut [LoopData], at: &HashMap<ObjectId, usize>, went: &Went) {
        // (one that holds several of them has the start of any)
        let mut fresh: HashSet<ObjectId> = HashSet::new();
        for (old, became) in &self.0 {
            let ids = match became {
                Became::Itself | Became::Cut(_) => std::slice::from_ref(&old.id),
                Became::Pieces(ids) | Became::Moved(ids, _) | Became::Beside(ids, _) => ids,
                Became::Into(_) | Became::CopyOf(_) | Became::Gone => continue,
            };
            for (id, i) in ids.iter().filter_map(|id| Some((id, at.get(id)?))) {
                if fresh.insert(*id) {
                    loops[*i].start = None;
                }
            }
        }
        for (old, became) in &self.0 {
            let free = match became {
                Became::Itself | Became::Cut(_) => false,
                // one that came of several shapes has the start of the first
                Became::Pieces(_) | Became::Moved(..) | Became::Beside(..) => true,
                // the shape that stays has its own, or takes this one (a joined path was open and has none)
                Became::Into(id) if at.get(id).is_some_and(|i| loops[*i].start.is_none()) => true,
                Became::Into(_) | Became::CopyOf(_) | Became::Gone => continue,
            };
            start_to(loops, at, went, old, became, free);
        }
    }
}

fn places(loops: &[LoopData]) -> HashMap<ObjectId, usize> {
    let ids = loops.iter().enumerate();
    ids.map(|(i, l)| (l.id, i)).collect()
}

/// Gives the chosen start of `old` to what it became. `free`: only when that has none.
fn start_to(
    loops: &mut [LoopData],
    at: &HashMap<ObjectId, usize>,
    went: &Went,
    old: &LoopData,
    became: &Became,
    free: bool,
) {
    let Some(start) = old.start else {
        return;
    };
    if let Some((i, place)) = successor(loops, at, went, old, became, start, &|_| true) {
        if (loops[i].closed() || !old.closed()) && !(free && loops[i].start.is_some()) {
            loops[i].start = Some(place);
        }
    }
}

/// The shape among `loops` that has the place `place` of `old` now, and where on it. `takes`: the shape may take something over from
/// another.
fn successor(
    loops: &[LoopData],
    at: &HashMap<ObjectId, usize>,
    went: &Went,
    old: &LoopData,
    became: &Became,
    place: Place,
    takes: &dyn Fn(&LoopData) -> bool,
) -> Option<(usize, Place)> {
    let find = |id: &ObjectId| at.get(id).copied();
    let may = |i: &usize| takes(&loops[*i]);
    let on = |i: usize, p: P| Some((i, nearest(&loops[i], p)?));
    // the only thing that says what an outline made of several has of it: where it lies
    let piece = |ids: &[ObjectId]| {
        let was = point_at(old, &place)?.0;
        let away = |i: usize| nearest_on_loop(&loops[i], was).map_or(f64::INFINITY, |n| n.1);
        let near = (ids.iter().filter_map(find).filter(may)).map(|i| (i, away(i)));
        let near = near.filter(|(_, d)| *d <= REACH_MM);
        let near = near.min_by(|a, b| a.1.total_cmp(&b.1));
        on(near?.0, was)
    };
    match became {
        Became::Itself => {
            let i = find(&old.id)?;
            let now = went.get(&old.id)?.iter().find(|w| w.0 == place)?.1;
            Some((i, now.place()?))
        }
        Became::Into(id) | Became::CopyOf(id) => {
            on(find(id).filter(may)?, point_at(old, &place)?.0)
        }
        Became::Pieces(ids) => piece(ids),
        Became::Beside(ids, by) => {
            let there: Vec<usize> = ids.iter().filter_map(find).filter(may).collect();
            let all: Vec<&LoopData> = there.iter().map(|&i| &loops[i]).collect();
            let (k, place) = among(old, &all, *by, place)?;
            Some((there[k], place))
        }
        // the first edit of an older shape makes a curve of it
        Became::Moved(..) | Became::Cut(_) if !old.is_native() => {
            let (curve, place) = as_curve_of(old, place)?;
            successor(loops, at, went, &curve, became, place, takes)
        }
        Became::Cut(cuts) => {
            let i = find(&old.id)?;
            Some((i, cut(old, &loops[i], cuts, place)?))
        }
        Became::Moved(ids, moves) => {
            let n = old.native()?.contour();
            let seg = n.numbers().find(place.node, n.node_count())?;
            let shape = |k: usize| ids.get(k).and_then(find).filter(may);
            // (on a segment that is gone, but at its end another one may have it too)
            let (k, place) = moved_to(n, moves, (seg, place.at), ON_MM, |k| {
                Some(&loops[shape(k)?])
            })?;
            Some((shape(k)?, place))
        }
        Became::Gone => None,
    }
}

/// The tab `t` of the operation `o`, which is on the shape `old`, on the shape that has its place now: that shape's index and the tab.
fn tab_to(
    d: &ProjectData,
    at: &HashMap<ObjectId, usize>,
    went: &Went,
    o: &Operation,
    t: &TabPt,
    old: &LoopData,
    became: &Became,
) -> Option<(usize, TabPt)> {
    let takes = |l: &LoopData| match became {
        _ if l.id == old.id => true,
        Became::CopyOf(_) => l.uses_operation(o.id),
        _ => d.op_cuts(o, l),
    };
    let (i, place) = successor(&d.loops, at, went, old, became, t.place, &takes)?;
    Some((
        i,
        TabPt {
            s: d.loops[i].id,
            place,
        },
    ))
}
