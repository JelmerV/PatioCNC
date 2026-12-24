//! Edit points on a native curve shape (CV2d increment 2), driven through the canvas as a user would: the session edits
//! the contour's nodes and handles, never its derived points; every edit is one undo step and stays a curve.
use super::*;
use crate::app::actions::{action, ActionId};
use patiocnc_core::commands::curves::contour_of;
use patiocnc_core::curve::pen::{self, Node};
use patiocnc_core::curve::{Contour, Handle, Seg, SegType};
use std::collections::BTreeSet;

/// A closed shape: a line along the bottom, a half circle up the right, a cubic along the top and a line down the left.
/// Its nodes: 0 (20, 20), 1 (80, 20), 2 (80, 60), 3 (20, 60).
fn mixed() -> Contour {
    Contour::new([20.0, 20.0])
        .line([80.0, 20.0])
        .arc([80.0, 60.0], 1.0)
        .cubic([65.0, 80.0], [35.0, 80.0], [20.0, 60.0])
        .line([20.0, 20.0])
        .close()
        .expect("closes")
}

fn set(v: &[usize]) -> BTreeSet<usize> {
    v.iter().copied().collect()
}

type Id = patiocnc_core::ids::ObjectId;

impl Rig {
    /// A native shape of `c`, made by the core's command, its points being edited with nothing picked.
    fn curve(c: Contour) -> (Self, Id) {
        let mut r = Rig::new();
        r.app.add_contour(c);
        let id = r.app.doc.data().loops[0].id;
        r.app.doc.set_selection([id].into_iter().collect());
        r.app.choose_tool(Mode::Node);
        assert_eq!(r.app.canvas.node_edit, Some(id));
        (r, id)
    }
    fn contour(&self, id: Id) -> Contour {
        contour_of(&self.app.doc, id)
            .expect("still a curve")
            .clone()
    }
    fn steps(&self) -> usize {
        self.app.doc.history().undo_len()
    }
    fn run(&mut self, id: ActionId) {
        let ctx = self.ctx.clone();
        self.app.run_action(&ctx, id);
    }
}

/// The session on a curve offers its four nodes, not the many points of its flattening, and says so in its hint.
#[test]
fn a_curve_shows_its_nodes_and_the_handles_of_the_selected_one() {
    let (mut r, id) = Rig::curve(mixed());
    assert!(r.points(id).len() > 20, "the derived points are many");
    assert_eq!(
        (session(&r.app).expect("running").hooks.hint)(&r.app),
        patiocnc_core::i18n::tr(
            "Drag a node or a handle \u{b7} click a segment to add a node \u{b7} Del removes"
        )
    );
    // a node takes the open hand; a point of the flattening between nodes is a segment, where a click adds a node
    assert_eq!(r.cursor_at(at(80.0, 20.0)), egui::CursorIcon::Grab);
    assert_eq!(r.cursor_at(at(50.0, 20.0)), egui::CursorIcon::Crosshair);
    // the top cubic's first handle is grabbed only once node 2 is selected (handles show at the selected nodes)
    assert_ne!(r.cursor_at(at(65.0, 80.0)), egui::CursorIcon::Grab);
    r.click(at(80.0, 60.0));
    assert_eq!(r.app.canvas.node_sel, set(&[2]));
    assert_eq!(r.cursor_at(at(65.0, 80.0)), egui::CursorIcon::Grab);
}

/// A node drag moves the selected node with its handles, in one undo step; what the drag shows before the button comes up
/// is the contour that is kept.
#[test]
fn dragging_a_node_is_one_step_and_the_preview_is_the_commit() {
    let (mut r, id) = Rig::curve(mixed());
    let steps = r.steps();
    r.click(at(80.0, 60.0));
    let want = mixed()
        .with_nodes_moved(&set(&[2]), [10.0, 10.0])
        .expect("moves");
    r.drag_to(at(80.0, 60.0), at(90.0, 70.0));
    assert_eq!(r.contour(id), want, "the drawing during the drag");
    r.release(at(90.0, 70.0));
    r.app.doc.end_continuous();
    assert_eq!(r.contour(id), want, "the curve kept");
    assert_eq!(r.steps(), steps + 1, "one step");
    // the cubic's handle at the node moved with it, the far one stayed
    assert_eq!(
        r.contour(id).segs[2],
        Seg::Cubic {
            c1: [75.0, 90.0],
            c2: [35.0, 80.0],
            to: [20.0, 60.0]
        }
    );
    r.app
        .doc
        .undo(patiocnc_core::history::Scope::All)
        .expect("undo");
    assert_eq!(r.contour(id), mixed());
}

/// Dragging a handle of a smooth node turns the other handle with it, keeping its length; one step, preview = commit. Shift
/// keeps the handle on one of eight directions from its node.
#[test]
fn dragging_a_handle_keeps_a_smooth_node_smooth_in_one_step() {
    let c = pen::contour(
        &[
            Node::corner([20.0, 20.0]),
            Node::smooth([50.0, 50.0], [70.0, 50.0]),
            Node::corner([80.0, 20.0]),
        ],
        false,
    )
    .expect("a path");
    let (mut r, id) = Rig::curve(c.clone());
    r.click(at(50.0, 50.0));
    let steps = r.steps();
    let want = c
        .with_handle_smooth(1, Handle::Start, [70.0, 60.0])
        .expect("moves");
    r.drag_to(at(70.0, 50.0), at(70.0, 60.0));
    assert_eq!(r.contour(id), want, "the drawing during the drag");
    r.release(at(70.0, 60.0));
    r.app.doc.end_continuous();
    assert_eq!(r.contour(id), want);
    assert_eq!(r.steps(), steps + 1, "one step");
    let got = r.contour(id);
    assert!(got.is_smooth(1), "still smooth");
    let (Some((_, hi)), _) = got.handles_at(1) else {
        panic!("a handle in")
    };
    assert!(
        ((hi[0] - 50.0).hypot(hi[1] - 50.0) - 20.0).abs() < 1e-9,
        "the other handle keeps its 20 mm: {hi:?}"
    );

    // Shift: the handle on a direction of 45° from its node
    r.drag_with(at(70.0, 60.0), at(72.0, 75.0), Modifiers::SHIFT);
    r.app.doc.end_continuous();
    let (_, Some((_, ho))) = r.contour(id).handles_at(1) else {
        panic!("a handle out")
    };
    let d = [ho[0] - 50.0, ho[1] - 50.0];
    assert!((d[0] - d[1]).abs() < 1e-9, "on the diagonal: {ho:?}");
}

/// Esc during a drag puts the curve back and leaves no undo step.
#[test]
fn esc_during_a_drag_puts_the_curve_back_without_a_step() {
    let (mut r, id) = Rig::curve(mixed());
    let steps = r.steps();
    r.drag_to(at(20.0, 60.0), at(10.0, 70.0));
    assert_ne!(r.contour(id), mixed(), "moving");
    r.esc();
    r.release(at(10.0, 70.0));
    r.app.doc.end_continuous();
    assert_eq!(r.contour(id), mixed());
    assert_eq!(r.steps(), steps, "no step");
    assert_eq!(r.app.canvas.node_edit, Some(id), "still editing");
}

/// A click on a segment adds a node there (the same curve, split), selected, in one step; Delete removes the selected
/// nodes by the join rule; a deletion that leaves no shape is refused with the reason.
#[test]
fn a_click_on_a_segment_adds_a_node_and_delete_removes_nodes() {
    let (mut r, id) = Rig::curve(mixed());
    let steps = r.steps();
    r.click(at(50.0, 20.0));
    let c = r.contour(id);
    assert_eq!(c.node_count(), 5);
    assert_eq!(c.node(1), Some([50.0, 20.0]));
    assert_eq!(r.app.canvas.node_sel, set(&[1]), "the new node selected");
    assert_eq!(r.steps(), steps + 1);
    // on the half circle: the new node is on the circle, the two arcs the same circle
    r.click(at(100.0, 40.0));
    let c = r.contour(id);
    assert_eq!(c.node_count(), 6);
    assert!(matches!(c.segs[2], Seg::Arc { .. }) && matches!(c.segs[3], Seg::Arc { .. }));
    let p = c.node(3).expect("the new node");
    assert!(
        ((p[0] - 80.0).hypot(p[1] - 40.0) - 20.0).abs() < 1e-9,
        "{p:?}"
    );

    // Delete: both new nodes go, and the curve is the one it was (two lines in a row, two arcs of one circle)
    r.click_with(at(50.0, 20.0), Modifiers::SHIFT);
    assert_eq!(r.app.canvas.node_sel, set(&[1, 3]));
    r.key(Key::Delete);
    let back = r.contour(id);
    assert_eq!(back.node_count(), 4);
    assert!(r.app.canvas.node_sel.is_empty());
    match back.segs[1] {
        Seg::Arc { bulge, .. } => assert!((bulge - 1.0).abs() < 1e-9),
        s => panic!("{s:?}"),
    }
    // the top cubic and the left line: a line
    r.click(at(20.0, 60.0));
    r.key(Key::Delete);
    assert_eq!(r.contour(id).segs[2], Seg::Line { to: [20.0, 20.0] });

    // a triangle keeps its three nodes: the reason is said, nothing changes
    let tri = Contour::new([20.0, 20.0])
        .line([80.0, 20.0])
        .line([50.0, 60.0])
        .line([20.0, 20.0])
        .close()
        .expect("closes");
    let (mut r, id) = Rig::curve(tri.clone());
    let steps = r.steps();
    r.click(at(50.0, 60.0));
    r.key(Key::Delete);
    assert_eq!(r.contour(id), tri);
    assert_eq!(r.steps(), steps);
    assert_eq!(
        r.app.ui.error.as_deref(),
        Some(patiocnc_core::i18n::tr(
            "A closed curve keeps an area: it needs more nodes than that"
        ))
    );
}

/// The arrows nudge the selected nodes, one step each.
#[test]
fn the_arrows_nudge_the_selected_nodes() {
    let (mut r, id) = Rig::curve(mixed());
    r.click(at(20.0, 20.0));
    let steps = r.steps();
    r.key(Key::ArrowRight);
    assert_eq!(r.contour(id).start, [21.0, 20.0]);
    assert!(r.contour(id).closed);
    assert_eq!(r.steps(), steps + 1);
}

/// The segments at the selected node become arcs, curves and lines through the actions, each one step and still a curve;
/// with no node selected the actions are greyed out with the reason.
#[test]
fn the_segments_at_a_node_change_kind_through_the_actions() {
    let (mut r, id) = Rig::curve(mixed());
    assert!(
        (action(ActionId::CurveArcs).why)(&r.app).is_some_and(|w| w.starts_with("Select a node"))
    );
    r.click(at(20.0, 20.0));
    assert_eq!((action(ActionId::CurveArcs).why)(&r.app), None);
    let steps = r.steps();
    r.run(ActionId::CurveArcs);
    let c = r.contour(id);
    assert!(matches!(c.segs[0], Seg::Arc { .. }) && matches!(c.segs[3], Seg::Arc { .. }));
    assert_eq!(r.steps(), steps + 1);
    r.run(ActionId::CurveCubics);
    let c = r.contour(id);
    assert!(matches!(c.segs[0], Seg::Cubic { .. }));
    assert_eq!(r.app.canvas.node_sel, set(&[0]), "node 0 stays selected");
    let (want, _, err) = mixed()
        .with_seg_kinds(&set(&[0]), SegType::Arc, 0.005)
        .unwrap()
        .0
        .with_seg_kinds(&set(&[0]), SegType::Cubic, 0.005)
        .unwrap();
    assert_eq!(c, want);
    // the conversion is said, with the tolerance (the source share of the default job accuracy)
    assert!(err.is_some());
    assert_eq!(
        r.app.ui.error.as_deref(),
        Some("2 arcs became curves within 0.005 mm of them. Undo brings the arcs back.")
    );
    // a quarter arc became two cubics with a node between: the segments at node 0 become lines, the rest stays
    r.app.ui.error = None;
    r.run(ActionId::CurveLines);
    assert_eq!(r.app.ui.error, None, "no arc became curves: nothing to say");
    let c = r.contour(id);
    let last = c.segs.len() - 1;
    assert!(matches!(c.segs[0], Seg::Line { .. }) && matches!(c.segs[last], Seg::Line { .. }));
    assert!(matches!(c.segs[1], Seg::Cubic { .. }));
    assert_eq!(r.steps(), steps + 3);
    // outside the session they say how to start
    r.esc();
    r.esc();
    assert!((action(ActionId::CurveLines).why)(&r.app).is_some());
}

/// Reverse, open or close and convert to polyline work on the selected curve; Undo brings the curve back after each.
#[test]
fn reverse_open_close_and_convert_to_polyline_undo_to_the_curve() {
    let (mut r, id) = Rig::curve(mixed());
    let undo = |r: &mut Rig| {
        r.app
            .doc
            .undo(patiocnc_core::history::Scope::All)
            .expect("undo");
    };
    r.click(at(80.0, 20.0));
    r.run(ActionId::CurveReverse);
    assert_eq!(r.contour(id), mixed().reversed().0);
    assert_eq!(
        r.contour(id)
            .node(*r.app.canvas.node_sel.iter().next().unwrap()),
        Some([80.0, 20.0]),
        "the selected node is still the same point"
    );
    undo(&mut r);
    assert_eq!(r.contour(id), mixed());

    r.run(ActionId::CurveOpenClose);
    let open = r.contour(id);
    assert!(!open.closed && open.segs == mixed().segs);
    r.run(ActionId::CurveOpenClose);
    assert!(r.contour(id).closed);
    undo(&mut r);
    undo(&mut r);
    assert_eq!(r.contour(id), mixed());

    r.run(ActionId::CurveToPolyline);
    let l = r.app.doc.data().loops.iter().find(|l| l.id == id).unwrap();
    assert!(!l.is_native(), "a polyline now");
    assert!(r.app.canvas.node_edit.is_none(), "the session ended");
    assert!((action(ActionId::CurveReverse).why)(&r.app)
        .is_some_and(|w| w.starts_with("Select a curve")));
    undo(&mut r);
    assert_eq!(r.contour(id), mixed());
}

/// Modify > Join paths: greyed out with a reason until two paths whose ends meet are selected, then one path, said in the
/// message bar, and Undo brings both back.
#[test]
fn join_paths_joins_the_selected_curves_and_says_so() {
    let half = |s: f64| {
        Contour::new([50.0 - 40.0 * s, 0.0]).cubic(
            [50.0 - 30.0 * s, 20.0],
            [50.0 - 10.0 * s, 5.0],
            [50.0, 30.0],
        )
    };
    let (mut r, id) = Rig::curve(half(1.0));
    let why = |r: &Rig| (action(ActionId::Join).why)(&r.app);
    assert!(why(&r).is_some_and(|w| w.starts_with("The ends do not meet")));
    let other = patiocnc_core::commands::curves::add_contour(&mut r.app.doc, half(-1.0))
        .expect("adds")
        .value;
    r.app.doc.set_selection([id, other].into_iter().collect());
    assert_eq!(why(&r), None);
    r.run(ActionId::Join);
    assert_eq!(r.app.doc.data().loops.len(), 1);
    assert_eq!(r.contour(id).segs.len(), 2);
    assert_eq!(r.contour(id).end(), [90.0, 0.0]);
    let said = r.app.ui.error.clone().unwrap_or_default();
    assert!(said.starts_with("Joined 1 piece"), "{said}");
    r.app
        .doc
        .undo(patiocnc_core::history::Scope::All)
        .expect("undo");
    assert_eq!(r.app.doc.data().loops.len(), 2);
}

/// Reverse on a selection without the curve whose nodes are edited leaves that curve and its selected nodes alone.
#[test]
fn reversing_another_curve_keeps_the_edited_curves_nodes() {
    let (mut r, id) = Rig::curve(mixed());
    let other = Contour::new([100.0, 20.0])
        .line([140.0, 20.0])
        .line([140.0, 50.0]);
    r.app.add_contour(other.clone());
    let oid = r.app.doc.data().loops[1].id;
    r.app.canvas.node_edit = Some(id);
    r.app.canvas.node_sel = set(&[1]);
    r.app.doc.set_selection([oid].into_iter().collect());
    r.app.reverse_selected_curves();
    assert_eq!(r.contour(oid), other.reversed().0);
    assert_eq!(r.contour(id), mixed());
    assert_eq!(
        r.app.canvas.node_sel,
        set(&[1]),
        "not remapped: its curve did not turn"
    );
}

/// The tip of "Segments to curves" says how far an arc may move: the source share of the job accuracy, in the shown unit.
#[test]
fn the_curves_tip_states_the_tolerance() {
    let (mut r, _) = Rig::curve(mixed());
    let tip = action(ActionId::CurveCubics)
        .tip_with
        .expect("a tip with the value");
    assert!(
        tip(&r.app).contains("within 0.005 mm of it"),
        "{}",
        tip(&r.app)
    );
    r.app.edit(None, |d| d.job.acc = Some(0.008));
    assert!(
        tip(&r.app).contains("within 0.002 mm of it"),
        "{}",
        tip(&r.app)
    );
    r.app.ui.disp_in = true;
    assert!(
        tip(&r.app).contains("within 0.00008 in of it"),
        "{}",
        tip(&r.app)
    );
}

/// A locked curve is not edited: the tool says why, and stays out of it.
#[test]
fn a_locked_curve_is_refused_with_the_reason() {
    let mut r = Rig::new();
    r.app.add_contour(mixed());
    let id = r.app.doc.data().loops[0].id;
    r.app.edit(None, |d| d.loops[0].lock = true);
    r.app.doc.set_selection([id].into_iter().collect());
    r.app.choose_tool(Mode::Node);
    assert_eq!(r.app.canvas.node_edit, None);
    assert_eq!(
        r.app.ui.error.as_deref(),
        Some(patiocnc_core::i18n::tr(patiocnc_core::why::LOCKED))
    );
    assert_eq!(r.contour(id), mixed());
}

/// A curve edited in the session saves as a curve and opens with the same segments.
#[test]
fn an_edited_curve_saves_and_opens_identical() {
    let (mut r, id) = Rig::curve(mixed());
    r.click(at(50.0, 20.0));
    r.drag_to(at(50.0, 20.0), at(50.0, 10.0));
    r.release(at(50.0, 10.0));
    r.app.doc.end_continuous();
    r.run(ActionId::CurveCubics);
    let edited = r.contour(id);
    assert_ne!(edited, mixed());

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("patio-node-tool-{unique}"));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join("edited.patio").display().to_string();
    assert!(r.app.write_project(&path));
    let mut b = crate::app::App::new(None);
    b.open(&path);
    assert_eq!(b.ui.error, None);
    let l = &b.doc.data().loops;
    assert_eq!(l.len(), 1);
    assert_eq!(contour_of(&b.doc, l[0].id), Some(&edited));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Open or close curve, whose label in the Edit curve window is the edited curve's, works on that curve, also when the
/// selection has moved on to another shape; without a session it works on the selected curve.
#[test]
fn open_or_close_works_on_the_curve_being_edited() {
    let (mut r, id) = Rig::curve(mixed());
    r.app.add_contour(
        Contour::new([100.0, 20.0])
            .line([120.0, 20.0])
            .line([120.0, 40.0]),
    );
    let other = r.app.doc.data().loops[1].id;
    r.app.canvas.node_edit = Some(id);
    let rect = r.rect([140.0, 20.0], [150.0, 30.0]);
    for sel in [other, rect] {
        r.app.doc.set_selection([sel].into_iter().collect());
        let was = r.contour(id).closed;
        assert_eq!((action(ActionId::CurveOpenClose).why)(&r.app), None);
        r.run(ActionId::CurveOpenClose);
        assert_eq!(r.contour(id).closed, !was, "the edited curve");
        assert!(!r.contour(other).closed, "the other is as it was");
    }
    // the session ended: the selection's
    r.app.canvas.node_edit = None;
    r.app.doc.set_selection([other].into_iter().collect());
    r.run(ActionId::CurveOpenClose);
    assert!(r.contour(other).closed);
}

/// Every way out of the session lets go of the picked nodes and of the nodes Make corner released, not only of the shape:
/// Esc, converting the curve to a polyline, and a click on a shape that cannot be edited.
#[test]
fn leaving_the_session_leaves_no_picked_or_released_node_behind() {
    let picked = |r: &mut Rig| {
        r.app.canvas.node_sel = set(&[2]);
        r.app.canvas.node_corners = set(&[2]);
    };
    let clean = |r: &Rig, how: &str| {
        let c = &r.app.canvas;
        assert!(c.node_edit.is_none(), "{how}: ended");
        assert!(c.node_sel.is_empty() && c.node_corners.is_empty(), "{how}");
        assert!(matches!(c.node_drag, crate::app::NodeDrag::None), "{how}");
    };
    // Esc with nothing picked (the first Esc drops the picked nodes) ends the session
    let (mut r, _) = Rig::curve(mixed());
    picked(&mut r);
    r.app.canvas.node_sel.clear();
    (session(&r.app).expect("running").hooks.cancel)(&mut r.app);
    clean(&r, "Esc");

    let (mut r, _) = Rig::curve(mixed());
    picked(&mut r);
    r.run(ActionId::CurveToPolyline);
    clean(&r, "to polyline");

    // a locked shape clicked during the session is refused, with nothing left of the session
    let (mut r, _) = Rig::curve(mixed());
    let locked = r.rect([100.0, 20.0], [120.0, 40.0]);
    r.app.edit(None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == locked).expect("it");
        l.lock = true;
    });
    picked(&mut r);
    crate::canvas::nodes::enter_node_edit(&mut r.app, locked);
    clean(&r, "a locked shape");
}

/// A tool's key while a node is dragged puts the curve back and leaves no undo step, then switches to the tool.
#[test]
fn a_tool_key_during_a_drag_drops_the_drag() {
    let (mut r, id) = Rig::curve(mixed());
    let steps = r.steps();
    r.drag_to(at(80.0, 60.0), at(90.0, 70.0));
    assert_ne!(r.contour(id), mixed(), "the drag shows");
    r.key(Key::V);
    assert_eq!(r.app.canvas.mode, Mode::Select);
    assert_eq!(r.contour(id), mixed());
    r.release(at(90.0, 70.0));
    r.app.doc.end_continuous();
    assert_eq!((r.contour(id), r.steps()), (mixed(), steps));
}

/// The marks are worked out once while nothing changes, by the pointer's shape and the painting alike, and anew when the
/// pointer, the picked nodes or the curve do.
#[test]
fn the_marks_are_worked_out_once_until_something_changes() {
    let (mut r, id) = Rig::curve(mixed());
    let now = |r: &Rig| {
        let m = r.app.canvas.curve_marks.borrow();
        m.as_ref().map(|(_, m)| m.clone()).expect("painted")
    };
    r.frame(vec![Event::PointerMoved(at(50.0, 20.0))]);
    r.frame(vec![]);
    let first = now(&r);
    r.frame(vec![]);
    assert!(std::rc::Rc::ptr_eq(&first, &now(&r)), "kept");
    r.frame(vec![Event::PointerMoved(at(60.0, 20.0))]);
    r.frame(vec![]);
    let moved = now(&r);
    assert!(!std::rc::Rc::ptr_eq(&first, &moved), "the pointer moved");
    r.app.canvas.node_sel = set(&[2]);
    r.frame(vec![]);
    let picked = now(&r);
    assert!(!std::rc::Rc::ptr_eq(&moved, &picked), "a node picked");
    assert!(r.app.set_curve(id, mixed().reversed().0, false));
    r.frame(vec![]);
    assert!(!std::rc::Rc::ptr_eq(&picked, &now(&r)), "the curve changed");
}
