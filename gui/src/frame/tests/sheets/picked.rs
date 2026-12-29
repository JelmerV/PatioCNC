//! What is typed, chosen or shown for one sheet, when another one is picked or the sheets move.
use super::*;
use patiocnc_core::ids::ObjectId;

fn second(rig: &Rig) -> ObjectId {
    sheets::all(rig.app.doc.data())[1].id
}

fn count(rig: &Rig, text: &str) -> usize {
    rig.labels.iter().filter(|(t, _)| t == text).count()
}

/// The centre typed for a circular array keeps its place on the sheet when the first one grows and pushes that sheet away.
#[test]
fn the_centre_of_an_array_moves_with_its_sheet() {
    let mut rig = rig(2, 1.);
    let part = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([part].into_iter().collect());
    let on = second(&rig);
    rig.app.tools.array.circular = true;
    rig.app.open_tool_window(crate::app::ToolWin::Array);
    rig.settle();
    rig.app.set_active_sheet(on);
    rig.settle();
    let a = &mut rig.app.tools.array;
    assert_eq!((a.cx, a.cy), (350., 50.));
    (a.cx, a.cy) = (270., 20.);
    let mut stock = rig.app.doc.data().stock.clone();
    stock.w += 120.;
    let r = patiocnc_core::commands::sheets::set_stock(&mut rig.app.doc, ObjectId::NONE, stock);
    r.unwrap();
    rig.settle();
    let x = sheets::all(rig.app.doc.data())[1].x;
    assert_eq!((rig.app.active_sheet(), x), (on, 370.));
    let a = &rig.app.tools.array;
    assert_eq!((a.cx, a.cy), (390., 20.));
}

/// Nothing is cut from the active sheet: an operation that has no shapes anywhere takes no time, as on a sheet with work, and does not
/// wait for one.
#[test]
fn an_operation_without_shapes_does_not_wait_for_its_time() {
    let mut rig = rig(2, 1.);
    rig.app.edit(None, |d| {
        let mut idle = d.ops[0].clone();
        idle.id = patiocnc_core::ids::OperationId::from_wire(99).unwrap();
        d.ops.push(idle);
        ids::normalize(d);
    });
    rig.app.ui.step = Step::Operations;
    rig.app.regenerate();
    rig.app.finish_checks();
    rig.settle();
    let on_first = count(&rig, "…");
    rig.app.pick_sheet(second(&rig));
    rig.settle();
    assert_eq!(count(&rig, "…"), on_first);
}

/// Only a program that is there says that nothing is cut from a sheet.
#[test]
fn a_failed_generation_does_not_say_that_a_sheet_is_empty() {
    const NOTHING: &str = "Nothing is cut from this sheet.";
    let mut rig = rig(2, 1.);
    rig.app.ui.step = Step::Export;
    rig.app.ui.export_tab = crate::app::ExportTab::Export;
    rig.app.set_active_sheet(second(&rig));
    rig.app.regenerate();
    rig.app.finish_checks();
    rig.settle();
    assert!(count(&rig, NOTHING) > 0);
    rig.app.edit(None, |d| d.ops[0].p.tool = "gone".into());
    rig.app.regenerate();
    rig.settle();
    assert!(rig.app.tp.state.gen_error.is_some());
    assert_eq!(count(&rig, NOTHING), 0);
}

/// While a group is edited a sheet cannot be locked, as *Done* would drop that: its row in the menu is off and changes nothing.
#[test]
fn a_sheet_is_not_locked_from_its_menu_while_a_group_is_open() {
    let mut rig = rig(2, 1.);
    let two = rig.app.doc.data().loops.iter().take(2).map(|l| l.id);
    let two = two.collect();
    rig.app.doc.set_selection(two);
    rig.app.make_part_from_selection();
    let group = rig.app.doc.data().instances[0].id;
    let lock = |rig: &mut Rig| {
        rig.settle();
        let row = rig.in_navigator("Sheet 2").expect("the row of the sheet");
        rig.frame(vec![egui::Event::PointerMoved(row)]);
        for pressed in [true, false] {
            rig.frame(vec![egui::Event::PointerButton {
                pos: row,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        rig.settle();
        let row = rig.labels.iter().find(|l| l.0 == "Lock for nesting");
        let pos = row.expect("the row of the menu").1;
        rig.click(pos);
        rig.settle();
        sheets::nest_locked(rig.app.doc.data()).len()
    };
    rig.app.enter_part_edit(group);
    assert!(rig.app.part_editing());
    assert_eq!(lock(&mut rig), 0);
    assert_eq!(count(&rig, "Finish editing the group first"), 1);
    rig.escape();
    assert!(!rig.app.part_editing() || rig.app.finish_part_edit());
    assert_eq!(lock(&mut rig), 1);
}

/// The sheet that a centre was typed for is gone: the array starts at the middle of the one that is active now.
#[test]
fn the_centre_of_an_array_does_not_go_to_another_sheet() {
    let mut rig = rig(1, 1.);
    let part = rig.app.doc.data().loops[0].id;
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, A::AddSheet);
    rig.app.doc.set_selection([part].into_iter().collect());
    let on = second(&rig);
    rig.app.tools.array.circular = true;
    rig.app.open_tool_window(crate::app::ToolWin::Array);
    rig.settle();
    rig.app.set_active_sheet(on);
    rig.settle();
    assert_eq!(rig.app.active_sheet(), on);
    rig.app.tools.array.cx += 7.;
    rig.settle();
    rig.app.run_action(&ctx, A::Undo);
    rig.settle();
    assert_eq!(rig.app.doc.data().sheets.len(), 0);
    let [x0, y0, x1, y1] = rig.app.sheet().rect();
    let a = &rig.app.tools.array;
    assert_eq!((a.cx, a.cy), ((x0 + x1) / 2., (y0 + y1) / 2.));
}
