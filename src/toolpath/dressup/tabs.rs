//! Holding tabs dressup: automatic tab interval computation, manual tab assignment and lifted tab passes.
use super::super::geom::{inside_eo, nearest_on_ring, path_f, point_at, S};
use super::super::oppath::{Item, MoveKind, PathBuilder};
use super::super::plan::descent_feed;
use super::super::TabMark;
use super::{DressupSettings, Role};
use crate::clip::Path;
use crate::i18n::tr_nf;

/// Computes (and caches in `iv_slot`) evenly spaced holding tab intervals along `pts`, pushing `TabMark`s for the preview. `region`: the
/// outlines the operation cuts along, this path's own among them.
pub(in crate::toolpath) fn resolve_intervals(
    b: &mut PathBuilder,
    s: &DressupSettings,
    iv_slot: &mut Option<Option<Vec<[f64; 2]>>>,
    pts: &[[f64; 2]],
    region: &[Path],
) -> Option<Vec<[f64; 2]>> {
    if let Some(iv) = iv_slot {
        return iv.clone();
    }
    let mut lp = 0.0;
    for i in 1..pts.len() {
        lp += (pts[i][0] - pts[i - 1][0]).hypot(pts[i][1] - pts[i - 1][1]);
    }
    let len = s.tab_w + s.dia;
    let n = (s.tab_n.round().max(1.0)).min((lp / (2.2 * len)).floor());
    if n < 1.0 {
        *iv_slot = Some(None);
        return None;
    }
    let mut iv = Vec::new();
    let mut others: Option<Vec<[[f64; 2]; 2]>> = None;
    for q in 0..(n as usize) {
        let mut c0 = (q as f64 + 0.5) * lp / n;
        if stands(pts, c0, len, s.tab_w) < 0.8 * s.tab_w || comes_back(pts, c0, lp, len, s.dia) {
            let others = others.get_or_insert_with(|| other_walls(pts, region, 2.0 * s.dia));
            c0 = off_corner(pts, c0, len, lp / n, s.tab_w, others, region);
        }
        iv.push([c0 - len / 2.0, c0 + len / 2.0]);
    }
    for [a, bpt] in &iv {
        if let Some((mid, dir)) = point_at(pts, (a + bpt) / 2.0) {
            b.marks.push(TabMark { op: b.oi, mid, dir });
        }
    }
    *iv_slot = Some(Some(iv.clone()));
    Some(iv)
}

/// How much of a tab of width `w` is left standing between the two ends of its stretch of `len` (`w` and the cutter's) round `at`: all
/// of it on a straight, less or nothing (negative) in a corner, where the ends come close together.
fn stands(pts: &[[f64; 2]], at: f64, len: f64, w: f64) -> f64 {
    match (point_at(pts, at - len / 2.0), point_at(pts, at + len / 2.0)) {
        (Some((a, _)), Some((b, _))) => (b[0] - a[0]).hypot(b[1] - a[1]) - (len - w),
        _ => f64::MIN,
    }
}

/// The edges (mm) of the outlines other than this path's own, as far as they are within `reach` of it.
fn other_walls(pts: &[[f64; 2]], region: &[Path], reach: f64) -> Vec<[[f64; 2]; 2]> {
    let edges = |p: &Path| -> Vec<[[f64; 2]; 2]> {
        let mm = |i: usize| p[i % p.len()].map(|v| v as f64 / S);
        (0..p.len()).map(|i| [mm(i), mm(i + 1)]).collect()
    };
    let all: Vec<_> = region.iter().map(edges).collect();
    let far =
        |o: &[[[f64; 2]; 2]]| (o.iter()).fold(f64::MAX, |d, e| d.min(nearest_on_ring(e, pts[0]).2));
    let own = (0..all.len()).min_by(|a, b| far(&all[*a]).total_cmp(&far(&all[*b])));
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - reach);
            hi[k] = hi[k].max(p[k] + reach);
        }
    }
    let near = |e: &[[f64; 2]; 2]| {
        (0..2).all(|k| e[0][k].min(e[1][k]) <= hi[k] && e[0][k].max(e[1][k]) >= lo[k])
    };
    (all.into_iter().enumerate())
        .filter(|(i, _)| Some(*i) != own)
        .flat_map(|(_, o)| o)
        .filter(near)
        .collect()
}

/// Whether the path (`lp` long) comes back past the tab of `len` round `at` with less than a cutter between them, as in a slot: the
/// way back then cuts away what the tab holds on to.
fn comes_back(pts: &[[f64; 2]], at: f64, lp: f64, len: f64, dia: f64) -> bool {
    let Some((m, _)) = point_at(pts, at) else {
        return false;
    };
    let mut l = 0.0;
    pts.windows(2).any(|s| {
        let d = [s[1][0] - s[0][0], s[1][1] - s[0][1]];
        let long = d[0].hypot(d[1]);
        let from = l;
        l += long;
        // the point of this stretch nearest to the tab
        let t = if long > 0.0 {
            (((m[0] - s[0][0]) * d[0] + (m[1] - s[0][1]) * d[1]) / (long * long)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let along = (from + t * long - at).abs();
        along.min(lp - along) > len
            && (s[0][0] + t * d[0] - m[0]).hypot(s[0][1] + t * d[1] - m[1]) < dia
    })
}

/// Where a tab of `len` (its width `w` and the cutter's) goes that belongs at `at` along the path but sits in a corner, where less than
/// 4/5 of it is left standing, or in a slot: along the path to the nearest place, within its own `pitch`, that keeps the whole width. That is where the
/// path is straight enough and where the tab still holds on to solid waste: neither this path coming back beside it (in a slot, say) nor
/// the cut along another outline of `region` (`others`: [`other_walls`]) goes through it. Without such a place it stays.
fn off_corner(
    pts: &[[f64; 2]],
    at: f64,
    len: f64,
    pitch: f64,
    w: f64,
    others: &[[[f64; 2]; 2]],
    region: &[Path],
) -> f64 {
    let dia = len - w;
    let gap = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let lp: f64 = pts.windows(2).map(|s| gap(s[0], s[1])).sum();
    // half a cutter of waste between the tab's own cut and the one that comes back; nearer along the path a corner may be close
    let clear = |c: f64| {
        let Some((m, _)) = point_at(pts, c) else {
            return false;
        };
        let mut l = 0.0;
        pts.windows(2).all(|s| {
            let from = l;
            l += gap(s[0], s[1]);
            // the part of this stretch beside the tab's own
            let beside = [(from, l.min(c - len / 2.0)), (from.max(c + len / 2.0), l)];
            beside.iter().filter(|(a, b)| b > a).all(|(a, b)| {
                let on = |v: f64| {
                    let t = (v - from) / (l - from);
                    [0, 1].map(|k| s[0][k] + t * (s[1][k] - s[0][k]))
                };
                let d = nearest_on_ring(&[on(*a), on(*b)], m).2;
                let n = ((b - a) / (0.25 * dia)).ceil();
                d >= 1.5 * dia.max(len / 3.0)
                    || d >= 0.49 * len
                        && (0..=n as usize).all(|i| {
                            let v = a + (b - a) * i as f64 / n;
                            let along = (v - c).abs().min(lp - (v - c).abs());
                            gap(on(v), m) >= (0.6 * along).min(1.5 * dia)
                        })
            })
        })
    };
    // the cut along another outline reaches a cutter's width from it: a quarter of a cutter of waste has to be left beside the tab's own
    // cut. An outline behind the wood of the part itself is cut from its other side.
    let alone = |c: f64| {
        [c - w / 2.0, c, c + w / 2.0].iter().all(|v| {
            point_at(pts, *v).is_some_and(|(m, _)| {
                let here = inside_eo(region, m[0], m[1]);
                (others.iter()).all(|e| {
                    let (q, _, d) = nearest_on_ring(e, m);
                    if d >= 1.75 * dia {
                        return true;
                    }
                    let t = 1.0 - 0.01 / d.max(0.01);
                    let before = [0, 1].map(|k| m[k] + t * (q[k] - m[k]));
                    d >= dia && inside_eo(region, before[0], before[1]) != here
                })
            })
        })
    };
    // no closer than half a cutter to where the next tab may come
    let room = ((pitch - len) / 2.0 - dia / 4.0).max(0.0);
    let steps = (room / 0.25).floor() as usize;
    (1..=steps)
        .flat_map(|k| [at + 0.25 * k as f64, at - 0.25 * k as f64])
        .find(|c| stands(pts, *c, len, w) >= 0.98 * w && clear(*c) && alone(*c))
        .unwrap_or(at)
}

/// Levels the floor of a pass that ramped down round this path and was not levelled since: next to its start it is still a whole pass
/// higher, and the pass under it would cut both at once.
fn level(b: &mut PathBuilder, s: &DressupSettings, pts: &[[f64; 2]], reliefs: &[Vec<super::Way>]) {
    let ramped = b.items.iter().rev().find_map(|i| match i {
        Item::Move(m) if m.kind == MoveKind::Relief => None,
        Item::Move(m) => Some(m.kind == MoveKind::Ramp),
        _ => Some(false),
    });
    if ramped == Some(true) {
        let z = b.cur[2] - s.z0;
        // it still belongs to the pass that ramped
        let pn = b.pn;
        b.pn = pn.saturating_sub(1);
        b.lap = true;
        super::emit_body(b, s, Role::Line, pts, z, reliefs);
        b.lap = false;
        b.pn = pn;
    }
}

/// How far a tab's ramps run along the path for each mm they climb: with a plunge feed of a third of the cutting feed or more, the tool
/// keeps its cutting feed on the way down as well.
const RAMP_RUN: f64 = 3.0;

/// The height of the tool along a closed path that goes over holding tabs. Every tab stands at `ztab` over its whole stretch, and
/// the ramps up to it and down from it lie outside that stretch, so they only add wood to its foot.
pub(in crate::toolpath) struct Heights {
    /// Positions along the path and the height there, going up from 0 to the path's length; straight in between.
    stops: Vec<[f64; 2]>,
}

impl Heights {
    /// For the pass at `z` over a path `total` long, with the tabs `iv` along it. `deepest`: the operation's last depth. The slope
    /// follows from that one and not from `z`, so each pass goes down along the ramp that the pass above it left.
    pub(in crate::toolpath) fn new(
        iv: &[[f64; 2]],
        total: f64,
        ztab: f64,
        z: f64,
        deepest: f64,
    ) -> Self {
        let mut tabs: Vec<[f64; 2]> = Vec::with_capacity(iv.len());
        let mut sorted: Vec<[f64; 2]> = iv
            .iter()
            .map(|v| v.map(|d| d.clamp(0.0, total)))
            .filter(|v| v[1] - v[0] > 1e-9)
            .collect();
        sorted.sort_by(|p, q| p[0].total_cmp(&q[0]));
        for v in sorted {
            match tabs.last_mut() {
                Some(t) if v[0] <= t[1] + STOP => t[1] = t[1].max(v[1]),
                _ => tabs.push(v),
            }
        }
        let (Some(first), Some(last)) = (tabs.first().copied(), tabs.last().copied()) else {
            return Heights {
                stops: vec![[0.0, z], [total, z]],
            };
        };
        let part = (ztab - z) / (ztab - deepest.min(z));
        // the stretch between two tabs, cut at `z` over at least half of its length: with little room the ramps are steeper
        let gap = |from: f64, to: f64| {
            let run = (RAMP_RUN * (ztab - deepest.min(z))).min((to - from) / 4.0) * part;
            [[from, ztab], [from + run, z], [to - run, z], [to, ztab]]
        };
        let mut stops: Vec<[f64; 2]> = Vec::with_capacity(4 * tabs.len() + 6);
        for t in tabs.windows(2) {
            stops.extend(gap(t[0][1], t[1][0]));
        }
        // the stretch over the start of the path: from the last tab to the end, and on from 0 to the first tab
        if first[0] + total - last[1] > STOP {
            let over = gap(last[1], first[0] + total);
            let start = height(&over, total);
            stops.extend(over.iter().filter(|s| s[0] < total));
            stops.push([total, start]);
            stops.push([0.0, start]);
            stops.extend(
                over.iter()
                    .filter(|s| s[0] > total)
                    .map(|s| [s[0] - total, s[1]]),
            );
        } else {
            stops.extend([[0.0, ztab], [total, ztab]]);
        }
        stops.sort_by(|p, q| p[0].total_cmp(&q[0]));
        Heights { stops }
    }

    /// The height at the start of the path, which is also the one at its end.
    pub(in crate::toolpath) fn start(&self) -> f64 {
        self.stops[0][1]
    }

    /// How far the tool goes down for each mm along the path at `d` (below 0: up).
    fn fall(&self, d: f64) -> f64 {
        let i = self.stops.partition_point(|s| s[0] < d);
        match (i.checked_sub(1).map(|i| self.stops[i]), self.stops.get(i)) {
            (Some(a), Some(b)) if b[0] > a[0] => (a[1] - b[1]) / (b[0] - a[0]),
            _ => 0.0,
        }
    }

    fn at(&self, d: f64) -> f64 {
        // a corner of the path right at a stop has that stop's height, so no sliver of a ramp is left beside it
        match self.stops.iter().find(|s| (s[0] - d).abs() < STOP) {
            Some(s) => s[1],
            None => height(&self.stops, d),
        }
    }
}

/// Two places along a path closer than this (mm) are one.
const STOP: f64 = 1e-3;

/// The height at `d` along the straight pieces between `stops`.
fn height(stops: &[[f64; 2]], d: f64) -> f64 {
    let i = stops.partition_point(|s| s[0] < d);
    match (i.checked_sub(1).map(|i| stops[i]), stops.get(i)) {
        (Some(a), Some(b)) if b[0] > a[0] => a[1] + (b[1] - a[1]) * (d - a[0]) / (b[0] - a[0]),
        (_, Some(b)) => b[1],
        (Some(a), None) => a[1],
        (None, None) => 0.0,
    }
}

/// The length of the path `pts`.
pub(in crate::toolpath) fn length(pts: &[[f64; 2]]) -> f64 {
    pts.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// Emits one depth pass that goes over the holding tabs as `heights` says, along the path all the way: up a ramp at the cutting feed
/// (`MoveKind::TabUp`) and down one no faster than the plunge feed allows (`MoveKind::TabDown`), so the cutter never stands still and
/// burns the wood. Any corner relief is cut at the height the body has at that corner.
pub(in crate::toolpath) fn emit_pass(
    b: &mut PathBuilder,
    s: &DressupSettings,
    pts: &[[f64; 2]],
    heights: &Heights,
    reliefs: &[Vec<super::Way>],
) {
    level(b, s, pts, reliefs);
    let mut h = heights.start();
    b.feed(None, None, Some(s.z0 + h), s.plunge, MoveKind::Plunge);
    let mut cum = 0.0;
    let mut from = 0.0;
    for i in 1..pts.len() {
        let (p, q) = (pts[i - 1], pts[i]);
        let len = (q[0] - p[0]).hypot(q[1] - p[1]);
        let end = cum + len;
        let mut go = |b: &mut PathBuilder, to: [f64; 2], d: f64| {
            let next = heights.at(d);
            let drop = h - next;
            let kind = if drop.abs() < 1e-9 {
                MoveKind::Cut
            } else if drop < 0.0 {
                MoveKind::TabUp
            } else {
                MoveKind::TabDown
            };
            // from the whole ramp, so all the moves along it have one feed
            let fall = heights.fall((from + d) / 2.0);
            let feed = descent_feed(s.feed, s.plunge, fall.hypot(1.0), fall);
            b.feed(Some(to[0]), Some(to[1]), Some(s.z0 + next), feed, kind);
            (h, from) = (next, d);
        };
        for stop in &heights.stops {
            if stop[0] > cum + STOP && stop[0] < end - STOP {
                let u = (stop[0] - cum) / len;
                let at = [p[0] + (q[0] - p[0]) * u, p[1] + (q[1] - p[1]) * u];
                go(b, at, stop[0]);
            }
        }
        go(b, q, end);
        cum = end;
        for &way in reliefs.get(i).into_iter().flatten() {
            super::emit_relief(b, s, q, way, s.z0 + h);
        }
    }
}

/// Manual tabs: put each tab on the closest closed toolpath (within `reach` mm of it) and turn it into a length interval along that path.
/// `off`: what is taken off the distance to the path of each job, for one that keeps further from its wall than others do.
#[allow(clippy::too_many_arguments)] // Generic manual tab placement over strategy job slices
pub(in crate::toolpath) fn assign_manual<T, FPath, FClosed, FOff, FSetIv>(
    dia: f64,
    tab_w: f64,
    reach: f64,
    rev: bool,
    jobs: &mut [T],
    tabs: &[[f64; 2]],
    notes: &mut Vec<crate::toolpath::note::Note>,
    pre: &str,
    path_of: FPath,
    closed_of: FClosed,
    off: FOff,
    mut set_iv: FSetIv,
) where
    FPath: Fn(&T) -> &crate::clip::Path,
    FClosed: Fn(&T) -> bool,
    FOff: Fn(usize) -> f64,
    FSetIv: FnMut(&mut T, Option<Vec<[f64; 2]>>),
{
    let polys: Vec<Vec<[f64; 2]>> = jobs
        .iter()
        .map(|j| path_f(path_of(j), rev, closed_of(j)))
        .collect();
    let mut per_job: Vec<Vec<f64>> = vec![vec![]; jobs.len()];
    let mut skipped = 0;
    for t in tabs {
        let mut best: Option<(usize, f64, f64)> = None; // job, distance less `off`, position along the path
        for (ji, pts) in polys.iter().enumerate() {
            if !closed_of(&jobs[ji]) {
                continue;
            }
            let mut cum = 0.0;
            for i in 1..pts.len() {
                let (a, b) = (pts[i - 1], pts[i]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l = dx.hypot(dy);
                if l > 0.0 {
                    let u = (((t[0] - a[0]) * dx + (t[1] - a[1]) * dy) / (l * l)).clamp(0.0, 1.0);
                    let d = (t[0] - a[0] - u * dx).hypot(t[1] - a[1] - u * dy);
                    if best.is_none_or(|bb| d - off(ji) < bb.1) {
                        best = Some((ji, d - off(ji), cum + u * l));
                    }
                }
                cum += l;
            }
        }
        match best {
            Some((ji, d, s)) if d + off(ji) <= reach => per_job[ji].push(s),
            _ => skipped += 1,
        }
    }
    for (ji, ss) in per_job.into_iter().enumerate() {
        if ss.is_empty() {
            set_iv(&mut jobs[ji], None);
            continue;
        }
        let pts = &polys[ji];
        let lp: f64 = (1..pts.len())
            .map(|i| (pts[i][0] - pts[i - 1][0]).hypot(pts[i][1] - pts[i - 1][1]))
            .sum();
        let len = (tab_w + dia).min(lp * 0.9);
        let mut iv: Vec<[f64; 2]> = Vec::new();
        for s in ss {
            let (a, b) = (s - len / 2.0, s + len / 2.0);
            if a < 0.0 {
                iv.push([0.0, b]);
                iv.push([lp + a, lp]);
            } else if b > lp {
                iv.push([a, lp]);
                iv.push([0.0, b - lp]);
            } else {
                iv.push([a, b]);
            }
        }
        iv.sort_by(|p, q| p[0].partial_cmp(&q[0]).unwrap());
        let mut merged: Vec<[f64; 2]> = Vec::new();
        for v in iv {
            match merged.last_mut() {
                Some(m) if v[0] <= m[1] => m[1] = m[1].max(v[1]),
                _ => merged.push(v),
            }
        }
        set_iv(&mut jobs[ji], Some(merged));
    }
    if skipped > 0 {
        use crate::toolpath::note::{Note, NoteCode, Unit};
        // the operation is named where the notes are gathered (`Note::for_op`)
        notes.push(
            Note::signed(tr_nf(
                skipped as u64,
                "⚠ {pre}{n} holding tab is left out: it is not on the outline. Move it onto the outline, or delete it.",
                "⚠ {pre}{n} holding tabs are left out: they are not on the outline. Move them onto the outline, or delete them.",
                &[("pre", &pre)],
            ))
            .code(NoteCode::ManualTabsOffOutline)
            .setting(crate::opkind::Setting::TabLayout)
            .value("tabs", skipped as f64, Unit::Count),
        );
    }
}

/// The tab intervals `iv`, measured along the closed path `before` (last point = first), measured instead from `start`, a point of that
/// path where the cut now begins (a helix moved to the middle of the longest edge, a ring linked to at depth). An interval that the new
/// start falls in is split in two, at the end and at the beginning of the path.
pub(in crate::toolpath) fn rebase(
    iv: &[[f64; 2]],
    before: &[[f64; 2]],
    start: [f64; 2],
) -> Vec<[f64; 2]> {
    let (q, seg, _) = nearest_on_ring(before, start);
    let mut cum = 0.0;
    for w in before.windows(2).take(seg) {
        cum += (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
    }
    let off = cum + (q[0] - before[seg][0]).hypot(q[1] - before[seg][1]);
    let len: f64 = before
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    if len <= 0.0 || off.abs() < 1e-9 || (len - off).abs() < 1e-9 {
        return iv.to_vec();
    }
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(iv.len() + 1);
    for &[a, b] in iv {
        let (a, b) = (a - off, b - off);
        if b <= 0.0 {
            out.push([a + len, b + len]);
        } else if a < 0.0 {
            out.push([a + len, len]);
            out.push([0.0, b]);
        } else {
            out.push([a, b]);
        }
    }
    out.sort_by(|p, q| p[0].total_cmp(&q[0]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [[f64; 2]; 5] = [
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 10.0],
        [0.0, 10.0],
        [0.0, 0.0],
    ];

    #[test]
    fn rebase_measures_from_the_new_start_and_splits_the_tab_over_it() {
        let iv = [[2.0, 8.0], [20.0, 24.0]];
        let got = rebase(&iv, &SQUARE, [5.0, 0.0]);
        assert_eq!(got, vec![[0.0, 3.0], [15.0, 19.0], [37.0, 40.0]]);
        // a start past the tabs moves each of them back to the end of the path
        assert_eq!(
            rebase(&iv, &SQUARE, [0.0, 5.0]),
            vec![[7.0, 13.0], [25.0, 29.0]]
        );
    }

    #[test]
    fn rebase_keeps_the_tabs_when_the_start_did_not_move() {
        let iv = [[2.0, 8.0], [20.0, 24.0]];
        assert_eq!(rebase(&iv, &SQUARE, [0.0, 0.0]), iv.to_vec());
    }

    /// (height, position) where the pass over `iv` on a path 100 mm long changes slope.
    fn stops(iv: &[[f64; 2]], z: f64) -> Vec<[f64; 2]> {
        Heights::new(iv, 100.0, -4.0, z, -6.0).stops
    }

    #[test]
    fn ramps_lie_outside_the_tab_and_every_pass_follows_one_slope() {
        let iv = [[20.0, 30.0], [70.0, 80.0]];
        let deep = [
            [0.0, -6.0],
            [14.0, -6.0],
            [20.0, -4.0],
            [30.0, -4.0],
            [36.0, -6.0],
            [64.0, -6.0],
            [70.0, -4.0],
            [80.0, -4.0],
            [86.0, -6.0],
            [100.0, -6.0],
        ];
        assert_eq!(stops(&iv, -6.0), deep);
        // the pass above it stops halfway down the same ramps
        let half = Heights::new(&iv, 100.0, -4.0, -5.0, -6.0);
        assert_eq!(half.at(17.0), -5.0);
        assert_eq!(half.at(33.0), -5.0);
        assert_eq!(half.at(50.0), -5.0);
    }

    #[test]
    fn a_path_can_start_on_a_ramp_or_on_a_tab() {
        // the ramp down from the tab runs over the start: it begins and ends at one height
        let h = Heights::new(&[[88.0, 98.0]], 100.0, -4.0, -6.0, -6.0);
        assert!((h.start() + 4.0 + 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(h.at(100.0), h.start());
        assert_eq!(h.at(4.0), -6.0);
        // the tab itself does, split in two by `rebase`
        let h = Heights::new(&[[0.0, 5.0], [95.0, 100.0]], 100.0, -4.0, -6.0, -6.0);
        assert_eq!([h.start(), h.at(100.0), h.at(5.0)], [-4.0; 3]);
        assert_eq!(h.at(50.0), -6.0);
    }

    #[test]
    fn between_tabs_close_together_half_is_still_cut_through() {
        let h = Heights::new(&[[10.0, 20.0], [28.0, 40.0]], 100.0, -4.0, -6.0, -6.0);
        assert_eq!(
            [h.at(20.0), h.at(22.0), h.at(26.0), h.at(28.0)],
            [-4.0, -6.0, -6.0, -4.0]
        );
        // tabs that touch or overlap are one
        let h = Heights::new(&[[10.0, 20.0], [15.0, 30.0]], 100.0, -4.0, -6.0, -6.0);
        assert_eq!([h.at(18.0), h.at(25.0)], [-4.0; 2]);
    }
}
