//! Linked features in groups (G13). A feature and its sources live in one place: on the drawing, or in one group's definition
//! (`PartDef`), in that definition's own coordinates. What the parent module does for the drawing is done here for each definition:
//! [`refresh_with`] puts a definition's shapes and groups in the drawing's place for as long as it takes, so a feature reads and
//! writes only the definition that holds it, and [`check_cutting`] looks at a [`view`] of it.
//!
//! A group places its features as they are, like everything else in it. One thing does not go along: a plug on a blank of its own
//! stays in its place on that blank, wherever its group is ([`Frame::Group`]). So such an inlay needs to be placed once.
use std::collections::{HashMap, HashSet};

use super::{current, has_linked, links, members, owners, refresh_pass, scan, Feature, Memo};
use crate::clip::Path;
use crate::i18n::{n_, tr, tr_f};
use crate::ids::ObjectId;
use crate::model::{LoopData, Operation, PartDef, PartInstance, ProjectData, ShapeGroup};
use crate::nesting::Defs;
use crate::parts::{canonical_rot, shape_world, to_local, to_world};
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
    let blank = |f: &Feature| matches!(f, Feature::InlayPlug { plug, .. } if (d.ops.iter()).any(|o| o.id == *plug && o.p.piece.is_some()));
    if blank(f) {
        return Ok(vec![there]);
    }
    let own = f.contours_at(d, &Frame::Drawing);
    Ok(std::iter::once(there).chain(own).collect())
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

/// How a definition is placed: see [`Frame::Group`]. `arr` is the live array of a drawing's instance it is cut through.
struct Placed {
    at: PartInstance,
    /// How often it is cut, without live-array copies.
    cut: usize,
}

/// The placements of the definitions `wanted`.
fn placements(d: &ProjectData, wanted: &HashSet<ObjectId>) -> HashMap<ObjectId, Placed> {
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
                    out.insert(level.part.id, Placed { at, cut });
                }
                Some(was) => {
                    if was.cut == 0 && cut == 1 {
                        was.at = at;
                    } else if cut == 1 {
                        was.at.arr = was.at.arr.or(at.arr);
                    }
                    was.cut += cut;
                }
            }
        }
    }
    out
}

fn has_inlay(p: &PartDef) -> bool {
    p.groups
        .iter()
        .any(|g| matches!(g.linked, Some(Feature::InlayPlug { .. })))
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
    memo.0.retain(|(by, id), _| {
        if by.is_none() {
            return linked(&d.groups, *id);
        }
        (d.parts.iter()).any(|p| p.id == *by && linked(&p.groups, *id))
    });
    if has_linked(&d.groups) {
        passes(d, ObjectId::NONE, &Frame::Drawing, memo);
    }
    let held: Vec<usize> = (0..d.parts.len())
        .filter(|&k| has_linked(&d.parts[k].groups))
        .collect();
    let mut places = placements(d, &held.iter().map(|&k| d.parts[k].id).collect());
    for k in held {
        let id = d.parts[k].id;
        let frame = Frame::Group(places.remove(&id).map(|p| p.at));
        swap(d, k);
        passes(d, id, &frame, memo);
        swap(d, k);
    }
}

/// Exchanges the drawing's shapes and groups with those of the definition `d.parts[k]`. Twice is nothing.
fn swap(d: &mut ProjectData, k: usize) {
    let ProjectData {
        loops,
        groups,
        parts,
        ..
    } = d;
    std::mem::swap(loops, &mut parts[k].loops);
    std::mem::swap(groups, &mut parts[k].groups);
}

fn passes(d: &mut ProjectData, held_by: ObjectId, frame: &Frame, memo: &mut Memo) {
    let features = d.groups.iter().filter(|g| g.linked.is_some()).count();
    for _ in 0..=features {
        if !refresh_pass(d, held_by, frame, memo) {
            break;
        }
    }
}

/// A drawing of `loops` and `groups` alone, with the operations, stock and layers of `d`: what a feature reads.
pub(crate) fn view(d: &ProjectData, loops: &[LoopData], groups: &[ShapeGroup]) -> ProjectData {
    ProjectData {
        loops: loops.to_vec(),
        groups: groups.to_vec(),
        ops: d.ops.clone(),
        stock: d.stock.clone(),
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
    let vector = |v: [f64; 2]| {
        let (o, p) = (point([0.0; 2]), point(v));
        [p[0] - o[0], p[1] - o[1]]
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
            Feature::InlayPlug {
                plug, center_mm, ..
            } => {
                let blank = (ops.iter()).any(|o| o.id == *plug && o.p.piece.is_some());
                if turned && !blank {
                    *center_mm = vector(*center_mm);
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

/// Unlinks the features among the groups `made` of the drawing, just taken out of a group, whose outlines are no longer what their
/// settings make: they keep the outlines they have, and what they were made from no longer changes them. Those in `broken` were out of
/// date before and stay as they are. So does a plug its pocket would cut by its layer without the link; it is made again.
pub(crate) fn unlink_moved(d: &mut ProjectData, made: &HashSet<i64>, broken: &HashSet<i64>) {
    loop {
        let moved: HashSet<i64> = (invalid_in(d, &Frame::Drawing).into_iter())
            .filter(|g| made.contains(g) && !broken.contains(g))
            .collect();
        if moved.is_empty() {
            return;
        }
        let links = links(d);
        let owners = owners(d, &links);
        // one that follows another of them may be right once that one has outlines of its own
        let first = |f: &Feature| {
            !(f.sources().filter_map(|s| owners.get(&s))).any(|by| moved.contains(by))
        };
        let layered = |id: i64, f: &Feature| match f {
            Feature::InlayPlug { pocket, .. } => (d.ops.iter())
                .find(|o| o.id == *pocket)
                .is_some_and(|o| members(d, id).any(|l| o.p.layers.contains(&d.layer_of(l)))),
            _ => false,
        };
        let go: HashSet<i64> = (links.iter())
            .filter(|(id, f)| moved.contains(id) && first(f) && !layered(*id, f))
            .map(|(id, _)| *id)
            .collect();
        if go.is_empty() {
            return;
        }
        for g in d.groups.iter_mut().filter(|g| go.contains(&g.id)) {
            g.linked = None;
        }
    }
}

/// Whether a linked inlay in one of the definitions instance `top` places is also cut somewhere else: the definition through another
/// instance, or its pocket on shapes outside it. Its plug can follow one pocket only.
pub(crate) fn inlay_elsewhere(d: &ProjectData, top: &PartInstance) -> bool {
    if !d.parts.iter().any(has_inlay) {
        return false;
    }
    let others: HashSet<ObjectId> = crate::nesting::placed_counts(d, |i| !i.skip && i.id != top.id)
        .into_keys()
        .collect();
    let defs = Defs::new(d);
    let levels = defs.levels(top);
    let mut seen = HashSet::new();
    (levels.iter()).any(|level| {
        let part = level.part;
        let mut pockets = d.ops.iter().filter(|o| {
            (part.groups.iter()).any(
                |g| matches!(&g.linked, Some(Feature::InlayPlug { pocket, .. }) if *pocket == o.id),
            )
        });
        has_inlay(part)
            && (!seen.insert(part.id)
                || others.contains(&part.id)
                || pockets.any(|o| cuts_outside(d, &others, part, o)))
    })
}

/// Whether operation `o` cuts a shape on the drawing, or in one of the definitions `cut` other than `part`.
fn cuts_outside(d: &ProjectData, cut: &HashSet<ObjectId>, part: &PartDef, o: &Operation) -> bool {
    let parts = (d.parts.iter()).filter(|p| p.id != part.id && cut.contains(&p.id));
    (d.loops.iter())
        .chain(parts.flat_map(|p| &p.loops))
        .any(|l| d.op_cuts(o, l))
}

/// Refuse generation if nested groups cannot be expanded (`nesting::check`: they would be left out), or an assigned feature, on
/// the drawing or in a group that is cut, depends on invalid or outdated outlines. An inlay in a group is refused when it is cut
/// in more than one place, or when its pocket also cuts shapes the plug does not follow.
pub fn check_cutting(d: &ProjectData) -> Result<(), String> {
    crate::nesting::check(d).map_err(|e| e.to_string())?;
    check_scope(d, &Frame::Drawing)?;
    let held: Vec<&PartDef> = (d.parts.iter()).filter(|p| has_linked(&p.groups)).collect();
    let mut places = placements(d, &held.iter().map(|p| p.id).collect());
    let cut = match held.is_empty() {
        true => HashSet::new(),
        false => crate::parts::cut_parts(d),
    };
    for part in held {
        let Some(placed) = places.remove(&part.id).filter(|p| p.cut > 0) else {
            continue;
        };
        for (g, f) in (part.groups.iter()).filter_map(|g| Some((g, g.linked.as_ref()?))) {
            let Feature::InlayPlug { pocket, .. } = f else {
                continue;
            };
            let Some(op) = d.ops.iter().find(|o| o.id == *pocket) else {
                continue;
            };
            if placed.cut > 1 {
                return Err(tr(ONE_COPY).into());
            }
            if cuts_outside(d, &cut, part, op) {
                return Err(tr_f("The pocket of linked inlay {name} also cuts shapes outside its group, which its plug does not follow. Give those shapes an operation of their own before generating.", &[("name", &g.name)]));
            }
        }
        check_scope(
            &view(d, &part.loops, &part.groups),
            &Frame::Group(Some(placed.at)),
        )?;
    }
    Ok(())
}

fn check_scope(d: &ProjectData, frame: &Frame) -> Result<(), String> {
    let invalid = invalid_in(d, frame);
    if let Some(g) = d.groups.iter().find(|g| {
        invalid.contains(&g.id) && members(d, g.id).any(|l| d.ops.iter().any(|op| d.op_cuts(op, l)))
    }) {
        return Err(tr_f("Linked feature {name} has invalid or outdated geometry. Edit its sources or settings before generating.", &[("name", &g.name)]));
    }
    Ok(())
}
