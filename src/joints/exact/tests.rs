//! Reliefs on true arcs against those the area makes, which every shape had before.
use super::*;
use crate::curve::{arc_geom, Affine};
use crate::joints::reliefs_with_undercut;
use crate::shapes::{dist_to_loop, places};

fn curve(c: Contour) -> LoopData {
    let mut l = LoopData::default();
    l.set_native(c, None).expect("a curve");
    l
}

fn path(p: &[Pt]) -> Contour {
    let c = p[1..].iter().fold(Contour::new(p[0]), |c, q| c.line(*q));
    c.line(p[0]).close().expect("closed")
}

fn square() -> Contour {
    path(&[[0., 0.], [40., 0.], [40., 30.], [0., 30.]])
}

/// A plate with a notch in its top and one in its side.
fn notched() -> Contour {
    path(&[
        [0., 0.],
        [80., 0.],
        [80., 20.],
        [65., 20.],
        [65., 32.],
        [80., 32.],
        [80., 50.],
        [50., 50.],
        [45., 30.],
        [30., 30.],
        [30., 50.],
        [0., 50.],
    ])
}

/// Walls that are arcs and a cubic, with sharp corners between them.
fn bowed() -> Contour {
    Contour::new([0., 0.])
        .line([40., 0.])
        .arc([40., 30.], 0.2)
        .cubic([30., 38.], [10., 24.], [0., 30.])
        .arc([0., 0.], -0.15)
        .close()
        .expect("closed")
}

/// How far the outlines lie apart at most, by the points of both (mm).
fn off(a: &[LoopData], b: &[LoopData]) -> f64 {
    let one = |x: &[LoopData], y: &[LoopData]| {
        let points = x.iter().flat_map(shapes::iter_points);
        let to = |p| {
            y.iter()
                .map(|l| dist_to_loop(l, p))
                .fold(f64::MAX, f64::min)
        };
        points.map(to).fold(0.0, f64::max)
    };
    one(a, b).max(one(b, a))
}

/// The reliefs on true arcs, held against those of the area: the count and the outline.
fn check(
    name: &str,
    of: &[Contour],
    dia: f64,
    cut: Cut,
    style: Relief,
    undercut: f64,
) -> Vec<LoopData> {
    let of: Vec<LoopData> = of.iter().cloned().map(curve).collect();
    let refs: Vec<&LoopData> = of.iter().collect();
    let what = format!("{name} {dia} {cut:?} {style:?} {undercut}");
    let (made, n) = reliefs(&refs, dia, cut, style, undercut).unwrap_or_else(|| panic!("{what}"));
    let made: Vec<LoopData> = (made.into_iter().zip(&of))
        .map(|(m, l)| m.unwrap_or_else(|| l.clone()))
        .collect();
    let area = reliefs_with_undercut(&refs, dia, cut, None, style, undercut);
    let (area, k) = area.unwrap_or_else(|| (of.clone(), 0));
    // (the area has the walls of a curve a bit nearer, by their chords: one that stops far short of the corner may touch them only there)
    let some = undercut > dia && !of.iter().all(|l| arcs(l).is_empty());
    assert!(n == k || some && n < k, "{what}: {n} reliefs, not {k}");
    // (the discs there are of chords within 0.01 mm, and the walls of a curve turn by a degree where their chords begin)
    let most = if of.iter().all(|l| arcs(l).is_empty()) {
        0.03
    } else {
        0.1
    };
    assert!(off(&made, &area) < most, "{what}: {}", off(&made, &area));
    made
}

/// The arcs a shape has more than `had`, each of the radius of the cutter.
fn arcs(l: &LoopData) -> Vec<f64> {
    let c = l.native().expect("a curve").contour();
    let arc = |(i, s): (usize, &Seg)| match *s {
        Seg::Arc { to, bulge } => Some(arc_geom(c.seg_from(i), to, bulge).radius),
        _ => None,
    };
    c.segs.iter().enumerate().filter_map(arc).collect()
}

#[test]
fn reliefs_on_true_arcs_are_those_of_the_area() {
    let shapes = [
        ("square", square()),
        ("notched", notched()),
        ("bowed", bowed()),
    ];
    for (name, c) in &shapes {
        for turned in [false, true] {
            let c = if turned { c.reversed().0 } else { c.clone() };
            for cut in [Cut::Inside, Cut::Outside] {
                for style in [Relief::Dogbone, Relief::TBone] {
                    for (dia, undercut) in
                        [(3.0, 0.0), (6.0, 0.0), (6.0, 0.3), (6.0, 50.0), (1.0, 0.1)]
                    {
                        check(name, std::slice::from_ref(&c), dia, cut, style, undercut);
                    }
                }
            }
        }
    }
}

#[test]
fn a_square_gets_four_arcs_of_the_cutter_and_keeps_its_sides() {
    let out = check(
        "square",
        &[square()],
        6.0,
        Cut::Inside,
        Relief::Dogbone,
        0.0,
    );
    let radii = arcs(&out[0]);
    assert!(radii.iter().all(|r| (r - 3.03).abs() < 1e-9), "{radii:?}");
    assert!((4..=8).contains(&radii.len()), "{radii:?}");
    assert!(out[0].native().expect("a curve").contour().signed_area() > 1200.0);
}

#[test]
fn a_hole_gets_its_reliefs_on_the_other_side_of_its_outline() {
    let hole = path(&[[10., 10.], [25., 10.], [25., 22.], [10., 22.]]);
    let plate = path(&[[0., 0.], [60., 0.], [60., 40.], [0., 40.]]);
    let island = path(&[[14., 14.], [20., 14.], [20., 18.], [14., 18.]]);
    for hole in [hole.clone(), hole.reversed().0] {
        let both = [plate.clone(), hole];
        check("hole", &both, 2.0, Cut::Inside, Relief::Dogbone, 0.0);
        let out = check("hole", &both, 2.0, Cut::Outside, Relief::Dogbone, 0.0);
        assert!(
            arcs(&out[0]).is_empty(),
            "the plate has no corner for a cutter round it"
        );
        let three = [both[0].clone(), both[1].clone(), island.clone()];
        check("island", &three, 1.0, Cut::Inside, Relief::TBone, 0.0);
    }
}

#[test]
fn shapes_or_reliefs_that_meet_are_left_to_the_area() {
    let none = |of: &[Contour], dia: f64| {
        let of: Vec<LoopData> = of.iter().cloned().map(curve).collect();
        let refs: Vec<&LoopData> = of.iter().collect();
        reliefs(&refs, dia, Cut::Inside, Relief::Dogbone, 0.0).is_none()
    };
    let at = |x: f64| {
        let m = Affine {
            e: x,
            ..Affine::IDENTITY
        };
        square().transformed(&m, 0.001).expect("moved").0.contour
    };
    assert!(none(&[square(), at(20.0)], 3.0), "they overlap");
    assert!(none(&[square(), at(40.0)], 3.0), "they share a side");
    assert!(none(&[square(), at(40.5)], 6.0), "the reliefs meet");
    assert!(!none(&[square(), at(44.0)], 6.0), "they do not");
}

/// A plate from `at` whose sides, as far as `bowed` says, rise by `bow` (mm) over their chord: outwards, or inwards when negative.
fn plate(
    at: f64,
    [w, h]: [f64; 2],
    bow: impl Fn(f64) -> f64,
    bowed: impl Fn(usize) -> bool,
) -> Contour {
    let p = [[at, at], [at + w, at], [at + w, at + h], [at, at + h]];
    let c = (0..4).fold(Contour::new(p[0]), |c, k| {
        let (to, long) = (p[(k + 1) % 4], if k % 2 == 0 { w } else { h });
        match bowed(k) {
            true => c.arc(to, 2.0 * bow(long) / long),
            false => c.line(to),
        }
    });
    c.close().expect("closed")
}

/// Whether a cutter of diameter `dia` that stays on its side of `made`, the one where `open` is, gets to `corner`, but for `short` (mm).
fn reached(made: &[LoopData], corner: Pt, dia: f64, short: f64, open: impl Fn(Pt) -> bool) -> bool {
    (0..360).any(|k| {
        let (sin, cos) = (f64::from(k)).to_radians().sin_cos();
        let at = [corner[0] + dia / 2.0 * cos, corner[1] + dia / 2.0 * sin];
        let clear = |l: &LoopData| dist_to_loop(l, at) >= dia / 2.0 - short;
        open(at) && made.iter().all(clear)
    })
}

/// Walls that are nearly straight, as of a plate that is bowed a little: arcs of 1 to 249 m (a wider one is out of the range of a curve).
#[test]
fn a_cutter_gets_into_every_corner_of_a_plate_with_slightly_bowed_sides() {
    let bows = [0.1, 0.2, 0.3, 0.5, 0.8, 1.0, 1.5, 2.0, 3.0].map(|b| (b, 0.0));
    let radii = [1.0, 3.0, 10.0, 30.0, 100.0, 180.0, 249.0].map(|m| (0.0, m * 1e3));
    let sides: [fn(usize) -> bool; 3] = [|k| k == 0, |k| k % 2 == 0, |_| true];
    let (mut all, mut curves) = (0, 0);
    for size in [
        [200.0, 150.0],
        [120.0, 80.0],
        [300.0, 200.0],
        [100.0, 100.0],
    ] {
        for (bow, radius) in bows.into_iter().chain(radii) {
            for (bowed, way) in sides.iter().flat_map(|s| [(s, 1.0), (s, -1.0)]) {
                let rise = |long: f64| match radius > 0.0 {
                    true => way * long * long / 8.0 / radius,
                    false => way * bow,
                };
                let c = plate(10.0, size, rise, bowed);
                let corners: Vec<Pt> = (0..4).filter_map(|k| c.node(k)).collect();
                let round = plate(-20.0, size.map(|l| l + 60.0), |_| 0.0, |_| false);
                let was = curve(c.clone());
                for (cut, of) in [
                    (Cut::Inside, vec![was.clone()]),
                    (Cut::Outside, vec![curve(round), was.clone()]),
                ] {
                    let refs: Vec<&LoopData> = of.iter().collect();
                    for (dia, style) in [3.175, 6.0]
                        .into_iter()
                        .flat_map(|d| [(d, Relief::Dogbone), (d, Relief::TBone)])
                    {
                        let what = format!("{size:?} {bow} {radius} {way} {dia} {cut:?} {style:?}");
                        let (area, n) = reliefs_with_undercut(&refs, dia, cut, None, style, 0.0)
                            .unwrap_or_else(|| panic!("{what}"));
                        let (made, k) = match reliefs(&refs, dia, cut, style, 0.0) {
                            Some((made, k)) => {
                                curves += 1;
                                let made = made.into_iter().zip(&of);
                                (
                                    made.map(|(m, l)| m.unwrap_or_else(|| l.clone())).collect(),
                                    k,
                                )
                            }
                            None => (area.clone(), n),
                        };
                        all += 1;
                        assert_eq!([k, n], [4, 4], "{what}");
                        for (k, p) in corners.iter().enumerate() {
                            // (a T-bone is made for a square corner: in one of 80 degrees it stops some hundredths before it)
                            let half = c.corner_angle(k).expect("a corner") / 2.0;
                            let off = (1.0 / half.tan() - 1.0).hypot(1.0) * dia / 2.0;
                            let short = match style {
                                Relief::TBone => (off - dia / 2.0 - HAIR_MM).max(0.0) + 0.03,
                                Relief::Dogbone => 0.03,
                            };
                            for made in [&made, &area] {
                                let open = |q: Pt| {
                                    let round = made.iter().filter(|l| shapes::point_in_loop(l, q));
                                    (round.count() % 2 == 1) == (cut == Cut::Inside)
                                        && dist(q, *p) < dia
                                };
                                assert!(reached(made, *p, dia, short, open), "{what}: {p:?}");
                            }
                        }
                        // (a T-bone goes into the longer wall, and the area takes a chord of a bowed one for the wall)
                        if style == Relief::Dogbone {
                            assert!(off(&made, &area) < 0.1, "{what}: {}", off(&made, &area));
                        }
                    }
                }
            }
        }
    }
    assert_eq!((curves, all), (3072, 3072), "on true arcs");
}

/// Random outlines of lines and arcs, from a corner that is hardly one to reliefs that are wider than the side they are on. What the
/// area gives is the measure; only where two reliefs overlap is it not, as it leaves out what both of them take.
#[test]
fn random_outlines_get_the_reliefs_of_the_area() {
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move |from: f64, to: f64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        from + (to - from) * (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let (mut exact, mut left, mut less) = (0, 0, 0);
    for k in 0..3000 {
        let n = next(3.0, 10.0) as usize;
        let size = [0.5, 4.0, 30.0, 400.0][k % 4];
        let turn = next(0.0, 6.0);
        let p: Vec<Pt> = (0..n)
            .map(|i| {
                let a = turn + (i as f64 + next(-0.35, 0.35)) / n as f64 * std::f64::consts::TAU;
                let r = size * next(0.2, 1.0);
                [100.0 + r * a.cos(), 50.0 + r * a.sin()]
            })
            .collect();
        let mut c = Contour::new(p[0]);
        for i in 1..=n {
            let to = p[i % n];
            c = match next(0.0, 1.0) {
                // nearly straight: of 1 to 220 m
                k if k < 0.2 => {
                    let radius = 10f64.powf(next(3.0, 5.35)) * (k - 0.1).signum();
                    c.arc(to, dist(p[i - 1], to) / 4.0 / radius)
                }
                k if k < 0.5 => c.arc(to, next(0.05, 0.3)),
                _ => c.line(to),
            };
        }
        let Ok(c) = c.close() else { continue };
        let c = if next(0.0, 1.0) < 0.5 {
            c.reversed().0
        } else {
            c
        };
        let dia = size * next(0.02, 0.8);
        let cut = [Cut::Inside, Cut::Outside][k / 4 % 2];
        let style = [Relief::Dogbone, Relief::TBone][k / 8 % 2];
        let undercut = [0.0, 0.05 * dia][k / 16 % 2];
        let l = curve(c.clone());
        let Some((made, n)) = reliefs(&[&l], dia, cut, style, undercut) else {
            left += 1;
            continue;
        };
        let [Some(made)] = &made[..] else {
            assert_eq!(n, 0);
            continue;
        };
        let what = format!("{k}: {dia} {cut:?} {style:?} {undercut} {c:?}");
        let turns = c.signed_area() > 0.0;
        let all = slots(&c, turns, dia / 2.0, cut, style, undercut);
        // (nothing is left to cut for one that another has cut already, or that stops short of walls that bend away)
        assert!(n <= all.len(), "{what}");
        less += usize::from(n < all.len());
        let m = made.native().expect("a curve").contour();
        assert_eq!(m.signed_area() > 0.0, turns, "{what}");
        // every relief is open to the cutter: what is in the middle of it is on its side of the outline
        for s in &all {
            for t in [0.0, 0.5, 1.0] {
                let p = [
                    s.from[0] + t * (s.to[0] - s.from[0]),
                    s.from[1] + t * (s.to[1] - s.from[1]),
                ];
                assert_eq!(shapes::point_in_loop(made, p), cut == Cut::Inside, "{what}");
                assert!(dist_to_loop(made, p) > s.radius - 0.01, "{what}");
            }
        }
        let meets = |a: &Slot, b: &Slot| {
            (0..=20).any(|i| {
                (0..=20).any(|j| {
                    let at = |s: &Slot, t: f64| {
                        [
                            s.from[0] + t * (s.to[0] - s.from[0]),
                            s.from[1] + t * (s.to[1] - s.from[1]),
                        ]
                    };
                    dist(at(a, f64::from(i) / 20.0), at(b, f64::from(j) / 20.0))
                        < a.radius + b.radius + 0.01
                })
            })
        };
        if (0..all.len()).any(|i| (0..i).any(|j| meets(&all[i], &all[j]))) {
            continue;
        }
        let straight = c.segs.iter().all(|s| matches!(s, Seg::Line { .. }));
        if style == Relief::TBone && !straight {
            // (the area takes the first chord of a bowed wall for its length, so it may cut into the other wall)
            continue;
        }
        let (area, count) =
            reliefs_with_undercut(&[&l], dia, cut, None, style, undercut).unwrap_or_default();
        if count != n {
            // (the area measures an angle and a wall on the chords of a bowed one)
            assert!(!straight, "{what}: {count} not {n}");
            continue;
        }
        exact += 1;
        let gap = off(std::slice::from_ref(made), &area);
        let most = 0.03 + 0.03 * dia;
        assert!(gap < most, "{what}: {gap}");
    }
    assert!(
        exact > 500 && left < 300 && less < 30,
        "{exact} looked at, {left} left to the area, {less} with less reliefs"
    );
}

/// What the edit says of each part of the outline is true: a place that stays lies where it lay, what lay before another one still does,
/// and the way back leads to where it came from. In both directions of the outline.
#[test]
fn the_way_from_an_outline_to_its_reliefs_is_known() {
    for (c, cut) in [
        (square(), Cut::Inside),
        (notched(), Cut::Inside),
        (notched(), Cut::Outside),
        (bowed(), Cut::Inside),
    ] {
        let l = curve(c.clone());
        let (made, n) = reliefs(&[&l], 3.0, cut, Relief::Dogbone, 0.0).expect("true arcs");
        let m = made[0].as_ref().and_then(LoopData::native).expect("made");
        let route = m.route().expect("is said");
        let back = route.turned(m.contour());
        for (r, m) in [
            (route, m.contour().clone()),
            (&back, m.contour().reversed().0),
        ] {
            let c = &r.source;
            let (on, home) = (r.knots.way([c, &m], false), r.knots.way([c, &m], true));
            let (mut last, mut falls, mut still) = (None, 0, 0);
            let steps = 400 * c.segs.len();
            for k in 0..steps {
                let (seg, t) = (k / 400, (k % 400) as f64 / 400.0);
                let (at, gone) = on.place(crate::curve::Along { seg, t });
                let (again, _) = home.place(at);
                let (p, q) = (c.eval(seg, t), m.eval(at.seg, at.t));
                let (p, q) = (p.expect("there"), q.expect("there"));
                let r = c.eval(again.seg, again.t).expect("there");
                assert!(!gone && dist(p, r) < 1e-6, "{seg} {t}: {p:?} {r:?}");
                let on = at.seg as f64 + at.t;
                falls += usize::from(last.is_some_and(|l| on < l));
                last = Some(on);
                // (a relief reaches less than three times the radius along a side)
                let corner = |n: usize| c.node(n).is_some_and(|n| dist(n, p) < 4.5);
                if !(0..c.node_count()).any(corner) {
                    still += 1;
                    assert!(dist(p, q) < 1e-6, "{seg} {t}: {p:?} {q:?}");
                }
            }
            assert!(falls <= 1 && n > 2 && still > steps / 3, "{falls} {still}");
        }
    }
}

/// What an edit says of an outline holds for it in a group too, which is moved, turned and mirrored: a place in a relief goes to the
/// nearest of that relief, and none goes on to another part.
#[test]
fn the_way_to_a_relief_goes_along_when_the_outline_is_moved() {
    let moved = Affine {
        a: 0.6,
        b: 0.8,
        c: 0.8,
        d: -0.6,
        e: 300.0,
        f: -120.0,
    };
    for m in [Affine::IDENTITY, moved] {
        let mut l = curve(notched());
        let (made, _) = reliefs(&[&l], 3.0, Cut::Inside, Relief::Dogbone, 0.0).expect("true arcs");
        let mut made = made[0].clone().expect("made");
        assert!(l.transform_native(&m, true) && made.transform_native(&m, true));
        let c = l.native().expect("a curve").contour().clone();
        for seg in 0..c.segs.len() {
            for at in [0.01, 0.04, 0.5, 0.98] {
                let place = crate::model::Place::new(c.numbers().at(seg), at);
                let now = places::follow(&l, &made, place);
                let on = |l, place| places::point_at(l, &place).expect("there").0;
                let places::Now::At(now) = now else {
                    panic!("{seg} {at}: {now:?}");
                };
                let (p, q) = (on(&l, place), on(&made, now));
                let off = dist_to_loop(&made, p);
                assert!(dist(p, q) < off + 0.02, "{seg} {at}: {p:?} {q:?} {off}");
            }
        }
    }
}
