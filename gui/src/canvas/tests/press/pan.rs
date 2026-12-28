//! Moving the view with Space held: the drawing, what is being typed and the path under way stay as they are.
use super::*;

const BY: Vec2 = Vec2::new(40.0, 30.0);

fn space(pressed: bool, repeat: bool) -> Event {
    Event::Key {
        key: Key::Space,
        physical_key: Some(Key::Space),
        pressed,
        repeat,
        modifiers: Modifiers::NONE,
    }
}

impl Window {
    /// The view dragged by [`BY`] from `at`, with Space or with another button; Esc halfway when asked.
    fn pan(&mut self, at: [f64; 2], button: PointerButton, esc: bool) {
        self.t += 1.0;
        let a = self.on_screen(at);
        let by_space = button == PointerButton::Primary;
        self.frame(vec![Event::PointerMoved(a)]);
        if by_space {
            self.frame(vec![space(true, false), Event::Text(" ".into())]);
            self.frame(vec![space(true, true), Event::Text(" ".into())]);
        }
        self.frame(vec![Self::button_of(button, a, true)]);
        self.frame(vec![Event::PointerMoved(a + BY / 2.0)]);
        if esc {
            self.key(Key::Escape, Modifiers::NONE);
        }
        self.frame(vec![Event::PointerMoved(a + BY)]);
        self.frame(vec![Self::button_of(button, a + BY, false)]);
        if by_space {
            self.frame(vec![space(false, false)]);
        }
        self.rest();
    }

    /// Two points placed with the Path or Line tool.
    fn line(tool: Mode) -> Self {
        let mut w = Self::new(&CASES[4]);
        w.app.choose_tool(tool);
        for p in [[10.0, 10.0], [90.0, 15.0]] {
            w.hold(p, p, false);
            w.release(p);
        }
        assert_eq!(w.placed(), 2);
        w
    }

    fn placed(&self) -> usize {
        self.app.canvas.pen.nodes.len() + self.app.canvas.poly.len()
    }
}

const PANS: [PointerButton; 3] = [
    PointerButton::Primary,
    PointerButton::Middle,
    PointerButton::Secondary,
];

#[test]
fn space_over_the_drawing_presses_no_button() {
    for tabs in 1..=9 {
        let mut w = Window::new(&CASES[0]);
        w.app.canvas.node_sel = [1].into();
        w.rest();
        w.focus("editcurve");
        for _ in 0..tabs {
            w.key(Key::Tab, Modifiers::NONE);
        }
        let (was, steps) = (w.drawing(), w.steps());
        let from = w.app.canvas.offset;
        w.pan([50.0, 40.0], PointerButton::Primary, false);
        assert_eq!((w.drawing(), w.steps()), (was, steps), "{tabs} times Tab");
        // from a number field Space types, as before
        if !w.ctx.text_edit_focused() {
            assert_ne!(w.app.canvas.offset, from, "{tabs} times Tab");
        }
    }
}

/// The nine places Tab goes to after the first field of Edit points: a tap of Space there changes the same and leaves the focus in the
/// same place with the pointer over the drawing as with the pointer over that window.
#[test]
fn a_tap_of_space_presses_the_button_wherever_the_pointer_is() {
    let changes = |over: bool| {
        let count = |tabs| {
            let mut w = Window::new(&CASES[0]);
            w.app.canvas.node_sel = [1].into();
            w.rest();
            w.focus("editcurve");
            for _ in 0..tabs {
                w.key(Key::Tab, Modifiers::NONE);
            }
            if over {
                w.frame(vec![Event::PointerMoved(w.on_screen([50.0, 40.0]))]);
            }
            let steps = w.steps();
            // held for a while: no repeats
            w.frame(vec![space(true, false)]);
            if over {
                w.frame(vec![space(true, true)]);
                if !w.ctx.text_edit_focused() {
                    assert_eq!(w.steps(), steps, "not before it comes up");
                }
            }
            w.frame(vec![space(false, false)]);
            w.rest();
            (w.steps() - steps, w.ctx.memory(|m| m.focused()))
        };
        (1..=9).map(count).collect::<Vec<_>>()
    };
    let there = changes(false);
    assert!(there.iter().any(|(n, _)| *n > 0), "{there:?}");
    assert_eq!(changes(true), there);
}

/// The windows of the tools lie beside the drawing too. A tap of Space applies or closes some of them.
#[test]
fn a_pan_presses_nothing_in_a_tool_window() {
    use crate::app::ToolWin::{self, *};
    let windows: [(ToolWin, &str); 4] = [
        (Array, "/array"),
        (TileFill, "/tile_fill"),
        (Surface, "/surface"),
        (Relief, "/reliefgen"),
    ];
    for (window, file) in windows {
        let changed = |pan: bool| {
            let change = |tabs: &usize| {
                let mut w = Window::new(&CASES[4]);
                w.app.open_tool_window(window);
                w.rest();
                w.rest();
                if w.fields.iter().any(|f| f.0.contains(file)) {
                    w.focus(file);
                }
                for _ in 0..*tabs {
                    w.key(Key::Tab, Modifiers::NONE);
                }
                let was = (w.drawing(), w.steps());
                assert!(w.app.tools.any_open(), "{file}");
                if pan {
                    w.pan([10.0, 10.0], PointerButton::Primary, false);
                } else {
                    w.key(Key::Space, Modifiers::NONE);
                    w.rest();
                }
                (w.drawing(), w.steps()) != was || !w.app.tools.any_open()
            };
            (0..=12).filter(change).count()
        };
        assert!(changed(false) > 0, "{file}");
        assert_eq!(changed(true), 0, "{file}");
    }
}

/// The Space of a pan is not in the typed value: not when it comes up after the mouse button, nor right after the first digit. And no
/// value of an earlier point comes back.
#[test]
fn a_pan_leaves_no_space_in_a_typed_value() {
    let vals = |w: &Window| w.app.canvas.dyn_in.as_ref().map(|d| d.vals[0].clone());
    let typed = || [space(true, true), Event::Text(" ".into())].to_vec();
    for rest in [false, true] {
        let mut w = Window::line(Mode::Line);
        let a = w.on_screen([60.0, 55.0]);
        w.frame(vec![Event::PointerMoved(a)]);
        // an earlier value, given up
        w.type_in("77");
        w.key(Key::Escape, Modifiers::NONE);
        assert_eq!(vals(&w), None);
        w.t += 1.0;
        w.type_in("4");
        if rest {
            w.rest();
        }
        w.frame(vec![space(true, false), Event::Text(" ".into())]);
        w.frame(typed());
        w.frame(vec![Window::button(a, true)]);
        w.frame([vec![Event::PointerMoved(a + BY)], typed()].concat());
        w.frame([vec![Window::button(a + BY, false)], typed()].concat());
        for _ in 0..4 {
            w.frame(typed());
        }
        w.frame([typed(), vec![space(false, false)]].concat());
        w.type_in("0");
        w.rest();
        assert_eq!(vals(&w).as_deref(), Some("40"), "at rest {rest}");
        // the next Space is typed again
        w.frame(vec![space(true, false), Event::Text(" ".into())]);
        w.frame(vec![space(false, false)]);
        assert_eq!(vals(&w).as_deref(), Some("40 "));
    }
}

#[test]
fn a_mixed_fraction_outlasts_a_pan() {
    let mut w = Window::line(Mode::Line);
    w.app.ui.disp_in = true;
    w.frame(vec![Event::PointerMoved(w.on_screen([60.0, 55.0]))]);
    w.type_in("1");
    w.frame(vec![space(true, false), Event::Text(" ".into())]);
    w.frame(vec![space(false, false)]);
    w.pan([60.0, 55.0], PointerButton::Primary, false);
    w.type_in("1/2");
    w.key(Key::Enter, Modifiers::NONE);
    w.rest();
    assert_eq!(w.placed(), 3);
    let p = w.app.canvas.poly[2];
    let long = (p[0] - 90.0).hypot(p[1] - 15.0);
    assert!((long - 38.1).abs() < 1e-3, "{long}");
}

#[test]
fn a_typed_length_outlasts_a_pan() {
    for tool in [Mode::Path, Mode::Line] {
        for button in PANS {
            let what = format!("{tool:?}, {button:?}");
            let mut w = Window::line(tool);
            w.frame(vec![Event::PointerMoved(w.on_screen([60.0, 55.0]))]);
            w.type_in("4");
            w.rest();
            w.pan([60.0, 55.0], button, false);
            // typing goes on where it was
            w.type_in("0");
            w.key(Key::Enter, Modifiers::NONE);
            w.rest();
            assert_eq!(w.placed(), 3, "{what}");
            let p = match tool {
                Mode::Line => w.app.canvas.poly[2],
                _ => w.app.canvas.pen.nodes[2].p,
            };
            let long = (p[0] - 90.0).hypot(p[1] - 15.0);
            assert!((long - 40.0).abs() < 1e-3, "{what}: {long}");
        }
    }
}

#[test]
fn esc_during_a_pan_keeps_the_path() {
    for tool in [Mode::Path, Mode::Line] {
        for button in PANS {
            let mut w = Window::line(tool);
            w.pan([100.0, 80.0], button, true);
            assert_eq!(w.placed(), 2, "{tool:?}, {button:?}");
            // the next one is the tool's own
            w.key(Key::Escape, Modifiers::NONE);
            assert_eq!(w.placed(), 0, "{tool:?}, {button:?}");
        }
    }
}

/// A drag that the view is panned under keeps its Esc.
#[test]
fn esc_puts_a_drag_back_while_the_view_is_panned() {
    for c in CASES {
        let mut w = Window::new(&c);
        let was = w.drawing();
        w.hold(c.from, c.to, false);
        assert_ne!(w.drawing(), was, "{c:?}");
        let at = w.on_screen(c.to);
        w.frame(vec![Window::button_of(PointerButton::Middle, at, true)]);
        w.frame(vec![Event::PointerMoved(at + BY)]);
        w.key(Key::Escape, Modifiers::NONE);
        assert_eq!(w.drawing(), was, "{c:?}");
    }
}

#[test]
fn closing_keeps_the_path_under_way() {
    for tool in [Mode::Path, Mode::Line] {
        for close in [true, false] {
            let mut w = Window::line(tool);
            w.app.doc.clear_dirty();
            assert!(!w.app.nothing_to_lose(), "{tool:?}");
            let shapes = w.app.doc.data().loops.len();
            if close {
                assert!(w.app.hold_close(), "{tool:?}: it asks");
            } else {
                w.app.request(crate::app::Action::New);
            }
            assert!(w.app.ui.pending.is_some(), "{tool:?}");
            assert_eq!(w.app.doc.data().loops.len(), shapes + 1);
            assert_eq!(w.placed(), 0);
        }
    }
}
