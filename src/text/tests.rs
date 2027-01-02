use super::outline::merge_overlaps;
use super::*;
use crate::ids::OperationId;
use crate::model::LoopData;
use crate::shapes::{self, S};

fn font() -> Option<Vec<u8>> {
    [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/Library/Fonts/Arial.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
    ]
    .iter()
    .find_map(|p| std::fs::read(p).ok())
}
const ST: TextStyle = TextStyle {
    size_mm: 10.0,
    spacing_mm: 0.0,
    word_spacing_mm: 0.0,
    kerning: false,
    align: Align::Left,
    flow: Flow::Straight,
    radius_mm: 0.0,
    arc_deg: 90.0,
    arc_in: false,
    shadow: [0.0, 0.0],
};

#[test]
fn letters_have_the_right_size_and_holes() {
    let Some(f) = font() else { return }; // needs a system font; skipped where there is none
    let o = text_loops(&f, 0, "O", ST, [5.0, 20.0], OperationId::from_wire(2)).unwrap();
    assert_eq!(o.len(), 2, "an O is an outer contour and a hole");
    assert!(o
        .iter()
        .all(|l| l.closed() && l.first_operation() == OperationId::from_wire(2)));
    let b = shapes::bbox_many(o.iter()).unwrap();
    // capital letters are about as tall as the requested height (round letters overshoot a little)
    assert!((b[3] - b[1] - 10.0).abs() < 1.0, "{b:?}");
    assert!(b[0] > 5.0 && b[1] < 20.0 + 0.2 && b[1] > 19.0);
    let i = text_loops(&f, 0, "I", ST, [0.0, 0.0], OperationId::from_wire(1)).unwrap();
    assert_eq!(i.len(), 1);
    let bi = shapes::bbox(&i[0]).unwrap();
    assert!((bi[3] - 10.0).abs() < 0.05 && bi[1].abs() < 0.05, "{bi:?}");
}

#[test]
fn lines_alignment_and_spacing() {
    let Some(f) = font() else { return };
    let one = text_loops(&f, 0, "HH", ST, [0.0, 0.0], OperationId::from_wire(1)).unwrap();
    let wide = text_loops(
        &f,
        0,
        "HH",
        TextStyle {
            spacing_mm: 3.0,
            ..ST
        },
        [0.0, 0.0],
        OperationId::from_wire(1),
    )
    .unwrap();
    let (b1, b2) = (
        shapes::bbox_many(one.iter()).unwrap(),
        shapes::bbox_many(wide.iter()).unwrap(),
    );
    assert!(((b2[2] - b2[0]) - (b1[2] - b1[0]) - 3.0).abs() < 0.05);
    // two lines: the second sits lower
    let two = text_loops(&f, 0, "H\nH", ST, [0.0, 0.0], OperationId::from_wire(1)).unwrap();
    assert_eq!(two.len(), 2);
    let (t, u) = (
        shapes::bbox(&two[0]).unwrap(),
        shapes::bbox(&two[1]).unwrap(),
    );
    assert!(u[3] < t[1], "second line below the first: {t:?} {u:?}");
    // centred text straddles the origin
    let c = text_loops(
        &f,
        0,
        "HHHH",
        TextStyle {
            align: Align::Center,
            ..ST
        },
        [0.0, 0.0],
        OperationId::from_wire(1),
    )
    .unwrap();
    let bc = shapes::bbox_many(c.iter()).unwrap();
    assert!(bc[0] < -5.0 && bc[2] > 5.0);
    assert!(text_loops(
        b"not a font",
        0,
        "x",
        ST,
        [0.0, 0.0],
        OperationId::from_wire(1)
    )
    .is_err());
    assert!(
        text_loops(&f, 0, "   ", ST, [0.0, 0.0], OperationId::from_wire(1))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn overlapping_parts_become_one_outline() {
    // two squares of the same direction that overlap: one shape, no hole where they cross
    let a: crate::clip::Path = vec![[0, 0], [0, 10_000], [10_000, 10_000], [10_000, 0]];
    let b: crate::clip::Path = vec![
        [5_000, 5_000],
        [5_000, 15_000],
        [15_000, 15_000],
        [15_000, 5_000],
    ];
    let m = merge_overlaps(vec![(0, a.clone()), (1, b)]);
    assert_eq!(m.len(), 1);
    // a hole (opposite direction) inside stays a hole
    let hole: crate::clip::Path = a
        .iter()
        .rev()
        .map(|p| [p[0] / 2 + 2_000, p[1] / 2 + 2_000])
        .collect();
    let m = merge_overlaps(vec![(0, a), (0, hole)]);
    assert_eq!(m.len(), 2);
}

fn plus() -> Vec<LoopData> {
    // an L-shaped letter and a square one: not symmetric, so a wrong match would show
    vec![
        crate::shapes::new_poly(
            &[
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, 3.0],
                [3.0, 3.0],
                [3.0, 12.0],
                [0.0, 12.0],
            ],
            true,
            None,
        )
        .unwrap(),
        crate::shapes::new_poly(
            &[[15.0, 0.0], [20.0, 0.0], [20.0, 5.0], [15.0, 5.0]],
            true,
            None,
        )
        .unwrap(),
    ]
}

#[test]
fn moved_turned_scaled_and_mirrored_shapes_are_found_again() {
    let src = plus();
    for (turn, k, flip) in [
        (0.0, 1.0, false),
        (0.6, 1.0, false),
        (-1.2, 2.5, false),
        (0.3, 0.4, true),
        (3.0, 1.7, true),
    ] {
        let rest = if flip {
            [1.0, 0.0, 0.0, -1.0]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        };
        let mut a = Affine::compose(turn, rest, [33.3, -7.1]);
        for v in a.m.iter_mut() {
            *v *= k;
        }
        let mut now = src.clone();
        apply_affine(&mut now, &a);
        let refs: Vec<&LoopData> = now.iter().collect();
        let (f, res) = fit_affine(&src, &refs).expect("fit");
        assert!(res < 0.01, "turn {turn} k {k} flip {flip}: residual {res}");
        let (s, t, rest2) = f.decompose();
        assert!((s - k).abs() < 1e-3, "size {s} vs {k}");
        let back = Affine::compose(t, rest2, f.t);
        for i in 0..4 {
            assert!((back.m[i] * s - f.m[i]).abs() < 1e-6, "{back:?} {f:?}");
        }
    }
}

#[test]
fn edited_outlines_do_not_fit() {
    let src = plus();
    let mut now = src.clone();
    now[0].pts.keep(&[0, 1, 2, 3, 4]); // a point less
    let refs: Vec<&LoopData> = now.iter().collect();
    assert!(fit_affine(&src, &refs).is_none());
    let mut now = src.clone();
    now[1].pts.moving()[2] += 2000; // one corner pulled out by 2 mm
    let refs: Vec<&LoopData> = now.iter().collect();
    assert!(fit_affine(&src, &refs).unwrap().1 > 0.1);
}

#[test]
fn a_font_name_can_be_drawn_in_its_own_letters() {
    let Some(f) = font() else { return };
    let (w, h, px) = name_bitmap(&f, 0, "Hello", 20.0, 8.0, 300, 30).unwrap();
    assert_eq!(px.len(), w * h);
    assert!(w > 30 && w < 120 && h <= 30, "{w}x{h}");
    let ink = px.iter().filter(|&&v| v > 128).count();
    assert!(ink > 100 && ink < w * h / 2, "{ink}");
    assert!(px.iter().any(|&v| v > 0 && v < 255), "edges are smooth");
    // a long name is made smaller to fit, never cut off; when that would make it too small there is no picture
    let long = "DejaVu Serif Bold Condensed Italic Extra";
    let (w, _, px) = name_bitmap(&f, 0, long, 20.0, 8.0, 200, 30).unwrap();
    assert!(w <= 200, "{w}");
    assert!(
        px[..].chunks(w).all(|r| r[w - 1] == 0),
        "the last column is empty: nothing runs off the edge"
    );
    assert!(
        name_bitmap(&f, 0, long, 20.0, 18.0, 200, 30).is_none(),
        "too small to read: no picture"
    );
    assert!(
        name_bitmap(&f, 0, "\u{4e2d}\u{6587}", 20.0, 8.0, 300, 30).is_none(),
        "letters the font lacks are not faked"
    );
}

#[test]
fn arc_text_follows_the_circle_and_vertical_text_stacks() {
    let Some(f) = font() else { return };
    // on top: the baseline touches the circle at the origin, the letters stand outwards, so every point lies
    // between the baseline circle and one text height outside it
    let r = 50.0;
    let top = text_loops(
        &f,
        0,
        "HELLO",
        TextStyle {
            flow: Flow::ArcTop,
            radius_mm: r,
            align: Align::Center,
            ..ST
        },
        [0.0, 0.0],
        OperationId::from_wire(1),
    )
    .unwrap();
    let c = [0.0, -r];
    for l in &top {
        for p in l.pts.chunks(2) {
            let d = (p[0] as f64 / S - c[0]).hypot(p[1] as f64 / S - c[1]);
            assert!(d > r - 0.3 && d < r + 10.5, "{d}");
        }
    }
    // underneath: the letters stand towards the centre
    let bot = text_loops(
        &f,
        0,
        "HELLO",
        TextStyle {
            flow: Flow::ArcBottom,
            radius_mm: r,
            align: Align::Center,
            ..ST
        },
        [0.0, 0.0],
        OperationId::from_wire(1),
    )
    .unwrap();
    let c = [0.0, r];
    for l in &bot {
        for p in l.pts.chunks(2) {
            let d = (p[0] as f64 / S - c[0]).hypot(p[1] as f64 / S - c[1]);
            assert!(d < r + 0.3 && d > r - 10.5, "{d}");
        }
    }
    // a quarter turn round: at 0 degrees (the right) the letters stand outwards, so they lie right of the circle's centre
    let side = text_loops(
        &f,
        0,
        "HI",
        TextStyle {
            flow: Flow::Arc,
            radius_mm: r,
            arc_deg: 0.0,
            align: Align::Center,
            ..ST
        },
        [0.0, 0.0],
        OperationId::from_wire(1),
    )
    .unwrap();
    let c = [-r, 0.0];
    for l in &side {
        for p in l.pts.chunks(2) {
            let d = (p[0] as f64 / S - c[0]).hypot(p[1] as f64 / S - c[1]);
            assert!(d > r - 0.3 && d < r + 10.5, "{d}");
        }
    }
    let v = text_loops(
        &f,
        0,
        "ABC",
        TextStyle {
            flow: Flow::Vertical,
            ..ST
        },
        [0.0, 0.0],
        OperationId::from_wire(1),
    )
    .unwrap();
    let b = shapes::bbox_many(v.iter()).unwrap();
    assert!(
        b[3] - b[1] > 2.0 * (b[2] - b[0]),
        "three stacked letters are taller than wide: {b:?}"
    );
}

#[test]
fn shadow_is_a_moved_copy() {
    let Some(f) = font() else { return };
    let plain = text_loops(&f, 0, "AB", ST, [0.0, 0.0], OperationId::from_wire(1)).unwrap();
    let sh = text_loops(
        &f,
        0,
        "AB",
        TextStyle {
            shadow: [1.5, -2.0],
            ..ST
        },
        [0.0, 0.0],
        OperationId::from_wire(1),
    )
    .unwrap();
    assert_eq!(sh.len(), plain.len() * 2);
    let (a, b) = (
        shapes::bbox_many(sh[..plain.len()].iter()).unwrap(),
        shapes::bbox_many(plain.iter()).unwrap(),
    );
    assert!((a[0] - b[0] - 1.5).abs() < 0.01 && (a[1] - b[1] + 2.0).abs() < 0.01);
    assert_eq!(shapes::bbox_many(sh[plain.len()..].iter()).unwrap(), b);
}

/// The width of the ink of `text` in mm.
fn ink_width(f: &[u8], text: &str, st: TextStyle) -> f64 {
    let l = text_loops(f, 0, text, st, [0.0, 0.0], OperationId::from_wire(1)).unwrap();
    let b = shapes::bbox_many(l.iter()).unwrap();
    b[2] - b[0]
}

#[test]
fn kerning_pulls_a_pair_like_av_together_and_leaves_plain_pairs_alone() {
    let Some(f) = font() else { return };
    let on = TextStyle {
        kerning: true,
        ..ST
    };
    assert!(
        ink_width(&f, "AV", on) < ink_width(&f, "AV", ST) - 0.3,
        "AV is kerned"
    );
    assert!(
        (ink_width(&f, "HH", on) - ink_width(&f, "HH", ST)).abs() < 0.2,
        "HH is not"
    );
}

#[test]
fn word_spacing_widens_only_the_gaps_between_words() {
    let Some(f) = font() else { return };
    let wide = TextStyle {
        word_spacing_mm: 4.0,
        ..ST
    };
    assert!((ink_width(&f, "A B", wide) - ink_width(&f, "A B", ST) - 4.0).abs() < 0.05);
    assert!((ink_width(&f, "AB", wide) - ink_width(&f, "AB", ST)).abs() < 1e-6);
}

#[test]
fn a_shadow_is_a_moved_copy_before_the_letters() {
    let letter = shapes::new_rect([0.0, 0.0], [2.0, 3.0], 0.0, None);
    assert_eq!(
        with_shadow(vec![letter.clone()], [0.0, 0.0]),
        vec![letter.clone()]
    );
    let out = with_shadow(vec![letter.clone()], [1.0, -0.5]);
    assert_eq!(out.len(), 2);
    assert_eq!(out[1], letter);
    let b = shapes::bbox(&out[0]).unwrap();
    assert!(
        (b[0] - 1.0).abs() < 1e-9 && (b[1] + 0.5).abs() < 1e-9,
        "{b:?}"
    );
}
