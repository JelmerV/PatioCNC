//! Holding tabs dressup: automatic tab interval computation, manual tab assignment and lifted tab passes.
use super::super::geom::{inside_eo, nearest_on_ring, path_f, point_at, S};
use super::super::oppath::{Item, MoveKind, PathBuilder};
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

/// Emits one depth pass at `z` that lifts over each holding tab interval in `iv` (`MoveKind::TabUp` / `TabDown`).
/// Any corner relief follows the body's Z (cut at `ztab` when the corner falls inside a tab).
pub(in crate::toolpath) fn emit_pass(
    b: &mut PathBuilder,
    s: &DressupSettings,
    pts: &[[f64; 2]],
    z: f64,
    iv: &[[f64; 2]],
    reliefs: &[Vec<super::Way>],
) {
    level(b, s, pts, reliefs);
    let mut cum = vec![0.0];
    for i in 1..pts.len() {
        let l = cum[i - 1] + (pts[i][0] - pts[i - 1][0]).hypot(pts[i][1] - pts[i - 1][1]);
        cum.push(l);
    }
    // a tab over the start of a closed path (an interval from 0, and one to the end): the pass starts and ends on top of it, so the
    // tool never goes down to `z` inside the tab
    let total = cum.last().copied().unwrap_or(0.0);
    let wrapped = starts_in_tab(iv);
    let mut bps: Vec<(f64, bool)> = Vec::new();
    for [a, bpt] in iv {
        if !(wrapped && *a <= 1e-9) {
            bps.push((*a, true));
        }
        if !(wrapped && *bpt >= total - 1e-9) {
            bps.push((*bpt, false));
        }
    }
    let (mut bi, mut cur) = (0usize, wrapped);
    b.feed(
        None,
        None,
        Some(s.z0 + if cur { s.ztab } else { z }),
        s.plunge,
        MoveKind::Plunge,
    );
    for i in 1..pts.len() {
        while bi < bps.len() && bps[bi].0 <= cum[i] + 1e-9 {
            let (pos, t) = bps[bi];
            bi += 1;
            let d = cum[i] - cum[i - 1];
            let u = if d != 0.0 {
                (pos - cum[i - 1]) / d
            } else {
                0.0
            };
            let x = pts[i - 1][0] + (pts[i][0] - pts[i - 1][0]) * u;
            let y = pts[i - 1][1] + (pts[i][1] - pts[i - 1][1]) * u;
            b.feed(
                Some(x),
                Some(y),
                Some(s.z0 + if cur { s.ztab } else { z }),
                s.feed,
                MoveKind::Cut,
            );
            cur = t;
            b.feed(
                None,
                None,
                Some(s.z0 + if cur { s.ztab } else { z }),
                s.plunge,
                if cur {
                    MoveKind::TabUp
                } else {
                    MoveKind::TabDown
                },
            );
        }
        let zh = s.z0 + if cur { s.ztab } else { z };
        b.feed(
            Some(pts[i][0]),
            Some(pts[i][1]),
            Some(zh),
            s.feed,
            MoveKind::Cut,
        );
        for &way in reliefs.get(i).into_iter().flatten() {
            // a corner inside a tab (one over the start included: the pass stays on top of it to the end) is relieved at the tab's top
            super::emit_relief(b, s, pts[i], way, zh);
        }
    }
}

/// Whether the path starts inside a tab (an interval from its first point): the pass then starts on top of the tab, and so does any
/// lead-in to it.
pub(in crate::toolpath) fn starts_in_tab(iv: &[[f64; 2]]) -> bool {
    iv.iter().any(|v| v[0] <= 1e-9 && v[1] > 1e-9)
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
                "{pre}{n} manual tab is not on the outline, skipped.",
                "{pre}{n} manual tabs are not on the outline, skipped.",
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
        assert!(starts_in_tab(&got));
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
        assert!(!starts_in_tab(&iv));
    }
}
