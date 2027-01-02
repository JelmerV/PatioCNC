//! Curves everywhere AC2b: every edit of a contour leaves the nodes that stay their numbers, and gives new ones others.
use super::super::*;
use super::node_types::{rand_contour, Rng};
use std::collections::{BTreeMap, BTreeSet};

/// Where each number is.
fn at(c: &Contour) -> BTreeMap<u32, Pt> {
    let all: BTreeMap<u32, Pt> = (0..c.node_count())
        .map(|k| (c.numbers().at(k), c.seg_from(k)))
        .collect();
    assert_eq!(all.len(), c.node_count(), "each number once");
    all
}

/// The numbers `after` an edit of `before` are where they were, and `gone` of them and no others are missing.
fn kept(before: &Contour, after: &[&Contour], gone: &BTreeSet<u32>) {
    let was = at(before);
    let mut left: BTreeSet<u32> = was.keys().copied().collect();
    for c in after {
        for (n, p) in at(c) {
            match was.get(&n) {
                Some(q) => assert!(dist(p, *q) < 1e-9, "{n}: {q:?} is at {p:?}"),
                None => assert!(n > *was.keys().last().unwrap()),
            }
            left.remove(&n);
        }
    }
    assert_eq!(left, *gone);
}

#[test]
fn random_edits_leave_the_numbers_on_their_nodes() {
    let mut r = Rng(0x5eed_0a2b);
    let none = BTreeSet::new();
    for _ in 0..300 {
        // numbers that are out of order, and some that are gone
        let mut c = rand_contour(&mut r);
        for _ in 0..3 {
            c = c
                .split(r.below(c.segs.len()), r.within(0.2, 0.8))
                .unwrap()
                .0;
        }
        let before = c.clone();
        let k = r.below(c.node_count());
        if let Ok(m) = c.without_nodes(&BTreeSet::from([k])) {
            kept(&c, &[&m], &BTreeSet::from([c.numbers().at(k)]));
            c = m;
        }
        let back = c.reversed().0;
        kept(&c, &[&back], &none);
        assert!(back.numbers().turned_from(c.numbers()));
        assert_eq!(back.reversed().0.numbers(), c.numbers());
        assert!(!back.reversed().0.numbers().turned_from(c.numbers()));
        // a number that is gone does not come back
        let more = c.split(0, 0.5).unwrap().0;
        kept(&c, &[&more], &none);
        assert!(!at(&before).contains_key(&more.numbers().at(1)));
        let k = BTreeSet::from([r.below(c.node_count())]);
        for kind in [SegType::Line, SegType::Arc, SegType::Cubic] {
            if let Ok((m, ..)) = c.with_seg_kinds(&k, kind, 0.001) {
                kept(&c, &[&m], &none);
            }
        }
        let i = r.below(c.segs.len());
        if let Ok(e) = c.without_seg(i) {
            let all: Vec<&Contour> = e.pieces.iter().collect();
            let mut gone = BTreeSet::new();
            if !c.closed {
                // an end that had no other segment
                gone.extend((i == 0).then(|| c.numbers().at(0)));
                gone.extend((i + 1 == c.segs.len()).then(|| c.numbers().at(i + 1)));
            }
            kept(&c, &all, &gone);
        }
        if let Ok(e) = c.broken_at(r.below(c.node_count())) {
            kept(&c, &e.pieces.iter().collect::<Vec<_>>(), &none);
        }
    }
}

#[test]
fn of_two_contours_joined_the_second_gets_new_numbers() {
    let a = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0]);
    let b = Contour::new([50.0, 0.0]).line([20.0, 10.0]);
    let j = a.joined_to(2, &b, 1, JoinEnds::Line).unwrap().contour;
    let numbers: Vec<u32> = (0..j.node_count()).map(|k| j.numbers().at(k)).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5]);
    // the first has its own when it comes after, too
    let j = a.joined_to(0, &b, 1, JoinEnds::Middle).unwrap().contour;
    let numbers: Vec<u32> = (0..j.node_count()).map(|k| j.numbers().at(k)).collect();
    assert_eq!(numbers, [4, 1, 2, 3]);
}
