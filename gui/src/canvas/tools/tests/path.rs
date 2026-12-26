//! The Path tool (CV2d), driven through the canvas as a user would: clicks place corners, a press-drag a smooth node, the
//! keys and clicks that end or close the path, Esc, undo, snapping, and the drawn shape saved and opened again.
use super::*;
use crate::app::View;
use crate::canvas::snap::Keys;
use patiocnc_core::commands::curves::contour_of;
use patiocnc_core::curve::{Contour, Seg};

/// The view the rig's canvas draws with (`at`'s mapping).
fn view() -> View {
    View {
        scale: 2.0,
        offset: Vec2::new(0.0, 700.0),
        origin: Pos2::new(8.0, 8.0),
    }
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}

impl Rig {
    /// The Path tool, with nothing placed.
    fn path() -> Self {
        let mut r = Rig::new();
        r.app.choose_tool(Mode::Path);
        r
    }
    /// The one shape drawn, its contour.
    fn drawn(&self) -> Contour {
        let l = &self.app.doc.data().loops;
        assert_eq!(l.len(), 1, "one shape");
        assert!(l[0].is_native(), "a native shape");
        contour_of(&self.app.doc, l[0].id).expect("a curve").clone()
    }
    /// A press at `a`, a drag to `b` and the release there, with `mods` held throughout.
    pub(super) fn drag_with(&mut self, a: Pos2, b: Pos2, mods: Modifiers) {
        self.frame(vec![Event::PointerMoved(a), Event::ModifiersChanged(mods)]);
        self.frame(vec![Event::PointerButton {
            pos: a,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: mods,
        }]);
        self.frame(vec![Event::PointerMoved(a + (b - a) * 0.5)]);
        self.frame(vec![Event::PointerMoved(b)]);
        self.frame(vec![Event::PointerButton {
            pos: b,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: mods,
        }]);
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        self.t += 1.0;
    }
}

#[test]
fn clicks_and_enter_make_an_open_native_path_of_lines_selected_in_one_step() {
    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    r.click(at(40.0, 10.0));
    let texts = r.frame_out(vec![Event::PointerMoved(at(40.0, 50.0))]);
    assert!(
        texts.iter().any(|t| t == "40 mm"),
        "the live segment's length: {texts:?}"
    );
    r.click(at(40.0, 50.0));
    assert_eq!(r.app.canvas.pen.nodes.len(), 3);
    r.key(Key::Enter);
    let c = r.drawn();
    assert_eq!(
        c,
        Contour::new([10.0, 10.0])
            .line([40.0, 10.0])
            .line([40.0, 50.0])
    );
    let id = r.app.doc.data().loops[0].id;
    assert_eq!(
        r.app.doc.selection(),
        &[id].into_iter().collect::<Selection>()
    );
    assert_eq!(
        r.app.canvas.mode,
        Mode::Select,
        "a shape made hands back to Select"
    );
    assert!(r.app.canvas.pen.is_empty());
    // one undo step takes the shape away, and redo brings the exact curve back
    r.app.do_undo();
    assert!(r.app.doc.data().loops.is_empty());
    r.app.do_redo();
    assert_eq!(r.drawn(), c);
}

#[test]
fn a_press_drag_places_a_smooth_node_and_its_segments_are_cubics() {
    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    // the press at (40, 10), the handle dragged out to (50, 20): the incoming handle mirrors it at (30, 0)
    r.drag_with(at(40.0, 10.0), at(50.0, 20.0), Modifiers::NONE);
    assert_eq!(r.app.canvas.pen.drag, None, "the release ends the drag");
    let n = r.app.canvas.pen.nodes[1];
    assert!(
        near(n.p, [40.0, 10.0]) && n.out.is_some_and(|h| near(h, [50.0, 20.0])),
        "{n:?}"
    );
    r.click(at(70.0, 10.0));
    r.key(Key::Enter);
    let c = r.drawn();
    assert_eq!(c.segs.len(), 2);
    let Seg::Cubic { c1, c2, to } = c.segs[0] else {
        panic!("{:?}", c.segs)
    };
    assert!(near(c1, [10.0, 10.0]) && near(c2, [30.0, 0.0]) && near(to, [40.0, 10.0]));
    let Seg::Cubic { c1, c2, to } = c.segs[1] else {
        panic!("{:?}", c.segs)
    };
    assert!(near(c1, [50.0, 20.0]) && near(c2, [70.0, 10.0]) && near(to, [70.0, 10.0]));
}

/// What the tool shows is what it makes: the preview with the pointer where the next click goes equals the shape that click and
/// Enter make, and the preview of the placed nodes is their open shape.
#[test]
fn the_preview_is_the_shape_the_tool_makes() {
    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    r.drag_with(at(40.0, 10.0), at(50.0, 20.0), Modifiers::NONE);
    let next = [70.0, 30.0];
    let shown =
        crate::canvas::tools::path::preview_contour(&r.app, &view(), Some(next), Keys::default())
            .expect("a preview");
    let placed =
        crate::canvas::tools::path::preview_contour(&r.app, &view(), None, Keys::default())
            .expect("a preview");
    r.click(at(next[0], next[1]));
    r.key(Key::Enter);
    assert_eq!(r.drawn(), shown);
    assert_eq!(shown.segs[..placed.segs.len()], placed.segs[..]);
}

#[test]
fn c_or_a_click_on_the_first_node_closes_and_a_double_or_right_click_ends_open() {
    let square = [at(10.0, 10.0), at(40.0, 10.0), at(40.0, 40.0)];
    let mut r = Rig::path();
    for p in square {
        r.click(p);
    }
    r.key(Key::C);
    let c = r.drawn();
    assert!(c.closed);
    assert_eq!(c.segs.len(), 3);

    let mut r = Rig::path();
    for p in square {
        r.click(p);
    }
    r.click(at(10.5, 10.5));
    let c = r.drawn();
    assert!(c.closed, "a click near the first node closes");
    assert_eq!(c.segs.len(), 3);
    assert_eq!(c.start, [10.0, 10.0]);

    // a drag from the first node closes too, its handle making the first node smooth
    let mut r = Rig::path();
    for p in square {
        r.click(p);
    }
    r.drag_with(at(10.0, 10.0), at(10.0, 0.0), Modifiers::NONE);
    let c = r.drawn();
    assert!(c.closed);
    assert!(matches!(c.segs[0], Seg::Cubic { .. }) && matches!(c.segs[2], Seg::Cubic { .. }));

    // two corners: a click on the first does not close (no area), C makes the line open
    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    r.click(at(40.0, 10.0));
    r.key(Key::C);
    let c = r.drawn();
    assert!(!c.closed && c.segs.len() == 1);

    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    r.double_click(at(40.0, 10.0));
    assert_eq!(r.drawn().segs.len(), 1);

    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    r.click(at(40.0, 10.0));
    r.right_click(at(70.0, 10.0));
    assert_eq!(
        r.drawn().segs.len(),
        1,
        "the right-click ends the path where it is"
    );
}

/// A drag from the first node of two corners does what a click there does (#255 review): the closed shape would have no
/// area, so it places a node (smooth, by the drag) instead of closing the two corners into a lens.
#[test]
fn a_drag_from_the_first_of_two_corners_places_a_node_as_a_click_would() {
    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    r.click(at(40.0, 10.0));
    r.drag_with(at(10.0, 10.0), at(10.0, 0.0), Modifiers::NONE);
    assert!(r.app.doc.data().loops.is_empty(), "nothing closed");
    let nodes = &r.app.canvas.pen.nodes;
    assert_eq!(nodes.len(), 3, "a third node, on the first");
    assert!(near(nodes[2].p, [10.0, 10.0]) && nodes[2].handle_out().is_some());
    r.key(Key::Enter);
    let c = r.drawn();
    assert!(!c.closed && c.segs.len() == 2);
}

#[test]
fn esc_drops_the_nodes_without_a_shape_or_an_undo_step() {
    let mut r = Rig::path();
    let could_undo = r.app.doc.can_undo(patiocnc_core::history::Scope::All);
    r.click(at(10.0, 10.0));
    r.drag_with(at(40.0, 10.0), at(50.0, 20.0), Modifiers::NONE);
    r.esc();
    assert!(r.app.canvas.pen.is_empty());
    assert!(r.app.doc.data().loops.is_empty());
    assert_eq!(
        r.app.canvas.mode,
        Mode::Path,
        "the first Esc drops the nodes, the tool stays"
    );
    assert_eq!(
        r.app.doc.can_undo(patiocnc_core::history::Scope::All),
        could_undo
    );
    // Enter and C with nothing placed make nothing; the next Esc leaves the tool
    r.key(Key::Enter);
    r.key(Key::C);
    assert!(r.app.doc.data().loops.is_empty());
    r.esc();
    assert_eq!(r.app.canvas.mode, Mode::Select);
}

#[test]
fn shift_keeps_nodes_and_handles_to_eight_directions_and_alt_leaves_the_grid() {
    let mut r = Rig::path();
    r.app.canvas.snap.snap_on = true;
    r.app.canvas.snap.snap_mm = 1.0;
    r.click(at(50.3, 60.4));
    r.click_with(at(70.2, 62.1), Modifiers::SHIFT);
    r.click_with(at(70.6, 80.4), Modifiers::SHIFT | Modifiers::ALT);
    let p: Vec<_> = r.app.canvas.pen.nodes.iter().map(|n| n.p).collect();
    assert!(near(p[0], [50.0, 60.0]), "on the grid: {p:?}");
    assert!(near(p[1], [70.0, 60.0]), "level with the first: {p:?}");
    assert!(near(p[2], [70.0, 80.4]), "vertical, off the grid: {p:?}");
    // with Shift the press is level with the last node, and the handle dragged out stays level with its node
    r.drag_with(at(90.0, 80.0), at(97.3, 82.2), Modifiers::SHIFT);
    let n = r.app.canvas.pen.nodes[3];
    assert!(near(n.p, [90.0, 80.4]), "{n:?}");
    assert!(n.out.is_some_and(|h| near(h, [97.0, 80.4])), "{n:?}");
}

/// A drawn native shape saves with its curve (`cv`, no points) and opens again with the same segments.
#[test]
fn a_drawn_path_saves_as_a_curve_and_opens_with_the_same_segments() {
    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    r.drag_with(at(40.0, 10.0), at(50.0, 20.0), Modifiers::NONE);
    r.click(at(40.0, 40.0));
    r.key(Key::C);
    let drawn = r.drawn();
    assert!(drawn.closed);

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("patio-path-tool-{unique}"));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("drawn.patio");
    let path = file.display().to_string();
    assert!(r.app.write_project(&path));
    let text = std::fs::read_to_string(&file).expect("written");
    let json: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(json["v"], patiocnc_core::persistence::CURRENT_VERSION);
    let shape = &json["data"]["loops"][0];
    assert!(
        shape.get("cv").is_some() && shape.get("pts").is_none(),
        "{shape}"
    );

    let mut b = crate::app::App::new(None);
    b.open(&path);
    assert_eq!(b.ui.error, None);
    let l = &b.doc.data().loops;
    assert_eq!(l.len(), 1);
    assert_eq!(contour_of(&b.doc, l[0].id), Some(&drawn));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A path half drawn in one project is not carried into the next (review of #255): the nodes go with the project, as the
/// Line tool's points do, and the next path starts afresh.
#[test]
fn a_new_project_drops_the_nodes_placed_in_the_old_one() {
    let mut r = Rig::path();
    r.click(at(10.0, 10.0));
    r.click(at(40.0, 10.0));
    r.app.new_project();
    assert!(r.app.canvas.pen.is_empty(), "no nodes from the old project");
    r.click(at(10.0, 40.0));
    r.click(at(40.0, 40.0));
    r.key(Key::Enter);
    // the new project fits its view, so the two clicks are wherever they land now: one line between them, nothing more
    let c = r.drawn();
    assert_eq!(c.segs.len(), 1, "{c:?}");
    assert!((c.start[1] - c.end()[1]).abs() < 1e-6, "{c:?}");
}

/// A right-click while the drag that closes the path runs opens it again, as Esc puts back other drags, and Enter, C and O wait for the
/// button: none of them makes a shape with the handle of a closing that did not happen.
#[test]
fn a_right_click_or_a_key_during_a_closing_drag_makes_no_shape() {
    let mut r = Rig::path();
    for p in [at(20.0, 20.0), at(80.0, 20.0), at(80.0, 60.0)] {
        r.click(p);
    }
    let before = r.app.canvas.pen.clone();
    r.drag_to(at(20.0, 20.0), at(30.0, 5.0));
    let dragged = r.app.canvas.pen.clone();
    assert!(dragged.drag.is_some_and(|d| d.close));
    for k in [Key::Enter, Key::C, Key::O] {
        r.key(k);
        assert_eq!(r.app.canvas.pen, dragged, "{k:?}");
    }
    r.right_click(at(30.0, 5.0));
    assert_eq!(r.app.canvas.pen, before);
    r.release(at(30.0, 5.0));
    assert_eq!(r.app.canvas.pen, before);
    assert!(r.app.doc.data().loops.is_empty());
}

/// Closing with the arc by a press-drag on the first node: while the button is down the tool is out of arc mode and its hint
/// is a drag's, not "click a point it passes through"; the release makes the closed shape.
#[test]
fn closing_an_arc_by_a_press_drag_leaves_arc_mode_and_says_what_the_drag_does() {
    let mut r = Rig::path();
    r.click(at(20.0, 20.0));
    r.click(at(80.0, 20.0));
    r.click(at(80.0, 60.0));
    r.key(Key::O);
    r.click(at(40.0, 60.0));
    assert!(r.app.canvas.pen.via.is_some());
    r.drag_to(at(20.0, 20.0), at(30.0, 5.0));
    let pen = &r.app.canvas.pen;
    assert!(pen.drag.is_some_and(|d| d.close));
    assert!(!pen.arc && pen.via.is_none());
    assert!((of(Mode::Path).hooks.hint)(&r.app).starts_with(patiocnc_core::i18n::tr("Shift")));
    r.release(at(30.0, 5.0));
    let c = r.drawn();
    assert!(c.closed && matches!(c.segs[2], Seg::Arc { .. }), "{c:?}");
}

/// The pointer lost with the button down (egui reports no drag and no release): the drag ends. A path it was closing is open
/// again with its arc's through-point; a node it was bending stays.
#[test]
fn a_lost_pointer_ends_the_path_drag_and_makes_nothing() {
    let mut r = Rig::path();
    for p in [at(20.0, 20.0), at(80.0, 20.0), at(80.0, 60.0)] {
        r.click(p);
    }
    r.key(Key::O);
    r.click(at(40.0, 60.0));
    let before = r.app.canvas.pen.clone();
    r.drag_to(at(20.0, 20.0), at(30.0, 5.0));
    assert!(r.app.canvas.pen.drag.is_some());
    lose(&mut r);
    assert_eq!(r.app.canvas.pen, before);
    assert!(r.app.doc.data().loops.is_empty(), "nothing made");

    r.key(Key::O);
    r.drag_to(at(60.0, 80.0), at(70.0, 90.0));
    let bent = r.app.canvas.pen.nodes.last().copied();
    lose(&mut r);
    let pen = &r.app.canvas.pen;
    assert!(pen.drag.is_none() && pen.nodes.len() == 4);
    assert_eq!(pen.nodes.last().copied(), bent);
}

/// Another widget takes the drag over, as egui does when the window loses the pointer.
fn lose(r: &mut Rig) {
    r.ctx.stop_dragging();
    r.app.canvas.press = None;
    r.frame(vec![Event::PointerGone]);
    r.frame(vec![]);
}
