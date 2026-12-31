//! The group commands by their keys, and groups in groups in the group editor.
use crate::app::actions::{action, ActionId};
use crate::app::{App, Step};
use eframe::egui::{self, Event, Key, Modifiers, RawInput};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::toolpath::generate;
use patiocnc_core::{expand, shapes};

mod shown;
mod to_layer;

/// Six squares of 10 mm in a pocket operation, side by side; the second and the fourth on a layer of their own.
fn app() -> App {
    let mut a = App::new(None);
    a.ui.step = Step::Design;
    a.edit(None, |d| {
        d.ops.clear();
        d.loops = (0..6)
            .map(|k| {
                let x = 10.0 + 20.0 * k as f64;
                shapes::new_rect([x, 10.0], [x + 10.0, 20.0], 0.0, None)
            })
            .collect();
        patiocnc_core::ids::normalize(d);
        let other = d.add_layer("Other");
        d.loops[1].lay = Some(other);
        d.loops[3].lay = Some(other);
        let all = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(d, &all, OpKind::Pocket);
    });
    a
}

fn ids(a: &App) -> Vec<ObjectId> {
    a.doc.data().loops.iter().map(|l| l.id).collect()
}

fn press(a: &mut App, key: Key, modifiers: Modifiers) {
    let ctx = egui::Context::default();
    let input = RawInput {
        events: vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };
    let _ = crate::headless::run_ui(&ctx, input, |ui| {
        a.action_keyboard(ui.ctx());
        crate::canvas::handle_keys(ui.ctx(), a);
    });
}

const CTRL: Modifiers = Modifiers::COMMAND;
fn ctrl_shift() -> Modifiers {
    Modifiers::COMMAND | Modifiers::SHIFT
}

/// Selects `sel` and presses Ctrl+G; returns the group.
fn group(a: &mut App, sel: &[ObjectId]) -> ObjectId {
    a.doc.set_selection(sel.iter().copied().collect());
    press(a, Key::G, CTRL);
    a.selected_instance()
        .unwrap_or_else(|| panic!("no group: {:?}", a.ui.error))
}

/// Where the left edges of what is cut are.
fn lefts(d: &ProjectData) -> Vec<f64> {
    (expand::cutting(d).loops.iter())
        .map(|l| (shapes::bbox(l).unwrap()[0] * 100.0).round() / 100.0)
        .collect()
}

fn program(d: &ProjectData) -> String {
    generate(d, patiocnc_core::model::Units::Metric)
        .map_or_else(|e| format!("refused: {e}"), |o| o.gcode().to_string())
}

/// Ctrl+G asks nothing, also across layers, and the shapes stay on theirs.
#[test]
fn group_and_ungroup_by_their_keys_across_layers() {
    let mut a = app();
    let (all, before) = (ids(&a), a.doc.data().clone());
    let steps = a.doc.history().undo_len();
    group(&mut a, &all[..3]);
    let d = a.doc.data();
    assert_eq!((d.loops.len(), d.instances.len()), (3, 1));
    let layers = |d: &ProjectData| -> Vec<_> {
        let e = expand::cutting(d);
        let mut all: Vec<_> = (e.loops.iter())
            .map(|l| (l.pts.to_vec(), d.layer_of(l)))
            .collect();
        all.sort();
        all
    };
    assert_eq!(layers(d), layers(&before));
    assert_eq!(program(d), program(&before));
    assert_eq!(a.doc.history().undo_len(), steps + 1);
    press(&mut a, Key::G, ctrl_shift());
    assert_eq!(a.doc.data().loops.len(), 6);
    assert_eq!(a.doc.selection(), &all[..3].iter().copied().collect());
    assert_eq!(program(a.doc.data()), program(&before));
    a.do_undo();
    a.do_undo();
    // the counter of ids does not go back
    let mut back = a.doc.data().clone();
    back.sid = before.sid;
    assert_eq!(back, before);
}

#[test]
fn copies_of_their_own_linked_copies_and_unlink_by_their_keys() {
    // moves the first shape of the group `at` by 1 mm in its editor and tells how many cut shapes moved
    let moved = |a: &mut App, at: ObjectId| {
        let before = lefts(a.doc.data());
        a.enter_part_edit(at);
        let one = ids(a)[0];
        a.doc.set_selection(Selection::from([one]));
        a.nudge(1.0, 0.0);
        assert!(a.finish_part_edit());
        let after = lefts(a.doc.data());
        assert_eq!(before.len(), after.len());
        let count = |v: &[f64], x: f64| v.iter().filter(|y| **y == x).count();
        after.iter().filter(|x| count(&before, **x) == 0).count()
    };
    let mut a = app();
    let all = ids(&a);
    let first = group(&mut a, &all[..2]);
    press(&mut a, Key::D, CTRL);
    let copy = a.selected_instance().unwrap();
    assert_ne!(first, copy);
    assert_eq!(a.doc.data().parts.len(), 2);
    assert_eq!(moved(&mut a, copy), 1, "a copy of its own");
    press(&mut a, Key::D, ctrl_shift());
    let linked = a.selected_instance().unwrap();
    assert_eq!(
        (a.doc.data().parts.len(), a.doc.data().instances.len()),
        (2, 3)
    );
    assert_eq!(moved(&mut a, linked), 2, "both linked copies");
    press(&mut a, Key::U, ctrl_shift());
    assert_eq!(a.doc.data().parts.len(), 3);
    let own = a.selected_instance().unwrap();
    assert_eq!(moved(&mut a, own), 1, "no longer linked");
    // loose shapes have no linked copies: it says what to do instead
    a.doc.set_selection(Selection::from([all[3]]));
    press(&mut a, Key::D, ctrl_shift());
    let why = (action(ActionId::DuplicateLinked).why)(&a);
    assert!(why.is_some() && a.ui.error == why, "{:?}", a.ui.error);
}

/// Opened group by group, one Esc goes one level up, and each level is one undo step of the one it was opened from.
#[test]
fn a_group_in_a_group_opens_inside_it_and_esc_goes_one_level_up() {
    let mut a = app();
    let all = ids(&a);
    let inner = group(&mut a, &all[..2]);
    let outer = group(&mut a, &[inner, all[2]]);
    let before = a.doc.data().clone();
    let steps = a.doc.history().undo_len();
    a.enter_part_edit(outer);
    assert_eq!(a.part_edit_ghosts().unwrap().len(), 3);
    a.enter_part_edit(inner);
    assert_eq!(a.open_groups().len(), 2);
    assert_eq!(ids(&a), all[..2]);
    assert_eq!(
        a.part_edit_ghosts().unwrap().len(),
        4,
        "the loose shapes and the other shape of the outer group"
    );
    a.doc.set_selection(Selection::from([all[0]]));
    a.nudge(0.0, 3.0);
    // the program made meanwhile is the whole job's
    assert_eq!(lefts(&a.whole_job()), lefts(&before));
    let whole = a.whole_job().into_owned();
    assert_ne!(program(&whole), program(&before));
    press(&mut a, Key::Escape, Modifiers::NONE);
    assert_eq!(a.open_groups().len(), 2, "the selection goes first");
    press(&mut a, Key::Escape, Modifiers::NONE);
    assert_eq!(a.open_groups().len(), 1);
    assert_eq!(a.doc.selection(), &Selection::from([inner]));
    assert_eq!(a.doc.history().undo_len(), 1, "one step in the outer group");
    press(&mut a, Key::Escape, Modifiers::NONE);
    press(&mut a, Key::Escape, Modifiers::NONE);
    assert!(!a.part_editing());
    assert_eq!(a.doc.selection(), &Selection::from([outer]));
    assert_eq!(a.doc.history().undo_len(), steps + 1);
    assert_eq!(program(a.doc.data()), program(&whole));
    a.do_undo_drawing();
    assert_eq!(program(a.doc.data()), program(&before));
    assert_eq!(a.doc.data().parts, before.parts);
}

/// What needs the whole project closes every level.
#[test]
fn leaving_design_closes_all_groups() {
    let mut a = app();
    let all = ids(&a);
    let inner = group(&mut a, &all[..2]);
    let outer = group(&mut a, &[inner, all[2]]);
    a.enter_part_edit(outer);
    a.enter_part_edit(inner);
    a.doc.set_selection(Selection::from([all[1]]));
    a.nudge(0.0, 3.0);
    let whole = program(&a.whole_job());
    a.ui.step = Step::Operations;
    a.part_edit_guard();
    assert!(!a.part_editing());
    assert_eq!(program(a.doc.data()), whole);
    assert_eq!(a.doc.data().instances.len(), 1);
}

/// A group in the opened one that is also elsewhere says so before it is changed, and commands that would change it are refused.
#[test]
fn linked_copies_outside_the_opened_group_are_told() {
    let mut a = app();
    let all = ids(&a);
    let inner = group(&mut a, &all[..2]);
    press(&mut a, Key::D, ctrl_shift());
    let copy = a.selected_instance().unwrap();
    a.nudge(0.0, 40.0);
    let outer = group(&mut a, &[inner, all[2]]);
    a.enter_part_edit(outer);
    let alone = a.part_edit_title().unwrap();
    assert!(!alone.contains("linked"), "{alone}");
    a.doc.set_selection(Selection::from([inner]));
    assert!(a.sel_info().keeps_size.is_some(), "no resize handles");
    let before = a.doc.data().clone();
    a.fit_selection_to_stock();
    // it only moves: the copy outside keeps its place and both keep their shapes
    assert_eq!(a.doc.data().parts, before.parts);
    a.enter_part_edit(inner);
    let title = a.part_edit_title().unwrap();
    assert!(title.contains("all 2 linked copies"), "{title}");
    a.doc.set_selection(Selection::from([all[0]]));
    a.nudge(1.0, 0.0);
    assert!(a.close_part_editor());
    let d = a.doc.data();
    let part = |i: ObjectId| d.instances.iter().find(|x| x.id == i).map(|x| x.part);
    assert!(part(copy).is_some());
    assert_eq!(expand::cutting(d).loops.len(), 8);
}

#[test]
fn fit_to_stock_takes_any_selection() {
    let mut a = app();
    a.edit(None, |d| (d.stock.w, d.stock.h) = (60.0, 40.0));
    let all = ids(&a);
    let g = group(&mut a, &all[..2]);
    a.doc.set_selection([g, all[2], all[5]].into());
    let ctx = egui::Context::default();
    a.run_action(&ctx, ActionId::FitToStock);
    let b = patiocnc_core::parts::selection_bbox(a.doc.data(), a.doc.selection()).unwrap();
    assert!(
        (b[0] - 0.0).abs() < 0.01 && (b[2] - 60.0).abs() < 0.01,
        "{b:?}"
    );
    assert!((b[1] + b[3] - 40.0).abs() < 0.01, "{b:?}");
    // a group with linked copies that is too large keeps its size, and says why
    let mut a = app();
    a.edit(None, |d| (d.stock.w, d.stock.h) = (20.0, 40.0));
    let all = ids(&a);
    group(&mut a, &all[..2]);
    a.duplicate_linked();
    let before = a.doc.data().clone();
    a.run_action(&ctx, ActionId::FitToStock);
    assert_eq!(a.doc.data(), &before);
    assert!(a.ui.error.is_some());
}

/// Group, ungroup and open and close groups in any order: the program stays, and undo brings the first project back.
#[test]
fn only_regrouping_in_the_window_keeps_the_program() {
    let mut done = 0;
    for seed in 1..=40u64 {
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut below = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 33) as usize % n.max(1)
        };
        let mut a = app();
        let steps = a.doc.history().undo_len();
        let (first, want) = (a.doc.data().clone(), program(a.doc.data()));
        for turn in 0..14 {
            let tops: Vec<ObjectId> = a.doc.data().instances.iter().map(|i| i.id).collect();
            let mut things = ids(&a);
            things.extend(&tops);
            let some = things.iter().copied().filter(|_| below(2) == 0).collect();
            let ver = a.doc.edit_ver();
            a.doc.set_selection(some);
            match below(5) {
                0 | 1 => press(&mut a, Key::G, CTRL),
                2 => press(&mut a, Key::G, ctrl_shift()),
                3 if !tops.is_empty() => a.enter_part_edit(tops[below(tops.len())]),
                _ => assert!(a.finish_part_edit(), "{:?}", a.ui.error),
            }
            done += usize::from(a.doc.edit_ver() != ver);
            assert!(program(&a.whole_job()) == want, "seed {seed} turn {turn}");
        }
        assert!(a.close_part_editor());
        assert!(program(a.doc.data()) == want, "seed {seed}");
        while a.doc.history().undo_len() > steps {
            a.do_undo();
            assert!(program(a.doc.data()) == want, "seed {seed}: undo");
        }
        let d = a.doc.data();
        assert!(d.loops.len() == first.loops.len() && d.parts.is_empty());
    }
    assert!(done > 150, "{done}");
}
