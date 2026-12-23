//! The Path tool's arcs and typed values (CV2d increment 4): O makes the next segment a three-point arc (a click through,
//! a click at its end), the preview is the commit, closing can take the arc; typed lengths and angles place nodes.
use super::*;
use crate::app::View;
use crate::canvas::snap::Keys;
use crate::canvas::tools::path::preview_contour;
use patiocnc_core::commands::curves::contour_of;
use patiocnc_core::curve::{Contour, Seg};

fn view() -> View {
    View {
        scale: 2.0,
        offset: Vec2::new(0.0, 700.0),
        origin: Pos2::new(8.0, 8.0),
    }
}

fn drawn(r: &Rig) -> Contour {
    let l = &r.app.doc.data().loops;
    assert_eq!(l.len(), 1, "one shape");
    contour_of(&r.app.doc, l[0].id).expect("a curve").clone()
}

fn hint(r: &Rig) -> &'static str {
    (crate::canvas::tools::of(Mode::Path).hooks.hint)(&r.app)
}

/// The arc's end node's segment passes through `m`.
fn through(c: &Contour, i: usize, m: [f64; 2]) -> bool {
    matches!(c.segs[i], Seg::Arc { .. })
        && c.nearest(m).is_some_and(|n| n.seg == i && n.dist < 1e-9)
}

#[test]
fn o_then_two_clicks_make_a_three_point_arc_and_the_next_segment_is_a_line() {
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Path);
    r.click(at(10.0, 10.0));
    assert!(hint(&r).contains("O: arc"));
    r.key(Key::O);
    assert!(r.app.canvas.pen.arc && hint(&r).starts_with("Arc: click a point it passes through"));
    // the through-point is not a node
    r.click(at(25.0, 25.0));
    assert_eq!(r.app.canvas.pen.nodes.len(), 1);
    assert_eq!(r.app.canvas.pen.via, Some([25.0, 25.0]));
    assert!(hint(&r).starts_with("Arc: click its end"));
    // the preview with the pointer at the end is the shape that click makes
    let shown =
        preview_contour(&r.app, &view(), Some([40.0, 10.0]), Keys::default()).expect("a preview");
    r.click(at(40.0, 10.0));
    assert!(
        !r.app.canvas.pen.arc && r.app.canvas.pen.via.is_none(),
        "one arc, then lines"
    );
    r.click(at(60.0, 10.0));
    r.key(Key::Enter);
    let c = drawn(&r);
    assert_eq!(c.segs[..1], shown.segs[..]);
    assert!(through(&c, 0, [25.0, 25.0]), "{c:?}");
    assert_eq!(c.segs[1], Seg::Line { to: [60.0, 10.0] });
    assert_eq!(c.circle(), None);
    // O twice is a line again
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Path);
    r.click(at(10.0, 10.0));
    r.key(Key::O);
    r.click(at(20.0, 20.0));
    r.key(Key::O);
    assert!(!r.app.canvas.pen.arc && r.app.canvas.pen.via.is_none());
    r.click(at(30.0, 10.0));
    r.key(Key::Enter);
    assert_eq!(drawn(&r).segs, vec![Seg::Line { to: [30.0, 10.0] }]);
}

#[test]
fn an_arc_can_close_the_path_and_its_end_can_take_a_handle() {
    // closing by a click on the first node with the through-point placed
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Path);
    r.click(at(10.0, 10.0));
    r.click(at(50.0, 10.0));
    r.key(Key::O);
    r.click(at(30.0, 30.0));
    r.click(at(10.0, 10.0));
    let c = drawn(&r);
    assert!(
        c.closed && c.segs.len() == 2 && through(&c, 1, [30.0, 30.0]),
        "{c:?}"
    );
    r.app.do_undo();
    // C closes with the arc too; a drag at an arc's end gives that node its handle
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Path);
    r.click(at(10.0, 10.0));
    r.key(Key::O);
    r.click(at(30.0, 30.0));
    r.drag_with(at(50.0, 10.0), at(60.0, 0.0), Modifiers::NONE);
    r.click(at(80.0, 10.0));
    r.key(Key::O);
    r.click(at(45.0, -20.0));
    r.key(Key::C);
    let c = drawn(&r);
    assert!(
        c.closed && through(&c, 0, [30.0, 30.0]) && through(&c, 2, [45.0, -20.0]),
        "{c:?}"
    );
    assert_eq!(
        c.segs[1],
        Seg::Cubic {
            c1: [60.0, 0.0],
            c2: [80.0, 10.0],
            to: [80.0, 10.0]
        }
    );
}

#[test]
fn typed_lengths_and_angles_place_the_paths_nodes() {
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Path);
    let typed = |r: &mut Rig, a: &str, b: &str| {
        r.frame(vec![Event::PointerMoved(at(100.0, 100.0))]);
        r.frame(vec![Event::Text(a.into())]);
        r.key(Key::Tab);
        r.frame(vec![Event::Text(b.into())]);
        r.key(Key::Enter);
    };
    typed(&mut r, "10", "20");
    assert_eq!(r.app.canvas.pen.nodes.len(), 1);
    assert!(r.app.canvas.dyn_in.is_none());
    // 30 long at 0°, then 10 long at 90°
    typed(&mut r, "30", "0");
    typed(&mut r, "10", "90");
    assert_eq!(
        r.app.canvas.pen.nodes.len(),
        3,
        "{:?}",
        r.app.canvas.pen.nodes
    );
    // the panel's field lets go of the keyboard once it is gone (a frame later), then Enter ends the path
    r.frame(vec![]);
    r.key(Key::Enter);
    let c = drawn(&r);
    let ends: Vec<[f64; 2]> = c.segs.iter().map(|s| s.to()).collect();
    assert!(
        (c.start[0] - 10.0).abs() < 1e-9 && (c.start[1] - 20.0).abs() < 1e-9,
        "{c:?}"
    );
    assert!(
        (ends[0][0] - 40.0).abs() < 1e-9 && (ends[1][1] - 30.0).abs() < 1e-9,
        "{ends:?}"
    );
}

/// Enter on a typed value that cannot be read places nothing and goes back to that field; typed right, Enter places it.
#[test]
fn enter_goes_back_to_a_typed_value_that_cannot_be_read() {
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Path);
    r.frame(vec![Event::PointerMoved(at(100.0, 100.0))]);
    r.frame(vec![Event::Text("1".into())]);
    r.frame(vec![]);
    r.frame(vec![Event::Text("2x".into())]);
    r.key(Key::Tab);
    r.frame(vec![Event::Text("20".into())]);
    r.key(Key::Enter);
    assert!(r.app.canvas.pen.nodes.is_empty(), "nothing placed");
    let d = r.app.canvas.dyn_in.as_ref().expect("still open");
    assert_eq!((d.active, d.vals.join("|").as_str()), (0, "12x|20"));
    r.frame(vec![]);
    r.key(Key::Backspace);
    r.key(Key::Enter);
    assert!(r.app.canvas.dyn_in.is_none());
    let (zx, zy) = r.app.doc.data().stock.work_zero_xy();
    let n = r.app.canvas.pen.nodes.first().expect("placed");
    assert_eq!(n.p, [zx + 12.0, zy + 20.0]);
}
