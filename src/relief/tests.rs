use super::*;

/// A binary STL of a four-sided pyramid, 20 x 20 mm at the base and 10 mm high.
pub fn pyramid_stl() -> Vec<u8> {
    let (a, b, c, d, top) = (
        [0.0f32, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 20.0, 0.0],
        [0.0, 20.0, 0.0],
        [10.0f32, 10.0, 10.0],
    );
    let tris = [
        [a, b, top],
        [b, c, top],
        [c, d, top],
        [d, a, top],
        [a, c, b],
        [a, d, c],
    ];
    let mut out = vec![0u8; 80];
    out.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        out.extend([0u8; 12]);
        for v in t {
            for x in v {
                out.extend(x.to_le_bytes());
            }
        }
        out.extend([0u8; 2]);
    }
    out
}

/// A PNG of `w` x `h` made from a function of (x, y) giving gray 0..255 (y = 0 is the top row).
fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    use image::ImageEncoder;
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let v = f(x, y);
            px.extend([v, v, v]);
        }
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&px, w, h, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}

#[test]
fn a_picture_becomes_a_height_map_light_is_high() {
    // dark on the left, light on the right; a light top row, so the bottom of the map is darker than its top
    let b = png(100, 50, |x, y| {
        (x * 2) as u8 / 2 + if y < 25 { 40 } else { 0 }
    });
    let p = PicParams {
        width_mm: 50.0,
        zmax: 4.0,
        smooth_mm: 0.0,
        levels: false,
        ..Default::default()
    };
    let r = Relief::from_picture(&b, "ramp", &p, 600).unwrap();
    assert_eq!((r.nx, r.ny), (100, 50));
    assert!((r.res - 0.5).abs() < 1e-9 && r.zmax == 4.0 && r.scale == 1.0);
    let h = r.heights();
    assert!(h[10] < h[90], "the right side is lighter, so higher");
    // rows run from the bottom: the picture's top row (lighter here) is the last row of the map
    assert!(
        h[49 * 100 + 50] > h[50],
        "the top of the picture is the end of the map"
    );
    assert!(
        (h.iter().cloned().fold(0.0f32, f32::max) - 1.0).abs() < 1e-4,
        "the highest cell holds the top value"
    );
}

#[test]
fn contrast_and_brightness_change_the_tones() {
    let b = png(60, 60, |x, _| if x < 30 { 100 } else { 160 });
    let base = PicParams {
        width_mm: 30.0,
        zmax: 2.0,
        smooth_mm: 0.0,
        levels: false,
        ..Default::default()
    };
    let h = |p: PicParams| Relief::from_picture(&b, "a", &p, 600).unwrap().heights();
    let n = h(base);
    let c = h(PicParams {
        contrast: 2.0,
        ..base
    });
    // heights are scaled so that the lightest is 1: compare the ratio of the two tones
    assert!(
        c[5] / c[55] < n[5] / n[55] - 0.1,
        "contrast pulls the two tones apart"
    );
    let l = h(PicParams {
        brightness: 0.2,
        ..base
    });
    assert!(
        l[5] / l[55] > n[5] / n[55] + 0.05,
        "a lighter picture has its tones closer together"
    );
}

#[test]
fn the_background_is_lightened_but_the_subject_stays() {
    // a dark square on a mid-grey, softly shaded backdrop
    let b = png(120, 120, |x, y| {
        if (40..80).contains(&x) && (40..80).contains(&y) {
            30
        } else {
            150 + (x / 12) as u8
        }
    });
    let base = PicParams {
        width_mm: 60.0,
        zmax: 2.0,
        smooth_mm: 0.0,
        levels: false,
        ..Default::default()
    };
    let off = Relief::from_picture(&b, "a", &base, 600).unwrap().heights();
    let on = Relief::from_picture(
        &b,
        "a",
        &PicParams {
            lighten_bg: 1.0,
            ..base
        },
        600,
    )
    .unwrap()
    .heights();
    let at = |h: &[f32], x: usize, y: usize| h[y * 120 + x];
    assert!(at(&off, 5, 5) < 0.97, "without it the backdrop is grey");
    assert!(
        at(&on, 5, 5) > 0.99 && at(&on, 100, 20) > 0.99,
        "the backdrop is white"
    );
    assert!(
        at(&on, 60, 60) < 0.3,
        "the dark square is kept: {}",
        at(&on, 60, 60)
    );
    // half way is half way between the backdrop's own tone and white, and the subject is still untouched
    let half = Relief::from_picture(
        &b,
        "a",
        &PicParams {
            lighten_bg: 0.5,
            ..base
        },
        600,
    )
    .unwrap()
    .heights();
    let (o, h, w) = (at(&off, 5, 5), at(&half, 5, 5), at(&on, 5, 5));
    assert!(h > o + 0.005 && h < w - 0.005, "{o} {h} {w}");
    assert!(at(&half, 60, 60) < 0.3, "the dark square is kept");
}

#[test]
fn a_subject_cut_by_the_bottom_edge_is_not_taken_for_backdrop() {
    // a dark backdrop with a light bust that reaches the bottom edge, joined to the backdrop by a soft gradient on its shoulders
    let b = png(120, 120, |x, y| {
        let bust = y > 50 && (x as i32 - 60).abs() < 20 + (y as i32 - 50) / 2;
        if bust {
            200 - (y / 10) as u8
        } else {
            60
        }
    });
    let base = PicParams {
        width_mm: 60.0,
        zmax: 2.0,
        smooth_mm: 0.0,
        levels: false,
        ..Default::default()
    };
    let on = Relief::from_picture(
        &b,
        "a",
        &PicParams {
            lighten_bg: 1.0,
            ..base
        },
        600,
    )
    .unwrap()
    .heights();
    let at = |x: usize, y: usize| on[(119 - y) * 120 + x];
    assert!(at(5, 5) > 0.99, "the backdrop at the top is cleared");
    // the bust is not all white: its tones differ from the cleared backdrop's pure white at the top
    let top_white = (0..120).filter(|&x| at(x, 2) > 0.99).count();
    let bust_white = (45..75).filter(|&x| at(x, 100) > 0.995).count();
    assert!(
        top_white > 100 && bust_white < 10,
        "{top_white} {bust_white}"
    );
}

#[test]
fn invert_levels_and_smoothing() {
    let b = png(60, 60, |x, _| if x < 30 { 80 } else { 120 });
    let base = PicParams {
        width_mm: 30.0,
        zmax: 2.0,
        smooth_mm: 0.0,
        levels: false,
        ..Default::default()
    };
    let norm = Relief::from_picture(&b, "a", &base, 600).unwrap().heights();
    let inv = Relief::from_picture(
        &b,
        "a",
        &PicParams {
            invert: true,
            ..base
        },
        600,
    )
    .unwrap()
    .heights();
    assert!(
        norm[5] < norm[55] && inv[5] > inv[55],
        "invert swaps light and dark"
    );
    // levels stretch two close tones to the whole range
    let lv = Relief::from_picture(
        &b,
        "a",
        &PicParams {
            levels: true,
            ..base
        },
        600,
    )
    .unwrap()
    .heights();
    assert!(lv[5] < 0.05 && lv[55] > 0.95 && norm[5] > 0.5);
    // a blur softens the step
    let sm = Relief::from_picture(
        &b,
        "a",
        &PicParams {
            levels: true,
            smooth_mm: 3.0,
            ..base
        },
        600,
    )
    .unwrap()
    .heights();
    assert!(sm[29] > lv[29] - 1e-6 && (sm[28] - sm[31]).abs() < (lv[28] - lv[31]).abs());
    // a flat picture is a flat relief, not a crash
    let flat = Relief::from_picture(&png(20, 20, |_, _| 200), "f", &base, 600).unwrap();
    assert!(flat.heights().iter().all(|&v| (v - 1.0).abs() < 1e-4));
}

#[test]
fn a_big_picture_is_reduced_and_a_bad_one_is_refused() {
    let b = png(2000, 1000, |x, _| (x / 8) as u8);
    let r = Relief::from_picture(
        &b,
        "big",
        &PicParams {
            width_mm: 400.0,
            ..Default::default()
        },
        300,
    )
    .unwrap();
    assert_eq!((r.nx, r.ny), (300, 150));
    assert!(
        (r.size().0 - 400.0).abs() < 1e-6 && (r.size().1 - 200.0).abs() < 1e-6,
        "the length follows the picture"
    );
    // never finer than 0.2 mm
    let r = Relief::from_picture(
        &b,
        "small",
        &PicParams {
            width_mm: 20.0,
            ..Default::default()
        },
        600,
    )
    .unwrap();
    assert_eq!(r.nx, 100);
    // a tall picture keeps its shape when the grid is limited
    let tall = png(400, 800, |_, y| (y / 4) as u8);
    let r = Relief::from_picture(
        &tall,
        "tall",
        &PicParams {
            width_mm: 100.0,
            ..Default::default()
        },
        300,
    )
    .unwrap();
    assert_eq!((r.nx, r.ny), (150, 300));
    assert!((r.size().1 / r.size().0 - 2.0).abs() < 0.01);
    assert!(Relief::from_picture(b"not a picture", "x", &PicParams::default(), 600).is_err());
    assert!(Relief::from_picture(
        &b,
        "x",
        &PicParams {
            zmax: 0.0,
            ..Default::default()
        },
        600
    )
    .is_err());
}

#[test]
fn base64_round_trips() {
    for n in 0..9 {
        let d: Vec<u8> = (0..n as u8).map(|i| i.wrapping_mul(37)).collect();
        assert_eq!(b64_decode(&b64_encode(&d)).unwrap(), d);
    }
}

#[test]
fn an_obj_gives_the_same_height_map_as_the_stl() {
    // the pyramid again: quads and triangles, negative indices, slashes and comments
    let obj = b"# pyramid\nv 0 0 0\nv 20 0 0\nv 20 20 0\nv 0 20 0\nv 10 10 10\nvn 0 0 1\nf 1//1 4//1 3//1 2//1\nf 1/1 2/1 5/1\nf 2 3 5\nf 3 4 5\nf -5 -2 -1\n";
    let r = Relief::from_stl(obj, "pyramid", 1.0).unwrap();
    let s = Relief::from_stl(&pyramid_stl(), "pyramid", 1.0).unwrap();
    assert_eq!((r.nx, r.ny), (s.nx, s.ny));
    assert!((r.zmax - 10.0).abs() < 1e-6);
    let (a, b) = (r.heights(), s.heights());
    assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 0.02));
    assert!(Relief::from_stl(b"v 0 0 0\nf 1 2 3\n", "x", 1.0).is_err());
}

#[test]
fn the_up_axis_decides_what_is_the_height() {
    // the pyramid lying on its side: its peak points along +Y in the file (x 20 wide, y 10 high, z 20 deep)
    let obj = b"v 0 0 0\nv 20 0 0\nv 20 0 -20\nv 0 0 -20\nv 10 10 -10\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\nf 1 4 3\nf 1 3 2\n";
    let m = Mesh::parse(obj).unwrap();
    let s = m.size(Orient {
        up: Up::Y,
        flip: false,
    });
    assert!(
        (s[0] - 20.0).abs() < 1e-4 && (s[1] - 20.0).abs() < 1e-4 && (s[2] - 10.0).abs() < 1e-4,
        "{s:?}"
    );
    let r = m
        .relief(
            "p",
            4000,
            Orient {
                up: Up::Y,
                flip: false,
            },
        )
        .unwrap();
    assert!((r.zmax - 10.0).abs() < 1e-4);
    let h = r.heights();
    assert!(
        h[(r.ny / 2) * r.nx + r.nx / 2] > 0.9 && h[0] < 0.2,
        "peak in the middle, base at the corners"
    );
    // with Z up the same file is a flat sheet 10 high in Y: 20 x 10 x 20, a wall, not a pyramid
    let z = m.size(Orient::default());
    assert!((z[2] - 20.0).abs() < 1e-4, "{z:?}");
    // seen from the other side the solid's flat base is the top: a slab, as high in the corners as in the middle
    let f = m
        .relief(
            "p",
            4000,
            Orient {
                up: Up::Y,
                flip: true,
            },
        )
        .unwrap();
    let hf = f.heights();
    assert!(
        hf[(f.ny / 2) * f.nx + f.nx / 2] > 0.9 && hf[0] > 0.9,
        "{} {}",
        hf[(f.ny / 2) * f.nx + f.nx / 2],
        hf[0]
    );
}

#[test]
fn an_stl_becomes_a_height_map() {
    let r = Relief::from_stl(&pyramid_stl(), "pyramid", 1.0).unwrap();
    assert_eq!((r.nx, r.ny), (20, 20));
    assert!((r.zmax - 10.0).abs() < 1e-6);
    let h = r.heights();
    // the middle is the peak, the corners are near the base
    assert!(
        h[10 * 20 + 10] > 0.9 && h[0] < 0.15,
        "{} {}",
        h[10 * 20 + 10],
        h[0]
    );
    // slope: halfway to the peak the pyramid is half as high
    assert!((h[10 * 20 + 5] - 0.5).abs() < 0.1, "{}", h[10 * 20 + 5]);
    assert!(Relief::from_stl(b"nonsense", "x", 1.0).is_err());
}

#[test]
fn a_ball_nose_never_cuts_below_the_surface() {
    let r = Relief::from_stl(&pyramid_stl(), "pyramid", 0.5).unwrap();
    let f = Field::new(&r, 10.0, 3.0);
    let fp = Footprint::new(f.g, 1.5, |rho| {
        1.5 - (1.5f64 * 1.5 - rho * rho).max(0.0).sqrt()
    });
    // at the peak the tip must be at least at the surface height minus the ball's rise there
    let ci = (f.pad + r.nx / 2) as i64;
    let t = f.tip(ci, ci, &fp, 0.0);
    assert!(t > -1.0 && t <= 0.01, "{t}");
    // on the flat margin the tip goes to the base
    assert!((f.tip(0, 0, &fp, 0.0) + 10.0).abs() < 1e-3);
    let lines = finish_lines(&f, &fp, 2, 2, 0.01);
    assert!(!lines.is_empty() && lines.iter().all(|l| l.len() >= 2));
}

#[test]
fn a_step_wider_than_the_field_cuts_the_first_and_last_rows_only() {
    // a typed step-over of 1e300 mm becomes usize::MAX cells: no overflow, no endless loop
    let r = Relief::from_stl(&pyramid_stl(), "pyramid", 0.5).unwrap();
    let f = Field::new(&r, 10.0, 3.0);
    let fp = Footprint::new(f.g, 1.5, |rho| {
        1.5 - (1.5f64 * 1.5 - rho * rho).max(0.0).sqrt()
    });
    assert_eq!(finish_lines(&f, &fp, 2, usize::MAX, 0.01).len(), 2);
    let need = vec![true; f.nx * f.ny];
    assert!(detail_lines(&f, &fp, &need, usize::MAX, 1, 0.01).len() <= 2);
}

/// The runs of `cut_runs` over lines 1 mm apart with a point every mm at these heights, as `(line, x, z)`; the numbers of a second
/// line are given as they lie, from left to right.
fn runs(heights: &[&[f64]], gap: f64) -> Vec<Vec<(usize, f64, f64)>> {
    let lines: Vec<Vec<[f64; 3]>> = (heights.iter().enumerate())
        .map(|(j, zs)| {
            (zs.iter().enumerate())
                .map(|(i, &z)| [i as f64, j as f64, z])
                .collect()
        })
        .collect();
    cut_runs(&lines, gap)
        .iter()
        .map(|run| {
            (run.iter())
                .flat_map(|p| p.pts.iter().map(|q| (p.line, q[0], q[2])))
                .collect()
        })
        .collect()
}

#[test]
fn the_finishing_runs_only_where_it_cuts() {
    // light, a dip, light: one run with a point of the top on each side
    let r = runs(&[&[0.0, 0.0, -1.0, -2.0, 0.0, 0.0]], 1.0);
    assert_eq!(
        r,
        [[(0, 1.0, 0.0), (0, 2.0, -1.0), (0, 3.0, -2.0), (0, 4.0, 0.0)]]
    );
    // nothing to cut, or only a hair
    assert!(runs(&[&[0.0, 0.0, 0.0], &[0.0, -0.015, 0.0]], 1.0).is_empty());
    // all low: every point of every line, back and forth without a lift
    let r = runs(&[&[-1.0, -2.0], &[-3.0, -4.0]], 0.0);
    assert_eq!(
        r,
        [[
            (0, 0.0, -1.0),
            (0, 1.0, -2.0),
            (1, 1.0, -4.0),
            (1, 0.0, -3.0)
        ]]
    );
}

#[test]
fn the_finishing_lifts_only_over_a_way_along_the_top_longer_than_the_gap() {
    // 2 mm along the top between two dips
    let line: &[f64] = &[-1.0, 0.0, 0.0, 0.0, -1.0];
    assert_eq!(runs(&[line], 2.0).len(), 1, "crossed at the surface");
    assert_eq!(runs(&[line], 1.9).len(), 2, "a lift");
    // over the ends of two lines: 1 mm out, 1 mm to the next line and 1 mm back, or 1 mm straight across, or a lift
    let ends: [&[f64]; 2] = [&[-1.0, 0.0, 0.0], &[-1.0, 0.0, 0.0]];
    let xs = |gap| -> Vec<Vec<(usize, f64)>> {
        (runs(&ends, gap).iter())
            .map(|run| run.iter().map(|&(line, x, _)| (line, x)).collect())
            .collect()
    };
    assert_eq!(
        xs(3.0),
        [[(0, 0.0), (0, 1.0), (0, 2.0), (1, 2.0), (1, 1.0), (1, 0.0)]]
    );
    assert_eq!(xs(2.9), [[(0, 0.0), (0, 1.0), (1, 1.0), (1, 0.0)]]);
    assert_eq!(xs(0.9), [[(0, 0.0), (0, 1.0)], [(1, 1.0), (1, 0.0)]]);
}

#[test]
fn a_picture_goes_on_past_its_border_and_a_model_does_not() {
    // a light picture (a white background) with a dark spot: its border is at the top height
    let b = png(40, 40, |x, y| {
        if (15..25).contains(&x) && (15..25).contains(&y) {
            0
        } else {
            255
        }
    });
    let p = PicParams {
        width_mm: 20.0,
        zmax: 3.0,
        smooth_mm: 0.0,
        levels: false,
        ..Default::default()
    };
    let r = Relief::from_picture(&b, "spot", &p, 600).unwrap();
    assert!(r.edge);
    let f = Field::new(&r, 3.0, 4.0);
    // all around the picture it is at the top, not at the base: no wall stands at the border and no trench is cut around the picture
    for (i, j) in [
        (0, 0),
        (f.nx - 1, f.ny - 1),
        (0, f.ny / 2),
        (f.nx / 2, 0),
        (f.pad - 1, f.pad - 1),
    ] {
        assert!(
            f.z[j * f.nx + i].abs() < 1e-4,
            "cell {i},{j}: {}",
            f.z[j * f.nx + i]
        );
    }
    assert!(
        f.at(f.nx as i64 / 2, f.ny as i64 / 2) < -2.9,
        "the spot is still deep"
    );
    // so the finishing lines begin and end at the top, past the picture's border
    let fp = Footprint::new(f.g, 1.0, |rho| 1.0 - (1.0f64 - rho * rho).max(0.0).sqrt());
    let lines = finish_lines(&f, &fp, 4, 2, 0.01);
    assert!(lines
        .iter()
        .all(|l| l[0][2] > -1e-3 && l[l.len() - 1][2] > -1e-3));
    // a model keeps the base around it
    let m = Relief::from_stl(&pyramid_stl(), "pyramid", 0.5).unwrap();
    assert!(!m.edge);
    assert!((Field::new(&m, 10.0, 3.0).at(0, 0) + 10.0).abs() < 1e-3);
}

#[test]
fn the_cleared_grid_remembers_ledges_and_what_the_cutter_took() {
    let rp = Rough {
        ox: 0.0,
        oy: 0.0,
        gc: 1.0,
        nx: 30,
        ny: 30,
        t: vec![0.0; 900],
        min_t: 0.0,
    };
    let flat = |_: f64| 0.0;
    let mut c = Cleared::new(&rp, 3.0);
    // nothing cut yet: the stock is at the top everywhere
    assert!((c.tip_height([15.0, 15.0], 3.0, &flat) - 0.0).abs() < 1e-9);
    // a cut along a row at -2 lowers the stock under the cutter, but not 3 mm to the side of it
    c.cut([5.0, 15.0], [25.0, 15.0], -2.0, 3.0, &flat);
    assert!(
        (c.tip_height([15.0, 15.0], 2.0, &flat) + 2.0).abs() < 1e-6,
        "{}",
        c.tip_height([15.0, 15.0], 2.0, &flat)
    );
    // a start whose cutter reaches the uncut stock beside the cut has to stay above it
    assert!((c.tip_height([15.0, 18.0], 3.0, &flat) - 0.0).abs() < 1e-9);
    // a ball-shaped edge rises with the distance, so the tip may go lower than the stock it is next to
    let ball = |rho: f64| 3.0 - (9.0 - rho * rho).max(0.0).sqrt();
    assert!(c.tip_height([15.0, 16.0], 3.0, &ball) < -0.5);
    assert!((c.tip_height([15.0, 16.0], 3.0, &flat) - 0.0).abs() < 1e-9);
    // at the edge of the grid the cutter hangs over it: a cut along the second row leaves the stock out there standing
    c.cut([5.0, 2.0], [25.0, 2.0], -2.0, 3.0, &flat);
    assert!((c.tip_height([15.0, 0.0], 2.0, &flat) - 0.0).abs() < 1e-9);
    // and a cut along the edge takes it away
    c.cut([5.0, 0.0], [25.0, 0.0], -2.0, 3.0, &flat);
    assert!((c.tip_height([15.0, 0.0], 2.0, &flat) + 2.0).abs() < 1e-6);
}
