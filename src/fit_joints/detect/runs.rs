//! Steps and runs (slotfit §5.3): finger edges, tabs and notches.
//!
//! A step is a line between two parallel lines of one edge that it joins at a convex and a concave corner, the edge
//! stepping in or out by about a sheet. Steps two segments apart that step the other way and belong to the same thickness
//! group make a run along the edge: its pieces alternate between the outer line and the inner line. A run with at least
//! three steps and two pieces on each line is a finger edge (or a tab edge when it has shoulders and its tabs match a row
//! of mortises in another part), a run with shoulders at both ends is a tab edge, and what is left are notches.
use super::super::measures::{antiparallel, closed_shape, line_distance, Ring};
use super::super::parts::Part;
use super::super::segments::{dot, mm, sub, unit, P};
use super::super::thickness::ThicknessGroup;
use super::super::Settings;
use super::{
    group_for, median, parallel, Axis, Claims, Draft, FeatureKind, PartCtx, Reason, Roles, Status,
};

/// Tab widths and spacings match a row of mortises this closely (mm), as slotfit.
pub(crate) const ROW_TOL_MM: f64 = 0.2;

/// A step at segment `index`: `inward` when the edge steps into the material (a convex corner first).
#[derive(Clone, Copy, Debug)]
struct Step {
    index: usize,
    inward: bool,
    depth: f64,
    group: usize,
}

/// A chain of steps along one edge.
#[derive(Clone, Debug)]
pub(super) struct Run {
    /// The pieces in walk order (the segments between and beside the steps).
    pieces: Vec<usize>,
    steps: Vec<Step>,
    outer: Vec<usize>,
    inner: Vec<usize>,
    group: usize,
}

impl Run {
    fn starts_inner(&self) -> bool {
        self.pieces.first().is_some_and(|p| self.inner.contains(p))
    }
    fn ends_inner(&self) -> bool {
        self.pieces.last().is_some_and(|p| self.inner.contains(p))
    }
    /// The pieces and the steps: every segment of the run.
    fn segments(&self) -> Vec<usize> {
        let mut v = self.pieces.clone();
        v.extend(self.steps.iter().map(|s| s.index));
        v
    }
}

/// Mortise candidates of one part lying in a row: parallel, their centres on one line along their walls (positions along
/// the walls' direction).
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub part: usize,
    /// Positions of the centres along `dir`, sorted, and the lengths of the mortises in that order.
    pub centres: Vec<f64>,
    pub lengths: Vec<f64>,
}

/// The steps of a contour whose depth belongs to a thickness group.
fn steps(ring: &Ring, groups: &[ThicknessGroup], s: &Settings) -> Vec<Step> {
    let tol = s.parallel_tolerance_deg;
    let mut out = vec![];
    for k in 0..ring.n as isize {
        if !(ring.is_line(k - 1) && ring.is_line(k) && ring.is_line(k + 1)) {
            continue;
        }
        let (da, dk, db) = (ring.d(k - 1), ring.d(k), ring.d(k + 1));
        if !parallel(da, db, tol) || parallel(dk, da, tol) || antiparallel(dk, da, tol) {
            continue;
        }
        let t1 = ring.turn(k - 1);
        if !matches!((t1, ring.turn(k)), (1, -1) | (-1, 1)) {
            continue;
        }
        let depth = line_distance(ring.seg(k - 1), ring.seg(k + 1));
        if let Some(group) = group_for(depth, false, groups, s) {
            out.push(Step {
                index: k as usize,
                inward: t1 == 1,
                depth,
                group,
            });
        }
    }
    out
}

/// The runs of a contour: chains of steps two segments apart, stepping in and out by turns, in one group.
fn find_runs(ring: &Ring, groups: &[ThicknessGroup], s: &Settings) -> Vec<Run> {
    let n = ring.n;
    if n < 3 {
        return vec![];
    }
    let steps = steps(ring, groups, s);
    let mut at: Vec<Option<Step>> = vec![None; n];
    for st in &steps {
        at[st.index] = Some(*st);
    }
    let follows = |a: &Step, b: &Step| {
        (a.index + 2) % n == b.index && a.inward != b.inward && a.group == b.group
    };
    let mut runs = vec![];
    for st in &steps {
        if at[(st.index + n - 2) % n].is_some_and(|p| follows(&p, st)) {
            continue;
        }
        let mut chain = vec![*st];
        while let Some(last) = chain.last().copied() {
            match at[(last.index + 2) % n] {
                Some(next) if follows(&last, &next) && next.index != chain[0].index => {
                    chain.push(next)
                }
                _ => break,
            }
        }
        let mut pieces = vec![ring.i(chain[0].index as isize - 1)];
        pieces.extend(chain.iter().map(|c| ring.i(c.index as isize + 1)));
        let (mut outer, mut inner): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
        for (j, c) in chain.iter().enumerate() {
            let (before, after) = (pieces[j], pieces[j + 1]);
            let (o, i) = if c.inward {
                (before, after)
            } else {
                (after, before)
            };
            if !outer.contains(&o) && !inner.contains(&o) {
                outer.push(o);
            }
            if !inner.contains(&i) && !outer.contains(&i) {
                inner.push(i);
            }
        }
        runs.push(Run {
            pieces,
            steps: chain,
            outer,
            inner,
            group: st.group,
        });
    }
    runs
}

/// A unit direction turned to point to +X (or +Y when vertical), so parallel walls compare equal either way.
pub(crate) fn canonical_dir(d: P) -> P {
    if d[0] < -1e-9 || (d[0].abs() <= 1e-9 && d[1] < 0.0) {
        [-d[0], -d[1]]
    } else {
        d
    }
}

/// Rows of mortise candidates (closed rectangles and stadiums whose width belongs to a group) per part.
pub(crate) fn mortise_rows(parts: &[Part], groups: &[ThicknessGroup], s: &Settings) -> Vec<Row> {
    let tol = s.parallel_tolerance_deg;
    let mut rows = vec![];
    for (pi, part) in parts.iter().enumerate() {
        let mut cands: Vec<(P, P, f64)> = vec![];
        for c in part.contours.iter().skip(1) {
            let Some(shape) = closed_shape(c, s) else {
                continue;
            };
            if group_for(shape.width, true, groups, s).is_none() {
                continue;
            }
            let d = canonical_dir(c.segs[shape.walls[0]].dir());
            let [x0, y0, x1, y1] = c.bbox();
            let centre = mm([(x0 + x1) / 2, (y0 + y1) / 2]);
            cands.push((centre, d, shape.long));
        }
        let mut used = vec![false; cands.len()];
        for i in 0..cands.len() {
            if used[i] {
                continue;
            }
            let (ci, di, _) = cands[i];
            let mut members = vec![i];
            for (j, &(cj, dj, _)) in cands.iter().enumerate().skip(i + 1) {
                let off = super::super::segments::cross(sub(cj, ci), di).abs();
                if !used[j] && parallel(di, dj, tol) && off <= ROW_TOL_MM {
                    members.push(j);
                }
            }
            for &m in &members {
                used[m] = true;
            }
            let mut pos: Vec<(f64, f64)> = members
                .iter()
                .map(|&m| (dot(cands[m].0, di), cands[m].2))
                .collect();
            pos.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            rows.push(Row {
                part: pi,
                centres: pos.iter().map(|p| p.0).collect(),
                lengths: pos.iter().map(|p| p.1).collect(),
            });
        }
    }
    rows
}

/// Gaps between neighbouring sorted positions.
fn spacing(xs: &[f64]) -> Vec<f64> {
    xs.windows(2).map(|w| w[1] - w[0]).collect()
}

/// Whether tabs (centres along their edge, sorted, and widths) match a row of mortises: as many, widths and spacings
/// within [`ROW_TOL_MM`], the spacings read either way along the row.
pub(crate) fn tabs_fit_row(
    centres: &[f64],
    widths: &[f64],
    row_centres: &[f64],
    row_lengths: &[f64],
) -> bool {
    if centres.len() != row_centres.len() {
        return false;
    }
    let sorted = |v: &[f64]| {
        let mut v = v.to_vec();
        v.sort_by(f64::total_cmp);
        v
    };
    let (w, l) = (sorted(widths), sorted(row_lengths));
    if w.iter().zip(&l).any(|(a, b)| (a - b).abs() > ROW_TOL_MM) {
        return false;
    }
    let (ga, gb) = (spacing(centres), spacing(row_centres));
    let close = |b: &mut dyn Iterator<Item = &f64>| {
        ga.iter().zip(b).all(|(x, y)| (x - y).abs() <= ROW_TOL_MM)
    };
    close(&mut gb.iter()) || close(&mut gb.iter().rev())
}

/// The centres (along the edge, sorted) and widths of a run's outer pieces.
fn outer_pattern(ring: &Ring, outer: &[usize]) -> (Vec<f64>, Vec<f64>) {
    let Some(&first) = outer.first() else {
        return (vec![], vec![]);
    };
    let d = ring.d(first as isize);
    let mut centres: Vec<f64> = outer
        .iter()
        .map(|&k| dot(ring.seg(k as isize).midpoint(), d))
        .collect();
    centres.sort_by(f64::total_cmp);
    let widths = outer
        .iter()
        .map(|&k| ring.seg(k as isize).length_mm)
        .collect();
    (centres, widths)
}

/// What a run is (slotfit's rule).
fn classify(run: &Run, ring: &Ring, part: usize, rows: &[Row]) -> FeatureKind {
    let shouldered = run.starts_inner() && run.ends_inner();
    if run.steps.len() >= 3 && run.outer.len() >= 2 && run.inner.len() >= 2 {
        let (centres, widths) = outer_pattern(ring, &run.outer);
        let fits_row = rows
            .iter()
            .any(|r| r.part != part && tabs_fit_row(&centres, &widths, &r.centres, &r.lengths));
        if shouldered && fits_row {
            return FeatureKind::Tab;
        }
        return FeatureKind::FingerEdge;
    }
    if shouldered && !run.outer.is_empty() {
        return FeatureKind::Tab;
    }
    FeatureKind::Notch
}

/// The runs of every contour of a part with what each is. Claims do not change what a run is, so this is done once.
pub(super) fn classified(cx: &PartCtx, rows: &[Row]) -> Vec<Vec<(Run, FeatureKind)>> {
    cx.part
        .contours
        .iter()
        .map(|c| {
            let ring = Ring::new(c, cx.s.parallel_tolerance_deg);
            find_runs(&ring, cx.groups, cx.s)
                .into_iter()
                .map(|r| {
                    let k = classify(&r, &ring, cx.pi, rows);
                    (r, k)
                })
                .collect()
        })
        .collect()
}

/// The draft of a run (or part of one, for a notch).
fn draft(kind: FeatureKind, run: &Run, ring: &Ring, pi: usize, ci: usize, length_mm: f64) -> Draft {
    let d = ring.d(run.pieces[0] as isize);
    // the material is on the left of an outline and on the right of a hole
    let outward = if ring.c.hole {
        [-d[1], d[0]]
    } else {
        [d[1], -d[0]]
    };
    let sorted = |v: &[usize]| {
        let mut v = v.to_vec();
        v.sort_unstable();
        v
    };
    let origin = ring
        .seg(run.outer.first().copied().unwrap_or(run.pieces[0]) as isize)
        .midpoint();
    Draft {
        kind,
        part: pi,
        contour: ci,
        group: run.group,
        roles: Roles {
            outer: sorted(&run.outer),
            inner: sorted(&run.inner),
            connectors: sorted(&run.steps.iter().map(|s| s.index).collect::<Vec<_>>()),
            ..Roles::default()
        },
        measure_mm: median(run.steps.iter().map(|s| s.depth).collect()),
        length_mm,
        count: run.outer.len(),
        axis: Axis {
            direction: unit(outward),
            origin,
        },
        status: Status::Ok,
    }
}

/// The features of one kind among a part's runs: a whole run for a finger or tab edge, each inner piece with the steps
/// and outer pieces beside it for notches. Runs that touch a claimed segment are left out.
pub(super) fn features(
    kind: FeatureKind,
    cx: &PartCtx,
    found: &[Vec<(Run, FeatureKind)>],
    claims: &mut Claims,
    out: &mut Vec<Draft>,
) {
    for (ci, c) in cx.part.contours.iter().enumerate() {
        let ring = Ring::new(c, cx.s.parallel_tolerance_deg);
        for (run, k) in &found[ci] {
            let segs = run.segments();
            if *k != kind || !claims.free(ci, &segs) {
                continue;
            }
            if kind == FeatureKind::Notch {
                notches(run, &ring, cx, ci, claims, out);
                continue;
            }
            let len = |k: &usize| ring.seg(*k as isize).length_mm;
            let length = if kind == FeatureKind::FingerEdge {
                run.pieces.iter().map(len).sum()
            } else {
                median(run.outer.iter().map(len).collect())
            };
            out.push(draft(kind, run, &ring, cx.pi, ci, length));
            claims.claim(ci, &segs);
        }
    }
}

/// One notch per inner piece of a run: the piece, the steps beside it and the outer pieces beyond them. A notch about as
/// wide as the sheet is ambiguous (a slot or a step?).
fn notches(
    run: &Run,
    ring: &Ring,
    cx: &PartCtx,
    ci: usize,
    claims: &mut Claims,
    out: &mut Vec<Draft>,
) {
    for &k in &run.inner {
        let Some(j) = run.pieces.iter().position(|&p| p == k) else {
            continue;
        };
        let steps: Vec<Step> = [j.checked_sub(1), Some(j)]
            .into_iter()
            .flatten()
            .filter_map(|m| run.steps.get(m).copied())
            .collect();
        let outer: Vec<usize> = [j.checked_sub(1), Some(j + 1)]
            .into_iter()
            .flatten()
            .filter_map(|m| run.pieces.get(m).copied())
            .collect();
        let mut segs = vec![k];
        segs.extend(&outer);
        segs.extend(steps.iter().map(|s| s.index));
        if !claims.free(ci, &segs) {
            continue;
        }
        let one = Run {
            pieces: run
                .pieces
                .iter()
                .copied()
                .filter(|p| segs.contains(p))
                .collect(),
            steps,
            outer,
            inner: vec![k],
            group: run.group,
        };
        let width = ring.seg(k as isize).length_mm;
        let mut d = draft(FeatureKind::Notch, &one, ring, cx.pi, ci, width);
        let g = &cx.groups[run.group];
        if (width - g.design_gap).abs() <= cx.s.match_tolerance(g.design) {
            d.status = Status::Ambiguous(Reason::NotchAsWideAsSheet);
        }
        claims.claim(ci, &segs);
        out.push(d);
    }
}
