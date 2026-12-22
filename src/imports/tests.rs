use super::*;

#[test]
fn catalogue_coverage_and_order() {
    let mut ids = std::collections::BTreeSet::new();
    for f in FORMATS {
        assert!(ids.insert(f.id));
        assert!(!f.extensions.is_empty());
        for ext in f.extensions {
            let path = format!("a.{ext}");
            assert_eq!(kind(&path), Some(f.kind));
            assert!(decode(FORMATS, &path, b"bad".to_vec()).is_err());
        }
    }
    assert_eq!(
        extensions(FORMATS, Kind::Drawing),
        ["svg", "svgz", "dxf", "pdf"]
    );
    assert_eq!(
        extensions(FORMATS, Kind::Bitmap),
        ["png", "jpg", "jpeg", "bmp"]
    );
    assert_eq!(extensions(FORMATS, Kind::Model), ["stl", "obj"]);
    assert!(decode(FORMATS, "a.step", vec![]).is_err());
}

#[test]
fn new_format_and_probe_ties_use_registration_order() {
    let fake = |id, probe| Importer {
        id,
        kind: Kind::Drawing,
        extensions: &["new"],
        filter: None,
        probe,
        decode: |_, _| {
            Ok(Artifact::Drawing(Imported {
                loops: vec![crate::shapes::new_rect([0., 0.], [2., 3.], 0., None)],
                layers: vec![],
                width_mm: 2.,
                height_mm: 3.,
                warnings: vec![],
            }))
        },
    };
    let formats = [
        fake("one", Some((|b: &[u8]| b == b"a") as fn(&[u8]) -> bool)),
        Importer {
            decode: |_, _| Err("second".into()),
            ..fake("two", None)
        },
    ];
    assert_eq!(extensions(&formats, Kind::Drawing), ["new"]);
    let imported = drawing(decode(&formats, "p.NEW", vec![b'a']).unwrap()).unwrap();
    assert_eq!(imported.loops.len(), 1);
    assert!(passes::inspect(passes::PASSES, &imported).is_empty());
    assert_eq!(decode(&formats, "p.new", vec![]).err().unwrap(), "second");
}

#[test]
fn typed_inputs() {
    for (name, data) in [
        (
            "a.svg",
            include_bytes!("../../tests/fixtures/fit_joints/box-3mm.svg").as_slice(),
        ),
        (
            "a.dxf",
            include_bytes!("../../tests/fixtures/fit_joints/egg-crate-3mm.dxf").as_slice(),
        ),
    ] {
        assert!(
            matches!(decode(FORMATS,name,data.to_vec()),Ok(Artifact::Drawing(d)) if !d.loops.is_empty())
        );
    }
    for (name, data, y) in [
        (
            "a.stl",
            "solid x\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 1\nendsolid",
            false,
        ),
        ("a.obj", "v 0 0 0\nv 1 0 0\nv 0 1 1\nf 1 2 3\n", true),
    ] {
        assert!(
            matches!(decode(FORMATS,name,data.as_bytes().to_vec()),Ok(Artifact::Model{y_up,..}) if y_up==y)
        );
    }
    for (ext, fmt) in [
        ("png", image::ImageFormat::Png),
        ("jpg", image::ImageFormat::Jpeg),
        ("bmp", image::ImageFormat::Bmp),
    ] {
        let mut b = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 3)
            .write_to(&mut b, fmt)
            .unwrap();
        assert!(matches!(
            decode(FORMATS, &format!("x.{ext}"), b.into_inner()),
            Ok(Artifact::Bitmap { pixels: (2, 3), .. })
        ));
    }
}

#[test]
fn oversized_file_rejected_before_decode() {
    let p = std::env::temp_dir().join(format!("patio-large-{}.svg", std::process::id()));
    let file = std::fs::File::create_new(&p).unwrap();
    file.set_len(MAX_BYTES as u64 + 1).unwrap();
    let result = load(p.to_str().unwrap(), Kind::Drawing);
    drop(file);
    std::fs::remove_file(p).unwrap();
    assert_eq!(result.err(), Some(too_large()));
}

#[test]
fn compressed_svg_uses_the_drawing_adapter() {
    // A gzipped SVG containing one 8 by 6 rectangle.
    let bytes = vec![
        31, 139, 8, 0, 0, 0, 0, 0, 2, 3, 179, 41, 46, 75, 87, 168, 200, 205, 201, 43, 182, 85, 202,
        40, 41, 41, 176, 210, 215, 47, 47, 47, 215, 43, 55, 214, 203, 47, 74, 215, 55, 50, 48, 48,
        208, 7, 170, 80, 82, 40, 207, 76, 41, 201, 176, 85, 50, 52, 80, 82, 200, 72, 205, 76, 207,
        40, 1, 179, 237, 108, 138, 82, 147, 75, 96, 146, 22, 8, 57, 51, 37, 125, 59, 27, 144, 78,
        59, 0, 196, 168, 77, 38, 97, 0, 0, 0,
    ];
    let imported = drawing(decode(FORMATS, "compressed.SvGz", bytes).unwrap()).unwrap();
    assert_eq!(imported.loops.len(), 1);
}

fn fake(id: &'static str, kind: Kind) -> Importer {
    Importer {
        id,
        kind,
        extensions: &["new"],
        filter: None,
        probe: None,
        decode: |_, _| Err("decoded".into()),
    }
}

#[test]
fn the_limit_holds_at_the_boundary_inside_decode() {
    assert_eq!(MAX_BYTES, 128 << 20, "the message names 128 MiB");
    let formats = [fake("f", Kind::Drawing)];
    let at = decode(&formats, "a.new", vec![0; MAX_BYTES]);
    assert_eq!(at.err().as_deref(), Some("decoded"));
    let over = decode(&formats, "a.new", vec![0; MAX_BYTES + 1]);
    assert_eq!(over.err(), Some(too_large()));
    let over = decode_as(&formats, Kind::Drawing, "a.new", vec![0; MAX_BYTES + 1]);
    assert_eq!(over.err(), Some(too_large()));
}

#[test]
fn suffix_edge_cases() {
    assert_eq!(kind("README"), None);
    assert_eq!(kind("/tmp/d.svg/file"), None);
    assert_eq!(kind("a.svg."), None);
    assert_eq!(kind("a.tar.SVGZ"), Some(Kind::Drawing));
    assert_eq!(kind("dir/.svg"), Some(Kind::Drawing));
}

/// "All files" in a dialog and scripted imports: a suffix no entry claims goes to the expected kind's first entry, as
/// it did before the catalogue (non-DXF drawings were read as SVG, models by content, pictures by the decoder's guess).
#[test]
fn unknown_suffixes_fall_back_to_the_expected_kind() {
    let svg = include_bytes!("../../tests/fixtures/fit_joints/box-3mm.svg").to_vec();
    for name in ["drawing", "drawing.xml", "drawing.txt"] {
        assert!(matches!(
            decode_as(FORMATS, Kind::Drawing, name, svg.clone()),
            Ok(Artifact::Drawing(d)) if !d.loops.is_empty()
        ));
    }
    let stl = b"solid x\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 1\nendsolid".to_vec();
    assert!(matches!(
        decode_as(FORMATS, Kind::Model, "model", stl),
        Ok(Artifact::Model { y_up: false, .. })
    ));
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 3)
        .write_to(&mut png, image::ImageFormat::Jpeg)
        .unwrap();
    assert!(matches!(
        decode_as(FORMATS, Kind::Bitmap, "photo.jfif", png.into_inner()),
        Ok(Artifact::Bitmap { pixels: (2, 3), .. })
    ));
    // A suffix that belongs to another kind is still refused, and a known suffix decodes as its own entry.
    assert_eq!(
        decode_as(FORMATS, Kind::Drawing, "a.png", svg.clone()).err(),
        Some(unsupported())
    );
    assert!(decode_as(FORMATS, Kind::Drawing, "a.dxf", svg).is_err());
}

#[test]
fn decode_as_only_tries_entries_of_the_expected_kind() {
    let formats = [
        Importer {
            decode: |_, _| Err("model".into()),
            ..fake("m", Kind::Model)
        },
        fake("d", Kind::Drawing),
    ];
    let r = decode_as(&formats, Kind::Drawing, "a.new", vec![]);
    assert_eq!(r.err().as_deref(), Some("decoded"));
}

#[test]
fn file_without_known_suffix_loads_as_the_expected_kind() {
    let p = std::env::temp_dir().join(format!("patio-noext-{}", std::process::id()));
    std::fs::write(
        &p,
        include_bytes!("../../tests/fixtures/fit_joints/box-3mm.svg"),
    )
    .unwrap();
    let r = load(p.to_str().unwrap(), Kind::Drawing);
    std::fs::remove_file(&p).unwrap();
    assert!(matches!(r, Ok(Artifact::Drawing(_))));
}

fn gzip(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

#[test]
fn svgz_is_unzipped_under_the_limit() {
    let svg = include_bytes!("../../tests/fixtures/fit_joints/box-3mm.svg");
    assert!(matches!(
        decode(FORMATS, "a.svgz", gzip(svg)),
        Ok(Artifact::Drawing(d)) if !d.loops.is_empty()
    ));
    // A small file that unzips past the limit is refused instead of expanding without bound.
    let bomb = gzip(&vec![b' '; MAX_BYTES + 1]);
    assert!(bomb.len() < MAX_BYTES / 100);
    assert_eq!(decode(FORMATS, "a.svgz", bomb).err(), Some(too_large()));
    assert!(decode(FORMATS, "a.svgz", vec![0x1f, 0x8b, 0]).is_err());
}
