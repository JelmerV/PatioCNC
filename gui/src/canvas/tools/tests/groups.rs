//! A placed group under the Select tool: it turns with the rest of the selection by the rotate handles, about one centre, and a locked
//! one stays where it is and says why.
use super::*;
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::{parts, shapes, why};

/// A loose rectangle and a placed group (a rectangle), both selected.
fn both() -> (Rig, ObjectId, ObjectId) {
    let mut r = Rig::new();
    let lone = r.rect([20.0, 20.0], [60.0, 40.0]);
    let inner = r.rect([100.0, 20.0], [140.0, 60.0]);
    let inst = (r.app)
        .edit(None, |d| {
            parts::make_part(d, &Selection::from([inner]), "Bracket")
        })
        .expect("a group");
    r.app.doc.set_selection(Selection::from([lone, inst]));
    r.app.canvas.mode = Mode::Select;
    (r, lone, inst)
}

fn boxes(r: &Rig) -> Vec<[f64; 4]> {
    let d = r.app.doc.data();
    let placed = parts::placed_shapes(d, |_| true);
    (d.loops.iter().chain(placed.iter().map(|p| &p.1)))
        .map(|l| shapes::bbox(l).expect("a box").map(f64::round))
        .collect()
}

#[test]
fn the_rotate_handles_turn_a_group_with_the_loose_shapes() {
    let (mut r, _, inst) = both();
    let before = r.app.doc.data().clone();
    // a click on the selection swaps in the rotate handles
    r.click(at(20.0, 30.0));
    assert!(r.app.canvas.rotate_mode);
    assert_eq!(r.app.canvas.rot_pivot, Some([80.0, 40.0]));
    let steps = r.app.doc.history().undo_len();
    // the upper right corner a quarter turn round the common centre
    r.drag_to(at(140.0, 60.0), at(60.0, 100.0));
    r.release(at(60.0, 100.0));
    assert_eq!(
        boxes(&r),
        [[80.0, -20.0, 100.0, 20.0], [60.0, 60.0, 100.0, 100.0]]
    );
    r.app.doc.end_continuous();
    assert_eq!(r.app.doc.history().undo_len(), steps + 1);
    r.app.do_undo();
    assert_eq!(r.app.doc.data(), &before);
    // a group on its own too
    r.app.canvas.rotate_mode = false;
    r.app.doc.set_selection(Selection::from([inst]));
    r.click(at(100.0, 40.0));
    assert!(r.app.canvas.rotate_mode);
    r.drag_to(at(140.0, 60.0), at(100.0, 60.0));
    r.release(at(100.0, 60.0));
    let turned = &r.app.doc.data().instances[0];
    assert!((turned.rot_deg.abs() - 90.0).abs() < 0.1, "{turned:?}");
}

#[test]
fn a_locked_group_stays_and_says_why() {
    let (mut r, _, inst) = both();
    r.app.edit(None, |d| d.instances[0].lock = true);
    let before = r.app.doc.data().clone();
    r.app.ui.error = None;
    r.drag_to(at(100.0, 40.0), at(120.0, 60.0));
    r.release(at(120.0, 60.0));
    assert_eq!(r.app.doc.data(), &before);
    let locked = Some(patiocnc_core::i18n::tr(why::LOCKED));
    assert_eq!(r.app.ui.error.as_deref(), locked);
    r.app.ui.error = None;
    r.app.doc.set_selection(Selection::from([inst]));
    r.double_click(at(100.0, 40.0));
    assert!(!r.app.part_editing(), "it does not open");
    let why = why::groups::open(r.app.doc.data(), inst).map(patiocnc_core::i18n::tr);
    assert!(why.is_some());
    assert_eq!(r.app.ui.error.as_deref(), why);
}

/// In Operations a box takes the shapes of a group. With Arrange on, the handles would change the loose shapes only.
#[test]
fn a_shape_of_a_group_has_no_handles_to_leave_it_behind_with() {
    let (mut r, lone, _) = both();
    let inner = r.app.doc.data().parts[0].loops[0].id;
    r.app.ui.step = crate::app::Step::Operations;
    r.app.ui.arrange = true;
    let before = r.app.doc.data().clone();
    // the box is round the loose shape alone: its corners are where the handles would be
    let corners = [at(20.0, 40.0), at(60.0, 40.0), at(60.0, 20.0)];
    for rotate in [false, true] {
        r.app.doc.set_selection(Selection::from([lone, inner]));
        r.frame(vec![]);
        r.app.canvas.rotate_mode = rotate;
        let info = r.app.sel_info();
        assert!(!info.handles(rotate), "no handles, rotate {rotate}");
        for from in corners {
            r.app.ui.error = None;
            r.drag_to(from, from + eframe::egui::vec2(30.0, 25.0));
            r.release(from + eframe::egui::vec2(30.0, 25.0));
            assert!(r.app.doc.data() == &before, "rotate {rotate}, {from:?}");
            r.app.doc.set_selection(Selection::from([lone, inner]));
        }
    }
    // a click on the selection does not bring the rotate handles, and a press on it says why
    r.app.canvas.rotate_mode = false;
    r.app.ui.error = None;
    r.click(at(20.0, 30.0));
    assert!(!r.app.canvas.rotate_mode);
    let why = patiocnc_core::i18n::tr(why::GROUP_SHAPE);
    assert_eq!(r.app.ui.error.as_deref(), Some(why));
    // the loose shape on its own has them
    r.app.doc.set_selection(Selection::from([lone]));
    assert!(r.app.sel_info().handles(false) && r.app.sel_info().handles(true));
}

/// The Array window stays open while the selection changes. A box over a loose shape and a group takes the shapes of the group in
/// Operations: nothing is copied then, and the preview and Apply both say why.
#[test]
fn an_open_array_window_does_not_copy_the_loose_shapes_without_the_group() {
    for (live, circular, along) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let what = format!("live {live}, circle {circular}, path {along}");
        let (mut r, lone, inst) = both();
        let inner = r.app.doc.data().parts[0].loops[0].id;
        r.app.ui.step = crate::app::Step::Operations;
        r.app.doc.set_selection(Selection::from([lone]));
        r.frame(vec![]);
        let ctx = r.ctx.clone();
        (r.app).run_action(&ctx, crate::app::actions::ActionId::Array);
        let a = &mut r.app.tools.array;
        assert!(a.open);
        (a.virtual_array, a.circular, a.along) = (live, circular, along);
        (a.cols, a.rows, a.count, a.pcount, a.path) = (2.0, 1.0, 6.0, 3.0, Some(lone));
        r.drag_to(at(5.0, 5.0), at(150.0, 70.0));
        r.release(at(150.0, 70.0));
        r.frame(vec![]);
        assert!(r.app.tools.array.open, "{what}: still open");
        assert_eq!(
            r.app.doc.selection(),
            &Selection::from([lone, inner]),
            "{what}"
        );
        let before = r.app.doc.data().clone();
        let show = |r: &mut Rig| {
            let mut texts = String::new();
            for _ in 0..3 {
                let out = crate::headless::run_ui(&r.ctx, egui::RawInput::default(), |ui| {
                    r.app.follow_array();
                    r.app.array_form(ui);
                });
                texts = format!("{:?}", out.shapes);
            }
            texts
        };
        show(&mut r);
        assert_eq!(
            r.app.canvas.ghost.note_of("array"),
            Some(why::GROUP_SHAPE),
            "{what}: preview"
        );
        assert!(!r.app.run_tool("array", |a| a.array_selection()));
        let note = r.app.tools.note_for("array").map(String::as_str);
        assert_eq!(note, Some(why::GROUP_SHAPE), "{what}: Apply");
        assert_eq!(r.app.doc.data(), &before, "{what}");
        // the whole group instead: a grid copies it with the loose shape, a circle or a path says what to do first
        r.app
            .doc
            .set_selection(Selection::from([lone, inst, inner]));
        let changed = r.app.run_tool("array", |a| a.array_selection());
        let d = r.app.doc.data();
        assert_eq!(changed, !circular && !along, "{what}");
        if live {
            assert!(
                d.arrays.len() == 1 && d.loops[0].arr == d.instances[0].arr,
                "{what}"
            );
            // the tool goes on with that array, and says so with a shape of it selected
            let says = |t: String| t.contains("Editing the selected live array");
            assert!(!says(show(&mut r)));
            (r.app.tools.array).load_from(r.app.doc.data(), r.app.doc.selection());
            r.app.doc.set_selection(Selection::from([lone]));
            assert!(says(show(&mut r)));
        } else if changed {
            assert_eq!((d.loops.len(), d.instances.len()), (2, 2), "{what}");
        }
    }
}

/// A double click opens a group, and another one the group inside it.
#[test]
fn double_clicks_go_into_the_groups_one_by_one() {
    let mut r = Rig::new();
    let [a, b, c] = [20.0, 60.0, 100.0].map(|x| r.rect([x, 20.0], [x + 30.0, 40.0]));
    let mut group = |sel: Selection| {
        r.app.doc.set_selection(sel);
        r.app.group_selection();
        r.app.selected_instance().expect("a group")
    };
    let inner = group([a, b].into());
    let outer = group([inner, c].into());
    r.app.canvas.mode = Mode::Select;
    r.app.doc.sel_mut().clear();
    // the inner group's edge is the outer one's on the drawing
    r.double_click(at(20.0, 30.0));
    assert_eq!(r.app.open_groups().len(), 1);
    r.click(at(20.0, 30.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([inner]));
    r.double_click(at(20.0, 30.0));
    assert_eq!(r.app.open_groups().len(), 2);
    r.click(at(20.0, 30.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([a]));
    assert!(r.app.close_groups_to(1));
    assert_eq!(r.app.doc.selection(), &Selection::from([inner]));
    assert!(r.app.close_groups_to(0));
    assert_eq!(r.app.doc.selection(), &Selection::from([outer]));
}

/// The corner handle resizes a group and the loose shapes with it in one undo step. One with linked copies stays, and says why.
#[test]
fn the_resize_handles_take_groups_without_linked_copies() {
    let (mut r, lone, inst) = both();
    let before = r.app.doc.data().clone();
    let steps = r.app.doc.history().undo_len();
    assert!(r.app.sel_info().handles(false));
    // the box is 20..140 by 20..60: half the size from the corner at 140,60
    r.drag_to(at(140.0, 60.0), at(80.0, 40.0));
    r.release(at(80.0, 40.0));
    let now = boxes(&r);
    assert_eq!(now, [[20.0, 20.0, 40.0, 30.0], [60.0, 20.0, 80.0, 40.0]]);
    r.app.doc.end_continuous();
    assert_eq!(r.app.doc.history().undo_len(), steps + 1);
    r.app.do_undo();
    assert_eq!(r.app.doc.data(), &before);

    r.app.doc.set_selection(Selection::from([inst]));
    r.app.duplicate_linked();
    r.app.nudge(0.0, 60.0);
    r.app.doc.end_continuous();
    let before = r.app.doc.data().clone();
    r.app.doc.set_selection(Selection::from([inst]));
    r.app.ui.error = None;
    r.drag_to(at(140.0, 60.0), at(120.0, 50.0));
    r.release(at(120.0, 50.0));
    assert_eq!(r.app.doc.data(), &before);
    let why = why::groups::resize(&before, r.app.doc.selection()).map(patiocnc_core::i18n::tr);
    assert!(why.is_some());
    assert_eq!(r.app.ui.error.as_deref(), why);
    assert_eq!(r.app.doc.selection(), &Selection::from([inst]));
    let _ = lone;
}

/// In Operations a click takes a whole group made with Group, also from a group in it, and one outline of any other.
#[test]
fn in_operations_a_click_takes_the_whole_group_made_with_group() {
    let mut r = Rig::new();
    let [a, b, c] = [20.0, 60.0, 100.0].map(|x| r.rect([x, 20.0], [x + 30.0, 40.0]));
    r.app.doc.set_selection([b, c].into());
    r.app.make_part_from_selection();
    let part = r.app.selected_instance().unwrap();
    r.app.ui.step = crate::app::Step::Operations;
    r.app.canvas.mode = Mode::Select;
    r.app.doc.sel_mut().clear();
    r.click(at(60.0, 30.0));
    assert_eq!(r.app.doc.selection(), &Selection::from([b]));
    r.app.doc.set_selection([a, part].into());
    r.app.group_selection();
    let marked = r.app.selected_instance().unwrap();
    for x in [20.0, 60.0] {
        r.app.doc.sel_mut().clear();
        r.click(at(x, 30.0));
        assert_eq!(r.app.doc.selection(), &Selection::from([marked]), "{x}");
        r.app.canvas.rotate_mode = false;
    }
}

/// Any corner of any selection of groups in groups, linked copies and loose shapes: nothing is lost, one undo restores, and a drag
/// that changes nothing says why.
#[test]
fn any_drag_of_a_resize_handle_changes_all_in_one_step_or_says_why() {
    let (mut resized, mut refused) = (0, 0);
    for seed in 1..=40u64 {
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut below = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 33) as usize % n.max(1)
        };
        let mut r = Rig::new();
        for k in 0..5 {
            let left = 10.0 + 25.0 * f64::from(k);
            r.rect([left, 20.0], [left + 20.0, 40.0]);
        }
        r.app.canvas.mode = Mode::Select;
        for _ in 0..8 {
            let d = r.app.doc.data();
            let tops = d.loops.iter().map(|l| l.id);
            let tops: Vec<ObjectId> = tops.chain(d.instances.iter().map(|i| i.id)).collect();
            let some: Selection = tops.iter().copied().filter(|_| below(2) == 0).collect();
            r.app.doc.set_selection(some);
            match below(5) {
                0 | 1 => r.app.group_selection(),
                2 if r.app.doc.data().instances.len() < 3 => {
                    r.app.duplicate_linked();
                    r.app.nudge(0.0, 30.0);
                }
                _ => {}
            }
            r.app.doc.end_continuous();
            let Some(b) = parts::selection_bbox(r.app.doc.data(), r.app.doc.selection()) else {
                continue;
            };
            let start = r.app.doc.data().clone();
            let (steps, had) = (r.app.doc.history().undo_len(), boxes(&r).len());
            r.app.ui.error = None;
            r.app.canvas.rotate_mode = false;
            let to = at(b[2] - 5.0 * below(2) as f64 - 4.0, b[3] - 3.0);
            r.drag_to(at(b[2], b[3]), to);
            r.release(to);
            r.app.doc.end_continuous();
            assert_eq!(boxes(&r).len(), had, "seed {seed}");
            if r.app.doc.data() == &start {
                refused += 1;
                assert!(r.app.ui.error.is_some(), "seed {seed}: no reason");
                assert_eq!(r.app.doc.history().undo_len(), steps, "seed {seed}");
                continue;
            }
            resized += 1;
            assert_eq!(r.app.doc.history().undo_len(), steps + 1, "seed {seed}");
            r.app.do_undo();
            assert_eq!(r.app.doc.data(), &start, "seed {seed}");
        }
    }
    assert!(resized > 40 && refused > 20, "{resized} {refused}");
}

/// Two lines, the second in a group, and the group.
fn beside_a_group(r: &mut Rig) -> (ObjectId, ObjectId, ObjectId) {
    let loose = r.line([10.0, 40.0], [90.0, 40.0]);
    let held = r.line([10.0, 42.0], [90.0, 42.0]);
    let made = patiocnc_core::commands::parts::make_part(&mut r.app.doc, &[held].into());
    let g = made.unwrap().value.unwrap();
    r.app.doc.set_selection(Selection::new());
    (loose, held, g)
}

#[test]
fn trim_works_on_a_shape_of_a_group_and_says_why_it_does_not() {
    let mut r = Rig::new();
    let (loose, held, g) = beside_a_group(&mut r);
    r.line([50.0, 0.0], [50.0, 100.0]);
    r.app.choose_tool(Mode::Trim);
    let steps = r.app.doc.history().undo_len();
    r.click(at(20.0, 42.0));
    assert_eq!(r.app.doc.history().undo_len(), steps + 1);
    let part = &r.app.doc.data().parts[0];
    assert_eq!((part.loops.len(), part.loops[0].id), (1, held));
    let b = shapes::bbox(&part.loops[0]).unwrap();
    let i = &r.app.doc.data().instances[0];
    assert!((b[2] - b[0] - 40.0).abs() < 1e-3 && (b[0] + i.x - 50.0).abs() < 1e-3);
    assert_eq!(r.app.doc.data().loops[0].id, loose);
    // with a linked copy it says so, and changes nothing
    patiocnc_core::commands::groups::duplicate_linked(&mut r.app.doc, &[g].into(), [0.0, 60.0])
        .unwrap();
    r.app.ui.error = None;
    let before = r.app.doc.data().clone();
    r.click(at(80.0, 42.0));
    assert_eq!(r.app.doc.data(), &before);
    let said = r.app.ui.error.clone().unwrap();
    assert!(said.contains("linked copies"), "{said}");
}

#[test]
fn a_pick_takes_the_nearest_shape_its_tool_can_use() {
    let mut r = Rig::new();
    let (loose, held, g) = beside_a_group(&mut r);
    // on the shape of the group: a path can be read from it, points cannot be edited in it
    let p = [50.0, 42.0];
    assert_eq!(r.app.pick_shape(p, 4.0), Some(g));
    assert_eq!(r.app.pick_path(p, 4.0).map(|h| h.shape), Some(held));
    assert_eq!(r.app.pick_loose(p, 4.0), Some(loose));
    r.app.tools.array.open = true;
    r.app.tools.array.picking = true;
    r.click(at(50.0, 42.0));
    assert_eq!(r.app.tools.array.path, Some(held));
    let shown = r.app.shape_in_place(held).unwrap();
    assert_eq!(shapes::bbox(&shown), Some([10.0, 42.0, 90.0, 42.0]));
    // with a linked copy the group's shape is in no single place, and the loose one beside it is taken
    patiocnc_core::commands::groups::duplicate_linked(&mut r.app.doc, &[g].into(), [0.0, 60.0])
        .unwrap();
    r.app.doc.set_selection(Selection::new());
    r.app.tools.array.picking = true;
    r.click(at(50.0, 42.0));
    assert_eq!(r.app.tools.array.path, Some(loose));
}

#[test]
fn a_new_text_follows_a_shape_of_a_group_and_a_placed_one_only_a_loose_shape() {
    let mut r = Rig::new();
    let outer = r.rect([20.0, 20.0], [220.0, 160.0]);
    let held = r.rect([22.0, 22.0], [218.0, 158.0]);
    let made = patiocnc_core::commands::parts::make_part(&mut r.app.doc, &[held].into());
    let g = made.unwrap().value.unwrap();
    r.app.choose_tool(Mode::Text);
    r.app.tools.text.open = true;
    r.app.tools.text.flow = patiocnc_core::text::Flow::Shape;
    r.click(at(22.0, 90.0));
    assert_eq!(r.app.tools.text.path_src, Some(held));
    assert_eq!(*r.app.doc.selection(), [g].into());
    let far = r
        .app
        .tools
        .text
        .path
        .iter()
        .map(|p| p[0])
        .fold(0.0, f64::max);
    assert!(
        (far - 218.0).abs() < 1e-3,
        "where it is on the stock: {far}"
    );
    r.app.tools.text.edit = Some(1);
    r.click(at(22.0, 90.0));
    assert_eq!(r.app.tools.text.path_src, Some(outer));
}

#[test]
fn edit_points_says_that_a_group_is_opened_for_the_points_of_its_shapes() {
    let mut r = Rig::new();
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
<path fill="none" stroke="#000" d="M10 10 L 90 10 L 90 50 L 10 50 Z"/>
<path fill="none" stroke="#000" d="M20 20 L 40 20 L 40 40 L 20 40 Z"/></svg>"##;
    (r.app).place_import(patiocnc_core::svg::import(svg).unwrap(), "two".into());
    let g = *r.app.doc.selection().iter().next().unwrap();
    let first = r.app.doc.data().parts[0].loops[0].id;
    let b = shapes::bbox(&r.app.shape_in_place(first).unwrap()).unwrap();
    let on = [b[0], (b[1] + b[3]) / 2.0 + 3.0];
    let away = b[2] + 40.0;
    let lone = r.rect([away, b[1]], [away + 30.0, b[3]]);
    let before = r.app.doc.data().clone();
    let why = tr(why::GROUP_POINTS);
    r.app.doc.set_selection(Selection::new());
    r.app.ui.error = None;
    r.app.choose_tool(Mode::Node);
    // away from every shape nothing is said
    r.click(at(b[0] - 9.0, on[1]));
    assert_eq!(r.app.ui.error, None);
    r.click(at(on[0], on[1]));
    assert_eq!(r.app.ui.error.as_deref(), Some(why));
    assert_eq!(r.app.canvas.node_edit, None);
    // at once when the shape is selected already
    r.app.choose_tool(Mode::Select);
    r.app.doc.set_selection([first].into());
    r.app.ui.error = None;
    r.app.choose_tool(Mode::Node);
    assert_eq!(r.app.ui.error.as_deref(), Some(why));
    assert_eq!(r.app.canvas.node_edit, None);
    r.app.doc.set_selection(Selection::new());
    // while the points of another shape are edited too: that one stays, with its selected points
    r.click(at(away, on[1]));
    assert_eq!(r.app.canvas.node_edit, Some(lone));
    r.app.canvas.node_sel = [0].into();
    r.app.ui.error = None;
    r.click(at(on[0], on[1]));
    assert_eq!(r.app.ui.error.as_deref(), Some(why));
    assert_eq!(r.app.canvas.node_edit, Some(lone));
    assert_eq!(r.app.canvas.node_sel, [0].into());
    // and the nodes of a curve
    let c = patiocnc_core::curve::Contour::circle_of([away + 100.0, on[1]], 8.0).unwrap();
    let round = r.rect([away + 90.0, 0.0], [away + 99.0, 9.0]);
    (r.app).edit(None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == round).unwrap();
        l.set_native(c, None).unwrap();
    });
    crate::canvas::nodes::enter_node_edit(&mut r.app, round);
    assert!(r.app.edited_curve().is_some());
    r.app.ui.error = None;
    r.click(at(on[0], on[1]));
    assert_eq!(r.app.ui.error.as_deref(), Some(why));
    assert_eq!(r.app.canvas.node_edit, Some(round));
    // what it says works: the group open, its shapes are loose
    assert_eq!(r.app.doc.data().parts, before.parts);
    r.app.enter_part_edit(g);
    r.app.choose_tool(Mode::Node);
    let on = shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
    r.click(at(on[0], (on[1] + on[3]) / 2.0 + 3.0));
    assert_eq!(r.app.canvas.node_edit, Some(first));
}

/// What the message of Edit points says to do works, one group after the other when they are nested.
#[test]
fn a_double_click_opens_the_group_whose_points_are_to_be_edited() {
    let mut r = Rig::new();
    let [a, b, c] = [20.0, 60.0, 100.0].map(|x| r.rect([x, 20.0], [x + 30.0, 40.0]));
    let mut group = |sel: Selection| {
        r.app.doc.set_selection(sel);
        r.app.group_selection();
        r.app.selected_instance().expect("a group")
    };
    let inner = group([a, b].into());
    group([inner, c].into());
    r.app.doc.set_selection(Selection::new());
    let why = tr(why::GROUP_POINTS);
    for open in 0..2 {
        r.app.ui.error = None;
        r.app.choose_tool(Mode::Node);
        r.click(at(20.0, 33.0));
        assert_eq!(r.app.ui.error.as_deref(), Some(why), "{open} open");
        assert_eq!(r.app.canvas.node_edit, None);
        r.app.choose_tool(Mode::Select);
        r.double_click(at(20.0, 33.0));
        assert_eq!(r.app.open_groups().len(), open + 1);
    }
    r.app.ui.error = None;
    r.app.choose_tool(Mode::Node);
    r.click(at(20.0, 33.0));
    assert_eq!(
        (r.app.canvas.node_edit, r.app.ui.error.as_deref()),
        (Some(a), None)
    );
    // and a double click on the shape itself does the same
    r.app.choose_tool(Mode::Select);
    r.app.doc.set_selection(Selection::new());
    r.double_click(at(20.0, 33.0));
    assert_eq!(r.app.canvas.node_edit, Some(a));
}
