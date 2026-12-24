//! Fit joints as a generator (fit-joints plan J4): a set of closed shapes whose joints were fitted to the stock keeps its
//! design as drawn and its settings in its group's record (`model::FitRecord`), and is fitted again when the stock's
//! thickness changes (when one of its thickness groups follows the stock), always from the drawn design, so refits never
//! drift (decision S2).
//!
//! A refit detects the joints of the drawn design with the saved detection settings (`fit_joints::detect`), fits them to
//! the targets (the stock's thickness, or a fixed one) with the saved fits, anchors and per-feature overrides
//! (`fit_joints::adjust`) and puts the result where the set stands now: the shapes it made last time are made again from
//! the record and laid onto the members (each member's points against the same shape's, in order or, after a mirror,
//! reversed), which finds a move, a turn by any angle and a mirror of the whole set. Every member keeps its id, operations,
//! layer and tabs. A set that is not where its last shapes would be after such a move was changed by hand: it is detached
//! (its group forgets the record, the shapes stay as they are) and the note says so. The record keeps the shapes of the
//! last fit (version 2), so this never depends on fitting the old way again; only a version 1 record, which keeps none,
//! has them made again, and when that gives other shapes (another version of the fit) the set keeps its shapes and its
//! record, and says why. The first refit that finds such a set writes its record as version 2. Features whose fit is
//! refused keep their drawn shape (`fit_joints::Outcome::Refused`); the note counts them.
//!
//! The commands that make a fitted set and fit it again with new settings are in `commands::fit_joints`; they share
//! [`fit`], [`refit`] and [`FitParams`] with the generator. Fits are kept between calls ([`memo`]): a refit makes the shapes
//! of the last fit again to find the set, and those are the shapes the fit before made.
pub mod memo;
mod seed;

pub use seed::{seed, Seed};

use std::collections::BTreeMap;
use std::rc::Rc;

use super::{
    Dependency, DynGenerator, GeneratorContext, GeneratorDescriptor, GeneratorId, Instance, Member,
    Mode, RegenError, RegenPlan, SetScope,
};
use crate::fit_joints::{
    self, DepthAnchor, Detection, Fit, Fitted, Fitting, GroupFit, Outcome, Override, Settings,
    WidthAnchor,
};
use crate::i18n::{n_, tr, tr_n};
use crate::model::{
    DrawnShape, FitChoice, FitDepth, FitGroup, FitOverride, FitRecord, FitWidth, FittedShape,
    Generated, LoopData, ProjectData, ShapeGroup, FIT_VERSION,
};
use crate::settings::Values;

/// The fit joints generator.
pub struct FitJoints;

/// Its registry entry.
pub static FIT_JOINTS: FitJoints = FitJoints;

const DESCRIPTOR: GeneratorDescriptor = GeneratorDescriptor {
    id: GeneratorId("fit_joints"),
    name: n_("Fit joints"),
    order: 50,
    mode: Mode::Automatic,
};

#[cfg(test)]
thread_local! {
    /// Regenerations run on this thread, for "undo and redo never fit the joints again".
    pub(crate) static RUNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a thickness group's joints are fitted to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Target {
    /// The stock's thickness, followed when it changes.
    #[default]
    Stock,
    /// This thickness (mm), whatever the stock.
    Fixed(f64),
}

/// The settings of one thickness group: the J3 settings ([`GroupFit`]) with the target as a choice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetGroup {
    pub target: Target,
    pub fit: Fit,
    pub width_anchor: WidthAnchor,
    pub depth_anchor: DepthAnchor,
    /// Added to finger, tab and notch depths (mm).
    pub depth_offset_mm: f64,
}

impl SetGroup {
    /// The J3 settings for a stock `stock_t` mm thick.
    pub fn at(&self, stock_t: f64) -> GroupFit {
        GroupFit {
            target_mm: match self.target {
                Target::Stock => stock_t,
                Target::Fixed(t) => t,
            },
            fit: self.fit,
            width_anchor: self.width_anchor,
            depth_anchor: self.depth_anchor,
            depth_offset_mm: self.depth_offset_mm,
        }
    }
}

/// The settings of a fitted set: what the Fit joints tool asks for and the record keeps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitParams {
    /// The design thickness (mm); none: detection estimates it.
    pub design_mm: Option<f64>,
    /// By thickness group, in detection's order (`fit_joints::Thickness::groups`). A set is made with one entry for each
    /// group detection finds (missing ones take [`SetGroup::default`]: the stock, snug, centred, outer size kept).
    pub groups: Vec<SetGroup>,
    /// By feature key.
    pub overrides: BTreeMap<u64, Override>,
}

impl FitParams {
    /// Whether a group follows the stock's thickness, so the set reads it.
    pub fn follows_stock(&self) -> bool {
        self.groups.iter().any(|g| g.target == Target::Stock)
    }

    /// The detection settings: slotfit's defaults with the design thickness.
    pub fn settings(&self) -> Settings {
        Settings {
            design_mm: self.design_mm,
            ..Settings::default()
        }
    }

    /// The J3 fitting for `groups` detected groups and a stock `stock_t` mm thick: the groups with an entry, in order.
    fn fitting(&self, groups: usize, stock_t: f64) -> Fitting {
        Fitting {
            groups: self
                .groups
                .iter()
                .take(groups)
                .map(|g| g.at(stock_t))
                .collect(),
            overrides: self.overrides.clone(),
        }
    }

    /// These settings with one entry for each of `groups` detected groups.
    fn complete(&self, groups: usize) -> FitParams {
        let mut p = self.clone();
        p.groups.resize(groups, SetGroup::default());
        p
    }
}

fn fit_of(c: FitChoice) -> Fit {
    match c {
        FitChoice::Press => Fit::Press,
        FitChoice::Snug => Fit::Snug,
        FitChoice::Slip => Fit::Slip,
        FitChoice::Loose => Fit::Loose,
        FitChoice::Custom(v) => Fit::Custom(v),
    }
}

fn choice_of(f: Fit) -> FitChoice {
    match f {
        Fit::Press => FitChoice::Press,
        Fit::Snug => FitChoice::Snug,
        Fit::Slip => FitChoice::Slip,
        Fit::Loose => FitChoice::Loose,
        Fit::Custom(v) => FitChoice::Custom(v),
    }
}

fn width_of(w: FitWidth) -> WidthAnchor {
    match w {
        FitWidth::Centre => WidthAnchor::Centre,
        FitWidth::Left => WidthAnchor::Left,
        FitWidth::Right => WidthAnchor::Right,
    }
}

fn saved_width(w: WidthAnchor) -> FitWidth {
    match w {
        WidthAnchor::Centre => FitWidth::Centre,
        WidthAnchor::Left => FitWidth::Left,
        WidthAnchor::Right => FitWidth::Right,
    }
}

fn depth_of(d: FitDepth) -> DepthAnchor {
    match d {
        FitDepth::KeepOutside => DepthAnchor::KeepOutside,
        FitDepth::KeepInside => DepthAnchor::KeepInside,
    }
}

fn saved_depth(d: DepthAnchor) -> FitDepth {
    match d {
        DepthAnchor::KeepOutside => FitDepth::KeepOutside,
        DepthAnchor::KeepInside => FitDepth::KeepInside,
    }
}

/// The settings a record keeps.
pub fn params_of(rec: &FitRecord) -> FitParams {
    FitParams {
        design_mm: rec.design_mm,
        groups: rec
            .groups
            .iter()
            .map(|g| SetGroup {
                target: g.target_mm.map_or(Target::Stock, Target::Fixed),
                fit: fit_of(g.fit),
                width_anchor: width_of(g.width),
                depth_anchor: depth_of(g.depth),
                depth_offset_mm: g.depth_offset_mm,
            })
            .collect(),
        overrides: rec
            .overrides
            .iter()
            .map(|o| {
                (
                    o.key,
                    Override {
                        off: o.off,
                        on: o.on,
                        fit: o.fit.map(fit_of),
                        width_anchor: o.width.map(width_of),
                        depth_anchor: o.depth.map(depth_of),
                    },
                )
            })
            .collect(),
    }
}

/// `rec` with the settings `p`.
fn with_params(rec: &FitRecord, p: &FitParams) -> FitRecord {
    FitRecord {
        design_mm: p.design_mm,
        groups: p
            .groups
            .iter()
            .map(|g| FitGroup {
                target_mm: match g.target {
                    Target::Stock => None,
                    Target::Fixed(t) => Some(t),
                },
                fit: choice_of(g.fit),
                width: saved_width(g.width_anchor),
                depth: saved_depth(g.depth_anchor),
                depth_offset_mm: g.depth_offset_mm,
            })
            .collect(),
        overrides: p
            .overrides
            .iter()
            .map(|(&key, o)| FitOverride {
                key,
                off: o.off,
                on: o.on,
                fit: o.fit.map(choice_of),
                width: o.width_anchor.map(saved_width),
                depth: o.depth_anchor.map(saved_depth),
            })
            .collect(),
        ..rec.clone()
    }
}

/// The design as drawn, as closed shapes with the members' ids.
pub fn design_of(rec: &FitRecord) -> Vec<LoopData> {
    rec.design
        .iter()
        .map(|s| LoopData {
            id: s.id,
            c: 1,
            rc: s.rc,
            cr: s.cr,
            el: s.el,
            pts: s.pts.clone(),
            ..LoopData::default()
        })
        .collect()
}

/// Whether the record's design can be read as closed shapes: every drawn shape has whole points, three or more. A record
/// that fails this (a damaged or hand-written file) is never given to detection.
pub fn sound(rec: &FitRecord) -> bool {
    !rec.design.is_empty()
        && rec
            .design
            .iter()
            .all(|s| s.pts.len() >= 6 && s.pts.len() % 2 == 0)
}

/// A drawn shape as the record keeps it.
fn drawn(l: &LoopData) -> DrawnShape {
    DrawnShape {
        id: l.id,
        pts: l.pts.clone(),
        rc: l.rc,
        cr: l.cr,
        el: l.el,
    }
}

/// Fitted shapes as the record keeps them (`FitRecord::last`).
fn kept(loops: &[LoopData]) -> Vec<FittedShape> {
    loops
        .iter()
        .map(|l| FittedShape {
            id: l.id,
            pts: l.pts.clone(),
        })
        .collect()
}

/// The shapes the record says the set was last fitted to, in the design's frame; `None` when it keeps none (a version 1
/// record) or they are not one for each drawn shape.
fn kept_last(rec: &FitRecord) -> Option<Vec<LoopData>> {
    let same = rec.last.len() == rec.design.len()
        && rec.last.iter().zip(&rec.design).all(|(a, b)| a.id == b.id);
    (same && !rec.last.is_empty()).then(|| {
        rec.last
            .iter()
            .map(|s| LoopData {
                id: s.id,
                c: 1,
                pts: s.pts.clone(),
                ..LoopData::default()
            })
            .collect()
    })
}

/// The fingerprint of fitted shapes: their points, in order.
fn fingerprint(loops: &[LoopData]) -> u64 {
    crate::fingerprint::of(&loops.iter().map(|l| &l.pts).collect::<Vec<_>>())
}

/// The design `design` detected with `p`'s settings and fitted with them for a stock `stock_t` mm thick, worked out
/// here and now ([`memo::fitted`] keeps the result).
pub fn fit(design: &[LoopData], p: &FitParams, stock_t: f64) -> (Detection, Fitted) {
    let s = p.settings();
    let d = fit_joints::detect(design, &s);
    let fitting = p.fitting(d.analysis.thickness.groups.len(), stock_t);
    let out = fit_joints::adjust(design, &d, &fitting, &s);
    (d, out)
}

/// A new fitted set: the record of the design `design` (closed shapes as drawn: [`seed`]) fitted with `p` (completed with
/// one entry for each detected group) for a stock `stock_t` mm thick, the fitted shapes (in the order given, each keeping
/// its data but for its points and what made it a rectangle, a circle or an ellipse; finger specs dropped) and the
/// detection and outcomes.
pub fn make(
    design: &[LoopData],
    p: &FitParams,
    stock_t: f64,
) -> (FitRecord, Vec<LoopData>, Rc<memo::Done>) {
    let design: Vec<LoopData> = design
        .iter()
        .map(|l| LoopData {
            fj: None,
            ..l.clone()
        })
        .collect();
    let groups = memo::detected(&design, &p.settings())
        .analysis
        .thickness
        .groups
        .len();
    let p = p.complete(groups);
    let done = memo::fitted(&design, &p, stock_t);
    let out = &done.fitted;
    let empty = FitRecord {
        v: FIT_VERSION,
        design: design.iter().map(drawn).collect(),
        design_mm: None,
        groups: Vec::new(),
        overrides: Vec::new(),
        t: stock_t,
        fp: fingerprint(&out.loops),
        last: kept(&out.loops),
    };
    let rec = with_params(&empty, &p);
    let shapes = design
        .iter()
        .zip(&out.loops)
        .map(|(l, o)| LoopData {
            pts: o.pts.clone(),
            rc: o.rc,
            cr: o.cr,
            el: o.el,
            ..l.clone()
        })
        .collect();
    (rec, shapes, done)
}

/// How a set stands: the turn, mirror and shift that lay the shapes it made last time onto its members, and whether each
/// member runs the other way round (as a mirror leaves it).
#[derive(Clone, Copy, Debug)]
struct Frame {
    mirror: bool,
    reversed: bool,
    c: f64,
    s: f64,
    t: [f64; 2],
}

/// How far (µm, each coordinate) a member's point may lie from where the frame puts the last shapes' point.
///
/// Every turn of the set by an angle that is not square rounds each coordinate to a whole µm, an error of up to half a µm
/// that adds up from turn to turn as a random walk: about 0.3 µm times the root of the number of turns, and over the
/// thousand coordinates of a design the worst one lies near four times that (6 µm after 30 turns, 11 µm after 100).
/// A refit puts every point back exactly, so only the turns since the last fit count. 12 µm takes about a hundred of
/// them; a change by hand smaller than that is far below any clearance a joint has (0.1 mm and up) and is not kept.
const FINE: f64 = 12.0;

impl Frame {
    fn place(&self, q: [f64; 2]) -> [f64; 2] {
        let x = if self.mirror { -q[0] } else { q[0] };
        [
            self.c * x - self.s * q[1] + self.t[0],
            self.s * x + self.c * q[1] + self.t[1],
        ]
    }

    /// Whether the frame keeps lines parallel to the axes parallel to them (no turn, or quarter turns).
    fn square(&self) -> bool {
        self.c.abs() < 1e-9 || self.s.abs() < 1e-9
    }

    /// `l` (in the design's frame) put where the set stands, its points in the order the members have.
    fn put(&self, l: &LoopData) -> Vec<i64> {
        let mut v: Vec<[i64; 2]> = l
            .pts
            .chunks_exact(2)
            .map(|c| {
                let p = self.place([c[0] as f64, c[1] as f64]);
                [p[0].round() as i64, p[1].round() as i64]
            })
            .collect();
        if self.reversed {
            v.reverse();
        }
        v.into_iter().flatten().collect()
    }
}

/// The pairs (last shape's point, member's point), µm; `None` when a member has another number of points.
fn pairs(
    last: &[LoopData],
    now: &[&LoopData],
    reversed: bool,
) -> Option<Vec<([f64; 2], [f64; 2])>> {
    let mut out = Vec::new();
    for (a, b) in last.iter().zip(now) {
        if a.pts.len() != b.pts.len() || a.pts.len() % 2 != 0 {
            return None;
        }
        let n = a.pts.len() / 2;
        for k in 0..n {
            let j = if reversed { n - 1 - k } else { k };
            out.push((
                [a.pts[2 * k] as f64, a.pts[2 * k + 1] as f64],
                [b.pts[2 * j] as f64, b.pts[2 * j + 1] as f64],
            ));
        }
    }
    Some(out)
}

/// The frame that lays `last` (the shapes the set made last time, in the design's frame) onto `now` (its members, in the
/// same order): a move and a turn with the points in order, or a mirror with them reversed (`shapes::mirror_x` keeps a
/// closed shape running the same way round). Least squares over every point, so the rounding of turned points to whole µm
/// averages out; every point must then lie within [`FINE`]. `None`: the set was changed since.
fn locate(last: &[LoopData], now: &[&LoopData]) -> Option<Frame> {
    if last.len() != now.len() {
        return None;
    }
    for (reversed, mirror) in [(false, false), (true, true)] {
        let ps = pairs(last, now, reversed)?;
        let n = ps.len() as f64;
        if n < 2.0 {
            return None;
        }
        let flip = |q: [f64; 2]| if mirror { [-q[0], q[1]] } else { q };
        let (mut ma, mut mb) = ([0.0; 2], [0.0; 2]);
        for (a, b) in &ps {
            let a = flip(*a);
            ma = [ma[0] + a[0] / n, ma[1] + a[1] / n];
            mb = [mb[0] + b[0] / n, mb[1] + b[1] / n];
        }
        let (mut dot, mut cross) = (0.0, 0.0);
        for (a, b) in &ps {
            let a = flip(*a);
            let (a, b) = ([a[0] - ma[0], a[1] - ma[1]], [b[0] - mb[0], b[1] - mb[1]]);
            dot += a[0] * b[0] + a[1] * b[1];
            cross += a[0] * b[1] - a[1] * b[0];
        }
        let h = dot.hypot(cross);
        if !(h > 0.0) {
            continue;
        }
        let (c, s) = (dot / h, cross / h);
        // an exact quarter turn stays exact: the turn of integer points is often one
        let (c, s) = (snap(c), snap(s));
        let f = Frame {
            mirror,
            reversed,
            c,
            s,
            t: [
                mb[0] - (c * ma[0] - s * ma[1]),
                mb[1] - (s * ma[0] + c * ma[1]),
            ],
        };
        let fine = ps.iter().all(|(a, b)| {
            let p = f.place(*a);
            (p[0] - b[0]).abs() <= FINE && (p[1] - b[1]).abs() <= FINE
        });
        if fine {
            return Some(f);
        }
    }
    None
}

/// Why a fitted set cannot be found where it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// A member is not where the shapes of the last fit would be after a move, a turn or a mirror of the whole set: it was
    /// changed since.
    Changed,
    /// A record without its last shapes (version 1) whose last fit this build does not make the same way, or that does not
    /// say what thickness it was fitted to; or a record whose design cannot be read ([`sound`]).
    Unknown,
}

impl Lost {
    /// The reason, as the Fit joints window says it.
    pub fn text(self) -> &'static str {
        match self {
            Lost::Changed => tr("These shapes were changed since their joints were fitted, so they cannot be fitted again from the design as drawn."),
            Lost::Unknown => tr("These joints were fitted by another version, and the record does not say how the shapes were left: they cannot be fitted again from the design as drawn."),
        }
    }
}

/// Where set `g` (record `rec`, members among `loops`) stands: its members in the design's order and the frame that lays
/// the shapes of its last fit onto them. The last shapes are the record's (version 2); a version 1 record keeps none, so
/// they are made again from the design at the thickness it was fitted to, and count only when their fingerprint is the
/// record's.
fn stand<'a>(
    loops: &'a [LoopData],
    g: &ShapeGroup,
    rec: &FitRecord,
) -> Result<(Vec<&'a LoopData>, Frame), Lost> {
    let now: Option<Vec<&LoopData>> = rec
        .design
        .iter()
        .map(|s| loops.iter().find(|l| l.id == s.id && l.grp == Some(g.id)))
        .collect();
    if !sound(rec) {
        return Err(Lost::Unknown);
    }
    let found = |last: &[LoopData]| now.and_then(|now| locate(last, &now).map(|f| (now, f)));
    if let Some(last) = kept_last(rec) {
        return found(&last).ok_or(Lost::Changed);
    }
    if !(rec.t > 0.0) {
        return Err(Lost::Unknown);
    }
    let last = memo::fitted(&design_of(rec), &params_of(rec), rec.t);
    let last = &last.fitted.loops;
    found(last).ok_or(if fingerprint(last) == rec.fp {
        Lost::Changed
    } else {
        Lost::Unknown
    })
}

/// Whether the members of set `g` (record `rec`, among `loops`) run the other way round from the shapes the set made last
/// time, as a mirror leaves them: the members' points are then those shapes' points in reverse order. An error when the
/// set does not stand where its last shapes would after a move, a turn or a mirror. What the joints overlay needs to put
/// the features of the drawn design on the members.
pub fn reversed(loops: &[LoopData], g: &ShapeGroup, rec: &FitRecord) -> Result<bool, Lost> {
    stand(loops, g, rec).map(|(_, f)| f.reversed)
}

/// `v` as 0, 1 or -1 when it is that within rounding.
fn snap(v: f64) -> f64 {
    for x in [0.0, 1.0, -1.0] {
        if (v - x).abs() < 1e-12 {
            return x;
        }
    }
    v
}

fn unfit(why: &str) -> RegenError {
    RegenError::Unfit(why.to_string())
}

/// The plan that fits set `g` (record `rec`, members among `loops`) again for a stock `stock_t` mm thick, with its saved
/// settings or `new` ones (which the record then keeps, completed for the groups detection finds): the members replaced
/// where they stand, keeping their ids; or the set detached when a member was changed by hand.
pub(crate) fn refit(
    loops: &[LoopData],
    g: &ShapeGroup,
    rec: &FitRecord,
    stock_t: f64,
    new: Option<&FitParams>,
) -> Result<RegenPlan, RegenError> {
    if !sound(rec) {
        return Err(unfit(tr(
            "The fitted joints cannot be fitted again: their record of the design as drawn cannot be read. They stay as they were.",
        )));
    }
    let design = design_of(rec);
    let old = params_of(rec);
    let (now, frame) = match stand(loops, g, rec) {
        Ok(found) => found,
        Err(Lost::Unknown) if !(rec.t > 0.0) => {
            return Err(unfit(tr(
                "The fitted joints cannot be fitted again: their record does not say what thickness they were fitted to. They stay as they were.",
            )));
        }
        Err(Lost::Unknown) => {
            return Err(unfit(tr(
                "The fitted joints cannot be recognised (they were fitted by another version): they stay as they were.",
            )));
        }
        // changed since: the set is detached and its shapes stay as they are
        Err(Lost::Changed) => {
            return Ok(RegenPlan {
                group: Some(ShapeGroup {
                    generated: None,
                    ..g.clone()
                }),
                notes: vec![tr_n(
                    rec.design.len() as u64,
                    "A fitted set of {n} shape was changed since it was fitted: its joints were not fitted again.",
                    "A fitted set of {n} shapes was changed since it was fitted: its joints were not fitted again.",
                )],
                ..RegenPlan::default()
            });
        }
    };
    let p = match new {
        Some(p) => {
            let groups = memo::detected(&design, &p.settings())
                .analysis
                .thickness
                .groups
                .len();
            p.complete(groups)
        }
        None => old,
    };
    let out = memo::fitted(&design, &p, stock_t);
    let out = &out.fitted;
    let mut plan = RegenPlan::default();
    for (member, o) in now.iter().zip(&out.loops) {
        let square = frame.square();
        plan.members.push(Member::Replace(LoopData {
            pts: frame.put(o),
            rc: o.rc.filter(|_| square),
            el: o.el.filter(|_| square),
            cr: o.cr,
            fj: None,
            ..(*member).clone()
        }));
    }
    let record = FitRecord {
        v: FIT_VERSION,
        t: stock_t,
        fp: fingerprint(&out.loops),
        last: kept(&out.loops),
        ..with_params(rec, &p)
    };
    plan.group = Some(ShapeGroup {
        generated: Some(Generated::FitJoints(record)),
        ..g.clone()
    });
    let refused = out
        .outcomes
        .iter()
        .filter(|o| matches!(o, Outcome::Refused { .. }))
        .count();
    if refused > 0 {
        plan.notes.push(tr_n(
            refused as u64,
            "{n} joint feature could not be fitted and keeps its drawn shape.",
            "{n} joint features could not be fitted and keep their drawn shape.",
        ));
    }
    Ok(plan)
}

/// The fitted sets of a scope's groups.
fn records(groups: &[ShapeGroup]) -> impl Iterator<Item = (&ShapeGroup, &FitRecord)> {
    groups.iter().filter_map(|g| match &g.generated {
        Some(Generated::FitJoints(r)) => Some((g, r)),
        _ => None,
    })
}

impl DynGenerator for FitJoints {
    fn descriptor(&self) -> &GeneratorDescriptor {
        &DESCRIPTOR
    }

    fn instances(&self, d: &ProjectData, scope: SetScope) -> Vec<Instance> {
        let (Some(groups), Some(loops)) = (scope.groups(d), scope.loops(d)) else {
            return Vec::new();
        };
        records(groups)
            .map(|(g, r)| Instance {
                key: g.id,
                dependencies: if r.groups.iter().any(|g| g.target_mm.is_none()) {
                    vec![Dependency::StockThickness]
                } else {
                    Vec::new()
                },
                members: loops
                    .iter()
                    .filter(|l| l.grp == Some(g.id))
                    .map(|l| l.id)
                    .collect(),
                owned_ops: Vec::new(),
                group: Some(g.id),
                owns_relief: false,
            })
            .collect()
    }

    fn regenerate(
        &self,
        ctx: &GeneratorContext,
        key: i64,
        _params: Option<&Values>,
    ) -> Result<RegenPlan, RegenError> {
        #[cfg(test)]
        RUNS.with(|n| n.set(n.get() + 1));
        let Some((g, rec)) = records(ctx.groups()).find(|(g, _)| g.id == key) else {
            return Ok(RegenPlan::default());
        };
        let t = ctx.thickness(rec.t);
        // only the groups that follow the stock change with it: fitted for this thickness already, or none follows
        let follows = rec.groups.iter().any(|g| g.target_mm.is_none());
        if !follows || (rec.t - t).abs() <= 1e-9 {
            return Ok(RegenPlan::default());
        }
        refit(ctx.loops(), g, rec, t, None)
    }
}

#[cfg(test)]
mod tests;
