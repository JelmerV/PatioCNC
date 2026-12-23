//! Runs an operation's contours in order. A piece (one pocket, or one contour of a profile) is finished before the next one
//! starts: all its depth passes, then its finishing pass. What lies inside a shape goes before the shape, and the pieces follow
//! each other the way `order` lays the route.
use super::dressup::{entry as d_entry, Role};
use super::geom::{component_of, dist2, inside_eo, nearest_on_ring, path_f, S};
use super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::order::{visit_order, Place};
use super::plan::{cut, Job, OpCtx};
use crate::clip::{self, Path};
use crate::opkind::OpKind;

/// Cuts that belong together in depth: the depth passes, the finishing pass, or one layer whose contours are its own (a cone's
/// width and a V-carve's floor change with the depth). An operation's stages run in order on each of its pieces.
pub(super) struct Stage<'a> {
    pub(super) jobs: Vec<Job>,
    /// The depths each job is cut at, below the top.
    pub(super) zs: &'a [f64],
    /// The region the jobs were made from, and how far (mm) they run from its edges.
    pub(super) region: &'a [Path],
    pub(super) offset: f64,
    /// The contours that say on which side the tool may be, where `jobs` are only some of them; empty: those of `jobs`.
    pub(super) whole: &'a [Path],
    /// Checks the links at depth (V-carve clearing); `None` for the plain rules.
    pub(super) link: Option<&'a d_entry::LinkCheck<'a>>,
    /// The comment where this stage starts, for an operation that has more than one kind.
    pub(super) title: Option<String>,
}

impl<'a> Stage<'a> {
    pub(super) fn new(jobs: Vec<Job>, zs: &'a [f64], region: &'a [Path], offset: f64) -> Self {
        Stage {
            jobs,
            zs,
            region,
            offset,
            whole: &[],
            link: None,
            title: None,
        }
    }
}

/// What a stage cuts in one go: a contour, or the rings of one pocket in the order they are cut.
struct Unit {
    jobs: Vec<usize>,
    /// The job whose path is its outline.
    outline: usize,
}

/// Where in `stages` a unit is: stage, unit.
type At = (usize, usize);

/// The finishing pass of the walls (no jobs: there is none): its depths (`finish_depths`), whether the operation chose them (the
/// comment then counts them), the stock the depth passes leave for it (mm) and the operation's index (for the comments).
pub(super) struct Finish<'a> {
    pub(super) jobs: Vec<Job>,
    /// Every contour of the walls, where `jobs` leaves some out (`Stage::whole`).
    pub(super) whole: &'a [Path],
    pub(super) leave: f64,
    pub(super) depths: &'a [f64],
    pub(super) own: bool,
    pub(super) op: usize,
}

/// The depth passes of an operation, then the finishing pass of walls they left stock on, at its own depths: each of its steps only
/// takes the thin stock off, so it can go deeper than the passes before it.
pub(super) fn run_with_finish(
    b: &mut PathBuilder,
    c: &OpCtx,
    rough: Vec<Job>,
    zs: &[f64],
    region: &[Path],
    fin: Finish,
    cancel: &Cancel,
) -> Result<(), GenError> {
    // half the cutter is the most a contour keeps from the walls (a ball at less than its radius keeps less)
    let mut stages = vec![Stage::new(rough, zs, region, c.dia / 2.0 + fin.leave)];
    if !fin.jobs.is_empty() && !fin.depths.is_empty() {
        let n = fin.op + 1;
        let steps = match fin.depths.len() {
            1 => ", full depth".to_string(),
            k if fin.own => format!(", {k} steps"),
            _ => String::new(),
        };
        stages[0].title = Some(format!("Operation {n}: depth passes"));
        let mut s = Stage::new(fin.jobs, fin.depths, region, c.dia / 2.0);
        s.whole = fin.whole;
        s.title = Some(format!("Operation {n}: finishing pass to size{steps}"));
        stages.push(s);
    }
    run_stages(b, c, stages, cancel)
}

/// Cuts one stage: [`run_stages`] of it alone.
pub(super) fn run_jobs(
    b: &mut PathBuilder,
    c: &OpCtx,
    jobs: Vec<Job>,
    region: &[Path],
    zs: &[f64],
    cancel: &Cancel,
) -> Result<(), GenError> {
    run_stages(b, c, vec![Stage::new(jobs, zs, region, 0.0)], cancel)
}

/// Cuts the stages of one operation, piece by piece: every stage of one piece, then the next piece. Checks `cancel` before every
/// cut and in the ordering loops; a cancelled run returns `Err(Cancelled)` with the builder half filled, for the caller to drop.
pub(super) fn run_stages(
    b: &mut PathBuilder,
    c: &OpCtx,
    mut stages: Vec<Stage>,
    cancel: &Cancel,
) -> Result<(), GenError> {
    let pocket = c.kind == OpKind::Pocket;
    // the contours that say on which side the tool may be: a pocket's outermost rings, every contour of a profile
    let mut units: Vec<Vec<Unit>> = Vec::with_capacity(stages.len());
    let mut guards: Vec<Vec<Path>> = Vec::with_capacity(stages.len());
    for s in &mut stages {
        units.push(if pocket {
            pockets(s, c.rev, cancel)?
        } else {
            (0..s.jobs.len())
                .map(|i| Unit {
                    jobs: vec![i],
                    outline: i,
                })
                .collect()
        });
        guards.push(if s.whole.is_empty() {
            (s.jobs.iter())
                .filter(|j| j.is_guard())
                .map(|j| j.p.clone())
                .collect()
        } else {
            s.whole.to_vec()
        });
    }
    let pieces = pieces(&stages, &units, pocket, cancel)?;
    let place = |&(s, u): &At| {
        let u = &units[s][u];
        let at = u
            .jobs
            .first()
            .map_or([0.0, 0.0], |&j| entry_pt(&stages[s].jobs[j], c.rev));
        let j = &stages[s].jobs[u.outline];
        if j.closed {
            Place::contour(&j.p, true, at)
        } else {
            let end =
                j.p.last()
                    .map_or(at, |q| [q[0] as f64 / S, q[1] as f64 / S]);
            Place::open([at, end])
        }
    };
    // a piece is placed by its largest contour, whatever stage that is of
    let size = |&(s, u): &At| clip::area(&stages[s].jobs[units[s][u].outline].p).abs();
    let places: Vec<Place> = pieces
        .iter()
        .filter_map(|p| p.iter().max_by(|a, b| size(a).total_cmp(&size(b))))
        .map(place)
        .collect();
    let order = visit_order(&places, [b.cur[0], b.cur[1]], cancel)?;
    let mut steps: Vec<At> = Vec::new();
    for i in order {
        let piece = &pieces[i];
        for s in 0..stages.len() {
            let here: Vec<At> = piece.iter().copied().filter(|a| a.0 == s).collect();
            let from = steps.last().map_or([b.cur[0], b.cur[1]], |a| {
                let u = &units[a.0][a.1];
                u.jobs
                    .last()
                    .map_or([0.0, 0.0], |&j| entry_pt(&stages[a.0].jobs[j], c.rev))
            });
            let ps: Vec<Place> = here.iter().map(place).collect();
            steps.extend(visit_order(&ps, from, cancel)?.into_iter().map(|k| here[k]));
        }
    }
    drop(places);
    let mut title = stages.first().and_then(|s| s.title.clone());
    for (si, ui) in steps {
        let s = &mut stages[si];
        if s.title != title {
            title.clone_from(&s.title);
            if let Some(t) = &title {
                b.op_comment(t.clone());
            }
        }
        let u = &units[si][ui];
        let guard = &guards[si][..];
        if pocket {
            // what this pocket's rings have cleared already: the start of each lies on the path it was cut along
            let mut cleared = None;
            for &z in s.zs {
                b.link_ok = true;
                for &ji in &u.jobs {
                    cancel.check()?;
                    cut(
                        b,
                        c,
                        &mut s.jobs[ji],
                        &[z],
                        guard,
                        s.region,
                        s.link,
                        cleared,
                    );
                }
                b.link_ok = false;
                if b.last_ring.take().is_some() {
                    b.rapid(None, None, Some(c.sz), MoveKind::Retract);
                }
                cleared = Some(z);
            }
        } else {
            for &ji in &u.jobs {
                cancel.check()?;
                let job = &mut s.jobs[ji];
                // an open line has no direction to keep: from the end that is nearer
                if !job.closed {
                    let to = |q: Option<&clip::Pt>| {
                        q.map_or(0.0, |q| {
                            dist2([q[0] as f64 / S, q[1] as f64 / S], [b.cur[0], b.cur[1]])
                        })
                    };
                    if to(job.p.last()) < to(job.p.first()) - 1e-9 {
                        job.p.reverse();
                    }
                }
                cut(b, c, job, s.zs, guard, s.region, s.link, None);
            }
        }
    }
    Ok(())
}

/// The pockets of a stage, each with its rings in the order they are cut. A pocket is what the tool can reach without lifting out:
/// one outermost ring with everything inside it. A shape with a neck narrower than the tool makes two.
fn pockets(s: &mut Stage, rev: bool, cancel: &Cancel) -> Result<Vec<Unit>, GenError> {
    let jobs = &mut s.jobs;
    if jobs.is_empty() {
        return Ok(vec![]);
    }
    let starts: Vec<[f64; 2]> = jobs.iter().map(|j| entry_pt(j, rev)).collect();
    // outer outlines run counter-clockwise, those around islands clockwise
    let outer: Vec<(usize, Place, f64)> = (0..jobs.len())
        .filter(|&i| jobs[i].is_guard() && clip::area(&jobs[i].p) > 0.0)
        .map(|i| {
            let p = &jobs[i].p;
            (i, Place::contour(p, true, starts[i]), clip::area(p))
        })
        .collect();
    // rings whose outermost ring was dropped (V-carve clearing keeps only those clear of the walls) go by the region's own outlines
    let mut by_region: Option<Vec<usize>> = None;
    let mut groups: Vec<((bool, usize), Vec<usize>)> = Vec::new();
    for i in 0..jobs.len() {
        cancel.check_every(i, 64)?;
        let home = if outer.iter().any(|o| o.0 == i) {
            Some(i)
        } else {
            outer
                .iter()
                .filter(|(_, p, _)| p.spans(starts[i]))
                .filter(|(o, ..)| {
                    inside_eo(
                        std::slice::from_ref(&jobs[*o].p),
                        starts[i][0],
                        starts[i][1],
                    )
                })
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .map(|o| o.0)
        };
        let key = match home {
            Some(o) => (true, o),
            None => {
                let c = by_region.get_or_insert_with(|| component_of(s.region, &starts));
                (false, c[i])
            }
        };
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    drop(outer);
    // the first ring cut in a pocket has no cleared ring beside it, whatever its generation
    if !jobs
        .iter()
        .any(|j| matches!(j.role, Role::PocketRing { skin: true, .. }))
    {
        for (_, g) in &groups {
            if let Role::PocketRing { gen, .. } = &mut jobs[g[0]].role {
                *gen = 0;
            }
        }
    }
    groups
        .into_iter()
        .map(|((ringed, home), g)| {
            Ok(Unit {
                outline: if ringed { home } else { g[0] },
                jobs: if g.len() > 1 && g.len() <= 2000 {
                    ring_order(jobs, &g, rev, cancel)?
                } else {
                    g
                },
            })
        })
        .collect()
}

/// The pieces of an operation: the units of every stage that cut the same shape, in stage order. The stages of a piece must run in
/// order (a finishing pass takes a thin layer, a deeper pass its own depth), so whatever could belong together stays together.
fn pieces(
    stages: &[Stage],
    units: &[Vec<Unit>],
    pocket: bool,
    cancel: &Cancel,
) -> Result<Vec<Vec<At>>, GenError> {
    let all: Vec<At> = (0..stages.len())
        .flat_map(|s| (0..units[s].len()).map(move |u| (s, u)))
        .collect();
    let used = stages.iter().filter(|s| !s.jobs.is_empty()).count();
    if used < 2 {
        return Ok(all.into_iter().map(|a| vec![a]).collect());
    }
    let job = |&(s, u): &At| &stages[s].jobs[units[s][u].outline];
    // the shapes: the outlines of the first stage's region, which holds every later one's; a unit is of one or more of them (the
    // contours round two parts close together are one), and shapes with a unit in common are one piece
    let region = stages[0].region;
    let mut root: Vec<usize> = (0..region.len() + 1).collect();
    fn find(root: &[usize], mut i: usize) -> usize {
        while root[i] != i {
            i = root[i];
        }
        i
    }
    let mut of: Vec<usize> = Vec::with_capacity(all.len());
    if pocket {
        let starts: Vec<[f64; 2]> = all.iter().map(|a| first_pt(&job(a).p)).collect();
        of.extend(
            component_of(region, &starts)
                .into_iter()
                .map(|c| c.min(region.len())),
        );
    } else if all.iter().all(|a| matches!(job(a).role, Role::Line)) {
        // on the line every stage follows the same paths, in the same order
        root = (0..all.len()).collect();
        of.extend(all.iter().map(|a| a.1));
    } else {
        let shapes: Vec<Place> = region
            .iter()
            .map(|p| Place::contour(p, true, first_pt(p)))
            .collect();
        let rings: Vec<Vec<[f64; 2]>> = region.iter().map(|p| path_f(p, false, true)).collect();
        let turns: Vec<bool> = region.iter().map(|p| clip::area(p) > 0.0).collect();
        // the outlines a contour follows: it runs at its stage's distance from them. `same`: those that turn the way it does, else
        // those that turn the other way
        let follows = |a: &At, same: bool| -> Vec<usize> {
            let p = &job(a).p;
            let turn = clip::area(p) > 0.0;
            let me = Place::contour(p, true, first_pt(p));
            let near = stages[a.0].offset + 0.1;
            let ring = path_f(p, false, true);
            (0..region.len())
                .filter(|&r| (turns[r] == turn) == same)
                .filter(|&r| shapes[r].beside(&me, near))
                // corners against edges, both ways round: two straight sides can run beside each other with no corner near
                .filter(|&r| beside(p, &rings[r], near) || beside(&region[r], &ring, near))
                .collect()
        };
        for a in &all {
            cancel.check()?;
            let mine = follows(a, true);
            let first = mine.first().copied().unwrap_or(region.len());
            for r in mine {
                let (x, y) = (find(&root, first), find(&root, r));
                root[y] = x;
            }
            of.push(first);
        }
        // a shape the first stage does not go round (too narrow for the stock it leaves) belongs to the piece whose contour opens
        // its slot: a part in an opening, close to its edge on one side only
        let mut reached = vec![false; root.len()];
        for (_, &o) in all.iter().zip(&of).filter(|(a, _)| a.0 == 0) {
            reached[find(&root, o)] = true;
        }
        if all.iter().zip(&of).any(|(_, &o)| !reached[find(&root, o)]) {
            for (a, &o) in all.iter().zip(&of).filter(|(a, _)| a.0 == 0) {
                cancel.check()?;
                for r in follows(a, false) {
                    let (x, y) = (find(&root, o), find(&root, r));
                    if !reached[y] {
                        root[y] = x;
                    }
                }
            }
        }
    }
    let mut out: Vec<(usize, Vec<At>)> = Vec::new();
    for (a, o) in all.into_iter().zip(of) {
        let k = find(&root, o);
        match out.iter_mut().find(|p| p.0 == k) {
            Some(p) => p.1.push(a),
            None => out.push((k, vec![a])),
        }
    }
    Ok(out.into_iter().map(|p| p.1).collect())
}

/// Whether a point of `p` (up to 64 of them are looked at) comes within `d` mm of `ring`.
fn beside(p: &Path, ring: &[[f64; 2]], d: f64) -> bool {
    p.iter()
        .step_by(p.len().div_ceil(64).max(1))
        .any(|q| nearest_on_ring(ring, [q[0] as f64 / S, q[1] as f64 / S]).2 <= d)
}

fn first_pt(p: &Path) -> [f64; 2] {
    p.first()
        .map_or([0.0, 0.0], |q| [q[0] as f64 / S, q[1] as f64 / S])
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
    // with loops, the ring where the rings from a wall and those from an island meet waits for both: after only one of them it would run
    // through solid material
    let is_loops = |i: usize| matches!(jobs[i].role, Role::PocketRing { loops: true, .. });
    if group.iter().any(|&i| is_loops(i)) {
        for k in 0..n {
            cancel.check()?;
            let inner = (k + 1..n).filter(|&j| gen_of(group[j]) == gen_of(group[k]) + 1);
            for j in inner {
                let step = parent[j].map_or(f64::INFINITY, |p| near(p, starts[j]));
                let few = (paths[k].len() / 8).max(1);
                let beside = |q: &[f64; 2]| near(j, *q) < 1.5 * step;
                if parent[j] != Some(k) && paths[k].iter().step_by(few).any(beside) {
                    kids[k].push(j);
                }
            }
        }
    }
    let mut waits = vec![0usize; n];
    for &j in kids.iter().flatten() {
        waits[j] += 1;
    }
    let mut stack: Vec<usize> = (0..n).rev().filter(|&j| parent[j].is_none()).collect();
    // the loops along every wall and island go first: a ring inside them lies between what all of them clear
    order.extend(group.iter().copied().filter(|&i| is_loops(i)));
    while let Some(j) = stack.pop() {
        if !is_loops(group[j]) {
            order.push(group[j]);
        }
        for &k in kids[j].iter().rev() {
            waits[k] -= 1;
            if waits[k] == 0 {
                stack.push(k);
            }
        }
    }
    order.extend(skin);
    Ok(order)
}
