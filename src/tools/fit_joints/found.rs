//! What the joints overlay and the Fit joints tool show: the features found in a design, where they are in the drawing,
//! what fitting does to each, and a summary line.
//!
//! For a fitted set the features are those of its design as drawn (the record), fitted with its settings (or the tool's,
//! while it edits the set) and drawn on the set's shapes where they stand now: a shape fitted from the design keeps its
//! points in order (`fit_joints::adjust`), so a segment's points are found by their place in the drawn shape, read the
//! other way round on a mirrored set. A point a fit dropped (a curve cut back) leaves its shape's features undrawn. For
//! shapes not fitted yet, the features are those of the shapes themselves with the tool's settings.
use std::collections::BTreeMap;

use super::{params, Params};
use crate::commands::fit_joints::{selected_fit_set, through_groups};
use crate::fit_joints::{segments, Detection, Feature, FeatureKind, Fit, Outcome, Skip, Status};
use crate::generators::fit_joints::{self as fitted, FitParams, Lost};
use crate::i18n::{tr, tr_f, tr_n};
use crate::ids::ObjectId;
use crate::model::{Generated, LoopData, ProjectData, ShapeGroup};
use crate::selection::Selection;
use crate::settings::Values;
use crate::shapes::S;
use crate::sheets::{self, Under};
use crate::tools::ToolContext;

/// What fitting does to a feature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Fitted: now this wide (slot, mortise) or deep (finger edge, tab, notch), mm.
    Fitted(f64),
    /// It has the asked size already.
    Fits,
    /// Switched off: by the person, or from the start (it meets nothing on another part, or was found with too little
    /// confidence) and not switched on.
    Off,
    /// Left as drawn for another feature of its joint, or because its thickness group has no settings: the reason.
    Left(&'static str),
    /// It cannot be fitted as drawn, or its fit was refused: the reason (the overlay draws it red).
    Problem(&'static str),
}

/// One feature on the drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub kind: FeatureKind,
    pub key: u64,
    /// Its segments (walls, bottoms, tips, shoulders...), each a polyline in the drawing (mm); empty when it cannot be
    /// placed on the shapes.
    pub lines: Vec<Vec<[f64; 2]>>,
    /// Width or depth as drawn (mm).
    pub measure_mm: f64,
    pub state: State,
    /// Indices into the marks of the features it joins on other parts.
    pub mates: Vec<usize>,
}

/// A feature of the tool's list: every feature with one key (the copies of one feature on copies of a part).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: u64,
    pub kind: FeatureKind,
    pub measure_mm: f64,
    /// How many features have this key.
    pub copies: usize,
    /// Fitted: not switched off by the person, or one that starts off switched on.
    pub on: bool,
    /// It meets nothing on another part, or was found with too little confidence: left as drawn unless the person
    /// switches it on.
    pub starts_off: bool,
    /// Its own fit, if the person gave it one.
    pub fit: Option<Fit>,
    /// Why it is not fitted, when that is a problem.
    pub problem: Option<&'static str>,
}

/// The features of the selection.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The fitted set the selection is, if it is one.
    pub set: Option<i64>,
    /// The design thickness of each thickness group detection found (mm).
    pub designs_mm: Vec<f64>,
    /// How many features of each kind were found, in kind order.
    pub kinds: Vec<(FeatureKind, usize)>,
    pub marks: Vec<Mark>,
    pub rows: Vec<Row>,
    /// Why the fitted set cannot be found where it stands, when it cannot: its marks are then not on the drawing, and it
    /// can only be fitted afresh from its shapes as they are (`commands::fit_joints::fit_afresh`).
    pub lost: Option<Lost>,
}

/// The name of a kind, as the tool's list and the overlay's hover say it.
pub fn kind_name(k: FeatureKind) -> &'static str {
    match k {
        FeatureKind::FingerEdge => tr("Finger edge"),
        FeatureKind::Slot => tr("Slot"),
        FeatureKind::Tab => tr("Tab edge"),
        FeatureKind::Notch => tr("Notch"),
        FeatureKind::Mortise => tr("Mortise"),
    }
}

fn count_of(k: FeatureKind, n: usize) -> String {
    let n = n as u64;
    match k {
        FeatureKind::FingerEdge => tr_n(n, "{n} finger edge", "{n} finger edges"),
        FeatureKind::Slot => tr_n(n, "{n} slot", "{n} slots"),
        FeatureKind::Tab => tr_n(n, "{n} tab edge", "{n} tab edges"),
        FeatureKind::Notch => tr_n(n, "{n} notch", "{n} notches"),
        FeatureKind::Mortise => tr_n(n, "{n} mortise", "{n} mortises"),
    }
}

/// How a length (mm) is written with its unit, in the unit the person works in ("3 mm", "1/8 in"): the tool and the
/// drawing give it, so every length they show reads in the same unit.
pub type Len<'a> = &'a dyn Fn(f64) -> String;

impl Mark {
    /// What hovering it says: what it is and measures, what fitting does to it, and what it joins. Lengths as `len`
    /// writes them.
    pub fn tip(&self, marks: &[Mark], len: Len) -> String {
        let width = self.kind.is_width();
        let drawn = len(self.measure_mm);
        let mut out = if width {
            tr_f(
                "{kind}, {len} wide as drawn.",
                &[("kind", &kind_name(self.kind)), ("len", &drawn)],
            )
        } else {
            tr_f(
                "{kind}, {len} deep as drawn.",
                &[("kind", &kind_name(self.kind)), ("len", &drawn)],
            )
        };
        out.push(' ');
        out.push_str(&match self.state {
            State::Fitted(v) if width => tr_f("Fitted: {len} wide.", &[("len", &len(v))]),
            State::Fitted(v) => tr_f("Fitted: {len} deep.", &[("len", &len(v))]),
            State::Fits => tr("It fits already.").to_string(),
            State::Off => tr("Switched off: left as drawn.").to_string(),
            State::Left(why) | State::Problem(why) => why.to_string(),
        });
        if !self.mates.is_empty() {
            let mut kinds: BTreeMap<FeatureKind, usize> = BTreeMap::new();
            for m in self.mates.iter().filter_map(|&i| marks.get(i)) {
                *kinds.entry(m.kind).or_default() += 1;
            }
            let list: Vec<String> = kinds.into_iter().map(|(k, n)| count_of(k, n)).collect();
            out.push(' ');
            out.push_str(&tr_f("Joins {list}.", &[("list", &list.join(", "))]));
        }
        out
    }
}

/// The state of feature `f` after fitting.
fn state(f: &Feature, o: Option<&Outcome>) -> State {
    match o {
        Some(Outcome::Adjusted { measure_mm }) => State::Fitted(*measure_mm),
        Some(Outcome::Refused { reason, .. }) => State::Problem(reason.text()),
        Some(Outcome::Unchanged(Skip::Fits)) => State::Fits,
        Some(Outcome::Unchanged(Skip::Off)) => State::Off,
        Some(Outcome::Unchanged(Skip::NotOk)) => match f.status {
            Status::Ambiguous(r) | Status::NotAdjustable(r) => State::Problem(r.text()),
            Status::Ok => State::Problem(Skip::NotOk.text()),
        },
        Some(Outcome::Unchanged(s @ Skip::Stale)) => State::Problem(s.text()),
        Some(Outcome::Unchanged(s)) => State::Left(s.text()),
        None => State::Left(Skip::NoGroup.text()),
    }
}

/// Where the segments of feature `f` are: for each, its points in the shapes `members` (by id). `on` says which of these each point of
/// the drawn shapes `design` is; without it they are listed as those are.
fn lines(
    det: &Detection,
    f: &Feature,
    design: &BTreeMap<ObjectId, (&LoopData, Vec<usize>)>,
    members: &[&LoopData],
    on: Option<&BTreeMap<ObjectId, Vec<Option<usize>>>>,
) -> Vec<Vec<[f64; 2]>> {
    let Some(c) = det
        .analysis
        .parts
        .get(f.part)
        .and_then(|p| p.contours.get(f.contour))
    else {
        return Vec::new();
    };
    let r = &f.roles;
    let ids = [
        &r.walls,
        &r.bottom,
        &r.outer,
        &r.inner,
        &r.connectors,
        &r.rigid,
    ];
    let np = c.pts.len();
    let mut out = Vec::new();
    for id in ids.into_iter().flatten() {
        let Some(seg) = c.segs.iter().find(|s| s.id == *id) else {
            continue;
        };
        let Some((drawn, raw)) = design.get(&id.shape) else {
            continue;
        };
        let Some(m) = members.iter().find(|m| m.id == id.shape) else {
            continue;
        };
        let on = on.map(|on| on.get(&id.shape));
        if np == 0 || on.is_none() && m.pts.len() != drawn.pts.len() {
            continue;
        }
        let line: Option<Vec<[f64; 2]>> = (0..=seg.edges)
            .map(|i| {
                let r = *raw.get((seg.first + i) % np)?;
                let j = match on {
                    Some(on) => (*on?.get(r)?)?,
                    None => r,
                };
                let p = m.pts.get(2 * j..2 * j + 2)?;
                Some([p[0] as f64 / S, p[1] as f64 / S])
            })
            .collect();
        out.extend(line);
    }
    out
}

/// The design shapes by id, each with, for each point of its contour (counter-clockwise from the canonical start), the
/// index of a point of the shape that became it.
fn raw_of(design: &[LoopData]) -> BTreeMap<ObjectId, (&LoopData, Vec<usize>)> {
    let mut out = BTreeMap::new();
    for l in design {
        let Some(o) = segments::order(l) else {
            continue;
        };
        let mut raw = vec![0; o.pts.len()];
        for (r, &c) in o.of_raw.iter().enumerate().rev() {
            if let Some(x) = raw.get_mut(c) {
                *x = r;
            }
        }
        out.insert(l.id, (l, raw));
    }
    out
}

impl Found {
    /// The summary line: "3 mm design: 24 finger edges, 4 slots.", and what cannot be fitted. Lengths as `len` writes
    /// them.
    pub fn summary(&self, len: Len) -> String {
        if self.marks.is_empty() {
            return tr("No joints were found in these shapes.").to_string();
        }
        let designs: Vec<String> = self.designs_mm.iter().map(|t| len(*t)).collect();
        let list: Vec<String> = self.kinds.iter().map(|(k, n)| count_of(*k, *n)).collect();
        let mut out = tr_f(
            "{t} design: {list}.",
            &[("t", &designs.join(" + ")), ("list", &list.join(", "))],
        );
        let bad = self
            .marks
            .iter()
            .filter(|m| matches!(m.state, State::Problem(_)))
            .count();
        if bad > 0 {
            out.push(' ');
            out.push_str(&tr_n(
                bad as u64,
                "{n} cannot be fitted (red in the drawing).",
                "{n} cannot be fitted (red in the drawing).",
            ));
        }
        out
    }
}

/// How many features of each kind `det` found.
fn kinds(det: &Detection) -> Vec<(FeatureKind, usize)> {
    let mut kinds: BTreeMap<FeatureKind, usize> = BTreeMap::new();
    for f in &det.features {
        *kinds.entry(f.kind).or_default() += 1;
    }
    kinds.into_iter().collect()
}

/// The rows of the tool's list: the features by key, in the order they were found.
fn rows(det: &Detection, marks: &[Mark], p: &FitParams) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for (f, m) in det.features.iter().zip(marks) {
        if let Some(r) = out.iter_mut().find(|r| r.key == f.key) {
            r.copies += 1;
            if r.problem.is_none() {
                if let State::Problem(why) = m.state {
                    r.problem = Some(why);
                }
            }
            continue;
        }
        let o = p.overrides.get(&f.key);
        out.push(Row {
            key: f.key,
            kind: f.kind,
            measure_mm: f.measure_mm,
            copies: 1,
            on: o.map_or(f.enabled, |o| !o.off && (f.enabled || o.on)),
            starts_off: !f.enabled,
            fit: o.and_then(|o| o.fit),
            problem: match m.state {
                State::Problem(why) => Some(why),
                _ => None,
            },
        });
    }
    out
}

/// [`found_on`] of the selection of `ctx`, which may hold groups.
pub fn found_at(ctx: &ToolContext, values: Option<&Values>) -> Option<Found> {
    // a click on a group lifts no shapes while no tool is open and nothing was ever fitted in one
    let fitted = |g: &ShapeGroup| matches!(g.generated, Some(Generated::FitJoints(_)));
    let any = values.is_some() || ctx.data.parts.iter().flat_map(|p| &p.groups).any(fitted);
    match any.then(|| through_groups(ctx)).flatten() {
        Some((l, sel)) => found_on(&l.data, &sel, values, ctx.sheet),
        None => found_on(ctx.data, ctx.selection, values, ctx.sheet),
    }
}

/// The features of the selection of `d`: of the fitted set it is (with its settings, or the tool's `values` while the
/// Fit joints tool edits it), or, while the tool is open (`values`), of its closed shapes. `None` when there is
/// nothing to show.
pub fn found(d: &ProjectData, sel: &Selection, values: Option<&Values>) -> Option<Found> {
    found_on(d, sel, values, ObjectId::NONE)
}

/// [`found`] while `sheet` is the active one: shapes that lie on no sheet are fitted for it.
pub fn found_on(
    d: &ProjectData,
    sel: &Selection,
    values: Option<&Values>,
    sheet: ObjectId,
) -> Option<Found> {
    let typed: Option<Params> = values.and_then(|v| params(v).ok());
    let ids = |of: &[&LoopData]| of.iter().map(|l| l.id).collect::<Vec<_>>();
    let (design, members, on, p, set, stock_t) = match selected_fit_set(d, sel) {
        Some((key, saved)) => {
            let g = d.groups.iter().find(|g| g.id == key)?;
            let Some(Generated::FitJoints(rec)) = &g.generated else {
                return None;
            };
            if !fitted::sound(rec) {
                return None;
            }
            let design = fitted::design_of(rec);
            let p = match &typed {
                Some(t) => t.for_design(&design),
                None => saved,
            };
            let members: Vec<&LoopData> = d.loops.iter().filter(|l| l.grp == Some(key)).collect();
            let stock_t = sheets::under(d, &ids(&members)).one().unwrap_or(rec.t);
            (
                design,
                members,
                fitted::points_of_drawn(&d.loops, g, rec).map(Some),
                p,
                Some(key),
                stock_t,
            )
        }
        None => {
            let t = typed?;
            let members: Vec<&LoopData> = d
                .loops
                .iter()
                .filter(|l| sel.contains(&l.id) && l.closed() && l.pt.is_none())
                .collect();
            if members.is_empty() {
                return None;
            }
            // as the plan takes them: shapes fitted before start from their drawing
            let design = fitted::seed(&d.loops, &d.groups, &members).design;
            let p = t.for_design(&design);
            let stock_t = match sheets::under(d, &ids(&members)) {
                Under::One(t) => t,
                Under::Nothing => sheets::or_first(d, sheet).stock.t,
                // the tool says why these cannot be one set
                Under::Mixed(_) => return None,
            };
            (design, members, Ok(None), p, None, stock_t)
        }
    };
    let done = fitted::memo::fitted(&design, &p, stock_t);
    let (det, out) = (&*done.detection, &done.fitted);
    let raw = raw_of(&design);
    let marks: Vec<Mark> = det
        .features
        .iter()
        .enumerate()
        .map(|(i, f)| Mark {
            kind: f.kind,
            key: f.key,
            lines: (on.as_ref()).map_or_else(
                |_| Vec::new(),
                |on| lines(det, f, &raw, &members, on.as_ref()),
            ),
            measure_mm: f.measure_mm,
            state: state(f, out.outcomes.get(i)),
            mates: f.mates.clone(),
        })
        .collect();
    Some(Found {
        set,
        designs_mm: det
            .analysis
            .thickness
            .groups
            .iter()
            .map(|g| g.design)
            .collect(),
        kinds: kinds(det),
        rows: rows(det, &marks, &p),
        marks,
        lost: on.err(),
    })
}
