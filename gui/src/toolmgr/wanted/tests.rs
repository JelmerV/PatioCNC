use super::*;
use crate::app::{Step, ToolWin};
use eframe::egui::{self, Event, Key, Modifiers, RawInput};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::settings::{FieldContext, FieldValue};

/// A project with one Path operation, its form open.
fn project() -> (App, OperationId) {
    let mut a = App::new(None);
    let tools = patiocnc_core::setup::starter_tools(Default::default());
    a.libs.tool_libs.current_mut().tools = tools;
    let first = a.libs.tool_libs.current().tools[4].id.clone();
    a.apply_lib_tools();
    a.edit(None, |d| {
        d.loops = vec![patiocnc_core::shapes::new_rect(
            [0.0, 0.0],
            [80.0, 60.0],
            0.0,
            None,
        )];
        patiocnc_core::ids::normalize(d);
    });
    let shape = a.doc.data().loops[0].id;
    a.edit(None, |d| {
        patiocnc_core::shapes::add_operation(d, &[shape].into(), OpKind::Outside);
        d.ops[0].p.tool = first;
    });
    a.ui.step = Step::Operations;
    let id = a.doc.data().ops[0].id;
    (a, id)
}

/// The library as its *New tool* button fills it, then closed with Esc.
fn add_and_close(a: &mut App, change: impl Fn(&mut patiocnc_core::model::Tool)) -> String {
    let now = a.libs.tool_sel.clone();
    let lib = a.libs.tool_libs.current_mut();
    let from = lib.tools.iter().find(|t| t.id == now).cloned();
    let mut t = patiocnc_core::toollib::new_tool_from(from.as_ref(), false, "mm");
    change(&mut t);
    let id = t.id.clone();
    lib.tools.push(t);
    a.libs.tools_added.push(id.clone());
    a.libs.tool_sel = id.clone();
    a.tools_edited();
    close(a);
    id
}

fn close(a: &mut App) {
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    for frame in 0..6 {
        let mut input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1354.0, 640.0),
            )),
            time: Some(f64::from(frame) * 0.1),
            ..Default::default()
        };
        if frame == 4 {
            input.events.push(Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
        let _ = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
    }
    assert!(!a.ui.win.tools, "Esc closes the library");
}

fn tool_of(a: &App, s: Setting) -> Option<String> {
    match edit::get(&a.doc.data().ops[0].p, s, &FieldContext::default()) {
        Some(FieldValue::Tool(t)) => t,
        _ => None,
    }
}

#[test]
fn a_tool_added_from_an_operation_is_chosen_for_it_in_one_step() {
    let (mut a, op) = project();
    let before = a.doc.data().ops[0].p.tool.clone();
    a.open_tool_library(Wanted::Operation(op, Setting::Tool));
    assert_eq!(
        a.libs.tool_sel, before,
        "the library opens on the tool in use"
    );
    let id = add_and_close(&mut a, |t| t.dia = 4.0);
    assert_eq!(a.doc.data().ops[0].p.tool, id);
    a.run_action(
        &egui::Context::default(),
        crate::app::actions::ActionId::Undo,
    );
    assert_eq!(a.doc.data().ops[0].p.tool, before);
}

#[test]
fn the_second_and_the_corner_tool_get_the_tool_added_for_them() {
    let (mut a, op) = project();
    a.edit(None, |d| d.ops[0].p.kind = OpKind::Pocket);
    let main = a.doc.data().ops[0].p.tool.clone();
    a.open_tool_library(Wanted::Operation(op, Setting::Rest));
    let id = add_and_close(&mut a, |t| t.dia = 1.0);
    assert_eq!(tool_of(&a, Setting::Rest), Some(id), "{:?}", a.ui.error);
    a.edit(None, |d| d.ops[0].p.kind = OpKind::VCarve);
    a.open_tool_library(Wanted::Operation(op, Setting::Tool2));
    let id = add_and_close(&mut a, |t| t.dia = 5.0);
    assert_eq!(tool_of(&a, Setting::Tool2), Some(id));
    assert_eq!(a.doc.data().ops[0].p.tool, main, "the main tool stays");
}

#[test]
fn a_tool_that_does_not_fit_stays_in_the_library_and_that_is_said() {
    let (mut a, op) = project();
    let before = a.doc.data().ops[0].p.tool.clone();
    a.open_tool_library(Wanted::Operation(op, Setting::Tool));
    let id = add_and_close(&mut a, |t| t.shape = "pen".into());
    assert_eq!(a.doc.data().ops[0].p.tool, before);
    assert!(a.doc.data().tools.iter().any(|t| t.id == id));
    let note = a.ui.error.as_ref().map(|n| n.to_string());
    assert!(note.is_some_and(|n| n.contains("does not fit")), "said");
}

#[test]
fn a_library_opened_from_the_menu_changes_no_operation() {
    let (mut a, op) = project();
    let before = a.doc.data().ops[0].p.tool.clone();
    a.ui.win.tools = true;
    add_and_close(&mut a, |t| t.dia = 4.0);
    assert_eq!(a.doc.data().ops[0].p.tool, before);
    // and what was made then is not chosen at the next visit, which makes nothing
    a.open_tool_library(Wanted::Operation(op, Setting::Tool));
    close(&mut a);
    assert_eq!(a.doc.data().ops[0].p.tool, before);
}

#[test]
fn surface_gets_the_flat_cutter_made_for_it() {
    let (mut a, _) = project();
    a.open_tool_window(ToolWin::Surface);
    a.follow_surface();
    a.tools.surface.spec.as_mut().unwrap().depth = 1.5;
    a.open_tool_library(Wanted::Surface);
    let id = add_and_close(&mut a, |t| (t.shape, t.dia) = ("flat".into(), 40.0));
    let s = a.tools.surface.spec.as_ref().unwrap();
    assert_eq!((s.tool.as_str(), s.depth), (id.as_str(), 1.5));
}

/// The list of an operation's card, in the whole app: what is typed once it is open searches it.
#[test]
fn the_tool_list_of_an_operation_has_the_keyboard() {
    let (mut a, op) = project();
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    a.inspect_operation(&ctx, op);
    let mut time = 0.0;
    let mut frame = |a: &mut App, events: Vec<egui::Event>| {
        time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1354.0, 640.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
        crate::audit::texts(&out.shapes)
    };
    for _ in 0..5 {
        frame(&mut a, vec![]);
    }
    let tool = a.doc.data().ops[0].p.tool.clone();
    let name = (a.doc.data().tools.iter().find(|t| t.id == tool).unwrap())
        .name
        .clone();
    let texts = frame(&mut a, vec![]);
    let at = (texts.iter())
        .filter(|t| t.text.contains(&name) && t.rect.left() > 900.0)
        .map(|t| t.rect.center())
        .next_back()
        .unwrap_or_else(|| panic!("{:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>()));
    let press = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(&mut a, vec![egui::Event::PointerMoved(at)]);
    frame(&mut a, vec![press(true)]);
    frame(&mut a, vec![press(false)]);
    for _ in 0..3 {
        frame(&mut a, vec![]);
    }
    assert!(crate::widgets::any_popup_open(&ctx));
    assert!(ctx.egui_wants_keyboard_input());
}

/// Ids start again in each project, so what the library was opened for ends with the project.
#[test]
fn a_tool_added_for_one_project_is_not_chosen_in_the_next() {
    for add_first in [true, false] {
        let (mut a, op) = project();
        let next = a.doc.file().clone();
        a.open_tool_library(Wanted::Operation(op, Setting::Tool));
        let id = patiocnc_core::toollib::new_tool_from(None, false, "mm");
        let add = |a: &mut App| {
            let lib = a.libs.tool_libs.current_mut();
            lib.tools.push(id.clone());
            a.libs.tools_added.push(id.id.clone());
            a.libs.tool_sel = id.id.clone();
            a.tools_edited();
        };
        if add_first {
            add(&mut a);
        }
        a.doc.replace(next, String::new());
        a.reset_after_load();
        let tool = a.doc.data().ops[0].p.tool.clone();
        if !add_first {
            add(&mut a);
        }
        close(&mut a);
        assert_eq!(a.doc.data().ops[0].p.tool, tool, "added first: {add_first}");
        assert!(!a.doc.dirty());
    }
}
