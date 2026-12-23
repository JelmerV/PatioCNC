//! The paths of a Flute operation as the tool follows them: where each begins and which way it runs ([`paths`], which the strategy
//! cuts), and the same paths for the canvas before a toolpath is worked out ([`flute_lines`]).
use super::accuracy::Budget;
use super::geom::{nearest_on_ring, path_f, ring_from};
use super::input::{machine_of, resolve, OpEnv, OpInput, PlanEnv, Reading};
use super::plan::start_points;
use crate::flute::{self, Wave};
use crate::model::{ProjectData, Units};
use crate::opkind::OpKind;

/// One path of the operation, in the order its points are followed.
pub(super) struct Path {
    /// Its place among the shapes the operation cuts, which is how a flipped path is named (`FluteSettings::flipped`).
    pub place: usize,
    pub pts: Vec<[f64; 2]>,
    pub closed: bool,
}

/// How far apart the points of a bending stretch are, mm.
pub(super) const STEP: f64 = 0.25;

/// The paths of `input`, each distinct outline once and drill points left out. A closed path begins at the start point placed on it:
/// the profile and the pattern are measured from there.
pub(super) fn paths<'a>(input: &'a OpInput) -> impl Iterator<Item = Path> + 'a {
    let starts = start_points(&input.shapes);
    let mut seen = std::collections::HashSet::new();
    input
        .shapes
        .iter()
        .enumerate()
        .filter(move |(_, l)| !l.is_point() && l.pts().len() / 2 >= 2 && seen.insert(l.pts()))
        .map(move |(place, l)| {
            let closed = l.closed() && l.pts().len() / 2 > 2;
            let mut pts = path_f(&l.path(), false, closed);
            if closed {
                if let Some((q, seg, _)) = starts
                    .iter()
                    .map(|s| nearest_on_ring(&pts, *s))
                    .filter(|(_, _, d)| *d < 0.05)
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                {
                    pts = ring_from(&pts, seg, q);
                }
            }
            Path { place, pts, closed }
        })
}

/// What the canvas shows of one Flute operation without its toolpath.
#[derive(Debug, Clone, PartialEq)]
pub struct FluteLines {
    /// The operation's index.
    pub op: usize,
    /// With a pattern that moves the tool sideways: every path as the tool's centre follows it, x, y and the depth below the top
    /// (mm, negative = above the stock), array copies and Part instances included. The same points as the toolpath's deepest pass.
    pub woven: Vec<Vec<[f64; 3]>>,
    /// With a profile whose ends differ: the end of each path the profile is read from (a taper's *in*, a ramp's start), and the
    /// unit direction that leads away from the path there.
    pub ins: Vec<([f64; 2], [f64; 2])>,
}

/// [`FluteLines`] of every Flute operation of `d` that has something to show, with no more than about `budget` points in all: a
/// path that would need more than what is left is not woven.
pub fn flute_lines(d: &ProjectData, budget: usize) -> Vec<FluteLines> {
    let wanted = |o: &crate::model::Operation| {
        o.p.kind == OpKind::Flute
            && o.p
                .flute
                .as_ref()
                .is_none_or(|f| f.side.is_some() || f.has_ends())
    };
    if !d.ops.iter().any(wanted) {
        return vec![];
    }
    let data = crate::expand::cutting(d);
    let machine = machine_of(&data);
    let (env, plan) = (OpEnv::of(&data, &machine), PlanEnv::of(&data, &machine));
    let read = Reading::at(Budget::of(&data).unwrap_or_default());
    let mut left = budget;
    let mut out = vec![];
    for k in (0..data.ops.len()).filter(|&k| wanted(&data.ops[k])) {
        let Some(input) = resolve(&data, env, &plan, k, Units::Metric, &read) else {
            continue;
        };
        let Ok(op) = &input.op else { continue };
        let Some(fs) = op.flute() else { continue };
        let mut lines = FluteLines {
            op: k,
            woven: vec![],
            ins: vec![],
        };
        for p in paths(&input) {
            let flipped = fs.flipped.contains(&p.place);
            if fs.flute.has_ends() {
                lines.ins.extend(in_end(&p, flipped));
            }
            if fs.flute.side.filter(Wave::ok).is_none() {
                continue;
            }
            if flute::points_for(&fs.flute, &p.pts, p.closed, STEP) > left {
                continue;
            }
            if let Ok(s) =
                flute::sample(&p.pts, p.closed, &fs.flute, flipped, op.common.depth, STEP)
            {
                left = left.saturating_sub(s.len());
                if s.len() > 1 {
                    lines.woven.push(s);
                }
            }
        }
        if !lines.woven.is_empty() || !lines.ins.is_empty() {
            out.push(lines);
        }
    }
    out
}

/// The end of `p` its profile is read from, and the direction away from the path there. A closed path's two ends are one point: the
/// direction tells them apart.
fn in_end(p: &Path, flipped: bool) -> Option<([f64; 2], [f64; 2])> {
    let n = p.pts.len();
    let (at, next) = match (flipped, p.closed) {
        (false, _) => (0, 1),
        (true, false) => (n.checked_sub(1)?, n.checked_sub(2)?),
        // a closed path runs back to its first point, along its last edge
        (true, true) if p.pts.first() == p.pts.last() => (0, n.checked_sub(2)?),
        (true, true) => (0, n.checked_sub(1)?),
    };
    let (a, b) = (*p.pts.get(at)?, *p.pts.get(next)?);
    let l = (a[0] - b[0]).hypot(a[1] - b[1]);
    (l > 1e-9).then(|| (a, [(a[0] - b[0]) / l, (a[1] - b[1]) / l]))
}
