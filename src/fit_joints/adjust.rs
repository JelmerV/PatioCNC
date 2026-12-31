//! Adjustment (slotfit §6.1–§6.3, §6.5, §6.8): the detected features fitted to a target thickness by edge moves.
//!
//! Each thickness group has its settings ([`GroupFit`]): the target (the stock's thickness by default), the fit (a
//! clearance), the width and depth anchors and a depth offset; a feature may have its own ([`Override`], by key). Width
//! features become `target + clearance` wide, depth features `target + depth_offset` deep. Each feature asks its segments to
//! move (`moves`); the moves regenerate the contours (`regen`). Features adjust by joints (the features linked
//! by mates): a joint with a feature that is off or not adjustable is left as drawn, and when a feature's moves conflict
//! with another's or would collapse or flip a segment, or the outline would cross itself or another outline of its part
//! (`crossing`), its whole joint is withdrawn and keeps its geometry, with the reason. A withdrawn feature asks its segments to stay, which can withdraw a feature that shares one; this repeats until
//! nothing fails. Segments no move reaches keep their points exactly, and the result depends only on the input.
//!
//! Deviations from slotfit: walls are squared only for features that move (slotfit squares every enabled feature first,
//! even one that is then rolled back); features left out (switched off, not adjustable, or in such a joint) ask their
//! segments to stay as withdrawn ones do (slotfit lets another feature move them); rounded corners beside a straight slot
//! bottom move with their wall (slotfit would rebuild them as round ends); a failure that no feature's moves touch blames
//! every feature moving that contour (slotfit leaves the contour as drawn and reports the features adjusted); position
//! links, blind housings, captive nuts and slotfit's `slot_extra_depth` are not part of v1. Arcs are polylines here, so a
//! round end keeps its points (scaled and moved onto its new walls) and a curve cut back by a moved line loses the points
//! beyond the cut (`regen`).
mod crossing;
mod regen;

use super::detect::{Feature, Roles, Status};
use super::moves::{self, Ask, Place, Request, Table};
use super::parts::Part;
use super::segments::{order, SegmentId};
use super::{Detection, Settings};
use crate::i18n::tr;
use crate::model::{LoopData, Points};
use crate::shapes::{bbox, rounded_rect, S};
use std::collections::{BTreeMap, BTreeSet};

/// Segments shorter than this (mm) after a move are a failure (slotfit's `min_segment`).
const MIN_SEGMENT_MM: f64 = 0.001;

/// Clearance of a slot or mortise over the sheet (slotfit §6.5, its router values).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fit {
    /// 0.00 mm.
    Press,
    /// +0.10 mm.
    #[default]
    Snug,
    /// +0.20 mm.
    Slip,
    /// +0.40 mm.
    Loose,
    /// The given clearance (mm).
    Custom(f64),
}

impl Fit {
    /// The total extra width (mm).
    pub fn clearance_mm(self) -> f64 {
        match self {
            Fit::Press => 0.0,
            Fit::Snug => 0.10,
            Fit::Slip => 0.20,
            Fit::Loose => 0.40,
            Fit::Custom(v) => v,
        }
    }
}

/// Which wall of a width feature stays (§6.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WidthAnchor {
    /// Both walls move half the change: the centre line stays.
    #[default]
    Centre,
    /// The left wall stays (looking into a slot from its mouth, into a mortise from the nearest outline edge).
    Left,
    /// The right wall stays.
    Right,
}

/// Which line of a depth feature stays (§6.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DepthAnchor {
    /// The outer line stays and the inner line moves: the part keeps its outer size.
    #[default]
    KeepOutside,
    /// The inner line stays and the outer line moves: the part keeps its inner size and grows.
    KeepInside,
}

/// The settings of one thickness group (§6.1).
#[derive(Clone, Debug, PartialEq)]
pub struct GroupFit {
    /// The sheet the joints are fitted to (mm).
    pub target_mm: f64,
    pub fit: Fit,
    pub width_anchor: WidthAnchor,
    pub depth_anchor: DepthAnchor,
    /// Added to finger, tab and notch depths (mm): positive leaves them proud, to sand flush.
    pub depth_offset_mm: f64,
}

impl GroupFit {
    /// slotfit's defaults for the target: snug, centred, outer size kept, no offset.
    pub fn new(target_mm: f64) -> GroupFit {
        GroupFit {
            target_mm,
            fit: Fit::default(),
            width_anchor: WidthAnchor::default(),
            depth_anchor: DepthAnchor::default(),
            depth_offset_mm: 0.0,
        }
    }
}

/// A feature's own settings, found by its key (so they reach every copy of it); `None` takes the group's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Override {
    /// Left as drawn, and with it its joint.
    pub off: bool,
    /// Fitted though it starts switched off ([`super::Feature::enabled`]: it meets nothing on another part, or
    /// detection is not sure of it): the person's choice. `off` wins.
    pub on: bool,
    pub fit: Option<Fit>,
    pub width_anchor: Option<WidthAnchor>,
    pub depth_anchor: Option<DepthAnchor>,
}

/// What to fit the features to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fitting {
    /// By thickness group (an index into [`super::Thickness::groups`]); a group without settings is left as drawn.
    pub groups: Vec<GroupFit>,
    /// By feature key.
    pub overrides: BTreeMap<u64, Override>,
}

impl Fitting {
    /// Every one of `groups` thickness groups fitted to `target_mm` with the defaults ([`GroupFit::new`]).
    pub fn to(target_mm: f64, groups: usize) -> Fitting {
        Fitting {
            groups: vec![GroupFit::new(target_mm); groups],
            overrides: BTreeMap::new(),
        }
    }
}

/// Why a feature was left as drawn without trying.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// Switched off (by detection's confidence or by its override).
    Off,
    /// Its status is not [`Status::Ok`] (ambiguous or not adjustable; the reason is in the status).
    NotOk,
    /// Another feature of its joint is off or not adjustable.
    Joint,
    /// Its thickness group has no settings, or none that are sizes (a thickness, fit or offset that is not a number, or
    /// that leaves no gap or no depth).
    NoGroup,
    /// Its segments are not in the shapes given (the shapes changed since detection).
    Stale,
    /// It has the asked size already.
    Fits,
}

impl Skip {
    /// The reason in the person's language.
    pub fn text(self) -> &'static str {
        match self {
            Skip::Off => tr("Switched off."),
            Skip::NotOk => tr("Not adjustable as drawn."),
            Skip::Joint => tr("Another feature of its joint is switched off or not adjustable."),
            Skip::NoGroup => tr("Its thickness group has no settings."),
            Skip::Stale => tr("The shapes changed since the joints were found."),
            Skip::Fits => tr("It fits already."),
        }
    }
}

/// Why a feature's moves failed (§6.8): it and its joint keep their geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Another feature asks one of its segments to move differently.
    Conflict,
    /// A wall or web would become shorter than the move or turn round.
    TooShort,
    /// Two neighbouring moved lines are parallel.
    Parallel,
    /// Two neighbouring curves would move differently.
    CurvesApart,
    /// A moved line no longer meets the curve beside it.
    OffCurve,
    /// A curve beside a moved line would become too short or turn round.
    CurveTooShort,
    /// The outline would cross or touch itself, or a hole would leave its part or run into another hole.
    Crossing,
}

impl Refusal {
    /// The reason in the person's language.
    pub fn text(self) -> &'static str {
        match self {
            Refusal::Conflict => tr("Another feature asks one of its edges to move differently."),
            Refusal::TooShort => tr("A wall or web is shorter than the move."),
            Refusal::Parallel => tr("Two neighbouring moved edges are parallel."),
            Refusal::CurvesApart => tr("Two neighbouring curves would move apart."),
            Refusal::OffCurve => tr("A moved edge no longer meets the curve beside it."),
            Refusal::CurveTooShort => tr("A curve beside a moved edge is shorter than the move."),
            Refusal::Crossing => {
                tr("The outline would cross itself or another outline of the part.")
            }
        }
    }
}

/// What happened to one feature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Moved: it is now this wide (slot, mortise) or deep (finger edge, tab, notch) (mm).
    Adjusted { measure_mm: f64 },
    /// Left as drawn.
    Unchanged(Skip),
    /// Its moves, or those of a feature of its joint (`by`, an index into the features), failed: kept as drawn.
    Refused { reason: Refusal, by: usize },
}

/// The shapes after fitting, and what happened to each feature.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    /// The shapes in the order given: a changed shape keeps its data but its new points (with `rc` only while it is still
    /// that rectangle; `cr`, `el` and the finger spec `fj` dropped); the others are untouched.
    pub loops: Vec<LoopData>,
    /// Indices of the shapes that changed.
    pub changed: Vec<usize>,
    /// By feature, as in [`Detection::features`].
    pub outcomes: Vec<Outcome>,
}

/// The segment index of an id in its contour.
fn index(part: &Part, contour: usize, id: SegmentId) -> Option<usize> {
    let c = part.contours.get(contour)?;
    let k = c.segs.binary_search_by_key(&id.first, |s| s.first).ok()?;
    (c.segs[k].id == id).then_some(k)
}

/// A feature's roles as segment indices; `None` when one is not found.
fn resolve(part: &Part, f: &Feature) -> Option<Roles<usize>> {
    let all = f.roles.all();
    let idx: Vec<usize> = all
        .iter()
        .map(|id| index(part, f.contour, *id))
        .collect::<Option<Vec<usize>>>()?;
    let at = |id: SegmentId| all.binary_search(&id).ok().map(|i| idx[i]).unwrap_or(0);
    Some(f.roles.map(at))
}

/// Each feature's joint: the features its mates link it to, itself included, sorted.
fn joints(features: &[Feature]) -> Vec<Vec<usize>> {
    let n = features.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    for (i, f) in features.iter().enumerate() {
        for &m in f.mates.iter().filter(|&&m| m < n) {
            let (a, b) = (root(&mut parent, i), root(&mut parent, m));
            if a != b {
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        members.entry(r).or_default().push(i);
    }
    (0..n)
        .map(|i| {
            let r = root(&mut parent, i);
            members.get(&r).cloned().unwrap_or_default()
        })
        .collect()
}

/// Whether the shapes still hold the contours detection read.
fn current(loops: &[LoopData], part: &Part, contour: usize) -> bool {
    part.contours.get(contour).is_some_and(|c| {
        loops
            .get(c.source)
            .and_then(order)
            .is_some_and(|o| o.pts == c.pts)
    })
}

/// Fits the features `d` found in `loops` as `fitting` asks (see the module doc). `d` must be the detection of these
/// shapes with these settings `s`; features whose shapes differ are left as drawn ([`Skip::Stale`]).
pub fn fit(loops: &[LoopData], d: &Detection, fitting: &Fitting, s: &Settings) -> Fitted {
    let parts = &d.analysis.parts;
    let fs = &d.features;
    let n = fs.len();
    let roles: Vec<Option<Roles<usize>>> = fs
        .iter()
        .map(|f| {
            let part = parts.get(f.part)?;
            if !current(loops, part, f.contour) {
                return None;
            }
            resolve(part, f)
        })
        .collect();
    let asks: Vec<Option<Ask>> = fs
        .iter()
        .map(|f| {
            let g = fitting.groups.get(f.group)?;
            let o = fitting.overrides.get(&f.key);
            let clearance_mm = o.and_then(|o| o.fit).unwrap_or(g.fit).clearance_mm();
            // sizes that are no sizes (not a number, no sheet, a gap or a depth of nothing or less) ask for nothing: the
            // feature is left as drawn, as with a group without settings
            let sound = [g.target_mm, clearance_mm, g.depth_offset_mm]
                .iter()
                .all(|v| v.is_finite())
                && g.target_mm > 0.0
                && g.target_mm + clearance_mm > 0.0
                && g.target_mm + g.depth_offset_mm > 0.0;
            if !sound {
                return None;
            }
            Some(Ask {
                target_mm: g.target_mm,
                clearance_mm,
                depth_offset_mm: g.depth_offset_mm,
                width_anchor: o.and_then(|o| o.width_anchor).unwrap_or(g.width_anchor),
                depth_anchor: o.and_then(|o| o.depth_anchor).unwrap_or(g.depth_anchor),
            })
        })
        .collect();
    let joint = joints(fs);
    let mut skip: Vec<Option<Skip>> = (0..n)
        .map(|i| {
            let f = &fs[i];
            if roles[i].is_none() {
                Some(Skip::Stale)
            } else if fitting
                .overrides
                .get(&f.key)
                .map_or(!f.enabled, |o| o.off || !(f.enabled || o.on))
            {
                Some(Skip::Off)
            } else if f.status != Status::Ok {
                Some(Skip::NotOk)
            } else if asks[i].is_none() {
                Some(Skip::NoGroup)
            } else {
                None
            }
        })
        .collect();
    for i in 0..n {
        if skip[i].is_some() {
            for &m in &joint[i] {
                if skip[m].is_none() {
                    skip[m] = Some(Skip::Joint);
                }
            }
        }
    }
    let mut withdrawn: BTreeMap<usize, (Refusal, usize)> = BTreeMap::new();
    let mut result: BTreeMap<(usize, usize), Vec<Option<[i64; 2]>>> = BTreeMap::new();
    let mut moving = vec![false; n];
    // each round that fails withdraws at least one more feature, and once every feature is withdrawn nothing moves: so
    // one round more than there are features always ends with a round that does not fail (slotfit stops at 64)
    for _ in 0..=n {
        let left = |i: usize| skip[i].is_some() || withdrawn.contains_key(&i);
        // what each feature asks: features left as drawn ask to stay, the others for their moves
        let own: Vec<Vec<Request>> = (0..n)
            .map(|i| {
                let f = &fs[i];
                let (Some(r), Some(part)) = (&roles[i], parts.get(f.part)) else {
                    return vec![];
                };
                match (&asks[i], left(i)) {
                    (_, true) => moves::stays(i, f, r, part),
                    (Some(a), false) => moves::requests(i, f, r, part, a, s.parallel_tolerance_deg),
                    (None, false) => vec![],
                }
            })
            .collect();
        // stays first, then depth features, then width features, as slotfit
        let mut table = Table::default();
        let rank = |i: usize| match (left(i), fs[i].kind.is_width()) {
            (true, _) => 0,
            (false, false) => 1,
            (false, true) => 2,
        };
        let mut by_rank: Vec<usize> = (0..n).collect();
        by_rank.sort_by_key(|&i| (rank(i), i));
        for &i in &by_rank {
            own[i].iter().for_each(|r| table.add(*r));
        }
        for i in 0..n {
            moving[i] = !left(i) && own[i].iter().any(|r| r.mv.moves());
        }
        let mut failed: BTreeMap<usize, Refusal> = BTreeMap::new();
        for &(a, b, _) in &table.conflicts {
            for x in [a, b] {
                if !withdrawn.contains_key(&x) && skip[x].is_none() {
                    failed.entry(x).or_insert(Refusal::Conflict);
                }
            }
        }
        if failed.is_empty() {
            result.clear();
            let places: BTreeSet<(usize, usize)> =
                table.items.keys().map(|p| (p.part, p.contour)).collect();
            for (pi, ci) in places {
                let Some(c) = parts.get(pi).and_then(|p| p.contours.get(ci)) else {
                    continue;
                };
                let mv = table.contour(pi, ci);
                match regen::regenerate(c, &mv, MIN_SEGMENT_MM) {
                    Ok(pts) => {
                        result.insert((pi, ci), pts);
                    }
                    Err(e) => {
                        let at = [(pi, ci, e.segs)];
                        for x in blame(&table, fs, &roles, parts, &at) {
                            if !withdrawn.contains_key(&x) && skip[x].is_none() {
                                failed.entry(x).or_insert(e.reason);
                            }
                        }
                    }
                }
            }
        }
        if failed.is_empty() {
            // every contour could be rebuilt: now the outlines as wholes (`crossing`)
            for at in crossing::offending(parts, &result) {
                for x in blame(&table, fs, &roles, parts, &at) {
                    if !withdrawn.contains_key(&x) && skip[x].is_none() {
                        failed.entry(x).or_insert(Refusal::Crossing);
                    }
                }
            }
        }
        if failed.is_empty() {
            break;
        }
        for (&x, &reason) in &failed {
            for &m in &joint[x] {
                withdrawn.entry(m).or_insert((reason, x));
            }
        }
    }
    let outcomes: Vec<Outcome> = (0..n)
        .map(|i| {
            if let Some(&(reason, by)) = withdrawn.get(&i) {
                return Outcome::Refused { reason, by };
            }
            match (skip[i], asks[i]) {
                (Some(k), _) => Outcome::Unchanged(k),
                (None, _) if !moving[i] => Outcome::Unchanged(Skip::Fits),
                (None, Some(a)) => Outcome::Adjusted {
                    measure_mm: if fs[i].kind.is_width() {
                        a.target_mm + a.clearance_mm
                    } else {
                        a.target_mm + a.depth_offset_mm
                    },
                },
                (None, None) => Outcome::Unchanged(Skip::NoGroup),
            }
        })
        .collect();
    let (loops, changed) = write(loops, parts, &result);
    Fitted {
        loops,
        changed,
        outcomes,
    }
}

/// The features to blame for a failure at the given places (part, contour and segments there): those whose moves touch
/// the segments or their neighbours, and those with moves whose roles hold them; every feature with moves on these
/// contours when none does.
fn blame(
    table: &Table,
    fs: &[Feature],
    roles: &[Option<Roles<usize>>],
    parts: &[Part],
    places: &[crossing::Where],
) -> BTreeSet<usize> {
    let mut out: BTreeSet<usize> = BTreeSet::new();
    let mut all: BTreeSet<usize> = BTreeSet::new();
    for (part, contour, segs) in places {
        let (part, contour) = (*part, *contour);
        let nsegs = parts
            .get(part)
            .and_then(|p| p.contours.get(contour))
            .map_or(0, |c| c.segs.len());
        if nsegs == 0 {
            continue;
        }
        let near: BTreeSet<usize> = segs
            .iter()
            .flat_map(|&k| [k, (k + 1) % nsegs, (k + nsegs - 1) % nsegs])
            .collect();
        let here = |p: &Place| p.part == part && p.contour == contour;
        let asking: BTreeSet<usize> = table
            .items
            .iter()
            .filter(|(p, r)| here(p) && r.mv.moves())
            .map(|(_, r)| r.feature)
            .collect();
        out.extend(
            table
                .items
                .iter()
                .filter(|(p, r)| here(p) && near.contains(&p.seg) && r.mv.moves())
                .map(|(_, r)| r.feature),
        );
        for (i, f) in fs.iter().enumerate() {
            let holds = roles[i]
                .as_ref()
                .is_some_and(|r| r.all().iter().any(|k| segs.contains(k)));
            if f.part == part && f.contour == contour && holds && asking.contains(&i) {
                out.insert(i);
            }
        }
        all.extend(asking);
    }
    if out.is_empty() {
        out = all;
    }
    out
}

/// The shapes with the regenerated contours written back in each shape's own order and direction.
fn write(
    loops: &[LoopData],
    parts: &[Part],
    result: &BTreeMap<(usize, usize), Vec<Option<[i64; 2]>>>,
) -> (Vec<LoopData>, Vec<usize>) {
    let mut out = loops.to_vec();
    let mut changed = vec![];
    for (&(pi, ci), pts) in result {
        let Some(c) = parts.get(pi).and_then(|p| p.contours.get(ci)) else {
            continue;
        };
        if pts.iter().zip(&c.pts).all(|(a, b)| *a == Some(*b)) {
            continue;
        }
        let Some(l) = out.get_mut(c.source) else {
            continue;
        };
        let Some(o) = order(l) else {
            continue;
        };
        let stay = (o.of_raw.iter().enumerate())
            .filter_map(|(k, &j)| Some((k, pts.get(j).copied().flatten()?)));
        let (nodes, raw): (Vec<usize>, Vec<[i64; 2]>) = stay.unzip();
        let raw = raw.into_flattened();
        if l.pts == raw {
            continue;
        }
        l.pts
            .edited(raw, nodes.into_iter().enumerate().map(|(new, k)| (k, new)));
        l.cr = None;
        l.el = None;
        l.fj = None;
        if l.rc.is_some_and(|r| !still_rect(&l.pts, r)) {
            l.rc = None;
        }
        changed.push(c.source);
    }
    changed.sort_unstable();
    changed.dedup();
    (out, changed)
}

/// Whether the points are still the rounded rectangle of corner radius `r` on their bounding box (within 1 µm), from any
/// point and either way round.
fn still_rect(pts: &[i64], r: f64) -> bool {
    let l = LoopData {
        c: 1,
        pts: Points::new(pts.to_vec()),
        ..LoopData::default()
    };
    let Some(b) = bbox(&l) else {
        return false;
    };
    let (want, _) = rounded_rect([b[0], b[1]], [b[2], b[3]], r);
    let want: Vec<[i64; 2]> = want
        .iter()
        .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
        .collect();
    let mut have: Vec<[i64; 2]> = pts.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
    have.dedup();
    while have.len() > 1 && have.first() == have.last() {
        have.pop();
    }
    let n = want.len();
    if have.len() != n {
        return false;
    }
    let near = |a: [i64; 2], b: [i64; 2]| (a[0] - b[0]).abs() <= 1 && (a[1] - b[1]).abs() <= 1;
    (0..n).any(|s| {
        (0..n).all(|i| near(have[(s + i) % n], want[i]))
            || (0..n).all(|i| near(have[(s + n - i) % n], want[i]))
    })
}

#[cfg(test)]
mod tests;
