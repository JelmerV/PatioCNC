//! Replacement-only batches that end where they started (PR #126 review, finding 1): a shape replaced and restored in the
//! same batch is no change, however many replacements it took, and mixed batches keep only what really changed.

use super::*;

fn moved(raw: u64, by: f64) -> LoopData {
    let mut s = shape(raw);
    for p in s.pts.moving().chunks_mut(2) {
        p[0] += (by * 1000.0) as i64;
    }
    s
}

fn replace(value: LoopData) -> Change {
    Change::Shape(ListEdit::Replace {
        id: value.id,
        value,
    })
}

fn two_shapes() -> ProjectData {
    let mut d = blank_project().data;
    d.loops.push(shape(1));
    d.loops.push(moved(2, 20.0));
    d.sid = 2;
    d
}

#[test]
fn a_shape_replaced_and_restored_in_one_batch_is_no_change() {
    let mut d = two_shapes();
    let before = d.clone();
    let out = apply(&mut d, [replace(moved(1, 5.0)), replace(shape(1))]).unwrap();
    assert_eq!(out.changed, Changed::default());
    assert!(out.inverse.is_empty());
    assert_eq!(d, before);
}

#[test]
fn repeated_replacements_are_no_change_only_when_the_last_restores_the_original() {
    let mut d = two_shapes();
    let before = d.clone();
    let batch = [
        replace(moved(1, 1.0)),
        replace(moved(1, 2.0)),
        replace(moved(1, 3.0)),
        replace(shape(1)),
    ];
    let out = apply(&mut d, batch).unwrap();
    assert_eq!(out.changed, Changed::default());
    assert!(out.inverse.is_empty());
    assert_eq!(d, before);

    // ending anywhere else is a change, and the inverse puts back the original exactly
    let out = apply(
        &mut d,
        [
            replace(moved(1, 1.0)),
            replace(shape(1)),
            replace(moved(1, 2.0)),
        ],
    )
    .unwrap();
    assert!(out.changed.drawing && !out.changed.rest);
    assert_eq!(d.loops[0], moved(1, 2.0));
    apply(&mut d, out.inverse).unwrap();
    assert_eq!(d, before);
}

#[test]
fn a_mixed_batch_keeps_only_what_really_changed() {
    // a restored shape and a note: a step of the rest only, with no shape in its inverse
    let mut d = two_shapes();
    let before = d.clone();
    let out = apply(
        &mut d,
        [
            replace(moved(1, 5.0)),
            Change::SetNotes("kept".into()),
            replace(shape(1)),
        ],
    )
    .unwrap();
    assert_eq!(
        out.changed,
        Changed {
            drawing: false,
            rest: true
        }
    );
    assert!(out.inverse.iter().all(|c| matches!(c, Change::SetNotes(_))));
    assert_eq!(d.loops, before.loops);
    apply(&mut d, out.inverse).unwrap();
    assert_eq!(d, before);

    // a restored shape beside one that really moved: a change of the drawing, inverted exactly
    let out = apply(
        &mut d,
        [
            replace(moved(1, 5.0)),
            replace(moved(2, 30.0)),
            replace(shape(1)),
        ],
    )
    .unwrap();
    assert!(out.changed.drawing && !out.changed.rest);
    assert_eq!(d.loops[0], shape(1));
    assert_eq!(d.loops[1], moved(2, 30.0));
    apply(&mut d, out.inverse).unwrap();
    assert_eq!(d, before);

    // a restored shape beside an equal replacement and a counter: no change of the drawing or the rest
    let out = apply(
        &mut d,
        [
            replace(moved(1, 5.0)),
            replace(moved(2, 20.0)),
            replace(shape(1)),
        ],
    )
    .unwrap();
    assert_eq!(out.changed, Changed::default());
    assert!(out.inverse.is_empty());
    assert_eq!(d, before);
}

#[test]
fn a_refused_batch_with_repeated_replacements_changes_nothing() {
    let mut d = two_shapes();
    let before = d.clone();
    let mut broken = shape(1);
    broken.lay = Some(LayerId::from_wire(99));
    let err = apply(
        &mut d,
        [
            replace(moved(1, 5.0)),
            replace(moved(2, 6.0)),
            replace(shape(1)),
            replace(broken),
        ],
    )
    .unwrap_err();
    assert_eq!(err, EditError::InvalidReference("shape layer"));
    assert_eq!(d, before);
}

#[test]
fn random_replacement_batches_report_a_change_exactly_when_the_list_differs() {
    // a small deterministic generator: each batch replaces shapes 1..=3 with one of three values, many times over
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut d = blank_project().data;
    for raw in 1..=3 {
        d.loops.push(moved(raw, raw as f64 * 20.0));
    }
    d.sid = 3;
    for _ in 0..500 {
        let before = d.clone();
        let batch: Vec<Change> = (0..1 + next(6))
            .map(|_| {
                let raw = 1 + next(3);
                // value 0 is the shape as it is before the batch
                match next(3) {
                    0 => replace(before.loops[raw as usize - 1].clone()),
                    k => replace(moved(raw, raw as f64 * 20.0 + k as f64)),
                }
            })
            .collect();
        let out = apply(&mut d, batch).unwrap();
        assert_eq!(out.changed.drawing, d != before, "verdict matches the list");
        assert!(!out.changed.rest);
        assert_eq!(out.inverse.is_empty(), d == before);
        let after = d.clone();
        apply(&mut d, out.inverse.clone()).unwrap();
        assert_eq!(d, before, "the inverse is exact");
        // continue from the batch's result
        d = after;
    }
}
