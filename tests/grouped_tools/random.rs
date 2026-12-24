//! Random drawings with random groups in them, and random tools: each does what it does on the same shapes loose.
//! `GROUPED_TOOL_SEEDS` sets how many are tried, `GROUPED_TOOL_FROM` the first.
use super::*;
use patiocnc_core::commands::join::join_paths;
use std::collections::{HashMap, HashSet};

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
    // lines whose ends meet, for Join paths
    let op = d.ops[0].id;
    for (a, b) in [
        ([300.0, 300.0], [320.0, 310.0]),
        ([340.0, 300.0], [320.0, 310.0]),
        ([340.0, 300.0], [350.0, 330.0]),
    ] {
        d.loops
            .push(shapes::new_poly(&[a, b], false, Some(op)).unwrap());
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

/// Any of the tools whose results are the same to the bit, or to a thousandth where the shapes themselves are rounded (`turned`): what
/// Combine and Clean up do can hang on that last thousandth.
fn tool(rng: &mut Rng, turned: bool) -> (&'static dyn ShapeTool, Values) {
    let mm = 0.3 + rng.below(3000) as f64 / 1000.0;
    match rng.below(if turned { 6 } else { 10 }) {
        0 => fillet(mm),
        1 => chamfer(mm),
        2 => dogbone(),
        3 => grow(mm, true, rng.below(2) == 0),
        6 | 7 => {
            let hows = [combine::UNION, combine::SUBTRACT, combine::EXCLUDE];
            combined(hows[rng.below(3)], rng.below(2) == 0)
        }
        8 | 9 => cleaned(rng.below(2) == 0),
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

fn run(
    doc: &mut Document,
    sel: Selection,
    t: Option<&(&'static dyn ShapeTool, Values)>,
) -> Option<String> {
    doc.set_selection(sel);
    let Some(t) = t else {
        // (it says which groups are empty, and a drawing without groups has none)
        return join_paths(doc).err().map(|why| format!("{why:?}"));
    };
    match t.0.available(&ToolContext::of(doc)) {
        Err(why) => Some(format!("{why:?}")),
        Ok(()) => {
            apply(doc, t);
            None
        }
    }
}

/// The shapes of `grouped` by the ids they have in `loose`, where the same are cut in the same order.
fn same_ids(loose: &ProjectData, grouped: &ProjectData) -> HashMap<ObjectId, ObjectId> {
    flat(loose).1.into_iter().zip(flat(grouped).1).collect()
}

/// The shapes that were there before a tool and still are, are cut in the same order in both, and nothing says otherwise. `ids` is
/// [`same_ids`] before the tool.
fn old_ones_in_order(
    ids: &HashMap<ObjectId, ObjectId>,
    loose: &Document,
    grouped: &mut Document,
    at: &str,
) {
    let old: HashSet<ObjectId> = ids.values().copied().collect();
    let mut a: Vec<ObjectId> = (flat(loose.data()).1.iter())
        .filter_map(|id| ids.get(id).copied())
        .collect();
    let mut b = flat(grouped.data()).1;
    b.retain(|id| old.contains(id));
    // Clean up can take a shape away in one only
    let both: HashSet<ObjectId> = a.iter().copied().filter(|id| b.contains(id)).collect();
    a.retain(|id| both.contains(id));
    b.retain(|id| both.contains(id));
    assert_eq!(
        a, b,
        "{at}: the shapes that were there are cut in another order"
    );
    let note = grouped.take_follow_note().unwrap_or_default();
    assert!(!note.contains("another order"), "{at}: {note}");
}

/// `sequence` without what does not reach the program: where a start point is said to be.
fn outlines(d: &ProjectData) -> Vec<LoopData> {
    let mut all = sequence(d);
    for l in &mut all {
        l.start = None;
        // cut by layer or by name, a shape of a group has it as its operation there
        l.ops = (d.ops.iter().filter(|o| d.op_cuts(o, l)))
            .map(|o| o.id)
            .collect();
    }
    all
}

fn seeds(quick: u64) -> std::ops::Range<u64> {
    let from_env = |name| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let from = from_env("GROUPED_TOOL_FROM").unwrap_or(0);
    from..from + from_env("GROUPED_TOOL_SEEDS").unwrap_or(quick)
}

#[test]
fn tools_do_the_same_on_grouped_shapes_as_on_loose_ones() {
    let (mut worked, mut in_order, mut joined) = (0, 0, 0);
    for seed in seeds(40) {
        let mut rng = Rng(seed.wrapping_mul(6151) + 3);
        let mut start = drawing(&mut rng, seed);
        // a start point or tab that went into a group can be a rounding error (1e-14 mm) from where it was, which can write another last
        // digit; without them the programs are the same byte for byte
        let exact = seed % 2 == 0;
        if exact {
            start.loops.iter_mut().for_each(|l| l.start = None);
            start.ops[0].p.tab_pts = Some(vec![]);
        }
        tabs_on_outline(&mut start);
        let (mut loose, mut grouped) = (document(start.clone()), document(start));
        regroup(&mut rng, &mut grouped);
        assert_eq!(outlines(loose.data()), outlines(grouped.data()));
        // a tab that a tool moves off the outline is where it was asked for on the drawing, but on the outline in a group
        for step in 0..if exact { 4 } else { 1 } {
            let t = tool(&mut rng, false);
            let join = rng.below(5) == 0;
            let (mut sel, mut held) = pick(&mut rng, grouped.data());
            if !join && t.0.descriptor().id == clean::ID && (sel.is_empty() || rng.below(2) == 0) {
                // the whole drawing
                sel.clear();
                held = flat(grouped.data()).1.into_iter().collect();
            }
            // both have the same shapes in the same order, but a new one has another id
            let there: Selection = (flat(loose.data()).1.into_iter())
                .zip(flat(grouped.data()).1)
                .filter(|(_, id)| !sel.is_empty() && held.contains(id))
                .map(|(id, _)| id)
                .collect();
            let before = grouped.data().clone();
            let ids = same_ids(loose.data(), grouped.data());
            let title = if join {
                "Join paths"
            } else {
                t.0.descriptor().title
            };
            let at = format!("{seed}.{step} {title} {sel:?}");
            let t = (!join).then_some(t);
            let a = run(&mut loose, there, t.as_ref());
            let b = run(&mut grouped, sel, t.as_ref());
            assert_eq!(a, b, "{at}");
            joined += usize::from(join && a.is_none());
            old_ones_in_order(&ids, &loose, &mut grouped, &at);
            let (x, y) = (outlines(loose.data()), outlines(grouped.data()));
            if x == y {
                same_program(loose.data(), grouped.data(), exact, &at);
                in_order += 1;
            } else {
                // what is new on a drawing is cut before the groups that are not lifted, and these are no groups on the loose one
                assert!(waits(&before, &held), "{at}: other order");
                let (x, y) = (multiset(x), multiset(y));
                // Clean up does not look into those groups: a shape that lies on one of theirs is no duplicate to it
                let mut own = x.clone();
                let mut more: Vec<LoopData> = y.clone();
                more.retain(|l| match own.iter().position(|o| o == l) {
                    Some(k) => own.remove(k).pts.is_empty(),
                    None => true,
                });
                let near = |a: &LoopData, b: &LoopData| {
                    let (a, b) = (shapes::bbox(a).unwrap(), shapes::bbox(b).unwrap());
                    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1)
                };
                let twice = |l: &LoopData| y.iter().filter(|o| near(o, l)).count() > 1;
                let cleaned = title == clean::DESCRIPTOR.title;
                assert!(
                    own.is_empty() && more.iter().all(|l| cleaned && twice(l)),
                    "{at}: {own:?} {more:?}"
                );
                break;
            }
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
    assert!(
        worked > 30 && in_order > 30 && joined > 2,
        "{worked} {in_order} {joined}"
    );
}

/// The shapes by where they lie, to a hundredth: one that differs in the last digit is at the same place in both.
fn by_place(mut v: Vec<LoopData>) -> Vec<LoopData> {
    v.sort_by_key(|l| {
        let ops = l.ops.clone();
        (
            l.pts.len(),
            ops,
            l.lay,
            l.name.clone(),
            (l.pts[0] + 5).div_euclid(10),
            l.pts[1],
        )
    });
    v
}

/// The shapes, whatever their order.
fn multiset(mut v: Vec<LoopData>) -> Vec<LoopData> {
    v.sort_by(|a, b| (&a.pts, &a.name).cmp(&(&b.pts, &b.name)));
    v
}

/// Puts each tab on its outline, as a click does; in a group it always is.
fn tabs_on_outline(d: &mut ProjectData) {
    let op = d.ops[0].id;
    for t in d.ops[0].p.tab_pts.iter_mut().flatten() {
        let at = shapes::tab_resolve(&d.loops, op, t);
        if let Some(on) = at.and_then(|(p, _)| shapes::tab_anchor(&d.loops, t.s, p)) {
            *t = on;
        }
    }
}

/// Whether a group stays a group while a tool works on the shapes `held`.
fn waits(d: &ProjectData, held: &Selection) -> bool {
    let of = |p: &PartDef| p.loops.iter().any(|l| held.contains(&l.id));
    d.parts.iter().any(|p| !p.loops.is_empty() && !of(p))
}

/// The same program: every byte, or every number to the last digit written.
fn same_program(a: &ProjectData, b: &ProjectData, exact: bool, at: &str) {
    let (a, b) = (programs(a), programs(b));
    if exact || a == b {
        assert!(a == b, "{at}: other program");
        return;
    }
    let (Ok((a, x)), Ok((b, y))) = (&a[0], &b[0]) else {
        panic!("{at}: one has no program");
    };
    assert_eq!(x, y, "{at}: other notes");
    assert_eq!(a.lines().count(), b.lines().count(), "{at}: other program");
    let words = |t: &str| -> Vec<String> { t.split_whitespace().map(String::from).collect() };
    let differ: Vec<_> = (a.lines().zip(b.lines()).enumerate())
        .filter(|(_, (a, b))| a != b)
        .take(12)
        .collect();
    for (a, b) in words(a).iter().zip(&words(b)).filter(|(a, b)| a != b) {
        let number = |w: &str| w.get(1..).and_then(|n| n.parse::<f64>().ok());
        let near = number(a)
            .zip(number(b))
            .is_some_and(|(a, b)| (a - b).abs() < 0.0021);
        assert!(near && a[..1] == b[..1], "{at}: {a} and {b}: {differ:#?}");
    }
}

/// The shapes as they are cut, as a drawing of their own, and the shape each is of.
fn flat(d: &ProjectData) -> (ProjectData, Vec<ObjectId>) {
    let e = expand::for_cutting(d);
    let of: Vec<ObjectId> = e.provenance.iter().map(|r| r.shape).collect();
    let mut flat = e.data.into_owned();
    for (k, l) in flat.loops.iter_mut().enumerate() {
        l.id = n(1000 + k as u64);
    }
    // the shapes of groups have what cuts them by layer as their own operation there
    flat.ops.clone_from(&d.ops);
    for (l, id) in flat.loops.iter_mut().zip(&of) {
        let mut all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
        let own: &LoopData = all.find(|l| l.id == *id).unwrap();
        l.ops.clone_from(&own.ops);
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
    for seed in seeds(120) {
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
        let t = tool(&mut rng, true);
        let (sel, held) = pick(&mut rng, grouped.data());
        let (data, of) = flat(grouped.data());
        let mut loose = document(data);
        let there: Selection = (of.iter().enumerate())
            .filter(|(_, id)| held.contains(id))
            .map(|(k, _)| n(1000 + k as u64))
            .collect();
        let before = grouped.data().clone();
        let at = format!("{seed} {} {sel:?}", t.0.descriptor().title);
        let ids = same_ids(loose.data(), &before);
        let a = run(&mut loose, there, Some(&t));
        let b = run(&mut grouped, sel, Some(&t));
        assert_eq!(a, b, "{at}");
        old_ones_in_order(&ids, &loose, &mut grouped, &at);
        worked += usize::from(!same(&before, grouped.data()));
        let (mut x, mut y) = (outlines(loose.data()), outlines(grouped.data()));
        assert_eq!(x.len(), y.len(), "{at}");
        if waits(&before, &held) {
            // the new ones come before the other groups
            (x, y) = (by_place(x), by_place(y));
        }
        let points = |v: &[LoopData]| v.iter().map(|l| l.pts.len() / 2).collect::<Vec<_>>();
        assert_eq!(points(&x), points(&y), "{at}");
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
