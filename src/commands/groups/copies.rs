//! Copies of groups and shapes: copies of their own, linked ones, Unlink, and live arrays of groups.
use super::{
    ask, lost_notice, only_regrouped, sound, step, why, Answer, Done, Miss, Plan, Refused,
};
use crate::cut_order::Was;
use crate::document::Document;
use crate::i18n::{n_, tr, tr_f};
use crate::ids::ObjectId;
use crate::model::{GridArray, PartInstance, ProjectData, ShapeGroup};
use crate::parts::regroup::{
    copy_definitions, copy_load, instances, old_features, out, placed, placed_mut, put, step_in,
    take, Load, Scope,
};
use crate::parts::same::still_cut;
use crate::selection::Selection;
use crate::shapes::linked::{self, Memo};
use crate::why::groups as reasons;
use std::collections::{BTreeMap, HashSet};

/// Duplicate: copies of the selected shapes and groups, `by` (mm on the stock) away, that nothing links to them. What a group holds
/// more than once stays linked within the copy. A copy of something locked is locked too. A copy of a group of an older version is a real group.
pub fn duplicate_independent(doc: &mut Document, sel: &Selection, by: [f64; 2]) -> Answer {
    step(doc, tr("Duplicate"), |d, memo| {
        ask(reasons::duplicate_independent(d, sel))?;
        copied(d, sel, by, false, memo)
    })
}

/// Linked duplicate: the selected groups once more, `by` (mm on the stock) away. A change in one is a change in all.
pub fn duplicate_linked(doc: &mut Document, sel: &Selection, by: [f64; 2]) -> Answer {
    step(doc, tr("Linked duplicate"), |d, memo| {
        ask(reasons::duplicate_linked(d, sel))?;
        copied(d, sel, by, true, memo)
    })
}

/// Makes the groups of copied loose shapes right for the copies: a linked feature goes on following its sources where they are copied
/// too, a text along a shape likewise, and a copy of a generated set is plain shapes.
fn own_groups(here: &ProjectData, load: &mut Load) {
    let ids = load.ids();
    let whole: HashSet<i64> = (here.groups.iter())
        .filter(|g| g.linked.is_some())
        .zip(linked::sets(here))
        .filter(|(_, set)| set.is_subset(&ids))
        .map(|(g, _)| g.id)
        .collect();
    for g in &mut load.groups {
        g.locked = false;
        g.generated = None;
        g.linked = g.linked.take().filter(|_| whole.contains(&g.id));
        if let Some(t) = &mut g.text {
            t.path_src = t.path_src.filter(|s| ids.contains(s));
        }
    }
    let nothing = |g: &ShapeGroup| g.linked.is_none() && g.text.is_none();
    let gone: Vec<i64> = (load.groups.iter().filter(|g| nothing(g)))
        .map(|g| g.id)
        .collect();
    load.groups.retain(|g| !nothing(g));
    for l in &mut load.loops {
        l.grp = l.grp.filter(|g| !gone.contains(g));
    }
}

fn copied(
    before: &ProjectData,
    sel: &Selection,
    by: [f64; 2],
    linked: bool,
    memo: &Memo,
) -> Result<Plan, Refused> {
    if !by.iter().all(|v| v.is_finite()) {
        return Err(why(n_("The distance is not a number")));
    }
    let scope = reasons::scope(before, sel).map_err(why)?;
    let all = reasons::whole(before, scope, sel);
    let mut load = take(&mut before.clone(), scope, &all);
    own_groups(&reasons::view(before, scope), &mut load);
    let mut w = before.clone();
    copy_load(&mut w, &mut load, linked);
    let mut marked: BTreeMap<i64, Selection> = BTreeMap::new();
    for l in &mut load.loops {
        l.arr = None;
        if let Some(mark) = l.ug.take() {
            marked.entry(mark).or_default().insert(l.id);
        }
    }
    load.instances.iter_mut().for_each(|i| i.arr = None);
    let [x, y] = step_in(before, scope, by);
    let moved = PartInstance {
        x,
        y,
        ..PartInstance::default()
    };
    let old = match scope {
        None => linked::invalid_in(before, &linked::Frame::Drawing),
        Some(part) => old_features(before, part),
    };
    let gone = out(&w, &mut load, &moved, &old);
    let mut lost: Vec<String> = gone.into_iter().map(|(name, _)| name).collect();
    let mut done = Done {
        selection: load.ids(),
        ..Done::default()
    };
    if !linked {
        let names: Vec<ObjectId> = load.instances.iter().map(|i| i.part).collect();
        name_copies(&mut w, &names);
    }
    put(&mut w, scope, load);
    lost.extend(checked(before, &mut w, memo)?);
    lost_notice(&lost, &mut done.notices);
    for copies in marked.into_values() {
        match super::structure::grouped(&w, &copies, memo) {
            Ok(plan) => {
                w = plan.data;
                done.selection.retain(|id| !copies.contains(id));
                done.selection.extend(plan.done.selection);
                done.notices.extend(plan.done.notices);
            }
            Err(e) => done
                .notices
                .push(tr_f("The copies are not grouped. {why}", &[("why", &e)])),
        }
    }
    Ok(Plan { data: w, done })
}

/// Names the definitions `parts`, just copied, after what they are copies of.
fn name_copies(d: &mut ProjectData, parts: &[ObjectId]) {
    for p in d.parts.iter_mut().filter(|p| parts.contains(&p.id)) {
        p.name = tr_f("{name} (copy)", &[("name", &p.name)]);
    }
}

/// The last look at a command that adds copies to `before`: what was there is cut as it was, and the copies are not drawn again by the
/// refresh that follows. Returns the names of the copied features that are linked no more.
fn checked(before: &ProjectData, w: &mut ProjectData, memo: &Memo) -> Result<Vec<String>, Miss> {
    crate::cut_order::tidy(w);
    let mut now = super::afterwards(before, w);
    linked::refresh_with(&mut now, &mut memo.clone());
    if !still_cut(before, &now) {
        return Err(Miss::Why(tr(OTHERS).into()));
    }
    sound(before, &now)?;
    let mut lost = vec![];
    if linked::any(w) {
        let wanted = w.clone();
        let after = |w: &mut ProjectData| *w = super::afterwards(before, w);
        let kept = linked::keep_outlines(&wanted, w, memo, after);
        lost = kept.map_err(|_| Miss::Why(tr(OTHERS).into()))?;
    }
    Ok(lost)
}

const OTHERS: &str = n_("Shapes that are there already would be cut otherwise with these copies: a linked inlay or another linked feature follows what its operation cuts. Give the shapes an operation of their own first, then copy them.");

/// Unlink: each selected group becomes one of its own, with everything in it that is used outside it; the other copies stay as they
/// are. Copies that are selected together become groups of their own as well.
pub fn unlink(doc: &mut Document, sel: &Selection) -> Answer {
    step(doc, tr("Unlink"), |d, memo| {
        ask(reasons::unlink(d, sel))?;
        let scope = reasons::scope(d, sel).map_err(why)?;
        let (data, was) = unlinked(d, scope, sel);
        let mut data = data;
        let mut done = Done {
            selection: sel.clone(),
            ..Done::default()
        };
        let lost = only_regrouped(d, &mut data, &was, memo)?;
        lost_notice(&lost, &mut done.notices);
        Ok(Plan { data, done })
    })
}

fn unlinked(d: &ProjectData, scope: Scope, sel: &Selection) -> (ProjectData, Was) {
    let mut w = d.clone();
    let mut was = Was::new();
    for i in instances(d, scope).iter().filter(|i| sel.contains(&i.id)) {
        let Some(top) = placed(&w, i.id).cloned() else {
            continue;
        };
        let shared = reasons::shared(&w, &top);
        let held = crate::nesting::reachable_from(&w, [top.part]);
        let (of, new) = copy_definitions(&mut w, &shared);
        for (new, old) in new {
            let old = was.get(&old).map_or(old, |w: &(ObjectId, _)| w.0);
            was.insert(new, (old, None));
        }
        let own = |p: &ObjectId| held.contains(p) && !shared.contains(p);
        for p in w.parts.iter_mut().filter(|p| own(&p.id)) {
            for c in &mut p.children {
                c.part = of.get(&c.part).copied().unwrap_or(c.part);
            }
        }
        if let (Some(&new), Some(i)) = (of.get(&top.part), placed_mut(&mut w, i.id)) {
            i.part = new;
            name_copies(&mut w, &[new]);
        }
    }
    (w, was)
}

/// A live array of the selected shapes and groups, laid out as `g`.
pub fn array(doc: &mut Document, sel: &Selection, g: GridArray) -> Answer {
    step(doc, tr("Grid array"), |d, _| {
        ask(reasons::array(d, sel))?;
        let mut data = d.clone();
        crate::arrays::create_for(&mut data, sel, g);
        sound(d, &data)?;
        let selection = sel.clone();
        let done = Done {
            selection,
            ..Done::default()
        };
        Ok(Plan { data, done })
    })
}
