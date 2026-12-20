//! Make corner and Make smooth (CV2d increment 4, the maintainer's decision of 20 December 2026): smooth or corner stays read
//! from the geometry; Make corner is session state that lets the next handle drag move one handle alone, Make smooth lines
//! a node's handles up through it. Driven through the canvas and the actions as a user would.
use super::*;
use crate::app::actions::{action, ActionId};
use patiocnc_core::commands::curves::contour_of;
use patiocnc_core::curve::pen::{self, Node};
use patiocnc_core::curve::{Contour, Handle};
use std::collections::BTreeSet;

type Id = patiocnc_core::ids::ObjectId;

/// A path: a corner, a smooth node at (50, 50) with its handles at (30, 50) and (70, 50), a corner.
fn path() -> Contour {
    pen::contour(
        &[
            Node::corner([20.0, 20.0]),
            Node::smooth([50.0, 50.0], [70.0, 50.0]),
            Node::corner([80.0, 20.0]),
        ],
        false,
    )
    .expect("a path")
}

fn set(v: &[usize]) -> BTreeSet<usize> {
    v.iter().copied().collect()
}

impl Rig {
    /// Edit points on a native shape of `c`, nothing picked.
    fn editing(c: Contour) -> (Self, Id) {
        let mut r = Rig::new();
        r.app.add_contour(c);
        let id = r.app.doc.data().loops[0].id;
        r.app.doc.set_selection([id].into_iter().collect());
        r.app.choose_tool(Mode::Node);
        (r, id)
    }
    fn now(&self, id: Id) -> Contour {
        contour_of(&self.app.doc, id).expect("a curve").clone()
    }
    fn act(&mut self, id: ActionId) {
        let ctx = self.ctx.clone();
        self.app.run_action(&ctx, id);
    }
    fn why(&self, id: ActionId) -> Option<String> {
        (action(id).why)(&self.app)
    }
}

#[test]
fn make_corner_lets_the_next_handle_drag_move_one_handle_alone() {
    let (mut r, id) = Rig::editing(path());
    assert!(r
        .why(ActionId::CurveCorner)
        .is_some_and(|w| w.starts_with("Select a node")));
    // node 0 is a corner: nothing to release
    r.click(at(20.0, 20.0));
    assert!(r
        .why(ActionId::CurveCorner)
        .is_some_and(|w| w.starts_with("Select a smooth node")));
    r.click(at(50.0, 50.0));
    assert_eq!(r.why(ActionId::CurveCorner), None);
    let (before, steps) = (r.now(id), r.app.doc.history().undo_len());
    r.act(ActionId::CurveCorner);
    // nothing moved and no step: session state only, said in the message bar
    assert_eq!(
        (r.now(id), r.app.doc.history().undo_len()),
        (before.clone(), steps)
    );
    assert_eq!(r.app.canvas.node_corners, set(&[1]));
    assert!(r
        .app
        .ui
        .error
        .as_deref()
        .is_some_and(|m| m.starts_with("Drag a handle")));
    assert!(r
        .why(ActionId::CurveCorner)
        .is_some_and(|w| w.starts_with("The selected nodes are corners already")));
    // the outgoing handle moves alone; the incoming one stays at (30, 50)
    let want = before
        .with_handle(1, Handle::Start, [70.0, 60.0])
        .expect("moves");
    r.drag_to(at(70.0, 50.0), at(70.0, 60.0));
    assert_eq!(r.now(id), want, "the drawing during the drag");
    r.release(at(70.0, 60.0));
    r.app.doc.end_continuous();
    assert_eq!(r.now(id), want);
    assert_eq!(r.app.doc.history().undo_len(), steps + 1, "one step");
    assert!(!r.now(id).is_smooth(1), "a corner now");
    r.frame(vec![]);
    assert!(
        r.app.canvas.node_corners.is_empty(),
        "a corner is not kept as released"
    );
    // without Make corner the same drag keeps the node smooth (the other handle turns)
    let (mut s, sid) = Rig::editing(path());
    s.click(at(50.0, 50.0));
    s.drag_to(at(70.0, 50.0), at(70.0, 60.0));
    s.release(at(70.0, 60.0));
    s.app.doc.end_continuous();
    assert!(s.now(sid).is_smooth(1));
}

#[test]
fn undo_and_redo_let_released_nodes_go() {
    // #258 review: the released set is numbered on the curve before the step, so after it another node could inherit it
    let (mut r, id) = Rig::editing(path());
    r.click(at(50.0, 50.0));
    r.drag_to(at(70.0, 50.0), at(70.0, 55.0));
    r.release(at(70.0, 55.0));
    r.app.doc.end_continuous();
    r.act(ActionId::CurveCorner);
    assert_eq!(r.app.canvas.node_corners, set(&[1]));
    r.app.do_undo();
    assert_eq!(r.now(id), path(), "the drag is undone");
    assert!(r.app.canvas.node_corners.is_empty(), "undo lets go");
    r.act(ActionId::CurveCorner);
    assert_eq!(
        r.app.canvas.node_corners,
        set(&[1]),
        "released again before the redo"
    );
    r.app.do_redo();
    assert!(r.app.canvas.node_corners.is_empty(), "redo lets go");
}

#[test]
fn a_released_node_stays_released_through_esc_and_not_past_its_session() {
    let (mut r, id) = Rig::editing(path());
    r.click(at(50.0, 50.0));
    r.act(ActionId::CurveCorner);
    let before = r.now(id);
    r.drag_to(at(70.0, 50.0), at(70.0, 60.0));
    r.esc();
    r.release(at(70.0, 60.0));
    r.frame(vec![]);
    assert_eq!(r.now(id), before, "Esc puts the curve back");
    assert_eq!(
        r.app.canvas.node_corners,
        set(&[1]),
        "and the node is still released"
    );
    // ending the session and starting it again lets go
    r.app.choose_tool(Mode::Select);
    r.app.doc.set_selection([id].into_iter().collect());
    r.app.choose_tool(Mode::Node);
    assert!(r.app.canvas.node_corners.is_empty());
}

#[test]
fn make_smooth_lines_up_the_handles_in_one_step_or_says_why_not() {
    // node 1 a corner between two cubics, node 2 between a cubic and a line
    let c = Contour::new([20.0, 20.0])
        .cubic([20.0, 40.0], [40.0, 50.0], [50.0, 50.0])
        .cubic([60.0, 60.0], [70.0, 40.0], [80.0, 20.0])
        .line([90.0, 20.0]);
    let (mut r, id) = Rig::editing(c.clone());
    r.click(at(20.0, 20.0));
    assert!(r
        .why(ActionId::CurveSmooth)
        .is_some_and(|w| w.starts_with("An end of an open curve")));
    r.click(at(50.0, 50.0));
    assert_eq!(r.why(ActionId::CurveSmooth), None);
    let steps = r.app.doc.history().undo_len();
    r.act(ActionId::CurveSmooth);
    assert_eq!(r.now(id), c.with_node_smooth(1).expect("smooth"));
    assert!(r.now(id).is_smooth(1));
    assert_eq!(r.app.doc.history().undo_len(), steps + 1, "one step");
    assert!(r
        .why(ActionId::CurveSmooth)
        .is_some_and(|w| w.starts_with("The selected nodes are smooth already")));
    r.app.do_undo();
    assert_eq!(r.now(id), c);
    // two nodes at once, the cubic's handle at node 2 following the line
    r.app.canvas.node_sel = set(&[1, 2]);
    r.act(ActionId::CurveSmooth);
    let want = c
        .with_node_smooth(1)
        .and_then(|k| k.with_node_smooth(2))
        .expect("smooth");
    assert_eq!(r.now(id), want);
    // a released node is made smooth again by turning its handles together: it leaves the released set
    let (mut p, _) = Rig::editing(path());
    p.click(at(50.0, 50.0));
    p.act(ActionId::CurveCorner);
    assert_eq!(p.why(ActionId::CurveSmooth), None);
    p.act(ActionId::CurveSmooth);
    assert!(p.app.canvas.node_corners.is_empty());
}
