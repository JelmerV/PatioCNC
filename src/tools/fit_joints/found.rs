//! What the joints overlay and the Fit joints window show: the features found in a design, where they are in the drawing,
//! what fitting does to each, and a summary line.
//!
//! For a fitted set the features are those of its design as drawn (the record), fitted with its settings (or the window's,
//! while it edits the set) and drawn on the set's shapes where they stand now: a shape fitted from the design keeps its
//! points in order (`fit_joints::adjust`), so a segment's points are found by their place in the drawn shape, read the
//! other way round on a mirrored set. A point a fit dropped (a curve cut back) leaves its shape's features undrawn. For
//! shapes not fitted yet, the features are those of the shapes themselves with the window's settings.
use std::collections::BTreeMap;

use super::{params, Params};
use crate::commands::fit_joints::selected_fit_set;
use crate::fit_joints::{segments, Detection, Feature, FeatureKind, Fit, Outcome, Skip, Status};
use crate::generators::fit_joints::{self as fitted, FitParams, Lost};
use crate::i18n::{tr, tr_f, tr_n};
use crate::ids::ObjectId;
use crate::model::{Generated, LoopData, ProjectData};
use crate::selection::Selection;
use crate::settings::Values;
use crate::shapes::S;

/// What fitting does to a feature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Fitted: now this wide (slot, mortise) or deep (finger edge, tab, notch), mm.
    Fitted(f64),
    /// It has the asked size already.
    Fits,
    /// Switched off: by the person, or found with too little confidence.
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

/// A feature of the window's list: every feature with one key (the copies of one feature on copies of a part).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: u64,
    pub kind: FeatureKind,
    pub measure_mm: f64,
    /// How many features have this key.
    pub copies: usize,
    /// Fitted (not switched off by the person).
    pub on: bool,
    /// Found with too little confidence: left as drawn whatever the switch says.
    pub unsure: bool,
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
    /// "3.0 mm design: 24 finger edges, 4 slots.", and what cannot be fitted.
    pub summary: String,
    pub marks: Vec<Mark>,
    pub rows: Vec<Row>,
    /// Why the fitted set cannot be found where it stands, when it cannot: its marks are then not on the drawing, and it
    /// can only be fitted afresh from its shapes as they are (`commands::fit_joints::fit_afresh`).
    pub lost: Option<Lost>,
}

/// The name of a kind, as the window's list and the overlay's hover say it.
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

/// A length (mm) with up to two decimals and at least one: 3.0, 3.18, 4.1.
pub fn mm(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0');
    if s.ends_with('.') {
        format!("{s}0")
    } else {
        s.to_string()
    }
}

impl Mark {
    /// What hovering it says: what it is and measures, what fitting does to it, and what it joins.
    pub fn tip(&self, marks: &[Mark]) -> String {
        let width = self.kind.is_width();
        let mut out = if width {
            tr_f(
                "{kind}, {mm} mm wide as drawn.",
                &[
                    ("kind", &kind_name(self.kind)),
                    ("mm", &mm(self.measure_mm)),
                ],
            )
        } else {
            tr_f(
                "{kind}, {mm} mm deep as drawn.",
                &[
                    ("kind", &kind_name(self.kind)),
                    ("mm", &mm(self.measure_mm)),
                ],
            )
        };
        out.push(' ');
        out.push_str(&match self.state {
            State::Fitted(v) if width => tr_f("Fitted: {mm} mm wide.", &[("mm", &mm(v))]),
            State::Fitted(v) => tr_f("Fitted: {mm} mm deep.", &[("mm", &mm(v))]),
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

/// Where the segments of feature `f` are: for each, its points in the shapes `members` (by id), read in the drawn shapes
/// `design`'s point order (reversed when `reversed`).
fn lines(
    det: &Detection,
    f: &Feature,
    design: &BTreeMap<ObjectId, (&LoopData, Vec<usize>)>,
    members: &[&LoopData],
    reversed: bool,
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
        if m.pts.len() != drawn.pts.len() || np == 0 {
            continue;
        }
        let n = m.pts.len() / 2;
        let line: Option<Vec<[f64; 2]>> = (0..=seg.edges)
            .map(|i| {
                let r = *raw.get((seg.first + i) % np)?;
                let j = if reversed { n.checked_sub(r + 1)? } else { r };
                Some([m.pts[2 * j] as f64 / S, m.pts[2 * j + 1] as f64 / S])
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

/// The summary line of a detection.
fn summary(det: &Detection, marks: &[Mark]) -> String {
    if det.features.is_empty() {
        return tr("No joints were found in these shapes.").to_string();
    }
    let designs: Vec<String> = det
        .analysis
        .thickness
        .groups
        .iter()
        .map(|g| mm(g.design))
        .collect();
    let mut kinds: BTreeMap<FeatureKind, usize> = BTreeMap::new();
    for f in &det.features {
        *kinds.entry(f.kind).or_default() += 1;
    }
    let list: Vec<String> = kinds.into_iter().map(|(k, n)| count_of(k, n)).collect();
    let mut out = tr_f(
        "{t} mm design: {list}.",
        &[("t", &designs.join(" + ")), ("list", &list.join(", "))],
    );
    let bad = marks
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

/// The rows of the window's list: the features by key, in the order they were found.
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
            on: !o.is_some_and(|o| o.off),
            unsure: !f.enabled,
            fit: o.and_then(|o| o.fit),
            problem: match m.state {
                State::Problem(why) => Some(why),
                _ => None,
            },
        });
    }
    out
}

/// The features of the selection of `d`: of the fitted set it is (with its settings, or the window's `values` while the
/// Fit joints window edits it), or, while the window is open (`values`), of its closed shapes. `None` when there is
/// nothing to show.
pub fn found(d: &ProjectData, sel: &Selection, values: Option<&Values>) -> Option<Found> {
    let typed: Option<Params> = values.and_then(|v| params(v).ok());
    let (design, members, reversed, p, set): (
        Vec<LoopData>,
        Vec<&LoopData>,
        Result<bool, Lost>,
        FitParams,
        Option<i64>,
    ) = match selected_fit_set(d, sel) {
        Some((key, saved)) => {
            let g = d.groups.iter().find(|g| g.id == key)?;
            let Some(Generated::FitJoints(rec)) = &g.generated else {
                return None;
            };
            let design = fitted::design_of(rec);
            let p = match &typed {
                Some(t) => t.fit_params(t.groups_in(&design)),
                None => saved,
            };
            let members = d.loops.iter().filter(|l| l.grp == Some(key)).collect();
            (
                design,
                members,
                fitted::reversed(&d.loops, g, rec),
                p,
                Some(key),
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
            let p = t.fit_params(t.groups_in(&design));
            (design, members, Ok(false), p, None)
        }
    };
    let done = fitted::memo::fitted(&design, &p, d.stock.t);
    let (det, out) = (&*done.detection, &done.fitted);
    let raw = raw_of(&design);
    let marks: Vec<Mark> = det
        .features
        .iter()
        .enumerate()
        .map(|(i, f)| Mark {
            kind: f.kind,
            key: f.key,
            lines: reversed.map_or_else(|_| Vec::new(), |rev| lines(det, f, &raw, &members, rev)),
            measure_mm: f.measure_mm,
            state: state(f, out.outcomes.get(i)),
            mates: f.mates.clone(),
        })
        .collect();
    Some(Found {
        set,
        summary: summary(det, &marks),
        rows: rows(det, &marks, &p),
        marks,
        lost: reversed.err(),
    })
}
