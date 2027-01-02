//! A corner that was rounded again with another radius, as the outlines show it.
use super::judge::{stretched, Wanted, CHANGED, CORNER, CUT_OFF};
use super::seen::{far, Line, Seen, P};

/// Whether `p` of `old` and `q` of `new` are on the same side of one corner that has another radius now, and no farther from its middle
/// than the larger of the two roundings goes: a place on a rounding keeps its distance from the corner.
pub fn same_rounding(old: &Seen, new: &Seen, p: P, q: P) -> bool {
    let [old, new] = [old, new].map(|x| x.curve.as_ref().unwrap_or(&x.line));
    let on = |line: &Line, [a, b]: [f64; 2]| [line.at(a), line.at((a + b) / 2.0), line.at(b)];
    let from: Vec<[P; 3]> = old.bowed().into_iter().map(|x| on(old, x)).collect();
    let to: Vec<[P; 3]> = new.bowed().into_iter().map(|x| on(new, x)).collect();
    let pairs = from.iter().flat_map(|a| to.iter().map(move |b| (a, b)));
    let far_apart = |(a, b): &(&[P; 3], &[P; 3])| far(a[1], b[1]);
    let mut pairs: Vec<_> = pairs.collect();
    pairs.sort_by(|x, y| far_apart(x).total_cmp(&far_apart(y)));
    // (a corner goes with the nearest: one that got sharper reaches out farther)
    let mut met = vec![];
    pairs.retain(|(a, b)| {
        let new = !met.iter().any(|(x, y)| *x == a[1] || *y == b[1]);
        met.extend(new.then_some((a[1], b[1])));
        new
    });
    pairs.into_iter().any(|(a, b)| {
        // (the outline can run the other way now)
        let b = match far(a[0], b[0]) <= far(a[0], b[2]) {
            true => *b,
            false => [b[2], b[1], b[0]],
        };
        let long = [
            far(a[1], a[0]),
            far(a[1], b[0]),
            far(b[1], a[0]),
            far(b[1], b[0]),
        ];
        let long = long.into_iter().fold(0.0, f64::max) + CHANGED;
        // how much nearer to its one end than to the other
        let way = |x: P, c: &[P; 3]| far(x, c[2]) - far(x, c[0]);
        let same = way(p, a) * way(q, &b) >= 0.0 || way(p, a).abs().min(way(q, &b).abs()) < CUT_OFF;
        same && far(p, a[1]) <= long && far(q, b[1]) <= long
    })
}

/// The places of `old` on `new`, which has another size: at their share of the box, as near as the corners allow.
pub fn in_the_box(old: &Seen, new: &Seen) -> Wanted {
    let frame = |line: &Line| {
        let end = |k: usize, f: fn(f64, f64) -> f64| {
            let all = line.pts.iter().map(|p| p[k]);
            all.reduce(f).expect("a point")
        };
        let [x0, x1, y0, y1] = [
            end(0, f64::min),
            end(0, f64::max),
            end(1, f64::min),
            end(1, f64::max),
        ];
        [
            [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
            [x1, (y0 + y1) / 2.0],
            [(x0 + x1) / 2.0, y1],
        ]
    };
    let (a, b) = (frame(&old.line), frame(&new.line));
    let to = |p: P| new.line.at(new.line.on(stretched(a, b, p)).0);
    Wanted {
        tabs: (old.tabs.iter().map(|t| (t.0, to(t.1), CORNER))).collect(),
        start: old.start.map(|p| (to(p), CORNER)),
        ..Wanted::default()
    }
}
