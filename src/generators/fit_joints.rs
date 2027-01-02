//! Fit joints as a generator (fit-joints plan J4): a set of closed shapes whose joints were fitted to the stock keeps its
//! design as drawn and its settings in its group's record (`model::FitRecord`), and is fitted again when the stock's
//! thickness changes (when one of its thickness groups follows the stock), always from the drawn design, so refits never
//! drift (decision S2).
//!
//! A refit detects the joints of the drawn design with the saved detection settings (`fit_joints::detect`), fits them to
//! the targets (the stock's thickness, or a fixed one) with the saved fits, anchors and per-feature overrides
//! (`fit_joints::adjust`) and puts the result where the set stands now: the shapes it made last time, which the record
//! keeps, are laid onto the members (each member's points against the same shape's, in order or, after a mirror,
//! reversed), which finds a move, a turn by any angle and a mirror of the whole set. Every member keeps its id, operations,
//! layer and tabs. A set that is not where its last shapes would be after such a move was changed by hand: it is detached
//! (its group forgets the record, the shapes stay as they are) and the note says so. Features whose fit is refused keep their drawn shape (`fit_joints::Outcome::Refused`); the note counts them.
//!
//! The commands that make a fitted set and fit it again with new settings are in `commands::fit_joints`; they share
//! [`fit`], [`refit`] and [`FitParams`] with the generator. Fits are kept between calls ([`memo`]).
pub mod memo;
mod outline;
mod place;
mod seed;

use outline::Nodes;
use place::{locate, Frame, Listing};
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
use crate::ids::ObjectId;
use crate::model::{
    DrawnShape, FitChoice, FitDepth, FitGroup, FitOverride, FitRecord, FitWidth, FittedShape,
    Generated, LoopData, Points, ProjectData, ShapeGroup, FIT_VERSION,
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
            pts: Points::new(s.pts.clone()),
            ..LoopData::default()
        })
        .collect()
}

/// Whether the record can be read: every drawn shape is a closed shape with whole points, three or more, and the shapes of the last
/// fit are one for each of them. A record that fails this (a damaged or hand-written file) is never given to detection.
pub fn sound(rec: &FitRecord) -> bool {
    !rec.design.is_empty()
        && rec
            .design
            .iter()
            .all(|s| s.pts.len() >= 6 && s.pts.len() % 2 == 0)
        && rec.last.len() == rec.design.len()
        && rec.last.iter().zip(&rec.design).all(|(a, b)| a.id == b.id)
        && (rec.last.iter()).all(|a| a.of.is_empty() || a.of.len() == a.pts.len() / 2)
}

/// A drawn shape as the record keeps it.
fn drawn(l: &LoopData) -> DrawnShape {
    DrawnShape {
        id: l.id,
        pts: l.pts.to_vec(),
        rc: l.rc,
        cr: l.cr,
        el: l.el,
    }
}

/// A fitted shape as the record keeps it (`FitRecord::last`): its point `k` is point `of(k)` of the `drawn` ones of the design.
fn kept(l: &LoopData, drawn: usize, of: impl Fn(usize) -> Option<usize>) -> FittedShape {
    let n = l.pts.count();
    let all = n == drawn && (0..n).all(|k| of(k) == Some(k));
    // (a fit makes no points, so each is one of those; 0 is none)
    let of = |k| of(k).map_or(0, |d| d as u32 + 1);
    FittedShape {
        id: l.id,
        pts: l.pts.to_vec(),
        of: if all {
            vec![]
        } else {
            (0..n).map(of).collect()
        },
    }
}

impl FittedShape {
    /// Which point of the drawn shape point `k` is.
    fn drawn(&self, k: usize) -> Option<usize> {
        match self.of.is_empty() {
            true => Some(k),
            false => self.of.get(k)?.checked_sub(1).map(|d| d as usize),
        }
    }

    /// The points of `member`, which lists those of this shape as `listing` says, with the ones that `to` has in their place: a shape
    /// made of the design as drawn, whose points have the numbers of the drawn ones.
    fn nodes(&self, member: &LoopData, listing: Listing, to: &LoopData) -> Nodes {
        let (n, m) = (member.pts.count(), to.pts.count());
        let now = |k| to.pts.numbers().find(self.drawn(k)? as u32 + 1, m);
        let pair = |k| Some((listing.at(k, n), now(k)?));
        Nodes {
            pairs: (0..n).filter_map(pair).collect(),
            back: listing.back,
        }
    }
}

/// The shapes the set was last fitted to, in the design's frame.
fn last_of(rec: &FitRecord) -> Vec<LoopData> {
    let shape = |s: &FittedShape| LoopData {
        id: s.id,
        c: 1,
        pts: Points::new(s.pts.clone()),
        ..LoopData::default()
    };
    rec.last.iter().map(shape).collect()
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
    let (mut shapes, mut last) = (vec![], vec![]);
    for (l, o) in design.iter().zip(&done.fitted.loops) {
        let n = l.pts.count();
        let of = |k| l.pts.numbers().find(o.pts.numbers().at(k), n);
        let nodes = Nodes {
            pairs: (0..o.pts.count())
                .filter_map(|k| Some((of(k)?, k)))
                .collect(),
            back: false,
        };
        let shape = outline::with_outline(l, o, nodes);
        last.push(kept(&shape, n, of));
        shapes.push(shape);
    }
    let empty = FitRecord {
        v: FIT_VERSION,
        design: design.iter().map(drawn).collect(),
        design_mm: None,
        groups: Vec::new(),
        overrides: Vec::new(),
        t: stock_t,
        last,
    };
    (with_params(&empty, &p), shapes, done)
}

/// Why a fitted set cannot be found where it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// A member is not where the shapes of the last fit would be after a move, a turn or a mirror of the whole set: it was
    /// changed since.
    Changed,
    /// The record cannot be read ([`sound`]).
    Unreadable,
}

impl Lost {
    /// The reason, as the Fit joints tool says it.
    pub fn text(self) -> &'static str {
        match self {
            Lost::Changed => tr("These shapes were changed since their joints were fitted, so they cannot be fitted again from the design as drawn."),
            Lost::Unreadable => tr("The record of these fitted joints cannot be read, so they cannot be fitted again from the design as drawn."),
        }
    }
}

/// Where set `g` (record `rec`, members among `loops`) stands: its members in the design's order and the frame that lays
/// the shapes of its last fit onto them.
struct Stand<'a> {
    now: Vec<&'a LoopData>,
    frame: Frame,
    /// How each member lists the points of its last shape.
    listed: Vec<Listing>,
}

fn stand<'a>(loops: &'a [LoopData], g: &ShapeGroup, rec: &FitRecord) -> Result<Stand<'a>, Lost> {
    let now: Option<Vec<&LoopData>> = rec
        .design
        .iter()
        // one that was opened by hand can have the points it had
        .map(|s| (loops.iter()).find(|l| l.id == s.id && l.grp == Some(g.id) && l.closed()))
        .collect();
    if !sound(rec) {
        return Err(Lost::Unreadable);
    }
    let now = now.ok_or(Lost::Changed)?;
    let (frame, listed) = locate(&last_of(rec), &now).ok_or(Lost::Changed)?;
    Ok(Stand { now, frame, listed })
}

/// Which point of each member of set `g` (record `rec`, among `loops`) every point of its drawn shape is; none for one that the fit left
/// out. An error when the set does not stand where its last shapes would after a move, a turn or a mirror. What the joints overlay needs
/// to put the features of the drawn design on the members.
pub fn points_of_drawn(
    loops: &[LoopData],
    g: &ShapeGroup,
    rec: &FitRecord,
) -> Result<BTreeMap<ObjectId, Vec<Option<usize>>>, Lost> {
    let set = stand(loops, g, rec)?;
    let shapes = rec.design.iter().zip(&rec.last).zip(&set.listed);
    let one = |((drawn, last), listing): ((&DrawnShape, &FittedShape), &Listing)| {
        let mut on = vec![None; drawn.pts.len() / 2];
        let n = last.pts.len() / 2;
        for k in 0..n {
            if let Some(x) = last.drawn(k).and_then(|d| on.get_mut(d)) {
                *x = Some(listing.at(k, n));
            }
        }
        (drawn.id, on)
    };
    Ok(shapes.map(one).collect())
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
    let design = design_of(rec);
    let old = params_of(rec);
    let set = match stand(loops, g, rec) {
        Ok(found) => found,
        Err(Lost::Unreadable) => {
            return Err(unfit(tr(
                "The fitted joints cannot be fitted again: their record of the design as drawn cannot be read. They stay as they were.",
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
    let mut last = Vec::with_capacity(set.now.len());
    let members = set.now.iter().zip(&set.listed);
    for (((member, listing), o), was) in members.zip(&out.loops).zip(&rec.last) {
        let shape = outline::with_outline(member, o, was.nodes(member, *listing, o));
        // a curve the fit leaves as it was is exactly where it stands
        let stays = member.is_native() && shape.pts == was.pts;
        let mut laid = if stays {
            (*member).clone()
        } else {
            set.frame.lay(shape.clone())
        };
        laid.fj = None;
        plan.members.push(Member::Replace(laid));
        let drawn = design.get(last.len()).map_or(0, |d| d.pts.count());
        last.push(kept(&shape, drawn, |k| {
            Some(o.pts.numbers().at(k) as usize - 1)
        }));
    }
    let record = FitRecord {
        v: FIT_VERSION,
        t: stock_t,
        last,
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
