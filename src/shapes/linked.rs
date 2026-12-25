//! Saved, editable feature definitions and their ordinary drawing outlines. A feature lives on the drawing or in a group's
//! definition (`PartDef`) together with its sources (G13); [`scope`] runs what is here on one definition.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::clip::Path;
use crate::i18n::tr;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::selection::Selection;

use super::tile_fill::{Pattern, TileFill};
use super::{round_corners_at, CornerKind, LinkedOffset};

mod kept;
mod placed;
mod scope;
pub(crate) use kept::{as_opened, settle as keep_outlines, INLAY};
pub use scope::check_cutting;
pub(crate) use scope::{
    carry, drawn_otherwise, has_inlay, inlay_elsewhere, inlays, invalid_in, joins_inlay, refresh,
    refresh_with, sets, settle, stale, view, Frame, JOINS, ONE_COPY,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Feature {
    InlayPlug {
        pocket: OperationId,
        plug: OperationId,
        sources: Vec<ObjectId>,
        /// Put on a sheet: the plug's centre from the sheet's lower-left corner. Beside its pocket (no
        /// sheet): the offset of the plug's centre from the pocket's, so the plug moves with its pocket.
        center_mm: [f64; 2],
        /// For a plug that came out of a turned or moved group ([`placed`]): the directions in which the pocket is mirrored left to
        /// right, counter-clockwise from those of the drawing, 0 up to 180 degrees. `center_mm` is in those directions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_deg: Option<f64>,
    },
    Tile {
        fill: TileFill,
    },
    Offset {
        offset: LinkedOffset,
    },
    Fillet {
        source: ObjectId,
        radius_mm: f64,
        /// Selecting every sharp corner avoids depending on a particular point numbering.
        corners: Option<BTreeSet<usize>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point_count: Option<usize>,
    },
}

impl Feature {
    pub fn sources(&self) -> impl Iterator<Item = ObjectId> + '_ {
        let (first, keep_outs, master) = match self {
            Self::InlayPlug { sources, .. } => match sources.split_first() {
                Some((&first, rest)) => (first, rest, &[][..]),
                None => (ObjectId::NONE, &[][..], &[][..]),
            },
            Self::Tile { fill } => {
                let master = match &fill.pattern {
                    Pattern::Custom { shapes, .. } => shapes.as_slice(),
                    _ => &[],
                };
                (fill.boundary, fill.keep_outs.as_slice(), master)
            }
            Self::Offset { offset } => (offset.source, &[][..], &[][..]),
            Self::Fillet { source, .. } => (*source, &[][..], &[][..]),
        };
        std::iter::once(first)
            .chain(keep_outs.iter().copied())
            .chain(master.iter().copied())
    }

    /// Points every reference to a shape at the shape `to` names.
    pub(crate) fn remap(&mut self, to: impl Fn(ObjectId) -> ObjectId) {
        match self {
            Self::InlayPlug { sources, .. } => sources.iter_mut().for_each(|s| *s = to(*s)),
            Self::Tile { fill } => {
                fill.boundary = to(fill.boundary);
                fill.keep_outs.iter_mut().for_each(|s| *s = to(*s));
                if let Pattern::Custom { shapes, .. } = &mut fill.pattern {
                    shapes.iter_mut().for_each(|s| *s = to(*s));
                }
            }
            Self::Offset { offset } => offset.source = to(offset.source),
            Self::Fillet { source, .. } => *source = to(*source),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Tile { .. } => tr("Tile Fill"),
            Self::InlayPlug { .. } => tr("Linked Inlay"),
            Self::Offset { .. } => tr("Linked Offset"),
            Self::Fillet { .. } => tr("Linked Fillet"),
        }
    }

    /// The outlines the feature has now, from the sources on the drawing of `d`.
    pub fn contours(&self, d: &ProjectData) -> Result<Vec<Path>, &'static str> {
        let opened = d.opened.as_ref().map(|o| &o.at);
        match (self, opened.filter(|i| i.mirror || i.rot_deg != 0.0)) {
            (Self::Tile { .. }, Some(at)) => scope::in_opened(self, d, at),
            _ => self.contours_at(d, &Frame::Drawing),
        }
    }

    /// [`Feature::contours`] with where the drawing of `d` is placed: a plug put on a sheet stays in its place there,
    /// however its group is placed.
    fn contours_at(&self, d: &ProjectData, frame: &Frame) -> Result<Vec<Path>, &'static str> {
        let paths = match self {
            Self::InlayPlug {
                pocket,
                plug,
                center_mm,
                turn_deg,
                ..
            } => {
                let turned = turn_deg.filter(|t| *t != 0.0).map(placed::turned);
                let op = (d.ops.iter())
                    .find(|op| op.id == *plug && op.p.kind == crate::opkind::OpKind::Plug)
                    .ok_or_else(|| tr("The linked plug operation is missing."))?;
                let sheet = crate::sheets::plugs::of_plug(d, op);
                if op.p.sheet.is_some() && sheet.is_none() {
                    return Err(tr(
                        "The sheet of the linked plug is no longer in the project.",
                    ));
                }
                // The plug follows the pocket as it is cut now: added or removed islands included.
                let outlines = pocket_outlines(d, *pocket)?;
                if frame.repeated() || outlines.iter().any(|l| !l.closed() || l.arr.is_some()) {
                    return Err(tr(
                        "The linked pocket can only cut closed outlines without a live array.",
                    ));
                }
                if sheet.is_some() && matches!(frame, Frame::Group(None)) {
                    return Err(tr("The plug placement is out of range."));
                }
                let place = frame.place(sheet.is_some());
                let outlines: Vec<Cow<LoopData>> = (outlines.into_iter())
                    .map(|l| match place {
                        Some(i) => Cow::Owned(crate::parts::shape_world(i, l)),
                        None => Cow::Borrowed(l),
                    })
                    .map(|l| match &turned {
                        Some(t) => Cow::Owned(crate::parts::shape_local(t, &l)),
                        None => l,
                    })
                    .collect();
                let [x0, y0, x1, y1] = super::bbox_many(outlines.iter().map(Cow::as_ref))
                    .ok_or_else(|| tr("The linked pocket has no outlines."))?;
                let center = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
                let [cx, cy] = match sheet {
                    Some(_) => *center_mm,
                    None => [center[0] + center_mm[0], center[1] + center_mm[1]],
                };
                if !center_mm
                    .iter()
                    .chain(turn_deg)
                    .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
                {
                    return Err(tr("The plug placement is out of range."));
                }
                let [px, py] = sheet.map_or([0.0, 0.0], |s| [s.x, s.y]);
                if ![px, py, x0, y0, x1, y1]
                    .into_iter()
                    .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
                {
                    return Err(tr("The plug placement is out of range."));
                }
                if let Some(s) = sheet {
                    let [half_w, half_h] = [(x1 - x0) / 2.0, (y1 - y0) / 2.0];
                    // against the edge of its sheet, its place is a rounding error off
                    let hair = 1e-6;
                    if cx - half_w < -hair
                        || cy - half_h < -hair
                        || cx + half_w > s.stock.w + hair
                        || cy + half_h > s.stock.h + hair
                    {
                        return Err(tr(scope::OFF_SHEET));
                    }
                }
                // Mirror the same region, including its holes. The existing Plug strategy
                // cuts it to that outline where the plug meets the pocket's surface.
                let paths: Vec<_> = outlines
                    .iter()
                    .map(|l| {
                        l.path()
                            .into_iter()
                            .map(|[x, y]| {
                                [
                                    super::to_i(px + cx + center[0] - x as f64 / super::S),
                                    super::to_i(py + cy - center[1] + y as f64 / super::S),
                                ]
                            })
                            .collect()
                    })
                    .collect();
                let mut paths = crate::clip::simplify_even_odd(&paths);
                if let Some(t) = &turned {
                    paths = paths.into_iter().map(|p| scope::raised(t, p)).collect();
                }
                match place {
                    Some(i) => paths.into_iter().map(|p| scope::lowered(i, p)).collect(),
                    None => paths,
                }
            }
            Self::Tile { fill } => fill
                .resolve(d)
                .map_err(|_| tr("Check the fill boundary, keep-outs and tile settings."))?,
            Self::Offset { offset } => offset
                .resolve(d)
                .map_err(|_| tr("The outline or offset distance is invalid."))?,
            Self::Fillet {
                source,
                radius_mm,
                corners,
                point_count,
            } => {
                let mut outlines = d
                    .loops
                    .iter()
                    .filter(|l| source.is_real() && l.id == *source);
                let l = outlines
                    .next()
                    .filter(|l| l.closed() && l.pt.is_none() && l.pts.len().is_multiple_of(2))
                    .ok_or_else(|| tr("The fillet source needs a closed outline."))?;
                if outlines.next().is_some() {
                    return Err(tr("The fillet source needs a closed outline."));
                }
                if point_count.is_some_and(|count| l.pts.len() / 2 != count) {
                    return Err(tr(
                        "The source point count changed after the corners were selected.",
                    ));
                }
                if !radius_mm.is_finite() || !(0.001..=1_000_000.0).contains(radius_mm) {
                    return Err(tr("The fillet radius is out of range."));
                }
                let (l, done, limited) =
                    round_corners_at(l, CornerKind::Fillet, *radius_mm, corners.as_ref())
                        .ok_or_else(|| tr("The selected corners can no longer be rounded."))?;
                if done == 0 {
                    return Err(tr("The fillet source has no sharp corner to round."));
                }
                if limited != 0 || corners.as_ref().is_some_and(|c| c.len() != done) {
                    return Err(tr(
                        "A selected corner is missing or the fillet radius no longer fits.",
                    ));
                }
                vec![l.path()]
            }
        };
        if paths.is_empty() {
            return Err(tr("The linked feature has no resulting outlines."));
        }
        Ok(paths)
    }
}

fn members(d: &ProjectData, group: i64) -> impl Iterator<Item = &LoopData> + Clone {
    d.loops.iter().filter(move |l| l.grp == Some(group))
}

/// The groups holding the plugs of the inlay pocket `pocket`.
fn plug_groups(d: &ProjectData, pocket: OperationId) -> HashSet<i64> {
    d.groups
        .iter()
        .filter(|g| matches!(&g.linked, Some(Feature::InlayPlug { pocket: p, .. }) if *p == pocket))
        .map(|g| g.id)
        .collect()
}

/// The outlines the inlay pocket `pocket` cuts now, ordered by ID so the drawing order does not matter.
/// Its own plugs never count, even when they sit on a layer the pocket cuts.
fn pocket_outlines(d: &ProjectData, pocket: OperationId) -> Result<Vec<&LoopData>, &'static str> {
    let op = d
        .ops
        .iter()
        .find(|op| op.id == pocket && op.p.kind == crate::opkind::OpKind::Inlay)
        .ok_or_else(|| tr("The linked pocket operation is missing."))?;
    let plugs = plug_groups(d, pocket);
    let mut outlines: Vec<_> = d
        .loops
        .iter()
        .filter(|l| d.op_cuts(op, l) && !l.grp.is_some_and(|g| plugs.contains(&g)))
        .collect();
    outlines.sort_by_key(|l| l.id);
    Ok(outlines)
}

/// The feature with an inlay's sources read from the pocket as it is cut now, so dependency order,
/// ID reservation and the saved file all name the outlines the plug is made from.
fn current(d: &ProjectData, feature: &Feature) -> Feature {
    let mut feature = feature.clone();
    if let Feature::InlayPlug {
        pocket, sources, ..
    } = &mut feature
    {
        if let Ok(outlines) = pocket_outlines(d, *pocket) {
            *sources = outlines.iter().map(|l| l.id).collect();
        }
    }
    feature
}

/// Whether the project has a linked feature for [`refresh`] to look at, on the drawing or in a group.
pub(crate) fn any(d: &ProjectData) -> bool {
    has_linked(&d.groups) || d.parts.iter().any(|p| has_linked(&p.groups))
}

fn has_linked(groups: &[ShapeGroup]) -> bool {
    groups.iter().any(|g| g.linked.is_some())
}

/// Whether `l`, on the drawing or in a group, is an outline a linked feature derives: it changes through the feature, not by
/// hand.
pub fn is_result(d: &ProjectData, l: &LoopData) -> bool {
    let linked = |groups: &[ShapeGroup]| {
        (l.grp).is_some_and(|g| groups.iter().any(|x| x.id == g && x.linked.is_some()))
    };
    // cheap first: only then look which groups the number is one of
    (linked(&d.groups) || d.parts.iter().any(|p| linked(&p.groups))) && linked(d.groups_of(l))
}

/// True when the selection holds a linked result without every source it follows. Moving, resizing or
/// reshaping only the result would be undone by the next refresh, so such an edit is refused instead.
/// With its sources selected too, the result follows them.
pub fn held(d: &ProjectData, sel: &Selection) -> bool {
    d.groups.iter().any(|g| {
        g.linked.as_ref().is_some_and(|f| {
            members(d, g.id).any(|l| sel.contains(&l.id))
                && current(d, f).sources().any(|s| !sel.contains(&s))
        })
    })
}

/// Whether the selection holds the result of a feature whose result keeps its own bearings when its sources turn: a tile
/// fill's lattice and an inlay plug's place beside its pocket are not turned with them.
pub fn keeps_bearings(d: &ProjectData, sel: &Selection) -> bool {
    d.groups.iter().any(|g| {
        matches!(
            g.linked,
            Some(Feature::Tile { .. } | Feature::InlayPlug { .. })
        ) && members(d, g.id).any(|l| sel.contains(&l.id))
    })
}

/// The corners a linked fillet picked by number follow their source through a mirror: a mirrored closed outline keeps its
/// direction by listing its points the other way round (`shapes::mirror_x`), so point `i` of `n` is point `n - 1 - i`
/// afterwards. Call it after mirroring the shapes in `sel`.
pub fn follow_mirror(d: &mut ProjectData, sel: &Selection) {
    let counts: std::collections::HashMap<ObjectId, usize> = d
        .loops
        .iter()
        .filter(|l| sel.contains(&l.id) && l.closed() && l.pts.len() / 2 > 2)
        .map(|l| (l.id, l.pts.len() / 2))
        .collect();
    for g in &mut d.groups {
        if let Some(Feature::Fillet {
            source,
            corners: Some(corners),
            ..
        }) = &mut g.linked
        {
            if let Some(&n) = counts.get(source) {
                *corners = corners
                    .iter()
                    .filter(|&&i| i < n)
                    .map(|&i| n - 1 - i)
                    .collect();
            }
        }
    }
}

/// Whether `plug_id` is the linked plug of `pocket_id`, on the drawing or in a group.
pub(crate) fn is_plug(d: &ProjectData, pocket_id: OperationId, plug_id: OperationId) -> bool {
    let this = |g: &ShapeGroup| matches!(&g.linked, Some(Feature::InlayPlug { pocket, plug, .. }) if *pocket == pocket_id && *plug == plug_id);
    d.groups.iter().any(this) || d.parts.iter().any(|p| p.groups.iter().any(this))
}

/// Puts a linked plug on `sheet` or beside its pocket, as `put_plug_on_sheet` does for an unlinked
/// plug: beside the pocket it sits 10 mm to the right of it (and moves with it from then on); on a sheet its
/// centre is `centre` from the sheet's corner. In a group this is so in the group's own directions. Returns false, changing nothing, when no
/// linked feature, on the drawing or in a group, holds this pocket and plug.
pub(crate) fn move_plug(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    sheet: Option<ObjectId>,
    centre: Option<[f64; 2]>,
) -> bool {
    let this = |f: &Feature| matches!(f, Feature::InlayPlug { pocket, plug, .. } if *pocket == pocket_id && *plug == plug_id);
    let op = d.ops.iter().position(|o| o.id == plug_id);
    let was = op.and_then(|op| d.ops[op].p.sheet);
    if was == sheet {
        return d.groups.iter().any(|g| g.linked.as_ref().is_some_and(this))
            || (d.parts.iter())
                .any(|p| p.groups.iter().any(|g| g.linked.as_ref().is_some_and(this)));
    }
    let mut found = false;
    scope::each_with(d, this, |d| {
        found = true;
        let to = match centre {
            // the offset from the pocket's centre to the plug's, as the unlinked plug is mirrored and moved by its width + 10 mm
            None => pocket_outlines(d, pocket_id)
                .ok()
                .and_then(super::bbox_many)
                .map_or([0.0, 0.0], |[x0, _, x1, _]| [(x1 - x0) + 10.0, 0.0]),
            Some(centre) => centre,
        };
        if op.is_none() {
            return;
        }
        let mut features = d.groups.iter_mut().filter_map(|g| g.linked.as_mut());
        if let Some(Feature::InlayPlug {
            center_mm,
            turn_deg,
            ..
        }) = features.find(|f| this(f))
        {
            (*center_mm, *turn_deg) = (to, None);
        }
    });
    if let (true, Some(op)) = (found, op) {
        d.ops[op].p.sheet = sheet;
    }
    found
}

/// The sheet plug operation `plug` was put on goes: the plug stays where it is drawn, from now on at its distance from the pocket.
pub(crate) fn leave_sheet(d: &mut ProjectData, plug: OperationId) {
    let this = |f: &Feature| matches!(f, Feature::InlayPlug { plug: p, .. } if *p == plug);
    scope::each_with(d, this, |d| {
        let centre = |b: [f64; 4]| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let found = d.groups.iter().find_map(|g| match &g.linked {
            Some(f @ Feature::InlayPlug { pocket, .. }) if this(f) => Some((g.id, *pocket)),
            _ => None,
        });
        let Some((group, pocket)) = found else { return };
        let from = (pocket_outlines(d, pocket).ok()).and_then(super::bbox_many);
        let now = super::bbox_many(members(d, group));
        let (Some(from), Some(now)) = (from.map(centre), now.map(centre)) else {
            return;
        };
        for g in d.groups.iter_mut().filter(|g| g.id == group) {
            if let Some(Feature::InlayPlug { center_mm, .. }) = &mut g.linked {
                *center_mm = [now[0] - from[0], now[1] - from[1]];
            }
        }
    });
    for o in d.ops.iter_mut().filter(|o| o.id == plug) {
        o.p.sheet = None;
    }
}

/// The outlines linked feature `group` is made from, as it reads them now.
pub fn sources_of(d: &ProjectData, group: i64) -> Vec<ObjectId> {
    d.groups
        .iter()
        .find(|g| g.id == group)
        .and_then(|g| g.linked.as_ref())
        .map_or_else(Vec::new, |f| current(d, f).sources().collect())
}

pub fn selected<'a>(d: &'a ProjectData, selection: &Selection) -> Option<(i64, &'a Feature)> {
    let first = *selection.first()?;
    let id = d.loops.iter().find(|l| l.id == first)?.grp?;
    let group = d.groups.iter().find(|g| g.id == id)?;
    let link = group.linked.as_ref()?;
    (members(d, id).count() == selection.len() && members(d, id).all(|l| selection.contains(&l.id)))
        .then_some((id, link))
}

/// Whether `shapes` are the outlines `paths`, point for point, each coordinate at most `off` (1/1000 mm) away.
fn matches<'a>(paths: &[Path], mut shapes: impl Iterator<Item = &'a LoopData>, off: i64) -> bool {
    paths.iter().all(|p| {
        shapes.next().is_some_and(|l| {
            l.closed()
                && l.pt.is_none()
                && l.cr.is_none()
                && l.el.is_none()
                && l.rc.is_none()
                && l.fj.is_none()
                && l.pts.len() == 2 * p.len()
                && (l.pts.iter().zip(p.iter().flatten())).all(|(a, b)| (a - b).abs() <= off)
        })
    }) && shapes.next().is_none()
}

/// Whether the outlines `shapes` are the outlines `paths` that the feature `f` makes: up to `off` point for point, or for a plug that
/// came out of a turned group up to its own rounding. None: nothing may be different.
fn up_to_date<'a>(
    f: &Feature,
    paths: &[Path],
    shapes: impl Iterator<Item = &'a LoopData> + Clone,
    off: Option<i64>,
) -> bool {
    if off.is_none() || !placed::is_placed(f) {
        return matches(paths, shapes, off.unwrap_or(0));
    }
    let own: Vec<Path> = shapes.clone().map(LoopData::path).collect();
    matches(&own, shapes, 0) && placed::same_outlines(paths, &own)
}

fn materialize(d: &mut ProjectData, group: i64, paths: Vec<Path>, layer: Option<LayerId>) {
    if matches(&paths, members(d, group), 0) {
        return;
    }
    let old: Vec<_> = members(d, group).cloned().collect();
    let ops = old.first().map_or_else(Vec::new, |l| l.ops.clone());
    let layer = old.first().map_or(layer, |l| l.lay);
    let arr = old.first().and_then(|l| l.arr);
    let mut previous = old.into_iter();
    let mut shapes = paths
        .into_iter()
        .map(|path| {
            let prev = previous.next().unwrap_or_default();
            LoopData {
                id: prev.id,
                grp: Some(group),
                arr,
                lay: layer,
                c: 1,
                ops: ops.clone(),
                name: prev.name,
                hide: prev.hide,
                lock: prev.lock,
                start: prev.start,
                pts: path.into_iter().flatten().collect(),
                ..Default::default()
            }
        })
        .collect::<Vec<_>>();
    let mut replacement = shapes.drain(..);
    // Keep result IDs and drawing order for a resized feature.
    d.loops.retain_mut(|l| {
        if l.grp != Some(group) {
            true
        } else if let Some(new) = replacement.next() {
            *l = new;
            true
        } else {
            false
        }
    });
    d.loops.extend(replacement);
    crate::ids::normalize(d);
    // When the operation geometry changes the result IDs remain stable. New members
    // inherit the operation set.
}

fn can_replace(d: &ProjectData, id: i64) -> bool {
    let mut shapes = members(d, id);
    let Some(first) = shapes.next() else {
        return true;
    };
    if shapes.any(|l| l.ops != first.ops || l.lay != first.lay || l.arr != first.arr) {
        return false;
    }
    // the tabs of the drawing and those the groups' definitions hold: ids are the project's, so either list will do
    let mut tabs = (d.ops.iter().filter_map(|o| o.p.tab_pts.as_ref()))
        .flatten()
        .map(|t| t.s)
        .chain(d.parts.iter().flat_map(|p| &p.tabs).map(|t| t.s));
    !tabs.any(|s| members(d, id).any(|l| l.id == s))
}

pub fn put(
    d: &mut ProjectData,
    editing: Option<i64>,
    feature: Feature,
    layer: Option<LayerId>,
) -> Result<Selection, &'static str> {
    let feature = current(d, &feature);
    let paths = feature.contours(d)?;
    let links = links(d);
    let owners = owners(d, &links);
    let invalid = scan(d, &Frame::Drawing, &links, &owners);
    if !sources_valid(d, &feature, &owners, &invalid)
        || feature.sources().filter_map(|s| owners.get(&s)).any(|id| {
            Some(*id) == editing
                || editing.is_some_and(|target| depends_on(*id, target, &links, &owners))
        })
    {
        return Err(tr("A linked source is invalid or depends on this feature."));
    }

    let id = if let Some(id) = editing {
        if !matches(&paths, members(d, id), 0) && !can_replace(d, id) {
            return Err(tr("Remove manual tabs or make the feature’s CAM assignments uniform before changing its geometry."));
        }
        let off = kept::tolerance(&feature, d, &Frame::Drawing);
        let up_to_date = up_to_date(&feature, &paths, members(d, id), Some(off));
        let group = d
            .groups
            .iter_mut()
            .find(|g| g.id == id && g.linked.is_some())
            .ok_or_else(|| tr("The linked feature no longer exists."))?;
        // nothing changed: its outlines keep their rounding
        if up_to_date && group.linked.as_ref() == Some(&feature) {
            return Ok(members(d, id).map(|l| l.id).collect());
        }
        group.linked = Some(feature);
        id
    } else {
        let id = d
            .groups
            .iter()
            .map(|g| g.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| tr("Could not allocate a linked feature."))?;
        d.groups.push(ShapeGroup {
            id,
            name: feature.label().to_owned(),
            locked: false,
            text: None,
            linked: Some(feature),
            generated: None,
        });
        id
    };
    materialize(d, id, paths, layer);
    Ok(members(d, id).map(|l| l.id).collect())
}

/// Create the existing pocket and plug operations, then retain the mirror as a saved feature.
pub fn add_inlay(
    d: &mut ProjectData,
    selection: &Selection,
    layer: Option<LayerId>,
) -> Result<Selection, &'static str> {
    let sources: Vec<_> = d
        .loops
        .iter()
        .filter(|l| l.closed() && l.arr.is_none() && selection.contains(&l.id))
        .map(|l| l.id)
        .collect();
    if sources.is_empty() || sources.len() != selection.len() {
        return Err(tr("Select closed outlines for the linked pocket."));
    }
    let mut next = d.clone();
    let first = next.ops.len();
    let start = next.loops.len();
    super::add_inlay(&mut next, selection);
    let pocket = next.ops[first].id;
    let plug = next.ops[first + 1].id;
    next.loops.truncate(start);
    // a board of its own, as large as the one the pocket is in
    let on = crate::sheets::plugs::of_operation(&next, pocket);
    let stock = crate::sheets::all(&next)
        .get(on)
        .map_or_else(|| next.stock.clone(), |s| s.stock.clone());
    let stock = crate::sheets::plug_stock(&stock);
    let center_mm = [stock.w / 2.0, stock.h / 2.0];
    let place = crate::sheets::PlugPlace::New(stock);
    let sheet = crate::sheets::plugs::sheet_for(&mut next, &place).map_err(|e| e.text())?;
    next.ops[first + 1].p.sheet = sheet;
    let feature = Feature::InlayPlug {
        pocket,
        plug,
        sources,
        center_mm,
        turn_deg: None,
    };
    let output = put(&mut next, None, feature, layer)?;
    super::assign_to_op(&mut next.loops, &output, Some(plug));
    *d = next;
    Ok(output)
}

fn links(d: &ProjectData) -> Vec<(i64, Feature)> {
    d.groups
        .iter()
        .filter_map(|g| Some((g.id, current(d, g.linked.as_ref()?))))
        .collect()
}

fn owners(d: &ProjectData, links: &[(i64, Feature)]) -> HashMap<ObjectId, i64> {
    let ids: HashSet<_> = links.iter().map(|(id, _)| *id).collect();
    d.loops
        .iter()
        .filter_map(|l| l.grp.filter(|g| ids.contains(g)).map(|g| (l.id, g)))
        .collect()
}

fn depends_on(
    source: i64,
    target: i64,
    links: &[(i64, Feature)],
    owners: &HashMap<ObjectId, i64>,
) -> bool {
    let mut seen = HashSet::new();
    let mut pending = vec![source];
    while let Some(id) = pending.pop() {
        if id == target {
            return true;
        }
        if seen.insert(id) {
            if let Some((_, def)) = links.iter().find(|(g, _)| *g == id) {
                pending.extend(def.sources().filter_map(|s| owners.get(&s).copied()));
            }
        }
    }
    false
}

fn ordered<'a>(
    links: &'a [(i64, Feature)],
    owners: &HashMap<ObjectId, i64>,
) -> (Vec<&'a (i64, Feature)>, HashSet<i64>) {
    let mut pending: HashSet<_> = links.iter().map(|(id, _)| *id).collect();
    let mut ready = Vec::new();
    while !pending.is_empty() {
        let before = pending.len();
        for link @ (id, def) in links {
            if pending.contains(id)
                && def
                    .sources()
                    .filter_map(|s| owners.get(&s))
                    .all(|p| !pending.contains(p))
            {
                pending.remove(id);
                ready.push(link);
            }
        }
        if pending.len() == before {
            break;
        }
    }
    (ready, pending)
}

/// The features whose outlines are not what their sources and settings make.
fn scan(
    d: &ProjectData,
    frame: &Frame,
    links: &[(i64, Feature)],
    owners: &HashMap<ObjectId, i64>,
) -> HashSet<i64> {
    let (ready, mut invalid) = ordered(links, owners);
    for (id, def) in ready {
        let off = kept::tolerance(def, d, frame);
        if !sources_valid(d, def, owners, &invalid)
            || !scope::outlines(def, d, frame).is_ok_and(|made| {
                made.iter()
                    .any(|paths| up_to_date(def, paths, members(d, *id), Some(off)))
            })
        {
            invalid.insert(*id);
        }
    }
    invalid
}

fn sources_valid(
    d: &ProjectData,
    feature: &Feature,
    owners: &HashMap<ObjectId, i64>,
    invalid: &HashSet<i64>,
) -> bool {
    feature
        .sources()
        .filter_map(|s| owners.get(&s))
        .all(|id| !invalid.contains(id) && members(d, *id).count() == 1)
}

/// What the last refresh found for each feature (by the definition that holds it, none for the drawing, and its group ID), so an
/// edit that leaves a feature's inputs and outlines alone does not resolve its geometry again, and one that only gives a definition
/// another place does not draw it again. Not saved: without an entry a feature is resolved, and stays as it is when it is up to date.
#[derive(Clone, Debug, Default)]
pub struct Memo {
    seen: HashMap<(ObjectId, i64), Seen>,
    /// Look whether a state that was refreshed before is as a refresh leaves it: what is up to date stays as it is.
    look: bool,
    /// The features a refresh unlinked, by definition and group: they would have been drawn again although nothing they are made from
    /// changed.
    unlinked: Vec<(ObjectId, i64)>,
}

impl Memo {
    /// Runs `f` with this memo for a state that a refresh left before.
    pub(crate) fn looking<R>(&mut self, f: impl FnOnce(&mut Memo) -> R) -> R {
        self.look = true;
        let r = f(self);
        self.look = false;
        self.unlinked.clear();
        r
    }

    /// What to say about the features unlinked since the last call that are so in `d`: an edit refused or taken back leaves nothing.
    pub(crate) fn unlinked_note(&mut self, d: &ProjectData) -> Option<String> {
        let names: Vec<&str> = std::mem::take(&mut self.unlinked)
            .into_iter()
            .filter_map(|(part, id)| {
                let part = d.parts.iter().find(|p| p.id == part)?;
                let g = part.groups.iter().find(|g| g.id == id)?;
                g.linked.is_none().then_some(g.name.as_str())
            })
            .collect();
        (!names.is_empty()).then(|| unlinked_text(&names))
    }
}

/// What a step says about the linked features `names` that it unlinked.
pub(crate) fn unlinked_text(names: &[&str]) -> String {
    crate::i18n::tr_nf(
        names.len() as u64,
        "{names} no longer follows its source: drawn again, it would not come out exactly as it was. Undo links it again.",
        "{names} no longer follow their sources: drawn again, they would not come out exactly as they were. Undo links them again.",
        &[("names", &names.join(", "))],
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    /// The settings and source outlines.
    inputs: u64,
    outlines: u64,
    /// The placement they were made at, and whose it is when it was the only one ([`refresh_pass`]).
    at: Option<[u64; 2]>,
    by: Option<u64>,
}

/// What a feature reads of a source outline: not its name, whether it is hidden or locked, what cuts it or what it is grouped with.
fn geometry(l: &LoopData) -> LoopData {
    LoopData {
        ops: vec![],
        grp: None,
        lay: None,
        name: String::new(),
        hide: false,
        lock: false,
        start: None,
        arr: None,
        ..l.clone()
    }
}

/// The settings and source outlines a feature's geometry depends on, for an inlay its plug's sheet too.
fn inputs_hash(d: &ProjectData, feature: &Feature) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(feature).ok()?.hash(&mut h);
    if let Feature::InlayPlug { plug, .. } = feature {
        for o in d.ops.iter().filter(|o| o.id == *plug) {
            o.p.sheet.hash(&mut h);
            if let Some(s) = crate::sheets::plugs::of_plug(d, o) {
                [s.x, s.y, s.stock.w, s.stock.h]
                    .map(f64::to_bits)
                    .hash(&mut h);
            }
        }
    }
    for source in feature.sources() {
        for l in d.loops.iter().filter(|l| l.id == source) {
            serde_json::to_string(&geometry(l)).ok()?.hash(&mut h);
        }
    }
    Some(h.finish())
}

/// The outlines of a feature, with everything [`matches`] compares.
fn members_hash(d: &ProjectData, group: i64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for l in members(d, group) {
        (
            l.id,
            l.closed(),
            l.pt.is_some(),
            l.cr.is_some(),
            l.el.is_some(),
        )
            .hash(&mut h);
        (l.rc.is_some(), l.fj.is_some(), &l.pts).hash(&mut h);
    }
    h.finish()
}

/// One pass of [`refresh_with`] over the features of one definition, whose shapes and groups are those of `d` now; true when
/// it changed them. `only`: the way to the definition when it is placed once.
fn refresh_pass(
    d: &mut ProjectData,
    held_by: ObjectId,
    frame: &Frame,
    only: Option<u64>,
    memo: &mut Memo,
) -> bool {
    let links = links(d);
    memo.seen
        .retain(|(by, id), _| *by != held_by || links.iter().any(|(g, _)| g == id));
    if links.is_empty() {
        return false;
    }
    let mut changed = false;
    // an inlay's sources are the outlines its pocket cuts now
    for g in &mut d.groups {
        if let Some(stored @ Feature::InlayPlug { .. }) = &mut g.linked {
            if let Some((_, now)) = links.iter().find(|(id, _)| *id == g.id) {
                if stored != now {
                    *stored = now.clone();
                    changed = true;
                }
            }
        }
    }
    let owners = owners(d, &links);
    let occupied: HashSet<_> = owners.values().copied().collect();
    let groups = d.groups.len();
    d.groups
        .retain(|g| g.linked.is_none() || occupied.contains(&g.id));
    changed |= d.groups.len() != groups;
    let (ready, mut invalid) = ordered(&links, &owners);
    for (id, def) in ready {
        if !occupied.contains(id) {
            continue;
        }
        if sources_valid(d, def, &owners, &invalid) {
            let inlay = matches!(def, Feature::InlayPlug { .. });
            let was = memo.seen.get(&(held_by, *id)).copied();
            let is = |d: &ProjectData, inputs| Seen {
                inputs,
                outlines: members_hash(d, *id),
                at: (frame.place(false)).map(|i| [i.x.to_bits(), i.y.to_bits()]),
                by: only,
            };
            let inputs = inputs_hash(d, def);
            let now = inputs.map(|i| is(d, i));
            // an inlay reads more than its inputs, and is cheap to mirror again
            if !inlay && now.is_some() && was == now {
                continue;
            }
            let same = was.zip(now).filter(|(was, now)| was.inputs == now.inputs);
            // the only copy was moved: its results are rounded where it is now, as on the drawing
            let moved = same.is_some_and(|(was, now)| {
                only.is_some() && was.by == only && was.at != now.at && now.at.is_some()
            });
            // nothing it is made from changed, but another copy counts now: what is cut stays
            let stays = held_by.is_real()
                && !moved
                && !inlay
                && !memo.look
                && same.is_some_and(|(a, b)| a.outlines == b.outlines);
            let unlink = |d: &mut ProjectData, memo: &mut Memo| {
                if let Some(g) = d.groups.iter_mut().find(|g| g.id == *id) {
                    g.linked = None;
                    memo.unlinked.push((held_by, *id));
                }
                memo.seen.remove(&(held_by, *id));
            };
            let made = scope::outlines(def, d, frame);
            if made.is_err() && stays {
                // a tile that fits its field exactly may not fit it there, by a rounding
                unlink(d, memo);
                changed = true;
                continue;
            }
            if let Ok(mut made) = made {
                let edited = was.is_some() && same.is_none();
                // tabs or different operations hold its outlines: they are not made again for their rounding alone, and what
                // follows them must not wait for that
                let free = can_replace(d, *id);
                let off = match !memo.look && free && (moved || edited) {
                    true => None,
                    false => Some(kept::tolerance(def, d, frame)),
                };
                let unchanged = made
                    .iter()
                    .any(|p| up_to_date(def, p, members(d, *id), off));
                let paths = made.swap_remove(0);
                if unchanged || free {
                    if !unchanged && stays {
                        unlink(d, memo);
                        changed = true;
                        continue;
                    }
                    if !unchanged {
                        materialize(d, *id, paths, None);
                        changed = true;
                    }
                    match inputs {
                        Some(i) => memo.seen.insert((held_by, *id), is(d, i)),
                        None => memo.seen.remove(&(held_by, *id)),
                    };
                    continue;
                }
            }
        }
        memo.seen.remove(&(held_by, *id));
        invalid.insert(*id);
    }
    changed
}

#[cfg(test)]
mod tests;
