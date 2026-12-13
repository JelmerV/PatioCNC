//! Saved, editable feature definitions and their ordinary drawing outlines.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::clip::Path;
use crate::i18n::{tr, tr_f};
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{LoopData, ProjectData, ShapeGroup};

use super::tile_fill::{Pattern, TileFill};
use super::{round_corners_at, CornerKind, LinkedOffset};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Feature {
    InlayPlug {
        pocket: OperationId,
        plug: OperationId,
        sources: Vec<ObjectId>,
        /// Center in the plug blank's drawing coordinates relative to its lower-left corner.
        center_mm: [f64; 2],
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

    pub fn label(&self) -> &'static str {
        match self {
            Self::Tile { .. } => tr("Tile Fill"),
            Self::InlayPlug { .. } => tr("Linked Inlay"),
            Self::Offset { .. } => tr("Linked Offset"),
            Self::Fillet { .. } => tr("Linked Fillet"),
        }
    }

    pub fn contours(&self, d: &ProjectData) -> Result<Vec<Path>, &'static str> {
        let paths = match self {
            Self::InlayPlug {
                pocket,
                plug,
                sources,
                center_mm,
            } => {
                let piece = d
                    .ops
                    .iter()
                    .find(|op| op.id == *plug && op.p.kind == crate::opkind::OpKind::Plug)
                    .ok_or_else(|| tr("The linked plug operation is missing."))?
                    .p
                    .piece
                    .as_ref();
                let pocket_op = d
                    .ops
                    .iter()
                    .find(|op| op.id == *pocket && op.p.kind == crate::opkind::OpKind::Inlay)
                    .ok_or_else(|| tr("The linked pocket operation is missing."))?;
                let expected: HashSet<_> = sources.iter().copied().collect();
                let mut outlines: Vec<_> =
                    d.loops.iter().filter(|l| d.op_cuts(pocket_op, l)).collect();
                if outlines.len() != expected.len()
                    || outlines
                        .iter()
                        .any(|l| !l.closed() || l.arr.is_some() || !expected.contains(&l.id))
                {
                    return Err(tr(
                        "The linked pocket needs its original set of closed outlines.",
                    ));
                }
                // Independent of drawing list order.
                outlines.sort_by_key(|l| l.id);
                let [x0, y0, x1, y1] = super::bbox_many(outlines.iter().copied())
                    .ok_or_else(|| tr("The linked pocket has no outlines."))?;
                let piece = piece.map(|p| p.effective(&d.stock));
                let [cx, cy] = *center_mm;
                if !center_mm
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
                {
                    return Err(tr("The plug placement is out of range."));
                }
                let [px, py] = piece.as_ref().map_or([0.0, 0.0], |p| [p.x, p.y]);
                if ![px, py, x0, y0, x1, y1]
                    .into_iter()
                    .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
                {
                    return Err(tr("The plug placement is out of range."));
                }
                if let Some(p) = &piece {
                    let [half_w, half_h] = [(x1 - x0) / 2.0, (y1 - y0) / 2.0];
                    if cx - half_w < 0.0
                        || cy - half_h < 0.0
                        || cx + half_w > p.w
                        || cy + half_h > p.h
                    {
                        return Err(tr("The linked plug no longer fits on its blank."));
                    }
                }
                let center = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
                // Mirror the same region, including its holes. The existing Plug strategy
                // applies Gap once at the plug base, its reference contour at full cutting depth.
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
                crate::clip::simplify_even_odd(&paths)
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

fn members(d: &ProjectData, group: i64) -> impl Iterator<Item = &LoopData> {
    d.loops.iter().filter(move |l| l.grp == Some(group))
}

pub fn selected<'a>(d: &'a ProjectData, selection: &BTreeSet<u64>) -> Option<(i64, &'a Feature)> {
    let first = ObjectId::from_wire(*selection.first()?);
    let id = d.loops.iter().find(|l| l.id == first)?.grp?;
    let group = d.groups.iter().find(|g| g.id == id)?;
    let link = group.linked.as_ref()?;
    (members(d, id).count() == selection.len()
        && members(d, id).all(|l| selection.contains(&l.id.get())))
    .then_some((id, link))
}

fn matches<'a>(paths: &[Path], mut shapes: impl Iterator<Item = &'a LoopData>) -> bool {
    paths.iter().all(|p| {
        shapes.next().is_some_and(|l| {
            l.closed()
                && l.pt.is_none()
                && l.cr.is_none()
                && l.el.is_none()
                && l.rc.is_none()
                && l.fj.is_none()
                && l.pts.iter().eq(p.iter().flatten())
        })
    }) && shapes.next().is_none()
}

fn materialize(d: &mut ProjectData, group: i64, paths: Vec<Path>, layer: Option<LayerId>) {
    if matches(&paths, members(d, group)) {
        return;
    }
    let old: Vec<_> = members(d, group).cloned().collect();
    let ops = old.first().map_or_else(Vec::new, |l| l.ops.clone());
    let layer = old.first().map_or(layer, |l| l.lay);
    let ug = old.first().and_then(|l| l.ug);
    let arr = old.first().and_then(|l| l.arr);
    let mut previous = old.into_iter();
    let mut shapes = paths
        .into_iter()
        .map(|path| {
            let prev = previous.next().unwrap_or_default();
            LoopData {
                id: prev.id,
                grp: Some(group),
                ug,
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
    // inherit the operation set and the user group, if they have one.
}

fn can_replace(d: &ProjectData, id: i64) -> bool {
    let mut shapes = members(d, id);
    let Some(first) = shapes.next() else {
        return true;
    };
    if shapes.any(|l| l.ops != first.ops || l.lay != first.lay || l.arr != first.arr) {
        return false;
    }
    !d.ops
        .iter()
        .filter_map(|o| o.p.tab_pts.as_ref())
        .flatten()
        .any(|tab| members(d, id).any(|l| l.id == tab.s))
}

pub fn put(
    d: &mut ProjectData,
    editing: Option<i64>,
    feature: Feature,
    layer: Option<LayerId>,
) -> Result<BTreeSet<u64>, &'static str> {
    let paths = feature.contours(d)?;
    let links = links(d);
    let owners = owners(d, &links);
    let invalid = scan(d, &links, &owners, |d, id, paths| {
        matches(paths, members(d, id))
    });
    if !sources_valid(d, &feature, &owners, &invalid)
        || feature.sources().filter_map(|s| owners.get(&s)).any(|id| {
            Some(*id) == editing
                || editing.is_some_and(|target| depends_on(*id, target, &links, &owners))
        })
    {
        return Err(tr("A linked source is invalid or depends on this feature."));
    }

    let id = if let Some(id) = editing {
        if !matches(&paths, members(d, id)) && !can_replace(d, id) {
            return Err(tr("Remove manual tabs or make the feature’s CAM assignments uniform before changing its geometry."));
        }
        let group = d
            .groups
            .iter_mut()
            .find(|g| g.id == id && g.linked.is_some())
            .ok_or_else(|| tr("The linked feature no longer exists."))?;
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
        });
        id
    };
    materialize(d, id, paths, layer);
    Ok(members(d, id).map(|l| l.id.get()).collect())
}

/// Create the existing pocket and plug operations, then retain the mirror as a saved feature.
pub fn add_inlay(
    d: &mut ProjectData,
    selection: &BTreeSet<u64>,
    layer: Option<LayerId>,
) -> Result<BTreeSet<u64>, &'static str> {
    let sources: Vec<_> = d
        .loops
        .iter()
        .filter(|l| l.closed() && l.arr.is_none() && selection.contains(&l.id.get()))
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
    let piece = crate::pieces::default_piece(&next.stock);
    let center_mm = [piece.w / 2.0, piece.h / 2.0];
    next.ops[first + 1].p.piece = Some(piece);
    let feature = Feature::InlayPlug {
        pocket,
        plug,
        sources,
        center_mm,
    };
    let output = put(&mut next, None, feature, layer)?;
    super::assign_to_op(&mut next.loops, &output, Some(plug));
    *d = next;
    Ok(output)
}

fn links(d: &ProjectData) -> Vec<(i64, Feature)> {
    d.groups
        .iter()
        .filter_map(|g| Some((g.id, g.linked.clone()?)))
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

fn scan(
    d: &ProjectData,
    links: &[(i64, Feature)],
    owners: &HashMap<ObjectId, i64>,
    valid: impl Fn(&ProjectData, i64, &[Path]) -> bool,
) -> HashSet<i64> {
    let (ready, mut invalid) = ordered(links, owners);
    for (id, def) in ready {
        if !sources_valid(d, def, owners, &invalid)
            || !def.contours(d).is_ok_and(|paths| valid(d, *id, &paths))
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

/// Refresh derived geometry inside the same document transaction as the source edit.
/// Invalid features retain their last drawing outlines so they can be picked and repaired.
pub(crate) fn refresh(d: &mut ProjectData) {
    let links = links(d);
    if links.is_empty() {
        return;
    }
    let owners = owners(d, &links);
    let occupied: HashSet<_> = owners.values().copied().collect();
    d.groups
        .retain(|g| g.linked.is_none() || occupied.contains(&g.id));
    let (ready, mut invalid) = ordered(&links, &owners);
    for (id, def) in ready {
        if !occupied.contains(id) {
            continue;
        }
        if sources_valid(d, def, &owners, &invalid) {
            if let Ok(paths) = def.contours(d) {
                if matches(&paths, members(d, *id)) {
                    continue;
                }
                if can_replace(d, *id) {
                    materialize(d, *id, paths, None);
                    continue;
                }
            }
        }
        invalid.insert(*id);
    }
}

/// Refuse generation if an assigned feature depends on invalid or outdated outlines.
pub fn check_cutting(d: &ProjectData) -> Result<(), String> {
    let links = links(d);
    if d.parts
        .iter()
        .any(|part| part.groups.iter().any(|g| g.linked.is_some()))
    {
        return Err(tr("Linked features inside a Part must be detached before generating.").into());
    }
    if links.is_empty() {
        return Ok(());
    }
    let invalid = scan(d, &links, &owners(d, &links), |d, id, paths| {
        matches(paths, members(d, id))
    });
    if let Some(g) = d.groups.iter().find(|g| {
        invalid.contains(&g.id) && members(d, g.id).any(|l| d.ops.iter().any(|op| d.op_cuts(op, l)))
    }) {
        return Err(tr_f("Linked feature {name} has invalid or outdated geometry. Edit its sources or settings before generating.", &[("name", &g.name)]));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use crate::history::Scope;
    use crate::shapes::{self, blank_project, new_rect, OffsetSide};

    #[test]
    fn saved_feature_chain_updates_in_one_undo_step_and_refuses_a_lost_source() {
        let mut file = blank_project();
        let source_id = crate::ids::fresh(&mut file.data);
        let mut source = new_rect([0.0, 0.0], [60.0, 40.0], 0.0, None);
        source.id = source_id;
        file.data.loops.push(source);
        let mut doc = Document::new(file, String::new());
        let fillet = doc
            .edit(None, |d| {
                put(
                    d,
                    None,
                    Feature::Fillet {
                        source: source_id,
                        radius_mm: 6.0,
                        corners: None,
                        point_count: None,
                    },
                    None,
                )
            })
            .0
            .unwrap();
        let fillet_id = ObjectId::from_wire(*fillet.first().unwrap());
        let offset = doc
            .edit(None, |d| {
                put(
                    d,
                    None,
                    Feature::Offset {
                        offset: LinkedOffset {
                            source: fillet_id,
                            distance_mm: 2.0,
                            side: OffsetSide::Inside,
                        },
                    },
                    None,
                )
            })
            .0
            .unwrap();
        let id = ObjectId::from_wire(*offset.first().unwrap());
        doc.edit(None, |d| {
            shapes::add_operation(d, &offset, crate::opkind::OpKind::Pocket)
        });
        let result = |d: &ProjectData| d.loops.iter().find(|l| l.id == id).unwrap().clone();
        let before = result(doc.data());
        doc.edit(None, |d| shapes::translate(&mut d.loops[0], 5.0, 0.0));
        let after = result(doc.data());
        assert_ne!(before.pts, after.pts);
        assert_eq!(before.ops, after.ops);
        assert!(check_cutting(doc.data()).is_ok());
        let saved = serde_json::to_string(doc.file()).unwrap();
        assert_eq!(crate::load_project(&saved).unwrap().data, *doc.data());
        doc.undo(Scope::All).unwrap();
        assert_eq!(result(doc.data()), before);

        doc.edit(None, |d| {
            shapes::delete_shapes(d, &[source_id.get()].into_iter().collect());
        });
        assert_eq!(result(doc.data()), before);
        assert!(check_cutting(doc.data())
            .unwrap_err()
            .contains("Linked Offset"));
        assert!(crate::pieces::generate_parts(doc.data(), crate::Units::Metric).is_err());
    }

    #[test]
    fn inlay_keeps_the_plug_center_on_its_blank_and_applies_gap_in_cam_only() {
        let mut file = blank_project();
        let data = &mut file.data;
        let mut boundary = new_rect([10.0, 10.0], [40.0, 30.0], 0.0, None);
        let mut island = new_rect([15.0, 16.0], [20.0, 22.0], 0.0, None);
        boundary.id = crate::ids::fresh(data);
        island.id = crate::ids::fresh(data);
        let sources = [boundary.id.get(), island.id.get()].into_iter().collect();
        data.loops.extend([boundary, island]);
        let mut doc = Document::new(file, String::new());
        let output = doc.edit(None, |d| add_inlay(d, &sources, None)).0.unwrap();
        let (group, _) = selected(doc.data(), &output).unwrap();
        let before: Vec<_> = members(doc.data(), group).map(LoopData::path).collect();
        assert_eq!(before.len(), 2);
        assert!(before.iter().any(|ring| crate::clip::area(ring) < 0.0));
        doc.edit(None, |d| {
            d.ops[1].p.fit = Some(0.2);
            let one = &mut d.loops[1];
            super::super::translate(one, 3.0, 0.0);
        });
        let after: Vec<_> = members(doc.data(), group).map(LoopData::path).collect();
        assert_ne!(before, after);
        assert_eq!(before[0], after[0]);
        doc.edit(None, |d| d.ops[1].p.fit = Some(0.25));
        assert_eq!(
            after,
            members(doc.data(), group)
                .map(LoopData::path)
                .collect::<Vec<_>>()
        );

        let (main, pieces) = crate::pieces::split_for_generation(doc.data()).unwrap();
        assert_eq!(main.loops.len(), 2);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].data.loops.len(), 2);
        let [x0, y0, x1, y1] = super::super::bbox_many(pieces[0].data.loops.iter()).unwrap();
        assert_eq!([(x0 + x1) / 2.0, (y0 + y1) / 2.0], [100.0, 75.0]);
    }

    #[test]
    fn importing_does_not_assign_a_missing_source_id_to_legacy_geometry() {
        let mut file = blank_project();
        let data = &mut file.data;
        let mut source = new_rect([0.0, 0.0], [30.0, 30.0], 0.0, None);
        source.id = ObjectId::from_wire(2);
        data.loops.push(source);
        let result = put(
            data,
            None,
            Feature::Offset {
                offset: LinkedOffset {
                    source: ObjectId::from_wire(2),
                    distance_mm: 2.0,
                    side: OffsetSide::Inside,
                },
            },
            None,
        )
        .unwrap();
        shapes::add_operation(data, &result, crate::opkind::OpKind::Pocket);
        // Keep a saved output with ID 2 and point its link at the missing ID 3.
        // On import, a shape without an ID used to receive 3 and become the new source.
        let Feature::Offset { offset } = data.groups[0].linked.as_mut().unwrap() else {
            panic!()
        };
        offset.source = ObjectId::from_wire(3);
        data.loops.remove(0);
        data.loops[0].id = ObjectId::from_wire(2);
        data.loops
            .push(new_rect([10.0, 10.0], [50.0, 50.0], 0.0, None));
        data.sid = 0;
        let json = serde_json::to_string(&file).unwrap();
        let loaded = crate::load_project(&json).unwrap();
        assert_ne!(loaded.data.loops[1].id, ObjectId::from_wire(3));
        assert!(check_cutting(&loaded.data).is_err());
    }
}
