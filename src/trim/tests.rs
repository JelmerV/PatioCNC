use super::*;
use crate::curve::{dist, Contour, Seg};
use crate::shapes::{new_ellipse, new_poly, new_rect};

mod flat;

fn line(a: P, b: P) -> LoopData {
    new_poly(&[a, b], false, None).unwrap()
}

fn curve(c: Contour) -> LoopData {
    let mut l = LoopData::default();
    l.set_native(c, None).unwrap();
    l
}

fn circle(c: P, r: f64) -> LoopData {
    curve(Contour::circle_of(c, r).unwrap())
}

fn plan(loops: &[LoopData], own: usize, at: P) -> Result<TrimPlan, NoTrim> {
    plan_trim(&loops[own], loops, own, at)
}

/// The start and end of each piece.
fn ends(p: &TrimPlan) -> Vec<[P; 2]> {
    let c = p.pieces.iter().map(|l| l.native().unwrap().contour());
    c.map(|c| [c.start, c.end()]).collect()
}

fn length(l: &LoopData) -> f64 {
    l.outline().unwrap().length(1e-9).unwrap()
}

fn near(a: P, b: P) -> bool {
    dist(a, b) < 1e-9
}

#[test]
fn trimming_the_middle_of_a_line_splits_it() {
    let loops = [
        line([0.0, 0.0], [100.0, 0.0]),
        line([30.0, -10.0], [30.0, 10.0]),
        line([70.0, -10.0], [70.0, 10.0]),
    ];
    let p = plan(&loops, 0, [50.0, 0.0]).unwrap();
    assert!(near(p.remove[0], [30.0, 0.0]) && near(p.remove[1], [70.0, 0.0]));
    let [[a, b], [c, d]] = ends(&p)[..] else {
        panic!("two pieces")
    };
    assert_eq!((a, d), ([0.0, 0.0], [100.0, 0.0]));
    assert_eq!((b, c), (p.remove[0], p.remove[1]));
}

#[test]
fn trimming_an_end_keeps_the_rest() {
    let loops = [
        line([0.0, 0.0], [100.0, 0.0]),
        line([30.0, -10.0], [30.0, 10.0]),
    ];
    let p = plan(&loops, 0, [10.0, 0.0]).unwrap();
    assert_eq!(ends(&p), [[[30.0, 0.0], [100.0, 0.0]]]);
    // the click can lie past the ends
    assert_eq!(ends(&plan(&loops, 0, [-5.0, 0.0]).unwrap()), ends(&p));
    let p = plan(&loops, 0, [105.0, 0.0]).unwrap();
    assert_eq!(ends(&p), [[[0.0, 0.0], [30.0, 0.0]]]);
    // nothing crosses a lone line
    let none = plan(&loops[..1], 0, [10.0, 0.0]);
    assert_eq!(none.unwrap_err(), NoTrim::Nothing);
}

#[test]
fn trimming_a_closed_shape_opens_it() {
    // (drawn as a rectangle in an older project)
    let mut loops = vec![
        new_rect([0.0, 0.0], [100.0, 50.0], 0.0, None),
        line([30.0, -10.0], [30.0, 60.0]),
        line([70.0, -10.0], [70.0, 60.0]),
    ];
    let p = plan(&loops, 0, [50.0, 0.0]).unwrap();
    assert!((length(&p.pieces[0]) - 260.0).abs() < 1e-9);
    let [[a, b]] = ends(&p)[..] else {
        panic!("one piece")
    };
    assert!(a[1] == 0.0 && b[1] == 0.0 && (a[0] - b[0]).abs() == 40.0);
    // over the start of the outline
    let p = plan(&loops, 0, [0.0, 10.0]).unwrap();
    assert!((length(&p.pieces[0]) - 190.0).abs() < 1e-9);
    // one crossing cannot trim a closed shape
    loops.truncate(1);
    loops.push(line([30.0, -10.0], [30.0, 25.0]));
    assert!(plan(&loops, 0, [50.0, 0.0]).is_err());
}

#[test]
fn extending_runs_to_the_next_shape() {
    let loops = vec![
        line([0.0, 0.0], [40.0, 0.0]),
        line([100.0, -20.0], [100.0, 20.0]),
        line([60.0, 5.0], [60.0, 20.0]),
    ];
    let plan = plan_extend(&loops, 0, [38.0, 1.0]).unwrap();
    assert!(
        (plan.to[0] - 100.0).abs() < 1e-6 && plan.to[1].abs() < 1e-6,
        "{:?}",
        plan.to
    ); // the line at x=60 does not reach y=0
    let r = extended_shape(&loops[0], &plan);
    assert_eq!(pts(&r), vec![[0.0, 0.0], [100.0, 0.0]]);
    // the other end runs the other way and finds nothing
    assert!(plan_extend(&loops, 0, [1.0, 0.0]).is_none());
    // closed shapes do not extend
    let closed = [new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None)];
    assert!(plan_extend(&closed, 0, [0.0, 0.0]).is_none());
}

#[test]
fn a_shape_crossing_itself_can_be_trimmed() {
    // a loop-the-loop: the path crosses itself at (50, 0)
    let points = [
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 50.0],
        [50.0, 50.0],
        [50.0, -20.0],
    ];
    let loops = [new_poly(&points, false, None).unwrap()];
    // the click is on the loop; it goes away leaving the two tails
    let p = plan(&loops, 0, [100.0, 25.0]).unwrap();
    let parts = [[[0.0, 0.0], [50.0, 0.0]], [[50.0, 0.0], [50.0, -20.0]]];
    assert_eq!(ends(&p), parts);
    // one cubic with a loop in it
    let c = Contour::new([0.0, 0.0]).cubic([120.0, 80.0], [-60.0, 80.0], [60.0, 0.0]);
    let loops = [curve(c.clone())];
    let p = plan(&loops, 0, c.eval(0, 0.5).unwrap()).unwrap();
    let [[a, x], [y, b]] = ends(&p)[..] else {
        panic!("two tails")
    };
    assert!(a == c.start && b == c.end() && near(x, y));
}

/// The ends of the pieces lie on both curves, the pieces are parts of the curve, and with the stretch in red they are all of it.
#[test]
fn a_curve_is_cut_exactly() {
    let slot = Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .unwrap();
    let wave = Contour::new([-15.0, 5.0]).cubic([10.0, 40.0], [20.0, -30.0], [60.0, 17.0]);
    let round = Contour::circle_of([20.0, 10.0], 17.0).unwrap();
    let all = [slot, wave, round];
    for (i, j) in (0..3).flat_map(|i| (0..3).map(move |j| (i, j))) {
        if i == j {
            continue;
        }
        let (c, o) = (&all[i], &all[j]);
        for c in [c.clone(), c.reversed().0] {
            let loops = [curve(c.clone()), curve(o.clone())];
            for k in 0..40 {
                let k = f64::from(k) * c.segs.len() as f64 / 40.0;
                let click = c.eval(k.floor() as usize, k.fract()).unwrap();
                let p = plan(&loops, 0, click).unwrap();
                let off = |c: &Contour, p: P| c.nearest(p).unwrap().dist;
                for e in ends(&p).into_iter().flatten() {
                    let own = !c.closed && (e == c.start || e == c.end());
                    assert!(off(&c, e) < 1e-9 && (own || off(o, e) < 1e-9), "{e:?}");
                }
                let kept: f64 = p.pieces.iter().map(length).sum();
                let red: f64 = p.remove.windows(2).map(|w| dist(w[0], w[1])).sum();
                let all = c.length(1e-9).unwrap();
                assert!((kept + red - all).abs() < 0.02, "{kept} + {red}, {all}");
                let on_red = |q: P| {
                    let close = |w: &[P]| {
                        let l = line(w[0], w[1]);
                        crate::shapes::dist_to_loop(&l, q) < 0.01
                    };
                    p.remove.windows(2).any(close)
                };
                assert!(on_red(click));
                let off_kept = |l: &LoopData| off(l.native().unwrap().contour(), click);
                assert!(p.pieces.iter().all(|l| off_kept(l) > -1.0));
            }
        }
    }
}

/// Where two shapes only touch they can be cut: a slot is made of two circles and the lines along them.
#[test]
fn a_shape_is_cut_where_another_touches_it() {
    let loops = [
        circle([0.0, 0.0], 10.0),
        line([0.0, 10.0], [50.0, 10.0]),
        line([0.0, -10.0], [50.0, -10.0]),
    ];
    let p = plan(&loops, 0, [10.0, 0.0]).unwrap();
    let c = p.pieces[0].native().unwrap().contour();
    assert!(near([c.start[0].abs(), c.start[1].abs()], [0.0, 10.0]));
    assert!((length(&p.pieces[0]) - 10.0 * std::f64::consts::PI).abs() < 1e-9);
    assert!(c.segs.iter().all(|s| matches!(s, Seg::Arc { .. })));
}

/// A stretch that two outlines share is one: it goes as a whole, whatever nodes either has on it.
#[test]
fn a_shared_stretch_goes_as_a_whole() {
    let points = [
        [20.0, 0.0],
        [30.0, 0.0],
        [45.0, 0.0],
        [60.0, 0.0],
        [60.0, -30.0],
        [20.0, -30.0],
    ];
    let back: Vec<P> = points.iter().rev().copied().collect();
    for under in [&points[..], &back] {
        let loops = [
            new_poly(
                &[[0.0, 0.0], [40.0, 0.0], [100.0, 0.0], [100.0, 50.0]],
                false,
                None,
            )
            .unwrap(),
            new_poly(under, true, None).unwrap(),
        ];
        let p = plan(&loops, 0, [41.0, 0.0]).unwrap();
        let [[_, a], [b, _]] = ends(&p)[..] else {
            panic!("two pieces")
        };
        assert_eq!((a, b), ([20.0, 0.0], [60.0, 0.0]));
    }
    // the same outline drawn twice crosses nowhere
    let twice = [circle([0.0, 0.0], 10.0), circle([0.0, 0.0], 10.0)];
    assert_eq!(plan(&twice, 0, [10.0, 0.0]).unwrap_err(), NoTrim::Nothing);
}

/// An end that Extend ran on to the points of a curve, or that is rounded to the grid, lies a few micrometres beside it.
#[test]
fn an_end_just_beside_a_curve_still_meets_it() {
    for d in [-0.004, 0.0, 0.004] {
        let (r, y) = (20.0f64, 7.0f64);
        let x = (r * r - y * y).sqrt() + d;
        let loops = [
            circle([0.0, 0.0], r),
            curve(Contour::new([60.0, y]).line([x, y])),
            curve(Contour::new([60.0, -y]).line([x, -y])),
        ];
        let p = plan(&loops, 0, [r, 0.0]).unwrap();
        let [[a, b]] = ends(&p)[..] else {
            panic!("one piece")
        };
        for e in [a, b] {
            assert!((e[0].hypot(e[1]) - r).abs() < 1e-9);
            assert!(dist([e[0], e[1].abs()], [x, y]) < 0.01);
        }
        // the line ends there: all of it goes, without a crumb
        let p = plan(&loops, 1, [40.0, y]).unwrap();
        assert!(p.pieces.is_empty());
        assert_eq!((p.remove[0], p.remove.last()), ([60.0, y], Some(&[x, y])));
    }
    // farther off it does not meet
    let loops = [
        circle([0.0, 0.0], 20.0),
        curve(Contour::new([60.0, 0.0]).line([20.02, 0.0])),
    ];
    assert!(plan(&loops, 1, [40.0, 0.0]).is_err());
}

/// A cut at a node, and one just beside it, leave no segment that is none.
#[test]
fn a_cut_at_a_node_makes_no_other() {
    for d in [0.0, 1e-10, 1e-7, 5e-7, 2e-6, 1e-4] {
        for (r, d) in [(10.0, d), (10.0, -d), (300_000.0, d), (300_000.0, -d)] {
            let c = Contour::circle_of([0.0, 0.0], r).unwrap();
            let node = c.start;
            let wall = |y: f64| Contour::new([node[0] * 0.5, y]).line([node[0] * 1.5, y]);
            let loops = [curve(c.clone()), curve(wall(d)), curve(wall(r * 0.5))];
            for click in [[node[0], r * 0.2], [-node[0], 0.0]] {
                let p = plan(&loops, 0, click).unwrap();
                let k = p.pieces[0].native().unwrap().contour();
                k.validate().unwrap();
                for e in [k.start, k.end()] {
                    let off = (e[1] - d).abs().min((e[1] - r * 0.5).abs());
                    assert!(off <= 1e-6, "{r} {d}: {off}");
                }
            }
        }
    }
}

/// A rounded rectangle and a circle of an older project become the curves they were drawn as; a fillet and a finger joint that can still
/// be changed are ordinary outlines then.
#[test]
fn an_older_shape_becomes_a_curve() {
    let wall = line([20.0, -10.0], [20.5, 100.0]);
    for l in [
        new_rect([0.0, 0.0], [60.0, 50.0], 8.0, None),
        new_ellipse([0.0, 0.0], [50.0, 50.0], None),
    ] {
        let p = plan(&[l, wall.clone()], 0, [0.0, 25.0]).unwrap();
        let c = p.pieces[0].native().unwrap().contour();
        assert!(c.segs.len() < 9 && c.segs.iter().any(|s| matches!(s, Seg::Arc { .. })));
        assert_eq!(p.pieces[0].rc, None);
    }
    let l = new_rect([0.0, 0.0], [60.0, 50.0], 0.0, None);
    let kind = crate::shapes::CornerKind::Fillet;
    let l = crate::shapes::round_corners(&l, kind, 5.0).unwrap().0;
    assert!(l.fillet().is_some());
    let p = plan(&[l, wall], 0, [0.0, 25.0]).unwrap();
    assert!(p.pieces[0].is_native() && p.pieces[0].fillet().is_none());
}

/// The last or the first stretch of an open shape can be too short to click on: the one beside it goes, never the one at the other end.
#[test]
fn a_click_near_a_crumb_at_an_end_takes_the_stretch_beside_it() {
    for crumb in [0.0, 0.003, 0.0099, 0.02] {
        for turned in [false, true] {
            let x = |v: f64| if turned { 100.0 - v } else { v };
            let mut loops = vec![line([x(0.0), 0.0], [x(100.0 + crumb), 0.0])];
            loops[0] = curve(Contour::new([x(0.0), 0.0]).line([x(100.0 + crumb), 0.0]));
            let across = |v: f64| line([x(v), -10.0], [x(v), 10.0]);
            loops.extend([30.0, 60.0, 100.0].map(across));
            for back in [false, true] {
                if back {
                    let c = loops[0].native().unwrap().contour().reversed().0;
                    loops[0] = curve(c);
                }
                let p = plan(&loops, 0, [x(100.0 + crumb + 0.5), 0.0]).unwrap();
                let gone: f64 = p.remove.windows(2).map(|w| dist(w[0], w[1])).sum();
                let want = if crumb > MEET_MM { crumb } else { 40.0 + crumb };
                assert!(
                    (gone - want).abs() < 0.002,
                    "{crumb} {turned} {back}: {gone}"
                );
                assert!(p.remove.iter().all(|q| (q[0] - x(100.0)).abs() < 40.1));
            }
        }
    }
}

/// Two lines that were joined with a gap too small to see: the bridge crosses the path, and that is no place to cut it at.
#[test]
fn a_joint_with_a_gap_in_it_is_no_cut() {
    for gap in [1e-4, 0.002, 0.007] {
        let c = Contour::new([0.0, 0.0])
            .line([50.0, 0.0])
            .line([50.0 - gap, -gap])
            .line([50.0 - gap, 40.0]);
        for c in [c.reversed().0, c] {
            let loops = [
                curve(c),
                line([20.0, -10.0], [20.0, 10.0]),
                line([40.0, 30.0], [60.0, 30.0]),
            ];
            let p = plan(&loops, 0, [45.0, 0.0]).unwrap();
            let gone: f64 = p.remove.windows(2).map(|w| dist(w[0], w[1])).sum();
            assert!(
                (gone - 60.0).abs() < 0.03 && p.pieces.len() == 2,
                "{gap}: {gone}"
            );
        }
    }
}
