//! Bore operation: a circle cut to size with a cutter smaller than the hole, a helix down and rings out to the wall.
//!
//! With hole diameter `D` and cutter diameter `d` the tool centre runs on the radius `ρ = (D − d) / 2`:
//! - **small holes** (`ρ ≤ 0.45 d`, the cutter covers the centre): one helix on `ρ` from 0.5 mm above the stock to the full depth, one
//!   flat turn at the bottom, a move to the centre and up;
//! - **large holes**: at each depth pass a helix down on the radius `0.45 d`, a flat turn, then rings outwards a stepover apart, the
//!   last one on `ρ`. The cutter covers the centre at every depth, so no core is left to come loose at breakthrough.
//!
//! The strategy owns its entry (no dressup) and plans exact circles (`oppath::ArcSeg`); how a circle is written (`G2`/`G3` or short
//! straight cuts) is the emitter's decision from the post's capabilities, never this module's.
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::order::{visit_order, Place};
use super::super::ToolGeo;
use super::{
    op_header_comment, prepare_cut, tool_width, OpInput, Planned, Prepared, ResolvedTools, Strategy,
};
use crate::i18n::{tr_f, tr_nf};
use crate::model::Tool;
use crate::modes::CutDir;
use crate::opkind::{OpKind, Setting};
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};

pub(in crate::toolpath) struct Bore;

/// A hole no wider than this many cutter diameters is the cutter's own size: Drill makes it.
const MIN_HOLE_RATIO: f64 = 1.02;
/// The widest circle the tool centre can follow, in cutter diameters, with the cutter still covering the centre (no core).
const CORE_FREE_RATIO: f64 = 0.45;
/// The helix starts this far above the stock, mm.
const START_ABOVE: f64 = 0.5;
/// A shape counts as a circle when every point of its outline is this close to the fitted circle, mm (the app draws a circle as chords
/// about 0.2 mm long, whose points lie on it).
const ROUND_TOL: f64 = 0.02;
/// The most turns one helix may take: a hole barely wider than the cutter, bored at a flat angle, would write turns without end.
const MAX_TURNS: usize = 2000;
/// The most rings one depth pass of a hole may take: a stepover of next to nothing would write rings without end.
const MAX_RINGS: usize = 2000;

/// The radius the tool centre runs on to cut a hole of diameter `hole` with a cutter of diameter `dia`, mm.
fn centre_radius(hole: f64, dia: f64) -> f64 {
    (hole - dia) / 2.0
}

/// How a hole is bored.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Size {
    /// No wider than the cutter (within 2 %): not bored.
    Cutter,
    /// One helix on the hole's own radius.
    Small,
    /// A helix on a core-free circle, then rings out to the wall.
    Large,
}

fn size(hole: f64, dia: f64) -> Size {
    if hole <= MIN_HOLE_RATIO * dia {
        Size::Cutter
    } else if centre_radius(hole, dia) <= CORE_FREE_RATIO * dia {
        Size::Small
    } else {
        Size::Large
    }
}

/// How far a helix on `radius` goes down in one turn, mm: the depth per pass, or less where the helix angle (degrees) asks for it.
fn pitch(pass_depth: f64, radius: f64, angle_deg: f64) -> f64 {
    pass_depth.min(std::f64::consts::TAU * radius * angle_deg.to_radians().tan())
}

/// The whole turns a helix takes to go down `drop` mm at no more than `pitch` a turn (at least one).
fn turns(drop: f64, pitch: f64) -> usize {
    ((drop / pitch - 1e-9).ceil() as usize).max(1)
}

/// The feed for a helix on `radius` that goes down `drop` mm a turn, mm/min: `feed`, or less where its part straight down would be
/// faster than `plunge` (a steep helix on a small circle is nearly a plunge).
fn helix_feed(feed: f64, plunge: f64, radius: f64, drop: f64) -> f64 {
    let along = std::f64::consts::TAU * radius;
    if drop <= 0.0 || plunge <= 0.0 {
        return feed;
    }
    feed.min(plunge * along.hypot(drop) / drop)
}

/// How many rings [`ring_radii`] makes.
fn ring_count(inner: f64, outer: f64, step: f64) -> usize {
    (((outer - inner) / step - 1e-9).ceil().max(1.0)).min(usize::MAX as f64) as usize
}

/// The radii of the rings from the helix on `inner` out to the wall on `outer`, evenly spaced no more than `step` apart; the last
/// one is `outer` itself.
fn ring_radii(inner: f64, outer: f64, step: f64) -> Vec<f64> {
    let n = ring_count(inner, outer, step);
    (1..=n)
        .map(|k| {
            if k == n {
                outer
            } else {
                inner + (outer - inner) * k as f64 / n as f64
            }
        })
        .collect()
}

/// One hole as it is bored.
#[derive(Debug, Clone, PartialEq)]
struct Hole {
    c: [f64; 2],
    /// The radius of the helix (and its flat turn).
    helix_r: f64,
    /// The rings after the helix at each depth, innermost first (none for a small hole: its helix runs on the wall's own radius).
    rings: Vec<f64>,
    /// Chord tolerance when arcs fall back to chords: the job accuracy's motion share for native circles, `ARC_CHORD_TOL` for legacy.
    tol: f64,
}

struct BoreReady {
    tool: Tool,
    geo: ToolGeo,
    holes: Vec<Hole>,
    /// The depth passes of a large hole (negative, mm); a small hole goes to the last one in one helix.
    zs: Vec<f64>,
    /// The most a helix goes down per turn: the depth per pass.
    pass: f64,
    angle: f64,
    ccw: bool,
    z0: f64,
    sz: f64,
}

enum BorePrep {
    Empty,
    Ready(Box<BoreReady>),
}

impl Strategy for Bore {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Bore]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let k = input.k;
        let pre = format!("Op {}: ", k + 1);
        let mut notes = Vec::new();
        let Some(setup) = prepare_cut(input, OpKind::Bore, "", &mut notes)? else {
            return Ok(Prepared::new(notes, BorePrep::Empty, 0));
        };
        // the wall comes out to size only where the cutter is as wide as its diameter says: at the tip of a straight cutter
        if setup.geo.z_full > 1e-9 {
            return Err(Note::error(NoteCode::BoreNeedsFlat, tr_f("Operation {n}: Bore needs a flat end mill (a V-bit or a ball nose is narrower at its tip, so the hole would not come out to size); choose one, or use Pocket", &[("n", &(k + 1))]))
                .setting(Setting::Tool)
                .tool(ToolRole::Main, Some(&setup.tool.id))
                .into());
        }
        let (cut, bore) = input.resolved()?.bore().ok_or_else(|| {
            GenError::internal(format!("internal: Op {}: no bore settings", k + 1))
        })?;
        let dia = setup.tool.dia;
        let angle = bore.angle;
        // each ring must overlap the one before, whatever the tool's stepover says
        let step = (dia * setup.tool.so / 100.0).min(0.9 * dia);
        let pass = -setup.zs.first().copied().unwrap_or(-setup.depth);
        let mut holes = Vec::new();
        let (mut odd, mut tight, mut narrow) = (0, 0, 0);
        // an identical circle drawn twice is one hole
        let mut seen = std::collections::HashSet::new();
        for (i, l) in setup
            .mine
            .iter()
            .filter(|l| l.closed() && l.pts().len() / 2 > 2)
            .filter(|l| seen.insert(l.pts()))
            .enumerate()
        {
            // a circle fitted to each shape
            cancel.check_every(i, 64)?;
            // a native circle is taken as drawn
            let Some((c, r)) = l
                .circle()
                .or_else(|| {
                    l.is_circle()
                        .then(|| crate::shapes::fit_circle(l.pts(), ROUND_TOL))
                        .flatten()
                })
                .filter(|(_, r)| *r > 0.0)
            else {
                odd += 1;
                continue;
            };
            let hole = 2.0 * r;
            let rho = centre_radius(hole, dia);
            let (helix_r, rings) = match size(hole, dia) {
                // Drill makes a hole of the cutter's own size; one smaller than the cutter no operation with this tool can make
                Size::Cutter if hole < dia / MIN_HOLE_RATIO => {
                    narrow += 1;
                    continue;
                }
                Size::Cutter => {
                    tight += 1;
                    continue;
                }
                Size::Small => (rho, Vec::new()),
                Size::Large => {
                    let inner = CORE_FREE_RATIO * dia;
                    let rings = ring_count(inner, rho, step);
                    if rings > MAX_RINGS {
                        return Err(Note::error(NoteCode::BoreTooManyRings, tr_f("Operation {n}: with this stepover a hole would take {rings} rings at every depth; raise the tool's stepover.", &[("n", &(k + 1)), ("rings", &rings)]))
                            .setting(Setting::Tool)
                            .tool(ToolRole::Main, Some(&setup.tool.id))
                            .value("rings", rings as f64, Unit::Count)
                            .value("hole", hole, Unit::Mm)
                            .into());
                    }
                    (inner, ring_radii(inner, rho, step))
                }
            };
            let drop = setup.depth + START_ABOVE;
            let n = turns(drop, pitch(pass, helix_r, angle));
            if n > MAX_TURNS {
                return Err(Note::error(NoteCode::BoreTooManyTurns, tr_f("Operation {n}: the helix into a hole would take {turns} turns. Raise the helix angle or the depth per pass; a hole barely wider than the tool is one for Drill.", &[("n", &(k + 1)), ("turns", &n)]))
                    .setting(Setting::BoreAngle)
                    .value("turns", n as f64, Unit::Count)
                    .value("hole", hole, Unit::Mm)
                    .into());
            }
            let tol = l.curve().map_or(super::super::oppath::ARC_CHORD_TOL, |cv| {
                cv.tol.min(super::super::oppath::ARC_CHORD_TOL)
            });
            holes.push(Hole {
                c,
                helix_r,
                rings,
                tol,
            });
        }
        if odd > 0 {
            notes.push(
                Note::of_op(
                    k,
                    tr_nf(
                        odd as u64,
                        "⚠ {pre}{n} shape is not a circle and is left out. Cut it with a Pocket instead.",
                        "⚠ {pre}{n} shapes are not circles and are left out. Cut them with a Pocket instead.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::BoreNonCircle)
                .setting(Setting::Shapes)
                .value("shapes", odd as f64, Unit::Count),
            );
        }
        if tight > 0 {
            notes.push(
                Note::of_op(
                    k,
                    tr_nf(
                        tight as u64,
                        "⚠ {pre}{n} hole is no wider than the {v} {un} tool and is left out. Use Drill for it.",
                        "⚠ {pre}{n} holes are no wider than the {v} {un} tool and are left out. Use Drill for them.",
                        &[
                            ("pre", &pre),
                            ("v", &tool_width(&setup.tool, input.units)),
                            ("un", &input.units.name()),
                        ],
                    ),
                )
                .code(NoteCode::BoreHoleNotWider)
                .setting(Setting::Tool)
                .tool(ToolRole::Main, Some(&setup.tool.id))
                .value("holes", tight as f64, Unit::Count)
                .value("diameter", dia, Unit::Mm),
            );
        }
        // a hole the cutter does not fit in cannot be made to size by any operation with this tool: leaving it out with a
        // note would read as "use Drill", which cuts it oversize, so the operation is refused until it is settled
        if narrow > 0 {
            return Err(Note::error(NoteCode::BoreHoleSmaller, tr_nf(narrow as u64, "Operation {op}: {n} hole is smaller than the tool. Choose a smaller tool, or take it out of the operation.", "Operation {op}: {n} holes are smaller than the tool. Choose a smaller tool, or take them out of the operation.", &[("op", &(k + 1))]))
                .setting(Setting::Tool)
                .tool(ToolRole::Main, Some(&setup.tool.id))
                .value("holes", narrow as f64, Unit::Count)
                .value("diameter", dia, Unit::Mm)
                .into());
        }
        if holes.is_empty() {
            // every shape left out has its note above
            return Ok(Prepared::new(notes, BorePrep::Empty, 0));
        }
        let bytes = holes
            .iter()
            .map(|h| std::mem::size_of::<Hole>() + h.rings.len() * std::mem::size_of::<f64>())
            .sum::<usize>()
            + setup.zs.len() * std::mem::size_of::<f64>();
        Ok(Prepared::new(
            notes,
            BorePrep::Ready(Box::new(BoreReady {
                tool: setup.tool,
                geo: setup.geo,
                holes,
                zs: setup.zs,
                pass,
                angle,
                // climb milling the inside of a hole with a clockwise spindle goes round counter-clockwise
                ccw: cut.dir != CutDir::Conventional,
                z0: setup.z0,
                sz: setup.sz,
            })),
            bytes,
        ))
    }

    fn plan(
        &self,
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let Some(bp) = prep.inner.downcast_ref::<BorePrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for Bore",
            ));
        };
        let BorePrep::Ready(r) = bp else {
            return Ok(Planned::empty(from));
        };
        let k = input.k;
        let pause = input.resolved()?.common.pause.as_deref();
        // each hole starts on its helix, at the point towards +X
        let starts: Vec<[f64; 2]> = r
            .holes
            .iter()
            .map(|h| [h.c[0] + h.helix_r, h.c[1]])
            .collect();
        let places: Vec<Place> = starts.iter().map(|&s| Place::point(s)).collect();
        let route = visit_order(&places, [from[0], from[1]], cancel)?;
        let feed = r.tool.feed;
        let mut b = PathBuilder::new(k, from);
        b.tool(ToolRole::Main, r.sz);
        b.op_comment(op_header_comment(
            k,
            OpKind::Bore,
            &r.tool,
            &r.geo,
            input.units,
        ));
        for i in route {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let (h, start) = (&r.holes[i], starts[i]);
            b.arc_tol = h.tol;
            b.pn = 0;
            b.rapid(None, None, Some(r.sz), MoveKind::Retract);
            b.rapid(Some(start[0]), Some(start[1]), None, MoveKind::Approach);
            b.rapid(None, None, Some(r.z0 + START_ABOVE), MoveKind::Approach);
            // a small hole goes to the full depth in one helix; a large one pass by pass, widening each before the next
            let bottom = r.zs.last().copied().unwrap_or(0.0);
            let levels: &[f64] = if h.rings.is_empty() {
                std::slice::from_ref(&bottom)
            } else {
                &r.zs
            };
            let mut top = START_ABOVE;
            for (li, &z) in levels.iter().enumerate() {
                b.pn = (li + 1) as u32;
                let n = turns(top - z, pitch(r.pass, h.helix_r, r.angle));
                // going down counts as plunging: the helix is slowed where its descent alone would pass the plunge rate
                let down = helix_feed(feed, r.tool.plunge, h.helix_r, (top - z) / n as f64);
                for t in 1..=n {
                    let zt = if t == n {
                        z
                    } else {
                        top + (z - top) * t as f64 / n as f64
                    };
                    b.arc(h.c, start, Some(r.z0 + zt), r.ccw, down, MoveKind::Helix);
                }
                // a flat turn levels the floor the helix left sloping
                b.arc(h.c, start, None, r.ccw, feed, MoveKind::Cut);
                for &ring in &h.rings {
                    b.feed(Some(h.c[0] + ring), None, None, feed, MoveKind::Link);
                    b.arc(
                        h.c,
                        [h.c[0] + ring, h.c[1]],
                        None,
                        r.ccw,
                        feed,
                        MoveKind::Cut,
                    );
                }
                if li + 1 < levels.len() {
                    // back to the helix's circle, through what this pass cleared
                    b.feed(Some(start[0]), None, None, feed, MoveKind::Link);
                }
                top = z;
            }
            // off the wall before going up: to the centre of a small hole, to the helix's circle of a large one
            let off = if h.rings.is_empty() { h.c[0] } else { start[0] };
            b.feed(Some(off), None, None, feed, MoveKind::Link);
            b.rapid(None, None, Some(r.sz), MoveKind::Retract);
        }
        b.pause(pause, k, r.sz);
        let (path, marks, lead_skipped, helix_skipped) = b.finish();
        Ok(Planned {
            path,
            tools: ResolvedTools::main(r.tool.clone()),
            notes: vec![],
            marks,
            lead_skipped,
            helix_skipped,
            produced: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_centre_runs_half_the_difference_inside_the_wall() {
        assert_eq!(centre_radius(10.0, 6.0), 2.0);
        assert_eq!(centre_radius(6.5, 6.0), 0.25);
        assert_eq!(centre_radius(40.0, 3.0), 18.5);
    }

    #[test]
    fn a_hole_is_the_cutters_small_or_large() {
        // within 2 % of the cutter: Drill's
        assert_eq!(size(6.0, 6.0), Size::Cutter);
        assert_eq!(size(6.12, 6.0), Size::Cutter);
        assert_eq!(size(5.0, 6.0), Size::Cutter);
        // small while the centre radius is at most 0.45 d: D up to 1.9 d
        assert_eq!(size(6.13, 6.0), Size::Small);
        assert_eq!(size(11.4, 6.0), Size::Small);
        assert_eq!(size(11.41, 6.0), Size::Large);
        assert_eq!(size(60.0, 6.0), Size::Large);
    }

    #[test]
    fn the_pitch_is_the_pass_depth_or_the_helix_angle() {
        // 3 degrees on a 2 mm radius: 2π · 2 · tan 3° = 0.6586 mm a turn
        assert!((pitch(2.0, 2.0, 3.0) - 0.658_58).abs() < 1e-4);
        // a steep angle on a wide circle: the depth per pass holds it
        assert_eq!(pitch(2.0, 20.0, 30.0), 2.0);
        assert!(pitch(2.0, 0.1, 3.0) < 0.04);
    }

    #[test]
    fn a_helix_takes_whole_turns_no_steeper_than_the_pitch() {
        assert_eq!(turns(6.5, 0.65), 10);
        assert_eq!(turns(6.5, 0.6), 11);
        assert_eq!(turns(0.2, 2.0), 1);
        // an exact multiple is not one turn more
        assert_eq!(turns(2.0 * 0.658_58, 0.658_58), 2);
        for (drop, p) in [(4.5, 0.6586), (6.5, 2.0), (0.7, 0.01)] {
            let n = turns(drop, p);
            assert!(drop / n as f64 <= p + 1e-9);
            assert!(n == 1 || drop / (n - 1) as f64 > p);
        }
    }

    #[test]
    fn rings_go_out_to_the_wall_no_more_than_a_stepover_apart() {
        // a 30 mm hole, 6 mm cutter at 40 %: from 2.7 mm out to 12 mm in steps of at most 2.4 mm
        let r = ring_radii(2.7, 12.0, 2.4);
        assert_eq!(r.len(), 4);
        assert_eq!(*r.last().unwrap(), 12.0);
        let mut prev = 2.7;
        for q in &r {
            assert!(*q > prev && q - prev <= 2.4 + 1e-9);
            prev = *q;
        }
        // just past the core-free circle: one ring, the wall
        assert_eq!(ring_radii(2.7, 2.71, 2.4), vec![2.71]);
        // an exact multiple of the stepover is not one ring more
        assert_eq!(ring_radii(1.0, 3.0, 1.0), vec![2.0, 3.0]);
    }

    fn circle_pts(c: [f64; 2], r: f64, n: usize, turn: f64) -> Vec<i64> {
        (0..n)
            .flat_map(|i| {
                let a = turn + std::f64::consts::TAU * i as f64 / n as f64;
                [
                    ((c[0] + r * a.cos()) * 1000.0).round() as i64,
                    ((c[1] + r * a.sin()) * 1000.0).round() as i64,
                ]
            })
            .collect()
    }

    #[test]
    fn a_circle_is_fitted_wherever_its_points_sit() {
        // an odd count and a turned start: the bounding box is narrower than the circle, the fit is not
        for (c, r, n, turn) in [
            ([20.0, 15.0], 5.0, 157, 0.0),
            ([120.5, 80.25], 2.0, 63, 0.3),
            ([7.0, 9.0], 15.0, 471, 1.1),
            ([3.0, 3.0], 0.6, 32, 0.05),
        ] {
            let (fc, fr) =
                crate::shapes::fit_circle(&circle_pts(c, r, n, turn), ROUND_TOL).expect("a circle");
            assert!((fc[0] - c[0]).abs() < 1e-3 && (fc[1] - c[1]).abs() < 1e-3);
            assert!((fr - r).abs() < 1e-3, "radius {fr} for {r}");
        }
        // half the points left out: still the same circle
        let half: Vec<i64> = circle_pts([10.0, 10.0], 4.0, 100, 0.0)[..100].to_vec();
        let (fc, fr) = crate::shapes::fit_circle(&half, ROUND_TOL).expect("an arc of a circle");
        assert!(
            (fc[0] - 10.0).abs() < 2e-3 && (fc[1] - 10.0).abs() < 2e-3 && (fr - 4.0).abs() < 2e-3
        );
    }

    #[test]
    fn a_shape_that_is_not_round_is_no_circle() {
        // an ellipse 0.1 mm out of round, a square, a line
        let mut oval = circle_pts([10.0, 10.0], 5.0, 120, 0.0);
        for q in oval.chunks_exact_mut(2) {
            q[0] = 10_000 + ((q[0] - 10_000) as f64 * 1.02).round() as i64;
        }
        assert!(crate::shapes::fit_circle(&oval, ROUND_TOL).is_none());
        assert!(crate::shapes::fit_circle(
            &[0, 0, 10_000, 0, 10_000, 10_000, 0, 10_000, 5_000, 0],
            ROUND_TOL
        )
        .is_none());
        assert!(crate::shapes::fit_circle(&[0, 0, 5_000, 0, 10_000, 0], ROUND_TOL).is_none());
        assert!(crate::shapes::fit_circle(&[0, 0, 5_000, 0], ROUND_TOL).is_none());
    }
}
