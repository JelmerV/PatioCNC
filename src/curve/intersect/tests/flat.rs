//! Flat arcs, small circles, places far from the origin, and curves that all but touch: every pair of kinds, in both orders, against a
//! search of its own. That one never uses the centre of a circle, which for a flat arc is far away and costs digits: an arc is the
//! rational curve over its chord, and which side of its circle a point is on comes from the chord and the bulge.
use super::super::*;

const NO: &dyn Fn() -> bool = &|| false;

/// A small generator of repeatable numbers.
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    /// In [0, 1).
    pub(crate) fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    pub(crate) fn of(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
    /// Between `a` and `b`, each power of ten as often.
    pub(crate) fn size(&mut self, a: f64, b: f64) -> f64 {
        self.of(a.ln(), b.ln()).exp()
    }
    pub(crate) fn chance(&mut self, one_in: u32) -> bool {
        self.next() * f64::from(one_in) < 1.0
    }
    pub(crate) fn sign(&mut self) -> f64 {
        if self.chance(2) {
            1.0
        } else {
            -1.0
        }
    }
}

pub(crate) type One = (Pt, Seg);

/// The point of `c` at `t`. Of an arc: over its chord `d` with the normal `n`, with `v` from -1 to 1,
/// `from + d (1 + v (1 + b²) / (1 + b² v²)) / 2 + n b (v² - 1) / (1 + b² v²) / 2`.
pub(crate) fn on(c: &One, t: f64) -> Pt {
    let (from, Seg::Arc { to, bulge: b }) = *c else {
        return seg_eval(c.0, &c.1, t);
    };
    let v = (4.0 * b.atan() * (t - 0.5) / 2.0).tan() / b;
    let (d, w) = (sub(to, from), 1.0 + b * b * v * v);
    let (x, y) = (
        0.5 * (1.0 + v * (1.0 + b * b) / w),
        0.5 * b * (v * v - 1.0) / w,
    );
    add(from, add(mul(d, x), mul([-d[1], d[0]], y)))
}

/// How far `q` is from the line or the circle of `c`, with a sign for the side. Of a cubic, that here turns less than a right angle and so
/// runs one way along its chord: how far beside the chord it is from the curve there.
fn off(c: &One, q: Pt) -> f64 {
    let (from, to) = (c.0, c.1.to());
    let (d, w) = (sub(to, from), sub(q, from));
    let l = len(d);
    let (x, y) = (dot(w, d) / (l * l), cross(d, w) / (l * l));
    match c.1 {
        Seg::Arc { bulge: b, .. } => {
            let f = 4.0 * b * (x * x + y * y - x) - 2.0 * (1.0 - b * b) * y;
            // (|q - c|² - r²) / 2r is the distance times 1 + off / 2r
            let near = f * l / (2.0 * (1.0 + b * b));
            let r = l * (1.0 + b * b) / (4.0 * b.abs());
            let near = near * b.signum();
            2.0 * near / (1.0 + (1.0 + 2.0 * near / r).max(0.0).sqrt())
        }
        Seg::Cubic { .. } => {
            let along = |t: f64| sub(on(c, t), from);
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..60 {
                let m = 0.5 * (lo + hi);
                if dot(along(m), d) < dot(w, d) {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            y * l - cross(d, along(0.5 * (lo + hi))) / l
        }
        Seg::Line { .. } => y * l,
    }
}

/// How far inside the ends of `c` the point `q` is, that is on its line or circle: less than 0 when it is beyond one.
pub(crate) fn inside(c: &One, q: Pt) -> f64 {
    let (from, to) = (c.0, c.1.to());
    let near = dist(q, from).min(dist(q, to));
    let (d, w) = (sub(to, from), sub(q, from));
    let within = match c.1 {
        Seg::Arc { bulge, .. } => cross(d, w) * bulge < 0.0,
        _ => (0.0..=dot(d, d)).contains(&dot(w, d)),
    };
    if within {
        near
    } else {
        -near
    }
}

/// Where `a` crosses or touches the line or circle of `b`, as parameters on `a`: `n` samples, the lowest point between them wherever
/// it comes near, and halving.
pub(crate) fn reference(a: &One, b: &One, n: usize) -> Vec<f64> {
    let f = |t: f64| off(b, on(a, t));
    let at = |k: usize| k as f64 / n as f64;
    let v: Vec<f64> = (0..=n).map(|k| f(at(k))).collect();
    let root = |mut lo: f64, mut hi: f64| {
        let s = f(lo) > 0.0;
        for _ in 0..80 {
            let m = 0.5 * (lo + hi);
            if (f(m) > 0.0) == s {
                lo = m;
            } else {
                hi = m;
            }
        }
        0.5 * (lo + hi)
    };
    let mut out = vec![];
    for k in 0..n {
        if (v[k] > 0.0) != (v[k + 1] > 0.0) {
            out.push(root(at(k), at(k + 1)));
        }
    }
    for k in 1..n {
        let s = v[k].signum();
        let side = |k: usize| v[k] * s;
        if side(k - 1) < 0.0 || side(k + 1) < 0.0 || side(k) > side(k - 1) || side(k) > side(k + 1)
        {
            continue;
        }
        // the lowest point between the neighbours: across it there are two crossings
        let (mut lo, mut hi) = (at(k - 1), at(k + 1));
        for _ in 0..90 {
            let (x, y) = (lo + 0.382 * (hi - lo), lo + 0.618 * (hi - lo));
            if f(x) * s < f(y) * s {
                hi = y;
            } else {
                lo = x;
            }
        }
        let m = 0.5 * (lo + hi);
        if f(m) * s < 0.0 {
            out.push(root(at(k - 1), m));
            out.push(root(m, at(k + 1)));
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// Whether `a` stays this near the line or circle of `b` from `s` to `t`: then two places there are one.
fn together(a: &One, b: &One, s: f64, t: f64, tol: f64) -> bool {
    (0..=16).all(|k| off(b, on(a, s + (t - s) * f64::from(k) / 16.0)).abs() <= tol)
}

pub(crate) fn chord(c: &One) -> f64 {
    dist(c.0, c.1.to())
}

/// What is wrong with the meetings of `a` with `b`, of which `a` is the shorter one.
fn judge(a: &One, b: &One, n: usize) -> Result<usize, String> {
    let limits = CrossLimits::default();
    let there = seg_crossings(a.0, &a.1, b.0, &b.1, limits, NO).map_err(|e| format!("{e:?}"))?;
    let back = seg_crossings(b.0, &b.1, a.0, &a.1, limits, NO).map_err(|e| format!("{e:?}"))?;
    let scale = Geo::of(a.0, &a.1, [0.0; 2])
        .reach()
        .max(Geo::of(b.0, &b.1, [0.0; 2]).reach());
    let tol = tol_for(scale);
    let there: Vec<(f64, Hit)> = there.iter().map(|h| (h.ta, *h)).collect();
    let back: Vec<(f64, Hit)> = back.iter().map(|h| (h.tb, *h)).collect();
    let mut found = 0;
    for (name, hits) in [("a, b", &there), ("b, a", &back)] {
        for (t, h) in hits {
            let t_b = if name == "a, b" { h.tb } else { h.ta };
            let apart = [on(a, *t), on(b, t_b)].map(|p| dist(p, h.p));
            if apart[0].max(apart[1]) > 2.0 * tol {
                return Err(format!("{name}: {h:?} is {apart:?} off"));
            }
        }
        for t in reference(a, b, n) {
            let q = on(a, t);
            // (at an end rounding decides)
            if dist(q, a.0).min(dist(q, a.1.to())) < 8.0 * tol || inside(b, q) < 8.0 * tol {
                continue;
            }
            found += 1;
            if !hits.iter().any(|(u, _)| together(a, b, t, *u, 4.0 * tol)) {
                return Err(format!("{name}: nothing at {q:?}, t {t}, of {hits:?}"));
            }
        }
    }
    let other = |x: &[(f64, Hit)], y: &[(f64, Hit)]| {
        x.iter()
            .find(|(t, _)| !y.iter().any(|(u, _)| together(a, b, *t, *u, 4.0 * tol)))
            .copied()
    };
    match other(&there, &back).or(other(&back, &there)) {
        Some(h) => Err(format!("only one way round: {h:?}")),
        None => Ok(found),
    }
}

/// A curve of the kind `kind` (0 a line, 1 an arc, 2 a cubic) of about the radius `r`, that goes through `p` in the direction `dir`.
fn through(g: &mut Rng, kind: usize, p: Pt, dir: f64, r: f64) -> One {
    let turn = g.sign();
    let c = [p[0] - turn * r * dir.sin(), p[1] + turn * r * dir.cos()];
    let a0 = (p[1] - c[1]).atan2(p[0] - c[0]);
    // how far round it goes, up to 5 m; now and then it ends at p, or nearly
    let sweep = (g.size(1e-2, 6.0)).min(5000.0 / r);
    let back = match g.chance(4) {
        true => g.sign() * g.size(1e-10, 1e-2) / r,
        false => sweep * g.next(),
    };
    let at = |k: f64| [c[0] + r * k.cos(), c[1] + r * k.sin()];
    let (s, e) = (a0 - turn * back, a0 + turn * (sweep - back));
    match kind {
        0 => {
            let l = sweep * r;
            let u = [dir.cos(), dir.sin()];
            let from = sub(p, mul(u, back * r));
            (
                from,
                Seg::Line {
                    to: add(from, mul(u, l)),
                },
            )
        }
        1 => (
            at(s),
            Seg::Arc {
                to: at(e),
                bulge: turn * (sweep / 4.0).tan(),
            },
        ),
        _ => {
            let sweep = sweep.min(1.5);
            let e = s + turn * sweep;
            let h = 4.0 / 3.0 * (sweep / 4.0).tan() * r * turn;
            let (a, b) = (at(s), at(e));
            let bend = g.of(0.7, 1.4);
            let c1 = [a[0] - h * s.sin() * bend, a[1] + h * s.cos() * bend];
            let c2 = [b[0] + h * e.sin(), b[1] - h * e.cos()];
            (a, Seg::Cubic { c1, c2, to: b })
        }
    }
}

/// Two curves of these kinds that meet, nearly meet or nearly touch somewhere.
fn pair(g: &mut Rng, kinds: [usize; 2]) -> (One, One) {
    let far = [0.0, 1e4, 1e5][(g.next() * 3.0) as usize];
    let p = [g.of(-far, far), g.of(-far, far)];
    let r1 = match g.chance(3) {
        true => g.size(0.1, 1e3),
        false => g.size(1e3, 3.5e5),
    };
    let r2 = match g.chance(3) {
        true => g.size(0.1, 3.5e5),
        false => g.size(0.1, 100.0),
    };
    let dir = g.of(-3.1, 3.1);
    let angle = match g.chance(3) {
        true => g.sign() * g.size(1e-9, 1e-1),
        false => g.of(-3.1, 3.1),
    };
    let apart = match g.chance(3) {
        true => g.sign() * g.size(1e-11, 1e-3),
        false => 0.0,
    };
    let q = [p[0] - apart * dir.sin(), p[1] + apart * dir.cos()];
    (
        through(g, kinds[0], p, dir, r1),
        through(g, kinds[1], q, dir + angle, r2),
    )
}

fn soak(seed: u64, n: usize, show: bool) -> usize {
    let mut bad = 0;
    for kinds in [[0, 0], [0, 1], [1, 1], [2, 0], [2, 1], [2, 2]] {
        let mut g = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (mut wrong, mut met, mut cases) = (0, 0, 0);
        for k in 0..n {
            let (a, b) = pair(&mut g, kinds);
            let ok = |c: &One| Contour::of(c.0, vec![c.1], false).validate().is_ok();
            if !ok(&a) || !ok(&b) {
                continue;
            }
            cases += 1;
            // (the samples go along the shorter one)
            let (a, b) = if chord(&a) > chord(&b) {
                (b, a)
            } else {
                (a, b)
            };
            match judge(&a, &b, 400) {
                Ok(n) => met += n,
                Err(e) => {
                    wrong += 1;
                    if wrong <= 4 {
                        println!("{kinds:?} {k}: {e}\n   {a:?}\n   {b:?}");
                    }
                }
            }
        }
        if show || wrong > 0 {
            println!("{kinds:?}: {wrong} of {cases} wrong, {met} meetings");
        }
        bad += wrong;
    }
    bad
}

#[test]
fn every_pair_of_flat_and_small_meets_where_the_reference_does() {
    assert_eq!(soak(1, 400, false), 0);
}

/// `FLAT_SEED` and `FLAT_CASES`: more of them.
#[test]
#[ignore = "minutes: run by hand with FLAT_CASES"]
fn soak_of_flat_and_small() {
    let of = |name: &str, or: u64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(or)
    };
    assert_eq!(
        soak(of("FLAT_SEED", 2), of("FLAT_CASES", 20_000) as usize, true),
        0
    );
}

/// The places where a circle, as its two arcs, crosses the curve `c`, by the reference.
fn on_circle(c: &One, circle: &Contour) -> Vec<Pt> {
    let of = |i: usize| (circle.seg_from(i), circle.segs[i]);
    let met = [of(0), of(1)].map(|h| {
        let all = reference(&h, c, 400).into_iter().map(|t| on(&h, t));
        all.filter(|q| inside(c, *q) > 0.0).collect::<Vec<_>>()
    });
    met.concat()
}

/// The arched top of a door with a hole on it, and smaller ones: the crossings of a flat arc and a small circle, whichever is asked
/// first, also where the arc is cut in two beside a crossing or at it, and in what is offered to snap to.
#[test]
fn a_flat_arc_meets_every_small_circle_on_it() {
    let sizes = [
        (2400.0, 50.0, 10.0),
        (1000.0, 10.0, 5.0),
        (1000.0, 20.0, 3.0),
        (600.0, 3.0, 5.0),
        (3000.0, 8.0, 0.9),
    ];
    let limits = CrossLimits::default();
    for (length, rise, r) in sizes {
        for k in 1..40 {
            let x = f64::from(k) * length / 40.0;
            let (from, seg) = (
                [0.0, 100.0],
                Seg::Arc {
                    to: [length, 100.0],
                    bulge: -2.0 * rise / length,
                },
            );
            let arc = Contour::of(from, vec![seg], false);
            let y = (on(&(from, seg), x / length)[1] * 10.0).round() / 10.0;
            let circle = Contour::circle_of([x, y], r).unwrap();
            let want = on_circle(&(from, seg), &circle);
            assert_eq!(want.len(), 2);
            // (beside a node as near as the tolerance both segments can say they have it)
            let right = |got: &[Pt], most: usize, what: &str| {
                let found = |p: &Pt| got.iter().any(|q| dist(*q, *p) < 2e-9);
                let wanted = |q: &Pt| want.iter().any(|p| dist(*q, *p) < 2e-9);
                assert!(
                    got.len() <= most && want.iter().all(found) && got.iter().all(wanted),
                    "{length} {rise} {r} {k} {what}: {got:?}, not {want:?}"
                );
            };
            let points = |x: Vec<Crossing>| x.iter().map(|x| x.p).collect::<Vec<_>>();
            right(
                &points(arc.crossings(&circle, limits, NO).unwrap()),
                2,
                "the arc first",
            );
            right(
                &points(circle.crossings(&arc, limits, NO).unwrap()),
                2,
                "the circle first",
            );
            let mut near = crate::curve::CrossingsNear::new([x, y], 2.0 * r);
            near.add_contour(&arc);
            near.add_contour(&circle);
            right(&near.points(), 2, "to snap to");
            let at = arc.nearest(want[0]).unwrap().t;
            for beside in [0.0, 1e-12, 1e-10, 1e-8, 1e-6, 1e-3] {
                for t in [at - beside, at + beside] {
                    let most = if beside == 1e-12 || beside == 1e-10 {
                        3
                    } else {
                        2
                    };
                    let cut = arc.split(0, t).unwrap().0;
                    right(
                        &points(cut.crossings(&circle, limits, NO).unwrap()),
                        most,
                        "cut in two",
                    );
                    right(
                        &points(circle.crossings(&cut, limits, NO).unwrap()),
                        most,
                        "cut in two, the circle first",
                    );
                }
            }
        }
    }
}

/// Two parts of one flat arc share what both have, however flat it is: their own centres lie far apart.
#[test]
fn parts_of_a_flat_arc_share_their_stretch() {
    let mut g = Rng(77);
    for _ in 0..400 {
        let (p, r) = ([g.of(-1e4, 1e4), g.of(-1e4, 1e4)], g.size(0.5, 2.4e5));
        let dir = g.of(-3.1, 3.1);
        let whole = loop {
            let (from, s) = through(&mut g, 1, p, dir, r);
            if dist(from, s.to()) > 1.0 {
                break Contour::of(from, vec![s], false);
            }
        };
        let (t, u) = (g.of(0.05, 0.45), g.of(0.55, 0.95));
        // one without its end, the other without its beginning
        let first = whole.split(0, u).unwrap().0.part(0, 1).unwrap();
        let last = whole.split(0, t).unwrap().0.part(1, 1).unwrap();
        for (a, b) in [
            (&first, &last),
            (&last, &first),
            (&first, &last.reversed().0),
        ] {
            let x = a.crossings(b, CrossLimits::default(), NO).unwrap();
            let kinds: Vec<_> = x.iter().map(|x| x.kind).collect();
            assert_eq!(
                kinds,
                [Meet::OverlapStart, Meet::OverlapEnd],
                "r {r}: {x:?} of {whole:?}"
            );
            let mut ends = [x[0].p, x[1].p];
            if dist(ends[0], last.start) > dist(ends[1], last.start) {
                ends.reverse();
            }
            assert!(dist(ends[0], last.start) < 2e-8 && dist(ends[1], first.end()) < 2e-8);
        }
    }
}

/// A short line along a long one, to rounding: they share it, whichever is asked first.
#[test]
fn a_short_line_along_a_long_one_is_shared_both_ways() {
    let mut g = Rng(5);
    for _ in 0..400 {
        let (from, dir) = ([g.of(-1e4, 1e4), g.of(-1e4, 1e4)], g.of(-3.1, 3.1));
        let at = |k: f64| [from[0] + k * dir.cos(), from[1] + k * dir.sin()];
        let k = g.of(100.0, 2900.0);
        let (long, short) = (
            Seg::Line { to: at(3000.0) },
            Seg::Line {
                to: at(k + g.size(0.02, 50.0)),
            },
        );
        for turned in [false, true] {
            let x = match turned {
                false => seg_crossings(from, &long, at(k), &short, CrossLimits::default(), NO),
                true => seg_crossings(at(k), &short, from, &long, CrossLimits::default(), NO),
            };
            let kinds: Vec<_> = x.unwrap().iter().map(|x| x.kind).collect();
            assert_eq!(kinds, [Meet::OverlapStart, Meet::OverlapEnd], "{turned}");
        }
    }
}

/// A cubic made so that it is at one point at two parameters, large or small, and with a loop from wide to all but a cusp.
#[test]
fn a_cubic_says_where_its_loop_closes_at_every_size() {
    let mut g = Rng(9);
    for _ in 0..4000 {
        let (size, far) = (g.size(0.1, 5e3), g.of(-1e4, 1e4));
        let wide = g.size(1e-2, 0.9);
        let t1 = g.of(0.02, 0.98 - wide);
        let (t1, t2) = (t1, t1 + wide);
        let mut v = || [g.of(-size, size), g.of(-size, size)];
        // at³ + bt² + ct + p0, with c so that t1 and t2 give one point
        let (a, b) = (v(), v());
        let (s, q) = (t1 + t2, t1 * t2);
        let c = mul(add(mul(a, s * s - q), mul(b, s)), -1.0);
        let p0 = [far, -far];
        let p1 = add(p0, mul(c, 1.0 / 3.0));
        let p2 = add(sub(mul(p1, 2.0), p0), mul(b, 1.0 / 3.0));
        let p3 = add(add(add(p0, a), b), c);
        if cross(a, b).abs() < 1e-3 * len(a) * len(b) {
            continue;
        }
        let whole = Contour::new(p0).cubic(p1, p2, p3);
        let x = whole.self_crossings(CrossLimits::default(), NO).unwrap();
        let found = x.len() == 1 && (x[0].a.t - t1).abs() < 1e-6 && (x[0].b.t - t2).abs() < 1e-6;
        assert!(found, "{size} {t1} {t2}: {x:?}");
    }
}
