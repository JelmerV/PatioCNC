//! A group cuts what its shapes cut loose: random plates with holes and parts in them, drawn in any order, are grouped (also groups in
//! groups, linked copies and live arrays), and nothing is cut that the same shapes do not cut as loose ones in any other order, or left
//! uncut or less deep. What lies inside an outline is cut before it. `ANY_ORDER_SEEDS` sets how many drawings of each kind of
//! operation, `ANY_ORDER_FROM` the first and `ANY_ORDER_KIND` one kind.
use super::group_cuts::{grid, shape_kinds, work, Rng, Work};
use patiocnc_core::commands::groups;
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::sheets::{self, SheetOutput};
use patiocnc_core::{expand, shapes, Output};
use std::collections::BTreeMap;

/// A closed outline of a plate, hole or part: its box and the outline around it.
struct Drawn {
    lo: [f64; 2],
    hi: [f64; 2],
    around: Option<usize>,
}

/// V-carving is slow on large shapes.
fn scale(kind: OpKind) -> f64 {
    match kind {
        OpKind::VCarve => 0.2,
        _ => 1.0,
    }
}

/// Plates with holes, and parts in some of the holes, all in one operation of `kind`.
fn drawing(rng: &mut Rng, kind: OpKind) -> (ProjectData, Vec<Drawn>) {
    let mut d = grid(kind);
    let op = d.ops[0].id;
    (d.stock.w, d.stock.h) = (1000.0, 1000.0);
    d.ops[0].p.depth = [1.0, 6.0, d.stock.t][rng.below(3)];
    if matches!(
        kind,
        OpKind::VCarve
            | OpKind::Inlay
            | OpKind::Plug
            | OpKind::Chamfer
            | OpKind::Draw
            | OpKind::Flute
    ) {
        d.ops[0].p.depth = 1.0;
    }
    d.ops[0].p.tabs = matches!(kind, OpKind::Outside | OpKind::Online) && rng.below(3) == 0;
    // every other drawing is a regular grid, where many ways are equally long
    let even = rng.below(2) == 0;
    // some have outlines that overlap, touch, or lie on each other
    let mess = rng.below(4) == 0;
    // (the library that finds the middle of a plug's area stops a debug build at such outlines, loose ones too)
    let mess = mess && kind != OpKind::Plug;
    let pitch = if mess { 50.0 } else { 130.0 };
    let odd = |rng: &mut Rng, n: usize| if even { 0.0 } else { rng.below(n) as f64 };
    let mut all: Vec<(LoopData, Drawn)> = vec![];
    let put =
        |all: &mut Vec<(LoopData, Drawn)>, round: bool, at: [f64; 2], size: [f64; 2], around| {
            let k = scale(kind);
            let (at, size) = (at.map(|v| v * k), size.map(|v| v * k));
            let hi = [at[0] + size[0], at[1] + size[1]];
            let l = match round {
                true => shapes::new_circle(
                    [at[0] + size[0] / 2.0, at[1] + size[0] / 2.0],
                    size[0] / 2.0,
                    Some(op),
                ),
                false => shapes::new_rect(at, hi, 0.0, Some(op)),
            };
            all.push((l, Drawn { lo: at, hi, around }));
        };
    match kind {
        OpKind::Drill | OpKind::Bore | OpKind::Flute => {
            for _ in 0..4 + rng.below(10) {
                let at = [
                    20.0 + rng.below(40) as f64 * 14.0,
                    20.0 + rng.below(20) as f64 * 25.0,
                ];
                let l = match kind {
                    OpKind::Drill => shapes::new_point(at, Some(op)),
                    OpKind::Bore => shapes::new_circle(at, 6.0, Some(op)),
                    _ => shapes::new_poly(
                        &[at, [at[0] + 11.0, at[1] + rng.below(12) as f64]],
                        false,
                        Some(op),
                    )
                    .unwrap(),
                };
                all.push((
                    l,
                    Drawn {
                        lo: at,
                        hi: at,
                        around: None,
                    },
                ));
            }
        }
        _ => {
            for k in 0..2 + rng.below(4) {
                let at = [
                    20.0 + (k % 3) as f64 * pitch,
                    20.0 + (k / 3) as f64 * pitch + odd(rng, 20),
                ];
                let (w, h) = (100.0 + odd(rng, 9), 70.0 + odd(rng, 30));
                let plate = all.len();
                put(&mut all, false, at, [w, h], None);
                for n in 0..rng.below(3) {
                    let size = 32.0 + odd(rng, 8);
                    let at = [at[0] + 10.0 + 44.0 * n as f64, at[1] + 12.0 + odd(rng, 8)];
                    put(&mut all, rng.below(2) == 0, at, [size; 2], Some(plate));
                    if rng.below(3) == 0 {
                        put(
                            &mut all,
                            false,
                            [at[0] + 10.0, at[1] + 10.0],
                            [size - 20.0; 2],
                            Some(plate),
                        );
                    }
                }
            }
        }
    }
    if mess {
        for _ in 0..1 + rng.below(2) {
            let twice = all[rng.below(all.len())].0.clone();
            all.push((
                twice,
                Drawn {
                    lo: [0.0; 2],
                    hi: [0.0; 2],
                    around: None,
                },
            ));
        }
        for (_, drawn) in &mut all {
            drawn.around = None;
        }
    }
    // drawn in any order
    let n = all.len();
    let mut order: Vec<usize> = (0..n).collect();
    for k in (1..n).rev() {
        order.swap(k, rng.below(k + 1));
    }
    d.loops = order.iter().map(|&k| all[k].0.clone()).collect();
    for l in &mut d.loops {
        if l.closed() && rng.below(3) == 0 {
            l.start = shapes::places::round(l, rng.below(8) as f64 / 8.0);
        }
    }
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    (d, all.into_iter().map(|(_, d)| d).collect())
}

/// Where the second sheet starts.
const SECOND_X: f64 = 1250.0;

/// What lies right of the first plate goes to a second sheet. Both are high enough for all copies.
fn on_two_sheets(d: &mut ProjectData, drawn: &mut [Drawn]) {
    let from = 145.0 * scale(d.ops[0].p.kind);
    d.stock.h = 6000.0;
    let stock = d.stock.clone();
    d.sheets.push(Sheet {
        id: ObjectId::NONE,
        x: SECOND_X,
        y: 0.0,
        stock,
        clamps: None,
    });
    for l in &mut d.loops {
        if shapes::bbox(l).is_some_and(|b| b[0] >= from) {
            shapes::translate(l, SECOND_X, 0.0);
        }
    }
    for b in drawn.iter_mut().filter(|b| b.lo[0] >= from) {
        (b.lo[0], b.hi[0]) = (b.lo[0] + SECOND_X, b.hi[0] + SECOND_X);
    }
    patiocnc_core::ids::normalize(d);
}

/// The outlines on sheet `k`, from its corner. Those of the other one go nowhere near it.
fn of_sheet(drawn: &[Drawn], k: usize) -> Vec<Drawn> {
    let on = |b: &Drawn| usize::from(b.lo[0] >= SECOND_X) == k;
    let x = k as f64 * SECOND_X;
    let moved = |b: &Drawn| Drawn {
        lo: [b.lo[0] - x, b.lo[1]],
        hi: [b.hi[0] - x, b.hi[1]],
        around: b.around.filter(|a| on(b) && on(&drawn[*a])),
    };
    drawn.iter().map(moved).collect()
}

/// The shapes `g` cuts as loose shapes, in any order.
fn loose(rng: &mut Rng, g: &ProjectData) -> ProjectData {
    let mut d = expand::cutting(g).into_owned();
    for k in (1..d.loops.len()).rev() {
        d.loops.swap(k, rng.below(k + 1));
    }
    for l in &mut d.loops {
        (l.id, l.grp) = (ObjectId::NONE, None);
    }
    patiocnc_core::ids::normalize(&mut d);
    d
}

/// Groups of random shapes and groups, some of them copied or repeated.
fn grouped(rng: &mut Rng, d: &ProjectData) -> ProjectData {
    let mut doc = Document::new(
        ProjectFile {
            data: d.clone(),
            ..shapes::blank_project()
        },
        String::new(),
    );
    let k = scale(d.ops[0].p.kind);
    for _ in 0..1 + rng.below(4) {
        let d = doc.data();
        let all: Vec<ObjectId> = (d.loops.iter().map(|l| l.id))
            .chain(d.instances.iter().map(|i| i.id))
            .collect();
        let sel: Selection = all.into_iter().filter(|_| rng.below(3) == 0).collect();
        let _ = groups::group(&mut doc, &sel);
        let tops: Vec<ObjectId> = doc.data().instances.iter().map(|i| i.id).collect();
        if tops.is_empty() {
            continue;
        }
        let one = Selection::from([tops[rng.below(tops.len())]]);
        match rng.below(6) {
            0 => drop(groups::duplicate_linked(&mut doc, &one, [0.0, 400.0 * k])),
            1 if doc.data().arrays.is_empty() => {
                let cells = GridArray {
                    cols: 1,
                    rows: 2,
                    sx: 1.0,
                    sy: 900.0 * k,
                    ..GridArray::default()
                };
                drop(groups::array(&mut doc, &one, cells));
            }
            _ => {}
        }
    }
    doc.data().clone()
}

/// The outlines that are cut through or to their depth before something inside them is finished.
fn too_soon(o: &Output, drawn: &[Drawn]) -> Vec<(usize, usize)> {
    let on = |p: [f64; 3], b: &Drawn| {
        let near = 4.0;
        let out = (0..2).all(|a| p[a] > b.lo[a] - near && p[a] < b.hi[a] + near);
        let ins = (0..2).all(|a| p[a] > b.lo[a] + near && p[a] < b.hi[a] - near);
        out && !ins
    };
    let cuts: Vec<_> = o
        .moves
        .iter()
        .filter(|m| m.cut && m.to[2] < -1e-6)
        .collect();
    let low = cuts.iter().map(|m| m.to[2]).fold(0.0, f64::min);
    let mut bad = vec![];
    for (i, b) in drawn.iter().enumerate() {
        let Some(a) = b.around else { continue };
        let last = cuts.iter().rposition(|m| on(m.to, b));
        let first = cuts
            .iter()
            .position(|m| on(m.to, &drawn[a]) && !on(m.to, b) && m.to[2] < low + 1e-3);
        if let (Some(last), Some(first)) = (last, first) {
            if first < last {
                bad.push((i, a));
            }
        }
    }
    bad
}

/// Compares random drawings of `kind`. Returns how often each answer came and what is wrong.
fn compared(
    kind: OpKind,
    seeds: std::ops::Range<u64>,
    several: bool,
) -> (BTreeMap<&'static str, usize>, Vec<String>) {
    let mut seen = BTreeMap::new();
    let mut wrong = vec![];
    for seed in seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ kind as u64);
        let (mut d, mut drawn) = drawing(&mut rng, kind);
        if several {
            on_two_sheets(&mut d, &mut drawn);
        }
        let drawn = [0, 1].map(|k| of_sheet(&drawn, k));
        let g = grouped(&mut rng, &d);
        let d = loose(&mut rng, &g);
        let program = |d: &ProjectData| sheets::generate(d, Units::Metric);
        let (a, b) = match (program(&d), program(&g)) {
            (Ok(a), Ok(b)) => (a, b),
            (a, b) => {
                *seen.entry("refused").or_default() += 1;
                let (a, b) = (a.err(), b.err());
                if a != b {
                    wrong.push(format!("{kind:?} {seed}: {a:?} {b:?}"));
                }
                continue;
            }
        };
        let on = |all: &[SheetOutput]| all.iter().map(|p| p.index).collect::<Vec<_>>();
        if on(&a) != on(&b) {
            wrong.push(format!("{kind:?} {seed}: sheets {:?} {:?}", on(&a), on(&b)));
            continue;
        }
        if matches!(kind, OpKind::Outside | OpKind::Inside | OpKind::Online) {
            for part in a.iter().chain(&b) {
                let soon = too_soon(&part.out, &drawn[part.index]);
                if !soon.is_empty() {
                    wrong.push(format!(
                        "{kind:?} {seed}: cut after what is around it: {soon:?}"
                    ));
                }
            }
        }
        for (n, (a, b)) in a.iter().zip(&b).enumerate() {
            let (a, b) = (&a.out, &b.out);
            let same = work(a, b);
            let mut what = match same {
                Work::Same => "same program",
                Work::Order => "another order",
                Work::Entry => "another way in",
                Work::Other(..) => "another cut",
            };
            // an outline without a start point is begun where the tool comes from, and its automatic tabs are laid out from there
            if matches!(same, Work::Other(..)) && a.tab_marks.len() == b.tab_marks.len() {
                let bare = |d: &ProjectData| {
                    let mut d = d.clone();
                    d.ops.iter_mut().for_each(|o| o.p.tabs = false);
                    program(&d)
                };
                if let (true, Ok(a), Ok(b)) = (d.ops[0].p.tabs, bare(&d), bare(&g)) {
                    if !matches!(work(&a[n].out, &b[n].out), Work::Other(..)) {
                        what = "tabs elsewhere";
                    }
                }
            }
            *seen.entry(what).or_default() += 1;
            if what == "another cut" {
                wrong.push(format!("{kind:?} {seed}: {same:?}"));
            }
        }
    }
    (seen, wrong)
}

#[test]
fn groups_cut_what_their_shapes_cut_loose() {
    let from_env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let from = from_env("ANY_ORDER_FROM").unwrap_or(0);
    let seeds = from_env("ANY_ORDER_SEEDS");
    let only = std::env::var("ANY_ORDER_KIND").ok();
    let kinds: Vec<OpKind> = shape_kinds()
        .filter(|k| only.as_ref().is_none_or(|o| o == k.as_str()))
        .collect();
    let all: Vec<_> = std::thread::scope(|s| {
        let run = |kind: OpKind| {
            // these take seconds each
            let slow = matches!(kind, OpKind::VCarve | OpKind::Inlay | OpKind::Plug);
            let n = seeds.unwrap_or(if slow { 3 } else { 30 });
            // a third of them again on two sheets
            let work = move |several, n| compared(kind, from..from + n, several);
            s.spawn(move || (kind, [work(false, n), work(true, n.div_ceil(3))]))
        };
        let work: Vec<_> = kinds.into_iter().map(run).collect();
        work.into_iter().map(|w| w.join().unwrap()).collect()
    });
    let mut wrong = vec![];
    for (kind, found) in all {
        for (seen, bad) in found {
            eprintln!("{}: {seen:?}", kind.as_str());
            wrong.extend(bad);
        }
    }
    assert!(wrong.is_empty(), "{}: {}", wrong.len(), wrong.join("\n"));
}
