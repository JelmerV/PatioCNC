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
        assert!(
            !get(&Default::default()).loops[0].is_native(),
            "{name}: off by default"
        );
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

#[test]
fn a_circle_stays_a_circle_of_the_app() {
    let r = keep(&page(r#"<circle cx="50" cy="50" r="10"/>"#));
    assert_eq!(r.loops.len(), 1);
    assert!(crate::shapes::is_circle(&r.loops[0]) && !r.loops[0].is_native());
}

#[test]
fn arcs_in_a_file_with_cubics_carry_the_snap_bound() {
    // the file has its own cubic too: the snapped arc may stand for a cubic the file meant, off by up to 2.7e-4 r
    // (the bound kept is twice that, the margin `arc_cubic_rel_err` keeps)
    let r = keep(&page(
        r#"<path d="M10 50 A 20 20 0 0 1 30 30 L 30 50 Z"/><path d="M60 60 C 70 50, 80 50, 90 60"/>"#,
    ));
    let n = r.loops[0].native().unwrap();
    let ce = n.error_bound().unwrap();
    assert!(ce > 0.0108 && ce < 0.0112, "{ce}");
    // and the file's cubic may be a piece of an ellipse the reader cut, as far as the import can tell: it carries the
    // reader's tolerance, the largest bound reported
    let cubic = r.loops[1].native().unwrap().error_bound().unwrap();
    assert!((0.2..0.202).contains(&cubic), "{cubic}");
    assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
    assert!(
        r.warnings[0].starts_with("2 shapes") && r.warnings[0].contains("0.2000"),
        "{:?}",
        r.warnings
    );
}

#[test]
fn an_ellipse_stays_cubics_within_the_readers_tolerance() {
    let r = keep(&page(r#"<ellipse cx="50" cy="50" rx="30" ry="10"/>"#));
    let n = r.loops[0].native().unwrap();
    assert!(n
        .contour()
        .segs
        .iter()
        .all(|s| matches!(s, Seg::Cubic { .. })));
    // kurbo's tolerance, doubled, is 0.2 in the path's own units (usvg cuts the arcs before the viewBox scale): 0.2 mm
    // on this page
    let ce = n.error_bound().unwrap();
    assert!((0.2..0.202).contains(&ce), "{ce}");
    assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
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
fn the_polylines_are_those_of_the_plain_import() {
    let svg = page(
        r#"<path d="M10 10 C 30 0, 50 0, 70 10 S 90 40, 70 60 Z M20 20 L 40 20 L 40 40"/><path d="M0 90 L 50 90"/>
           <ellipse cx="50" cy="50" rx="30" ry="10"/><circle cx="10" cy="80" r="3"/>"#,
    );
    let (a, b) = (import(svg.as_bytes()).unwrap(), keep(&svg));
    assert_eq!(a.loops.len(), b.loops.len());
    for (x, y) in a.loops.iter().zip(&b.loops) {
        assert_eq!(x.c, y.c);
        assert_eq!(x.cr.is_some(), y.cr.is_some());
    }
    assert_eq!(b.loops.iter().filter(|l| l.is_native()).count(), 4);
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
    // glyph outlines depend on the fonts installed: whatever they are, the same shapes come out, each kept or named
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
