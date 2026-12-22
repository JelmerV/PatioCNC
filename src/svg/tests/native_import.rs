//! The curve-keeping SVG import (CV2c).
use super::super::*;
use crate::curve::Seg;

fn keep(svg: &str) -> Imported {
    import_with(svg.as_bytes(), true).unwrap()
}

fn page(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{body}</svg>"#
    )
}

#[test]
fn off_by_default() {
    let svg = page(r#"<path d="M10 10 C 30 0, 50 0, 70 10 Z"/>"#);
    let r = import(svg.as_bytes()).unwrap();
    assert!(r.loops.iter().all(|l| !l.is_native()));
}

#[test]
fn the_option_passes_through_the_registry_gzipped_too() {
    use std::io::Write;
    let svg = page(r#"<path d="M10 10 C 30 0, 50 0, 70 10 Z"/>"#);
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(svg.as_bytes()).unwrap();
    let gz = z.finish().unwrap();
    let opts = crate::imports::Options { keep_curves: true };
    for (name, bytes) in [("x.svg", svg.as_bytes().to_vec()), ("x.svgz", gz)] {
        let get = |o: &crate::imports::Options| {
            crate::imports::decode_with(crate::imports::FORMATS, name, bytes.clone(), o)
                .and_then(crate::imports::drawing)
                .unwrap()
        };
        assert!(get(&opts).loops[0].is_native(), "{name}");
        // on by default since CV4b; `keep_curves: false` reads it as before
        assert!(
            get(&Default::default()).loops[0].is_native(),
            "{name}: on by default"
        );
        let off = crate::imports::Options { keep_curves: false };
        assert!(!get(&off).loops[0].is_native(), "{name}: off when asked");
    }
}

#[test]
fn cubics_and_lines_are_kept_as_drawn() {
    let r = keep(&page(
        r#"<path d="M10 10 C 30 0, 50 0, 70 10 L 70 60 Z M20 80 Q 40 95 60 80"/>"#,
    ));
    assert_eq!(r.loops.len(), 2);
    let n = r.loops[0].native().unwrap();
    let c = n.contour();
    assert!(c.closed);
    assert!(matches!(c.segs[0], Seg::Cubic { .. }) && matches!(c.segs[1], Seg::Line { .. }));
    // the page is 100 mm high: SVG y 10 is 90 mm up
    assert!(
        (c.start[0] - 10.0).abs() < 1e-5 && (c.start[1] - 90.0).abs() < 1e-5,
        "{:?}",
        c.start
    );
    let Seg::Cubic { c1, .. } = c.segs[0] else {
        unreachable!()
    };
    assert!((c1[0] - 30.0).abs() < 1e-5 && (c1[1] - 100.0).abs() < 1e-5);
    // the quadratic, raised exactly to a cubic, open
    let q = r.loops[1].native().unwrap().contour();
    assert!(!q.closed);
    let Seg::Cubic { c1, c2, to } = q.segs[0] else {
        panic!("{q:?}")
    };
    for (a, e) in [
        (c1, [20.0 + 40.0 / 3.0, 20.0 - 30.0 / 3.0]),
        (c2, [60.0 - 40.0 / 3.0, 20.0 - 30.0 / 3.0]),
        (to, [60.0, 20.0]),
    ] {
        assert!(
            (a[0] - e[0]).abs() < 1e-5 && (a[1] - e[1]).abs() < 1e-5,
            "{a:?} {e:?}"
        );
    }
    // only rounding is spent: no warning
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert!(n.error_bound().unwrap_or(0.0) < 1e-4);
}

#[test]
fn arcs_come_back_as_arcs() {
    // a path arc of a quarter turn, radius 20, and a rounded rectangle: usvg hands over cubics; each is an arc again
    let r = keep(&page(
        r#"<path d="M10 50 A 20 20 0 0 1 30 30 L 30 50 Z"/><rect x="50" y="50" width="40" height="30" rx="6"/>"#,
    ));
    assert_eq!(r.loops.len(), 2);
    for l in &r.loops {
        let c = l.native().unwrap().contour();
        assert!(
            c.segs.iter().all(|s| !matches!(s, Seg::Cubic { .. })),
            "{c:?}"
        );
        assert!(c.segs.iter().any(|s| matches!(s, Seg::Arc { .. })));
    }
    // the quarter arc: centre (30, 50) in mm, radius 20, every point of the arc on the circle
    let c = r.loops[0].native().unwrap().contour();
    let Seg::Arc { to, bulge } = c.segs[0] else {
        panic!("{c:?}")
    };
    let g = crate::curve::arc_geom(c.start, to, bulge);
    let (o, rad) = (g.center, g.radius);
    assert!(
        (rad - 20.0).abs() < 1e-4 && (o[0] - 30.0).abs() < 1e-4 && (o[1] - 50.0).abs() < 1e-4,
        "{o:?} {rad}"
    );
    // the file has no cubics of its own: the arcs are what it meant, and there is nothing to report
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

/// A `circle` element becomes the exact circle, two half arcs as the Circle tool draws it (CV4b): Bore and Drill know it.
#[test]
fn a_circle_becomes_an_exact_circle() {
    let r = keep(&page(r#"<circle cx="50" cy="50" r="10"/>"#));
    assert_eq!(r.loops.len(), 1);
    let l = &r.loops[0];
    assert!(crate::shapes::is_circle(l) && l.is_native() && l.cr.is_none());
    let n = l.native().unwrap();
    let (c, rad) = n.contour().circle().unwrap();
    assert!((c[0] - 50.0).abs() < 1e-4 && (c[1] - 50.0).abs() < 1e-4 && (rad - 10.0).abs() < 1e-4);
    assert_eq!(
        n.contour(),
        &crate::curve::Contour::circle_of(c, rad).unwrap(),
        "the Circle tool's form"
    );
    // the file has no cubics of its own: the arcs are exact up to f32 rounding (the snap's own allowance for it)
    assert!(
        n.error_bound().unwrap_or(0.0) < 0.001,
        "{:?}",
        n.error_bound()
    );
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn arcs_in_a_file_with_cubics_carry_the_snap_bound() {
    // the file has its own cubic too: the snapped arc may stand for a cubic the file meant, off by up to 2.7e-4 r
    // (the bound kept is twice that, the margin `arc_cubic_rel_err` keeps)
    let r = keep(&page(
        r#"<path d="M10 50 A 20 20 0 0 1 30 30 L 30 50 Z"/><path d="M60 60 C 70 50, 80 50, 90 60"/><path d="M10 90 C 20 80, 40 99, 50 90"/>"#,
    ));
    let n = r.loops[0].native().unwrap();
    let ce = n.error_bound().unwrap();
    assert!(ce > 0.0108 && ce < 0.0116, "{ce}");
    // the file's cubics are no pieces of an ellipse as usvg cuts one (CV4b): the second's arms do not add up along its
    // chord; the first's do with a sweep of 0, a quadratic raised (its distance from such an arc is nothing). Both are
    // known within rounding, where CV2c gave them the reader's 0.2 mm.
    for l in &r.loops[1..] {
        let cubic = l.native().unwrap().error_bound().unwrap_or(0.0);
        assert!(cubic < 5e-4, "{cubic}");
    }
    assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
    assert!(
        r.warnings[0].starts_with("1 shape") && r.warnings[0].contains("0.01"),
        "{:?}",
        r.warnings
    );
}

/// An ellipse stays cubics, each within its own distance from the ellipse: the unit arc's bound (twice the exact) times
/// the largest radius, 30 × 0.000545 for kurbo's quarter pieces, not the reader's 0.2 mm.
#[test]
fn an_ellipse_stays_cubics_within_their_distance_from_it() {
    let r = keep(&page(r#"<ellipse cx="50" cy="50" rx="30" ry="10"/>"#));
    let n = r.loops[0].native().unwrap();
    assert!(n
        .contour()
        .segs
        .iter()
        .all(|s| matches!(s, Seg::Cubic { .. })));
    let want = 30.0 * crate::curve::arc_cubic_rel_err(std::f64::consts::FRAC_PI_2);
    let ce = n.error_bound().unwrap();
    assert!(ce >= want && ce < want * 1.01, "{ce} {want}");
    // every point of the cubics is within half that of the ellipse (the exact maximum)
    let c = n.contour();
    let mut worst = 0.0f64;
    for i in 0..c.segs.len() {
        for k in 0..=64 {
            let p = c.eval(i, k as f64 / 64.0).unwrap();
            let (x, y) = ((p[0] - 50.0) / 30.0, (p[1] - 50.0) / 10.0);
            // distance to the ellipse, to first order: |F| / |∇F| for F = x² + y² − 1
            let g = (2.0 * x / 30.0).hypot(2.0 * y / 10.0);
            worst = worst.max((x * x + y * y - 1.0).abs() / g);
        }
    }
    assert!(worst <= ce / 2.0 + 1e-4, "{worst} {ce}");
    assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
}

/// The repository's sample drawing (a heart of cubics, a circle, a rounded square and text, no ids): with curves kept
/// nothing is known less well than the source share of the default accuracy (0.005 mm), where CV2c gave the heart and the
/// letters the reader's 0.2 mm.
#[test]
fn the_sample_drawing_stays_within_the_source_share() {
    let r = keep(include_str!("../../../tests/data/sample.svg"));
    assert!(r.loops.iter().all(|l| l.is_native()), "every shape a curve");
    let worst = r
        .loops
        .iter()
        .filter_map(|l| l.native()?.error_bound())
        .fold(0.0, f64::max);
    assert!(worst <= 0.005, "{worst}");
    assert!(
        r.loops.iter().any(crate::shapes::is_circle),
        "the circle is a circle"
    );
}

/// The test of [`super::super::native::piece_of_ellipse`]: kurbo's pieces of a circle and of a turned ellipse pass, with
/// their bound; S curves and cubics whose arms are too long or short do not.
#[test]
fn pieces_of_an_ellipse_are_told_from_other_cubics() {
    use super::super::native::piece_of_ellipse;
    let k = 4.0 / 3.0 * (std::f64::consts::PI / 8.0).tan();
    let unit = [[1.0, 0.0], [1.0, k], [k, 1.0], [0.0, 1.0]];
    // the unit quarter under a stretch of 7 by 2 and a turn of 0.3 rad
    let (s, c) = 0.3f64.sin_cos();
    let m = |p: [f64; 2]| {
        let (x, y) = (7.0 * p[0], 2.0 * p[1]);
        [c * x - s * y + 5.0, s * x + c * y - 3.0]
    };
    let q = unit.map(m);
    let e = piece_of_ellipse(q[0], q[1], q[2], q[3], 1e-9).expect("a piece");
    let want = 7.0 * crate::curve::arc_cubic_rel_err(std::f64::consts::FRAC_PI_2);
    assert!(e >= want && e < want * 1.001, "{e} {want}");
    // an S curve, arms too long, arms too short: the file's own
    assert_eq!(
        piece_of_ellipse([0.0, 0.0], [1.0, 1.0], [2.0, -1.0], [3.0, 0.0], 1e-9),
        None
    );
    assert_eq!(
        piece_of_ellipse([0.0, 0.0], [0.0, 2.0], [3.0, 2.0], [3.0, 0.0], 1e-9),
        None
    );
    assert_eq!(
        piece_of_ellipse([0.0, 0.0], [0.0, 0.1], [3.0, 0.1], [3.0, 0.0], 1e-9),
        None
    );
    // a quadratic raised to a cubic: a sweep of 0
    let e = piece_of_ellipse([0.0, 0.0], [1.0, 2.0], [2.0, 2.0], [3.0, 0.0], 1e-9).expect("passes");
    assert!(e < 1e-9, "{e}");
}

#[test]
fn transforms_and_units_are_applied_in_double_precision() {
    // 1 user unit = 2 mm, then rotated 90° and moved: the cubic's points land where the composed map puts them
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="200mm" viewBox="0 0 100 100">
        <g transform="translate(50 50) rotate(90)"><path d="M0 0 C 10 0, 20 10, 20 20"/></g></svg>"#;
    let r = keep(svg);
    let c = r.loops[0].native().unwrap().contour();
    // (x, y) user → (50 − y, 50 + x) user → mm (2·(50 − y), 200 − 2·(50 + x))
    let mm = |x: f64, y: f64| [2.0 * (50.0 - y), 200.0 - 2.0 * (50.0 + x)];
    let Seg::Cubic { c1, c2, to } = c.segs[0] else {
        panic!("{c:?}")
    };
    for (a, e) in [
        (c.start, mm(0.0, 0.0)),
        (c1, mm(10.0, 0.0)),
        (c2, mm(20.0, 10.0)),
        (to, mm(20.0, 20.0)),
    ] {
        assert!(
            (a[0] - e[0]).abs() < 1e-4 && (a[1] - e[1]).abs() < 1e-4,
            "{a:?} {e:?}"
        );
    }
}

#[test]
fn the_shapes_are_those_of_the_plain_import() {
    let svg = page(
        r#"<path d="M10 10 C 30 0, 50 0, 70 10 S 90 40, 70 60 Z M20 20 L 40 20 L 40 40"/><path d="M0 90 L 50 90"/>
           <ellipse cx="50" cy="50" rx="30" ry="10"/><circle cx="10" cy="80" r="3"/>"#,
    );
    let (a, b) = (import(svg.as_bytes()).unwrap(), keep(&svg));
    assert_eq!(a.loops.len(), b.loops.len());
    for (x, y) in a.loops.iter().zip(&b.loops) {
        assert_eq!(x.c, y.c);
        // the app's circle is the exact circle with curves kept (CV4b)
        assert_eq!(x.cr.is_some(), crate::shapes::is_circle(y));
    }
    assert_eq!(b.loops.iter().filter(|l| l.is_native()).count(), 5);
}

#[test]
fn the_budget_refuses_the_import() {
    let svg = page(
        r#"<path d="M10 10 C 30 0, 50 0, 70 10 Z"/><path d="M10 50 C 30 40, 50 40, 70 50 Z"/>"#,
    );
    let one = keep(&svg).loops[0].native().unwrap().cost();
    assert!(import_limited(svg.as_bytes(), true, 2 * one + 10).is_ok());
    let e = import_limited(svg.as_bytes(), true, one + 1).err().unwrap();
    assert!(e.contains("more points than a project can hold"), "{e}");
    // without keeping curves there is nothing to refuse
    assert!(import_limited(svg.as_bytes(), false, 0).is_ok());
}

#[test]
fn the_source_scan_finds_arcs_and_cubics() {
    let s = |b: &str| native::Sources::scan(page(b).as_bytes()).all;
    assert!(!s(r#"<path d="M0 0 L 10 10e1 Z"/><rect width="5" height="5" rx="0"/>"#).arcs);
    assert!(!s(r#"<path d="M0 0 L 10 10e1 Z"/>"#).cubics);
    assert!(s(r#"<circle r="2"/>"#).arcs && s(r#"<rect width="5" height="5" rx="1"/>"#).arcs);
    assert!(s(r#"<rect width="5" height="5" style="rx:1"/>"#).arcs);
    assert!(s(r#"<style>rect { rx: 1 }</style><rect width="5" height="5"/>"#).arcs);
    assert!(s(r#"<path d="m0 0 a 5 5 0 0 1 5 5"/>"#).arcs);
    assert!(s(r#"<path d="M0 0 c 5 5 5 5 5 5"/>"#).cubics && s(r#"<text>a</text>"#).cubics);
    let u = native::Sources::scan(&[0xff, 0xfe]).all;
    assert!(u.arcs && u.cubics);
    // by id: a shape element's own; an id used twice, or of something else, is judged by the file
    let f = native::Sources::scan(
        page(r#"<circle id="c" r="2"/><path id="p" d="M0 0 C 1 1 2 2 3 3"/><path id="q" d="M0 0 L 1 1"/>
            <path id="d" d="M0 0 L 1 1"/><g id="d"/><g id="g"/>"#)
        .as_bytes(),
    );
    let both = native::Source {
        arcs: true,
        cubics: true,
    };
    assert_eq!(
        f.of("c"),
        native::Source {
            arcs: true,
            cubics: false
        }
    );
    assert_eq!(
        f.of("p"),
        native::Source {
            arcs: false,
            cubics: true
        }
    );
    assert_eq!(f.of("q"), native::Source::default());
    assert_eq!(
        (f.of("d"), f.of("g"), f.of(""), f.of("none")),
        (both, both, both, both)
    );
}

#[test]
fn each_element_with_an_id_is_judged_by_its_own_source() {
    // the same file as the snap-bound test, but every element named (as Inkscape writes them): the arc came from an arc
    // and the cubic is the file's own, so both are exact up to f32 rounding (a few 1e-4 mm on a 100 mm page, around a
    // snapped arc) and nothing is reported
    let r = keep(&page(
        r#"<path id="a" d="M10 50 A 20 20 0 0 1 30 30 L 30 50 Z"/><path id="b" d="M60 60 C 70 50, 80 50, 90 60"/>"#,
    ));
    let c = r.loops[0].native().unwrap().contour();
    assert!(matches!(c.segs[0], Seg::Arc { .. }), "{c:?}");
    let ces: Vec<_> = r
        .loops
        .iter()
        .map(|l| l.native().unwrap().error_bound())
        .collect();
    assert!(ces.iter().all(|e| e.unwrap_or(0.0) < 5e-4), "{ces:?}");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn as_arc_finds_the_standard_cubic_of_an_arc_only() {
    // the standard cubic of the quarter circle of radius 10 about the origin, from (10, 0) counter-clockwise
    let h = 4.0 / 3.0 * (std::f64::consts::FRAC_PI_8).tan() * 10.0;
    let (p0, c1, c2, p3) = ([10.0, 0.0], [10.0, h], [h, 10.0], [0.0, 10.0]);
    let (bulge, snap, _) = native::as_arc(p0, c1, c2, p3, 1e-9).unwrap();
    assert!((bulge - (std::f64::consts::FRAC_PI_8).tan()).abs() < 1e-12);
    // twice the exact 2.7e-4 r
    assert!(snap > 0.0054 && snap < 0.0055, "{snap}");
    // clockwise: the bulge turns negative
    assert!(native::as_arc(p3, c2, c1, p0, 1e-9).unwrap().0 < 0.0);
    // a handle off by more than the tolerance, or a turn past a quarter, is no arc
    assert!(native::as_arc(p0, [10.0, h + 1e-3], c2, p3, 1e-6).is_none());
    assert!(native::as_arc([10.0, 0.0], [10.0, 10.0], [-10.0, 10.0], [-10.0, 0.0], 1e-6).is_none());
}

#[test]
fn closure_and_layers_follow_the_polylines() {
    // a path that ends where it starts without Z is closed, as its polyline is; layers are kept
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="100mm" height="100mm" viewBox="0 0 100 100">
        <g id="l1" inkscape:groupmode="layer" inkscape:label="Cut"><path d="M10 10 L 50 10 C 60 20, 60 30, 10 10"/></g></svg>"#;
    let r = keep(svg);
    assert_eq!(r.loops.len(), 1);
    let l = &r.loops[0];
    assert!(l.closed() && l.native().unwrap().contour().closed);
    assert_eq!(l.lay, Some(LayerId::from_wire(1)));
}

#[test]
fn text_keeps_the_polylines_of_the_plain_import() {
    // glyph outlines depend on the fonts installed (with none, as on a bare CI host, there are no shapes and this checks
    // only that nothing fails): whatever they are, the same shapes come out, each kept or named
    let svg = page(r#"<text x="10" y="50" font-size="20">Ob</text>"#);
    let (a, b) = (import(svg.as_bytes()).unwrap(), keep(&svg));
    assert_eq!(a.loops.len(), b.loops.len());
    let lost = b.loops.iter().filter(|l| !l.is_native()).count();
    assert!(
        lost == 0 || b.warnings.iter().any(|w| w.contains("imported as")),
        "{:?}",
        b.warnings
    );
}

#[test]
fn hostile_input_keeps_the_polyline_or_fails_cleanly() {
    // coordinates far past the range a contour can hold: the shape stays a polyline and is named; the next one is kept
    let svg =
        page(r#"<path d="M0 0 C 1e30 0, 1e30 10, 0 10 Z"/><path d="M10 10 L 20 10 L 20 20 Z"/>"#);
    let (a, r) = (import(svg.as_bytes()).unwrap(), keep(&svg));
    assert_eq!(a.loops.len(), r.loops.len());
    assert_eq!(
        r.loops.iter().map(|l| l.is_native()).collect::<Vec<_>>(),
        [false, true]
    );
    assert_eq!(r.warnings.len(), 1);
    assert!(
        r.warnings[0].starts_with("1 shape was imported as a polyline"),
        "{:?}",
        r.warnings
    );
    // a broken file: the same error as without keeping curves
    for bad in [
        &b"not an svg"[..],
        b"<svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0 C",
    ] {
        let (x, y) = (import(bad), import_with(bad, true));
        assert!(x.is_err() && x.err() == y.err());
    }
}

/// A page with the SVG, XLink and XML namespaces declared.
fn ns_page(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:svg="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100mm" height="100mm" viewBox="0 0 100 100">{body}</svg>"#
    )
}

#[test]
fn namespaced_attributes_are_read_as_usvg_reads_them() {
    // an elliptic arc stays cubics within its distance from the ellipse (CV4b), however its attributes are spelled: an
    // arc's source must be read for its cubics to count as pieces of an ellipse (a 30 × 10 half ellipse, an 8 × 4 corner)
    let ellipse_bound = |body: &str| {
        let r = keep(&ns_page(body));
        let last = r.loops.last().unwrap();
        let ce = last.native().unwrap().error_bound().unwrap();
        assert!((0.004..0.02).contains(&ce), "{body}: {ce}");
        assert_eq!(r.warnings.len(), 1, "{body}: {:?}", r.warnings);
    };
    ellipse_bound(r#"<path d="M10 50 A 30 10 0 0 1 70 50 L 70 60 Z"/>"#);
    ellipse_bound(r#"<path svg:d="M10 50 A 30 10 0 0 1 70 50 L 70 60 Z"/>"#);
    ellipse_bound(r#"<rect x="10" y="10" width="40" height="30" xlink:rx="8" xlink:ry="4"/>"#);
    // usvg names the path "p" from xml:id: the line that is also "p" must not speak for it
    ellipse_bound(
        r#"<line id="p" x1="0" y1="0" x2="5" y2="5"/><path xml:id="p" d="M10 50 A 30 10 0 0 1 70 50 L 70 60 Z"/>"#,
    );
}

#[test]
fn every_rounded_corner_comes_back_as_an_arc() {
    // quarter turns measured from f32 points come out a little over a quarter: each corner must still be an arc
    let mut body = String::new();
    for i in 0..60 {
        let (x, rx) = (1.0 + (i % 10) as f64 * 9.7, 0.5 + i as f64 * 0.37);
        let y = 1.0 + (i / 10) as f64 * 16.3;
        body += &format!(
            r#"<rect id="r{i}" x="{x}" y="{y}" width="8.3" height="{}" rx="{}"/>"#,
            2.0 * rx.min(4.0) + 3.1,
            rx.min(4.15)
        );
    }
    let r = keep(&page(&body));
    assert_eq!(r.loops.len(), 60);
    for l in &r.loops {
        let c = l.native().unwrap().contour();
        let arcs = c
            .segs
            .iter()
            .filter(|s| matches!(s, Seg::Arc { .. }))
            .count();
        assert!(
            arcs >= 4 && c.segs.iter().all(|s| !matches!(s, Seg::Cubic { .. })),
            "{c:?}"
        );
    }
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn the_ellipse_bound_follows_a_group_scale() {
    // an ellipse drawn 10 × 10.5 and scaled 3 × 1: its widest radius is 30 mm, and kurbo's quarter pieces are within
    // 30 × the unit arc's bound of it (where the reader's tolerance, 0.1 unit doubled, was 0.6 mm at the widest)
    let r = keep(&page(
        r#"<g transform="scale(3 1)"><ellipse cx="15" cy="50" rx="10" ry="10.5"/></g>"#,
    ));
    let ce = r.loops[0].native().unwrap().error_bound().unwrap();
    let want = 30.0 * crate::curve::arc_cubic_rel_err(std::f64::consts::FRAC_PI_2);
    assert!(ce >= want && ce < 1.02 * want, "{ce} {want}");
}

#[test]
fn a_mixed_path_is_judged_by_its_own_commands() {
    // the path itself has an arc and a cubic: its arc may stand for a cubic it meant (the snap bound); its cubic's arms
    // are too short for a piece of an ellipse (CV4b), so it is its own; the other element, without either, is exact
    let r = keep(&page(
        r#"<path id="m" d="M10 50 A 20 20 0 0 1 30 30 C 40 30, 50 40, 50 50 Z"/><rect id="s" x="60" y="60" width="20" height="10"/>"#,
    ));
    let m = r.loops[0].native().unwrap();
    assert!(matches!(m.contour().segs[0], Seg::Arc { .. }));
    let ce = m.error_bound().unwrap();
    assert!(ce > 0.0108 && ce < 0.0125, "{ce}");
    assert!(r.loops[1].native().unwrap().error_bound().unwrap_or(0.0) < 5e-4);
}

#[test]
fn subpaths_stay_matched_past_a_dropped_one_and_a_near_closed_one_closes() {
    // the middle subpath is too small to be a shape and is dropped by both readings; the last ends 0.0005 mm from its
    // start (inside the 0.001 mm the polyline import closes at) and is closed with a short line
    let r = keep(&page(
        r#"<path d="M10 10 L 30 10 L 30 30 Z M50 50 L 50.00001 50 M60 60 C 70 50, 80 50, 90 60 L 60.0005 60"/>"#,
    ));
    assert_eq!(r.loops.len(), 2);
    let (a, b) = (
        r.loops[0].native().unwrap().contour(),
        r.loops[1].native().unwrap().contour(),
    );
    assert!(a.closed && a.segs.len() == 3, "{a:?}");
    assert!((a.start[0] - 10.0).abs() < 1e-5);
    assert!(b.closed && r.loops[1].closed(), "{b:?}");
    assert!(
        (b.start[0] - 60.0).abs() < 1e-5 && matches!(b.segs[0], Seg::Cubic { .. }),
        "{b:?}"
    );
}
