//! Flute operation: the tool follows each path at the depth its profile gives, weaving the pattern over it (`crate::flute`), in passes.
use super::super::geom::{nearest_on_ring, path_f, ring_from};
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::plan::start_points;
use super::super::{no_shapes_note, num, to_fixed, ToolGeo};
use super::{
    custom_feeds_note, depth_exceeds_note, op_header_comment, points_skipped_note, too_many_passes,
    OpInput, Planned, Prepared, ResolvedTools, Strategy,
};
use crate::flute::{self, SampleError};
use crate::i18n::tr_f;
use crate::model::*;
use crate::opkind::{OpKind, Setting};
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};

pub(in crate::toolpath) struct Flute;

/// How far apart the points of a bending stretch are, mm.
const STEP: f64 = 0.25;

/// One path as the tool follows it: x, y and the depth below the top (negative = above it).
struct Track {
    pts: Vec<[f64; 3]>,
    closed: bool,
    /// The deepest point of the path, and the number of passes it takes.
    deepest: f64,
    passes: usize,
}

struct FluteReady {
    tool: Tool,
    geo: ToolGeo,
    tracks: Vec<Track>,
    z0: f64,
    sz: f64,
    alt: bool,
}

enum FlutePrep {
    Empty,
    Ready(Box<FluteReady>),
}

/// A Flute operation: each shape's outline is a path the tool follows on the line, at a depth that changes along it (a taper in and
/// out, a ramp, or constant), with an optional pattern (rises and sideways waves). Deeper cuts go down in passes, each at most one
/// pass depth below the one before, so a pass never takes more than that anywhere along the path.
impl Strategy for Flute {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Flute]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let k = input.k;
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let fl = |v: f64| num(to_fixed(v / ku, if imp { 4 } else { 3 }));
        let pre = format!("Op {}: ", k + 1);
        let mut notes = Vec::new();
        let mut mine = input.shapes.clone();
        let n = mine.len();
        mine.retain(|l| !l.is_point());
        if mine.len() < n {
            notes.push(points_skipped_note(k, &pre, n - mine.len()));
        }
        if mine.is_empty() {
            notes.push(
                Note::of_op(k, no_shapes_note(k))
                    .code(NoteCode::NoShapes)
                    .setting(Setting::Shapes),
            );
            return Ok(Prepared::new(notes, FlutePrep::Empty, 0));
        }
        // the tool (with this operation's own feeds and speeds) and its checks: after the shapes', so no shapes stays a note
        let op = input.resolved()?;
        let fs = op.flute().ok_or_else(|| {
            GenError::internal(format!("internal: Op {}: no flute settings", k + 1))
        })?;
        custom_feeds_note(&fs.held, &mut notes, k, "", Some(&fs.tool.id));
        let tool = fs.tool.clone();
        let (f, depth) = (&fs.flute, op.common.depth);
        let deepest = fs.deepest;
        let pd = fs.pass;
        if (deepest / pd).ceil() > 5000.0 {
            return Err(too_many_passes(tr_f("Operation {n}: a pass depth of {v2} {un} for a depth of {v3} {un2} would take {nz} passes; raise the pass depth.", &[("n", &(k + 1)), ("v2", &fl(pd)), ("un", &un), ("v3", &fl(deepest)), ("un2", &un), ("nz", &((deepest / pd).ceil() as usize))]), pd, deepest, (deepest / pd).ceil() as usize));
        }
        if deepest > fs.stock_t {
            notes.push(depth_exceeds_note(
                k,
                tr_f("⚠ {pre}depth exceeds stock thickness.", &[("pre", &pre)]),
                deepest,
                fs.stock_t,
            ));
        }
        let (z0, sz) = (fs.z0, fs.safe_z);
        let geo = ToolGeo::new(&tool);
        if geo.cone || matches!(geo.shape, super::super::ShapeKind::Ball) {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}the groove is {w} {un} wide at its deepest.",
                        &[
                            ("pre", &pre),
                            ("w", &fl(geo.r_at(deepest) * 2.0)),
                            ("un", &un),
                        ],
                    ),
                )
                .code(NoteCode::FluteGrooveWidth)
                .setting(Setting::Tool)
                .tool(ToolRole::Main, Some(&tool.id))
                .value("width", geo.r_at(deepest) * 2.0, Unit::Mm),
            );
        }

        let starts = start_points(&input.shapes);
        let mut seen = std::collections::HashSet::new();
        let mut tracks = Vec::new();
        for l in &mine {
            if l.pts().len() / 2 < 2 || !seen.insert(l.pts()) {
                continue;
            }
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let closed = l.closed() && l.pts().len() / 2 > 2;
            let mut pts = path_f(&l.path(), false, closed);
            // a closed path begins at the start point placed on it: the profile and the pattern are measured from there
            if closed {
                if let Some((q, seg, _)) = starts
                    .iter()
                    .map(|s| nearest_on_ring(&pts, *s))
                    .filter(|(_, _, d)| *d < 0.05)
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                {
                    pts = ring_from(&pts, seg, q);
                }
            }
            let s = flute::sample(&pts, closed, f, depth, STEP).map_err(|e| match e {
                SampleError::TooMany(n) => GenError::from(
                    Note::error(NoteCode::FlutePatternPoints, tr_f("Operation {n}: the pattern would need {pts} points on one path; make its waves longer", &[("n", &(k + 1)), ("pts", &n)]))
                        .setting(Setting::FlutePattern)
                        .value("points", n as f64, Unit::Count),
                ),
            })?;
            if s.len() < 2 {
                continue;
            }
            let deep = s.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
            if deep <= 1e-9 {
                continue;
            }
            tracks.push(Track {
                passes: ((deep / pd) - 1e-9).ceil().max(1.0) as usize,
                deepest: deep,
                pts: s,
                closed,
            });
        }
        if tracks.is_empty() {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}nothing to cut: the depth along the paths never goes below the surface.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::FluteNothingBelowSurface)
                .setting(Setting::FluteProfile),
            );
            return Ok(Prepared::new(notes, FlutePrep::Empty, 0));
        }
        let bytes = tracks
            .iter()
            .map(|t| 48 + t.pts.len() * std::mem::size_of::<[f64; 3]>())
            .sum();
        Ok(Prepared::new(
            notes,
            FlutePrep::Ready(Box::new(FluteReady {
                tool,
                geo,
                tracks,
                z0,
                sz,
                alt: f.alt,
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
        let Some(fp) = prep.inner.downcast_ref::<FlutePrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for Flute",
            ));
        };
        let FlutePrep::Ready(ready) = fp else {
            return Ok(Planned::empty(from));
        };
        let FluteReady {
            tool,
            geo,
            tracks,
            z0,
            sz,
            alt,
        } = &**ready;
        let k = input.k;
        let pause = input.resolved()?.common.pause.as_deref();
        let (z0, sz) = (*z0, *sz);
        let mut b = PathBuilder::new(k, from);
        b.tool(ToolRole::Main, sz);
        b.op_comment(op_header_comment(k, OpKind::Flute, tool, geo, input.units));
        b.rapid(None, None, Some(sz), MoveKind::Retract);
        // the height of a point on a pass that goes no deeper than `cap`; lifted points never above the safe height
        let z_of = |d: f64, cap: f64| (z0 - d.min(cap)).min(sz);
        // a move down is held to the plunge feed along Z
        let feed_to = |a: [f64; 3], b: [f64; 3]| {
            let dz = b[2] - a[2];
            if dz >= -1e-9 {
                return tool.feed;
            }
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + dz * dz).sqrt();
            tool.feed.min(tool.plunge * len / -dz)
        };
        let mut here = [from[0], from[1]];
        let mut todo: Vec<usize> = (0..tracks.len()).collect();
        let mut pass_no = 0u32;
        while !todo.is_empty() {
            // a check per path: picking it looks at every path left, and its passes are written in full
            cancel.check()?;
            // the path that starts nearest the tool (an open one may start at either end)
            let d2 = |p: [f64; 3]| (p[0] - here[0]).powi(2) + (p[1] - here[1]).powi(2);
            let (mut best, mut rev, mut bd) = (0usize, false, f64::MAX);
            for (i, &t) in todo.iter().enumerate() {
                let tr = &tracks[t];
                let (a, e) = (d2(tr.pts[0]), d2(tr.pts[tr.pts.len() - 1]));
                if a < bd {
                    (best, rev, bd) = (i, false, a);
                }
                if !tr.closed && e < bd {
                    (best, rev, bd) = (i, true, e);
                }
            }
            let tr = &tracks[todo.remove(best)];
            let mut pts: Vec<[f64; 3]> = tr.pts.clone();
            if rev {
                pts.reverse();
            }
            let mut at = [pts[0][0], pts[0][1], sz];
            b.rapid(Some(at[0]), Some(at[1]), None, MoveKind::Approach);
            for pass in 1..=tr.passes {
                pass_no += 1;
                b.pn = pass_no;
                let cap = tr.deepest * pass as f64 / tr.passes as f64;
                if pass > 1 {
                    if tr.closed || *alt {
                        if !tr.closed {
                            pts.reverse();
                        }
                    } else {
                        b.rapid(None, None, Some(sz), MoveKind::Retract);
                        b.rapid(Some(pts[0][0]), Some(pts[0][1]), None, MoveKind::Approach);
                        at = [pts[0][0], pts[0][1], sz];
                    }
                }
                let first = [pts[0][0], pts[0][1], z_of(pts[0][2], cap)];
                if (first[2] - at[2]).abs() > 1e-9 {
                    let fd = if first[2] < at[2] {
                        tool.plunge
                    } else {
                        tool.feed
                    };
                    b.feed(None, None, Some(first[2]), fd, MoveKind::Plunge);
                }
                at = first;
                let pass_pts: Vec<[f64; 3]> =
                    pts.iter().map(|p| [p[0], p[1], z_of(p[2], cap)]).collect();
                for q in straighten(&pass_pts).into_iter().skip(1) {
                    b.feed(
                        Some(q[0]),
                        Some(q[1]),
                        Some(q[2]),
                        feed_to(at, q),
                        MoveKind::Cut,
                    );
                    at = q;
                }
            }
            b.rapid(None, None, Some(sz), MoveKind::Retract);
            here = [at[0], at[1]];
        }
        b.pn = 0;
        b.pause(pause, k, sz);
        let (path, marks, lead_skipped, helix_skipped) = b.finish();
        Ok(Planned {
            path,
            tools: ResolvedTools::main(tool.clone()),
            notes: vec![],
            marks,
            lead_skipped,
            helix_skipped,
            produced: true,
        })
    }
}

/// The points of a pass without those that lie on the straight line between their neighbours (within 0.5 µm): the flat bottom of a
/// pass that is capped, the middle of a taper. Repeated points go too.
fn straighten(pts: &[[f64; 3]]) -> Vec<[f64; 3]> {
    const TOL: f64 = 0.0005;
    let off_line = |a: [f64; 3], b: [f64; 3], p: [f64; 3]| -> f64 {
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
        let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
        if l2 < 1e-18 {
            return (ap[0] * ap[0] + ap[1] * ap[1] + ap[2] * ap[2]).sqrt();
        }
        let t = (ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / l2;
        if !(-1e-9..=1.0 + 1e-9).contains(&t) {
            return f64::INFINITY;
        }
        let d = [ap[0] - ab[0] * t, ap[1] - ab[1] * t, ap[2] - ab[2] * t];
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    let mut out: Vec<[f64; 3]> = Vec::with_capacity(pts.len());
    // the points left out since the last one kept: each must stay on the line from it to the next point kept
    let mut skipped: Vec<[f64; 3]> = Vec::new();
    for &p in pts {
        let Some(&anchor) = out.last() else {
            out.push(p);
            continue;
        };
        if (p[0] - anchor[0]).abs() < 1e-9
            && (p[1] - anchor[1]).abs() < 1e-9
            && (p[2] - anchor[2]).abs() < 1e-9
        {
            continue;
        }
        match skipped.last().copied() {
            None => skipped.push(p),
            Some(prev) => {
                if skipped.len() < 4096 && skipped.iter().all(|&s| off_line(anchor, p, s) <= TOL) {
                    skipped.push(p);
                } else {
                    out.push(prev);
                    skipped.clear();
                    skipped.push(p);
                }
            }
        }
    }
    if let Some(&last) = skipped.last() {
        out.push(last);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::straighten;

    #[test]
    fn straight_runs_become_one_move_and_bends_stay() {
        let line: Vec<[f64; 3]> = (0..=10).map(|i| [i as f64, 0.0, -1.0]).collect();
        assert_eq!(straighten(&line), vec![[0.0, 0.0, -1.0], [10.0, 0.0, -1.0]]);
        // a slope then a flat: the corner where they meet stays
        let mut v: Vec<[f64; 3]> = (0..=4)
            .map(|i| [i as f64, 0.0, -(i as f64) * 0.5])
            .collect();
        v.extend((5..=8).map(|i| [i as f64, 0.0, -2.0]));
        assert_eq!(
            straighten(&v),
            vec![[0.0, 0.0, 0.0], [4.0, 0.0, -2.0], [8.0, 0.0, -2.0]]
        );
        // a turn back along the same line is not straight
        assert_eq!(
            straighten(&[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 0.0, 0.0]]).len(),
            3
        );
        // a gentle curve keeps its points
        let arc: Vec<[f64; 3]> = (0..=20)
            .map(|i| {
                let a = i as f64 * 0.05;
                [10.0 * a.cos(), 10.0 * a.sin(), 0.0]
            })
            .collect();
        assert_eq!(straighten(&arc).len(), arc.len());
    }
}
