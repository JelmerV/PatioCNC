//! Corner, Smooth and Symmetric (curves everywhere AC4a): the type of the selected nodes, from the context row, the menu and the
//! palette, and what a drag of a handle does with it. Driven through the canvas and the actions as a user would.
use super::*;
use crate::app::actions::{action, ActionId};
use patiocnc_core::curve::{Contour, Handle, NodeType};
use std::collections::BTreeSet;

/// Node 0 and 4 the ends, node 1 a corner between two curves, node 2 between a curve and a line, node 3 between lines.
fn path() -> Contour {
    Contour::new([20.0, 20.0])
        .cubic([20.0, 40.0], [40.0, 50.0], [50.0, 50.0])
        .cubic([60.0, 60.0], [70.0, 40.0], [80.0, 20.0])
        .line([90.0, 20.0])
        .line([90.0, 70.0])
}

fn set(v: &[usize]) -> BTreeSet<usize> {
    v.iter().copied().collect()
}

impl Rig {
    fn why(&self, id: ActionId) -> String {
        (action(id).why)(&self.app).unwrap_or_default()
    }
    pub(super) fn take_said(&mut self) -> String {
        self.app.ui.error.take().unwrap_or_default()
    }
    /// The context row at this width: the texts in it.
    fn row(&mut self, width: f32) -> Vec<String> {
        let mut texts = vec![];
        // twice: a row is laid out from what it was the frame before
        for _ in 0..2 {
            self.t += 0.1;
            let out = crate::headless::run_ui(
                &self.ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 60.0))),
                    time: Some(self.t),
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| crate::editpoints::context(ui, &mut self.app));
                },
            );
            let text = |s: &egui::epaint::ClippedShape| match &s.shape {
                egui::Shape::Text(t) => {
                    let right = t.pos.x + t.galley.size().x;
                    assert!(right <= width + 0.5, "{} ends at {right}", t.galley.text());
                    Some(t.galley.text().to_string())
                }
                _ => None,
            };
            texts = out.shapes.iter().filter_map(text).collect();
        }
        texts
    }
}

#[test]
fn a_type_is_given_in_one_step_or_the_reason_is_said() {
    use ActionId::{CurveCorner, CurveSmooth, CurveSymmetric};
    let (mut r, id) = Rig::curve(path());
    for a in [CurveCorner, CurveSmooth, CurveSymmetric] {
        assert_eq!(r.why(a), "Select a node of the curve");
    }
    r.click(at(20.0, 20.0));
    assert!(r.why(CurveSmooth).starts_with("An end of an open curve"));
    r.click(at(90.0, 20.0));
    assert!(r.why(CurveSmooth).starts_with("Lines and arcs meet"));
    r.click(at(80.0, 20.0));
    assert_eq!(r.why(CurveSmooth), "");
    assert!(r.why(CurveSymmetric).starts_with("A symmetric node needs"));
    r.click(at(50.0, 50.0));
    assert!(r.why(CurveCorner).ends_with("are corners already"));
    for (a, t) in [
        (CurveSmooth, NodeType::Smooth),
        (CurveSymmetric, NodeType::Symmetric),
        (CurveCorner, NodeType::Corner),
    ] {
        let (was, steps) = (r.contour(id), r.steps());
        assert_eq!(r.why(a), "");
        r.run(a);
        assert_eq!(r.contour(id), was.with_node_type(1, t).expect("takes it"));
        assert_eq!(r.contour(id).node_type(1), Some(t));
        assert_eq!(r.steps(), steps + 1, "one step");
        assert!(r.why(a).ends_with("already"));
        assert_eq!(r.take_said(), "", "nothing was refused");
        assert_eq!(r.app.canvas.node_sel, set(&[1]), "still selected");
        r.app.do_undo();
        assert_eq!(r.contour(id), was);
        r.app.do_redo();
        assert_eq!(r.contour(id).node_type(1), Some(t));
    }
    // a corner whose handles are in line still: one moves alone
    r.run(CurveSmooth);
    r.run(CurveCorner);
    let c = r.contour(id);
    let (Some((_, before)), Some((_, h))) = c.handles_at(1) else {
        panic!("two handles")
    };
    r.drag_with(at(h[0], h[1]), at(70.0, 30.0), Modifiers::NONE);
    assert_eq!(r.contour(id).handles_at(1).0, Some((0, before)));
}

#[test]
fn the_nodes_that_could_not_take_the_type_are_named_and_marked() {
    let (mut r, id) = Rig::curve(path());
    r.app.canvas.node_sel = set(&[0, 1, 2, 3, 4]);
    r.run(ActionId::CurveSymmetric);
    let c = r.contour(id);
    assert_eq!(c.node_type(1), Some(NodeType::Symmetric));
    assert_eq!(
        r.take_said(),
        "1 node is symmetric now. \
         Nodes 1, 5 stayed as they were: An end of an open curve has one side: there is nothing to make smooth. \
         Node 3 stayed as it was: A symmetric node needs a curve on both sides: make the line or arc beside it a curve first. \
         Node 4 stayed as it was: Lines and arcs meet at this node: make a segment beside it a curve to give it handles."
    );
    let marked = |r: &mut Rig| {
        r.frame(vec![]);
        let of = r.app.canvas.refused_nodes.clone();
        let now = r.app.edited_curve().expect("a curve").1;
        of.filter(|(c, sel, _)| std::rc::Rc::ptr_eq(c, &now) && *sel == r.app.canvas.node_sel)
            .map(|(.., nodes)| nodes)
    };
    assert_eq!(marked(&mut r), Some(vec![0, 2, 3, 4]));
    // another selection, or an edit, and the marks are gone
    r.click(at(80.0, 20.0));
    assert_eq!(marked(&mut r), None);
    r.app.canvas.node_sel = set(&[0, 1, 2, 3, 4]);
    assert!(marked(&mut r).is_some());
    r.key(Key::ArrowRight);
    assert_eq!(marked(&mut r), None);
}

#[test]
fn the_context_row_shows_the_type_and_keeps_it_when_it_is_narrow() {
    let (mut r, _) = Rig::curve(path());
    let has = |t: &[String], w: &str| t.iter().any(|t| t == w);
    let types = ["Corner", "Smooth", "Symmetric"];
    let wide = r.row(900.0);
    assert!(types.iter().all(|w| has(&wide, w)) && !has(&wide, "Mixed"));
    r.app.canvas.node_sel = set(&[1]);
    assert!(!has(&r.row(900.0), "Mixed"));
    assert_eq!(
        r.row(430.0)
            .iter()
            .filter(|t| types.contains(&t.as_str()))
            .count(),
        1
    );
    assert!(has(&r.row(430.0), "Corner"));
    r.run(ActionId::CurveSmooth);
    assert!(has(&r.row(430.0), "Smooth"));
    r.app.canvas.node_sel = set(&[1, 3]);
    assert!(has(&r.row(900.0), "Mixed") && has(&r.row(430.0), "Mixed"));
    assert!(has(&r.row(900.0), "Smooth"));
    r.app.canvas.node_sel = set(&[]);
    assert!(has(&r.row(430.0), "Node type"));
    // and what is left at the least width the program has
    r.row(300.0);
}

/// Without types stored, as in a drawing from before, a node acts as what it looks like.
#[test]
fn a_smooth_node_beside_a_line_keeps_its_handle_on_the_line() {
    let c = Contour::new([20.0, 20.0]).line([50.0, 20.0]).cubic(
        [70.0, 20.0],
        [90.0, 30.0],
        [90.0, 60.0],
    );
    let (mut r, id) = Rig::curve(c.clone());
    r.click(at(50.0, 20.0));
    r.drag_with(at(70.0, 20.0), at(80.0, 40.0), Modifiers::NONE);
    let want = c
        .with_handle(1, Handle::Start, [80.0, 20.0])
        .expect("moves");
    assert_eq!(r.contour(id).segs, want.segs);
}
