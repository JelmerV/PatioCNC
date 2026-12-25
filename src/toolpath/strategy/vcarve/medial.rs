//! Segment Voronoi skeleton for sharp cones. A maximal inscribed circle sets
//! the depth of the cone that reproduces the slope between its axis and rim.
use super::{components, Cancel, GenError, ToolGeo};
use crate::clip::Path;
use crate::toolpath::geom::S;
use boostvoronoi::prelude::*;

pub(super) type CutPath = Vec<[f64; 3]>;
type Point = [f64; 2];
type Segment = [Point; 2];

/// How far the cone keeps from the walls of a region of legacy points (mm): allows for coordinate and depth rounding in metric
/// and imperial posts. A region read from native curves keeps only its reading's bound (`native::region`).
pub(super) const MARGIN: f64 = 0.006;
const CHORD_TOLERANCE: f64 = 0.015;
// Explicit resource budgets preventing runaway memory/CPU on hostile or degenerate input.
const MAX_EDGE_SAMPLES: usize = 4_096;
const MAX_GRAPH_NODES: usize = 100_000;
const MAX_GRAPH_EDGES: usize = 200_000;
const MAX_GRAPH_SAMPLES: usize = 1_000_000;

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn mix(a: Point, b: Point, t: f64) -> Point {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}
fn mm(a: [i64; 2]) -> Point {
    a.map(|v| v as f64 / S)
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: Point,
    hi: Point,
}

impl Bounds {
    fn segment([a, b]: Segment, padding: f64) -> Self {
        Self {
            lo: [a[0].min(b[0]) - padding, a[1].min(b[1]) - padding],
            hi: [a[0].max(b[0]) + padding, a[1].max(b[1]) + padding],
        }
    }

    fn overlaps(self, other: Self) -> bool {
        (0..2).all(|i| self.hi[i] >= other.lo[i] && self.lo[i] <= other.hi[i])
    }

    fn distance_squared(self, p: Point) -> f64 {
        (0..2)
            .map(|i| (self.lo[i] - p[i]).max(p[i] - self.hi[i]).max(0.0).powi(2))
            .sum()
    }
}

/// A bounding volume hierarchy keeps clearance checks local in dense designs.
#[derive(Clone)]
struct WallTree {
    bounds: Bounds,
    children: Option<Box<[WallTree; 2]>>,
}

impl WallTree {
    fn build(segments: &mut [Segment]) -> Self {
        let mut bounds = Bounds {
            lo: [f64::INFINITY; 2],
            hi: [f64::NEG_INFINITY; 2],
        };
        for &segment in segments.iter() {
            let b = Bounds::segment(segment, 0.0);
            for i in 0..2 {
                bounds.lo[i] = bounds.lo[i].min(b.lo[i]);
                bounds.hi[i] = bounds.hi[i].max(b.hi[i]);
            }
        }
        let children = if segments.len() > 8 {
            let i = usize::from(bounds.hi[1] - bounds.lo[1] > bounds.hi[0] - bounds.lo[0]);
            let middle = segments.len() / 2;
            segments.select_nth_unstable_by(middle, |a, b| {
                (a[0][i] + a[1][i]).total_cmp(&(b[0][i] + b[1][i]))
            });
            let (left, right) = segments.split_at_mut(middle);
            Some(Box::new([Self::build(left), Self::build(right)]))
        } else {
            None
        };
        Self { bounds, children }
    }

    fn all(
        &self,
        segments: &[Segment],
        query: Bounds,
        check: &mut impl FnMut(Segment) -> bool,
    ) -> bool {
        if !self.bounds.overlaps(query) {
            return true;
        }
        if let Some(children) = &self.children {
            let (left, right) = segments.split_at(segments.len() / 2);
            children[0].all(left, query, check) && children[1].all(right, query, check)
        } else {
            segments.iter().copied().all(check)
        }
    }

    fn nearest(&self, segments: &[Segment], p: Point, best: &mut (f64, Point)) {
        if self.bounds.distance_squared(p) >= best.0 {
            return;
        }
        if let Some(children) = &self.children {
            let (left, right) = segments.split_at(segments.len() / 2);
            let ranges = [left, right];
            let i = usize::from(
                children[1].bounds.distance_squared(p) < children[0].bounds.distance_squared(p),
            );
            children[i].nearest(ranges[i], p, best);
            children[1 - i].nearest(ranges[1 - i], p, best);
        } else {
            for &[a, b] in segments {
                let axis = sub(b, a);
                let u = (dot(sub(p, a), axis) / dot(axis, axis)).clamp(0.0, 1.0);
                let closest = mix(a, b, u);
                let delta = sub(p, closest);
                let squared = dot(delta, delta);
                if squared < best.0 {
                    *best = (squared, closest);
                }
            }
        }
    }
}

#[derive(Clone)]
pub(in crate::toolpath::strategy) struct Boundary {
    walls: Vec<Segment>,
    tree: WallTree,
    /// How far the cone keeps from the walls (mm): [`MARGIN`] unless [`Boundary::with_margin`] says otherwise.
    margin: f64,
}

impl Boundary {
    pub(in crate::toolpath::strategy) fn new(region: &[Path]) -> Self {
        let mut walls: Vec<_> = region
            .iter()
            .flat_map(|p| p.iter().zip(p.iter().cycle().skip(1)))
            .filter(|(a, b)| a != b)
            .map(|(&a, &b)| [mm(a), mm(b)])
            .collect();
        let tree = WallTree::build(&mut walls);
        Self {
            walls,
            tree,
            margin: MARGIN,
        }
    }

    /// The same walls, with the cone kept `margin` (mm) from them.
    pub(super) fn with_margin(mut self, margin: f64) -> Self {
        self.margin = margin;
        self
    }

    pub(in crate::toolpath::strategy) fn clearance(&self, p: Point) -> f64 {
        self.nearest(p).0.sqrt()
    }

    fn nearest(&self, p: Point) -> (f64, Point) {
        let mut best = (f64::INFINITY, p);
        self.tree.nearest(&self.walls, p, &mut best);
        best
    }

    pub(in crate::toolpath::strategy) fn contains(&self, [x, y]: Point) -> bool {
        let query = Bounds {
            lo: [x, y],
            hi: [f64::INFINITY, y],
        };
        let mut inside = false;
        self.tree
            .all(&self.walls, query, &mut |[[ax, ay], [bx, by]]| {
                if (ay > y) != (by > y) && x < ax + (bx - ax) * (y - ay) / (by - ay) {
                    inside = !inside;
                }
                true
            });
        inside
    }

    /// Rejects components that cannot contain the floor's inset disk before
    /// computing an offset. Signed clearance can grow by at most the distance
    /// from a tile's center. Tiles near the tolerance still get a real offset.
    pub(super) fn may_fit_disk(&self, radius: f64, cancel: &Cancel) -> Result<bool, GenError> {
        let radius = (radius - 0.02).max(0.0);
        let mut tiles = vec![self.tree.bounds];
        while let Some(tile) = tiles.pop() {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let center = mix(tile.lo, tile.hi, 0.5);
            let half = sub(tile.hi, center);
            let clearance = self.clearance(center);
            let signed = if self.contains(center) {
                clearance
            } else {
                -clearance
            };
            if signed + half[0].hypot(half[1]) <= radius {
                continue;
            }
            if signed >= radius || half[0].max(half[1]) <= 0.04 {
                return Ok(true);
            }
            let i = usize::from(half[1] > half[0]);
            let (mut lower, mut upper) = (tile, tile);
            lower.hi[i] = center[i];
            upper.lo[i] = center[i];
            tiles.push(upper);
            tiles.push(lower);
        }
        Ok(false)
    }

    /// During a linear move a sharp cone sweeps disks with linearly changing
    /// radii. Against each wall segment, split at the two projection endpoints.
    /// On each interval, squared distance to the wall minus squared radius is
    /// quadratic. Checking its minimum covers the entire move, including holes.
    fn safe(&self, a: Point, b: Point, ra: f64, rb: f64) -> bool {
        let moving = sub(b, a);
        let dr = rb - ra;
        let bounds = Bounds::segment([a, b], ra.max(rb));
        self.tree.all(&self.walls, bounds, &mut |[p, q]| {
            if !bounds.overlaps(Bounds::segment([p, q], 0.0)) {
                return true;
            }
            let wall = sub(q, p);
            let norm = dot(wall, wall);
            let u0 = dot(sub(a, p), wall) / norm;
            let du = dot(moving, wall) / norm;
            let mut limits = [0.0, 1.0, 1.0, 1.0];
            if du != 0.0 {
                limits[2] = (-u0 / du).clamp(0.0, 1.0);
                limits[3] = ((1.0 - u0) / du).clamp(0.0, 1.0);
                limits.sort_by(f64::total_cmp);
            }
            limits.windows(2).all(|t| {
                let u = u0 + du * ((t[0] + t[1]) / 2.0);
                let (base, rate) = if u <= 0.0 {
                    (sub(a, p), moving)
                } else if u >= 1.0 {
                    (sub(a, q), moving)
                } else {
                    (sub(a, mix(p, q, u0)), sub(moving, mix([0.0; 2], wall, du)))
                };
                let qa = dot(rate, rate) - dr * dr;
                let qb = dot(base, rate) - ra * dr;
                let value = |s: f64| {
                    let d = [base[0] + rate[0] * s, base[1] + rate[1] * s];
                    dot(d, d) - (ra + dr * s).powi(2)
                };
                value(t[0]) >= -1e-10
                    && value(t[1]) >= -1e-10
                    && (qa <= 0.0 || value((-qb / qa).clamp(t[0], t[1])) >= -1e-10)
            })
        })
    }

    pub(super) fn bytes(&self) -> usize {
        self.walls.len() * (std::mem::size_of::<Segment>() + std::mem::size_of::<WallTree>())
    }

    /// The fallback uses a constant radius for an entire contour. For
    /// nonlinear profiles, linearly interpolating Z would not interpolate the
    /// surface radius, so only the sharp cone uses variable Z.
    pub(super) fn constant_path(
        &self,
        points: &[Point],
        geo: &ToolGeo,
        depth: f64,
    ) -> Option<CutPath> {
        let fits = |r| points.windows(2).all(|p| self.permits_flat(p[0], p[1], r));
        let mut radius = geo.r_at(depth);
        if !fits(radius) {
            let mut lo = 0.0;
            let mut hi = radius;
            for _ in 0..15 {
                let mid = (lo + hi) / 2.0;
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            radius = lo;
        }
        let z = -geo.rise(radius).min(depth);
        (z < 0.0).then(|| points.iter().map(|&[x, y]| [x, y, z]).collect())
    }

    pub(super) fn permits_flat(&self, a: Point, b: Point, radius: f64) -> bool {
        self.safe(a, b, radius + self.margin, radius + self.margin)
    }

    /// Validates a linearly varying sharp-cone move whose endpoint radii already include the margin.
    pub(super) fn permits_cone(&self, a: Point, b: Point, ra: f64, rb: f64) -> bool {
        self.safe(a, b, ra, rb)
    }

    pub(super) fn floor_path(
        &self,
        pts: &[Point],
        geo: &ToolGeo,
        depth: f64,
        cancel: &Cancel,
    ) -> Result<Option<CutPath>, GenError> {
        let radius = geo.r_at(depth);
        let samples = Sampling {
            boundary: self,
            max_radius: radius,
        };
        let Some(&first) = pts.first() else {
            return Ok(None);
        };
        let mut path = vec![samples.point(first)];
        for pair in pts.windows(2) {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let curve = Curve {
                a: pair[0],
                b: pair[1],
                parabola: None,
            };
            if !samples.append(&curve, 0.0, 1.0, 0, &mut path, cancel)? {
                return Ok(None);
            }
        }
        Ok(Some(to_depths(path, geo)))
    }
}

/// One edge of a medial axis: a straight line from `a` to `b`, or the arc of a parabola between them.
pub(in crate::toolpath::strategy) struct Curve {
    pub(in crate::toolpath::strategy) a: Point,
    pub(in crate::toolpath::strategy) b: Point,
    // Focus and directrix, expressed in world coordinates.
    parabola: Option<(Point, Segment)>,
}

impl Curve {
    /// The point at `t` of the way from `a` (0) to `b` (1), by its share of the chord.
    pub(in crate::toolpath::strategy) fn at(&self, t: f64) -> Point {
        if t == 0.0 {
            return self.a;
        }
        if t == 1.0 {
            return self.b;
        }
        let p = mix(self.a, self.b, t);
        let Some((focus, [start, end])) = self.parabola else {
            return p;
        };
        let axis = sub(end, start);
        let len = dot(axis, axis).sqrt();
        let along = [axis[0] / len, axis[1] / len];
        let normal = [-along[1], along[0]];
        let x = dot(sub(p, start), along);
        let fx = dot(sub(focus, start), along);
        let fy = dot(sub(focus, start), normal);
        if fy.abs() < 1e-12 {
            return p;
        }
        let y = ((x - fx).powi(2) + fy * fy) / (2.0 * fy);
        [
            start[0] + along[0] * x + normal[0] * y,
            start[1] + along[1] * x + normal[1] * y,
        ]
    }
}

// Samples store radii until all swept moves have been checked.
struct Sampling<'a> {
    boundary: &'a Boundary,
    max_radius: f64,
}

impl Sampling<'_> {
    fn point(&self, p: Point) -> [f64; 3] {
        let radius = (self.boundary.clearance(p) - self.boundary.margin)
            .max(0.0)
            .min(self.max_radius);
        [p[0], p[1], radius]
    }

    fn append(
        &self,
        curve: &Curve,
        lo: f64,
        hi: f64,
        level: u32,
        out: &mut CutPath,
        cancel: &Cancel,
    ) -> Result<bool, GenError> {
        if out.len() >= MAX_EDGE_SAMPLES {
            return Ok(false);
        }
        if out.len().is_multiple_of(128) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let a = curve.at(lo);
        let b = curve.at(hi);
        let mid = (lo + hi) / 2.0;
        let m = curve.at(mid);
        let chord = sub(m, mix(a, b, 0.5));
        let ra = out.last().map_or_else(|| self.point(a)[2], |p| p[2]);
        let end = self.point(b);
        let rm = self.point(m)[2];
        if dot(chord, chord) <= CHORD_TOLERANCE.powi(2)
            && rm - (ra + end[2]) / 2.0 <= CHORD_TOLERANCE
            && self.boundary.safe(a, b, ra, end[2])
        {
            out.push(end);
            return Ok(true);
        }
        if level >= 20 {
            return Ok(false);
        }
        if !self.append(curve, lo, mid, level + 1, out, cancel)? {
            return Ok(false);
        }
        self.append(curve, mid, hi, level + 1, out, cancel)
    }
}

fn xy(p: [f64; 3]) -> Point {
    [p[0], p[1]]
}

fn covered_by_disk(path: &[[f64; 3]], center: Point, radius: f64) -> bool {
    path.iter().all(|&p| {
        let delta = sub(xy(p), center);
        dot(delta, delta).sqrt() + p[2] <= radius
    })
}

/// Drop a chord if the capped floor already cuts its envelope. In the floor
/// the cap applies everywhere: the floor passes (its perimeter, its rings and
/// the passes along its slivers, `sliver.rs`) hold every point of it to the
/// floor's cusp. Outside it, verify both endpoint disks against
/// the same floor-perimeter disk, which also proves coverage in between.
fn covered_by_floor(
    a: [f64; 3],
    b: [f64; 3],
    floor: &Boundary,
    sampling: &Sampling<'_>,
    tolerance: f64,
) -> bool {
    let radius = sampling.max_radius;
    let threshold = (radius - sampling.boundary.margin).max(0.0);
    let [mut a, mut b] = [a, b];
    let a_in = a[2] >= threshold && floor.contains(xy(a));
    let b_in = b[2] >= threshold && floor.contains(xy(b));
    if a_in && b_in {
        return sampling.boundary.safe(xy(a), xy(b), threshold, threshold);
    }
    if a_in || b_in {
        if a_in {
            std::mem::swap(&mut a, &mut b);
        }
        let mut lo = 0.0;
        let mut hi = 1.0;
        for _ in 0..15 {
            let t = (lo + hi) / 2.0;
            if floor.contains(mix(xy(a), xy(b), t)) {
                hi = t;
            } else {
                lo = t;
            }
        }
        let p = mix(xy(a), xy(b), hi);
        if !sampling.boundary.safe(p, xy(b), threshold, threshold) {
            return false;
        }
        b = [p[0], p[1], a[2] + hi * (b[2] - a[2])];
    }
    let (_, witness) = floor.nearest(mix(xy(a), xy(b), 0.5));
    if !sampling.boundary.contains(witness) {
        return false;
    }
    let reach = sampling.point(witness)[2] + tolerance;
    covered_by_disk(&[a, b], witness, reach)
}

fn to_depths(mut path: CutPath, geo: &ToolGeo) -> CutPath {
    for point in &mut path {
        point[2] = -geo.rise(point[2]);
    }
    path
}

pub(super) fn graphs(
    region: &[Path],
    floor_paths: &[Path],
    geo: &ToolGeo,
    depth: f64,
    keep_floor_connections: bool,
    margin: f64,
    cancel: &Cancel,
) -> Result<Option<Vec<super::graph::MedialGraph>>, GenError> {
    let floor = Boundary::new(floor_paths);
    // Boolean regions list each exterior followed by its holes. Disconnected
    // exteriors cannot supply a closer wall inside another component.
    // Separate sweeps also bound time spent in the non-interruptible builder,
    // and run side by side (the letters of a text); the results keep the region's order.
    use rayon::prelude::*;
    let parts: Vec<&[Path]> = components(region).collect();
    let made: Vec<_> = parts
        .par_iter()
        .map(|component| {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            component_graph(
                component,
                &floor,
                geo,
                depth,
                keep_floor_connections,
                margin,
                cancel,
            )
        })
        .collect();
    let mut out = Vec::new();
    for graph in made {
        let Some(graph) = graph? else {
            return Ok(None);
        };
        if !graph.edges.is_empty() {
            out.push(graph);
        }
    }
    Ok((!out.is_empty() || !floor_paths.is_empty()).then_some(out))
}

/// The edges of the Voronoi diagram of the walls of `region` that can belong to a medial axis (each once, those between a wall
/// and its own end left out), with the diagram's vertices they join and how many vertices it has. `None`: no walls, or the
/// diagram could not be built.
#[allow(clippy::type_complexity)] // one list of (vertex, vertex, curve), read in one place each by V-carve and Inlay
pub(in crate::toolpath::strategy) fn voronoi_curves(
    region: &[Path],
    cancel: &Cancel,
) -> Result<Option<(usize, Vec<(usize, usize, Curve)>)>, GenError> {
    let sites: Vec<[i64; 4]> = region
        .iter()
        .flat_map(|p| p.iter().zip(p.iter().cycle().skip(1)))
        .filter(|(a, b)| a != b)
        .map(|(a, b)| [a[0], a[1], b[0], b[1]])
        .collect();
    if sites.is_empty() {
        return Ok(None);
    }
    let result = Builder::<i64>::default()
        .with_segments(sites.iter())
        .and_then(|b| b.build());
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    let Ok(diagram) = result else { return Ok(None) };
    let mut curves = Vec::new();
    for edge in diagram.edges() {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if !edge.is_primary() {
            continue;
        }
        let Ok(twin) = edge.twin() else {
            return Ok(None);
        };
        if edge.id().usize() >= twin.usize() {
            continue;
        }
        let (Some(a), Ok(Some(b))) = (edge.vertex0(), diagram.edge_get_vertex1(edge.id())) else {
            continue;
        };
        let (Ok(va), Ok(vb)) = (diagram.vertex(a), diagram.vertex(b)) else {
            return Ok(None);
        };
        let mut curve = Curve {
            a: [va.x() / S, va.y() / S],
            b: [vb.x() / S, vb.y() / S],
            parabola: None,
        };
        if edge.is_curved() {
            let (Ok(c0), Ok(c1)) = (
                edge.cell().and_then(|c| diagram.cell(c)),
                diagram.edge_get_cell(twin).and_then(|c| diagram.cell(c)),
            ) else {
                return Ok(None);
            };
            let (point, line) = if c0.contains_point() {
                (c0, c1)
            } else {
                (c1, c0)
            };
            let [ax, ay, bx, by] = sites[point.source_index().usize()];
            let focus = if point.contains_segment_startpoint() {
                mm([ax, ay])
            } else {
                mm([bx, by])
            };
            let [ax, ay, bx, by] = sites[line.source_index().usize()];
            curve.parabola = Some((focus, [mm([ax, ay]), mm([bx, by])]));
        }
        curves.push((a.usize(), b.usize(), curve));
    }
    Ok(Some((diagram.vertices().len(), curves)))
}

fn component_graph(
    region: &[Path],
    floor: &Boundary,
    geo: &ToolGeo,
    depth: f64,
    keep_floor_connections: bool,
    margin: f64,
    cancel: &Cancel,
) -> Result<Option<super::graph::MedialGraph>, GenError> {
    use super::graph::{AxisEdge, AxisNode, AxisSample, MedialGraph};

    let Some((v_len, curves)) = voronoi_curves(region, cancel)? else {
        return Ok(None);
    };
    let boundary = Boundary::new(region).with_margin(margin);
    let sampling = Sampling {
        boundary: &boundary,
        max_radius: geo.r_at(depth),
    };
    let tolerance = 0.045 * geo.tn;
    if v_len > MAX_GRAPH_NODES {
        return Ok(None);
    }
    let mut degrees = vec![0; v_len];
    let mut candidates = Vec::new();
    let mut total_samples = 0usize;
    for (a, b, curve) in curves {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let m = curve.at(0.5);
        // An internal Voronoi edge cannot cross an input segment. The midpoint
        // distinguishes interior branches from branches in islands or outside.
        if !boundary.contains(m) {
            continue;
        }
        let mut path = vec![sampling.point(curve.a)];
        if !sampling.append(&curve, 0.0, 1.0, 0, &mut path, cancel)? {
            return Ok(None);
        }
        if path.iter().all(|p| p[2] == 0.0) {
            continue;
        }
        total_samples += path.len();
        if candidates.len() >= MAX_GRAPH_EDGES || total_samples > MAX_GRAPH_SAMPLES {
            return Ok(None);
        }
        degrees[a] += 1;
        degrees[b] += 1;
        candidates.push((a, b, path));
    }

    let mut remap = vec![usize::MAX; v_len];
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut optional_floor_transit: Vec<(usize, usize, CutPath)> = Vec::new();
    let mut remaining = degrees.clone();
    for (a, b, path) in candidates {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        // Near-collinear vertices on imported curves generate short-lived
        // branches. The cutter at their junction often already cuts the
        // entire branch to within tolerance. Leave real corner cuts intact.
        let leaf_junction = match (degrees[a], degrees[b]) {
            (1, b_degree) if b_degree > 1 && remaining[b] > 1 => path.last(),
            (a_degree, 1) if a_degree > 1 && remaining[a] > 1 => path.first(),
            _ => None,
        };
        let covered_by_neighbor =
            leaf_junction.is_some_and(|&p| covered_by_disk(&path, xy(p), p[2] + tolerance));
        // Preserve the centerline through a capped floor between branches.
        // Dropping it would split one variable-depth route into separate cuts.
        let covered_by_floor = !floor.walls.is_empty()
            && (!keep_floor_connections || degrees[a] == 1 || degrees[b] == 1)
            && path
                .windows(2)
                .all(|p| covered_by_floor(p[0], p[1], floor, &sampling, tolerance));
        if covered_by_neighbor {
            remaining[a] -= 1;
            remaining[b] -= 1;
            continue;
        }
        if covered_by_floor {
            remaining[a] -= 1;
            remaining[b] -= 1;
            // Retain non-leaf floor-covered edges as optional transit candidates (never forced
            // cuts) if both endpoints remain active in the required engraving graph.
            if degrees[a] > 1 && degrees[b] > 1 {
                optional_floor_transit.push((a, b, path));
            }
            continue;
        }
        let mut map_vertex = |v: usize, xy_mm: [f64; 2]| -> usize {
            if remap[v] == usize::MAX {
                remap[v] = nodes.len();
                nodes.push(AxisNode { xy_mm });
            }
            remap[v]
        };
        let from = map_vertex(a, xy(path[0]));
        let to = map_vertex(b, xy(*path.last().unwrap()));
        let samples: Vec<AxisSample> = path
            .iter()
            .map(|&p| AxisSample {
                xy_mm: [p[0], p[1]],
                clearance_mm: p[2],
            })
            .collect();
        let depths_mm: Vec<f64> = path.iter().map(|p| geo.rise(p[2])).collect();
        edges.push(AxisEdge {
            from,
            to,
            samples,
            depths_mm,
            required_finish: true,
        });
    }

    // Attach optional transit edges whose endpoints both belong to active required vertices.
    for (a, b, path) in optional_floor_transit {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let (from, to) = (remap[a], remap[b]);
        if from == usize::MAX || to == usize::MAX {
            continue;
        }
        let samples: Vec<AxisSample> = path
            .iter()
            .map(|&p| AxisSample {
                xy_mm: [p[0], p[1]],
                clearance_mm: p[2],
            })
            .collect();
        let depths_mm: Vec<f64> = path.iter().map(|p| geo.rise(p[2])).collect();
        edges.push(AxisEdge {
            from,
            to,
            samples,
            depths_mm,
            required_finish: false,
        });
    }

    let graph = MedialGraph { nodes, edges };
    if !graph.validate() {
        return Ok(None);
    }
    Ok(Some(graph))
}
