//! Random drawings of shapes that touch, overlap and lie on each other, through every edit that says what its shapes became.
use super::*;
use std::collections::BTreeMap;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n
    }
    fn unit(&mut self) -> f64 {
        self.below(10_000) as f64 / 10_000.0
    }
    fn of<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())].clone()
    }
}

/// A panel on a grid of 20 mm, so that panels share sides and corners; each side has a node 0.3 mm beside its middle, which Simplify
/// takes out, or a curve.
fn panel(r: &mut Rng) -> Contour {
    let mut by = |n| 20.0 * (1 + r.below(n)) as f64;
    let (x, y, w, h) = (180.0 + by(4), by(3), by(3), by(3));
    let nodes = [[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]];
    let mut c = Contour::new(nodes[0]);
    for k in 1..5 {
        let (a, b) = (nodes[k - 1], nodes[k]);
        let on = |t: f64, off: f64| {
            let l = apart(a, b);
            let (dx, dy) = ((b[0] - a[0]) / l, (b[1] - a[1]) / l);
            [a[0] + dx * l * t - dy * off, a[1] + dy * l * t + dx * off]
        };
        c = match r.below(4) {
            0 => c.cubic(on(0.3, 2.0), on(0.7, 2.0), b),
            1 => c.line(on(0.5, 0.3)).line(b),
            _ => c.line(b),
        };
    }
    c.close().expect("closes")
}

/// The drawing and the shapes added to it, with tabs and starts. Operation 3 cuts layer 5.
fn drawing(r: &mut Rng) -> (Document, Vec<ObjectId>) {
    let mut outlines: Vec<LoopData> = vec![];
    let add = |c: Contour| {
        let mut l = shapes::new_circle([0.0, 0.0], 1.0, None);
        l.set_native(c, None).expect("a curve");
        l
    };
    for _ in 0..3 {
        let c = panel(r);
        outlines.push(add(c.clone()));
        match r.below(3) {
            // drawn twice, the second time as a curve too or as its polyline
            0 => outlines.push(add(c)),
            // and in two open pieces
            1 => {
                let half = c.segs.len() / 2;
                let open = c.broken_at(0).expect("opens").pieces.remove(0);
                let two = open.broken_at(half).expect("breaks").pieces;
                outlines.extend(two.into_iter().map(add));
            }
            _ => {}
        }
    }
    for l in &mut outlines {
        if r.below(2) == 0 {
            l.drop_native();
        }
        // by the layer, by a link, or both: these three are cut alike
        let (lay, ops) = r.of(&[
            (None, vec![1]),
            (None, vec![1]),
            (None, vec![1, 2]),
            (Some(5), vec![]),
            (Some(5), vec![3]),
            (None, vec![3]),
        ]);
        l.lay = lay.map(LayerId::from_wire);
        l.ops = ops.into_iter().map(op).collect();
        let start = (r.unit(), r.below(2) == 0 && l.closed());
        l.start = shapes::places::round(l, start.0).filter(|_| start.1);
    }
    let mut d = doc();
    let ids = crate::commands::run(&mut d, None, |d| {
        d.layers.push(layer(5));
        for n in [2, 3] {
            let mut o = d.ops[0].clone();
            (o.id, o.p.tab_pts) = (op(n), None);
            d.ops.push(o);
        }
        d.oid = 3;
        d.stock.t = 3.0;
        d.ops[2].p.layers = vec![LayerId::from_wire(5)];
        let ids = outlines.into_iter().map(|mut l| {
            l.id = crate::ids::fresh(d);
            d.loops.push(l);
            d.loops[d.loops.len() - 1].id
        });
        ids.collect::<Vec<_>>()
    });
    let ids = ids.expect("adds").value;
    for id in &ids {
        for n in shape(&d, *id).ops.clone() {
            let l = shape(&d, *id);
            // now and then at a place other shapes have a tab too
            let near = [180.0 + 80.0 * r.unit(), 80.0 * r.unit()];
            let at = [on(l, near), on(l, [220.0, 40.0])];
            let both = r.below(2) == 0 && apart(at[0], at[1]) > 1.0;
            let at = if both {
                &at[..]
            } else {
                &at[r.below(2)..][..1]
            };
            put_tabs(&mut d, n.get() as usize - 1, *id, at);
        }
    }
    (d, ids)
}

type Tabs = Vec<(ObjectId, Pt)>;

/// The manual tabs of the operation at `k`: shape and place.
fn tabs(d: &ProjectData, k: usize) -> Tabs {
    let at = |t: &TabPt| {
        let l = d.loops.iter().find(|l| l.id == t.s).expect("its shape");
        let at = shapes::places::point_at(l, &t.place);
        (t.s, at.expect("a place").0)
    };
    d.ops[k].p.tab_pts.iter().flatten().map(at).collect()
}

/// What one edit should have done: the shapes that old shape `x` became, and whether a tab on it goes, with its operation and place.
struct Says<'a> {
    became: &'a dyn Fn(&LoopData) -> Vec<ObjectId>,
    goes: &'a dyn Fn(&LoopData, OperationId, Pt) -> bool,
}

/// Whether `q` is where the place `p` of an old outline is on `l`, which came of it.
fn goes_to(l: &LoopData, p: Pt, q: Pt) -> bool {
    let near = on(l, p);
    apart(near, q) < if apart(near, p) < 0.02 { 0.02 } else { 9.0 }
}

/// Contract 6 for one edit. Returns how many tabs went to another shape.
fn check(before: &ProjectData, after: &ProjectData, says: &Says, what: &str) -> usize {
    let old = |id| before.loops.iter().find(|l| l.id == id).expect("there");
    let new = |id| after.loops.iter().find(|l| l.id == id).expect("there");
    // the place on `y` of a tab that was at `p`: there while the outline is, and else on what came in the place of that part
    let there = |y: ObjectId, p: Pt, q: Pt| goes_to(new(y), p, q);
    let mut moved = 0;
    for k in 0..before.ops.len() {
        let mut olds = tabs(before, k);
        olds.retain(|(x, p)| !(says.goes)(old(*x), before.ops[k].id, *p));
        let news = tabs(after, k);
        let from = |(x, p): &(ObjectId, Pt), (y, q): &(ObjectId, Pt)| {
            (says.became)(old(*x)).contains(y) && there(*y, *p, *q)
        };
        for t in &news {
            assert!(
                apart(on(new(t.0), t.1), t.1) < 0.011,
                "{what}: {t:?} is off"
            );
            let to = new(t.0);
            assert!(to.uses_operation(after.ops[k].id), "{what}: {t:?} not held");
            let one = olds.iter().find(|o| from(o, t));
            assert!(
                one.is_some(),
                "{what}: {t:?} is on no successor of {olds:?}"
            );
            moved += usize::from(one.is_some_and(|o| o.0 != t.0));
        }
        for t in &olds {
            let there = news.iter().any(|n| from(t, n));
            assert!(there, "{what}: {t:?} is lost, {news:?}");
        }
        assert!(news.len() <= olds.len(), "{what}: more tabs than before");
        for (i, (y, q)) in news.iter().enumerate() {
            let twice = (news[..i].iter()).any(|(z, p)| y == z && apart(*p, *q) < 0.01);
            assert!(!twice, "{what}: two tabs at one place, {news:?}");
        }
    }
    for l in &before.loops {
        let now = after.loops.iter().find(|x| x.id == l.id);
        let Some(now) = now.filter(|n| *n != l) else {
            continue;
        };
        assert!(now.closed() || now.start.is_none(), "{what}: an open start");
        if let Some(was) = shapes::places::start_point(l).filter(|_| now.closed()) {
            match shapes::places::start_point(now) {
                Some(is) => assert!(goes_to(now, was, is), "{what}: the start moved"),
                // (an outline can be opened and closed again by what it joins)
                None => assert!(
                    (says.goes)(l, before.ops[0].id, was),
                    "{what}: the start is gone"
                ),
            }
        }
    }
    moved
}

/// Whether the whole outline of `l` lies on that of `new`, up to what Simplify may take off.
fn holds(new: &LoopData, l: &LoopData) -> bool {
    shapes::points(l)
        .iter()
        .all(|p| apart(on(new, *p), *p) < 0.55)
}

/// The shapes of `after` that the whole of `x` went into: itself, or one the edit changed or that was drawn twice.
fn taken_by(before: &ProjectData, after: &ProjectData, x: &LoopData) -> Vec<ObjectId> {
    if after.loops.iter().any(|l| l.id == x.id) {
        return vec![x.id];
    }
    let cut_by = before.cut_by(x);
    let took = |l: &LoopData| {
        let old = before.loops.iter().find(|o| o.id == l.id);
        old.is_none_or(|o| o != l || holds(o, x) && holds(x, o))
    };
    let to = (after.loops.iter()).filter(|l| after.cut_by(l) == cut_by && holds(l, x) && took(l));
    to.map(|l| l.id).collect()
}

/// All of `ids`, or one of them and about half of the others.
fn some(r: &mut Rng, ids: &[ObjectId]) -> Selection {
    let mut sel = Selection::from([r.of(ids)]);
    let all = r.below(2) == 0;
    sel.extend(ids.iter().filter(|_| all || r.below(2) == 0));
    sel
}

#[test]
fn every_tab_is_after_an_edit_on_what_its_own_shape_became() {
    let never = |_: &LoopData, _: OperationId, _: Pt| false;
    let mut done: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for seed in 1..=300u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (mut d, ids) = drawing(&mut r);
        let before = d.data().clone();
        let itself = |x: &LoopData| vec![x.id];
        let sel = some(&mut r, &ids);
        let one = r.of(&ids);
        let what = r.of(&[
            "fillet",
            "chamfer",
            "clean",
            "clean",
            "join",
            "join",
            "polylines",
            "trim",
            "trim",
            "nodes",
            "nodes",
        ]);
        d.set_selection(sel.clone());
        let label = format!("seed {seed}, {what}");
        let moved = match what {
            "fillet" | "chamfer" => {
                let kind = (corners::CORNER, FieldValue::Choice(what));
                let size = r.of(&[(corners::RADIUS, "fillet"), (corners::DISTANCE, "chamfer")]);
                let mut set = vec![kind];
                if size.1 == what {
                    set.push((size.0, FieldValue::Length(7.0)));
                }
                if run_tool(&mut d, &corners::CORNERS_TOOL, &set).is_none() {
                    continue;
                }
                let says = Says {
                    became: &itself,
                    goes: &never,
                };
                check(&before, d.data(), &says, &label)
            }
            "clean" => {
                let plan = run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
                let after = d.data();
                let removed = |x: &LoopData| {
                    plan.edits.iter().find_map(|e| match e {
                        PlanEdit::Remove { id, to } if *id == x.id => Some(*to),
                        _ => None,
                    })
                };
                let became = |x: &LoopData| match removed(x) {
                    None => vec![x.id],
                    Some(Removed::Into(id) | Removed::CopyOf(id)) => {
                        let own = taken_by(&before, after, x);
                        assert!(own.contains(&id), "{label}: {} into {id:?}", x.id.get());
                        vec![id]
                    }
                    Some(to) => panic!("{label}: {to:?}"),
                };
                // the copy that stays is not linked to another operation
                let goes = |x: &LoopData, o: OperationId, _: Pt| match removed(x) {
                    Some(Removed::CopyOf(id)) => {
                        let first = before.loops.iter().find(|l| l.id == id);
                        let first = first.expect("the shape that stays");
                        !first.uses_operation(o)
                    }
                    _ => false,
                };
                let says = Says {
                    became: &became,
                    goes: &goes,
                };
                let edited = |id| {
                    // (one that stays can take the start of its duplicate)
                    let of = |e: &PlanEdit| match e {
                        PlanEdit::Replace { id: x, .. } => *x == id,
                        PlanEdit::Remove { to, .. } => *to == Removed::Into(id),
                        _ => false,
                    };
                    plan.edits.iter().any(of)
                };
                for l in after.loops.iter().filter(|l| !edited(l.id)) {
                    assert!(before.loops.contains(l), "{label}: {:?} changed", l.id);
                }
                check(&before, after, &says, &label)
            }
            "join" => {
                if join::join_paths(&mut d).is_err() {
                    continue;
                }
                let became = |x: &LoopData| taken_by(&before, d.data(), x);
                let says = Says {
                    became: &became,
                    goes: &never,
                };
                check(&before, d.data(), &says, &label)
            }
            "polylines" => {
                if curves::convert_to_polylines(&mut d, &sel).is_err() {
                    continue;
                }
                let says = Says {
                    became: &itself,
                    goes: &never,
                };
                check(&before, d.data(), &says, &label)
            }
            "trim" => {
                let l = shape(&d, one).clone();
                let k = before
                    .loops
                    .iter()
                    .position(|l| l.id == one)
                    .expect("there");
                let near = on(&l, [180.0 + 80.0 * r.unit(), 80.0 * r.unit()]);
                let Ok(plan) = plan_trim(&l, &before.loops, k, near) else {
                    continue;
                };
                let pieces = plan.pieces.clone();
                if pieces.iter().any(|p| p.pts == l.pts) {
                    // a sliver under the resolution of the points
                    continue;
                }
                trim::trim(&mut d, one, plan).expect("trims");
                let after = d.data();
                let changed = |l: &&LoopData| !before.loops.contains(l);
                let became = |x: &LoopData| -> Vec<ObjectId> {
                    if x.id != one {
                        return taken_by(&before, after, x);
                    }
                    let to = after.loops.iter().filter(changed);
                    let to = to.filter(|l| pieces.iter().any(|p| holds(l, p)));
                    to.map(|l| l.id).collect()
                };
                let cut_away = |x: &LoopData, _: OperationId, p: Pt| {
                    x.id == one && pieces.iter().all(|l| apart(on(l, p), p) > 0.01)
                };
                let says = Says {
                    became: &became,
                    goes: &cut_away,
                };
                check(&before, after, &says, &label)
            }
            _ => {
                let native = |id: &ObjectId| shape(&d, *id).is_native();
                let curved: Vec<ObjectId> = ids.iter().copied().filter(native).collect();
                // until one can be done: most ends are not free to join
                let made = (0..30 * curved.len()).find_map(|_| {
                    let (id, edit) = (r.of(&curved), r.below(4));
                    let c = contour(&d, id);
                    let node = r.below(c.node_count());
                    let from = (id, r.of(&[0, c.segs.len()]));
                    let other = r.of(&curved);
                    let to = (other, r.of(&[0, contour(&d, other).segs.len()]));
                    let made = match edit {
                        0 => curves::break_at_node(&mut d, id, node).is_ok(),
                        1 => curves::delete_segment(&mut d, id, node % c.segs.len()).is_ok(),
                        _ => curves::join_nodes(&mut d, from, to, JoinEnds::Line).is_ok(),
                    };
                    made.then_some((id, edit))
                });
                let Some((one, edit)) = made else {
                    continue;
                };
                let after = d.data();
                let pieces: Vec<&LoopData> = (after.loops.iter())
                    .filter(|l| !before.loops.contains(l))
                    .collect();
                let became = |x: &LoopData| -> Vec<ObjectId> {
                    let stays = after.loops.contains(x);
                    let to = pieces.iter().map(|l| l.id);
                    if stays {
                        vec![x.id]
                    } else {
                        to.collect()
                    }
                };
                let cut_away = |x: &LoopData, _: OperationId, p: Pt| {
                    edit == 1 && x.id == one && pieces.iter().all(|l| apart(on(l, p), p) > 0.01)
                };
                let says = Says {
                    became: &became,
                    goes: &cut_away,
                };
                check(&before, after, &says, &label)
            }
        };
        let n = done.entry(what).or_default();
        (n.0, n.1) = (n.0 + 1, n.1 + moved);
        if d.data() != &before {
            d.undo(Scope::All);
        }
        assert!(d.data().ops == before.ops, "{label}: undone in one step");
    }
    println!("{done:?}");
    for what in [
        "fillet",
        "chamfer",
        "clean",
        "join",
        "polylines",
        "trim",
        "nodes",
        "nodes",
    ] {
        assert!(done.get(what).is_some_and(|n| n.0 >= 8), "{what}: {done:?}");
    }
    for what in ["clean", "join", "trim", "nodes"] {
        assert!(done[what].1 > 0, "{what} took no tab to another shape");
    }
}

#[test]
fn every_tool_says_what_became_of_the_shapes_it_changes() {
    // the tools of contract 6 that still replace a shape by new ones
    let (mut joined, mut remade) = (BTreeSet::new(), BTreeSet::new());
    let mut into = 0;
    for seed in 1..=12u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (mut d, ids) = drawing(&mut r);
        let mut sel = some(&mut r, &ids);
        // a rectangle, which Finger joints takes
        sel.insert(ObjectId::from_wire(1));
        for tool in REGISTRY {
            let form = tool.descriptor().fields;
            let mut sets = vec![Values::defaults(form)];
            let id = tool.descriptor().id;
            if id == corners::ID {
                sets.push(set(
                    form,
                    &[(corners::CORNER, FieldValue::Choice(corners::DOGBONE))],
                ));
            }
            if id == clean::ID {
                sets.push(set(form, &clean_all()));
            }
            if id == fingers::ID {
                sets.push(set(
                    form,
                    &[(fingers::TOP, FieldValue::Choice(fingers::TABS))],
                ));
            }
            if id == offset::ID {
                sets.push(set(form, &[(offset::KEEP, FieldValue::Bool(false))]));
            }
            let one = Selection::from([ObjectId::from_wire(1)]);
            d.set_selection(if id == fingers::ID { one } else { sel.clone() });
            for v in sets {
                let Ok(plan) = tool.plan(&ToolContext::of(&d), &v) else {
                    continue;
                };
                let after = plan.preview(d.data()).0;
                let moves = |e: &PlanEdit| matches!(e, PlanEdit::Move { .. } | PlanEdit::Place(_));
                let moves = plan.edits.iter().any(moves);
                for l in &d.data().loops {
                    let now = after.loops.iter().find(|x| x.id == l.id);
                    let of = plan.edits.iter().find(|e| match e {
                        PlanEdit::Remove { id, .. }
                        | PlanEdit::Replace { id, .. }
                        | PlanEdit::Beside { id, .. } => *id == l.id,
                        _ => false,
                    });
                    match (now, of) {
                        (
                            Some(_),
                            None | Some(PlanEdit::Replace { .. } | PlanEdit::Beside { .. }),
                        ) => {
                            let same = now.is_some_and(|n| n.pts == l.pts);
                            assert!(same || moves || of.is_some(), "{id:?}: {:?}", l.id);
                        }
                        (None, Some(PlanEdit::Remove { to, .. })) => match to {
                            Removed::Into(to) | Removed::CopyOf(to) => {
                                let to = after.loops.iter().find(|x| x.id == *to);
                                assert!(to.is_some_and(|to| holds(to, l)), "{id:?}: {:?}", l.id);
                                into += 1;
                            }
                            Removed::Joined => {
                                joined.insert(id.0);
                            }
                            Removed::Remade => {
                                remade.insert(id.0);
                            }
                            Removed::Gone => panic!("{id:?}: nothing here is tiny"),
                        },
                        other => panic!("{id:?}: {:?} without a word: {other:?}", l.id),
                    }
                }
            }
        }
    }
    assert!(into > 0);
    assert_eq!(joined.into_iter().collect::<Vec<_>>(), ["corners"]);
    assert_eq!(remade.into_iter().collect::<Vec<_>>(), ["combine"]);
}

fn set(form: &'static [crate::settings::FieldSpec], with: &[(&'static str, FieldValue)]) -> Values {
    let mut v = Values::defaults(form);
    for (key, value) in with {
        v.set(key, value.clone(), &FieldContext::default())
            .expect("a setting");
    }
    v
}
