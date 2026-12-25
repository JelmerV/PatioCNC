//! Linked features in groups (G13). A feature and its sources live in one place: on the drawing, or in one group's definition
//! (`PartDef`), in that definition's own coordinates. What the parent module does for the drawing is done here for each definition:
//! [`refresh_with`] puts a definition's shapes and groups in the drawing's place for as long as it takes, so a feature reads and
//! writes only the definition that holds it, and [`check_cutting`] looks at a [`view`] of it.
//!
//! A group places its features as they are, like everything else in it. One thing does not go along: a plug put on a sheet
//! stays in its place there, wherever its group is ([`Frame::Group`]). So such an inlay needs to be placed once.
use std::collections::{HashMap, HashSet};

use super::{current, has_linked, links, members, owners, refresh_pass, scan, Feature, Memo};
use crate::clip::Path;
use crate::i18n::{n_, tr, tr_f};
use crate::ids::ObjectId;
use crate::model::{LoopData, Operation, PartDef, PartInstance, ProjectData, ShapeGroup};
use crate::nesting::Defs;
use crate::opkind::OpKind;
use crate::parts::{canonical_rot, shape_local, shape_world, to_local, to_world};
use crate::selection::Selection;
use crate::shapes::tile_fill::Pattern;
use crate::shapes::{bbox, blank_project, to_i, S};

/// Where the shapes a feature reads are.
pub(crate) enum Frame {
    /// On the drawing.
    Drawing,
    /// In a group's definition, with the placement that counts for it: one that is cut, or else any. None when nothing places it.
    Group(Option<PartInstance>),
}

impl Frame {
    /// The group is an original of a live array: an inlay in it is refused, as it is on the originals of one.
    pub(super) fn repeated(&self) -> bool {
        matches!(self, Frame::Group(Some(i)) if i.arr.is_some())
    }

    /// The group stands turned on the stock.
    fn turned(&self) -> bool {
        matches!(self, Frame::Group(Some(i)) if canonical_rot(i.rot_deg) != 0.0)
    }

    /// The placement to make outlines at, when it is not in the definition's own coordinates: any with `fixed`, for what stays in
    /// its place on the stock, and else [`Frame::moved`].
    pub(super) fn place(&self, fixed: bool) -> Option<&PartInstance> {
        match self {
            Frame::Group(Some(i)) if fixed => Some(i),
            _ => self.moved(),
        }
    }

    /// The placement of a group that is neither turned nor mirrored.
    fn moved(&self) -> Option<&PartInstance> {
        match self {
            Frame::Group(Some(i)) if !i.mirror && i.rot_deg == 0.0 => Some(i),
            _ => None,
        }
    }
}

/// The outlines of `f`, which is on the drawing of `d`, as the group's definition should have them. A result is rounded to the
/// 1/1000 mm grid, and half a step goes another way at another place. So a group that is only moved has its features made where they
/// are on the stock, to the last digit as on the drawing, and those made at the definition's own origin will do as well: moving or
/// turning a group need not change what is in it. The first is the one to use when neither is there.
pub(super) fn outlines(
    f: &Feature,
    d: &ProjectData,
    frame: &Frame,
) -> Result<Vec<Vec<Path>>, &'static str> {
    if matches!(frame, Frame::Drawing) {
        return Ok(vec![f.contours(d)?]);
    }
    let Some(place) = frame.moved() else {
        return Ok(vec![f.contours_at(d, frame)?]);
    };
    let there = match f {
        Feature::InlayPlug { .. } => f.contours_at(d, frame)?,
        _ => {
            let sources: HashSet<ObjectId> = f.sources().collect();
            let from: Vec<LoopData> = (d.loops.iter().filter(|l| sources.contains(&l.id)))
                .cloned()
                .collect();
            let to: Vec<LoopData> = from.iter().map(|l| shape_world(place, l)).collect();
            let mut f = [ShapeGroup {
                id: 0,
                name: String::new(),
                locked: false,
                text: None,
                linked: Some(f.clone()),
                generated: None,
            }];
            carry(&mut f, &[], place, true, &from, &to);
            let at = ProjectData {
                loops: to,
                ..blank_project().data
            };
            let made = (f[0].linked.iter()).try_fold(vec![], |_, f| f.contours(&at))?;
            made.into_iter().map(|p| lowered(place, p)).collect()
        }
    };
    if super::kept::on_sheet(f, d) {
        return Ok(vec![there]);
    }
    let own = f.contours_at(d, &Frame::Drawing);
    Ok(std::iter::once(there).chain(own).collect())
}

/// The outlines of the tile fill `f` on the group editor's drawing `d` of a group that `at` turns or mirrors: as the group itself makes
/// them. Its tiles are laid out along the directions of the group, which the settings cannot say in those of the stock.
pub(super) fn in_opened(
    f: &Feature,
    d: &ProjectData,
    at: &PartInstance,
) -> Result<Vec<Path>, &'static str> {
    let sources: HashSet<ObjectId> = f.sources().collect();
    let from: Vec<LoopData> = (d.loops.iter().filter(|l| sources.contains(&l.id)))
        .cloned()
        .collect();
    let to: Vec<LoopData> = from.iter().map(|l| shape_local(at, l)).collect();
    let mut own = [ShapeGroup {
        id: 0,
        name: String::new(),
        locked: false,
        text: None,
        linked: Some(f.clone()),
        generated: None,
    }];
    carry(&mut own, &[], at, false, &from, &to);
    let own_drawing = ProjectData {
        loops: to,
        ..blank_project().data
    };
    let made = (own[0].linked.iter()).try_fold(vec![], |_, f| f.contours(&own_drawing))?;
    Ok(made.into_iter().map(|p| raised(at, p)).collect())
}

/// A closed outline (1/1000 mm) on the stock brought into the coordinates of the group `inst` places, as `parts::shape_local` does.
pub(super) fn lowered(inst: &PartInstance, path: Path) -> Path {
    let mut out: Path = (path.into_iter())
        .map(|[x, y]| to_local(inst, [x as f64 / S, y as f64 / S]).map(to_i))
        .collect();
    if inst.mirror && out.len() > 2 {
        out.reverse();
    }
    out
}

/// A closed outline in the coordinates `inst` places, on the stock.
pub(super) fn raised(inst: &PartInstance, path: Path) -> Path {
    let mut out: Path = (path.into_iter())
        .map(|[x, y]| to_world(inst, [x as f64 / S, y as f64 / S]).map(to_i))
        .collect();
    if inst.mirror && out.len() > 2 {
        out.reverse();
    }
    out
}

/// How a definition is placed: see [`Frame::Group`]. `arr` is the live array of a drawing's instance it is cut through.
pub(super) struct Placed {
    pub at: PartInstance,
    /// How often it is cut, without live-array copies.
    cut: usize,
    /// The one way to it when it is placed once, cut or not: its [`crate::nesting::Level::key`], as an instance in a group has the
    /// same id in every copy of that group.
    only: Option<u64>,
}

/// The placements of the definitions `wanted`.
pub(super) fn placements(d: &ProjectData, wanted: &HashSet<ObjectId>) -> HashMap<ObjectId, Placed> {
    let mut out: HashMap<ObjectId, Placed> = HashMap::new();
    if wanted.is_empty() {
        return out;
    }
    let defs = Defs::new(d);
    for top in &d.instances {
        for level in defs.levels(top) {
            if !wanted.contains(&level.part.id) {
                continue;
            }
            let at = PartInstance {
                arr: top.arr,
                ..level.place.into_owned()
            };
            let cut = usize::from(!at.skip);
            match out.get_mut(&level.part.id) {
                None => {
                    out.insert(
                        level.part.id,
                        Placed {
                            at,
                            cut,
                            only: Some(level.key),
                        },
                    );
                }
                Some(was) => {
                    if was.cut == 0 && cut == 1 {
                        was.at = at;
                    }
                    was.cut += cut;
                    was.only = None;
                }
            }
        }
    }
    out
}

pub(crate) fn has_inlay(p: &PartDef) -> bool {
    p.groups
        .iter()
        .any(|g| matches!(g.linked, Some(Feature::InlayPlug { .. })))
}

/// Whether there is a linked inlay, on the drawing or in a definition.
pub(crate) fn inlays(d: &ProjectData) -> bool {
    let inlay = |g: &ShapeGroup| matches!(g.linked, Some(Feature::InlayPlug { .. }));
    d.groups.iter().any(inlay) || d.parts.iter().any(has_inlay)
}

/// Why a group with a linked inlay is not cut, or broken up, while it is cut in more than one place.
pub(crate) const ONE_COPY: &str = n_("The plug of a linked inlay follows one pocket: delete the other copies of its group, or set them not to be cut, and give shapes outside the group a pocket operation of their own.");

/// Refresh derived geometry inside the same document transaction as the source edit.
/// Invalid features retain their last drawing outlines so they can be picked and repaired.
pub(crate) fn refresh(d: &mut ProjectData) {
    refresh_with(d, &mut Memo::default());
}

/// [`refresh`], skipping each feature whose inputs and outlines are as `memo` last saw them.
///
/// A pass resolves the features in the dependency order it finds when it starts. What an inlay follows is not fixed,
/// though: its sources are whatever its pocket cuts, and that can be the result of another feature, which the same pass
/// replaces. So passes repeat until one changes nothing, and a refreshed project is always one that a further refresh
/// leaves alone (`Document` refuses an undo that would reach any other state). Each pass settles at least one more
/// level of features, hence the bound. The features of one definition read nothing of another, so each is done on its own.
pub(crate) fn refresh_with(d: &mut ProjectData, memo: &mut Memo) {
    let linked =
        |groups: &[ShapeGroup], id: i64| (groups.iter()).any(|g| g.id == id && g.linked.is_some());
    memo.seen.retain(|(by, id), _| {
        if by.is_none() {
            return linked(&d.groups, *id);
        }
        (d.parts.iter()).any(|p| p.id == *by && linked(&p.groups, *id))
    });
    if has_linked(&d.groups) {
        passes(d, ObjectId::NONE, &Frame::Drawing, None, memo);
    }
    let held: Vec<usize> = (0..d.parts.len())
        .filter(|&k| has_linked(&d.parts[k].groups))
        .collect();
    let mut places = placements(d, &held.iter().map(|&k| d.parts[k].id).collect());
    for k in held {
        let id = d.parts[k].id;
        let placed = places.remove(&id);
        let only = placed.as_ref().and_then(|p| p.only);
        let frame = Frame::Group(placed.map(|p| p.at));
        swap(d, k);
        passes(d, id, &frame, only, memo);
        swap(d, k);
    }
}

/// Runs `f` on the drawing and on every group's definition with a feature `which` accepts, in the drawing's place.
pub(super) fn each_with(
    d: &mut ProjectData,
    which: impl Fn(&Feature) -> bool,
    mut f: impl FnMut(&mut ProjectData),
) {
    let holds =
        |groups: &[ShapeGroup]| groups.iter().any(|g| g.linked.as_ref().is_some_and(&which));
    if holds(&d.groups) {
        f(d);
    }
    for k in (0..d.parts.len())
        .filter(|&k| holds(&d.parts[k].groups))
        .collect::<Vec<_>>()
    {
        swap(d, k);
        f(d);
        swap(d, k);
    }
}

/// Exchanges the drawing's shapes and groups with those of the definition `d.parts[k]`. Twice is nothing.
pub(super) fn swap(d: &mut ProjectData, k: usize) {
    let ProjectData {
        loops,
        groups,
        parts,
        ..
    } = d;
    std::mem::swap(loops, &mut parts[k].loops);
    std::mem::swap(groups, &mut parts[k].groups);
}

fn passes(
    d: &mut ProjectData,
    held_by: ObjectId,
    frame: &Frame,
    only: Option<u64>,
    memo: &mut Memo,
) {
    let features = d.groups.iter().filter(|g| g.linked.is_some()).count();
    for _ in 0..=features {
        if !refresh_pass(d, held_by, frame, only, memo) {
            break;
        }
    }
}

/// A drawing of `loops` and `groups` alone, with the operations, sheets and layers of `d`: what a feature reads.
pub(crate) fn view(d: &ProjectData, loops: &[LoopData], groups: &[ShapeGroup]) -> ProjectData {
    ProjectData {
        loops: loops.to_vec(),
        groups: groups.to_vec(),
        ops: d.ops.clone(),
        stock: d.stock.clone(),
        sheets: d.sheets.clone(),
        layers: d.layers.clone(),
        ..blank_project().data
    }
}

/// The linked features on the drawing of `d` whose outlines are not what their sources and settings make.
pub(crate) fn invalid_in(d: &ProjectData, frame: &Frame) -> HashSet<i64> {
    let links = links(d);
    if links.is_empty() {
        return HashSet::new();
    }
    scan(d, frame, &links, &owners(d, &links))
}

/// [`invalid_in`] for each of the definitions `wanted`, at the placement that counts for it: as a refresh and [`check_cutting`] see it,
/// whichever of its copies a command works on.
pub(crate) fn stale(
    d: &ProjectData,
    wanted: &HashSet<ObjectId>,
) -> HashMap<ObjectId, HashSet<i64>> {
    let mut places = placements(d, wanted);
    (d.parts.iter())
        .filter(|p| wanted.contains(&p.id) && has_linked(&p.groups))
        .map(|p| {
            let frame = Frame::Group(places.remove(&p.id).map(|p| p.at));
            (p.id, invalid_in(&view(d, &p.loops, &p.groups), &frame))
        })
        .collect()
}

/// What belongs together, for each linked feature on the drawing of `d`: its outlines and every outline it is made from now.
/// Sources that are gone hold nothing back.
pub(crate) fn sets(d: &ProjectData) -> Vec<Selection> {
    if !has_linked(&d.groups) {
        return vec![];
    }
    let there: HashSet<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    (d.groups.iter())
        .filter_map(|g| Some((g.id, current(d, g.linked.as_ref()?))))
        .map(|(id, f)| {
            let sources = f.sources().filter(|s| there.contains(s));
            members(d, id).map(|l| l.id).chain(sources).collect()
        })
        .collect()
}

/// The features that a group editor session `sub` made or changed, itself or a source, since it was `opened`, and whose outlines are
/// somewhere else in the Part as it is `now` (as a session shows it, too): by name. The Part makes them in its own coordinates, and
/// a pattern or a plug that was laid out along the stock cannot always be told in those of a turned or mirrored one.
pub(crate) fn drawn_otherwise(
    opened: &ProjectData,
    sub: &ProjectData,
    now: &ProjectData,
) -> Vec<String> {
    // rounding of the points of an arc is no other place
    const NEAR: f64 = 0.01;
    let shape = |d: &ProjectData, id| d.loops.iter().find(|l| l.id == id).cloned();
    let boxes = |d: &ProjectData, id| -> Vec<_> { members(d, id).filter_map(bbox).collect() };
    let touched = |g: &ShapeGroup, f: &Feature| {
        !opened.groups.contains(g)
            || (current(sub, f).sources()).any(|s| shape(opened, s) != shape(sub, s))
    };
    (sub.groups.iter())
        .filter(|g| g.linked.as_ref().is_some_and(|f| touched(g, f)))
        .filter(|g| {
            let (was, is) = (boxes(sub, g.id), boxes(now, g.id));
            let near = |a: &[f64; 4], b: &[f64; 4]| (0..4).all(|k| (a[k] - b[k]).abs() < NEAR);
            was.len() != is.len() || was.iter().any(|a| !is.iter().any(|b| near(a, b)))
        })
        .map(|g| g.name.clone())
        .collect()
}

/// The settings of the features in `groups` for shapes that go out of a group (`out`: from its coordinates onto the stock, as `inst`
/// places them) or into one. `from` and `to` are the shapes before and after, with the same ids. A result is made again from the
/// settings, so what they say of places, angles and corners has to go along. The outlines need not come out the same when
/// the group is turned or mirrored: the caller looks ([`invalid_in`]).
pub(crate) fn carry(
    groups: &mut [ShapeGroup],
    ops: &[Operation],
    inst: &PartInstance,
    out: bool,
    from: &[LoopData],
    to: &[LoopData],
) {
    let point = |p: [f64; 2]| match out {
        true => to_world(inst, p),
        false => to_local(inst, p),
    };
    let turned = inst.mirror || inst.rot_deg != 0.0;
    let shape = |loops: &[LoopData], id| loops.iter().position(|l| l.id == id);
    let centre = |loops: &[LoopData], id| {
        let b = bbox(&loops[shape(loops, id)?])?;
        Some([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])
    };
    for f in groups.iter_mut().filter_map(|g| g.linked.as_mut()) {
        match f {
            Feature::Tile { fill } => {
                if let Pattern::Custom { origin_mm, .. } = &mut fill.pattern {
                    *origin_mm = point(*origin_mm);
                }
                if !turned {
                    continue;
                }
                let flip = if inst.mirror { -1.0 } else { 1.0 };
                fill.rotation_deg = canonical_rot(match out {
                    true => flip * fill.rotation_deg + inst.rot_deg,
                    false => flip * (fill.rotation_deg - inst.rot_deg),
                });
                if let (Some(a), Some(b)) = (centre(from, fill.boundary), centre(to, fill.boundary))
                {
                    let at = point([a[0] + fill.offset_mm[0], a[1] + fill.offset_mm[1]]);
                    fill.offset_mm = [at[0] - b[0], at[1] - b[1]];
                }
            }
            // one put on a sheet stays there
            Feature::InlayPlug { plug, .. } => {
                let plug = *plug;
                if turned && !(ops.iter()).any(|o| o.id == plug && o.p.sheet.is_some()) {
                    super::placed::carry(f, inst, out);
                }
            }
            // a mirrored closed outline lists its points the other way round
            Feature::Fillet {
                source,
                corners: Some(corners),
                ..
            } if inst.mirror => {
                let Some(l) = shape(from, *source).map(|i| &from[i]) else {
                    continue;
                };
                let n = l.pts.len() / 2;
                if l.closed() && n > 2 {
                    *corners = (corners.iter().filter(|&&i| i < n))
                        .map(|&i| n - 1 - i)
                        .collect();
                }
            }
            Feature::Offset { .. } | Feature::Fillet { .. } => {}
        }
    }
}

/// Makes the features of `groups`, whose outlines are among `shapes` and just came out of a group, right for the drawing without
/// changing what is cut. A feature stays linked when its outlines are, number for number, what the settings make there. A plug may be
/// numbered differently: its operation works on the area inside, so its points are numbered as the settings make them. When they make its
/// outlines in another order, as after half a turn, its shapes stay as they are, in their cutting order, and its settings say that it
/// came out of a group ([`super::placed`]).
/// The other features lose their link, and are returned: name, and whether it is an inlay. Those in `broken` were out of date before
/// and stay as they are.
pub(crate) fn settle(
    d: &ProjectData,
    shapes: &mut Vec<LoopData>,
    groups: &mut Vec<ShapeGroup>,
    broken: &HashSet<i64>,
) -> Vec<(String, bool)> {
    let mut v = view(d, shapes, groups);
    let mut lost = vec![];
    let mut tried = HashSet::new();
    // each round puts right or unlinks at least one, the first in the order they follow each other
    loop {
        let links = links(&v);
        let owners = owners(&v, &links);
        let invalid = scan(&v, &Frame::Drawing, &links, &owners);
        let (ready, _) = super::ordered(&links, &owners);
        let Some((id, f)) =
            (ready.into_iter()).find(|(id, _)| invalid.contains(id) && !broken.contains(id))
        else {
            break;
        };
        let (id, f) = (*id, f.clone());
        let inlay = matches!(f, Feature::InlayPlug { .. });
        if inlay && tried.insert((id, false)) && renumber_plug(&mut v, id, &f) {
            continue;
        }
        // rounded at another place, or listed otherwise: its settings say so from now on
        if inlay && tried.insert((id, true)) {
            let mut f = f;
            super::placed::mark(&mut f);
            if renumber_plug(&mut v, id, &f) {
                if let Some(g) = v.groups.iter_mut().find(|g| g.id == id) {
                    g.linked = Some(f);
                }
                continue;
            }
        }
        let Some(g) = v.groups.iter_mut().find(|g| g.id == id) else {
            break;
        };
        g.linked = None;
        lost.push((g.name.clone(), inlay));
    }
    std::mem::swap(shapes, &mut v.loops);
    std::mem::swap(groups, &mut v.groups);
    lost
}

/// Lists the points of each outline of plug `id` as `f` makes them. False when they are not the same outlines in the same order. Nothing
/// is changed when something other than a plug operation cuts them, as that can go by the first point. A plug with a place of its own
/// ([`super::placed`]) is right as it is, in any order.
fn renumber_plug(d: &mut ProjectData, id: i64, f: &Feature) -> bool {
    let Ok(made) = f.contours(d) else {
        return false;
    };
    let slots: Vec<usize> = (0..d.loops.len())
        .filter(|&k| d.loops[k].grp == Some(id))
        .collect();
    let own: Vec<&LoopData> = slots.iter().map(|&k| &d.loops[k]).collect();
    let paths: Vec<Path> = own.iter().map(|l| l.path()).collect();
    if super::placed::is_placed(f) {
        return super::placed::same_outlines(&made, &paths);
    }
    let plug_only = own.iter().all(|l| {
        let mut cut = d.ops.iter().filter(|o| d.op_cuts(o, l));
        cut.all(|o| o.p.kind == OpKind::Plug)
    });
    if !plug_only || made.len() != own.len() {
        return false;
    }
    let firsts: Option<Vec<usize>> = (paths.iter().zip(&made))
        .map(|(a, b)| same_outline(a, b))
        .collect();
    let Some(firsts) = firsts else {
        return false;
    };
    for (slot, first) in slots.into_iter().zip(firsts) {
        d.loops[slot].pts.rotate_left(2 * first);
    }
    true
}

/// The point of the closed outline `a` that `b` starts at, when both have the same points.
fn same_outline(a: &[[i64; 2]], b: &[[i64; 2]]) -> Option<usize> {
    let same = |k: &usize| a[*k..].iter().chain(&a[..*k]).eq(b);
    (0..a.len()).find(|k| a.len() == b.len() && same(k))
}

/// Whether a linked inlay that comes out when instance `top` is broken up is also cut somewhere else: the definition through another
/// instance, or its pocket on shapes outside it, those of the other groups in `top` included. Its plug can follow one pocket only.
pub(crate) fn inlay_elsewhere(d: &ProjectData, top: &PartInstance) -> bool {
    if !d.parts.iter().any(has_inlay) {
        return false;
    }
    let mut cut: HashSet<ObjectId> =
        crate::nesting::placed_counts(d, |i| !i.skip && i.id != top.id)
            .into_keys()
            .collect();
    let top = PartInstance {
        skip: false,
        ..top.clone()
    };
    // a group in it that is not cut stays a group
    let levels: Vec<&PartDef> = (Defs::new(d).levels(&top).iter())
        .filter(|l| !l.place.skip)
        .map(|l| l.part)
        .collect();
    if levels.iter().any(|p| has_inlay(p) && !cut.insert(p.id)) {
        return true;
    }
    cut.extend(levels.iter().map(|p| p.id));
    (levels.iter()).any(|part| {
        pockets(d, &part.loops, &part.groups).any(|o| cuts_outside(d, &cut, Some(part), o))
    })
}

/// Whether the pocket of a linked inlay on the drawing also cuts shapes that come out when instance `top` is broken up: its plug would
/// be made again to follow them.
pub(crate) fn joins_inlay(d: &ProjectData, top: &PartInstance) -> bool {
    let all: Vec<&Operation> = pockets(d, &d.loops, &d.groups).collect();
    if all.is_empty() {
        return false;
    }
    let top = PartInstance {
        skip: false,
        ..top.clone()
    };
    (Defs::new(d).levels(&top).iter())
        .filter(|l| !l.place.skip)
        .flat_map(|l| &l.part.loops)
        .any(|l| all.iter().any(|o| d.op_cuts(o, l)))
}

/// Why a group with shapes in the pocket of a linked inlay on the drawing is not broken up.
pub(crate) const JOINS: &str = n_("The pocket of a linked inlay on the drawing also cuts shapes in this group, which its plug does not follow. Broken into shapes, they would change the plug. Give them an operation of their own first.");

/// The pocket operations of the linked inlays among `groups` whose plug, among `loops`, is cut. One without a plug in the program is an
/// ordinary pocket.
fn pockets<'a>(
    d: &'a ProjectData,
    loops: &'a [LoopData],
    groups: &'a [ShapeGroup],
) -> impl Iterator<Item = &'a Operation> {
    let plugs = || d.ops.iter().filter(|o| o.p.kind == OpKind::Plug);
    let cut = move |g: &&ShapeGroup| {
        (loops.iter()).any(|l| l.grp == Some(g.id) && plugs().any(|o| d.op_cuts(o, l)))
    };
    (groups.iter())
        .filter(|g| matches!(g.linked, Some(Feature::InlayPlug { .. })))
        .filter(cut)
        .filter_map(|g| match &g.linked {
            Some(Feature::InlayPlug { pocket, .. }) => Some(*pocket),
            _ => None,
        })
        .filter_map(|pocket| d.ops.iter().find(|o| o.id == pocket))
}

/// Whether operation `o` cuts a shape on the drawing (unless `part` is none: the drawing itself) or in one of the definitions `cut`,
/// other than in `part`.
fn cuts_outside(
    d: &ProjectData,
    cut: &HashSet<ObjectId>,
    part: Option<&PartDef>,
    o: &Operation,
) -> bool {
    let own = part.map(|p| p.id);
    let drawing = part.map_or(&[][..], |_| &d.loops);
    let parts = (d.parts.iter()).filter(|p| Some(p.id) != own && cut.contains(&p.id));
    (drawing.iter())
        .chain(parts.flat_map(|p| &p.loops))
        .any(|l| d.op_cuts(o, l))
}

const OUTSIDE: &str = n_("The pocket of linked inlay {name} also cuts shapes outside its group, which its plug does not follow. Give those shapes an operation of their own.");

/// Whether operation `o` cuts a shape on the drawing, or in one of the definitions `cut`, where no linked plug of it is.
fn cuts_without_plug(d: &ProjectData, cut: &HashSet<ObjectId>, o: &Operation) -> bool {
    let bare = |loops, groups| pockets(d, loops, groups).all(|other| other.id != o.id);
    let drawing = (d.loops.iter()).filter(|_| bare(&d.loops, &d.groups));
    let parts = (d.parts.iter()).filter(|p| cut.contains(&p.id) && bare(&p.loops, &p.groups));
    drawing
        .chain(parts.flat_map(|p| &p.loops))
        .any(|l| d.op_cuts(o, l))
}

/// Refuse generation if nested groups cannot be expanded (`nesting::check`: they would be left out), or an assigned feature, on
/// the drawing or in a group that is cut, depends on invalid or outdated outlines. An inlay is refused when its pocket is cut
/// anywhere its plug does not follow: a group with it that is cut in more than one place, a shape outside the drawing or group it is
/// in (also when the group itself is skipped and nothing else has a plug there), or a second linked plug of the same pocket. So a
/// linked pocket whose plug is cut has one plug, which fits it. One whose plug is not cut is an ordinary pocket.
pub fn check_cutting(d: &ProjectData) -> Result<(), String> {
    crate::nesting::check(d).map_err(|e| e.to_string())?;
    if !super::any(d) {
        return Ok(());
    }
    let cut = crate::parts::cut_parts(d);
    check_pockets(d, &d.groups, None, &cut)?;
    check_scope(d, &Frame::Drawing)?;
    let held: Vec<&PartDef> = (d.parts.iter()).filter(|p| has_linked(&p.groups)).collect();
    let mut places = placements(d, &held.iter().map(|p| p.id).collect());
    for part in held {
        let Some(placed) = places.remove(&part.id).filter(|p| p.cut > 0) else {
            // left out of the program, plug and all: then its pocket may not cut anything that has no plug of its own
            for g in &part.groups {
                if pockets(d, &part.loops, std::slice::from_ref(g))
                    .any(|o| cuts_without_plug(d, &cut, o))
                {
                    return Err(tr_f(OUTSIDE, &[("name", &g.name)]));
                }
            }
            continue;
        };
        if placed.cut > 1 && pockets(d, &part.loops, &part.groups).next().is_some() {
            return Err(tr(ONE_COPY).into());
        }
        check_pockets(d, &part.groups, Some(part), &cut)?;
        check_scope(
            &view(d, &part.loops, &part.groups),
            &Frame::Group(Some(placed.at)),
        )?;
    }
    Ok(())
}

/// Refuse a linked inlay among `groups`, those of `part` or the drawing's, whose pocket cuts what its plug does not follow.
fn check_pockets(
    d: &ProjectData,
    groups: &[ShapeGroup],
    part: Option<&PartDef>,
    cut: &HashSet<ObjectId>,
) -> Result<(), String> {
    let loops = part.map_or(&d.loops, |p| &p.loops);
    let mut seen = HashSet::new();
    for g in groups {
        let Some(op) = pockets(d, loops, std::slice::from_ref(g)).next() else {
            continue;
        };
        if !seen.insert(op.id) {
            return Err(tr_f(
                "Linked inlay {name} is the second plug of one pocket. Delete one of the two.",
                &[("name", &g.name)],
            ));
        }
        if cuts_outside(d, cut, part, op) {
            return Err(match part {
                Some(_) => tr_f(OUTSIDE, &[("name", &g.name)]),
                None => tr_f("The pocket of linked inlay {name} also cuts shapes in a group, which its plug does not follow. Give those shapes an operation of their own.", &[("name", &g.name)]),
            });
        }
    }
    Ok(())
}

/// Why a plug on a sheet of its own is not made.
pub(super) const OFF_SHEET: &str = n_("The linked plug no longer fits on its sheet.");

fn check_scope(d: &ProjectData, frame: &Frame) -> Result<(), String> {
    let invalid = invalid_in(d, frame);
    let wrong = || {
        (d.groups.iter()).filter(|g| {
            invalid.contains(&g.id)
                && members(d, g.id).any(|l| d.ops.iter().any(|op| d.op_cuts(op, l)))
        })
    };
    let off_sheet = |g: &&ShapeGroup| {
        let f = g.linked.as_ref().filter(|f| super::kept::on_sheet(f, d));
        f.is_some_and(|f| outlines(f, d, frame).is_err_and(|e| e == tr(OFF_SHEET)))
    };
    if let Some(g) = wrong().find(off_sheet) {
        let name = [("name", &g.name as &dyn std::fmt::Display)];
        return Err(if frame.turned() {
            tr_f("The plug of linked inlay {name} does not fit on its sheet any more. Turn its group back, make the pocket smaller, or make the sheet larger and set Plug center in Edit Feature… to the middle of the sheet.", &name)
        } else {
            tr_f("The plug of linked inlay {name} does not fit on its sheet any more. Make the pocket smaller, or make the sheet larger and set Plug center in Edit Feature… to the middle of the sheet.", &name)
        });
    }
    if let Some(g) = wrong().next() {
        return Err(tr_f("Linked feature {name} has invalid or outdated geometry. Edit its sources or settings before generating.", &[("name", &g.name)]));
    }
    Ok(())
}
