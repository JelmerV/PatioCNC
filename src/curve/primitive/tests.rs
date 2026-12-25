use super::*;
use crate::curve::{SnapKind, Transformed};

pub(crate) struct Rng(pub u64);
impl Rng {
    pub fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    fn below(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize
    }
}

fn any(r: &mut Rng) -> Primitive {
    let a = [r.between(-200.0, 200.0), r.between(-200.0, 200.0)];
    let b = [a[0] + r.between(0.5, 90.0), a[1] + r.between(0.5, 90.0)];
    match r.below(5) {
        0 => Primitive::rect(a, b, 0.0),
        1 => Primitive::rect(a, b, r.between(0.0, 60.0)),
        2 => Primitive::ellipse(a, b),
        k => Primitive::polygon(
            a,
            r.between(1.0, 80.0),
            r.between(-7.0, 7.0),
            3 + r.below(12) as u32,
            (k == 3).then(|| r.between(0.1, 0.9)),
        ),
    }
    .expect("a primitive")
}

fn built(p: &Primitive) -> Contour {
    p.build().expect("builds").0
}

/// The largest distance between the nodes and handles of two contours with the same segments.
fn apart(a: &Contour, b: &Contour) -> f64 {
    assert_eq!((a.closed, a.segs.len()), (b.closed, b.segs.len()));
    let mut d = dist(a.start, b.start);
    for (s, t) in a.segs.iter().zip(&b.segs) {
        d = d.max(match (s, t) {
            (Seg::Line { to }, Seg::Line { to: q }) => dist(*to, *q),
            (Seg::Arc { to, bulge }, Seg::Arc { to: q, bulge: b }) => {
                dist(*to, *q).max((bulge - b).abs())
            }
            (
                Seg::Cubic { c1, c2, to },
                Seg::Cubic {
                    c1: q1,
                    c2: q2,
                    to: q,
                },
            ) => dist(*c1, *q1).max(dist(*c2, *q2)).max(dist(*to, *q)),
            _ => panic!("another kind of segment: {s:?} {t:?}"),
        });
    }
    d
}

fn transformed(c: &Contour, m: &Affine) -> Contour {
    let Transformed { contour, .. } = c.transformed(m, 1e-3).expect("maps").0;
    contour
}

#[test]
fn a_rectangle_is_lines_and_quarter_arcs_from_the_corner_the_tool_starts_at() {
    let p = Primitive::rect([30.0, 25.0], [10.0, 5.0], 0.0).unwrap();
    let c = built(&p);
    assert_eq!(c.start, [10.0, 5.0]);
    let to: Vec<Pt> = c.segs.iter().map(Seg::to).collect();
    assert_eq!(to, [[30.0, 5.0], [30.0, 25.0], [10.0, 25.0], [10.0, 5.0]]);

    let p = Primitive::rect([0.0, 0.0], [40.0, 20.0], 4.0).unwrap();
    let c = built(&p);
    assert_eq!((c.start, c.segs.len()), ([36.0, 0.0], 8));
    let area = 40.0 * 20.0 - (4.0 - PI) * 16.0;
    assert!((c.signed_area() - area).abs() < 1e-9);

    // round ends leave no side to be drawn, and a radius that is too large is held to them
    for r in [10.0, 10.0 - 1e-9, 70.0] {
        let p = Primitive::rect([0.0, 0.0], [40.0, 20.0], r).unwrap();
        assert_eq!((p.radius(), built(&p).segs.len()), (Some(10.0), 6));
    }
    let round = Primitive::rect([0.0, 0.0], [20.0, 20.0], 10.0).unwrap();
    assert_eq!(built(&round).segs.len(), 4);
}

#[test]
fn an_ellipse_lies_within_its_bound_and_one_with_equal_axes_is_the_circle() {
    for (w, h) in [
        (80.0, 30.0),
        (3.0, 500.0),
        (9000.0, 1.0),
        (999_000.0, 5.0),
        (0.001, 0.002),
    ] {
        let p = Primitive::ellipse([-w / 2.0, -h / 2.0], [w / 2.0, h / 2.0]).unwrap();
        let (c, ce) = p.build().unwrap();
        let ce = ce.expect("an ellipse is approximated");
        assert!(ce <= ELLIPSE_TOL_MM);
        let mut most = 0.0f64;
        for i in 0..c.segs.len() {
            for t in 0..=40 {
                let q = c.eval(i, f64::from(t) / 40.0).unwrap();
                let u = [q[0] / (w / 2.0), q[1] / (h / 2.0)];
                // the distance of the unit circle, stretched by the longer half axis, is at least the real one
                most = most.max((u[0].hypot(u[1]) - 1.0).abs() * w.max(h) / 2.0);
            }
        }
        assert!(most <= ce * 1.0001 + 1e-9, "{w} by {h}: {most} over {ce}");
    }
    let p = Primitive::ellipse([5.0, 5.0], [25.0, 25.0]).unwrap();
    let (c, ce) = p.build().unwrap();
    assert_eq!(ce, None);
    assert_eq!(c, Contour::circle_of([15.0, 15.0], 10.0).unwrap());
}

#[test]
fn the_nodes_after_a_transform_are_the_images_of_the_old_ones() {
    let mut r = Rng(0x5eed_0001);
    for i in 0..4000 {
        let p = any(&mut r);
        let c = built(&p);
        let (s, k) = r.between(-3.2, 3.2).sin_cos();
        let e = [r.between(-99.0, 99.0), r.between(-99.0, 99.0)];
        let g = r.between(0.3, 3.0);
        let mirror = r.below(2) == 0;
        let m = if mirror {
            Affine {
                a: g * k,
                b: g * s,
                c: g * s,
                d: -g * k,
                e: e[0],
                f: e[1],
            }
        } else {
            Affine {
                a: g * k,
                b: g * s,
                c: -g * s,
                d: g * k,
                e: e[0],
                f: e[1],
            }
        };
        let keep = r.below(2) == 0;
        let mut p2 = p.transformed(&m, keep).expect("an even map keeps it");
        let mut c2 = transformed(&c, &m);
        if keep && mirror {
            c2 = c2.reversed().0;
        }
        // an even scale can ask an ellipse for more or fewer pieces: its nodes then are others on the same curve
        let c1 = built(&p2);
        if c1.segs.len() == c2.segs.len() {
            assert!(apart(&c1, &c2) < 1e-9, "case {i}: {p:?}");
        } else {
            assert_eq!(p.form(), Form::Ellipse, "case {i}");
            assert!(dist(c1.start, c2.start) < 1e-9, "case {i}");
        }
        // and once more, now from a turned, mirrored or reversed one; a quarter turn is exact
        for _ in 0..4 {
            let q = Affine {
                a: 0.0,
                b: 1.0,
                c: -1.0,
                d: 0.0,
                e: 0.0,
                f: 0.0,
            };
            p2 = p2.transformed(&q, keep).expect("a quarter turn");
        }
        assert!(apart(&built(&p2), &c1) < 1e-9, "case {i}");
        assert!(p2.matches(&built(&p2), p2.build().unwrap().1));
        assert!(
            (p2.turned_round().turned_round() == p2)
                && apart(&built(&p2.turned_round()), &built(&p2).reversed().0) < 1e-12,
        );
    }
}

#[test]
fn an_uneven_scale_along_its_own_axes_rebuilds_and_one_across_them_does_not() {
    let wide = |x: f64, y: f64| Affine {
        a: x,
        b: 0.0,
        c: 0.0,
        d: y,
        e: 3.0,
        f: -2.0,
    };
    // the radius stays when one side is stretched or squeezed, and follows as far as both sides do
    let p = Primitive::rect([0.0, 0.0], [40.0, 20.0], 4.0).unwrap();
    let radius = |x, y| p.transformed(&wide(x, y), false).unwrap().radius();
    assert_eq!(radius(2.0, 1.0), Some(4.0));
    assert_eq!(radius(0.5, 1.0), Some(4.0));
    assert_eq!(radius(2.0, 3.0), Some(8.0));
    assert_eq!(radius(0.5, 0.75), Some(3.0));
    assert_eq!(radius(0.5, 3.0), Some(4.0));
    // half the shorter side is all there is
    assert_eq!(radius(0.1, 1.0), Some(2.0));

    let quarter = Affine {
        a: 0.0,
        b: 1.0,
        c: -1.0,
        d: 0.0,
        e: 0.0,
        f: 0.0,
    };
    let q = p.transformed(&quarter, false).unwrap();
    let q = q.transformed(&wide(2.0, 1.0), false).unwrap();
    assert_eq!((q.extent(), q.radius()), ([40.0, 40.0], Some(4.0)));

    // the axes of a turned one are no longer square after it
    let tilt = Affine {
        a: 0.8,
        b: 0.6,
        c: -0.6,
        d: 0.8,
        e: 0.0,
        f: 0.0,
    };
    let q = p.transformed(&tilt, false).unwrap();
    assert!(q.transformed(&wide(2.0, 1.0), false).is_none());
    assert!(q.transformed(&wide(2.0, 2.0), false).is_some());

    // an ellipse has the bound of one build however often it was resized
    let mut e = Primitive::ellipse([0.0, 0.0], [40.0, 20.0]).unwrap();
    for k in 0..10 {
        let x = if k % 2 == 0 { 1.7 } else { 0.6 };
        e = e.transformed(&wide(x, 1.1), false).unwrap();
    }
    let [w, h] = e.extent();
    let once = Primitive::ellipse([0.0, 0.0], [w, h]).unwrap();
    assert_eq!(e.build().unwrap().1, once.build().unwrap().1);
}

#[test]
fn a_typed_value_changes_that_value_alone() {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let mut r = Rng(0x5eed_0002);
    for i in 0..2000 {
        let p = any(&mut r);
        let [w, h] = p.extent();
        let v = r.between(1.0, 120.0);
        let q = p.with(PrimitiveValue::Width(v)).expect("a width");
        assert!(
            near(q.extent()[0], v) && near(q.extent()[1], h),
            "case {i}: {p:?}"
        );
        let q = p.with(PrimitiveValue::Height(v)).expect("a height");
        assert!(
            near(q.extent()[1], v) && near(q.extent()[0], w),
            "case {i}: {p:?}"
        );
        if p.is_upright() {
            let (a, b) = (built(&p).bounds(), built(&q).bounds());
            // the box of cubics is that of the ellipse within its bound
            assert!(
                (a[0] - b[0]).abs() < 2e-3 && (a[1] - b[1]).abs() < 2e-3,
                "case {i}"
            );
        } else {
            assert_eq!(p.centre(), q.centre());
        }
    }
    let rect = Primitive::rect([0.0, 0.0], [40.0, 20.0], 4.0).unwrap();
    let with = |p: &Primitive, v| p.with(v).map(|p| p.form());
    let radius = |radius| Some(Form::Rect { radius });
    assert_eq!(with(&rect, PrimitiveValue::Radius(6.0)), radius(6.0));
    assert_eq!(with(&rect, PrimitiveValue::Radius(60.0)), radius(10.0));
    for bad in [
        PrimitiveValue::Radius(f64::NAN),
        PrimitiveValue::Radius(-1.0),
        PrimitiveValue::Corners(5),
        PrimitiveValue::Ratio(Some(0.5)),
        PrimitiveValue::Width(0.0),
        PrimitiveValue::Width(f64::NAN),
        PrimitiveValue::Height(f64::INFINITY),
        PrimitiveValue::Height(-3.0),
    ] {
        assert_eq!(rect.with(bad), None, "{bad:?}");
    }
    let star = Primitive::polygon([0.0, 0.0], 10.0, 0.3, 5, Some(0.4)).unwrap();
    assert_eq!(
        with(&star, PrimitiveValue::Corners(1)),
        Some(Form::Polygon {
            corners: 3,
            ratio: Some(0.4)
        })
    );
    assert_eq!(
        with(&star, PrimitiveValue::Ratio(None)),
        Some(Form::Polygon {
            corners: 5,
            ratio: None
        })
    );
    assert_eq!(star.with(PrimitiveValue::Ratio(Some(f64::NAN))), None);
    assert_eq!(star.with(PrimitiveValue::Radius(1.0)), None);
}

#[test]
fn numbers_no_primitive_can_have_are_refused() {
    let far = 2.0 * MAX_ABS_MM;
    for (a, b, r) in [
        ([0.0, 0.0], [0.0, 5.0], 0.0),
        ([0.0, 0.0], [f64::NAN, 5.0], 0.0),
        ([0.0, 0.0], [5.0, 5.0], f64::NAN),
        ([0.0, 0.0], [5.0, 5.0], f64::INFINITY),
        ([far, 0.0], [far + 5.0, 5.0], 0.0),
    ] {
        assert_eq!(Primitive::rect(a, b, r), None, "{a:?} {b:?} {r}");
    }
    assert_eq!(Primitive::polygon([0.0, 0.0], 0.0, 0.0, 5, None), None);
    assert_eq!(Primitive::polygon([0.0, 0.0], 5.0, f64::NAN, 5, None), None);
    // one that reaches out of the drawing has a record and no contour
    let p = Primitive::rect([0.0, 0.0], [MAX_ABS_MM, 5.0], 0.0).unwrap();
    let m = Affine {
        a: 1.5,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };
    assert!(p.transformed(&m, false).is_some_and(|p| p.build().is_err()));
}

#[test]
fn a_contour_another_computer_built_matches_and_another_one_does_not() {
    let mut r = Rng(0x5eed_0003);
    for i in 0..500 {
        let p = any(&mut r);
        let (c, ce) = p.build().unwrap();
        // the last bits of every number, as another maths library may have them
        let mut noisy = c.clone();
        let nudge = |v: &mut f64| *v = f64::from_bits(v.to_bits() ^ 0b111);
        noisy.start.iter_mut().for_each(nudge);
        for s in &mut noisy.segs {
            match s {
                Seg::Line { to } => to.iter_mut().for_each(nudge),
                Seg::Arc { to, bulge } => {
                    to.iter_mut().for_each(nudge);
                    nudge(bulge);
                }
                Seg::Cubic { c1, c2, to } => {
                    [c1, c2, to].into_iter().flatten().for_each(nudge);
                }
            }
        }
        assert!(p.matches(&noisy, ce), "case {i}: {p:?}");

        let mut other = c.clone();
        let n = r.below(other.segs.len());
        let to = other.segs[n].to();
        other.segs[n].set_to([to[0], to[1] + 3e-6]);
        assert!(!p.matches(&other, ce), "case {i}");
        assert!(!p.matches(&c, Some(0.5)), "case {i}");
        assert!(!p.matches(&c.reversed().0, ce), "case {i}");
    }
}

#[test]
fn the_outer_corners_of_a_round_rectangle_are_points_to_snap_to() {
    let p = Primitive::rect([0.0, 0.0], [40.0, 20.0], 4.0).unwrap();
    let want = [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]];
    assert_eq!(p.outer_corners(), want);
    let sharp = Primitive::rect([0.0, 0.0], [40.0, 20.0], 0.0).unwrap();
    assert!(sharp.outer_corners().is_empty());
    let nodes = built(&sharp).snap_points();
    assert_eq!(nodes.iter().filter(|s| s.kind == SnapKind::Node).count(), 4);
}
