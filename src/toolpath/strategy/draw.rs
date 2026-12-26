//! Draw operation: pen/marker outlines, edge deduplication, hatch fills and stroke joining.
use super::super::geom::path_f;
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::{no_shapes_note, num, to_fixed, tool_label};
use super::{points_skipped_note, OpInput, Planned, Prepared, ResolvedTools, Strategy};
use crate::i18n::tr_f;
use crate::model::{Tool, Units};
use crate::opkind::{OpKind, Setting};
use crate::opsettings::{CommonSettings, DrawSettings, ResolvedOp};
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};

pub(in crate::toolpath) struct Draw;

struct DrawReady {
    tool: Tool,
    strokes: Vec<(Vec<[f64; 2]>, bool, bool)>,
    fill: Option<(Vec<Vec<[f64; 2]>>, f64)>,
    down: f64,
    up: f64,
}

enum DrawPrep {
    Empty,
    Ready(Box<DrawReady>),
}

/// A Draw operation: the pen follows the outline of every shape once, down at Z0 (a little below it for a spring-loaded holder),
/// lifted a few millimetres between strokes. The strokes are ordered nearest first so the pen travels as little as it can.
impl Strategy for Draw {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Draw]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let k = input.k;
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
            return Ok(Prepared::new(notes, DrawPrep::Empty, 0));
        }
        // the pen and its checks, the heights, the fill and the joins, resolved once
        let (_, d) = settings(input.resolved()?)?;
        let tool = &d.pen;
        let down = d.z0 - d.pen_down;
        let up = d.z0 + d.lift;
        // what is drawn: every outline, closed or open; a drill point has none
        let mut strokes: Vec<(Vec<[f64; 2]>, bool)> = vec![];
        for l in &mine {
            let n = l.pts().len() / 2;
            if n < 2 {
                continue;
            }
            let p = l.path();
            let closed = l.closed() && n > 2;
            let v = path_f(&p, false, closed);
            if v.len() >= 2 {
                strokes.push((v, closed));
            }
        }
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        // what there is to fill: the shapes as drawn, before edges they share are taken out; the same outline twice is one shape
        let mut shapes: Vec<Vec<[f64; 2]>> = vec![];
        if d.hatch.is_some() {
            let mut seen = std::collections::HashSet::new();
            for (v, _) in strokes.iter().filter(|(_, closed)| *closed) {
                if seen.insert(outline_key(v)) {
                    shapes.push(v.clone());
                }
            }
            if d.hatch.as_ref().is_some_and(|h| !h.outline) {
                strokes.retain(|(_, closed)| !*closed);
            }
        }
        // an edge shared by two shapes is drawn once
        let strokes = dedupe_edges(strokes);
        let mut strokes: Vec<(Vec<[f64; 2]>, bool, bool)> =
            strokes.into_iter().map(|(v, c)| (v, c, false)).collect();
        // the closed shapes and the line spacing, kept to check that a join between two lines of the fill stays inside the shapes
        let mut fill: Option<(Vec<Vec<[f64; 2]>>, f64)> = None;
        if let Some(h) = &d.hatch {
            let gap = h.gap;
            let polys = shapes;
            if polys.is_empty() {
                notes.push(
                    Note::of_op(
                        k,
                        tr_f("⚠ {pre}no lines fill its shapes: only closed shapes can be filled. Close them, or turn the filling off.", &[("pre", &pre)]),
                    )
                    .code(NoteCode::DrawNoClosedShapes)
                    .setting(Setting::Hatch),
                );
            }
            let mut lines = hatch_lines(&polys, h.angle, gap, cancel)?;
            if h.cross {
                lines.extend(hatch_lines(&polys, h.angle + 90.0, gap, cancel)?);
            }
            if lines.len() > 200_000 {
                return Err(Note::error(
                    NoteCode::DrawTooManyLines,
                    tr_f(
                        "Operation {n}: the fill would need {lines} lines; use a wider line spacing",
                        &[("n", &(k + 1)), ("lines", &lines.len())],
                    ),
                )
                .setting(Setting::HatchGap)
                .value("lines", lines.len() as f64, Unit::Count)
                .value("gap", gap, Unit::Mm)
                .into());
            }
            strokes.extend(lines.into_iter().map(|l| (l, false, true)));
            fill = Some((polys, gap));
        }
        if strokes.is_empty() {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "⚠ {pre}nothing is drawn: its shapes hold no line to follow.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::DrawNothing)
                .setting(Setting::Shapes),
            );
        }
        let stroke_bytes: usize = strokes
            .iter()
            .map(|(v, _, _)| 32 + v.len() * std::mem::size_of::<[f64; 2]>())
            .sum();
        let fill_bytes: usize = fill.as_ref().map_or(0, |(ps, _)| {
            ps.iter()
                .map(|v| 24 + v.len() * std::mem::size_of::<[f64; 2]>())
                .sum()
        });
        Ok(Prepared::new(
            notes,
            DrawPrep::Ready(Box::new(DrawReady {
                tool: tool.clone(),
                strokes,
                fill,
                down,
                up,
            })),
            stroke_bytes + fill_bytes,
        ))
    }

    fn plan(
        &self,
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let Some(dp) = prep.inner.downcast_ref::<DrawPrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for Draw",
            ));
        };
        let DrawPrep::Ready(ready) = dp else {
            return Ok(Planned::empty(from));
        };
        let DrawReady {
            tool,
            strokes,
            fill,
            down,
            up,
        } = &**ready;
        let k = input.k;
        let (c, d) = settings(input.resolved()?)?;
        let (sz, down, lift, up) = (d.safe_z, *down, d.lift, *up);
        let mut b = PathBuilder::new(k, from);
        if strokes.is_empty() {
            b.pause(c.pause.as_deref(), k, sz);
            let (path, marks, lead_skipped, helix_skipped) = b.finish();
            return Ok(Planned {
                path,
                tools: ResolvedTools::default(),
                notes: vec![],
                marks,
                lead_skipped,
                helix_skipped,
                produced: true,
            });
        }
        let ku = input.units.factor();
        let imp = input.units == Units::Imperial;
        let dec = if imp { 4 } else { 3 };
        b.tool(ToolRole::Main, sz);
        b.op_comment(format!(
            "Operation {}: draw with {}, pen down at {} {} below the stock top, up at {} {} above it",
            k + 1,
            tool_label(&tool.name),
            num(to_fixed(d.pen_down / ku, dec)),
            if imp { "in" } else { "mm" },
            num(to_fixed(lift / ku, dec)),
            if imp { "in" } else { "mm" }
        ));
        b.rapid(None, None, Some(sz), MoveKind::Retract);
        let join_under = d.join;
        let mut here = [from[0], from[1]];
        let reps = d.repeat;
        let dwell = d.dwell;
        let mut idx = 0u32;
        // whether the pen is down at `here`, and whether the stroke it just drew was a line of the fill
        let (mut pen_down, mut last_fill) = (false, false);
        // the direction back along the last stroke from its end (into the shape, for a line of the fill)
        let mut back = [0.0, 0.0];
        for rep in 0..reps {
            if reps > 1 {
                b.op_comment(format!("Repeat {} of {}", rep + 1, reps));
            }
            let mut todo = strokes.clone();
            let mut picked = 0usize;
            while !todo.is_empty() {
                // each pick looks at every point of every stroke left
                cancel.check_every(picked, 16)?;
                picked += 1;
                // the stroke whose start (or end, for an open path; or any corner, for a closed one) is nearest the pen
                let d2 = |a: [f64; 2]| (a[0] - here[0]).powi(2) + (a[1] - here[1]).powi(2);
                let mut best = (f64::MAX, 0usize, 0usize, false); // distance, stroke, start vertex, reversed
                for (i, (v, closed, _)) in todo.iter().enumerate() {
                    if *closed {
                        for (j, q) in v.iter().enumerate().take(v.len() - 1) {
                            let d = d2(*q);
                            if d < best.0 {
                                best = (d, i, j, false);
                            }
                        }
                    } else {
                        let (a, b) = (d2(v[0]), d2(v[v.len() - 1]));
                        if a < best.0 {
                            best = (a, i, 0, false);
                        }
                        if b < best.0 {
                            best = (b, i, 0, true);
                        }
                    }
                }
                let (_, i, j, rev) = best;
                let (mut v, closed, is_fill) = todo.remove(i);
                if closed {
                    v.pop();
                    v.rotate_left(j);
                    let a = v[0];
                    v.push(a);
                }
                if rev {
                    v.reverse();
                }
                idx += 1;
                b.pn = idx;
                let a = v[0];
                let d = best.0.sqrt();
                // stay down and draw across when the gap is small enough (the lines of a fill: when the way across lies inside the shapes)
                let join = pen_down
                    && d > 1e-9
                    && (d <= join_under
                        || (is_fill
                            && last_fill
                            && fill.as_ref().is_some_and(|(polys, gap)| {
                                d <= gap * 1.6 && chord_inside(polys, here, a, back, gap * 0.1)
                            })));
                if join {
                    b.feed(
                        Some(a[0]),
                        Some(a[1]),
                        Some(down),
                        tool.feed,
                        MoveKind::Link,
                    );
                } else {
                    if pen_down {
                        b.rapid(None, None, Some(up), MoveKind::Retract);
                    }
                    if d > 1e-9 || !pen_down {
                        b.rapid(Some(a[0]), Some(a[1]), None, MoveKind::Approach);
                    }
                    b.feed(None, None, Some(down), tool.plunge, MoveKind::Plunge);
                    // to 0.01 s here (a value of the program, not a format), so that every post writes the same value
                    if let Some(w) = dwell {
                        b.dwell(to_fixed(w, 2));
                    }
                }
                for q in &v[1..] {
                    b.feed(Some(q[0]), Some(q[1]), Some(down), tool.feed, MoveKind::Cut);
                }
                pen_down = true;
                last_fill = is_fill;
                if v.len() >= 2 {
                    let (p, q) = (v[v.len() - 2], v[v.len() - 1]);
                    let l = (p[0] - q[0]).hypot(p[1] - q[1]).max(1e-12);
                    back = [(p[0] - q[0]) / l, (p[1] - q[1]) / l];
                }
                // a stroke is a start and an end at the least (`strokes` is built from two-point segments)
                let Some(&end) = v.last() else { continue };
                here = end;
            }
        }
        if pen_down {
            b.rapid(None, None, Some(up), MoveKind::Retract);
        }
        b.pn = 0;
        b.rapid(None, None, Some(sz), MoveKind::Retract);
        b.pause(c.pause.as_deref(), k, sz);
        let (mut path, marks, lead_skipped, helix_skipped) = b.finish();
        // the pen follows the drawing: its arcs are drawn as the arcs they are
        crate::toolpath::native_arcs::apply(&mut path, from, &input.shapes, cancel)?;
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

/// The common and Draw settings of a resolved Draw operation.
fn settings(op: &ResolvedOp) -> Result<(&CommonSettings, &DrawSettings), GenError> {
    let d = op.draw().ok_or_else(|| {
        GenError::internal(format!(
            "internal: no Draw settings for {}",
            op.common.op_kind
        ))
    })?;
    Ok((&op.common, d))
}

/// Whether the straight way from `a` to `b` lies inside the closed polygons (even-odd), judged at three points along it, each
/// moved `nudge` along `inward` first: a line of the fill ends on the edge, and the way along the edge is as good as inside.
fn chord_inside(
    polys: &[Vec<[f64; 2]>],
    a: [f64; 2],
    b: [f64; 2],
    inward: [f64; 2],
    nudge: f64,
) -> bool {
    let inside = |p: [f64; 2]| -> bool {
        let mut n = 0;
        for v in polys {
            for w in v.windows(2) {
                let (p0, p1) = (w[0], w[1]);
                if (p0[1] > p[1]) != (p1[1] > p[1])
                    && p[0] < p0[0] + (p[1] - p0[1]) / (p1[1] - p0[1]) * (p1[0] - p0[0])
                {
                    n += 1;
                }
            }
        }
        n % 2 == 1
    };
    [0.25, 0.5, 0.75].iter().all(|t| {
        inside([
            a[0] + (b[0] - a[0]) * t + inward[0] * nudge,
            a[1] + (b[1] - a[1]) * t + inward[1] * nudge,
        ])
    })
}

/// The same for the same closed outline, wherever it starts and whichever way it goes round: its points in thousandths of a mm, sorted.
fn outline_key(v: &[[f64; 2]]) -> Vec<(i64, i64)> {
    let mut k: Vec<(i64, i64)> = v
        .iter()
        .map(|p| {
            (
                (p[0] * 1000.0).round() as i64,
                (p[1] * 1000.0).round() as i64,
            )
        })
        .collect();
    k.sort_unstable();
    k.dedup();
    k
}

/// Draws an edge that two shapes share once: the strokes are cut into their segments, a segment met twice is kept once, and the
/// segments are chained into strokes again. Strokes without a shared segment come back untouched.
fn dedupe_edges(strokes: Vec<(Vec<[f64; 2]>, bool)>) -> Vec<(Vec<[f64; 2]>, bool)> {
    use std::collections::{HashMap, HashSet};
    let key = |p: [f64; 2]| {
        (
            (p[0] * 1000.0).round() as i64,
            (p[1] * 1000.0).round() as i64,
        )
    };
    let mut seen: HashSet<((i64, i64), (i64, i64))> = HashSet::new();
    let mut dup = false;
    let mut segs: Vec<([f64; 2], [f64; 2])> = vec![];
    for (v, _) in &strokes {
        for w in v.windows(2) {
            let (a, b) = (key(w[0]), key(w[1]));
            if a == b {
                continue;
            }
            if seen.insert((a.min(b), a.max(b))) {
                segs.push((w[0], w[1]));
            } else {
                dup = true;
            }
        }
    }
    if !dup {
        return strokes;
    }
    let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        at.entry(key(s.0)).or_default().push(i);
        at.entry(key(s.1)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let mut out = vec![];
    // chains start where a line ends or branches; what is left is whole loops
    let mut starts: Vec<usize> = (0..segs.len())
        .filter(|&i| at[&key(segs[i].0)].len() != 2 || at[&key(segs[i].1)].len() != 2)
        .collect();
    starts.extend(0..segs.len());
    for s0 in starts {
        if used[s0] {
            continue;
        }
        // begin at the end of the segment that is a real end, if there is one
        let (mut a, mut b) = segs[s0];
        if at[&key(a)].len() == 2 && at[&key(b)].len() != 2 {
            std::mem::swap(&mut a, &mut b);
        }
        used[s0] = true;
        let mut v = vec![a, b];
        loop {
            // `v` starts with `a` and `b` and only ever grows, so it always has a last point
            let Some(&here) = v.last() else { break };
            let next = at[&key(here)].iter().copied().find(|&i| !used[i]);
            let Some(i) = next else { break };
            if at[&key(here)].len() != 2 {
                break;
            }
            used[i] = true;
            let (p, q) = segs[i];
            v.push(if key(p) == key(here) { q } else { p });
        }
        let closed = v.len() > 3 && v.last().is_some_and(|last| key(v[0]) == key(*last));
        out.push((v, closed));
    }
    out
}

/// Parallel lines `gap` apart at `angle` degrees that fill the closed polygons (even-odd: a shape inside another is a hole).
/// Each line is cut where it enters and leaves the shapes, so one is a list of two-point strokes.
fn hatch_lines(
    polys: &[Vec<[f64; 2]>],
    angle: f64,
    gap: f64,
    cancel: &Cancel,
) -> Result<Vec<Vec<[f64; 2]>>, GenError> {
    let (s, c) = angle.to_radians().sin_cos();
    // into a frame where the lines are horizontal
    let to = |p: [f64; 2]| [p[0] * c + p[1] * s, -p[0] * s + p[1] * c];
    let from = |p: [f64; 2]| [p[0] * c - p[1] * s, p[0] * s + p[1] * c];
    let rot: Vec<Vec<[f64; 2]>> = polys
        .iter()
        .map(|v| v.iter().map(|&p| to(p)).collect())
        .collect();
    let (mut y0, mut y1) = (f64::MAX, f64::MIN);
    for p in rot.iter().flatten() {
        y0 = y0.min(p[1]);
        y1 = y1.max(p[1]);
    }
    let mut out = vec![];
    if y0 > y1 {
        return Ok(out);
    }
    let mut row = 0usize;
    let mut y = y0 + gap / 2.0;
    while y < y1 {
        if row.is_multiple_of(64) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let mut xs: Vec<f64> = vec![];
        for v in &rot {
            for w in v.windows(2) {
                let (a, b) = (w[0], w[1]);
                // half-open at the lower end, so a corner on the line counts once
                if (a[1] <= y) != (b[1] <= y) {
                    xs.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        let mut segs: Vec<[f64; 2]> = xs
            .chunks_exact(2)
            .filter(|p| p[1] - p[0] > 0.05)
            .map(|p| [p[0], p[1]])
            .collect();
        // every other line runs the other way, so the pen travels back and forth
        if row % 2 == 1 {
            segs.reverse();
            for s in &mut segs {
                s.reverse();
            }
        }
        for s in segs {
            out.push(vec![from([s[0], y]), from([s[1], y])]);
        }
        row += 1;
        y = y0 + gap / 2.0 + row as f64 * gap;
    }
    Ok(out)
}
