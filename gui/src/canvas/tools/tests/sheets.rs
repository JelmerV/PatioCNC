//! Several sheets on the drawing, as a person works with them: the active one follows what is drawn, dragged and clicked, and none of
//! that is a step of its own.
use super::*;
use crate::app::Drag;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{Clamp, ProjectData, Sheet};
use patiocnc_core::sheets;

/// Two sheets of 200 × 100 mm, the second at (250, 0).
fn rig() -> (Rig, ObjectId) {
    let mut r = Rig::new();
    r.app.edit(None, |d| {
        (d.stock.w, d.stock.h) = (200.0, 100.0);
        d.sheets.push(Sheet {
            id: ObjectId::NONE,
            x: 250.0,
            y: 0.0,
            stock: d.stock.clone(),
            clamps: None,
        });
        patiocnc_core::ids::normalize(d);
    });
    let second = r.app.doc.data().sheets[0].id;
    r.app.canvas.mode = Mode::Select;
    r.frame(vec![]);
    (r, second)
}

/// The drawing and its history, which picking a sheet must not touch.
fn work(r: &Rig) -> (ProjectData, usize, u64) {
    let doc = &r.app.doc;
    (doc.data().clone(), doc.history().undo_len(), doc.edit_ver())
}

#[test]
fn a_click_on_a_sheet_or_its_label_makes_it_the_active_one() {
    let (mut r, second) = rig();
    let shape = r.rect([20.0, 20.0], [60.0, 60.0]);
    r.app.doc.set_selection([shape].into_iter().collect());
    let before = work(&r);
    r.click(at(400.0, 50.0));
    assert_eq!(r.app.active_sheet(), second);
    assert!(r.app.doc.selection().is_empty());
    // just above the sheet: its label
    r.click(at(4.0, 104.0));
    assert_eq!(r.app.active_sheet(), ObjectId::NONE);
    r.click(at(254.0, 104.0));
    assert_eq!(r.app.active_sheet(), second);
    // beside every sheet nothing changes
    r.click(at(225.0, 50.0));
    r.click(at(100.0, 200.0));
    assert_eq!(r.app.active_sheet(), second);
    assert!(before == work(&r), "a look is no edit");
}

#[test]
fn a_right_click_on_a_label_opens_the_menu_of_that_sheet() {
    let (mut r, second) = rig();
    r.right_click(at(254.0, 104.0));
    assert_eq!(r.app.active_sheet(), second);
    let shown = r.frame_out(vec![]);
    for text in [
        "Rename sheet…",
        "Duplicate sheet",
        "Zoom to sheet",
        "Delete sheet",
    ] {
        assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
    }
    r.esc();
    r.frame(vec![]);
    assert!(r.app.canvas.sheet_menu.is_none());
    // on the sheet itself it does not
    r.right_click(at(300.0, 50.0));
    assert!(r.app.canvas.sheet_menu.is_none());
}

#[test]
fn a_shape_is_drawn_from_the_sheet_it_starts_on() {
    let (mut r, second) = rig();
    r.app.choose_tool(Mode::Rect);
    let (a, b) = (at(300.0, 20.0), at(340.0, 60.0));
    let _ = r.drag_to(a, b);
    assert_eq!(r.app.active_sheet(), second);
    r.release(b);
    let d = r.app.doc.data();
    let drawn = d.loops.last().unwrap().id;
    let only: Selection = [drawn].into_iter().collect();
    assert_eq!(sheets::holding(d, &only), [second]);
    // Measure and a shape started beside the sheets leave it
    r.app.choose_tool(Mode::Measure);
    r.click(at(20.0, 20.0));
    assert_eq!(r.app.active_sheet(), second);
    r.app.choose_tool(Mode::Rect);
    let _ = r.drag_to(at(20.0, 200.0), at(60.0, 240.0));
    assert_eq!(r.app.active_sheet(), second);
}

/// While a part is dragged the sheet it would go to is marked, and the coordinates keep counting from the sheet it came from; once it is
/// let go its sheet is the active one.
#[test]
fn a_dragged_part_shows_its_sheet_and_takes_it_along() {
    let (mut r, second) = rig();
    let shape = r.rect([20.0, 20.0], [60.0, 60.0]);
    r.app.doc.set_selection(Default::default());
    r.app.set_active_sheet(second);
    let (from, to) = (at(20.0, 40.0), at(300.0, 40.0));
    let steps = r.app.doc.history().undo_len();
    let _ = r.drag_to(from, at(100.0, 40.0));
    assert_eq!(r.app.active_sheet(), ObjectId::NONE, "it lies on the first");
    assert!(r.app.drop_sheets().is_empty());
    r.frame(vec![Event::PointerMoved(to)]);
    assert_eq!(r.app.drop_sheets(), [second]);
    r.app.follow_selection();
    assert_eq!(r.app.active_sheet(), ObjectId::NONE, "not on the way");
    r.release(to);
    // as the window does at the end of the frame
    r.app.doc.end_continuous();
    r.app.follow_selection();
    assert_eq!(r.app.active_sheet(), second);
    assert!(r.app.drop_sheets().is_empty());
    assert_eq!(r.app.doc.history().undo_len(), steps + 1);
    assert!(r.app.doc.selection().contains(&shape));
    // a sheet that is picked after it stays the active one
    r.app.set_active_sheet(ObjectId::NONE);
    r.app.follow_selection();
    assert_eq!(r.app.active_sheet(), ObjectId::NONE);
}

/// Of a group with parts on several sheets, a click or a press makes the sheet of the part under it the active one.
#[test]
fn a_part_of_a_group_leads_to_its_own_sheet() {
    let (mut r, second) = rig();
    let shapes = [
        r.rect([20.0, 20.0], [60.0, 60.0]),
        r.rect([270.0, 20.0], [310.0, 60.0]),
    ];
    r.app.edit(None, |d| {
        patiocnc_core::parts::make_part(d, &shapes.into(), "Set");
    });
    r.app.doc.set_selection(Default::default());
    for (x, sheet) in [
        (20.0, ObjectId::NONE),
        (270.0, second),
        (20.0, ObjectId::NONE),
    ] {
        r.click(at(x, 40.0));
        r.app.follow_selection();
        assert_eq!(r.app.active_sheet(), sheet, "{x}");
    }
    r.app.doc.set_selection(Default::default());
    let to = at(45.0, 60.0);
    let _ = r.drag_to(at(270.0, 40.0), at(290.0, 40.0));
    assert_eq!(r.app.active_sheet(), second);
    r.release(at(270.0, 40.0));
    // selected already, and clear of its handles
    let _ = r.drag_to(at(35.0, 60.0), to);
    assert_eq!(r.app.active_sheet(), ObjectId::NONE);
    r.release(to);
}

/// In Operations a click takes the shape inside an imported drawing, which has its sheet as the drawing has.
#[test]
fn a_shape_inside_an_import_leads_to_its_sheet_in_operations() {
    let (mut r, second) = rig();
    let shapes = [
        r.rect([20.0, 20.0], [60.0, 60.0]),
        r.rect([270.0, 20.0], [310.0, 60.0]),
    ];
    r.app.edit(None, |d| {
        patiocnc_core::parts::make_part(d, &shapes.into(), "Import");
        d.parts[0].whole = false;
    });
    r.app.doc.set_selection(Default::default());
    r.app.ui.step = Step::Operations;
    for (x, sheet) in [(270.0, second), (20.0, ObjectId::NONE), (270.0, second)] {
        r.click(at(x, 40.0));
        r.app.follow_selection();
        let inner = r.app.doc.selection().first().copied();
        assert!(r.app.doc.data().parts[0]
            .loops
            .iter()
            .any(|l| Some(l.id) == inner));
        assert_eq!(r.app.active_sheet(), sheet, "{x}");
    }
}

/// The relief marks the sheet it would go to as a part does, and waits no more once it lies on one.
#[test]
fn a_dragged_relief_shows_its_sheet() {
    let (mut r, second) = rig();
    r.app.edit(None, |d| {
        d.relief = Some(patiocnc_core::model::Relief {
            name: "Hill".into(),
            nx: 30,
            ny: 20,
            res: 1.0,
            zmax: 5.0,
            hm: "".into(),
            x: 20.0,
            y: 110.0,
            scale: 1.0,
            edge: false,
        });
        let mut p = patiocnc_core::shapes::default_op_params(&d.tools[0].id);
        p.kind = patiocnc_core::opkind::OpKind::Relief;
        d.ops.push(patiocnc_core::model::Operation {
            id: patiocnc_core::ids::OperationId::from_wire(1).unwrap(),
            name: String::new(),
            p,
        });
    });
    assert_eq!(r.app.waiting_parts().objects, 1);
    let to = at(310.0, 40.0);
    let _ = r.drag_to(at(30.0, 120.0), to);
    assert_eq!(r.app.drop_sheets(), [second]);
    r.release(to);
    assert!(r.app.drop_sheets().is_empty());
    assert_eq!(r.app.waiting_parts().objects, 0);
}

/// The clamps of a sheet are kept from its corner; those that the sheets share move on both.
#[test]
fn a_clamp_is_dragged_on_its_own_sheet() {
    for own in [false, true] {
        let (mut r, second) = rig();
        let clamp = |x: f64| Clamp {
            x,
            y: 40.0,
            w: 20.0,
            h: 20.0,
            height: 15.0,
        };
        r.app.edit(None, |d| {
            d.clamps = vec![clamp(100.0)];
            d.sheets[0].clamps = own.then(|| d.clamps.clone());
        });
        r.app.ui.step = Step::Operations;
        r.app.canvas.overlays.clamps = true;
        let (a, b) = (at(360.0, 50.0), at(390.0, 50.0));
        let _ = r.drag_to(a, b);
        assert!(matches!(r.app.canvas.drag, Drag::Clamp { sheet, idx: 0, .. } if sheet == second));
        r.release(b);
        let all = sheets::all(r.app.doc.data());
        let x = |k: usize| all[k].clamps[0].x;
        assert!((x(1) - 130.0).abs() < 1.0, "{}", x(1));
        assert_eq!(x(0), if own { 100.0 } else { x(1) });
    }
}

#[test]
fn a_double_click_on_a_label_shows_that_sheet_and_all_fit_in_the_whole_view() {
    let (mut r, second) = rig();
    r.app.canvas.fit_pending = true;
    r.frame(vec![]);
    r.frame(vec![]);
    let view = |r: &Rig| (r.app.canvas.scale, r.app.canvas.offset);
    let on_screen = |v: (f32, Vec2), x: f64| x as f32 * v.0 + v.1.x;
    let whole = view(&r);
    assert!(on_screen(whole, 0.0) >= 0.0 && on_screen(whole, 450.0) <= 1000.0);
    r.app.zoom_to_sheet(second);
    r.frame(vec![]);
    let one = view(&r);
    assert!(one.0 > whole.0 * 1.5, "{one:?} {whole:?}");
    assert!(on_screen(one, 250.0) >= 0.0 && on_screen(one, 450.0) <= 1000.0);
    assert_eq!(r.app.active_sheet(), second);
}

#[test]
fn one_sheet_has_no_label_and_nothing_to_follow() {
    let mut r = Rig::new();
    let stock = r.app.doc.data().stock.clone();
    let shown = r.frame_out(vec![]);
    assert!(!shown.iter().any(|t| t.starts_with("Sheet")), "{shown:?}");
    r.right_click(at(4.0, stock.h + 4.0));
    assert!(r.app.canvas.sheet_menu.is_none());
    assert!(r.app.drop_sheets().is_empty());
    assert!(r.app.waiting_parts().boxes.is_empty());
}
