//! What the canvas shows of a Flute operation before its toolpath (`toolpath::flute_lines`) is what the toolpath then cuts.
use super::flute_flip::{flute_mut, grid, id, project, sel};
use patiocnc_core::commands::arrays;
use patiocnc_core::document::Document;
use patiocnc_core::flute::{Profile, Shape, Wave};
use patiocnc_core::model::{ProjectData, Units};
use patiocnc_core::toolpath::{flute_lines, FluteLines};
use patiocnc_core::{expand, generate, shapes};

const ALL: usize = 100_000;

/// The project of the flip tests with a side wave, and a closed path that starts at a point placed on it.
fn woven() -> ProjectData {
    let mut d = project().data;
    flute_mut(&mut d).side = Some(Wave {
        shape: Shape::Sine,
        amp: 3.0,
        len: 20.0,
        phase: 0.0,
    });
    let mut ring = shapes::new_circle([200.0, 100.0], 30.0, d.loops[0].first_operation());
    ring.id = id(4);
    d.loops.push(ring);
    d.sid = 4;
    d
}

/// How far `p` is from the segment `a`-`b`.
fn off(p: [f64; 3], (a, b): ([f64; 3], [f64; 3])) -> f64 {
    let d: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let l2: f64 = d.iter().map(|v| v * v).sum();
    let along: f64 = (0..3).map(|i| (p[i] - a[i]) * d[i]).sum();
    let t = if l2 > 0.0 {
        (along / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sq = (0..3).map(|i| (a[i] + d[i] * t - p[i]).powi(2));
    sq.sum::<f64>().sqrt()
}

/// Every point of the drawn lines is on a cut of the toolpath and the other way round (the project cuts in one pass; the program
/// leaves out points on a straight line, so points are held against lines).
fn assert_as_cut(d: &ProjectData, what: &str) {
    let out = generate(d, Units::Metric).unwrap();
    let cut: Vec<_> = out
        .moves
        .iter()
        .filter(|m| m.cut)
        .map(|m| (m.from, m.to))
        .collect();
    let z = |p: &[f64; 3]| [p[0], p[1], -p[2]];
    let shown: Vec<_> = flute_lines(d, ALL)
        .iter()
        .flat_map(|l| l.woven.iter())
        .flat_map(|l| l.windows(2).map(|w| (z(&w[0]), z(&w[1]))))
        .collect();
    assert!(shown.len() > 100 && cut.len() > 100, "{what}");
    for (from, to, side) in [(&shown, &cut, "shown"), (&cut, &shown, "cut")] {
        for (p, _) in from.iter().filter(|(p, _)| p[2] < -0.01) {
            let near = to.iter().map(|s| off(*p, *s)).fold(f64::MAX, f64::min);
            assert!(near < 0.005, "{what}: {p:?} is {side}, {near} mm off");
        }
    }
}

#[test]
fn the_woven_paths_are_the_ones_the_toolpath_cuts() {
    let mut d = woven();
    assert_eq!(flute_lines(&d, ALL)[0].woven.len(), 4);
    assert_as_cut(&d, "side offset");
    flute_mut(&mut d).flip = vec![id(2), id(4)];
    assert_as_cut(&d, "flipped");
    flute_mut(&mut d).profile = Profile::Constant;
    flute_mut(&mut d).fit = false;
    assert_as_cut(&d, "constant depth, the pattern at its own length");
}

#[test]
fn every_copy_of_a_live_array_is_shown() {
    let mut f = project();
    f.data = woven();
    let mut doc = Document::new(f, String::new());
    arrays::create_for(&mut doc, &sel(&[id(2), id(3)]), grid(), false).unwrap();
    let d = doc.data().clone();
    let n = expand::cutting(&d).loops.len();
    assert_eq!((d.loops.len(), n), (4, 6));
    let l = &flute_lines(&d, ALL)[0];
    assert_eq!((l.woven.len(), l.ins.len()), (n, n));
    assert_as_cut(&d, "array");
}

#[test]
fn the_in_end_is_where_the_taper_comes_in() {
    let mut d = project().data;
    // no pattern: nothing woven, the In ends alone
    let ins = |d: &ProjectData| -> Vec<([f64; 2], [f64; 2])> {
        let l: Vec<FluteLines> = flute_lines(d, ALL);
        assert!(l.iter().all(|l| l.woven.is_empty()));
        l.into_iter().flat_map(|l| l.ins).collect()
    };
    let (left, right) = ([-1.0, 0.0], [1.0, 0.0]);
    let at = |x: f64, y: f64| [x, y];
    assert_eq!(
        ins(&d),
        [
            (at(20.0, 20.0), left),
            (at(20.0, 40.0), left),
            (at(20.0, 60.0), left)
        ]
    );
    flute_mut(&mut d).flip = vec![id(2)];
    assert_eq!(ins(&d)[1], (at(120.0, 40.0), right));
    assert_eq!(ins(&d)[0], (at(20.0, 20.0), left));
    // ends that are the same, or a constant depth, have no In end to show
    if let Profile::Taper { inl, out, .. } = &mut flute_mut(&mut d).profile {
        *out = *inl;
    }
    assert!(flute_lines(&d, ALL).is_empty());
    flute_mut(&mut d).profile = Profile::Constant;
    assert!(flute_lines(&d, ALL).is_empty());
}

#[test]
fn a_closed_path_is_read_from_either_side_of_its_start() {
    let mut d = project().data;
    d.loops.truncate(1);
    let op = d.loops[0].first_operation();
    let mut l = shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, op);
    l.id = id(1);
    d.loops[0] = l;
    let a = flute_lines(&d, ALL)[0].ins.clone();
    flute_mut(&mut d).flip = vec![id(1)];
    let b = flute_lines(&d, ALL)[0].ins.clone();
    assert_eq!((a.len(), b.len()), (1, 1));
    assert_eq!(a[0].0, b[0].0, "one point is both ends");
    let dot = a[0].1[0] * b[0].1[0] + a[0].1[1] * b[0].1[1];
    assert!(dot.abs() < 1e-9, "a corner of a rectangle: {a:?} {b:?}");
}

#[test]
fn paths_beyond_the_budget_are_left_out_and_keep_their_in_end() {
    let d = woven();
    let one = flute_lines(&d, ALL)[0].woven[0].len();
    let few = &flute_lines(&d, one * 2)[0];
    assert!(few.woven.len() < 4 && !few.woven.is_empty());
    assert_eq!(few.ins.len(), 4);
    assert!(flute_lines(&d, 0)[0].woven.is_empty());
}
