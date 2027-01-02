//! Manual tabs and the chosen start of a shape that an offset takes the place of: each goes to the point beside where it was, and with a
//! message when that part is gone (contract 7 of `docs/plans/all-curves.md`).
use super::group_commands::{done, one};
use patiocnc_core::commands::{add_shapes, groups, modify};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{LoopData, Operation, TabPt};
use patiocnc_core::shapes::{self, places};

type P = [f64; 2];

fn op() -> OperationId {
    OperationId::from_wire(1).expect("an operation")
}

/// A document with `l` cut by the first operation, with its start and manual tabs at the points nearest to these.
fn document(mut l: LoopData, start: P, at: &[P]) -> (Document, ObjectId) {
    let mut f = shapes::blank_project();
    let id = ObjectId::from_wire(1);
    l.id = id;
    l.name = "Plate".into();
    l.set_operation(Some(op()));
    l.start = places::nearest(&l, start);
    let tab = |p: &P| TabPt {
        s: id,
        place: places::nearest(&l, *p).expect("an outline"),
    };
    let mut p = shapes::default_op_params(&f.data.tools[0].id);
    (p.tabs, p.tab_pts) = (true, Some(at.iter().map(tab).collect()));
    let name = String::new();
    f.data.ops.push(Operation { id: op(), name, p });
    f.data.oid = 1;
    f.data.loops = vec![l];
    let doc = Document::new(f, String::new());
    (doc, id)
}

fn polygon(p: &[P]) -> LoopData {
    shapes::new_poly(p, true, None).expect("a polygon")
}

fn close(a: P, b: P) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01
}

/// Where the tabs are, by shape.
fn tabs_at(d: &Document) -> Vec<(ObjectId, P)> {
    let tabs = d.data().ops[0].p.tab_pts.iter().flatten();
    let at = tabs.map(|t| {
        let l = d
            .data()
            .loops
            .iter()
            .find(|l| l.id == t.s)
            .expect("its shape");
        (t.s, places::point_at(l, &t.place).expect("on it").0)
    });
    at.collect()
}

fn start(d: &Document, id: ObjectId) -> Option<P> {
    let l = d.data().loops.iter().find(|l| l.id == id)?;
    places::start_point(l)
}

#[test]
fn tabs_and_the_start_go_to_the_point_beside_them() {
    let rect = || polygon(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]]);
    let turned = polygon(&[[0.0, 40.0], [60.0, 40.0], [60.0, 0.0], [0.0, 0.0]]);
    let mut curve = rect();
    curve.lift_native().expect("lines");
    for l in [rect(), turned, curve] {
        for by in [3.0, -3.0] {
            let at = [[20.0, 0.0], [60.0, 10.0], [50.0, 40.0], [0.0, 30.0]];
            let (mut d, id) = document(l.clone(), [60.0, 35.0], &at);
            let sel = [id].into_iter().collect();
            modify::offset(&mut d, &sel, by, false).expect("an offset");
            assert_eq!(d.data().loops.len(), 1);
            let now = &d.data().loops[0];
            assert!(now.is_native() && now.id == id && now.ops == [op()]);
            assert_eq!(now.name, "Plate");
            let want = [
                [20.0, -by],
                [60.0 + by, 10.0],
                [50.0, 40.0 + by],
                [-by, 30.0],
            ];
            let tabs = tabs_at(&d);
            assert_eq!(tabs.len(), 4);
            assert!(
                tabs.iter().zip(want).all(|(t, w)| close(t.1, w)),
                "{by}: {tabs:?}"
            );
            let s = start(&d, id).expect("a start");
            assert!(close(s, [60.0 + by, 35.0]), "{by}: {s:?}");
            assert_eq!(d.take_follow_note(), None);
            d.undo(Scope::All).expect("undo");
            assert_eq!(tabs_at(&d).len(), 4);
        }
    }
}

#[test]
fn a_tab_near_a_corner_goes_to_the_end_of_its_side() {
    let l = polygon(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]]);
    let (mut d, id) = document(l, [30.0, 0.0], &[[1.0, 0.0]]);
    modify::offset(&mut d, &[id].into_iter().collect(), -3.0, false).expect("an offset");
    let tabs = tabs_at(&d);
    assert!(close(tabs[0].1, [3.0, 3.0]), "{tabs:?}");
    assert_eq!(d.take_follow_note(), None);
}

/// Two plates joined by a narrow neck come apart: each has the tabs of its sides, the one with the start keeps the id, and what was on
/// the neck is gone with a word.
#[test]
fn the_pieces_have_what_was_on_their_sides() {
    let l = polygon(&[
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 8.0],
        [60.0, 8.0],
        [60.0, 0.0],
        [90.0, 0.0],
        [90.0, 20.0],
        [60.0, 20.0],
        [60.0, 12.0],
        [20.0, 12.0],
        [20.0, 20.0],
        [0.0, 20.0],
    ]);
    let at = [[10.0, 0.0], [90.0, 10.0], [40.0, 8.0]];
    let (mut d, id) = document(l, [0.0, 10.0], &at);
    modify::offset(&mut d, &[id].into_iter().collect(), -3.0, false).expect("an offset");
    assert_eq!(d.data().loops.len(), 2);
    assert!(d.data().loops.iter().all(|l| l.ops == [op()]));
    assert!(close(start(&d, id).expect("its start"), [3.0, 10.0]));
    let tabs = tabs_at(&d);
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    assert!(tabs.iter().any(|t| t.0 == id && close(t.1, [10.0, 3.0])));
    assert!(tabs.iter().any(|t| t.0 != id && close(t.1, [87.0, 10.0])));
    let said = d.take_follow_note().expect("a word");
    assert!(said.contains("1 holding tab went"), "{said}");
}

/// One outline is left, and the side a tab was on is not on it: the tab goes to the nearest of what is, with a word.
#[test]
fn a_tab_on_a_side_that_is_gone_moves_with_a_word() {
    // a plate with a narrow tongue 30 mm long
    let l = polygon(&[
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 18.0],
        [70.0, 18.0],
        [70.0, 22.0],
        [40.0, 22.0],
        [40.0, 40.0],
        [0.0, 40.0],
    ]);
    let (mut d, id) = document(l, [0.0, 10.0], &[[70.0, 20.0]]);
    modify::offset(&mut d, &[id].into_iter().collect(), -3.0, false).expect("an offset");
    assert_eq!(d.data().loops.len(), 1);
    let tabs = tabs_at(&d);
    assert!((tabs[0].1[0] - 37.0).abs() < 0.01, "{tabs:?}");
    let said = d.take_follow_note().expect("a word");
    assert!(said.contains("moved along its outline"), "{said}");
}

/// A polygon that crosses itself comes apart; a tab on a spike of it that is gone is told.
#[test]
fn a_tab_on_a_lost_spike_is_told() {
    let l = polygon(&[
        [129.477, 55.148],
        [112.462, 54.021],
        [102.52, 82.356],
        [97.874, 64.81],
        [131.423, 84.775],
        [116.549, 92.01],
        [138.185, 69.959],
    ]);
    let (mut d, id) = document(l, [112.0, 54.0], &[[98.04976, 65.47378]]);
    modify::offset(&mut d, &[id].into_iter().collect(), -2.012, false).expect("an offset");
    assert_eq!((d.data().loops.len(), tabs_at(&d).len()), (3, 0));
    let said = d.take_follow_note().expect("a word");
    assert!(said.contains("1 holding tab went"), "{said}");
}

/// The same when a group is offset in the same step.
#[test]
fn a_tab_that_is_gone_is_told_beside_a_group() {
    let rect = |x: f64| polygon(&[[x, 0.0], [x + 30.0, 0.0], [x + 30.0, 20.0], [x, 20.0]]);
    let tongue = polygon(&[
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 8.0],
        [40.0, 8.0],
        [40.0, 0.0],
        [60.0, 0.0],
        [60.0, 20.0],
        [40.0, 20.0],
        [40.0, 12.0],
        [20.0, 12.0],
        [20.0, 20.0],
        [0.0, 20.0],
    ]);
    let (mut d, id) = document(tongue, [0.0, 10.0], &[[30.0, 8.0]]);
    let other = add_shapes(&mut d, None, vec![rect(100.0)])
        .expect("another")
        .value;
    let g = one(&done(groups::group(
        &mut d,
        &other.iter().copied().collect(),
    )));
    let sel = [id, g].into_iter().collect();
    modify::offset(&mut d, &sel, -3.0, false).expect("an offset");
    let said = d.take_follow_note().expect("a word");
    assert!(said.contains("1 holding tab went"), "{said}");
}
