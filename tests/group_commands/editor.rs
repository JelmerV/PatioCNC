//! The group editor (`parts::edit_session`): the groups in the opened one are groups there, at any depth, and what is done with them
//! reaches the project as the same command there would.
use super::*;
use patiocnc_core::commands::parts as part_commands;
use patiocnc_core::{expand, parts};

/// Nine squares in one operation, 1 to 9.
fn squares() -> Document {
    document(grid(OpKind::Pocket))
}

fn group(doc: &mut Document, sel: &Selection) -> ObjectId {
    one(&done(groups::group(doc, sel)))
}

fn open(doc: &Document, at: ObjectId) -> Document {
    doc.session(parts::edit_session(doc.data(), at).unwrap())
}

fn close(doc: &mut Document, at: ObjectId, session: &Document) {
    let sub = session.data().clone();
    assert!(part_commands::commit_session(doc, at, "G", &sub).is_ok());
}

fn place(doc: &mut Document, at: ObjectId, f: impl Fn(&mut PartInstance)) {
    scripted::run(doc, None, |d| {
        d.instances.iter_mut().filter(|i| i.id == at).for_each(&f)
    })
    .unwrap();
}

/// The shapes as they are cut, by place.
fn cut(d: &ProjectData) -> Vec<Vec<i64>> {
    let mut all: Vec<_> = expand::cutting(d)
        .loops
        .iter()
        .map(|l| l.pts.to_vec())
        .collect();
    all.sort();
    all
}

#[test]
fn a_group_in_the_opened_one_is_moved_there() {
    for (rot_deg, mirror) in [(0.0, false), (90.0, false), (0.0, true), (37.0, true)] {
        let mut doc = squares();
        let inner = group(&mut doc, &ids(&[1, 2]));
        let mut both = ids(&[5]);
        both.insert(inner);
        let outer = group(&mut doc, &both);
        place(&mut doc, outer, |i| {
            (i.rot_deg, i.mirror) = (rot_deg, mirror)
        });
        let before = doc.data().clone();

        let mut session = open(&doc, outer);
        assert_eq!(session.data().loops.len(), 1);
        assert_eq!(session.data().instances.len(), 1);
        let shown: Vec<_> = expand::cutting(session.data())
            .loops
            .iter()
            .map(|l| l.pts.to_vec())
            .collect();
        assert!(
            shown.iter().all(|s| cut(&before).contains(s)),
            "where they are on the stock"
        );
        // closed as it was opened, to the last digit
        close(&mut doc, outer, &session);
        assert!(same(doc.data(), &before));

        let sel = Selection::from([inner]);
        scripted::run(&mut session, None, |d| {
            parts::translate_selection(d, &sel, 7.0, -3.0)
        })
        .unwrap();
        close(&mut doc, outer, &session);
        let near = |a: &[i64], b: &[i64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 2)
        };
        let now = cut(doc.data());
        for l in &expand::cutting(session.data()).loops {
            assert!(now.iter().any(|n| near(n, &l.pts)), "{rot_deg} {mirror}");
        }
        doc.undo(Scope::All).unwrap();
        assert!(same(doc.data(), &before), "one step");
    }
}

/// Opened level by level, each a document of its own, an edit deep inside reaches the other copies of that group too.
#[test]
fn a_group_is_opened_in_the_opened_group() {
    let mut doc = squares();
    let inner = group(&mut doc, &ids(&[1, 2]));
    let copy = one(&done(groups::duplicate_linked(
        &mut doc,
        &Selection::from([inner]),
        [0.0, 40.0],
    )));
    let mut both = ids(&[5]);
    both.insert(inner);
    let outer = group(&mut doc, &both);
    let mut first = open(&doc, outer);
    let mut second = open(&first, inner);
    assert_eq!(
        (second.data().loops.len(), second.data().instances.len()),
        (2, 0)
    );
    let one = ids(&[1]);
    scripted::run(&mut second, None, |d| {
        parts::translate_selection(d, &one, 4.0, 0.0)
    })
    .unwrap();
    close(&mut first, inner, &second);
    let was = cut(doc.data());
    close(&mut doc, outer, &first);
    let now = cut(doc.data());
    assert_eq!(
        now.iter().filter(|l| !was.contains(l)).count(),
        2,
        "it and the copy {copy:?}"
    );
}

/// The drawing of the editor shows one of two linked copies: it still has a linked copy there, for every command.
#[test]
fn a_linked_copy_outside_the_opened_group_counts() {
    let mut doc = squares();
    let inner = group(&mut doc, &ids(&[1, 2]));
    let sel = Selection::from([inner]);
    let copy = one(&done(groups::duplicate_linked(&mut doc, &sel, [0.0, 40.0])));
    let mut both = ids(&[5]);
    both.insert(inner);
    let outer = group(&mut doc, &both);
    let part = |d: &ProjectData, at| {
        let i = d
            .instances
            .iter()
            .chain(d.parts.iter().flat_map(|p| &p.children))
            .find(|i| i.id == at);
        i.unwrap().part
    };
    let was = part(doc.data(), copy);
    let before = doc.data().clone();

    let mut session = open(&doc, outer);
    let b = parts::selection_bbox(session.data(), &sel).unwrap();
    let wider = [b[0], b[1], b[2] + 10.0, b[3]];
    let why = refused(&mut session, |s| groups::resize_unlinked(s, &sel, b, wider));
    assert!(why.contains("linked copies"), "{why}");
    done(groups::unlink(&mut session, &sel));
    done(groups::resize_unlinked(&mut session, &sel, b, wider));
    close(&mut doc, outer, &session);
    assert_eq!(part(doc.data(), copy), was);
    assert_ne!(part(doc.data(), inner), was);
    assert_eq!(
        doc.data().parts.iter().find(|p| p.id == was),
        before.parts.iter().find(|p| p.id == was)
    );
    doc.undo(Scope::All).unwrap();

    // taken apart, the copy keeps the shapes and these are new ones
    let mut session = open(&doc, outer);
    done(groups::ungroup(&mut session, &sel));
    close(&mut doc, outer, &session);
    assert_eq!(cut(doc.data()), cut(&before));
    assert!(doc.data().parts.iter().any(|p| p.id == was));
    let mut all = std::collections::BTreeSet::new();
    let d = doc.data();
    for l in d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops)) {
        assert!(all.insert(l.id), "one shape for each id");
    }
}

#[test]
fn a_group_deleted_there_goes_unless_it_is_somewhere_else() {
    for linked in [false, true] {
        let mut doc = squares();
        let inner = group(&mut doc, &ids(&[1, 2]));
        let sel = Selection::from([inner]);
        if linked {
            done(groups::duplicate_linked(&mut doc, &sel, [0.0, 40.0]));
        }
        let mut both = ids(&[5]);
        both.insert(inner);
        let outer = group(&mut doc, &both);
        let mut session = open(&doc, outer);
        patiocnc_core::commands::delete_selection(&mut session, &sel).unwrap();
        close(&mut doc, outer, &session);
        assert_eq!(doc.data().parts.len(), 1 + usize::from(linked));
        doc.undo(Scope::All).unwrap();
        assert_eq!(doc.data().parts.len(), 2);
    }
}

/// Taking the last copy of a linked group apart in the opened one leaves the copies outside it as they were edited there.
#[test]
fn an_edit_reaches_the_copies_outside_also_when_the_group_is_taken_apart_then() {
    let mut doc = squares();
    let inner = group(&mut doc, &ids(&[1, 2]));
    let sel = Selection::from([inner]);
    done(groups::duplicate_linked(&mut doc, &sel, [0.0, 40.0]));
    let mut both = ids(&[5]);
    both.insert(inner);
    let outer = group(&mut doc, &both);
    let mut session = open(&doc, outer);
    let mut nested = open(&session, inner);
    patiocnc_core::commands::drag_selection(&mut nested, &ids(&[1]), 3.0, 0.0).unwrap();
    close(&mut session, inner, &nested);
    done(groups::ungroup(&mut session, &sel));
    close(&mut doc, outer, &session);
    let cut = expand::cutting(doc.data());
    let corners: Vec<[f64; 2]> = (cut.loops.iter())
        .filter_map(patiocnc_core::shapes::bbox)
        .map(|b| [b[0], b[1]])
        .collect();
    let was = squares();
    let b = patiocnc_core::shapes::bbox(&was.data().loops[0]).unwrap();
    for at in [[b[0] + 3.0, b[1]], [b[0] + 3.0, b[1] + 40.0]] {
        let there = |c: &[f64; 2]| (c[0] - at[0]).hypot(c[1] - at[1]) < 0.01;
        assert_eq!(
            corners.iter().filter(|c| there(c)).count(),
            1,
            "{at:?}: {corners:?}"
        );
    }
    assert_eq!(cut.loops.len(), 11);
}

/// One random change of the groups in the drawing, or none when it is refused.
fn regroup(rng: &mut Rng, doc: &mut Document) -> bool {
    let d = doc.data();
    let shapes: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let tops: Vec<ObjectId> = d.instances.iter().map(|i| i.id).collect();
    let all: Vec<ObjectId> = shapes.iter().chain(&tops).copied().collect();
    let some: Selection = all.iter().copied().filter(|_| rng.below(2) == 0).collect();
    let top = (!tops.is_empty()).then(|| tops[rng.below(tops.len())]);
    let one = top.map(|t| Selection::from([t])).unwrap_or_default();
    let r = match (rng.below(4), top) {
        (0, _) => groups::group(doc, &some),
        (1, Some(_)) => groups::ungroup(doc, &one),
        (2, Some(_)) => groups::unlink(doc, &one),
        (_, Some(t)) => {
            let loose: Selection = some.iter().copied().filter(|&i| i != t).collect();
            groups::add_to_group(doc, &loose, t)
        }
        _ => return false,
    };
    r.is_ok()
}

fn level(rng: &mut Rng, doc: &mut Document, deep: usize, changed: &mut usize) {
    let tops: Vec<ObjectId> = doc.data().instances.iter().map(|i| i.id).collect();
    if deep > 0 && !tops.is_empty() {
        let at = tops[rng.below(tops.len())];
        let mut session = open(doc, at);
        level(rng, &mut session, deep - 1, changed);
        close(doc, at, &session);
    }
    for _ in 0..2 {
        *changed += usize::from(regroup(rng, doc));
    }
}

/// Only the groups change, at every depth of the editor, so what is cut does not. `EDITOR_SEEDS` sets how many
/// drawings, `EDITOR_FROM` the first.
#[test]
fn what_only_regroups_in_the_editor_keeps_what_is_cut() {
    let set = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let from = set("EDITOR_FROM").unwrap_or(0);
    let some = from..from + set("EDITOR_SEEDS").unwrap_or(60);
    let mut changed = 0;
    for seed in some.chain([175, 425, 1588]) {
        let mut rng = Rng(seed + 1);
        let kinds: Vec<OpKind> = shape_kinds()
            .filter(|k| !matches!(k, OpKind::Inlay | OpKind::Plug))
            .collect();
        let mut doc = document(grid(kinds[seed as usize % kinds.len()]));
        for _ in 0..3 {
            regroup(&mut rng, &mut doc);
        }
        if let Some(i) = doc.data().instances.first().map(|i| i.id) {
            if rng.below(2) == 0 {
                let _ = groups::duplicate_linked(&mut doc, &Selection::from([i]), [7.0, 160.0]);
            }
        }
        if seed % 5 == 4 {
            let d = doc.data();
            let all = d.instances.iter().map(|i| i.id);
            let all: Vec<_> = all.chain(d.loops.iter().map(|l| l.id)).collect();
            let g = GridArray {
                cols: 1,
                rows: 2,
                sy: 400.0,
                ..GridArray::default()
            };
            let one = Selection::from([all[rng.below(all.len())]]);
            patiocnc_core::commands::arrays::create_for(&mut doc, &one, g, false).unwrap();
        }
        doc.take_follow_note();
        for turn in 0..4 {
            let before = doc.data().clone();
            level(&mut rng, &mut doc, 3, &mut changed);
            assert!(
                shapes_cut(&before) == shapes_cut(doc.data()),
                "seed {seed} turn {turn}: the shapes"
            );
            assert!(
                same_work(&before, doc.data()),
                "seed {seed} turn {turn}: the cuts"
            );
            load_project(&save_project(doc.file()).unwrap()).unwrap();
        }
    }
    assert!(changed > 200, "{changed}");
}
