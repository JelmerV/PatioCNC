//! The detectors (slotfit §5.3): finger edges, slots, tabs, notches and mortises, with the record of each feature (§5.6).
//!
//! Detectors run per part in slotfit's order (`finger_edge`, `slot`, `tab`, `notch`, `mortise`), and a segment claimed by
//! one feature is not used again. Finger edges, tabs and notches are runs of steps along an edge (`runs`); slots are
//! concave U patterns deeper than wide; mortises are closed rectangles and stadiums inside a part. A measure belongs to the
//! thickness group whose design (steps) or design gap (gaps) is nearest, within the match tolerance; a measure that fits no
//! group is no feature.
//!
//! Rigid runs (flattened arcs) may stand where they move with a line: a round slot bottom (a half circle), rounded inner
//! corners of a slot bottom, stadium ends. Any other curve the adjustment would have to bend makes the feature
//! [`Status::NotAdjustable`] with the reason. Captive nuts, housings and position links are not detected (v1).
pub(super) mod runs;

use super::measures::{antiparallel, closed_shape, open_u_patterns, Ring};
use super::parts::{self, Part};
use super::segments::{cross, dot, SegmentId, P};
use super::thickness::ThicknessGroup;
use super::Settings;
use crate::i18n::tr;

/// A rigid run within this much (degrees) of a half turn is a half circle: a round slot bottom or a stadium end.
const ROUND_SWEEP_TOL_DEG: f64 = 3.0;

/// What a feature is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FeatureKind {
    /// A run of fingers and notches along a whole edge: one feature per edge.
    FingerEdge,
    /// An open notch from an edge, deeper than wide, about a sheet wide (egg-crates, cross-laps).
    Slot,
    /// Protrusions about a sheet deep standing on an edge line that goes on at both ends; one feature per edge.
    Tab,
    /// A single notch about a sheet deep whose width is not a sheet (a corner rebate, a half-lap step).
    Notch,
    /// A closed rectangle or stadium inside a part whose short side is about a sheet.
    Mortise,
}

impl FeatureKind {
    /// Detector order.
    pub const ALL: [FeatureKind; 5] = [
        FeatureKind::FingerEdge,
        FeatureKind::Slot,
        FeatureKind::Tab,
        FeatureKind::Notch,
        FeatureKind::Mortise,
    ];

    /// slotfit's name of the kind, also hashed into keys.
    pub fn as_str(self) -> &'static str {
        match self {
            FeatureKind::FingerEdge => "finger_edge",
            FeatureKind::Slot => "slot",
            FeatureKind::Tab => "tab",
            FeatureKind::Notch => "notch",
            FeatureKind::Mortise => "mortise",
        }
    }

    /// A width feature (its measure is a gap, matched against the group's `design_gap`); else a depth feature (a step,
    /// matched against `design`).
    pub fn is_width(self) -> bool {
        matches!(self, FeatureKind::Slot | FeatureKind::Mortise)
    }
}

/// The segments of a feature by role (slotfit §5.6). `T` is a segment index in the feature's contour while detecting, and
/// a [`SegmentId`] in a [`Feature`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roles<T> {
    /// The two walls of a slot or mortise.
    pub walls: Vec<T>,
    /// What joins a slot's walls at its closed end.
    pub bottom: Vec<T>,
    /// The edge segments a slot opens onto (not the feature's own: two slots can share one).
    pub mouth: Vec<T>,
    /// Finger tips, tab tips, the edge a notch opens onto.
    pub outer: Vec<T>,
    /// Notch bottoms, a tab's shoulders.
    pub inner: Vec<T>,
    /// The segments between an outer and an inner line, or a rectangular mortise's ends.
    pub connectors: Vec<T>,
    /// Segments that move as a whole with a wall: round bottoms, stadium ends, lead-ins.
    pub rigid: Vec<T>,
}

impl<T: Copy + Ord> Roles<T> {
    fn lists(&self) -> [&Vec<T>; 7] {
        [
            &self.walls,
            &self.bottom,
            &self.mouth,
            &self.outer,
            &self.inner,
            &self.connectors,
            &self.rigid,
        ]
    }
    /// Every segment of every role, sorted, each once.
    pub fn all(&self) -> Vec<T> {
        let mut v: Vec<T> = self.lists().into_iter().flatten().copied().collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    /// The same roles with every segment mapped.
    pub fn map<U>(&self, f: impl Fn(T) -> U) -> Roles<U> {
        let m = |v: &Vec<T>| v.iter().map(|&x| f(x)).collect();
        Roles {
            walls: m(&self.walls),
            bottom: m(&self.bottom),
            mouth: m(&self.mouth),
            outer: m(&self.outer),
            inner: m(&self.inner),
            connectors: m(&self.connectors),
            rigid: m(&self.rigid),
        }
    }
}

/// Why a feature is not simply adjustable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A slot bottom made of a curve that is not a half circle.
    CurvedSlotBottom,
    /// A curve at a slot's mouth, where its walls end.
    CurvedSlotMouth,
    /// Mortise ends that are curved but not half circles.
    CurvedMortiseEnds,
    /// A notch about as wide as the sheet.
    NotchAsWideAsSheet,
    /// A rectangular hole about as long as it is wide.
    SquareMortise,
}

impl Reason {
    /// The reason in the person's language.
    pub fn text(self) -> &'static str {
        match self {
            Reason::CurvedSlotBottom => {
                tr("The bottom of the slot is curved but not a half circle: it cannot follow a new width.")
            }
            Reason::CurvedSlotMouth => {
                tr("The slot opens onto a curve: its walls cannot move along it.")
            }
            Reason::CurvedMortiseEnds => {
                tr("The ends of the mortise are curved but not half circles: they cannot follow a new width.")
            }
            Reason::NotchAsWideAsSheet => {
                tr("The notch is about as wide as the sheet: a slot or a step?")
            }
            Reason::SquareMortise => {
                tr("A square hole about as wide as the sheet: which pair of sides are the walls?")
            }
        }
    }
}

/// Whether a feature can be adjusted (slotfit's `status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Found, but it could be read two ways: not adjusted until the person decides.
    Ambiguous(Reason),
    /// Found, but its geometry cannot follow an adjustment.
    NotAdjustable(Reason),
}

/// The direction of a feature and a point on its reference line (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    /// Into a slot, along a mortise's walls, out of the edge of a depth feature (unit).
    pub direction: P,
    pub origin: P,
}

/// One detected feature (slotfit §5.6).
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub kind: FeatureKind,
    /// Index of the part in the analysed parts, and of the contour in the part (0 = the outline).
    pub part: usize,
    pub contour: usize,
    /// Index of its thickness group in [`super::Thickness::groups`].
    pub group: usize,
    pub roles: Roles<SegmentId>,
    /// Width (slot, mortise) or depth (finger edge, tab, notch) as drawn (mm).
    pub measure_mm: f64,
    /// Slot depth, mortise length, tab width, or the length of a finger edge (mm).
    pub length_mm: f64,
    /// Fingers of a finger edge, tabs of a tab edge (0 otherwise).
    pub count: usize,
    pub axis: Axis,
    /// A hash of the kind, the part's size and the end points of its segments in the part's canonical frame
    /// ([`parts::key`]): the same on a moved, quarter-turned or copied part, so one override reaches every copy.
    pub key: u64,
    /// 0 to 1 (slotfit §5.7).
    pub confidence: f64,
    /// It has a mate and its confidence is at least [`Settings::min_confidence`]; a feature without a mate starts off
    /// ([`super::Detection::switch_on`] turns one on). Adjustment takes features that are enabled and [`Status::Ok`].
    pub enabled: bool,
    pub status: Status,
    /// Indices into the features of its mates (sorted): the features on other parts it joins ([`super::mates`]).
    pub mates: Vec<usize>,
}

/// A feature while detecting: roles as segment indices, no key, confidence or mates yet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Draft {
    pub kind: FeatureKind,
    pub part: usize,
    pub contour: usize,
    pub group: usize,
    pub roles: Roles<usize>,
    pub measure_mm: f64,
    pub length_mm: f64,
    pub count: usize,
    pub axis: Axis,
    pub status: Status,
}

impl Draft {
    /// The feature with its key, confidence and mates.
    pub(crate) fn finish(
        self,
        part: &Part,
        confidence: f64,
        mates: Vec<usize>,
        s: &Settings,
    ) -> Feature {
        let c = &part.contours[self.contour];
        let pts: Vec<[i64; 2]> = self
            .roles
            .all()
            .into_iter()
            .flat_map(|k| c.ends(&c.segs[k]))
            .collect();
        Feature {
            kind: self.kind,
            part: self.part,
            contour: self.contour,
            group: self.group,
            roles: self.roles.map(|k| c.segs[k].id),
            measure_mm: self.measure_mm,
            length_mm: self.length_mm,
            count: self.count,
            axis: self.axis,
            key: parts::key(part, self.kind.as_str(), &pts),
            confidence,
            // a feature that joins nothing is more often a hole, a step or a boss of its own than half a joint
            enabled: !mates.is_empty() && confidence >= s.min_confidence,
            status: self.status,
            mates,
        }
    }
}

/// The thickness group a measure belongs to: the one whose design (a step) or design gap (a gap) is nearest, within the
/// match tolerance.
pub(crate) fn group_for(
    value: f64,
    gap: bool,
    groups: &[ThicknessGroup],
    s: &Settings,
) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, g) in groups.iter().enumerate() {
        let d = (value - if gap { g.design_gap } else { g.design }).abs();
        if d <= s.match_tolerance(g.design) && best.is_none_or(|b| d < b.0) {
            best = Some((d, i));
        }
    }
    best.map(|b| b.1)
}

/// Same direction within the tolerance.
pub(crate) fn parallel(a: P, b: P, tol_deg: f64) -> bool {
    dot(a, b) > 0.0 && cross(a, b).abs().atan2(dot(a, b)) <= tol_deg.to_radians()
}

/// At a right angle within the tolerance.
pub(crate) fn perpendicular(a: P, b: P, tol_deg: f64) -> bool {
    (cross(a, b).abs().atan2(dot(a, b)).to_degrees() - 90.0).abs() <= tol_deg
}

/// Median of the values (the mean of the middle two for an even count); 0 for none.
pub(crate) fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    match n {
        0 => 0.0,
        _ if n % 2 == 1 => v[n / 2],
        _ => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// A rigid run that turns half a turn: a round slot bottom or stadium end.
fn half_circle(ring: &Ring, k: usize) -> bool {
    !ring.is_line(k as isize)
        && (ring.seg(k as isize).sweep_rad.abs() - std::f64::consts::PI).abs()
            <= ROUND_SWEEP_TOL_DEG.to_radians()
}

/// The part being detected, with what every detector reads.
pub(super) struct PartCtx<'a> {
    pub pi: usize,
    pub part: &'a Part,
    pub groups: &'a [ThicknessGroup],
    pub s: &'a Settings,
}

/// Which segments of each contour of a part are claimed by a feature already.
struct Claims(Vec<Vec<bool>>);

impl Claims {
    fn free(&self, ci: usize, segs: &[usize]) -> bool {
        segs.iter().all(|&k| !self.0[ci][k])
    }
    fn claim(&mut self, ci: usize, segs: &[usize]) {
        for &k in segs {
            self.0[ci][k] = true;
        }
    }
}

/// The features of every part, in detector order per part, then sorted as slotfit numbers them: by part, contour, first
/// and last segment, kind.
pub(crate) fn detect(parts: &[Part], groups: &[ThicknessGroup], s: &Settings) -> Vec<Draft> {
    let mut out: Vec<Draft> = vec![];
    if groups.is_empty() {
        return out;
    }
    let rows = runs::mortise_rows(parts, groups, s);
    for (pi, part) in parts.iter().enumerate() {
        let cx = PartCtx {
            pi,
            part,
            groups,
            s,
        };
        let mut claims = Claims(
            part.contours
                .iter()
                .map(|c| vec![false; c.segs.len()])
                .collect(),
        );
        let found = runs::classified(&cx, &rows);
        for kind in FeatureKind::ALL {
            match kind {
                FeatureKind::Slot => slots(&cx, &mut claims, &mut out),
                FeatureKind::Mortise => mortises(&cx, &mut claims, &mut out),
                _ => runs::features(kind, &cx, &found, &mut claims, &mut out),
            }
        }
    }
    out.sort_by(|a, b| {
        let (ra, rb) = (a.roles.all(), b.roles.all());
        (a.part, a.contour, ra.first(), ra.last(), a.kind).cmp(&(
            b.part,
            b.contour,
            rb.first(),
            rb.last(),
            b.kind,
        ))
    });
    out
}

/// A short segment between a slot wall and the edge at its mouth (a chamfered entry), if there is one.
fn lead_in(ring: &Ring, wall: usize, before: bool, s: &Settings) -> Option<usize> {
    let w = wall as isize;
    let (k, edge) = if before {
        (w - 1, w - 2)
    } else {
        (w + 1, w + 2)
    };
    let tol = s.parallel_tolerance_deg;
    if !ring.is_line(k) || ring.seg(k).length_mm > s.lead_in_max_mm || !ring.is_line(edge) {
        return None;
    }
    let wd = ring.d(w);
    if parallel(ring.d(k), wd, tol) || antiparallel(ring.d(k), wd, tol) {
        return None;
    }
    perpendicular(ring.d(edge), wd, tol).then(|| ring.i(k))
}

/// Slots: concave U patterns about a sheet wide and deeper than wide, on the outline and in holes that are not closed
/// rectangles or stadiums (those are mortises) nor other closed long holes (a rectangle with rounded corners: nothing).
fn slots(cx: &PartCtx, claims: &mut Claims, out: &mut Vec<Draft>) {
    let (pi, part, groups, s) = (cx.pi, cx.part, cx.groups, cx.s);
    for (ci, c) in part.contours.iter().enumerate() {
        if ci > 0 && closed_shape(c, s).is_some() {
            continue;
        }
        let ring = Ring::new(c, s.parallel_tolerance_deg);
        let n = ring.n;
        for u in open_u_patterns(&ring, s) {
            if !u.concave {
                continue;
            }
            let (a, b) = (u.first, u.last);
            let middle: Vec<usize> = (a + 1..a + (b + n - a) % n).map(|k| k % n).collect();
            let mut own: Vec<usize> = vec![a, b];
            own.extend(&middle);
            if !claims.free(ci, &own) {
                continue;
            }
            let Some(g) = group_for(u.width, true, groups, s) else {
                continue;
            };
            let lead_a = lead_in(&ring, a, true, s);
            let lead_b = lead_in(&ring, b, false, s);
            let leads: Vec<usize> = lead_a.into_iter().chain(lead_b).collect();
            let depth = c.segs[a].length_mm.max(c.segs[b].length_mm)
                + leads
                    .iter()
                    .map(|&k| c.segs[k].length_mm)
                    .fold(0.0, f64::max);
            if depth <= u.width {
                continue;
            }
            let mouth_a = ring.i(a as isize - 1 - lead_a.is_some() as isize);
            let mouth_b = ring.i(b as isize + 1 + lead_b.is_some() as isize);
            let mut mouth = vec![mouth_a, mouth_b];
            mouth.sort_unstable();
            mouth.dedup();
            let mut rigid: Vec<usize> = middle
                .iter()
                .copied()
                .filter(|&k| !c.segs[k].is_line())
                .chain(leads.iter().copied())
                .collect();
            rigid.sort_unstable();
            let status = slot_status(&ring, &middle, &mouth);
            own.extend(&leads);
            claims.claim(ci, &own);
            out.push(Draft {
                kind: FeatureKind::Slot,
                part: pi,
                contour: ci,
                group: g,
                roles: Roles {
                    walls: vec![a, b],
                    bottom: middle,
                    mouth,
                    rigid,
                    ..Roles::default()
                },
                measure_mm: u.width,
                length_mm: depth,
                count: 0,
                axis: Axis {
                    direction: c.segs[a].dir(),
                    origin: c.segs[a].a,
                },
                status,
            });
        }
    }
}

/// A slot's walls move with its width: a curve at its mouth cannot follow them, nor can a curved bottom other than a half
/// circle (a round bottom, rebuilt with the new radius) or rounded corners beside a straight bottom (they move with their
/// wall).
fn slot_status(ring: &Ring, middle: &[usize], mouth: &[usize]) -> Status {
    if mouth.iter().any(|&k| !ring.is_line(k as isize)) {
        return Status::NotAdjustable(Reason::CurvedSlotMouth);
    }
    let curved = |k: usize| !ring.is_line(k as isize);
    let ok = match middle {
        [m] => !curved(*m) || half_circle(ring, *m),
        [_, m, _] => !curved(*m),
        _ => middle.iter().all(|&k| !curved(k)),
    };
    if ok {
        Status::Ok
    } else {
        Status::NotAdjustable(Reason::CurvedSlotBottom)
    }
}

/// Mortises: holes that are closed rectangles or stadiums whose short side is about a sheet.
fn mortises(cx: &PartCtx, claims: &mut Claims, out: &mut Vec<Draft>) {
    let (pi, part, groups, s) = (cx.pi, cx.part, cx.groups, cx.s);
    for (ci, c) in part.contours.iter().enumerate().skip(1) {
        let all: Vec<usize> = (0..c.segs.len()).collect();
        if !claims.free(ci, &all) {
            continue;
        }
        let Some(shape) = closed_shape(c, s) else {
            continue;
        };
        let Some(g) = group_for(shape.width, true, groups, s) else {
            continue;
        };
        let ring = Ring::new(c, s.parallel_tolerance_deg);
        let ends = shape.ends.to_vec();
        let round = ends.iter().all(|&k| !c.segs[k].is_line());
        let status = if round {
            if ends.iter().all(|&k| half_circle(&ring, k)) {
                Status::Ok
            } else {
                Status::NotAdjustable(Reason::CurvedMortiseEnds)
            }
        } else if shape.long - shape.width <= s.match_tolerance(groups[g].design) {
            Status::Ambiguous(Reason::SquareMortise)
        } else {
            Status::Ok
        };
        let w = &c.segs[shape.walls[0]];
        claims.claim(ci, &all);
        out.push(Draft {
            kind: FeatureKind::Mortise,
            part: pi,
            contour: ci,
            group: g,
            roles: Roles {
                walls: shape.walls.to_vec(),
                rigid: if round { ends.clone() } else { vec![] },
                connectors: if round { vec![] } else { ends },
                ..Roles::default()
            },
            measure_mm: shape.width,
            length_mm: shape.long,
            count: 0,
            axis: Axis {
                direction: w.dir(),
                origin: w.midpoint(),
            },
            status,
        });
    }
}

#[cfg(test)]
mod tests;
