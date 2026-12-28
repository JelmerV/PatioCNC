//! Drags on the drawing while a field has the keyboard (`canvas::press`), through the whole window's frame: Esc, undo, redo, two
//! drags in a row, a value typed but not entered, a button that comes up unseen.
use super::*;
use crate::app::NodeDrag;
use crate::widgets::number::drawn;
use egui::{Event, PointerButton};
use patiocnc_core::commands::{self, tabs};
use patiocnc_core::curve::Contour;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, Operation, PartDef};
use patiocnc_core::shapes;

/// Closed: a line, a half circle, two curves that meet smoothly at node 3 (50, 75), a line.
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

mod pan;

struct Window {
    app: App,
    ctx: egui::Context,
    t: f64,
    /// The number fields of the Edit curve window and of the inspector, as last drawn.
    fields: Vec<(String, Pos2)>,
    /// The texts of the last frame.
    texts: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drags {
    /// The shape, or what Edit points shows of it.
    Shape,
    /// The first of three manual tabs of an operation on the shape.
    Tab,
    /// The same on the shape in a group, which holds the tabs.
    PartTab,
}

/// Where the tabs are placed.
const TABS: [[f64; 2]; 3] = [[28.0, 20.0], [70.0, 20.0], [20.0, 45.0]];

/// A drag, and the file that draws the field that has the keyboard.
#[derive(Clone, Copy, Debug)]
struct Case {
    drags: Drags,
    tool: Mode,
    from: [f64; 2],
    to: [f64; 2],
    field: &'static str,
}

const CASES: [Case; 7] = {
    const fn case(tool: Mode, from: [f64; 2], to: [f64; 2], field: &'static str) -> Case {
        Case {
            drags: Drags::Shape,
            tool,
            from,
            to,
            field,
        }
    }
    [
        case(Mode::Node, [20.0, 20.0], [10.0, 10.0], "editcurve"),
        case(Mode::Node, [40.0, 75.0], [44.0, 85.0], "editcurve"),
        case(Mode::Node, [50.0, 20.0], [50.0, 8.0], "editcurve"),
        case(Mode::Node, [50.0, 20.0], [50.0, 8.0], "fields/row"),
        case(Mode::Select, [50.0, 20.0], [60.0, 32.0], "fields/row"),
        Case {
            drags: Drags::Tab,
            ..case(Mode::Select, TABS[0], [40.0, 20.0], "fields/")
        },
        Case {
            drags: Drags::PartTab,
            ..case(Mode::Select, TABS[0], [40.0, 20.0], "fields/")
        },
    ]
};

/// An operation on the shape with three manual tabs, and their placing begun.
fn place_tabs(app: &mut App, id: ObjectId, in_group: bool) {
    let sel = app.doc.selection().clone();
    let r = commands::add_operation(&mut app.doc, &sel, patiocnc_core::opkind::OpKind::Outside);
    app.command(r);
    let op = app.doc.data().ops.last().expect("a profile").id;
    app.edit(None, |d| {
        let o = d.ops.iter_mut().find(|o| o.id == op).expect("it");
        (o.p.tabs, o.p.tab_pts) = (true, Some(vec![]));
    });
    if in_group {
        assert!(commands::parts::make_part(&mut app.doc, &sel).is_ok());
    }
    let inst = app.doc.data().instances.first().map(|i| i.id);
    for at in TABS {
        let r = if let Some(inst) = inst {
            tabs::add_part_tab(&mut app.doc, op, id, inst, at).map(|_| ())
        } else {
            let anchor = shapes::tab_anchor(&app.doc.data().loops, id, at).expect("on it");
            tabs::add(&mut app.doc, op, anchor).map(|_| ())
        };
        assert!(r.is_ok());
    }
    app.ui.step = crate::app::Step::Operations;
    app.canvas.tab_edit = Some(op);
}

impl Window {
    /// The shape selected in the tool of `c`, its node 3 too in Edit points.
    fn new(c: &Case) -> Self {
        let mut app = App::new(None);
        app.edit(None, |d| d.loops.clear());
        app.canvas.snap.snap_on = false;
        app.canvas.snap.osnap_on = false;
        app.add_contour(shape());
        let id = app.doc.data().loops[0].id;
        app.doc.set_selection([id].into());
        app.choose_tool(c.tool);
        if c.tool == Mode::Node {
            app.canvas.node_sel = [3].into();
        }
        if c.drags != Drags::Shape {
            place_tabs(&mut app, id, c.drags == Drags::PartTab);
        }
        let mut w = Self {
            app,
            ctx: egui::Context::default(),
            t: 0.0,
            fields: vec![],
            texts: vec![],
        };
        for _ in 0..12 {
            w.frame(vec![]);
        }
        w
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.t += 0.05;
        let app = &mut self.app;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1354.0, 800.0))),
            time: Some(self.t),
            events,
            ..Default::default()
        };
        let out = crate::headless::run_ui(&self.ctx, input, |ui| app.ui_frame(ui));
        let text = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        };
        self.texts = out.shapes.iter().filter_map(text).collect();
        let at = |t: &drawn::Text| (t.at.replace('\\', "/"), t.text_area.center());
        self.fields = drawn::take(&self.ctx).iter().map(at).collect();
    }
    fn rest(&mut self) {
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }
    fn on_screen(&self, p: [f64; 2]) -> Pos2 {
        let v = &self.app.canvas;
        let view = View {
            scale: v.scale,
            offset: v.offset,
            origin: v.view_origin,
        };
        view.w2s(p)
    }
    fn button(pos: Pos2, pressed: bool) -> Event {
        Self::button_of(PointerButton::Primary, pos, pressed)
    }
    fn button_of(button: PointerButton, pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }
    fn right_click(&mut self, at: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![Self::button_of(PointerButton::Secondary, at, pressed)]);
        }
        self.rest();
    }
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
    }
    fn undo(&mut self) {
        self.key(Key::Z, Modifiers::COMMAND | Modifiers::CTRL);
        self.rest();
    }
    /// Clicks the first field that `file` draws; it has the keyboard then.
    fn focus(&mut self, file: &str) {
        self.t += 1.0;
        let field = self.fields.iter().find(|f| f.0.contains(file));
        let at = field
            .unwrap_or_else(|| panic!("no field of {file}: {:?}", self.fields))
            .1;
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Self::button(at, true)]);
        self.frame(vec![Self::button(at, false)]);
        self.rest();
        assert!(self.ctx.egui_wants_keyboard_input());
    }
    fn type_in(&mut self, text: &str) {
        for c in text.chars() {
            self.frame(vec![Event::Text(c.into())]);
        }
    }
    /// The button down at `from` and the pointer at `to`: in the same frame, or in several.
    fn hold(&mut self, from: [f64; 2], to: [f64; 2], at_once: bool) {
        self.t += 1.0;
        let (a, b) = (self.on_screen(from), self.on_screen(to));
        self.frame(vec![Event::PointerMoved(a)]);
        if at_once {
            self.frame(vec![Self::button(a, true), Event::PointerMoved(b)]);
            self.frame(vec![]);
            return;
        }
        self.frame(vec![Self::button(a, true)]);
        for k in 1..=4 {
            self.frame(vec![Event::PointerMoved(a + (b - a) * (k as f32 / 4.0))]);
        }
    }
    fn release(&mut self, to: [f64; 2]) {
        let b = self.on_screen(to);
        self.frame(vec![Self::button(b, false)]);
        self.rest();
    }
    /// The shapes, the groups and the operations, with their tabs.
    fn drawing(&self) -> (Vec<LoopData>, Vec<PartDef>, Vec<Operation>) {
        let d = self.app.doc.data();
        (d.loops.clone(), d.parts.clone(), d.ops.clone())
    }
    fn steps(&self) -> usize {
        self.app.doc.history().undo_len()
    }
    fn idle(&self) -> bool {
        !self.app.canvas.dragging()
    }
}

#[test]
fn esc_puts_a_drag_back_and_undo_works_after_it() {
    for c in CASES {
        let mut w = Window::new(&c);
        // a step to undo
        w.app.edit(None, |d| d.stock.t += 1.0);
        let (was, steps, sel) = (w.drawing(), w.steps(), w.app.canvas.node_sel.clone());
        w.focus(c.field);
        w.hold(c.from, c.to, false);
        assert_ne!(w.drawing(), was, "{c:?}");
        assert!(!w.ctx.egui_wants_keyboard_input(), "{c:?}");
        w.key(Key::Escape, Modifiers::NONE);
        assert_eq!(w.drawing(), was, "{c:?}: put back");
        assert!(w.idle(), "{c:?}");
        w.release(c.to);
        assert_eq!((w.drawing(), w.steps()), (was, steps), "{c:?}: stays so");
        assert_eq!(w.app.canvas.mode, c.tool);
        assert!(c.tool != Mode::Node || w.app.canvas.node_edit.is_some());
        assert!(c.drags == Drags::Shape || w.app.canvas.tab_edit.is_some());
        assert!(sel.is_empty() || !w.app.canvas.node_sel.is_empty());
        w.undo();
        assert_eq!(w.steps(), steps - 1, "{c:?}: undo works");
    }
}

#[test]
fn each_drag_after_a_field_is_a_step_of_its_own() {
    for c in CASES {
        for at_once in [false, true] {
            let what = format!("{c:?}, at once {at_once}");
            let mut w = Window::new(&c);
            let (was, steps) = (w.drawing(), w.steps());
            w.focus(c.field);
            w.hold(c.from, c.to, at_once);
            w.release(c.to);
            let one = w.drawing();
            assert_ne!(one, was, "{what}");
            assert_eq!(w.steps(), steps + 1, "{what}");
            w.focus(c.field);
            // the thing dragged is where the pointer let go of it
            let next = [c.to[0] + 6.0, c.to[1] + 5.0];
            w.hold(c.to, next, at_once);
            w.release(next);
            let two = w.drawing();
            assert_ne!(two, one, "{what}");
            assert_eq!(w.steps(), steps + 2, "{what}");
            w.undo();
            assert_eq!(w.drawing(), one, "{what}");
            w.undo();
            assert_eq!(w.drawing(), was, "{what}");
            for back in [&one, &two] {
                w.key(Key::Y, Modifiers::COMMAND | Modifiers::CTRL);
                w.rest();
                assert_eq!(&w.drawing(), back, "{what}: redo");
            }
        }
    }
}

/// What was typed counts when the button goes down, as with Enter: a step of its own, and the drag goes on from there. Esc takes back
/// the drag only.
#[test]
fn a_value_typed_but_not_entered_is_kept_before_the_drag() {
    for c in CASES.into_iter().filter(|c| c.drags == Drags::Shape) {
        for (at_once, esc) in [(false, false), (true, false), (false, true), (true, true)] {
            let what = format!("{c:?}, at once {at_once}, Esc {esc}");
            // what Enter makes of it
            let mut w = Window::new(&c);
            let was = w.drawing();
            w.focus(c.field);
            w.type_in("52");
            w.key(Key::Enter, Modifiers::NONE);
            w.rest();
            let typed = w.drawing();
            assert_ne!(typed, was, "{what}");

            let mut w = Window::new(&c);
            let steps = w.steps();
            w.focus(c.field);
            w.type_in("52");
            assert_eq!(w.drawing(), was, "{what}: not entered yet");
            // a node that the typed X leaves where it is; the X of the shape takes all of it along
            let from = match c.field {
                "editcurve" => [80.0, 20.0],
                _ => [c.from[0] + 32.0, c.from[1]],
            };
            let to = [from[0] + 9.0, from[1] - 7.0];
            w.hold(from, to, at_once);
            if esc {
                w.key(Key::Escape, Modifiers::NONE);
                w.release(to);
                assert_eq!((w.drawing(), w.steps()), (typed, steps + 1), "{what}");
                continue;
            }
            w.release(to);
            assert_ne!(w.drawing(), typed, "{what}");
            assert_eq!(w.steps(), steps + 2, "{what}: two steps");
            w.undo();
            assert_eq!(w.drawing(), typed, "{what}: the drag");
            w.undo();
            assert_eq!(w.drawing(), was, "{what}: the value");
        }
    }
}

/// The button came up where the window does not see it, or the window lost the focus: what the drag made stays, as a step.
#[test]
fn a_drag_never_outlives_the_button() {
    for c in CASES {
        for lost in ["focus", "3D"] {
            let mut w = Window::new(&c);
            let (was, steps) = (w.drawing(), w.steps());
            w.hold(c.from, c.to, false);
            assert!(!w.idle());
            if lost == "focus" {
                w.frame(vec![Event::PointerGone, Event::WindowFocused(false)]);
            } else {
                // the drawing is not there to see the button come up
                w.app.ui.step = crate::app::Step::Export;
                w.release(c.to);
            }
            assert!(w.idle(), "{c:?}, {lost}");
            assert!(matches!(w.app.canvas.node_drag, NodeDrag::None));
            assert_ne!(w.drawing(), was);
            w.app.do_undo();
            assert_eq!((w.drawing(), w.steps()), (was, steps), "{c:?}, {lost}");
        }
    }
}

/// Undo, Delete and the other actions with a key, the arrow keys and Tab do nothing while the button is down.
#[test]
fn keys_leave_a_drag_alone() {
    for c in CASES {
        let mut w = Window::new(&c);
        let (was, steps) = (w.drawing(), w.steps());
        w.hold(c.from, c.to, false);
        let shown = w.drawing();
        let keys = [Key::ArrowUp, Key::ArrowLeft, Key::Tab, Key::Tab];
        // the actions with a key: Delete, a drawing tool, Duplicate, Select all, Group
        for k in keys.into_iter().chain([Key::Delete, Key::Backspace]) {
            w.key(k, Modifiers::NONE);
        }
        if c.tool == Mode::Select {
            // in Edit points it puts the drag back and takes the tool
            w.key(Key::R, Modifiers::NONE);
        }
        for k in [Key::D, Key::A, Key::G] {
            w.key(k, Modifiers::COMMAND | Modifiers::CTRL);
        }
        w.undo();
        assert_eq!(w.app.canvas.mode, c.tool);
        assert_eq!(w.drawing(), shown, "{c:?}");
        w.release(c.to);
        assert_eq!((w.drawing(), w.steps()), (shown, steps + 1), "{c:?}");
        w.undo();
        assert_eq!(w.drawing(), was, "{c:?}");
    }
}

/// Esc that goes to something else, here the command search opened during the drag, stops the drag all the same.
#[test]
fn esc_for_another_window_ends_the_drag_too() {
    for c in CASES {
        let mut w = Window::new(&c);
        let (was, steps) = (w.drawing(), w.steps());
        w.hold(c.from, c.to, false);
        w.key(Key::K, Modifiers::COMMAND | Modifiers::CTRL);
        assert!(w.app.ui.commands.open);
        w.key(Key::Escape, Modifiers::NONE);
        assert!(w.idle(), "{c:?}: the button is still down");
        assert_eq!((w.drawing(), w.steps()), (was, steps), "{c:?}");
    }
}

/// A tap, down and up in one frame, on another node: the X typed before it is still the X of the node it was typed for.
#[test]
fn a_tap_on_another_node_leaves_a_typed_value_where_it_was_typed() {
    let mut w = Window::new(&CASES[0]);
    let steps = w.steps();
    w.focus("editcurve");
    w.type_in("52");
    let b = w.on_screen([80.0, 20.0]);
    w.t += 1.0;
    w.frame(vec![Event::PointerMoved(b)]);
    w.frame(vec![Window::button(b, true), Window::button(b, false)]);
    w.rest();
    let c = w.app.edited_curve().expect("a curve").1;
    assert_eq!(c.node(3), Some([52.0, 75.0]));
    assert_eq!(c.node(1), Some([80.0, 20.0]));
    assert_eq!(w.app.canvas.node_sel, [1].into(), "and the tap picks");
    assert_eq!(w.steps(), steps + 1);
}

/// Panning with another button during a drag: the drag goes on after it, as one step.
#[test]
fn a_drag_goes_on_after_panning_in_it() {
    for c in CASES {
        for button in [PointerButton::Middle, PointerButton::Secondary] {
            let what = format!("{c:?}, {button:?}");
            let mut w = Window::new(&c);
            let (was, steps) = (w.drawing(), w.steps());
            w.hold(c.from, c.to, false);
            let (at, offset) = (w.on_screen(c.to), w.app.canvas.offset);
            w.frame(vec![Window::button_of(button, at, true)]);
            for k in 1..=4 {
                let by = Vec2::new(10.0, 5.0) * k as f32;
                w.frame(vec![Event::PointerMoved(at + by)]);
            }
            let end = at + Vec2::new(40.0, 20.0);
            w.frame(vec![Window::button_of(button, end, false)]);
            w.frame(vec![]);
            assert_ne!(w.app.canvas.offset, offset, "{what}: it panned");
            assert!(!w.idle(), "{what}: still held");
            let shown = w.drawing();
            assert_ne!(shown, was, "{what}");
            let to = [c.to[0] + 5.0, c.to[1] + 6.0];
            w.frame(vec![Event::PointerMoved(w.on_screen(to))]);
            w.release(to);
            assert_ne!(w.drawing(), shown, "{what}: it went on");
            assert_eq!(w.steps(), steps + 1, "{what}");
            w.undo();
            assert_eq!(w.drawing(), was, "{what}");
        }
    }
}

/// A right-click during a drag puts the drag back and does nothing else, also on a manual tab, which it removes otherwise: the drag would
/// go on with the next one.
#[test]
fn a_right_click_puts_a_drag_back_and_does_nothing_else() {
    for c in CASES {
        let mut w = Window::new(&c);
        let (was, sel) = (w.drawing(), w.app.doc.selection().clone());
        let steps = w.steps();
        w.hold(c.from, c.to, false);
        assert_ne!(w.drawing(), was, "{c:?}");
        let at = w.on_screen(c.to);
        w.right_click(at);
        assert_eq!((w.drawing(), w.idle()), (was.clone(), true), "{c:?}");
        let to = [c.to[0] + 5.0, c.to[1] + 6.0];
        w.frame(vec![Event::PointerMoved(w.on_screen(to))]);
        w.release(to);
        assert_eq!((w.drawing(), w.steps()), (was, steps), "{c:?}: stays so");
        assert_eq!(w.app.doc.selection(), &sel, "{c:?}");
        assert_eq!(w.app.canvas.mode, c.tool);
        assert_eq!(w.app.canvas.tab_edit.is_some(), c.drags != Drags::Shape);
        if c.drags != Drags::Shape {
            // without a drag it removes the tab
            let at = w.on_screen(c.from);
            w.t += 1.0;
            w.frame(vec![Event::PointerMoved(at)]);
            w.right_click(at);
            assert_eq!(w.steps(), steps + 1, "{c:?}: removed");
        }
    }
}

/// A clamp is dragged by its place in the list: a right-click or Delete takes none out of it meanwhile.
#[test]
fn a_dragged_clamp_stays_the_one_that_is_dragged() {
    let mut w = Window::new(&CASES[4]);
    w.app.doc.set_selection(Default::default());
    w.app.edit(None, |d| {
        for x in [100.0, 150.0] {
            let (y, w, h, height) = (20.0, 30.0, 20.0, 20.0);
            d.clamps
                .push(patiocnc_core::model::Clamp { x, y, w, h, height });
        }
    });
    w.app.canvas.overlays.clamps = true;
    w.app.ui.step = crate::app::Step::Operations;
    w.rest();
    let was = w.app.doc.data().clamps.clone();
    for esc in [false, true] {
        w.hold([115.0, 30.0], [115.0, 60.0], false);
        assert!(matches!(w.app.canvas.drag, Drag::Clamp { idx: 0, .. }));
        w.key(Key::Delete, Modifiers::NONE);
        let now = w.app.doc.data().clamps.clone();
        assert!(now[0] != was[0] && now[1..] == was[1..]);
        if esc {
            w.right_click(w.on_screen([115.0, 60.0]));
            assert!(w.idle());
        }
        w.release([115.0, 60.0]);
        let end = &w.app.doc.data().clamps;
        assert_eq!(end, if esc { &was } else { &now });
        if !esc {
            w.app.do_undo();
            w.rest();
        }
    }
}

/// The messages about a length that is not used as typed show it in the unit of the app.
#[test]
fn a_length_that_is_not_used_is_shown_in_the_unit_of_the_app() {
    for (inches, length, radius) in [
        (
            false,
            "600000 mm is too large. At most 500000 mm",
            "12.7 mm",
        ),
        (
            true,
            "30000 in is too large. At most 19685.039 in",
            "0.5 in",
        ),
    ] {
        let mut w = Window::new(&CASES[4]);
        w.app.ui.disp_in = inches;
        w.app.choose_tool(Mode::Rect);
        w.frame(vec![Event::PointerMoved(w.on_screen([50.0, 50.0]))]);
        w.type_in(if inches { "30000" } else { "600000" });
        w.key(Key::Enter, Modifiers::NONE);
        w.rest();
        let says = |w: &Window, t: &str| w.texts.iter().any(|x| x.contains(t));
        assert!(says(&w, length), "{:?}", w.texts);

        w.key(Key::Escape, Modifiers::NONE);
        w.app.edit(None, |d| d.loops.clear());
        for h in [10.0, 60.0] {
            let (a, b) = ([0.0, h], [50.0, 2.0 * h]);
            let r = shapes::Drawing::Rect { a, b, radius: 0.0 };
            assert!(w.app.add_drawn(&r));
        }
        let all: Selection = w.app.doc.data().loops.iter().map(|l| l.id).collect();
        let value = patiocnc_core::curve::primitive::PrimitiveValue::Radius(12.7);
        w.app.type_drawn_value(&all, value);
        w.rest();
        let said = format!("A corner radius of {radius} does not fit 1 rectangle");
        assert!(says(&w, &said), "{:?}", w.texts);
    }
}
