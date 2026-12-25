use super::super::actions::ActionId;
use super::*;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, Vec2};
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::{shapes, why};

/// A group of a rectangle, which is selected, and a loose one.
fn app() -> (App, ObjectId) {
    let mut a = App::new(None);
    a.ui.step = crate::app::Step::Design;
    a.edit(None, |d| {
        d.loops = vec![
            shapes::new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None),
            shapes::new_rect([80.0, 10.0], [90.0, 20.0], 0.0, None),
        ];
        patiocnc_core::ids::normalize(d);
    });
    let [first, lone] = [0, 1].map(|k| a.doc.data().loops[k].id);
    a.doc.set_selection([first].into());
    a.make_part_from_selection();
    (a, lone)
}

/// Frames in which the pointer clicks at `at`, on what `add` draws. Returns where the text `find` was.
fn click(
    a: &mut App,
    ctx: &egui::Context,
    at: Pos2,
    find: &str,
    mut add: impl FnMut(&mut App, &mut Ui),
) -> Option<Pos2> {
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut found = None;
    for events in [
        vec![Event::PointerMoved(at)],
        vec![button(true)],
        vec![button(false)],
        vec![],
    ] {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 400.0))),
            events,
            ..Default::default()
        };
        let out = crate::headless::run_ui(ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| add(a, ui));
        });
        for s in out.shapes {
            if let egui::Shape::Text(t) = s.shape {
                if t.galley.text() == find {
                    found = Some(t.pos + t.galley.size() / 2.0);
                }
            }
        }
    }
    found
}

#[test]
fn a_click_on_a_greyed_out_entry_or_button_says_why() {
    let entry = |a: &mut App, ui: &mut Ui| _ = a.menu_item(ui, ActionId::Unlink);
    let button = |a: &mut App, ui: &mut Ui| {
        _ = a.action_button(ui, ActionId::Unlink, egui::Button::new("Unlink"))
    };
    for add in [entry as fn(&mut App, &mut Ui), button] {
        let (mut a, _) = app();
        let before = a.doc.data().clone();
        let ctx = egui::Context::default();
        let out = Pos2::new(400.0, 300.0);
        let at = click(&mut a, &ctx, out, "Unlink", add).expect("it is drawn");
        assert_eq!(a.ui.error, None, "a click elsewhere says nothing");
        click(&mut a, &ctx, at, "Unlink", add);
        let reason = why::groups::unlink(a.doc.data(), a.doc.selection()).map(tr);
        assert!(reason.is_some());
        assert_eq!(a.ui.error.as_deref(), reason);
        assert_eq!(a.ui.banner_level_now(), Level::Warning);
        assert_eq!(a.doc.data(), &before);
    }
}

#[test]
fn a_key_for_a_blocked_action_says_why_once() {
    let (mut a, lone) = app();
    let ctx = egui::Context::default();
    let press = |a: &mut App| {
        let input = RawInput {
            events: vec![Event::Key {
                key: Key::U,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
            }],
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&ctx, input, |ui| a.action_keyboard(ui.ctx()));
    };
    press(&mut a);
    let said = a.ui.error.clone().expect("a reason");
    press(&mut a);
    assert_eq!(a.ui.error.as_ref(), Some(&said), "one message, not two");
    // it stays while the selection does, and goes with it
    a.check_blocked();
    assert_eq!(a.ui.error.as_ref(), Some(&said));
    a.doc.set_selection([lone].into());
    a.check_blocked();
    assert_eq!(a.ui.error, None);
    // a message that came in between is not taken away
    a.blocked(&said);
    a.say(Level::Error, "Something else".into());
    a.doc.set_selection(Selection::new());
    a.check_blocked();
    assert_eq!(a.ui.error.as_deref(), Some("Something else"));
}

#[test]
fn what_runs_afterwards_takes_the_reason_away() {
    let (mut a, _) = app();
    let ctx = egui::Context::default();
    a.run_action(&ctx, ActionId::Unlink);
    assert!(a.ui.error.is_some());
    a.run_action(&ctx, ActionId::Ungroup);
    assert_eq!(a.ui.error, None);
    assert!(a.doc.data().instances.is_empty());
}

/// Nothing to undo is no reason to put a message over the drawing.
#[test]
fn an_idle_undo_says_nothing() {
    let mut a = App::new(None);
    a.run_action(&egui::Context::default(), ActionId::Undo);
    assert_eq!(a.ui.error, None);
}

/// Every group, inlay and design tool action with its reason for a selection that does not do.
#[test]
fn the_blocked_actions_of_groups_say_why() {
    use ActionId as A;
    let nothing = [
        A::Group,
        A::Ungroup,
        A::Duplicate,
        A::DuplicateLinked,
        A::Unlink,
        A::EditGroup,
        A::FitToStock,
        A::SkipCut,
        A::LinkedInlay,
    ];
    for id in nothing {
        let mut a = App::new(None);
        let why = (action(id).why)(&a);
        assert!(why.is_some(), "{id:?}");
        a.run_action(&egui::Context::default(), id);
        assert_eq!(a.ui.error, why, "{id:?}");
    }
}

/// The Array window makes no live array of an inlay, and says why: the program would be refused.
#[test]
fn a_live_array_of_an_inlay_is_refused_when_it_is_made() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops = vec![shapes::new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None)];
        patiocnc_core::ids::normalize(d);
        let id = d.loops[0].id;
        shapes::add_inlay(d, &[id].into());
    });
    let id = a.doc.data().loops[0].id;
    a.doc.set_selection([id].into());
    let before = a.doc.data().clone();
    (a.tools.array.cols, a.tools.array.rows) = (3.0, 1.0);
    a.tools.array.virtual_array = true;
    let said = a.array_selection().expect("a reason");
    assert!(said.contains("one plug for one pocket"), "{said}");
    assert_eq!(a.doc.data(), &before);
    // copies of its own are ordinary shapes
    a.tools.array.virtual_array = false;
    a.array_selection();
    assert_ne!(a.doc.data(), &before);
}

/// Array and copy and Mirror-copy make no second plug for the pocket of a linked inlay, and say why; its pocket alone is copied.
#[test]
fn copies_of_a_linked_inlay_say_why_not() {
    let (mut a, pocket) = app();
    a.doc.set_selection([pocket].into());
    a.add_linked_inlay();
    let plug = a.doc.selection().clone();
    assert!(plug
        .iter()
        .all(|&p| patiocnc_core::shapes::linked::is_result(
            a.doc.data(),
            a.doc.data().loops.iter().find(|l| l.id == p).unwrap()
        )));
    a.doc
        .set_selection(plug.into_iter().chain([pocket]).collect());
    let before = a.doc.data().clone();
    (a.tools.array.cols, a.tools.array.rows) = (2.0, 1.0);
    a.tools.array.virtual_array = false;
    let said = a.array_selection().expect("a reason");
    assert!(said.contains("the plug follows them"), "{said}");
    for id in [ActionId::MirrorCopyX, ActionId::MirrorCopyY] {
        assert_eq!((action(id).why)(&a).as_ref(), Some(&said));
        a.run_action(&egui::Context::default(), id);
        assert_eq!(a.ui.error.as_ref(), Some(&said));
    }
    assert_eq!(a.doc.data(), &before);
    // round a circle the plug is made for each copy
    a.tools.array.circular = true;
    a.tools.array.count = 2.0;
    (a.tools.array.cx, a.tools.array.cy) = (60.0, 60.0);
    assert_eq!(a.array_selection(), None);
    assert_ne!(a.doc.data(), &before);
    // and in a grid the pocket alone takes its plug along
    a.doc.undo(patiocnc_core::history::Scope::All).unwrap();
    a.tools.array.circular = false;
    a.doc.set_selection([pocket].into());
    assert_eq!(a.array_selection(), None);
    assert_ne!(a.doc.data(), &before);
}
