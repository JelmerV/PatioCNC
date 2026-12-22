//! Cut planning: job construction (`mk_jobs`), ring/profile ordering (`run_jobs`, `ring_order`),
//! start points, finishing passes, and cut execution via the fixed dressup slots (`dressup::*`).
use super::dressup::{
    self, corner_relief, entry as d_entry, lead as d_lead, tabs as d_tabs, CornerRelief,
    DepthEntry, DressupSettings, Role,
};
use super::geom::{
    clean_paths, component_of, dist2, group_by_component, inside_eo, narrowest_width,
    nearest_on_ring, nearest_order, off_lean, path_f, LEAN_TOL, S,
};
use super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::{num, to_fixed, tool_label};
use crate::clip::{self, Path};
use crate::model::*;
use crate::opkind::OpKind;

/// One contour to be cut, tagged with its geometric [`Role`], optional cached tab intervals,
/// and the effective cutter radius (`relief_r > 0`) when this job cuts a wall to size with corner relief.
#[derive(Clone)]
pub(super) struct Job {
    pub(super) p: Path,
    pub(super) closed: bool,
    pub(super) role: Role,
    pub(super) iv: Option<Option<Vec<[f64; 2]>>>,
    pub(super) relief_r: f64,
}

impl Job {
    pub(super) fn is_guard(&self) -> bool {
        !matches!(self.role, Role::PocketRing { gen, .. } if gen > 0)
    }
}

#[derive(Clone)]
pub(super) struct OpCtx {
    pub(super) kind: OpKind,
    pub(super) dia: f64,
    pub(super) so: f64,
    pub(super) plunge: f64,
    pub(super) feed: f64,
    pub(super) ramp: bool,
    pub(super) rev: bool,
    /// Helical entry: the circle's diameter (% of the tool) and the steepest angle (degrees).
    pub(super) helix: Option<(f64, f64)>,
    /// Adaptive clearing: the inner rings of a pocket have their corners rounded.
    pub(super) adapt: bool,
    pub(super) z0: f64,
    pub(super) sz: f64,
    pub(super) zs: Vec<f64>,
    pub(super) tabs_on: bool,
    pub(super) ztab: f64,
    pub(super) tab_w: f64,
    pub(super) tab_n: f64,
    /// Lead-in / lead-out arc radius in mm (0 = none).
    pub(super) lead: f64,
    /// Feed in tight corners, as a fraction of the normal feed (0 = no slowing).
    pub(super) slow: f64,
    /// Trochoidal clearing: loop radius and how far each loop moves on, mm.
    pub(super) troch: Option<(f64, f64)>,
    /// Corner relief style (dogbone or T-bone) on wall cuts; `None` = round.
    pub(super) corners: Option<CornerRelief>,
    /// The kernel share of the job accuracy (mm) when the operation cuts native shapes (CV3c): a wall's offset joins and
    /// thinning keep within it (`geom::Kernel`). `None`: the legacy 0.01 mm joins and 0.02 mm thinning, unchanged.
    pub(super) kern: Option<f64>,
}

impl OpCtx {
    pub(super) fn dressups(&self) -> DressupSettings {
        DressupSettings {
            dia: self.dia,
            so: self.so,
            plunge: self.plunge,
            feed: self.feed,
            ramp: self.ramp,
            helix: self.helix,
            z0: self.z0,
            sz: self.sz,
            tabs_on: self.tabs_on,
            ztab: self.ztab,
            tab_w: self.tab_w,
            tab_n: self.tab_n,
            lead: self.lead,
            troch: self.troch,
            corners: self.corners,
        }
    }
}

pub(super) fn mk_jobs_cancel(
    c: &OpCtx,
    region: &[Path],
    closed: &[Path],
    open: &[Path],
    rm: f64,
    cancel: &Cancel,
) -> Result<Vec<Job>, GenError> {
    let mut jb = Vec::new();
    let r = rm * S;
    match c.kind {
        OpKind::Online => {
            for p in closed {
                jb.push(Job {
                    p: p.clone(),
                    closed: true,
                    role: Role::Line,
                    iv: None,
                    relief_r: 0.0,
                });
            }
            for p in open {
                jb.push(Job {
                    p: p.clone(),
                    closed: false,
                    role: Role::Line,
                    iv: None,
                    relief_r: 0.0,
                });
            }
        }
        OpKind::Pocket => {
            let st2 = c.dia * c.so / 100.0 * S;
            let kern = super::geom::Kernel::of(c.kern);
            let mut cur = kern.off_raw(region, -r);
            // trochoidal: the ring along the wall is where the tool is buried in the full width of the slot, so that ring is cut as loops (moved in
            // by the loop radius so the loops just reach the wall); the rings inside it are plain, as they only take a light stepover. A plain ring
            // along the wall goes last, for the scallops the loops leave and the corners. A pocket too narrow for the loops is cut with plain rings.
            if let Some((rl, _)) = c.troch {
                // the loops reach the wall, so their ring takes the kernel's joins and thinning too (two offsets in a row: in the worst
                // case a little over the kernel share, within the job accuracy)
                let first = kern.off_raw(&clip::thin(&cur, LEAN_TOL), -rl * S);
                if !first.is_empty() {
                    for p in kern.clean(&cur) {
                        jb.push(Job {
                            p,
                            closed: true,
                            role: Role::PocketRing {
                                gen: 0,
                                entry: false,
                                skin: true,
                                loops: false,
                            },
                            iv: None,
                            relief_r: 0.0,
                        });
                    }
                    for p in kern.clean(&first) {
                        jb.push(Job {
                            p,
                            closed: true,
                            role: Role::PocketRing {
                                gen: 1,
                                entry: true,
                                skin: false,
                                loops: true,
                            },
                            iv: None,
                            relief_r: 0.0,
                        });
                    }
                    // like the plain rings below, each ring is offset from the thinned one before (`off_lean`)
                    let mut ring = off_lean(&first, -st2);
                    let mut gen = 2usize;
                    while !ring.is_empty() && gen < 500 {
                        cancel.check()?;
                        let q = clean_paths(&ring);
                        if q.is_empty() {
                            break;
                        }
                        for p in q {
                            jb.push(Job {
                                p,
                                closed: true,
                                role: Role::PocketRing {
                                    gen,
                                    entry: false,
                                    skin: false,
                                    loops: false,
                                },
                                iv: None,
                                relief_r: 0.0,
                            });
                        }
                        gen += 1;
                        ring = off_lean(&ring, -st2);
                    }
                    return Ok(jb);
                }
            }
            for gen in 0..500 {
                cancel.check()?;
                if cur.is_empty() {
                    break;
                }
                // adaptive: the rings inside the first round their corners (out, then back in, with round joins on the way in), so the tool
                // does not meet a sudden wedge of material where a ring turns sharply; the ring is never moved by more than a little
                let shown = if c.adapt && gen > 0 {
                    let k = (c.dia * S * 0.25).min(st2 * 4.0);
                    let opened = off_lean(&off_lean(&cur, -k), k);
                    // a part too thin to survive the rounding (a narrow finger of the pocket) keeps its own ring, so nothing is left uncut:
                    // the corners' slivers are within 0.42 k of the rounded outline, anything farther out is such a part
                    let grown = off_lean(&opened, 0.5 * k);
                    let mut all = opened;
                    all.extend(clip::boolean(
                        clip::BoolKind::Difference,
                        &clip::simplify_even_odd(&cur),
                        &grown,
                    ));
                    all
                } else {
                    cur.clone()
                };
                // only the first ring is the wall: the rings inside it keep the legacy thinning, which is cheaper
                let thin = if gen == 0 {
                    kern
                } else {
                    super::geom::Kernel::of(None)
                };
                let q = thin.clean(if shown.is_empty() { &cur } else { &shown });
                if q.is_empty() {
                    break;
                }
                for p in q {
                    jb.push(Job {
                        p,
                        closed: true,
                        role: Role::PocketRing {
                            gen,
                            entry: false,
                            skin: false,
                            loops: false,
                        },
                        iv: None,
                        relief_r: 0.0,
                    });
                }
                // each ring is offset from the one before, thinned first: unthinned, the points pile up ring after ring and the
                // offsets slow down (`off_lean`)
                cur = off_lean(&cur, -st2);
            }
        }
        _ => {
            let inside = c.kind != OpKind::Outside;
            let mut q = super::geom::Kernel::of(c.kern).off(region, if inside { -r } else { r });
            // Holes first, then ascending size, so a part is never freed before its holes are cut.
            q.sort_by(|a, b| {
                let (aa, ab) = (clip::area(a), clip::area(b));
                let (ka, kb) = (if aa < 0.0 { 0 } else { 1 }, if ab < 0.0 { 0 } else { 1 });
                ka.cmp(&kb).then(
                    aa.abs()
                        .partial_cmp(&ab.abs())
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
            });
            if inside {
                q.sort_by(|a, b| {
                    clip::area(a)
                        .abs()
                        .partial_cmp(&clip::area(b).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
            for p in q {
                jb.push(Job {
                    p,
                    closed: true,
                    role: Role::Profile { inside },
                    iv: None,
                    relief_r: 0.0,
                });
            }
        }
    }
    Ok(jb)
}

/// Where a job's cutting starts (mm): the first point of its path, or the last when the path is cut the other way round.
fn entry_pt(j: &Job, rev: bool) -> [f64; 2] {
    let q = if rev && j.closed {
        j.p.last()
    } else {
        j.p.first()
    };
    q.map(|q| [q[0] as f64 / S, q[1] as f64 / S])
        .unwrap_or([0.0, 0.0])
}

/// The depths the finishing pass of the walls goes to, from the depths of the passes before it (`zs`, below the top, the last one the
/// bottom), the tool's cut length (`flute`, 0 = unknown) and what the operation asks (`want`, `OpParams::f_pass`). The second value is
/// true when a step was made shallower than asked because the flutes do not reach that deep.
/// - `None`: the whole depth at once when the cut length is known and reaches it, else the depths of the passes before.
/// - `Some(0)`: the whole depth at once; `Some(v)`: even steps of at most `v`. Never deeper than the cut length, when it is known.
pub fn finish_depths(zs: &[f64], flute: f64, want: Option<f64>) -> (Vec<f64>, bool) {
    let Some(&bottom) = zs.last() else {
        return (vec![], false);
    };
    let depth = -bottom;
    let step = match want {
        None => {
            return (
                if flute > 0.0 && depth <= flute + 1e-9 {
                    vec![bottom]
                } else {
                    zs.to_vec()
                },
                false,
            )
        }
        Some(v) if v > 1e-6 => v,
        Some(_) => depth,
    };
    let limited = flute > 0.0 && step > flute + 1e-9 && depth > flute + 1e-9;
    let step = if flute > 0.0 { step.min(flute) } else { step };
    if depth <= step + 1e-9 {
        return (vec![bottom], limited);
    }
    let n = (depth / step - 1e-9).ceil().max(1.0) as usize;
    (
        (1..=n)
            .map(|i| {
                if i == n {
                    bottom
                } else {
                    bottom * i as f64 / n as f64
                }
            })
            .collect(),
        limited,
    )
}

/// The steps of a finishing pass: its depths (`finish_depths`), whether the operation chose them (the comment counts them) and the
/// operation's index (for the comment).
pub(super) struct FinishSteps<'a> {
    pub(super) depths: &'a [f64],
    pub(super) own: bool,
    pub(super) op: usize,
}

/// The finishing pass of walls the depth passes left stock on, at the depths of `steps`: each step only takes the thin stock off,
/// so it can go deeper than the passes before it.
pub(super) fn finish_pass(
    b: &mut PathBuilder,
    c: &OpCtx,
    fin: &mut [Job],
    region: &[Path],
    steps: FinishSteps<'_>,
    cancel: &Cancel,
) -> Result<(), GenError> {
    let FinishSteps {
        depths: fz,
        own,
        op: k,
    } = steps;
    if fin.is_empty() || fz.is_empty() {
        return Ok(());
    }
    b.op_comment(format!(
        "Operation {}: finishing pass to size{}",
        k + 1,
        if fz.len() == 1 {
            ", full depth".to_string()
        } else if own {
            format!(", {} steps", fz.len())
        } else {
            String::new()
        }
    ));
    let guard: Vec<Path> = fin
        .iter()
        .filter(|j| j.is_guard())
        .map(|j| j.p.clone())
        .collect();
    run_jobs(b, c, fin, region, fz, &guard, cancel)
}

/// The order in which one piece of a pocket's rings are cut: each ring right after the one next to it on the outside (its parent, the ring it
/// starts beside), so the tool can step on to it at depth. A ring always comes after its parent, which is all the plunging into the
/// parent's slot needs.
fn ring_order(
    jobs: &[Job],
    all: &[usize],
    rev: bool,
    cancel: &Cancel,
) -> Result<Vec<usize>, GenError> {
    let gen_of = |i: usize| match jobs[i].role {
        Role::PocketRing { gen, .. } => gen,
        _ => 0,
    };
    let is_skin = |i: usize| matches!(jobs[i].role, Role::PocketRing { skin: true, .. });
    // the plain ring along the walls (trochoidal clearing) comes last
    let skin: Vec<usize> = all.iter().copied().filter(|&i| is_skin(i)).collect();
    let group: Vec<usize> = all.iter().copied().filter(|&i| !is_skin(i)).collect();
    let group = &group[..];
    let n = group.len();
    let starts: Vec<[f64; 2]> = group.iter().map(|&i| entry_pt(&jobs[i], rev)).collect();
    let paths: Vec<Vec<[f64; 2]>> = group
        .iter()
        .map(|&i| path_f(&jobs[i].p, false, true))
        .collect();
    let near = |k: usize, from: [f64; 2]| {
        if paths[k].len() > 1 {
            nearest_on_ring(&paths[k], from).2
        } else {
            f64::INFINITY
        }
    };
    let mut parent: Vec<Option<usize>> = vec![None; n];
    for j in 0..n {
        // each ring measures its distance to every ring before it: a check per ring
        cancel.check()?;
        let g = gen_of(group[j]);
        let best = |cands: &mut dyn Iterator<Item = usize>| {
            cands
                .map(|k| (k, near(k, starts[j])))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| k)
        };
        parent[j] = best(&mut (0..j).filter(|&k| gen_of(group[k]) + 1 == g))
            .or_else(|| best(&mut (0..j).filter(|&k| gen_of(group[k]) < g)));
    }
    let mut kids: Vec<Vec<usize>> = vec![vec![]; n];
    let mut order = Vec::with_capacity(n);
    for j in 0..n {
        if let Some(k) = parent[j] {
            kids[k].push(j);
        }
    }
    let mut stack: Vec<usize> = (0..n).rev().filter(|&j| parent[j].is_none()).collect();
    while let Some(j) = stack.pop() {
        order.push(group[j]);
        for &k in kids[j].iter().rev() {
            stack.push(k);
        }
    }
    order.extend(skin);
    Ok(order)
}

/// Cuts the jobs of one operation. The order keeps the tool's travel short: a pocket goes region by region (each depth pass
/// starts at the region nearest to where the tool is), and profiles go nearest first, but never before something inside them (holes and
/// parts inside another part are cut before the part around them).
/// A pocket cuts each depth pass over all its rings; the other kinds cut all depths of one job, then the next.
pub(super) fn run_jobs(
    b: &mut PathBuilder,
    c: &OpCtx,
    jobs: &mut [Job],
    region: &[Path],
    zs: &[f64],
    guard: &[Path],
    cancel: &Cancel,
) -> Result<(), GenError> {
    run_jobs_checked(
        b,
        c,
        jobs,
        region,
        zs,
        guard,
        RunChecks { link: None, cancel },
    )
}

/// What a run of cuts checks as it goes: the links at depth (V-carve clearing, `None` for the plain rules) and the cancellation.
pub(super) struct RunChecks<'a, 'l> {
    pub(super) link: Option<&'a d_entry::LinkCheck<'l>>,
    pub(super) cancel: &'a Cancel,
}

/// Like [`run_jobs`], with the links at depth checked by `checks.link` (V-carve clearing). Checks `checks.cancel` before every cut
/// and in its ordering loops; a cancelled run returns `Err(Cancelled)` with the builder half filled, for the caller to drop.
pub(super) fn run_jobs_checked(
    b: &mut PathBuilder,
    c: &OpCtx,
    jobs: &mut [Job],
    region: &[Path],
    zs: &[f64],
    guard: &[Path],
    checks: RunChecks<'_, '_>,
) -> Result<(), GenError> {
    let RunChecks {
        link: link_check,
        cancel,
    } = checks;
    if c.kind == OpKind::Pocket {
        let groups = if jobs.len() > 1 {
            let starts: Vec<[f64; 2]> = jobs.iter().map(|j| entry_pt(j, c.rev)).collect();
            group_by_component(&component_of(region, &starts))
        } else {
            vec![(0..jobs.len()).collect()]
        };
        // the first ring cut in a piece has no cleared ring beside it, whatever its generation
        if !jobs
            .iter()
            .any(|j| matches!(j.role, Role::PocketRing { skin: true, .. }))
        {
            for g in &groups {
                if let Some(&f) = g.first() {
                    if let Role::PocketRing { gen, .. } = &mut jobs[f].role {
                        *gen = 0;
                    }
                }
            }
        }
        // the helical entry's room: inside the outermost rings, outside the rings around islands
        let g0: Vec<Path> = jobs
            .iter()
            .filter(|j| j.is_guard())
            .map(|j| j.p.clone())
            .collect();
        let guard = &g0[..];
        let orders: Vec<Vec<usize>> = groups
            .iter()
            .map(|g| {
                if g.len() > 1 && g.len() <= 2000 {
                    ring_order(jobs, g, c.rev, cancel)
                } else {
                    Ok(g.clone())
                }
            })
            .collect::<Result<_, _>>()?;
        for &z in zs {
            let order: Vec<usize> = if groups.len() > 1 {
                let gs: Vec<[f64; 2]> = groups
                    .iter()
                    .map(|g| entry_pt(&jobs[g[0]], c.rev))
                    .collect();
                nearest_order(&gs, [b.cur[0], b.cur[1]])
            } else {
                (0..groups.len()).collect()
            };
            b.link_ok = true;
            for gi in order {
                for &ji in &orders[gi] {
                    cancel.check()?;
                    cut_checked(b, c, &mut jobs[ji], &[z], guard, region, link_check);
                }
            }
            b.link_ok = false;
            if b.last_ring.take().is_some() {
                b.rapid(None, None, Some(c.sz), MoveKind::Retract);
            }
        }
        return Ok(());
    }
    // inside-before-outside: job i must wait for every other job whose start lies within it (only for profiles; a line has no inside)
    let n = jobs.len();
    if !(2..=600).contains(&n) || matches!(jobs[0].role, Role::Line) {
        for j in jobs.iter_mut() {
            cancel.check()?;
            cut(b, c, j, zs, guard, region);
        }
        return Ok(());
    }
    let starts: Vec<[f64; 2]> = jobs.iter().map(|j| entry_pt(j, c.rev)).collect();
    let mut waits_for: Vec<Vec<usize>> = vec![vec![]; n];
    for i in 0..n {
        // each closed job tests every other job's start against its path
        cancel.check()?;
        if !jobs[i].closed {
            continue;
        }
        for k in 0..n {
            if k != i && inside_eo(std::slice::from_ref(&jobs[i].p), starts[k][0], starts[k][1]) {
                waits_for[i].push(k);
            }
        }
    }
    let mut done = vec![false; n];
    for _ in 0..n {
        let at = [b.cur[0], b.cur[1]];
        let pick = (0..n)
            .filter(|&i| !done[i] && waits_for[i].iter().all(|&k| done[k]))
            .min_by(|&a, &b| {
                dist2(starts[a], at)
                    .partial_cmp(&dist2(starts[b], at))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            // two paths that contain each other's start (overlapping shapes): the plain order breaks the tie
            .or_else(|| (0..n).find(|&i| !done[i]));
        let Some(i) = pick else { break };
        cancel.check()?;
        done[i] = true;
        cut(b, c, &mut jobs[i], zs, guard, region);
    }
    Ok(())
}

/// Manual tabs: put each tab on the closest closed toolpath and turn it into a length interval along that path.
pub(super) fn assign_manual_tabs(
    c: &OpCtx,
    jobs: &mut [Job],
    tabs: &[[f64; 2]],
    notes: &mut Vec<super::note::Note>,
    pre: &str,
) {
    d_tabs::assign_manual(
        c.dia,
        c.tab_w,
        c.dia + 1.0,
        c.rev,
        jobs,
        tabs,
        notes,
        pre,
        |j| &j.p,
        |j| j.closed,
        |j, iv| j.iv = Some(iv),
    );
}

/// With a finishing pass, the tabs are placed on its to-size paths (the outline of the part) and the depth passes put theirs where those are.
/// Spaced along each path of its own, from a start of its own, the finishing pass's tabs could fall between those of the depth passes and
/// cut through every one they left, while the depth passes had already cut through its own; and a depth-pass path (offset by the stock
/// left on the walls) can be too short for a tab where the to-size path holds one. A depth-pass path no tab is near gets none. Runs before
/// the depth passes; manual tabs are already in place on both.
pub(super) fn tabs_on_size(b: &mut PathBuilder, c: &OpCtx, jobs: &mut [Job], fin: &mut [Job]) {
    if !c.tabs_on || fin.is_empty() {
        return;
    }
    let s = c.dressups();
    let first = b.marks.len();
    let mut placed = false;
    for j in fin.iter_mut() {
        if j.iv.is_some() || !j.closed || !matches!(j.role, Role::Profile { .. } | Role::Line) {
            continue;
        }
        placed = true;
        let pts = path_f(&j.p, c.rev, j.closed);
        d_tabs::resolve_intervals(b, &s, &mut j.iv, &pts);
    }
    if !placed {
        return;
    }
    let mids: Vec<[f64; 2]> = b.marks[first..].iter().map(|m| m.mid).collect();
    // the depth passes run at most 2 mm (the stock left on the walls) outside the finishing pass
    d_tabs::assign_manual(
        c.dia,
        c.tab_w,
        c.dia + 3.0,
        c.rev,
        jobs,
        &mids,
        &mut Vec::new(),
        "",
        |j| &j.p,
        |j| j.closed,
        |j, iv| {
            if j.iv.is_none() && j.closed {
                j.iv = Some(iv);
            }
        },
    );
}

/// The start points placed on an operation's shapes (mm).
pub(super) fn start_points(shapes: &[super::input::Contour]) -> Vec<[f64; 2]> {
    shapes.iter().filter_map(|l| l.start_point()).collect()
}

/// Each closed profile ring nearest to a start point (within `reach` mm of it) begins at the point of its path nearest to that start, in the
/// direction it is cut (`rev`: the path is cut backwards, so the start goes last). A ring keeps the start nearest to it.
pub(super) fn apply_starts(jobs: &mut [Job], starts: &[[f64; 2]], reach: f64, rev: bool) {
    if starts.is_empty() {
        return;
    }
    let mut best: Vec<Option<([f64; 2], f64)>> = vec![None; jobs.len()];
    for &s in starts {
        let mut pick: Option<(usize, f64)> = None;
        for (j, job) in jobs.iter().enumerate() {
            if !job.closed || matches!(job.role, Role::PocketRing { .. }) || job.p.len() < 3 {
                continue;
            }
            let (_, _, d) = nearest_on_ring(&path_f(&job.p, false, true), s);
            if d <= reach && pick.is_none_or(|(_, b)| d < b) {
                pick = Some((j, d));
            }
        }
        if let Some((j, d)) = pick {
            if best[j].is_none_or(|(_, b)| d < b) {
                best[j] = Some((s, d));
            }
        }
    }
    for (job, b) in jobs.iter_mut().zip(best) {
        let Some((s, _)) = b else { continue };
        let (q, seg, _) = nearest_on_ring(&path_f(&job.p, false, true), s);
        job.p = path_from(&job.p, seg, q, rev);
    }
}

/// A closed path (no repeated last point) made to begin at `q`, a point on its edge `seg` (from point `seg` to the next): `q` is put in as
/// a point unless it is one already. With `rev` the path is cut backwards from its last point, so `q` goes last instead.
fn path_from(p: &Path, seg: usize, q: [f64; 2], rev: bool) -> Path {
    let n = p.len();
    let qi = [(q[0] * S).round() as i64, (q[1] * S).round() as i64];
    let near = |a: clip::Pt| (a[0] - qi[0]).abs() <= 1 && (a[1] - qi[1]).abs() <= 1;
    let (a, b) = (seg % n, (seg + 1) % n);
    let mut v: Path = Vec::with_capacity(n + 1);
    if near(p[a]) || near(p[b]) {
        let from = if near(p[a]) { a } else { b };
        for k in 0..n {
            v.push(p[(from + k) % n]);
        }
    } else {
        v.push(qi);
        for k in 1..=n {
            v.push(p[(a + k) % n]);
        }
    }
    if rev {
        v.rotate_left(1);
    }
    v
}

/// Executes one cut by filling the fixed dressup slots (lead -> entry -> body) in `dressup::choose_*` order.
pub(super) fn cut(
    b: &mut PathBuilder,
    c: &OpCtx,
    job: &mut Job,
    zl: &[f64],
    guard: &[Path],
    region: &[Path],
) {
    cut_checked(b, c, job, zl, guard, region, None);
}

fn cut_checked(
    b: &mut PathBuilder,
    c: &OpCtx,
    job: &mut Job,
    zl: &[f64],
    guard: &[Path],
    region: &[Path],
    link_check: Option<&d_entry::LinkCheck<'_>>,
) {
    let s = c.dressups();
    let mut pts = path_f(&job.p, c.rev, job.closed);
    // tab intervals given before the cut (manual tabs, the finishing pass's) are measured from the path's first point
    let given = matches!(job.iv, Some(Some(_))).then(|| pts.clone());
    let slots = dressup::choose_cut(job.role, job.closed, pts.len(), zl.len(), b.link_ok, &s);

    // 1. Lead slot
    let lead = slots.try_lead.and_then(|waste_inside| {
        let l = d_lead::make_lead(&pts, guard, waste_inside, s.lead);
        if l.is_none() {
            b.lead_skipped += 1;
        }
        l
    });

    // 2. Helix entry slot (suppressed when lead was placed)
    let helix = if lead.is_none() {
        slots.try_helix.and_then(|waste_inside| {
            let (pct, _) = s.helix?;
            let h = d_entry::fit_helix(&mut pts, guard, waste_inside, s.dia, pct);
            if h.is_none() {
                b.helix_skipped += 1;
            }
            h
        })
    } else {
        None
    };

    // 3. Link-at-depth slot (suppressed when lead or helix was placed)
    let linked = slots.try_link
        && lead.is_none()
        && helix.is_none()
        && d_entry::try_link(b, &s, &mut pts, zl[0], &c.zs, guard, link_check);

    // the helix or the link may have moved the start: the given tabs stay where they were on the path
    let mut iv = job.iv.clone();
    if let (Some(before), Some(Some(v))) = (&given, &mut iv) {
        if job.closed && before.first() != pts.first() {
            *v = d_tabs::rebase(v, before, pts[0]);
        }
    }

    // Corner relief targets aligned to the finalized `pts` (only on wall-to-size jobs with `relief_r > 0`).
    let reliefs =
        if let (Some(style), Some(cut_inside)) = (s.corners, corner_relief::cut_side(job.role)) {
            if job.closed && job.relief_r > 1e-6 && !region.is_empty() {
                let dc = corner_relief::find_design_corners(region, cut_inside);
                corner_relief::match_reliefs(&pts, &dc, job.relief_r, style)
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

    let mut pz = d_entry::initial_prev_z(job.role, s.ramp, zl, &c.zs);
    if !linked {
        let start = lead.as_ref().map(|l| l.s).unwrap_or(pts[0]);
        d_entry::emit_approach(b, &s, start, pz);
    } else {
        b.pn = 0;
    }

    // Per-depth execution (rows 4–7 of the precedence table)
    let mut at_end = false;
    for &z in zl {
        b.pn =
            c.zs.iter()
                .position(|&q| q == z)
                .map(|i| i + 1)
                .unwrap_or(0) as u32;
        let tiv = if dressup::tabs_due(job.role, job.closed, z, &s) {
            d_tabs::resolve_intervals(b, &s, &mut iv, &pts)
        } else {
            None
        };
        // a lead into a start that lies inside a tab runs at the tab's top, like the start of the pass
        let lead_z = match &tiv {
            Some(v) if d_tabs::starts_in_tab(v) => s.ztab.max(z),
            _ => z,
        };
        if let Some(l) = &lead {
            d_lead::emit_in(b, l, &s, pz, lead_z);
        }
        let depth_entry = dressup::choose_depth(
            job.role,
            job.closed,
            pts.len(),
            lead.is_some(),
            helix.is_some(),
            tiv.is_some(),
            c.zs.last() == Some(&z),
            zl.last() == Some(&z),
            &s,
        );
        match depth_entry {
            DepthEntry::Tabs => {
                if let Some(iv) = &tiv {
                    d_tabs::emit_pass(b, &s, &pts, z, iv, &reliefs);
                }
            }
            DepthEntry::Helix => {
                if let (Some(h), Some((_, ang))) = (&helix, s.helix) {
                    d_entry::emit_helix(b, &s, h, ang, pts[0], pz, z);
                    dressup::emit_body(b, &s, job.role, &pts, z, &reliefs);
                }
            }
            DepthEntry::Ramp { level_lap } => {
                d_entry::emit_ramp(b, &s, &pts, pz, z, &reliefs);
                if level_lap {
                    b.lap = true;
                    dressup::emit_body(b, &s, job.role, &pts, z, &reliefs);
                    b.lap = false;
                }
            }
            DepthEntry::Plunge => {
                if !linked {
                    b.feed(None, None, Some(s.z0 + z), s.plunge, MoveKind::Plunge);
                }
                if at_end {
                    let r: Vec<[f64; 2]> = pts.iter().rev().copied().collect();
                    dressup::emit_body(b, &s, Role::Line, &r, z, &[]);
                } else {
                    dressup::emit_body(b, &s, job.role, &pts, z, &reliefs);
                }
                if !job.closed {
                    at_end = !at_end;
                }
            }
        }
        if let Some(l) = &lead {
            d_lead::emit_out(b, l, &s, lead_z);
        }
        pz = z;
    }

    // inside a pocket the tool stays down for the next ring to link to (run_jobs lifts it when the rings are done)
    if b.link_ok && matches!(job.role, Role::PocketRing { .. }) && zl.len() == 1 {
        b.last_ring = Some((zl[0], pts));
    } else {
        b.last_ring = None;
        b.rapid(None, None, Some(s.sz), MoveKind::Retract);
    }
}

/// Why an operation that should cut something produced no toolpath, in words that tell the user what to change. `None` when it is not a case
/// we can name (the caller then says what it always said).
#[allow(clippy::too_many_arguments)]
pub(super) fn no_toolpath_reason(
    alternatives: &[super::input::ToolChoice],
    k: usize,
    kind: OpKind,
    tool: &Tool,
    region: &[Path],
    closed: &[Path],
    ku: f64,
    un: &str,
) -> Option<super::note::Note> {
    use super::note::{Note, NoteCode, Unit};
    use crate::opkind::Setting;
    if !matches!(kind, OpKind::Pocket | OpKind::Inside) {
        return None;
    }
    let pre = format!("Op {}: ", k + 1);
    let kname = if kind == OpKind::Pocket {
        "Pocket"
    } else {
        "Profile inside"
    };
    let fl = |v: f64| num(to_fixed(v / ku, if ku == 1.0 { 2 } else { 4 }));
    let tname = if tool.name.is_empty() {
        "tool".to_string()
    } else {
        tool_label(&tool.name)
    };
    if closed.is_empty() || region.is_empty() {
        return Some(
            Note::of_op(k, format!("{pre}{kname} needs closed shapes, and this operation has none (open lines cannot be pocketed: close them, or use Profile on the line)."))
                .code(NoteCode::NeedsClosedShapes)
                .setting(Setting::Shapes),
        );
    }
    let width = narrowest_width(region, tool.dia);
    // the biggest cutter of the same kind (flat, ball...) in the project that does fit (`OpInput::alternatives`: already of that kind)
    let fits = alternatives
        .iter()
        .filter(|t| t.dia > 0.0 && t.dia <= width - 0.05)
        .max_by(|a, b| a.dia.total_cmp(&b.dia));
    let advice = match fits {
        Some(t) => format!("Use a tool of {} {un} or less (your {} fits), or make the shape bigger.", fl(width), tool_label(&t.name)),
        None => format!("Use a tool of {} {un} or less (none of your tools is that small), or make the shape bigger.", fl(width)),
    };
    Some(
        Note::of_op(k, format!("{pre}{kname}: the {tname} is {} {un} wide, but the shape is only about {} {un} wide at its narrowest, so the tool does not fit inside. {advice}", fl(tool.dia), fl(width)))
            .code(NoteCode::ToolTooWideForShape)
            .setting(Setting::Tool)
            .tool(crate::role::ToolRole::Main, Some(&tool.id))
            .value("diameter", tool.dia, Unit::Mm)
            .value("width", width, Unit::Mm),
    )
}

#[cfg(test)]
mod tests;
