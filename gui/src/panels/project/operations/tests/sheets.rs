//! What the app hands its tools and forms of a project with several sheets: the active sheet, and the sheets an operation cuts from.
use super::*;
use crate::app::App;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{Operation, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::tools::{boxes, fingers};
use patiocnc_core::{ids, shapes, sheets, surface};

/// A sheet of 400 × 300 × 18 mm softwood and one of 1200 × 600 × 6 mm plywood beside it, and a through cut on both.
fn app() -> App {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops.clear();
        d.ops.clear();
        (d.stock.w, d.stock.h, d.stock.t) = (400.0, 300.0, 18.0);
        d.stock.cut = "softwood".into();
        let mut p = shapes::default_op_params(&d.tools[0].id);
        (p.kind, p.through) = (OpKind::Outside, true);
        p.custom = Some(Default::default());
        let id = ids::OperationId::from_wire(1).unwrap();
        d.ops = vec![Operation {
            id,
            name: String::new(),
            p,
        }];
        d.oid = 1;
        let mut stock = d.stock.clone();
        (stock.w, stock.h, stock.t) = (1200.0, 600.0, 6.0);
        stock.cut = "plywood".into();
        d.sheets.push(patiocnc_core::model::Sheet {
            id: ObjectId::NONE,
            x: 450.0,
            y: 0.0,
            stock,
            clamps: None,
        });
        for x in [50.0, 500.0] {
            d.loops.push(shapes::new_rect(
                [x, 50.0],
                [x + 60.0, 110.0],
                0.0,
                Some(id),
            ));
        }
        ids::normalize(d);
    });
    a.after_doc_edit();
    a
}

fn thickness_of_box(d: &ProjectData) -> f64 {
    let made = d.groups.iter().find_map(|g| match &g.generated {
        Some(patiocnc_core::model::Generated::Box(r)) => Some(r.t),
        _ => None,
    });
    made.unwrap()
}

#[test]
fn tools_and_surfacing_take_the_active_sheet_which_is_no_edit() {
    let mut a = app();
    let second = a.doc.data().sheets[0].id;
    let steps = a.doc.history().undo_len();
    let ver = a.doc.edit_ver();
    assert_eq!(a.active_sheet(), ObjectId::NONE);
    a.canvas.sheet = second;
    assert_eq!(a.active_sheet(), second);
    assert_eq!((a.doc.history().undo_len(), a.doc.edit_ver()), (steps, ver));

    a.doc.set_selection(Default::default());
    let _ = a.try_tool(boxes::ID, &[(boxes::HEIGHT, FieldValue::Length(90.0))]);
    assert_eq!(thickness_of_box(a.doc.data()), 6.0);

    let tool = surface::suggest_tool(&a.doc.data().tools).unwrap();
    let spec = surface::defaults(tool, false);
    let r = tool.dia / 2.0;
    a.add_surface(&spec, false);
    let b = shapes::bbox(a.doc.data().loops.last().unwrap()).unwrap();
    assert_eq!(b, [450.0 - r, -r, 1650.0 + r, 600.0 + r]);

    // the sheet is gone: the first is the active one
    patiocnc_core::commands::sheets::remove(&mut a.doc, second).unwrap();
    assert_eq!(a.active_sheet(), ObjectId::NONE);
}

#[test]
fn the_form_shows_the_depth_in_every_sheet_and_whose_feeds_it_suggests() {
    let mut a = app();
    let id = a.doc.data().ops[0].id;
    a.doc.set_active_op(Some(id));
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    crate::widgets::set_op_advanced(&ctx, true);
    let texts = |a: &mut App| -> Vec<String> {
        draw(&ctx, a, 3000.0);
        draw(&ctx, a, 3000.0).into_iter().map(|(t, _)| t).collect()
    };
    let shown = texts(&mut a);
    let has = |shown: &[String], what: &str| shown.iter().any(|t| t.contains(what));
    assert!(has(&shown, "18 mm, 6 mm"), "{shown:?}");
    assert!(has(&shown, "also cuts plywood"), "{shown:?}");
    // with the plywood active, the feeds are for that
    a.canvas.sheet = a.doc.data().sheets[0].id;
    let shown = texts(&mut a);
    assert!(has(&shown, "also cuts softwood"), "{shown:?}");
    // cut from one of them only: one depth, and nothing to say about another material
    a.edit(None, |d| {
        d.loops.retain(|l| shapes::bbox(l).unwrap()[0] > 400.0)
    });
    a.after_doc_edit();
    let shown = texts(&mut a);
    assert!(has(&shown, "= 6 mm") && !has(&shown, "18 mm"), "{shown:?}");
    assert!(!has(&shown, "also cuts"), "{shown:?}");
    assert_eq!(a.cuts().sheets(0), [1]);
    assert_eq!(sheets::all(a.doc.data()).len(), 2);
}

#[test]
fn another_project_starts_on_its_first_sheet() {
    let mut a = app();
    let kept = a.doc.file().clone();
    a.canvas.sheet = a.doc.data().sheets[0].id;
    a.new_project();
    // the same ids again, as in a copy saved under another name
    a.doc.replace(kept, String::new());
    assert_eq!(a.active_sheet(), ObjectId::NONE);
}

#[test]
fn an_operation_that_cuts_nothing_is_for_the_active_sheet() {
    let mut a = app();
    a.edit(None, |d| d.loops.clear());
    a.after_doc_edit();
    assert_eq!(a.cuts().sheets(0), [0]);
    a.canvas.sheet = a.doc.data().sheets[0].id;
    let cuts = a.cuts();
    assert_eq!(cuts.materials(a.doc.data(), 0), ["plywood"]);
    assert_eq!(cuts.thicknesses(a.doc.data(), 0), [6.0]);
}

#[test]
fn a_drag_that_ends_on_another_sheet_asks_for_new_toolpaths() {
    let mut a = app();
    let id = a.doc.data().loops[0].id;
    a.doc.set_selection([id].into());
    let right = (fingers::RIGHT, FieldValue::Choice(fingers::TABS));
    let _ = a.try_tool(fingers::ID, &[right]);
    let depth = |a: &App| {
        let l = a.doc.data().loops.iter().find_map(|l| l.fj.as_ref());
        l.map(|f| f.depth)
    };
    assert_eq!(depth(&a), Some(18.0));
    let sel = a.doc.selection().clone();
    let r = patiocnc_core::commands::drag_selection(&mut a.doc, &sel, 600.0, 100.0);
    a.command(r);
    a.tp.state.gen_pending = false;
    a.end_gesture();
    assert_eq!(depth(&a), Some(6.0));
    assert!(a.tp.state.gen_pending);
}
