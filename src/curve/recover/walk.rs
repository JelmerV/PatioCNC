//! Which pieces a ring runs along, one after another, and where each of them meets the next.
use super::*;

/// What a change to a piece that does not begin where the last one ends costs, next to one that does.
const JUMP: u32 = 4;
/// Most pieces shorter than the tolerance that a ring passes over between two others.
const PASSED: usize = 6;
/// Most pieces put in for one ring that it has no edge on ([`missed`]).
const MISSED: usize = 16;

/// A place where the result lies farther from the ring than elsewhere because two pieces meet at a sharp angle: the exact meeting and
/// how far from it the ring's own corner is.
pub(super) struct Slack {
    pub at: Pt,
    pub reach: f64,
}

/// A piece a point of the ring lies on, and where on it.
#[derive(Clone, Copy)]
struct On {
    piece: usize,
    t: f64,
}

/// A stretch of the ring along one piece: the points of the ring it goes from and to, and where on the piece those are.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    piece: usize,
    t: [f64; 2],
    v: [Pt; 2],
    /// Whether it goes on into the next piece whatever the ring shows there ([`missed`]).
    on: bool,
}

/// How one stretch goes over into the next.
enum Joint {
    /// Through these pieces, each from its start to its end.
    Through(Vec<usize>),
    /// At this point, at these parameters of the two, which there lie this far apart.
    At(Pt, [f64; 2], f64),
}

/// What [`along`] gives: the segments, and where they may be farther from the ring than elsewhere.
type Along = (Vec<Run>, Vec<Slack>);

/// The segments of the exact curve along `ring`, and where it may be farther from the ring than `tol`.
pub(super) fn along(all: &Pieces, ring: &[Pt], tol: f64) -> Result<Along, Why> {
    let ring = with_ends(all, ring, tol);
    let mut ways = stretches(all, &ring, tol)?;
    let joints = joined(all, &mut ways, tol)?;
    // a piece can lie over the meeting of two others by less than the ring shows: then it comes between them
    let mut best = (by_how_much(all, &ways, &joints), ways, joints);
    for _ in 0..MISSED {
        let (Some((i, piece, by)), ways, joints) = &best else {
            break;
        };
        let Joint::At(p, ..) = &joints[*i] else {
            break;
        };
        let t = all.on(*piece, *p).0;
        let between = Stretch {
            piece: *piece,
            t: [t, t],
            v: [*p, *p],
            on: false,
        };
        let mut ways = ways.clone();
        ways.insert(i + 1, between);
        merge(&mut ways);
        let Ok(joints) = joined(all, &mut ways, tol) else {
            break;
        };
        let now = by_how_much(all, &ways, &joints);
        if now.is_some_and(|n| n.2 >= *by) {
            break;
        }
        best = (now, ways, joints);
    }
    let (over, ways, joints) = best;
    let (mut runs, slack) = put_together(all, &ways, &joints);
    if let (Some((_, _, by)), Some(run)) = (over, runs.first_mut()) {
        run.off += by;
    }
    Ok((runs, slack))
}

/// The meeting that another piece lies over the most, that piece, and by how much. Two straight sides that follow each other in the
/// source are not asked about: an outline of many lines has nothing else.
fn by_how_much(all: &Pieces, ways: &[Stretch], joints: &[Joint]) -> Option<(usize, usize, f64)> {
    let n = ways.len();
    let seg = |i: usize| match (
        all.all[ways[i % n].piece].of,
        all.all[ways[i % n].piece].seg,
    ) {
        (Source::Side { contour, seg, .. }, Seg::Line { .. }) => Some((contour, seg)),
        _ => None,
    };
    let count = all.beside.as_ref().map_or(0, |b| b.0.segs.len());
    let follow = |a: (usize, usize), b: (usize, usize)| {
        a.0 == b.0 && ((a.1 + 1) % count == b.1 || (b.1 + 1) % count == a.1)
    };
    let over = joints.iter().enumerate().filter_map(|(i, j)| {
        let Joint::At(p, ..) = j else {
            return None;
        };
        if seg(i).zip(seg(i + 1)).is_some_and(|(a, b)| follow(a, b)) {
            return None;
        }
        let (piece, by) = all.over(*p)?;
        Some((i, piece, by))
    });
    over.max_by(|a, b| a.2.total_cmp(&b.2))
}

/// Where each stretch ends and begins. Those that are only the ring's rounding go, and those the ring has no edge on come in.
fn joined(all: &Pieces, ways: &mut Vec<Stretch>, tol: f64) -> Result<Vec<Joint>, Why> {
    let mut more = 0;
    for _ in 0..=ways.len() + MISSED {
        let n = ways.len();
        if n < 2 {
            return Err(Why::Shape);
        }
        let joints: Vec<_> = (0..n)
            .map(|i| joint(all, &ways[i], &ways[(i + 1) % n], tol))
            .collect();
        if let Some(i) = joints.iter().position(|j| j.is_err()) {
            let j = (i + 1) % n;
            more += 1;
            let missed = (more <= MISSED).then(|| missed(all, &ways[i], &ways[j], tol));
            let Some((after, before)) = missed.flatten() else {
                return Err(Why::Joint(ways[i].v[1]));
            };
            ways[i].on = !after.is_empty();
            let at = i + 1;
            ways.splice(at..at, after.into_iter().chain(before));
            continue;
        }
        let joints: Vec<Joint> = joints.into_iter().flatten().collect();
        let length = |i: usize, t: [f64; 2]| (t[1] - t[0]) * all.length[ways[i].piece];
        // a stretch that the meetings with its neighbours leave nothing of was only the ring's rounding
        let Some(nothing) = (0..n).find(|&i| length(i, ends(&joints, i)) <= 1e-5) else {
            return Ok(joints);
        };
        if ways[nothing].on || length(nothing, ways[nothing].t) > 4.0 * tol {
            return Err(Why::Joint(ways[nothing].v[1]));
        }
        ways.remove(nothing);
        merge(ways);
    }
    Err(Why::Shape)
}

/// Between which parameters of its piece stretch `i` is in the result.
fn ends(joints: &[Joint], i: usize) -> [f64; 2] {
    let n = joints.len();
    let start = match &joints[(i + n - 1) % n] {
        Joint::Through(_) => 0.0,
        Joint::At(_, t, _) => t[1],
    };
    let end = match &joints[i] {
        Joint::Through(_) => 1.0,
        Joint::At(_, t, _) => t[0],
    };
    [start, end]
}

/// Between two stretches that do not meet, those along the pieces after the first and before the second up to the two that do: so little
/// of them is in the result, or they lie so near, that the ring has no edge on them.
fn missed(
    all: &Pieces,
    a: &Stretch,
    b: &Stretch,
    tol: f64,
) -> Option<(Vec<Stretch>, Vec<Stretch>)> {
    const FAR: usize = 3;
    let v = a.v[1];
    let after = std::iter::successors(Some(a.piece), |&i| all.next[i]);
    let after: Vec<usize> = after.take(FAR).collect();
    let before = |i: usize| all.next.iter().position(|n| *n == Some(i));
    let before = std::iter::successors(Some(b.piece), |&i| before(i));
    let before: Vec<usize> = before.take(FAR).collect();
    let whole = |piece: usize| Stretch {
        piece,
        t: [0.0, 1.0],
        v: [v, v],
        on: true,
    };
    // from the ring's corner to where two of them meet, each way stays by the other
    let by = |from: On, to: f64, others: &[usize]| {
        others
            .iter()
            .any(|&other| together(all, from, to, other, tol))
    };
    for sum in 1..2 * FAR - 1 {
        for i in 0..=sum.min(after.len() - 1) {
            let j = sum - i;
            if j >= before.len() {
                continue;
            }
            let (p, q) = (&after[..=i], &before[..=j]);
            if p.iter().any(|x| q.contains(x)) {
                continue;
            }
            let end = |k: usize, way: &[usize], first: f64, whole: f64| On {
                piece: way[k],
                t: if k == 0 { first } else { whole },
            };
            let fine = (0..i).all(|k| by(end(k, p, a.t[1], 0.0), 1.0, q))
                && (0..j).all(|k| by(end(k, q, b.t[0], 1.0), 0.0, p));
            if !fine {
                continue;
            }
            let (x, y) = (end(i, p, a.t[1], 0.0), end(j, q, b.t[0], 1.0));
            let last = Stretch {
                piece: x.piece,
                t: [x.t, x.t],
                v: [v, v],
                on: false,
            };
            let first = Stretch {
                piece: y.piece,
                t: [y.t, y.t],
                v: [v, v],
                on: false,
            };
            if joint(all, &last, &first, tol).is_ok() {
                let mut gone: Vec<Stretch> = p[1..].iter().map(|&k| whole(k)).collect();
                if let Some(l) = gone.last_mut() {
                    *l = last;
                }
                let mut come: Vec<Stretch> = q[1..].iter().rev().map(|&k| whole(k)).collect();
                if let Some(f) = come.first_mut() {
                    *f = Stretch { on: true, ..first };
                }
                return Some((gone, come));
            }
        }
    }
    None
}

/// Two stretches along the same piece that follow each other are one.
fn merge(ways: &mut Vec<Stretch>) {
    let mut i = 0;
    while ways.len() > 1 && i < ways.len() {
        let next = (i + 1) % ways.len();
        if ways[i].piece == ways[next].piece && ways[i].t[0] <= ways[next].t[1] {
            let (t, v) = (ways[next].t[1], ways[next].v[1]);
            (ways[i].t[1], ways[i].v[1]) = (t, v);
            ways.remove(next);
        } else {
            i += 1;
        }
    }
}

/// The ring with a point wherever a piece ends on one of its edges: the kernel makes one edge of two that lie on one line.
fn with_ends(all: &Pieces, ring: &[Pt], tol: f64) -> Vec<Pt> {
    let n = ring.len();
    let edge = |i: usize| (ring[i], ring[(i + 1) % n]);
    let boxes = Boxes::of((0..n).map(|i| {
        let (a, b) = edge(i);
        of_seg(a, &Seg::Line { to: b })
    }));
    let mut more: Vec<(usize, f64, Pt)> = vec![];
    for p in &all.all {
        for end in [p.from, p.seg.to()] {
            boxes.near(end, tol, |i| {
                let (a, b) = edge(i);
                let d = sub(b, a);
                let w = sub(end, a);
                let t = (w[0] * d[0] + w[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]);
                let q = lerp(a, b, t);
                let clear = t > 0.0 && t < 1.0 && dist(q, a).min(dist(q, b)) > SPECK_MM;
                if clear && dist(q, end) <= tol {
                    more.push((i, t, q));
                }
            });
        }
    }
    if more.is_empty() {
        return ring.to_vec();
    }
    more.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
    let mut out = Vec::with_capacity(n + more.len());
    let mut more = more.into_iter().peekable();
    for (i, p) in ring.iter().enumerate() {
        out.push(*p);
        while let Some((_, _, q)) = more.next_if(|m| m.0 == i) {
            if out.last().is_none_or(|l| dist(*l, q) > SPECK_MM) {
                out.push(q);
            }
        }
    }
    out
}

/// The ring as stretches along the pieces, with as few changes as there can be, and those to where the last piece ends before others.
fn stretches(all: &Pieces, ring: &[Pt], tol: f64) -> Result<Vec<Stretch>, Why> {
    let n = ring.len();
    let mut at: Vec<Vec<On>> = Vec::with_capacity(n);
    for p in ring {
        let mut on = vec![];
        all.boxes.near(*p, tol, |piece| {
            let (t, d) = all.on(piece, *p);
            if d <= tol {
                on.push(On { piece, t });
            }
        });
        at.push(on);
    }
    // the pieces each edge of the ring lies on, in its direction
    let mut edges: Vec<Vec<[On; 2]>> = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let l = dist(a, b);
        let middle = mid(a, b);
        let mut on = vec![];
        for x in &at[i] {
            let Some(y) = at[(i + 1) % n].iter().find(|y| y.piece == x.piece) else {
                continue;
            };
            // a short edge says little about the direction: it is as long as what it may be off by
            let forward =
                l <= 3.0 * tol || (y.t > x.t && all.ahead(x.piece, (x.t + y.t) / 2.0, sub(b, a)));
            let between = matches!(all.all[x.piece].seg, Seg::Line { .. })
                || l <= tol
                || all.on(x.piece, middle).1 <= tol;
            if forward && between {
                on.push([*x, *y]);
            }
        }
        if on.is_empty() {
            return Err(Why::Nothing(middle));
        }
        edges.push(on);
    }
    // the cheapest way round, from each piece of the edge that has the fewest
    let first = (0..n).min_by_key(|&i| edges[i].len()).unwrap_or(0);
    let edge = |k: usize| &edges[(first + k) % n];
    let mut best: Option<(u32, Vec<usize>)> = None;
    for start in 0..edge(0).len().min(8) {
        let mut cost: Vec<u32> = vec![u32::MAX; edge(0).len()];
        cost[start] = 0;
        let mut came: Vec<Vec<usize>> = Vec::with_capacity(n);
        for k in 1..=n {
            let (a, b) = (edge(k - 1), edge(k));
            let mut next = vec![u32::MAX; b.len()];
            let mut from = vec![0; b.len()];
            for (j, y) in b.iter().enumerate() {
                for (i, x) in a.iter().enumerate() {
                    if cost[i] == u32::MAX {
                        continue;
                    }
                    let c = cost[i] + change(all, x[1], y[0], tol);
                    if c < next[j] {
                        (next[j], from[j]) = (c, i);
                    }
                }
            }
            came.push(from);
            cost = next;
        }
        if best.as_ref().is_none_or(|b| cost[start] < b.0) {
            let mut way = vec![start; n];
            let mut j = start;
            for k in (1..=n).rev() {
                j = came[k - 1][j];
                way[k - 1] = j;
            }
            best = Some((cost[start], way));
        }
    }
    let (_, way) = best.ok_or(Why::Shape)?;
    let mut out: Vec<Stretch> = vec![];
    for (k, &j) in way.iter().enumerate() {
        let [x, y] = edge(k)[j];
        let (a, b) = (ring[(first + k) % n], ring[(first + k + 1) % n]);
        match out.last_mut().filter(|s| s.piece == x.piece) {
            Some(s) => (s.t[1], s.v[1]) = (y.t, b),
            None => out.push(Stretch {
                piece: x.piece,
                t: [x.t, y.t],
                v: [a, b],
                on: false,
            }),
        }
    }
    merge(&mut out);
    Ok(out)
}

/// What it costs to go over from one piece to another at a point of the ring.
fn change(all: &Pieces, x: On, y: On, tol: f64) -> u32 {
    if x.piece == y.piece {
        0
    } else if through(all, x, y, tol).is_some() {
        1
    } else {
        JUMP
    }
}

/// The pieces between two that lie one after the other, when those have next to no length and the two stay together from where the ring
/// changes from one to the other to where they join.
fn through(all: &Pieces, x: On, y: On, tol: f64) -> Option<Vec<usize>> {
    let mut passed = vec![];
    let mut at = all.next[x.piece]?;
    let mut l = 0.0;
    while at != y.piece {
        l += all.length[at];
        if l > 2.0 * tol || passed.len() == PASSED || at == x.piece {
            return None;
        }
        passed.push(at);
        at = all.next[at]?;
    }
    (together(all, x, 1.0, y.piece, tol) && together(all, y, 0.0, x.piece, tol)).then_some(passed)
}

/// Whether the piece of `x` stays by the piece `other` from `x` to the parameter `to`.
fn together(all: &Pieces, x: On, to: f64, other: usize, tol: f64) -> bool {
    let p = &all.all[x.piece];
    (x.t - to).abs() * all.length[x.piece] <= tol
        || [0.25, 0.5, 0.75, 1.0].iter().all(|k| {
            let q = seg_eval(p.from, &p.seg, x.t + (to - x.t) * k);
            all.on(other, q).1 <= 3.0 * tol
        })
}

/// Where the stretch `a` ends and `b` begins.
fn joint(all: &Pieces, a: &Stretch, b: &Stretch, tol: f64) -> Result<Joint, Why> {
    if a.on && all.next[a.piece] == Some(b.piece) {
        return Ok(Joint::Through(vec![]));
    }
    let v = a.v[1];
    let (x, y) = (
        On {
            piece: a.piece,
            t: a.t[1],
        },
        On {
            piece: b.piece,
            t: b.t[0],
        },
    );
    if let Some(passed) = through(all, x, y, tol) {
        return Ok(Joint::Through(passed));
    }
    let (p, q) = (&all.all[a.piece], &all.all[b.piece]);
    let limits = CrossLimits { max_work: 200_000 };
    let hits = seg_crossings(p.from, &p.seg, q.from, &q.seg, limits, &|| false).unwrap_or_default();
    let mut hits: Vec<Hit> = (hits.into_iter())
        .filter(|h| matches!(h.kind, Meet::Cross | Meet::Touch))
        .collect();
    hits.sort_by(|g, h| dist(g.p, v).total_cmp(&dist(h.p, v)));
    // the crossing the ring means is one that both run to from its corner side by side
    for h in hits {
        if together(all, x, h.ta, b.piece, tol) && together(all, y, h.tb, a.piece, tol) {
            return Ok(Joint::At(h.p, [h.ta, h.tb], 0.0));
        }
    }
    // no crossing, but next to one: the rounding of a few numbers
    let at = |i: usize, t: f64| seg_eval(all.all[i].from, &all.all[i].seg, t);
    let (mut s, mut t) = (x.t, y.t);
    for _ in 0..40 {
        t = all.on(b.piece, at(a.piece, s)).0;
        s = all.on(a.piece, at(b.piece, t)).0;
    }
    let (m, k) = (at(a.piece, s), at(b.piece, t));
    let gap = dist(m, k);
    let near = together(all, x, s, b.piece, tol) && together(all, y, t, a.piece, tol);
    if gap <= 2.0 * SPECK_MM && near {
        return Ok(Joint::At(mid(m, k), [s, t], gap));
    }
    Err(Why::Joint(v))
}

/// The segments between the joints.
fn put_together(all: &Pieces, ways: &[Stretch], joints: &[Joint]) -> Along {
    let n = ways.len();
    let mut out: Vec<Run> = vec![];
    let mut slack = vec![];
    let whole = |i: usize| {
        let p = &all.all[i];
        Run {
            from: p.from,
            seg: p.seg,
            of: p.of,
            off: p.off,
        }
    };
    for (i, way) in ways.iter().enumerate() {
        let (p, [a, b]) = (&all.all[way.piece], ends(joints, i));
        let (mut from, mut seg) = part_of(p.from, &p.seg, a, b);
        let mut off = p.off;
        if let Joint::At(m, _, gap) = &joints[(i + n - 1) % n] {
            off += gap;
            from = moved_start(from, &mut seg, *m);
        }
        if let Joint::At(m, _, gap) = &joints[i] {
            off += gap;
            seg.set_to(*m);
            let reach = dist(*m, way.v[1]);
            slack.push(Slack { at: *m, reach });
        }
        let of = part_of_source(p, a, b);
        out.push(Run { from, seg, of, off });
        if let Joint::Through(passed) = &joints[i] {
            out.extend(passed.iter().map(|&i| whole(i)));
        }
    }
    close_gaps(&mut out);
    (out, slack)
}

/// The segment starts at `p` instead; the handle of a cubic goes along.
fn moved_start(from: Pt, seg: &mut Seg, p: Pt) -> Pt {
    if let Seg::Cubic { c1, .. } = seg {
        *c1 = [c1[0] + p[0] - from[0], c1[1] + p[1] - from[1]];
    }
    p
}

/// What is shorter than a speck goes, and each segment ends exactly where the next one starts: half the gap each.
fn close_gaps(runs: &mut Vec<Run>) {
    while let Some(i) = (0..runs.len()).find(|&i| length(runs[i].from, &runs[i].seg) <= 1e-5) {
        runs.remove(i);
    }
    let n = runs.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let (end, start) = (runs[i].seg.to(), runs[j].from);
        if end == start {
            continue;
        }
        let gap = dist(end, start);
        let m = mid(end, start);
        runs[i].seg.set_to(m);
        runs[j].from = moved_start(start, &mut runs[j].seg, m);
        if gap > MIN_LEN_MM {
            // an arc that is nearly a whole circle moves by more than its ends do
            for r in [i, j] {
                let bulge = match runs[r].seg {
                    Seg::Arc { bulge, .. } => bulge.abs(),
                    _ => 1.0,
                };
                runs[r].off += gap / 2.0 * bulge.max(1.0);
            }
        }
    }
}

/// The part of its source that a piece cut at the parameters `a` and `b` comes from.
fn part_of_source(p: &Piece, a: f64, b: f64) -> Source {
    match p.of {
        Source::Side { contour, seg, at } => {
            let share = |t: f64| at[0] + (at[1] - at[0]) * t;
            Source::Side {
                contour,
                seg,
                at: [share(a), share(b)],
            }
        }
        corner => corner,
    }
}
