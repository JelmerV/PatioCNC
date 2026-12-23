//! What the loader does with the linked features that a file holds in Parts (`persistence::compat`, L-PROJ-06). Older versions edited a
//! Part on the stock and kept the settings of its features as they were there, so they may not make its outlines in its own
//! coordinates. The outlines in the file are what was drawn: nothing here changes one.
use std::collections::HashSet;

use super::kept::tolerance;
use super::scope::{carry, outlines, placements, swap, Frame};
use super::{can_replace, has_linked, links, matches, members, ordered, owners, sources_valid};
use super::{current, Feature};
use crate::ids::ObjectId;
use crate::model::{LoopData, PartInstance, ProjectData, ShapeGroup};
use crate::nesting::Defs;
use crate::parts::shape_world;

/// How many placements of a Part are tried for one feature.
const SPOTS: usize = 100;
/// The work for all tries in a file, in points of the outlines compared and [`TRY`] for each. A feature whose turn comes after that is
/// tried only where the one before it was found.
const WORK: usize = 200_000;
const TRY: usize = 20;

/// Where a plug is whose settings do not give its place: outside what [`Feature::contours`] accepts, so no refresh moves it and
/// [`super::check_cutting`] refuses to cut it until it is placed again (`move_plug`).
const NO_PLACE: f64 = 2_000_000.0;

/// Whether the settings of `f` say that its plug has to be placed again.
pub fn placeless(f: &Feature) -> bool {
    matches!(f, Feature::InlayPlug { center_mm, .. } if center_mm.iter().any(|v| v.abs() > 1_000_000.0))
}

/// The features in Parts whose settings do not make the outlines the file has, by name.
#[derive(Default)]
pub(crate) struct Held {
    /// They are plain shapes now.
    pub unlinked: Vec<String>,
    /// Inlays, which are not cut until their plug is placed again.
    pub plugs: Vec<String>,
    /// They cannot be made at all now (a source or setting is wrong, or tabs or operations hold the outlines), so they are not cut.
    pub waiting: Vec<String>,
}

/// Gives each linked feature in a Part settings that make exactly the outlines it has: those it has, or those read as on the stock
/// where an instance places the Part. A feature with neither is reported. Run it before the first refresh, which redraws a feature
/// from its settings.
pub(crate) fn import_held(d: &mut ProjectData) -> Held {
    let mut out = Held::default();
    let held: Vec<usize> = (0..d.parts.len())
        .filter(|&k| has_linked(&d.parts[k].groups))
        .collect();
    let mut work = WORK;
    let mut places = placements(d, &held.iter().map(|&k| d.parts[k].id).collect());
    for k in held {
        let id = d.parts[k].id;
        let spots = spots(d, id);
        let frame = Frame::Group(places.remove(&id).map(|p| p.at));
        swap(d, k);
        import_scope(d, &frame, spots, &mut work, &mut out);
        swap(d, k);
    }
    out
}

/// The different places where the Part `id` is.
fn spots(d: &ProjectData, id: ObjectId) -> Vec<PartInstance> {
    let defs = Defs::new(d);
    let mut out: Vec<PartInstance> = vec![];
    for level in d.instances.iter().flat_map(|top| defs.levels(top)) {
        let at = &level.place;
        let same = |i: &PartInstance| {
            (i.x, i.y, i.rot_deg, i.mirror) == (at.x, at.y, at.rot_deg, at.mirror)
        };
        if level.part.id == id && !out.iter().any(same) {
            out.push(level.place.into_owned());
            if out.len() == SPOTS {
                break;
            }
        }
    }
    out
}

fn import_scope(
    d: &mut ProjectData,
    frame: &Frame,
    mut spots: Vec<PartInstance>,
    work: &mut usize,
    out: &mut Held,
) {
    let all = links(d);
    let (ready, loops) = ordered(&all, &owners(d, &all));
    // what a refresh leaves as it is because it cannot be made
    let mut invalid: HashSet<i64> = loops;
    let order: Vec<i64> = ready.into_iter().map(|(id, _)| *id).collect();
    for id in order {
        if members(d, id).next().is_none() {
            continue;
        }
        let Some(k) = d.groups.iter().position(|g| g.id == id) else {
            continue;
        };
        let Some(f) = d.groups[k].linked.as_ref().map(|f| current(d, f)) else {
            continue;
        };
        let now = links(d);
        if !sources_valid(d, &f, &owners(d, &now), &invalid) {
            invalid.insert(id);
            continue;
        }
        let makes = |f: &Feature, off: i64| {
            let made = outlines(f, d, frame).ok()?;
            Some(made.iter().any(|paths| matches(paths, members(d, id), off)))
        };
        let as_it_is = makes(&f, tolerance(&f, d, frame));
        if as_it_is == Some(true) {
            continue;
        }
        let cost = TRY + members(d, id).map(|l| l.pts.len() / 2).sum::<usize>();
        let read = (spots.iter().enumerate())
            .take_while(|(n, _)| {
                let left = work.checked_sub(cost);
                *work = left.unwrap_or(0);
                left.is_some() || *n == 0
            })
            .map(|(n, at)| (n, from_stock(d, &f, at)))
            .find(|(_, read)| *read != f && makes(read, 0) == Some(true));
        if let Some((n, read)) = read {
            d.groups[k].linked = Some(read);
            // the features of a Part were often made in one session
            spots[..=n].rotate_right(1);
            continue;
        }
        if as_it_is.is_none() || !can_replace(d, id) {
            invalid.insert(id);
            continue;
        }
        let g = &mut d.groups[k];
        if let Some(Feature::InlayPlug { center_mm, .. }) = &mut g.linked {
            *center_mm = [NO_PLACE; 2];
            invalid.insert(id);
        } else {
            g.linked = None;
            out.unlinked.push(g.name.clone());
        }
    }
    for g in &d.groups {
        // one that nothing cuts, as when its operation was deleted, keeps nothing from being cut
        let cut = members(d, g.id).any(|l| d.ops.iter().any(|o| d.op_cuts(o, l)));
        if cut && invalid.contains(&g.id) {
            // a plug that waits, since now or an earlier opening
            let list = match g.linked.as_ref().is_some_and(placeless) {
                true => &mut out.plugs,
                false => &mut out.waiting,
            };
            list.push(g.name.clone());
        }
    }
}

/// The settings of `f`, a feature of the Part whose shapes are those of `d` now, read as those on the stock where `at` places it.
fn from_stock(d: &ProjectData, f: &Feature, at: &PartInstance) -> Feature {
    let sources: HashSet<ObjectId> = f.sources().collect();
    let own: Vec<LoopData> = (d.loops.iter().filter(|l| sources.contains(&l.id)))
        .cloned()
        .collect();
    let there: Vec<LoopData> = own.iter().map(|l| shape_world(at, l)).collect();
    let mut g = [ShapeGroup {
        id: 0,
        name: String::new(),
        locked: false,
        text: None,
        linked: Some(f.clone()),
        generated: None,
    }];
    carry(&mut g, &d.ops, at, false, &there, &own);
    let [g] = g;
    g.linked.unwrap_or_else(|| f.clone())
}
