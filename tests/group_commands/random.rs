//! Random sequences of every group command with moves, turns, skips, Part editor sessions, saving and opening, undo and redo. After each
//! step the project is compared with the same edit on loose shapes: the shapes as they were cut, taken apart, with the edit done on
//! those it is about. `GROUP_COMMAND_SEEDS` sets how many sequences are run (the default is a quick version).
use super::super::features_in_groups::{features, sets};
use super::structure::with_points;
use super::*;
use patiocnc_core::commands::{delete_selection, modify, parts as part_commands};
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::shapes::{LinkedOffset, OffsetSide};
use patiocnc_core::{expand, parts};
use std::collections::BTreeMap;

/// The shapes as they are cut, as a drawing of their own, with the top-level thing each is of.
fn flat(d: &ProjectData) -> (ProjectData, Vec<ObjectId>) {
    let e = expand::for_cutting(d);
    let of = e.provenance.iter();
    let of = of.map(|r| r.instance.unwrap_or(r.shape)).collect();
    (e.data.into_owned(), of)
}

/// The shape each of [`flat`]'s is of, in the same order.
fn sources(d: &ProjectData) -> Vec<ObjectId> {
    let e = expand::for_cutting(d);
    e.provenance.iter().map(|r| r.shape).collect()
}

fn sorted(d: &ProjectData) -> Vec<(Vec<patiocnc_core::ids::OperationId>, Vec<i64>)> {
    let mut v: Vec<_> = (sequence(d).into_iter()).map(|l| (l.ops, l.pts)).collect();
    v.sort();
    v
}

/// The shapes a linked feature has made.
fn made(d: &ProjectData) -> Vec<ObjectId> {
    let scopes =
        std::iter::once((&d.groups, &d.loops)).chain(d.parts.iter().map(|p| (&p.groups, &p.loops)));
    let of = |(g, l): (&Vec<ShapeGroup>, &Vec<LoopData>)| -> Vec<ObjectId> {
        let is = |id| g.iter().any(|g| g.id == id && g.linked.is_some());
        l.iter()
            .filter(|l| l.grp.is_some_and(is))
            .map(|l| l.id)
            .collect()
    };
    scopes.flat_map(of).collect()
}

/// Whether two drawings have the same shapes up to `by` thousandths of a millimetre, one for one.
/// With `turned` a closed outline may start at another point: a rectangle that is resized starts at its lower left corner again.
fn near(a: &ProjectData, b: &ProjectData, by: i64, turned: bool) -> bool {
    let (a, mut b) = (sorted(a), sorted(b));
    let from = |p: &[i64], k: usize| {
        p[2 * k..]
            .iter()
            .chain(&p[..2 * k])
            .copied()
            .collect::<Vec<_>>()
    };
    a.len() == b.len()
        && a.iter().all(|(ops, pts)| {
            let same = |(o, p): &(Vec<_>, Vec<i64>)| {
                let close = |p: Vec<i64>| p.iter().zip(pts).all(|(x, y)| (x - y).abs() <= by);
                o == ops
                    && p.len() == pts.len()
                    && (0..if turned { p.len() / 2 } else { 1 }).any(|k| close(from(p, k)))
            };
            b.iter().position(same).map(|k| b.swap_remove(k)).is_some()
        })
}

fn placed(d: &ProjectData) -> impl Iterator<Item = &PartInstance> {
    d.instances
        .iter()
        .chain(d.parts.iter().flat_map(|p| &p.children))
}

/// The groups that are locked, or hold something that is.
fn locked(d: &ProjectData) -> Vec<ObjectId> {
    let layer = |l: &LoopData| d.layers.iter().any(|x| x.locked && Some(x.id) == l.lay);
    let inside = |i: &PartInstance| {
        let held = patiocnc_core::nesting::reachable_from(d, [i.part]);
        d.parts.iter().filter(|p| held.contains(&p.id)).any(|p| {
            p.children.iter().any(|c| c.lock) || p.loops.iter().any(|l| l.lock || layer(l))
        })
    };
    placed(d)
        .filter(|i| i.lock || inside(i))
        .map(|i| i.id)
        .collect()
}

/// A placed group with what is directly in it.
fn held(d: &ProjectData, id: ObjectId) -> Option<(&PartInstance, &PartDef)> {
    let i = placed(d).find(|i| i.id == id)?;
    Some((i, d.parts.iter().find(|p| p.id == i.part)?))
}

#[derive(Default, Debug)]
struct Seen {
    done: BTreeMap<&'static str, usize>,
    refused: BTreeMap<String, usize>,
}

fn start(rng: &mut Rng, seed: u64) -> ProjectData {
    if seed.is_multiple_of(5) {
        // features, inlays, a box and a text along a shape
        let mut all: Vec<ProjectData> = features().into_iter().map(|(_, d)| d).collect();
        all.push(sets::sets());
        return all.swap_remove(rng.below(all.len()));
    }
    let kinds = [
        OpKind::Draw,
        OpKind::Outside,
        OpKind::Pocket,
        OpKind::Online,
    ];
    let kind = kinds[seed as usize % 4];
    let mut d = match kind {
        OpKind::Outside | OpKind::Online if seed.is_multiple_of(3) => with_points(kind, seed),
        _ => grid(kind),
    };
    (d.stock.w, d.stock.h) = (900.0, 900.0);
    if rng.below(3) == 0 {
        // a curve, a layer of its own, a name
        let c = patiocnc_core::curve::Contour::new([5.0, 5.0])
            .cubic([5.0, 15.0], [12.0, 12.0], [15.0, 5.0])
            .line([10.0, 2.0])
            .line([5.0, 5.0])
            .close()
            .unwrap();
        let mut l = LoopData {
            c: 1,
            ops: vec![d.ops[0].id],
            ..LoopData::default()
        };
        {
            l.set_native(c, None).unwrap();
            l.id = ObjectId::from_wire(10);
            l.name = "Leaf".into();
            l.lay = Some(d.add_layer("Second"));
            d.loops.push(l);
        }
    }
    if rng.below(3) == 0 && kind != OpKind::Draw {
        let source = d.loops[3].id;
        let side = OffsetSide::Outside;
        let offset = LinkedOffset {
            source,
            distance_mm: 2.5,
            side,
        };
        if let Ok(made) = linked::put(&mut d, None, Feature::Offset { offset }, None) {
            shapes::assign_to_op(&mut d.loops, &made, Some(d.ops[0].id));
        }
    }
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    d
}

/// Some things that lie in one place, on the drawing or in a group.
fn pick(rng: &mut Rng, d: &ProjectData) -> Selection {
    let place = rng.below(2 * d.parts.len() + 3);
    let (loops, insts) = match d.parts.get(place) {
        Some(p) => (&p.loops, &p.children),
        None => (&d.loops, &d.instances),
    };
    let all: Vec<ObjectId> = (loops.iter().map(|l| l.id))
        .chain(insts.iter().map(|i| i.id))
        .collect();
    if all.is_empty() {
        return Selection::new();
    }
    (0..1 + rng.below(3))
        .map(|_| all[rng.below(all.len())])
        .collect()
}

fn run(seed: u64, steps: usize, seen: &mut Seen) {
    let mut rng = Rng(seed.wrapping_mul(7919) + 5);
    let mut doc = document(start(&mut rng, seed));
    let mut history = vec![doc.data().clone()];
    let mut steps_made = vec![];
    let slow = seed.is_multiple_of(8);
    for n in 0..steps {
        let before = doc.data().clone();
        let sel = pick(&mut rng, &before);
        let top: Selection = (before.instances.iter().map(|i| i.id))
            .filter(|_| rng.below(3) == 0)
            .take(2)
            .collect();
        let all = [
            "group", "group", "group", "ungroup", "add", "add", "remove", "copy", "linked",
            "unlink", "move", "turn", "skip", "resize", "edit", "file", "undo", "delete", "fit",
            "lock", "lock",
        ];
        let what = all[rng.below(all.len())];
        // the other edits leave locked groups alone
        let top: Selection = match what {
            "move" | "turn" | "skip" | "edit" | "delete" => {
                let fixed = locked(&before);
                top.into_iter().filter(|i| !fixed.contains(i)).collect()
            }
            _ => top,
        };
        let at = format!("{seed}.{n} {what} {sel:?} {top:?}");
        let (mut wanted, of) = flat(&before);
        let mut wanted_ids = sources(&before);
        let by = [rng.below(9000) as f64 / 1000.0 + 31.0, rng.below(50) as f64];
        // how far the shapes may be from the same edit on loose ones, and whether the program has to be the same
        let (mut off, mut exact, mut resized) = (0, true, false);
        let answer = match what {
            "group" => Some(groups::group(&mut doc, &sel)),
            "ungroup" => {
                let sel = if rng.below(3) == 0 { sel } else { top.clone() };
                Some(groups::ungroup(&mut doc, &sel))
            }
            "add" => {
                let mut slots: Vec<ObjectId> = before.instances.iter().map(|i| i.id).collect();
                slots.extend(before.parts.iter().flat_map(|p| &p.children).map(|c| c.id));
                let to = slots.get(rng.below(slots.len().max(1))).copied();
                Some(groups::add_to_group(&mut doc, &sel, to.unwrap_or_default()))
            }
            "remove" => Some(groups::remove_from_group(&mut doc, &sel)),
            "unlink" => Some(groups::unlink(&mut doc, &top)),
            "copy" | "linked" if before.loops.len() + before.instances.len() < 25 => {
                let sel = if rng.below(2) == 0 && what == "copy" {
                    before
                        .loops
                        .iter()
                        .map(|l| l.id)
                        .filter(|_| rng.below(6) == 0)
                        .collect()
                } else {
                    top.clone()
                };
                let sel: Selection = patiocnc_core::selection::unit_of(
                    &before,
                    &sel.into_iter().collect::<Vec<_>>(),
                )
                .into_iter()
                .collect();
                let copies = wanted
                    .loops
                    .iter()
                    .zip(&of)
                    .filter(|(_, o)| sel.contains(o));
                let mut copies: Vec<LoopData> = copies.map(|(l, _)| l.clone()).collect();
                copies
                    .iter_mut()
                    .for_each(|l| shapes::translate(l, by[0], by[1]));
                wanted.loops.extend(copies);
                (off, exact) = (1, false);
                Some(match what {
                    "copy" => groups::duplicate_independent(&mut doc, &sel, by),
                    _ => groups::duplicate_linked(&mut doc, &sel, by),
                })
            }
            "resize" | "fit" => {
                let b = parts::selection_bbox(&before, &top).unwrap_or([0.0, 0.0, 1.0, 1.0]);
                let k = 0.5 + rng.below(100) as f64 / 100.0;
                let new = if what == "fit" {
                    let (w, h) = (b[2] - b[0], b[3] - b[1]);
                    let (sw, sh) = (before.stock.w, before.stock.h);
                    let k = (sw / w).min(sh / h).min(1.0);
                    let (w, h) = (w * k, h * k);
                    [
                        (sw - w) / 2.0,
                        (sh - h) / 2.0,
                        (sw + w) / 2.0,
                        (sh + h) / 2.0,
                    ]
                } else {
                    [
                        b[0],
                        b[1],
                        b[0] + (b[2] - b[0]) * k,
                        b[1] + (b[3] - b[1]) * k * 0.8,
                    ]
                };
                let moved = wanted
                    .loops
                    .iter_mut()
                    .zip(&of)
                    .filter(|(_, o)| top.contains(o));
                let mut moved: Vec<&mut LoopData> = moved.map(|(l, _)| l).collect();
                shapes::fit_to_bbox(&mut moved, b, new);
                (off, exact) = (1, false);
                resized = true;
                Some(match what {
                    "fit" => groups::fit_to_stock(&mut doc, &top),
                    _ => groups::resize_unlinked(&mut doc, &top, b, new),
                })
            }
            "move" => {
                for (l, _) in wanted
                    .loops
                    .iter_mut()
                    .zip(&of)
                    .filter(|(_, o)| top.contains(o))
                {
                    shapes::translate(l, by[0], by[1]);
                }
                (off, exact) = (2, false);
                scripted::run(&mut doc, None, |d| {
                    parts::translate_selection(d, &top, by[0], by[1])
                })
                .unwrap();
                None
            }
            "turn" => {
                modify::rotate(&mut doc, &top, [400.0, 400.0], [90.0, 33.0][rng.below(2)]).unwrap();
                exact = false;
                off = i64::MAX;
                None
            }
            "skip" => {
                let one: Selection = top.iter().take(1).copied().collect();
                let skip = rng.below(3) == 0;
                part_commands::set_skip(&mut doc, &one, skip).unwrap();
                (off, exact) = (i64::MAX, false);
                None
            }
            "edit" => {
                if let Some(&i) = top.first() {
                    let mut sub = parts::edit_session(&before, i).unwrap();
                    if let Some(l) = sub.loops.iter_mut().find(|l| l.grp.is_none()) {
                        shapes::translate(l, 0.5, 0.25);
                    }
                    let mut session = document(sub);
                    scripted::run(&mut session, None, |_| {}).unwrap();
                    let sub = session.data().clone();
                    part_commands::commit_session(&mut doc, i, "P", &sub).unwrap();
                    (off, exact) = (i64::MAX, false);
                }
                None
            }
            "delete" if top.len() == 1 && before.instances.len() > 2 => {
                delete_selection(&mut doc, &top).unwrap();
                let mut o = of.iter();
                wanted
                    .loops
                    .retain(|_| o.next().is_some_and(|o| !top.contains(o)));
                let mut o = of.iter();
                wanted_ids.retain(|_| o.next().is_some_and(|o| !top.contains(o)));
                (off, exact) = (12, false);
                None
            }
            "file" => {
                let text = save_project(&project_for_save(doc.file(), "x")).unwrap();
                let back = load_project(&text).unwrap();
                let nested = before.parts.iter().any(|p| !p.children.is_empty());
                assert_eq!(back.v == 4, nested, "{at}: format");
                assert!(
                    sequence(&back.data) == sequence(&before),
                    "{at}: opened otherwise"
                );
                None
            }
            "lock" => {
                // half of the time everything is unlocked again
                let (on, layer) = (rng.below(2) == 0, rng.below(3) == 0);
                scripted::run(&mut doc, None, |d| {
                    let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
                    for i in d.instances.iter_mut().chain(nested) {
                        i.lock = on && !layer && rng.below(4) == 0;
                    }
                    if let Some(last) = d.layers.last_mut() {
                        last.locked = on && layer;
                    }
                })
                .unwrap();
                None
            }
            "undo" => {
                let k = 1 + rng.below(4);
                let was = history.len();
                for _ in 0..k.min(was - 1) {
                    assert!(
                        doc.undo(Scope::All).is_some(),
                        "{at}: {steps_made:?}, {} left",
                        history.len()
                    );
                    history.pop();
                    assert!(
                        same(history.last().unwrap(), doc.data()),
                        "{at}: undone otherwise"
                    );
                }
                for _ in 0..k.min(was - 1) {
                    doc.redo(Scope::All);
                }
                assert!(same(&before, doc.data()), "{at}: redone otherwise");
                while history.len() > 1 {
                    history.pop();
                }
                doc = document(before.clone());
                // opening leaves out what the stored order does not need, no more
                let tidied = ProjectData {
                    cut_order: before.cut_order.clone(),
                    ..doc.data().clone()
                };
                assert!(same(&tidied, &before), "{at}: opened otherwise");
                assert!(
                    sequence(doc.data()) == sequence(&before),
                    "{at}: other order"
                );
                history = vec![doc.data().clone()];
                continue;
            }
            _ => None,
        };
        let after = doc.data().clone();
        let command = answer.is_some();
        match answer {
            Some(Err(e)) => {
                assert!(after == before, "{at}: refused, but changed");
                *seen.refused.entry(format!("{what}: {e}")).or_default() += 1;
                continue;
            }
            Some(Ok(out)) => {
                *seen.done.entry(what).or_default() += 1;
                assert!(
                    what == "fit" || !same(&before, &after),
                    "{at}: did nothing without a word"
                );
                assert!(
                    out.value
                        .selection
                        .iter()
                        .all(|id| patiocnc_core::ids::all_ids(&after).contains(id)),
                    "{at}"
                );
            }
            None => {}
        }
        if !same(&after, &before) {
            history.push(after.clone());
            steps_made.push(at.clone());
        }
        if command && what != "group" {
            for id in locked(&before) {
                assert!(
                    held(&before, id) == held(&after, id),
                    "{at}: {id:?} is locked, but changed"
                );
            }
        }
        // no command writes the mark of an older group
        assert!(after
            .loops
            .iter()
            .chain(after.parts.iter().flat_map(|p| &p.loops))
            .all(|l| l.ug.is_none()));
        assert!(patiocnc_core::nesting::check(&after).is_ok(), "{at}");
        let curves = |d: &ProjectData| sequence(d).iter().filter(|l| l.is_native()).count();
        if !["skip", "delete", "copy", "linked"].contains(&what) {
            assert_eq!(curves(&before), curves(&after), "{at}: a curve is lost");
        }
        if exact {
            assert!(sorted(&before) == sorted(&after), "{at}: other shapes");
            if slow {
                assert!(programs(&before) == programs(&after), "{at}: other program");
            }
        } else if off < i64::MAX {
            let now = flat(&after);
            let (mut wanted, mut now) = ((wanted, of), now);
            let inlay = |g: &ShapeGroup| matches!(g.linked, Some(Feature::InlayPlug { .. }));
            let plugs = before
                .groups
                .iter()
                .chain(before.parts.iter().flat_map(|p| &p.groups))
                .any(inlay);
            if resized || plugs {
                // a feature keeps its distance when its source is resized, and a plug stays on its blank wherever its group goes:
                // `linked` has made them again, which has its own tests
                for ((d, _), ids, from) in [
                    (&mut wanted, wanted_ids, &before),
                    (&mut now, sources(&after), &after),
                ] {
                    let (made, mut ids) = (made(from), ids.into_iter());
                    d.loops
                        .retain(|_| ids.next().is_none_or(|s| !made.contains(&s)));
                }
            }
            let least = [0, 1, 2, 3, 5, 12, 100, 3000]
                .into_iter()
                .find(|&k| near(&wanted.0, &now.0, k, resized));
            assert!(
                least.is_some_and(|k| k <= off),
                "{at}: not as on loose shapes, {least:?} off"
            );
        }
    }
}

#[test]
fn random_sequences_do_what_the_same_edits_do_on_loose_shapes() {
    let n = std::env::var("GROUP_COMMAND_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok());
    let mut seen = Seen::default();
    for seed in 0..n.unwrap_or(80) {
        run(seed, 30, &mut seen);
    }
    println!("{seen:#?}");
    for what in [
        "group", "ungroup", "add", "remove", "copy", "linked", "unlink", "resize", "fit",
    ] {
        assert!(
            seen.done.get(what).is_some_and(|&n| n > 4),
            "{what}: {seen:#?}"
        );
    }
}
