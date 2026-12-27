//! The canvas tool registry: its contract, the step rules it carries, and the tools that have moved into it, driven through the
//! canvas as a user would (pointer events, Esc).
use super::*;
use crate::app::Step;
use crate::canvas::{canvas, handle_keys};
use eframe::egui::{Event, Key, Modifiers, Pos2, Rect, Vec2};
use patiocnc_core::selection::Selection;
use patiocnc_core::workflow::{canvas_policy, STEPS};

/// Every mode, checked by the compiler: a new mode does not build until it is listed here (and then needs a registry entry).
fn all_modes() -> Vec<Mode> {
    let all = vec![
        Mode::Select,
        Mode::Node,
        Mode::Line,
        Mode::Path,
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
            | Mode::Path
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
        Mode::Path,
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

/// A right-click is Esc in every tool but Line and Path, which end or drop the line or path with it.
#[test]
fn a_right_click_is_esc_except_where_the_tool_uses_it() {
    let own: Vec<_> = TOOLS
        .iter()
        .filter(|t| !t.right_click_is_esc)
        .map(|t| t.id)
        .collect();
    assert_eq!(own, ["line", "path"]);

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
        labels: &[],
        view: &view,
        hover: Some([10.0, 20.0]),
        pointer: Some([10.0, 20.0]),
        keys: Keys::default(),
        mods: Modifiers::NONE,
        policy: canvas_policy(Step::Design, false),
        press: None,
        press_at: None,
        interact_at: None,
        latest_at: None,
        tol: 3.0,
    };
    let ctx = egui::Context::default();
    // picked during the frame, after a frame that started in Select: Select has the click, nothing is measured
    r.app.canvas.mode = Mode::Measure;
    dispatch(
        &ctx,
        &mut r.app,
        Mode::Select,
        &f,
        &[CanvasEvent::Click { double: false }],
    );
    assert!(r.app.canvas.measure.is_empty());
    // the frame started in Measure: its click is a point even when the mode has changed since
    r.app.canvas.mode = Mode::Select;
    dispatch(
        &ctx,
        &mut r.app,
        Mode::Measure,
        &f,
        &[CanvasEvent::Click { double: false }],
    );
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
    /// A rectangle drawn through the document's own command; its id.
    fn rect(&mut self, a: [f64; 2], b: [f64; 2]) -> patiocnc_core::ids::ObjectId {
        self.app
            .add_loop(patiocnc_core::shapes::new_rect(a, b, 0.0, None));
        self.app.doc.data().loops.last().expect("added").id
    }
    /// The points of shape `id`.
    fn points(&self, id: patiocnc_core::ids::ObjectId) -> Vec<[f64; 2]> {
        let l = self.app.doc.data().loops.iter().find(|l| l.id == id);
        patiocnc_core::shapes::points(l.expect("the shape"))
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
        (hooks(Mode::Measure).hint)(&r.app),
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

/// Esc ends whichever tool is open first, through the registry: the tool host's and every one of `WINDOWS`
/// (Surface and Relief from shapes included); the selection stays for the next press.
#[test]
fn esc_closes_any_tool_window_before_the_selection() {
    use crate::app::tool_windows::WINDOWS;
    use crate::app::ToolWin;
    let shape = ToolWin::Shape(patiocnc_core::tools::offset::ID);
    for w in WINDOWS.iter().map(|w| w.id).chain([shape]) {
        let mut r = Rig::new();
        let id = r.line([10.0, 80.0], [60.0, 80.0]);
        r.app.doc.set_selection([id].into_iter().collect());
        r.app.open_tool_window(w);
        assert!(r.app.tools.any_open(), "{w:?}");
        r.esc();
        assert!(!r.app.tools.any_open(), "{w:?} closed by Esc");
        assert!(
            r.app.doc.selection().contains(&id),
            "{w:?}: one thing per Esc"
        );
        r.esc();
        assert!(r.app.doc.selection().is_empty());
    }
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

/// Every tool is picked by an action with a plain key of its own (the keys a session hands on as `CanvasKey::Tool`).
#[test]
fn every_tool_has_an_action_with_a_key_of_its_own() {
    let mut keys: Vec<_> = TOOLS.iter().map(|t| tool_key(t).expect(t.id)).collect();
    keys.sort_unstable_by_key(|k| format!("{k:?}"));
    keys.dedup();
    assert_eq!(keys.len(), TOOLS.len(), "two tools share a key");
    assert_eq!(tool_key(of(Mode::Node)), Some(Key::N));
    assert_eq!(tool_key(of(Mode::Line)), Some(Key::L));
}

/// Edit points: a click on a shape starts editing it; dragging a point moves it (one step), a click on an edge adds a point,
/// and a click on another shape edits that one.
#[test]
fn edit_points_picks_a_shape_drags_a_point_and_adds_one_on_an_edge() {
    let mut r = Rig::new();
    let a = r.rect([10.0, 10.0], [60.0, 40.0]);
    let b = r.rect([80.0, 10.0], [120.0, 40.0]);
    r.app.doc.set_selection(Default::default());
    r.app.choose_tool(Mode::Node);
    assert_eq!(r.app.canvas.node_edit, None);
    r.click(at(35.0, 10.0));
    assert_eq!(r.app.canvas.node_edit, Some(a));
    assert_eq!(
        (session(&r.app).expect("running").hooks.hint)(&r.app),
        patiocnc_core::i18n::tr(
            "Drag a node, handle or segment \u{b7} click a segment to add a node \u{b7} Del removes"
        )
    );

    let n = r.points(a).len();
    let corner = *r
        .points(a)
        .iter()
        .find(|p| (p[0] - 60.0).abs() < 1e-6 && (p[1] - 40.0).abs() < 1e-6)
        .expect("the corner");
    let steps = r.app.doc.history().undo_len();
    r.drag_to(at(corner[0], corner[1]), at(70.0, 50.0));
    r.release(at(70.0, 50.0));
    // the app's frame closes the gesture (`main`); this rig runs only the canvas
    r.app.doc.end_continuous();
    assert!(r
        .points(a)
        .iter()
        .any(|p| (p[0] - 70.0).abs() < 1e-6 && (p[1] - 50.0).abs() < 1e-6));
    assert_eq!(r.app.doc.history().undo_len(), steps + 1, "one step");
    assert_eq!(r.app.canvas.node_sel.len(), 1);

    // an edge: a new point there, selected
    r.click(at(10.0, 25.0));
    assert_eq!(r.points(a).len(), n + 1);
    // another shape: edit that one
    r.click(at(100.0, 10.0));
    assert_eq!(r.app.canvas.node_edit, Some(b));
    assert!(r.app.canvas.node_sel.is_empty());
}

/// The session's keys: Delete removes the selected points, the arrows move them a millimetre (ten with Shift), another tool's
/// key leaves for that tool, and Esc drops the point selection and then ends the session (a right-click as well).
#[test]
fn edit_points_keys_delete_move_switch_tools_and_go_back_with_esc() {
    let mut r = Rig::new();
    let id = r.rect([10.0, 10.0], [60.0, 40.0]);
    r.app.doc.set_selection([id].into_iter().collect());
    r.app.choose_tool(Mode::Node);
    assert_eq!(
        r.app.canvas.node_edit,
        Some(id),
        "starts on the selected shape"
    );
    let n = r.points(id).len();
    r.click(at(60.0, 40.0));
    assert_eq!(r.app.canvas.node_sel.len(), 1);
    let k = *r.app.canvas.node_sel.iter().next().expect("one");
    r.key(Key::ArrowRight);
    assert!(
        (r.points(id)[k][0] - 61.0).abs() < 1e-6,
        "{:?}",
        r.points(id)[k]
    );
    r.frame(vec![
        Event::ModifiersChanged(Modifiers::SHIFT),
        Event::Key {
            key: Key::ArrowUp,
            physical_key: Some(Key::ArrowUp),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        },
    ]);
    r.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert!(
        (r.points(id)[k][1] - 50.0).abs() < 1e-6,
        "{:?}",
        r.points(id)[k]
    );
    r.key(Key::Delete);
    assert_eq!(r.points(id).len(), n - 1);
    assert!(r.app.canvas.node_sel.is_empty());

    // its own key does nothing; another tool's leaves
    r.key(Key::N);
    assert_eq!(r.app.canvas.node_edit, Some(id));
    r.key(Key::L);
    assert_eq!(
        (r.app.canvas.mode, r.app.canvas.node_edit),
        (Mode::Line, None)
    );

    // Esc: the selected points, then the session (the tool stays), then the selection, then the tool
    r.app.doc.set_selection([id].into_iter().collect());
    r.app.choose_tool(Mode::Node);
    r.click(at(10.0, 10.0));
    assert_eq!(r.app.canvas.node_sel.len(), 1);
    r.esc();
    assert!(r.app.canvas.node_sel.is_empty());
    assert_eq!(r.app.canvas.node_edit, Some(id));
    r.right_click(at(200.0, 200.0));
    assert_eq!(r.app.canvas.node_edit, None);
    assert_eq!(r.app.canvas.mode, Mode::Node);
    // the shape stays selected, so the next Esc is the selection's, and the one after leaves the tool
    r.esc();
    assert!(r.app.doc.selection().is_empty());
    assert_eq!(r.app.canvas.mode, Mode::Node);
    r.esc();
    assert_eq!(r.app.canvas.mode, Mode::Select);
}

/// Operations does not edit points: a session that runs ends, and the tool goes back to Select.
#[test]
fn operations_ends_point_editing() {
    let mut r = Rig::new();
    let id = r.rect([10.0, 10.0], [60.0, 40.0]);
    r.app.doc.set_selection([id].into_iter().collect());
    r.app.choose_tool(Mode::Node);
    assert_eq!(r.app.canvas.node_edit, Some(id));
    r.app.ui.step = Step::Operations;
    r.frame(vec![]);
    assert_eq!(r.app.canvas.node_edit, None);
    assert_eq!(r.app.canvas.mode, Mode::Select);
}

/// A project with a profile on a closed shape that places its tabs by hand, in Operations, the tab session running: the rig,
/// the operation and the shape's box.
fn placing_tabs() -> (Rig, patiocnc_core::ids::OperationId, [f64; 4]) {
    let mut r = Rig::new();
    let id = r.rect([20.0, 20.0], [120.0, 80.0]);
    r.app.doc.set_selection([id].into_iter().collect());
    let sel = r.app.doc.selection().clone();
    let res = patiocnc_core::commands::add_operation(
        &mut r.app.doc,
        &sel,
        patiocnc_core::opkind::OpKind::Outside,
    );
    r.app.command(res);
    let op = r.app.doc.data().ops.last().expect("the profile").id;
    r.app.edit(None, |d| {
        if let Some(o) = d.ops.iter_mut().find(|o| o.id == op) {
            o.p.tabs = true;
            o.p.tab_pts = Some(vec![]);
        }
    });
    r.app.ui.step = Step::Operations;
    r.app.canvas.tab_edit = Some(op);
    r.frame(vec![]);
    assert_eq!(session(&r.app).map(|s| (s.active)(&r.app)), Some(true));
    (r, op, [20.0, 20.0, 120.0, 80.0])
}

fn tab_count(r: &Rig, op: patiocnc_core::ids::OperationId) -> usize {
    let o = r.app.doc.data().ops.iter().find(|o| o.id == op);
    o.and_then(|o| o.p.tab_pts.as_ref()).map_or(0, Vec::len)
}

/// Tab placement: a click on the outline adds a tab, a drag moves it along the outline, a right-click on it removes it, and a
/// right-click anywhere else (or Esc) ends the session. The tool under it does not see the clicks.
#[test]
fn placing_tabs_adds_drags_and_removes_them_before_the_tool_sees_the_clicks() {
    let (mut r, op, _) = placing_tabs();
    r.app.choose_tool(Mode::Measure);
    r.app.canvas.tab_edit = Some(op);
    r.click(at(70.0, 20.0));
    assert_eq!(tab_count(&r, op), 1);
    assert!(r.app.canvas.measure.is_empty(), "the tool did not see it");
    assert_eq!(
        (session(&r.app).expect("running").hooks.hint)(&r.app),
        patiocnc_core::i18n::tr("Click an outline to add a tab \u{b7} right-click removes one")
    );

    // dragged along the bottom edge: still one tab, now further right
    let before = r.app.doc.data().ops.iter().find(|o| o.id == op).cloned();
    r.drag_to(at(70.0, 20.0), at(90.0, 22.0));
    r.release(at(90.0, 22.0));
    r.app.doc.end_continuous();
    assert_eq!(tab_count(&r, op), 1);
    let after = r.app.doc.data().ops.iter().find(|o| o.id == op).cloned();
    assert_ne!(
        format!("{:?}", before.map(|o| o.p.tab_pts)),
        format!("{:?}", after.map(|o| o.p.tab_pts)),
        "the tab moved"
    );
    assert_eq!(r.app.canvas.tab_drag, None);

    // a right-click on the tab removes it, and the session goes on; one elsewhere ends it
    r.right_click(at(90.0, 20.0));
    assert_eq!(tab_count(&r, op), 0);
    assert_eq!(r.app.canvas.tab_edit, Some(op));
    r.right_click(at(70.0, 50.0));
    assert_eq!(r.app.canvas.tab_edit, None);
    assert_eq!(r.app.canvas.mode, Mode::Measure, "the tool stays");
}

/// Esc ends tab placement (the tool and the selection stay), and so does Design, which places no tabs. Placing tabs ends point
/// editing.
#[test]
fn esc_and_design_end_tab_placement_which_ends_point_editing() {
    let (mut r, op, _) = placing_tabs();
    let sel = r.app.doc.selection().clone();
    r.esc();
    assert_eq!(r.app.canvas.tab_edit, None);
    assert_eq!(r.app.doc.selection(), &sel);

    r.app.canvas.tab_edit = Some(op);
    r.app.ui.step = Step::Design;
    r.frame(vec![]);
    assert_eq!(r.app.canvas.tab_edit, None);

    let id = *sel.iter().next().expect("the shape");
    r.app.canvas.node_edit = Some(id);
    r.app.ui.step = Step::Operations;
    r.app.canvas.tab_edit = Some(op);
    r.frame(vec![]);
    assert_eq!(r.app.canvas.tab_edit, Some(op));
    assert_eq!(r.app.canvas.node_edit, None);
}

impl Rig {
    /// A click with `mods` held.
    fn click_with(&mut self, p: Pos2, mods: Modifiers) {
        self.frame(vec![Event::PointerMoved(p), Event::ModifiersChanged(mods)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: mods,
            }]);
        }
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        self.t += 1.0;
    }
    /// The pointer's shape once it rests at `p`.
    fn cursor_at(&mut self, p: Pos2) -> egui::CursorIcon {
        self.frame(vec![Event::PointerMoved(p)]);
        self.t += 0.1;
        let out = crate::headless::run_ui(
            &self.ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                time: Some(self.t),
                ..Default::default()
            },
            |ui| {
                handle_keys(ui.ctx(), &mut self.app);
                egui::CentralPanel::default().show(ui, |ui| canvas(ui, &mut self.app));
            },
        );
        out.platform_output.cursor_icon
    }
}

/// Select: a click picks the shape under it, a click on the selection swaps resize and rotate handles, Shift-click adds and
/// removes, a click on nothing clears, and a double click opens the shape in Edit points. The pointer shows what a press would
/// take: a handle's resize arrows, the four-way arrows over the selection, the plain arrow elsewhere.
#[test]
fn select_clicks_pick_turn_add_and_clear_and_the_pointer_shows_what_a_press_takes() {
    let mut r = Rig::new();
    let a = r.rect([20.0, 20.0], [120.0, 80.0]);
    let b = r.rect([150.0, 20.0], [200.0, 60.0]);
    let only = |ids: &[patiocnc_core::ids::ObjectId]| ids.iter().copied().collect::<Selection>();

    r.click(at(70.0, 20.0));
    assert_eq!(r.app.doc.selection(), &only(&[a]));
    assert!(!r.app.canvas.rotate_mode);
    r.click(at(70.0, 20.0));
    assert!(
        r.app.canvas.rotate_mode,
        "a click on the selection turns the handles to rotate"
    );
    r.click(at(70.0, 20.0));
    assert!(!r.app.canvas.rotate_mode, "and back");

    r.click_with(at(175.0, 20.0), Modifiers::SHIFT);
    assert_eq!(r.app.doc.selection(), &only(&[a, b]));
    r.click_with(at(70.0, 20.0), Modifiers::SHIFT);
    assert_eq!(r.app.doc.selection(), &only(&[b]));
    r.click(at(140.0, 100.0));
    assert!(r.app.doc.selection().is_empty());

    r.click(at(70.0, 20.0));
    assert_eq!(r.cursor_at(at(45.0, 20.0)), egui::CursorIcon::AllScroll);
    assert_eq!(
        r.cursor_at(at(70.0, 50.0)),
        egui::CursorIcon::AllScroll,
        "inside the selection"
    );
    assert_eq!(
        r.cursor_at(at(175.0, 20.0)),
        egui::CursorIcon::Default,
        "a shape not selected"
    );
    let view = crate::app::View {
        scale: r.app.canvas.scale,
        offset: r.app.canvas.offset,
        origin: Pos2::new(8.0, 8.0),
    };
    let corner = crate::canvas::handles::handle_screen(&view, [20.0, 20.0, 120.0, 80.0], 4);
    assert_eq!(r.cursor_at(corner), egui::CursorIcon::ResizeNwSe);
    assert_eq!(r.cursor_at(at(140.0, 100.0)), egui::CursorIcon::Default);

    r.double_click(at(175.0, 20.0));
    assert_eq!(r.app.canvas.node_edit, Some(b));
    assert_eq!(r.app.canvas.mode, Mode::Node);
}

#[test]
fn double_clicking_placed_text_in_operations_enters_design_without_rotate_handles() {
    let mut r = Rig::new();
    r.app.tools.text.content = "Test".into();
    r.app.tools.text.pos = Some([25., 22.]);
    crate::text::place(&mut r.app);
    let shape = &r.app.doc.data().loops[0];
    let group = shape.grp;
    let [x, y] = patiocnc_core::shapes::points(shape)[0];
    let pos = at(x, y);
    r.app.doc.set_selection(Default::default());
    r.app.choose_tool(Mode::Select);
    r.app.ui.step = Step::Operations;
    r.frame(vec![Event::PointerMoved(pos)]);
    for pressed in [true, false, true, false] {
        r.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    r.frame(vec![]);
    assert_eq!(r.app.ui.step, Step::Design);
    assert_eq!(r.app.canvas.mode, Mode::Text);
    assert!(!r.app.canvas.rotate_mode);
    assert_eq!(r.app.tools.text.edit_req, group);
}

mod circle;
mod click_toolpath;
mod drawn;
mod gestures;
mod groups;
mod node_types;
mod nodes;
mod path;
mod path_arcs;
mod picking;
mod sheets;
