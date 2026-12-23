//! The solids of a STEP file (`step::solids`): units, names, counts, faces and flattened edges, all against numbers known from the
//! design. Files come from two sides: `data/step/*.step` were written by OpenCascade (its `README.md` says what they hold), and
//! `build.rs` writes solids by hand, so that each curve, flag and damage is under control (`by_hand.rs`; units, names
//! and counts in `structure.rs`, limits in `limits.rs`). The text format is in `step_read.rs`.
use patiocnc_core::step::curves::Edge;
use patiocnc_core::step::geometry::{Surface, P3};
use patiocnc_core::step::part21::Table;
use patiocnc_core::step::solids::{read, Body, Solids};
use patiocnc_core::step::TOL_MM;
use std::f64::consts::{FRAC_PI_4, PI, TAU};

mod build;
mod by_hand;
mod limits;
mod structure;

fn solids(text: &str) -> Result<Solids, String> {
    read(&Table::read(text.as_bytes()).unwrap())
}

fn fixture(name: &str) -> String {
    let p = format!("{}/tests/data/step/{name}.step", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(p).unwrap()
}

/// The body of the only solid of a file.
fn body(text: &str) -> Body {
    let mut s = solids(text).unwrap();
    assert_eq!((s.solids.len(), s.warnings.len()), (1, 0));
    s.solids.remove(0).body.unwrap()
}

/// Why the only solid of a file is refused.
fn reason(text: &str) -> String {
    let mut s = solids(text).unwrap();
    assert_eq!(s.solids.len(), 1);
    s.solids.remove(0).body.unwrap_err()
}

fn distance(a: P3, b: P3) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

fn to_polyline(p: P3, line: &[P3]) -> f64 {
    line.windows(2)
        .map(|w| {
            let d: P3 = std::array::from_fn(|i| w[1][i] - w[0][i]);
            let l: f64 = d.iter().map(|v| v * v).sum();
            let t: f64 = (0..3).map(|i| (p[i] - w[0][i]) * d[i]).sum::<f64>() / l.max(1e-300);
            let t = t.clamp(0.0, 1.0);
            distance(p, std::array::from_fn(|i| w[0][i] + d[i] * t))
        })
        .fold(f64::INFINITY, f64::min)
}

/// Checks both ways that `edge` is the curve `at` over 0..1: every place of the curve lies within the tolerance of the edge, and
/// every point of the edge on the curve, in order from the one end to the other.
fn is_curve(edge: &Edge, at: impl Fn(f64) -> P3) {
    const N: usize = 4000;
    let curve: Vec<P3> = (0..=N).map(|i| at(i as f64 / N as f64)).collect();
    let far = curve
        .iter()
        .map(|p| to_polyline(*p, &edge.points))
        .fold(0.0, f64::max);
    assert!(far <= TOL_MM, "the edge leaves the curve by {far}");
    let mut last = 0;
    for p in &edge.points {
        // the nearest place from the last one on
        let ahead = last..=(last + N / 3).min(N);
        let k = ahead
            .min_by(|a, b| distance(curve[*a], *p).total_cmp(&distance(curve[*b], *p)))
            .unwrap();
        let off = to_polyline(*p, &curve[k.saturating_sub(1)..=(k + 1).min(N)]);
        assert!(off < 1e-3, "point {p:?} lies {off} off the curve");
        last = k;
    }
    let ends = [edge.points[0], *edge.points.last().unwrap()];
    assert!(distance(ends[0], at(0.0)) < 1e-6 && distance(ends[1], at(1.0)) < 1e-6);
}

/// Twice the area vector of a closed row of points.
fn area(points: &[P3]) -> P3 {
    let mut a = [0.0; 3];
    for (i, p) in points.iter().enumerate() {
        let q = points[(i + 1) % points.len()];
        a[0] += p[1] * q[2] - p[2] * q[1];
        a[1] += p[2] * q[0] - p[0] * q[2];
        a[2] += p[0] * q[1] - p[1] * q[0];
    }
    a
}

/// The flat faces at right angles to Z: height, whether they face up, and their area. A hole counts negative, so this checks the
/// direction of every bound against the face's normal too.
fn floors(b: &Body) -> Vec<(f64, bool, f64)> {
    let mut out: Vec<(f64, bool, f64)> = b
        .faces
        .iter()
        .filter_map(|f| match f.surface {
            Surface::Plane { origin, normal } if normal[2].abs() > 0.999 => {
                let a: f64 = f.bounds.iter().map(|w| area(&b.points(w))[2] / 2.0).sum();
                Some((origin[2], normal[2] > 0.0, a * normal[2]))
            }
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// ---- files written by OpenCascade

#[test]
fn millimetre_inch_and_metre_files_give_the_same_solid() {
    let files = ["plate_mm", "plate_inch", "plate_metre"].map(|n| {
        let mut s = solids(&fixture(n)).unwrap();
        assert_eq!((s.solids.len(), s.warnings.len()), (1, 0));
        let s = s.solids.remove(0);
        assert_eq!((s.name.as_str(), s.count), ("Plate", 1));
        s.body.unwrap()
    });
    let mm = &files[0];
    assert_eq!((mm.faces.len(), mm.edges.len()), (20, 48));
    for other in &files[1..] {
        assert_eq!((other.faces.len(), other.edges.len()), (20, 48));
        for (a, b) in mm.edges.iter().zip(&other.edges) {
            assert_eq!(a.points.len(), b.points.len());
            assert!(a
                .points
                .iter()
                .zip(&b.points)
                .all(|(p, q)| distance(*p, *q) < 1e-6));
            assert_eq!(a.arc.is_some(), b.arc.is_some());
            if let (Some(a), Some(b)) = (a.arc, b.arc) {
                assert!(distance(a.centre, b.centre) < 1e-6 && distance(a.axis, b.axis) < 1e-9);
                assert!(near(a.radius_mm, b.radius_mm, 1e-6));
            }
        }
        for (a, b) in mm.faces.iter().zip(&other.faces) {
            assert_eq!(
                std::mem::discriminant(&a.surface),
                std::mem::discriminant(&b.surface)
            );
            let edges = |f: &patiocnc_core::step::solids::Face| -> Vec<Vec<(usize, bool)>> {
                f.bounds.iter().map(|b| b.0.clone()).collect()
            };
            assert_eq!(edges(a), edges(b));
        }
    }
}

#[test]
fn the_faces_of_a_plate_have_the_drawn_heights_areas_and_radii() {
    let b = body(&fixture("plate_mm"));
    let corner = |r: f64| (4.0 - PI) / 4.0 * r * r;
    let circle = |d: f64| PI * d * d / 4.0;
    let outline = 120.0 * 80.0 - 2.0 * corner(10.0);
    let pocket = 40.0 * 30.0 - 4.0 * corner(5.0);
    let want = [
        (0.0, false, outline - circle(5.0)),
        (6.0, true, circle(8.0)),
        (12.0, true, pocket),
        (18.0, true, outline - pocket - circle(5.0) - circle(8.0)),
    ];
    let got = floors(&b);
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (g, w) in got.iter().zip(want) {
        // an area is as exact as its boundary: at most the tolerance along its length
        assert!(
            near(g.0, w.0, 1e-9) && g.1 == w.1 && near(g.2, w.2, 2.0),
            "{g:?} {w:?}"
        );
    }
    let mut round: Vec<(f64, bool)> = b
        .faces
        .iter()
        .filter_map(|f| match f.surface {
            Surface::Cylinder {
                radius_mm, convex, ..
            } => Some((radius_mm, convex)),
            _ => None,
        })
        .collect();
    round.sort_by(|a, b| a.0.total_cmp(&b.0));
    // the two bores and the corners of the pocket have the material around them, the corners of the plate inside
    let want = [
        (2.5, false),
        (4.0, false),
        (5.0, false),
        (5.0, false),
        (5.0, false),
        (5.0, false),
        (10.0, true),
        (10.0, true),
    ];
    assert!(
        round.len() == want.len()
            && round
                .iter()
                .zip(want)
                .all(|(g, w)| near(g.0, w.0, 1e-9) && g.1 == w.1),
        "{round:?}"
    );
}

#[test]
fn a_nested_assembly_multiplies_its_counts() {
    // 3 cabinets of 2 sides and 4 shelves with 2 pins each, and one loose shelf
    let s = solids(&fixture("cabinets")).unwrap();
    assert!(s.warnings.is_empty(), "{:?}", s.warnings);
    let mut got: Vec<(&str, u32)> = s
        .solids
        .iter()
        .map(|s| (s.name.as_str(), s.count))
        .collect();
    got.sort_unstable();
    assert_eq!(got, [("Pin", 24), ("Shelf", 13), ("Side é", 6)]);
    assert!(s.solids.iter().all(|s| s.body.is_ok()));
    // each solid in its own coordinates
    for s in &s.solids {
        let f = floors(s.body.as_ref().unwrap());
        assert_eq!(f.len(), 2);
        let t = if s.name == "Pin" { 20.0 } else { 18.0 };
        assert!(near(f[0].0, 0.0, 1e-9) && near(f[1].0, t, 1e-9));
    }
}

#[test]
fn an_ellipse_a_rational_and_a_free_spline_from_opencascade_are_exact() {
    let s = solids(&fixture("curves")).unwrap();
    let names: Vec<&str> = s.solids.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Ellipse", "Half round", "Free form"]);
    let b: Vec<&Body> = s.solids.iter().map(|s| s.body.as_ref().unwrap()).collect();
    let bent = |b: &Body| -> Vec<Edge> {
        let mut e: Vec<Edge> = b
            .edges
            .iter()
            .filter(|e| e.points.len() > 2)
            .cloned()
            .collect();
        e.sort_by(|a, b| a.points[0][2].total_cmp(&b.points[0][2]));
        e
    };
    let e = bent(b[0]);
    assert_eq!(e.len(), 2);
    is_curve(&e[0], |t| {
        [30.0 * (TAU * t).cos(), 12.0 * (TAU * t).sin(), 0.0]
    });
    let e = bent(b[1]);
    assert_eq!(e.len(), 2);
    is_curve(&e[1], |t| {
        [100.0 + 20.0 * (PI * t).cos(), 20.0 * (PI * t).sin(), 5.0]
    });
    let e = bent(b[2]);
    assert_eq!(e.len(), 2);
    // it was drawn through these points
    for (x, y) in [
        (200.0, 0.0),
        (215.0, 18.0),
        (235.0, 10.0),
        (250.0, 25.0),
        (270.0, 0.0),
    ] {
        assert!(to_polyline([x, y, 0.0], &e[0].points) <= TOL_MM);
    }
}

#[test]
fn cones_balls_hollows_and_rounded_edges_are_read_and_told_apart() {
    let s = solids(&fixture("shapes")).unwrap();
    assert!(s.warnings.is_empty());
    let get = |n: &str| {
        let f = s.solids.iter().find(|s| s.name == n).unwrap();
        f.body.as_ref().unwrap()
    };
    let cone = get("Countersunk")
        .faces
        .iter()
        .find_map(|f| match f.surface {
            Surface::Cone {
                half_angle_rad,
                convex,
                ..
            } => Some((half_angle_rad, convex)),
            _ => None,
        })
        .unwrap();
    assert!(near(cone.0, FRAC_PI_4, 1e-9) && !cone.1);
    let other = |b: &Body| {
        b.faces
            .iter()
            .filter(|f| f.surface == Surface::Other)
            .count()
    };
    // the eight corners of the slat
    assert_eq!((get("Slat").faces.len(), other(get("Slat"))), (26, 8));
    let ball = get("Ball");
    assert_eq!((ball.faces.len(), other(ball)), (1, 1));
    // the faces of the hollow look into it: its floor faces up and its ceiling down
    let f = floors(get("Hollow"));
    let got: Vec<(f64, bool)> = f.iter().map(|f| (f.0.round(), f.1)).collect();
    assert_eq!(
        got,
        [(0.0, false), (10.0, true), (20.0, false), (30.0, true)]
    );
    assert!(near(f[1].2, 100.0, 1e-6) && near(f[2].2, 100.0, 1e-6));
}

#[test]
fn a_round_edge_that_is_rounded_faces_the_way_its_neighbours_do() {
    let s = solids(&fixture("rims")).unwrap();
    let disc = |r: f64| PI * r * r;
    let block = 3600.0;
    for (name, want) in [
        (
            "Round top",
            vec![(0.0, false, disc(98.0)), (18.0, true, disc(98.0))],
        ),
        (
            "Rounded bore",
            vec![
                (0.0, false, block - disc(12.0)),
                (18.0, true, block - disc(12.0)),
            ],
        ),
        (
            "Bowl",
            vec![
                (0.0, false, block),
                (8.0, true, disc(8.0)),
                (18.0, true, block - disc(10.0)),
            ],
        ),
        (
            "Boss",
            vec![
                (0.0, false, block),
                (18.0, true, block - disc(12.0)),
                (30.0, true, disc(10.0)),
            ],
        ),
    ] {
        let b = s.solids.iter().find(|s| s.name == name).unwrap();
        let b = b.body.as_ref().unwrap_or_else(|e| panic!("{name}: {e}"));
        let got = floors(b);
        assert_eq!(got.len(), want.len(), "{name}");
        for (g, w) in got.iter().zip(&want) {
            assert!(
                near(g.0, w.0, 1e-6) && g.1 == w.1 && near(g.2, w.2, 5.0),
                "{name}: {g:?} {w:?}"
            );
        }
        // the bore is hollow and the disc and the boss are not
        for f in &b.faces {
            if let Surface::Cylinder { convex, .. } = f.surface {
                assert_eq!(convex, matches!(name, "Round top" | "Boss"), "{name}");
            }
        }
        let mut ways = vec![[0; 2]; b.edges.len()];
        for (e, forwards) in b.faces.iter().flat_map(|f| &f.bounds).flat_map(|w| &w.0) {
            ways[*e][usize::from(*forwards)] += 1;
        }
        assert!(ways.iter().all(|w| *w == [1, 1]), "{name}: {ways:?}");
        // each bound still runs from edge to edge
        for w in b.faces.iter().flat_map(|f| &f.bounds) {
            let ends = |&(e, forwards): &(usize, bool)| {
                let p = &b.edges[e].points;
                let e = [p[0], p[p.len() - 1]];
                [e[usize::from(!forwards)], e[usize::from(forwards)]]
            };
            for (i, e) in w.0.iter().enumerate() {
                let next = ends(&w.0[(i + 1) % w.0.len()]);
                assert!(distance(ends(e)[1], next[0]) < 1e-6, "{name}");
            }
        }
    }
}

#[test]
fn a_wrong_flag_on_a_face_that_has_a_side_is_refused() {
    // every face of the plate is flat or round, so each flag of a face or a bound counts
    let whole = fixture("plate_mm");
    let mut flags = 0;
    for kind in ["ADVANCED_FACE(", "FACE_BOUND("] {
        for (at, _) in whole.match_indices(kind) {
            let end = at + whole[at..].find(");").unwrap();
            let mut s = whole.clone();
            let new = if s[..end].ends_with(".T.") {
                ".F."
            } else {
                ".T."
            };
            s.replace_range(end - 3..end, new);
            let got = reason(&s);
            assert!(
                got.ends_with("its bounds go round it the wrong way")
                    || got.contains("do not face the same way"),
                "{}: {got}",
                &whole[at..end]
            );
            flags += 1;
        }
    }
    assert!(flags >= 40, "{flags}");
}
