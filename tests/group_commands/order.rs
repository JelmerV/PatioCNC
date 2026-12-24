//! What is grouped, copied, unlinked and taken apart in the group editor is cut in the order it was (G14), or Done says that it is not.
use super::*;
use crate::group_order::Rng;
use patiocnc_core::commands::{delete_selection, parts as part_commands};
use patiocnc_core::{expand, parts};
use std::collections::BTreeMap;

const SAID: &str = "cut in another order now";

/// Seven rectangles in a row, 1 to 7, cut on the line.
fn row() -> Document {
    let mut d = grid(OpKind::Online);
    d.loops.truncate(7);
    (d.stock.w, d.stock.h) = (900.0, 900.0);
    for (k, l) in d.loops.iter_mut().enumerate() {
        let x = 10.0 + 30.0 * k as f64;
        let ops = l.ops.clone();
        *l = LoopData {
            id: l.id,
            ops,
            ..shapes::new_rect([x, 10.0], [x + 20.0, 30.0], 0.0, None)
        };
    }
    document(d)
}

/// The outlines in the order they are cut.
fn cut(d: &ProjectData) -> Vec<Vec<i64>> {
    let e = expand::cutting(d);
    e.loops.iter().map(|l| l.pts.clone()).collect()
}

/// Whether what `a` and `b` both cut is cut in the same order.
fn in_order(a: &[Vec<i64>], b: &[Vec<i64>]) -> bool {
    let both = |of: &[Vec<i64>], other: &[Vec<i64>]| -> Vec<Vec<i64>> {
        of.iter().filter(|l| other.contains(l)).cloned().collect()
    };
    both(a, b) == both(b, a)
}

fn group(doc: &mut Document, sel: &Selection) -> ObjectId {
    one(&done(groups::group(doc, sel)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Then {
    Nothing,
    Unlink,
    MakeUnique,
    Break,
    Ungroup,
    CopyUnlinkOne,
    CopyUnlinkOther,
    CopyUngroup,
    DeleteOne,
}

/// Groups `inner` in the editor and does `then` with it.
fn edit(session: &mut Document, inner: &Selection, then: Then) {
    let id = group(session, inner);
    let sel = Selection::from([id]);
    let mut copy = |s: &mut Document| {
        let made = one(&done(groups::duplicate_linked(s, &sel, [0.0, 200.0])));
        Selection::from([made])
    };
    match then {
        Then::Nothing => {}
        Then::Unlink => drop(groups::unlink(session, &sel)),
        Then::MakeUnique => drop(part_commands::make_unique(session, &sel).unwrap()),
        Then::Break => drop(part_commands::break_into_shapes(session, &sel).unwrap()),
        Then::Ungroup => drop(done(groups::ungroup(session, &sel))),
        Then::CopyUnlinkOne => {
            copy(session);
            done(groups::unlink(session, &sel));
        }
        Then::CopyUnlinkOther => {
            let other = copy(session);
            done(groups::unlink(session, &other));
        }
        Then::CopyUngroup => {
            copy(session);
            done(groups::ungroup(session, &sel));
        }
        Then::DeleteOne => {
            let loose = session.data().loops.first().map(|l| l.id);
            if let Some(id) = loose {
                let _ = delete_selection(session, &Selection::from([id]));
            }
        }
    }
}

/// Closes the group and gives whether the order is kept and whether the notes say it is not.
fn close(doc: &mut Document, at: ObjectId, session: &Document) -> (bool, bool) {
    let before = cut(doc.data());
    doc.take_follow_note();
    part_commands::commit_session(doc, at, "G", session.data()).unwrap();
    let note = doc.take_follow_note().unwrap_or_default();
    (in_order(&before, &cut(doc.data())), note.contains(SAID))
}

fn open(doc: &Document, at: ObjectId) -> Document {
    doc.session(parts::edit_session(doc.data(), at).unwrap())
}

/// Shapes 3 and 6 of a group of 2, 3 and 6: shapes that are not in it are cut between them.
#[test]
fn a_new_group_of_shapes_that_are_no_neighbours_keeps_the_order() {
    for then in [
        Then::Nothing,
        Then::Unlink,
        Then::MakeUnique,
        Then::Break,
        Then::Ungroup,
    ] {
        let mut doc = row();
        let before = doc.data().clone();
        let at = group(&mut doc, &ids(&[2, 3, 6]));
        let mut session = open(&doc, at);
        edit(&mut session, &ids(&[3, 6]), then);
        assert_eq!(close(&mut doc, at, &session), (true, false), "{then:?}");
        assert_eq!(cut(doc.data()), cut(&before), "{then:?}");
        assert!(programs(doc.data()) == programs(&before), "{then:?}");
    }
}

/// Random shapes in the outer and the inner group, with and without a stored key, linked copies and live arrays outside, and one
/// level deeper.
#[test]
fn the_order_stays_or_done_says_so() {
    let thens = [
        Then::Nothing,
        Then::Unlink,
        Then::MakeUnique,
        Then::Break,
        Then::Ungroup,
        Then::CopyUnlinkOne,
        Then::CopyUnlinkOther,
        Then::CopyUngroup,
        Then::DeleteOne,
    ];
    let mut runs: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut wrong = vec![];
    for then in thens {
        for around in [
            "alone",
            "key",
            "copy",
            "the copy",
            "array",
            "loose array",
            "array, copy",
            "deep",
            "deep copy",
            "deep, loose array, copy",
        ] {
            for seed in 0..40 {
                let mut rng = Rng(seed * 7919);
                let mut some = |of: &[ObjectId]| -> Selection {
                    let sel: Selection = of.iter().copied().filter(|_| rng.below(2) == 0).collect();
                    match sel.len() < 2 {
                        true => of.iter().copied().take(2).collect(),
                        false => sel,
                    }
                };
                let mut doc = row();
                let all: Vec<ObjectId> = doc.data().loops.iter().map(|l| l.id).collect();
                let mut outer = some(&all);
                if outer.len() == all.len() {
                    outer.remove(&all[6]);
                }
                let mut top = group(&mut doc, &outer);
                if around == "key" {
                    let rest: Vec<_> = doc.data().loops.iter().map(|l| l.id).collect();
                    if rest.len() > 1 {
                        group(&mut doc, &some(&rest));
                    }
                }
                let nested = top;
                if around.starts_with("deep") {
                    let mut both: Selection =
                        doc.data().loops.iter().map(|l| l.id).take(1).collect();
                    both.insert(top);
                    top = group(&mut doc, &both);
                }
                let sel = Selection::from([top]);
                let mut opened = top;
                if around.ends_with("copy") {
                    let made = groups::duplicate_linked(&mut doc, &sel, [0.0, 100.0]);
                    if around == "the copy" {
                        opened = one(&done(made));
                    }
                }
                if around.contains("array") {
                    let loose = doc.data().loops.iter().map(|l| l.id).collect();
                    let sel = if around.contains("loose") { loose } else { sel };
                    let g = GridArray {
                        cols: 1,
                        rows: 2,
                        sy: 30.0,
                        ..GridArray::default()
                    };
                    patiocnc_core::commands::arrays::create_for(&mut doc, &sel, g, false).unwrap();
                }
                let mut session = open(&doc, opened);
                let answer = if around.starts_with("deep") {
                    let mut second = open(&session, nested);
                    let own: Vec<_> = second.data().loops.iter().map(|l| l.id).collect();
                    edit(&mut second, &some(&own), then);
                    let first = close(&mut session, nested, &second);
                    let (kept, said) = close(&mut doc, opened, &session);
                    (kept && first.0, said || first.1)
                } else {
                    let own: Vec<_> = session.data().loops.iter().map(|l| l.id).collect();
                    edit(&mut session, &some(&own), then);
                    close(&mut doc, opened, &session)
                };
                let n = runs.entry(format!("{then:?} {around}")).or_default();
                n[0] += 1;
                n[1] += usize::from(!answer.0);
                n[2] += usize::from(answer.1);
                if answer.0 == answer.1 {
                    wrong.push(format!(
                        "{then:?} {around} {seed}: kept {} said {}",
                        answer.0, answer.1
                    ));
                }
            }
        }
    }
    println!("{runs:#?}");
    assert!(wrong.is_empty(), "{} {wrong:#?}", wrong.len());
}
