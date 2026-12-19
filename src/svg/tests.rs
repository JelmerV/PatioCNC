//! SVG import tests: the polyline import here, the curve-keeping import in `native_import`.
mod native_import;

use super::*;
use crate::shapes::bbox;

fn bb(l: &LoopData) -> [f64; 4] {
    bbox(l).unwrap()
}

#[test]
fn rect_in_mm_with_y_flip() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
        <rect x="10" y="5" width="30" height="20"/></svg>"#;
    let r = import(svg.as_bytes()).unwrap();
    assert!((r.width_mm - 100.0).abs() < 0.01 && (r.height_mm - 60.0).abs() < 0.01);
    assert_eq!(r.loops.len(), 1);
    assert!(r.loops[0].closed());
    let b = bb(&r.loops[0]);
    // SVG y=5..25 from the top of a 60 mm page -> 35..55 from the bottom
    for (a, e) in b.iter().zip([10.0, 35.0, 40.0, 55.0]) {
        assert!((a - e).abs() < 0.01, "{b:?}");
    }
}

#[test]
fn only_a_round_outline_becomes_a_circle() {
    // an ellipse, a rounded square, a square and a 12-sided polygon stay outlines
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="50mm" viewBox="0 0 200 50">
        <ellipse cx="20" cy="20" rx="10" ry="9.9"/>
        <rect x="40" y="10" width="20" height="20" rx="8"/>
        <rect x="70" y="10" width="20" height="20"/>
        <polygon points="130,20 128.66,25 125,28.66 120,30 115,28.66 111.34,25 110,20 111.34,15 115,11.34 120,10 125,11.34 128.66,15"/>
        <circle cx="160" cy="20" r="0.5"/></svg>"#;
    let r = import(svg.as_bytes()).unwrap();
    let round: Vec<bool> = r.loops.iter().map(crate::shapes::is_circle).collect();
    assert_eq!(round, [false, false, false, false, true]);
}

#[test]
fn circle_and_transform() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="50mm" viewBox="0 0 50 50">
        <g transform="translate(10,10) scale(2)"><circle cx="5" cy="5" r="5"/></g></svg>"#;
    let r = import(svg.as_bytes()).unwrap();
    let b = bb(&r.loops[0]);
    assert!(
        (b[2] - b[0] - 20.0).abs() < 0.05 && (b[3] - b[1] - 20.0).abs() < 0.05,
        "{b:?}"
    );
    assert!(r.loops[0].pts.len() / 2 > 40);
    // it is a circle of the app (Bore cuts it), exactly round
    assert!(crate::shapes::is_circle(&r.loops[0]));
    let (c, rad) = crate::shapes::fit_circle(&r.loops[0].pts, 0.002).unwrap();
    assert!(
        (rad - 10.0).abs() < 0.005 && (c[0] - 20.0).abs() < 0.005,
        "{c:?} {rad}"
    );
}

#[test]
fn curves_open_paths_and_subpaths() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
        <path d="M10 10 C 30 0, 50 0, 70 10 S 90 40, 70 60 Z M20 20 L 40 20 L 40 40"/>
        <path d="M0 90 L 50 90" stroke="black" fill="none"/></svg>"#;
    let r = import(svg.as_bytes()).unwrap();
    assert_eq!(r.loops.len(), 3);
    assert_eq!(r.loops.iter().filter(|l| l.closed()).count(), 1);
    assert!(r.loops.iter().any(|l| !l.closed() && l.pts.len() == 6));
}

#[test]
fn pixel_units_use_96_dpi() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><rect width="96" height="96"/></svg>"#;
    let r = import(svg.as_bytes()).unwrap();
    assert!((r.width_mm - 25.4).abs() < 0.01);
    let b = bb(&r.loops[0]);
    assert!((b[2] - b[0] - 25.4).abs() < 0.01);
}

#[test]
fn bad_input_is_an_error() {
    assert!(import(b"not an svg").is_err());
}

#[test]
fn imported_shapes_can_be_cut() {
    use crate::{generate, shapes, Units};
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
        <rect x="5" y="5" width="50" height="30" rx="6"/><circle cx="30" cy="20" r="6"/></svg>"#;
    let r = import(svg.as_bytes()).unwrap();
    let mut p = shapes::blank_project();
    p.data.ops.push(crate::model::Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p: shapes::default_op_params(&p.data.tools[1].id.clone()),
    });
    p.data.act = crate::ids::OperationId::from_wire(1);
    p.data.oid = 1;
    for mut l in r.loops {
        l.set_operation(crate::ids::OperationId::from_wire(1));
        p.data.loops.push(l);
    }
    crate::ids::normalize(&mut p.data);
    let out = generate(&p.data, Units::Metric).unwrap();
    assert!(out.cut_len_mm > 100.0);
}

#[test]
fn inkscape_layers_are_named_and_the_rest_has_none() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="100mm" height="60mm" viewBox="0 0 100 60">
        <rect x="0" y="0" width="5" height="5"/>
        <g id="layer1" inkscape:groupmode="layer" inkscape:label="Frame"><rect x="10" y="5" width="30" height="20"/><circle cx="50" cy="30" r="4"/></g>
        <g id="layer2" inkscape:groupmode="layer" inkscape:label="Holes"><circle cx="20" cy="40" r="3"/></g>
        <g id="plain"><rect x="60" y="5" width="10" height="10"/></g></svg>"#;
    let r = import(svg.as_bytes()).unwrap();
    assert_eq!(
        r.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        ["Frame", "Holes"]
    );
    assert_eq!(r.loops.len(), 5);
    assert_eq!(
        r.loops
            .iter()
            .filter(|l| l.lay == Some(LayerId::from_wire(1)))
            .count(),
        2
    );
    assert_eq!(
        r.loops
            .iter()
            .filter(|l| l.lay == Some(LayerId::from_wire(2)))
            .count(),
        1
    );
    assert_eq!(
        r.loops.iter().filter(|l| l.lay.is_none()).count(),
        2,
        "outside any layer, and in a group that is not a layer"
    );
}

#[test]
fn an_svg_without_layers_has_no_layers() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm"><g id="a"><rect width="5" height="5"/></g></svg>"#;
    let r = import(svg.as_bytes()).unwrap();
    assert!(r.layers.is_empty() && r.loops.iter().all(|l| l.lay.is_none()));
}
