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
        decode: |_| Err("first".into()),
    };
    let formats = [
        fake("one", Some((|b: &[u8]| b == b"a") as fn(&[u8]) -> bool)),
        Importer {
            decode: |_| Err("second".into()),
            ..fake("two", None)
        },
    ];
    assert_eq!(extensions(&formats, Kind::Drawing), ["new"]);
    assert_eq!(
        decode(&formats, "p.NEW", vec![b'a']).err().unwrap(),
        "first"
    );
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
