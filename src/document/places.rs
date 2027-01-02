//! The manual tabs and chosen starts of the outlines an edit changes (curves everywhere AC2b, contract 7 of `docs/plans/all-curves.md`).
//! Every batch the document applies passes through here, and so do the linked results made again after it, so no command has to think
//! of the tabs of a shape that goes on under its id. A command that takes a shape apart, or makes one of several, puts them where they
//! belong itself (`shapes::keep`): places it changed are left as it has them.
use super::edit::{Change, ListEdit};
use super::Document;
use crate::i18n;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, PartDef, PartTabPt, Place, ProjectData, TabPt};
use crate::shapes::keep::Carried;
use crate::shapes::linked::{self, Memo};
use crate::shapes::places::{self, Now};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

mod copies;
use copies::Copied;
pub(crate) use copies::Instead;

/// The outlines that were made again in an edit, which its changes do not say. Whoever makes sets again hands it to
/// [`Document::remaking`] with the changes, or tabs and starts go without a word.
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use]
pub struct Remade {
    /// Those that were replaced, as they lay then: moved by the edit that was followed but not made again yet.
    pub(crate) from: Vec<LoopData>,
    /// Those their sets do not have any more.
    pub(crate) gone: Vec<Gone>,
}

/// An outline that a set does not have any more, and what was on it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gone {
    pub id: ObjectId,
    pub tabs: usize,
    pub start: bool,
}

impl Remade {
    /// What was made again after it in the same edit, added to it.
    pub(crate) fn then(mut self, later: Self) -> Self {
        self.from.extend(later.from);
        self.gone.extend(later.gone);
        self
    }
}

/// What the commands say of the step being written, which its changes do not.
#[derive(Clone, Debug, Default)]
pub(super) struct Copies {
    /// The shapes a plan takes away for another one.
    taken: copies::Copies,
    /// The shapes that were made again in the step, as the step had left them before that: moved.
    from: Vec<LoopData>,
    /// What became of the tabs, when the command put every tab and start on the edge it is on itself.
    carried: Option<Carried>,
}

impl Copies {
    /// Shape `id` halfway a step that changes it and then makes it again: as the change left it. The places a command writes are on this
    /// outline, and from here they go on to the last one.
    fn half(&self, id: ObjectId) -> Option<&LoopData> {
        self.from.iter().find(|l| l.id == id)
    }

    /// Whether the places the step put on a shape stay as they are: its command knows where each went. That a start went is said.
    fn leaves(
        &self,
        half: Option<&LoopData>,
        now: &Places,
        batch: &Places,
        told: &mut Told,
    ) -> bool {
        let leaves = self.carried.is_some() && half.is_none();
        if leaves && now.start.is_some() && batch.start.is_none() {
            told.start = Some(false);
        }
        leaves
    }

    /// The shapes that the step added and then made again.
    fn added(&self, was: impl Fn(ObjectId) -> bool) -> Vec<&LoopData> {
        self.from.iter().filter(|l| !was(l.id)).collect()
    }
}

impl Places {
    /// The places of `l` in the group `p`.
    fn in_group(p: &PartDef, l: &LoopData) -> Self {
        let mut tabs: BTreeMap<OperationId, Vec<Place>> = BTreeMap::new();
        for t in p.tabs.iter().filter(|t| t.s == l.id) {
            tabs.entry(t.op).or_default().push(t.place);
        }
        Self {
            start: l.start,
            tabs,
        }
    }
}

/// Two tabs this near each other (mm) are at one place when an edit brought them there.
const ON_MM: f64 = 0.01;

/// What an edit made of the places of the outlines it changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Told {
    /// The names of the shapes with tabs that moved, with how many.
    moved: Vec<(String, usize)>,
    /// How many tabs went with the part they were on.
    gone: usize,
    /// How many went with a shape that its maker does not make any more, and whether a start did.
    taken: usize,
    taken_start: bool,
    /// How many came where another one was.
    merged: usize,
    /// The start moved, or went.
    start: Option<bool>,
    /// The chosen start of a duplicate went with it.
    duplicate: bool,
    /// Two shapes with a chosen start became one outline, which has the start of one of them.
    one_start: bool,
}

impl Told {
    fn moved(&mut self, l: &LoopData) {
        match self.moved.iter_mut().find(|(name, _)| *name == l.name) {
            Some((_, n)) => *n += 1,
            None => self.moved.push((l.name.clone(), 1)),
        }
    }

    /// What to say; none when every place is still on the edge it was on.
    pub(super) fn note(&self) -> Option<String> {
        let mut out = vec![];
        let n: usize = self.moved.iter().map(|m| m.1).sum();
        match &self.moved[..] {
            [] => {}
            [(name, _)] if !name.is_empty() => out.push(i18n::tr_nf(
                n as u64,
                "{n} holding tab of \"{name}\" moved along its outline: the part it was on is gone.",
                "{n} holding tabs of \"{name}\" moved along its outline: the part they were on is gone.",
                &[("name", name)],
            )),
            _ => out.push(i18n::tr_n(
                n as u64,
                "{n} holding tab moved along its outline: the part it was on is gone.",
                "{n} holding tabs moved along their outlines: the part they were on is gone.",
            )),
        }
        if self.merged > 0 {
            out.push(i18n::tr("Tabs that came to the same place became one.").to_string());
        }
        let gone = self.gone + self.taken;
        if gone > 0 {
            out.push(i18n::tr_n(
                gone as u64,
                "{n} holding tab went with the part of the outline it was on.",
                "{n} holding tabs went with the part of the outline they were on.",
            ));
        }
        let start = self.start.map(|moved| moved && !self.taken_start);
        out.extend(start.or(self.taken_start.then_some(false)).map(|moved| match moved {
            true => i18n::tr("The chosen start moved: the part of the outline it was on is gone.").to_string(),
            false => i18n::tr("The start is automatic again: the part of the outline it was chosen on is gone.").to_string(),
        }));
        if self.one_start {
            out.push(
                i18n::tr(
                    "Shapes that became one outline had a chosen start each: one of these stayed.",
                )
                .to_string(),
            );
        }
        if self.duplicate {
            out.push(i18n::tr("The chosen start of a duplicate went with it.").to_string());
        }
        (!out.is_empty()).then(|| out.join(" "))
    }
}

impl Document {
    /// A step that writes back what was edited in another document (an opened group), which said there what became of tabs and starts.
    /// What goes with shapes elsewhere, that follow the group's stock, was not.
    pub(crate) fn told_there<T>(&mut self, step: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::take(&mut self.told);
        let out = step(self);
        let here = std::mem::replace(&mut self.told, before);
        self.told.taken += here.taken;
        self.told.taken_start |= here.taken_start;
        out
    }

    /// `step`, which writes a plan that takes `copies` away, more than those a step around it does.
    pub(crate) fn taking_copies<T>(
        &mut self,
        copies: impl Iterator<Item = (ObjectId, Instead)>,
        step: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let around = self.copies.clone();
        self.copies.taken.extend(copies);
        let out = step(self);
        self.copies = around;
        out
    }

    /// `step`, which writes an edit that put every tab and start where its edge went. `carried`: what it says of the tabs; `None`: it did not.
    pub(crate) fn carrying<T>(
        &mut self,
        carried: Option<Carried>,
        step: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let around = std::mem::replace(&mut self.copies.carried, carried);
        let out = step(self);
        self.copies.carried = around;
        out
    }

    /// `step`, which writes an edit together with the sets that were made again after it.
    pub(crate) fn remaking<T>(&mut self, remade: Remade, step: impl FnOnce(&mut Self) -> T) -> T {
        let Remade { from, gone } = remade;
        // (a copy that came in the same step and was made again there is not in the changes at all)
        let d = self.data();
        let mut new = Told::default();
        if !gone.is_empty() {
            let parts = d.parts.iter().flat_map(|p| &p.loops);
            let was: HashSet<ObjectId> = d.loops.iter().chain(parts).map(|l| l.id).collect();
            for g in gone.iter().filter(|g| !was.contains(&g.id)) {
                new.taken += g.tabs;
                new.taken_start |= g.start;
            }
        }
        let ver = self.edit_ver();
        let gone = gone.into_iter().map(|g| (g.id, Instead::Nothing));
        let out = self.taking_copies(gone, |doc| {
            doc.copies.from.extend(from);
            step(doc)
        });
        if self.edit_ver() != ver {
            match self.gesture {
                Some(_) => self.places.besides.add(&new),
                None => self.told.add(&new),
            }
        }
        out
    }
}

/// The places of one shape: its start and the tabs of each operation.
#[derive(Clone, Debug, Default, PartialEq)]
struct Places {
    start: Option<Place>,
    tabs: BTreeMap<OperationId, Vec<Place>>,
}

/// A shape as it was when the open gesture first changed it, with its places then.
#[derive(Clone, Debug)]
struct First {
    old: Arc<LoopData>,
    places: Places,
    /// The places the last frame left it with: when it has others, an edit within the gesture put them.
    gave: Places,
    /// The places on each frame count from here, so what the last one says of it is what the gesture did.
    told: Told,
}

/// The shapes with places that the frames of the open gesture changed. Each frame is counted from the first, not from the one before:
/// a drag there and back leaves every tab where it was.
#[derive(Clone, Debug, Default)]
pub(super) struct Gesture {
    first: HashMap<ObjectId, First>,
    /// What its frames said besides: what went with the shapes they took away, and what [`mend`] did.
    besides: Told,
}

impl Gesture {
    /// What shape `old` was when the gesture began comes along when a frame moves it to `now`: where this frame and later ones leave a
    /// place is looked for from there. What a frame changes otherwise before it makes the shape again (`half`) is where the gesture begins
    /// for it from then on.
    fn along(&mut self, old: &LoopData, now: &LoopData, half: bool) {
        let Some(first) = self.first.get_mut(&old.id) else {
            return;
        };
        let (a, b) = (old.nodes(), now.nodes());
        let by = |(p, q): (&[i64; 2], &[i64; 2])| [q[0] - p[0], q[1] - p[1]];
        let all = a.iter().zip(&b).map(by).next().unwrap_or([0; 2]);
        let same = |v: [i64; 2]| (0..2).all(|k| (v[k] - all[k]).abs() <= 1);
        if a.len() == b.len() && a.iter().zip(&b).map(by).all(same) {
            if all != [0; 2] {
                let [dx, dy] = all.map(|v| v as f64 / crate::shapes::S);
                crate::shapes::translate(Arc::make_mut(&mut first.old), dx, dy);
            }
        } else if half {
            // what earlier frames said of it goes too: no command does this after such a frame, as those that make sets again in one only
            // shift them
            self.first.remove(&old.id);
        }
    }

    pub(super) fn told(&self) -> Told {
        let mut all = self.besides.clone();
        // in the order of the ids, as a step says it
        let ids: BTreeMap<ObjectId, &First> = self.first.iter().map(|(id, f)| (*id, f)).collect();
        ids.values().for_each(|f| all.add(&f.told));
        all
    }
}

impl Told {
    pub(super) fn add(&mut self, other: &Told) {
        for (name, n) in &other.moved {
            match self.moved.iter_mut().find(|m| m.0 == *name) {
                Some(m) => m.1 += n,
                None => self.moved.push((name.clone(), *n)),
            }
        }
        self.gone += other.gone;
        self.taken += other.taken;
        self.taken_start |= other.taken_start;
        self.merged += other.merged;
        self.duplicate |= other.duplicate;
        self.one_start |= other.one_start;
        self.start = match (self.start, other.start) {
            (Some(a), Some(b)) => Some(a && b),
            (a, b) => a.or(b),
        };
    }
}

/// [`keep`] for the linked results that are drawn again after a batch. That batch followed every shape the command changed, and what the
/// command said of it ([`Copies`]) counts for it alone: `changes` holds a whole group again when one result in it is another.
pub(super) fn keep_linked(
    d: &ProjectData,
    changes: &mut Vec<Change>,
    gesture: Option<&mut Gesture>,
) -> Told {
    keep(d, changes, &Copies::default(), gesture)
}

/// Puts the start and tabs of each outline that `changes` replaces on the new one, in `changes`, and says what became of them.
/// `gesture`: the shapes of the open gesture, for a frame of one.
pub(super) fn keep(
    d: &ProjectData,
    changes: &mut Vec<Change>,
    copies: &Copies,
    mut gesture: Option<&mut Gesture>,
) -> Told {
    let mut told = Told::default();
    let copied = copies::tell(d, changes, &copies.taken, &mut told);
    if let Some(carried) = copies.carried {
        told.gone += carried.gone;
        told.merged += carried.merged;
    }
    if let Some(g) = &mut gesture {
        g.besides.add(&told);
    }
    let mut held: HashSet<ObjectId> = (d.loops.iter().filter(|l| l.start.is_some()))
        .map(|l| l.id)
        .collect();
    held.extend(
        d.ops
            .iter()
            .flat_map(|o| o.p.tab_pts.iter().flatten())
            .map(|t| t.s),
    );
    let touches = |c: &Change| match c {
        Change::Shape(ListEdit::Replace { id, .. } | ListEdit::Remove { id }) => held.contains(id),
        Change::Shape(ListEdit::Insert { value, .. }) => {
            copies.from.iter().any(|l| l.id == value.id)
        }
        _ => false,
    };
    if changes.iter().any(touches) {
        loose(d, changes, &held, copies, &copied, &mut gesture, &mut told);
    }
    for c in changes.iter_mut() {
        match c {
            Change::Part(ListEdit::Replace { id, value }) => {
                if let Some(old) = d.parts.iter().find(|p| p.id == *id) {
                    in_part(old, value, copies, &copied, &mut gesture, &mut told);
                }
            }
            Change::Part(ListEdit::Insert { value, .. }) if !copies.from.is_empty() => {
                let mut old = value.clone();
                old.loops.clear();
                old.tabs.clear();
                in_part(&old, value, copies, &copied, &mut gesture, &mut told);
            }
            _ => {}
        }
    }
    arrived(changes);
    let mended = mend(d, changes);
    debug_assert!(mended == Told::default(), "not on their shapes: {mended:?}");
    match gesture {
        Some(g) => {
            g.besides.add(&mended);
            g.told()
        }
        None => {
            told.add(&mended);
            told
        }
    }
}

/// The places are followed: what the shapes say of the edit that made them ends here.
fn arrived(changes: &mut [Change]) {
    for c in changes {
        match c {
            Change::Shape(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                value.arrived();
            }
            Change::Part(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                value.loops.iter_mut().for_each(LoopData::arrived);
            }
            _ => {}
        }
    }
}

/// Every place an edit writes is on an edge that is there: an edit that makes another is a fault, which a test stops at. The app keeps
/// the tab or start, at that share of the way round, and says that it moved.
fn mend(d: &ProjectData, changes: &mut [Change]) -> Told {
    let mut told = Told::default();
    let put = |l: &LoopData, p: &mut Place| {
        let off = !places::has(l, p);
        if off {
            *p = places::round(l, p.at).unwrap_or(*p);
        }
        off
    };
    let mut made: HashMap<ObjectId, LoopData> = HashMap::new();
    let tabs = |c: &Change| match c {
        Change::Operation(e) => match &**e {
            ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. } => {
                value.p.tab_pts.as_ref().is_some_and(|v| !v.is_empty())
            }
            _ => false,
        },
        _ => false,
    };
    let any = changes.iter().any(tabs);
    for c in changes.iter_mut() {
        match c {
            Change::Shape(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                if let Some(mut s) = value.start {
                    if put(value, &mut s) {
                        told.start = Some(true);
                    }
                    value.start = Some(s);
                }
                if any {
                    made.insert(value.id, value.clone());
                }
            }
            Change::Part(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                for l in value.loops.iter_mut() {
                    if let Some(mut s) = l.start {
                        if put(l, &mut s) {
                            told.start = Some(true);
                        }
                        l.start = Some(s);
                    }
                }
                let PartDef { loops, tabs, .. } = value;
                for t in tabs {
                    if let Some(l) = loops.iter().find(|l| l.id == t.s) {
                        if put(l, &mut t.place) {
                            told.moved(l);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !any {
        return told;
    }
    let loops: HashMap<ObjectId, &LoopData> = d.loops.iter().map(|l| (l.id, l)).collect();
    for c in changes {
        let Change::Operation(e) = c else { continue };
        let (ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) = &mut **e else {
            continue;
        };
        for t in value.p.tab_pts.iter_mut().flatten() {
            if let Some(l) = made.get(&t.s).or_else(|| loops.get(&t.s).copied()) {
                if put(l, &mut t.place) {
                    told.moved(l);
                }
            }
        }
    }
    told
}

/// Whether every tab and start of `d` is on an edge its shape has.
pub(crate) fn all_there(d: &ProjectData) -> bool {
    let start = |l: &LoopData| l.start.is_none_or(|s| places::has(l, &s));
    let loops: HashMap<ObjectId, &LoopData> = d.loops.iter().map(|l| (l.id, l)).collect();
    let mut tabs = d.ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten());
    d.loops.iter().all(start)
        && tabs.all(|t| (loops.get(&t.s)).is_none_or(|l| places::has(l, &t.place)))
        && d.parts.iter().all(|p| {
            let on = |t: &PartTabPt| p.loops.iter().find(|l| l.id == t.s);
            p.loops.iter().all(start)
                && (p.tabs.iter()).all(|t| on(t).is_none_or(|l| places::has(l, &t.place)))
        })
}

/// Makes the linked results of `d` again (`linked::refresh_with`) with their tabs and starts, for a project that is not in a document.
pub(crate) fn refresh(d: &mut ProjectData, memo: &mut Memo) {
    if !linked::any(d) {
        return;
    }
    let was = d.clone();
    memo.before(&was);
    linked::refresh_with(d, memo);
    let mut changes = super::derive_changes(&was, d);
    keep_linked(&was, &mut changes, None);
    fn set<T>(list: &mut [T], is: impl Fn(&T) -> bool, value: T) {
        if let Some(x) = list.iter_mut().find(|x| is(x)) {
            *x = value;
        }
    }
    for c in changes {
        match c {
            Change::Shape(ListEdit::Replace { id, value }) => {
                set(&mut d.loops, |l| l.id == id, value)
            }
            Change::Part(ListEdit::Replace { id, value }) => {
                set(&mut d.parts, |p| p.id == id, value)
            }
            Change::Operation(e) => {
                if let ListEdit::Replace { id, value } = *e {
                    set(&mut d.ops, |o| o.id == id, value);
                }
            }
            _ => {}
        }
    }
}

/// The places of a shape after an edit made `new` of `old`; `now`, those the edit left it with, are the places it had.
fn follow(old: &LoopData, new: &LoopData, was: &Places) -> (Places, Told) {
    places::following(old, new, |now| followed([old, new], was, now))
}

fn followed([old, new]: [&LoopData; 2], was: &Places, to: &dyn Fn(Place) -> Now) -> (Places, Told) {
    let opened = old.closed() && !new.closed();
    let mut told = Told::default();
    let start = was.start.and_then(|s| match to(s) {
        _ if opened => {
            told.start = Some(false);
            None
        }
        Now::At(p) => Some(p),
        Now::Moved(p) => {
            told.start = Some(true);
            Some(p)
        }
        Now::Gone => {
            told.start = Some(false);
            None
        }
    });
    let mut tabs = BTreeMap::new();
    for (op, was) in &was.tabs {
        let mut now: Vec<(Place, Option<[f64; 2]>)> = vec![];
        for t in was {
            let place = match to(*t) {
                Now::At(p) => p,
                Now::Moved(p) => {
                    told.moved(new);
                    p
                }
                Now::Gone => {
                    told.gone += 1;
                    continue;
                }
            };
            let at = places::point_at(new, &place).map(|p| p.0);
            let near = |(other, q): &(Place, Option<[f64; 2]>)| {
                let here = |(p, q): ([f64; 2], [f64; 2])| (p[0] - q[0]).hypot(p[1] - q[1]) <= ON_MM;
                at.zip(*q).is_some_and(here) && places::one_pass(new, *other, place)
            };
            if now.iter().any(near) {
                told.merged += 1;
            } else {
                now.push((place, at));
            }
        }
        tabs.insert(*op, now.into_iter().map(|n| n.0).collect());
    }
    (Places { start, tabs }, told)
}

/// The places `new` gets, which the batch made of `old`; none when it goes on with those the batch has. What the batch does not leave
/// as it was (`now`, by its start and by operation), it put there itself.
fn after(
    old: &LoopData,
    new: &LoopData,
    now: &Places,
    batch: &Places,
    gesture: &mut Option<&mut Gesture>,
    told: &mut Told,
) -> Option<Places> {
    // a frame leaves them as the last one gave them, or makes the shape anew from what it was when the gesture began
    let goes_on = |f: &&First| {
        let tabs = |op| {
            let of = |p: &Places| p.tabs.get(op).cloned();
            of(batch) == of(now) || of(batch) == of(&f.places)
        };
        f.gave == *now
            && (batch.start == now.start || batch.start == f.places.start)
            && now.tabs.keys().chain(batch.tabs.keys()).all(tabs)
    };
    let open = gesture.as_ref().and_then(|g| g.first.get(&old.id));
    if let Some(first) = open.filter(goes_on).cloned() {
        let (got, told) = follow(&first.old, new, &first.places);
        if let Some(g) = gesture {
            let gave = got.clone();
            g.first.insert(
                old.id,
                First {
                    gave,
                    told,
                    ..first
                },
            );
        }
        return Some(got);
    }
    if places::same_edges(old, new) {
        // (the next frame counts from here too, though there was nothing to follow)
        match gesture {
            Some(g) if now == batch => {
                let first = First {
                    old: Arc::new(old.clone()),
                    places: now.clone(),
                    gave: now.clone(),
                    told: Told::default(),
                };
                g.first.insert(old.id, first);
                g.along(old, new, false);
            }
            Some(g) => drop(g.first.remove(&old.id)),
            None => {}
        }
        return None;
    }
    let mut left = now.clone();
    left.start.take_if(|s| batch.start != Some(*s));
    left.tabs.retain(|op, v| batch.tabs.get(op) == Some(v));
    let (got, said) = places::following(old, new, |to| {
        let (mut got, mut said) = followed([old, new], &left, to);
        if now.start.is_some() && batch.start.is_none() {
            said.start = Some(false);
        }
        // those the batch put there: one it brought to another part of the outline is said too
        let there = |p: &Place, now: Option<&[Place]>| match to(*p) {
            Now::Moved(q) => now.is_some_and(|now| now.contains(&q)),
            _ => false,
        };
        if left.start.is_none() {
            got.start = batch.start;
            let on = now.start.zip(batch.start);
            if on.is_some_and(|(s, q)| there(&s, Some(&[q]))) {
                said.start = Some(true);
            }
        }
        for (op, was) in &now.tabs {
            if !left.tabs.contains_key(op) {
                let batch = batch.tabs.get(op).map(Vec::as_slice);
                (was.iter().filter(|p| there(p, batch))).for_each(|_| said.moved(new));
            }
        }
        for (op, v) in &batch.tabs {
            if !left.tabs.contains_key(op) {
                got.tabs.insert(*op, v.clone());
            }
        }
        (got, said)
    });
    match gesture {
        Some(g) if now == batch => {
            let first = First {
                places: left,
                old: Arc::new(old.clone()),
                gave: got.clone(),
                told: said,
            };
            g.first.insert(old.id, first);
        }
        _ => told.add(&said),
    }
    Some(got)
}

/// [`after`] for a batch that can make the shape again after it changed it, with `half` the shape in between (`Copies::half`): first what
/// the change made of the places, those the command put there itself included, and then what the new outline makes of these.
#[allow(clippy::too_many_arguments)]
fn after_both(
    old: &LoopData,
    half: Option<&LoopData>,
    new: &LoopData,
    now: &Places,
    batch: Places,
    gesture: &mut Option<&mut Gesture>,
    told: &mut Told,
) -> Option<Places> {
    if let Some(g) = gesture {
        g.along(old, half.unwrap_or(new), half.is_some());
    }
    let Some(half) = half else {
        return after(old, new, now, &batch, gesture, told);
    };
    let batch = Places {
        start: half.start,
        ..batch
    };
    let there = after(old, half, now, &batch, &mut None, told).unwrap_or(batch);
    after(half, new, &there, &there, gesture, told).or(Some(there))
}

fn near(p: &[f64; 2], q: &[f64; 2]) -> bool {
    (p[0] - q[0]).hypot(p[1] - q[1]) <= ON_MM
}

/// How many manual tabs an edit left out of those it took from an outline it replaced or took away: whether another is where one
/// was, or not. `was` and `now` are where the tabs were and are.
fn count_lost(told: &mut Told, was: &[[f64; 2]], now: &[[f64; 2]], lost: usize) {
    let gone = was.iter().filter(|p| !now.iter().any(|q| near(p, q)));
    let gone = gone.count().min(lost);
    told.gone += gone;
    told.merged += lost - gone;
}

/// Where the tab at `place` of `old` is on `new`, when one of `now` is there, and else where it was.
fn became(
    old: &LoopData,
    new: Option<&LoopData>,
    place: &Place,
    now: &[[f64; 2]],
) -> Option<[f64; 2]> {
    let to =
        new.and_then(|l| Some(places::point_at(l, &places::follow(old, l, *place).place()?)?.0));
    to.filter(|p| now.iter().any(|q| near(p, q)))
        .or_else(|| places::point_at(old, place).map(|p| p.0))
}

fn on(tabs: &[TabPt], id: ObjectId) -> Vec<Place> {
    let own = tabs.iter().filter(|t| t.s == id);
    own.map(|t| t.place).collect()
}

/// `list` with these places for the tabs on `id`, each where one of them was.
fn put(list: &mut Vec<TabPt>, id: ObjectId, new: &[Place]) {
    let mut new = new.iter();
    list.retain_mut(|t| {
        if t.s != id {
            return true;
        }
        new.next().map(|p| t.place = *p).is_some()
    });
    list.extend(new.map(|p| TabPt { s: id, place: *p }));
}

/// The shapes on the drawing.
fn loose(
    d: &ProjectData,
    changes: &mut Vec<Change>,
    held: &HashSet<ObjectId>,
    copies: &Copies,
    copied: &Copied,
    gesture: &mut Option<&mut Gesture>,
    told: &mut Told,
) {
    let mut olds: HashMap<ObjectId, &LoopData> = (d.loops.iter())
        .filter(|l| held.contains(&l.id))
        .map(|l| (l.id, l))
        .collect();
    let added = copies.added(|id| d.loops.iter().any(|l| l.id == id));
    let added: HashMap<ObjectId, &LoopData> = added.into_iter().map(|l| (l.id, l)).collect();
    // the list of tabs of each operation as the batch leaves it, and where it says so
    let mut lists: BTreeMap<OperationId, (Vec<TabPt>, Option<usize>)> = BTreeMap::new();
    for o in &d.ops {
        if let Some(tabs) = &o.p.tab_pts {
            lists.insert(o.id, (tabs.clone(), None));
        }
    }
    for (k, c) in changes.iter().enumerate() {
        let Change::Operation(e) = c else { continue };
        match &**e {
            ListEdit::Replace { id, value } => match &value.p.tab_pts {
                Some(tabs) => {
                    lists.insert(*id, (tabs.clone(), Some(k)));
                }
                None => {
                    lists.remove(id);
                }
            },
            ListEdit::Remove { id } => {
                lists.remove(id);
            }
            _ => {}
        }
    }
    let was = |id: ObjectId, of: &BTreeMap<OperationId, (Vec<TabPt>, Option<usize>)>| {
        let own = d.ops.iter().filter(|o| of.contains_key(&o.id));
        let own = own.map(|o| (o.id, on(o.p.tab_pts.as_deref().unwrap_or(&[]), id)));
        own.filter(|(_, v)| !v.is_empty()).collect()
    };
    let mut dirty: HashSet<OperationId> = HashSet::new();
    let last: HashMap<ObjectId, usize> = (changes.iter().enumerate())
        .filter_map(|(k, c)| match c {
            Change::Shape(ListEdit::Replace { id, .. }) if held.contains(id) => Some((*id, k)),
            Change::Shape(ListEdit::Insert { value, .. }) => {
                added.contains_key(&value.id).then_some((value.id, k))
            }
            _ => None,
        })
        .collect();
    lost(d, changes, copies, copied, &olds, &lists, told);
    olds.extend(&added);
    let mut order: Vec<(usize, ObjectId)> = last.into_iter().map(|(id, k)| (k, id)).collect();
    order.sort_unstable();
    for (k, id) in order {
        let (
            Some(old),
            Change::Shape(ListEdit::Replace { value, .. } | ListEdit::Insert { value, .. }),
        ) = (olds.get(&id), &mut changes[k])
        else {
            continue;
        };
        let own = lists.iter().map(|(op, l)| (*op, on(&l.0, id)));
        let batch = Places {
            start: value.start,
            tabs: own.filter(|(_, v)| !v.is_empty()).collect(),
        };
        let now = match added.contains_key(&id) {
            true => batch.clone(),
            false => Places {
                start: old.start,
                tabs: was(id, &lists),
            },
        };
        let half = copies.half(id);
        if copies.leaves(half, &now, &batch, told) {
            continue;
        }
        if let Some(new) = after_both(old, half, value, &now, batch, gesture, told) {
            value.start = new.start;
            for (op, places) in new.tabs {
                if let Some((list, _)) = lists.get_mut(&op) {
                    if on(list, id) != places {
                        put(list, id, &places);
                        dirty.insert(op);
                    }
                }
            }
        }
    }
    for op in dirty {
        let Some((list, at)) = lists.remove(&op) else {
            continue;
        };
        match at.map(|k| &mut changes[k]) {
            Some(Change::Operation(e)) => {
                if let ListEdit::Replace { value, .. } = &mut **e {
                    value.p.tab_pts = Some(list);
                }
            }
            _ => {
                if let Some(o) = d.ops.iter().find(|o| o.id == op) {
                    let mut value = o.clone();
                    value.p.tab_pts = Some(list);
                    let edit = ListEdit::Replace { id: op, value };
                    changes.push(Change::Operation(Box::new(edit)));
                }
            }
        }
    }
}

/// Says which tabs and starts are gone after a batch that took outlines apart or made one of several, by the tabs it gave itself. A shape that was only deleted
/// takes them with it without a word, and one that went into a group has them there.
fn lost(
    d: &ProjectData,
    changes: &[Change],
    copies: &Copies,
    copied: &Copied,
    olds: &HashMap<ObjectId, &LoopData>,
    lists: &BTreeMap<OperationId, (Vec<TabPt>, Option<usize>)>,
    told: &mut Told,
) {
    let mut made: HashMap<ObjectId, &LoopData> = HashMap::new();
    let mut gone: Vec<&LoopData> = vec![];
    let mut changed: Vec<&LoopData> = vec![];
    for c in changes {
        match c {
            // (a shape that went into a group has its tabs there)
            Change::Part(ListEdit::Replace { value, .. })
                if !value.loops.iter().any(|l| olds.contains_key(&l.id)) => {}
            Change::Part(_) => return,
            Change::Shape(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                // (the tabs of the batch are on that one)
                made.insert(value.id, copies.half(value.id).unwrap_or(value));
                let other = |old: &&&LoopData| !places::same_edges(old, value);
                changed.extend(olds.get(&value.id).filter(other));
            }
            Change::Shape(ListEdit::Remove { id }) if !copied.has(*id) => gone.extend(olds.get(id)),
            _ => {}
        }
    }
    if made.is_empty() {
        return;
    }
    start_gone(&gone, made.values().copied(), told);
    if copies.carried.is_some() {
        return;
    }
    let point = |t: &TabPt| {
        let l = made.get(&t.s).copied();
        let l = l.or_else(|| d.loops.iter().find(|l| l.id == t.s))?;
        places::point_at(l, &t.place).map(|p| p.0)
    };
    for o in &d.ops {
        let (Some(was), Some((now, _))) = (&o.p.tab_pts, lists.get(&o.id)) else {
            continue;
        };
        let away = |t: &&TabPt| gone.iter().chain(&changed).any(|l| l.id == t.s);
        let fewer = copied.lost(ObjectId::NONE, o.id, was.len(), now.len());
        let fewer = fewer.min(was.iter().filter(away).count());
        if fewer > 0 {
            let now: Vec<[f64; 2]> = now.iter().filter_map(point).collect();
            let old = |t: &TabPt| became(olds.get(&t.s)?, made.get(&t.s).copied(), &t.place, &now);
            let away: Vec<[f64; 2]> = was.iter().filter(away).filter_map(old).collect();
            count_lost(told, &away, &now, fewer);
        }
    }
}

/// Says that a start is automatic again when one went with the shapes `gone`, and none of those that were `made` or changed in the same
/// edit has one.
fn start_gone<'a>(
    gone: &[&LoopData],
    mut made: impl Iterator<Item = &'a LoopData>,
    told: &mut Told,
) {
    if gone.iter().any(|l| l.start.is_some()) && !made.any(|l| l.start.is_some()) {
        told.start = Some(false);
    }
}

/// The shapes of a group: its definition holds their tabs too.
fn in_part(
    old: &PartDef,
    new: &mut PartDef,
    copies: &Copies,
    copied: &Copied,
    gesture: &mut Option<&mut Gesture>,
    told: &mut Told,
) {
    lost_in_part(old, new, copies, copied, told);
    let held = |l: &&LoopData| l.start.is_some() || old.tabs.iter().any(|t| t.s == l.id);
    let added = copies.added(|id| old.loops.iter().any(|l| l.id == id));
    let of_old = old.loops.iter().filter(held).map(|l| (l, false));
    for (was, added) in of_old.chain(added.into_iter().map(|l| (l, true))) {
        let Some(k) = new.loops.iter().position(|l| l.id == was.id) else {
            continue;
        };
        let batch = Places::in_group(new, &new.loops[k]);
        let now = match added {
            true => batch.clone(),
            false => Places::in_group(old, was),
        };
        let half = copies.half(was.id);
        if copies.leaves(half, &now, &batch, told) {
            continue;
        }
        if half.is_none() && now == batch && *was == new.loops[k] {
            continue;
        }
        let Some(got) = after_both(was, half, &new.loops[k], &now, batch, gesture, told) else {
            continue;
        };
        new.loops[k].start = got.start;
        let mut left = got.tabs;
        for list in left.values_mut() {
            list.reverse();
        }
        new.tabs.retain_mut(|t| {
            if t.s != was.id {
                return true;
            }
            let place = left.get_mut(&t.op).and_then(Vec::pop);
            place.map(|p| t.place = p).is_some()
        });
    }
}

/// [`lost`] for a group: what an edit of its shapes left out itself, before the places on those that go on are followed.
fn lost_in_part(old: &PartDef, new: &PartDef, copies: &Copies, copied: &Copied, told: &mut Told) {
    let of = |loops: &[LoopData], id: ObjectId| loops.iter().position(|l| l.id == id);
    let held = |l: &&LoopData| l.start.is_some() || old.tabs.iter().any(|t| t.s == l.id);
    let (mut gone, mut changed): (Vec<&LoopData>, Vec<&LoopData>) = (vec![], vec![]);
    for was in old.loops.iter().filter(held) {
        match of(&new.loops, was.id) {
            Some(k) if !places::same_edges(was, &new.loops[k]) => changed.push(was),
            // (what a tool took away for another shape was told)
            None if !copied.has(was.id) => gone.push(was),
            _ => {}
        }
    }
    let made = |l: &&LoopData| of(&old.loops, l.id).is_none_or(|k| old.loops[k] != **l);
    let made: Vec<&LoopData> = new.loops.iter().filter(made).collect();
    if made.is_empty() {
        return;
    }
    start_gone(&gone, made.into_iter(), told);
    if copies.carried.is_some() {
        return;
    }
    let ops: std::collections::BTreeSet<OperationId> = old.tabs.iter().map(|t| t.op).collect();
    for op in ops {
        let away = |id: ObjectId| gone.iter().chain(&changed).any(|l| l.id == id);
        let away = (old.tabs.iter()).filter(|t| t.op == op && away(t.s));
        let count = |p: &PartDef| p.tabs.iter().filter(|t| t.op == op).count();
        let fewer = copied.lost(old.id, op, count(old), count(new));
        let fewer = fewer.min(away.clone().count());
        if fewer > 0 {
            let on = |id: ObjectId| new.loops.iter().find(|l| l.id == id);
            let now = new.tabs.iter().filter(|t| t.op == op);
            let now = now.filter_map(|t| Some(places::point_at(on(t.s)?, &t.place)?.0));
            let now: Vec<[f64; 2]> = now.collect();
            let was =
                |t: &PartTabPt| became(&old.loops[of(&old.loops, t.s)?], on(t.s), &t.place, &now);
            let away: Vec<[f64; 2]> = away.filter_map(was).collect();
            count_lost(told, &away, &now, fewer);
        }
    }
}

#[cfg(test)]
mod tests;
