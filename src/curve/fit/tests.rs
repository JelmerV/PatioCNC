use super::*;
use crate::curve::primitive::tests::Rng;
use crate::curve::LowerLimits;

/// The points of `c` flattened within `tol` and rounded to the grid, as a file or an old drawing has them.
fn flattened(c: &Contour, tol: f64) -> Contour {
    let l = c
        .lower(
            tol,
            LowerLimits {
                max_points: 100_000,
            },
            &|| false,
        )
        .expect("lowers");
    let (um, _) = l.to_kernel().expect("on the grid");
    let pts: Vec<Pt> = um
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
        .collect();
    let out = pts[1..]
        .iter()
        .fold(Contour::new(pts[0]), |c, p| c.line(*p));
    if c.closed {
        out.line(pts[0]).close().expect("closes")
    } else {
        out
    }
}

fn to_line(p: Pt, a: Pt, b: Pt) -> f64 {
    let d = sub(b, a);
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
    dist(p, [a[0] + t * d[0], a[1] + t * d[1]])
}

/// The largest distance both ways between two contours, on dense points of each.
fn apart(a: &Contour, b: &Contour) -> f64 {
    let dense = |c: &Contour| -> Vec<Pt> {
        let of = |i: usize| {
            let ends = (c.seg_from(i), c.segs[i].to());
            let long = match c.segs[i] {
                Seg::Cubic { c1, c2, to } => dist(ends.0, c1) + dist(c1, c2) + dist(c2, to),
                _ => 2.0 * dist(ends.0, ends.1),
            };
            let k = (long / 0.05).ceil().max(2.0) as usize;
            (0..=k).map(move |j| (i, j as f64 / k as f64))
        };
        (0..c.segs.len())
            .flat_map(of)
            .map(|(i, t)| c.eval(i, t).unwrap())
            .collect()
    };
    let one = |from: &[Pt], to: &[Pt]| {
        let near = |p: &Pt| {
            to.windows(2)
                .map(|w| {
                    if w[0] == w[1] {
                        dist(*p, w[0])
                    } else {
                        to_line(*p, w[0], w[1])
                    }
                })
                .fold(f64::INFINITY, f64::min)
        };
        from.iter().step_by(29).map(near).fold(0.0, f64::max)
    };
    let (a, b) = (dense(a), dense(b));
    one(&a, &b).max(one(&b, &a))
}

fn kinds(c: &Contour) -> String {
    let one = |s: &Seg| match s {
        Seg::Line { .. } => 'L',
        Seg::Arc { .. } => 'A',
        Seg::Cubic { .. } => 'C',
    };
    c.segs.iter().map(one).collect()
}

#[test]
fn a_flattened_circle_is_the_circle_again() {
    for (r, tol) in [(3.0, 0.01), (25.0, 0.01), (400.0, 0.02)] {
        let c = Contour::circle_of([31.2, -7.7], r).unwrap();
        for c in [c.clone(), c.reversed().0] {
            let flat = flattened(&c, 0.005);
            let back = flat.recognised(tol).expect("a circle");
            let (at, r2) = back.contour.circle().expect("one circle");
            assert!(
                dist(at, [31.2, -7.7]) < 1e-3 && (r2 - r).abs() < 6e-3,
                "{r}: {at:?} {r2}"
            );
            assert!(back.deviation <= tol);
            assert!(back.contour.signed_area() * c.signed_area() > 0.0);
        }
    }
}

#[test]
fn a_flattened_slot_and_rounded_rectangle_get_their_lines_and_arcs_back() {
    let slot = Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .unwrap();
    let back = flattened(&slot, 0.005).recognised(0.01).expect("a slot");
    assert_eq!(kinds(&back.contour), "LALA");
    assert!((back.contour.signed_area() - slot.signed_area()).abs() < 0.3);

    let p = super::super::primitive::Primitive::rect([0.0, 0.0], [90.0, 60.0], 8.0).unwrap();
    let c = p.build().unwrap().0;
    let back = flattened(&c, 0.005)
        .recognised(0.01)
        .expect("round corners");
    assert_eq!(kinds(&back.contour), "LALALALA");
}

#[test]
fn corners_stay_where_they_are_and_a_polygon_stays_lines() {
    let leaf = Contour::new([0.0, 0.0])
        .line([30.0, 0.0])
        .cubic([45.0, 10.0], [45.0, 30.0], [30.0, 40.0])
        .cubic([20.0, 46.0], [8.0, 44.0], [0.0, 30.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    let flat = flattened(&leaf, 0.005);
    let back = flat.recognised(0.01).expect("curves");
    let nodes: Vec<Pt> = back.contour.segs.iter().map(Seg::to).collect();
    for corner in [[0.0, 0.0], [30.0, 0.0], [0.0, 30.0]] {
        assert!(nodes.contains(&corner), "{corner:?} is no node: {nodes:?}");
    }
    assert!(back.contour.segs.len() < 12, "{}", kinds(&back.contour));

    for corners in [3, 5, 8, 12] {
        let p = super::super::primitive::Primitive::polygon([0.0, 0.0], 20.0, 0.1, corners, None);
        let c = p.unwrap().build().unwrap().0;
        assert_eq!(c.recognised(0.05), None, "{corners} corners");
    }
    let mixed = leaf.clone();
    assert_eq!(mixed.recognised(0.05), None, "it has curves already");
    assert_eq!(flat.recognised(f64::NAN), None);
}

/// The bound is one: what is measured on dense points of both is never more, for any drawing and tolerance.
#[test]
fn the_deviation_is_a_bound_and_within_the_tolerance() {
    let mut r = Rng(0x5eed_0f17);
    let (mut curved, mut cases) = (0, 0);
    for case in 0..150 {
        let mut c = Contour::new([0.0, 0.0]);
        let mut at = [0.0, 0.0];
        for _ in 0..1 + (r.unit() * 4.0) as usize {
            let to = [
                at[0] + 5.0 + 20.0 * r.unit(),
                at[1] + 30.0 * (r.unit() - 0.5),
            ];
            c = match (r.unit() * 3.0) as usize {
                0 => c.line(to),
                1 => c.arc(to, 1.6 * (r.unit() - 0.5) + 0.01),
                _ => c.cubic(
                    [at[0] + 12.0 * r.unit(), at[1] + 12.0 * (r.unit() - 0.5)],
                    [to[0] - 12.0 * r.unit(), to[1] + 12.0 * (r.unit() - 0.5)],
                    to,
                ),
            };
            at = to;
        }
        if r.unit() < 0.5 {
            c = c
                .line([at[0] / 2.0, 60.0])
                .line([0.0, 0.0])
                .close()
                .unwrap();
        }
        let flat = flattened(&c, 0.002 + 0.02 * r.unit());
        let tol = [0.002, 0.01, 0.05, 0.4][(r.unit() * 4.0) as usize];
        cases += 1;
        let Some(back) = flat.recognised(tol) else {
            continue;
        };
        curved += 1;
        let d = &back.deviation;
        assert!(*d <= tol, "case {case}: {d} over {tol}");
        let is = apart(&back.contour, &flat);
        assert!(is <= d + 2e-5, "case {case}: {is} is more than {d}");
        assert_eq!(back.contour.closed, flat.closed);
        assert!(back.contour.segs.len() < flat.segs.len());
        if !flat.closed {
            assert_eq!(
                (back.contour.start, back.contour.end()),
                (flat.start, flat.end())
            );
        }
    }
    assert!(curved > cases / 2, "{curved} of {cases}");
}

/// A run whose arc no contour may have is made of something else; the rest of the shape is recognised all the same.
#[test]
fn an_arc_out_of_range_does_not_end_the_recognition() {
    // a side of 4 m, bowed by 4.5 µm: an arc of a circle of some 440 km
    let bow = |x: f64| -0.0045 * (1.0 - (x / 2000.0 - 1.0).powi(2));
    let end = Contour::new([4000.0, 0.0]).arc([4000.0, 20.0], 1.0);
    let mut c = (1..=8)
        .map(|i| 500.0 * i as f64)
        .fold(Contour::new([0.0, 0.0]), |c, x| c.line([x, bow(x)]));
    for s in &flattened(&end, 0.005).segs {
        c = c.line(s.to());
    }
    let c = c.line([0.0, 20.0]).line([0.0, 0.0]).close().unwrap();
    let back = c.recognised(0.01).expect("the round end");
    assert!(kinds(&back.contour).contains('A') && back.deviation <= 0.01);
    assert!(apart_at_nodes(&c, &back.contour) <= 0.01);

    // a ring open by 0.05 mm: one arc round it would bulge too much
    let a: f64 = 0.05 / 50.0;
    let ring = Contour::new([50.0, 0.0])
        .arc([-50.0, 0.0], 1.0)
        .arc([50.0 * a.cos(), -50.0 * a.sin()], (0.25 * (PI - a)).tan());
    let c = flattened(&ring, 0.005);
    let back = c.recognised(0.01).expect("arcs");
    assert!(kinds(&back.contour).contains('A') && back.contour.segs.len() < 12);
    assert!(apart_at_nodes(&c, &back.contour) <= 0.01);
}

/// How far the nodes of `flat` lie from `c` at most.
fn apart_at_nodes(flat: &Contour, c: &Contour) -> f64 {
    let to = |k: usize| {
        let p = flat.seg_from(k);
        dist(c.nearest(p).expect("a place").point, p)
    };
    (0..flat.segs.len()).map(to).fold(0.0, f64::max)
}
