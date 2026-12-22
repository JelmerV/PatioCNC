//! Preserved medial-axis graph seam, depth-restricted roughing subgraphs, and
//! iterative topology-aware traversal optimization (Phase 3 + Stage A stabilization).
//!
//! Private seam for V-carve geometry:
//! retains finite nodes, sampled edges, clearances, target depths and required-vs-transit
//! roles from `medial.rs` so depth roughing and route optimization operate directly on
//! graph connectivity instead of DFS-flattened polylines.
use super::depth::{rough_depth, split_at_thresholds};
use super::medial::{Boundary, CutPath};
use super::route::{PathRole, SegmentKind, Stage, StageTask, VPath};
use crate::toolpath::oppath::{Cancel, GenError};
use crate::toolpath::ToolGeo;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

const EPS: f64 = 1e-6;
const MAX_CYCLIC_ODD_NODES: usize = 64;
const MAX_EXACT_DP_ODD_NODES: usize = 14;
/// Work budget per Dijkstra search; exhaustion falls back safely to validated DFS.
const MAX_DIJKSTRA_POPS: usize = 250_000;
/// Cancellation check cadence inside graph loops.
const CANCEL_STRIDE: usize = 1024;

/// One sampled point along a medial-axis edge.
#[derive(Clone, Copy, Debug)]
pub(super) struct AxisSample {
    pub(super) xy_mm: [f64; 2],
    /// Conservative inscribed disk radius after the margin (finite, `>= 0.0`).
    pub(super) clearance_mm: f64,
}

/// Graph node in stock coordinates (mm).
#[derive(Clone, Copy, Debug)]
pub(super) struct AxisNode {
    pub(super) xy_mm: [f64; 2],
}

/// One undirected medial-axis edge connecting `nodes[from]` and `nodes[to]`.
#[derive(Clone, Debug)]
pub(super) struct AxisEdge {
    pub(super) from: usize,
    pub(super) to: usize,
    /// Polyline samples ordered from `nodes[from]` to `nodes[to]` (`len >= 2`).
    pub(super) samples: Vec<AxisSample>,
    /// Positive target cutting depth (mm) at each sample (`depths_mm.len() == samples.len()`).
    pub(super) depths_mm: Vec<f64>,
    /// True if this edge must be covered by the cut; false for optional transit-only edges.
    pub(super) required_finish: bool,
}

/// A traversed polyline emitted from a `MedialGraph` with per-segment machining provenance.
#[derive(Clone, Debug)]
pub(super) struct GraphRoute {
    pub(super) points: CutPath,
    pub(super) seg_kinds: Vec<SegmentKind>,
}

impl GraphRoute {
    fn new() -> Self {
        Self {
            points: Vec::new(),
            seg_kinds: Vec::new(),
        }
    }

    fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    fn truncate_points(&mut self, len: usize) {
        self.points.truncate(len);
        self.seg_kinds.truncate(len.saturating_sub(1));
    }

    fn into_vpath(self, stage: Stage) -> VPath {
        VPath::with_provenance(self.points, self.seg_kinds, PathRole::Medial, stage, true)
    }
}

impl AxisEdge {
    /// 3D polyline length of this edge (mm).
    pub(super) fn length_3d(&self) -> f64 {
        let mut total = 0.0;
        for i in 1..self.samples.len() {
            let dx = self.samples[i].xy_mm[0] - self.samples[i - 1].xy_mm[0];
            let dy = self.samples[i].xy_mm[1] - self.samples[i - 1].xy_mm[1];
            let dz = self.depths_mm[i] - self.depths_mm[i - 1];
            total += dx.hypot(dy).hypot(dz);
        }
        total
    }

    pub(super) fn max_depth(&self) -> f64 {
        self.depths_mm.iter().copied().fold(0.0_f64, f64::max)
    }

    fn to_cut_path(&self) -> CutPath {
        self.samples
            .iter()
            .zip(&self.depths_mm)
            .map(|(s, &d)| [s.xy_mm[0], s.xy_mm[1], -d])
            .collect()
    }

    fn append_to_route(&self, route: &mut GraphRoute, reversed: bool, kind: SegmentKind) {
        let skip = usize::from(!route.points.is_empty());
        let added_pts = self.samples.len().saturating_sub(skip);
        if added_pts == 0 {
            return;
        }
        let added_segs = if skip == 1 {
            added_pts
        } else {
            added_pts.saturating_sub(1)
        };
        if reversed {
            route.points.extend(
                self.samples
                    .iter()
                    .zip(&self.depths_mm)
                    .rev()
                    .skip(skip)
                    .map(|(s, &d)| [s.xy_mm[0], s.xy_mm[1], -d]),
            );
        } else {
            route.points.extend(
                self.samples
                    .iter()
                    .zip(&self.depths_mm)
                    .skip(skip)
                    .map(|(s, &d)| [s.xy_mm[0], s.xy_mm[1], -d]),
            );
        }
        route
            .seg_kinds
            .extend(std::iter::repeat_n(kind, added_segs));
    }

    fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.samples.len() * std::mem::size_of::<AxisSample>()
            + self.depths_mm.len() * std::mem::size_of::<f64>()
    }
}

/// Validated medial-axis graph for one connected design region.
#[derive(Clone, Debug)]
pub(super) struct MedialGraph {
    pub(super) nodes: Vec<AxisNode>,
    pub(super) edges: Vec<AxisEdge>,
}

impl MedialGraph {
    /// Downstream safety/integrity check: verifies finite coordinates, non-negative clearances
    /// and depths, valid node indices, and endpoint alignment.
    pub(super) fn validate(&self) -> bool {
        if self
            .nodes
            .iter()
            .any(|n| !n.xy_mm[0].is_finite() || !n.xy_mm[1].is_finite())
        {
            return false;
        }
        for e in &self.edges {
            if e.from >= self.nodes.len() || e.to >= self.nodes.len() {
                return false;
            }
            if e.samples.len() < 2 || e.samples.len() != e.depths_mm.len() {
                return false;
            }
            if e.samples.iter().any(|s| {
                !s.xy_mm[0].is_finite()
                    || !s.xy_mm[1].is_finite()
                    || !s.clearance_mm.is_finite()
                    || s.clearance_mm < -1e-9
            }) {
                return false;
            }
            if e.depths_mm.iter().any(|&d| !d.is_finite() || d < -1e-9) {
                return false;
            }
            let a = self.nodes[e.from].xy_mm;
            let b = self.nodes[e.to].xy_mm;
            let first = e.samples[0].xy_mm;
            let last = e.samples.last().unwrap().xy_mm;
            if (a[0] - first[0]).hypot(a[1] - first[1]) > 1e-3
                || (b[0] - last[0]).hypot(b[1] - last[1]) > 1e-3
            {
                return false;
            }
        }
        true
    }

    pub(super) fn max_depth(&self) -> f64 {
        self.edges
            .iter()
            .filter(|e| e.required_finish)
            .map(AxisEdge::max_depth)
            .fold(0.0_f64, f64::max)
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.nodes.len() * std::mem::size_of::<AxisNode>()
            + self.edges.iter().map(AxisEdge::bytes).sum::<usize>()
    }

    /// Construct the depth-restricted roughing subgraph for roughing `level >= 1` (`threshold = level * P`),
    /// splitting edges at exact `k * P` crossings, retaining active component connectivity, and
    /// revalidating every split subsegment against `boundary.permits_cone` and same-centerline axial
    /// stepdown proof. Returns `Ok(None)` if any safety proof fails (triggering conservative fallback).
    pub(super) fn roughing_subgraph(
        &self,
        level: usize,
        pass_depth: f64,
        boundary: &Boundary,
        geo: &ToolGeo,
        cancel: &Cancel,
    ) -> Result<Option<MedialGraph>, GenError> {
        let threshold = level as f64 * pass_depth;
        let mut nodes = self.nodes.clone();
        let mut edges = Vec::new();

        for (ei, edge) in self.edges.iter().enumerate() {
            if ei.is_multiple_of(256) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            if !edge.required_finish {
                continue;
            }
            if edge.max_depth() <= threshold + EPS {
                continue;
            }
            let raw = edge.to_cut_path();
            let Some(split) = split_at_thresholds(&raw, pass_depth, cancel)? else {
                return Ok(None);
            };
            if split.len() < 2 {
                continue;
            }
            let seg_count = split.len() - 1;
            let mut cur: Option<(bool, Vec<[f64; 3]>)> = None;

            for (seg_idx, seg) in split.windows(2).enumerate() {
                if seg_idx.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                let u = seg[0];
                let v = seg[1];
                let du = -u[2];
                let dv = -v[2];
                let active = du.max(dv) > threshold + EPS;
                if active {
                    let ru = rough_depth(du, level, pass_depth);
                    let rv = rough_depth(dv, level, pass_depth);
                    let prev_u = if level == 1 {
                        0.0
                    } else {
                        rough_depth(du, level - 1, pass_depth)
                    };
                    let prev_v = if level == 1 {
                        0.0
                    } else {
                        rough_depth(dv, level - 1, pass_depth)
                    };
                    if ru > prev_u + pass_depth + EPS || rv > prev_v + pass_depth + EPS {
                        return Ok(None);
                    }
                    if !boundary.permits_cone(
                        [u[0], u[1]],
                        [v[0], v[1]],
                        geo.r_at(ru),
                        geo.r_at(rv),
                    ) {
                        return Ok(None);
                    }
                    let pu = [u[0], u[1], ru];
                    let pv = [v[0], v[1], rv];
                    match &mut cur {
                        Some((_, pts)) => {
                            if pts.last().is_none_or(|p| {
                                (p[0] - pv[0]).abs() > 1e-9
                                    || (p[1] - pv[1]).abs() > 1e-9
                                    || (p[2] - pv[2]).abs() > 1e-9
                            }) {
                                pts.push(pv);
                            }
                        }
                        None => {
                            cur = Some((seg_idx == 0, vec![pu, pv]));
                        }
                    }
                    if seg_idx + 1 == seg_count {
                        if let Some((touches_from, pts)) = cur.take() {
                            push_sub_edge(
                                &mut nodes,
                                &mut edges,
                                edge.from,
                                edge.to,
                                touches_from,
                                true,
                                pts,
                                geo,
                            );
                        }
                    }
                } else if let Some((touches_from, pts)) = cur.take() {
                    push_sub_edge(
                        &mut nodes,
                        &mut edges,
                        edge.from,
                        edge.to,
                        touches_from,
                        false,
                        pts,
                        geo,
                    );
                }
            }
            if let Some((touches_from, pts)) = cur.take() {
                push_sub_edge(
                    &mut nodes,
                    &mut edges,
                    edge.from,
                    edge.to,
                    touches_from,
                    false,
                    pts,
                    geo,
                );
            }
        }

        Ok(Some(compact_graph(nodes, edges)))
    }

    /// Constructively verify that after `levels` roughing levels, every split subsegment of
    /// every required edge obeys `d_f <= prior_rough + pass_depth + EPS`.
    pub(super) fn verify_final_axial_proof(
        &self,
        levels: usize,
        pass_depth: f64,
        cancel: &Cancel,
    ) -> Result<bool, GenError> {
        for (ei, edge) in self.edges.iter().enumerate() {
            if ei.is_multiple_of(256) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            if !edge.required_finish {
                continue;
            }
            let raw = edge.to_cut_path();
            let Some(split) = split_at_thresholds(&raw, pass_depth, cancel)? else {
                return Ok(false);
            };
            for seg in split.windows(2) {
                let du = -seg[0][2];
                let dv = -seg[1][2];
                let prior_u = if levels == 0 {
                    0.0
                } else {
                    rough_depth(du, levels, pass_depth)
                };
                let prior_v = if levels == 0 {
                    0.0
                } else {
                    rough_depth(dv, levels, pass_depth)
                };
                if du > prior_u + pass_depth + EPS || dv > prior_v + pass_depth + EPS {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Convert this graph into one bounded `StageTask` per connected component of required edges,
    /// preserving per-segment machining provenance and retaining both the topology-optimized
    /// traversal and the validated DFS baseline for complete-plan selection in `route.rs`.
    pub(super) fn plan_stage_tasks(
        &self,
        stage: Stage,
        cancel: &Cancel,
    ) -> Result<Vec<StageTask>, GenError> {
        let primary_kind = match stage {
            Stage::VRough(_) | Stage::FlatRough => SegmentKind::Roughing,
            Stage::FloorFinish => SegmentKind::RequiredFinish,
            Stage::VFinish => SegmentKind::RequiredEngraving,
        };
        let components = required_components(self, cancel)?;
        let mut out = Vec::with_capacity(components.len());
        for comp in components {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let dfs_route = dfs_component_route(self, &comp, primary_kind, cancel)?;
            let opt_route = optimize_component_route(self, &comp, primary_kind, cancel)?;
            match (opt_route, dfs_route) {
                (Some(opt), Some(dfs)) if opt.points.len() >= 2 && dfs.points.len() >= 2 => {
                    if opt.points == dfs.points {
                        out.push(StageTask::single(opt.into_vpath(stage)));
                    } else {
                        out.push(StageTask::with_baseline(
                            opt.into_vpath(stage),
                            dfs.into_vpath(stage),
                        ));
                    }
                }
                (Some(opt), _) if opt.points.len() >= 2 => {
                    out.push(StageTask::single(opt.into_vpath(stage)));
                }
                (_, Some(dfs)) if dfs.points.len() >= 2 => {
                    out.push(StageTask::single(dfs.into_vpath(stage)));
                }
                _ => {}
            }
        }
        Ok(out)
    }
}

#[allow(clippy::too_many_arguments)]
fn push_sub_edge(
    nodes: &mut Vec<AxisNode>,
    edges: &mut Vec<AxisEdge>,
    orig_from: usize,
    orig_to: usize,
    touches_from: bool,
    touches_to: bool,
    pts: Vec<[f64; 3]>,
    geo: &ToolGeo,
) {
    if pts.len() < 2 {
        return;
    }
    let from = if touches_from {
        orig_from
    } else {
        let id = nodes.len();
        nodes.push(AxisNode {
            xy_mm: [pts[0][0], pts[0][1]],
        });
        id
    };
    let to = if touches_to {
        orig_to
    } else {
        let last = *pts.last().unwrap();
        let id = nodes.len();
        nodes.push(AxisNode {
            xy_mm: [last[0], last[1]],
        });
        id
    };
    let samples = pts
        .iter()
        .map(|&[x, y, d]| AxisSample {
            xy_mm: [x, y],
            clearance_mm: geo.r_at(d),
        })
        .collect();
    let depths_mm = pts.iter().map(|p| p[2]).collect();
    edges.push(AxisEdge {
        from,
        to,
        samples,
        depths_mm,
        required_finish: true,
    });
}

fn compact_graph(nodes: Vec<AxisNode>, edges: Vec<AxisEdge>) -> MedialGraph {
    let mut remap = vec![usize::MAX; nodes.len()];
    let mut new_nodes = Vec::new();
    let mut map_node = |old: usize| -> usize {
        if remap[old] == usize::MAX {
            remap[old] = new_nodes.len();
            new_nodes.push(nodes[old]);
        }
        remap[old]
    };
    let new_edges = edges
        .into_iter()
        .map(|mut e| {
            e.from = map_node(e.from);
            e.to = map_node(e.to);
            e
        })
        .collect();
    MedialGraph {
        nodes: new_nodes,
        edges: new_edges,
    }
}

/// Connected component of required edges plus any transit edges whose endpoints lie inside it.
struct RequiredComponent {
    nodes: Vec<usize>,
    req_edges: Vec<usize>,
    all_edges: Vec<usize>,
}

fn required_components(
    graph: &MedialGraph,
    cancel: &Cancel,
) -> Result<Vec<RequiredComponent>, GenError> {
    let n = graph.nodes.len();
    let mut req_adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (ei, e) in graph.edges.iter().enumerate() {
        if ei.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if e.required_finish {
            req_adj[e.from].push((ei, e.to));
            req_adj[e.to].push((ei, e.from));
        }
    }
    let mut comp_of = vec![usize::MAX; n];
    let mut components = Vec::new();
    let mut steps = 0usize;
    for start in 0..n {
        if req_adj[start].is_empty() || comp_of[start] != usize::MAX {
            continue;
        }
        let cid = components.len();
        let mut stack = vec![start];
        comp_of[start] = cid;
        let mut nodes = Vec::new();
        while let Some(u) = stack.pop() {
            steps += 1;
            if steps.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            nodes.push(u);
            for &(_, v) in &req_adj[u] {
                if comp_of[v] == usize::MAX {
                    comp_of[v] = cid;
                    stack.push(v);
                }
            }
        }
        nodes.sort_unstable();
        components.push(RequiredComponent {
            nodes,
            req_edges: Vec::new(),
            all_edges: Vec::new(),
        });
    }
    for (ei, e) in graph.edges.iter().enumerate() {
        let ca = comp_of[e.from];
        let cb = comp_of[e.to];
        if ca != usize::MAX && ca == cb {
            components[ca].all_edges.push(ei);
            if e.required_finish {
                components[ca].req_edges.push(ei);
            }
        }
    }
    Ok(components)
}

/// Validated deterministic DFS baseline matching `medial.rs` (degree-1 roots first, backtrack on dead ends,
/// truncate trailing return moves after the last newly-covered edge), preserving per-segment provenance.
fn dfs_component_route(
    graph: &MedialGraph,
    comp: &RequiredComponent,
    primary_kind: SegmentKind,
    cancel: &Cancel,
) -> Result<Option<GraphRoute>, GenError> {
    if comp.req_edges.is_empty() {
        return Ok(None);
    }
    let mut local_idx: HashMap<usize, usize> = HashMap::with_capacity(comp.nodes.len());
    for (i, &u) in comp.nodes.iter().enumerate() {
        local_idx.insert(u, i);
    }
    let v_count = comp.nodes.len();
    let mut adj: Vec<Vec<(usize, usize, bool)>> = vec![Vec::new(); v_count];
    for &ei in &comp.req_edges {
        let e = &graph.edges[ei];
        let a = local_idx[&e.from];
        let b = local_idx[&e.to];
        adj[a].push((ei, b, false));
        adj[b].push((ei, a, true));
    }
    let mut roots: Vec<usize> = (0..v_count).collect();
    roots.sort_by_key(|&i| (adj[i].len() != 1, i));
    let start = roots[0];

    let mut used = vec![false; graph.edges.len()];
    let mut route = GraphRoute::new();
    let mut last_cut = 0usize;
    let mut stack = Vec::new();
    let mut node = start;
    let mut steps = 0usize;
    loop {
        steps += 1;
        if steps.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if let Some((ei, next, rev)) = adj[node].pop() {
            if used[ei] {
                continue;
            }
            used[ei] = true;
            graph.edges[ei].append_to_route(&mut route, rev, primary_kind);
            last_cut = route.points.len();
            stack.push((node, ei, rev));
            node = next;
        } else if let Some((prev, ei, rev)) = stack.pop() {
            graph.edges[ei].append_to_route(&mut route, !rev, SegmentKind::RepeatedTraversal);
            node = prev;
        } else {
            break;
        }
    }
    route.truncate_points(last_cut);
    Ok((!route.is_empty()).then_some(route))
}

/// Topology-aware route optimizer for one connected required component:
/// - Acyclic tree (`E == V - 1`): exact iterative O(V) weighted diameter (`2*sum(w) - weighted_diameter`).
/// - Eulerian (`0` odd nodes) or semi-Eulerian (`2` odd nodes): deterministic Hierholzer (`0` repeats).
/// - General cyclic (`>= 4` odd nodes): bounded deterministic Open Route Inspection (exact bitmask
///   DP matching for `<= 14` odd nodes, greedy nearest-odd dropping heaviest pair for `16..=64` odd
///   nodes) using budgeted Dijkstra shortest paths over required + transit edges, then Hierholzer.
fn optimize_component_route(
    graph: &MedialGraph,
    comp: &RequiredComponent,
    primary_kind: SegmentKind,
    cancel: &Cancel,
) -> Result<Option<GraphRoute>, GenError> {
    if comp.req_edges.is_empty() {
        return Ok(None);
    }
    let v_count = comp.nodes.len();
    let e_count = comp.req_edges.len();
    let mut local_idx: HashMap<usize, usize> = HashMap::with_capacity(v_count);
    for (i, &u) in comp.nodes.iter().enumerate() {
        local_idx.insert(u, i);
    }

    // Check if the required edges form a tree (connected, E == V - 1, no self-loops).
    let has_self_loop = comp
        .req_edges
        .iter()
        .any(|&ei| graph.edges[ei].from == graph.edges[ei].to);
    if !has_self_loop && e_count + 1 == v_count {
        return Ok(Some(tree_diameter_route(
            graph,
            comp,
            &local_idx,
            primary_kind,
            cancel,
        )?));
    }

    // Count required degrees to find odd-degree vertices.
    let mut deg = vec![0usize; v_count];
    for &ei in &comp.req_edges {
        let e = &graph.edges[ei];
        deg[local_idx[&e.from]] += 1;
        deg[local_idx[&e.to]] += 1;
    }
    let odd: Vec<usize> = (0..v_count).filter(|&i| deg[i] % 2 == 1).collect();

    if odd.is_empty() || odd.len() == 2 {
        let start = odd.first().copied().unwrap_or(0);
        return hierholzer_route(
            graph,
            &local_idx,
            v_count,
            &comp.req_edges,
            &[],
            start,
            primary_kind,
            cancel,
        );
    }

    if odd.len() > MAX_CYCLIC_ODD_NODES {
        // Bounded safety guard: fall back to validated DFS on huge cyclic meshes.
        return Ok(None);
    }

    // General cyclic graph with >= 4 odd vertices: Open Route Inspection (Open Chinese Postman).
    let mut all_adj: Vec<Vec<(usize, usize, f64)>> = vec![Vec::new(); v_count];
    for &ei in &comp.all_edges {
        let e = &graph.edges[ei];
        let a = local_idx[&e.from];
        let b = local_idx[&e.to];
        let w = e.length_3d();
        all_adj[a].push((b, ei, w));
        all_adj[b].push((a, ei, w));
    }

    let k = odd.len();
    let mut dist_mat = vec![vec![f64::INFINITY; k]; k];
    let mut sp_edges: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); k]; k];
    for i in 0..k {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let Some((dists, parents)) = dijkstra(&all_adj, odd[i], cancel)? else {
            // Dijkstra work budget exceeded: fall back conservatively to validated DFS.
            return Ok(None);
        };
        for j in (i + 1)..k {
            let target = odd[j];
            if !dists[target].is_finite() {
                return Ok(None);
            }
            let path = reconstruct_edge_path(&parents, odd[i], target);
            dist_mat[i][j] = dists[target];
            dist_mat[j][i] = dists[target];
            sp_edges[i][j] = path.clone();
            sp_edges[j][i] = path;
        }
    }

    // Choose 2 unpaired odd endpoints and minimum-weight pairing of the remaining k - 2 odd nodes.
    let (unpaired_start, pairs) = if k <= MAX_EXACT_DP_ODD_NODES {
        exact_open_matching(&dist_mat, cancel)?
    } else {
        greedy_open_matching(&dist_mat, cancel)?
    };

    let mut transit_edges = Vec::new();
    for (i, j) in pairs {
        transit_edges.extend_from_slice(&sp_edges[i][j]);
    }
    hierholzer_route(
        graph,
        &local_idx,
        v_count,
        &comp.req_edges,
        &transit_edges,
        odd[unpaired_start],
        primary_kind,
        cancel,
    )
}

/// Iterative stack frame for off-spine subtree emission in `tree_diameter_route`.
enum TreeEmitStep {
    EnterNode { node: usize, parent: usize },
    EnterEdge { ei: usize, rev: bool },
    ExitEdge { ei: usize, rev: bool },
}

/// Exact iterative O(V) weighted-diameter open edge-covering route for a tree component.
/// Replaces recursive subtree-weight calculation and recursive emission with a single
/// iterative post-order pass and an explicit traversal stack (zero stack-overflow risk).
/// Under symmetric edge weights, attains exact cost `2 * sum(w(e)) - weighted_diameter`.
fn tree_diameter_route(
    graph: &MedialGraph,
    comp: &RequiredComponent,
    local_idx: &HashMap<usize, usize>,
    primary_kind: SegmentKind,
    cancel: &Cancel,
) -> Result<GraphRoute, GenError> {
    let v_count = comp.nodes.len();
    let mut adj: Vec<Vec<(usize, usize, bool, f64)>> = vec![Vec::new(); v_count];
    for &ei in &comp.req_edges {
        let e = &graph.edges[ei];
        let a = local_idx[&e.from];
        let b = local_idx[&e.to];
        let w = e.length_3d();
        adj[a].push((b, ei, false, w));
        adj[b].push((a, ei, true, w));
    }

    type TreeParent = Option<(usize, usize, bool)>;
    // Two-pass iterative DFS to find the exact weighted diameter path `(u_star -> ... -> v_star)`.
    let farthest = |src: usize| -> Result<(usize, Vec<TreeParent>), GenError> {
        let mut dist = vec![f64::NEG_INFINITY; v_count];
        let mut parent: Vec<TreeParent> = vec![None; v_count];
        dist[src] = 0.0;
        let mut stack = vec![src];
        let mut best_u = src;
        let mut best_d = 0.0;
        let mut steps = 0usize;
        while let Some(u) = stack.pop() {
            steps += 1;
            if steps.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let du = dist[u];
            if du > best_d + 1e-12 || ((du - best_d).abs() <= 1e-12 && u < best_u) {
                best_d = du;
                best_u = u;
            }
            for &(v, ei, rev, w) in &adj[u] {
                if dist[v].is_sign_negative() {
                    dist[v] = du + w;
                    parent[v] = Some((u, ei, rev));
                    stack.push(v);
                }
            }
        }
        Ok((best_u, parent))
    };

    let (u_star, _) = farthest(0)?;
    let (v_star, parent) = farthest(u_star)?;

    // Reconstruct spine from u_star to v_star.
    let mut spine_nodes = vec![v_star];
    let mut spine_edges: Vec<(usize, bool)> = Vec::new();
    let mut on_spine = vec![false; v_count];
    on_spine[v_star] = true;
    let mut cur = v_star;
    while cur != u_star {
        let (p, ei, rev) = parent[cur].unwrap();
        spine_edges.push((ei, rev));
        spine_nodes.push(p);
        on_spine[p] = true;
        cur = p;
    }
    spine_nodes.reverse();
    spine_edges.reverse();

    // Single iterative O(V) post-order computation of off-spine subtree weights.
    let mut sub_weight = vec![0.0_f64; v_count];
    let mut post_order: Vec<(usize, usize, f64)> = Vec::with_capacity(v_count);
    let mut disc_stack: Vec<(usize, usize)> = Vec::new();
    let mut steps = 0usize;
    for &spine_u in &spine_nodes {
        for &(v, _, _, w) in &adj[spine_u] {
            if !on_spine[v] {
                post_order.push((v, spine_u, w));
                disc_stack.push((v, spine_u));
            }
        }
        while let Some((u, p)) = disc_stack.pop() {
            steps += 1;
            if steps.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            for &(v, _, _, w) in &adj[u] {
                if v != p && !on_spine[v] {
                    post_order.push((v, u, w));
                    disc_stack.push((v, u));
                }
            }
        }
    }
    for (idx, &(child, par, w)) in post_order.iter().enumerate().rev() {
        if idx.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if !on_spine[par] {
            sub_weight[par] += w + sub_weight[child];
        }
    }

    // Iterative explicit-stack emission of off-spine subtrees (sorted deterministically by
    // `(edge_weight + subtree_weight, edge_index)`) and single-pass traversal of the spine.
    let mut route = GraphRoute::new();
    let mut visited_req = vec![false; graph.edges.len()];
    let mut emit_stack: Vec<TreeEmitStep> = Vec::new();
    let mut children: Vec<(f64, usize, usize, bool)> = Vec::new();
    let mut emit_steps = 0usize;

    for (idx, &u) in spine_nodes.iter().enumerate() {
        emit_stack.push(TreeEmitStep::EnterNode {
            node: u,
            parent: usize::MAX,
        });
        while let Some(step) = emit_stack.pop() {
            emit_steps += 1;
            if emit_steps.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            match step {
                TreeEmitStep::EnterEdge { ei, rev } => {
                    let kind = if !visited_req[ei] {
                        visited_req[ei] = true;
                        primary_kind
                    } else {
                        SegmentKind::RepeatedTraversal
                    };
                    graph.edges[ei].append_to_route(&mut route, rev, kind);
                }
                TreeEmitStep::ExitEdge { ei, rev } => {
                    graph.edges[ei].append_to_route(
                        &mut route,
                        rev,
                        SegmentKind::RepeatedTraversal,
                    );
                }
                TreeEmitStep::EnterNode { node, parent: par } => {
                    children.clear();
                    for &(v, ei, rev, w) in &adj[node] {
                        if v != par && !on_spine[v] {
                            children.push((w + sub_weight[v], ei, v, rev));
                        }
                    }
                    children.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                    // Push in reverse order so LIFO stack visits smallest `(weight, ei)` first.
                    for &(_, ei, v, rev) in children.iter().rev() {
                        emit_stack.push(TreeEmitStep::ExitEdge { ei, rev: !rev });
                        emit_stack.push(TreeEmitStep::EnterNode {
                            node: v,
                            parent: node,
                        });
                        emit_stack.push(TreeEmitStep::EnterEdge { ei, rev });
                    }
                }
            }
        }
        if idx < spine_edges.len() {
            let (ei, rev) = spine_edges[idx];
            let kind = if !visited_req[ei] {
                visited_req[ei] = true;
                primary_kind
            } else {
                SegmentKind::RepeatedTraversal
            };
            graph.edges[ei].append_to_route(&mut route, rev, kind);
        }
    }
    Ok(route)
}

/// Deterministic Hierholzer trail over `req_edges` + `transit_edges` starting at `start`,
/// preserving per-segment provenance (`primary_kind`, `RepeatedTraversal`, `OptionalTransit`).
#[allow(clippy::too_many_arguments)]
fn hierholzer_route(
    graph: &MedialGraph,
    local_idx: &HashMap<usize, usize>,
    v_count: usize,
    req_edges: &[usize],
    transit_edges: &[usize],
    start: usize,
    primary_kind: SegmentKind,
    cancel: &Cancel,
) -> Result<Option<GraphRoute>, GenError> {
    let total_m = req_edges.len() + transit_edges.len();
    if total_m == 0 {
        return Ok(None);
    }
    // Each multigraph edge has a unique id `mid in 0..total_m` pointing to `graph.edges[ei]`.
    let mut adj: Vec<Vec<(usize, usize, usize, bool)>> = vec![Vec::new(); v_count];
    let mut mid = 0usize;
    for &ei in req_edges.iter().chain(transit_edges.iter()) {
        let e = &graph.edges[ei];
        let a = local_idx[&e.from];
        let b = local_idx[&e.to];
        adj[a].push((mid, b, ei, false));
        adj[b].push((mid, a, ei, true));
        mid += 1;
    }
    // Sort adjacency deterministically (pop from back visits smaller edge indices first).
    for list in &mut adj {
        list.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.0.cmp(&a.0)));
    }

    let mut used = vec![false; total_m];
    let mut node_stack: Vec<(usize, Option<(usize, bool)>)> = vec![(start, None)];
    let mut trail_edges: Vec<(usize, bool)> = Vec::with_capacity(total_m);
    let mut steps = 0usize;

    while let Some(&(u, _)) = node_stack.last() {
        steps += 1;
        if steps.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let mut stepped = false;
        while let Some((m, v, ei, rev)) = adj[u].pop() {
            if !used[m] {
                used[m] = true;
                node_stack.push((v, Some((ei, rev))));
                stepped = true;
                break;
            }
        }
        if !stepped {
            let (_, incoming) = node_stack.pop().unwrap();
            if let Some(edge_step) = incoming {
                trail_edges.push(edge_step);
            }
        }
    }
    trail_edges.reverse();
    if trail_edges.len() != total_m {
        return Ok(None);
    }
    let mut route = GraphRoute::new();
    let mut visited_req = vec![false; graph.edges.len()];
    for (ei, rev) in trail_edges {
        let edge = &graph.edges[ei];
        let kind = if !edge.required_finish {
            SegmentKind::OptionalTransit
        } else if !visited_req[ei] {
            visited_req[ei] = true;
            primary_kind
        } else {
            SegmentKind::RepeatedTraversal
        };
        edge.append_to_route(&mut route, rev, kind);
    }
    Ok((!route.is_empty()).then_some(route))
}

#[derive(Clone, Copy)]
struct HeapItem {
    dist: f64,
    node: usize,
}
impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.dist.to_bits() == other.dist.to_bits() && self.node == other.node
    }
}
impl Eq for HeapItem {}
impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .dist
            .total_cmp(&self.dist)
            .then_with(|| other.node.cmp(&self.node))
    }
}

type DijkstraResult = (Vec<f64>, Vec<Option<(usize, usize)>>);

fn dijkstra(
    adj: &[Vec<(usize, usize, f64)>],
    src: usize,
    cancel: &Cancel,
) -> Result<Option<DijkstraResult>, GenError> {
    let n = adj.len();
    let mut dist = vec![f64::INFINITY; n];
    let mut parent = vec![None; n];
    dist[src] = 0.0;
    let mut heap = BinaryHeap::new();
    heap.push(HeapItem {
        dist: 0.0,
        node: src,
    });
    let mut pops = 0usize;
    while let Some(HeapItem { dist: d, node: u }) = heap.pop() {
        pops += 1;
        if pops > MAX_DIJKSTRA_POPS {
            return Ok(None);
        }
        if pops.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if d > dist[u] + 1e-12 {
            continue;
        }
        for &(v, ei, w) in &adj[u] {
            let nd = d + w;
            if nd + 1e-12 < dist[v] {
                dist[v] = nd;
                parent[v] = Some((u, ei));
                heap.push(HeapItem { dist: nd, node: v });
            }
        }
    }
    Ok(Some((dist, parent)))
}

fn reconstruct_edge_path(parent: &[Option<(usize, usize)>], src: usize, dst: usize) -> Vec<usize> {
    let mut edges = Vec::new();
    let mut cur = dst;
    while cur != src {
        let Some((p, ei)) = parent[cur] else {
            return Vec::new();
        };
        edges.push(ei);
        cur = p;
    }
    edges.reverse();
    edges
}

/// Exact Open Route Inspection matching for `k <= 14` odd vertices (`k` even):
/// picks 2 unpaired endpoints `(a, b)` and minimum-weight perfect matching of the remaining `k - 2`.
fn exact_open_matching(
    dist: &[Vec<f64>],
    cancel: &Cancel,
) -> Result<(usize, Vec<(usize, usize)>), GenError> {
    let k = dist.len();
    let full = (1usize << k) - 1;
    let mut dp = vec![f64::INFINITY; 1 << k];
    let mut choice: Vec<(u8, u8)> = vec![(0, 0); 1 << k];
    dp[0] = 0.0;

    for mask in 1usize..=full {
        if mask.count_ones() % 2 != 0 {
            continue;
        }
        if mask.is_multiple_of(CANCEL_STRIDE) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let i = mask.trailing_zeros() as usize;
        let rest = mask ^ (1 << i);
        let mut best_cost = f64::INFINITY;
        let mut best_j = 0usize;
        let mut sub = rest;
        while sub != 0 {
            let j = sub.trailing_zeros() as usize;
            sub &= sub - 1;
            let cand = dp[rest ^ (1 << j)] + dist[i][j];
            if cand + 1e-12 < best_cost {
                best_cost = cand;
                best_j = j;
            }
        }
        dp[mask] = best_cost;
        choice[mask] = (i as u8, best_j as u8);
    }

    let mut best_total = f64::INFINITY;
    let mut best_unpaired = (0usize, 1usize);
    for a in 0..k {
        for b in (a + 1)..k {
            let rem = full ^ (1 << a) ^ (1 << b);
            if dp[rem] + 1e-12 < best_total {
                best_total = dp[rem];
                best_unpaired = (a, b);
            }
        }
    }

    let mut pairs = Vec::with_capacity(k / 2 - 1);
    let mut mask = full ^ (1 << best_unpaired.0) ^ (1 << best_unpaired.1);
    while mask != 0 {
        let (i, j) = choice[mask];
        pairs.push((i as usize, j as usize));
        mask ^= (1 << i) | (1 << j);
    }
    Ok((best_unpaired.0, pairs))
}

/// Deterministic bounded greedy matching for `16 <= k <= 64` odd vertices:
/// pairs closest odd vertices iteratively, then drops the heaviest matched pair so 2 remain unpaired.
fn greedy_open_matching(
    dist: &[Vec<f64>],
    cancel: &Cancel,
) -> Result<(usize, Vec<(usize, usize)>), GenError> {
    let k = dist.len();
    let mut used = vec![false; k];
    let mut pairs: Vec<(usize, usize, f64)> = Vec::with_capacity(k / 2);
    for _ in 0..(k / 2) {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let mut best = (0usize, 1usize, f64::INFINITY);
        for i in 0..k {
            if used[i] {
                continue;
            }
            for j in (i + 1)..k {
                if !used[j] && dist[i][j] + 1e-12 < best.2 {
                    best = (i, j, dist[i][j]);
                }
            }
        }
        used[best.0] = true;
        used[best.1] = true;
        pairs.push(best);
    }
    // Drop the heaviest matched pair so its two vertices become the open trail endpoints.
    let drop_idx = pairs
        .iter()
        .enumerate()
        .max_by(|a, b| a.1 .2.total_cmp(&b.1 .2).then_with(|| b.0.cmp(&a.0)))
        .map_or(0, |(idx, _)| idx);
    let dropped = pairs.remove(drop_idx);
    Ok((
        dropped.0,
        pairs.into_iter().map(|(a, b, _)| (a, b)).collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::Path;
    use crate::model::{Machine, Tool};
    use crate::toolpath::geom::S;

    fn mk_edge(
        nodes: &[AxisNode],
        from: usize,
        to: usize,
        da: f64,
        db: f64,
        req: bool,
    ) -> AxisEdge {
        AxisEdge {
            from,
            to,
            samples: vec![
                AxisSample {
                    xy_mm: nodes[from].xy_mm,
                    clearance_mm: da,
                },
                AxisSample {
                    xy_mm: nodes[to].xy_mm,
                    clearance_mm: db,
                },
            ],
            depths_mm: vec![da, db],
            required_finish: req,
        }
    }

    fn route_length_3d(pts: &[[f64; 3]]) -> f64 {
        pts.windows(2)
            .map(|w| {
                (w[1][0] - w[0][0])
                    .hypot(w[1][1] - w[0][1])
                    .hypot(w[1][2] - w[0][2])
            })
            .sum()
    }

    fn test_tool_and_machine() -> (Tool, ToolGeo, Machine) {
        let t = Tool {
            id: "v90".into(),
            name: "90 deg".into(),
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
        };
        let geo = ToolGeo::new(&t);
        let m = Machine {
            rapid: 3000.0,
            tsc: 1.0,
            accel: Some(300.0),
            accel_y: Some(300.0),
            accel_z: Some(100.0),
            rate: Some(3000.0),
            rate_y: Some(3000.0),
            rate_z: Some(800.0),
            junction: Some(0.01),
            ..Machine::default()
        };
        (t, geo, m)
    }

    fn covers_all_required_edges(graph: &MedialGraph, tasks: &[StageTask]) -> bool {
        let seg_match = |a: [f64; 2], b: [f64; 2], p: [f64; 2], q: [f64; 2]| {
            ((a[0] - p[0]).hypot(a[1] - p[1]) < 1e-4 && (b[0] - q[0]).hypot(b[1] - q[1]) < 1e-4)
                || ((a[0] - q[0]).hypot(a[1] - q[1]) < 1e-4
                    && (b[0] - p[0]).hypot(b[1] - p[1]) < 1e-4)
        };
        for e in graph.edges.iter().filter(|e| e.required_finish) {
            for w in e.samples.windows(2) {
                let found = tasks.iter().any(|t| {
                    t.primary.points.windows(2).any(|pw| {
                        seg_match(
                            w[0].xy_mm,
                            w[1].xy_mm,
                            [pw[0][0], pw[0][1]],
                            [pw[1][0], pw[1][1]],
                        )
                    })
                });
                if !found {
                    return false;
                }
            }
        }
        true
    }

    #[test]
    fn synthetic_weighted_tree_attains_exact_2l_minus_diameter() {
        let nodes = vec![
            AxisNode { xy_mm: [0.0, 0.0] },
            AxisNode { xy_mm: [10.0, 0.0] },
            AxisNode { xy_mm: [90.0, 0.0] },
            AxisNode {
                xy_mm: [100.0, 0.0],
            },
            AxisNode { xy_mm: [10.0, 8.0] },
            AxisNode {
                xy_mm: [90.0, 12.0],
            },
            AxisNode {
                xy_mm: [90.0, -6.0],
            },
        ];
        let edges = vec![
            mk_edge(&nodes, 0, 1, 2.0, 2.0, true),
            mk_edge(&nodes, 1, 2, 2.0, 2.0, true),
            mk_edge(&nodes, 2, 3, 2.0, 2.0, true),
            mk_edge(&nodes, 1, 4, 2.0, 2.0, true),
            mk_edge(&nodes, 2, 5, 2.0, 2.0, true),
            mk_edge(&nodes, 2, 6, 2.0, 2.0, true),
        ];
        let g = MedialGraph { nodes, edges };
        assert!(g.validate());
        let cancel = Cancel::never();
        let comps = required_components(&g, &cancel).unwrap();
        assert_eq!(comps.len(), 1);
        let opt = optimize_component_route(&g, &comps[0], SegmentKind::RequiredEngraving, &cancel)
            .unwrap()
            .unwrap();
        let opt_len = route_length_3d(&opt.points);
        let total_w: f64 = g.edges.iter().map(AxisEdge::length_3d).sum();
        let expected = 2.0 * total_w - 102.0;
        assert!(
            (opt_len - expected).abs() < 1e-6,
            "tree route {opt_len:.6} != exact 2L - diameter {expected:.6}"
        );
        // Provenance: 6 required edges traversed once as RequiredEngraving + 3 off-spine returns as RepeatedTraversal.
        assert_eq!(
            opt.seg_kinds
                .iter()
                .filter(|&&k| k == SegmentKind::RequiredEngraving)
                .count(),
            6
        );
        assert_eq!(
            opt.seg_kinds
                .iter()
                .filter(|&&k| k == SegmentKind::RepeatedTraversal)
                .count(),
            3
        );
        assert!(covers_all_required_edges(
            &g,
            &[StageTask::single(opt.into_vpath(Stage::VFinish))]
        ));
    }

    #[test]
    fn large_deeply_branched_trees_stay_iterative_deterministic_and_cancellable() {
        // 1. Deep chain of 15,000 nodes with a 6,000-node off-spine side chain at the midpoint.
        //    Recursive subtree_weight / emit_subtree would stack-overflow AND take O(V^2).
        let spine_n = 15_000usize;
        let branch_n = 6_000usize;
        let mut nodes = Vec::with_capacity(spine_n + branch_n);
        let mut edges = Vec::with_capacity(spine_n + branch_n);
        for i in 0..spine_n {
            nodes.push(AxisNode {
                xy_mm: [i as f64, 0.0],
            });
            if i > 0 {
                edges.push(mk_edge(&nodes, i - 1, i, 2.0, 2.0, true));
            }
        }
        let mid = spine_n / 2;
        for j in 0..branch_n {
            let id = nodes.len();
            nodes.push(AxisNode {
                xy_mm: [mid as f64, (j + 1) as f64],
            });
            let parent = if j == 0 { mid } else { id - 1 };
            edges.push(mk_edge(&nodes, parent, id, 2.0, 2.0, true));
        }
        let g = MedialGraph { nodes, edges };
        assert!(g.validate());
        let cancel = Cancel::never();
        let tasks1 = g.plan_stage_tasks(Stage::VFinish, &cancel).unwrap();
        let tasks2 = g.plan_stage_tasks(Stage::VFinish, &cancel).unwrap();
        assert_eq!(tasks1.len(), 1);
        assert_eq!(
            tasks1[0].primary.points, tasks2[0].primary.points,
            "large tree output must be deterministic"
        );
        // Diameter is spine (14,999), off-spine branch (6,000) traversed out & back -> 14,999 + 12,000 = 26,999!
        let got_len = route_length_3d(&tasks1[0].primary.points);
        let expected_len = (spine_n - 1) as f64 + 2.0 * branch_n as f64;
        assert!(
            (got_len - expected_len).abs() < 1e-4,
            "got {got_len:.2} != expected {expected_len:.2}"
        );

        // 2. Deeply branched binary-like tree (4,095 nodes, depth 12).
        let mut bnodes = Vec::with_capacity(4095);
        let mut bedges = Vec::with_capacity(4094);
        for i in 0..4095usize {
            let depth = (usize::BITS - (i + 1).leading_zeros() - 1) as f64;
            let offset = (i + 1 - (1usize << (depth as u32))) as f64;
            bnodes.push(AxisNode {
                xy_mm: [offset * 2.0, depth * 5.0],
            });
            if i > 0 {
                bedges.push(mk_edge(&bnodes, (i - 1) / 2, i, 1.5, 1.5, true));
            }
        }
        let bg = MedialGraph {
            nodes: bnodes,
            edges: bedges,
        };
        assert!(bg.validate());
        let btasks = bg.plan_stage_tasks(Stage::VFinish, &cancel).unwrap();
        assert_eq!(btasks.len(), 1);
        assert_eq!(
            btasks[0]
                .primary
                .seg_kinds
                .iter()
                .filter(|&&k| k == SegmentKind::RequiredEngraving)
                .count(),
            4094,
            "all 4,094 required edges must appear as RequiredEngraving once"
        );

        // 3. Cancellation inside large graph traversal aborts cleanly.
        let cancelled = Cancel::new();
        cancelled.cancel();
        assert_eq!(
            g.plan_stage_tasks(Stage::VFinish, &cancelled).err(),
            Some(GenError::Cancelled)
        );
    }

    #[test]
    fn euler_cycle_and_semi_euler_cover_all_edges_with_zero_repeats() {
        let cancel = Cancel::never();
        let nodes = vec![
            AxisNode { xy_mm: [0.0, 0.0] },
            AxisNode { xy_mm: [20.0, 0.0] },
            AxisNode {
                xy_mm: [20.0, 20.0],
            },
            AxisNode { xy_mm: [0.0, 20.0] },
        ];
        let edges = vec![
            mk_edge(&nodes, 0, 1, 2.0, 2.0, true),
            mk_edge(&nodes, 1, 2, 2.0, 2.0, true),
            mk_edge(&nodes, 2, 3, 2.0, 2.0, true),
            mk_edge(&nodes, 3, 0, 2.0, 2.0, true),
        ];
        let g = MedialGraph { nodes, edges };
        let tasks = g.plan_stage_tasks(Stage::VFinish, &cancel).unwrap();
        assert_eq!(tasks.len(), 1);
        assert!((route_length_3d(&tasks[0].primary.points) - 80.0).abs() < 1e-6);
        assert!(tasks[0]
            .primary
            .seg_kinds
            .iter()
            .all(|&k| k == SegmentKind::RequiredEngraving));
        assert!(covers_all_required_edges(&g, &tasks));

        let mut g2 = g.clone();
        g2.edges.push(mk_edge(&g2.nodes, 0, 2, 2.0, 2.0, true));
        let tasks2 = g2.plan_stage_tasks(Stage::VFinish, &cancel).unwrap();
        assert_eq!(tasks2.len(), 1);
        let expected2: f64 = g2.edges.iter().map(AxisEdge::length_3d).sum();
        assert!((route_length_3d(&tasks2[0].primary.points) - expected2).abs() < 1e-6);
        assert!(covers_all_required_edges(&g2, &tasks2));
    }

    #[test]
    fn cyclic_graph_with_odd_nodes_and_optional_transit_preserves_provenance() {
        let cancel = Cancel::never();
        let nodes = vec![
            AxisNode { xy_mm: [0.0, 0.0] },
            AxisNode { xy_mm: [30.0, 0.0] },
            AxisNode {
                xy_mm: [30.0, 30.0],
            },
            AxisNode { xy_mm: [0.0, 30.0] },
            AxisNode { xy_mm: [-5.0, 0.0] },
            AxisNode { xy_mm: [35.0, 0.0] },
            AxisNode {
                xy_mm: [35.0, 30.0],
            },
            AxisNode {
                xy_mm: [-5.0, 30.0],
            },
        ];
        let edges = vec![
            mk_edge(&nodes, 0, 1, 2.0, 2.0, true),
            mk_edge(&nodes, 1, 2, 2.0, 2.0, true),
            mk_edge(&nodes, 2, 3, 2.0, 2.0, true),
            mk_edge(&nodes, 3, 0, 2.0, 2.0, true),
            mk_edge(&nodes, 0, 4, 2.0, 2.0, true),
            mk_edge(&nodes, 1, 5, 2.0, 2.0, true),
            mk_edge(&nodes, 2, 6, 2.0, 2.0, true),
            mk_edge(&nodes, 3, 7, 2.0, 2.0, true),
            // Optional transit diagonal (not a required cut)
            mk_edge(&nodes, 0, 2, 2.0, 2.0, false),
        ];
        let g = MedialGraph { nodes, edges };
        let comps = required_components(&g, &cancel).unwrap();
        let opt = optimize_component_route(&g, &comps[0], SegmentKind::RequiredEngraving, &cancel)
            .unwrap()
            .unwrap();
        let opt_len = route_length_3d(&opt.points);
        assert!(
            (opt_len - 155.0).abs() < 1e-6,
            "expected optimal open postman length 155.0, got {opt_len:.3}"
        );
        assert_eq!(
            opt.seg_kinds
                .iter()
                .filter(|&&k| k == SegmentKind::RequiredEngraving)
                .count(),
            8
        );
        assert_eq!(
            opt.seg_kinds
                .iter()
                .filter(|&&k| k == SegmentKind::RepeatedTraversal)
                .count(),
            3
        );
        let tasks = g.plan_stage_tasks(Stage::VFinish, &cancel).unwrap();
        assert!(covers_all_required_edges(&g, &tasks));
    }

    #[test]
    fn disconnected_components_produce_separate_paths_without_invented_edges() {
        let cancel = Cancel::never();
        let nodes = vec![
            AxisNode { xy_mm: [0.0, 0.0] },
            AxisNode { xy_mm: [20.0, 0.0] },
            AxisNode {
                xy_mm: [100.0, 0.0],
            },
            AxisNode {
                xy_mm: [120.0, 0.0],
            },
        ];
        let edges = vec![
            mk_edge(&nodes, 0, 1, 2.0, 2.0, true),
            mk_edge(&nodes, 2, 3, 2.0, 2.0, true),
        ];
        let g = MedialGraph { nodes, edges };
        let tasks = g.plan_stage_tasks(Stage::VFinish, &cancel).unwrap();
        assert_eq!(
            tasks.len(),
            2,
            "must preserve 2 separate components without connecting edge"
        );
        assert!(covers_all_required_edges(&g, &tasks));
    }

    #[test]
    fn roughing_subgraph_clips_at_thresholds_preserving_connectivity_and_full_finish() {
        let (_, geo, _) = test_tool_and_machine();
        let s = S as i64;
        let big: Path = vec![
            [-100 * s, -100 * s],
            [300 * s, -100 * s],
            [300 * s, 300 * s],
            [-100 * s, 300 * s],
        ];
        let boundary = Boundary::new(&[big]);
        let cancel = Cancel::never();
        let nodes = vec![
            AxisNode { xy_mm: [0.0, 0.0] },
            AxisNode { xy_mm: [30.0, 0.0] },
            AxisNode { xy_mm: [60.0, 0.0] },
            AxisNode { xy_mm: [90.0, 0.0] },
            AxisNode {
                xy_mm: [30.0, 10.0],
            },
        ];
        let edges = vec![
            mk_edge(&nodes, 0, 1, 0.0, 6.0, true),
            mk_edge(&nodes, 1, 2, 6.0, 6.0, true),
            mk_edge(&nodes, 2, 3, 6.0, 0.0, true),
            mk_edge(&nodes, 1, 4, 6.0, 1.5, true),
        ];
        let g = MedialGraph { nodes, edges };
        assert!(g.validate());
        assert!(g.verify_final_axial_proof(2, 2.0, &cancel).unwrap());

        let r1 = g
            .roughing_subgraph(1, 2.0, &boundary, &geo, &cancel)
            .unwrap()
            .unwrap();
        assert!(r1.validate());
        assert_eq!(required_components(&r1, &cancel).unwrap().len(), 1);
        assert!(r1.max_depth() <= 2.0 + 1e-6);
        let r1_tasks = r1.plan_stage_tasks(Stage::VRough(1), &cancel).unwrap();
        assert!(r1_tasks[0]
            .primary
            .seg_kinds
            .contains(&SegmentKind::Roughing));

        let r2 = g
            .roughing_subgraph(2, 2.0, &boundary, &geo, &cancel)
            .unwrap()
            .unwrap();
        assert!(r2.validate());
        assert_eq!(required_components(&r2, &cancel).unwrap().len(), 1);
        assert!(r2.max_depth() <= 4.0 + 1e-6);

        // Full finish graph untouched: still covers 0..90 and 0..6 mm!
        assert_eq!(g.edges.len(), 4);
        assert!((g.max_depth() - 6.0).abs() < 1e-6);
    }

    #[test]
    fn malformed_graph_fails_validation() {
        let bad = MedialGraph {
            nodes: vec![
                AxisNode {
                    xy_mm: [f64::NAN, 0.0],
                },
                AxisNode { xy_mm: [10.0, 0.0] },
            ],
            edges: vec![AxisEdge {
                from: 0,
                to: 1,
                samples: vec![
                    AxisSample {
                        xy_mm: [0.0, 0.0],
                        clearance_mm: 1.0,
                    },
                    AxisSample {
                        xy_mm: [10.0, 0.0],
                        clearance_mm: 1.0,
                    },
                ],
                depths_mm: vec![1.0, 1.0],
                required_finish: true,
            }],
        };
        assert!(!bad.validate());
    }
}
