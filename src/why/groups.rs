//! Why a group command does nothing: what is in the way and what to do instead (G17). The window greys the action out with the reason
//! here. The command asks it again and can still refuse: whether the program stays the same shows only when it is tried.
use super::{Reason, LOCKED};
use crate::i18n::n_;
use crate::ids::ObjectId;
use crate::model::{LoopData, PartDef, PartInstance, ProjectData};
use crate::nesting;
use crate::opkind::OpKind;
use crate::parts::regroup::{
    groups, inside, instances, loops, path, placed, repeats, scope_of, Paths, Repeated, Scope,
};
use crate::parts::{self, part_of};
use crate::selection::Selection;
use crate::shapes::linked;
use std::collections::{HashMap, HashSet};

const NOTHING: &str = n_("Select one or more shapes or groups first");
const SCOPES: &str = n_("These do not lie in the same group: select things that are all on the drawing, or all in one group.");
const GROUP_LOCKED: &str = n_("The group is locked: unlock it in the object list first.");
const HOLDS_LOCKED: &str =
    n_("Something in this group is locked, by itself or by its layer: unlock that first.");
const GROUP_HIDDEN: &str = n_("The group is hidden: show it in the object list first.");
pub(crate) const LINKED: &str =
    n_("This group has linked copies, which would change too: use Unlink on it first.");
pub(crate) const ARRAYED: &str =
    n_("A live array repeats this group: flatten or remove the array first.");
const MIXED_ARRAY: &str = n_("Only some of these belong to one live array: select originals of that array only, or flatten or remove the array first.");
const NOT_CUT: &str = n_("This group is set not to be cut, and shapes on the drawing cannot be: they would be cut from now on. Set the group to be cut first.");
const NOT_CUT_TARGET: &str = n_("This group is set not to be cut, so what goes into it would not be cut either. Set the group to be cut first.");
const INLAY: &str = n_("An inlay in this group has one plug for one pocket, so the group cannot be there twice. Delete the inlay first, copy the group, and make an inlay in each copy.");
const PLUG: &str = n_("The plug of a linked inlay is made for one pocket, and a copy would be the second one. Copy the shape without the plug and make a new inlay there.");

/// What the commands that copy next to the original say: there the plug follows copies of its pocket.
const PLUG_FOLLOWS: &str = n_("The plug of a linked inlay is made for one pocket, and a copy would be the second one. Copy only the outlines of the pocket: the plug follows them and gets the copies too.");
/// What a command says whose copies of a pocket leave its plug unmade.
pub(crate) const PLUG_LOST: &str = n_("The plug of a linked inlay follows its pocket, and it cannot be made for these copies: it would not fit on its sheet, or it holds tabs placed by hand. Make the sheet larger or remove those tabs first, or give the shapes an operation of their own.");

/// The place all of `sel` is in.
pub(crate) fn scope(d: &ProjectData, sel: &Selection) -> Result<Scope, &'static str> {
    let mut all = sel.iter().filter_map(|&id| scope_of(d, id));
    let first = all.next().ok_or(NOTHING)?;
    match all.all(|s| s == first) {
        true => Ok(first),
        false => Err(SCOPES),
    }
}

/// `sel` with everything that is selected with it: texts and linked features.
pub(crate) fn whole(d: &ProjectData, scope: Scope, sel: &Selection) -> Selection {
    let shapes: Vec<ObjectId> = (loops(d, scope).iter().map(|l| l.id))
        .filter(|id| sel.contains(id))
        .collect();
    let units = match (shapes.is_empty(), scope) {
        (true, _) => vec![],
        (_, None) => crate::selection::unit_of(d, &shapes),
        _ => crate::selection::unit_of(&view(d, scope), &shapes),
    };
    let tops = instances(d, scope).iter().map(|i| i.id);
    tops.filter(|id| sel.contains(id)).chain(units).collect()
}

/// The shapes of a place as a drawing of their own.
pub(crate) fn view(d: &ProjectData, scope: Scope) -> ProjectData {
    linked::view(d, loops(d, scope), groups(d, scope))
}

/// The shapes of `scope` that are in `sel`.
fn chosen<'a>(
    d: &'a ProjectData,
    scope: Scope,
    sel: &'a Selection,
) -> impl Iterator<Item = &'a LoopData> {
    loops(d, scope).iter().filter(|l| sel.contains(&l.id))
}

fn chosen_groups<'a>(
    d: &'a ProjectData,
    scope: Scope,
    sel: &'a Selection,
) -> impl Iterator<Item = &'a PartInstance> {
    instances(d, scope).iter().filter(|i| sel.contains(&i.id))
}

/// Whether a shape of `scope` is locked: by itself, its layer or its text.
fn shape_locked(d: &ProjectData, scope: Scope, l: &LoopData) -> bool {
    d.shape_locked(l) || text_locked(d, scope, l)
}

fn text_locked(d: &ProjectData, scope: Scope, l: &LoopData) -> bool {
    let text = |g| groups(d, scope).iter().any(|x| x.id == g && x.locked);
    l.grp.is_some_and(text)
}

/// A shape of `sel` is locked by itself or its text; what its layer says does not count.
pub(crate) fn own_lock(d: &ProjectData, scope: Scope, sel: &Selection) -> bool {
    chosen(d, scope, sel).any(|l| l.lock || text_locked(d, scope, l))
}

/// Why the first locked one of the placed groups `tops` is locked: it is itself, or a shape or group in it is, at any depth, by its own
/// lock, its layer or its text. What they hold is gone through once.
fn first_locked<'a>(d: &ProjectData, tops: impl IntoIterator<Item = &'a PartInstance>) -> Reason {
    let tops: Vec<&PartInstance> = tops.into_iter().collect();
    let held = nesting::reachable_from(d, tops.iter().map(|i| i.part));
    let locked = |p: &PartDef| {
        let scope = Some(p.id);
        p.children.iter().any(|c| c.lock) || p.loops.iter().any(|l| shape_locked(d, scope, l))
    };
    let own: HashSet<ObjectId> = (d.parts.iter())
        .filter(|p| held.contains(&p.id) && locked(p))
        .map(|p| p.id)
        .collect();
    let holds = match own.is_empty() {
        true => HashMap::new(),
        false => nesting::gathered(d, |p| own.contains(&p.id), |all, inner| *all |= inner),
    };
    tops.iter().find_map(|i| {
        let inside = holds.get(&i.part).copied().unwrap_or(false);
        (i.lock.then_some(GROUP_LOCKED)).or(inside.then_some(HOLDS_LOCKED))
    })
}

/// Something of `sel` is locked.
pub(crate) fn any_locked(d: &ProjectData, scope: Scope, sel: &Selection) -> bool {
    chosen(d, scope, sel).any(|l| shape_locked(d, scope, l))
        || locked_group(d, scope, sel).is_some()
}

/// Why a group of `sel` is locked.
fn locked_group(d: &ProjectData, scope: Scope, sel: &Selection) -> Reason {
    first_locked(d, chosen_groups(d, scope, sel))
}

/// Every placed group that is, or holds, the place `scope`.
fn around(d: &ProjectData, scope: Scope) -> impl Iterator<Item = &PartInstance> {
    (d.instances.iter())
        .chain(d.parts.iter().flat_map(|p| &p.children))
        .filter(move |i| scope.is_some_and(|part| nesting::holds(d, i.part, part)))
}

/// `scope` is in a group that is locked ([`first_locked`]), so nothing in it is changed.
fn in_locked(d: &ProjectData, scope: Scope) -> Reason {
    first_locked(d, around(d, scope))
}

/// What has to be one of a kind is not.
fn repeated(d: &ProjectData, scope: Scope) -> Reason {
    path(d, scope).err().map(|r| match r {
        Repeated::Linked => LINKED,
        Repeated::Array => ARRAYED,
    })
}

/// `sel` splits what belongs together (G13).
fn split(d: &ProjectData, scope: Scope, sel: &Selection) -> Reason {
    match scope {
        None => parts::split(d, sel),
        Some(_) => parts::split(&view(d, scope), sel),
    }
}

/// Whether an operation cuts a shape of `sel`, or of the groups in it when they are set to be cut.
fn cuts(d: &ProjectData, scope: Scope, sel: &Selection, by: impl Fn(OpKind) -> bool) -> bool {
    let cut = |l: &LoopData| d.ops.iter().any(|o| by(o.p.kind) && d.op_cuts(o, l));
    let tops: Selection = chosen_groups(d, scope, sel).map(|i| i.id).collect();
    let parts: HashSet<ObjectId> = (inside(d, &tops).into_iter())
        .filter_map(|id| Some(part_of(d, placed(d, id)?)?.id))
        .collect();
    let held = d.parts.iter().filter(|p| parts.contains(&p.id));
    chosen(d, scope, sel)
        .chain(held.flat_map(|p| &p.loops))
        .any(cut)
}

/// Whether the groups in `sel` hold a linked inlay.
fn holds_inlay(d: &ProjectData, scope: Scope, sel: &Selection) -> bool {
    let tops = chosen_groups(d, scope, sel).map(|i| i.part);
    let held = nesting::reachable_from(d, tops);
    (d.parts.iter()).any(|p| held.contains(&p.id) && linked::has_inlay(p))
}

/// Group: two or more objects in one place.
pub fn group(d: &ProjectData, sel: &Selection) -> Reason {
    let scope = match scope(d, sel) {
        Ok(scope) => scope,
        Err(why) => return Some(why),
    };
    let all = whole(d, scope, sel);
    if units(d, scope, &all) < 2 {
        return Some(n_("Select two or more objects to group"));
    }
    in_locked(d, scope).or_else(|| apart(d, scope, &all))
}

/// How many things `all` is: a text or linked feature is one.
pub(crate) fn units(d: &ProjectData, scope: Scope, all: &Selection) -> usize {
    match scope {
        None => crate::selection::unit_count(d, all),
        Some(_) => crate::selection::unit_count(&view(d, scope), all),
    }
}

/// Why `all` cannot be in one group: it is only some of what belongs together.
pub(crate) fn apart(d: &ProjectData, scope: Scope, all: &Selection) -> Reason {
    let shapes = chosen(d, scope, all).map(|l| l.arr);
    let arrays: HashSet<Option<i64>> = shapes
        .chain(chosen_groups(d, scope, all).map(|i| i.arr))
        .collect();
    if scope.is_none() && arrays.len() > 1 {
        return Some(MIXED_ARRAY);
    }
    split(d, scope, all).or_else(|| parts::arrayed_inlay(d, all))
}

/// Ungroup: a group that is not locked.
pub fn ungroup(d: &ProjectData, sel: &Selection) -> Reason {
    let scope = match scope(d, sel) {
        Ok(scope) => scope,
        Err(why) => return Some(why),
    };
    let mut tops = chosen_groups(d, scope, sel).peekable();
    if tops.peek().is_none() {
        return Some(n_("The selection holds no group"));
    }
    let locked = in_locked(d, scope).or_else(|| locked_group(d, scope, sel));
    if locked.is_some() {
        return locked;
    }
    tops.find_map(|i| {
        let own = part_of(d, i)?.loops.iter().map(|l| l.id).collect();
        if i.skip && cuts(d, Some(i.part), &own, |_| true) {
            return Some(NOT_CUT);
        }
        let on_drawing = scope.is_none() && linked::inlays(d);
        if on_drawing && linked::joins_inlay(d, i) {
            return Some(linked::JOINS);
        }
        (on_drawing && linked::inlay_elsewhere(d, i)).then_some(linked::ONE_COPY)
    })
}

/// What keeps `sel` from leaving `scope` for another place.
fn leave(d: &ProjectData, scope: Scope, sel: &Selection) -> Reason {
    let locked = in_locked(d, scope).or_else(|| locked_group(d, scope, sel));
    if locked.is_some() {
        return locked;
    }
    if any_locked(d, scope, sel) {
        return Some(LOCKED);
    }
    let arrays = chosen(d, scope, sel).map(|l| l.arr);
    let mut arrays = arrays.chain(chosen_groups(d, scope, sel).map(|i| i.arr));
    if scope.is_none() && arrays.any(|a| repeats(d, a)) {
        return Some(n_(
            "A live array repeats something of the selection: flatten or remove the array first.",
        ));
    }
    repeated(d, scope).or_else(|| split(d, scope, sel))
}

/// Whether what is in `scope` is not cut because of a group around it.
fn skipped(d: &ProjectData, scope: Scope) -> bool {
    let path = path(d, scope).unwrap_or_default();
    path.iter().any(|&id| placed(d, id).is_some_and(|i| i.skip))
}

/// Put into a group: `sel` goes into the group `target`.
pub fn add_to_group(d: &ProjectData, sel: &Selection, target: ObjectId) -> Reason {
    let from = match scope(d, sel) {
        Ok(scope) => scope,
        Err(why) => return Some(why),
    };
    let Some(group) = placed(d, target).filter(|i| part_of(d, i).is_some()) else {
        return Some(n_("Choose a group to put the selection into"));
    };
    let all = whole(d, from, sel);
    if all.contains(&target)
        || chosen_groups(d, from, &all).any(|i| nesting::holds(d, i.part, group.part))
    {
        return Some(n_("A group cannot go into itself: choose another group."));
    }
    if from == Some(group.part) {
        return Some(n_("The selection is in this group already."));
    }
    let to = Some(group.part);
    if let Some(why) = in_locked(d, to) {
        return Some(why);
    }
    let around = path(d, to).unwrap_or_default();
    if around.iter().any(|&i| placed(d, i).is_some_and(|i| i.hide)) {
        return Some(GROUP_HIDDEN);
    }
    leave(d, from, &all)
        .or_else(|| repeated(d, to))
        .or_else(|| {
            let cut = cuts(d, from, &all, |_| true);
            match (skipped(d, from), skipped(d, to)) {
                (false, true) if cut => Some(NOT_CUT_TARGET),
                (true, false) if cut => Some(NOT_CUT),
                _ => None,
            }
        })
}

/// Take out of a group: `sel` goes to where its group is.
pub fn remove_from_group(d: &ProjectData, sel: &Selection) -> Reason {
    let from = match scope(d, sel) {
        Ok(None) => return Some(n_("The selection is not in a group")),
        Ok(scope) => scope,
        Err(why) => return Some(why),
    };
    let all = whole(d, from, sel);
    leave(d, from, &all).or_else(|| {
        let own = path(d, from).ok()?.pop()?;
        let not_cut = placed(d, own).is_some_and(|i| i.skip);
        let shapes = chosen(d, from, &all).map(|l| l.id).collect();
        (not_cut && cuts(d, from, &shapes, |_| true)).then_some(NOT_CUT)
    })
}

/// Duplicate: copies of their own.
pub fn duplicate_independent(d: &ProjectData, sel: &Selection) -> Reason {
    let scope = match scope(d, sel) {
        Ok(scope) => scope,
        Err(why) => return Some(why),
    };
    let all = whole(d, scope, sel);
    if let Some(why) = in_locked(d, scope) {
        return Some(why);
    }
    copied_plug(d, scope, &all, PLUG).or_else(|| repeated(d, scope))
}

/// A copy of `all` would have the plug of a linked inlay a second time: in a group, or as loose shapes (`loose` says so).
fn copied_plug(d: &ProjectData, scope: Scope, all: &Selection, loose: &'static str) -> Reason {
    if holds_inlay(d, scope, all) {
        return Some(INLAY);
    }
    let plug = |l: &LoopData| {
        let own = groups(d, scope).iter().find(|g| Some(g.id) == l.grp);
        own.is_some_and(|g| matches!(g.linked, Some(linked::Feature::InlayPlug { .. })))
    };
    chosen(d, scope, all).any(plug).then_some(loose)
}

/// Copies of `sel` on the drawing, loose shapes and groups, in a grid or mirrored: not with the plug of a linked inlay, as for
/// [`duplicate_independent`].
pub(super) fn copies(d: &ProjectData, sel: &Selection) -> Reason {
    copied_plug(d, None, &whole(d, None, sel), PLUG_FOLLOWS)
}

/// Copies round a circle or along a path. They stay in the set of a linked feature, which is made again from its sources: a plug
/// selected with its pocket comes out right. On its own nothing would be made of it.
pub(super) fn steps(d: &ProjectData, sel: &Selection) -> Reason {
    let all = whole(d, None, sel);
    let lone = |g: &crate::model::ShapeGroup| {
        matches!(g.linked, Some(linked::Feature::InlayPlug { .. }))
            && d.loops
                .iter()
                .any(|l| l.grp == Some(g.id) && all.contains(&l.id))
            && !linked::sources_of(d, g.id).iter().any(|s| all.contains(s))
    };
    d.groups.iter().any(lone).then_some(PLUG_FOLLOWS)
}

/// Linked duplicate: another placement of the same group.
pub fn duplicate_linked(d: &ProjectData, sel: &Selection) -> Reason {
    let scope = match scope(d, sel) {
        Ok(scope) => scope,
        Err(why) => return Some(why),
    };
    if chosen(d, scope, sel).next().is_some() {
        return Some(n_(
            "Only a group can have linked copies: group the shapes first.",
        ));
    }
    if let Some(why) = in_locked(d, scope) {
        return Some(why);
    }
    let inlay = |k| matches!(k, OpKind::Inlay | OpKind::Plug);
    if holds_inlay(d, scope, sel) || cuts(d, scope, sel, inlay) {
        return Some(INLAY);
    }
    repeated(d, scope)
}

/// Unlink: a group with linked copies, which it no longer follows then.
pub fn unlink(d: &ProjectData, sel: &Selection) -> Reason {
    let scope = match scope(d, sel) {
        Ok(scope) => scope,
        Err(why) => return Some(why),
    };
    let tops: Vec<&PartInstance> = chosen_groups(d, scope, sel).collect();
    if tops.is_empty() {
        return Some(n_("Select a group with linked copies first"));
    }
    let locked = in_locked(d, scope).or_else(|| locked_group(d, scope, sel));
    if locked.is_some() {
        return locked;
    }
    if let Some(why) = repeated(d, scope) {
        return Some(why);
    }
    let more = placed_again(d);
    let tops_shared = || {
        let again = |i: &&&PartInstance| more.get(&i.part).copied().unwrap_or(false);
        tops.iter().filter(again).map(|i| shared(d, i))
    };
    if tops_shared().all(|s| s.is_empty()) {
        return Some(match tops.iter().any(|i| repeats(d, i.arr)) {
            true => n_("Only a live array repeats this group: flatten the array first, then unlink a copy."),
            false => n_("This group has no linked copies"),
        });
    }
    let inlays = d.parts.iter().filter(|p| linked::has_inlay(p));
    let inlays: Vec<ObjectId> = inlays.map(|p| p.id).collect();
    (!inlays.is_empty() && tops_shared().any(|s| inlays.iter().any(|p| s.contains(p))))
        .then_some(n_("The plug of a linked inlay in this group follows one pocket, and an unlinked copy would have a second one. Delete the inlay first, and make a new one in each group."))
}

/// For each definition whether it, or one it holds, is named by more than one instance or is placed outside the opened group. Where
/// not, [`shared`] is empty, and need not be asked of every group.
fn placed_again(d: &ProjectData) -> HashMap<ObjectId, bool> {
    let mut named: HashMap<ObjectId, usize> = HashMap::new();
    for i in (d.instances.iter()).chain(d.parts.iter().flat_map(|p| &p.children)) {
        *named.entry(i.part).or_default() += 1;
    }
    let outside = nesting::elsewhere(d);
    let own = |p: &PartDef| named.get(&p.id).is_some_and(|n| *n > 1) || outside.contains(&p.id);
    nesting::gathered(d, own, |all, inner| *all |= inner)
}

/// The definitions in the group `top` that are used outside it as well.
pub(crate) fn shared(d: &ProjectData, top: &PartInstance) -> HashSet<ObjectId> {
    let held = nesting::reachable_from(d, [top.part]);
    let used = nesting::used(d);
    let mut out: HashSet<ObjectId> = (d.instances.iter())
        .chain(
            (d.parts.iter())
                .filter(|p| used.contains(&p.id) && !held.contains(&p.id))
                .flat_map(|p| &p.children),
        )
        .filter(|i| i.id != top.id && held.contains(&i.part))
        .map(|i| i.part)
        .chain(
            nesting::elsewhere(d)
                .into_iter()
                .filter(|p| held.contains(p)),
        )
        .collect();
    // what a shared group holds is shared with it
    out = nesting::reachable_from(d, out);
    out
}

/// Resizing: shapes and groups without linked copies.
pub fn resize(d: &ProjectData, sel: &Selection) -> Reason {
    let scope = match scope(d, sel) {
        Ok(scope) => scope,
        Err(why) => return Some(why),
    };
    let all = whole(d, scope, sel);
    let locked = in_locked(d, scope).or_else(|| locked_group(d, scope, &all));
    if locked.is_some() {
        return locked;
    }
    if any_locked(d, scope, &all) {
        return Some(LOCKED);
    }
    let here = view(d, scope);
    if linked::held(&here, &all) {
        return super::linked(&here, &all);
    }
    let tops: Selection = chosen_groups(d, scope, &all).map(|i| i.id).collect();
    if let Some(why) = repeated(d, scope) {
        return Some(why);
    }
    let paths = Paths::new(d);
    for id in inside(d, &tops) {
        let Some(part) = placed(d, id).map(|i| Some(i.part)) else {
            continue;
        };
        if let Err(r) = paths.of(part) {
            return Some(match r {
                Repeated::Linked => n_("A group with linked copies keeps its size, also inside another group: use Unlink on it first."),
                Repeated::Array => ARRAYED,
            });
        }
    }
    None
}

/// Fit to stock (`commands::groups::fit_to_stock`): anything that may be resized. The command also takes a linked group that is small enough and only has to move.
pub fn fit_to_stock(d: &ProjectData, sel: &Selection) -> Reason {
    resize(d, sel).filter(|_| {
        let small = parts::selection_bbox(d, sel).is_none_or(|b| {
            let s = crate::sheets::at(d, b).stock;
            b[2] - b[0] <= s.w && b[3] - b[1] <= s.h
        });
        !small || !only_moves(d, sel)
    })
}

/// Whether `sel` may be moved: on the drawing, with nothing locked and no linked result without its sources.
fn only_moves(d: &ProjectData, sel: &Selection) -> bool {
    scope(d, sel) == Ok(None) && !any_locked(d, None, sel) && !linked::held(d, sel)
}

/// Array: nothing with an inlay, which has one plug for one pocket.
pub fn array(d: &ProjectData, sel: &Selection) -> Reason {
    match scope(d, sel) {
        Ok(None) => {}
        Ok(Some(_)) => return Some(n_("A live array repeats shapes and groups on the drawing: select the whole group, or take these out of it first.")),
        Err(why) => return Some(why),
    }
    if let Some(why) = locked_group(d, None, sel) {
        return Some(why);
    }
    if any_locked(d, None, sel) {
        return Some(LOCKED);
    }
    let mut shapes = chosen(d, None, sel).map(|l| l.arr);
    let mut placed = d.instances.iter().filter(|i| sel.contains(&i.id));
    if shapes.any(|a| a.is_some()) || placed.any(|i| i.arr.is_some()) {
        return Some(n_("A live array already repeats something of the selection. Change that array instead, or flatten or remove it first."));
    }
    repeated_inlay(d, sel)
}

/// A live array of the selection would repeat an inlay, which has one plug for one pocket.
pub(super) fn repeated_inlay(d: &ProjectData, sel: &Selection) -> Reason {
    let inlay = |k| matches!(k, OpKind::Inlay | OpKind::Plug);
    (holds_inlay(d, None, sel) || cuts(d, None, sel, inlay)).then_some(n_(
        "An inlay has one plug for one pocket, so an array cannot repeat it. Delete the inlay first, or copy the shapes and make an inlay in each copy.",
    ))
}

/// Opening a group in the editor: a locked group stays as it is until it is unlocked. One that only holds something locked opens, to
/// unlock that there.
pub fn open(d: &ProjectData, group: ObjectId) -> Reason {
    let Some(i) = placed(d, group) else {
        return Some(n_("Select a group first"));
    };
    around(d, Some(i.part))
        .any(|i| i.lock)
        .then_some(GROUP_LOCKED)
}

#[cfg(test)]
mod tests;
