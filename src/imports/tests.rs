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
    assert_eq!(extensions(FORMATS, Kind::Drawing), ["svg", "svgz", "dxf"]);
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
        decode: |_| {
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
            decode: |_| Err("second".into()),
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
