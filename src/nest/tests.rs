use super::*;
use crate::clip;

fn overlaps(items: &[(f64, f64)], r: &Nesting, gap: f64) -> bool {
    let b = |p: &Placed| {
        let (w, h) = if p.turned {
            (items[p.item].1, items[p.item].0)
        } else {
            items[p.item]
        };
        [p.x, p.y, p.x + w, p.y + h]
    };
    r.placed.iter().enumerate().any(|(i, p)| {
        r.placed.iter().skip(i + 1).any(|q| {
            let (a, c) = (b(p), b(q));
            a[0] < c[2] + gap - 1e-9
                && c[0] < a[2] + gap - 1e-9
                && a[1] < c[3] + gap - 1e-9
                && c[1] < a[3] + gap - 1e-9
        })
    })
}

#[test]
fn parts_land_in_rows_inside_the_sheet_with_the_gap_between_them() {
    let items = [
        (40.0, 20.0),
        (30.0, 20.0),
        (50.0, 10.0),
        (20.0, 20.0),
        (60.0, 30.0),
    ];
    let r = nest(&items, [0.0, 0.0, 100.0, 100.0], 5.0, false, &[]);
    assert!(r.left_out.is_empty() && r.placed.len() == 5, "{r:?}");
    assert!(!overlaps(&items, &r, 5.0));
    assert!(r.placed.iter().all(|p| p.x >= 0.0
        && p.y >= 0.0
        && p.x + items[p.item].0 <= 100.0 + 1e-9
        && p.y + items[p.item].1 <= 100.0 + 1e-9));
    // the tallest part goes first, in the lower left corner
    assert_eq!(
        (r.placed[0].item, r.placed[0].x, r.placed[0].y),
        (4, 0.0, 0.0)
    );
}

#[test]
fn what_does_not_fit_is_left_out_not_squeezed_in() {
    let items = [(60.0, 60.0), (60.0, 60.0), (200.0, 10.0)];
    let r = nest(&items, [0.0, 0.0, 100.0, 100.0], 2.0, false, &[]);
    assert_eq!(r.left_out, vec![1, 2], "{r:?}"); // the second does not fit beside or above the first; the third is wider than the sheet
    assert_eq!(r.placed.len(), 1);
}

#[test]
fn turning_a_part_makes_room_for_more() {
    // tall strips on a wide, short sheet only fit lying down
    let items = [(10.0, 90.0), (10.0, 90.0), (10.0, 90.0)];
    let plain = nest(&items, [0.0, 0.0, 100.0, 40.0], 2.0, false, &[]);
    let turned = nest(&items, [0.0, 0.0, 100.0, 40.0], 2.0, true, &[]);
    assert!(plain.placed.is_empty(), "{plain:?}");
    assert_eq!(turned.placed.len(), 3, "{turned:?}");
    assert!(turned.placed.iter().all(|p| p.turned));
    assert!(!overlaps(&items, &turned, 2.0));
}

#[test]
fn the_same_input_always_gives_the_same_layout() {
    let items: Vec<(f64, f64)> = (0..12)
        .map(|i| (10.0 + (i % 5) as f64 * 7.0, 8.0 + (i % 3) as f64 * 9.0))
        .collect();
    let a = nest(&items, [5.0, 5.0, 195.0, 145.0], 3.0, true, &[]);
    let b = nest(&items, [5.0, 5.0, 195.0, 145.0], 3.0, true, &[]);
    assert_eq!(a.placed, b.placed);
    assert!(!overlaps(&items, &a, 3.0));
}

#[test]
fn parts_keep_clear_of_the_clamps() {
    let items = [(30.0, 20.0), (30.0, 20.0), (30.0, 20.0), (30.0, 20.0)];
    // a clamp across the lower left of the sheet
    let clamp = [[0.0, 0.0, 40.0, 25.0]];
    let r = nest(&items, [0.0, 0.0, 100.0, 100.0], 5.0, false, &clamp);
    assert_eq!(r.placed.len(), 4, "{r:?}");
    for p in &r.placed {
        let (w, h) = items[p.item];
        let hit = p.x < clamp[0][2] + 5.0 - 1e-9
            && clamp[0][0] < p.x + w + 5.0 - 1e-9
            && p.y < clamp[0][3] + 5.0 - 1e-9
            && clamp[0][1] < p.y + h + 5.0 - 1e-9;
        assert!(!hit, "part at {},{} is on the clamp", p.x, p.y);
    }
    assert!(!overlaps(&items, &r, 5.0));
    // a clamp across the whole width leaves only the part above it
    let wall = [[0.0, 0.0, 100.0, 60.0]];
    let r = nest(&items, [0.0, 0.0, 100.0, 100.0], 5.0, false, &wall);
    assert!(r.placed.iter().all(|p| p.y >= 65.0 - 1e-9), "{r:?}");
    assert_eq!(
        r.placed.len(),
        3,
        "one row of three fits in the 35 mm above: {r:?}"
    );
}

#[test]
fn nothing_to_nest_is_nothing() {
    assert!(nest(&[], [0.0, 0.0, 10.0, 10.0], 1.0, true, &[])
        .placed
        .is_empty());
}

/// The outline packer and the others together, with clamps in the way.
fn fit(parts: &[Part], sheet: [f64; 4], gap: f64, angles: &[f64], clamps: &[[f64; 4]]) -> Fitting {
    let blocked: Vec<Part> = clamps.iter().map(|&c| Part::from_box(c)).collect();
    let p = Problem {
        parts,
        sheet,
        gap,
        angles,
        blocked: &blocked,
    };
    pack(&p)
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> Poly {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}
fn at(poly: &Poly, f: &Fitted) -> Poly {
    let r = turned(std::slice::from_ref(poly), f.angle);
    let b = bounds(&r).unwrap();
    r[0].iter()
        .map(|q| [q[0] - b[0] + f.x, q[1] - b[1] + f.y])
        .collect()
}
fn apart(a: &Poly, b: &Poly, gap: f64) -> bool {
    let to = |p: &Poly| -> clip::Path {
        let mut v: clip::Path = p
            .iter()
            .map(|q| {
                [
                    (q[0] * 1000.0).round() as i64,
                    (q[1] * 1000.0).round() as i64,
                ]
            })
            .collect();
        if clip::area(&v) < 0.0 {
            v.reverse();
        }
        v
    };
    let wide = clip::offset(&[to(a)], gap * 1000.0 * 0.98, 50.0);
    clip::boolean(clip::BoolKind::Intersect, &wide, &[to(b)]).is_empty()
}
/// An L: 60 x 60 with a 40 x 40 corner cut out.
fn ell() -> Poly {
    vec![
        [0.0, 0.0],
        [60.0, 0.0],
        [60.0, 20.0],
        [20.0, 20.0],
        [20.0, 60.0],
        [0.0, 60.0],
    ]
}

#[test]
fn by_shape_an_l_goes_into_the_corner_of_the_one_before() {
    // two L shapes: their boxes (60 x 60) do not fit twice side by side on 100 wide, but the shapes interlock when one is turned
    let parts = vec![Part::solid(vec![ell()]), Part::solid(vec![ell()])];
    let by_box = nest(
        &[(60.0, 60.0), (60.0, 60.0)],
        [0.0, 0.0, 100.0, 100.0],
        4.0,
        true,
        &[],
    );
    let r = fit(
        &parts,
        [0.0, 0.0, 100.0, 100.0],
        4.0,
        &[0.0, 90.0, 180.0, 270.0],
        &[],
    );
    assert_eq!(r.placed.len(), 2, "{r:?}");
    let (a, b) = (
        at(&parts[0].outline[0], &r.placed[0]),
        at(&parts[1].outline[0], &r.placed[1]),
    );
    assert!(apart(&a, &b, 4.0), "the two L shapes touch: {a:?} {b:?}");
    let top = |p: &Poly| p.iter().map(|q| q[1]).fold(0.0_f64, f64::max);
    let used = top(&a).max(top(&b));
    let by_box_top = by_box
        .placed
        .iter()
        .map(|p| p.y + 60.0)
        .fold(0.0_f64, f64::max);
    assert!(
        used < by_box_top - 1.0 || by_box.placed.len() < 2,
        "interlocked ({used}) should use less height than the boxes ({by_box_top})"
    );
    assert!(a
        .iter()
        .chain(&b)
        .all(|q| q[0] >= -1e-6 && q[1] >= -1e-6 && q[0] <= 100.0 + 1e-6 && q[1] <= 100.0 + 1e-6));
}

#[test]
fn by_shape_parts_keep_the_gap_and_clear_of_clamps() {
    let parts: Vec<Part> = (0..6)
        .map(|i| {
            Part::solid(vec![if i % 2 == 0 {
                ell()
            } else {
                rect(0.0, 0.0, 25.0, 15.0)
            }])
        })
        .collect();
    let clamp = [[0.0, 0.0, 30.0, 100.0]];
    let r = fit(&parts, [0.0, 0.0, 200.0, 100.0], 5.0, &[0.0, 90.0], &clamp);
    assert!(r.placed.len() >= 5, "{r:?}");
    let shapes: Vec<Poly> = r
        .placed
        .iter()
        .map(|f| at(&parts[f.item].outline[0], f))
        .collect();
    for (i, a) in shapes.iter().enumerate() {
        assert!(
            apart(a, &rect(0.0, 0.0, 30.0, 100.0), 5.0),
            "part {i} is too near the clamp"
        );
        for b in shapes.iter().skip(i + 1) {
            assert!(apart(a, b, 5.0), "two parts are closer than the gap");
        }
    }
}

#[test]
fn by_shape_what_does_not_fit_is_left_out_and_the_layout_repeats() {
    let parts = vec![
        Part::solid(vec![rect(0.0, 0.0, 80.0, 80.0)]),
        Part::solid(vec![rect(0.0, 0.0, 80.0, 80.0)]),
        Part::solid(vec![rect(0.0, 0.0, 300.0, 5.0)]),
    ];
    let a = fit(&parts, [0.0, 0.0, 100.0, 100.0], 2.0, &[0.0], &[]);
    assert_eq!(a.left_out, vec![1, 2], "{a:?}");
    assert_eq!(a.placed.len(), 1);
    assert_eq!(
        a.placed,
        fit(&parts, [0.0, 0.0, 100.0, 100.0], 2.0, &[0.0], &[]).placed
    );
}

#[test]
fn a_small_part_goes_into_the_hole_of_a_big_one() {
    // a 90 x 90 plate with a 50 x 50 hole, and a 30 x 30 part: the sheet is only just big enough for the plate
    let plate = Part {
        outline: vec![rect(0.0, 0.0, 90.0, 90.0)],
        holes: vec![rect(20.0, 20.0, 50.0, 50.0)],
        islands: vec![],
    };
    let small = Part::solid(vec![rect(0.0, 0.0, 30.0, 30.0)]);
    let sheet = [0.0, 0.0, 100.0, 100.0];
    let with = fit(&[plate.clone(), small.clone()], sheet, 4.0, &[0.0], &[]);
    assert_eq!(with.placed.len(), 2, "{with:?}");
    let b = at(
        &small.outline[0],
        with.placed.iter().find(|f| f.item == 1).unwrap(),
    );
    // the small part is inside the hole's window, apart from its wall by the gap
    let (px, py) = (
        with.placed.iter().find(|f| f.item == 0).unwrap().x,
        with.placed.iter().find(|f| f.item == 0).unwrap().y,
    );
    assert!(
        b.iter().all(|q| q[0] >= px + 20.0 + 4.0 - 1e-6
            && q[0] <= px + 70.0 - 4.0 + 1e-6
            && q[1] >= py + 20.0 + 4.0 - 1e-6
            && q[1] <= py + 70.0 - 4.0 + 1e-6),
        "{b:?} not in the hole of the plate at {px},{py}"
    );
    // without the hole being usable it does not fit
    let solid = Part::solid(plate.outline.clone());
    let without = fit(&[solid, small], sheet, 4.0, &[0.0], &[]);
    assert_eq!(without.left_out, vec![1], "{without:?}");
}

#[test]
fn a_part_too_big_for_the_hole_stays_out_and_what_stands_in_the_hole_stays_clear() {
    // an island of 20 x 20 stands in the middle of a 50 x 50 hole: a 30 x 30 part has no room there any more
    let plate = Part {
        outline: vec![rect(0.0, 0.0, 90.0, 90.0)],
        holes: vec![rect(20.0, 20.0, 50.0, 50.0)],
        islands: vec![rect(35.0, 35.0, 20.0, 20.0)],
    };
    let small = Part::solid(vec![rect(0.0, 0.0, 30.0, 30.0)]);
    let r = fit(&[plate, small], [0.0, 0.0, 100.0, 100.0], 4.0, &[0.0], &[]);
    assert_eq!(r.left_out, vec![1], "{r:?}");
}

fn distance(a: &Poly, b: &Poly) -> f64 {
    let to_edge = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        let d = [r[0] - q[0], r[1] - q[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).max(1e-18);
        let t = (((p[0] - q[0]) * d[0] + (p[1] - q[1]) * d[1]) / l).clamp(0.0, 1.0);
        (p[0] - q[0] - t * d[0]).hypot(p[1] - q[1] - t * d[1])
    };
    let one = |a: &Poly, b: &Poly| {
        a.iter()
            .flat_map(|&p| (0..b.len()).map(move |j| to_edge(p, b[j], b[(j + 1) % b.len()])))
            .fold(f64::INFINITY, f64::min)
    };
    one(a, b).min(one(b, a))
}
/// The area two outlines share, mm².
fn shared(a: &Poly, b: &Poly) -> f64 {
    let to = |p: &Poly| -> clip::Path {
        let mut v: clip::Path = p
            .iter()
            .map(|q| q.map(|c| (c * 1000.0).round() as i64))
            .collect();
        if clip::area(&v) < 0.0 {
            v.reverse();
        }
        v
    };
    let both = clip::boolean(clip::BoolKind::Intersect, &[to(a)], &[to(b)]);
    both.iter().map(|p| clip::area(p)).sum::<f64>().abs() / 1e6
}
/// Every placed part lies on the sheet, clear of the others and of `blocked`, and every part is placed or left out, once.
fn check(parts: &[Part], sheet: [f64; 4], gap: f64, blocked: &[[f64; 4]], r: &Fitting) {
    let mut seen: Vec<usize> = r.placed.iter().map(|f| f.item).collect();
    seen.extend(&r.left_out);
    seen.sort_unstable();
    assert_eq!(seen, (0..parts.len()).collect::<Vec<_>>());
    let mut all: Vec<Poly> = r
        .placed
        .iter()
        .map(|f| at(&parts[f.item].outline[0], f))
        .collect();
    for q in all.iter().flatten() {
        assert!(q[0] >= sheet[0] - 2e-3 && q[0] <= sheet[2] + 2e-3, "{q:?}");
        assert!(q[1] >= sheet[1] - 2e-3 && q[1] <= sheet[3] + 2e-3, "{q:?}");
    }
    let n = all.len();
    all.extend(blocked.iter().map(|&b| Part::from_box(b).outline.remove(0)));
    for i in 0..n {
        for j in i + 1..all.len() {
            let d = distance(&all[i], &all[j]);
            assert!(d >= gap - 3e-3, "{i} and {j} are {d} apart, not {gap}");
            // touching parts (no gap) may share a sliver of a micrometre or two
            let area = shared(&all[i], &all[j]);
            assert!(area < 0.3, "{i} and {j} overlap by {area} mm²");
        }
    }
}
fn mixed(rng: &mut impl FnMut(f64, f64) -> f64, n: usize) -> Vec<Part> {
    (0..n)
        .map(|i| {
            let (w, h) = (rng(8.0, 60.0), rng(8.0, 60.0));
            Part::solid(vec![match i % 4 {
                0 => rect(0.0, 0.0, w, h),
                1 => vec![[0.0, 0.0], [w, 0.0], [w * rng(0.0, 1.0), h]],
                2 => ell()
                    .iter()
                    .map(|q| [q[0] * w / 60.0, q[1] * h / 60.0])
                    .collect(),
                _ => (0..24)
                    .map(|k| {
                        let a = k as f64 / 24.0 * std::f64::consts::TAU;
                        [w / 2.0 * a.cos(), h / 2.0 * a.sin()]
                    })
                    .collect(),
            }])
        })
        .collect()
}

#[test]
fn every_layout_keeps_the_gap_and_stays_on_the_sheet() {
    let mut state = 7_u64;
    let mut rng = |a: f64, b: f64| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        a + (b - a) * ((state >> 33) as f64 / (1_u64 << 31) as f64)
    };
    for (case, angles) in [
        &[0.0][..],
        &[0.0, 180.0],
        &[0.0, 90.0, 180.0, 270.0],
        &[0.0, 30.0, 45.0],
    ]
    .into_iter()
    .cycle()
    .take(8)
    .enumerate()
    {
        let parts = mixed(&mut rng, 8 + case * 2);
        let gap = [0.0, 3.0, 6.35][case % 3];
        let sheet = [2.0, 5.0, 182.0, 155.0];
        let clamp = [[60.0, 0.0, 85.0, 30.0], [170.0, 100.0, 190.0, 110.0]];
        let r = fit(&parts, sheet, gap, angles, &clamp);
        assert!(r.placed.len() >= 5, "{r:?}");
        check(&parts, sheet, gap, &clamp, &r);
        assert_eq!(
            r.placed,
            fit(&parts, sheet, gap, angles, &clamp).placed,
            "the same again"
        );
    }
}

#[test]
fn a_part_as_large_as_the_sheet_fits_and_one_that_is_larger_does_not() {
    let sheet = [3.0, 3.0, 2437.0, 1217.0];
    let r = fit(
        &[Part::solid(vec![rect(0.0, 0.0, 2434.0, 1214.0)])],
        sheet,
        6.0,
        &[0.0],
        &[],
    );
    assert_eq!(
        (r.placed.len(), r.placed[0].x, r.placed[0].y),
        (1, 3.0, 3.0)
    );
    let r = fit(
        &[Part::solid(vec![rect(0.0, 0.0, 2434.1, 50.0)])],
        sheet,
        6.0,
        &[0.0],
        &[],
    );
    assert_eq!(r.left_out, [0]);
}

#[test]
fn equal_panels_fill_the_sheet_at_least_as_well_as_rows_of_boxes() {
    // (sheet, panel, how many there is room for in the best rows)
    for (sheet, w, h, rows) in [
        ([3.0, 3.0, 2437.0, 1217.0], 600.0, 400.0, 12),
        ([3.0, 3.0, 2437.0, 1217.0], 400.0, 300.0, 21),
        ([3.0, 3.0, 2437.0, 1217.0], 300.0, 200.0, 35),
        ([3.0, 3.0, 597.0, 397.0], 100.0, 50.0, 35),
    ] {
        let parts = vec![Part::solid(vec![rect(0.0, 0.0, w, h)]); 60];
        let r = fit(&parts, sheet, 6.0, &[0.0, 90.0, 180.0, 270.0], &[]);
        assert!(
            r.placed.len() >= rows,
            "{w} x {h}: {} of {rows}",
            r.placed.len()
        );
        check(&parts, sheet, 6.0, &[], &r);
    }
}

#[test]
fn triangles_pair_up_and_the_sheet_is_filled_from_the_side_that_saves_most() {
    let parts = vec![Part::solid(vec![vec![[0.0, 0.0], [120.0, 0.0], [0.0, 80.0]]]); 16];
    let sheet = [0.0, 0.0, 600.0, 400.0];
    let r = fit(&parts, sheet, 6.0, &[0.0, 90.0, 180.0, 270.0], &[]);
    check(&parts, sheet, 6.0, &[], &r);
    let far = |k: usize| {
        r.placed
            .iter()
            .flat_map(|f| at(&parts[0].outline[0], f))
            .map(|q| q[k])
            .fold(0.0, f64::max)
    };
    let used = (far(0) / 600.0_f64).min(far(1) / 400.0);
    assert_eq!(r.placed.len(), 16);
    assert!(
        used < 0.5,
        "{used} of the sheet; their boxes would take 0.86"
    );
}

#[test]
fn a_line_and_shapes_already_on_the_sheet_keep_their_gap() {
    // a level line has no inside, but takes its room; an L that stays leaves its corner free
    let parts = vec![
        Part::solid(vec![rect(0.0, 0.0, 50.0, 0.0)]),
        Part::solid(vec![rect(0.0, 0.0, 30.0, 30.0)]),
    ];
    let p = Problem {
        parts: &parts,
        sheet: [0.0, 0.0, 64.0, 64.0],
        gap: 4.0,
        angles: &[],
        blocked: &[Part::solid(vec![ell()])],
    };
    let r = pack(&p);
    let small = r
        .placed
        .iter()
        .find(|f| f.item == 1)
        .expect("in the corner of the L");
    assert!(small.x >= 24.0 - 2e-3 && small.y >= 24.0 - 2e-3, "{r:?}");
    let line = fit(&parts, [0.0, 0.0, 64.0, 64.0], 4.0, &[], &[]);
    assert_eq!(line.placed.len(), 2);
    assert!(
        distance(
            &at(&parts[0].outline[0], &line.placed[0]),
            &at(&parts[1].outline[0], &line.placed[1])
        ) >= 4.0 - 2e-3
    );
}

#[test]
fn a_search_starts_with_what_pack_finds_gets_better_and_ends_by_itself() {
    let mut k = 0.0;
    let parts = mixed(
        &mut |a, b| {
            k += 0.618;
            a + (b - a) * (k % 1.0)
        },
        24,
    );
    let p = Problem {
        parts: &parts,
        sheet: [0.0, 0.0, 200.0, 150.0],
        gap: 3.0,
        angles: &[0.0, 90.0, 180.0, 270.0],
        blocked: &[],
    };
    let mut search = Search::new(&p, Default::default());
    assert!(search.best().placed.is_empty() && !search.done());
    assert!(search.round(), "the first round gives a layout");
    let first = search.best();
    assert_eq!(first.placed, pack(&p).placed);
    let (mut shown, mut rounds) = ((first.placed.len(), search.used()), 1);
    while !search.done() {
        let changed = search.round();
        rounds += 1;
        assert!(rounds < 1000, "it ends");
        let now = (search.best().placed.len(), search.used());
        if changed {
            assert!(now.0 >= shown.0 && now != shown, "{shown:?} {now:?}");
            check(&parts, p.sheet, p.gap, &[], &search.best());
        } else {
            assert_eq!(now, shown, "nothing changes unsaid");
        }
        shown = now;
    }
    assert!(rounds > 3 && shown.0 >= first.placed.len());
    assert!(!search.only_one(), "it may be asked to go on");
    // the same number of rounds gives the same layout
    let mut again = Search::new(&p, Default::default());
    let mut twin = Search::new(&p, Default::default());
    for _ in 0..4 {
        assert_eq!(again.round(), twin.round());
        assert_eq!(again.best().placed, twin.best().placed);
    }
}

#[test]
fn a_search_ends_at_once_when_nothing_can_change_or_it_is_told_to_stop() {
    let one = [Part::solid(vec![rect(0.0, 0.0, 50.0, 20.0)])];
    let p = Problem {
        parts: &one,
        sheet: [0.0, 0.0, 200.0, 150.0],
        gap: 3.0,
        angles: &[0.0, 90.0],
        blocked: &[],
    };
    let mut search = Search::new(&p, Default::default());
    assert!(search.round() && search.done() && search.only_one());
    let many = vec![one[0].clone(); 2000];
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut stopped = Search::new(&Problem { parts: &many, ..p }, stop);
    stopped.round();
    assert!(stopped.best().placed.is_empty());
    let no_sheet = Problem {
        sheet: [10.0, 0.0, 5.0, 5.0],
        ..p
    };
    let mut none = Search::new(&no_sheet, Default::default());
    assert!(none.round() && none.done());
    assert_eq!(none.best().left_out, [0]);
}

/// A drawing in the wrong units: hundreds of parts, each larger than the sheet, are turned down at once. Without that the search went on
/// for minutes over layouts with nothing in them, in the window's own thread.
#[test]
fn hundreds_of_parts_that_are_all_too_large_are_turned_down_at_once() {
    let mut parts: Vec<Part> = (0..500)
        .map(|k| Part::solid(vec![rect(0.0, 0.0, 700.0 + (k % 7) as f64, 700.0)]))
        .collect();
    let r = fit(&parts, [0.0, 0.0, 600.0, 400.0], 6.0, &[0.0, 90.0], &[]);
    assert!(r.placed.is_empty() && r.left_out.len() == 500);
    // and one that fits among them is still placed
    parts[250] = Part::solid(vec![rect(0.0, 0.0, 70.0, 50.0)]);
    let r = fit(&parts, [0.0, 0.0, 600.0, 400.0], 6.0, &[0.0, 90.0], &[]);
    assert!(r.placed.len() == 1 && r.placed[0].item == 250);
}

/// Parts that would fit on an empty sheet, but not beside the clamp in the middle of it: turned down at once too, however much else is on
/// the sheet.
#[test]
fn parts_without_a_place_beside_what_is_there_are_turned_down_at_once() {
    let parts = [
        Part::solid(vec![rect(0.0, 0.0, 1190.0, 590.0)]),
        Part::solid(vec![rect(0.0, 0.0, 1180.0, 592.0)]),
    ];
    let mut blocked = vec![Part::from_box([560.0, 280.0, 600.0, 320.0])];
    blocked.extend((0..1000).map(|k| {
        let (x, y) = (15.0 * (k % 78) as f64, 15.0 * (k / 78) as f64);
        Part::from_box([x, y, x + 5.0, y + 5.0])
    }));
    let problem = Problem {
        parts: &parts,
        sheet: [0.0, 0.0, 1200.0, 600.0],
        gap: 6.0,
        angles: &[0.0, 90.0],
        blocked: &blocked,
    };
    let mut search = Search::new(&problem, Default::default());
    assert!(search.only_one() && search.round() && search.done());
    assert_eq!(search.best().left_out, [0, 1]);
}
