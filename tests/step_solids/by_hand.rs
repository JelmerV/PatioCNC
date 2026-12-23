//! Curves, flags and damage in solids that `build.rs` writes.
use super::build::*;
use super::*;
use std::f64::consts::FRAC_PI_2;
use std::fmt::Write;

#[test]
fn an_arc_of_each_sense_and_direction_is_the_same_piece_of_the_circle() {
    // a circle around Z up runs from the point to the next, one around Z down from the next to the point
    for p in half_disc(&|along| circle([0.0, 0.0], 20.0, along)) {
        let forwards = p.0[0].forwards;
        let b = body(&parts(&[p]));
        let bent: Vec<&Edge> = b.edges.iter().filter(|e| e.points.len() > 2).collect();
        assert_eq!(bent.len(), 2);
        for (e, z) in bent.iter().zip([0.0, T]) {
            is_curve(e, |t| {
                let a = PI * if forwards { t } else { 1.0 - t };
                [20.0 * a.cos(), 20.0 * a.sin(), z]
            });
            let arc = e.arc.unwrap();
            assert_eq!((arc.centre, arc.radius_mm), ([0.0, 0.0, z], 20.0));
            assert_eq!(arc.axis[2], if forwards { 1.0 } else { -1.0 });
        }
        // both flat faces have the area of the half disc, on the side of the arc and not of the rest of the circle
        for (_, _, a) in floors(&b) {
            assert!(near(a, 200.0 * PI, 1.0), "{a}");
        }
    }
}

#[test]
fn a_full_circle_and_one_in_two_halves_are_the_same_disc() {
    let full = |up, forwards| {
        Prism(vec![side(
            [20.0, 0.0],
            &circle([0.0, 0.0], 20.0, up),
            up,
            forwards,
        )])
    };
    let halves = Prism(vec![
        side([20.0, 0.0], &circle([0.0, 0.0], 20.0, true), true, true),
        side([-20.0, 0.0], &circle([0.0, 0.0], 20.0, false), false, true),
    ]);
    for (p, edges) in [
        (full(true, true), 3),
        (full(false, true), 3),
        (full(true, false), 3),
        (full(false, false), 3),
        (halves, 6),
    ] {
        let b = body(&parts(&[p]));
        assert_eq!(b.edges.len(), edges);
        let f = floors(&b);
        assert_eq!(f.len(), 2);
        for (_, _, a) in &f {
            assert!(near(*a, 400.0 * PI, 2.0), "{a}");
        }
        // the whole boundary of the top, wherever it is cut
        let top = b
            .faces
            .iter()
            .find(|f| matches!(f.surface, Surface::Plane { normal, .. } if normal[2] > 0.0));
        let mut round = b.points(&top.unwrap().bounds[0]);
        round.push(round[0]);
        for i in 0..1000 {
            let a = TAU * i as f64 / 1000.0;
            assert!(to_polyline([20.0 * a.cos(), 20.0 * a.sin(), T], &round) <= TOL_MM);
        }
    }
}

#[test]
fn pieces_of_an_ellipse_run_the_right_way_round() {
    // half axes 20 along Y and 8 along X, in a placement that is itself turned; the piece from (8, 0) over the top to (-8, 0)
    for along in [true, false] {
        // seen from below, x × y points down
        let e = format!(
            "$0=ELLIPSE('',$1,20.,8.);{}",
            placement([0.0, 0.0], [0.0, 1.0], along)
        );
        let p = Prism(vec![
            side([8.0, 0.0], &e, along, true),
            straight([-8.0, 0.0], [8.0, 0.0]),
        ]);
        let b = body(&parts(&[p]));
        let e = b.edges.iter().find(|e| e.points.len() > 2).unwrap();
        assert!(e.arc.is_none());
        is_curve(e, |t| [8.0 * (PI * t).cos(), 20.0 * (PI * t).sin(), 0.0]);
        assert!(near(floors(&b)[1].2, PI * 80.0, 1.0));
    }
}

/// The circle of radius 20 as a rational B-spline of nine points, starting at (20, 0).
fn round_spline() -> String {
    let s = 0.5f64.sqrt();
    let p = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    let refs: Vec<String> = (0..9).map(|i| format!("${}", 1 + i % 8)).collect();
    let w: Vec<String> = (0..9)
        .map(|i| format!("{:?}", if i % 2 == 0 { 1.0 } else { s }))
        .collect();
    let mut t = format!(
        "$0=(BOUNDED_CURVE()B_SPLINE_CURVE(2,({}),.CIRCULAR_ARC.,.T.,.F.)B_SPLINE_CURVE_WITH_KNOTS((3,2,2,2,3),(0.,1.,2.,3.,4.),.UNSPECIFIED.)\
         CURVE()GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE(({}))REPRESENTATION_ITEM(''));",
        refs.join(","),
        w.join(",")
    );
    for (i, (x, y)) in p.iter().enumerate() {
        write!(
            t,
            "${}=CARTESIAN_POINT('',({}.,{}.,$z));",
            i + 1,
            20 * x,
            20 * y
        )
        .unwrap();
    }
    t
}

#[test]
fn a_rational_spline_is_exact_whole_in_part_and_across_its_own_start() {
    let at = |a: f64| [20.0 * a.cos(), 20.0 * a.sin()];
    let on = |a: f64, z: f64| [20.0 * a.cos(), 20.0 * a.sin(), z];
    // (from, to): whole from its start, whole from elsewhere, a piece inside, one from its start, one to its end, one across it
    for (from, to) in [
        (0.0, TAU),
        (1.0, 1.0 + TAU),
        (0.7, 2.9),
        (0.0, FRAC_PI_2),
        (4.0, TAU),
        (5.0, TAU + 1.2),
    ] {
        let mut p = Prism(vec![side(at(from), &round_spline(), true, true)]);
        if to - from < TAU - 1e-9 {
            p.0.push(straight(at(to), at(from)));
        }
        let b = body(&parts(&[p]));
        let e: Vec<&Edge> = b.edges.iter().filter(|e| e.points.len() > 2).collect();
        assert_eq!(e.len(), 2, "{from} to {to}");
        is_curve(e[0], |t| on(from + (to - from) * t, 0.0));
        is_curve(e[1], |t| on(from + (to - from) * t, T));
        let sweep = to - from;
        let area = 200.0 * (sweep - sweep.sin());
        assert!(near(floors(&b)[1].2, area, 2.0));
    }
    // and against its direction: the edge runs from the point back to where the curve comes from
    let p = Prism(vec![
        side(at(2.5), &round_spline(), false, false),
        // round the outside, so that the material is on the left
        straight(at(0.5), [40.0, 9.0]),
        straight([40.0, 9.0], [40.0, 40.0]),
        straight([40.0, 40.0], [-40.0, 40.0]),
        straight([-40.0, 40.0], [-40.0, 11.0]),
        straight([-40.0, 11.0], at(2.5)),
    ]);
    let e = body(&parts(&[p]));
    let e = e.edges.iter().find(|e| e.points.len() > 2).unwrap();
    is_curve(e, |t| on(0.5 + 2.0 * t, 0.0));
}

#[test]
fn a_spline_without_repeated_end_knots_and_a_polyline_are_read() {
    // a uniform quadratic: its first span runs between the middles of the first three points
    let s = "$0=B_SPLINE_CURVE_WITH_KNOTS('',2,($1,$2,$3),.UNSPECIFIED.,.F.,.F.,(1,1,1,1,1,1),(0.,1.,2.,3.,4.,5.),.UNSPECIFIED.);\
             $1=CARTESIAN_POINT('',(30.,-20.,$z));$2=CARTESIAN_POINT('',(10.,20.,$z));$3=CARTESIAN_POINT('',(-10.,-20.,$z));";
    let p = Prism(vec![
        side([20.0, 0.0], s, true, true),
        straight([0.0, 0.0], [20.0, 0.0]),
    ]);
    let b = body(&parts(&[p]));
    let e = b.edges.iter().find(|e| e.points.len() > 2).unwrap();
    is_curve(e, |t| [20.0 - 20.0 * t, 40.0 * t * (1.0 - t), 0.0]);

    let s = "$0=POLYLINE('',($1,$2,$3,$4));$1=CARTESIAN_POINT('',(30.,0.,$z));$2=CARTESIAN_POINT('',(20.,0.,$z));\
             $3=CARTESIAN_POINT('',(20.,10.,$z));$4=CARTESIAN_POINT('',(0.,10.,$z));";
    let p = Prism(vec![
        side([25.0, 0.0], s, true, true),
        straight([0.0, 10.0], [0.0, 0.0]),
        straight([0.0, 0.0], [25.0, 0.0]),
    ]);
    let b = body(&parts(&[p]));
    let e = b.edges.iter().find(|e| e.points.len() > 2).unwrap();
    let want = [
        [25.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
    ];
    assert_eq!(e.points.len(), 4);
    assert!(e
        .points
        .iter()
        .zip(want)
        .all(|(p, q)| distance(*p, q) < 1e-6));
}

#[test]
fn a_solid_that_cannot_be_read_says_why_and_leaves_the_others() {
    // each damage is done to part B between two good ones
    let whole = parts(&[square(), square(), square()]);
    let b = whole.find("#20100=").unwrap();
    let (before, rest) = whole.split_at(b);
    // B: solid 20100, shell 20101, flat faces 20102 (its loop is 20111, its plane 20112) and 20103, side i: 20200 + 100 i
    let cases = [
        (
            "#20210=LINE('',#20211,#20212)",
            "#20210=OFFSET_CURVE_3D('',#20211,1.,.F.,$)",
            "edge curve OFFSET_CURVE_3D is not supported (#20210)",
        ),
        (
            "#20210=LINE('',#20211,#20212)",
            "#20210=(BEZIER_CURVE()B_SPLINE_CURVE(1,(#20211,#20211),.UNSPECIFIED.,.F.,.F.)CURVE())",
            "edge curve BEZIER_CURVE+B_SPLINE_CURVE+CURVE is not supported (#20210)",
        ),
        (
            "CLOSED_SHELL('',(#20102,",
            "CLOSED_SHELL('',(",
            "#20101 CLOSED_SHELL: not a closed solid: edge #20260 belongs to 1 faces instead of 2",
        ),
        (
            "CLOSED_SHELL('',(#20102,",
            "OPEN_SHELL('',(#20102,",
            "shell OPEN_SHELL is not supported (#20101)",
        ),
        (
            "CLOSED_SHELL('',(#20102,",
            "CLOSED_SHELL('',(#20102,#20102,",
            "#20101 CLOSED_SHELL: not a closed solid: edge #20560 belongs to 3 faces instead of 2",
        ),
        (
            "#20110=FACE_OUTER_BOUND('',#20111,.T.)",
            "#20110=FACE_OUTER_BOUND('',#20111,.F.)",
            "#20102 ADVANCED_FACE: its bounds go round it the wrong way",
        ),
        (
            "#20103=ADVANCED_FACE('',(#20120),#20122,.T.)",
            "#20103=ADVANCED_FACE('',(#20120),#20122,.F.)",
            "#20103 ADVANCED_FACE: its bounds go round it the wrong way",
        ),
        (
            "#20291=FACE_BOUND('',#20292,.T.)",
            "#20291=FACE_BOUND('',#20292,.F.)",
            "#20101 CLOSED_SHELL: the faces on edge #20260 do not face the same way",
        ),
        (
            "#20110=FACE_OUTER_BOUND('',#20111,.T.)",
            "#20110=FACE_OUTER_BOUND('',#29999,.T.)",
            "#20110 FACE_OUTER_BOUND: refers to #29999, which the file does not have",
        ),
        (
            "#20111=EDGE_LOOP('',(",
            "#20111=POLY_LOOP('',(",
            "loop POLY_LOOP is not supported (#20111)",
        ),
        (
            "#20111=EDGE_LOOP('',(#20580,",
            "#20111=EDGE_LOOP('',(",
            "#20111 EDGE_LOOP: its edges do not join: a gap of 10.000 mm",
        ),
        (
            "#20112=PLANE('',#20113)",
            "#20112=PLANE('',#20123)",
            "#20102 ADVANCED_FACE: an edge lies 5.000 mm off its surface",
        ),
        (
            "#20202=CARTESIAN_POINT('',(0.0,0.0,0.0))",
            "#20202=CARTESIAN_POINT('',(0.0,0.5,0.0))",
            "#20210 LINE: a vertex lies 0.500 mm off its curve",
        ),
        (
            "#20202=CARTESIAN_POINT('',(0.0,0.0,0.0))",
            "#20202=CARTESIAN_POINT('',(0.0,0.0))",
            "#20202 CARTESIAN_POINT: should have 3 coordinates, but has 2",
        ),
        (
            "#20202=CARTESIAN_POINT('',(0.0,0.0,0.0))",
            "#20202=CARTESIAN_POINT('',(1e9,0.0,0.0))",
            "#20202 CARTESIAN_POINT: further than 1 km from the origin",
        ),
        (
            "#20213=DIRECTION('',(10.0,0.0,0.))",
            "#20213=DIRECTION('',(0.,0.,0.))",
            "#20213 DIRECTION: has no direction",
        ),
        (
            "#20260=EDGE_CURVE('',#20200,#20300,",
            "#20260=EDGE_CURVE('',#20200,#20200,",
            "#20210 LINE: an edge from a vertex to itself",
        ),
        (
            "#20290=ADVANCED_FACE(",
            "#20290=FACE_OF_MINE(",
            "face FACE_OF_MINE is not supported (#20290)",
        ),
        (
            "#20290=ADVANCED_FACE('',(#20291)",
            "#20290=ADVANCED_FACE('',()",
            "#20290 ADVANCED_FACE: has no bounds",
        ),
        (
            "#20297=SURFACE_OF_LINEAR_EXTRUSION('',#20210,#20264)",
            "#20297=SURFACE_OF_LINEAR_EXTRUSION('',#20100,#20264)",
            "#20100 MANIFOLD_SOLID_BREP: refers back to itself through #20297",
        ),
    ];
    for (old, new, want) in cases {
        assert_eq!(rest.matches(old).count(), 1, "{old}");
        let s = solids(&format!("{before}{}", rest.replace(old, new))).unwrap();
        let got: Vec<(&str, bool)> = s
            .solids
            .iter()
            .map(|s| (s.name.as_str(), s.body.is_ok()))
            .collect();
        assert_eq!(got, [("A", true), ("B", false), ("C", true)], "{want}");
        assert_eq!(s.solids[1].body.as_ref().unwrap_err(), want);
        assert_eq!(s.solids[1].count, 1);
    }
}

#[test]
fn a_damaged_curve_is_refused_not_guessed() {
    let spline = |change: (&str, &str)| {
        let s = round_spline();
        assert!(s.contains(change.0), "{}", change.0);
        let p = Prism(vec![
            side([20.0, 0.0], &s.replace(change.0, change.1), true, true),
            straight([0.0, 20.0], [20.0, 0.0]),
        ]);
        reason(&parts(&[p]))
    };
    for (change, want) in [
        (
            ("(3,2,2,2,3)", "(3,2,2,2,2)"),
            "its knots do not fit its points",
        ),
        (
            ("(3,2,2,2,3)", "(3,3,1,2,3)"),
            "its knots do not fit its points",
        ),
        (
            ("(3,2,2,2,3)", "(3,2,2,2)"),
            "its knots do not fit its points",
        ),
        (
            ("(0.,1.,2.,3.,4.)", "(0.,1.,1.,3.,4.)"),
            "its knots do not fit its points",
        ),
        (
            ("(0.,1.,2.,3.,4.)", "(0.,1.,2.,3.,1.E300)"),
            "its knots do not fit its points",
        ),
        (
            ("B_SPLINE_CURVE(2,", "B_SPLINE_CURVE(0,"),
            "degree 0 is not supported",
        ),
        (
            ("B_SPLINE_CURVE(2,", "B_SPLINE_CURVE(26,"),
            "degree 26 is not supported",
        ),
        (
            (
                "RATIONAL_B_SPLINE_CURVE((1.0,",
                "RATIONAL_B_SPLINE_CURVE((0.0,",
            ),
            "its weights do not fit its points",
        ),
        (
            (
                "RATIONAL_B_SPLINE_CURVE((1.0,",
                "RATIONAL_B_SPLINE_CURVE((-1.0,",
            ),
            "its weights do not fit its points",
        ),
        (
            ("RATIONAL_B_SPLINE_CURVE((1.0,", "RATIONAL_B_SPLINE_CURVE(("),
            "its weights do not fit its points",
        ),
    ] {
        let got = spline(change);
        assert!(got.ends_with(want), "{change:?}: {got}");
    }
    let one = |from: P2, to: P2, curve: &str| {
        reason(&parts(&[Prism(vec![
            side(from, curve, true, true),
            straight(to, from),
        ])]))
    };
    let disc = circle([0.0, 0.0], 20.0, true);
    for (got, want) in [
        (
            one([20.0, 0.0], [0.0, 20.5], &disc),
            "a vertex lies 0.500 mm off its curve",
        ),
        (
            one([20.0, 0.0], [0.0, 20.5], &round_spline()),
            "a vertex lies 0.500 mm off its curve",
        ),
        // two vertices in one place: next to nothing or the whole circle?
        (
            one([20.0, 0.0], [20.0, 1e-6], &disc),
            "its two ends are too near to each other",
        ),
        (
            one([20.0, 0.0], [20.0, 1e-6], &round_spline()),
            "its two ends are too near to each other",
        ),
        (
            one([20.0, 0.0], [0.0, 20.0], &circle([0.0, 0.0], 0.0, true)),
            "its radius is not positive",
        ),
    ] {
        assert!(got.contains(want), "{got}");
    }
    // a curve that crosses itself in the vertex, and one that runs the other way
    let cross = "$0=POLYLINE('',($1,$2,$3,$4,$5));$1=CARTESIAN_POINT('',(-10.,0.,$z));$2=CARTESIAN_POINT('',(10.,0.,$z));\
                 $3=CARTESIAN_POINT('',(10.,10.,$z));$4=CARTESIAN_POINT('',(0.,10.,$z));$5=CARTESIAN_POINT('',(0.,-10.,$z));";
    assert!(one([0.0, 0.0], [10.0, 10.0], cross).contains("passes a vertex more than once"));
    assert!(one([10.0, 10.0], [-10.0, 0.0], cross).contains("against the direction of its curve"));
}

#[test]
fn a_sliver_of_a_closed_curve_is_never_the_whole_curve() {
    let at = |mm: f64| [20.0 * (mm / 20.0).cos(), 20.0 * (mm / 20.0).sin()];
    let sliver = |from: P2, to: P2, curve: &str| {
        Prism(vec![side(from, curve, true, true), straight(to, from)])
    };
    let disc = circle([0.0, 0.0], 20.0, true);
    // nearer to each other than two vertices may be off: at the start of the curve, across it, away from it, and side by side
    for (from, to) in [
        (at(0.0), at(0.008)),
        (at(-0.004), at(0.004)),
        (at(0.003), at(0.009)),
        (at(-0.009), at(0.009)),
        (at(5.0), at(5.008)),
        ([20.004, 0.0], [19.996, 0.0]),
        (at(0.0002), at(0.0)),
    ] {
        for curve in [&disc, &round_spline()] {
            let got = reason(&parts(&[sliver(from, to, curve)]));
            assert!(
                got.contains("too near to each other"),
                "{from:?} {to:?}: {got}"
            );
        }
    }
    // a little further apart it is the short piece the one way round and the long one the other
    for start in [-0.0125, 0.0, 5.0] {
        for curve in [&disc, &round_spline()] {
            let (a, b) = (at(start), at(start + 0.025));
            let length = |from: P2, to: P2| {
                let s = body_of_edges(&sliver(from, to, curve));
                s.windows(2).map(|w| distance(w[0], w[1])).sum::<f64>()
            };
            assert!(near(length(a, b), 0.025, 0.01), "{start}");
            assert!(near(length(b, a), 40.0 * PI, 0.1), "{start}");
        }
    }
}

/// The points of the first edge of a prism.
fn body_of_edges(p: &Prism) -> Vec<P3> {
    let b = body(&parts(std::slice::from_ref(p)));
    // the bottom comes first and runs backwards, so its last edge is the first side
    let last = b.faces[0].bounds[0].0.last().unwrap().0;
    b.edges[last].points.clone()
}

#[test]
fn a_bore_has_the_diameter_of_its_edges_or_is_refused() {
    let whole = parts(&[Prism(vec![side(
        [20.0, 0.0],
        &circle([0.0, 0.0], 20.0, true),
        true,
        true,
    )])]);
    let on = |r: &str| {
        let old = "#10297=SURFACE_OF_LINEAR_EXTRUSION('',#10210,#10264)";
        assert!(whole.contains(old));
        whole.replace(old, &format!("#10297=CYLINDRICAL_SURFACE('',#10211,{r})"))
    };
    let b = body(&on("20."));
    let round = b.faces.iter().find_map(|f| match f.surface {
        Surface::Cylinder {
            radius_mm, convex, ..
        } => Some((radius_mm, convex)),
        _ => None,
    });
    assert_eq!(round, Some((20.0, true)));
    assert_eq!(
        reason(&on("20.5")),
        "#10290 ADVANCED_FACE: an edge lies 0.500 mm off its surface"
    );
    // a flat wall has both ends of its edges on the cylinder, but not what is between them
    let half = parts(&half_disc(&|along| circle([0.0, 0.0], 20.0, along))[..1]);
    let old = "#10397=SURFACE_OF_LINEAR_EXTRUSION('',#10310,#10364)";
    assert!(half.contains(old));
    let flat = half.replace(old, "#10397=CYLINDRICAL_SURFACE('',#10211,20.)");
    assert_eq!(
        reason(&flat),
        "#10390 ADVANCED_FACE: an edge lies 20.000 mm off its surface"
    );
}

#[test]
fn a_curve_that_turns_back_along_itself_does_not_say_which_piece_an_edge_is() {
    // out to (20, 0) and back to the start
    let there = "$0=POLYLINE('',($1,$2,$1));$1=CARTESIAN_POINT('',(0.,0.,$z));$2=CARTESIAN_POINT('',(20.,0.,$z));";
    for from in [[5.0, 0.0], [19.0, 0.0], [0.5, 0.0]] {
        let p = Prism(vec![
            side(from, there, true, true),
            straight([10.0, 0.0], [10.0, 9.0]),
            straight([10.0, 9.0], from),
        ]);
        let got = reason(&parts(&[p]));
        assert!(
            got.ends_with("the curve passes a vertex more than once"),
            "{from:?}: {got}"
        );
    }
}
