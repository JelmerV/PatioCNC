//! The design thickness estimate (slotfit §5.2, steps 2 to 5): clusters, fit pairing, scores and thickness groups.
use super::measures::{Measure, MeasureKind};
use super::Settings;

/// A cluster holding gap and step measures is worth this much more: a slot and its finger agree.
const BOTH_KINDS_BONUS: f64 = 1.5;
/// A cluster near a stock thickness is worth this much more.
const STOCK_BONUS: f64 = 1.1;
/// Automatic fit pairing: max(this, 2 × cluster bandwidth) mm.
const MIN_FIT_PAIRING_MM: f64 = 0.3;
/// Groups whose designs agree to this many mm are one group (slotfit names groups by the design rounded to 4 digits).
const SAME_GROUP_MM: f64 = 1e-4;

/// Measures whose sorted values lie no more than the cluster bandwidth apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cluster {
    /// The gap measures (mm), sorted.
    pub gaps: Vec<f64>,
    /// The step measures (mm), sorted.
    pub steps: Vec<f64>,
    /// The thickness the cluster stands for: the median step, or the median gap when there are no steps.
    pub design: f64,
    /// The opening that thickness goes into: the median gap, or `design` when there are no gaps. Narrower than `design`
    /// when the design has a built-in fit.
    pub design_gap: f64,
    pub score: f64,
    /// Stock thicknesses near `design`, nearest first.
    pub near_stock: Vec<f64>,
}

impl Cluster {
    pub fn count(&self) -> usize {
        self.gaps.len() + self.steps.len()
    }
    /// The median of all its measures.
    pub fn value(&self) -> f64 {
        let mut all: Vec<f64> = self.gaps.iter().chain(&self.steps).copied().collect();
        all.sort_by(f64::total_cmp);
        median(&all)
    }
}

/// A sheet thickness the design was drawn for.
#[derive(Clone, Debug, PartialEq)]
pub struct ThicknessGroup {
    /// The thickness depth features (fingers, tabs, notches) are matched against (mm).
    pub design: f64,
    /// The width gap features (slots, mortises) are matched against (mm); equal to `design` without a built-in fit.
    pub design_gap: f64,
    /// The cluster it came from (an index into [`Thickness::clusters`]); none when the person typed the thickness.
    pub cluster: Option<usize>,
}

/// The estimate: the groups, every scored cluster and the clusters that were not good enough to be a group.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thickness {
    /// The first is the best: the design thickness.
    pub groups: Vec<ThicknessGroup>,
    /// Every cluster with enough measures, with its score, ordered by `design`.
    pub clusters: Vec<Cluster>,
    /// Indices into `clusters` of those offered as alternatives ("also 6 mm, 4 measures").
    pub alternatives: Vec<usize>,
}

/// Median of sorted values (the mean of the middle two for an even count); 0 for none.
fn median(v: &[f64]) -> f64 {
    let n = v.len();
    match n {
        0 => 0.0,
        _ if n % 2 == 1 => v[n / 2],
        _ => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// Stock thicknesses that `value` is near (within max(0.1 mm, 3 %)), nearest first.
pub fn near_stock(value: f64, stock: &[f64]) -> Vec<f64> {
    let mut near: Vec<f64> = stock
        .iter()
        .copied()
        .filter(|&t| (value - t).abs() <= 0.1f64.max(0.03 * t))
        .collect();
    near.sort_by(|a, b| {
        (value - a)
            .abs()
            .total_cmp(&(value - b).abs())
            .then(a.total_cmp(b))
    });
    near
}

/// Sorts the values and starts a new cluster wherever the step to the previous one exceeds the bandwidth.
pub fn cluster(measures: &[Measure], s: &Settings) -> Vec<Cluster> {
    let mut vals: Vec<(f64, MeasureKind)> = measures
        .iter()
        .filter(|m| (s.thickness_min_mm..=s.thickness_max_mm).contains(&m.value_mm))
        .map(|m| (m.value_mm, m.kind))
        .collect();
    vals.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<Cluster> = vec![];
    let mut prev: Option<f64> = None;
    for (v, kind) in vals {
        if prev.is_none_or(|p| v - p > s.cluster_bandwidth_mm) {
            out.push(Cluster::default());
        }
        if let Some(c) = out.last_mut() {
            match kind {
                MeasureKind::Gap => c.gaps.push(v),
                MeasureKind::Step => c.steps.push(v),
            }
        }
        prev = Some(v);
    }
    for c in &mut out {
        c.design = if c.steps.is_empty() {
            median(&c.gaps)
        } else {
            median(&c.steps)
        };
        c.design_gap = if c.gaps.is_empty() {
            c.design
        } else {
            median(&c.gaps)
        };
    }
    out
}

/// A gap-only and a step-only cluster whose values differ by at most the fit pairing become one, closest pairs first: its
/// `design` is the steps' median and its `design_gap` the gaps'. The result is ordered by `design`.
pub fn pair(clusters: Vec<Cluster>, s: &Settings) -> Vec<Cluster> {
    let limit = if s.fit_pairing_mm > 0.0 {
        s.fit_pairing_mm
    } else {
        MIN_FIT_PAIRING_MM.max(2.0 * s.cluster_bandwidth_mm)
    };
    let gaps: Vec<usize> = (0..clusters.len())
        .filter(|&i| !clusters[i].gaps.is_empty() && clusters[i].steps.is_empty())
        .collect();
    let steps: Vec<usize> = (0..clusters.len())
        .filter(|&i| !clusters[i].steps.is_empty() && clusters[i].gaps.is_empty())
        .collect();
    let mut cands: Vec<(f64, usize, usize)> = vec![];
    for (gi, &g) in gaps.iter().enumerate() {
        for (si, &st) in steps.iter().enumerate() {
            let d = (clusters[g].value() - clusters[st].value()).abs();
            if d <= limit {
                cands.push((d, gi, si));
            }
        }
    }
    cands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut used = vec![false; clusters.len()];
    let mut merged: Vec<Cluster> = vec![];
    for (_, gi, si) in cands {
        let (g, st) = (gaps[gi], steps[si]);
        if used[g] || used[st] {
            continue;
        }
        used[g] = true;
        used[st] = true;
        merged.push(Cluster {
            gaps: clusters[g].gaps.clone(),
            steps: clusters[st].steps.clone(),
            design: median(&clusters[st].steps),
            design_gap: median(&clusters[g].gaps),
            ..Cluster::default()
        });
    }
    let rest = clusters
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !used[*i])
        .map(|(_, c)| c);
    let mut out: Vec<Cluster> = merged.into_iter().chain(rest).collect();
    // stable: on equal designs the merged clusters stay first, as in slotfit
    out.sort_by(|a, b| a.design.total_cmp(&b.design));
    out
}

/// Scores the clusters (measures × 1.5 with both kinds × 1.1 near a stock thickness) and drops the small ones.
pub fn score(clusters: Vec<Cluster>, s: &Settings) -> Vec<Cluster> {
    clusters
        .into_iter()
        .filter(|c| c.count() >= s.min_cluster_size)
        .map(|mut c| {
            let mut v = c.count() as f64;
            if !c.gaps.is_empty() && !c.steps.is_empty() {
                v *= BOTH_KINDS_BONUS;
            }
            c.near_stock = near_stock(c.design, &s.stock_mm);
            if !c.near_stock.is_empty() {
                v *= STOCK_BONUS;
            }
            c.score = v;
            c
        })
        .collect()
}

/// The thickness groups of the measures. The best cluster (on a tie, the thinner) is the first group; any other whose score
/// is at least `group_score_ratio` of the best is a group too; the rest are alternatives. A `given` design thickness (typed
/// by the person) is the only group instead, with `design_gap` equal to it; the clusters are still reported.
pub fn estimate(measures: &[Measure], s: &Settings, given: Option<f64>) -> Thickness {
    let clusters = score(pair(cluster(measures, s), s), s);
    if let Some(t) = given.filter(|t| *t > 0.0) {
        return Thickness {
            groups: vec![ThicknessGroup {
                design: t,
                design_gap: t,
                cluster: None,
            }],
            clusters,
            alternatives: vec![],
        };
    }
    let mut best: Option<usize> = None;
    for (i, c) in clusters.iter().enumerate() {
        if best.is_none_or(|b| c.score > clusters[b].score) {
            best = Some(i);
        }
    }
    let Some(best) = best else {
        return Thickness {
            clusters,
            ..Thickness::default()
        };
    };
    let floor = s.group_score_ratio * clusters[best].score;
    let chosen: Vec<usize> = std::iter::once(best)
        .chain((0..clusters.len()).filter(|&i| i != best && clusters[i].score >= floor))
        .collect();
    let mut groups: Vec<ThicknessGroup> = vec![];
    for &i in &chosen {
        let c = &clusters[i];
        if groups
            .iter()
            .any(|g| (g.design - c.design).abs() < SAME_GROUP_MM)
        {
            continue;
        }
        groups.push(ThicknessGroup {
            design: c.design,
            design_gap: c.design_gap,
            cluster: Some(i),
        });
    }
    let alternatives = (0..clusters.len())
        .filter(|i| !chosen.contains(i))
        .collect();
    Thickness {
        groups,
        clusters,
        alternatives,
    }
}
