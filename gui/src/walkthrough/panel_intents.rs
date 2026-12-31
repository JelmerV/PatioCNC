//! The project panel through the whole window (Ext 2b-1): its cards draw from the project and ask for their edits, the
//! panel makes them after drawing. Drawn with nothing typed it never calls the document; a click is one undo step.

use super::*;
use crate::app::Step;
use patiocnc_core::shapes;

/// One frame of the whole window with these events; the text it drew, with where each piece is.
fn frame(
    a: &mut App,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    t: &mut f64,
) -> Vec<(String, Pos2)> {
    *t += 0.05;
    a.libs.libs_dirty = false;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1500.0, 1000.0))),
        time: Some(*t),
        events,
        ..Default::default()
    };
    let out = crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui));
    out.shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some((
                t.galley.text().to_string(),
                t.pos + egui::vec2(6.0, t.galley.size().y / 2.0),
            )),
            _ => None,
        })
        .collect()
}

/// A click on the topmost piece of text that reads `label`.
fn click(a: &mut App, ctx: &egui::Context, label: &str, t: &mut f64) {
    let text = frame(a, ctx, vec![], t);
    let pos = text
        .iter()
        .filter(|(s, _)| s == label)
        .map(|(_, p)| *p)
        .min_by(|p, q| p.y.total_cmp(&q.y))
        .unwrap_or_else(|| panic!("no `{label}` in {text:?}"));
    frame(a, ctx, vec![egui::Event::PointerMoved(pos)], t);
    for pressed in [true, false] {
        frame(
            a,
            ctx,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            t,
        );
    }
}

#[test]
fn the_panel_asks_for_nothing_until_a_click_and_a_click_is_one_undo_step() {
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.open(
        root()
            .join("tests/data/outside_holes.project.json")
            .to_str()
            .unwrap(),
    );
    let mut t = 0.0;
    // every card drawn in both steps: the document is not written to and no gesture opens
    let before = (a.doc.edit_ver(), a.doc.history().undo_len());
    for step in [Step::Design, Step::Operations] {
        a.ui.step = step;
        for _ in 0..4 {
            frame(&mut a, &ctx, vec![], &mut t);
            assert!(!a.doc.in_continuous(), "{step:?}: a gesture without input");
        }
    }
    assert_eq!((a.doc.edit_ver(), a.doc.history().undo_len()), before);
    assert!(!a.doc.dirty());

    // a new operation for the selected shape, asked for by its button
    let project = a.doc.data().clone();
    let shape = project.loops[0].id;
    a.doc.set_selection(Selection::from([shape]));
    click(&mut a, &ctx, "+ Add operation", &mut t);
    for _ in 0..3 {
        frame(&mut a, &ctx, vec![], &mut t);
    }
    click(&mut a, &ctx, "Pocket", &mut t);
    frame(&mut a, &ctx, vec![], &mut t);
    let d = a.doc.data();
    assert_eq!(d.ops.len(), project.ops.len() + 1);
    let new = d.ops.last().unwrap();
    assert_eq!(new.p.kind, patiocnc_core::opkind::OpKind::Pocket);
    assert_eq!(d.act, Some(new.id));
    assert!(d.loops[0].uses_operation(new.id));
    assert!(!a.doc.in_continuous(), "the click's gesture is closed");
    assert_eq!(a.doc.history().undo_len(), before.1 + 1);
    assert!(a.doc.undo(patiocnc_core::history::Scope::All).is_some());
    // everything is back but the operation counter: an id is never used twice
    let mut back = a.doc.data().clone();
    assert_eq!(back.oid, project.oid + 1);
    back.oid = project.oid;
    assert_eq!(back, project);
}

#[test]
fn undo_after_deleting_a_whole_imported_drawing_brings_it_back() {
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.open(
        root()
            .join("tests/data/outside_holes.project.json")
            .to_str()
            .unwrap(),
    );
    a.ui.step = Step::Design;
    let mut t = 0.0;
    a.edit(None, |d| {
        d.groups.push(patiocnc_core::model::ShapeGroup {
            id: 77,
            name: "logo.svg".into(),
            locked: false,
            linked: None,
            generated: None,
            text: None,
        });
        for l in &mut d.loops {
            l.grp = Some(77);
        }
    });
    for _ in 0..3 {
        frame(&mut a, &ctx, vec![], &mut t);
    }
    let before = (a.doc.data().clone(), a.doc.history().undo_len());
    let all: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
    a.doc.set_selection(all);
    a.delete_selection();
    // the panel drawn afterwards adds no step of its own: the delete forgot the drawing itself
    for _ in 0..3 {
        frame(&mut a, &ctx, vec![], &mut t);
    }
    assert!(a.doc.data().loops.is_empty() && a.doc.data().groups.is_empty());
    assert_eq!(a.doc.history().undo_len(), before.1 + 1);
    a.do_undo();
    for _ in 0..3 {
        frame(&mut a, &ctx, vec![], &mut t);
    }
    assert_eq!(
        *a.doc.data(),
        before.0,
        "one undo brings the shapes and their drawing back"
    );
}

#[test]
fn comparison_and_check_links_focus_only_the_requested_operation() {
    use patiocnc_core::checks::{Finding, Kind};
    for compare in [true, false] {
        let mut a = App::new(None);
        a.open(
            root()
                .join("tests/data/two_ops_toolchange.project.json")
                .to_str()
                .unwrap(),
        );
        let target = a.doc.data().ops[0].id;
        let other = a.doc.data().ops[1].id;
        a.ui.step = Step::Operations;
        a.doc.set_active_op(Some(other));
        a.ui.op_sel.insert(other);
        if compare {
            a.edit(None, |d| d.ops[0].p.depth += 1.);
            a.ui.win.compare = true;
        } else {
            a.ui.op_sel.insert(target);
            a.start_generation();
            a.finish_generation();
            a.finish_checks();
            a.tp.state.checks.set(
                vec![(
                    0,
                    Finding {
                        sheet: None,
                        remedy: None,
                        kind: Kind::OutOfArea,
                        op: Some(0),
                        mv: Some(0),
                        at: [0.; 3],
                        count: 1,
                        msg: "Outside machine".into(),
                        clamps: vec![],
                    },
                )],
                a.doc.data(),
            );
            a.ui.win.checks = true;
        }
        let ctx = egui::Context::default();
        let mut t = 0.;
        let before = a.doc.history().undo_len();
        a.ui.prefs
            .sidebar_collapsed
            .push("operations.operations".into());
        for _ in 0..6 {
            frame(&mut a, &ctx, vec![], &mut t);
        }
        let text = frame(&mut a, &ctx, vec![], &mut t);
        let label = if compare {
            &text
                .iter()
                .find(|(s, _)| s.starts_with('•') && s.contains("depth"))
                .expect("depth change in comparison")
                .0
        } else {
            "Go to operation"
        };
        let row = egui::Id::unique(("test_op_row", target));
        assert!(ctx.data(|d| d.get_temp::<egui::Id>(row)).is_none());
        click(&mut a, &ctx, label, &mut t);
        for _ in 0..4 {
            frame(&mut a, &ctx, vec![], &mut t);
        }
        let id = ctx
            .data(|d| d.get_temp::<egui::Id>(row))
            .expect("operation row");
        let response = ctx.read_response(id).expect("row remains visible");
        assert!(response.interact_rect.contains(response.rect.center()));
        assert_eq!(a.doc.data().act, Some(target), "{label}");
        assert_eq!(a.ui.op_sel, [target].into_iter().collect(), "{label}");
        assert_eq!(a.doc.history().undo_len(), before);
    }
}

#[test]
fn applying_a_preset_exits_multi_edit_and_keeps_the_selected_geometry() {
    let mut a = App::new(None);
    a.open(
        root()
            .join("tests/data/two_ops_toolchange.project.json")
            .to_str()
            .unwrap(),
    );
    let d = a.doc.data();
    let preset =
        patiocnc_core::op_presets::Preset::capture("Shop cut".into(), &d.ops[0], d).unwrap();
    let shape = d.loops[0].id;
    let active = d.ops[1].id;
    a.ui.op_sel = d.ops.iter().map(|o| o.id).collect();
    a.ui.prefs.operation_presets = vec![preset];
    a.ui.step = Step::Operations;
    a.doc.set_active_op(Some(active));
    a.doc.set_selection(Selection::from([shape]));
    let before = a.doc.history().undo_len();
    let ctx = egui::Context::default();
    let mut t = 0.;
    for _ in 0..5 {
        frame(&mut a, &ctx, vec![], &mut t);
    }
    click(&mut a, &ctx, "Preset", &mut t);
    for _ in 0..3 {
        frame(&mut a, &ctx, vec![], &mut t);
    }
    click(&mut a, &ctx, "Shop cut", &mut t);
    frame(&mut a, &ctx, vec![], &mut t);
    let d = a.doc.data();
    assert_eq!(d.ops.len(), 3);
    let id = d.ops[2].id;
    assert_eq!(d.act, Some(id));
    assert_eq!(a.ui.op_sel, [id].into_iter().collect());
    assert!(d.loops[0].uses_operation(id));
    assert_eq!(a.doc.selection(), &Selection::from([shape]));
    assert_eq!(a.doc.history().undo_len(), before + 1);
}

/// "Cut from" on the plug's card puts the plug on a sheet of its own and back beside its pocket, one undo step each.
#[test]
fn the_plug_card_puts_the_plug_on_a_sheet_and_back() {
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops.clear();
        d.ops.clear();
        d.loops
            .push(shapes::new_rect([10.0, 10.0], [60.0, 40.0], 0.0, None));
    });
    let shape = a.doc.data().loops[0].id;
    a.edit(None, |d| shapes::add_inlay(d, &[shape].into()));
    let plug = a.doc.data().ops[1].id;
    a.edit(None, |d| d.act = Some(plug));
    a.ui.step = Step::Operations;
    a.ui.op_sel = [plug].into_iter().collect();
    let mut t = 0.0;
    for _ in 0..4 {
        frame(&mut a, &ctx, vec![], &mut t);
    }
    let on = |a: &App| (a.doc.data().sheets.len(), a.doc.data().ops[1].p.sheet);
    assert_eq!(on(&a), (0, None));
    let before = a.doc.data().clone();
    click(&mut a, &ctx, "Beside the pocket", &mut t);
    click(&mut a, &ctx, "New sheet", &mut t);
    frame(&mut a, &ctx, vec![], &mut t);
    let made = a.doc.data().sheets[0].id;
    assert_eq!(on(&a), (1, Some(made)));
    // the card shows the sheet by its name, and the way back
    click(&mut a, &ctx, "Plug", &mut t);
    click(&mut a, &ctx, "Beside the pocket", &mut t);
    frame(&mut a, &ctx, vec![], &mut t);
    assert_eq!(on(&a), (0, None));
    for _ in 0..2 {
        a.doc.undo(crate::app::Scope::All);
    }
    assert_eq!(a.doc.data().loops, before.loops);
    assert_eq!(a.doc.data().sheets, before.sheets);
}
