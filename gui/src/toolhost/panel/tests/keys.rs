//! The keyboard in a tool's panel.
use super::*;

/// The field with the keyboard is the panel's, and where it is.
fn focus(rig: &Rig) -> Option<Rect> {
    let id = rig.ctx.memory(|m| m.focused())?;
    rig.ctx.read_response(id).map(|r| r.rect)
}

/// Tab from the drawing goes to the first field, on to Apply and Close, and stays in the panel; Shift+Tab goes the other way.
#[test]
fn tab_goes_through_the_fields_to_apply_and_close() {
    for size in [WIDE, NARROW] {
        for t in tasks() {
            let d = t.descriptor();
            let mut rig = Rig::with(t, size, 1.);
            let what = format!("{:?} at {size:?}", d.id);
            assert_eq!(focus(&rig), None, "{what}: opening takes no key");
            let (apply, close) = (rig.button("Apply"), rig.button("Close"));
            let mut seen = vec![];
            for _ in 0..80 {
                rig.key(Key::Tab, Modifiers::NONE);
                let r = focus(&rig).unwrap_or_else(|| panic!("{what}: focus lost after {seen:?}"));
                seen.push(r);
                if seen.len() > 3 && r == seen[0] {
                    break;
                }
            }
            let at = |b: Rect| seen.iter().position(|r| r.contains_rect(b));
            let parts = rig.parts().unwrap();
            let first = parts.fields.intersects(seen[0]);
            assert!(first, "{what}: {:?} is no field", seen[0]);
            let apply = at(apply).unwrap_or_else(|| panic!("{what}: no Apply"));
            assert_eq!(at(close), Some(apply + 1), "{what}");
            assert!(
                seen[..apply].iter().all(|r| !parts.foot.contains_rect(*r)),
                "{what}: the fields come first"
            );
            assert_eq!(seen.last(), Some(&seen[0]), "{what}: round and round");
            let panel = rig.size.x - 360.;
            assert!(seen.iter().all(|r| r.left() >= panel), "{what}: {seen:?}");
            // the field with the keyboard is never scrolled out of sight
            rig.key(Key::Tab, Modifiers::SHIFT);
            assert_eq!(focus(&rig), Some(seen[seen.len() - 2]), "{what}");
        }
    }
}

/// Enter and Esc in a field are about that field: the first takes its value, the second drops it, and the tool goes on.
#[test]
fn enter_in_a_field_takes_the_value_and_does_not_apply() {
    let mut rig = Rig::with(&offset::OFFSET, WIDE, 1.);
    let distance = |r: &Rig| {
        let v = r.app.tools.host.values_of(offset::ID).unwrap();
        v.length(offset::DISTANCE).unwrap()
    };
    let own = distance(&rig);
    let steps = rig.app.doc.history().undo_len();
    // to the number field: the first control that takes typed text
    for _ in 0..10 {
        rig.key(Key::Tab, Modifiers::NONE);
        if rig.ctx.text_edit_focused() {
            break;
        }
    }
    assert!(rig.ctx.text_edit_focused());
    rig.frame(vec![Event::Text("7".into())]);
    rig.key(Key::Enter, Modifiers::NONE);
    assert_eq!(distance(&rig), 7.);
    assert_ne!(own, 7.);
    assert_eq!(rig.app.doc.history().undo_len(), steps, "nothing applied");
    assert!(rig.app.tools.host.is_open(offset::ID));
}

/// Esc closes one thing at a time: an open list of choices, the tool, and only then the selection.
#[test]
fn esc_ends_the_tool_before_the_panel_and_the_selection() {
    for size in [WIDE, NARROW] {
        let mut rig = Rig::with(&offset::OFFSET, size, 1.);
        let selected = rig.app.doc.selection().clone();
        rig.app.ui.open_checks();
        open(&mut rig.app, offset::ID);
        rig.settle();
        rig.escape();
        assert_eq!(rig.app.tools.host.open, None, "{size:?}");
        assert_eq!(*rig.app.doc.selection(), selected, "{size:?}");
        assert_eq!(rig.app.ui.overlay(), None, "{size:?}");
        if rig.app.ui.win.checks {
            rig.escape();
            assert!(!rig.app.ui.win.checks);
            assert_eq!(*rig.app.doc.selection(), selected, "{size:?}");
        }
        rig.escape();
        assert!(rig.app.doc.selection().is_empty(), "{size:?}");
    }
}

/// The Checks list hangs beside the tool, over the drawing, and closing one leaves the other.
#[test]
fn the_checks_list_stands_beside_an_open_tool() {
    let mut rig = Rig::with(&offset::OFFSET, WIDE, 1.);
    rig.app.ui.open_checks();
    rig.settle();
    let list = rig.ctx.memory(|m| m.area_rect(crate::checkui::list::id()));
    let list = list.expect("the list");
    let fields = rig.parts().expect("the tool").fields;
    assert!(list.right() < fields.left(), "{list:?} {fields:?}");
    let close = rig.button("Close").center();
    rig.click(close);
    assert!(rig.app.ui.win.checks && rig.app.tools.host.open.is_none());
}

/// The tool drawing with the points of its second rectangle being edited, the corner at (190, 100) picked.
fn editing(size: Vec2) -> Rig {
    let mut app = drawing_for(&corners::CORNERS_TOOL);
    let shape = app.doc.data().loops[1].id;
    app.doc.set_selection([shape].into());
    app.choose_tool(crate::app::Mode::Node);
    app.canvas.node_edit = Some(shape);
    app.canvas.node_sel = [1].into();
    Rig::new(app, size, 1.)
}

/// A value that is being typed in the Edit curve window is set when a tool takes its place, whichever way the tool is opened.
#[test]
fn a_value_typed_in_the_edit_curve_window_is_kept_when_a_tool_opens() {
    for size in [WIDE, NARROW] {
        for by_button in [true, false] {
            let what = format!("{size:?}, button {by_button}");
            let mut rig = editing(size);
            let node = |rig: &Rig| rig.app.edited_curve().and_then(|(_, c)| c.node(1));
            assert_eq!(node(&rig), Some([190., 100.]), "{what}");
            let steps = rig.app.doc.history().undo_len();
            let window = rig
                .ctx
                .memory(|m| m.area_rect(egui::Id::unique(Some("Edit points"))));
            let window = window.expect("the window");
            let x = (rig.texts.iter()).find(|(t, r)| t == "190" && window.contains_rect(*r));
            let x = x.expect("the X field").1.center();
            rig.click(x);
            for c in ["1", "7", "7"] {
                rig.frame(vec![Event::Text(c.into())]);
            }
            if by_button {
                let above = |r: &Rect| r.bottom() < window.top();
                let fillet = (rig.texts.iter()).find(|(t, r)| t == tr("Fillet") && above(r));
                let fillet = fillet.expect("the button").1.center();
                rig.click(fillet);
            } else {
                open(&mut rig.app, corners::ID);
                rig.settle();
            }
            assert!(rig.app.tools.host.is_open(corners::ID), "{what}");
            assert!(!rig.has(tr("Edit curve")), "{what}");
            assert_eq!(node(&rig), Some([177., 100.]), "{what}");
            assert_eq!(rig.app.doc.history().undo_len(), steps + 1, "{what}");
        }
    }
}

/// While points are edited the Edit curve window gives way to a tool on screen, so that Tab reaches the tool, and is back when the
/// tool is put away or ends.
#[test]
fn tab_reaches_a_tool_and_the_checks_list_while_points_are_edited() {
    let tabs = |rig: &mut Rig, n: usize| -> Vec<Rect> {
        let mut seen = vec![];
        for _ in 0..n {
            rig.key(Key::Tab, Modifiers::NONE);
            seen.extend(focus(rig));
        }
        seen
    };
    for size in [WIDE, NARROW] {
        let mut rig = editing(size);
        assert!(rig.has(tr("Edit curve")), "{size:?}");
        let seen = tabs(&mut rig, 3);
        assert!(!seen.is_empty(), "{size:?}: Tab goes to the window");
        open(&mut rig.app, corners::ID);
        rig.settle();
        assert!(!rig.has(tr("Edit curve")), "{size:?}");
        let (apply, close) = (rig.button("Apply"), rig.button("Close"));
        let seen = tabs(&mut rig, 30);
        for b in [apply, close] {
            assert!(
                seen.iter().any(|r| r.contains_rect(b)),
                "{size:?}: {seen:?}"
            );
        }
        let panel = rig.size.x - 360.;
        assert!(seen.iter().all(|r| r.left() >= panel), "{size:?}: {seen:?}");
        rig.app.toggle_tool_window(ToolWin::Shape(corners::ID));
        rig.settle();
        assert!(rig.has(tr("Edit curve")), "{size:?}: back");
        assert_eq!(rig.app.canvas.node_sel, [1].into(), "{size:?}");
    }
    let mut rig = editing(WIDE);
    rig.app.ui.open_checks();
    rig.settle();
    assert!(rig.has(tr("Edit curve")));
    rig.key(Key::Tab, Modifiers::NONE);
    let on = rig
        .ctx
        .memory(|m| m.focused())
        .and_then(|id| rig.ctx.read_response(id));
    assert_eq!(on.map(|r| r.layer_id), Some(crate::checkui::list::layer()));
}
