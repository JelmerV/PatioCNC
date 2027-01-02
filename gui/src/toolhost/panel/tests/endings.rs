//! How a tool ends, what the inspector shows then, and what the tool works on when the project changes under it.
use super::*;
use crate::panels::Subject;
use patiocnc_core::selection::Selection;

type State = (&'static str, fn(&mut App), &'static str);

/// The states of the inspector a tool can be opened on, with a text of each.
fn subjects() -> Vec<State> {
    vec![
        ("shapes", |a| a.ui.step = Step::Design, "Keep proportions"),
        (
            "job",
            |a| {
                a.ui.step = Step::Design;
                a.doc.sel_mut().clear();
            },
            "Job setup",
        ),
        (
            "job over the shapes",
            |a| {
                a.ui.step = Step::Operations;
                a.ui.inspector = Some((Step::Operations, Subject::Job));
            },
            "Job setup",
        ),
        (
            "operation",
            |a| {
                a.ui.step = Step::Operations;
                let id = a.doc.data().ops[0].id;
                a.doc.set_active_op(Some(id));
                a.ui.op_sel = [id].into();
            },
            "Save as preset…",
        ),
        ("summary", |a| a.ui.step = Step::Export, "Summary"),
        (
            "job in Preview",
            |a| {
                a.ui.step = Step::Export;
                a.ui.inspector = Some((Step::Export, Subject::Job));
            },
            "Back to summary",
        ),
    ]
}

/// The program of two operations, its inspector as `set` makes it and scrolled down.
fn rig(set: fn(&mut App)) -> Rig {
    let mut app = App::new(None);
    app.doc.replace(
        patiocnc_core::load_project(include_str!(
            "../../../../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap(),
        String::new(),
    );
    (app.ui.show_left, app.ui.show_right) = (true, true);
    let first = app.doc.data().loops[0].id;
    app.doc.set_selection([first].into());
    app.regenerate();
    app.finish_checks();
    set(&mut app);
    let mut rig = Rig::new(app, WIDE, 1.);
    let over = Pos2::new(1200., 300.);
    rig.frame(vec![Event::PointerMoved(over)]);
    rig.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0., -60.),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    }]);
    rig.frame(vec![Event::PointerMoved(Pos2::new(700., 636.))]);
    for _ in 0..10 {
        rig.settle();
    }
    rig
}

/// The texts of the inspector and where they are.
fn inspector(rig: &Rig) -> Vec<(String, Rect)> {
    let left = rig.size.x - 360.;
    let at = |r: &Rect| r.left() >= left && r.top() > 40. && r.bottom() < rig.size.y - 30.;
    (rig.texts.iter()).filter(|(_, r)| at(r)).cloned().collect()
}

/// Whatever the inspector showed is back as it was, scrolled as it was, however the tool ends; and a tool that ends without
/// Apply has changed nothing.
#[test]
fn the_subject_that_was_there_returns_however_a_tool_ends() {
    type End = (&'static str, fn(&mut Rig));
    let ends: [End; 6] = [
        ("Close", |r| {
            let b = r.button("Close");
            r.click(b.center());
        }),
        ("the cross", |r| {
            let fields = r.parts().unwrap().fields;
            r.click(fields.right_top() + vec2(-13., -space::S - 13.));
        }),
        ("Esc", Rig::escape),
        ("a right-click on the drawing", |r| {
            let p = r.view().right_bottom() - vec2(30., 30.);
            if !r.app.ui.only_3d() {
                r.press(p, PointerButton::Secondary);
            } else {
                r.escape();
            }
        }),
        ("another tool", |r| {
            r.app.open_tool_window(ToolWin::Surface);
            r.settle();
            r.escape();
        }),
        ("another step and back", |r| {
            let step = r.app.ui.step;
            let other = if step == Step::Design {
                Step::Operations
            } else {
                Step::Design
            };
            r.app.ui.step = other;
            r.settle();
            assert_eq!(r.parts(), None);
            r.app.ui.step = step;
            r.settle();
        }),
    ];
    for (subject, set, shows) in subjects() {
        let mut rig = rig(set);
        assert!(rig.has(tr(shows)), "{subject}: {:?}", inspector(&rig));
        for (how, end) in ends {
            // the inspector forgets a subject that was asked for when its step is left, with or without a tool
            if how.starts_with("another step") && rig.app.ui.inspector.is_some() {
                continue;
            }
            for t in tasks() {
                let id = t.descriptor().id;
                let what = format!("{subject}, {id:?}, {how}");
                let before = (inspector(&rig), rig.app.ui.inspector);
                let data = rig.app.doc.data().clone();
                rig.app.open_tool_window(ToolWin::Shape(id));
                rig.settle();
                assert!(rig.parts().is_some(), "{what}");
                assert!(!rig.has(tr(shows)), "{what}: the subject is under it");
                assert_eq!(rig.app.ui.inspector, before.1, "{what}");
                end(&mut rig);
                assert_eq!(rig.app.tools.host.open, None, "{what}");
                assert!(*rig.app.doc.data() == data, "{what}: the project");
                for _ in 0..3 {
                    rig.settle();
                }
                assert_eq!((inspector(&rig), rig.app.ui.inspector), before, "{what}");
            }
        }
    }
}

/// An inspector that was put away comes for the tool and goes with it, but stays when something else asked for it.
#[test]
fn a_hidden_inspector_is_hidden_again_after_the_tool() {
    let mut rig = Rig::new(drawing_for(&offset::OFFSET), WIDE, 1.);
    rig.app.ui.show_right = false;
    rig.settle();
    let wide = rig.view();
    open(&mut rig.app, offset::ID);
    rig.settle();
    assert!(rig.parts().is_some());
    // one tool after another is one stay
    open(&mut rig.app, corners::ID);
    rig.settle();
    rig.escape();
    assert!(!rig.app.ui.show_right);
    assert_eq!(rig.view(), wide);
    open(&mut rig.app, offset::ID);
    rig.settle();
    let ctx = rig.ctx.clone();
    rig.app.open_job_setup(&ctx);
    rig.settle();
    assert_eq!(rig.app.tools.host.open, None, "Job setup was asked for");
    assert!(rig.has(tr("Job setup")));
}

/// Another project leaves the inspector as the person had it before the tool: shown or put away, as without a tool.
#[test]
fn another_project_leaves_the_inspector_as_it_was_before_the_tool() {
    for shown in [false, true] {
        for tool in [false, true] {
            let mut rig = Rig::new(drawing_for(&offset::OFFSET), WIDE, 1.);
            rig.app.ui.show_right = shown;
            rig.settle();
            if tool {
                open(&mut rig.app, offset::ID);
                rig.settle();
            }
            rig.app.new_project();
            rig.settle();
            assert_eq!(rig.app.ui.show_right, shown, "with a tool: {tool}");
        }
    }
}

/// An operation or Job setup that is asked for is shown, not left under the tool; a click on the drawing goes on with the tool.
#[test]
fn another_subject_that_is_asked_for_ends_the_tool() {
    let mut rig = rig(|a| a.ui.step = Step::Operations);
    let nest = ToolWin::Shape(nest::ID);
    rig.app.open_tool_window(nest);
    rig.settle();
    let other = rig.app.doc.data().loops[1].id;
    rig.app.doc.set_selection([other].into());
    rig.settle();
    assert!(rig.parts().is_some(), "the tool follows the selection");
    type Ask = fn(&mut App, &egui::Context);
    let asks: [(&str, Ask, &str); 3] = [
        (
            "its card",
            |a, ctx| a.inspect_operation(ctx, a.doc.data().ops[1].id),
            "Save as preset…",
        ),
        (
            "the operations",
            |a, _| a.ui.show_operations(),
            "Save as preset…",
        ),
        ("Job setup", |a, ctx| a.open_job_setup(ctx), "Job setup"),
    ];
    for (what, ask, shows) in asks {
        rig.app.open_tool_window(nest);
        rig.settle();
        assert!(rig.parts().is_some(), "{what}");
        let ctx = rig.ctx.clone();
        ask(&mut rig.app, &ctx);
        rig.settle();
        assert_eq!(rig.app.tools.host.open, None, "{what}");
        assert!(rig.app.ui.panel_visible(Side::Right), "{what}");
        assert!(rig.has(tr(shows)), "{what}");
    }
}

/// An undo that takes away the shapes of the tool ends it; any other undo leaves it open on the project as it is then.
#[test]
fn an_undo_leaves_no_tool_on_shapes_that_are_gone() {
    for t in tasks() {
        let d = t.descriptor();
        let mut rig = Rig::with(t, WIDE, 1.);
        rig.escape();
        rig.app.edit(Some("Add"), |d| {
            d.loops
                .push(shapes::new_rect([10., 10.], [40., 30.], 0., None));
            patiocnc_core::ids::normalize(d);
        });
        let new = rig.app.doc.data().loops.last().unwrap().id;
        rig.app.doc.set_selection([new].into());
        rig.app.open_tool_window(ToolWin::Shape(d.id));
        rig.settle();
        let needs = rig.app.shape_tool_why(d).is_none() && d.scope == tools::Scope::Selection;
        rig.app.do_undo();
        rig.settle();
        assert_eq!(rig.app.tools.host.open.is_none(), needs, "{:?}", d.id);
        assert!(rig.app.canvas.ghost.loops.is_empty() || !needs);
    }
    // the shapes stay, but not as the plan on screen has them
    let mut rig = Rig::with(&offset::OFFSET, WIDE, 1.);
    let ids = rig.app.doc.selection().clone();
    rig.app.edit(Some("Move"), |d| {
        d.loops.iter_mut().for_each(|l| {
            l.pts
                .moving()
                .iter_mut()
                .step_by(2)
                .for_each(|x| *x += 20 * 1000)
        })
    });
    rig.app.doc.set_selection(ids.clone());
    rig.settle();
    let moved = rig.app.canvas.ghost.loops.clone();
    rig.app.do_undo();
    assert_eq!(*rig.app.doc.selection(), ids);
    // the next frame has the click on Apply in it
    let apply = rig.button("Apply").center();
    rig.click(apply);
    let wrote = points(&rig.app);
    let twin = Rig::with(&offset::OFFSET, WIDE, 1.);
    let mut twin = twin;
    let apply = twin.button("Apply").center();
    twin.click(apply);
    assert_eq!(wrote, points(&twin.app));
    assert!(moved.iter().all(|l| !wrote.contains(&l.pts.to_vec())));
}

/// Another project ends the tool, and nothing that was chosen for the shapes of the one before is there for shapes of the new
/// one with the same ids.
#[test]
fn another_project_ends_the_tool() {
    use patiocnc_core::tools::fit_joints as fj;
    let mut rig = Rig::with(&fj::FIT_JOINTS, WIDE, 1.);
    let values = |r: &Rig| r.app.tools.host.values_of(fj::ID).unwrap();
    let key = rig.app.joint_marks().as_ref().as_ref().unwrap().rows[0].key;
    let text = fj::with_feature(&values(&rig), key, false, None, false);
    let ctx = FieldContext::default();
    let host = &mut rig.app.tools.host;
    assert!(host.set(fj::ID, fj::FEATURES, FieldValue::Text(text), &ctx));
    rig.settle();
    let file = rig.app.doc.file().clone();
    let shapes: Selection = rig.app.doc.selection().clone();
    rig.app.new_project();
    rig.settle();
    assert_eq!((rig.app.tools.host.open, rig.parts()), (None, None));
    rig.app.doc.replace(file, String::new());
    rig.app.doc.set_selection(shapes);
    open(&mut rig.app, fj::ID);
    rig.settle();
    let features = values(&rig).get(fj::FEATURES).cloned();
    assert_eq!(features, Some(FieldValue::Text(String::new())));
}

/// A box opened again shows its own settings in the panel; Apply changes that box, and an undo of the box itself ends the
/// tool instead of leaving it to add another one.
#[test]
fn a_box_opened_again_is_in_the_panel_with_its_settings() {
    let mut app = drawing_for(&boxes::BOX);
    let ctx = FieldContext::default();
    let width = |a: &mut App, mm| {
        let host = &mut a.tools.host;
        assert!(host.set(boxes::ID, boxes::WIDTH, FieldValue::Length(mm), &ctx));
    };
    width(&mut app, 123.);
    open(&mut app, boxes::ID);
    assert!(app.apply_shape_tool(boxes::ID));
    width(&mut app, 200.);
    let plates = app.doc.data().loops.len();
    let mut rig = Rig::new(app, WIDE, 1.);
    open(&mut rig.app, boxes::ID);
    rig.settle();
    assert!(rig.has("123"), "{:?}", inspector(&rig));
    assert!(rig.has(tr("No preview")));
    // closed without Apply: the person's own values are back, the box is as it was
    let data = rig.app.doc.data().clone();
    rig.escape();
    assert!(*rig.app.doc.data() == data);
    let own = |r: &Rig| r.app.tools.host.values_of(boxes::ID).unwrap();
    assert_eq!(own(&rig).length(boxes::WIDTH), Some(200.));
    open(&mut rig.app, boxes::ID);
    rig.settle();
    width(&mut rig.app, 150.);
    let apply = rig.button("Apply").center();
    rig.click(apply);
    assert_eq!(rig.app.doc.data().loops.len(), plates, "the same box");
    assert!(*rig.app.doc.data() != data);
    assert_eq!(rig.parts(), None);
    open(&mut rig.app, boxes::ID);
    rig.settle();
    rig.app.do_undo();
    rig.settle();
    assert!(rig.app.tools.host.is_open(boxes::ID), "the box is there");
    assert!(rig.has("123"), "with the settings it has now");
    rig.app.do_undo();
    rig.settle();
    assert_eq!(rig.app.tools.host.open, None, "the box is gone");
}

/// Opening a group ends the tool; one opened inside works on the shapes there, and after Done on the group.
#[test]
fn a_group_opened_or_closed_leaves_no_old_plan() {
    use patiocnc_core::commands::groups;
    let mut app = drawing_for(&offset::OFFSET);
    let shapes = app.doc.selection().clone();
    let group = groups::group(&mut app.doc, &shapes).unwrap().value;
    app.doc.set_selection(group.selection.clone());
    let mut rig = Rig::new(app, WIDE, 1.);
    open(&mut rig.app, offset::ID);
    rig.settle();
    rig.app.edit_group();
    rig.settle();
    assert!(rig.app.part_editing());
    assert_eq!(rig.app.tools.host.open, None);
    let one = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([one].into());
    open(&mut rig.app, offset::ID);
    rig.settle();
    assert!(rig.app.finish_part_edit());
    rig.settle();
    if rig.app.tools.host.is_open(offset::ID) {
        rig.app.doc.set_selection(group.selection);
        rig.settle();
        let before = points(&rig.app).len();
        let apply = rig.button("Apply").center();
        rig.click(apply);
        assert_eq!(points(&rig.app).len(), before + 3, "every shape of it");
    }
}

/// Inches or millimetres: the same length, shown in the unit chosen while the tool is open.
#[test]
fn a_change_of_unit_keeps_the_values() {
    let mut rig = Rig::with(&offset::OFFSET, WIDE, 1.);
    let ctx = FieldContext::default();
    let v = FieldValue::Length(25.4);
    let host = &mut rig.app.tools.host;
    assert!(host.set(offset::ID, offset::DISTANCE, v, &ctx));
    rig.settle();
    assert!(rig.has("25.4"));
    rig.app.ui.disp_in = true;
    rig.settle();
    assert!(!rig.has("25.4") && rig.texts.iter().any(|(t, _)| t == "1"));
    let v = rig.app.tools.host.values_of(offset::ID).unwrap();
    assert_eq!(v.length(offset::DISTANCE), Some(25.4));
}

/// Apply is grey while the plan on screen has nothing in it, and says why; it comes back with something to do. The panel says it
/// once.
#[test]
fn apply_is_grey_when_there_is_nothing_to_do() {
    use patiocnc_core::tools::{clean, fit_joints};
    let count = |rig: &Rig, text: &str| rig.texts.iter().filter(|(t, _)| t.contains(text)).count();
    for (id, why) in [
        (clean::ID, "Nothing to clean up."),
        (fit_joints::ID, "No joints were found in these shapes."),
    ] {
        let t = tools::find(id).unwrap();
        let mut rig = Rig::with(t, WIDE, 1.);
        let apply = |rig: &mut Rig| {
            let steps = rig.app.doc.history().undo_len();
            let at = rig.button("Apply").center();
            rig.click(at);
            rig.app.doc.history().undo_len() - steps
        };
        assert_eq!(apply(&mut rig), 1, "{id:?}: something to do");
        rig.app.set_up(|d| {
            d.loops = vec![
                shapes::new_circle([60., 60.], 20., None),
                shapes::new_circle([140., 60.], 20., None),
            ];
        });
        let all = rig.app.doc.data().loops.iter().map(|l| l.id).collect();
        rig.app.doc.set_selection(all);
        rig.app.open_tool_window(ToolWin::Shape(id));
        rig.settle();
        assert_eq!(count(&rig, why), 1, "{id:?}: {:?}", inspector(&rig));
        rig.frame(vec![Event::PointerMoved(rig.button("Apply").center())]);
        rig.settle();
        rig.settle();
        assert_eq!(count(&rig, why), 2, "{id:?}: the button says it too");
        rig.frame(vec![Event::PointerMoved(Pos2::new(700., 300.))]);
        rig.settle();
        assert_eq!(apply(&mut rig), 0, "{id:?}");
        assert_eq!(rig.app.tools.note, None, "{id:?}: it was not run");
    }
}
