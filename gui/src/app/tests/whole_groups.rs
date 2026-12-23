//! A placed group that is selected answers the app's own commands as its shapes did: a locked one stays and the app says why, and a
//! shape of a group picked in Operations is not moved without its group.
use super::*;
use crate::app::actions::{action, ActionId};
use eframe::egui;
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::selection::Selection;
use patiocnc_core::{shapes, why};

/// A lone rectangle and a group of a rectangle and a circle: the app, the lone shape and the placed group.
fn app() -> (App, ObjectId, ObjectId) {
    let mut a = App::new(None);
    a.ui.step = Step::Design;
    a.edit(None, |d| {
        d.loops = vec![
            shapes::new_rect([80.0, 10.0], [90.0, 20.0], 0.0, None),
            shapes::new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None),
            shapes::new_circle([20.0, 20.0], 2.0, None),
        ];
        patiocnc_core::ids::normalize(d);
    });
    let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
    a.doc.set_selection(Selection::from([ids[1], ids[2]]));
    a.make_part_from_selection();
    let inst = a.selected_instance().expect("the group");
    (a, ids[0], inst)
}

/// Locks the group by its row, or by the layer one of its shapes is on.
fn lock(a: &mut App, by_layer: bool) {
    a.edit(None, |d| {
        if by_layer {
            let id = d.add_layer("Fixed");
            d.layer_mut(id).expect("the layer").locked = true;
            d.parts[0].loops[1].lay = Some(id);
        } else {
            d.instances[0].lock = true;
        }
    });
}

const MOVES: [ActionId; 8] = [
    ActionId::MirrorX,
    ActionId::MirrorY,
    ActionId::MirrorCopyX,
    ActionId::MirrorCopyY,
    ActionId::RotateCcw,
    ActionId::RotateCw,
    ActionId::RotateAny,
    ActionId::Align,
];

fn refuses(a: &mut App, reason: &str) {
    let ctx = egui::Context::default();
    let before = a.doc.data().clone();
    for id in MOVES {
        assert_eq!((action(id).why)(a).as_deref(), Some(reason), "{id:?}");
        a.run_action(&ctx, id);
    }
    a.ui.note = None;
    a.nudge(5.0, 0.0);
    assert_eq!(a.ui.note.as_deref(), Some(reason), "the arrows say why");
    a.mirror_selection(true);
    a.rotate_selection_by(90.0);
    a.start_rotate();
    assert!(!a.canvas.rotate_mode);
    assert_eq!(a.doc.data(), &before, "nothing moved");
}

#[test]
fn a_locked_group_is_neither_moved_nor_turned_and_the_app_says_why() {
    for by_layer in [false, true] {
        for with_lone in [false, true] {
            let (mut a, lone, inst) = app();
            lock(&mut a, by_layer);
            let mut sel = Selection::from([inst]);
            if with_lone {
                sel.insert(lone);
            }
            a.doc.set_selection(sel);
            assert!(a.sel_locked() && a.sel_info().locked && !a.sel_info().handles_apply);
            refuses(&mut a, tr(why::LOCKED));
        }
    }
}

#[test]
fn deleting_leaves_a_locked_group_and_says_so() {
    for by_layer in [false, true] {
        let (mut a, lone, inst) = app();
        lock(&mut a, by_layer);
        let before: ProjectData = a.doc.data().clone();
        a.doc.set_selection(Selection::from([inst]));
        a.request_delete();
        assert_eq!(a.doc.data(), &before);
        assert_eq!(
            a.doc.selection(),
            &Selection::from([inst]),
            "still selected"
        );
        let said = a.ui.error.take().expect("a message");
        assert_eq!(said, "2 shapes on a locked layer were not deleted.");
        // what is not locked goes
        a.doc.set_selection(Selection::from([lone, inst]));
        a.delete_selection();
        assert!(a.doc.data().loops.is_empty());
        assert_eq!(a.doc.data().instances, before.instances);
        assert!(a.ui.error.is_some());
        // unlocked, it can go
        a.edit(None, |d| {
            d.instances[0].lock = false;
            for l in &mut d.layers {
                l.locked = false;
            }
        });
        a.doc.set_selection(Selection::from([inst]));
        a.delete_selection();
        assert!(a.doc.data().instances.is_empty() && a.doc.data().parts.is_empty());
    }
}

#[test]
fn a_group_locked_by_its_row_does_not_open() {
    let (mut a, _, inst) = app();
    lock(&mut a, false);
    a.doc.set_selection(Selection::from([inst]));
    let why_not = (action(ActionId::EditPart).why)(&a);
    assert_eq!(why_not.as_deref(), Some(tr(why::LOCKED)));
    a.enter_part_edit(inst);
    assert!(!a.part_editing());
    assert_eq!(a.ui.note.as_deref(), Some(tr(why::LOCKED)));
}

/// In Operations a box takes the shapes of a group, not the group: moving the rest without them would pull the drawing apart.
#[test]
fn shapes_of_a_group_are_not_left_behind_by_a_move() {
    let (mut a, lone, _) = app();
    let inner = a.doc.data().parts[0].loops[0].id;
    a.ui.step = Step::Operations;
    for sel in [Selection::from([inner]), Selection::from([inner, lone])] {
        a.doc.set_selection(sel);
        refuses(&mut a, tr(why::GROUP_SHAPE));
    }
}
