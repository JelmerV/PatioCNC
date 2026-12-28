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
