//! Random drawings with random groups in them, and random tools: each does what it does on the same shapes loose.
//! `GROUPED_TOOL_SEEDS` sets how many are tried.
use super::*;

/// A drawing of rectangles, circles, triangles and curves, with start points, tabs and layers.
fn drawing(rng: &mut Rng, seed: u64) -> ProjectData {
    let kinds = [OpKind::Outside, OpKind::Online, OpKind::Pocket];
    let mut d = super::super::group_commands::with_points(kinds[seed as usize % 3], seed);
    (d.stock.w, d.stock.h) = (900.0, 900.0);
    let layer = d.add_layer("Second");
    for l in &mut d.loops {
        match rng.below(6) {
            0 => l.lay = Some(layer),
            1 => l.name = "Named".into(),
            2 => l.start = None,
            3 => l.ops.clear(),
            _ => {}
        }
    }
    if rng.below(2) == 0 {
        let b = shapes::bbox(&d.loops[4]).unwrap();
        let c = patiocnc_core::curve::Contour::circle_of([b[0] + 9.0, b[1] + 9.0], 8.0);
        d.loops[4].set_native(c.unwrap(), None).unwrap();
        d.loops[4].start = None;
    }
    if rng.below(2) == 0 {
        // by layer
        d.ops[0].p.layers = vec![layer];
    }
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    d
}

/// Makes some groups, also of groups.
fn regroup(rng: &mut Rng, doc: &mut Document) {
    for _ in 0..1 + rng.below(4) {
        let all: Vec<ObjectId> = (doc.data().loops.iter().map(|l| l.id))
            .chain(doc.data().instances.iter().map(|i| i.id))
            .filter(|_| rng.below(3) == 0)
            .collect();
        let _ = groups::group(doc, &all.into_iter().collect());
    }
}

fn tool(rng: &mut Rng) -> (&'static dyn ShapeTool, Values) {
    let mm = 0.3 + rng.below(3000) as f64 / 1000.0;
    match rng.below(6) {
        0 => fillet(mm),
        1 => chamfer(mm),
        2 => dogbone(),
        3 => grow(mm, true, rng.below(2) == 0),
        _ => grow(mm, false, rng.below(2) == 0),
    }
}

/// Some of the things on the drawing, or shapes in groups, and the shapes that are in them.
fn pick(rng: &mut Rng, d: &ProjectData) -> (Selection, Selection) {
    let inner = rng.below(3) == 0;
    let mut sel = Selection::new();
    let mut held = Selection::new();
    for l in &d.loops {
        if rng.below(3) == 0 {
            sel.insert(l.id);
            held.insert(l.id);
        }
    }
    for i in &d.instances {
        let parts = nesting::reachable_from(d, [i.part]);
        let shapes = (d.parts.iter().filter(|p| parts.contains(&p.id))).flat_map(|p| &p.loops);
        if inner {
            let some: Vec<ObjectId> = shapes.map(|l| l.id).filter(|_| rng.below(2) == 0).collect();
            sel.extend(some.iter().copied());
            held.extend(some);
        } else if rng.below(3) > 0 {
            sel.insert(i.id);
            held.extend(shapes.map(|l| l.id));
        }
    }
    (sel, held)
}

fn run(doc: &mut Document, sel: Selection, t: &(&'static dyn ShapeTool, Values)) -> Option<String> {
    doc.set_selection(sel);
    match t.0.available(&ToolContext::of(doc)) {
        Err(why) => Some(format!("{why:?}")),
        Ok(()) => {
            apply(doc, t);
            None
        }
    }
}

/// `sequence` without what does not reach the program: where a start point is said to be.
fn outlines(d: &ProjectData) -> Vec<LoopData> {
    let mut all = sequence(d);
    all.iter_mut().for_each(|l| l.start = None);
    all
}

fn seeds(quick: u64) -> u64 {
    let n = std::env::var("GROUPED_TOOL_SEEDS").ok();
    n.and_then(|v| v.parse().ok()).unwrap_or(quick)
}

#[test]
fn tools_do_the_same_on_grouped_shapes_as_on_loose_ones() {
    let mut worked = 0;
    for seed in 0..seeds(120) {
        let mut rng = Rng(seed.wrapping_mul(6151) + 3);
        let start = drawing(&mut rng, seed);
        let (mut loose, mut grouped) = (document(start.clone()), document(start));
        regroup(&mut rng, &mut grouped);
        assert_eq!(outlines(loose.data()), outlines(grouped.data()));
        for step in 0..4 {
            let t = tool(&mut rng);
            let (sel, held) = pick(&mut rng, grouped.data());
            let before = grouped.data().clone();
            let at = format!("{seed}.{step} {} {sel:?}", t.0.descriptor().title);
            let (a, b) = (
                run(&mut loose, held.clone(), &t),
                run(&mut grouped, sel, &t),
            );
            assert_eq!(a, b, "{at}");
            assert_eq!(outlines(loose.data()), outlines(grouped.data()), "{at}");
            assert!(
                programs(loose.data()) == programs(grouped.data()),
                "{at}: other program"
            );
            worked += usize::from(!same(&before, grouped.data()));
            // the ids of new shapes are given in the same order
            let untouched = |d: &ProjectData| -> Vec<LoopData> {
                let all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
                let mut v: Vec<_> = all.filter(|l| !held.contains(&l.id)).cloned().collect();
                v.retain(|l| patiocnc_core::ids::all_ids(&before).contains(&l.id));
                v.sort_by_key(|l| l.id);
                v
            };
            assert!(untouched(&before) == untouched(grouped.data()), "{at}");
        }
    }
    assert!(worked > 100, "{worked}");
}

/// The shapes as they are cut, as a drawing of their own, and the shape each is of.
fn flat(d: &ProjectData) -> (ProjectData, Vec<ObjectId>) {
    let e = expand::for_cutting(d);
    let of = e.provenance.iter().map(|r| r.shape).collect();
    let mut flat = e.data.into_owned();
    for (k, l) in flat.loops.iter_mut().enumerate() {
        l.id = n(1000 + k as u64);
    }
    flat.ops.iter_mut().for_each(|o| o.p.tab_pts = Some(vec![]));
    flat.parts.clear();
    flat.instances.clear();
    flat.cut_order.clear();
    (flat, of)
}

#[test]
fn tools_do_the_same_in_turned_and_mirrored_groups_to_a_thousandth() {
    let mut worked = 0;
    for seed in 0..seeds(120) {
        let mut rng = Rng(seed.wrapping_mul(4423) + 11);
        let mut grouped = document(drawing(&mut rng, seed));
        regroup(&mut rng, &mut grouped);
        let all: Vec<ObjectId> = (grouped.data().instances.iter())
            .chain(grouped.data().parts.iter().flat_map(|p| &p.children))
            .map(|i| i.id)
            .collect();
        for id in all {
            let turn = [0.0, 90.0, 33.0, 211.7][rng.below(4)];
            let by = [rng.below(90_000), rng.below(90_000)].map(|v| v as f64 / 1000.0 + 200.0);
            place(&mut grouped, id, (by, turn, rng.below(2) == 0));
        }
        let t = tool(&mut rng);
        let (sel, held) = pick(&mut rng, grouped.data());
        let (data, of) = flat(grouped.data());
        let mut loose = document(data);
        let there: Selection = (of.iter().enumerate())
            .filter(|(_, id)| held.contains(id))
            .map(|(k, _)| n(1000 + k as u64))
            .collect();
        let before = grouped.data().clone();
        let at = format!("{seed} {} {sel:?}", t.0.descriptor().title);
        let (a, b) = (run(&mut loose, there, &t), run(&mut grouped, sel, &t));
        assert_eq!(a, b, "{at}");
        worked += usize::from(!same(&before, grouped.data()));
        let (x, y) = (outlines(loose.data()), outlines(grouped.data()));
        assert_eq!(x.len(), y.len(), "{at}");
        for (k, (x, y)) in x.iter().zip(&y).enumerate() {
            assert_eq!(
                (&x.ops, x.lay, &x.name),
                (&y.ops, y.lay, &y.name),
                "{at} {k}"
            );
            assert_eq!(x.is_native(), y.is_native(), "{at} {k}");
            let off = x.pts.iter().zip(&y.pts).map(|(a, b)| (a - b).abs()).max();
            assert!(
                x.pts.len() == y.pts.len() && off <= Some(1),
                "{at} shape {k}: {off:?} off, {} and {} points",
                x.pts.len() / 2,
                y.pts.len() / 2
            );
        }
        let whole = patiocnc_core::ids::all_ids(&before);
        for p in &grouped.data().parts {
            let was = before.parts.iter().find(|q| q.id == p.id).unwrap();
            for l in p
                .loops
                .iter()
                .filter(|l| whole.contains(&l.id) && !held.contains(&l.id))
            {
                assert!(was.loops.contains(l), "{at}: {:?} is not as it was", l.id);
            }
        }
        assert!(parts::inlay_conflicts(grouped.data()).is_empty());
    }
    assert!(worked > 50, "{worked}");
}
