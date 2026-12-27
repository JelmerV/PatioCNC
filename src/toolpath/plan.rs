//! Cut planning: job construction (`mk_jobs`), start points, the depths of a finishing pass, and the execution of one cut via the
//! fixed dressup slots (`dressup::*`). The order of the cuts is `runs`.
use super::dressup::{
    self, corner_relief, entry as d_entry, lead as d_lead, tabs as d_tabs, CornerRelief,
    DepthEntry, DressupSettings, Loops, Role,
};
use super::geom::{
    clean_paths, nearest_on_ring, off_lean, path_f, separate, widest_fit, LEAN_TOL, S,
};
use super::note::{Note, NoteCode, Unit};
use super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::{num, to_fixed, tool_label};
use crate::clip::{self, Path};
use crate::i18n::{tr, tr_f, tr_nf};
use crate::model::*;
use crate::modes::CutDir;
use crate::opkind::{OpKind, Setting};
use crate::role::ToolRole;

/// One contour to be cut, tagged with its geometric [`Role`], optional cached tab intervals,
/// and how far it is from the wall when it cuts corner reliefs.
#[derive(Clone)]
pub(super) struct Job {
    pub(super) p: Path,
    pub(super) closed: bool,
    pub(super) role: Role,
    pub(super) iv: Option<Option<Vec<[f64; 2]>>>,
    pub(super) relief: Option<corner_relief::Relief>,
}

impl Job {
    pub(super) fn is_guard(&self) -> bool {
        !matches!(self.role, Role::PocketRing { gen, .. } if gen > 0)
    }

    /// Whether the path is cut backwards, for an operation whose walls are (`rev`, [`reversed`]). The rings inside a pocket's
    /// first go the other way round than its wall: the ring before them took the material on their outside, so all they cut is
    /// on their inside. The ring of trochoidal loops goes that way too: the loops step on along the side away from the wall.
    pub(super) fn rev(&self, rev: bool) -> bool {
        rev != matches!(self.role, Role::PocketRing { gen, skin: false, .. } if gen > 0)
    }
}

/// Whether a closed contour is cut backwards. Contours are kept with their area on the left (outlines counter-clockwise, holes
/// clockwise); `inside`: the material the tool cuts, or in a full slot the wall that has to come out clean, is in that area. With
/// the spindle turning clockwise (M3), climb milling has the material on the right of the tool, conventional milling on the left.
/// This is the only place that says so: every strategy that goes round a contour asks it.
pub(super) fn reversed(dir: CutDir, inside: bool) -> bool {
    inside == (dir != CutDir::Conventional)
}

/// Whether `q` (mm) lies inside the closed outline `p`; `None` on the outline itself, within a hundredth of a millimetre.
fn side_of(p: &Path, q: [f64; 2]) -> Option<bool> {
    let at = |v: &clip::Pt| [v[0] as f64 / S - q[0], v[1] as f64 / S - q[1]];
    let mut inside = false;
    let mut a = at(p.last()?);
    for v in p {
        let b = at(v);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 {
            (-(a[0] * dx + a[1] * dy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if (a[0] + t * dx).hypot(a[1] + t * dy) < 0.01 {
            return None;
        }
        inside ^= (a[1] > 0.0) != (b[1] > 0.0) && a[0] - a[1] * dx / dy > 0.0;
        a = b;
    }
    Some(inside)
}

/// Closed outlines as they were drawn, turned round where that is needed to have the area on their left: every other one of those that
/// lie in each other is a hole. A turned outline keeps its first point.
fn area_on_the_left(closed: &[Path], cancel: &Cancel) -> Result<Vec<Path>, GenError> {
    let sized: Vec<([i64; 4], f64)> = (closed.iter())
        .map(|p| {
            let ends = |a: usize| {
                p.iter()
                    .fold((i64::MAX, i64::MIN), |(l, h), q| (l.min(q[a]), h.max(q[a])))
            };
            let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
            ([x0, y0, x1, y1], clip::area(p).abs())
        })
        .collect();
    let mut out = Vec::with_capacity(closed.len());
    for (i, p) in closed.iter().enumerate() {
        cancel.check()?;
        let mut p = p.clone();
        let (b, size) = sized[i];
        // its points, then the middles of its edges: the first that is not on the other outline tells
        let middle =
            |(a, b): (&clip::Pt, &clip::Pt)| [0, 1].map(|k| (a[k] + b[k]) as f64 / 2.0 / S);
        let first = &closed[i];
        let points = first.iter().map(|q| q.map(|v| v as f64 / S));
        let points = points.chain(first.iter().zip(first.iter().cycle().skip(1)).map(middle));
        let holds = |j: &usize| {
            let (o, larger) = sized[*j];
            larger > size
                && o[0] <= b[0]
                && o[1] <= b[1]
                && o[2] >= b[2]
                && o[3] >= b[3]
                && (points.clone())
                    .find_map(|q| side_of(&closed[*j], q))
                    .unwrap_or(false)
        };
        let hole = (0..closed.len()).filter(holds).count() % 2 == 1;
        if p.len() > 2 && (clip::area(&p) < 0.0) != hole {
            p[1..].reverse();
        }
        out.push(p);
    }
    Ok(out)
}

/// The most rings a pocket is cleared with, from the wall to its middle. An area that needs more is refused, never left half cut.
pub(super) const MAX_RINGS: usize = 4000;

/// Which tool a plan is for, so that a refusal names it: the operation (0-based), the tool and the setting it is chosen in.
#[derive(Clone)]
pub(super) struct PlanTool {
    pub(super) op: usize,
    pub(super) role: ToolRole,
    pub(super) id: String,
    pub(super) setting: Setting,
}

impl PlanTool {
    fn too_many_rings(&self) -> GenError {
        Note::error(
            NoteCode::PocketTooManyRings,
            tr_f(
                "Operation {n}: with this stepover it takes more than {limit} rings to clear the area; raise the stepover or choose a larger tool.",
                &[("n", &(self.op + 1)), ("limit", &MAX_RINGS)],
            ),
        )
        .setting(self.setting)
        .tool(self.role, Some(&self.id))
        .value("limit", MAX_RINGS as f64, Unit::Count)
        .into()
    }
}

#[derive(Clone)]
pub(super) struct OpCtx {
    pub(super) tool: PlanTool,
    pub(super) kind: OpKind,
    pub(super) dia: f64,
    pub(super) so: f64,
    pub(super) plunge: f64,
    pub(super) feed: f64,
    pub(super) ramp: bool,
    /// Whether the walls are cut backwards ([`reversed`]); the rings that clear a pocket: [`Job::rev`].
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
    /// Trochoidal clearing: how the loops go.
    pub(super) troch: Option<Loops>,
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

/// With a stepover of more than half the tool, a ring and the `next` one inside it leave something standing between them: in the
/// middle, where no further ring fits, and in sharp corners. The tool goes once round each such place, as rings of generation `gen`.
/// `wall`: how far the first ring stays off the walls. Where that is less than the tool's radius (the upper passes of a cone, a shallow
/// ball) the floor is not flat between any two rings, and nothing is added.
fn between_rings(
    c: &OpCtx,
    jb: &mut Vec<Job>,
    ring: &[Path],
    next: &[Path],
    wall: f64,
    gen: usize,
) {
    let r = c.dia / 2.0 * S;
    if c.dia * c.so / 100.0 * S <= r || wall < 0.999 * r {
        return;
    }
    let left = clip::boolean(
        clip::BoolKind::Difference,
        &off_lean(ring, -r),
        &off_lean(next, r),
    );
    // slivers of no more than 0.1 mm are the ridges any pocket's rings leave
    let speck = 0.05 * S;
    let left = off_lean(&off_lean(&left, -speck), speck);
    for p in clean_paths(&left) {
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
            relief: None,
        });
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
            for p in area_on_the_left(closed, cancel)? {
                jb.push(Job {
                    p,
                    closed: true,
                    role: Role::Line,
                    iv: None,
                    relief: None,
                });
            }
            for p in open {
                jb.push(Job {
                    p: p.clone(),
                    closed: false,
                    role: Role::Line,
                    iv: None,
                    relief: None,
                });
            }
        }
        OpKind::Pocket => {
            let st2 = c.dia * c.so / 100.0 * S;
            let kern = super::geom::Kernel::of(c.kern);
            let mut cur = kern.off_raw(region, -r);
            let mut gen = 0usize;
            // trochoidal and adaptive: the ring along the wall is where the tool is buried in the full width of the slot, so that ring is cut as loops (moved in
            // by the loop radius so the loops just reach the wall); the rings inside it are plain, as they only take a light stepover. A plain ring
            // along the wall goes last, for the scallops the loops leave and the corners. A pocket too narrow for the loops is cut with plain rings.
            if let Some(Loops { r: rl, .. }) = c.troch {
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
                            relief: None,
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
                            relief: None,
                        });
                    }
                    // the loops clear their radius on either side of the path; the light rings of adaptive clearing go on from there
                    let inside = if c.adapt { rl * S + st2 } else { st2 };
                    cur = off_lean(&first, -inside);
                    gen = 2;
                }
            }
            while !cur.is_empty() {
                cancel.check()?;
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
                if gen == MAX_RINGS {
                    return Err(c.tool.too_many_rings());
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
                        relief: None,
                    });
                }
                // each ring is offset from the one before, thinned first: unthinned, the points pile up ring after ring and the
                // offsets slow down (`off_lean`)
                let next = off_lean(&cur, -st2);
                gen += 1;
                between_rings(c, &mut jb, &cur, &next, r, gen);
                cur = next;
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
                    relief: None,
                });
            }
        }
    }
    Ok(jb)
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

/// The feed of a straight move of `len` mm that goes `drop` mm down on the way: `feed`, or less where its part straight down would be
/// faster than `plunge` (all mm/min). A level or rising move (`drop` 0 or less) keeps `feed`. Never above `feed`.
pub(super) fn descent_feed(feed: f64, plunge: f64, len: f64, drop: f64) -> f64 {
    if drop > 0.0 {
        feed.min(plunge * len / drop)
    } else {
        feed
    }
}

/// Manual tabs: put each tab on the closest closed toolpath and turn it into a length interval along that path.
/// `off`: how much further (mm) the path of each of `jobs` keeps from its own wall, on which the tabs are placed, than a path to size.
pub(super) fn assign_manual_tabs(
    c: &OpCtx,
    jobs: &mut [Job],
    off: impl Fn(usize) -> f64,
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
        off,
        |j, iv| j.iv = Some(iv),
    );
}

/// With a finishing pass, the tabs are placed on its to-size paths (the outline of the part) and the depth passes put theirs where those are.
/// Spaced along each path of its own, from a start of its own, the finishing pass's tabs could fall between those of the depth passes and
/// cut through every one they left, while the depth passes had already cut through its own; and a depth-pass path (offset by the stock
/// left on the walls) can be too short for a tab where the to-size path holds one. A depth-pass path no tab is near gets none. The first
/// `sized` of the depth passes' `jobs` cut to size themselves (narrow parts, no finishing pass goes there) and get tabs of their own. Runs
/// before the depth passes; manual tabs are already in place on both.
pub(super) fn tabs_on_size(
    b: &mut PathBuilder,
    c: &OpCtx,
    region: &[Path],
    jobs: &mut [Job],
    sized: usize,
    fin: &mut [Job],
) {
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
        d_tabs::resolve_intervals(b, &s, &mut j.iv, &pts, region);
    }
    if !placed {
        return;
    }
    let mids: Vec<[f64; 2]> = b.marks[first..].iter().map(|m| m.mid).collect();
    let (sized, jobs) = jobs.split_at_mut(sized.min(jobs.len()));
    for j in sized.iter_mut().filter(|j| j.iv.is_none() && j.closed) {
        let pts = path_f(&j.p, c.rev, j.closed);
        d_tabs::resolve_intervals(b, &s, &mut j.iv, &pts, region);
    }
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
        |_| 0.0,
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

/// Each closed profile ring nearest to a start point (within `reach` mm of it) begins at the point of its path nearest to that start. A ring keeps
/// the start nearest to it.
pub(super) fn apply_starts(jobs: &mut [Job], starts: &[[f64; 2]], reach: f64) {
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
        job.p = path_from(&job.p, seg, q);
    }
}

/// A closed path (no repeated last point) made to begin at `q`, a point on its edge `seg` (from point `seg` to the next): `q` is put in as
/// a point unless it is one already.
fn path_from(p: &Path, seg: usize, q: [f64; 2]) -> Path {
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
    v
}

/// Executes one cut by filling the fixed dressup slots (lead -> entry -> body) in `dressup::choose_*` order. `link_check` checks the
/// links at depth (V-carve clearing). `cleared` is the depth this same path was cut at before (below the top),
/// which leaves nothing but air above it.
#[allow(clippy::too_many_arguments)]
pub(super) fn cut(
    b: &mut PathBuilder,
    c: &OpCtx,
    job: &mut Job,
    zl: &[f64],
    guard: &[Path],
    region: &[Path],
    link_check: Option<&d_entry::LinkCheck<'_>>,
    cleared: Option<f64>,
) {
    let s = c.dressups();
    let mut pts = path_f(&job.p, job.rev(c.rev), job.closed);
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

    // Corner relief targets aligned to the finalized `pts` (only on jobs with a `relief`).
    let reliefs =
        if let (Some(style), Some(cut_inside)) = (s.corners, corner_relief::cut_side(job.role)) {
            if let (true, Some(relief), false) = (job.closed, &job.relief, region.is_empty()) {
                let found;
                let dc = if let Some(only) = &relief.only {
                    only.as_slice()
                } else {
                    found = corner_relief::relieved(region, cut_inside, style, relief.r);
                    &found
                };
                corner_relief::match_reliefs(&pts, dc, relief, style)
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

    let mut pz = cleared.unwrap_or_else(|| {
        d_entry::initial_prev_z(
            job.role,
            s.ramp || dressup::spirals(job.role, &s),
            zl,
            &c.zs,
        )
    });
    if !linked {
        let start = lead.as_ref().map(|l| l.s).unwrap_or(pts[0]);
        d_entry::emit_approach(b, &s, start, pz, cleared);
    } else {
        b.pn = 0;
    }

    // Per-depth execution (rows 4–7 of the precedence table)
    let mut at_end = false;
    // how deep the lead's arcs are cut so far: less than `pz` where the lead ran on a tab or its ramp
    let mut lead_pz = pz;
    for &z in zl {
        b.pn =
            c.zs.iter()
                .position(|&q| q == z)
                .map(|i| i + 1)
                .unwrap_or(0) as u32;
        let tiv = if dressup::tabs_due(job.role, job.closed, z, &s) {
            d_tabs::resolve_intervals(b, &s, &mut iv, &pts, region)
        } else {
            None
        };
        let over_tabs = tiv.map(|v| {
            let deepest = c.zs.iter().copied().fold(z, f64::min);
            d_tabs::Heights::new(&v, d_tabs::length(&pts), s.ztab, z, deepest)
        });
        // a lead runs at the height the pass starts at, on top of a tab or on the ramp beside it
        let lead_z = over_tabs.as_ref().map_or(z, d_tabs::Heights::start);
        if let Some(l) = &lead {
            d_lead::emit_in(b, l, &s, lead_pz, lead_z);
        }
        let depth_entry = dressup::choose_depth(
            job.role,
            job.closed,
            pts.len(),
            lead.is_some(),
            helix.is_some(),
            over_tabs.is_some(),
            c.zs.last() == Some(&z),
            zl.last() == Some(&z),
            &s,
        );
        match depth_entry {
            DepthEntry::Tabs => {
                if let Some(heights) = &over_tabs {
                    d_tabs::emit_pass(b, &s, &pts, heights, &reliefs);
                }
            }
            DepthEntry::Helix => {
                if let (Some(h), Some((_, ang))) = (&helix, s.helix) {
                    d_entry::emit_helix(b, &s, h, ang, pts[0], pz, z);
                    dressup::emit_body(b, &s, job.role, &pts, z, &reliefs);
                }
            }
            // down round the first of the loops: a ramp round the ring would bury the tool in the full width of the slot
            DepthEntry::Ramp { .. } if matches!(job.role, Role::PocketRing { loops: true, .. }) => {
                if let Some(l) = s.troch {
                    d_entry::emit_loop_entry(b, &s, &pts, l, pz, z);
                }
                dressup::emit_body(b, &s, job.role, &pts, z, &reliefs);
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
            lead_pz = lead_z;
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
    let pre = format!("Op {}: ", k + 1);
    if kind != OpKind::Online && super::strategy::no_area(closed, region) {
        return Some(super::strategy::no_area_note(k, &pre));
    }
    if !matches!(kind, OpKind::Pocket | OpKind::Inside) {
        return None;
    }
    if closed.is_empty() {
        let kname = if kind == OpKind::Pocket {
            tr("Pocket")
        } else {
            tr("Profile inside")
        };
        return Some(
            Note::of_op(
                k,
                tr_f(
                    "⚠ {pre}nothing is cut, because {kind} needs closed shapes. Close the lines, or use Profile on the line.",
                    &[("pre", &pre), ("kind", &kname)],
                ),
            )
            .code(NoteCode::NeedsClosedShapes)
            .setting(Setting::Shapes),
        );
    }
    let fl = |v: f64| num(to_fixed(v / ku, if ku == 1.0 { 2 } else { 4 }));
    let label = |t: &Tool| {
        if t.name.is_empty() {
            tr("tool").to_string()
        } else {
            tool_label(&t.name)
        }
    };
    // none of the shapes is wide enough: the tool that fits in the narrowest cuts them all
    let shapes = separate(region);
    let widths = shapes.iter().map(|s| widest_fit(s, tool.dia));
    let width = widths.fold(tool.dia, f64::min);
    // the biggest cutter of the same kind (flat, ball...) in the project that does fit (`OpInput::alternatives`: already of that kind)
    let fits = alternatives
        .iter()
        .filter(|t| t.dia > 0.0 && t.dia <= width - 0.05)
        .max_by(|a, b| a.dia.total_cmp(&b.dia));
    let n = shapes.len() as u64;
    let args: [(&str, &dyn std::fmt::Display); 5] = [
        ("pre", &pre),
        ("tool", &label(tool)),
        ("w", &fl(width)),
        ("un", &un),
        (
            "fits",
            &fits.map(|t| tool_label(&t.name)).unwrap_or_default(),
        ),
    ];
    let text = if fits.is_some() {
        tr_nf(n,
            "⚠ {pre}nothing is cut, because the {tool} does not fit: the shape is at most {w} {un} wide. Use your {fits}, or make the shape bigger.",
            "⚠ {pre}nothing is cut, because the {tool} fits in none of the {n} shapes: the narrowest is at most {w} {un} wide. Use your {fits}, or make the shapes bigger.",
            &args,
        )
    } else {
        tr_nf(n,
            "⚠ {pre}nothing is cut, because the {tool} does not fit: the shape is at most {w} {un} wide. Use a narrower tool, or make the shape bigger.",
            "⚠ {pre}nothing is cut, because the {tool} fits in none of the {n} shapes: the narrowest is at most {w} {un} wide. Use a narrower tool, or make the shapes bigger.",
            &args,
        )
    };
    Some(
        Note::of_op(k, text)
            .code(NoteCode::ToolTooWideForShape)
            .setting(Setting::Tool)
            .tool(crate::role::ToolRole::Main, Some(&tool.id))
            .value("diameter", tool.dia, Unit::Mm)
            .value("width", width, Unit::Mm),
    )
}

#[cfg(test)]
mod tests;
