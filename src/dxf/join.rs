//! Joining DXF paths whose ends touch, with their native forms (CV2b) joined the same way.
use super::{native, Path, JOIN, P};

pub(super) fn near(a: P, b: P) -> bool {
    (a[0] - b[0]).abs() <= JOIN
        && (a[1] - b[1]).abs() <= JOIN
        && ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt() <= JOIN
}

/// Join open paths whose ends touch into longer paths; a chain that returns to its start is closed. Also the number of
/// pieces left out because they were drawn twice.
pub(super) fn join(paths: Vec<Path>) -> (Vec<Path>, usize) {
    let (mut done, open): (Vec<Path>, Vec<Path>) = paths.into_iter().partition(|p| p.closed);
    // a piece drawn twice (either way round) is kept once: chaining both would run out and back along it, and the
    // outline it belongs to would never close
    let same = |a: &[P], b: &[P]| {
        a.len() == b.len()
            && (a.iter().zip(b).all(|(p, q)| near(*p, *q))
                || a.iter().zip(b.iter().rev()).all(|(p, q)| near(*p, *q)))
    };
    let mut kept: Vec<Path> = Vec::with_capacity(open.len());
    let mut twice = 0;
    for p in open.into_iter().filter(|p| p.pts.len() >= 2) {
        if kept.iter().any(|k| same(&k.pts, &p.pts)) {
            twice += 1;
        } else {
            kept.push(p);
        }
    }
    let mut open: Vec<Option<Path>> = kept.into_iter().map(Some).collect();
    for s in 0..open.len() {
        let Some(mut chain) = open[s].take() else {
            continue;
        };
        let mut pieces: Option<std::collections::VecDeque<native::Native>> = chain
            .native
            .take()
            .map(|n| std::collections::VecDeque::from([n]));
        loop {
            let mut grew = false;
            for k in 0..open.len() {
                let Some(p) = open[k].as_ref() else { continue };
                let (cs, ce) = (chain.pts[0], chain.pts[chain.pts.len() - 1]);
                let (ps, pe) = (p.pts[0], p.pts[p.pts.len() - 1]);
                let mut add: Option<Vec<P>> = None;
                let (mut front, mut turn) = (false, false);
                if near(ce, ps) {
                    add = Some(p.pts[1..].to_vec());
                } else if near(ce, pe) {
                    add = Some(p.pts.iter().rev().skip(1).cloned().collect());
                    turn = true;
                } else if near(cs, pe) {
                    add = Some(p.pts[..p.pts.len() - 1].to_vec());
                    front = true;
                } else if near(cs, ps) {
                    add = Some(p.pts.iter().skip(1).rev().cloned().collect());
                    (front, turn) = (true, true);
                }
                if let Some(a) = add {
                    // the native forms join as the points do: the piece turned round where its points are
                    let piece = open[k].take().and_then(|p| p.native);
                    let piece = if turn { piece.map(native::rev) } else { piece };
                    match (&mut pieces, piece) {
                        (Some(list), Some(q)) if front => list.push_front(q),
                        (Some(list), Some(q)) => list.push_back(q),
                        _ => pieces = None,
                    }
                    if front {
                        let mut n = a;
                        n.append(&mut chain.pts);
                        chain.pts = n;
                    } else {
                        chain.pts.extend(a);
                    }
                    grew = true;
                    break;
                }
            }
            if !grew {
                break;
            }
        }
        if chain.pts.len() > 2 && near(chain.pts[0], chain.pts[chain.pts.len() - 1]) {
            chain.pts.pop();
            chain.closed = true;
        }
        chain.native = pieces.map(|list| native::join_all(list, chain.closed));
        done.push(chain);
    }
    (done, twice)
}
