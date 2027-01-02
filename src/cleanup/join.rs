//! Clean up's Join: open paths whose ends meet within the tolerance become one path, closed when the chain comes round.
//!
//! Curve shapes join too (native curves CV4b, the maintainer's decision of 21 December 2026). A chain of curves only stays
//! a curve, exactly: each piece keeps its segments and a gap between two ends is bridged by a straight line (or, under
//! [`MIN_LEN_MM`](crate::curve::MIN_LEN_MM), closed by moving the next start, which [`Builder`] adds to the bound `ce`).
//! A chain with a polyline in it becomes a polyline of the pieces' points (a curve's derived points), as polylines join;
//! the curves it took in are listed in [`Report::to_polyline`] (removed ones) or are replaced by it, so the edit names
//! them afterwards and Undo brings them back (CVD4 as amended on 19 December 2026).
use super::{dist, is_open_path, plain, pts, Options, Report, P};
use crate::curve::{Builder, Moves};
use crate::model::{LoopData, Points};
use crate::shapes::S;

/// Whether Join may take `l`: an open polyline that is not a drawn shape, or an open curve shape.
pub(super) fn joinable(l: &LoopData) -> bool {
    (plain(l) || l.is_native()) && is_open_path(l)
}

/// The ends of a shape as Join reads them: a curve's exact ends, a polyline's first and last point.
pub(super) fn ends(l: &LoopData) -> (P, P) {
    if let Some(n) = l.native() {
        let c = n.contour();
        return (c.start, c.end());
    }
    let v = pts(l);
    (v[0], v[v.len() - 1])
}

/// Pieces joined so far, in order: shape index and whether it runs backwards. `points` counts the points a polyline of
/// them has (shared ends once), including the final point that closure removes.
#[derive(Clone, Debug)]
struct Chain {
    links: Vec<(usize, bool)>,
    head: P,
    tail: P,
    points: usize,
}

/// Closing drops the last endpoint. Three vertices must remain.
pub(crate) fn can_close(points: usize) -> bool {
    points >= 4
}

impl Chain {
    fn reverse(&mut self) {
        self.links.reverse();
        for l in &mut self.links {
            l.1 = !l.1;
        }
        std::mem::swap(&mut self.head, &mut self.tail);
    }

    fn comes_round(&self, tol: f64) -> bool {
        can_close(self.points) && dist(self.head, self.tail) <= tol
    }
}

/// Joins the open shapes `ids` of `out` (indices into `loops`, which `out` started as a copy of; those `out` already
/// dropped are not among them). The first piece's shape keeps the joined path, and an open one runs the way that shape ran; the
/// others become `None`. Only shapes with the same number in `alike` join.
pub(super) fn join(
    loops: &[LoopData],
    alike: &[usize],
    out: &mut [Option<LoopData>],
    ids: &[usize],
    o: Options,
    report: &mut Report,
) {
    let mut chains: Vec<Option<Chain>> = ids
        .iter()
        .map(|&i| {
            out[i].as_ref().map(|l| {
                let (head, tail) = ends(l);
                Chain {
                    links: vec![(i, false)],
                    head,
                    tail,
                    points: l.pts.len() / 2,
                }
            })
        })
        .collect();
    // a chain is known by its first shape
    let first = |c: &Chain| c.links[0].0;
    let mut closed: Vec<usize> = Vec::new();
    // grow each chain at its tail; then once more, every open chain turned round, so a chain also grows at its start
    for pass in 0..2 {
        if pass == 1 {
            for c in chains.iter_mut().flatten() {
                if !closed.contains(&first(c)) {
                    c.reverse();
                }
            }
        }
        for a in 0..chains.len() {
            loop {
                let Some(ca) = chains[a].as_ref() else { break };
                let ia = first(ca);
                if closed.contains(&ia) {
                    break;
                }
                // a chain whose two ends meet is closed
                if ca.comes_round(o.tol) {
                    closed.push(ia);
                    break;
                }
                // otherwise the nearest end of another chain within the tolerance continues it
                let mut best: Option<(usize, bool, f64)> = None; // chain, true when its tail is the match
                for (b, cb) in chains.iter().enumerate() {
                    let Some(cb) = cb.as_ref().filter(|_| b != a) else {
                        continue;
                    };
                    if closed.contains(&first(cb)) || alike[ia] != alike[first(cb)] {
                        continue;
                    }
                    let (d0, d1) = (dist(ca.tail, cb.head), dist(ca.tail, cb.tail));
                    let (d, rev) = if d0 <= d1 { (d0, false) } else { (d1, true) };
                    if d <= o.tol && best.is_none_or(|(_, _, bd)| d < bd) {
                        best = Some((b, rev, d));
                    }
                }
                let Some((b, rev, _)) = best else { break };
                let Some(mut cb) = chains[b].take() else {
                    break;
                };
                if rev {
                    cb.reverse();
                }
                let Some(ca) = chains[a].as_mut() else { break };
                // the two ends are one point: the first piece's stays
                ca.points += cb.points - 1;
                ca.tail = cb.tail;
                ca.links.extend(cb.links);
                report.joined += 1;
            }
        }
    }
    // the results, read before any is written back: the first piece's slot keeps the joined path, the others are gone
    let mut made: Vec<(usize, Option<LoopData>)> = Vec::new();
    for (k, &i) in ids.iter().enumerate() {
        let Some(mut c) = chains[k].take() else {
            made.push((i, None));
            continue;
        };
        let close = c.comes_round(o.tol);
        // an open path runs the way the shape that keeps it did: a flute's taper and its flip are read from the start
        if !close && c.links.contains(&(i, true)) {
            c.reverse();
        }
        if close {
            report.closed += 1;
        }
        let Some(l) = out[i].as_ref().filter(|_| c.links.len() > 1 || close) else {
            continue;
        };
        let others = c.links.iter().map(|&(j, _)| j).filter(|&j| j != i);
        report.into.extend(others.map(|j| (j, i)));
        if c.links.iter().all(|&(j, _)| loops[j].is_native()) {
            let pieces = c
                .links
                .iter()
                .map(|&(j, rev)| Some((out[j].as_ref()?, rev)));
            let pieces: Option<Vec<_>> = pieces.collect();
            if let Some(r) = pieces.and_then(|p| joined_curve(&p, l, close)) {
                made.push((i, Some(r)));
                continue;
            }
        }
        made.push((i, Some(polyline(out, l, &c, close))));
        report.to_polyline.extend(
            c.links
                .iter()
                .map(|&(j, _)| j)
                .filter(|&j| j != i && loops[j].is_native()),
        );
    }
    for (i, l) in made {
        out[i] = l;
    }
}

/// The curve of `pieces` (each with whether it runs backwards) in the place of `l`, exactly: every piece's segments, joined end to start by
/// [`Builder`] (a straight line across a gap). The bound `ce` is the largest of the pieces' and what joining moved. `None` when one is no
/// curve or the result is not a valid one; a chain of Join then becomes a polyline.
pub(crate) fn joined_curve(
    pieces: &[(&LoopData, bool)],
    l: &LoopData,
    close: bool,
) -> Option<LoopData> {
    let (mut r, _) = joined_segments(pieces, l, close)?;
    r.number_as(l);
    Some(r)
}

/// [`joined_curve`] with where the segments of each piece went, and with new numbers for its nodes.
pub(crate) fn joined_segments(
    pieces: &[(&LoopData, bool)],
    l: &LoopData,
    close: bool,
) -> Option<(LoopData, Vec<Moves>)> {
    let mut ce = 0.0f64;
    let mut exact = true;
    for (piece, _) in pieces {
        if let Some(e) = piece.native()?.error_bound() {
            ce = ce.max(e);
            exact = false;
        }
    }
    // the builder starts from the pieces' bound and adds any sub-nanometre move of a joint's start to it
    let mut b = Builder::with_bound(ce);
    let mut went = vec![];
    for (piece, rev) in pieces {
        let c = piece.native()?.contour();
        went.push(match rev {
            true => b.extend(&c.reversed().0),
            false => b.extend(c),
        });
    }
    let (k, ce) = b.finish(close).ok()?;
    let mut r = l.clone();
    let bound = if exact && ce == 0.0 { None } else { Some(ce) };
    let count = k.node_count();
    r.set_native(k, bound).ok()?;
    let moves = pieces.iter().zip(went).map(|((_, rev), mut segs)| {
        // the node a segment starts at, and after the last one that it ends at
        let starts = segs.iter().map(|s| s.map(|s| s % count));
        let end = segs.last().copied().flatten().map(|s| (s + 1) % count);
        let mut nodes: Vec<Option<usize>> = starts.chain([end]).collect();
        if *rev {
            segs.reverse();
            nodes.reverse();
        }
        let one = |v: Vec<Option<usize>>| v.into_iter().map(|k| k.map(|k| (0, k))).collect();
        Moves {
            nodes: one(nodes),
            segs: one(segs),
            reversed: *rev,
        }
    });
    let moves = moves.collect();
    Some((r, moves))
}

/// The polyline of the chain `c` in the place of `l`: each piece's points in order (a curve's derived points), the shared
/// ends once (the first piece's stays).
fn polyline(out: &[Option<LoopData>], l: &LoopData, c: &Chain, close: bool) -> LoopData {
    let mut v: Vec<P> = Vec::new();
    for (k, &(j, rev)) in c.links.iter().enumerate() {
        let Some(piece) = out[j].as_ref() else {
            continue;
        };
        let mut p = pts(piece);
        if rev {
            p.reverse();
        }
        v.extend(p.into_iter().skip(usize::from(k > 0)));
    }
    let mut r = l.clone();
    if close {
        v.pop();
        r.c = 1;
    }
    r.drop_native();
    let xy = (v.iter())
        .flat_map(|q| [(q[0] * S).round() as i64, (q[1] * S).round() as i64])
        .collect();
    r.pts = Points::new(xy);
    r.number_as(l);
    r
}

#[cfg(test)]
mod tests;
