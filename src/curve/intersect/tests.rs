//! AC1a oracles: analytic answers (a line and a circle, two circles, graphs of polynomials with chosen roots, a cubic's
//! own pieces) and an independent search on dense chords, never the solver compared with itself.
use super::*;
use std::f64::consts::{FRAC_PI_2, PI};

pub(crate) mod flat;

const NO: &dyn Fn() -> bool = &|| false;

fn meet(a_from: Pt, a: &Seg, b_from: Pt, b: &Seg) -> Vec<Hit> {
    let hits = seg_crossings(a_from, a, b_from, b, CrossLimits::default(), NO).unwrap();
    for h in &hits {
        // the contract: a reported point lies on both segments at the parameters given
        assert!(
            (0.0..=1.0).contains(&h.ta) && (0.0..=1.0).contains(&h.tb),
            "{h:?}"
        );
        let (pa, pb) = (seg_eval(a_from, a, h.ta), seg_eval(b_from, b, h.tb));
        assert!(
            dist(h.p, pa) <= HIT_TOL_MM,
            "{h:?} is {} off a",
            dist(h.p, pa)
        );
        assert!(
            dist(h.p, pb) <= HIT_TOL_MM,
            "{h:?} is {} off b",
            dist(h.p, pb)
        );
    }
    hits
}

fn line(to: Pt) -> Seg {
    Seg::Line { to }
}

/// The arc from `from` about `c`, turning by `sweep` radians (counter-clockwise positive).
fn arc(from: Pt, c: Pt, sweep: f64) -> Seg {
    let (r, a0) = (dist(from, c), (from[1] - c[1]).atan2(from[0] - c[0]));
    let a1 = a0 + sweep;
    Seg::Arc {
        to: [c[0] + r * a1.cos(), c[1] + r * a1.sin()],
        bulge: (sweep / 4.0).tan(),
    }
}

/// The cubic whose x runs evenly from 0 to `w` and whose height is the cubic polynomial with the Bernstein heights `h`:
/// the graph of a polynomial, so its meetings with a line or another such graph are roots one can choose.
fn graph(w: f64, h: [f64; 4]) -> (Pt, Seg) {
    (
        [0.0, h[0]],
        Seg::Cubic {
            c1: [w / 3.0, h[1]],
            c2: [2.0 * w / 3.0, h[2]],
            to: [w, h[3]],
        },
    )
}

/// The Bernstein heights of `k (t - r0)(t - r1)(t - r2)` on [0, 1].
fn with_roots(k: f64, r: [f64; 3]) -> [f64; 4] {
    // power coefficients c0 + c1 t + c2 t² + c3 t³, then to Bernstein
    let c3 = k;
    let c2 = -k * (r[0] + r[1] + r[2]);
    let c1 = k * (r[0] * r[1] + r[0] * r[2] + r[1] * r[2]);
    let c0 = -k * r[0] * r[1] * r[2];
    [
        c0,
        c0 + c1 / 3.0,
        c0 + 2.0 * c1 / 3.0 + c2 / 3.0,
        c0 + c1 + c2 + c3,
    ]
}

fn kinds(h: &[Hit]) -> Vec<Meet> {
    h.iter().map(|x| x.kind).collect()
}

#[test]
fn two_lines_cross_at_their_point() {
    let h = meet(
        [0.0, 0.0],
        &line([10.0, 10.0]),
        [0.0, 10.0],
        &line([10.0, 0.0]),
    );
    assert_eq!(kinds(&h), [Meet::Cross]);
    assert!(dist(h[0].p, [5.0, 5.0]) <= 1e-12);
    assert!((h[0].ta - 0.5).abs() <= 1e-12 && (h[0].tb - 0.5).abs() <= 1e-12);
    // parallel lines, and lines whose crossing is beyond an end, do not meet
    assert!(meet(
        [0.0, 0.0],
        &line([10.0, 0.0]),
        [0.0, 1.0],
        &line([10.0, 1.0])
    )
    .is_empty());
    assert!(meet(
        [0.0, 0.0],
        &line([10.0, 0.0]),
        [20.0, -5.0],
        &line([20.0, 5.0])
    )
    .is_empty());
}

/// Long lines in any direction that cross at a very small angle: how far along each the crossing lies is known less well than
/// how near the lines are there, and it is still found.
#[test]
fn lines_that_cross_at_a_very_small_angle_are_not_missed() {
    let mut rng = Rng(7);
    for turn in [1e-4, 1e-5, 1e-6, 1e-7] {
        for _ in 0..2000 {
            let (c, ang) = (rng.pt(), 2.0 * PI * rng.next());
            let mut through = |ang: f64| {
                let (d, k) = ([ang.cos(), ang.sin()], 250.0 + 500.0 * rng.next());
                (
                    [c[0] - k * d[0], c[1] - k * d[1]],
                    line([c[0] + (1000.0 - k) * d[0], c[1] + (1000.0 - k) * d[1]]),
                )
            };
            let (a, b) = (through(ang), through(ang + turn));
            let hits = meet(a.0, &a.1, b.0, &b.1);
            assert_eq!(hits.len(), 1, "{turn} {a:?} {b:?}");
            // (the lines are within the tolerance of each other this far from where they cross)
            assert!(dist(hits[0].p, c) <= 1e-3 + 2.0 * HIT_TOL_MM / turn);
        }
    }
}

/// A line or an arc that stops just short of the point where it would touch a circle is within the tolerance of it.
#[test]
fn an_end_just_short_of_the_touching_point_meets() {
    let r = 100.0;
    let from = [r * 0.6, r - r * 0.8];
    let circle = arc(from, [0.0, r], -2.0 * 0.6_f64.asin());
    for short in [0.0, 1e-8, 1e-6, 1e-5, 1e-4] {
        // the line along y = 0, and an arc of half the radius on the other side
        let end = [-short, 0.0];
        let below = [
            -(short / 50.0_f64).sin() * 50.0,
            -50.0 + (short / 50.0_f64).cos() * 50.0,
        ];
        let start = [-50.0, -50.0];
        let turn = -(FRAC_PI_2 - short / 50.0);
        for (a, seg) in [
            ([-10.0, 0.0], line(end)),
            (start, arc(start, [0.0, -50.0], turn)),
        ] {
            for swap in [false, true] {
                let hits = if swap {
                    meet(from, &circle, a, &seg)
                } else {
                    meet(a, &seg, from, &circle)
                };
                assert_eq!(hits.len(), 1, "{short} {swap}: {hits:?}");
                assert!(dist(hits[0].p, below) <= 1e-8 + short);
                let t = if swap { hits[0].tb } else { hits[0].ta };
                assert_eq!(t, 1.0);
            }
        }
        // farther away than the tolerance it does not
        let away = meet([-10.0, -1e-6], &line([-short, -1e-6]), from, &circle);
        assert!(away.is_empty(), "{away:?}");
    }
}

#[test]
fn an_end_on_the_other_line_is_that_end_exactly() {
    // a ends on the middle of b
    let h = meet(
        [0.0, 0.0],
        &line([5.0, 0.0]),
        [5.0, -3.0],
        &line([5.0, 3.0]),
    );
    assert_eq!(kinds(&h), [Meet::Cross]);
    assert_eq!(h[0].ta, 1.0);
    assert!((h[0].tb - 0.5).abs() <= 1e-12);
    // two lines that share an end
    let h = meet([0.0, 0.0], &line([5.0, 0.0]), [5.0, 0.0], &line([5.0, 3.0]));
    assert_eq!((h[0].ta, h[0].tb), (1.0, 0.0));
}

#[test]
fn lines_on_one_line_share_a_stretch() {
    let h = meet(
        [0.0, 0.0],
        &line([10.0, 0.0]),
        [4.0, 0.0],
        &line([16.0, 0.0]),
    );
    assert_eq!(kinds(&h), [Meet::OverlapStart, Meet::OverlapEnd]);
    assert!((h[0].ta - 0.4).abs() <= 1e-12 && h[0].tb == 0.0);
    assert!(h[1].ta == 1.0 && (h[1].tb - 0.5).abs() <= 1e-12);
    // the other way round along b
    let h = meet(
        [0.0, 0.0],
        &line([10.0, 0.0]),
        [16.0, 0.0],
        &line([4.0, 0.0]),
    );
    assert_eq!(kinds(&h), [Meet::OverlapStart, Meet::OverlapEnd]);
    assert!(h[0].tb == 1.0 && (h[1].tb - 0.5).abs() <= 1e-12);
    // end to end on one line: a touch; apart on one line: nothing
    let h = meet(
        [0.0, 0.0],
        &line([10.0, 0.0]),
        [10.0, 0.0],
        &line([16.0, 0.0]),
    );
    assert_eq!(kinds(&h), [Meet::Touch]);
    assert_eq!((h[0].ta, h[0].tb), (1.0, 0.0));
    assert!(meet(
        [0.0, 0.0],
        &line([10.0, 0.0]),
        [11.0, 0.0],
        &line([16.0, 0.0])
    )
    .is_empty());
}

#[test]
fn a_line_meets_a_circle_where_the_circle_says() {
    // the upper half of the circle of radius 5 about the origin
    let (from, half) = ([5.0, 0.0], arc([5.0, 0.0], [0.0, 0.0], PI));
    let h = meet([-10.0, 3.0], &line([10.0, 3.0]), from, &half);
    assert_eq!(kinds(&h), [Meet::Cross, Meet::Cross]);
    assert!(dist(h[0].p, [-4.0, 3.0]) <= 1e-12 && dist(h[1].p, [4.0, 3.0]) <= 1e-12);
    // the arc's parameter is the angle: asin(3/5) of a half turn, and its mirror
    let t = (0.6_f64).asin() / PI;
    assert!((h[1].tb - t).abs() <= 1e-12 && (h[0].tb - (1.0 - t)).abs() <= 1e-12);
    // a tangent line touches once; a line just outside does not meet
    let h = meet([-10.0, 5.0], &line([10.0, 5.0]), from, &half);
    assert_eq!(kinds(&h), [Meet::Touch]);
    assert!(dist(h[0].p, [0.0, 5.0]) <= 1e-12);
    assert!(meet([-10.0, 5.000_001], &line([10.0, 5.000_001]), from, &half).is_empty());
    // the lower half is not on this arc
    let h = meet([3.0, -10.0], &line([3.0, 10.0]), from, &half);
    assert_eq!(kinds(&h), [Meet::Cross]);
    assert!(dist(h[0].p, [3.0, 4.0]) <= 1e-12);
    // the arc as the first curve gives the same points
    let h = meet(from, &half, [-10.0, 3.0], &line([10.0, 3.0]));
    assert_eq!(h.len(), 2);
    assert!(dist(h[0].p, [4.0, 3.0]) <= 1e-12 && dist(h[1].p, [-4.0, 3.0]) <= 1e-12);
}

#[test]
fn two_circles_meet_where_they_say() {
    // radius 5 about the origin and about (6, 0): they cross at (3, ±4)
    let a = arc([5.0, 0.0], [0.0, 0.0], PI);
    let b = arc([1.0, 0.0], [6.0, 0.0], -PI);
    let h = meet([5.0, 0.0], &a, [1.0, 0.0], &b);
    assert_eq!(kinds(&h), [Meet::Cross]);
    assert!(dist(h[0].p, [3.0, 4.0]) <= 1e-12);
    // side by side, touching at (5, 0)
    let b = arc([5.0, 0.0], [10.0, 0.0], PI);
    let h = meet(
        [0.0, -5.0],
        &arc([0.0, -5.0], [0.0, 0.0], PI),
        [5.0, 0.0],
        &b,
    );
    assert_eq!(kinds(&h), [Meet::Touch]);
    assert!(dist(h[0].p, [5.0, 0.0]) <= 1e-12);
    // one inside the other, touching at (5, 0)
    let inner = arc([3.0, -2.0], [3.0, 0.0], PI);
    let h = meet(
        [0.0, -5.0],
        &arc([0.0, -5.0], [0.0, 0.0], PI),
        [3.0, -2.0],
        &inner,
    );
    assert_eq!(kinds(&h), [Meet::Touch]);
    assert!(dist(h[0].p, [5.0, 0.0]) <= 1e-12);
    // one inside the other without touching
    let inner = arc([2.0, -2.0], [2.0, 0.0], PI);
    assert!(meet(
        [0.0, -5.0],
        &arc([0.0, -5.0], [0.0, 0.0], PI),
        [2.0, -2.0],
        &inner
    )
    .is_empty());
}

#[test]
fn arcs_of_one_circle_share_their_common_part() {
    let c = [2.0, 1.0];
    let from = |ang: f64| [c[0] + 10.0 * ang.cos(), c[1] + 10.0 * ang.sin()];
    // a covers 0 to a quarter turn, b an eighth to three eighths: they share an eighth to a quarter
    let (a, b) = (
        arc(from(0.0), c, FRAC_PI_2),
        arc(from(PI / 4.0), c, FRAC_PI_2),
    );
    let h = meet(from(0.0), &a, from(PI / 4.0), &b);
    assert_eq!(kinds(&h), [Meet::OverlapStart, Meet::OverlapEnd]);
    assert!((h[0].ta - 0.5).abs() <= 1e-12 && h[0].tb == 0.0);
    assert!(h[1].ta == 1.0 && (h[1].tb - 0.5).abs() <= 1e-12);
    // b turning the other way over the same part
    let b = arc(from(3.0 * PI / 4.0), c, -FRAC_PI_2);
    let h = meet(from(0.0), &a, from(3.0 * PI / 4.0), &b);
    assert_eq!(kinds(&h), [Meet::OverlapStart, Meet::OverlapEnd]);
    assert!(h[0].tb == 1.0 && (h[1].tb - 0.5).abs() <= 1e-12);
    // end to start: a touch; apart on the circle: nothing
    let b = arc(from(FRAC_PI_2), c, FRAC_PI_2);
    let h = meet(from(0.0), &a, from(FRAC_PI_2), &b);
    assert_eq!(kinds(&h), [Meet::Touch]);
    assert_eq!((h[0].ta, h[0].tb), (1.0, 0.0));
    let b = arc(from(PI), c, FRAC_PI_2);
    assert!(meet(from(0.0), &a, from(PI), &b).is_empty());
    // two arcs that together go round and overlap at both ends share two stretches
    let (a, b) = (arc(from(0.0), c, 1.2 * PI), arc(from(PI), c, 1.2 * PI));
    let h = meet(from(0.0), &a, from(PI), &b);
    assert_eq!(
        kinds(&h),
        [
            Meet::OverlapStart,
            Meet::OverlapEnd,
            Meet::OverlapStart,
            Meet::OverlapEnd
        ]
    );
}

#[test]
fn a_cubic_meets_a_line_at_the_roots_of_its_polynomial() {
    let (from, g) = graph(10.0, with_roots(40.0, [0.2, 0.5, 0.9]));
    let h = meet(from, &g, [-1.0, 0.0], &line([11.0, 0.0]));
    assert_eq!(kinds(&h), [Meet::Cross, Meet::Cross, Meet::Cross]);
    for (hit, root) in h.iter().zip([0.2, 0.5, 0.9]) {
        assert!((hit.ta - root).abs() <= 1e-10, "{hit:?}");
        assert!(dist(hit.p, [10.0 * root, 0.0]) <= 1e-9);
    }
    // a double root is one touch, between the two crossings it would split into
    let (from, g) = graph(10.0, with_roots(40.0, [0.3, 0.3, 0.8]));
    let h = meet(from, &g, [-1.0, 0.0], &line([11.0, 0.0]));
    assert_eq!(kinds(&h), [Meet::Touch, Meet::Cross]);
    assert!(dist(h[0].p, [3.0, 0.0]) <= 1e-4 && dist(h[1].p, [8.0, 0.0]) <= 1e-9);
}

#[test]
fn a_cubic_meets_its_own_chord_at_its_ends() {
    let (from, to) = ([0.0, 0.0], [20.0, 0.0]);
    let bow = Seg::Cubic {
        c1: [5.0, 12.0],
        c2: [15.0, 12.0],
        to,
    };
    let h = meet(from, &bow, from, &line(to));
    assert_eq!(kinds(&h), [Meet::Cross, Meet::Cross]);
    assert_eq!((h[0].ta, h[0].tb, h[1].ta, h[1].tb), (0.0, 0.0, 1.0, 1.0));
    // an S crosses its chord once more, in its middle
    let s = Seg::Cubic {
        c1: [5.0, 12.0],
        c2: [15.0, -12.0],
        to,
    };
    let h = meet(from, &s, from, &line(to));
    assert_eq!(h.len(), 3);
    assert!((h[1].ta - 0.5).abs() <= 1e-10 && dist(h[1].p, [10.0, 0.0]) <= 1e-9);
}

#[test]
fn two_cubics_meet_at_the_roots_of_their_difference() {
    // two graphs over the same x: they meet where their heights agree
    let base = [1.0, 4.0, -2.0, 3.0];
    let diff = with_roots(30.0, [0.25, 0.5, 0.75]);
    let other = [
        base[0] + diff[0],
        base[1] + diff[1],
        base[2] + diff[2],
        base[3] + diff[3],
    ];
    let ((af, a), (bf, b)) = (graph(12.0, base), graph(12.0, other));
    let h = meet(af, &a, bf, &b);
    assert_eq!(kinds(&h), [Meet::Cross, Meet::Cross, Meet::Cross]);
    for (hit, root) in h.iter().zip([0.25, 0.5, 0.75]) {
        assert!(
            (hit.ta - root).abs() <= 1e-9 && (hit.tb - root).abs() <= 1e-9,
            "{hit:?}"
        );
    }
    // heights that agree to second order: one touch
    let diff = with_roots(30.0, [0.4, 0.4, 2.0]);
    let other = [
        base[0] + diff[0],
        base[1] + diff[1],
        base[2] + diff[2],
        base[3] + diff[3],
    ];
    let (bf, b) = graph(12.0, other);
    let h = meet(af, &a, bf, &b);
    assert_eq!(kinds(&h), [Meet::Touch]);
    assert!((h[0].ta - 0.4).abs() <= 1e-4);
}

/// Where the chords of `n` even steps of two segments cross: an independent search, good to about a chord.
fn chord_crossings(a_from: Pt, a: &Seg, b_from: Pt, b: &Seg, n: usize) -> Vec<Pt> {
    let pts = |from: Pt, s: &Seg| -> Vec<Pt> {
        (0..=n)
            .map(|k| seg_eval(from, s, k as f64 / n as f64))
            .collect()
    };
    let (pa, pb) = (pts(a_from, a), pts(b_from, b));
    let mut out = Vec::new();
    for wa in pa.windows(2) {
        for wb in pb.windows(2) {
            let (d1, d2, w) = (sub(wa[1], wa[0]), sub(wb[1], wb[0]), sub(wb[0], wa[0]));
            let den = cross(d1, d2);
            // only clear crossings: more than about three degrees between the chords
            if den.abs() <= 0.05 * len(d1) * len(d2) {
                continue;
            }
            let (s, u) = (cross(w, d2) / den, cross(w, d1) / den);
            if (0.0..1.0).contains(&s) && (0.0..1.0).contains(&u) {
                out.push(lerp(wa[0], wa[1], s));
            }
        }
    }
    out
}

#[test]
fn a_cubic_meets_an_arc_where_dense_chords_do() {
    let (from, wave) = (
        [-12.0, -3.0],
        Seg::Cubic {
            c1: [-4.0, 22.0],
            c2: [4.0, -22.0],
            to: [12.0, 3.0],
        },
    );
    let (af, ring) = ([8.0, 0.0], arc([8.0, 0.0], [0.0, 0.0], 1.9 * PI));
    let h = meet(from, &wave, af, &ring);
    let want = chord_crossings(from, &wave, af, &ring, 2000);
    assert_eq!(h.len(), want.len(), "{h:?}");
    assert!(h.len() >= 2);
    for w in &want {
        assert!(h.iter().any(|x| dist(x.p, *w) <= 0.05), "no hit near {w:?}");
    }
}

fn piece_of(p: [Pt; 4], t0: f64, t1: f64) -> (Pt, Seg) {
    // de Casteljau twice, written out here on purpose
    let cut = |c: [Pt; 4], t: f64| {
        let (ab, bc, cd) = (
            lerp(c[0], c[1], t),
            lerp(c[1], c[2], t),
            lerp(c[2], c[3], t),
        );
        let (abc, bcd) = (lerp(ab, bc, t), lerp(bc, cd, t));
        let m = lerp(abc, bcd, t);
        ([c[0], ab, abc, m], [m, bcd, cd, c[3]])
    };
    let left = cut(p, t1).0;
    let c = cut(left, t0 / t1).1;
    (
        c[0],
        Seg::Cubic {
            c1: c[1],
            c2: c[2],
            to: c[3],
        },
    )
}

#[test]
fn pieces_of_one_cubic_share_their_common_stretch() {
    let p = [[0.0, 0.0], [10.0, 30.0], [30.0, 30.0], [40.0, 0.0]];
    // a is the cubic up to 0.6, b from 0.4 on: they share 0.4 to 0.6
    let ((af, a), (bf, b)) = (piece_of(p, 0.0, 0.6), piece_of(p, 0.4, 1.0));
    let h = meet(af, &a, bf, &b);
    assert_eq!(kinds(&h), [Meet::OverlapStart, Meet::OverlapEnd]);
    assert!(
        (h[0].ta - 0.4 / 0.6).abs() <= 1e-9 && h[0].tb == 0.0,
        "{h:?}"
    );
    assert!(
        h[1].ta == 1.0 && (h[1].tb - 0.2 / 0.6).abs() <= 1e-9,
        "{h:?}"
    );
    // the same cubic twice, and once reversed
    let (wf, whole) = piece_of(p, 0.0, 1.0);
    let h = meet(wf, &whole, wf, &whole);
    assert_eq!(kinds(&h), [Meet::OverlapStart, Meet::OverlapEnd]);
    assert_eq!((h[0].ta, h[0].tb, h[1].ta, h[1].tb), (0.0, 0.0, 1.0, 1.0));
    let back = Seg::Cubic {
        c1: p[2],
        c2: p[1],
        to: p[0],
    };
    let h = meet(wf, &whole, p[3], &back);
    assert_eq!((h[0].ta, h[0].tb, h[1].ta, h[1].tb), (0.0, 1.0, 1.0, 0.0));
    // pieces that only share a point meet there once, as a touch
    let ((af, a), (bf, b)) = (piece_of(p, 0.0, 0.5), piece_of(p, 0.5, 1.0));
    let h = meet(af, &a, bf, &b);
    assert_eq!(kinds(&h), [Meet::Touch]);
    assert_eq!((h[0].ta, h[0].tb), (1.0, 0.0));
}

/// Two cubics a hair apart are one all along, or where the one is a piece of the other, and soon found. Farther apart they are two.
#[test]
fn cubics_a_hair_apart_share_their_stretch() {
    let p = [[0.0, 0.0], [10.0, 30.0], [30.0, 30.0], [40.0, 0.0]];
    for off in [2e-9, 1e-8, 1e-7, 5e-7] {
        for (t0, t1) in [(0.0, 1.0), (0.2, 0.7)] {
            let moved = [
                add(p[0], [0.0, off]),
                add(p[1], [off, 0.0]),
                add(p[2], [0.0, -off]),
                add(p[3], [-off, off]),
            ];
            let ((af, a), (bf, b)) = (piece_of(p, 0.0, 1.0), piece_of(moved, t0, t1));
            let few = CrossLimits { max_work: 40_000 };
            let h = seg_crossings(af, &a, bf, &b, few, NO).unwrap();
            let ends = |kind| h.iter().filter(move |x| x.kind == kind);
            let (from, to) = (ends(Meet::OverlapStart), ends(Meet::OverlapEnd));
            let (from, to): (Vec<_>, Vec<_>) = (from.collect(), to.collect());
            assert_eq!((from.len(), to.len()), (1, 1), "{off} {t0}: {h:?}");
            assert!((from[0].ta - t0).abs() < 1e-6 && (to[0].ta - t1).abs() < 1e-6);
            for x in &h {
                let of = |from: Pt, s: &Seg, t: f64| dist(seg_eval(from, s, t), x.p);
                assert!(of(af, &a, x.ta) < 1e-6 && of(bf, &b, x.tb) < 1e-6);
            }
        }
    }
    // (0.001 mm up: they do not meet)
    let up = p.map(|q| add(q, [0.0, 1e-3]));
    let ((af, a), (bf, b)) = (piece_of(p, 0.0, 1.0), piece_of(up, 0.0, 1.0));
    let h = meet(af, &a, bf, &b);
    assert!(h.iter().all(|x| x.kind == Meet::Cross), "{h:?}");
}

#[test]
fn pieces_of_a_looped_cubic_also_cross_at_its_double_point() {
    // this cubic crosses itself at (10, 120/7), at the parameters (1 ∓ sqrt(3/7)) / 2
    let p = [[0.0, 0.0], [30.0, 40.0], [-10.0, 40.0], [20.0, 0.0]];
    let (t1, t2) = (
        0.5 * (1.0 - (3.0_f64 / 7.0).sqrt()),
        0.5 * (1.0 + (3.0_f64 / 7.0).sqrt()),
    );
    let ((af, a), (bf, b)) = (piece_of(p, 0.0, 0.6), piece_of(p, 0.4, 1.0));
    let h = meet(af, &a, bf, &b);
    assert_eq!(
        kinds(&h),
        [Meet::Cross, Meet::OverlapStart, Meet::OverlapEnd]
    );
    assert!(dist(h[0].p, [10.0, 120.0 / 7.0]) <= 1e-9);
    assert!((h[0].ta - t1 / 0.6).abs() <= 1e-9 && (h[0].tb - (t2 - 0.4) / 0.6).abs() <= 1e-9);
    // and the whole cubic says the same of itself
    let whole = Contour::new(p[0]).cubic(p[1], p[2], p[3]);
    let x = whole.self_crossings(CrossLimits::default(), NO).unwrap();
    assert_eq!(x.len(), 1);
    assert!((x[0].a.t - t1).abs() <= 1e-9 && (x[0].b.t - t2).abs() <= 1e-9);
}

#[test]
fn a_cubic_on_a_line_is_that_line() {
    // a line turned into a curve: handles at its thirds
    let straight = Seg::Cubic {
        c1: [4.0, 0.0],
        c2: [8.0, 0.0],
        to: [12.0, 0.0],
    };
    let h = meet([0.0, 0.0], &straight, [6.0, 0.0], &line([20.0, 0.0]));
    assert_eq!(kinds(&h), [Meet::OverlapStart, Meet::OverlapEnd]);
    assert!((h[0].ta - 0.5).abs() <= 1e-12 && h[1].ta == 1.0);
    let h = meet([0.0, 0.0], &straight, [3.0, -5.0], &line([3.0, 5.0]));
    assert_eq!(kinds(&h), [Meet::Cross]);
    assert!((h[0].ta - 0.25).abs() <= 1e-12);
    // uneven handles: the parameter is no longer the way along
    let uneven = Seg::Cubic {
        c1: [1.0, 0.0],
        c2: [2.0, 0.0],
        to: [12.0, 0.0],
    };
    let h = meet([0.0, 0.0], &uneven, [3.0, -5.0], &line([3.0, 5.0]));
    assert_eq!(kinds(&h), [Meet::Cross]);
    assert!(dist(seg_eval([0.0, 0.0], &uneven, h[0].ta), [3.0, 0.0]) <= 1e-12);
}

#[test]
fn a_loop_crosses_itself_once_and_a_cusp_does_not() {
    // symmetric about x = 5: the double point is on that line, at mirrored parameters
    let looped = Contour::new([0.0, 0.0]).cubic([30.0, 30.0], [-20.0, 30.0], [10.0, 0.0]);
    let x = looped.self_crossings(CrossLimits::default(), NO).unwrap();
    assert_eq!(x.len(), 1);
    assert_eq!((x[0].a.seg, x[0].b.seg, x[0].kind), (0, 0, Meet::Cross));
    assert!((x[0].p[0] - 5.0).abs() <= 1e-9 && (x[0].a.t + x[0].b.t - 1.0).abs() <= 1e-9);
    assert!(
        dist(
            looped.eval(0, x[0].a.t).unwrap(),
            looped.eval(0, x[0].b.t).unwrap()
        ) <= HIT_TOL_MM
    );
    // a plain bow and a cusp have none
    for c in [
        Contour::new([0.0, 0.0]).cubic([5.0, 12.0], [15.0, 12.0], [20.0, 0.0]),
        Contour::new([0.0, 0.0]).cubic([20.0, 20.0], [0.0, 20.0], [20.0, 0.0]),
    ] {
        assert!(c
            .self_crossings(CrossLimits::default(), NO)
            .unwrap()
            .is_empty());
    }
}

#[test]
fn a_cubic_folded_back_on_its_line_runs_over_itself() {
    // out to x = 12 and back to x = 6, all on the x axis
    let fold = Contour::new([0.0, 0.0]).cubic([16.0, 0.0], [16.0, 0.0], [6.0, 0.0]);
    let x = fold.self_crossings(CrossLimits::default(), NO).unwrap();
    assert_eq!(
        x.iter().map(|c| c.kind).collect::<Vec<_>>(),
        [Meet::OverlapStart, Meet::OverlapEnd]
    );
    // the stretch run twice is from the end (x = 6) to the tip
    let xs: Vec<f64> = x.iter().map(|c| c.p[0]).collect();
    assert!(
        (xs[0].min(xs[1]) - 6.0).abs() <= 1e-9 && xs[0].max(xs[1]) > 11.0,
        "{xs:?}"
    );
}

fn square(x: f64, y: f64, w: f64) -> Contour {
    Contour::new([x, y])
        .line([x + w, y])
        .line([x + w, y + w])
        .line([x, y + w])
        .line([x, y])
        .close()
        .unwrap()
}

#[test]
fn two_contours_meet_at_every_crossing_once() {
    let (a, b) = (square(0.0, 0.0, 10.0), square(5.0, 5.0, 10.0));
    let x = a.crossings(&b, CrossLimits::default(), NO).unwrap();
    assert_eq!(x.len(), 2);
    assert!(x.iter().any(|c| dist(c.p, [10.0, 5.0]) <= 1e-12));
    assert!(x.iter().any(|c| dist(c.p, [5.0, 10.0]) <= 1e-12));
    // a circle through the square's corner region: an exact circle of radius 5 about the corner (10, 10)
    let ring = Contour::circle_of([10.0, 10.0], 5.0).unwrap();
    let x = a.crossings(&ring, CrossLimits::default(), NO).unwrap();
    assert_eq!(x.len(), 2);
    assert!(x.iter().any(|c| dist(c.p, [10.0, 5.0]) <= 1e-12));
    assert!(x.iter().any(|c| dist(c.p, [5.0, 10.0]) <= 1e-12));
    // contours apart do not meet
    assert!(a
        .crossings(&square(20.0, 0.0, 5.0), CrossLimits::default(), NO)
        .unwrap()
        .is_empty());
}

#[test]
fn a_meeting_at_a_node_is_reported_once_with_the_nodes_name() {
    // a line through the square's corner (10, 10), where its segments 1 and 2 join
    let a = square(0.0, 0.0, 10.0);
    let b = Contour::new([5.0, 15.0]).line([15.0, 5.0]);
    let x = a.crossings(&b, CrossLimits::default(), NO).unwrap();
    assert_eq!(x.len(), 1);
    assert_eq!(x[0].a, Along { seg: 2, t: 0.0 });
    assert!((x[0].b.t - 0.5).abs() <= 1e-12);
    // the closing node is the start of segment 0
    let b = Contour::new([-5.0, 5.0]).line([5.0, -5.0]);
    let x = a.crossings(&b, CrossLimits::default(), NO).unwrap();
    assert_eq!(x.len(), 1);
    assert_eq!(x[0].a, Along { seg: 0, t: 0.0 });
}

#[test]
fn a_contour_does_not_meet_itself_at_its_own_nodes() {
    let rounded = Contour::new([2.0, 0.0])
        .line([8.0, 0.0])
        .arc([10.0, 2.0], (FRAC_PI_2 / 4.0).tan())
        .line([10.0, 8.0])
        .arc([8.0, 10.0], (FRAC_PI_2 / 4.0).tan())
        .line([2.0, 10.0])
        .arc([0.0, 8.0], (FRAC_PI_2 / 4.0).tan())
        .line([0.0, 2.0])
        .arc([2.0, 0.0], (FRAC_PI_2 / 4.0).tan())
        .close()
        .unwrap();
    // a closed curve of four smooth cubics (a round shape)
    let k = 5.522_847_498;
    let round = Contour::new([10.0, 0.0])
        .cubic([10.0, k], [k, 10.0], [0.0, 10.0])
        .cubic([-k, 10.0], [-10.0, k], [-10.0, 0.0])
        .cubic([-10.0, -k], [-k, -10.0], [0.0, -10.0])
        .cubic([k, -10.0], [10.0, -k], [10.0, 0.0])
        .close()
        .unwrap();
    // a closed teardrop of one cubic
    let drop = Contour::new([0.0, 0.0])
        .cubic([20.0, 15.0], [-20.0, 15.0], [0.0, 0.0])
        .close()
        .unwrap();
    for c in [
        square(0.0, 0.0, 10.0),
        rounded,
        round,
        drop,
        Contour::circle_of([3.0, 4.0], 5.0).unwrap(),
    ] {
        let x = c.self_crossings(CrossLimits::default(), NO).unwrap();
        assert!(x.is_empty(), "{c:?} met itself: {x:?}");
    }
}

#[test]
fn a_contour_that_crosses_itself_says_where() {
    // a figure of eight of four lines: the diagonals cross in the middle
    let eight = Contour::new([0.0, 0.0])
        .line([10.0, 10.0])
        .line([10.0, 0.0])
        .line([0.0, 10.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    let x = eight.self_crossings(CrossLimits::default(), NO).unwrap();
    assert_eq!(x.len(), 1);
    assert_eq!((x[0].a.seg, x[0].b.seg, x[0].kind), (0, 2, Meet::Cross));
    assert!(dist(x[0].p, [5.0, 5.0]) <= 1e-12);
    // a spike: out along a line and straight back over it
    let spike = Contour::new([0.0, 0.0]).line([10.0, 0.0]).line([4.0, 0.0]);
    let x = spike.self_crossings(CrossLimits::default(), NO).unwrap();
    assert_eq!(
        x.iter().map(|c| c.kind).collect::<Vec<_>>(),
        [Meet::OverlapStart, Meet::OverlapEnd]
    );
}

#[test]
fn a_shape_on_top_of_itself_is_shared_not_endless() {
    let ring = Contour::circle_of([0.0, 0.0], 25.0).unwrap();
    let x = ring.crossings(&ring, CrossLimits::default(), NO).unwrap();
    let shared = x.iter().filter(|c| c.kind == Meet::OverlapStart).count();
    assert!(shared >= 2, "{x:?}");
    let k = 5.522_847_498;
    let round = Contour::new([10.0, 0.0])
        .cubic([10.0, k], [k, 10.0], [0.0, 10.0])
        .cubic([-k, 10.0], [-10.0, k], [-10.0, 0.0])
        .cubic([-10.0, -k], [-k, -10.0], [0.0, -10.0])
        .cubic([k, -10.0], [10.0, -k], [10.0, 0.0])
        .close()
        .unwrap();
    let x = round.crossings(&round, CrossLimits::default(), NO).unwrap();
    assert_eq!(
        x.iter().filter(|c| c.kind == Meet::OverlapStart).count(),
        4,
        "{x:?}"
    );
    assert_eq!(x.iter().filter(|c| c.kind == Meet::OverlapEnd).count(), 4);
}

#[test]
fn far_from_the_origin_the_answers_are_the_same() {
    // 10 m out, the full tolerance still holds (checked by `meet`)
    let o = [10_000.0, -10_000.0];
    let at = |p: Pt| [p[0] + o[0], p[1] + o[1]];
    let half = arc(at([5.0, 0.0]), at([0.0, 0.0]), PI);
    let h = meet(
        at([-10.0, 3.0]),
        &line(at([10.0, 3.0])),
        at([5.0, 0.0]),
        &half,
    );
    assert_eq!(h.len(), 2);
    assert!(dist(h[1].p, at([4.0, 3.0])) <= 1e-9);
    let (from, g) = graph(10.0, with_roots(40.0, [0.2, 0.5, 0.9]));
    let Seg::Cubic { c1, c2, to } = g else {
        unreachable!()
    };
    let moved = Seg::Cubic {
        c1: at(c1),
        c2: at(c2),
        to: at(to),
    };
    let h = meet(at(from), &moved, at([-1.0, 0.0]), &line(at([11.0, 0.0])));
    assert_eq!(h.len(), 3);
    // at the limit of the range the tolerance is 64 ε of the coordinate, and the crossings are still found
    let o = [499_000.0, 499_000.0];
    let at = |p: Pt| [p[0] + o[0], p[1] + o[1]];
    let hits = seg_crossings(
        at([0.0, 0.0]),
        &line(at([10.0, 10.0])),
        at([0.0, 10.0]),
        &line(at([10.0, 0.0])),
        CrossLimits::default(),
        NO,
    )
    .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(dist(hits[0].p, at([5.0, 5.0])) <= 1e-7);
}

#[test]
fn work_is_bounded_and_can_be_cancelled() {
    let (af, a) = graph(12.0, [1.0, 4.0, -2.0, 3.0]);
    let (bf, b) = graph(12.0, [3.0, -2.0, 4.0, 1.0]);
    let few = CrossLimits { max_work: 3 };
    assert_eq!(
        seg_crossings(af, &a, bf, &b, few, NO),
        Err(CrossError::TooMuchWork)
    );
    // a contour of many segments against another: cancelled at the first poll
    let mut zig = Contour::new([0.0, 0.0]);
    for k in 1..=600 {
        zig = zig.line([k as f64, (k % 2) as f64]);
    }
    let across = Contour::new([0.0, 0.5]).line([600.0, 0.5]);
    assert_eq!(
        zig.crossings(&across, CrossLimits::default(), &|| true),
        Err(CrossError::Cancelled)
    );
    assert_eq!(
        zig.crossings(&across, CrossLimits::default(), NO)
            .unwrap()
            .len(),
        600
    );
    // an invalid segment is refused, not searched
    let bad = Seg::Line { to: [0.0, 0.0] };
    assert!(matches!(
        seg_crossings([0.0, 0.0], &bad, bf, &b, CrossLimits::default(), NO),
        Err(CrossError::Curve(CurveError::Degenerate { .. }))
    ));
}

/// A small generator of repeatable numbers in [0, 1).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn pt(&mut self) -> Pt {
        [100.0 * self.next(), 100.0 * self.next()]
    }
    fn seg(&mut self) -> (Pt, Seg) {
        let from = self.pt();
        let s = match (3.0 * self.next()) as u32 {
            0 => Seg::Line { to: self.pt() },
            1 => Seg::Arc {
                to: self.pt(),
                bulge: (4.0 * self.next() - 2.0).clamp(-1.9, 1.9) + 0.05,
            },
            _ => Seg::Cubic {
                c1: self.pt(),
                c2: self.pt(),
                to: self.pt(),
            },
        };
        (from, s)
    }
}

#[test]
fn every_meeting_of_random_segments_lies_on_both_and_none_is_missed() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut pairs, mut found) = (0, 0);
    while pairs < 400 {
        let ((af, a), (bf, b)) = (rng.seg(), rng.seg());
        let ok = |from: Pt, s: &Seg| Contour::of(from, vec![*s], false).validate().is_ok();
        if !ok(af, &a) || !ok(bf, &b) {
            continue;
        }
        pairs += 1;
        // `meet` holds every hit to the tolerance on both segments
        let h = meet(af, &a, bf, &b);
        found += h.len();
        // every clear crossing of dense chords has a hit beside it
        for w in chord_crossings(af, &a, bf, &b, 400) {
            assert!(
                h.iter().any(|x| dist(x.p, w) <= 0.05),
                "pair {pairs}: no hit near {w:?} among {h:?}\n a = {af:?} {a:?}\n b = {bf:?} {b:?}"
            );
        }
        // and every crossing found is one the chords see too
        for x in h.iter().filter(|x| {
            x.kind == Meet::Cross && x.ta > 0.01 && x.ta < 0.99 && x.tb > 0.01 && x.tb < 0.99
        }) {
            let near = chord_crossings(af, &a, bf, &b, 400)
                .iter()
                .any(|w| dist(x.p, *w) <= 0.05);
            let steep = {
                let (da, db) = (seg_deriv(af, &a, x.ta), seg_deriv(bf, &b, x.tb));
                cross(da, db).abs() > 0.1 * len(da) * len(db)
            };
            assert!(
                near || !steep,
                "pair {pairs}: the chords see nothing at {x:?}"
            );
        }
    }
    assert!(
        found > 150,
        "only {found} meetings in 400 pairs: the generator is not testing much"
    );
}

#[test]
#[ignore = "a soak run for changes to the solver: cargo test --lib soak_of_random -- --ignored --nocapture"]
fn soak_of_random_segments() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    let (mut pairs, mut found, mut errors) = (0, 0, 0);
    while pairs < 30_000 {
        let ((af, a), (bf, b)) = (rng.seg(), rng.seg());
        let ok = |from: Pt, s: &Seg| Contour::of(from, vec![*s], false).validate().is_ok();
        if !ok(af, &a) || !ok(bf, &b) {
            continue;
        }
        pairs += 1;
        let Ok(h) = seg_crossings(af, &a, bf, &b, CrossLimits::default(), NO) else {
            errors += 1;
            continue;
        };
        found += h.len();
        for x in &h {
            let (pa, pb) = (seg_eval(af, &a, x.ta), seg_eval(bf, &b, x.tb));
            assert!(
                dist(x.p, pa) <= HIT_TOL_MM && dist(x.p, pb) <= HIT_TOL_MM,
                "pair {pairs}: {x:?}"
            );
        }
        for w in chord_crossings(af, &a, bf, &b, 300) {
            assert!(
                h.iter().any(|x| dist(x.p, w) <= 0.1),
                "pair {pairs}: no hit near {w:?} among {h:?}\n a = {af:?} {a:?}\n b = {bf:?} {b:?}"
            );
        }
    }
    eprintln!("{pairs} pairs, {found} meetings, {errors} refused for work");
    assert_eq!(errors, 0);
}

#[test]
fn random_contours_cross_themselves_where_dense_chords_do() {
    let mut rng = Rng(0x0DDB_A11C_0FFE_E123);
    let (mut done, mut found) = (0, 0);
    while done < 150 {
        let mut c = Contour::new(rng.pt());
        for _ in 0..5 {
            c.segs.push(rng.seg().1);
        }
        if c.validate().is_err() {
            continue;
        }
        done += 1;
        let x = c.self_crossings(CrossLimits::default(), NO).unwrap();
        found += x.len();
        for h in &x {
            let (pa, pb) = (
                c.eval(h.a.seg, h.a.t).unwrap(),
                c.eval(h.b.seg, h.b.t).unwrap(),
            );
            assert!(
                dist(h.p, pa) <= HIT_TOL_MM && dist(h.p, pb) <= HIT_TOL_MM,
                "contour {done}: {h:?}"
            );
            assert!((h.a.seg, h.a.t) <= (h.b.seg, h.b.t), "{h:?}");
        }
        for i in 0..5 {
            for j in i + 1..5 {
                for w in chord_crossings(c.seg_from(i), &c.segs[i], c.seg_from(j), &c.segs[j], 300)
                {
                    // neighbours join at their node: that is not a crossing
                    if j == i + 1 && dist(w, c.seg_from(j)) <= 0.5 {
                        continue;
                    }
                    assert!(
                        x.iter().any(|h| dist(h.p, w) <= 0.1),
                        "contour {done}: segments {i} and {j} cross near {w:?}, not among {x:?}\n{c:?}"
                    );
                }
            }
        }
    }
    assert!(found > 100, "only {found} crossings in 150 contours");
}
