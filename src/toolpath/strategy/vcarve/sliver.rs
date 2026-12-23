//! Passes along the floor's slivers (CV4b). The medial axis leaves an edge inside a V-carve's floor to the floor passes
//! (`covered_by_floor` in `medial.rs`), so every point of the floor must stand within the floor's cusp of a pass. The rings of
//! `floor.rs` step in from the floor's perimeter by the cusp's stepover, and where the floor is narrower than two stepovers
//! no ring is left: the perimeter alone holds its two sides, and the middle of the sliver keeps up to the cone's height over
//! half its width (0.24 mm on a 30° bit, 1 mm deep, on the Oval sign's letter "t"). Where a ring turns a sharp corner the
//! next ring's corner stands more than a stepover further in, and a small spot on the corner's bisector is left the same way.
//!
//! The passes are made where they are missing: the floor less the band of `reach` around every pass the program cuts at the
//! floor's depth (the perimeter and the rings) is what they leave above the cusp ([`passes`]). Each part of that remainder
//! gets one pass: a straight one when every point of it stands within `reach` of a segment, else one along its outline. A
//! part at most `2 · reach` wide, which is what a sliver or a corner leaves, is held by its outline; a wider one gets another
//! round. Each pass is then cut as a detour from the nearest floor pass ([`splice`]), so it adds no retract.
use super::medial::{Boundary, CutPath};
use super::route::{PathRole, SegmentKind, Stage, VPath};
use crate::clip::{self, BoolKind, Path};
use crate::toolpath::geom::{path_f, S};
use crate::toolpath::oppath::{Cancel, GenError};
use crate::toolpath::ToolGeo;

/// Parts of the remainder narrower than twice this (mm) are left: half the 0.02 mm the floor's rings are thinned at
/// (`geom::clean_paths`), the ridge that thinning leaves between two rings on a curve. Such a part stands within this of a
/// band, so the cone leaves at most `(reach + SLACK) / tan(half angle)` there, as between the rings.
const SLACK: f64 = 0.01;
/// The narrowest band (mm) the polygon engine strokes (`clip::stroke`: two units). A run of a pass held higher than leaves
/// it this holds nothing to the cusp.
const MIN_BAND_MM: f64 = 0.002;
/// The bands' round joins and caps stay within this (mm) inside the true circle, so a band never claims more than `reach`.
const ARC_TOL: f64 = 0.001;
/// The outlines are thinned at this (mm); what it moves them is made up in the next round.
const THIN: f64 = 0.002;
/// Rounds of passes: the first holds a sliver or a corner; a wider remainder (a floor whose rings stopped short) gets more,
/// each a band further in.
const ROUNDS: usize = 4;
/// A part's outline with more points than this gets no straight pass (the farthest pair is found by trying every pair).
const MAX_STRAIGHT: usize = 64;
/// A detour from a floor pass is at most this many `reach` long; a pass farther from every floor pass is cut on its own.
const MAX_BRIDGE: f64 = 4.0;

/// Points as integer units, for the polygon engine.
fn units(points: &[[f64; 3]]) -> Path {
    points
        .iter()
        .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
        .collect()
}

/// The ring's bounding box: lowest x and y, highest x and y.
fn bbox(r: &[[i64; 2]]) -> [i64; 4] {
    r.iter()
        .fold([i64::MAX, i64::MAX, i64::MIN, i64::MIN], |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        })
}

/// The box grown by `d` mm on every side.
fn grown(b: [i64; 4], d: f64) -> [i64; 4] {
    let d = (d * S).ceil() as i64 + 1;
    [
        b[0].saturating_sub(d),
        b[1].saturating_sub(d),
        b[2].saturating_add(d),
        b[3].saturating_add(d),
    ]
}

/// Whether two boxes overlap.
fn meet(a: [i64; 4], b: [i64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t)
}

/// A straight pass that brings every point of the ring `pts` (mm) within `reach`, if there is one: the segment between its two
/// farthest points, shortened at each end by as much as the ends allow. The distance to a segment is convex, so a polygon
/// whose vertices are within `reach` of it is.
fn straight(pts: &[[f64; 2]], reach: f64) -> Option<[[f64; 2]; 2]> {
    if pts.len() > MAX_STRAIGHT {
        return None;
    }
    let mut far = (0.0, 0, 0);
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            let d = (pts[i][0] - pts[j][0]).hypot(pts[i][1] - pts[j][1]);
            if d > far.0 {
                far = (d, i, j);
            }
        }
    }
    let (length, a, b) = (far.0, *pts.get(far.1)?, *pts.get(far.2)?);
    if length < 2.0 * THIN {
        return None;
    }
    let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
    let fits = |s: f64| {
        let ends = [
            [a[0] + u[0] * s, a[1] + u[1] * s],
            [b[0] - u[0] * s, b[1] - u[1] * s],
        ];
        pts.iter()
            .all(|&p| seg_dist(p, ends[0], ends[1]) <= reach)
            .then_some(ends)
    };
    let most = (length / 2.0 - THIN).min(reach);
    [most, most / 2.0, 0.0].into_iter().find_map(fits)
}

/// The line along the middle of a narrow ring (mm, closed): the two sides between its farthest points, averaged at equal
/// fractions of their lengths. A ring this does not hold is checked again in the next round.
fn centre(pts: &[[f64; 2]]) -> Option<Vec<[f64; 2]>> {
    let ring = match pts.split_last() {
        Some((last, rest)) if Some(last) == pts.first() => rest,
        _ => pts,
    };
    let n = ring.len();
    if !(3..=4 * MAX_STRAIGHT).contains(&n) {
        return None;
    }
    let mut far = (0.0, 0, 0);
    for i in 0..n {
        for j in i + 1..n {
            let d = (ring[i][0] - ring[j][0]).hypot(ring[i][1] - ring[j][1]);
            if d > far.0 {
                far = (d, i, j);
            }
        }
    }
    let (i, j) = (far.1, far.2);
    let one: Vec<[f64; 2]> = ring[i..=j].to_vec();
    let other: Vec<[f64; 2]> = ring[j..].iter().chain(&ring[..=i]).rev().copied().collect();
    let along = |side: &[[f64; 2]]| {
        let mut acc = vec![0.0];
        for w in side.windows(2) {
            let l = acc[acc.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            acc.push(l);
        }
        acc
    };
    let (la, lb) = (along(&one), along(&other));
    let (ta, tb) = (la[la.len() - 1], lb[lb.len() - 1]);
    if ta <= 0.0 || tb <= 0.0 {
        return None;
    }
    let at = |side: &[[f64; 2]], acc: &[f64], s: f64| {
        let k = acc.partition_point(|&v| v < s).clamp(1, side.len() - 1);
        let (a, b) = (side[k - 1], side[k]);
        let span = acc[k] - acc[k - 1];
        let t = if span > 0.0 {
            ((s - acc[k - 1]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };
    let count = one.len().max(other.len());
    Some(
        (0..count)
            .map(|k| {
                let f = k as f64 / (count - 1) as f64;
                let (p, q) = (at(&one, &la, f * ta), at(&other, &lb, f * tb));
                [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]
            })
            .collect(),
    )
}

/// Whether `p` lies inside the region of the closed rings `rings` (mm; even-odd rule, so holes count).
fn inside(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    let mut odd = false;
    for pts in rings {
        let n = pts.len();
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                if p[0] < x {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

/// [`centre`], kept only when every point of it lies inside the floor piece `piece` (#261 review): pairing the sides at
/// equal fractions is a centre line only for a simple sliver, so a part of another shape gets its outline as the pass
/// instead. Only the centre line's points are checked, not its segments: a pass is still checked against the walls by
/// `floor_path`, and one that does not hold its part is checked again in the next round.
fn centre_inside(pts: &[[f64; 2]], piece: &[Vec<[f64; 2]>]) -> Option<Vec<[f64; 2]>> {
    centre(pts).filter(|c| c.iter().all(|&q| inside(piece, q)))
}

/// A point that brings every point of the ring `pts` (mm) within `reach`, if the middle of its two farthest points does.
fn spot(pts: &[[f64; 2]], reach: f64) -> Option<[f64; 2]> {
    if pts.len() > MAX_STRAIGHT {
        return None;
    }
    let mut far = (0.0, 0, 0);
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            let d = (pts[i][0] - pts[j][0]).hypot(pts[i][1] - pts[j][1]);
            if d > far.0 {
                far = (d, i, j);
            }
        }
    }
    let (a, b) = (pts.get(far.1)?, pts.get(far.2)?);
    let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    pts.iter()
        .all(|p| (p[0] - m[0]).hypot(p[1] - m[1]) <= reach)
        .then_some(m)
}

/// A pass along a part of the floor the rings leave: `path` as it is cut on its own, and `spot`, a single point that holds the
/// part as well, for a detour from a floor pass ([`splice`]).
pub(super) struct Pass {
    path: CutPath,
    spot: Option<CutPath>,
}

#[cfg(test)]
impl Pass {
    /// Its length (mm).
    pub(super) fn len(&self) -> f64 {
        let d = |w: &[[f64; 3]]| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        self.path.windows(2).map(d).sum()
    }
}

/// What the passes are made and checked with: the reach of a pass (mm, half the rings' stepover), the region's walls, the
/// tool, the floor's depth and the operation's direction, index and cancellation.
pub(super) struct Ctx<'a> {
    pub reach: f64,
    pub boundary: &'a Boundary,
    pub geo: &'a ToolGeo,
    pub zmax: f64,
    pub rev: bool,
    pub cancel: &'a Cancel,
}

impl Ctx<'_> {
    /// Half the width (mm) of the parts left uncut: [`SLACK`], and at most half the reach, so a narrow V-bit's or a fine
    /// cusp's passes, closer together than the slack, still have their slivers cut.
    fn slack(&self) -> f64 {
        SLACK.min(self.reach / 2.0)
    }

    /// The pass through `pts` (mm) at the floor's depth, validated against the walls; `None` where it cannot be.
    fn floor_path(&self, pts: &[[f64; 2]]) -> Result<Option<CutPath>, GenError> {
        self.boundary
            .floor_path(pts, self.geo, self.zmax, self.cancel)
    }

    /// How far (mm) a point of a pass at `z` holds the floor to the cusp: `h · tan(half angle)` less than the reach, `h` above
    /// the floor.
    fn holds(&self, z: f64) -> f64 {
        self.reach - (z + self.zmax).max(0.0) * self.geo.tn
    }

    /// How far (mm) the pass `p` holds the floor to the cusp everywhere along it.
    fn least(&self, p: &CutPath) -> f64 {
        p.iter()
            .map(|q| self.holds(q[2]))
            .fold(self.reach, f64::min)
    }

    /// The pass `p` as [`Line`]s, one per run of segments that hold the floor equally far (to the micrometre, rounded down;
    /// a segment as far as its higher end), so a pass pinched up at one place still holds the floor beside the rest of it.
    /// Runs too high to hold anything (under [`MIN_BAND_MM`]) are left out.
    fn lines(&self, p: &CutPath) -> Vec<Line> {
        let far = |z: f64| (self.holds(z) * S).floor() as i64;
        let min = (MIN_BAND_MM * S) as i64;
        let mut out: Vec<Line> = Vec::new();
        if let [q] = p.as_slice() {
            if far(q[2]) >= min {
                out.push((units(p), far(q[2])));
            }
            return out;
        }
        let mut at = 0;
        while at + 1 < p.len() {
            let seg = |i: usize| far(p[i][2].max(p[i + 1][2]));
            let r = seg(at);
            let mut end = at + 1;
            while end + 1 < p.len() && seg(end) == r {
                end += 1;
            }
            if r >= min {
                out.push((units(&p[at..=end]), r));
            }
            at = end;
        }
        out
    }

    fn check(&self) -> Result<(), GenError> {
        if self.cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        Ok(())
    }
}

/// Validated passes at the floor's depth (mm, as `Boundary::floor_path` gives them) that bring every part of `floor` wider than
/// `2 · Ctx::slack` within `ctx.reach` (mm) of a pass, where the passes in `cut` (the floor's perimeter and its rings) do not. Each
/// piece of the floor (an outline and its holes) is worked apart, in parallel, with the passes whose band can reach it.
pub(super) fn passes<'a>(
    floor: &[Path],
    cut: impl Iterator<Item = &'a CutPath>,
    ctx: &Ctx,
) -> Result<Vec<Pass>, GenError> {
    let reach = ctx.reach;
    if floor.is_empty() || reach.is_nan() || reach < 2.0 * MIN_BAND_MM {
        return Ok(Vec::new());
    }
    let lines: Vec<(Line, [i64; 4])> = cut
        .flat_map(|p| ctx.lines(p))
        .map(|l| {
            let b = grown(bbox(&l.0), reach);
            (l, b)
        })
        .collect();
    let starts: Vec<usize> = floor
        .iter()
        .enumerate()
        .filter_map(|(i, r)| (clip::area(r) > 0.0).then_some(i))
        .collect();
    let pieces: Vec<&[Path]> = starts
        .iter()
        .enumerate()
        .map(|(k, &i)| &floor[i..starts.get(k + 1).copied().unwrap_or(floor.len())])
        .collect();
    use rayon::prelude::*;
    let per = pieces
        .par_iter()
        .map(|piece| {
            let b = bbox(&piece[0]);
            let near: Vec<Line> = lines
                .iter()
                .filter(|(_, l)| meet(*l, b))
                .map(|(l, _)| l.clone())
                .collect();
            piece_passes(piece, &near, ctx)
        })
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    for p in per {
        out.extend(p?);
    }
    Ok(out)
}

/// A run of a pass as the polygon engine takes it and how far it holds the floor to the cusp (both in integer units).
type Line = (Path, i64);

/// The region the lines hold to the cusp: their strokes, one per distinct reach, united. Each stroke is one
/// call of the polygon engine, which cannot be interrupted; cancellation is checked between them.
fn band(lines: &[Line], ctx: &Ctx) -> Result<Vec<Path>, GenError> {
    let mut by: std::collections::BTreeMap<i64, Vec<Path>> = std::collections::BTreeMap::new();
    for (l, r) in lines {
        by.entry(*r).or_default().push(l.clone());
    }
    let mut out: Vec<Path> = Vec::new();
    for (r, ls) in by {
        ctx.check()?;
        // the pieces of the floor already run side by side
        let b = clip::stroke_serial(&ls, r as f64, ARC_TOL * S);
        out = if out.is_empty() {
            b
        } else {
            clip::boolean(BoolKind::Union, &out, &b)
        };
    }
    Ok(out)
}

/// [`passes`] for one piece of the floor, with the passes `lines` that can reach it.
fn piece_passes(piece: &[Path], lines: &[Line], ctx: &Ctx) -> Result<Vec<Pass>, GenError> {
    let (reach, slack) = (ctx.reach, ctx.slack());
    ctx.check()?;
    let mut left = clip::boolean(BoolKind::Difference, piece, &band(lines, ctx)?);
    let piece_f: Vec<Vec<[f64; 2]>> = piece
        .iter()
        .filter(|r| !r.is_empty())
        .map(|r| path_f(r, ctx.rev, true))
        .collect();
    let mut out = Vec::new();
    for _ in 0..ROUNDS {
        if left.is_empty() {
            break;
        }
        ctx.check()?;
        // a part wider than `2 · slack` anywhere leaves a core, however small
        let core = clip::thin(
            &clip::offset_keeping_specks(&left, -slack * S, S * 0.01),
            THIN * S,
        );
        if core.is_empty() {
            break;
        }
        // a part whose pass is straight and reaches the floor is held (its vertices are within reach of it); what is left
        // of the others, and of any part whose box meets one of theirs, is checked again in the next round
        let mut lines = Vec::with_capacity(core.len());
        let mut open: Vec<[i64; 4]> = Vec::new();
        for ring in &core {
            let pts = path_f(ring, ctx.rev, true);
            // the core's points within `reach - slack` of the pass bring the part around it within `reach`
            let (pts, held) = match straight(&pts, reach - slack) {
                Some(ends) => (ends.to_vec(), true),
                None => (centre_inside(&pts, &piece_f).unwrap_or(pts), false),
            };
            // a sliver pass is optional: one the walls do not leave room for is not cut, rather than failing the operation
            // (#261 review); its part is not retried unless its box meets an open one's (a retry would build the same
            // pass and fail again), and no note names it
            let Some(cp) = ctx.floor_path(&pts)? else {
                continue;
            };
            let runs = ctx.lines(&cp);
            // a pass the walls keep too high to hold any of its part is not cut either: the next round would only add it again
            if runs.is_empty() {
                continue;
            }
            // a pass the walls keep above the floor holds less than it was chosen for
            if !held || ctx.least(&cp) < reach {
                open.push(bbox(ring));
            }
            let spot = match spot(&path_f(ring, ctx.rev, true), reach - slack) {
                Some(m) => ctx.floor_path(&[m])?.filter(|p| ctx.least(p) >= reach),
                None => None,
            };
            lines.extend(runs);
            out.push(Pass { path: cp, spot });
        }
        let near: Vec<Path> = left
            .into_iter()
            .filter(|r| open.iter().any(|&o| meet(o, bbox(r))))
            .collect();
        left = clip::boolean(BoolKind::Difference, &near, &band(&lines, ctx)?);
    }
    Ok(out)
}

/// Cuts each pass of `slivers` as a detour from the nearest point of a floor pass of `cand` (out along a straight link, the
/// pass, and back), where that point is at most `MAX_BRIDGE · reach` away and both links keep the cone clear of the walls at
/// the floor's depth; a pass with no such link joins `cand` on its own.
pub(super) fn splice(cand: &mut Vec<VPath>, slivers: &[Pass], ctx: &Ctx) -> Result<(), GenError> {
    let (reach, boundary) = (ctx.reach, ctx.boundary);
    let (max, cone_r) = (MAX_BRIDGE * reach, ctx.geo.r_at(ctx.zmax));
    for s in slivers {
        ctx.check()?;
        let spliced = s
            .spot
            .iter()
            .chain(std::iter::once(&s.path))
            .find_map(|pass| detour(cand, pass, max, reach, boundary, cone_r));
        let Some((pi, si, q, pass)) = spliced else {
            let open = s.path.first() != s.path.last();
            cand.push(VPath::with_provenance(
                s.path.clone(),
                Vec::new(),
                PathRole::FloorInterior,
                Stage::FloorFinish,
                open,
            ));
            continue;
        };
        let path = &cand[pi];
        let mut points = Vec::with_capacity(path.points.len() + pass.len() + 3);
        let mut kinds = Vec::with_capacity(points.capacity());
        points.extend_from_slice(&path.points[..=si]);
        kinds.extend_from_slice(&path.seg_kinds[..si]);
        // the segment `si` split at `q`: its first part, the link out, the pass, the link back, its second part
        if q != path.points[si] {
            points.push(q);
            kinds.push(path.seg_kinds[si]);
        }
        points.extend_from_slice(&pass);
        kinds.push(SegmentKind::ConnectingLink);
        kinds.extend(std::iter::repeat_n(
            SegmentKind::RequiredFinish,
            pass.len().saturating_sub(1),
        ));
        points.push(q);
        kinds.push(SegmentKind::ConnectingLink);
        if q != path.points[si + 1] {
            points.push(path.points[si + 1]);
            kinds.push(path.seg_kinds[si]);
        }
        points.extend_from_slice(&path.points[si + 2..]);
        kinds.extend_from_slice(&path.seg_kinds[si + 1..]);
        cand[pi] = VPath::with_provenance(points, kinds, path.role, path.stage, path.reversible);
    }
    Ok(())
}

/// Where `pass` is cut as a detour from a floor pass of `cand`: the path, its segment, the point on it the links leave from
/// (a vertex where one is within `reach` of the nearest point, which adds a point less) and the pass in the order it is cut.
/// The cheapest place whose two links both keep clear of the walls.
fn detour(
    cand: &[VPath],
    pass: &CutPath,
    max: f64,
    reach: f64,
    boundary: &Boundary,
    cone_r: f64,
) -> Option<(usize, usize, [f64; 3], CutPath)> {
    let (&first, &last) = (pass.first()?, pass.last()?);
    // (cost, path, segment, point on it, the pass reversed)
    let mut places: Vec<(f64, usize, usize, [f64; 3], bool)> = Vec::new();
    for (pi, path) in cand.iter().enumerate() {
        let (lo, hi) = (path.meta.bbox_lo, path.meta.bbox_hi);
        let near = |p: [f64; 3]| (0..2).all(|a| lo[a] <= p[a] + max && hi[a] >= p[a] - max);
        if path.role != PathRole::FloorInterior || !(near(first) || near(last)) {
            continue;
        }
        for (si, w) in path.points.windows(2).enumerate() {
            for (end, reversed) in [(first, false), (last, true)] {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 0.0 {
                    (((end[0] - a[0]) * dx + (end[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let on = [a[0] + dx * t, a[1] + dy * t, a[2] + (b[2] - a[2]) * t];
                for (q, extra) in [(a, 0.0), (b, 0.0), (on, reach)] {
                    let d = (q[0] - end[0]).hypot(q[1] - end[1]);
                    if d <= max {
                        places.push((d + extra, pi, si, q, reversed));
                    }
                }
            }
        }
    }
    // stable: of equal places, the first found
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    let xy = |p: [f64; 3]| [p[0], p[1]];
    let clear = |q: [f64; 3]| {
        boundary.permits_flat(xy(q), xy(first), cone_r)
            && boundary.permits_flat(xy(last), xy(q), cone_r)
    };
    let (_, pi, si, q, reversed) = places.into_iter().find(|&(_, _, _, q, _)| clear(q))?;
    let mut pass = pass.clone();
    if reversed && first != last {
        pass.reverse();
    }
    Some((pi, si, q, pass))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_centre_line_that_leaves_its_part_is_not_used() {
        // a cross 0.04 mm wide: pairing its sides at equal fractions runs through the quadrants, outside the part
        let (w, l) = (0.02, 0.5);
        let cross = vec![
            [w, w],
            [l, w],
            [l, -w],
            [w, -w],
            [w, -l],
            [-w, -l],
            [-w, -w],
            [-l, -w],
            [-l, w],
            [-w, w],
            [-w, l],
            [w, l],
        ];
        let raw = super::centre(&cross).expect("a centre line");
        let region = vec![cross.clone()];
        assert!(
            raw.iter().any(|&q| !super::inside(&region, q)),
            "the raw pairing leaves the cross"
        );
        assert_eq!(super::centre_inside(&cross, &region), None);
        // a straight sliver's centre line lies inside the piece around it and is kept
        let sliver = vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [2.0, 0.0],
            [2.0, 0.03],
            [1.0, 0.03],
            [0.0, 0.03],
        ];
        let piece = vec![vec![
            [-0.01, -0.01],
            [2.01, -0.01],
            [2.01, 0.04],
            [-0.01, 0.04],
        ]];
        let c = super::centre_inside(&sliver, &piece).expect("kept");
        assert!(c.iter().all(|q| super::inside(&piece, *q)));
    }

    use super::*;
    use crate::model::Tool;
    use crate::toolpath::geom::off_raw;

    /// A 90° V-bit (tan of the half angle 1), 1 mm deep: the cone is 1 mm wide each side at the floor.
    fn vbit() -> ToolGeo {
        ToolGeo::new(&Tool {
            id: "v".into(),
            name: "90 deg V-bit".into(),
            sys: "mm".into(),
            shape: "vbit".into(),
            angle: 90.0,
            flutes: 2,
            dia: 16.0,
            rpm: 16000.0,
            feed: 1200.0,
            plunge: 400.0,
            so: 40.0,
            pd: 2.0,
            notes: String::new(),
            tip: 0.0,
            arc: 0.0,
            concave: false,
            flute: 0.0,
            shank: 0.0,
            stick: 0.0,
            color: None,
            number: None,
            length_offset: None,
        })
    }

    const ZMAX: f64 = 1.0;
    /// The full cusp's reach on a 90° bit: half its 0.24 mm stepover.
    const REACH: f64 = 0.12;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Path {
        [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
            .iter()
            .map(|p| [(p[0] * S) as i64, (p[1] * S) as i64])
            .collect()
    }

    /// A stroke 20 mm by 2.3 mm: 1 mm deep its floor is a sliver 18 mm by 0.3 mm, narrower than two stepovers, so no ring
    /// is left inside it and only its perimeter is cut.
    struct Sliver {
        boundary: Boundary,
        geo: ToolGeo,
        floor: Vec<Path>,
        perimeter: Vec<CutPath>,
    }

    fn sliver() -> Sliver {
        let region = vec![rect(0.0, 0.0, 20.0, 2.3)];
        let (boundary, geo) = (Boundary::new(&region), vbit());
        let floor = off_raw(&region, -geo.r_at(ZMAX) * S);
        let perimeter = floor
            .iter()
            .filter_map(|p| {
                boundary
                    .floor_path(&path_f(p, false, true), &geo, ZMAX, &Cancel::never())
                    .ok()
                    .flatten()
            })
            .collect();
        Sliver {
            boundary,
            geo,
            floor,
            perimeter,
        }
    }

    fn ctx<'a>(s: &'a Sliver, cancel: &'a Cancel) -> Ctx<'a> {
        Ctx {
            reach: REACH,
            boundary: &s.boundary,
            geo: &s.geo,
            zmax: ZMAX,
            rev: false,
            cancel,
        }
    }

    /// What the passes leave above the cusp: the floor less every pass's band, opened by `SLACK` (a part narrower than
    /// `2 · SLACK` is the ridge the rings' own thinning leaves).
    fn left_above_the_cusp(s: &Sliver, cut: &[&CutPath], ctx: &Ctx) -> Vec<Path> {
        let lines: Vec<Line> = cut.iter().flat_map(|p| ctx.lines(p)).collect();
        let left = clip::boolean(
            BoolKind::Difference,
            &s.floor,
            &band(&lines, ctx).unwrap_or_default(),
        );
        clip::offset_keeping_specks(&left, -SLACK * S, S * 0.01)
    }

    #[test]
    fn a_sliver_cut_only_along_its_perimeter_gets_a_pass_that_holds_it_to_the_cusp() {
        let s = sliver();
        let cancel = Cancel::never();
        let ctx = ctx(&s, &cancel);
        assert_eq!(s.perimeter.len(), 1, "one perimeter");
        let walls: Vec<&CutPath> = s.perimeter.iter().collect();
        // the perimeter alone leaves the middle of the sliver, 0.3 − 2 · 0.12 = 0.06 mm wide, above the cusp
        assert!(!left_above_the_cusp(&s, &walls, &ctx).is_empty());

        let passes = passes(&s.floor, s.perimeter.iter(), &ctx).unwrap();
        assert!(!passes.is_empty(), "a pass along the sliver");
        for p in &passes {
            // at the floor's depth, inside the sliver
            for q in &p.path {
                assert!((q[2] + ZMAX).abs() < 1e-6, "{q:?} is not at the floor");
                assert!((1.0..=1.3).contains(&q[1]), "{q:?} is off the sliver");
            }
        }
        let all: Vec<&CutPath> = walls
            .into_iter()
            .chain(passes.iter().map(|p| &p.path))
            .collect();
        assert!(
            left_above_the_cusp(&s, &all, &ctx).is_empty(),
            "the perimeter and the passes hold the whole sliver"
        );
    }

    #[test]
    fn a_floor_its_passes_already_hold_gets_none() {
        let s = sliver();
        let cancel = Cancel::never();
        let ctx = ctx(&s, &cancel);
        let first = passes(&s.floor, s.perimeter.iter(), &ctx).unwrap();
        let cut: Vec<CutPath> = s
            .perimeter
            .iter()
            .cloned()
            .chain(first.into_iter().map(|p| p.path))
            .collect();
        assert!(passes(&s.floor, cut.iter(), &ctx).unwrap().is_empty());
    }

    #[test]
    fn making_the_passes_stops_on_cancellation() {
        let s = sliver();
        for cancel in [Cancel::after_checks(0), Cancel::after_checks(1)] {
            let ctx = ctx(&s, &cancel);
            assert!(matches!(
                passes(&s.floor, s.perimeter.iter(), &ctx),
                Err(GenError::Cancelled)
            ));
        }
        let cancel = Cancel::after_checks(0);
        let ctx = ctx(&s, &cancel);
        let pass = Pass {
            path: vec![[5.0, 1.15, -ZMAX], [5.2, 1.15, -ZMAX]],
            spot: None,
        };
        assert!(matches!(
            splice(&mut Vec::new(), &[pass], &ctx),
            Err(GenError::Cancelled)
        ));
    }

    #[test]
    fn a_pass_near_a_floor_pass_is_cut_as_a_detour_from_it() {
        let s = sliver();
        let cancel = Cancel::never();
        let ctx = ctx(&s, &cancel);
        let at_floor = |pts: &[[f64; 2]]| {
            s.boundary
                .floor_path(pts, &s.geo, ZMAX, &cancel)
                .unwrap()
                .unwrap()
        };
        let floor_pass = at_floor(&[[5.3, 1.1], [6.0, 1.1]]);
        let pass = at_floor(&[[5.0, 1.15], [5.2, 1.15]]);
        let mut cand = vec![VPath::with_role(
            floor_pass.clone(),
            PathRole::FloorInterior,
            false,
        )];
        let near = Pass {
            path: pass.clone(),
            spot: None,
        };
        splice(&mut cand, &[near], &ctx).unwrap();
        assert_eq!(cand.len(), 1, "no path of its own");
        let p = &cand[0];
        assert_eq!(p.seg_kinds.len() + 1, p.points.len());
        // out from the floor pass's first point to the pass's nearer end, along it, back, then on along the floor pass
        assert_eq!(p.points[0], floor_pass[0]);
        assert_eq!(p.points[1], pass[pass.len() - 1]);
        assert_eq!(p.points[pass.len()], pass[0]);
        assert_eq!(p.points[pass.len() + 1], floor_pass[0]);
        assert_eq!(p.points.last(), floor_pass.last());
        let links = p
            .seg_kinds
            .iter()
            .filter(|k| **k == SegmentKind::ConnectingLink)
            .count();
        assert_eq!(links, 2, "{:?}", p.seg_kinds);
        assert_eq!(p.role, PathRole::FloorInterior);

        // a pass farther than `MAX_BRIDGE · reach` from every floor pass is cut on its own
        let far = Pass {
            path: at_floor(&[[15.0, 1.15], [15.2, 1.15]]),
            spot: None,
        };
        splice(&mut cand, &[far], &ctx).unwrap();
        assert_eq!(cand.len(), 2);
        assert_eq!(cand[1].role, PathRole::FloorInterior);
        assert_eq!(cand[1].stage, Stage::FloorFinish);
    }

    #[test]
    fn a_pass_pinched_up_at_one_place_still_holds_the_floor_beside_the_rest() {
        let s = sliver();
        let cancel = Cancel::never();
        let ctx = ctx(&s, &cancel);
        // at the floor, up by more than the reach over one point, and down again
        let up = -ZMAX + REACH;
        let pinched: CutPath = vec![
            [2.0, 1.0, -ZMAX],
            [8.0, 1.0, -ZMAX],
            [8.1, 1.0, up],
            [8.2, 1.0, -ZMAX],
            [18.0, 1.0, -ZMAX],
        ];
        let lines = ctx.lines(&pinched);
        // the two runs at the floor, with the whole reach; the two segments that rise hold nothing and are left out
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines.iter().all(|l| l.1 == (REACH * S).round() as i64));
        assert_eq!((lines[0].0.len(), lines[1].0.len()), (2, 2));
        assert!(ctx.least(&pinched).abs() < 1e-9);
        // a pass a little above the floor all along is one run, held to less
        let raised: CutPath = pinched.iter().map(|p| [p[0], p[1], -ZMAX + 0.05]).collect();
        let lines = ctx.lines(&raised);
        assert_eq!((lines.len(), lines[0].0.len()), (1, 5));
        assert!((69..=70).contains(&lines[0].1), "{lines:?}");
        // a single point
        assert_eq!(ctx.lines(&vec![[2.0, 1.0, -ZMAX]]).len(), 1);
        assert!(ctx.lines(&vec![[2.0, 1.0, up]]).is_empty());
    }

    #[test]
    fn a_fine_stepover_still_gets_its_slivers_cut() {
        // 0.016 mm stepover: the reach is under the 0.01 mm slack, which once switched the passes off
        let s = sliver();
        let cancel = Cancel::never();
        let mut ctx = ctx(&s, &cancel);
        ctx.reach = 0.008;
        assert!(!passes(&s.floor, s.perimeter.iter(), &ctx)
            .unwrap()
            .is_empty());
        // narrower than two of the narrowest bands: nothing to work with
        ctx.reach = 1.9 * MIN_BAND_MM;
        assert!(passes(&s.floor, s.perimeter.iter(), &ctx)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_detour_takes_the_next_place_when_a_link_of_the_nearest_would_touch_a_wall() {
        // two channels 3 mm wide side by side, a wall 0.2 mm thick between them
        let region = vec![rect(0.0, 0.0, 20.0, 3.0), rect(0.0, 3.2, 20.0, 6.2)];
        let boundary = Boundary::new(&region);
        let floor = |a: [f64; 2], b: [f64; 2]| {
            VPath::with_role(
                vec![[a[0], a[1], -ZMAX], [b[0], b[1], -ZMAX]],
                PathRole::FloorInterior,
                false,
            )
        };
        // the nearest floor pass is over the wall; the next is in the pass's own channel, near its far end only
        let cand = [
            floor([9.0, 4.4], [11.0, 4.4]),
            floor([12.5, 1.5], [18.0, 1.5]),
        ];
        let pass: CutPath = vec![[10.0, 1.8, -ZMAX], [10.4, 1.8, -ZMAX]];
        let (path, _, _, cut) = detour(&cand, &pass, 2.7, REACH, &boundary, 1.0).expect("a detour");
        assert_eq!(path, 1);
        // cut from its near end
        assert_eq!(cut[0], pass[1]);
        assert!(detour(&cand[..1], &pass, 2.7, REACH, &boundary, 1.0).is_none());
    }

    #[test]
    fn a_narrow_part_gets_a_straight_pass_or_its_centre_line() {
        // a 2 mm by 0.1 mm part: every point within 0.1 mm of the segment between its farthest corners
        let part = [[0.0, 0.0], [2.0, 0.0], [2.0, 0.1], [0.0, 0.1]];
        let [a, b] = straight(&part, 0.1).unwrap();
        assert!(part.iter().all(|&p| seg_dist(p, a, b) <= 0.1));
        // too short a reach: no straight pass
        assert!(straight(&part, 0.04).is_none());
        // an L-shaped sliver has no straight pass; its centre line runs between its sides
        let l = [
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 2.0],
            [1.9, 2.0],
            [1.9, 0.1],
            [0.0, 0.1],
            [0.0, 0.0],
        ];
        assert!(straight(&l, 0.06).is_none());
        let c = centre(&l).unwrap();
        assert!(c.len() >= 2);
        // nothing in an empty ring
        assert!(straight(&[], 0.06).is_none() && spot(&[], 0.06).is_none());
        // a spot holds a small part
        let m = spot(&[[0.0, 0.0], [0.1, 0.0], [0.1, 0.1], [0.0, 0.1]], 0.08).unwrap();
        assert!((m[0] - 0.05).abs() < 1e-9 && (m[1] - 0.05).abs() < 1e-9);
    }
}
