//! What the pointer takes with the Select tool: outlines, not the empty space in them (docs/plans/groups-and-layers.md, G7).
use super::*;
use crate::app::Drag;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::{parts, shapes};

const OUTER: [[f64; 2]; 2] = [[20.0, 20.0], [220.0, 160.0]];

/// A loose outline with a loose line in it and a placed Part (a rectangle at 60..100 x 60..90). Nothing is selected.
fn nested() -> (Rig, ObjectId, ObjectId, ObjectId) {
    let mut r = Rig::new();
    let outer = r.rect(OUTER[0], OUTER[1]);
    let line = r.line([140.0, 60.0], [190.0, 60.0]);
    let inner = r.rect([60.0, 60.0], [100.0, 90.0]);
    let inst = (r.app)
        .edit(None, |d| {
            parts::make_part(d, &Selection::from([inner]), "Bracket")
        })
        .expect("a Part");
    r.app.doc.set_selection(Selection::new());
    r.app.canvas.mode = Mode::Select;
    (r, outer, line, inst)
}

fn drag(r: &mut Rig, a: Pos2, b: Pos2) {
    r.drag_to(a, b);
    r.release(b);
}

fn placed(r: &Rig, inst: ObjectId) -> [f64; 2] {
    let i = r.app.doc.data().instances.iter().find(|i| i.id == inst);
    i.map(|i| [i.x, i.y]).expect("the instance")
}

#[test]
fn a_selection_box_starts_in_an_outline_and_leaves_it_alone() {
    for features in [false, true] {
        let (mut r, outer, line, inst) = nested();
        let part_shape = r.app.doc.data().parts[0].loops[0].id;
        if features {
            r.app.ui.step = Step::Operations;
        }
        let part = if features { part_shape } else { inst };
        let before = r.app.doc.data().clone();
        // to the right: what is enclosed
        drag(&mut r, at(40.0, 110.0), at(110.0, 40.0));
        assert_eq!(r.app.doc.selection(), &Selection::from([part]));
        // to the left: what is touched, the line here, from a box that is wholly inside the outline
        r.app.doc.set_selection(Selection::new());
        drag(&mut r, at(180.0, 75.0), at(150.0, 40.0));
        assert_eq!(r.app.doc.selection(), &Selection::from([line]));
        // a box inside the Part touches nothing
        r.app.doc.set_selection(Selection::new());
        drag(&mut r, at(90.0, 80.0), at(75.0, 72.0));
        assert!(r.app.doc.selection().is_empty());
        assert_eq!(r.app.doc.data(), &before, "nothing moved");
        // and to the left over its edge the outline is touched
        drag(&mut r, at(50.0, 40.0), at(10.0, 30.0));
        assert_eq!(r.app.doc.selection(), &Selection::from([outer]));
    }
}

#[test]
fn a_click_takes_what_it_touches_inside_an_outline_and_clears_on_nothing() {
    let (mut r, outer, line, inst) = nested();
    r.click(at(60.0, 75.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([inst]));
    r.click(at(165.0, 60.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([line]));
    r.click(at(120.0, 120.0));
    assert!(
        r.app.doc.selection().is_empty(),
        "empty space in the outline"
    );
    r.click(at(80.0, 75.0));
    assert!(r.app.doc.selection().is_empty(), "empty space in the Part");
    r.click(at(20.0, 100.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([outer]));
    // in Operations the Part's shape, and the instance it was touched on
    r.app.ui.step = Step::Operations;
    let shape = r.app.doc.data().parts[0].loops[0].id;
    r.click(at(60.0, 75.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([shape]));
    assert_eq!(r.app.canvas.feature_inst, Some(inst));
}

#[test]
fn a_part_in_an_outline_is_dragged_by_its_edge_and_once_selected_from_inside() {
    let (mut r, outer, _, inst) = nested();
    let start = placed(&r, inst);
    let outline = r.points(outer);
    drag(&mut r, at(60.0, 75.0), at(70.0, 75.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([inst]));
    assert_eq!(placed(&r, inst), [start[0] + 10.0, start[1]]);
    drag(&mut r, at(90.0, 75.0), at(90.0, 85.0));
    assert_eq!(placed(&r, inst), [start[0] + 10.0, start[1] + 10.0]);
    assert_eq!(r.points(outer), outline);
}

#[test]
fn a_selected_outline_is_dragged_from_inside_but_not_off_what_lies_in_it() {
    let (mut r, outer, line, _) = nested();
    r.click(at(20.0, 100.0));
    drag(&mut r, at(120.0, 120.0), at(130.0, 120.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([outer]));
    let left = |r: &Rig| {
        r.points(outer)
            .iter()
            .map(|p| p[0])
            .fold(f64::MAX, f64::min)
    };
    assert_eq!(left(&r), OUTER[0][0] + 10.0);
    // the edge of the line wins over the inside of the selection
    drag(&mut r, at(165.0, 60.0), at(165.0, 70.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([line]));
    assert_eq!(left(&r), OUTER[0][0] + 10.0);
    assert_eq!(r.points(line)[0], [140.0, 70.0]);
}

#[test]
fn the_pointer_and_the_right_click_menu_agree_with_a_press() {
    let (mut r, outer, _, inst) = nested();
    let arrow = egui::CursorIcon::Default;
    let moves = egui::CursorIcon::AllScroll;
    assert_eq!(r.cursor_at(at(120.0, 120.0)), arrow);
    r.right_click(at(120.0, 120.0));
    assert!(r.app.canvas.ctx_menu.is_none() && r.app.doc.selection().is_empty());

    r.right_click(at(60.0, 75.0));
    assert!(r.app.canvas.ctx_menu.is_some());
    assert_eq!(r.app.doc.selection(), &Selection::from([inst]));
    r.app.canvas.ctx_menu = None;
    assert_eq!(r.cursor_at(at(80.0, 80.0)), moves, "inside the Part");
    assert_eq!(r.cursor_at(at(120.0, 120.0)), arrow);
    r.app.edit(None, |d| d.instances[0].lock = true);
    assert_eq!(r.cursor_at(at(80.0, 80.0)), arrow, "a locked one stays");

    r.app.doc.set_selection(Selection::from([outer]));
    assert_eq!(r.cursor_at(at(120.0, 120.0)), moves);
    r.right_click(at(120.0, 120.0));
    assert!(r.app.canvas.ctx_menu.is_some(), "inside the selection");
    assert_eq!(r.app.doc.selection(), &Selection::from([outer]));
}

#[test]
fn a_double_click_inside_opens_only_what_is_selected() {
    let (mut r, outer, _, inst) = nested();
    r.double_click(at(120.0, 120.0));
    assert_eq!(r.app.canvas.node_edit, None);
    r.click(at(20.0, 100.0));
    r.double_click(at(120.0, 120.0));
    assert_eq!(r.app.canvas.node_edit, Some(outer));

    let (mut r, _, _, _) = nested();
    r.double_click(at(80.0, 75.0));
    assert!(r.app.canvas.part_edit.is_none());
    r.app.doc.set_selection(Selection::from([inst]));
    r.double_click(at(80.0, 75.0));
    assert!(r.app.canvas.part_edit.is_some());
}

#[test]
fn hidden_shapes_are_not_pressed() {
    let (mut r, outer, _, _) = nested();
    r.app.edit(None, |d| {
        let layer = d.add_layer("Hidden");
        d.loops[0].lay = Some(layer);
        d.layer_mut(layer).expect("the layer").hidden = true;
    });
    let before = r.points(outer);
    // on the hidden outline, and inside it while it is still selected
    for p in [at(20.0, 100.0), at(120.0, 120.0)] {
        r.app.doc.set_selection(Selection::from([outer]));
        r.drag_to(p, p + Vec2::new(20.0, 0.0));
        assert!(matches!(r.app.canvas.drag, Drag::Box { .. }));
        r.release(p + Vec2::new(20.0, 0.0));
        assert_eq!(r.points(outer), before);
    }
}

#[test]
fn drill_points_are_clicked_on_their_mark_at_any_zoom() {
    let mut r = Rig::new();
    r.rect(OUTER[0], OUTER[1]);
    let point = shapes::new_point([100.0, 100.0], None);
    r.app.add_loop(point);
    let id = r.app.doc.data().loops[1].id;
    r.app.canvas.mode = Mode::Select;
    for scale in [2.0_f32, 60.0] {
        r.app.doc.set_selection(Selection::new());
        r.app.canvas.scale = scale;
        // the point at screen (408, 308) whatever the zoom
        r.app.canvas.offset = Vec2::new(400.0 - 100.0 * scale, 300.0 + 100.0 * scale);
        r.click(Pos2::new(408.0, 308.0));
        assert_eq!(r.app.doc.selection(), &Selection::from([id]), "{scale}");
    }
}

#[test]
fn alt_clicks_go_through_parts_and_shapes_and_keep_going_when_the_pointer_shifts() {
    let mut r = Rig::new();
    let a = r.rect([60.0, 60.0], [100.0, 90.0]);
    let b = r.rect([60.5, 60.0], [100.0, 90.0]);
    let inst = (r.app)
        .edit(None, |d| parts::make_part(d, &Selection::from([b]), "P"))
        .expect("a Part");
    r.app.doc.set_selection(Selection::new());
    r.app.canvas.mode = Mode::Select;
    let mut got = Vec::new();
    // left of both, then right of both: the nearest one changes
    for x in [59.5, 61.0, 59.5, 61.0] {
        r.click_with(at(x, 75.0), Modifiers::ALT);
        got.extend(r.app.doc.selection().iter().copied());
    }
    assert_eq!(got, [a, inst, a, inst]);
}

#[test]
fn alt_ctrl_and_cmd_clicks_step_and_a_plain_click_does_not() {
    let mut r = Rig::new();
    r.rect([60.0, 60.0], [100.0, 90.0]);
    r.rect([60.5, 60.0], [100.0, 90.0]);
    r.app.canvas.mode = Mode::Select;
    let mut steps = |mods| {
        r.app.doc.set_selection(Selection::new());
        r.app.canvas.pick_cycle = None;
        r.click_with(at(59.5, 75.0), mods);
        let first = r.app.doc.selection().clone();
        r.click_with(at(59.5, 75.0), mods);
        assert_eq!((first.len(), r.app.doc.selection().len()), (1, 1));
        r.app.doc.selection() != &first
    };
    // what egui reports for Cmd on a Mac
    let cmd = Modifiers::MAC_CMD | Modifiers::COMMAND;
    assert_eq!(
        [Modifiers::NONE, Modifiers::ALT, Modifiers::CTRL, cmd].map(&mut steps),
        [false, true, true, true]
    );
}

#[test]
fn a_clamp_in_an_outline_is_dragged() {
    let (mut r, outer, _, _) = nested();
    r.app.ui.step = Step::Operations;
    r.app.canvas.overlays.clamps = true;
    r.app.edit(None, |d| {
        d.clamps.push(patiocnc_core::model::Clamp {
            x: 110.0,
            y: 110.0,
            w: 30.0,
            h: 30.0,
            height: 20.0,
        })
    });
    r.drag_to(at(125.0, 125.0), at(135.0, 125.0));
    assert!(matches!(r.app.canvas.drag, Drag::Clamp { idx: 0, .. }));
    r.release(at(135.0, 125.0));
    assert_eq!(r.app.doc.data().clamps[0].x, 120.0);
    assert!(!r.app.doc.selection().contains(&outer));
}

#[test]
fn a_path_to_follow_is_picked_on_its_outline() {
    let (mut r, outer, _, _) = nested();
    r.app.tools.array.open = true;
    r.app.tools.array.picking = true;
    r.click(at(120.0, 120.0));
    assert!(r.app.tools.array.picking && r.app.tools.array.path.is_none());
    r.click(at(20.0, 100.0));
    assert_eq!(r.app.tools.array.path, Some(outer));
}

/// Four Alt-clicks half a pixel to either side of `mid`, where the outline nearest to the pointer is another one each time.
fn jittered_alt_clicks(r: &mut Rig, mid: [f64; 2]) -> Vec<Selection> {
    r.app.doc.set_selection(Selection::new());
    r.app.canvas.mode = Mode::Select;
    let xs = [mid[0] - 0.25, mid[0] + 0.25];
    let nearest = xs.map(|x| {
        let d = r.app.doc.data();
        patiocnc_core::pick::edge(d, [x, mid[1]], 3.0, true, &Selection::new()).map(|h| h.shape)
    });
    assert_ne!(nearest[0], nearest[1], "the test needs a change of nearest");
    let mut got = Vec::new();
    for x in [xs[0], xs[1], xs[0], xs[1]] {
        r.click_with(at(x, mid[1]), Modifiers::ALT);
        got.push(r.app.doc.selection().clone());
    }
    got
}

#[test]
fn alt_clicks_step_through_a_text_as_one_thing_under_a_shaking_pointer() {
    let mut r = Rig::new();
    let outline = r.rect([20.0, 20.0], [120.0, 100.0]);
    r.app.tools.text.content = "O".into();
    r.app.tools.text.pos = Some([40.0, 40.0]);
    crate::text::place(&mut r.app);
    let d = r.app.doc.data();
    let text: Selection = d.loops[1..].iter().map(|l| l.id).collect();
    assert_eq!(text.len(), 2, "an O has two outlines");
    let boxes: Vec<_> = (d.loops[1..].iter()).filter_map(shapes::bbox).collect();
    // the middle of the left stroke
    let mid = [
        (boxes[0][0] + boxes[1][0]) / 2.0,
        (boxes[0][1] + boxes[0][3]) / 2.0,
    ];
    let outline = Selection::from([outline]);
    assert_eq!(
        jittered_alt_clicks(&mut r, mid),
        [text.clone(), outline.clone(), text, outline]
    );
}

#[test]
fn alt_clicks_step_through_a_linked_feature_as_one_thing_under_a_shaking_pointer() {
    use shapes::linked::{put, Feature};
    let mut r = Rig::new();
    let source = r.rect([60.0, 60.0], [100.0, 90.0]);
    let offset = shapes::LinkedOffset {
        source,
        distance_mm: 0.2,
        side: shapes::OffsetSide::Both,
    };
    let feature = (r.app)
        .edit(None, |d| put(d, None, Feature::Offset { offset }, None))
        .expect("an offset");
    assert_eq!(feature.len(), 2, "one outside, one inside");
    let source = Selection::from([source]);
    assert_eq!(
        jittered_alt_clicks(&mut r, [60.0, 75.0]),
        [feature.clone(), source.clone(), feature, source]
    );
}

#[test]
fn alt_clicks_step_through_a_part_and_its_features_under_a_shaking_pointer() {
    let mut r = Rig::new();
    let a = r.rect([60.0, 60.0], [100.0, 90.0]);
    let b = r.rect([61.0, 60.0], [100.0, 90.0]);
    let loose = Selection::from([r.rect([62.0, 60.0], [100.0, 90.0])]);
    let inst = (r.app)
        .edit(None, |d| parts::make_part(d, &Selection::from([a, b]), "P"))
        .expect("a Part");
    let part = Selection::from([inst]);
    assert_eq!(
        jittered_alt_clicks(&mut r, [60.5, 75.0]),
        [part.clone(), loose.clone(), part, loose.clone()]
    );
    // in Operations its two shapes are things of their own
    r.app.ui.step = Step::Operations;
    let [a, b] = [a, b].map(|id| Selection::from([id]));
    assert_eq!(
        jittered_alt_clicks(&mut r, [60.5, 75.0]),
        [a.clone(), b, loose, a]
    );
}

/// A group made with *Group* is one thing in Operations too, for the menu as for a click (G18): its shape was taken alone, and Duplicate
/// then put a second outline on the first, in the group.
#[test]
fn a_right_click_in_operations_takes_the_group_as_a_click_does() {
    let mut r = Rig::new();
    let a = r.rect([60.0, 60.0], [100.0, 90.0]);
    let b = r.rect([120.0, 60.0], [150.0, 90.0]);
    r.app.doc.set_selection(Selection::from([a, b]));
    r.app.group_selection();
    let group = r.app.doc.selection().clone();
    assert_eq!(r.app.doc.data().instances.len(), 1);
    r.app.canvas.mode = Mode::Select;
    r.app.ui.step = Step::Operations;
    for selected in [Selection::new(), group.clone()] {
        r.app.doc.set_selection(selected);
        r.right_click(at(60.0, 75.0));
        assert_eq!(r.app.doc.selection(), &group);
        r.app.canvas.ctx_menu = None;
    }
}

/// Esc in a search box or a name ends the typing there, and leaves the selection and the open group alone.
#[test]
fn esc_in_a_text_field_leaves_the_drawing_alone() {
    let (mut r, outer, _, _) = nested();
    r.app.doc.set_selection(Selection::from([outer]));
    let field = egui::Id::unique("a text field");
    let frame = |r: &mut Rig, events: Vec<Event>, text: &mut String| {
        r.t += 0.1;
        let input = egui::RawInput {
            time: Some(r.t),
            events,
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&r.ctx, input, |ui| {
            handle_keys(ui.ctx(), &mut r.app);
            ui.add(egui::TextEdit::singleline(text).id(field));
        });
    };
    let esc = || Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut text = String::from("bracket");
    frame(&mut r, vec![], &mut text);
    r.ctx.memory_mut(|m| m.request_focus(field));
    frame(&mut r, vec![], &mut text);
    frame(&mut r, vec![], &mut text);
    frame(&mut r, vec![esc()], &mut text);
    assert!(!r.ctx.text_edit_focused(), "the typing ended");
    assert_eq!(r.app.doc.selection(), &Selection::from([outer]));
    frame(&mut r, vec![], &mut text);
    frame(&mut r, vec![esc()], &mut text);
    assert!(
        r.app.doc.selection().is_empty(),
        "the next one is for the drawing"
    );
}

/// A right-click on the drawing counts as Esc for the drawing, also when it takes the keyboard from a field: it did nothing then.
#[test]
fn a_right_click_beside_the_shapes_after_typing_deselects() {
    let (mut r, outer, _, _) = nested();
    r.app.doc.set_selection(Selection::from([outer]));
    let frame = |r: &mut Rig, typing: bool| {
        r.t += 0.1;
        let input = egui::RawInput {
            time: Some(r.t),
            ..Default::default()
        };
        let mut text = String::new();
        let _ = crate::headless::run_ui(&r.ctx, input, |ui| {
            handle_keys(ui.ctx(), &mut r.app);
            let field = ui.add(egui::TextEdit::singleline(&mut text).id(egui::Id::unique("name")));
            if typing {
                field.request_focus();
            } else {
                field.surrender_focus();
            }
        });
    };
    frame(&mut r, true);
    frame(&mut r, true);
    frame(&mut r, false);
    // what the drawing asks for on such a click
    r.app.ui.esc_request = true;
    frame(&mut r, false);
    assert!(r.app.doc.selection().is_empty());
}
