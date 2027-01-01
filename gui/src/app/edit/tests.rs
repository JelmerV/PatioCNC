use super::*;
use patiocnc_core::document::edit::{Change, ListEdit};

#[test]
fn the_default_grid_follows_the_display_units() {
    let mut a = App::new(None);
    a.ui.disp_in = false;
    a.ui.grid_units_in = None;
    a.canvas.snap.snap_mm = 1.0;
    a.sync_grid_units();
    assert_eq!(a.canvas.snap.snap_mm, 1.0);
    a.ui.disp_in = true;
    a.sync_grid_units();
    assert!((a.canvas.snap.snap_mm - 25.4 / 32.0).abs() < 1e-9);
    a.ui.disp_in = false;
    a.sync_grid_units();
    assert_eq!(a.canvas.snap.snap_mm, 1.0);
    // a size the user chose stays
    a.canvas.snap.snap_mm = 5.0;
    a.ui.disp_in = true;
    a.sync_grid_units();
    assert_eq!(a.canvas.snap.snap_mm, 5.0);
}

#[test]
fn duplicate_stays_in_place_and_selects_only_the_copy() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops = vec![shapes::new_rect([10.0, 20.0], [30.0, 60.0], 0.0, None)]
    });
    let orig = a.doc.data().loops[0].id;
    a.doc.set_selection([orig].into_iter().collect());
    a.duplicate_selection();
    let copy = a.doc.data().loops[1].id;
    assert_ne!(orig, copy);
    assert_eq!(a.doc.data().loops[0].pts, a.doc.data().loops[1].pts);
    assert_eq!(a.doc.selection(), &[copy].into_iter().collect());
    a.nudge(5.0, 0.0);
    assert_eq!(shapes::bbox(&a.doc.data().loops[0]).unwrap()[0], 10.0);
    assert_eq!(shapes::bbox(&a.doc.data().loops[1]).unwrap()[0], 15.0);
}

#[test]
fn mirror_copy_places_the_copy_at_the_array_spacing_selects_it_and_undoes_in_one_step() {
    let ctx = eframe::egui::Context::default();
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops = vec![shapes::new_rect([10.0, 20.0], [30.0, 60.0], 0.0, None)]
    });
    let orig = a.doc.data().loops[0].id;
    a.doc.set_selection([orig].into_iter().collect());
    a.tools.array.gap_x = 7.0;
    a.run_action(&ctx, crate::app::actions::ActionId::MirrorCopyX);
    assert_eq!(a.doc.data().loops.len(), 2);
    let copy = a.doc.data().loops[1].id;
    assert_eq!(a.doc.selection(), &[copy].into_iter().collect());
    assert_eq!(
        shapes::bbox(&a.doc.data().loops[1]).unwrap(),
        [37.0, 20.0, 57.0, 60.0]
    );
    a.run_action(&ctx, crate::app::actions::ActionId::Undo);
    assert_eq!(
        a.doc.data().loops.len(),
        1,
        "one undo step takes the copy away"
    );
    // a locked selection: the action is greyed out and makes nothing
    a.edit(None, |d| d.loops[0].lock = true);
    a.doc.set_selection([orig].into_iter().collect());
    assert!(
        (crate::app::actions::action(crate::app::actions::ActionId::MirrorCopyY).why)(&a).is_some()
    );
    a.run_action(&ctx, crate::app::actions::ActionId::MirrorCopyY);
    assert_eq!(a.doc.data().loops.len(), 1);
}

#[test]
fn a_refused_command_changes_nothing_and_the_frame_says_why() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops = vec![shapes::new_rect([10.0, 20.0], [30.0, 60.0], 0.0, None)]
    });
    let before = a.doc.data().clone();
    let v = a.doc.edit_ver();
    // a shape on a layer that does not exist: the core refuses the batch
    let mut l = before.loops[0].clone();
    l.lay = Some(patiocnc_core::ids::LayerId::from_wire(99));
    let r = a.doc.apply(
        None,
        vec![Change::Shape(ListEdit::Replace { id: l.id, value: l })],
    );
    assert!(r.is_err());
    // as a command result: no panic, no value
    let o = a.command(r.map(|changed| patiocnc_core::commands::Outcome {
        value: (),
        changed,
        revision: 0,
    }));
    assert!(o.is_none());
    assert_eq!(a.doc.data(), &before);
    assert_eq!(a.doc.edit_ver(), v);
    a.report_refusal();
    assert_eq!(a.ui.banner_level_now(), Level::Error);
    assert!(a
        .ui
        .error
        .as_deref()
        .is_some_and(|m| m.contains("shape layer")));
    // reported once
    a.ui.error = None;
    a.report_refusal();
    assert!(a.ui.error.is_none());
}

#[test]
fn a_tool_sync_that_drops_an_undo_step_says_so() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops = vec![shapes::new_rect([10.0, 20.0], [30.0, 60.0], 0.0, None)];
        patiocnc_core::ids::normalize(d);
        let sel = [d.loops[0].id].into_iter().collect();
        shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Outside);
    });
    a.edit(Some("Depth"), |d| d.ops[0].p.depth = 6.0);
    let used = a.doc.data().ops[0].p.tool.clone();
    let fewer: Vec<_> = a
        .doc
        .data()
        .tools
        .iter()
        .filter(|t| t.id != used)
        .cloned()
        .collect();
    a.doc.sync_tools(fewer, false);
    a.report_dropped_steps();
    assert!(
        a.ui.error.as_deref().is_some_and(|m| m.contains("Depth")),
        "{:?}",
        a.ui.error
    );
}
