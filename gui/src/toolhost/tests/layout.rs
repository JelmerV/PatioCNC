//! Nest on the stock, Finger joint and Box in the host (Ext 4b): their actions, lifecycles and the fingers' refit.
use super::*;
use crate::app::actions::{action, ActionId};
use crate::app::ToolWin;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes;
use patiocnc_core::tools::{boxes, corners, fingers, nest};

/// Tabs at the bottom, slots at the top, no clearance and dogbones for a 3 mm cutter.
fn tabs_slots() -> Vec<(&'static str, FieldValue)> {
    vec![
        (fingers::BOTTOM, FieldValue::Choice(fingers::TABS)),
        (fingers::TOP, FieldValue::Choice(fingers::SLOTS)),
        (fingers::CLEARANCE, FieldValue::Length(0.0)),
        (fingers::DOGBONE, FieldValue::Bool(true)),
        (fingers::CUTTER, FieldValue::Choice(corners::FROM_SIZE)),
        (fingers::DIAMETER, FieldValue::Length(3.0)),
    ]
}

/// Two rectangles on stock 200 × 100 × 3, nothing selected.
fn app() -> App {
    let mut a = App::new(None);
    a.set_up(|d| {
        d.stock.w = 200.0;
        d.stock.h = 100.0;
        d.stock.t = 3.0;
        d.loops = vec![
            shapes::new_rect([120.0, 60.0], [150.0, 90.0], 0.0, None),
            shapes::new_rect([10.0, 10.0], [70.0, 50.0], 0.0, None),
        ];
    });
    a
}

#[test]
fn nest_and_fingers_need_a_selection_box_needs_none() {
    let mut a = app();
    let why = |a: &App, id| (action(id).why)(a);
    assert!(why(&a, ActionId::Nest).is_some());
    assert!(why(&a, ActionId::Fingers).is_some());
    assert!(why(&a, ActionId::GenBox).is_none());
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    assert!(why(&a, ActionId::Nest).is_none());
    assert!(why(&a, ActionId::Fingers).is_none());
    (action(ActionId::Nest).run)(&mut a, &egui::Context::default());
    assert!(a.tool_window_open(ToolWin::Shape(nest::ID)));
}

#[test]
fn nest_stays_open_after_apply_box_ends_after_apply() {
    let mut a = app();
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    a.open_tool_window(ToolWin::Shape(nest::ID));
    let before = a.doc.data().loops.clone();
    assert!(a.apply_shape_tool(nest::ID));
    assert_ne!(a.doc.data().loops, before, "the parts moved");
    assert!(
        a.tool_window_open(ToolWin::Shape(nest::ID)),
        "Apply keeps it open"
    );
    assert_eq!(a.doc.selection().len(), 2, "the selection stays");
    a.open_tool_window(ToolWin::Shape(boxes::ID));
    let n = a.doc.data().loops.len();
    assert!(a.apply_shape_tool(boxes::ID));
    assert!(
        !a.tool_window_open(ToolWin::Shape(boxes::ID)),
        "Apply ends it"
    );
    assert_eq!(
        a.doc.selection().len(),
        a.doc.data().loops.len() - n,
        "the plates are selected"
    );
    let banner = a.ui.error.clone().unwrap_or_default();
    assert!(banner.contains("5 plates"), "{banner}");
}

impl App {
    /// The stock thickness becomes `t`, as the stock card sets it (finger joints follow in the same step).
    fn set_thickness(&mut self, t: f64) {
        let mut s = self.doc.data().stock.clone();
        s.t = t;
        let r = patiocnc_core::commands::project::set_stock(&mut self.doc, s, false);
        self.command(r);
    }
}

fn depth_of(a: &App) -> f64 {
    // how far the tabs of the bottom edge stand out below the rectangle's lower edge
    let b = shapes::bbox_many(a.doc.data().loops.iter()).unwrap();
    20.0 - b[1]
}

#[test]
fn changing_the_stock_thickness_cuts_the_fingers_again() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.stock.t = 3.0;
    });
    a.edit(None, |d| {
        d.loops = vec![shapes::new_rect(
            [10.0, 20.0],
            [70.0, 60.0],
            0.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        )];
    });
    a.edit(None, |d| {
        patiocnc_core::ids::normalize(d);
    });
    a.doc
        .set_selection([a.doc.data().loops[0].id].into_iter().collect());
    a.try_tool(fingers::ID, &tabs_slots());
    let finger_id = a.doc.data().loops[0].id;
    assert!((depth_of(&a) - 3.0).abs() < 1e-6);
    a.set_thickness(6.0);
    assert_eq!(a.doc.data().loops[0].id, finger_id, "refit keeps shape id");
    assert!((depth_of(&a) - 6.0).abs() < 1e-6, "{}", depth_of(&a));
    // one undo puts the thickness and the fingers back together, and nothing re-applies the refit afterwards
    a.doc.undo(patiocnc_core::history::Scope::All);
    assert_eq!(a.doc.data().stock.t, 3.0);
    assert!((depth_of(&a) - 3.0).abs() < 1e-6, "{}", depth_of(&a));
    a.doc.redo(patiocnc_core::history::Scope::All);
    assert!((depth_of(&a) - 6.0).abs() < 1e-6, "{}", depth_of(&a));
    // the same as cutting them for 6 mm in the first place
    let mut b = App::new(None);
    b.edit(None, |d| {
        d.stock.t = 6.0;
    });
    b.edit(None, |d| {
        d.loops = vec![shapes::new_rect(
            [10.0, 20.0],
            [70.0, 60.0],
            0.0,
            patiocnc_core::ids::OperationId::from_wire(1),
        )];
    });
    b.edit(None, |d| {
        patiocnc_core::ids::normalize(d);
    });
    b.doc
        .set_selection([b.doc.data().loops[0].id].into_iter().collect());
    b.try_tool(fingers::ID, &tabs_slots());
    let pts = |a: &App| {
        a.doc
            .data()
            .loops
            .iter()
            .map(|l| l.pts.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(pts(&a), pts(&b));
    // a shape that was moved follows too; one that was resized is left alone
    a.edit(None, |d| {
        for l in d.loops.iter_mut() {
            for c in l.pts.moving().chunks_exact_mut(2) {
                c[0] += 5000;
            }
        }
    });
    a.set_thickness(4.0);
    assert!((depth_of(&a) - 4.0).abs() < 1e-6);
    a.edit(None, |d| {
        for l in d.loops.iter_mut() {
            for c in l.pts.moving().chunks_exact_mut(2) {
                c[0] = c[0] * 11 / 10;
            }
        }
    });
    let before = a.doc.data().loops.clone();
    a.set_thickness(5.0);
    assert_eq!(
        a.doc
            .data()
            .loops
            .iter()
            .map(|l| &l.pts)
            .collect::<Vec<_>>(),
        before.iter().map(|l| &l.pts).collect::<Vec<_>>()
    );
    assert!(a.doc.data().loops.iter().all(|l| l.fj.is_none()));
}
