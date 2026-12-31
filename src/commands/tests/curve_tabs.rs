//! Curves everywhere AC1b, contract 1: manual tabs and the chosen start keep their place on the outline through every edit of a
//! curve. One table of the edits, run on random curves, and the edits that take shapes apart or join them.
use super::curve_nodes::{contour, op, put_tabs, shape, tab_places};
use super::*;
use crate::commands::{curves, drawing, groups, join};
use crate::curve::{Contour, Handle, NodeType, Pt, Seg, SegType};
use crate::tools::{corners, ShapeTool, ToolContext};
use crate::trim::{extended_shape, plan_extend, plan_trim, trimmed_shapes};
use std::collections::BTreeSet;
use std::f64::consts::TAU;

struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn within(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n - 1)
    }
}

/// A closed ring of 5 to 8 nodes about (100, 100) with segments of every kind.
fn ring(r: &mut Rng) -> Contour {
    let n = 5 + r.below(4);
    let nodes: Vec<Pt> = (0..n)
        .map(|k| {
            let a = TAU * (k as f64 + r.within(-0.15, 0.15)) / n as f64;
            let d = r.within(30.0, 45.0);
            [100.0 + d * a.cos(), 100.0 + d * a.sin()]
        })
        .collect();
    let mut c = Contour::new(nodes[0]);
    for k in 1..=n {
        let (a, b) = (nodes[k - 1], nodes[k % n]);
        let mut by = |p: Pt| [p[0] + r.within(-8.0, 8.0), p[1] + r.within(-8.0, 8.0)];
        let (c1, c2) = (by(a), by(b));
        c = match k % 4 {
            0 => c.line(b),
            1 => c.arc(b, r.within(0.1, 0.5)),
            _ => c.cubic(c1, c2, b),
        };
    }
    c.close().expect("closes")
}

/// A segment and a parameter on it.
type Place = (usize, f64);

/// The document of the other tests with `c` as a shape cut by operations 1 and 2, a tab on each of its segments, in turn of the
/// one operation and the other, and a chosen start. With it, the places of the tabs and of the start.
fn ready(c: &Contour, r: &mut Rng) -> (Document, ObjectId, Vec<Place>, Place) {
    let mut d = doc();
    let id = curves::add_contour(&mut d, c.clone()).expect("adds").value;
    let places: Vec<Place> = (0..c.segs.len()).map(|k| (k, r.within(0.1, 0.9))).collect();
    let start = (r.below(c.segs.len()), r.within(0.1, 0.9));
    crate::commands::run(&mut d, None, |d| {
        let mut o = d.ops[0].clone();
        o.id = op(2);
        d.ops.push(o);
        d.oid = 2;
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
        l.ops = vec![op1(), op(2)];
        let p = c.eval(start.0, start.1).expect("a point");
        l.start = shapes::places::nearest(l, p);
    })
    .expect("sets up");
    for (k, p) in places.iter().enumerate() {
        put_tabs(&mut d, k % 2, id, &[c.eval(p.0, p.1).expect("a point")]);
    }
    (d, id, places, start)
}

/// The tabs of the shape, in the order [`ready`] made them.
fn tabs_in_turn(d: &Document, id: ObjectId) -> Vec<Pt> {
    let (a, b) = (tab_places(d, 0, id), tab_places(d, 1, id));
    (0..a.len() + b.len())
        .map(|k| if k % 2 == 0 { a[k / 2] } else { b[k / 2] })
        .collect()
}

fn apart(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Each segment as its ends and itself, both ways round: the same part of an outline, whatever its number.
fn parts(c: &Contour) -> Vec<(Pt, Seg)> {
    [c.clone(), c.reversed().0]
        .iter()
        .flat_map(|c| (0..c.segs.len()).map(|k| (c.seg_from(k), c.segs[k])))
        .collect()
}

/// The point `t` along segment `k` by its parameter on `old` is, by share of the length, on the same segment of `new`.
fn same_share(old: &Contour, new: &Contour, (k, t): Place) -> Pt {
    const STEPS: usize = 4000;
    let walk = |c: &Contour| -> Vec<(f64, Pt)> {
        let mut long = 0.0;
        let mut last = c.eval(k, 0.0).expect("a point");
        let at = (0..=STEPS).map(|i| c.eval(k, i as f64 / STEPS as f64).expect("a point"));
        at.map(|p| {
            long += apart(last, p);
            last = p;
            (long, p)
        })
        .collect()
    };
    let (was, now) = (walk(old), walk(new));
    let share = was[(t * STEPS as f64).round() as usize].0 / was[STEPS].0;
    let i = now.partition_point(|(s, _)| *s < share * now[STEPS].0);
    now[i.min(STEPS)].1
}

/// Where the place `p` of `old` belongs on `new`: where it was on a segment that is still there, the same share of the length of its
/// segment when the segments are the same ones. Between others only where it was says it, while the outline still goes there.
fn belongs(old: &Contour, new: &Contour, p: Place) -> Option<Pt> {
    let was = old.eval(p.0, p.1).expect("a point");
    if parts(new).contains(&(old.seg_from(p.0), old.segs[p.0])) {
        return Some(was);
    }
    if old.closed == new.closed && old.segs.len() == new.segs.len() {
        return Some(same_share(old, new, p));
    }
    let on = new.nearest(was).expect("an outline").point;
    (apart(on, was) < 1e-6).then_some(was)
}

/// The edits of a curve that keep it one shape: every command and window path that sets a contour.
type Edit = fn(&mut Document, ObjectId, &mut Rng) -> bool;
const EDITS: &[(&str, Edit)] = &[
    ("node drag", |d, id, r| {
        let (c, n) = (contour(d, id), BTreeSet::from([r.below(5), r.below(5)]));
        let to = [r.within(-9.0, 9.0), r.within(-9.0, 9.0)];
        drag(d, id, |t| {
            c.with_nodes_moved(&n, [to[0] * t, to[1] * t]).ok()
        })
    }),
    ("handle drag", |d, id, r| {
        let c = contour(d, id);
        let k = c.segs.iter().position(|s| matches!(s, Seg::Cubic { .. }));
        let k = k.expect("a curve");
        let (p, to) = (
            c.seg_from(k),
            [r.within(-15.0, 15.0), r.within(-15.0, 15.0)],
        );
        let alone = r.below(2) == 0;
        drag(d, id, |t| {
            let q = [p[0] + 2.0 + to[0] * t, p[1] + 2.0 + to[1] * t];
            match alone {
                true => c.with_handle(k, Handle::Start, q).ok(),
                false => c.with_handle_smooth(k, Handle::Start, q).ok(),
            }
        })
    }),
    ("handle drag alone", |d, id, r| {
        let c = contour(d, id);
        let k = c.segs.iter().position(|s| matches!(s, Seg::Cubic { .. }));
        let (k, to) = (k.expect("a curve"), [r.within(-15.0, 15.0), 9.0]);
        let (_, Some((_, p))) = c.handles_at(k) else {
            return false;
        };
        drag(d, id, |t| {
            let q = [p[0] + to[0] * t, p[1] + to[1] * t];
            c.with_handle_alone(k, Handle::Start, q).ok()
        })
    }),
    ("handles pulled out", |d, id, r| {
        let c = contour(d, id);
        let n = (0..c.node_count()).find(|&n| c.is_bare(n));
        let n = n.expect("a node between a line and an arc");
        let (p, to) = (
            c.node(n).expect("it"),
            [r.within(5.0, 15.0), r.within(-9.0, 9.0)],
        );
        let h = c.handle_towards(n, to);
        drag(d, id, |t| {
            let q = [p[0] + to[0] * t, p[1] + to[1] * t];
            c.with_handles_pulled(n, h, q).ok()
        })
    }),
    ("bend", |d, id, r| {
        let (c, k, at) = (contour(d, id), r.below(5), r.within(0.1, 0.9));
        let to = [r.within(-9.0, 9.0), r.within(-9.0, 9.0)];
        drag(d, id, |t| {
            c.with_seg_bent(k, at, [to[0] * t, to[1] * t]).ok()
        })
    }),
    ("typed handle", |d, id, r| {
        let c = contour(d, id);
        let k = c.segs.iter().position(|s| matches!(s, Seg::Cubic { .. }));
        let (k, to) = (
            k.expect("a curve"),
            [r.within(2.0, 20.0), r.within(-180.0, 180.0)],
        );
        [(Some(to[0]), None), (None, Some(to[1]))]
            .iter()
            .all(|(l, a)| {
                let c = contour(d, id).with_handle_polar(k, Handle::End, *l, *a);
                c.is_ok_and(|c| curves::set_contour(d, id, c, true).is_ok())
            })
    }),
    ("typed coordinates", |d, id, r| {
        let (c, n) = (contour(d, id), r.below(5));
        let p = c.node(n).expect("a node");
        (1..4).any(|k| {
            let c = contour(d, id).with_node(n, [p[0] + k as f64, p[1] - k as f64]);
            c.is_ok_and(|c| curves::set_contour(d, id, c, true).is_ok())
        })
    }),
    ("arc radius", |d, id, _| {
        let c = contour(d, id);
        let k = (c.segs.iter().position(|s| matches!(s, Seg::Arc { .. }))).expect("an arc");
        let to = c.arc_radius(k).expect("a radius") * 1.3;
        let c = c.with_arc_radius(k, to);
        c.is_ok_and(|c| curves::set_contour(d, id, c, true).is_ok())
    }),
    ("arrow keys", |d, id, r| {
        let c = contour(d, id).with_nodes_moved(&BTreeSet::from([r.below(5)]), [0.5, 5.0]);
        c.is_ok_and(|c| curves::set_contour(d, id, c, false).is_ok())
    }),
    ("node insertion", |d, id, r| {
        let c = contour(d, id);
        let c = c.split(r.below(c.segs.len()), r.within(0.2, 0.8));
        c.is_ok_and(|(c, _)| curves::set_contour(d, id, c, false).is_ok())
    }),
    ("smooth nodes", |d, id, _| {
        curves::set_node_types(d, id, &BTreeSet::from_iter(0..5), NodeType::Smooth).is_ok()
    }),
    ("symmetric nodes", |d, id, _| {
        curves::set_node_types(d, id, &BTreeSet::from_iter(0..5), NodeType::Symmetric).is_ok()
    }),
    ("to lines", |d, id, r| kinds(d, id, r, SegType::Line)),
    ("to arcs", |d, id, r| kinds(d, id, r, SegType::Arc)),
    ("to curves", |d, id, r| kinds(d, id, r, SegType::Cubic)),
    ("reverse", |d, id, _| {
        curves::reverse_curves(d, &Selection::from([id])).is_ok()
    }),
    ("delete with a refit", |d, id, r| {
        curves::delete_nodes(d, id, &BTreeSet::from([r.below(5)]), true).is_ok()
    }),
    ("delete", |d, id, r| {
        curves::delete_nodes(d, id, &BTreeSet::from([r.below(5)]), false).is_ok()
    }),
    ("delete key", |d, id, r| {
        let c = contour(d, id).without_nodes(&BTreeSet::from([r.below(5)]));
        c.is_ok_and(|c| curves::set_contour(d, id, c, false).is_ok())
    }),
    ("open", |d, id, _| {
        let c = contour(d, id).with_closed(false);
        c.is_ok_and(|c| curves::set_contour(d, id, c, false).is_ok())
    }),
];

fn kinds(d: &mut Document, id: ObjectId, r: &mut Rng, k: SegType) -> bool {
    curves::set_seg_kinds(d, id, &BTreeSet::from([r.below(5)]), k).is_ok()
}

/// A drag of 40 frames that goes out past its end, back to where it began, and out to its end. `at` makes the contour for a part
/// of the way; a frame without one is skipped, as the window does.
fn drag(d: &mut Document, id: ObjectId, at: impl Fn(f64) -> Option<Contour>) -> bool {
    let ways = (0..10).map(|k| k as f64 / 5.0);
    let back = (0..10).map(|k| 2.0 - k as f64 / 5.0);
    let out = (0..=20).map(|k| k as f64 / 20.0);
    let mut last = false;
    for t in ways.chain(back).chain(out) {
        last = at(t).is_some_and(|c| curves::set_contour(d, id, c, true).is_ok());
    }
    last
}

#[test]
fn every_edit_of_a_curve_leaves_its_tabs_and_start_at_their_places_on_the_outline() {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut moved_box = BTreeSet::new();
    for (name, edit) in EDITS {
        let mut done = 0;
        for round in 0..25 {
            let c = ring(&mut r);
            let (mut d, id, places, start) = ready(&c, &mut r);
            let before = d.data().clone();
            let steps = d.history().undo_len();
            if !edit(&mut d, id, &mut r) {
                continue;
            }
            d.end_continuous();
            let new = contour(&d, id);
            if new == c {
                continue;
            }
            done += 1;
            let said = format!("{name}, round {round}");
            assert_eq!(d.history().undo_len(), steps + 1, "{said}: one step");
            if shapes::bbox(shape(&d, id)) != shapes::bbox(&before.loops[3]) {
                moved_box.insert(*name);
            }
            let tabs = tabs_in_turn(&d, id);
            assert_eq!(tabs.len(), places.len(), "{said}");
            for (p, q) in places.iter().zip(&tabs) {
                let to = belongs(&c, &new, *p)
                    .unwrap_or_else(|| new.nearest(*q).expect("an outline").point);
                assert!(
                    apart(to, *q) < 0.03,
                    "{said}: tab {p:?} at {q:?}, not {to:?}"
                );
            }
            let l = shape(&d, id);
            if new.closed {
                let at = shapes::places::start_point(l).expect("the start stays chosen");
                let to = belongs(&c, &new, start)
                    .unwrap_or_else(|| new.nearest(at).expect("an outline").point);
                assert!(apart(to, at) < 0.03, "{said}: start at {at:?}, not {to:?}");
            } else {
                assert_eq!(l.start, None, "{said}: an open curve has no start");
            }
            // the tabs on the other shape are where they were
            assert_eq!(tab_places(&d, 0, ObjectId::from_wire(1)), [[25.0, 10.0]]);
            let after = d.data().clone();
            d.undo(Scope::All).expect("undo");
            assert_eq!(
                (&d.data().loops, &d.data().ops),
                (&before.loops, &before.ops)
            );
            d.redo(Scope::All).expect("redo");
            assert_eq!((&d.data().loops, &d.data().ops), (&after.loops, &after.ops));
        }
        assert!(done >= 5, "{name} was done {done} times");
    }
    // tabs were stored by the box once: every edit but this one changes it here
    let fixed: Vec<_> = (EDITS.iter().map(|e| e.0))
        .filter(|n| !moved_box.contains(n))
        .collect();
    assert_eq!(fixed, ["open"]);
}

#[test]
fn a_smooth_node_that_makes_the_box_larger_moves_no_tab() {
    let c = Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 20.0])
        .cubic([10.0, 24.0], [10.0, 28.0], [0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .expect("closes");
    let mut d = doc();
    let id = cut(&mut d, c);
    let at = [[40.0, 15.0], [0.0, 10.0], [20.0, 0.0]];
    put_tabs(&mut d, 0, id, &at);
    let nodes = BTreeSet::from([2]);
    curves::set_node_types(&mut d, id, &nodes, NodeType::Smooth).expect("sets");
    let tabs = tab_places(&d, 0, id);
    assert_eq!(tabs.len(), at.len());
    for (p, q) in at.iter().zip(tabs) {
        assert!(apart(*p, q) < 1e-9, "{p:?} went to {q:?}");
    }
}

#[test]
fn a_drag_through_another_part_of_the_outline_leaves_the_tab_on_its_own() {
    // the corner at (40, 20) goes down onto the bottom line, where two parts of the outline are one, and up again
    let c = Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 20.0])
        .line([0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .expect("closes");
    let mut d = doc();
    let id = cut(&mut d, c.clone());
    put_tabs(&mut d, 0, id, &[[40.0, 10.0]]);
    let node = BTreeSet::from([2]);
    for y in [-15.0, -20.0, -21.0, -20.0, -10.0, 0.0] {
        let c = c.with_nodes_moved(&node, [if y < -19.0 { -30.0 } else { 0.0 }, y]);
        if let Ok(c) = c {
            curves::set_contour(&mut d, id, c, true).expect("sets");
        }
    }
    let to = c.with_nodes_moved(&node, [10.0, 10.0]).expect("moves");
    curves::set_contour(&mut d, id, to, true).expect("sets");
    assert!(apart(tab_places(&d, 0, id)[0], [45.0, 15.0]) < 1e-9);
    // Esc puts the tab back with the curve
    d.cancel_continuous();
    assert!(apart(tab_places(&d, 0, id)[0], [40.0, 10.0]) < 1e-9);
}

#[test]
fn a_tab_or_start_moved_in_the_same_gesture_is_not_put_back_by_the_next_frame() {
    let mut r = Rng(77);
    let c = ring(&mut r);
    let (mut d, id, _, _) = ready(&c, &mut r);
    let node = BTreeSet::from([1]);
    let next = |k: f64| c.with_nodes_moved(&node, [k, k]).expect("moves");
    curves::set_contour(&mut d, id, next(1.0), true).expect("sets");
    let now = contour(&d, id);
    let to = now.eval(3, 0.5).expect("a point");
    crate::commands::run_continuous(&mut d, None, |d| {
        let t = shapes::tab_anchor(&d.loops, id, to).expect("anchors");
        *d.ops[1]
            .p
            .tab_pts
            .iter_mut()
            .flatten()
            .last()
            .expect("a tab") = t;
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
        l.start = shapes::places::nearest(l, to);
    })
    .expect("moves the tab");
    curves::set_contour(&mut d, id, next(2.0), true).expect("sets");
    assert!(apart(*tab_places(&d, 1, id).last().expect("a tab"), to) < 0.006);
    let l = shape(&d, id);
    let start = shapes::places::start_point(l).expect("a point");
    assert!(apart(start, to) < 0.02);
}

/// Every manual tab of the operation at `k` on the shapes that are not in [`doc`].
fn all_tabs(d: &Document, k: usize) -> Vec<Pt> {
    let made = d.data().loops.iter().filter(|l| l.id.get() > 12);
    made.flat_map(|l| tab_places(d, k, l.id)).collect()
}

fn same_places(mut a: Vec<Pt>, mut b: Vec<Pt>, tol: f64) -> bool {
    let by = |p: &Pt, q: &Pt| (p[0], p[1]).partial_cmp(&(q[0], q[1])).expect("numbers");
    a.sort_by(by);
    b.sort_by(by);
    a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| apart(*p, *q) < tol)
}

fn cut(d: &mut Document, c: Contour) -> ObjectId {
    let id = curves::add_contour(d, c).expect("adds").value;
    edit_shapes(d, None, &Selection::from([id]), false, |l| {
        l.ops = vec![op1()]
    })
    .expect("cut");
    id
}

#[test]
fn a_joined_or_extended_path_has_the_tabs_of_all_its_pieces_at_their_places() {
    // three pieces of a ring, the middle one a polyline in the second round: Join paths makes a curve, then a polyline
    for polyline in [false, true] {
        let mut d = doc();
        let a = Contour::new([200.0, 200.0]).line([240.0, 200.0]);
        let b = Contour::new([240.0, 200.0]).cubic([260.0, 215.0], [260.0, 235.0], [240.0, 240.0]);
        let c = Contour::new([200.0, 200.0]).cubic([190.0, 215.0], [190.0, 235.0], [240.0, 240.0]);
        let ids = [a, b, c].map(|c| cut(&mut d, c));
        if polyline {
            curves::convert_to_polylines(&mut d, &Selection::from([ids[1]])).expect("converts");
        }
        let on = |d: &Document, k: usize, t| {
            let l = shape(d, ids[k]);
            let (p, _, _) = shapes::nearest_on_loop(l, t).expect("an outline");
            p
        };
        let at: Vec<Pt> = vec![
            on(&d, 0, [215.0, 200.0]),
            on(&d, 1, [255.0, 220.0]),
            on(&d, 2, [195.0, 220.0]),
        ];
        for (id, p) in ids.iter().zip(&at) {
            put_tabs(&mut d, 0, *id, &[*p]);
        }
        d.set_selection(ids.into_iter().collect());
        join::join_paths(&mut d).expect("joins");
        let left: Vec<_> = (ids
            .iter()
            .filter(|id| d.data().loops.iter().any(|l| l.id == **id)))
        .collect();
        assert_eq!(left.len(), 1);
        let l = shape(&d, *left[0]);
        assert!(l.closed() && l.is_native() != polyline);
        assert!(
            same_places(all_tabs(&d, 0), at, 0.01),
            "{:?}",
            all_tabs(&d, 0)
        );
    }
    // Extend, of a curve's line end and of its curved end, up to a line across
    for (to_the_end, tab, now) in [(true, 215.0, 237.5), (false, 205.0, 190.0)] {
        let tab = [tab, 200.0];
        let mut d = doc();
        let c = Contour::new([200.0, 200.0]).line([220.0, 200.0]);
        let id = cut(&mut d, c);
        let x = if to_the_end { 250.0 } else { 180.0 };
        cut(&mut d, Contour::new([x, 190.0]).line([x, 215.0]));
        put_tabs(&mut d, 0, id, &[tab]);
        let l = shape(&d, id).clone();
        let k = d
            .data()
            .loops
            .iter()
            .position(|l| l.id == id)
            .expect("there");
        let near = [if to_the_end { 219.0 } else { 201.0 }, 200.0];
        let plan = plan_extend(&d.data().loops, k, near).expect("reaches the line");
        crate::commands::trim::extend(&mut d, id, extended_shape(&l, &plan)).expect("extends");
        assert_ne!(shapes::bbox(shape(&d, id)), shapes::bbox(&l));
        // it stays at its share of the side, which is longer now
        assert!(apart(tab_places(&d, 0, id)[0], [now, 200.0]) < 1e-6);
    }
}

#[test]
fn a_trimmed_curve_keeps_the_tabs_of_the_pieces_that_stay() {
    let mut d = doc();
    let c = Contour::new([200.0, 200.0]).cubic([220.0, 210.0], [260.0, 190.0], [300.0, 200.0]);
    let id = cut(&mut d, c.clone());
    for x in [230.0, 260.0] {
        cut(&mut d, Contour::new([x, 180.0]).line([x, 220.0]));
    }
    let on = |t| c.eval(0, t).expect("a point");
    put_tabs(&mut d, 0, id, &[on(0.1), on(0.55), on(0.9)]);
    let k = d
        .data()
        .loops
        .iter()
        .position(|l| l.id == id)
        .expect("there");
    let plan = plan_trim(&d.data().loops, k, on(0.55)).expect("cuts");
    let pieces = trimmed_shapes(shape(&d, id), &plan);
    assert_eq!(pieces.len(), 2);
    crate::commands::trim::trim(&mut d, id, pieces).expect("trims");
    let left = all_tabs(&d, 0);
    assert!(
        same_places(left.clone(), vec![on(0.1), on(0.9)], 0.01),
        "{left:?}"
    );
}

#[test]
fn a_polyline_made_of_a_curve_keeps_its_tabs_and_start() {
    let mut r = Rng(5);
    for _ in 0..10 {
        let c = ring(&mut r);
        let (mut d, id, places, start) = ready(&c, &mut r);
        let sel = Selection::from([id]);
        curves::convert_to_polylines(&mut d, &sel).expect("converts");
        // and with points taken out: the outline and its box change by no more than that
        let mut l = shape(&d, id).clone();
        let (before, after) = shapes::simplify(&mut l, 0.05);
        assert!(after < before);
        drawing::replace_shape(&mut d, l).expect("replaces");
        let tabs = tabs_in_turn(&d, id);
        assert_eq!(tabs.len(), places.len());
        for (p, q) in places.iter().zip(tabs) {
            assert!(apart(c.eval(p.0, p.1).expect("a point"), q) < 0.12);
        }
        let l = shape(&d, id);
        let at = shapes::places::start_point(l).expect("a point");
        assert!(apart(at, c.eval(start.0, start.1).expect("a point")) < 0.12);
    }
}

#[test]
fn rounding_the_corners_of_a_curve_moves_no_tab_and_no_start() {
    let c = Contour::new([200.0, 200.0])
        .line([300.0, 200.0])
        .line([250.0, 260.0])
        .line([200.0, 200.0])
        .close()
        .expect("closes");
    let mut d = doc();
    let id = cut(&mut d, c);
    let (tab, start) = ([275.0, 230.0], [225.0, 230.0]);
    put_tabs(&mut d, 0, id, &[tab]);
    edit_shapes(&mut d, None, &Selection::from([id]), false, |l| {
        l.start = shapes::places::nearest(l, start);
    })
    .expect("start");
    d.set_selection(Selection::from([id]));
    let values = crate::settings::Values::defaults(corners::DESCRIPTOR.fields);
    let plan = corners::CORNERS_TOOL
        .plan(&ToolContext::of(&d), &values)
        .expect("plans");
    crate::commands::tools::commit(&mut d, &plan).expect("rounds");
    let l = shape(&d, id);
    let b = shapes::bbox(l).expect("a box");
    assert!(b[3] < 259.0 && b[0] > 200.5, "the corners are round: {b:?}");
    assert!(apart(tab_places(&d, 0, id)[0], tab) < 0.002);
    let at = shapes::places::start_point(l).expect("a point");
    assert!(apart(at, start) < 0.002, "{at:?}");
}

/// The manual tabs the groups hold, on the drawing (an instance here is moved, not turned).
fn tabs_in_groups(d: &Document) -> Vec<Pt> {
    let d = d.data();
    let of = |i: &PartInstance| {
        let part = d.parts.iter().find(|p| p.id == i.part).expect("a part");
        let at = |t: &crate::model::PartTabPt| {
            let l = part.loops.iter().find(|l| l.id == t.s).expect("its shape");
            let (p, _) = shapes::places::point_at(l, &t.place).expect("a place");
            [i.x + p[0], i.y + p[1]]
        };
        part.tabs.iter().map(at).collect::<Vec<_>>()
    };
    d.instances.iter().flat_map(of).collect()
}

#[test]
fn curves_in_a_group_keep_their_tabs_too() {
    let mut r = Rng(11);
    let c = ring(&mut r);
    let (mut d, id, places, _) = ready(&c, &mut r);
    // beside it two halves of an outline, and a line on its own
    let half = Contour::new([200.0, 60.0]).line([240.0, 60.0]);
    let bow = Contour::new([240.0, 60.0]).cubic([260.0, 90.0], [190.0, 90.0], [200.0, 60.0]);
    let (half, bow) = (cut(&mut d, half), cut(&mut d, bow.clone()));
    let line = cut(&mut d, Contour::new([300.0, 60.0]).line([340.0, 60.0]));
    let top = contour(&d, bow).eval(0, 0.5).expect("a point");
    let mut was: Vec<Pt> = vec![[210.0, 60.0], top, [310.0, 60.0]];
    for (id, p) in [half, bow, line].iter().zip(&was) {
        put_tabs(&mut d, 0, *id, &[*p]);
    }
    was.extend(places.iter().map(|p| c.eval(p.0, p.1).expect("a point")));
    let all = Selection::from([id, half, bow, line]);
    assert!(groups::group(&mut d, &all).expect("groups").changed.any());
    let sel = d.selection().clone();
    let stay = |d: &Document, was: &[Pt]| same_places(tabs_in_groups(d), was.to_vec(), 0.02);
    assert!(stay(&d, &was));
    curves::reverse_curves(&mut d, &sel).expect("reverses");
    assert!(stay(&d, &was));
    let longer = crate::commands::trim::from_group(&d, line);
    let mut longer = longer.expect("in a group").expect("may change");
    let to = longer
        .native()
        .expect("a curve")
        .contour()
        .with_node(0, [380.0, 60.0]);
    longer.set_native(to.expect("a node"), None).expect("sets");
    was[2] = [320.0, 60.0];
    crate::commands::trim::extend(&mut d, line, longer).expect("extends");
    assert!(stay(&d, &was), "{:?}", tabs_in_groups(&d));
    d.set_selection(sel.clone());
    let shapes = |d: &Document| d.data().parts.iter().map(|p| p.loops.len()).sum::<usize>();
    let before = shapes(&d);
    join::join_paths(&mut d).expect("joins");
    assert_eq!(shapes(&d), before - 1);
    assert!(stay(&d, &was), "{:?}", tabs_in_groups(&d));
    curves::convert_to_polylines(&mut d, &sel).expect("converts");
    assert!(stay(&d, &was));
}

#[test]
fn an_opened_outline_has_no_start_and_one_closed_again_gets_none() {
    let mut r = Rng(3);
    let c = ring(&mut r);
    let (mut d, id, _, _) = ready(&c, &mut r);
    assert!(shape(&d, id).start.is_some());
    for closed in [false, true] {
        let c = c.with_closed(closed).expect("opens and closes");
        curves::set_contour(&mut d, id, c, false).expect("sets");
        assert_eq!(shape(&d, id).closed(), closed);
        assert_eq!(shape(&d, id).start, None);
    }
}
