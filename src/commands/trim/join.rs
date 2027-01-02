//! What a piece of a trimmed shape joins.
//!
//! The rule: a piece grows at an end that the trim made, and nowhere else. There it goes on with another piece that was cut there, or with
//! an open shape that ends there, is cut alike and may be changed. So a path that is made always holds a piece, and every other shape stays
//! as it is, whatever it touches. A path that comes round is closed.
use crate::cleanup::{can_close, joined_segments};
use crate::curve::{dist, Moves, Pt};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::shapes::keep::{Became, Carried, Succession};
use crate::trim::MEET_MM;
use crate::why;
use std::collections::HashMap;

/// An open shape that can be part of a path.
struct Open {
    /// Where it is listed.
    slot: usize,
    /// As a curve.
    shape: LoopData,
    ends: [Pt; 2],
    /// Which of its ends the trim made: none of a shape that is no piece.
    cut: [bool; 2],
    piece: bool,
    /// What cuts it: shapes with the same number are cut alike.
    alike: usize,
}

/// A path of some of them in order, each with whether it runs backwards.
struct Path(Vec<(usize, bool)>);

impl Path {
    /// The end of the path, or its beginning: which shape, and which end of it.
    fn end(&self, last: bool) -> (usize, usize) {
        let (i, back) = self.0[if last { self.0.len() - 1 } else { 0 }];
        (i, usize::from(last != back))
    }

    fn turn(&mut self) {
        self.0.reverse();
        self.0.iter_mut().for_each(|l| l.1 = !l.1);
    }

    fn comes_round(&self, all: &[Open]) -> bool {
        let [a, b] = [false, true].map(|last| {
            let (i, e) = self.end(last);
            all[i].ends[e]
        });
        // (the shared points once)
        let points: usize = self.0.iter().map(|l| all[l.0].shape.pts.len() / 2).sum();
        can_close(points + 1 - self.0.len()) && dist(a, b) <= MEET_MM
    }

    /// What goes on at the end of the path: another piece first, then what is nearest. Only where one of the two was cut.
    fn next(&self, all: &[Open], used: &[bool]) -> Option<(usize, bool)> {
        let (i, e) = self.end(true);
        let here = &all[i];
        let free = all.iter().enumerate().filter(|(k, _)| !used[*k]);
        let ends = free.flat_map(|(k, o)| [0, 1].map(|f| (k, o, f)));
        let meets = ends.filter_map(|(k, o, f)| {
            let d = dist(here.ends[e], o.ends[f]);
            let cut = here.cut[e] || o.cut[f];
            (cut && o.alike == here.alike && d <= MEET_MM).then_some((!o.piece, d, k, f == 1))
        });
        let best = meets.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        best.map(|(_, _, k, back)| (k, back))
    }
}

/// The open shapes that can be part of a path: the pieces, and what ends where one of them was cut.
///
/// What may not be changed, is not seen, is made from settings (a letter, a plate) or from other shapes, or lies elsewhere than the trimmed
/// shape (`beside`) is none. A polyline is one as the curve of lines it is.
fn open_shapes(
    d: &ProjectData,
    made: &[(ObjectId, [bool; 2])],
    beside: impl Fn(&LoopData) -> bool,
) -> Vec<Open> {
    let cut_of = |l: &LoopData| made.iter().find(|m| m.0 == l.id).map(|m| m.1);
    let ends = |l: &LoopData| {
        let open = Some(l).filter(|l| !l.closed())?.outline()?;
        (!open.closed).then(|| [open.start, open.end()])
    };
    let pieces = d.loops.iter().filter_map(|l| cut_of(l).zip(ends(l)));
    let cuts: Vec<Pt> = pieces
        .flat_map(|(cut, ends)| [0, 1].map(|k| cut[k].then_some(ends[k])))
        .flatten()
        .collect();
    let alike = d.cut_alike(&d.loops);
    let at_cut = |p: &Pt| cuts.iter().any(|c| dist(*c, *p) <= MEET_MM);
    let of = |(slot, l): (usize, &LoopData)| {
        let (cut, ends) = (cut_of(l), ends(l)?);
        if cut.is_none() {
            let kept = crate::locks::shape(d, l) || d.shape_hidden(l) || !beside(l);
            let made = || why::reshape(d, l).or_else(|| why::made_from_settings(d, l));
            if !ends.iter().any(at_cut) || kept || made().is_some() {
                return None;
            }
        }
        Some(Open {
            slot,
            shape: l.lifted().ok()?,
            ends,
            cut: cut.unwrap_or_default(),
            piece: cut.is_some(),
            alike: alike[slot],
        })
    };
    d.loops.iter().enumerate().filter_map(of).collect()
}

/// The paths with more than one of them in it, or that come round. Each holds a piece.
fn paths(all: &[Open]) -> Vec<Path> {
    let mut used = vec![false; all.len()];
    let mut out = vec![];
    for i in (0..all.len()).filter(|i| all[*i].piece) {
        if std::mem::replace(&mut used[i], true) {
            continue;
        }
        let mut path = Path(vec![(i, false)]);
        for _ in 0..2 {
            while !path.comes_round(all) {
                let Some(next) = path.next(all, &used) else {
                    break;
                };
                used[next.0] = true;
                path.0.push(next);
            }
            path.turn();
        }
        if path.0.len() > 1 || path.comes_round(all) {
            out.push(path);
        }
    }
    out
}

/// After a trim, its pieces `made` (each with which of its ends were cut) go on as one path with what they meet at the cut. The tabs of all
/// of them go to the path, each along with its segment. The shape that is listed first keeps it, and an open path runs the way that shape
/// did. Where that is the trimmed shape, each node of it (`whole`, with the piece and the node there that each of its nodes is) has its
/// number still, in whichever piece it was. Returns what each piece is now, with where its segments went when it was joined, and what became of the tabs.
pub(super) fn at_the_cut(
    d: &mut ProjectData,
    made: &[(ObjectId, [bool; 2])],
    (whole, nodes): (&LoopData, &[Option<(usize, usize)>]),
    beside: impl Fn(&LoopData) -> bool,
) -> (Vec<(ObjectId, Option<Moves>)>, Carried) {
    let all = open_shapes(d, made, beside);
    // the path in the place of the shape that keeps it, and for each shape in one which that is and where its segments went
    let (mut kept, mut into) = (HashMap::new(), HashMap::new());
    for mut path in paths(&all) {
        let close = path.comes_round(&all);
        let Some(&(keeper, back)) = path.0.iter().min_by_key(|l| all[l.0].slot) else {
            continue;
        };
        if back {
            path.turn();
        }
        if close {
            // (round from there)
            let first = path.0.iter().position(|l| l.0 == keeper);
            path.0.rotate_left(first.unwrap_or_default());
        }
        let pieces: Vec<_> = (path.0.iter())
            .map(|&(i, back)| (&all[i].shape, back))
            .collect();
        // (not when it would be no valid curve: then they stay apart)
        let was = &all[keeper].shape;
        let Some((mut l, moves)) = joined_segments(&pieces, was, close) else {
            continue;
        };
        let to = |id: ObjectId, node: usize| {
            let k = path.0.iter().position(|o| all[o.0].shape.id == id)?;
            Some((*moves[k].nodes.get(node)?)?.1)
        };
        let count = l.nodes().len();
        let numbers = if was.id == whole.id {
            let pairs = nodes.iter().enumerate().filter_map(|(k, at)| {
                let (piece, node) = (*at)?;
                Some((k, to(made.get(piece)?.0, node)?))
            });
            whole.numbers().carried(nodes.len(), count, pairs)
        } else {
            let own = was.nodes().len();
            let pairs = (0..own).filter_map(|k| Some((k, to(was.id, k)?)));
            was.numbers().carried(own, count, pairs)
        };
        l.renumber(numbers);
        for (&(i, _), moves) in path.0.iter().zip(moves) {
            into.insert(all[i].slot, (l.id, moves));
        }
        kept.insert(all[keeper].slot, l);
    }
    let mut became = Succession::default();
    let mut now: HashMap<ObjectId, (ObjectId, Moves)> = HashMap::new();
    for (slot, old) in std::mem::take(&mut d.loops).into_iter().enumerate() {
        d.loops.extend(kept.remove(&slot));
        let Some((id, moves)) = into.remove(&slot) else {
            d.loops.push(old);
            continue;
        };
        now.insert(old.id, (id, moves.clone()));
        became.say(old, Became::Moved(vec![id], moves));
    }
    let carried = became.carry(d);
    let of = |id: ObjectId| match now.get(&id) {
        Some((id, moves)) => (*id, Some(moves.clone())),
        None => (id, None),
    };
    (made.iter().map(|m| of(m.0)).collect(), carried)
}
