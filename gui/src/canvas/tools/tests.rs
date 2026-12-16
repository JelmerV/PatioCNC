//! The canvas tool registry: its contract, the step rules it carries, and the tools that have moved into it, driven through the
//! canvas as a user would (pointer events, Esc).
use super::*;
use crate::app::Step;
use crate::canvas::{canvas, handle_keys};
use eframe::egui::{Event, Key, Modifiers, Pos2, Rect, Vec2};
use patiocnc_core::workflow::{canvas_policy, STEPS};

/// Every mode, checked by the compiler: a new mode does not build until it is listed here (and then needs a registry entry).
fn all_modes() -> Vec<Mode> {
    let all = vec![
        Mode::Select,
        Mode::Node,
        Mode::Line,
        Mode::Rect,
        Mode::Ellipse,
        Mode::Polygon,
        Mode::Point,
        Mode::Text,
        Mode::Trim,
        Mode::Measure,
    ];
    for m in &all {
        match m {
            Mode::Select
            | Mode::Node
            | Mode::Line
            | Mode::Rect
            | Mode::Ellipse
            | Mode::Polygon
            | Mode::Point
            | Mode::Text
            | Mode::Trim
            | Mode::Measure => {}
        }
    }
    all
}

#[test]
fn every_mode_has_one_tool_with_a_stable_unique_id() {
    let modes = all_modes();
    assert_eq!(TOOLS.len(), modes.len());
    for m in modes {
        assert_eq!(TOOLS.iter().filter(|t| t.mode == m).count(), 1, "{m:?}");
        assert_eq!(of(m).mode, m);
    }
    let mut ids: Vec<_> = TOOLS.iter().map(|t| t.id).collect();
    assert!(ids
        .iter()
        .all(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase())));
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), TOOLS.len(), "duplicate id");
}

/// The step rules as they were before the registry: Design allows every tool; Operations (with or without Arrange) and Export
/// keep only Select and Measure.
#[test]
fn the_steps_allow_the_tools_they_allowed_before() {
    for step in STEPS {
        for arrange in [false, true] {
            let p = canvas_policy(step, arrange);
            let allowed: Vec<_> = TOOLS
                .iter()
                .filter(|t| (t.allowed)(&p))
                .map(|t| t.id)
                .collect();
            let want: Vec<_> = match step {
                Step::Design => TOOLS.iter().map(|t| t.id).collect(),
                Step::Operations | Step::Export => vec!["select", "measure"],
            };
            assert_eq!(allowed, want, "{step:?} arrange {arrange}");
        }
    }
}

/// The drawing tools start from an empty selection; Select and Edit points keep it (Edit points edits the selected shape). The
/// list is the one `set_mode` had before the registry, so a changed `clears_selection` flag fails here.
#[test]
fn picking_a_placing_tool_clears_the_selection() {
    let clearing = [
        Mode::Line,
        Mode::Rect,
        Mode::Ellipse,
        Mode::Polygon,
        Mode::Point,
        Mode::Text,
        Mode::Trim,
        Mode::Measure,
    ];
    for m in all_modes() {
        let mut r = Rig::new();
        let id = r.line([10.0, 10.0], [60.0, 10.0]);
        r.app.doc.set_selection([id].into_iter().collect());
        r.app.choose_tool(m);
        let cleared = r.app.doc.selection().is_empty();
        assert_eq!(cleared, clearing.contains(&m), "{m:?}");
    }
}

/// The modes the canvas's interaction match, `hover_target` and the hint line leave to the registry (an empty arm each) are
/// answered only through their hooks: without them the tool would do nothing and say nothing.
#[test]
fn the_tools_the_match_leaves_out_have_hooks() {
    for m in [
        Mode::Line,
        Mode::Rect,
        Mode::Ellipse,
        Mode::Polygon,
        Mode::Point,
        Mode::Text,
        Mode::Measure,
        Mode::Trim,
    ] {
        assert!(hooks(m).is_some(), "{m:?}");
    }
}

/// A right-click is Esc in every tool but Line, which ends or drops the line with it.
#[test]
fn a_right_click_is_esc_except_where_the_tool_uses_it() {
    let own: Vec<_> = TOOLS
        .iter()
        .filter(|t| !t.right_click_is_esc)
        .map(|t| t.id)
        .collect();
    assert_eq!(own, ["line"]);

    // Measure: Esc drops the measured points, and the tool stays
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Measure);
    r.click(at(10.0, 20.0));
    r.click(at(40.0, 20.0));
    r.right_click(at(70.0, 20.0));
    assert!(r.app.canvas.measure.is_empty());
    assert_eq!(r.app.canvas.mode, Mode::Measure);

    // Line: the right-click drops the point it has placed, and nothing more (an Esc after it would leave the tool)
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Line);
    r.click(at(10.0, 20.0));
    assert_eq!(r.app.canvas.poly.len(), 1);
    r.right_click(at(70.0, 20.0));
    assert!(r.app.canvas.poly.is_empty());
    assert_eq!(r.app.canvas.mode, Mode::Line);
    // with two points it makes the line (and making a shape goes back to Select, as Enter does)
    r.click(at(10.0, 20.0));
    r.click(at(40.0, 20.0));
    r.right_click(at(70.0, 20.0));
    assert_eq!(r.app.doc.data().loops.len(), 1, "the line is made");
    assert!(r.app.canvas.poly.is_empty());
}

/// `dispatch` answers with the tool the frame started with, not one picked during the frame.
#[test]
fn the_frame_s_events_go_to_the_tool_it_started_with() {
    let mut r = Rig::new();
    let view = crate::app::View {
        scale: 2.0,
        offset: Vec2::new(0.0, 700.0),
        origin: Pos2::new(8.0, 8.0),
    };
    let f = ToolFrame {
        view: &view,
        hover: Some([10.0, 20.0]),
        pointer: Some([10.0, 20.0]),
        keys: Keys::default(),
        press: None,
        tol: 3.0,
    };
    let ctx = egui::Context::default();
    // picked during the frame, after a frame that started in Select: not routed, nothing measured
    r.app.canvas.mode = Mode::Measure;
    assert!(!dispatch(
        &ctx,
        &mut r.app,
        Mode::Select,
        &f,
        &[CanvasEvent::Click { double: false }]
    ));
    assert!(r.app.canvas.measure.is_empty());
    // the frame started in Measure: its click is a point even when the mode has changed since
    r.app.canvas.mode = Mode::Select;
    assert!(dispatch(
        &ctx,
        &mut r.app,
        Mode::Measure,
        &f,
        &[CanvasEvent::Click { double: false }]
    ));
    assert_eq!(r.app.canvas.measure, vec![[10.0, 20.0]]);
}

struct Rig {
    app: crate::app::App,
    ctx: egui::Context,
    t: f64,
}

/// Screen position of a point of the drawing: 2 px per mm, world (x, y) at screen (2x + 8, 708 - 2y) (the panel's 8 px margin).
fn at(x: f64, y: f64) -> Pos2 {
    Pos2::new((2.0 * x + 8.0) as f32, (708.0 - 2.0 * y) as f32)
}

impl Rig {
    fn new() -> Self {
        let mut app = crate::app::App::new(None);
        app.edit(None, |d| d.loops.clear());
        app.canvas.snap.snap_on = false;
        app.canvas.snap.osnap_on = false;
        app.canvas.fit_pending = false;
        app.canvas.view_touched = true;
        app.canvas.scale = 2.0;
        app.canvas.offset = Vec2::new(0.0, 700.0);
        Self {
            app,
            ctx: egui::Context::default(),
            t: 0.0,
        }
    }
    /// A straight open line, through the document's own command.
    fn line(&mut self, a: [f64; 2], b: [f64; 2]) -> patiocnc_core::ids::ObjectId {
        let l = patiocnc_core::shapes::new_poly(&[a, b], false, None).expect("a line");
        self.app.add_loop(l);
        self.app.doc.data().loops.last().expect("added").id
    }
    /// One frame of the keys and then the canvas, as `main` runs them.
    fn frame(&mut self, events: Vec<Event>) {
        self.frame_out(events);
    }
    /// [`Rig::frame`], with the texts the frame painted.
    fn frame_out(&mut self, events: Vec<Event>) -> Vec<String> {
        self.t += 0.1;
        let out = crate::headless::run_ui(
            &self.ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                time: Some(self.t),
                events,
                ..Default::default()
            },
            |ui| {
                handle_keys(ui.ctx(), &mut self.app);
                egui::CentralPanel::default().show(ui, |ui| canvas(ui, &mut self.app));
            },
        );
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }
    fn click(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        // past the double-click time, so the next click is a click of its own
        self.t += 1.0;
    }
    fn right_click(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(vec![]);
        self.t += 1.0;
    }
    fn esc(&mut self) {
        self.key(Key::Escape);
    }
    fn key(&mut self, key: Key) {
        self.frame(vec![Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }
    fn double_click(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        for _ in 0..2 {
            for pressed in [true, false] {
                self.frame(vec![Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }
        self.t += 1.0;
    }
    /// Presses at `a`, moves to `b` and stops there with the button still down; the texts of that last frame.
    fn drag_to(&mut self, a: Pos2, b: Pos2) -> Vec<String> {
        self.frame(vec![Event::PointerMoved(a)]);
        self.frame(vec![Event::PointerButton {
            pos: a,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        self.frame(vec![Event::PointerMoved(a + (b - a) * 0.5)]);
        self.frame_out(vec![Event::PointerMoved(b)])
    }
    fn release(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        self.t += 1.0;
    }
}

#[test]
fn measure_takes_two_points_and_the_next_click_starts_again() {
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Measure);
    r.click(at(10.0, 20.0));
    r.click(at(40.0, 60.0));
    assert_eq!(r.app.canvas.measure, vec![[10.0, 20.0], [40.0, 60.0]]);
    r.click(at(5.0, 5.0));
    assert_eq!(r.app.canvas.measure, vec![[5.0, 5.0]]);
    assert!(r.app.doc.data().loops.is_empty(), "measuring draws nothing");
    assert_eq!(
        (hooks(Mode::Measure).expect("registered").hint)(&r.app),
        patiocnc_core::i18n::tr(
            "Click two points \u{b7} Shift locks to X or Y \u{b7} Alt or Ctrl: no snapping \u{b7} Esc clears"
        )
    );
}

/// Esc drops what is pending, one thing per press, in the order it did before the registry: the measured points (which stay
/// when another tool is picked) go before the selection, and the selection before the tool.
#[test]
fn esc_clears_the_measurement_before_the_selection_and_then_the_tool() {
    let mut r = Rig::new();
    let id = r.line([10.0, 80.0], [60.0, 80.0]);
    r.app.choose_tool(Mode::Measure);
    r.click(at(10.0, 20.0));
    r.click(at(40.0, 20.0));
    r.app.choose_tool(Mode::Select);
    r.app.doc.set_selection([id].into_iter().collect());
    assert_eq!(r.app.canvas.measure.len(), 2, "kept across a tool change");
    r.esc();
    assert!(r.app.canvas.measure.is_empty());
    assert!(r.app.doc.selection().contains(&id), "one thing per Esc");
    r.esc();
    assert!(r.app.doc.selection().is_empty());

    r.app.choose_tool(Mode::Measure);
    r.click(at(10.0, 20.0));
    r.esc();
    assert!(r.app.canvas.measure.is_empty());
    assert_eq!(r.app.canvas.mode, Mode::Measure, "the points went first");
    r.esc();
    assert_eq!(r.app.canvas.mode, Mode::Select);
}

#[test]
fn trim_removes_the_clicked_piece_in_one_step_and_extend_runs_an_end_on() {
    let mut r = Rig::new();
    r.line([0.0, 50.0], [100.0, 50.0]);
    r.line([50.0, 0.0], [50.0, 100.0]);
    r.app.choose_tool(Mode::Trim);
    let steps = r.app.doc.history().undo_len();
    r.click(at(20.0, 50.0));
    assert_eq!(r.app.doc.history().undo_len(), steps + 1, "one step");
    // what is left of the horizontal line runs from the crossing to its right end
    let horizontal: Vec<_> = r
        .app
        .doc
        .data()
        .loops
        .iter()
        .filter_map(patiocnc_core::shapes::bbox)
        .filter(|b| (b[3] - b[1]).abs() < 1e-6)
        .collect();
    assert_eq!(horizontal.len(), 1, "{horizontal:?}");
    assert!((horizontal[0][0] - 50.0).abs() < 1e-3 && (horizontal[0][2] - 100.0).abs() < 1e-3);
    assert_eq!(r.app.canvas.mode, Mode::Trim, "the tool stays");

    // a click where nothing is changes nothing
    let steps = r.app.doc.history().undo_len();
    r.click(at(20.0, 90.0));
    assert_eq!(r.app.doc.history().undo_len(), steps);

    // Extend: an open end runs on to the next shape
    let mut r = Rig::new();
    let short = r.line([0.0, 50.0], [30.0, 50.0]);
    r.line([50.0, 0.0], [50.0, 100.0]);
    r.app.choose_tool(Mode::Trim);
    r.app.canvas.shapes.trim_extend = true;
    r.click(at(28.0, 50.0));
    let b = r
        .app
        .doc
        .data()
        .loops
        .iter()
        .find(|l| l.id == short)
        .and_then(patiocnc_core::shapes::bbox)
        .expect("extended in place");
    assert!((b[2] - 50.0).abs() < 1e-3, "{b:?}");
}

/// The step rules still apply: Operations has no Trim (back to Select) but keeps Measure.
#[test]
fn operations_leaves_trim_for_select_and_keeps_measure() {
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Trim);
    r.app.ui.step = Step::Operations;
    r.frame(vec![]);
    assert_eq!(r.app.canvas.mode, Mode::Select);
    r.app.choose_tool(Mode::Measure);
    r.click(at(10.0, 10.0));
    assert_eq!(r.app.canvas.mode, Mode::Measure);
    assert_eq!(r.app.canvas.measure.len(), 1);
}

/// Hit precedence: the Array window's path pick takes the click before the active tool.
#[test]
fn a_path_pick_takes_the_click_before_the_tool() {
    let mut r = Rig::new();
    let id = r.line([10.0, 40.0], [90.0, 40.0]);
    r.app.choose_tool(Mode::Measure);
    r.app.tools.array.open = true;
    r.app.tools.array.picking = true;
    r.click(at(50.0, 40.0));
    assert_eq!(r.app.tools.array.path, Some(id));
    assert!(r.app.canvas.measure.is_empty(), "the tool did not see it");
    r.click(at(50.0, 40.0));
    assert_eq!(
        r.app.canvas.measure.len(),
        1,
        "after the pick the tool has the clicks again"
    );
}

/// A dragged rectangle: its size beside the pointer while the button is down, then one shape in one step, selected, and the
/// canvas back in Select.
#[test]
fn a_dragged_rectangle_shows_its_size_and_is_one_step() {
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Rect);
    let steps = r.app.doc.history().undo_len();
    let texts = r.drag_to(at(10.0, 10.0), at(40.0, 30.0));
    assert!(texts.iter().any(|t| t == "30 mm × 20 mm"), "{texts:?}");
    assert!(
        r.app.doc.data().loops.is_empty(),
        "nothing before the release"
    );
    r.release(at(40.0, 30.0));
    let loops = &r.app.doc.data().loops;
    assert_eq!(loops.len(), 1);
    let b = patiocnc_core::shapes::bbox(&loops[0]).expect("a box");
    assert!(
        (b[0] - 10.0).abs() < 1e-6 && (b[3] - 30.0).abs() < 1e-6,
        "{b:?}"
    );
    assert_eq!(r.app.doc.history().undo_len(), steps + 1, "one step");
    assert!(r.app.doc.selection().contains(&loops[0].id));
    assert_eq!(r.app.canvas.mode, Mode::Select);
    assert!(matches!(r.app.canvas.drag, crate::app::Drag::None));
}

/// The Drill point tool: a click places a point and the tool stays; its grid is a drag that makes every hole in one step.
#[test]
fn drill_points_stay_in_the_tool_and_a_grid_is_one_step() {
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Point);
    r.click(at(10.0, 10.0));
    r.click(at(20.0, 10.0));
    assert_eq!(r.app.doc.data().loops.len(), 2);
    assert!(r.app.doc.selection().is_empty());
    assert_eq!(r.app.canvas.mode, Mode::Point, "the tool stays");

    r.app.canvas.shapes.point_grid = true;
    r.app.canvas.shapes.grid_cols = 3.0;
    r.app.canvas.shapes.grid_rows = 2.0;
    let steps = r.app.doc.history().undo_len();
    let texts = r.drag_to(at(10.0, 40.0), at(50.0, 60.0));
    assert!(
        texts.iter().any(|t| t == "6 holes, 40 mm × 20 mm"),
        "{texts:?}"
    );
    r.release(at(50.0, 60.0));
    assert_eq!(r.app.doc.data().loops.len(), 8);
    assert_eq!(r.app.doc.history().undo_len(), steps + 1);
    assert_eq!(r.app.canvas.mode, Mode::Point);
}

/// Line: each click is a point and the length of the next segment shows beside the pointer; Enter ends the line open, C closes
/// it, a double click ends it where it was clicked. Esc drops the points before anything else.
#[test]
fn line_points_end_with_enter_close_with_c_and_stop_at_a_double_click() {
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Line);
    r.click(at(10.0, 10.0));
    r.click(at(40.0, 10.0));
    let texts = r.frame_out(vec![Event::PointerMoved(at(40.0, 50.0))]);
    assert!(texts.iter().any(|t| t == "40 mm"), "{texts:?}");
    r.key(Key::Enter);
    let l = &r.app.doc.data().loops;
    assert_eq!(l.len(), 1);
    assert!(!l[0].closed());
    assert_eq!(
        r.app.canvas.mode,
        Mode::Select,
        "a shape made hands back to Select"
    );

    r.app.choose_tool(Mode::Line);
    for p in [at(10.0, 60.0), at(40.0, 60.0), at(40.0, 90.0)] {
        r.click(p);
    }
    r.key(Key::C);
    assert_eq!(r.app.doc.data().loops.len(), 2);
    assert!(r.app.doc.data().loops[1].closed());

    r.app.choose_tool(Mode::Line);
    r.click(at(60.0, 10.0));
    r.double_click(at(90.0, 10.0));
    assert_eq!(r.app.doc.data().loops.len(), 3);
    let b = patiocnc_core::shapes::bbox(&r.app.doc.data().loops[2]).expect("a box");
    assert!(
        (b[0] - 60.0).abs() < 1e-6 && (b[2] - 90.0).abs() < 1e-6,
        "{b:?}"
    );

    // Esc: the points first, then the tool; Enter and C with nothing placed make nothing
    r.app.choose_tool(Mode::Line);
    r.click(at(60.0, 60.0));
    r.esc();
    assert!(r.app.canvas.poly.is_empty());
    assert_eq!(r.app.canvas.mode, Mode::Line);
    r.key(Key::Enter);
    r.key(Key::C);
    assert_eq!(r.app.doc.data().loops.len(), 3);
    r.esc();
    assert_eq!(r.app.canvas.mode, Mode::Select);
}

/// Text: the window opens with the tool and a click sets where the text starts; along a shape the click picks the shape instead.
#[test]
fn a_text_click_places_the_text_or_picks_the_shape_it_follows() {
    let mut r = Rig::new();
    r.app.add_loop(patiocnc_core::shapes::new_rect(
        [10.0, 70.0],
        [90.0, 90.0],
        0.0,
        None,
    ));
    let id = r.app.doc.data().loops[0].id;
    r.app.choose_tool(Mode::Text);
    assert!(r.app.tools.text.open);
    r.click(at(20.0, 30.0));
    assert_eq!(r.app.tools.text.pos, Some([20.0, 30.0]));
    assert!(
        r.app.doc.data().loops.len() == 1,
        "placing makes nothing yet"
    );

    r.app.tools.text.flow = patiocnc_core::text::Flow::Shape;
    r.click(at(50.0, 70.0));
    assert_eq!(r.app.tools.text.pos, Some([20.0, 30.0]), "the place stays");
    assert!(r.app.doc.selection().contains(&id));
    assert!(!r.app.tools.text.path.is_empty());
}

/// Operations and Export have no drawing tools: a drawing tool left active goes back to Select.
#[test]
fn the_drawing_tools_leave_for_select_outside_design() {
    for m in [
        Mode::Line,
        Mode::Rect,
        Mode::Ellipse,
        Mode::Polygon,
        Mode::Point,
        Mode::Text,
    ] {
        let mut r = Rig::new();
        r.app.choose_tool(m);
        r.app.ui.step = Step::Operations;
        r.click(at(10.0, 10.0));
        assert_eq!(r.app.canvas.mode, Mode::Select, "{m:?}");
        assert!(r.app.doc.data().loops.is_empty(), "{m:?}");
    }
}
