//! The sheets in the whole window: the quiet button while there is one, then the list, the form about the active one and its keys.
use super::*;
use crate::app::actions::ActionId as A;
use patiocnc_core::model::Sheet;
use patiocnc_core::{ids, sheets};

/// Design with `n` sheets of 200 × 100 mm in a row and six rectangles on the first.
fn rig(n: usize, scale: f32) -> Rig {
    let mut rig = Rig::new(1354., scale);
    rig.app.edit(None, |d| {
        d.loops.clear();
        d.groups.clear();
        d.instances.clear();
        d.ops.truncate(1);
        d.ops[0].p.kind = patiocnc_core::opkind::OpKind::Outside;
        let op = Some(d.ops[0].id);
        (d.stock.w, d.stock.h) = (200., 100.);
        for i in 0..6 {
            let x = 10. + 30. * f64::from(i);
            let mut l = patiocnc_core::shapes::new_rect([x, 10.], [x + 20., 30.], 0., op);
            l.name = format!("Part {i}");
            d.loops.push(l);
        }
        for k in 1..n {
            d.sheets.push(Sheet {
                id: Default::default(),
                x: 250. * k as f64,
                y: 0.,
                stock: d.stock.clone(),
                clamps: None,
            });
        }
        ids::normalize(d);
    });
    rig.app.ui.step = Step::Design;
    rig.app.canvas.fit_pending = true;
    rig.settle();
    rig
}

impl Rig {
    /// The texts in the navigator, from the top.
    fn navigator(&self) -> Vec<(String, egui::Pos2)> {
        let mut out: Vec<_> = (self.labels.iter())
            .filter(|(_, p)| p.x < crate::LEFT_W && p.y > crate::csd::HEADER_H && p.y < self.height)
            .cloned()
            .collect();
        out.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        out
    }
    fn in_navigator(&self, text: &str) -> Option<egui::Pos2> {
        let there = self.navigator();
        // the row of an object also has the operation it is for
        let same = |t: &str| t == text || t.starts_with(&format!("{text}  "));
        there.iter().find(|(t, _)| same(t)).map(|(_, p)| *p)
    }
}

#[test]
fn one_sheet_shows_a_button_for_another_and_nothing_else() {
    let mut rig = rig(1, 1.);
    let at = rig.in_navigator("+ Sheet").expect("the button");
    let said: Vec<_> = rig.labels.iter().map(|l| l.0.as_str()).collect();
    assert!(!said.iter().any(|t| t.starts_with("Sheet ")), "{said:?}");
    let steps = rig.app.doc.history().undo_len();
    rig.click(at);
    assert_eq!(sheets::all(rig.app.doc.data()).len(), 2);
    assert_eq!(rig.app.doc.history().undo_len(), steps + 1);
    for text in ["Sheet 1", "Sheet 2"] {
        assert!(rig.in_navigator(text).is_some(), "{text}");
    }
    assert_eq!(
        rig.in_navigator("+ Sheet"),
        Some(at),
        "it stays where it was"
    );
}

/// A press on the button is not one on the card under it, which would open the job setup.
#[test]
fn the_button_is_not_the_card_under_it() {
    let mut rig = rig(1, 1.);
    let part = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([part].into_iter().collect());
    rig.settle();
    rig.click(rig.in_navigator("+ Sheet").unwrap());
    assert_eq!(sheets::all(rig.app.doc.data()).len(), 2);
    assert!(rig.app.doc.selection().is_empty(), "the new sheet is shown");
}

#[test]
fn five_sheets_and_six_objects_fit_and_thirty_scroll() {
    let five = rig(5, 1.);
    let last = five.in_navigator("Sheet 5").expect("the fifth sheet");
    for i in 0..6 {
        let at = five.in_navigator(&format!("Part {i}"));
        let at = at.unwrap_or_else(|| panic!("Part {i}: {:?}", five.navigator()));
        assert!(at.y > last.y && at.y < five.height - 60., "Part {i} {at:?}");
    }
    let mut many = rig(30, 1.);
    let end = many.in_navigator("Part 0").expect("the objects stay").y;
    assert!(end < many.height - 120., "{end}");
    let last = many.app.doc.data().sheets[28].id;
    many.app.pick_sheet(last);
    many.settle();
    many.settle();
    let at = many
        .in_navigator("Sheet 30")
        .expect("it scrolls to the active one");
    assert!(at.y < end);
}

#[test]
fn a_row_is_picked_with_the_mouse_and_the_keyboard() {
    let mut rig = rig(3, 1.);
    let ids: Vec<_> = (rig.app.doc.data().sheets.iter()).map(|s| s.id).collect();
    let (steps, ver) = (rig.app.doc.history().undo_len(), rig.app.doc.edit_ver());
    let row = rig.in_navigator("Sheet 3").unwrap();
    rig.click(row);
    assert_eq!(rig.app.active_sheet(), ids[1]);
    let key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    // Tab goes down the navigator, past the rows; Enter and Space press the one that has the keyboard
    let mut picked = vec![];
    for _ in 0..12 {
        rig.frame(vec![key(egui::Key::Tab)]);
        rig.settle();
        let Some(r) = rig
            .ctx
            .memory(|m| m.focused())
            .and_then(|id| rig.ctx.read_response(id))
        else {
            continue;
        };
        for (k, name) in ["Sheet 1", "Sheet 2", "Sheet 3"].into_iter().enumerate() {
            let at = rig.in_navigator(name).unwrap();
            if r.rect.contains(at) && r.rect.height() < 80. {
                rig.frame(vec![key(egui::Key::Enter)]);
                rig.settle();
                let active = sheets::index_of(rig.app.doc.data(), rig.app.active_sheet());
                assert_eq!(active, Some(k));
                picked.push(k);
            }
        }
        if picked.len() == 3 {
            break;
        }
    }
    assert_eq!(picked, [0, 1, 2]);
    assert_eq!(
        (rig.app.doc.history().undo_len(), rig.app.doc.edit_ver()),
        (steps, ver)
    );
}

/// *Rename sheet* puts the keyboard in the name; what is typed names the sheet in the list and over the form.
#[test]
fn a_sheet_is_renamed_from_the_keyboard() {
    let mut rig = rig(2, 1.);
    let second = rig.app.doc.data().sheets[0].id;
    rig.app.pick_sheet(second);
    rig.settle();
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, A::RenameSheet);
    rig.settle();
    rig.frame(vec![egui::Event::Text("Shelves".into())]);
    rig.settle();
    // once more: what is typed replaces the name
    rig.app.run_action(&ctx, A::ZoomToSheet);
    rig.ctx.memory_mut(|m| m.stop_text_input());
    rig.settle();
    rig.app.run_action(&ctx, A::RenameSheet);
    rig.settle();
    rig.frame(vec![egui::Event::Text("Shelves".into())]);
    rig.settle();
    assert_eq!(rig.app.doc.data().sheets[0].stock.name, "Shelves");
    assert_eq!(rig.app.doc.data().stock.name, "");
    assert!(
        rig.in_navigator("2 Shelves").is_some(),
        "{:?}",
        rig.navigator()
    );
    let said: Vec<_> = rig.labels.iter().map(|l| l.0.clone()).collect();
    assert!(said.iter().any(|t| t == "Sheet 2: Shelves"), "{said:?}");
}

/// The form is about the active sheet: its size is written to that sheet and to no other.
#[test]
fn the_size_in_the_inspector_is_that_of_the_active_sheet() {
    let mut rig = rig(2, 1.);
    rig.app.pick_sheet(rig.app.doc.data().sheets[0].id);
    rig.settle();
    let id = crate::fields::row::drawn_at(egui::Id::unique("w"));
    let w = rig.ctx.data(|d| d.get_temp::<(Rect, Option<Rect>)>(id));
    rig.click(w.expect("the width").0.center());
    for e in [
        egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text("320".into()),
        egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        },
    ] {
        rig.frame(vec![e]);
    }
    rig.settle();
    let d = rig.app.doc.data();
    assert_eq!((d.stock.w, d.sheets[0].stock.w), (200., 320.));
}

/// Two fields after each other in a step that keeps the selection: both go to the picked sheet, not to that of the selected part.
#[test]
fn two_fields_after_each_other_are_of_the_picked_sheet() {
    for step in [Step::Operations, Step::Export] {
        let mut rig = rig(2, 1.);
        let part = rig.app.doc.data().loops[0].id;
        rig.app.doc.set_selection([part].into_iter().collect());
        rig.settle();
        rig.app.ui.step = step;
        let ctx = rig.ctx.clone();
        rig.app.open_job_setup(&ctx);
        rig.settle();
        let second = rig.app.doc.data().sheets[0].id;
        rig.app.pick_sheet(second);
        rig.settle();
        let id = crate::fields::row::drawn_at(egui::Id::unique("w"));
        let w = rig.ctx.data(|d| d.get_temp::<(Rect, Option<Rect>)>(id));
        rig.click(w.expect("the width").0.center());
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        for size in ["320", "240"] {
            rig.frame(vec![key(egui::Key::A, egui::Modifiers::COMMAND)]);
            rig.frame(vec![egui::Event::Text(size.into())]);
            rig.frame(vec![key(egui::Key::Tab, egui::Modifiers::NONE)]);
            rig.settle();
        }
        let d = rig.app.doc.data();
        let size = |s: &patiocnc_core::model::Stock| (s.w, s.h);
        assert_eq!(size(&d.stock), (200., 100.), "{step:?}");
        assert_eq!(size(&d.sheets[0].stock), (320., 240.), "{step:?}");
        assert_eq!(rig.app.active_sheet(), second);
    }
}

fn press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

type Click = fn(&mut Rig, egui::Pos2);

impl Rig {
    /// The widths of the sheets.
    fn widths(&self) -> Vec<f64> {
        let all = sheets::all(self.app.doc.data());
        all.iter().map(|s| s.stock.w).collect()
    }

    /// Types `text` over the number of row `key`, and stays in the field.
    fn type_over(&mut self, key: impl std::hash::Hash + std::fmt::Debug, text: &str) {
        let id = crate::fields::row::drawn_at(egui::Id::unique(key));
        let at = self.ctx.data(|d| d.get_temp::<(Rect, Option<Rect>)>(id));
        self.click(at.expect("the row").0.center());
        self.frame(vec![press(egui::Key::A, egui::Modifiers::COMMAND)]);
        self.frame(vec![egui::Event::Text(text.into())]);
    }

    /// A click whose press and release come in one frame, as after a slow one.
    fn quick_click(&mut self, pos: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![button(true), button(false)]);
        self.settle();
    }
}

/// A number typed and not entered is for the sheet the form showed, wherever the click that ends the typing goes.
#[test]
fn a_typed_number_is_of_the_sheet_it_was_typed_for() {
    for click in [Rig::click as Click, Rig::quick_click] {
        for (row, size) in [
            ("w", [220., 100., 12.]),
            ("h", [200., 220., 12.]),
            ("t", [200., 100., 220.]),
        ] {
            for button in ["Sheet 2", "+ Sheet"] {
                let mut rig = rig(2, 1.);
                rig.app.edit(None, |d| {
                    d.stock.t = 12.;
                    d.sheets[0].stock.t = 12.;
                });
                rig.app.pick_sheet(Default::default());
                rig.settle();
                rig.type_over(row, "220");
                let to = rig.in_navigator(button).unwrap();
                click(&mut rig, to);
                let d = rig.app.doc.data();
                let sizes: Vec<_> = (sheets::all(d).iter())
                    .map(|s| [s.stock.w, s.stock.h, s.stock.t])
                    .collect();
                assert_eq!(sizes[0], size, "{row}, {button}");
                assert_eq!(sizes[1], [200., 100., 12.], "{row}, {button}");
                match button {
                    "Sheet 2" => assert_eq!(sizes.len(), 2),
                    // the new one is like the sheet with the number in it
                    _ => assert_eq!(sizes[2], size, "{row}"),
                }
                assert!(!rig.app.active_sheet().is_none(), "{row}, {button}");
            }
        }
        // the place of a clamp, when the other sheet has its own
        let mut rig = rig(2, 1.);
        let clamp = patiocnc_core::model::Clamp {
            x: 5.,
            y: 5.,
            w: 20.,
            h: 10.,
            height: 20.,
        };
        rig.app.edit(None, |d| {
            d.clamps = vec![clamp.clone()];
            d.sheets[0].clamps = Some(vec![clamp.clone()]);
        });
        rig.settle();
        crate::panels::show_clamp(&rig.ctx, 0);
        rig.settle();
        rig.settle();
        rig.type_over(("clamp", 0), "77");
        let to = rig.in_navigator("Sheet 2").unwrap();
        click(&mut rig, to);
        let d = rig.app.doc.data();
        let other = d.sheets[0].clamps.as_ref().unwrap();
        assert_eq!((d.clamps[0].x, other[0].x), (77., 5.));
    }
}

/// The buttons over the form: a copy has the number too, and that of a sheet that goes is not given to the one in its place.
#[test]
fn a_typed_number_is_taken_before_the_sheet_is_copied_or_removed() {
    // the last two icons of the heading
    for (x, widths) in [(1304., vec![220., 200., 220.]), (1332., vec![200.])] {
        let mut rig = rig(2, 1.);
        rig.type_over("w", "220");
        let y = rig
            .labels
            .iter()
            .find(|l| l.0 == "Sheet 1" && l.1.x > 1000.);
        let y = y.expect("the heading").1.y;
        rig.click(egui::pos2(x, y));
        assert_eq!(rig.widths(), widths);
    }
}

/// Undo and Redo change the sheets under the form. The number is a step of its own by then.
#[test]
fn a_typed_number_is_taken_before_an_undo_or_a_redo() {
    for click in [Rig::click as Click, Rig::quick_click] {
        let undo = |rig: &mut Rig, side: f32| {
            let r = rig.header().undo.unwrap();
            click(rig, r.center() + egui::vec2(side * r.width() / 4., 0.));
        };
        let ctx_of = |rig: &Rig| rig.ctx.clone();
        let mut rig = rig(1, 1.);
        rig.app.run_action(&ctx_of(&rig), A::AddSheet);
        rig.settle();
        rig.type_over("w", "220");
        undo(&mut rig, -1.);
        assert_eq!(
            rig.widths(),
            [200., 200.],
            "it is the number that is undone"
        );
        undo(&mut rig, 1.);
        assert_eq!(rig.widths(), [200., 220.]);
        // the first is removed, and with the number in the other it is not put back
        rig.app.pick_sheet(Default::default());
        rig.app.run_action(&ctx_of(&rig), A::RemoveSheet);
        rig.settle();
        rig.type_over("w", "230");
        undo(&mut rig, -1.);
        assert_eq!(rig.widths(), [220.]);
        undo(&mut rig, -1.);
        assert_eq!(rig.widths(), [200., 220.]);
        // there is nothing to redo after a number
        rig.type_over("w", "240");
        undo(&mut rig, 1.);
        assert_eq!(rig.widths(), [240., 220.]);
    }
}

/// What the click selects or opens is not what the number was typed for.
#[test]
fn a_typed_number_is_taken_before_another_thing_or_step_is_shown() {
    let place = |rig: &Rig, k: usize| {
        let l = &rig.app.doc.data().loops[k];
        patiocnc_core::shapes::bbox(l).unwrap()[0]
    };
    for click in [Rig::click as Click, Rig::quick_click] {
        let mut rig = rig(2, 1.);
        rig.app.pick_sheet(Default::default());
        rig.settle();
        rig.type_over("w", "220");
        let to = rig.in_navigator("Part 1").unwrap();
        click(&mut rig, to);
        assert_eq!(rig.widths(), [220., 200.]);
        let second = rig.app.doc.data().loops[1].id;
        assert!(
            rig.app.doc.selection().contains(&second),
            "and it is selected"
        );
        rig.type_over("shape_x", "47");
        let to = rig.in_navigator("Part 3").unwrap();
        click(&mut rig, to);
        assert_eq!([place(&rig, 1), place(&rig, 3)], [47., 100.]);
        rig.app.pick_sheet(Default::default());
        rig.settle();
        rig.type_over("w", "230");
        let tab = |l: &&(String, egui::Pos2)| l.0 == "Operations" && l.1.y < crate::csd::HEADER_H;
        let to = rig.labels.iter().find(tab).expect("the step").1;
        click(&mut rig, to);
        assert_eq!(rig.app.ui.step, Step::Operations);
        assert_eq!(rig.widths(), [230., 200.]);
    }
}

/// The centre of a circular array counts from the corner of the active sheet, in a window that is drawn after the drawing.
#[test]
fn a_typed_centre_counts_from_the_sheet_it_was_typed_for() {
    let mut rig = rig(2, 1.);
    let part = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([part].into_iter().collect());
    rig.app.tools.array.circular = true;
    rig.app.open_tool_window(crate::app::ToolWin::Array);
    rig.settle();
    let x = rig.label("Centre X").unwrap() + egui::vec2(90., 0.);
    rig.click(x);
    rig.frame(vec![press(egui::Key::A, egui::Modifiers::COMMAND)]);
    rig.frame(vec![egui::Event::Text("33".into())]);
    // on the label of the second sheet, beside the window
    let size = |l: &&(String, egui::Pos2)| l.0 == "12 mm Light wood" && l.1.x > 700.;
    let at = rig.labels.iter().find(size).expect("the label").1;
    let mut centre = vec![];
    for pressed in [true, false] {
        rig.frame(vec![egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]);
        centre.push(rig.app.tools.array.cx);
    }
    // it is stored while the press still waits
    assert_eq!(centre[1], 33.);
    assert!(rig.app.active_sheet().is_none());
    rig.settle();
    assert!(!rig.app.active_sheet().is_none());
    assert_eq!(
        rig.app.tools.array.cx, 350.,
        "the middle of the other sheet"
    );
}

/// A place that takes the part to another sheet is typed to the end from the zero it was begun at: Y after X counts from the same corner.
#[test]
fn x_and_y_are_typed_from_one_zero() {
    let mut rig = rig(2, 1.);
    rig.app.edit(None, |d| {
        d.sheets[0].stock.h = 300.;
        d.stock.zr = "c".into();
        d.sheets[0].stock.zr = d.stock.zr.clone();
    });
    let part = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([part].into_iter().collect());
    rig.settle();
    let (first, second) = (rig.app.active_sheet(), rig.app.doc.data().sheets[0].id);
    let place = |rig: &Rig| patiocnc_core::shapes::bbox(&rig.app.doc.data().loops[0]).unwrap();
    let y = place(&rig)[1];
    rig.type_over("shape_x", "200");
    rig.frame(vec![press(egui::Key::Tab, egui::Modifiers::NONE)]);
    rig.settle();
    assert!(place(&rig)[0] > 250., "{:?}", place(&rig));
    assert_eq!(rig.app.active_sheet(), first, "while Y is typed");
    rig.escape();
    assert_eq!(place(&rig)[1], y, "Esc changes nothing");
    rig.settle();
    assert_eq!(rig.app.active_sheet(), second);
}

/// At the largest text every name stays in the navigator.
#[test]
fn large_text_stays_in_the_navigator() {
    let rig = rig(5, 1.5);
    let there = rig.navigator();
    assert!(there.iter().any(|(t, _)| t == "Sheet 1"), "{there:?}");
    for (text, at) in there {
        assert!(at.x > 0. && at.x < crate::LEFT_W * 1.5, "{text} at {at:?}");
    }
}

mod nesting;
mod picked;
mod size;
mod typed;
