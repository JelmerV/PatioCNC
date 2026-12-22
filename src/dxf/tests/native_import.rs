//! CV2b: the curve-keeping DXF import. Oracles are independent of the native path: analytic circles and ellipses, and
//! the legacy de Boor evaluation (`spline_pts`) for splines, compared with the points derived from the kept contour.
use super::*;
use crate::curve::Seg;

fn keep(body: &str) -> Imported {
    import_with(&dxf(4, body), true).expect("imports")
}

/// Distance (mm) from `p` to the shape's derived points as a closed or open polyline.
fn off(l: &crate::model::LoopData, p: P) -> f64 {
    let v: Vec<P> = l
        .pts
        .chunks(2)
        .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
        .collect();
    let n = v.len();
    let segs = if l.closed() { n } else { n - 1 };
    (0..segs)
        .map(|i| {
            let (a, b) = (v[i], v[(i + 1) % n]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let len2 = d[0] * d[0] + d[1] * d[1];
            let t = if len2 > 0.0 {
                (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
        })
        .fold(f64::INFINITY, f64::min)
}

/// Derived points: 0.005 mm from the curve, and half a µm of rounding.
const DERIVED: f64 = 0.0056;

fn arc(c: P, r: f64, a0: f64, a1: f64) -> String {
    format!(
        "0\nARC\n8\n0\n10\n{}\n20\n{}\n40\n{r}\n50\n{a0}\n51\n{a1}\n",
        c[0], c[1]
    )
}

#[test]
fn a_slot_of_lines_and_arcs_joins_into_one_exact_curved_shape() {
    let body = [
        line([0.0, 0.0], [40.0, 0.0]),
        arc([40.0, 10.0], 10.0, 270.0, 90.0),
        line([40.0, 20.0], [0.0, 20.0]),
        arc([0.0, 10.0], 10.0, 90.0, 270.0),
    ]
    .concat();
    let r = keep(&body);
    assert_eq!(r.loops.len(), 1);
    let l = &r.loops[0];
    let n = l.native().expect("kept as a curve");
    assert!(l.closed() && n.error_bound().is_none(), "exact");
    let arcs = n
        .contour()
        .segs
        .iter()
        .filter(|s| matches!(s, Seg::Arc { .. }))
        .count();
    assert_eq!(arcs, 2, "{:?}", n.contour().segs);
    for k in 0..=36 {
        let a = std::f64::consts::PI * (k as f64 / 36.0 - 0.5);
        assert!(off(l, [40.0 + 10.0 * a.cos(), 10.0 + 10.0 * a.sin()]) <= DERIVED);
    }
    // the same file without the option is the legacy polyline
    let old = import(&dxf(4, &body)).expect("imports");
    assert!(old.loops[0].native().is_none());
    assert_eq!(
        old.loops[0].pts,
        import_with(&dxf(4, &body), false).expect("same").loops[0].pts
    );
}

#[test]
fn polyline_bulges_stay_arcs_and_a_mirrored_block_keeps_them() {
    // a closed LWPOLYLINE: two half circles of radius 5 joined by lines (bulge 1 = half a turn)
    let lw = "0\nLWPOLYLINE\n8\n0\n70\n1\n10\n0\n20\n0\n10\n20\n20\n0\n42\n1\n10\n20\n20\n10\n10\n0\n20\n10\n42\n1\n";
    let r = keep(lw);
    let n = r.loops[0].native().expect("curve");
    assert_eq!(
        n.contour()
            .segs
            .iter()
            .filter(|s| matches!(s, Seg::Arc { .. }))
            .count(),
        2
    );
    assert!(
        off(&r.loops[0], [25.0, 5.0]) <= DERIVED,
        "the bulge's far point"
    );
    // the same as a block inserted mirrored in x at (100, 0)
    let text = format!(
        "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nB\n10\n0\n20\n0\n{lw}0\nENDBLK\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\n0\n2\nB\n10\n100\n20\n0\n41\n-1\n42\n1\n0\nENDSEC\n0\nEOF\n"
    );
    let r = import_with(text.as_bytes(), true).expect("imports");
    let l = &r.loops[0];
    let n = l.native().expect("a mirror keeps arcs");
    assert!(n.error_bound().is_none());
    assert!(off(l, [75.0, 5.0]) <= DERIVED, "mirrored far point");
    assert!(off(l, [105.0, 5.0]) <= DERIVED, "the other far point");
    // a bulge whose sign the mirror did not turn would reach inwards, to x = 85 and 95
    assert!(off(l, [95.0, 5.0]) > 1.0 && off(l, [85.0, 5.0]) > 1.0);
}

#[test]
fn an_uneven_block_scale_and_an_ellipse_become_cubics_within_the_tolerance() {
    let text = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nC\n10\n0\n20\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n10\n0\nENDBLK\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\n0\n2\nC\n10\n0\n20\n0\n41\n2\n42\n1\n\
         0\nELLIPSE\n8\n0\n10\n100\n20\n0\n11\n30\n21\n0\n40\n0.5\n41\n0\n42\n6.283185307179586\n0\nENDSEC\n0\nEOF\n";
    let r = import_with(text.as_bytes(), true).expect("imports");
    assert_eq!(r.loops.len(), 2);
    for (l, c, a, b) in [
        (&r.loops[0], [0.0, 0.0], 20.0, 10.0),
        (&r.loops[1], [100.0, 0.0], 30.0, 15.0),
    ] {
        let n = l.native().expect("curve");
        let ce = n.error_bound().expect("approximated");
        assert!(
            ce > 0.0 && ce <= crate::model::native::TRANSFORM_TOL_MM,
            "{ce}"
        );
        assert!(n
            .contour()
            .segs
            .iter()
            .all(|s| matches!(s, Seg::Cubic { .. })));
        for k in 0..72 {
            let t = std::f64::consts::TAU * k as f64 / 72.0;
            assert!(off(l, [c[0] + a * t.cos(), c[1] + b * t.sin()]) <= DERIVED + ce);
        }
    }
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("2 shapes keep their curves within")),
        "{:?}",
        r.warnings
    );
}

/// A circle in a block turned 45° inside a block stretched 2 × 1 (#268 review): the columns of the transform are equal but
/// not perpendicular, so it is the 40 × 20 mm ellipse, never a circle, with curves kept or not.
#[test]
fn a_circle_under_a_nested_shear_is_an_ellipse() {
    let text = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nC\n10\n0\n20\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n10\n0\nENDBLK\n\
         0\nBLOCK\n2\nO\n10\n0\n20\n0\n0\nINSERT\n8\n0\n2\nC\n10\n0\n20\n0\n50\n45\n0\nENDBLK\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\n0\n2\nO\n10\n0\n20\n0\n41\n2\n42\n1\n0\nENDSEC\n0\nEOF\n";
    for keep in [true, false] {
        let r = import_with(text.as_bytes(), keep).expect("imports");
        assert_eq!(r.loops.len(), 1, "{keep}");
        let l = &r.loops[0];
        assert!(l.cr.is_none(), "{keep}: not a circle mark");
        assert!(
            (r.width_mm - 40.0).abs() < 0.05 && (r.height_mm - 20.0).abs() < 0.05,
            "{keep}: {} x {}",
            r.width_mm,
            r.height_mm
        );
        if keep {
            let n = l.native().expect("curve");
            assert!(n.contour().circle().is_none());
            let ce = n.error_bound().expect("approximated");
            for k in 0..72 {
                let t = std::f64::consts::TAU * k as f64 / 72.0;
                assert!(off(l, [20.0 * t.cos(), 10.0 * t.sin()]) <= DERIVED + ce);
            }
        }
    }
}

fn spline(degree: usize, knots: &[f64], ctrl: &[P], weights: &[f64]) -> String {
    let mut s = format!(
        "0\nSPLINE\n8\n0\n70\n{}\n71\n{degree}\n",
        if weights.is_empty() { 8 } else { 12 }
    );
    for k in knots {
        s += &format!("40\n{k}\n");
    }
    for w in weights {
        s += &format!("41\n{w}\n");
    }
    for p in ctrl {
        s += &format!("10\n{}\n20\n{}\n", p[0], p[1]);
    }
    s
}

#[test]
fn splines_of_degree_one_to_three_are_kept_as_their_exact_spans() {
    let ctrl = [
        [0.0, 0.0],
        [10.0, 30.0],
        [30.0, -20.0],
        [50.0, 25.0],
        [70.0, 0.0],
        [90.0, 10.0],
    ];
    for (p, knots) in [
        (3, vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 4.0, 4.0, 4.0]),
        (2, vec![0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 4.0, 4.0, 4.0]),
        (1, vec![0.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 5.0]),
        // unclamped: the curve covers [knots[p], knots[n]] only
        (3, vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]),
    ] {
        let r = keep(&spline(p, &knots, &ctrl, &[]));
        let l = &r.loops[0];
        let n = l
            .native()
            .unwrap_or_else(|| panic!("degree {p} kept: {:?}", r.warnings));
        assert!(n.error_bound().is_none(), "degree {p} is exact");
        let pieces = knots[p..=ctrl.len()]
            .windows(2)
            .filter(|w| w[1] > w[0])
            .count();
        assert_eq!(n.contour().segs.len(), pieces, "one segment per span");
        for q in super::spline_pts(p, &knots, &ctrl) {
            assert!(
                off(l, q) <= DERIVED,
                "degree {p}: {q:?} off by {}",
                off(l, q)
            );
        }
    }
}

#[test]
fn what_cannot_be_kept_exactly_stays_a_polyline_and_is_named() {
    let at = |dx: f64| {
        [
            [dx, 0.0],
            [dx + 10.0, 30.0],
            [dx + 30.0, -20.0],
            [dx + 50.0, 25.0],
        ]
    };
    let knots = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    // apart, so none is taken for another drawn twice
    let body = [
        spline(3, &knots, &at(0.0), &[1.0, 2.0, 0.5, 1.0]),
        spline(3, &knots, &at(100.0), &[1.0, 1.0, 1.0, 1.0]),
        spline(3, &knots[1..], &at(200.0), &[]),
        "0\nSPLINE\n8\n0\n70\n8\n71\n3\n11\n300\n21\n0\n11\n305\n21\n5\n11\n310\n21\n0\n"
            .to_string(),
    ]
    .concat();
    let r = keep(&body);
    assert_eq!(r.loops.len(), 4);
    assert!(
        r.loops[0].native().is_none(),
        "weights are never taken as 1"
    );
    assert!(r.loops[1].native().is_some(), "equal weights cancel: exact");
    assert!(r.loops[2].native().is_none(), "knots do not match");
    assert!(r.loops[3].native().is_none(), "fit points only");
    let w = r.warnings.join(" ");
    for part in [
        "rational (weighted) spline (1)",
        "unusable knots (1)",
        "fit points only (1)",
    ] {
        assert!(w.contains(part), "{part}: {w}");
    }
}

#[test]
fn units_apply_to_curves_and_the_option_passes_through_the_registry() {
    // inches: a circle of radius 1 in under a 2 x 1 block scale (so not a circle hint) is 50.8 mm wide
    let text = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nC\n10\n0\n20\n0\n\
         0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n1\n0\nENDBLK\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\n0\n2\nC\n10\n0\n20\n0\n41\n2\n42\n1\n0\nENDSEC\n0\nEOF\n";
    let opts = crate::imports::Options { keep_curves: true };
    let a = crate::imports::decode_with(
        crate::imports::FORMATS,
        "x.dxf",
        text.as_bytes().to_vec(),
        &opts,
    )
    .and_then(crate::imports::drawing)
    .expect("imports");
    assert!(a.loops[0].native().is_some());
    assert!((a.width_mm - 101.6).abs() < 0.01, "{}", a.width_mm);
    // on by default since CV4b; `keep_curves: false` reads it as before
    let b = crate::imports::decode(crate::imports::FORMATS, "x.dxf", text.as_bytes().to_vec())
        .and_then(crate::imports::drawing)
        .expect("imports");
    assert!(b.loops[0].native().is_some(), "on by default");
    let off = crate::imports::Options { keep_curves: false };
    let c = crate::imports::decode_with(
        crate::imports::FORMATS,
        "x.dxf",
        text.as_bytes().to_vec(),
        &off,
    )
    .and_then(crate::imports::drawing)
    .expect("imports");
    assert!(c.loops[0].native().is_none(), "off when asked");
}

#[test]
fn a_spline_of_many_control_points_imports_without_a_panic() {
    let ctrl: Vec<P> = (0..20_000).map(|i| [i as f64, (i % 7) as f64]).collect();
    let mut knots = vec![0.0; 4];
    knots.extend((1..20_000 - 3).map(|i| i as f64));
    knots.extend([19_997.0; 4]);
    let body = spline(3, &knots, &ctrl, &[]);
    assert!(import(&dxf(4, &body)).expect("legacy").loops[0]
        .native()
        .is_none());
    let r = keep(&body);
    assert!(r.loops[0].native().is_some(), "{:?}", r.warnings);
}

#[test]
fn rounded_numbers_and_a_zero_length_piece_keep_an_exact_curve_without_a_warning() {
    // an arc's end angle written with six decimals ends a hair off the line's end; a zero-length line sits at a joint
    let body = [
        line([0.0, 0.0], [40.0, 0.0]),
        line([40.0, 0.0], [40.0, 0.0]),
        arc([40.0, 10.0], 10.0, 270.0, 90.000001),
        line([40.0, 20.0], [0.0, 20.0]),
        arc([0.0, 10.0], 10.0, 90.0, 270.0),
    ]
    .concat();
    let r = keep(&body);
    assert_eq!(r.loops.len(), 1);
    let n = r.loops[0].native().expect("still a curve");
    assert!(
        n.error_bound().is_none_or(|e| e < REPORT_MM),
        "{:?}",
        n.error_bound()
    );
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn malformed_and_unsupported_entities_neither_panic_nor_claim_curves() {
    // a POLYLINE whose vertices run to the end of the section, with no SEQEND
    let no_seqend = "0\nPOLYLINE\n8\n0\n66\n1\n70\n0\n0\nVERTEX\n8\n0\n10\n0\n20\n0\n0\nVERTEX\n8\n0\n10\n20\n20\n0\n42\n1\n";
    assert_eq!(
        keep(no_seqend).loops.len(),
        import(&dxf(4, no_seqend)).expect("legacy").loops.len()
    );
    // a degree-4 spline stays a polyline and is named; a bulge past the limit too
    let ctrl = [
        [0.0, 0.0],
        [10.0, 30.0],
        [30.0, -20.0],
        [50.0, 25.0],
        [70.0, 0.0],
    ];
    let body = [
        spline(
            4,
            &[0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            &ctrl,
            &[],
        ),
        "0\nLWPOLYLINE\n8\n0\n70\n0\n10\n200\n20\n0\n42\n5000\n10\n210\n20\n0\n".to_string(),
    ]
    .concat();
    let r = keep(&body);
    assert!(r.loops.iter().all(|l| l.native().is_none()));
    let w = r.warnings.join(" ");
    assert!(
        w.contains("degree above 3 (1)") && w.contains("out of range or degenerate (1)"),
        "{w}"
    );
}

#[test]
fn spline_spans_match_their_analytic_bezier_form() {
    // one clamped cubic span is its own Bézier curve: the same four points
    let q = [[0.0, 0.0], [10.0, 30.0], [30.0, -20.0], [50.0, 25.0]];
    let r = keep(&spline(
        3,
        &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        &q,
        &[],
    ));
    let c = r.loops[0].native().expect("curve").contour();
    assert_eq!(c.start, q[0]);
    assert_eq!(
        c.segs,
        vec![Seg::Cubic {
            c1: q[1],
            c2: q[2],
            to: q[3]
        }]
    );
    // a uniform quadratic span runs from the midpoint of its first two control points to that of its last two, with
    // the middle one as its quadratic control point, raised to a cubic at two thirds
    let p = [[0.0, 0.0], [30.0, 60.0], [60.0, 0.0]];
    let r = keep(&spline(2, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0], &p, &[]));
    let c = r.loops[0].native().expect("curve").contour();
    let (q0, q2) = ([15.0, 30.0], [45.0, 30.0]);
    assert_eq!(c.start, q0);
    let near = |a: P, b: P| (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12;
    match c.segs[..] {
        [Seg::Cubic { c1, c2, to }] => {
            assert!(
                near(c1, [25.0, 50.0]) && near(c2, [35.0, 50.0]) && near(to, q2),
                "{c1:?} {c2:?} {to:?}"
            );
        }
        ref s => panic!("{s:?}"),
    }
}

#[test]
fn a_drawing_whose_curves_pass_the_budget_is_refused_and_imports_without_the_option() {
    let body = [
        arc([0.0, 0.0], 1000.0, 0.0, 180.0),
        arc([0.0, 3000.0], 1000.0, 0.0, 180.0),
    ]
    .concat();
    let one = keep(&arc([0.0, 0.0], 1000.0, 0.0, 180.0));
    let cost = one.loops[0].native().expect("curve").cost();
    let refused = import_limited(&dxf(4, &body), true, cost + cost / 2);
    assert!(refused.is_err_and(|e| e.contains("more points than a project can hold")));
    assert!(import_limited(&dxf(4, &body), false, cost).is_ok());
    assert!(import_limited(&dxf(4, &body), true, 2 * cost).is_ok());
}

#[test]
fn an_arcs_range_is_checked_in_millimetres_after_the_units() {
    // mm: a side with a bulge of 1e-7 (radius about 250 km) is a line, off by its sagitta of 5e-6 mm
    let flat = "0\nLWPOLYLINE\n8\n0\n70\n1\n10\n0\n20\n0\n42\n0.0000001\n10\n100\n20\n0\n10\n100\n20\n50\n10\n0\n20\n50\n";
    let r = keep(flat);
    let n = r.loops[0].native().expect("kept, the flat side a line");
    assert!(n
        .contour()
        .segs
        .iter()
        .all(|s| matches!(s, Seg::Line { .. })));
    assert!(
        n.error_bound().is_some_and(|e| e < 1e-5),
        "{:?}",
        n.error_bound()
    );
    // micrometres: a circle of radius 125 m (reaching 250 m from the origin, half the range, so no rounding decides it)
    // is out of range in the file's numbers, not in millimetres
    let um = "0\nLWPOLYLINE\n8\n0\n70\n0\n10\n0\n20\n0\n42\n0.0002\n10\n100000\n20\n0\n";
    let r = import_with(&dxf(13, um), true).expect("imports");
    let n = r.loops[0].native().expect("kept");
    assert!(
        matches!(n.contour().segs[..], [Seg::Arc { .. }]),
        "{:?}",
        n.contour().segs
    );
    // a curved arc whose circle reaches past the range stays a polyline rather than becoming a straight line
    let far = arc([400_000.0, 0.0], 200_000.0, 90.0, 180.0);
    let r = keep(&far);
    assert!(r.loops[0].native().is_none());
    assert!(
        r.warnings
            .join(" ")
            .contains("out of range or degenerate (1)"),
        "{:?}",
        r.warnings
    );
}

/// A `CIRCLE` becomes the exact circle with curves kept (CV4b): two half arcs as the Circle tool draws them, on its layer,
/// which Drill and Bore know as a circle; in inches too. Without curves kept it stays the app's legacy circle.
#[test]
fn a_circle_entity_becomes_an_exact_circle() {
    let circle = "0\nCIRCLE\n8\nHoles\n10\n30\n20\n40\n40\n12.5\n";
    let r = keep(circle);
    assert_eq!(r.loops.len(), 1);
    let l = &r.loops[0];
    let n = l.native().expect("a curve");
    assert_eq!(
        n.contour(),
        &crate::curve::Contour::circle_of([30.0, 40.0], 12.5).unwrap()
    );
    assert!(n.error_bound().is_none() && l.cr.is_none() && crate::shapes::is_circle(l));
    assert!(l.lay.is_some() && r.warnings.is_empty(), "{:?}", r.warnings);
    let inch = import_with(&dxf(1, circle), true).expect("imports");
    let (c, rad) = inch.loops[0].native().unwrap().contour().circle().unwrap();
    assert!((rad - 12.5 * 25.4).abs() < 1e-9 && (c[0] - 30.0 * 25.4).abs() < 1e-9);
    let old = import_with(&dxf(4, circle), false).expect("imports");
    assert!(old.loops[0].cr.is_some() && !old.loops[0].is_native());
}

#[test]
fn micrometre_dxf_drops_sub_nanometre_mm_steps_without_losing_the_curve() {
    // $INSUNITS = 13 (micrometres, 1e-3 mm/unit): a 5e-4 um duplicate vertex is 5e-7 mm < MIN_LEN_MM.
    // Builder must filter it at mm scale so the polyline's arc stays native instead of failing Degenerate.
    let poly = concat!(
        "0\nLWPOLYLINE\n90\n4\n70\n1\n",
        "10\n0\n20\n0\n42\n0\n",
        "10\n0.0005\n20\n0\n42\n0\n",
        "10\n20000\n20\n0\n42\n1\n",
        "10\n20000\n20\n10000\n42\n0\n",
    );
    let r = import_with(&dxf(13, poly), true).expect("imports");
    assert_eq!(r.loops.len(), 1);
    assert!(
        r.loops[0].is_native(),
        "expected native curve in um DXF, warnings: {:?}",
        r.warnings
    );
}
