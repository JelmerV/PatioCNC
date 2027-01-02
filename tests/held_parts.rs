//! "Part cut loose" and "Holding tab cut through": the warnings against the material the program's own moves leave, cell by cell. The model here knows
//! nothing of tabs, parts or openings: it cuts a grid of cells at the bottom of the stock and looks at what no longer hangs on the rest.
use patiocnc_core::checks::{self, Finding, Kind};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::role::ToolRole;
use patiocnc_core::selection::Selection;
use patiocnc_core::{arrays, expand, generate, ids, parts, shapes};

/// Width of a cell of the model, mm.
const CELL: f64 = 0.3;
const THICK: f64 = 12.0;
/// Wood this thin (mm) at the bottom of a cut holds nothing.
const SKIN: f64 = 0.1;

type Rect = [f64; 4];

/// An outside profile through the stock round all of `outlines`, with the standard 3.175 mm end mill; `tabs`: which shape, and where
/// in its box, or None for four on each, evenly spaced.
fn profile(outlines: Vec<LoopData>, tabs: Option<&[(usize, f64, f64)]>) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (900.0, 900.0, THICK);
    d.machine = None;
    d.loops = outlines;
    ids::normalize(&mut d);
    let all = all(&d);
    shapes::add_operation(&mut d, &all, OpKind::Outside);
    let on = |&(k, u, v): &(usize, f64, f64)| {
        let b = shapes::bbox(&d.loops[k]).unwrap();
        let at = [b[0] + u * (b[2] - b[0]), b[1] + v * (b[3] - b[1])];
        shapes::tab_anchor(&d.loops, d.loops[k].id, at).unwrap()
    };
    let placed = tabs.map(|t| t.iter().map(on).collect());
    let p = &mut d.ops[0].p;
    (p.depth, p.through, p.tabs, p.tab_pts) = (THICK, false, true, placed);
    d
}

fn rects(all: &[Rect]) -> Vec<LoopData> {
    let one = |r: &Rect| shapes::new_rect([r[0], r[1]], [r[2], r[3]], 0.0, None);
    all.iter().map(one).collect()
}

fn all(d: &ProjectData) -> Selection {
    d.loops.iter().map(|l| l.id).collect()
}

fn repeat(d: &mut ProjectData, what: ObjectId, cols: u32, rows: u32, gap: f64) {
    let grid = GridArray {
        cols,
        rows,
        sx: gap,
        sy: gap,
        ..GridArray::default()
    };
    arrays::create_for(d, &[what].into(), grid);
}

/// The part of the line from `a`, which is not above `z`, to `b` that is not above `z` either.
fn below(a: [f64; 3], b: [f64; 3], z: f64) -> Option<([f64; 3], [f64; 3])> {
    let t = if b[2] <= z {
        1.0
    } else {
        (z - a[2]) / (b[2] - a[2])
    };
    (a[2] <= z).then(|| (a, [0, 1, 2].map(|k| a[k] + t * (b[k] - a[k]))))
}

/// How many pieces with a part in them the moves leave without a connection to the rest of the stock.
fn left_loose(d: &ProjectData) -> usize {
    let out = generate(d, Units::Metric).unwrap();
    let e = expand::cutting(d);
    let r = checks::tool_of(&e, 0, ToolRole::Main).unwrap().dia / 2.0;
    // the parts of the moves that leave no more than a skin: the tool ramps up and down over a tab
    let left = SKIN - THICK;
    let deep: Vec<_> = (out.moves.iter())
        .filter(|m| m.op == 0 && m.cut)
        .filter_map(|m| below(m.from, m.to, left).or_else(|| below(m.to, m.from, left)))
        .collect();
    let ends = || deep.iter().flat_map(|(a, b)| [a, b]);
    let edge = r + 3.0;
    let low = [0, 1].map(|k| ends().map(|p| p[k]).fold(f64::MAX, f64::min) - edge);
    let high = [0, 1].map(|k| ends().map(|p| p[k]).fold(f64::MIN, f64::max) + edge);
    let [w, h] = [0, 1].map(|k| ((high[k] - low[k]) / CELL) as usize + 1);
    let cell = |v: f64, k: usize| ((v - low[k]) / CELL).max(0.0) as usize;
    let middle = |i: usize, k: usize| low[k] + (i as f64 + 0.5) * CELL;

    // 0: material, 1: cut away
    let mut gone = vec![false; w * h];
    for (a, b) in &deep {
        let along = [b[0] - a[0], b[1] - a[1]];
        let long = along[0] * along[0] + along[1] * along[1];
        for j in cell(a[1].min(b[1]) - r, 1)..=cell(a[1].max(b[1]) + r, 1).min(h - 1) {
            for i in cell(a[0].min(b[0]) - r, 0)..=cell(a[0].max(b[0]) + r, 0).min(w - 1) {
                let p = [middle(i, 0) - a[0], middle(j, 1) - a[1]];
                let dot = p[0] * along[0] + p[1] * along[1];
                let t = if long > 0.0 {
                    (dot / long).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                gone[j * w + i] |= (p[0] - t * along[0]).hypot(p[1] - t * along[1]) <= r;
            }
        }
    }
    // the parts: the cells an odd number of outlines goes round
    let mut part = vec![false; w * h];
    for l in e.loops.iter().filter(|l| l.uses_operation(e.ops[0].id)) {
        let pts: Vec<[f64; 2]> = l
            .path()
            .iter()
            .map(|q| q.map(|v| v as f64 / 1000.0))
            .collect();
        for j in 0..h {
            let y = middle(j, 1);
            let sides = pts.iter().zip(pts.iter().cycle().skip(1));
            let across: Vec<f64> = sides
                .filter(|(a, b)| (a[1] > y) != (b[1] > y))
                .map(|(a, b)| a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]))
                .collect();
            for i in 0..w {
                let left = across.iter().filter(|x| **x < middle(i, 0)).count();
                part[j * w + i] ^= left % 2 == 1;
            }
        }
    }
    // the pieces: cells that touch; the first is what is outside all cuts
    let mut seen = gone;
    let (mut loose, mut first) = (0, true);
    for start in 0..w * h {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let (mut next, mut of_part) = (vec![start], 0);
        while let Some(q) = next.pop() {
            of_part += usize::from(part[q]);
            let (i, j) = (q % w, q / w);
            let beside = [
                (i > 0).then(|| q - 1),
                (i + 1 < w).then_some(q + 1),
                (j > 0).then(|| q - w),
                (j + 1 < h).then_some(q + w),
            ];
            for n in beside
                .into_iter()
                .flatten()
                .filter(|n| !seen[*n])
                .collect::<Vec<_>>()
            {
                if !std::mem::replace(&mut seen[n], true) {
                    next.push(n);
                }
            }
        }
        loose += usize::from(!first && of_part > 20);
        first = false;
    }
    loose
}

fn warnings(d: &ProjectData) -> Vec<Finding> {
    let out = generate(d, Units::Metric).unwrap();
    checks::run(d, &out)
}

/// Checks the model against `want`, and the warnings against the model: a piece that comes loose has a warning, that it is cut loose or
/// that its tabs are cut through, and nothing is called loose that is held.
#[track_caller]
fn expect(d: &ProjectData, want: usize, what: &str) {
    assert_eq!(left_loose(d), want, "the model: {what}");
    let kinds: Vec<Kind> = warnings(d).iter().map(|f| f.kind).collect();
    let loose = kinds.contains(&Kind::CutLoose);
    if want > 0 {
        assert!(loose || kinds.contains(&Kind::TabCut), "no warning: {what}");
    } else {
        assert!(!loose, "a false warning: {what}");
    }
}

/// The tabs of a part do not hold it where the cut round the part next to it goes over them.
#[test]
fn a_tab_that_the_cut_next_to_it_removes_holds_nothing() {
    // nine plates with four evenly spaced tabs each: 5 mm apart those of the middle one are all cut away
    // with high tabs the slopes at their feet still reach those of the plates beside it
    for (high, gap, free) in [
        (0.5, 4.0, 1),
        (0.5, 5.0, 1),
        (0.5, 8.0, 0),
        (2.0, 4.0, 0),
        (2.0, 5.0, 0),
    ] {
        let mut d = profile(rects(&[[20.0, 20.0, 60.0, 80.0]]), None);
        d.ops[0].p.tab_h = Some(high);
        let plate = d.loops[0].id;
        repeat(&mut d, plate, 3, 3, gap);
        expect(&d, free, &format!("tabs {high} high, gap {gap}"));
        if gap < 8.0 {
            let kinds: Vec<Kind> = warnings(&d).iter().map(|f| f.kind).collect();
            assert!(kinds.contains(&Kind::TabCut), "tabs {high} high, gap {gap}");
        }
    }
    // two plates 5 mm apart, the first with one tab, on the side of the second
    let pair = [[20.0, 20.0, 60.0, 80.0], [65.0, 20.0, 105.0, 80.0]];
    let far = (1, 1.0, 0.5);
    let over = |tabs: &[(usize, f64, f64)]| profile(rects(&pair), Some(tabs));
    expect(&over(&[(0, 1.0, 0.5), far]), 1, "cut away");
    expect(&over(&[(0, 0.0, 0.5), far]), 0, "on its free side");
    // with a tab of the second at the same place the two are one bridge
    expect(&over(&[(0, 1.0, 0.5), (1, 0.0, 0.5), far]), 0, "tab to tab");
    expect(
        &over(&[(0, 1.0, 0.5), (1, 0.0, 0.5)]),
        1,
        "tab to tab, both loose",
    );
    expect(
        &over(&[(0, 1.0, 0.2), (1, 0.0, 0.8), far]),
        1,
        "tabs that miss each other",
    );
}

/// A frame with a part in its opening, far from the edge of it and close to it.
#[test]
fn a_part_in_an_opening_is_held_when_what_it_hangs_on_is() {
    let frame = [[20.0, 20.0, 120.0, 120.0], [40.0, 40.0, 100.0, 100.0]];
    let (outer, edge, own) = ((0, 0.5, 0.0), (1, 0.5, 0.0), (2, 0.5, 0.0));
    let alone = |tabs: &[(usize, f64, f64)]| profile(rects(&frame), Some(tabs));
    expect(&alone(&[outer]), 0, "frame, tab outside");
    expect(&alone(&[edge]), 1, "frame, tab on the edge of the opening");
    let with = |inner: Rect, tabs: &[(usize, f64, f64)]| {
        profile(rects(&[frame[0], frame[1], inner]), Some(tabs))
    };
    let middle = [60.0, 60.0, 80.0, 80.0];
    let cases: [(&[_], usize); 7] = [
        (&[outer], 1),
        (&[edge], 2),
        (&[own], 2),
        (&[outer, edge], 1),
        (&[outer, own], 1),
        // the part, the ring and the frame hang together, and come loose as one piece
        (&[edge, own], 1),
        (&[outer, edge, own], 0),
    ];
    for (tabs, free) in cases {
        expect(&with(middle, tabs), free, &format!("{tabs:?}"));
    }
    // 5 mm from the lower edge of the opening: only tabs that meet hold
    let low = [60.0, 45.0, 80.0, 65.0];
    expect(&with(low, &[outer, own]), 1, "close, its own tab only");
    expect(&with(low, &[outer, edge, own]), 0, "close, tab to tab");
    let top = (2, 0.5, 1.0);
    expect(&with(low, &[outer, edge, top]), 1, "close, tabs apart");
}

/// Numbers that look random and are the same every time.
struct Dice(u64);
impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

/// Drawings of parts close together and far apart, with openings, parts in openings and tabs anywhere, loose or in a group that is
/// turned, mirrored and repeated: the warnings match what the moves leave.
#[test]
fn the_warning_is_what_the_moves_leave() {
    let gaps = [1.5, 4.0, 5.0, 5.8, 9.0, 14.0];
    let mut seen = [0; 3];
    for seed in 1..=120u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        (0..5).for_each(|_| _ = dice.below(2));
        let mut drawn: Vec<LoopData> = vec![];
        let mut x = 300.0;
        for _ in 0..1 + dice.below(3) {
            let size = [0; 2].map(|_| 20.0 + dice.below(50) as f64);
            let mut r = [x, 300.0, x + size[0], 300.0 + size[1]];
            x = r[2] + dice.of(&gaps);
            // a wall, then room for the cutter, then a wall
            for depth in 0..3 {
                drawn.push(match dice.below(3) {
                    0 => {
                        let radius = (r[2] - r[0]).min(r[3] - r[1]) / 2.0;
                        shapes::new_circle([r[0] + radius, r[1] + radius], radius, None)
                    }
                    _ => rects(&[r]).remove(0),
                });
                let round = drawn.last().is_some_and(|l| l.cr.is_some());
                let by = [0; 4].map(|_| {
                    if depth % 2 == 0 {
                        7.0
                    } else {
                        dice.of(&gaps[1..])
                    }
                });
                r = [r[0] + by[0], r[1] + by[1], r[2] - by[2], r[3] - by[3]];
                if round || dice.below(3) == 0 || r[2] - r[0] < 9.0 || r[3] - r[1] < 9.0 {
                    break;
                }
            }
        }
        let n = drawn.len();
        let share = 1 + dice.below(5);
        let mut tabs = vec![(0, 0.5, 0.0)];
        for k in (0..n).chain(0..n) {
            if dice.below(9) < share {
                tabs.push((
                    k,
                    dice.below(101) as f64 / 100.0,
                    dice.below(101) as f64 / 100.0,
                ));
            }
        }
        let even = dice.below(4) == 0;
        let mut d = profile(drawn, (!even).then_some(&tabs[..]));
        d.ops[0].p.tab_n = Some(1.0 + dice.below(4) as f64);
        if dice.below(5) == 0 {
            d.ops[0].p.w_leave = Some(0.5);
        }
        let grouped = dice.below(3);
        if grouped > 0 {
            let sel = all(&d);
            let g = parts::make_part(&mut d, &sel, "").unwrap();
            let i = &mut d.instances[0];
            (i.rot_deg, i.mirror) = (dice.of(&[0.0, 90.0, 33.0, 147.3]), dice.below(2) == 0);
            if grouped == 2 {
                repeat(&mut d, g, 2, 1, dice.of(&gaps[1..]));
            }
        }
        let want = left_loose(&d);
        let what = format!("seed {seed}, grouped {grouped}, evenly spaced {even}");
        expect(&d, want, &what);
        seen[want.min(2)] += 1;
    }
    assert!(
        seen.iter().all(|n| *n >= 10),
        "all kinds are there: {seen:?}"
    );
}

/// Another operation in a part is late only when that part is loose.
#[test]
fn only_a_cut_in_a_loose_part_comes_too_late() {
    let pair = [[20.0, 20.0, 60.0, 80.0], [80.0, 20.0, 120.0, 80.0]];
    for (x, late) in [(40.0, false), (100.0, true)] {
        let mut d = profile(rects(&pair), Some(&[(0, 0.0, 0.5)]));
        let mut hole = shapes::new_circle([x, 50.0], 5.0, None);
        hole.id = ids::fresh(&mut d);
        let id = hole.id;
        d.loops.push(hole);
        shapes::add_operation(&mut d, &[id].into(), OpKind::Pocket);
        let kinds: Vec<Kind> = warnings(&d).iter().map(|f| f.kind).collect();
        assert!(kinds.contains(&Kind::CutLoose), "{x}");
        assert_eq!(kinds.contains(&Kind::LooseOrder), late, "{x}");
    }
}

/// Outlines that touch in a point hang together by what the round cutter leaves in the corners between them.
#[test]
fn parts_that_touch_in_a_point_are_one_piece() {
    let two = [[20.0, 20.0, 50.0, 50.0], [50.0, 50.0, 80.0, 80.0]];
    let d = profile(rects(&two), Some(&[(0, 0.0, 0.5)]));
    expect(&d, 0, "one tab holds both");
}
