//! Polygon booleans and offsets on integer points, in pure Rust with the `i_overlay` crate.
//! Paths are integer points in 1/1000 mm (`S = 1000`). Regions come back with outer outlines counter-clockwise (positive
//! [`area`] in a y-up system) and holes clockwise, every path closed implicitly (the last point is not repeated).
//!
//! Each operation runs on i_overlay's 32-bit engine when the coordinates allow it (±1,073 m, every real job) and on its
//! 64-bit engine otherwise; both are deterministic integer arithmetic, so the output is the same on every platform.
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::integer::OverlayInt;
use i_overlay::core::overlay::Overlay;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::simplify::Simplify;
use i_overlay::i_float::int::angle::Angle;
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::mesh::int::arc::ArcOptions;
use i_overlay::mesh::int::outline::offset::IntOutlineOffset;
use i_overlay::mesh::int::stroke::offset::IntStrokeOffset;
use i_overlay::mesh::int::style::{IntLineCap, IntLineJoin, IntOutlineStyle, IntStrokeStyle};

pub type Pt = [i64; 2];
pub type Path = Vec<Pt>;

/// Signed area (positive = counter-clockwise in a y-up system), in square integer units.
pub fn area(p: &[Pt]) -> f64 {
    let n = p.len();
    if n < 3 {
        return 0.0;
    }
    let mut a = 0.0;
    let mut j = n - 1;
    for i in 0..n {
        a += (p[j][0] as f64 + p[i][0] as f64) * (p[j][1] as f64 - p[i][1] as f64);
        j = i;
    }
    -a * 0.5
}

/// The 64-bit engine takes coordinates up to ±2^62 (about 4.6e18) and does not check them: beyond that its arithmetic would
/// overflow. A project can hold such numbers (a hand-edited file, a diameter of 1e300 turned into a point by saturating), so
/// paths past this limit are given no result, and an offset may move them by at most `MAX_DELTA` more.
const LIMIT: i64 = 2_000_000_000_000_000_000;
const MAX_DELTA: f64 = 1e18;
/// The 32-bit engine's range is ±2^30; this leaves room for the round joins of an offset (checked again by `validate_outline`).
const I32_LIMIT: i64 = (1 << 29) - 1;

fn max_abs(paths: &[Path]) -> i64 {
    paths
        .iter()
        .flatten()
        .map(|q| q[0].saturating_abs().max(q[1].saturating_abs()))
        .max()
        .unwrap_or(0)
}

/// The two integer engines, with the conversions from and to the crate's i64 points.
trait Engine: OverlayInt + TryFrom<i64> + Into<i64> {
    /// The value clamped into this engine's range, so a coordinate the caller failed to reject becomes a far-away point
    /// instead of a panic in the middle of a boolean operation.
    fn saturating(v: i64) -> Self;
}
impl Engine for i32 {
    fn saturating(v: i64) -> Self {
        v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }
}
impl Engine for i64 {
    fn saturating(v: i64) -> Self {
        v
    }
}

/// The paths as engine points. A coordinate outside `I`'s range is clamped rather than asserted: every caller already
/// rejects a path whose magnitude reaches `LIMIT`, so the clamp never runs, and it keeps a mis-sized engine choice from
/// turning into a panic inside the geometry engine.
fn to_int<I: Engine>(paths: &[Path]) -> Vec<Vec<IntPoint<I>>> {
    paths
        .iter()
        .map(|p| {
            p.iter()
                .map(|q| IntPoint::new(I::saturating(q[0]), I::saturating(q[1])))
                .collect()
        })
        .collect()
}

/// Rings smaller than this (square units: 0.0001 mm², a square of 10 µm) are dropped from every result. An offset or a boolean
/// can leave slivers a fraction of a micrometre wide; no tool cuts them, and as a pass they are moves shorter than the G-code
/// resolution (two points 0.002 mm apart that print as one in inches).
const MIN_AREA: f64 = 100.0;

/// The engine's shapes (outer outline, then its holes) as one flat list of rings. Each ring starts at its lowest vertex (the
/// rightmost of those on a tie), so where a toolpath ring starts does not depend on the library's internal order.
fn from_shapes<I: Engine>(shapes: Vec<Vec<Vec<IntPoint<I>>>>) -> Vec<Path> {
    finish_shapes(raw_shapes(shapes))
}

/// The engine's shapes as the crate's points, as the engine gave them.
fn raw_shapes<I: Engine>(shapes: Vec<Vec<Vec<IntPoint<I>>>>) -> Vec<Vec<Path>> {
    shapes
        .into_iter()
        .map(|sh| {
            sh.into_iter()
                .map(|c| c.into_iter().map(|q| [q.x.into(), q.y.into()]).collect())
                .collect()
        })
        .collect()
}

/// [`raw_shapes`] as one flat list of rings, each from its canonical start, slivers left out.
fn finish_rings(rings: impl IntoIterator<Item = Path>) -> Vec<Path> {
    rings
        .into_iter()
        .filter(|c| c.len() > 2)
        .map(|mut p| {
            let first = (0..p.len())
                .min_by_key(|&i| (p[i][1], std::cmp::Reverse(p[i][0])))
                .unwrap_or(0);
            p.rotate_left(first);
            p
        })
        .filter(|p| area(p).abs() >= MIN_AREA)
        .collect()
}

fn finish_shapes(shapes: Vec<Vec<Path>>) -> Vec<Path> {
    finish_rings(shapes.into_iter().flatten())
}

/// Union with the even-odd rule (what decides which loops are holes).
pub fn simplify_even_odd(paths: &[Path]) -> Vec<Path> {
    if paths.is_empty() || max_abs(paths) >= LIMIT {
        return vec![];
    }
    fn run<I: Engine>(paths: &[Path]) -> Vec<Path> {
        from_shapes(to_int::<I>(paths).simplify(FillRule::EvenOdd, Default::default()))
    }
    if max_abs(paths) <= I32_LIMIT {
        run::<i32>(paths)
    } else {
        run::<i64>(paths)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoolKind {
    Union,
    Intersect,
    Difference,
    Xor,
}

/// Boolean combination of two sets of closed paths. Both sets must be properly oriented regions
/// (outer outlines counter-clockwise, holes clockwise, as `simplify_even_odd` returns them): they are filled with the non-zero rule.
pub fn boolean(kind: BoolKind, subject: &[Path], clip: &[Path]) -> Vec<Path> {
    finish_shapes(boolean_raw(kind, subject, clip))
}

/// A region keeps its outer ring and holes together for callers that filter by net area.
pub(crate) fn boolean_regions(kind: BoolKind, subject: &[Path], clip: &[Path]) -> Vec<Vec<Path>> {
    boolean_raw(kind, subject, clip)
        .into_iter()
        .filter_map(|rings| {
            let outer = rings.first()?;
            if outer.len() <= 2 || area(outer) < MIN_AREA {
                return None;
            }
            Some(finish_rings(rings))
        })
        .collect()
}

fn boolean_raw(kind: BoolKind, subject: &[Path], clip: &[Path]) -> Vec<Vec<Path>> {
    if subject.is_empty() && clip.is_empty() {
        return vec![];
    }
    let far = max_abs(subject).max(max_abs(clip));
    if far >= LIMIT {
        return vec![];
    }
    let rule = match kind {
        BoolKind::Union => OverlayRule::Union,
        BoolKind::Intersect => OverlayRule::Intersect,
        BoolKind::Difference => OverlayRule::Difference,
        BoolKind::Xor => OverlayRule::Xor,
    };
    fn run<I: Engine>(rule: OverlayRule, a: &[Path], b: &[Path]) -> Vec<Vec<Path>> {
        raw_shapes(
            Overlay::from_subj_and_clip(&to_int::<I>(a), &to_int::<I>(b))
                .overlay(rule, FillRule::NonZero),
        )
    }
    if far <= I32_LIMIT {
        run::<i32>(rule, subject, clip)
    } else {
        run::<i64>(rule, subject, clip)
    }
}

/// How outer corners of an offset are joined.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OffsetJoin {
    #[default]
    Round,
    Miter,
    Bevel,
}

/// Round-join offset of closed polygons (delta in integer units, negative = inward). The round joins are polygons whose
/// chords stay within `arc_tolerance` of the true arc.
///
/// Holes are told from outer outlines by their direction. A set given the other way round (an outline drawn clockwise) is
/// turned over first: the path that reaches lowest (then leftmost) is always an outer outline, so when it runs clockwise every
/// path is reversed.
pub fn offset(paths: &[Path], delta: f64, arc_tolerance: f64) -> Vec<Path> {
    offset_with(
        paths,
        delta,
        arc_tolerance,
        OffsetJoin::Round,
        true,
        finish_shapes,
    )
}

/// [`offset`] keeping the rings smaller than its sliver limit (a part a few micrometres across is still a part): what is left
/// of a region shrunk by `-delta` says whether the region was wider than that anywhere.
pub fn offset_keeping_specks(paths: &[Path], delta: f64, arc_tolerance: f64) -> Vec<Path> {
    offset_with(
        paths,
        delta,
        arc_tolerance,
        OffsetJoin::Round,
        true,
        |shapes| {
            shapes
                .into_iter()
                .flatten()
                .filter(|c| c.len() > 2)
                .collect()
        },
    )
}

/// Offset of closed polygons with the chosen outer-corner `join` (`Round`, `Miter`, or `Bevel`).
pub fn offset_with_join(
    paths: &[Path],
    delta: f64,
    arc_tolerance: f64,
    join: OffsetJoin,
) -> Vec<Path> {
    offset_with(paths, delta, arc_tolerance, join, true, finish_shapes)
}

pub(crate) fn valid_offset_delta(delta: f64) -> bool {
    delta.is_finite() && delta.abs() <= MAX_DELTA
}

/// [`offset_with_join`], with `split` false outlining every path in one call of the engine (what the split must equal), the
/// shapes put into rings by `finish`.
fn offset_with(
    paths: &[Path],
    delta: f64,
    arc_tolerance: f64,
    join_kind: OffsetJoin,
    split: bool,
    finish: fn(Vec<Vec<Path>>) -> Vec<Path>,
) -> Vec<Path> {
    if paths.is_empty()
        || !valid_offset_delta(delta)
        || !arc_tolerance.is_finite()
        || arc_tolerance <= 0.0
    {
        return vec![];
    }
    let far = max_abs(paths);
    if far >= LIMIT {
        return vec![];
    }
    let paths: Vec<Path> = paths.iter().filter(|p| p.len() > 2).cloned().collect();
    let Some(low) = paths
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.iter().map(move |q| (q[1], q[0], i)))
        .min()
        .map(|t| t.2)
    else {
        return vec![];
    };
    let paths: Vec<Path> = if area(&paths[low]) < 0.0 {
        paths
            .iter()
            .map(|p| p.iter().rev().copied().collect())
            .collect()
    } else {
        paths
    };
    let d = delta.round() as i64;
    let join = match join_kind {
        OffsetJoin::Round => IntLineJoin::Round(round(delta.abs(), arc_tolerance)),
        OffsetJoin::Miter => {
            // Standard 4x miter limit (~28.96° minimum interior angle): keeps 90°/60°/45°/30° corners sharp while
            // clipping extreme spikes.
            let min_angle =
                Angle::from_radians(2.0 * 0.25_f64.asin()).unwrap_or(Angle::from_bits(1 << 26));
            IntLineJoin::Miter(min_angle)
        }
        OffsetJoin::Bevel => IntLineJoin::Bevel,
    };
    fn run<I: Engine>(paths: &[Path], d: i64, join: IntLineJoin) -> Option<Vec<Vec<Path>>> {
        let style = IntOutlineStyle::new(I::try_from(d).ok()?).line_join(join);
        let p = to_int::<I>(paths);
        p.validate_outline(&style).ok()?;
        Some(raw_shapes(p.outline(&style).ok()?))
    }
    // Paths far enough apart that their outlines cannot meet are outlined on their own, in parallel, and the shapes put back in
    // the order the engine gives one call (by the lowest-leftmost point of each outer outline): the same result, on every core.
    // A pocket of a hundred holes outlines each ring dozens of times, and this was most of its time.
    let reach = if join_kind == OffsetJoin::Miter {
        d.saturating_abs().saturating_mul(4)
    } else {
        d.saturating_abs()
    };
    let grow = if d > 0 { reach } else { 0 }.saturating_add(4);
    let groups = clusters(&paths, grow);
    let all = |small: bool| -> Option<Vec<Vec<Path>>> {
        if !split || groups.len() < 4 {
            return if small {
                run::<i32>(&paths, d, join)
            } else {
                run::<i64>(&paths, d, join)
            };
        }
        use rayon::prelude::*;
        let per: Vec<Option<Vec<Vec<Path>>>> = groups
            .par_iter()
            .map(|g| {
                let part: Vec<Path> = g.iter().map(|&i| paths[i].clone()).collect();
                if small {
                    run::<i32>(&part, d, join)
                } else {
                    run::<i64>(&part, d, join)
                }
            })
            .collect();
        let mut shapes: Vec<Vec<Path>> = per
            .into_iter()
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
        shapes.sort_by_key(|sh| sh.first().and_then(|c| c.iter().min().copied()));
        Some(shapes)
    };
    let small = far.saturating_add(reach) <= I32_LIMIT;
    (if small { all(true) } else { None })
        .or_else(|| all(false))
        .map(finish)
        .unwrap_or_default()
}

/// Round joins and caps of radius `r` whose chords cover angles small enough that their middles stay within `arc_tolerance` of
/// the arc.
fn round(r: f64, arc_tolerance: f64) -> ArcOptions {
    let step = if arc_tolerance >= r {
        std::f64::consts::FRAC_PI_4
    } else {
        2.0 * (1.0 - arc_tolerance / r).acos()
    };
    let step = Angle::from_radians(step.clamp(
        ArcOptions::MIN_STEP.to_radians::<f64>(),
        ArcOptions::MAX_STEP.to_radians::<f64>(),
    ))
    .unwrap_or(ArcOptions::MAX_STEP);
    ArcOptions {
        max_step: step,
        ..Default::default()
    }
}

/// The region within `radius` (integer units) of any of the open polylines `lines`: their strokes, with round joins and
/// caps whose chords stay within `arc_tolerance` of the arc (inside it, so the region never claims more than the distance, but
/// for the rounding of its vertices to the unit), united. Empty for a radius under two units, or past the engine's range.
pub fn stroke(lines: &[Path], radius: f64, arc_tolerance: f64) -> Vec<Path> {
    stroke_with(lines, radius, arc_tolerance, true)
}

/// [`stroke`], the same rings, on the calling thread: for a caller that already runs side by side on every core.
pub(crate) fn stroke_serial(lines: &[Path], radius: f64, arc_tolerance: f64) -> Vec<Path> {
    stroke_with(lines, radius, arc_tolerance, false)
}

fn stroke_with(lines: &[Path], radius: f64, arc_tolerance: f64, parallel: bool) -> Vec<Path> {
    if lines.is_empty()
        || !(2.0..=MAX_DELTA).contains(&radius)
        || !(arc_tolerance.is_finite() && arc_tolerance > 0.0)
    {
        return vec![];
    }
    let far = max_abs(lines);
    if far >= LIMIT {
        return vec![];
    }
    // the engine strokes with radius ceil(width / 2): an even width rounded down keeps it within `radius`
    let width = 2 * radius.floor() as i64;
    let arc = round(radius.floor(), arc_tolerance);
    fn run<I: Engine>(lines: &[Path], width: i64, arc: ArcOptions) -> Option<Vec<Path>> {
        let style = IntStrokeStyle::new(I::try_from(width).ok()?)
            .line_join(IntLineJoin::Round(arc))
            .start_cap(IntLineCap::Round(arc))
            .end_cap(IntLineCap::Round(arc));
        let p = to_int::<I>(lines);
        p.validate_stroke(&style).ok()?;
        Some(from_shapes(p.stroke(&style, false).ok()?))
    }
    let one = |part: &[Path]| -> Vec<Path> {
        (if far.saturating_add(width) <= I32_LIMIT {
            run::<i32>(part, width, arc)
        } else {
            None
        })
        .or_else(|| run::<i64>(part, width, arc))
        .unwrap_or_default()
    };
    // lines whose strokes cannot meet are stroked apart, in parallel; the rings are put in one canonical order
    let groups = clusters(lines, width.saturating_add(4));
    if groups.len() < 2 {
        return one(lines);
    }
    let group = |g: &Vec<usize>| one(&g.iter().map(|&i| lines[i].clone()).collect::<Vec<_>>());
    let per: Vec<Vec<Path>> = if parallel {
        use rayon::prelude::*;
        groups.par_iter().map(group).collect()
    } else {
        groups.iter().map(group).collect()
    };
    let mut out: Vec<Path> = per.into_iter().flatten().collect();
    out.sort_by_key(|p| p.first().copied());
    out
}

/// The paths in groups that cannot touch each other once each is grown by `grow`: paths whose bounding boxes, grown by `grow`,
/// overlap (directly or through others) are in one group. Each group lists its paths in their order; the groups are in the order
/// of their first path.
fn clusters(paths: &[Path], grow: i64) -> Vec<Vec<usize>> {
    let boxes: Vec<[i64; 4]> = paths
        .iter()
        .map(|p| {
            let mut b = [i64::MAX, i64::MIN, i64::MAX, i64::MIN];
            for q in p {
                b = [
                    b[0].min(q[0]),
                    b[1].max(q[0]),
                    b[2].min(q[1]),
                    b[3].max(q[1]),
                ];
            }
            [
                b[0].saturating_sub(grow),
                b[1].saturating_add(grow),
                b[2].saturating_sub(grow),
                b[3].saturating_add(grow),
            ]
        })
        .collect();
    let mut parent: Vec<usize> = (0..paths.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    // sweep along x: each box meets the boxes still open at its left edge
    let mut order: Vec<usize> = (0..paths.len()).collect();
    order.sort_by_key(|&i| boxes[i][0]);
    let mut open: Vec<usize> = Vec::new();
    for &i in &order {
        open.retain(|&j| boxes[j][1] >= boxes[i][0]);
        for &j in &open {
            if boxes[j][2] <= boxes[i][3] && boxes[i][2] <= boxes[j][3] {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[a.max(b)] = a.min(b);
                }
            }
        }
        open.push(i);
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut slot: Vec<Option<usize>> = vec![None; paths.len()];
    for i in 0..paths.len() {
        let r = root(&mut parent, i);
        let g = *slot[r].get_or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(i);
    }
    groups
}

/// Thins closed paths with the Douglas-Peucker rule: every vertex that is dropped lies within `tol` of the line that replaces it,
/// measured against the original path (so errors do not add up along a smooth curve, as they do when each vertex is judged
/// against its current neighbours).
pub fn thin(paths: &[Path], tol: f64) -> Vec<Path> {
    paths
        .iter()
        .map(|p| thin_ring(p, tol))
        .filter(|p| p.len() > 2)
        .collect()
}

fn thin_ring(p: &Path, tol: f64) -> Path {
    let mut v: Path = Vec::with_capacity(p.len());
    for q in p {
        if v.last() != Some(q) {
            v.push(*q);
        }
    }
    if v.len() > 1 && v[0] == v[v.len() - 1] {
        v.pop();
    }
    let n = v.len();
    if n <= 3 {
        return v;
    }
    let dist = |a: [i64; 2], b: [i64; 2], q: [i64; 2]| -> f64 {
        let (dx, dy) = ((b[0] - a[0]) as f64, (b[1] - a[1]) as f64);
        let l2 = dx * dx + dy * dy;
        if l2 == 0.0 {
            return (((q[0] - a[0]) as f64).powi(2) + ((q[1] - a[1]) as f64).powi(2)).sqrt();
        }
        ((q[0] - a[0]) as f64 * dy - (q[1] - a[1]) as f64 * dx).abs() / l2.sqrt()
    };
    // split the ring at vertex 0 and the vertex farthest from it, then thin both halves
    let far = (1..n)
        .max_by_key(|&i| {
            let (dx, dy) = (v[i][0] - v[0][0], v[i][1] - v[0][1]);
            dx * dx + dy * dy
        })
        .unwrap_or(1);
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[far] = true;
    let mut stack = vec![(0usize, far), (far, n)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (v[a], v[b % n]);
        let mut worst = (0.0_f64, 0usize);
        for i in a + 1..b {
            let d = dist(pa, pb, v[i]);
            if d > worst.0 {
                worst = (d, i);
            }
        }
        if worst.0 > tol && worst.1 > 0 {
            keep[worst.1] = true;
            stack.push((a, worst.1));
            stack.push((worst.1, b));
        }
    }
    v.into_iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(q, _)| q)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Outlining groups of paths apart, in parallel, gives what one call gives, ring for ring and in the same order: scenes of
    /// circles, squares with holes and islands in the holes, shapes that overlap or nearly touch, drawn either way round, grown and
    /// shrunk by small and large amounts.
    #[test]
    fn outlining_apart_is_outlining_together() {
        let mut seed: u64 = 0x1234_5678_9abc_def1;
        let mut next = move |m: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % m
        };
        let circle = |cx: i64, cy: i64, r: i64, n: usize, ccw: bool| -> Path {
            let mut p: Path = (0..n)
                .map(|k| {
                    let a = k as f64 / n as f64 * std::f64::consts::TAU;
                    [
                        cx + (r as f64 * a.cos()) as i64,
                        cy + (r as f64 * a.sin()) as i64,
                    ]
                })
                .collect();
            if !ccw {
                p.reverse();
            }
            p
        };
        let square = |x: i64, y: i64, w: i64, ccw: bool| -> Path {
            let mut p = vec![[x, y], [x + w, y], [x + w, y + w], [x, y + w]];
            if !ccw {
                p.reverse();
            }
            p
        };
        let mut split_used = 0;
        for scene in 0..24 {
            let mut paths: Vec<Path> = Vec::new();
            for _ in 0..(6 + next(30)) {
                let (x, y) = (next(200_000) as i64 - 50_000, next(150_000) as i64);
                match next(4) {
                    0 => paths.push(circle(
                        x,
                        y,
                        2_000 + next(9_000) as i64,
                        24 + next(120) as usize,
                        next(2) == 0,
                    )),
                    1 => {
                        // a square with a hole and an island in the hole
                        let w = 12_000 + next(10_000) as i64;
                        paths.push(square(x, y, w, true));
                        paths.push(square(x + 2_000, y + 2_000, w - 4_000, false));
                        paths.push(circle(x + w / 2, y + w / 2, w / 2 - 4_000, 40, true));
                    }
                    2 => paths.push(square(x, y, 1_000 + next(15_000) as i64, next(2) == 0)),
                    _ => {
                        // two shapes that just touch or overlap
                        paths.push(square(x, y, 5_000, true));
                        paths.push(square(
                            x + 5_000 - next(3) as i64 * 500,
                            y + 1_000,
                            5_000,
                            true,
                        ));
                    }
                }
            }
            for delta in [-200.0, -1_500.0, -6_000.0, 150.0, 2_500.0, 9_000.0] {
                let together =
                    offset_with(&paths, delta, 10.0, OffsetJoin::Round, false, finish_shapes);
                let apart =
                    offset_with(&paths, delta, 10.0, OffsetJoin::Round, true, finish_shapes);
                assert_eq!(apart, together, "scene {scene}, delta {delta}");
                split_used += usize::from(clusters(&paths, (delta as i64).max(0) + 4).len() >= 4);
            }
        }
        assert!(
            split_used > 40,
            "the scenes are split often enough to test it: {split_used}"
        );
    }
    #[test]
    fn offset_join_styles_produce_sharp_bevel_and_round_corners() {
        let rect = vec![sq(0, 0, 20_000, 10_000)];
        let sharp = offset_with_join(&rect, 2_000.0, 10.0, OffsetJoin::Miter);
        assert_eq!(sharp.len(), 1);
        assert_eq!(sharp[0].len(), 4, "miter keeps a rectangle at 4 vertices");
        assert_eq!(
            sharp[0],
            vec![
                [22_000, -2_000],
                [22_000, 12_000],
                [-2_000, 12_000],
                [-2_000, -2_000]
            ]
        );

        let bevel = offset_with_join(&rect, 2_000.0, 10.0, OffsetJoin::Bevel);
        assert_eq!(bevel.len(), 1);
        assert_eq!(
            bevel[0].len(),
            8,
            "bevel cuts each of the 4 corners flat (8 vertices)"
        );

        let round = offset_with_join(&rect, 2_000.0, 10.0, OffsetJoin::Round);
        assert_eq!(round.len(), 1);
        assert!(round[0].len() > 8, "round inserts arc chords at corners");
    }
    fn sq(x0: i64, y0: i64, x1: i64, y1: i64) -> Path {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }
    #[test]
    fn thinning_a_curve_never_strays_more_than_the_tolerance() {
        // a circle of radius 40 mm with 4000 points, thinned to 0.02 mm: every chord stays within 0.02 of the circle
        let r = 40_000.0_f64;
        let ring: Path = (0..4000)
            .map(|i| {
                let a = i as f64 / 4000.0 * std::f64::consts::TAU;
                [(r * a.cos()).round() as i64, (r * a.sin()).round() as i64]
            })
            .collect();
        let out = thin(&[ring], 20.0);
        assert_eq!(out.len(), 1);
        assert!(out[0].len() > 40 && out[0].len() < 400, "{}", out[0].len());
        let p = &out[0];
        let mut worst = 0.0_f64;
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let m = [(a[0] + b[0]) as f64 / 2.0, (a[1] + b[1]) as f64 / 2.0];
            worst = worst.max(r - m[0].hypot(m[1]));
        }
        assert!(
            worst <= 20.0 + 2.0,
            "a chord is {worst} units inside the circle"
        );
        // corners and straight edges: a square stays four points
        let sq = vec![
            [0, 0],
            [5_000, 0],
            [10_000, 0],
            [10_000, 10_000],
            [0, 10_000],
        ];
        assert_eq!(thin(&[sq], 20.0)[0].len(), 4);
    }

    #[test]
    fn square_area_and_orientation() {
        let a = area(&sq(0, 0, 10_000, 10_000));
        assert!((a - 1e8).abs() < 1.0, "{a}");
    }
    #[test]
    fn inward_offset_shrinks() {
        let r = offset(&[sq(0, 0, 10_000, 10_000)], -1000.0, 10.0);
        assert_eq!(r.len(), 1);
        assert!((area(&r[0]).abs() - 64e6).abs() < 1e5, "{}", area(&r[0]));
    }
    #[test]
    fn even_odd_hole() {
        let r = simplify_even_odd(&[sq(0, 0, 10_000, 10_000), sq(3000, 3000, 6000, 6000)]);
        assert_eq!(r.len(), 2);
        let neg = r.iter().filter(|p| area(p) < 0.0).count();
        assert_eq!(neg, 1);
    }
    #[test]
    fn outward_round_offset_stays_within_the_arc_tolerance() {
        // a 10 mm square grown by 2 mm: the corners are quarter circles of radius 2 mm, every vertex on them within the
        // tolerance of the true arc and never outside it, and the area is the rounded square's (100 + 4·10·2 + π·2²)
        let r = offset(&[sq(0, 0, 10_000, 10_000)], 2000.0, 10.0);
        assert_eq!(r.len(), 1);
        assert!(area(&r[0]) > 0.0, "an outer outline runs counter-clockwise");
        let want = 1e8 + 4.0 * 10_000.0 * 2000.0 + std::f64::consts::PI * 4e6;
        assert!(
            (area(&r[0]) - want).abs() < want * 0.001,
            "{} vs {want}",
            area(&r[0])
        );
        for q in &r[0] {
            let (cx, cy) = (q[0].clamp(0, 10_000), q[1].clamp(0, 10_000));
            let d = ((q[0] - cx) as f64).hypot((q[1] - cy) as f64);
            assert!(
                (2000.0 - 10.0 - 2.0..=2000.0 + 2.0).contains(&d),
                "{q:?} is {d} from the square"
            );
        }
    }
    #[test]
    fn a_clockwise_outline_offsets_like_a_counter_clockwise_one() {
        let mut cw = sq(0, 0, 10_000, 10_000);
        cw.reverse();
        let (a, b) = (
            offset(&[cw], -1000.0, 10.0),
            offset(&[sq(0, 0, 10_000, 10_000)], -1000.0, 10.0),
        );
        assert_eq!(a.len(), 1);
        assert!((area(&a[0]) - area(&b[0])).abs() < 1.0);
        // with a hole: the outline clockwise and the hole counter-clockwise is the same region turned over
        let (mut o, mut h) = (sq(0, 0, 10_000, 10_000), sq(4000, 4000, 6000, 6000));
        o.reverse();
        let r = offset(&[o, h.clone()], -500.0, 10.0);
        h.reverse();
        let s = offset(&[sq(0, 0, 10_000, 10_000), h], -500.0, 10.0);
        let net = |v: &[Path]| v.iter().map(|p| area(p)).sum::<f64>();
        assert_eq!(r.len(), 2);
        assert!(
            (net(&r) - net(&s)).abs() < 1.0,
            "{} vs {}",
            net(&r),
            net(&s)
        );
    }
    #[test]
    fn a_serial_stroke_gives_the_same_rings() {
        let lines: Vec<Path> = (0..6)
            .map(|k| vec![[k * 5000, 0], [k * 5000 + 900, 700], [k * 5000, 3000]])
            .chain(std::iter::once(vec![[0, 2900], [6000, 2900]]))
            .collect();
        let rings = stroke(&lines, 120.0, 1.0);
        assert!(rings.len() > 2);
        assert_eq!(rings, stroke_serial(&lines, 120.0, 1.0));
    }

    #[test]
    fn rings_start_at_their_lowest_vertex_and_slivers_are_dropped() {
        let r = offset(&[sq(0, 0, 10_000, 10_000)], -1000.0, 10.0);
        assert_eq!(r[0][0], [9_000, 1_000], "lowest, then rightmost");
        // a sliver triangle 0.1 mm long and well under a micrometre wide is no region
        assert!(simplify_even_odd(&[vec![[0, 0], [100, 0], [50, 1]]]).is_empty());
    }
    #[test]
    fn booleans_of_two_squares() {
        let (a, b) = (
            vec![sq(0, 0, 10_000, 10_000)],
            vec![sq(5_000, 5_000, 15_000, 15_000)],
        );
        let net = |v: Vec<Path>| v.iter().map(|p| area(p)).sum::<f64>() / 1e6;
        assert!((net(boolean(BoolKind::Union, &a, &b)) - 175.0).abs() < 1e-6);
        assert!((net(boolean(BoolKind::Intersect, &a, &b)) - 25.0).abs() < 1e-6);
        assert!((net(boolean(BoolKind::Difference, &a, &b)) - 75.0).abs() < 1e-6);
        assert!((net(boolean(BoolKind::Xor, &a, &b)) - 150.0).abs() < 1e-6);
        // the same far beyond the 32-bit engine's range
        let far = 1_000_000_000_000_i64;
        let (fa, fb) = (
            vec![sq(far, far, far + 10_000, far + 10_000)],
            vec![sq(far + 5_000, far + 5_000, far + 15_000, far + 15_000)],
        );
        assert!((net(boolean(BoolKind::Intersect, &fa, &fb)) - 25.0).abs() < 1e-6);
        assert!((area(&offset(&fa, -1000.0, 10.0)[0]) / 1e6 - 64.0).abs() < 0.1);
    }

    #[test]
    fn a_stroke_stays_within_its_radius_of_the_lines() {
        // a 10 mm line stroked 1 mm each side: round caps within the tolerance inside the circle (a vertex rounded to the unit
        // may stand up to half a diagonal of a unit outside), the area a stadium's
        let line = vec![vec![[0, 0], [10_000, 0]]];
        let r = stroke(&line, 1000.0, 1.0);
        assert_eq!(r.len(), 1);
        let want = 2.0 * 1000.0 * 10_000.0 + std::f64::consts::PI * 1e6;
        assert!((area(&r[0]) - want).abs() < want * 0.001, "{}", area(&r[0]));
        for q in &r[0] {
            let d = ((q[0] - q[0].clamp(0, 10_000)) as f64).hypot(q[1] as f64);
            assert!(
                (1000.0 - 1.0 - 1.0..=1000.0 + 0.71).contains(&d),
                "{q:?} is {d} from the line"
            );
        }
        // an odd radius is rounded down, so the region never claims more than the distance
        let odd = stroke(&line, 1000.7, 1.0);
        assert!(odd[0].iter().all(|q| q[1].abs() <= 1000));
        assert_eq!(odd, r);
        // lines far apart are stroked apart, in parallel, and give what one stroke of all of them gives
        let lines: Vec<Path> = (0..6)
            .map(|i| vec![[0, i * 50_000], [10_000, i * 50_000 + 3000]])
            .collect();
        let apart = stroke(&lines, 1000.0, 1.0);
        assert_eq!(apart.len(), 6);
        for (i, l) in lines.iter().enumerate() {
            let one = stroke(std::slice::from_ref(l), 1000.0, 1.0);
            assert!(apart.contains(&one[0]), "line {i}");
        }
        // nothing for a radius under two units, an empty list or a bad tolerance
        assert!(stroke(&line, 1.5, 1.0).is_empty());
        assert!(stroke(&[], 1000.0, 1.0).is_empty());
        assert!(stroke(&line, 1000.0, f64::NAN).is_empty());
    }
    #[test]
    fn offsetting_keeping_specks_keeps_the_parts_offset_drops() {
        // a 0.028 mm square shrunk by 0.01 mm leaves a 0.008 mm square, under the sliver limit of `offset`
        let tiny = vec![sq(0, 0, 28, 28)];
        assert!(offset(&tiny, -10.0, 1.0).is_empty());
        let kept = offset_keeping_specks(&tiny, -10.0, 1.0);
        assert_eq!(kept.len(), 1);
        assert!((area(&kept[0]) - 64.0).abs() < 1.0, "{}", area(&kept[0]));
        // a part narrower than twice the shrink leaves nothing either way
        assert!(offset_keeping_specks(&[sq(0, 0, 10_000, 18)], -10.0, 1.0).is_empty());
        // otherwise the same rings as `offset`
        let big = vec![sq(0, 0, 10_000, 10_000), sq(3000, 3000, 6000, 6000)];
        assert_eq!(
            offset_keeping_specks(&big, -500.0, 10.0).len(),
            offset(&big, -500.0, 10.0).len()
        );
    }

    /// `to_int` used to assert that every coordinate fit the engine, which made a caller that failed to reject an
    /// out-of-range path panic inside the geometry engine. It clamps instead, so the conversion is total.
    #[test]
    fn to_int_clamps_instead_of_panicking() {
        let huge = vec![vec![[i64::MAX, i64::MIN], [0, 0]]];
        let as_i32 = to_int::<i32>(&huge);
        assert_eq!(as_i32[0][0].x, i32::MAX);
        assert_eq!(as_i32[0][0].y, i32::MIN);
        assert_eq!(as_i32[0][1].x, 0);
        let as_i64 = to_int::<i64>(&huge);
        assert_eq!(as_i64[0][0].x, i64::MAX);
        assert_eq!(as_i64[0][0].y, i64::MIN);
    }
}
