//! The drags of Edit points that change a curve (curves everywhere AC4a), each driven as a user would and each the same way:
//! what is drawn is what is kept, one step, undo, redo, Esc, an undo half way, a locked shape.
use super::*;
use crate::app::actions::ActionId;
use patiocnc_core::curve::{Contour, Handle, NodeType, Seg};
use patiocnc_core::model::LoopData;
use patiocnc_core::shapes;
use std::collections::BTreeSet;

const NONE: Modifiers = Modifiers::NONE;

/// Closed: a line along the bottom, a half circle up the right, a curve along the top, which is smooth at node 3 in the middle of
/// it, and a line down the left. Nodes: 0 (20, 20), 1 (80, 20), 2 (80, 60), 3 (50, 75), 4 (20, 60).
fn shape() -> Contour {
    Contour::new([20.0, 20.0])
        .line([80.0, 20.0])
        .arc([80.0, 60.0], 1.0)
        .cubic([80.0, 70.0], [65.0, 75.0], [50.0, 75.0])
        .cubic([40.0, 75.0], [20.0, 70.0], [20.0, 60.0])
        .line([20.0, 20.0])
        .close()
        .expect("closes")
}

fn set(v: &[usize]) -> BTreeSet<usize> {
    v.iter().copied().collect()
}

fn cubics(c: &Contour) -> usize {
    let cubic = |s: &&Seg| matches!(s, Seg::Cubic { .. });
    c.segs.iter().filter(cubic).count()
}

#[derive(Clone, Copy)]
struct Gesture {
    name: &'static str,
    /// The node selected first.
    select: Option<usize>,
    from: [f64; 2],
    to: [f64; 2],
    keys: Modifiers,
    makes: fn(&Contour) -> Contour,
}

fn gestures() -> Vec<Gesture> {
    let g = |name, select, from, to, keys, makes| Gesture {
        name,
        select,
        from,
        to,
        keys,
        makes,
    };
    vec![
        g("a handle", Some(3), [40.0, 75.0], [44.0, 81.0], NONE, |c| {
            c.with_handle_smooth(3, Handle::Start, [44.0, 81.0])
                .expect("moves")
        }),
        g(
            "a handle alone",
            Some(3),
            [40.0, 75.0],
            [44.0, 81.0],
            Modifiers::ALT,
            |c| {
                let c = c.with_handle_alone(3, Handle::Start, [44.0, 81.0]);
                let c = c.expect("moves");
                assert_eq!(c.handles_at(3).0, Some((2, [65.0, 75.0])));
                assert_eq!(c.node_type(3), Some(NodeType::Corner));
                c
            },
        ),
        g(
            "handles pulled out",
            None,
            [20.0, 20.0],
            [32.0, 14.0],
            Modifiers::SHIFT,
            |c| {
                let c = c.with_handles_pulled(0, Handle::Start, [32.0, 14.0]);
                let c = c.expect("pulls");
                assert_eq!(c.handles_at(0).0, Some((4, [8.0, 26.0])));
                assert_eq!(c.node_type(0), Some(NodeType::Symmetric));
                c
            },
        ),
        g("a line", None, [50.0, 20.0], [53.0, 12.0], NONE, |c| {
            let c = c.with_seg_bent(0, 0.5, [3.0, -8.0]).expect("bends");
            assert!(matches!(c.segs[0], Seg::Cubic { .. }));
            let p = c.eval(0, 0.5).expect("a point");
            assert!((p[0] - 53.0).hypot(p[1] - 12.0) < 1e-9);
            c
        }),
        g("an arc", None, [100.0, 40.0], [90.0, 40.0], NONE, |c| {
            let c = c.with_seg_bent(1, 0.5, [-10.0, 0.0]).expect("bends");
            assert!((c.arc_radius(1).expect("an arc") - 25.0).abs() < 1e-9);
            c
        }),
        g("a node", None, [80.0, 20.0], [70.0, 25.0], NONE, |c| {
            c.with_nodes_moved(&[1].into(), [-10.0, 5.0])
                .expect("moves")
        }),
    ]
}

fn close(a: &Contour, b: &Contour) -> bool {
    let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-3;
    a.segs.len() == b.segs.len()
        && (0..a.segs.len()).all(|i| {
            [0.0, 0.3, 0.7].iter().all(|t| {
                let (p, q) = (a.eval(i, *t), b.eval(i, *t));
                p.zip(q).is_some_and(|(p, q)| near(p, q))
            })
        })
        && (0..a.node_count()).all(|n| a.node_type(n) == b.node_type(n))
}

impl Gesture {
    fn begin(&self) -> (Rig, patiocnc_core::ids::ObjectId, usize) {
        let (mut r, id) = Rig::curve(shape());
        r.app.canvas.node_sel = self.select.into_iter().collect();
        let steps = r.steps();
        (r, id, steps)
    }
    /// The button down at `from`, the pointer at `to`.
    fn hold(&self, r: &mut Rig) {
        let (a, b) = (at(self.from[0], self.from[1]), at(self.to[0], self.to[1]));
        r.frame(vec![
            Event::PointerMoved(a),
            Event::ModifiersChanged(self.keys),
        ]);
        r.frame(vec![self.button(true)]);
        r.frame(vec![Event::PointerMoved(a + (b - a) * 0.5)]);
        r.frame(vec![Event::PointerMoved(b)]);
    }
    fn button(&self, pressed: bool) -> Event {
        let p = if pressed { self.from } else { self.to };
        Event::PointerButton {
            pos: at(p[0], p[1]),
            button: PointerButton::Primary,
            pressed,
            modifiers: self.keys,
        }
    }
    fn let_go(&self, r: &mut Rig) {
        r.frame(vec![self.button(false)]);
        r.frame(vec![Event::ModifiersChanged(NONE)]);
        r.t += 1.0;
        r.app.doc.end_continuous();
    }
}

#[test]
fn every_drag_shows_what_it_keeps_in_one_step() {
    for g in gestures() {
        let (mut r, id, steps) = g.begin();
        g.hold(&mut r);
        let shown = r.contour(id);
        assert!(close(&shown, &(g.makes)(&shape())), "{}: {shown:?}", g.name);
        assert_eq!(r.app.canvas.node_edit, Some(id));
        g.let_go(&mut r);
        assert_eq!(r.contour(id), shown, "{}", g.name);
        assert_eq!(r.steps(), steps + 1, "{}: one step", g.name);
        r.app.do_undo();
        assert_eq!(r.contour(id), shape(), "{}", g.name);
        r.app.do_redo();
        assert_eq!(r.contour(id), shown, "{}", g.name);
    }
}

#[test]
fn esc_a_tool_key_and_a_drag_back_to_where_it_began_leave_no_step() {
    for g in gestures() {
        for how in ["esc", "tool", "back"] {
            let (mut r, id, steps) = g.begin();
            g.hold(&mut r);
            match how {
                "esc" => r.esc(),
                // a key with Alt or Shift held is another key
                "tool" => {
                    r.frame(vec![Event::ModifiersChanged(NONE)]);
                    r.key(Key::V);
                }
                _ => r.frame(vec![Event::PointerMoved(at(g.from[0], g.from[1]))]),
            }
            let back = Gesture {
                to: if how == "back" { g.from } else { g.to },
                ..g
            };
            back.let_go(&mut r);
            let said = format!("{}, {how}", g.name);
            assert_eq!((r.contour(id), r.steps()), (shape(), steps), "{said}");
            let editing = r.app.canvas.node_edit == Some(id);
            assert_eq!(editing, how != "tool", "{said}");
        }
    }
}

/// An undo in the middle of a drag would have the drag go on on top of it: it waits for the button.
#[test]
fn an_undo_in_the_middle_of_a_drag_does_nothing() {
    for g in gestures() {
        let (mut r, id, steps) = g.begin();
        g.hold(&mut r);
        let shown = r.contour(id);
        r.app.do_undo();
        r.app.do_redo();
        r.app.do_undo_drawing();
        assert_eq!(r.contour(id), shown, "{}", g.name);
        g.let_go(&mut r);
        assert_eq!((r.contour(id), r.steps()), (shown, steps + 1), "{}", g.name);
    }
}

#[test]
fn a_shape_locked_while_its_nodes_are_edited_does_not_change() {
    for g in gestures() {
        let (mut r, id, _) = g.begin();
        r.app.edit(None, |d| d.loops[0].lock = true);
        let steps = r.steps();
        g.hold(&mut r);
        g.let_go(&mut r);
        assert_eq!((r.contour(id), r.steps()), (shape(), steps), "{}", g.name);
        assert!(r.app.ui.error.is_some(), "{}: it says why", g.name);
    }
}

/// What a modifier key does can be done without one: the type buttons and the segment kinds.
#[test]
fn no_gesture_needs_its_key() {
    let (mut r, id) = Rig::curve(shape());
    r.app.canvas.node_sel = set(&[3]);
    r.run(ActionId::CurveCorner);
    r.drag_with(at(40.0, 75.0), at(44.0, 81.0), NONE);
    let want = shape().with_handle_alone(3, Handle::Start, [44.0, 81.0]);
    assert!(close(&r.contour(id), &want.expect("moves")));
    // handles for a node between lines: curves, symmetric, and a drag
    r.app.canvas.node_sel = set(&[0]);
    r.run(ActionId::CurveCubics);
    r.run(ActionId::CurveSymmetric);
    let c = r.contour(id);
    assert_eq!(c.node_type(0), Some(NodeType::Symmetric));
    let (_, Some((_, h))) = c.handles_at(0) else {
        panic!("a handle")
    };
    r.drag_with(at(h[0], h[1]), at(32.0, 14.0), NONE);
    let pulled = shape().with_handles_pulled(0, Handle::Start, [32.0, 14.0]);
    assert_eq!(
        r.contour(id).handles_at(0).0.map(|h| h.1[0].round()),
        pulled
            .expect("pulls")
            .handles_at(0)
            .0
            .map(|h| h.1[0].round())
    );
}

/// Shift pressed after the drag began, or on a node that has handles, holds the node on a line as it always did.
#[test]
fn shift_still_holds_a_node_on_a_line() {
    for (node, from) in [(0, [20.0, 20.0]), (3, [50.0, 75.0])] {
        let (mut r, id) = Rig::curve(shape());
        r.frame(vec![Event::PointerMoved(at(from[0], from[1]))]);
        let g = Gesture {
            from,
            to: [from[0] + 14.0, from[1] + 2.0],
            keys: if node == 0 { NONE } else { Modifiers::SHIFT },
            ..gestures().remove(0)
        };
        g.hold(&mut r);
        r.frame(vec![Event::ModifiersChanged(Modifiers::SHIFT)]);
        r.frame(vec![Event::PointerMoved(at(g.to[0], g.to[1]))]);
        let p = r.contour(id).node(node).expect("a node");
        assert!((p[0] - g.to[0]).abs() < 1e-3 && p[1] == from[1], "{p:?}");
        g.let_go(&mut r);
    }
}

/// Alt can come and go while a handle is dragged, and it does not take the snapping away there: Ctrl does.
#[test]
fn alt_counts_in_each_frame_and_leaves_the_snapping() {
    let (mut r, id) = Rig::curve(shape());
    r.app.canvas.snap.snap_on = true;
    r.app.canvas.snap.snap_mm = 5.0;
    r.app.canvas.node_sel = set(&[3]);
    r.drag_to(at(40.0, 75.0), at(41.0, 84.0));
    let smooth = shape().with_handle_smooth(3, Handle::Start, [40.0, 85.0]);
    assert_eq!(r.contour(id), smooth.expect("moves"));
    r.frame(vec![Event::ModifiersChanged(Modifiers::ALT)]);
    let alone = shape().with_handle_alone(3, Handle::Start, [40.0, 85.0]);
    assert_eq!(r.contour(id), alone.expect("moves"));
    r.frame(vec![Event::ModifiersChanged(Modifiers::CTRL)]);
    let free = r.contour(id).handles_at(3).1.expect("a handle").1;
    assert!((free[0] - 41.0).hypot(free[1] - 84.0) < 1e-3, "{free:?}");
    r.esc();
    assert_eq!(r.contour(id), shape());
}

#[test]
fn a_dragged_node_snaps_to_the_other_nodes_of_its_shape() {
    let (mut r, id) = Rig::curve(shape());
    r.app.canvas.snap.snap_on = true;
    r.app.canvas.snap.osnap_on = true;
    let near = at(21.6, 60.8);
    r.drag_to(at(50.0, 75.0), near);
    // node 4 is beside node 3: nothing to snap to there but the grid
    assert_eq!(r.contour(id).node(3), Some([22.0, 61.0]));
    r.frame(vec![Event::PointerMoved(at(20.6, 21.3))]);
    assert_eq!(r.contour(id).node(3), Some([20.0, 20.0]));
    let hit = r.app.canvas.snap_hit.get().expect("the marker");
    assert_eq!((hit.p, hit.kind), ([20.0, 20.0], crate::osnap::Kind::Node));
    for keys in [Modifiers::ALT, Modifiers::CTRL] {
        r.frame(vec![Event::ModifiersChanged(keys)]);
        let p = r.contour(id).node(3).expect("a node");
        assert!((p[0] - 20.6).hypot(p[1] - 21.3) < 1e-3, "{p:?}");
    }
    r.frame(vec![Event::ModifiersChanged(NONE)]);
    r.app.canvas.snap.osnap_on = false;
    r.frame(vec![Event::PointerMoved(at(20.6, 21.4))]);
    assert_eq!(r.contour(id).node(3), Some([21.0, 21.0]));
    r.esc();
}

/// A click on a segment adds a node and a drag that starts there bends it; a box is still dragged from beside the shape.
#[test]
fn a_click_on_a_segment_still_adds_a_node_and_a_box_still_selects() {
    let (mut r, id) = Rig::curve(shape());
    r.click(at(50.0, 20.0));
    assert_eq!(r.contour(id).node(1), Some([50.0, 20.0]));
    assert_eq!(r.app.canvas.node_sel, set(&[1]));
    r.app.do_undo();
    r.drag_with(at(10.0, 10.0), at(110.0, 65.0), NONE);
    assert_eq!(r.app.canvas.node_sel, set(&[0, 1, 2, 4]));
    assert_eq!(r.contour(id), shape());
    // the bent segment shows its handles while it is bent, and the selection stays
    let shown = |r: &Rig| {
        let m = r.app.canvas.curve_marks.borrow();
        m.as_ref().map(|(_, m)| m.handles()).expect("painted")
    };
    r.app.canvas.node_sel.clear();
    r.drag_to(at(50.0, 20.0), at(50.0, 10.0));
    r.frame(vec![]);
    assert_eq!(shown(&r), 2);
    r.release(at(50.0, 10.0));
    r.frame(vec![]);
    assert_eq!((shown(&r), r.app.canvas.node_sel.len()), (0, 0));
}

/// A shape of the Rectangle tool and an older polyline bend with the first drag, in the same step; undo gives them back.
#[test]
fn a_drawn_shape_and_a_polyline_bend_as_curves_do() {
    use patiocnc_core::commands::curves;
    for drawn in [true, false] {
        let mut r = Rig::new();
        let id = if drawn {
            let (a, b) = ([20.0, 30.0], [80.0, 70.0]);
            let shape = shapes::Drawing::Rect { a, b, radius: 0.0 };
            curves::add_drawn(&mut r.app.doc, &shape)
                .expect("draws")
                .value
        } else {
            r.rect([20.0, 30.0], [80.0, 70.0])
        };
        r.app.doc.set_selection([id].into_iter().collect());
        r.app.choose_tool(Mode::Node);
        let (was, steps) = (r.app.doc.data().clone(), r.steps());
        r.drag_with(at(50.0, 30.0), at(50.0, 20.0), NONE);
        r.app.doc.end_continuous();
        let c = r.contour(id);
        assert_eq!(cubics(&c), 1, "{c:?}");
        assert_eq!(c.node_count(), 4);
        assert!(r.app.doc.data().loops[0].primitive().is_none());
        assert_eq!(r.steps(), steps + 1);
        r.app.do_undo();
        assert_eq!(r.app.doc.data().loops, was.loops);
        r.drag_with(at(80.0, 30.0), at(90.0, 40.0), Modifiers::SHIFT);
        r.app.doc.end_continuous();
        assert_eq!(cubics(&r.contour(id)), 2);
        r.app.do_undo();
        assert_eq!(r.app.doc.data().loops, was.loops);
    }
}

/// A letter, a plate of a box and a part of a fitted set bend with the first drag as any shape, and stay as they were drawn by hand.
#[test]
fn a_member_of_a_set_bends_and_keeps_the_hand_edit() {
    for kind in ["text", "box", "fitted"] {
        let mut r = super::drawn::set_of(kind);
        let was = r.app.doc.data().clone();
        let left = |l: &&LoopData| shapes::bbox(l).map(|b| b[0] as i64);
        let mine = was.loops.iter().filter(|l| l.grp.is_some());
        let l = mine.min_by_key(left).expect("a member");
        let (id, p) = (l.id, shapes::points(l));
        r.act_on(id, ActionId::ToolNode);
        assert_eq!(r.app.canvas.node_edit, Some(id), "{kind}");
        // the longest side, by its middle
        let n = p.len();
        let long = |i: &usize| {
            let (a, b) = (p[*i], p[(i + 1) % n]);
            ((a[0] - b[0]).hypot(a[1] - b[1]) * 1e3) as i64
        };
        let i = (0..n).max_by_key(long).expect("a side");
        let (a, b) = (p[i], p[(i + 1) % n]);
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        // across it, a little
        let l = (a[0] - b[0]).hypot(a[1] - b[1]);
        let to = [
            mid[0] + 4.0 * (b[1] - a[1]) / l,
            mid[1] - 4.0 * (b[0] - a[0]) / l,
        ];
        let steps = r.steps();
        r.drag_with(at(mid[0], mid[1]), at(to[0], to[1]), NONE);
        r.app.doc.end_continuous();
        let c = r.contour(id);
        assert_eq!((cubics(&c), r.steps()), (1, steps + 1), "{kind}");
        assert_eq!(r.take_said(), "", "{kind}");
        let others = |d: &patiocnc_core::model::ProjectData| {
            let l = d.loops.iter().filter(|l| l.id != id);
            l.cloned().collect::<Vec<_>>()
        };
        assert_eq!(others(r.app.doc.data()), others(&was), "{kind}");
        r.app.do_undo();
        assert_eq!(r.app.doc.data().loops, was.loops, "{kind}");
        assert_eq!(r.app.doc.data().groups, was.groups, "{kind}");
    }
}

/// In an opened group, also one that is turned and mirrored, each drag does what it does on a loose shape, and Done keeps it in one
/// step.
#[test]
fn a_curve_in_an_opened_mirrored_group_is_edited_as_a_loose_one() {
    for g in gestures() {
        let (mut r, id) = Rig::curve(shape());
        let other = r.rect([150.0, 150.0], [170.0, 170.0]);
        r.app.doc.set_selection([id, other].into());
        r.app.group_selection();
        let inst = r.app.selected_instance().expect("a group");
        r.app.edit(None, |d| {
            let i = d.instances.iter_mut().find(|i| i.id == inst);
            let i = i.expect("placed");
            (i.rot_deg, i.mirror) = (30.0, true);
            (i.x, i.y) = (i.x + 150.0, i.y + 80.0);
        });
        let before = r.app.doc.data().clone();
        let steps = r.steps();
        r.app.enter_part_edit(inst);
        assert!(r.app.part_editing(), "{}", g.name);
        // it is shown where the group is: mirrored, so the curve runs the other way round and node k is node 5 - k
        let c = r.contour(id);
        assert!(matches!(c.segs[1], Seg::Cubic { .. }));
        let node = |k: usize| (5 - k) % 5;
        r.app.doc.set_selection([id].into());
        r.app.choose_tool(Mode::Node);
        r.app.canvas.node_sel = g.select.into_iter().map(node).collect();
        // the shape's own axes, as it lies now
        let at_node = |k: usize| c.node(node(k)).expect("a node");
        let (o, x, y) = (at_node(0), at_node(1), at_node(4));
        let x = [(x[0] - o[0]) / 60.0, (x[1] - o[1]) / 60.0];
        let y = [(y[0] - o[0]) / 40.0, (y[1] - o[1]) / 40.0];
        let place = |p: [f64; 2]| {
            let (u, v) = (p[0] - 20.0, p[1] - 20.0);
            [o[0] + u * x[0] + v * y[0], o[1] + u * x[1] + v * y[1]]
        };
        let shown = Gesture {
            from: place(g.from),
            to: place(g.to),
            ..g
        };
        let depth = r.steps();
        shown.hold(&mut r);
        shown.let_go(&mut r);
        assert_eq!(r.steps(), depth + 1, "{}: {}", g.name, r.take_said());
        let (made, want) = (r.contour(id), (g.makes)(&shape()));
        assert_eq!(made.segs.len(), want.segs.len());
        for (i, t) in (0..want.segs.len()).flat_map(|i| [(i, 0.3), (i, 0.7)]) {
            let q = place(want.eval(i, t).expect("a point"));
            let p = made.nearest(q).expect("a point").point;
            let off = (p[0] - q[0]).hypot(p[1] - q[1]);
            assert!(off < 1e-3, "{}: segment {i} is off by {off}", g.name);
        }
        assert!(r.app.finish_part_edit(), "{}", g.name);
        assert_eq!(r.steps(), steps + 1, "{}: one step of the drawing", g.name);
        r.app.enter_part_edit(inst);
        assert!(close(&r.contour(id), &made), "{}: opened again", g.name);
        assert!(r.app.finish_part_edit());
        assert_eq!(r.steps(), steps + 1, "{}: looking is no step", g.name);
        r.app.do_undo();
        assert_eq!(r.app.doc.data(), &before);
    }
}

/// 10,000 nodes: a frame of each drag, and of the context row and the actions with all of them selected, in a moment.
#[test]
fn ten_thousand_nodes_stay_usable() {
    let n = 10_000;
    let at_k = |k: usize| {
        let a = std::f64::consts::TAU * k as f64 / n as f64;
        [100.0 + 80.0 * a.cos(), 100.0 + 80.0 * a.sin()]
    };
    let mut c = Contour::new(at_k(0));
    for k in 1..=n {
        let (a, b) = (at_k(k - 1), at_k(k % n));
        let by = |t: f64| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        c = c.cubic(by(0.3), by(0.7), b);
    }
    let c = c.close().expect("closes");
    let all: BTreeSet<usize> = (0..n).collect();
    let t = std::time::Instant::now();
    for _ in 0..10 {
        assert!(c.with_seg_bent(1, 0.5, [0.1, 0.1]).is_ok());
        assert!(c
            .with_nodes_onto_another(&set(&[5]), 5, at_k(9), 1.0)
            .is_some());
        assert_eq!(c.common_type(&all), Some(NodeType::Smooth));
        let (_, refused) = c.with_node_types(&all, NodeType::Corner);
        assert!(refused.is_empty());
    }
    let each = t.elapsed().as_secs_f64() / 10.0;
    println!("{:.1} ms", 1e3 * each);
    assert!(each < 0.25, "{each} s");
}
