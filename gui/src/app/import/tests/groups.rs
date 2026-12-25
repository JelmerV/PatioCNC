//! An import is one group: its notes and offers follow it, and one made in the group editor is still there after Done.
use super::*;
use patiocnc_core::commands::groups;
use patiocnc_core::tools::{clean, fit_joints as fj, ToolContext};

const BOX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../tests/fixtures/fit_joints/box-3mm.svg"
);

/// The definition the only selected group places.
fn made(a: &App) -> (ObjectId, patiocnc_core::model::PartDef) {
    let d = a.doc.data();
    let sel: Vec<ObjectId> = a.doc.selection().iter().copied().collect();
    let i = d.instances.iter().find(|i| i.id == sel[0]).unwrap();
    assert_eq!(sel.len(), 1);
    let p = d.parts.iter().find(|p| p.id == i.part).unwrap();
    (i.id, p.clone())
}

#[test]
fn the_notes_of_an_import_go_when_its_group_is_repaired_and_fits() {
    let mut a = App::new(None);
    a.edit(None, |d| (d.stock.w, d.stock.h) = (500.0, 300.0));
    let steps = a.doc.history().undo_len();
    assert!(a.dispatch_import(BOX));
    assert_eq!(a.doc.history().undo_len(), steps + 1);
    let (g, p) = made(&a);
    assert_eq!(p.name, "box-3mm");
    let open = p.loops.iter().filter(|l| !l.closed()).count();
    assert!(open > 0);
    let said = |a: &App, what: &str| a.ui.error.as_ref().is_some_and(|e| e.contains(what));
    assert!(said(&a, "larger than the stock"));
    assert_eq!(a.ui.notes.len(), 2, "{:?}", a.ui.error);

    // the offer works on the group: the contours close in it
    click_offer(&mut a);
    assert!(a.tools.host.is_open(clean::ID));
    assert!(a.apply_shape_tool(clean::ID));
    let (now, p) = made(&a);
    assert_eq!(now, g, "the group stays selected");
    assert!(p.loops.iter().all(|l| l.closed()));
    assert!(p.loops.len() < open);
    assert_eq!(a.ui.notes.len(), 1, "{:?}", a.ui.error);

    // back as it was imported: moved it is still too large, and made smaller it fits
    let mut a = App::new(None);
    a.edit(None, |d| (d.stock.w, d.stock.h) = (500.0, 300.0));
    assert!(a.dispatch_import(BOX));
    let sel = a.doc.selection().clone();
    let r = patiocnc_core::commands::translate_selection(&mut a.doc, &sel, 5.0, 5.0);
    a.command(r);
    assert!(a.ui.notes.len() == 2 && said(&a, "larger than the stock"));
    let r = groups::fit_to_stock(&mut a.doc, &sel);
    a.group_command(r);
    assert!(a.ui.notes.len() == 1 && !said(&a, "larger than the stock"));
    assert!(a.ui.error.is_some(), "the open contours are still said");
}

#[test]
fn a_fitted_import_opens_edit_joints_again_in_its_group() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        (d.stock.w, d.stock.h, d.stock.t) = (1000.0, 300.0, 4.0)
    });
    assert!(a.dispatch_import(BOX));
    assert!(a.apply_shape_tool(clean::ID));
    a.run_action(&eframe::egui::Context::default(), ActionId::FitJoints);
    assert!(
        a.apply_shape_tool(fj::ID),
        "{:?}",
        a.tools.note_for("fit_joints")
    );
    let (_, p) = made(&a);
    assert_eq!(p.groups.len(), 1);
    assert!(a.doc.data().groups.is_empty());
    let fitted = a.doc.data().clone();
    // the group selected: its settings are in the window, and OK changes the set in it
    a.run_action(&eframe::egui::Context::default(), ActionId::FitJoints);
    let ctx = eframe::egui::Context::default();
    let _ = crate::headless::run_pass(&ctx, Default::default(), |ctx| {
        crate::toolhost::dialog(ctx, &mut a);
    });
    assert!(a.tools.host.editing_at().is_some());
    let now = a
        .tools
        .host
        .values_of(fj::ID)
        .unwrap()
        .choice(fj::FIT)
        .unwrap();
    let other = fj::FITS.iter().find(|c| c.key != now).unwrap().key;
    let v = patiocnc_core::settings::FieldValue::Choice(other);
    assert!(a.apply_shape_tool_with(fj::ID, &[(fj::FIT, v)]));
    let found = fj::found_at(&ToolContext::of(&a.doc), None).unwrap();
    assert!(found.lost.is_none());
    assert!(a.doc.data().parts != fitted.parts);
    a.do_undo();
    assert!(a.doc.data().parts == fitted.parts);
}

#[test]
fn an_import_in_the_part_editor_is_a_group_there_and_after_done() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        (d.stock.w, d.stock.h) = (1000.0, 300.0);
        d.loops = vec![shapes::new_rect([10.0, 10.0], [60.0, 40.0], 0.0, None)];
        patiocnc_core::ids::normalize(d);
    });
    let plate = a.doc.data().loops[0].id;
    let r = patiocnc_core::commands::parts::make_part(&mut a.doc, &[plate].into());
    let outer = r.unwrap().value.unwrap();
    a.edit(None, |d| {
        let i = d.instances.iter_mut().find(|i| i.id == outer).unwrap();
        (i.rot_deg, i.x, i.y) = (90.0, 200.0, 50.0);
    });
    let before = a.doc.data().clone();
    let steps = a.doc.history().undo_len();
    a.enter_part_edit(outer);
    assert!(a.part_editing());
    assert!(a.dispatch_import(BOX));
    let (_, imported) = made(&a);
    // the offers work on it here too
    assert!(a.apply_shape_tool(clean::ID));
    let (_, cleaned) = made(&a);
    assert!(cleaned.loops.len() < imported.loops.len());
    assert!(a.finish_part_edit());
    let d = a.doc.data();
    assert_eq!(a.doc.history().undo_len(), steps + 1, "one step");
    let top = d.instances.iter().find(|i| i.id == outer).unwrap();
    let p = d.parts.iter().find(|p| p.id == top.part).unwrap();
    assert_eq!((p.loops.len(), p.children.len()), (1, 1));
    let inner = d.parts.iter().find(|q| q.id == p.children[0].part).unwrap();
    assert_eq!(inner.name, "box-3mm");
    assert_eq!(inner.loops.len(), cleaned.loops.len());
    assert!(d.loops.is_empty() && d.instances.len() == 1);
    a.do_undo();
    assert!(a.doc.data().parts == before.parts);
}

#[test]
fn join_paths_works_on_a_fresh_import() {
    let mut a = App::new(None);
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
<path fill="none" stroke="#000" d="M10 40 C 20 20 40 35 50 10"/>
<path fill="none" stroke="#000" d="M90 40 C 80 20 60 35 50 10"/></svg>"##;
    assert!(a.dispatch_import(&temp_file("halves.svg", svg)));
    let (g, p) = made(&a);
    assert_eq!(p.loops.len(), 2);
    let why = crate::app::actions::action(ActionId::Join).why;
    assert_eq!(why(&a), None);
    a.run_action(&eframe::egui::Context::default(), ActionId::Join);
    let (now, p) = made(&a);
    assert_eq!((now, p.loops.len()), (g, 1));
    assert!(p.loops[0].is_native());
    let said = a.ui.error.clone().unwrap_or_default();
    assert!(said.starts_with("Joined 1 piece"), "{said}");
}
