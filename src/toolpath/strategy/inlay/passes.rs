//! What the V-bit of an inlay cuts: the passes that give the pocket and the plug the same sloped wall, so that the plug
//! wedges on its walls with room under it (docs/engineering/inlay-fit.md).
//!
//! Both are the same cut. Take the region the cutter may be in (the drawn shape for the pocket, everything outside it for
//! the plug) and a sharp cone: lowered to `clearance / tan(half angle)` it touches the nearest wall at the top and crosses
//! none. The wall is finished by the cone's point running along three kinds of lines:
//!
//! - the wall's foot: the line a fixed distance inside the region, at the full depth ([`Kind::Wall`]);
//! - the medial axis where the region is too narrow to reach that depth: the creases into its corners and its narrow
//!   parts ([`Kind::Crease`], [`super::axis`]);
//! - rings over the floor that the end mill cannot reach ([`Kind::Floor`]).
//!
//! A bit with a rounded tip is placed by the point its flanks aim at, a little under the tip ([`Cone::under`]).
use super::super::vcarve::{components, Boundary};
use super::axis;
use crate::clip::{self, BoolKind, Path};
use crate::toolpath::geom::{path_f, S};
use crate::toolpath::oppath::{Cancel, GenError};
use crate::toolpath::ToolGeo;

/// The chords of an offset's round corners stay this close to the arc (µm).
const ARC: f64 = 2.0;
/// Offsets are thinned to this (µm).
const THIN: f64 = 2.0;
/// Floor that the end mill leaves is taken as cut where it is narrower than twice this (mm): the wall's foot pass cuts it.
const SKIN: f64 = 0.03;
/// The axis is followed this far past the full depth (mm of clearance), held at the full depth: a floor narrower than
/// twice this may be lost to the offset.
const OVER: f64 = 0.05;
/// The most floor rings of one operation.
const MAX_RINGS: usize = 20_000;

/// The cone of a V-bit, and its rounded tip.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cone {
    /// Tangent of the half angle: how far the wall leans sideways per unit of depth.
    pub(super) tn: f64,
    /// How far under the tip the flanks would meet (0 for a sharp bit).
    pub(super) under: f64,
    /// How far above the tip the straight flank starts (0 for a sharp bit).
    pub(super) round: f64,
    /// The tip radius.
    pub(super) tip: f64,
}

impl Cone {
    pub(super) fn of(geo: &ToolGeo) -> Self {
        let sin = geo.tn.atan().sin();
        Cone {
            tn: geo.tn,
            under: geo.rt * (1.0 / sin - 1.0),
            round: geo.rt * (1.0 - sin),
            tip: geo.rt,
        }
    }

    /// How far a plug with sharp edges stays up in a crease this bit cuts, where the crease drops `slope` per unit of
    /// length (the sine of half the corner's angle; 0 in a part that closes before the full depth).
    pub(super) fn held_up(&self, slope: f64) -> f64 {
        let sin = self.tn.atan().sin();
        let phi = (slope.clamp(0.0, 1.0) / self.tn).atan();
        self.tip * (1.0 / sin - 1.0 / phi.cos()).max(0.0)
    }

    /// How far the plug stays up on a crease between its own walls (an inside corner of the plug, or the groove for a
    /// thin wall between two parts of the pocket): the crease is `clear` from the walls where it is nearest and its
    /// clearance grows by `slope` per unit of length from there. The rounded tip leaves wood in it that sits on the
    /// pocket's sharp top; a crease wider than the tip's round part leaves none.
    pub(super) fn plug_held_up(&self, slope: f64, clear: f64) -> f64 {
        if self.tip <= 0.0 {
            return 0.0;
        }
        let groove = if clear >= self.tip {
            0.0
        } else {
            self.under + self.tip - (self.tip * self.tip - clear * clear).sqrt() - clear / self.tn
        };
        self.held_up(slope).min(groove.max(0.0))
    }
}

/// What a pass is for; the passes of one shape are cut in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Wall,
    Floor,
    Crease,
}

/// One pass of the V-bit: where its tip goes, `[x, y, depth below the surface]` (mm).
#[derive(Clone, Debug)]
pub(super) struct Pass {
    pub(super) kind: Kind,
    pub(super) pts: Vec<[f64; 3]>,
    /// A ring: cut either way round.
    pub(super) ring: bool,
    /// How it is reached from the pass before it.
    pub(super) from: From,
}

/// How a pass is reached from the one before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum From {
    /// It may follow any other: nothing is known to be cut where it starts.
    Anywhere,
    /// It comes right after the pass before it, over the surface: the wood is cut to this depth where it starts.
    Over(f64),
    /// It comes right after the pass before it, straight across at the same depth.
    Across,
}

impl Pass {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.pts.len() * std::mem::size_of::<[f64; 3]>()
    }
}

/// `region` grown by `by` (mm; shrunk when negative), with round corners.
pub(super) fn grow(region: &[Path], by: f64) -> Vec<Path> {
    if region.is_empty() {
        return Vec::new();
    }
    if by == 0.0 {
        return region.to_vec();
    }
    clip::thin(&clip::offset_keeping_specks(region, by * S, ARC), THIN)
        .into_iter()
        .filter(|p| p.len() > 2)
        .collect()
}

/// `region` without the parts narrower than twice `by`.
fn opened(region: &[Path], by: f64) -> Vec<Path> {
    grow(&grow(region, -by), by)
}

/// `pts` with a point wherever the value (`pts[i][2]`) crosses `level`, so that it is straight between its points on either
/// side of it.
fn split_at(pts: &[[f64; 3]], level: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(pts.len() + 2);
    for (i, p) in pts.iter().enumerate() {
        if i > 0 {
            let q = pts[i - 1];
            if (q[2] - level) * (p[2] - level) < -1e-18 {
                let t = (level - q[2]) / (p[2] - q[2]);
                out.push([q[0] + t * (p[0] - q[0]), q[1] + t * (p[1] - q[1]), level]);
            }
        }
        out.push(*p);
    }
    out
}

/// The passes of `pts` in steps of `pass` down: each goes at most `pass` under the one before, and only where the path
/// is deeper than that one went. Each starts at its deeper end.
fn levelled(kind: Kind, ring: bool, pts: &[[f64; 3]], pass: f64, out: &mut Vec<Pass>) {
    let deepest = pts.iter().map(|p| p[2]).fold(0.0, f64::max);
    if deepest <= 0.0 || pts.is_empty() {
        return;
    }
    let n = ((deepest / pass) - 1e-9).ceil().max(1.0) as usize;
    let mut pts = pts.to_vec();
    let mut fresh = true;
    for j in 1..n {
        pts = split_at(&pts, j as f64 * pass);
    }
    for j in 1..=n {
        let (lo, hi) = ((j - 1) as f64 * pass, j as f64 * pass);
        let below = |p: &[f64; 3]| j == 1 || p[2] > lo + 1e-9;
        let mut run: Vec<[f64; 3]> = Vec::new();
        let mut runs: Vec<Vec<[f64; 3]>> = Vec::new();
        for w in pts.windows(2) {
            if below(&w[0]) || below(&w[1]) {
                if run.is_empty() {
                    run.push(w[0]);
                }
                run.push(w[1]);
            } else if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
        }
        if !run.is_empty() {
            runs.push(run);
        }
        // a single point: a plunge
        if pts.len() == 1 && below(&pts[0]) {
            runs.push(pts.clone());
        }
        let mut from = |lo: f64| {
            // the first pass of a line stands on its own; every other follows it, over what the level above has cut
            let first = std::mem::take(&mut fresh);
            if first {
                From::Anywhere
            } else {
                From::Over(lo)
            }
        };
        let whole = runs.len() == 1 && runs[0].len() == pts.len();
        for mut run in runs {
            for p in &mut run {
                p[2] = p[2].min(hi);
            }
            if run[0][2] < run[run.len() - 1][2] {
                run.reverse();
            }
            out.push(Pass {
                kind,
                pts: run,
                ring: ring && whole,
                from: from(lo),
            });
        }
    }
}

/// A run of the axis as the depths of the V-bit's tip: `base` plus what the clearance allows, no deeper than at the
/// clearance `cap`, less what a rounded tip is short of its flanks' point.
fn crease(chain: &[[f64; 3]], cone: &Cone, base: f64, cap: f64) -> Vec<[f64; 3]> {
    split_at(chain, cap)
        .into_iter()
        .map(|p| [p[0], p[1], base + p[2].min(cap) / cone.tn - cone.under])
        .collect()
}

/// Turns the closed `line` so that it starts, and ends, at its point nearest to `at`; returns how far that is.
fn start_near(line: &mut Vec<[f64; 2]>, at: [f64; 2]) -> f64 {
    let mut best = (f64::MAX, 0, [0.0; 2]);
    for (i, w) in line.windows(2).enumerate() {
        let (a, d) = (w[0], [w[1][0] - w[0][0], w[1][1] - w[0][1]]);
        let len2 = d[0] * d[0] + d[1] * d[1];
        let t = if len2 > 0.0 {
            (((at[0] - a[0]) * d[0] + (at[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = [a[0] + t * d[0], a[1] + t * d[1]];
        let far = (q[0] - at[0]).hypot(q[1] - at[1]);
        if far < best.0 {
            best = (far, i, q);
        }
    }
    let (far, i, q) = best;
    if far < f64::MAX {
        // the line repeats its first point at the end
        line.pop();
        line.rotate_left(i + 1);
        line.insert(0, q);
        line.push(q);
        line.dedup();
    }
    far
}

/// Rings over `area` at `depth`, `step` apart, from its edge inward; the edge itself is not one of them. The outermost
/// ring goes down in passes of `pass`: it may be in wood nothing has cut yet. The rings of one part follow each other in
/// this order: each takes a sliver beside the one before, and starts next to where that one ended, so the bit mostly stays
/// down.
fn floor_rings(
    area: &[Path],
    depth: f64,
    step: f64,
    pass: f64,
    out: &mut Vec<Pass>,
    cancel: &Cancel,
) -> Result<bool, GenError> {
    let mut count = 0usize;
    for part in components(area) {
        let mut cur = part.to_vec();
        let mut outermost = true;
        let mut at: Option<[f64; 2]> = None;
        loop {
            cancel.check()?;
            cur = grow(&cur, -step);
            if cur.is_empty() {
                break;
            }
            for ring in &cur {
                count += 1;
                if count > MAX_RINGS {
                    return Ok(false);
                }
                let mut line = path_f(ring, false, true);
                let away = at.map_or(f64::MAX, |q| start_near(&mut line, q));
                at = line.first().copied();
                let pts: Vec<[f64; 3]> = line.into_iter().map(|p| [p[0], p[1], depth]).collect();
                if outermost {
                    let first = out.len();
                    levelled(Kind::Floor, true, &pts, pass, out);
                    // (a part's outermost line may be several rings: they stay together)
                    if let Some(p) = out.get_mut(first).filter(|_| away < f64::MAX) {
                        p.from = From::Over(0.0);
                    }
                } else {
                    // Every ring keeps a step clear of the edge of what the bit may enter, so a way across of up to a step
                    // and a half does too. The wood on it is within a step of a ring already cut: a sliver, as the ring's.
                    let near = away <= 1.5 * step;
                    out.push(Pass {
                        kind: Kind::Floor,
                        pts,
                        ring: true,
                        from: if near { From::Across } else { From::Over(0.0) },
                    });
                }
            }
            outermost = false;
        }
    }
    Ok(true)
}

/// What is asked of the V-bit of one inlay pocket or plug.
pub(super) struct Job<'a> {
    pub(super) cone: Cone,
    /// The most the V-bit goes down in one pass (mm).
    pub(super) pass: f64,
    /// How far apart the rings over the floor are (mm).
    pub(super) step: f64,
    pub(super) cancel: &'a Cancel,
}

/// Why the passes could not be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refused {
    /// The medial axis of the shape could not be worked out.
    Axis,
    /// The floor needs too many rings.
    Rings,
}

/// The line the V-bit's tip follows at the foot of a pocket's wall, `depth` deep: the edge of the floor it leaves.
pub(super) fn pocket_foot(region: &[Path], cone: &Cone, depth: f64) -> Vec<Path> {
    grow(region, -(depth + cone.under) * cone.tn)
}

/// The V-bit's passes of a pocket `depth` deep in `region`. `left` is the floor that the end mill leaves.
///
/// Also returns the least slope of the creases (see [`Cone::held_up`]) and where it is, when there is a crease.
#[allow(clippy::type_complexity)] // the passes and the one place a warning names
pub(super) fn pocket(
    job: &Job,
    region: &[Path],
    depth: f64,
    left: &[Path],
) -> Result<Result<(Vec<Pass>, Option<(f64, [f64; 2])>), Refused>, GenError> {
    let cone = &job.cone;
    let cap = (depth + cone.under) * cone.tn;
    // each outline followed by its holes, as the axis reads them
    let region = &clip::boolean(BoolKind::Union, region, &[]);
    let foot = pocket_foot(region, cone, depth);
    let mut out = Vec::new();
    for ring in &foot {
        let pts: Vec<[f64; 3]> = path_f(ring, false, true)
            .into_iter()
            .map(|p| [p[0], p[1], depth])
            .collect();
        levelled(Kind::Wall, true, &pts, job.pass, &mut out);
    }
    let rest = clip::boolean(
        BoolKind::Intersect,
        &grow(&opened(left, SKIN), job.step),
        &foot,
    );
    // in a corner of the floor the end mill cannot enter, the wall's passes leave a ridge between the walls: the outermost
    // ring goes down through it in passes, and every ring after it takes a sliver beside what is cut already
    if !floor_rings(&rest, depth, job.step, job.pass, &mut out, job.cancel)? {
        return Ok(Err(Refused::Rings));
    }
    // under this clearance the tip of a rounded bit would be above the surface
    // from a thousandth under the surface: at a sharp point of the drawing that is as near as a program can say
    let lo = (cone.under + 0.001) * cone.tn;
    let walls = Boundary::new(region);
    let Some(chains) = axis::chains(
        region,
        &walls,
        lo,
        cap,
        OVER,
        axis::SPUR_HEIGHT * cone.tn,
        job.cancel,
    )?
    else {
        return Ok(Err(Refused::Axis));
    };
    let mut flattest: Option<(f64, [f64; 2])> = None;
    for chain in chains {
        let mut flat = |slope: f64, at: [f64; 3]| {
            if flattest.is_none_or(|(s, _)| slope < s - 1e-6) {
                flattest = Some((slope, [at[0], at[1]]));
            }
        };
        let mut long = false;
        for w in chain.windows(2) {
            let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            if len < 0.02 || w[0][2].min(w[1][2]) >= cap {
                continue;
            }
            long = true;
            flat((w[1][2] - w[0][2]).abs() / len, w[0]);
        }
        // a point where a round part closes: a hollow cone, which a sharp plug meets at its bottom
        if !long && chain[0][2] < cap {
            flat(0.0, chain[0]);
        }
        levelled(
            Kind::Crease,
            false,
            &crease(&chain, cone, 0.0, cap),
            job.pass,
            &mut out,
        );
    }
    Ok(Ok((out, flattest)))
}

/// The outlines of a plug: where the V-bit's tip runs at the foot of its wall, what the end mill cuts round, and the waste
/// inside that line (the holes of the shape, and what is between its parts where the end mill does not pass).
pub(super) struct PlugShape {
    /// The line of the tip at the foot of the wall: the shape grown by the part of the slope that stays above the pocket.
    pub(super) foot: Vec<Path>,
    /// `foot` without its holes: the end mill cuts the plug out round this.
    pub(super) outer: Vec<Path>,
    /// What is left standing inside the cut-out beside the plug.
    pub(super) waste: Vec<Path>,
    /// The plug with its waste: what the end mill's cut-out goes round.
    pub(super) body: Vec<Path>,
}

/// The outlines of the plug of `region` whose slope goes on `above` (mm of height) over the pocket's surface, cut out by an
/// end mill of radius `mill`.
pub(super) fn plug_shape(region: &[Path], cone: &Cone, above: f64, mill: f64) -> PlugShape {
    let foot = grow(region, above * cone.tn);
    let solid: Vec<Path> = foot
        .iter()
        .filter(|p| clip::area(p) > 0.0)
        .cloned()
        .collect();
    let outer = clip::boolean(BoolKind::Union, &solid, &[]);
    let body = grow(&grow(&outer, mill), -mill);
    let waste = opened(&clip::boolean(BoolKind::Difference, &body, &foot), SKIN);
    PlugShape {
        foot,
        outer,
        waste,
        body,
    }
}

/// The V-bit's passes of a plug: `start` is how deep under the top of the blank the plug is as large as the drawing, `above`
/// how far the slope goes on under that, `left` the waste that the end mill leaves.
#[allow(clippy::type_complexity)] // the passes and the one place a warning names
pub(super) fn plug(
    job: &Job,
    region: &[Path],
    shape: &PlugShape,
    start: f64,
    above: f64,
    left: &[Path],
) -> Result<Result<(Vec<Pass>, Option<(f64, [f64; 2])>), Refused>, GenError> {
    let cone = &job.cone;
    let cap = above * cone.tn;
    let depth = start + above - cone.under;
    let region = &clip::boolean(BoolKind::Union, region, &[]);
    let mut out = Vec::new();
    for ring in &shape.foot {
        let pts: Vec<[f64; 3]> = path_f(ring, false, true)
            .into_iter()
            .map(|p| [p[0], p[1], depth])
            .collect();
        levelled(Kind::Wall, true, &pts, job.pass, &mut out);
    }
    let rest = clip::boolean(
        BoolKind::Intersect,
        &grow(&opened(left, SKIN), job.step),
        &shape.waste,
    );
    // the end mill comes after the V-bit: the outermost ring is in wood nothing has cut yet, and goes down in passes
    if !floor_rings(&rest, depth, job.step, job.pass, &mut out, job.cancel)? {
        return Ok(Err(Refused::Rings));
    }
    // the creases are in the waste between the plug's walls: everything outside the shape, up to a frame well clear of it
    let (mut lo, mut hi) = ([i64::MAX; 2], [i64::MIN; 2]);
    for p in region.iter().flatten() {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let pad = ((2.0 * cap + 2.0) * S).ceil() as i64;
    let frame = vec![vec![
        [lo[0] - pad, lo[1] - pad],
        [hi[0] + pad, lo[1] - pad],
        [hi[0] + pad, hi[1] + pad],
        [lo[0] - pad, hi[1] + pad],
    ]];
    let outside = clip::boolean(BoolKind::Difference, &frame, region);
    let walls = Boundary::new(region);
    let Some(chains) = axis::chains(
        &outside,
        &walls,
        0.0,
        cap,
        OVER,
        axis::SPUR_HEIGHT * cone.tn,
        job.cancel,
    )?
    else {
        return Ok(Err(Refused::Axis));
    };
    // where a rounded tip leaves the most wood between the plug's walls, and how far that holds the plug up
    let mut worst: Option<(f64, [f64; 2])> = None;
    for chain in chains {
        if cone.tip > 0.0 {
            let mut see = |slope: f64, at: [f64; 3]| {
                let up = cone.plug_held_up(slope, at[2].max(0.0));
                if up > 1e-9 && worst.is_none_or(|(w, _)| up > w + 1e-6) {
                    worst = Some((up, [at[0], at[1]]));
                }
            };
            let mut long = false;
            for w in chain.windows(2) {
                let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                if len < 0.02 {
                    continue;
                }
                long = true;
                let near = if w[0][2] <= w[1][2] { w[0] } else { w[1] };
                see((w[1][2] - w[0][2]).abs() / len, near);
            }
            if !long {
                see(0.0, chain[0]);
            }
        }
        levelled(
            Kind::Crease,
            false,
            &crease(&chain, cone, start, cap),
            job.pass,
            &mut out,
        );
    }
    Ok(Ok((out, worst)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pts: &[[f64; 3]], pass: f64) -> Vec<Pass> {
        let mut out = Vec::new();
        levelled(Kind::Crease, false, pts, pass, &mut out);
        out
    }

    #[test]
    fn a_crease_is_cut_in_steps_of_the_pass_depth_from_its_deep_end() {
        // from the corner at the surface down to 3 mm over 6 mm of length
        let got = run(&[[0.0, 0.0, 0.0], [6.0, 0.0, 3.0]], 2.0);
        assert_eq!(got.len(), 2);
        // first all of it, no deeper than 2 mm: flat from the deep end to where it reaches 2 mm, then up to the corner
        assert_eq!(
            got[0].pts,
            vec![[6.0, 0.0, 2.0], [4.0, 0.0, 2.0], [0.0, 0.0, 0.0]]
        );
        // then only the part under 2 mm
        assert_eq!(got[1].pts, vec![[6.0, 0.0, 3.0], [4.0, 0.0, 2.0]]);
    }

    #[test]
    fn a_pass_goes_no_deeper_than_the_one_before_plus_the_pass_depth() {
        let path = [
            [0.0, 0.0, 0.5],
            [1.0, 0.0, 4.7],
            [2.0, 0.0, 1.1],
            [3.0, 0.0, 3.3],
        ];
        let got = run(&path, 1.5);
        // every point of the path is reached at its own depth by the last pass over it
        for p in path {
            let deepest = got
                .iter()
                .flat_map(|g| &g.pts)
                .filter(|q| q[0] == p[0])
                .map(|q| q[2])
                .fold(0.0, f64::max);
            assert!((deepest - p[2]).abs() < 1e-9, "{p:?} cut to {deepest}");
        }
        assert!(got.iter().flat_map(|g| &g.pts).all(|q| q[2] <= 4.7 + 1e-9));
        // and no pass goes more than a pass depth under the one before it at the same place
        for (j, g) in got.iter().enumerate() {
            assert!(
                g.pts.iter().all(|q| q[2] <= 1.5 * (j + 1) as f64 + 1e-9),
                "{g:?}"
            );
        }
    }

    #[test]
    fn a_rounded_tip_is_placed_by_where_its_flanks_meet() {
        let tool: crate::model::Tool = serde_json::from_value(serde_json::json!({
            "id": "v", "shape": "vbit", "angle": 60.0, "dia": 6.0, "tip": 0.1,
            "rpm": 18000.0, "feed": 1000.0, "plunge": 300.0, "so": 40.0, "pd": 2.0
        }))
        .unwrap();
        let geo = ToolGeo::new(&tool);
        let cone = Cone::of(&geo);
        assert!((cone.under - 0.1).abs() < 1e-9, "{cone:?}");
        assert!((cone.round - 0.05).abs() < 1e-9, "{cone:?}");
        // in a part that closes the plug's sharp ridge rides on the rounded bottom; in a square corner the crease is steep
        assert!((cone.held_up(0.0) - 0.1).abs() < 1e-9);
        let square = cone.held_up((45f64).to_radians().sin());
        assert!(
            (square - 0.1 * (2.0 - 1.0 / (std::f64::consts::FRAC_1_SQRT_2 / geo.tn).atan().cos()))
                .abs()
                < 1e-9
        );
        assert!(square > 0.03 && square < 0.05, "{square}");
        // between the plug's own walls: a slit that starts at a point holds it up as a corner of the pocket does; a groove
        // 0.05 mm wide for a thin wall of the pocket by a little less than a part that closes (worked out by hand: the tip's
        // ball over the wall's edge, 0.025 mm from its middle); a groove as wide as the tip's round part by nothing
        let slit = (8f64).to_radians().sin();
        assert!((cone.plug_held_up(slit, 0.0) - cone.held_up(slit)).abs() < 1e-12);
        let groove = cone.plug_held_up(0.0, 0.025);
        let by_hand = 0.1 + 0.1 - (0.1f64 * 0.1 - 0.025 * 0.025).sqrt() - 0.025 / geo.tn;
        assert!(
            (groove - by_hand).abs() < 1e-12 && groove > 0.05 && groove < 0.1,
            "{groove}"
        );
        assert!(cone.plug_held_up(0.0, 0.1 * (30f64).to_radians().cos()) < 1e-12);
        // and a sharp bit leaves nothing
        let sharp = Cone {
            tip: 0.0,
            under: 0.0,
            round: 0.0,
            ..cone
        };
        assert_eq!(sharp.plug_held_up(0.0, 0.0), 0.0);
    }
}
