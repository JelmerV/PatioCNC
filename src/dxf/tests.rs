//! DXF import tests; `native_import` holds the curve-keeping import's (CV2b).
use super::*;
mod native_import;

fn dxf(units: i32, body: &str) -> Vec<u8> {
    format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{units}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n").into_bytes()
}
fn line(a: P, b: P) -> String {
    format!(
        "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
        a[0], a[1], b[0], b[1]
    )
}

#[test]
fn loose_lines_become_a_closed_rectangle() {
    let body = [
        line([0.0, 0.0], [40.0, 0.0]),
        line([40.0, 20.0], [40.0, 0.0]),
        line([40.0, 20.0], [0.0, 20.0]),
        line([0.0, 20.0], [0.0, 0.0]),
    ]
    .concat();
    let r = import(&dxf(4, &body)).unwrap();
    assert_eq!(r.loops.len(), 1);
    assert!(r.loops[0].closed());
    assert_eq!(r.loops[0].pts.len(), 8);
    assert!((r.width_mm - 40.0).abs() < 1e-6 && (r.height_mm - 20.0).abs() < 1e-6);
}

#[test]
fn inches_are_converted() {
    let r = import(&dxf(1, &line([0.0, 0.0], [2.0, 0.0]))).unwrap();
    assert!((r.width_mm - 50.8).abs() < 1e-6);
}

#[test]
fn circles_stay_circles() {
    let r = import(&dxf(4, "0\nCIRCLE\n10\n10\n20\n10\n40\n5\n")).unwrap();
    assert_eq!(r.loops.len(), 1);
    assert!(shapes::is_circle(&r.loops[0]));
    assert!((r.width_mm - 10.0).abs() < 0.01);
}

#[test]
fn a_line_drawn_twice_still_closes_its_outline() {
    // a 10 x 5 rectangle of four lines, the bottom one written a second time the other way round (slotfit's samples
    // are made messy this way): chaining both ran out and back along it and left the rectangle open
    let body = [
        line([0.0, 0.0], [10.0, 0.0]),
        line([10.0, 0.0], [0.0, 0.0]),
        line([10.0, 0.0], [10.0, 5.0]),
        line([10.0, 5.0], [0.0, 5.0]),
        line([0.0, 5.0], [0.0, 0.0]),
    ]
    .concat();
    let r = import(&dxf(4, &body)).unwrap();
    assert_eq!(r.loops.len(), 1);
    assert!(r.loops[0].closed());
    assert_eq!(r.loops[0].pts.len(), 8, "{:?}", r.loops[0].pts);
    // and the import says so
    assert_eq!(
        r.warnings,
        vec!["1 line or curve was drawn twice in the file: it was imported once."]
    );
    // each layer counts its own; a file without such pieces says nothing
    let again = body.replace("LINE\n8\n0\n", "LINE\n8\nB\n");
    let r = import(&dxf(4, &[body.clone(), again].concat())).unwrap();
    assert_eq!(r.loops.len(), 2);
    assert_eq!(
        r.warnings,
        vec!["2 lines or curves were drawn twice in the file: each was imported once."]
    );
    let clean = [
        line([0.0, 0.0], [10.0, 0.0]),
        line([10.0, 0.0], [10.0, 5.0]),
        line([10.0, 5.0], [0.0, 0.0]),
    ]
    .concat();
    assert!(import(&dxf(4, &clean)).unwrap().warnings.is_empty());
}

#[test]
fn arc_ends_join_lines_into_a_slot() {
    // a 20 x 10 slot: two lines and two half circles (arcs)
    let body = [
        line([0.0, 0.0], [20.0, 0.0]),
        "0\nARC\n10\n20\n20\n5\n40\n5\n50\n-90\n51\n90\n".to_string(),
        line([20.0, 10.0], [0.0, 10.0]),
        "0\nARC\n10\n0\n20\n5\n40\n5\n50\n90\n51\n270\n".to_string(),
    ]
    .concat();
    let r = import(&dxf(4, &body)).unwrap();
    assert_eq!(r.loops.len(), 1);
    assert!(r.loops[0].closed());
    assert!(
        (r.width_mm - 30.0).abs() < 0.05 && (r.height_mm - 10.0).abs() < 0.05,
        "{} x {}",
        r.width_mm,
        r.height_mm
    );
}

#[test]
fn damaged_numbers_do_not_hang_the_import() {
    // an arc angle of 1e309 (infinite) or 1e300 used to loop for ever while adding turns; an ellipse the same
    for bad in ["1e309", "1e300", "nan", "-1e309"] {
        let body = format!("{}0\nARC\n10\n0\n20\n0\n40\n5\n50\n{bad}\n51\n90\n0\nELLIPSE\n10\n0\n20\n0\n11\n5\n21\n0\n40\n0.5\n41\n{bad}\n42\n1\n", line([0.0, 0.0], [20.0, 0.0]));
        let t0 = std::time::Instant::now();
        let _ = import(&dxf(4, &body));
        assert!(t0.elapsed().as_secs_f64() < 1.0, "{bad}");
    }
    // a huge sweep start keeps the arc: 450 degrees is a quarter turn round from 90
    let r = import(&dxf(4, "0\nARC\n10\n0\n20\n0\n40\n5\n50\n450\n51\n180\n")).unwrap();
    assert!(
        (r.width_mm - 5.0).abs() < 0.05 && (r.height_mm - 5.0).abs() < 0.05,
        "{} x {}",
        r.width_mm,
        r.height_mm
    );
}

#[test]
fn lwpolyline_with_bulge_makes_a_rounded_shape() {
    // a unit square whose right side is a half circle bulging outwards (bulge 1 = semicircle)
    let body =
        "0\nLWPOLYLINE\n70\n1\n10\n0\n20\n0\n10\n10\n20\n0\n42\n1\n10\n10\n20\n10\n10\n0\n20\n10\n";
    let r = import(&dxf(4, body)).unwrap();
    assert_eq!(r.loops.len(), 1);
    assert!(r.loops[0].closed());
    assert!((r.width_mm - 15.0).abs() < 0.05, "width {}", r.width_mm);
    assert!((r.height_mm - 10.0).abs() < 0.05);
}

#[test]
fn block_inserts_are_placed_scaled_and_rotated() {
    let text = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nSQ\n10\n0\n20\n0\n0\nLWPOLYLINE\n70\n1\n10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n10\n10\n0\n20\n10\n0\nENDBLK\n0\nENDSEC\n\
                0\nSECTION\n2\nENTITIES\n0\nINSERT\n2\nSQ\n10\n100\n20\n50\n41\n2\n42\n1\n50\n90\n0\nENDSEC\n0\nEOF\n";
    let r = import(text.as_bytes()).unwrap();
    assert_eq!(r.loops.len(), 1);
    // 20 x 10 before the 90 degree turn, so 10 wide and 20 tall
    assert!(
        (r.width_mm - 10.0).abs() < 0.01 && (r.height_mm - 20.0).abs() < 0.01,
        "{} x {}",
        r.width_mm,
        r.height_mm
    );
    let b = shapes::bbox(&r.loops[0]).unwrap();
    assert!(
        (b[0] - 90.0).abs() < 0.01 && (b[1] - 50.0).abs() < 0.01,
        "{b:?}"
    );
}

#[test]
fn spline_is_flattened_and_unknown_things_are_reported() {
    let body = "0\nSPLINE\n70\n8\n71\n3\n10\n0\n20\n0\n10\n5\n20\n10\n10\n10\n20\n10\n10\n15\n20\n0\n0\nTEXT\n10\n0\n20\n0\n1\nhello\n";
    let r = import(&dxf(4, body)).unwrap();
    assert_eq!(r.loops.len(), 1);
    assert!(!r.loops[0].closed());
    assert!((r.width_mm - 15.0).abs() < 0.01, "width {}", r.width_mm);
    assert!(r.warnings.iter().any(|w| w.contains("1 TEXT")));
}

#[test]
fn bad_input_is_an_error() {
    assert!(import(b"hello world").is_err());
    assert!(import(b"AutoCAD Binary DXF\r\n\x1a\x00").is_err());
}

fn on(layer: &str, a: P, b: P) -> String {
    format!(
        "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
        a[0], a[1], b[0], b[1]
    )
}

fn square(layer: &str, x: f64) -> String {
    [
        on(layer, [x, 0.0], [x + 10.0, 0.0]),
        on(layer, [x + 10.0, 0.0], [x + 10.0, 10.0]),
        on(layer, [x + 10.0, 10.0], [x, 10.0]),
        on(layer, [x, 10.0], [x, 0.0]),
    ]
    .concat()
}

#[test]
fn entities_come_in_on_the_layers_of_the_file() {
    let body = [
        square("Frame", 0.0),
        square("0", 30.0),
        "0\nCIRCLE\n8\nHoles\n10\n5\n20\n5\n40\n2\n".to_string(),
    ]
    .concat();
    let r = import(&dxf(4, &body)).unwrap();
    assert_eq!(r.loops.len(), 3);
    let names: Vec<&str> = r.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        names,
        ["Frame", "Holes"],
        "layer 0 is the project's first layer and has no entry"
    );
    let lay = |i: usize| r.loops[i].lay;
    let frame = r
        .loops
        .iter()
        .find(|l| l.lay == Some(LayerId::from_wire(1)))
        .unwrap();
    assert!(frame.closed());
    assert_eq!(
        r.loops.iter().filter(|l| l.lay.is_none()).count(),
        1,
        "the layer 0 square"
    );
    assert_eq!(
        r.loops
            .iter()
            .filter(|l| l.lay == Some(LayerId::from_wire(2)))
            .count(),
        1
    );
    let _ = lay;
}

#[test]
fn lines_on_different_layers_are_not_joined() {
    // two halves of a square on two layers touch end to end: they stay apart
    let body = [
        on("A", [0.0, 0.0], [10.0, 0.0]),
        on("B", [10.0, 0.0], [10.0, 10.0]),
    ]
    .concat();
    let r = import(&dxf(4, &body)).unwrap();
    assert_eq!(r.loops.len(), 2);
}

#[test]
fn the_layer_table_gives_colour_hidden_and_locked() {
    let text = "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n\
        0\nLAYER\n2\nCut\n70\n0\n62\n1\n0\nLAYER\n2\nGuide\n70\n5\n62\n-5\n0\nENDTAB\n0\nENDSEC\n\
        0\nSECTION\n2\nENTITIES\n0\nCIRCLE\n8\nCut\n10\n5\n20\n5\n40\n2\n0\nCIRCLE\n8\nGuide\n10\n15\n20\n5\n40\n2\n0\nENDSEC\n0\nEOF\n";
    let r = import(text.as_bytes()).unwrap();
    assert_eq!(r.layers.len(), 2);
    assert_eq!(
        r.layers[0],
        ImpLayer {
            name: "Cut".into(),
            color: Some([255, 0, 0]),
            hidden: false,
            locked: false
        }
    );
    assert!(
        r.layers[1].hidden && r.layers[1].locked,
        "switched off and locked in the file"
    );
}

#[test]
fn a_block_takes_its_layer_from_the_insert_unless_it_names_its_own() {
    let text = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nSQ\n10\n0\n20\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n1\n0\nCIRCLE\n8\nInner\n10\n5\n20\n0\n40\n1\n0\nENDBLK\n0\nENDSEC\n\
                0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\nParts\n2\nSQ\n10\n50\n20\n50\n0\nENDSEC\n0\nEOF\n";
    let r = import(text.as_bytes()).unwrap();
    assert_eq!(
        r.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        ["Parts", "Inner"]
    );
    assert_eq!(r.loops.len(), 2);
}
