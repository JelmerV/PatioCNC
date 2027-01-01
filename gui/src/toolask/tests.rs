use super::*;
use crate::app::Action;
use eframe::egui::{pos2, vec2, Event, Key, Rect};
use patiocnc_core::model::{ProjectFile, ToolSlot};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::shapes;
use std::path::PathBuf;

/// The rows of a question about the project open in `a`: its first operation's tool, another one of the rack and one that nothing in the
/// library comes near, each with a name that is long.
pub(crate) fn rows(a: &mut App) -> Vec<Row> {
    let library = a.libs.tool_libs.current().tools.clone();
    a.edit(None, |d| {
        let base = d.ops[0].clone();
        for (id, name, dia) in [
            ("x6", "6 mm two-flute upcut end mill with a long name", 6.0),
            (
                "x40",
                "40 mm surfacing cutter with replaceable inserts",
                40.0,
            ),
        ] {
            let mut t = library[1].clone();
            (t.id, t.name, t.dia) = (id.into(), name.into(), dia);
            d.tools.push(t);
            let mut o = base.clone();
            o.id = d.new_operation_id();
            o.p.tool = id.into();
            d.ops.push(o);
        }
    });
    let d = a.doc.data();
    let mut rows = toolswap::foreign(d, &library);
    toolswap::suggest(d, &mut rows, &library, &[]);
    // a choice with a remark
    rows[0].pick = Some(library[2].id.clone());
    rows
}

/// A project of somebody else: two operations with a 6 mm end mill and one with a 40 mm cutter that no library here has.
fn project() -> ProjectFile {
    let mut f = shapes::blank_project();
    let mut six = f.data.tools[0].clone();
    (six.id, six.name, six.sys) = ("x6".into(), "Their 6 mm".into(), "mm".into());
    (six.shape, six.dia) = ("flat".into(), 6.0);
    let mut big = six.clone();
    (big.id, big.name, big.dia) = ("x40".into(), "Their 40 mm".into(), 40.0);
    f.data.tools = vec![six, big];
    f.data.loops = vec![shapes::new_rect([10.0, 10.0], [90.0, 90.0], 0.0, None)];
    patiocnc_core::ids::normalize(&mut f.data);
    let sel = [f.data.loops[0].id].into_iter().collect();
    for _ in 0..3 {
        shapes::add_operation(&mut f.data, &sel, OpKind::Outside);
    }
    for (o, id) in f.data.ops.iter_mut().zip(["x6", "x40", "x6"]) {
        o.p.tool = id.into();
    }
    f
}

/// [`project`] saved in a folder of its own.
fn saved(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("patio-toolask-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("theirs.patio");
    std::fs::write(&path, patiocnc_core::save_project(&project()).unwrap()).unwrap();
    path
}

/// The app with a 1/4" end mill in slot 3 of its machine's rack, and that tool's id.
fn app() -> (App, String) {
    let mut a = App::new(None);
    let quarter = a.libs.tool_libs.current().tools[2].clone();
    assert_eq!((quarter.shape.as_str(), quarter.dia), ("flat", 6.35));
    let def = a.libs.machines.def.clone();
    let m = a.libs.machines.get_mut(&def).unwrap();
    m.tool_table = vec![ToolSlot {
        tool_id: quarter.id.clone(),
        number: 3,
        length_offset: None,
        note: String::new(),
    }];
    (a, quarter.id)
}

fn tools(a: &App) -> Vec<&str> {
    let ops = a.doc.data().ops.iter();
    ops.map(|o| o.p.tool.as_str()).collect()
}

fn has(libs: &ToolLibs, id: &str) -> bool {
    libs.libs.iter().any(|l| l.tools.iter().any(|t| t.id == id))
}

#[test]
fn opening_a_project_asks_and_replacing_reaches_every_operation() {
    let path = saved("replace");
    let path = path.to_str().unwrap();
    let (mut a, quarter) = app();
    a.open(path);
    let rows = a.libs.tool_question.clone().expect("the question");
    let got: Vec<_> = (rows.iter())
        .map(|r| (r.tool.id.as_str(), r.ops, r.pick.as_deref()))
        .collect();
    assert_eq!(
        got,
        [("x6", 2, Some(quarter.as_str())), ("x40", 1, None)],
        "what is in the rack is suggested"
    );
    assert!(!a.doc.dirty(), "asking changes nothing");
    a.answer_tool_question(Answer::Replace);
    assert_eq!(tools(&a), [quarter.as_str(), "x40", quarter.as_str()]);
    assert!(a.libs.tool_question.is_none() && a.doc.dirty());

    // the replaced tool is not saved in the library, the one that stays is
    let saved = a.libs.tool_libs_to_save();
    assert!(!has(&saved, "x6") && has(&saved, "x40"));

    // one step back, and the tool is there to go back to
    a.do_undo();
    assert_eq!(tools(&a), ["x6", "x40", "x6"]);
    a.do_redo();
    assert_eq!(tools(&a), [quarter.as_str(), "x40", quarter.as_str()]);

    // with the next project the replaced tool is gone from the library, so the same file asks again, about that tool only
    a.perform(Action::New);
    assert!(!has(&a.libs.tool_libs, "x6") && has(&a.libs.tool_libs, "x40"));
    assert!(a.libs.tool_question.is_none());
    a.open(path);
    let rows = a.libs.tool_question.as_ref().expect("asked again");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tool.id, "x6");
}

#[test]
fn keeping_the_tools_puts_them_in_the_library_and_does_not_ask_again() {
    let path = saved("keep");
    let path = path.to_str().unwrap();
    let (mut a, _) = app();
    a.open(path);
    a.answer_tool_question(Answer::Keep);
    assert_eq!(tools(&a), ["x6", "x40", "x6"]);
    assert!(!a.doc.dirty());
    assert!(has(&a.libs.tool_libs_to_save(), "x6"));
    a.open(path);
    assert!(a.libs.tool_question.is_none());
}

#[test]
fn a_replaced_tool_edited_since_stays_in_the_library() {
    let path = saved("edited");
    let (mut a, _) = app();
    a.open(path.to_str().unwrap());
    a.answer_tool_question(Answer::Replace);
    let mut theirs = a.libs.tool_libs.current_mut().tools.iter_mut();
    theirs.find(|t| t.id == "x6").unwrap().feed = 1234.0;
    a.perform(Action::New);
    assert!(has(&a.libs.tool_libs, "x6"));
}

#[test]
fn a_replaced_tool_put_in_the_rack_stays_in_the_library() {
    let path = saved("racked");
    let (mut a, _) = app();
    a.open(path.to_str().unwrap());
    a.answer_tool_question(Answer::Replace);
    let def = a.libs.machines.def.clone();
    a.libs.machines.get_mut(&def).unwrap().tool_table[0].tool_id = "x6".into();
    a.perform(Action::New);
    assert!(has(&a.libs.tool_libs, "x6"));
}

#[test]
fn a_project_with_tools_of_the_library_does_not_ask() {
    let (mut a, quarter) = app();
    let mut f = project();
    f.data.tools.clear();
    f.data
        .ops
        .iter_mut()
        .for_each(|o| o.p.tool = quarter.clone());
    a.doc.replace(f, String::new());
    a.ask_about_tools(toolswap::foreign(
        a.doc.data(),
        &a.libs.tool_libs.current().tools,
    ));
    assert!(a.libs.tool_question.is_none());
}

#[test]
fn finishing_the_setup_asks_about_the_tools_of_the_open_project() {
    let path = saved("setup");
    let (mut a, _) = app();
    a.open(path.to_str().unwrap());
    a.ui.setup.start(true);
    let w = std::mem::take(&mut a.ui.setup);
    a.apply_setup(w);
    assert_eq!(tools(&a), ["x6", "x40", "x6"], "no operation moved");
    let rows = a.libs.tool_question.as_ref().expect("the question");
    let pick = rows[0].pick.clone().expect("a starter tool");
    let library = a.libs.tool_libs.current();
    assert!(library.tools.iter().any(|t| t.id == pick));
}

/// One frame with these events; where each text was drawn.
fn frame(
    a: &mut App,
    ctx: &egui::Context,
    t: &mut f64,
    events: Vec<Event>,
) -> Vec<(egui::Pos2, String)> {
    fn texts(s: &egui::Shape, out: &mut Vec<(egui::Pos2, String)>) {
        match s {
            egui::Shape::Text(t) => {
                let at = t.pos + t.galley.rect.center().to_vec2();
                out.push((at, t.galley.text().to_string()));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|x| texts(x, out)),
            _ => {}
        }
    }
    *t += 0.1;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1500.0, 1000.0))),
        time: Some(*t),
        events,
        ..Default::default()
    };
    let mut out = vec![];
    for c in &crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui)).shapes {
        texts(&c.shape, &mut out);
    }
    out
}

#[test]
fn the_window_replaces_on_its_button_and_keeps_on_escape() {
    let path = saved("window");
    let (mut a, quarter) = app();
    a.libs.libs_dirty = false;
    let (ctx, mut t) = (egui::Context::default(), 0.0);
    let open = |a: &mut App, t: &mut f64| {
        a.open(path.to_str().unwrap());
        // this process shares its config folder with other tests: nothing is written
        a.libs.libs_dirty = false;
        a.libs.machines_dirty = false;
        let mut at = vec![];
        for _ in 0..4 {
            at = frame(a, &ctx, t, vec![]);
        }
        at
    };
    let at = open(&mut a, &mut t);
    let shown = |s: &str| at.iter().find(|(_, x)| x.starts_with(s)).map(|(p, _)| *p);
    assert!(shown("Their 6 mm").is_some(), "{at:?}");
    assert!(
        shown("T3  1/4\" flat").is_some(),
        "the slot is named: {at:?}"
    );
    assert!(shown("Wider:").is_some());
    let button = shown("Replace the tools").expect("the button");
    let click = |a: &mut App, t: &mut f64, pos: egui::Pos2| {
        let press = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(a, &ctx, t, vec![Event::PointerMoved(pos)]);
        frame(a, &ctx, t, vec![press(true)]);
        frame(a, &ctx, t, vec![press(false)]);
        a.libs.libs_dirty = false;
    };
    click(&mut a, &mut t, button);
    assert_eq!(tools(&a), [quarter.as_str(), "x40", quarter.as_str()]);
    assert!(a.libs.tool_question.is_none());

    a.doc.clear_dirty();
    let at = open(&mut a, &mut t);
    let list = at.iter().find(|(_, x)| x.starts_with("T3  1/4"));
    click(&mut a, &mut t, list.expect("the list").0);
    assert!(crate::widgets::any_popup_open(&ctx));
    let esc = || Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    frame(&mut a, &ctx, &mut t, vec![esc()]);
    assert!(!crate::widgets::any_popup_open(&ctx));
    assert!(a.libs.tool_question.is_some(), "Esc closed the list only");
    // the window behind it stays: one Esc answers one question
    a.ui.win.export_warn = true;
    frame(&mut a, &ctx, &mut t, vec![esc()]);
    a.libs.libs_dirty = false;
    assert!(a.libs.tool_question.is_none() && a.ui.win.export_warn);
    assert_eq!(tools(&a), ["x6", "x40", "x6"]);
}
