//! What is in which group: group, ungroup, put into a group and take out of one. Nothing that is cut changes.
use super::{
    ask, lost_notice, only_regrouped, sound, step, why, Answer, Done, Miss, Plan, Refused,
};
use crate::cut_order::{self, ranks, Origin, Was};
use crate::document::Document;
use crate::i18n::{n_, tr, tr_f};
use crate::ids::ObjectId;
use crate::model::{PartDef, PartInstance, ProjectData};
use crate::parts::regroup::{
    copy_definitions, instances, into, loops, old_features, out, path, placed, placed_mut, points,
    put, rebase, scope_of, settle, take, Load, Scope,
};
use crate::parts::same::{same_cut, Differs};
use crate::parts::{self, SEARCH_WORK};
use crate::selection::Selection;
use crate::shapes::{self, linked::Memo};
use crate::svg::Imported;
use crate::why::groups as reasons;

/// Group: the selected shapes and groups, which lie in one place, become one group there. It keeps their layers, operations, names
/// and tabs. One locked thing locks the group; it is hidden when all of them are. The group is an original of the live array they all
/// are originals of.
pub fn group(doc: &mut Document, sel: &Selection) -> Answer {
    step(doc, tr("Group"), |d, memo| grouped(d, sel, memo))
}

/// The name of the next group: "Group" with the first number that is free.
fn next_name(d: &ProjectData) -> String {
    let taken = crate::objects::part_names(d);
    let name = |n: usize| tr_f("Group {n}", &[("n", &n)]);
    (1..)
        .map(name)
        .find(|n| !taken.contains(n.as_str()))
        .unwrap_or_default()
}

pub(super) fn grouped(before: &ProjectData, sel: &Selection, memo: &Memo) -> Result<Plan, Refused> {
    ask(reasons::group(before, sel))?;
    let scope = reasons::scope(before, sel).map_err(why)?;
    let all = reasons::whole(before, scope, sel);
    let mut missed = None;
    for origin in origins(before, scope, &all) {
        match grouped_at(before, scope, &all, origin, memo) {
            Some(Ok(plan)) => return Ok(plan),
            // from another origin the start points and tabs may come out right
            Some(Err(Miss::Cut(Differs::Shape))) => missed = Some(Miss::Cut(Differs::Shape)),
            Some(Err(miss)) => return Err(miss.into()),
            None => {}
        }
    }
    Err(missed.unwrap_or(Miss::Cut(Differs::Shape)).into())
}

/// The places to try for the new group's own origin: the one it lies in, where nothing has to be measured again but the start points
/// and tabs; for those also some near its shapes, on the 1/1000 mm grid, where the numbers are finer.
fn origins(d: &ProjectData, scope: Scope, all: &Selection) -> Vec<[f64; 2]> {
    let mut out = vec![[0.0; 2]];
    let boxes = shapes::bbox_many(loops(d, scope).iter().filter(|l| all.contains(&l.id)));
    if let (None, Some(b)) = (scope, boxes) {
        let grid = |v: f64| (v * shapes::S).round() / shapes::S;
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        for (x, y) in [(0.5, 0.5), (0.0, 0.0), (1.0, 1.0)] {
            out.push([grid(b[0] + x * w), grid(b[1] + y * h)]);
        }
    }
    out
}

/// Groups `all` with the group's origin at `at`; none when that is no place for them.
fn grouped_at(
    before: &ProjectData,
    scope: Scope,
    all: &Selection,
    at: [f64; 2],
    memo: &Memo,
) -> Option<Result<Plan, Miss>> {
    let mut w = before.clone();
    let new = New::group(before);
    let (id, locked) = gather(&mut w, scope, all, at, new, &mut { SEARCH_WORK })?;
    crate::arrays::prune(&mut w);
    let lost = match only_regrouped(before, &mut w, &Was::new(), memo) {
        Ok(lost) => lost,
        Err(miss) => return Some(Err(miss)),
    };
    let mut done = Done {
        selection: [id].into(),
        ..Done::default()
    };
    if locked {
        done.notices.push(tr("The group is locked, because something in it was. Unlock it in the object list to move or change it.").into());
    }
    lost_notice(before, &mut w, &lost, &mut done.notices);
    Some(Ok(Plan { data: w, done }))
}

/// What a new group is, besides what is in it.
struct New {
    name: String,
    /// [`PartDef::whole`].
    whole: bool,
}

impl New {
    /// One made with the Group command, or by the same rules.
    fn group(d: &ProjectData) -> Self {
        Self {
            name: next_name(d),
            whole: true,
        }
    }
}

/// Puts `all` in a new group in `scope` with its origin at `at`. Returns its id and whether it is locked; none, with nothing done, when
/// that is no place for them. `work` is what may be spent on start points and tabs ([`SEARCH_WORK`]).
fn gather(
    w: &mut ProjectData,
    scope: Scope,
    all: &Selection,
    at: [f64; 2],
    new: New,
    work: &mut u64,
) -> Option<(ObjectId, bool)> {
    let locked = reasons::any_locked(w, scope, all);
    let points = points(w, scope, all);
    let mut inst = PartInstance {
        x: at[0],
        y: at[1],
        lock: locked,
        ..PartInstance::default()
    };
    let mut load = take(w, scope, all);
    if !into(&mut load, &inst) {
        put(w, scope, load);
        return None;
    }
    inst.arr = (load.loops.iter().map(|l| l.arr))
        .chain(load.instances.iter().map(|i| i.arr))
        .next()
        .flatten();
    // what all of them have moves to the group, whose row shows and unlocks them; what some have stays with those
    let hidden = load.loops.iter().map(|l| l.hide);
    inst.hide = hidden
        .chain(load.instances.iter().map(|i| i.hide))
        .all(|h| h);
    let own = load.loops.iter().map(|l| l.lock);
    let own_lock = own.chain(load.instances.iter().map(|i| i.lock)).all(|l| l);
    for l in &mut load.loops {
        (l.hide, l.lock, l.arr) = (l.hide && !inst.hide, l.lock && !own_lock, None);
    }
    for i in &mut load.instances {
        (i.hide, i.lock, i.arr) = (i.hide && !inst.hide, i.lock && !own_lock, None);
    }
    let part = crate::ids::fresh(w);
    w.parts.push(PartDef {
        id: part,
        name: new.name,
        whole: new.whole,
        ..PartDef::default()
    });
    let id = crate::ids::fresh(w);
    (inst.id, inst.part) = (id, part);
    put(
        w,
        scope,
        Load {
            instances: vec![inst],
            ..Load::default()
        },
    );
    put(w, Some(part), load);
    settle(w, Some(part), all, &points, work);
    Some((id, locked))
}

/// Makes a group of each of `all`, shapes of a file that belong together, as [`group`] does. One that cannot be in one group stays loose, and
/// so does one whose shapes went into another with a text they share. So do all of them when the project would then cut another shape, or could not be cut: they are looked at once, together.
/// Returns how many stayed loose.
pub(crate) fn group_opened(d: &mut ProjectData, all: &[(Scope, Selection)]) -> usize {
    let mut w = d.clone();
    let mut loose = 0;
    let mut work = SEARCH_WORK;
    for (scope, sel) in all {
        let here = loops(&w, *scope).iter().filter(|l| sel.contains(&l.id));
        let all = here.count() == sel.len();
        let sel = &reasons::whole(&w, *scope, sel);
        if all && reasons::units(&w, *scope, sel) < 2 {
            continue; // one text is one thing already
        }
        let locked = reasons::own_lock(&w, *scope, sel);
        let made = (all && reasons::apart(&w, *scope, sel).is_none())
            .then(|| {
                let new = New::group(&w);
                gather(&mut w, *scope, sel, [0.0; 2], new, &mut work)
            })
            .flatten();
        loose += usize::from(made.is_none());
        // the lock of a layer is one to unlock already
        if let Some(i) = made.and_then(|(id, _)| placed_mut(&mut w, id)) {
            i.lock = locked;
        }
    }
    crate::arrays::prune(&mut w);
    cut_order::keep(d, &mut w, &Was::new(), None);
    let cut = sound(d, &w).is_ok() && !matches!(same_cut(d, &w), Err(Differs::Shape));
    if !cut {
        return all.len();
    }
    *d = w;
    loose
}

/// Ungroup: each selected group comes apart by one level. Its shapes and the groups in it are then where the group was, hidden and
/// locked as it was, and become the selection. One with linked copies leaves those as they are; the groups in it stay linked to
/// theirs.
pub fn ungroup(doc: &mut Document, sel: &Selection) -> Answer {
    step(doc, tr("Ungroup"), |d, memo| {
        ask(reasons::ungroup(d, sel))?;
        let scope = reasons::scope(d, sel).map_err(why)?;
        let mut plan = Plan {
            data: d.clone(),
            done: Done::default(),
        };
        let shapes = loops(d, scope).iter().map(|l| l.id);
        plan.done.selection = shapes.filter(|id| sel.contains(id)).collect();
        let placed = instances(d, scope).iter().map(|i| i.id);
        let ids: Vec<ObjectId> = placed.filter(|id| sel.contains(id)).collect();
        come_apart(&mut plan, scope, &ids, memo)?;
        Ok(plan)
    })
}

/// The groups `ids`, which are in `scope`, taken apart by one level: together with one comparison when that keeps what is cut, and else
/// half by half down to one at a time, which has more ways to do it and says what is in the way.
fn come_apart(plan: &mut Plan, scope: Scope, ids: &[ObjectId], memo: &Memo) -> Result<(), Refused> {
    let next = match ids {
        [] => return Ok(()),
        [one] => apart(&plan.data, scope, *one, memo)?,
        many => match together(&plan.data, scope, many, memo) {
            Ok(all) => all,
            Err(_) => {
                let (a, b) = many.split_at(many.len() / 2);
                come_apart(plan, scope, a, memo)?;
                return come_apart(plan, scope, b, memo);
            }
        },
    };
    plan.data = next.data;
    plan.done.selection.extend(next.done.selection);
    plan.done.notices.extend(next.done.notices);
    Ok(())
}

/// The groups `ids` taken apart as they lie, compared once.
pub(super) fn together(
    before: &ProjectData,
    scope: Scope,
    ids: &[ObjectId],
    memo: &Memo,
) -> Result<Plan, Miss> {
    let mut all = Moved {
        data: before.clone(),
        ids: Selection::new(),
        lost: vec![],
    };
    let mut was = Was::new();
    for id in ids {
        let Some((own, held, from)) = opened(&all.data, *id, &mut was) else {
            continue;
        };
        let one = brought(before, &own, &was, (&held, from), scope, false)?;
        all.data = one.data;
        all.ids.extend(one.ids);
        all.lost.extend(one.lost);
    }
    all.checked(before, &was, memo)
}

/// Group `id`, which is in `scope`, taken apart by one level.
fn apart(before: &ProjectData, scope: Scope, id: ObjectId, memo: &Memo) -> Result<Plan, Refused> {
    let mut was = Was::new();
    let (own, all, from) =
        opened(before, id, &mut was).ok_or_else(|| why(n_("The selection holds no group")))?;
    moved(before, &own, &was, (&all, from), scope, memo)
}

/// `before` with what group `id` holds in a definition of its own, what that is and the definition. `was` gets the new ids.
fn opened(
    before: &ProjectData,
    id: ObjectId,
    was: &mut Was,
) -> Option<(ProjectData, Selection, Scope)> {
    let part = placed(before, id)?.part;
    let mut own = before.clone();
    let slots = (before.instances.iter())
        .chain(before.parts.iter().flat_map(|p| &p.children))
        .filter(|i| i.part == part)
        .count();
    let mut from = part;
    if slots > 1 {
        // the copies keep the shapes, and these are new ones
        let (of, new) = copy_definitions(&mut own, &[part].into());
        from = of.get(&part).copied().unwrap_or(part);
        for (new, old) in new {
            let old = was.get(&old).map_or(old, |w| w.id);
            was.insert(new, Origin::of(old));
        }
        if let Some(i) = placed_mut(&mut own, id) {
            i.part = from;
        }
    }
    let shapes = loops(&own, Some(from)).iter().map(|l| l.id);
    let all: Selection = shapes
        .chain(instances(&own, Some(from)).iter().map(|i| i.id))
        .collect();
    for held in &all {
        was.entry(*held).or_insert(Origin::of(*held)).out_of = Some(id);
    }
    Some((own, all, Some(from)))
}

/// Put into a group: the selection goes into group `target` (an instance, top-level or nested), where it lies.
pub fn add_to_group(doc: &mut Document, sel: &Selection, target: ObjectId) -> Answer {
    step(doc, tr("Put into group"), |d, memo| {
        ask(reasons::add_to_group(d, sel, target))?;
        let from = reasons::scope(d, sel).map_err(why)?;
        let all = reasons::whole(d, from, sel);
        let to = placed(d, target).map(|i| i.part);
        reparented(d, &all, from, to, memo)
    })
}

/// Take out of a group: the selection goes to where its group is, on the drawing or in the group around that one.
pub fn remove_from_group(doc: &mut Document, sel: &Selection) -> Answer {
    step(doc, tr("Take out of group"), |d, memo| {
        ask(reasons::remove_from_group(d, sel))?;
        let from = reasons::scope(d, sel).map_err(why)?;
        let all = reasons::whole(d, from, sel);
        let own = path(d, from).ok().and_then(|p| p.last().copied());
        let to = own.and_then(|id| scope_of(d, id)).flatten();
        reparented(d, &all, from, to, memo)
    })
}

fn reparented(
    d: &ProjectData,
    all: &Selection,
    from: Scope,
    to: Scope,
    memo: &Memo,
) -> Result<Plan, Refused> {
    let mut plan = moved(d, d, &Was::new(), (all, from), to, memo)?;
    for p in &d.parts {
        if !plan.data.parts.iter().any(|q| q.id == p.id) {
            let text = tr_f("{name} is empty now, so it is gone.", &[("name", &p.name)]);
            plan.done.notices.push(text);
        }
    }
    Ok(plan)
}

/// Moves `what` (shapes and groups, and where they are in `own`) to `to`. `own` cuts what `before` does; `was` says of its new ids what
/// they stand for there. First as the groups lie, and when that would change what is cut, with every group on the way brought to the
/// drawing's coordinates.
fn moved(
    before: &ProjectData,
    own: &ProjectData,
    was: &Was,
    (all, from): (&Selection, Scope),
    to: Scope,
    memo: &Memo,
) -> Result<Plan, Refused> {
    let once = |straight| {
        brought(before, own, was, (all, from), to, straight)
            .and_then(|m| m.checked(before, was, memo))
    };
    let miss = match once(false) {
        Ok(plan) => return Ok(plan),
        Err(Miss::Cut(differs)) => differs,
        Err(miss) => return Err(miss.into()),
    };
    match once(true) {
        Ok(plan) => Ok(plan),
        Err(Miss::Cut(Differs::Shape)) => Err(Miss::Cut(miss).into()),
        Err(other) => Err(other.into()),
    }
}

/// A project with something moved, not compared yet.
struct Moved {
    data: ProjectData,
    /// What was moved.
    ids: Selection,
    /// The names of the features that became plain shapes.
    lost: Vec<String>,
}

impl Moved {
    fn checked(mut self, before: &ProjectData, was: &Was, memo: &Memo) -> Result<Plan, Miss> {
        (self.lost).extend(only_regrouped(before, &mut self.data, was, memo)?);
        let mut done = Done {
            selection: self.ids,
            ..Done::default()
        };
        lost_notice(before, &mut self.data, &self.lost, &mut done.notices);
        Ok(Plan {
            data: self.data,
            done,
        })
    }
}

/// One way to do [`moved`]: with the groups on the way as they lie, or brought `straight` first.
fn brought(
    before: &ProjectData,
    own: &ProjectData,
    was: &Was,
    (all, from): (&Selection, Scope),
    to: Scope,
    straight: bool,
) -> Result<Moved, Miss> {
    let mut w = own.clone();
    let mut work = SEARCH_WORK;
    // the way out and in; that of a group in linked copies is only the step out of it
    let (up, down) = match (path(&w, from), path(&w, to)) {
        (Ok(up), Ok(down)) => (up, down),
        _ if straight => return Err(Miss::Cut(Differs::Shape)),
        _ => (last_step(&w, from), vec![]),
    };
    if straight {
        for way in [&up, &down] {
            if let Some((name, _)) = rebase(&mut w, way, &mut work).into_iter().next() {
                return Err(Miss::Why(tr_f("{name} is made again from its settings, which does not come out exactly the same here because a group around it is turned, mirrored or moved by part of 1/1000 mm. Turn, mirror or move that group back first.", &[("name", &name)])));
            }
        }
    }
    let same = up.iter().zip(&down).take_while(|(a, b)| a == b).count();
    let points = points(&w, from, all);
    let mut load = take(&mut w, from, all);
    let mut lost = vec![];
    for (n, id) in up[same..].iter().rev().enumerate() {
        let Some(inst) = placed(&w, *id).cloned() else {
            continue;
        };
        let old = old_features(own, inst.part);
        let gone = out(&w, &mut load, &inst, &old);
        // only one step onto the drawing says for sure what cannot follow there
        if !gone.is_empty() && (n > 0 || up.len() > 1) {
            return Err(Miss::Cut(Differs::Shape));
        }
        if gone.iter().any(|(_, inlay)| *inlay) {
            return Err(Miss::Why(tr("The plug of a linked inlay is made as the mirror image of its pocket where that lies on the stock. On the drawing it would be another plug than now, because the group is turned, mirrored or moved by part of 1/1000 mm. Turn, mirror or move the group back first.").into()));
        }
        lost.extend(gone.into_iter().map(|(name, _)| name));
        // on the drawing it is an original of the array the group was one of
        if to.is_none() {
            load.loops.iter_mut().for_each(|l| l.arr = inst.arr);
            load.instances.iter_mut().for_each(|i| i.arr = inst.arr);
        }
    }
    for id in &down[same..] {
        let inst = placed(&w, *id).cloned().unwrap_or_default();
        if !into(&mut load, &inst) {
            return Err(Miss::Cut(Differs::Shape));
        }
        load.loops.iter_mut().for_each(|l| l.arr = None);
        load.instances.iter_mut().for_each(|i| i.arr = None);
    }
    let ids = load.ids();
    put(&mut w, to, load);
    if let (Some(to), Ok(_)) = (to, path(&w, to)) {
        let rank = ranks(before);
        if let Some(p) = w.parts.iter_mut().find(|p| p.id == to) {
            let of = |id: &ObjectId| {
                let o = was.get(id).copied().unwrap_or(Origin::of(*id));
                let own = rank.get(&(o.id, o.out_of));
                own.or_else(|| rank.get(&(o.id, None))).copied()
            };
            p.loops.sort_by_key(|l| of(&l.id));
        }
    }
    settle(&mut w, to, all, &points, &mut work);
    for id in up.iter().rev() {
        drop_empty(&mut w, *id);
    }
    parts::cleanup_orphans(&mut w);
    crate::arrays::prune(&mut w);
    Ok(Moved { data: w, ids, lost })
}

/// The instance that places `scope`.
fn last_step(d: &ProjectData, scope: Scope) -> Vec<ObjectId> {
    (d.instances.iter())
        .chain(d.parts.iter().flat_map(|p| &p.children))
        .find(|i| Some(i.part) == scope)
        .map(|i| i.id)
        .into_iter()
        .collect()
}

/// Removes instance `id` when there is nothing in its group any more.
fn drop_empty(d: &mut ProjectData, id: ObjectId) {
    let Some(part) = placed(d, id).map(|i| i.part) else {
        return;
    };
    let empty = |p: &PartDef| p.id == part && p.loops.is_empty() && p.children.is_empty();
    if d.parts.iter().any(empty) {
        d.instances.retain(|i| i.id != id);
        d.parts
            .iter_mut()
            .for_each(|p| p.children.retain(|c| c.id != id));
    }
}

/// Import a drawing: its shapes, moved by `by`, become one group called `name`, across the layers of the file
/// (`generate::add_drawing`). They are cut where they would be as loose shapes added last. A drawing of one shape stays that shape,
/// and takes the name; one that cannot be a group comes in as loose shapes, and a notice says why.
pub fn import(doc: &mut Document, drawing: Imported, name: &str, by: [f64; 2]) -> Answer {
    let label = tr_f("Import {name}", &[("name", &name)]);
    step(doc, &label, |d, memo| {
        if drawing.loops.is_empty() {
            return Err(Refused::Why(drawing.warnings.join(" ")));
        }
        let mut loose = d.clone();
        let all = super::super::generate::add_drawing(&mut loose, drawing, by, None);
        let named = !name.trim().is_empty();
        if let [only] = all.iter().copied().collect::<Vec<_>>()[..] {
            let mut shape = loose.loops.iter_mut().filter(|l| l.id == only);
            if let Some(l) = shape.next().filter(|l| named && l.name.is_empty()) {
                l.name = name.into();
            }
            return Ok(selecting(loose, all));
        }
        let new = New {
            name: if named {
                name.into()
            } else {
                next_name(&loose)
            },
            whole: false,
        };
        let mut w = loose.clone();
        let made = gather(&mut w, None, &all, [0.0; 2], new, &mut { SEARCH_WORK });
        let kept = only_regrouped(&loose, &mut w, &Was::new(), memo);
        Ok(match (made, kept) {
            (Some((id, _)), Ok(_)) => {
                // the lock of a layer is one to unlock already
                if let Some(i) = placed_mut(&mut w, id) {
                    i.lock = false;
                }
                selecting(w, [id].into())
            }
            (_, kept) => {
                let mut plan = selecting(loose, all);
                let mut notice = tr(
                    "The drawing came in as loose shapes, because they could not become one group.",
                )
                .to_string();
                if let Err(miss) = kept {
                    notice = format!("{notice} {}", Refused::from(miss));
                }
                plan.done.notices.push(notice);
                plan
            }
        })
    })
}

fn selecting(data: ProjectData, selection: Selection) -> Plan {
    let notices = vec![];
    Plan {
        data,
        done: Done { selection, notices },
    }
}
