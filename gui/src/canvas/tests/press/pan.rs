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

/// With the pointer elsewhere Space still presses the button that has the focus.
#[test]
fn space_beside_the_drawing_presses_the_button() {
    let pressed = (1..=9).any(|tabs| {
        let mut w = Window::new(&CASES[0]);
        w.app.canvas.node_sel = [1].into();
        w.rest();
        w.focus("editcurve");
        for _ in 0..tabs {
            w.key(Key::Tab, Modifiers::NONE);
        }
        let steps = w.steps();
        w.key(Key::Space, Modifiers::NONE);
        w.rest();
        w.steps() > steps
    });
    assert!(pressed);
}

/// In a dialog Space ticks and presses wherever the pointer is.
#[test]
fn space_keeps_its_meaning_in_a_dialog() {
    let mut w = Window::new(&CASES[4]);
    w.app.ui.win.prefs = true;
    w.rest();
    w.focus("prefwin");
    let (beside, prefs) = (w.on_screen([10.0, 10.0]), |w: &Window| {
        serde_json::to_string(&w.app.ui.prefs).expect("text")
    });
    let ticked = (0..40).any(|_| {
        w.key(Key::Tab, Modifiers::NONE);
        w.rest();
        w.frame(vec![Event::PointerMoved(beside)]);
        let was = prefs(&w);
        w.key(Key::Space, Modifiers::NONE);
        w.rest();
        prefs(&w) != was || crate::widgets::any_popup_open(&w.ctx)
    });
    assert!(ticked);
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
