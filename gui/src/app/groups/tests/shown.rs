//! What the window shows of a selection in groups, and of a group in a group: texts and boxes on the whole of it.
use super::*;
use eframe::egui::{Pos2, Rect, Shape};

/// Three linked copies of "Bracket slot" (two squares, the second on the layer "Other") in "Shelf board", with a square of its own,
/// and three loose squares, the first on "Other". Returns the outer group and the copies in it.
pub(super) fn shelf() -> (App, ObjectId, Vec<ObjectId>) {
    let mut a = app();
    let all = ids(&a);
    let mut slots = vec![group(&mut a, &all[..2])];
    for _ in 0..2 {
        press(&mut a, Key::D, ctrl_shift());
        a.nudge(0.0, 30.0);
        slots.push(a.selected_instance().unwrap());
    }
    let outer = group(&mut a, &[slots[0], slots[1], slots[2], all[2]]);
    a.edit(None, |d| {
        let part = |d: &ProjectData, i: ObjectId| {
            let mut placed = d
                .instances
                .iter()
                .chain(d.parts.iter().flat_map(|p| &p.children));
            placed.find(|x| x.id == i).unwrap().part
        };
        let (board, slot) = (part(d, outer), part(d, slots[0]));
        for p in &mut d.parts {
            if p.id == board {
                p.name = "Shelf board".into();
            } else if p.id == slot {
                p.name = "Bracket slot".into();
            }
        }
    });
    a.doc.set_selection(Selection::new());
    (a, outer, slots)
}

fn layer(a: &mut App) {
    let d = a.doc.data();
    let other = d.layers.iter().find(|l| l.name == "Other").unwrap().id;
    let sel = patiocnc_core::objects::select_layer(d, other);
    a.doc.set_selection(sel);
}

/// The texts of the whole window at `size`, each with whether it was cut and where it is.
fn window(a: &mut App, size: [f32; 2]) -> Vec<(String, bool, Rect)> {
    let ctx = egui::Context::default();
    crate::theme::apply_style(&ctx, &a.ui.theme);
    crate::theme::apply_fonts(&ctx, false);
    crate::panels::show_objects(&ctx, a.ui.step);
    let mut shapes = Vec::new();
    for i in 0..5 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size.into())),
            time: Some(0.1 * f64::from(i)),
            ..Default::default()
        };
        shapes = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)).shapes;
    }
    (shapes.into_iter())
        .filter_map(|s| match s.shape {
            Shape::Text(t) => Some((
                t.galley.text().to_string(),
                t.galley.elided,
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}

/// A click on a layer selects shapes in groups: the box is round every one that is lit, on each copy. What a command works on is not.
#[test]
fn the_box_shown_is_round_every_lit_shape() {
    let (mut a, _, _) = shelf();
    layer(&mut a);
    let info = a.sel_info();
    let d = a.doc.data();
    let lit = expand::for_display(d);
    let lit = (lit.shapes.iter())
        .filter(|s| a.doc.selection().contains(&s.source.shape))
        .map(|s| &s.geometry);
    let lit: Vec<_> = lit.collect();
    assert_eq!(lit.len(), 3, "one in each copy");
    let loose = d.loops.iter().find(|l| a.doc.selection().contains(&l.id));
    let whole = shapes::bbox_many(lit.into_iter().chain(loose));
    assert_eq!(info.shown_bbox, whole);
    assert_eq!(info.bbox, shapes::bbox(loose.unwrap()));
    assert_ne!(info.bbox, whole);
    assert!(!info.handles_apply && !info.turns);
    // the box moves nothing: neither a key nor the fields, which are off
    let before = d.clone();
    a.nudge(5.0, 0.0);
    a.rotate_selection_by(90.0);
    assert_eq!(a.doc.data(), &before);
    let width = whole.map(|b| b[2] - b[0]).unwrap();
    let texts = window(&mut a, [1500.0, 900.0]);
    let shown = format!("{width}");
    assert!(texts.iter().any(|t| t.0 == shown), "{shown} in {texts:?}");
    // only shapes in groups: a box too
    let only: Selection = (a.doc.data().parts.iter())
        .flat_map(|p| p.loops.iter().map(|l| l.id))
        .filter(|id| a.doc.selection().contains(id))
        .collect();
    a.doc.set_selection(only);
    let info = a.sel_info();
    assert!(info.bbox.is_none() && info.shown_bbox.is_some());
    // whole groups and loose shapes: the box the handles are on
    let d = a.doc.data();
    let all = (d.loops.iter().map(|l| l.id)).chain(d.instances.iter().map(|i| i.id));
    let all = all.collect();
    a.doc.set_selection(all);
    let info = a.sel_info();
    assert!(info.bbox.is_some() && info.shown_bbox == info.bbox);
}

/// The path to a group in a group is whole while the row has room for it, and the name of the opened group is the last to be cut.
#[test]
fn the_path_to_the_opened_group_uses_the_room_there_is() {
    let (mut a, outer, slots) = shelf();
    a.enter_part_edit(outer);
    a.enter_part_edit(slots[0]);
    let title = a.part_edit_title().unwrap();
    assert!(title.contains("all 3 linked copies"), "{title}");
    let texts = window(&mut a, [1500.0, 900.0]);
    for name in ["Drawing", "Shelf board", &title] {
        let whole = texts.iter().any(|(t, cut, _)| t == name && !cut);
        assert!(whole, "{name} in {texts:?}");
    }
    // Done stays in the row in a narrow window
    let name = "A shelf board with a name that is far too long for the row above the drawing";
    let (mut a, outer, slots) = shelf();
    a.edit(None, |d| {
        d.parts.iter_mut().for_each(|p| p.name = name.into());
    });
    a.enter_part_edit(outer);
    a.enter_part_edit(slots[0]);
    for width in [1500.0, 1024.0, 680.0] {
        let texts = window(&mut a, [width, 640.0]);
        let done = texts.iter().find(|t| t.0 == "Done").expect("Done");
        assert!(!done.1 && done.2.right() < width, "{width}: {done:?}");
    }
}

/// The status bar leaves the copies out where they do not fit, and never cuts them.
#[test]
fn the_status_bar_never_cuts_the_count() {
    let (mut a, _, _) = shelf();
    layer(&mut a);
    for size in [[1354.0, 640.0], [1500.0, 900.0], [1920.0, 985.0]] {
        let texts = window(&mut a, size);
        let count = (texts.iter())
            .find(|t| t.0.contains(" objects, ") && t.0.contains(" selected"))
            .unwrap_or_else(|| panic!("{texts:?}"));
        assert!(!count.1, "{size:?}: {count:?}");
    }
}

/// Linked copies differ by their number: in a row too narrow for the whole name the number stays.
#[test]
fn the_number_of_a_linked_copy_stays_in_its_row() {
    let (mut a, outer, _) = shelf();
    a.edit(None, |d| {
        for p in &mut d.parts {
            if p.name == "Bracket slot" {
                p.name = "Bracket slot for a long shelf".into();
            }
        }
    });
    a.enter_part_edit(outer);
    let texts = window(&mut a, [1500.0, 900.0]);
    for n in [" #1", " #2", " #3"] {
        let row = (texts.iter())
            .find(|t| t.0.starts_with("Bracket") && t.0.contains('…') && t.0.ends_with(n));
        assert!(row.is_some_and(|r| !r.1), "{n}: {texts:?}");
    }
}
