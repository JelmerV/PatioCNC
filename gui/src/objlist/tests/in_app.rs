//! The two lists in the left panel of the app: what a click or a drag there does to the project.
use super::super::*;
use crate::app::{App, Step};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::toolpath::generate;
use patiocnc_core::{commands, shapes};

/// Five squares in a pocket operation, the first two on a layer of their own.
fn app() -> App {
    let mut a = App::new(None);
    a.ui.step = Step::Design;
    a.edit(None, |d| {
        d.ops.clear();
        d.loops = (0..5)
            .map(|k| {
                let x = 10.0 + 20.0 * k as f64;
                shapes::new_rect([x, 10.0], [x + 10.0, 20.0], 0.0, None)
            })
            .collect();
        patiocnc_core::ids::normalize(d);
        let other = d.add_layer("Other");
        d.loops[0].lay = Some(other);
        d.loops[1].lay = Some(other);
        d.active_layer = LayerId::FIRST;
        let all = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(d, &all, OpKind::Pocket);
    });
    a
}

fn program(d: &ProjectData) -> String {
    generate(d, patiocnc_core::model::Units::Metric)
        .map_or_else(|e| format!("refused: {e}"), |o| o.gcode().to_string())
}

struct Panel {
    ctx: egui::Context,
    a: App,
    t: f64,
}

impl Panel {
    fn new(a: App) -> Self {
        let ctx = egui::Context::default();
        crate::panels::show_objects(&ctx, a.ui.step);
        let mut p = Self { ctx, a, t: 0.0 };
        p.text();
        p
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, Pos2)> {
        self.t += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 1000.0))),
            time: Some(self.t),
            events,
            ..Default::default()
        };
        let a = &mut self.a;
        let out = crate::headless::run_ui(&self.ctx, input, |ui| {
            // Esc goes to a panel, the drawing and the lists as in the window
            if a.ui.overlay().is_some() || !crate::canvas::claims_escape(a) {
                a.ui.dismiss_panel(ui.ctx());
            }
            crate::canvas::handle_keys(ui.ctx(), a);
            egui::CentralPanel::default().show(ui, |ui| crate::panels::left_panel(ui, a));
        });
        let text = out.shapes.into_iter().filter_map(|s| match s.shape {
            egui::Shape::Text(t) => {
                let middle = Vec2::new(10.0, t.galley.size().y / 2.0);
                Some((t.galley.text().to_string(), t.pos + middle))
            }
            _ => None,
        });
        text.collect()
    }

    fn text(&mut self) -> Vec<(String, Pos2)> {
        self.frame(vec![]);
        self.frame(vec![])
    }

    /// The rows of the objects, top to bottom.
    fn rows(&mut self) -> Vec<(String, Pos2)> {
        let mut text = self.text();
        text.retain(|(s, _)| s.starts_with("Rectangle") || s.starts_with("Group"));
        text.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        text
    }

    fn at(&mut self, starts: &str) -> Pos2 {
        let text = self.text();
        let found = text.iter().find(|(s, _)| s.starts_with(starts));
        found.unwrap_or_else(|| panic!("{starts} in {text:?}")).1
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.frame(vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]);
    }

    fn click(&mut self, pos: Pos2) {
        self.t += 1.0;
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.button(pos, true);
        self.button(pos, false);
    }

    fn escape(&mut self) {
        self.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
    }

    /// Opens or closes the group whose row starts at `row`, on the drawing itself.
    fn toggle(&mut self, row: Pos2) {
        self.click(Pos2::new(8.0 + 11.0, row.y));
    }

    fn select(&mut self, ids: &[ObjectId]) {
        self.a.doc.set_selection(ids.iter().copied().collect());
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.t += 1.0;
        self.frame(vec![egui::Event::PointerMoved(from)]);
        self.button(from, true);
        self.frame(vec![egui::Event::PointerMoved(from + Vec2::new(9.0, 3.0))]);
        self.frame(vec![egui::Event::PointerMoved(to)]);
        self.button(to, false);
    }

    fn group(&mut self, shapes: &[usize]) -> ObjectId {
        let ids = |k: &usize| self.a.doc.data().loops[*k].id;
        let sel = shapes.iter().map(ids).collect();
        let r = commands::groups::group(&mut self.a.doc, &sel).unwrap();
        *r.value.selection.first().unwrap()
    }
}

#[test]
fn drags_in_the_list_regroup_in_one_step_and_keep_the_program() {
    let mut p = Panel::new(app());
    let group = p.group(&[0, 1]);
    let start = p.a.doc.data().clone();
    let want = program(&start);
    let steps = p.a.doc.history().undo_len();
    let (square, target) = (p.at("Rectangle 1"), p.at("Group"));
    p.drag(square, target);
    let d = p.a.doc.data();
    assert_eq!((d.loops.len(), d.parts[0].loops.len()), (2, 3));
    assert_eq!(program(d), want);
    assert_eq!(p.a.doc.history().undo_len(), steps + 1);
    // out again: open the group and drop its last shape below the list
    p.click(Pos2::new(8.0 + 11.0, target.y));
    let rows = p.rows();
    assert_eq!(rows.len(), 6, "{rows:?}");
    p.drag(rows[3].1, rows[5].1 + Vec2::new(0.0, ROW_H));
    let d = p.a.doc.data();
    assert_eq!((d.loops.len(), d.parts[0].loops.len()), (3, 2));
    assert_eq!(program(d), want);
    p.a.do_undo();
    p.a.do_undo();
    assert_eq!(p.a.doc.data(), &start);
    assert_eq!(p.a.doc.data().instances[0].id, group);
}

#[test]
fn a_drop_on_a_layer_says_what_moves_in_linked_copies_and_why_nothing_does() {
    let mut p = Panel::new(app());
    let group = p.group(&[2, 3]);
    let sel = [group].into();
    commands::groups::duplicate_linked(&mut p.a.doc, &sel, [0.0, 40.0]).unwrap();
    let (row, layer) = (p.at("Group"), p.at("Other"));
    p.drag(row, layer);
    let d = p.a.doc.data();
    let other = d.loops[0].lay;
    assert!(d.parts[0].loops.iter().all(|l| l.lay == other));
    let said = p.a.ui.error.clone().unwrap_or_default();
    assert!(said.contains("every linked copy"), "{said}");
    // a locked layer takes nothing
    p.a.edit(None, |d| d.layers[0].locked = true);
    let before = p.a.doc.data().clone();
    let (row, layer) = (p.at("Group"), p.at("Layer 1"));
    p.drag(row, layer);
    assert_eq!(p.a.doc.data(), &before);
    let said = p.a.ui.error.clone().unwrap_or_default();
    assert!(said.contains("hidden or locked"), "{said}");
}

/// Click a layer and add an operation: it cuts the loose shapes and those in groups.
#[test]
fn what_a_click_on_a_layer_selects_takes_an_operation() {
    let mut p = Panel::new(app());
    p.group(&[1, 2]);
    let layer = p.at("Other");
    p.click(layer);
    let sel = p.a.doc.selection().clone();
    assert_eq!(sel.len(), 2);
    p.a.edit(None, |d| {
        shapes::add_operation(d, &sel, OpKind::Outside);
    });
    let d = p.a.doc.data();
    let id = d.ops[1].id;
    let cut = patiocnc_core::expand::cutting(d);
    let by = cut.loops.iter().filter(|l| l.uses_operation(id));
    assert_eq!(by.count(), 2);
}

/// Any drags of rows onto rows: nothing is lost, the program stays, and undo brings the first project back.
#[test]
fn any_drags_in_the_list_lose_nothing() {
    let mut done = 0;
    for seed in 1..=12u64 {
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut below = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 33) as usize % n.max(1)
        };
        let mut p = Panel::new(app());
        let steps = p.a.doc.history().undo_len();
        let first = p.a.doc.data().clone();
        let want = program(&first);
        p.group(&[0, 1]);
        p.group(&[0, 1]);
        for turn in 0..12 {
            let rows = p.rows();
            let (from, to) = (below(rows.len()), below(rows.len() + 1));
            let below_all = rows[rows.len() - 1].1 + Vec2::new(0.0, ROW_H);
            let had = p.a.doc.history().undo_len();
            if below(4) == 0 {
                // open or close: the arrow is left of the name
                let mut keys = Open::default();
                let index = ObjectIndex::new(p.a.doc.data());
                let all = index.rows.iter().filter(|r| r.group.is_some());
                let paths = all.filter_map(|r| index.path(r.shapes[0]));
                keys.set = paths.flatten().filter(|_| below(2) == 0).collect();
                keys.ver = 1000 + (seed * 100) + turn;
                p.ctx.data_mut(|x| x.insert_temp(open_id(), keys));
                continue;
            }
            p.drag(rows[from].1, rows.get(to).map_or(below_all, |r| r.1));
            let d = p.a.doc.data();
            done += usize::from(p.a.doc.history().undo_len() != had);
            assert!(p.a.doc.history().undo_len() <= had + 1);
            let cut = patiocnc_core::expand::cutting(d);
            assert_eq!(cut.loops.len(), 5, "seed {seed} turn {turn}");
            assert!(program(d) == want, "seed {seed} turn {turn}");
        }
        while p.a.doc.history().undo_len() > steps {
            p.a.do_undo();
            assert!(program(p.a.doc.data()) == want, "seed {seed}: undo");
        }
        assert_eq!(p.a.doc.data().loops, first.loops);
    }
    assert!(done > 25, "{done}");
}

/// A group in a group and the shape beside it, both selected in the list, go out of the outer group together, as they are.
#[test]
fn a_group_in_a_group_and_its_neighbour_are_dragged_out_together() {
    for from in [1, 2] {
        let mut p = Panel::new(app());
        let ids: Vec<ObjectId> = p.a.doc.data().loops.iter().map(|l| l.id).collect();
        let inner = p.group(&[0, 1]);
        p.select(&[inner, ids[2], ids[3]]);
        p.a.group_selection();
        let want = program(p.a.doc.data());
        let steps = p.a.doc.history().undo_len();
        let outer = p.rows()[0].1;
        p.toggle(outer);
        let rows = p.rows();
        assert_eq!(rows.len(), 5, "{rows:?}");
        // what clicks on both rows select
        p.select(&ids[..3]);
        p.drag(rows[from].1, rows[4].1);
        let d = p.a.doc.data();
        assert_eq!(p.a.ui.error, None);
        assert_eq!(p.a.doc.history().undo_len(), steps + 1);
        assert_eq!((d.loops.len(), d.instances.len()), (2, 2));
        assert!(d.instances.iter().any(|i| i.id == inner));
        assert_eq!(program(d), want);
    }
}

/// A drag of one of several selected rows takes all of them along, those of a group its shapes only when they are what is dragged.
#[test]
fn a_drag_takes_all_the_selected_rows_along() {
    let mut p = Panel::new(app());
    let ids: Vec<ObjectId> = p.a.doc.data().loops.iter().map(|l| l.id).collect();
    p.group(&[0, 1]);
    let want = program(p.a.doc.data());
    p.select(&ids[2..4]);
    let rows = p.rows();
    let group = p.at("Group");
    let square = rows.iter().find(|r| r.0.starts_with("Rectangle")).unwrap();
    p.drag(square.1, group);
    let d = p.a.doc.data();
    assert_eq!((d.loops.len(), d.parts[0].loops.len()), (1, 4));
    assert_eq!(program(d), want);
    // two of the four again
    let group = p.at("Group");
    p.toggle(group);
    let rows = p.rows();
    p.select(&ids[..2]);
    p.drag(rows[1].1, rows[rows.len() - 1].1 + Vec2::new(0.0, ROW_H));
    let d = p.a.doc.data();
    assert_eq!((d.loops.len(), d.parts[0].loops.len()), (3, 2));
    assert_eq!(program(d), want);
}

/// Esc ends the drag in the list; the group that is open stays open for the next one.
#[test]
fn esc_ends_a_drag_in_the_list_and_nothing_else() {
    let mut p = Panel::new(app());
    let inner = p.group(&[0, 1]);
    let third = p.a.doc.data().loops[0].id;
    p.select(&[inner, third]);
    p.a.group_selection();
    let outer = p.a.selected_instance().unwrap();
    p.a.enter_part_edit(outer);
    let before = p.a.doc.data().clone();
    let (from, to) = (p.at("Rectangle"), p.at("Group"));
    p.t += 1.0;
    p.frame(vec![egui::Event::PointerMoved(from)]);
    p.button(from, true);
    p.frame(vec![egui::Event::PointerMoved(from + Vec2::new(9.0, 3.0))]);
    p.frame(vec![egui::Event::PointerMoved(to)]);
    assert!(dragging(&p.ctx));
    p.escape();
    assert!(!dragging(&p.ctx));
    p.button(to, false);
    assert!(p.a.part_editing());
    assert_eq!(p.a.doc.data(), &before);
    p.escape();
    assert!(!p.a.part_editing());
}

/// The lock, the scissors and the eye of a group: each does its own thing, and only what is hidden leaves the selection.
#[test]
fn the_switches_of_a_row_lock_leave_out_and_hide() {
    let mut p = Panel::new(app());
    let group = p.group(&[0, 1]);
    let row = p.at("Group");
    let first = p.a.doc.data().clone();
    let mut seen = std::collections::BTreeSet::new();
    for x in (180..356).step_by(5) {
        p.select(&[group]);
        p.click(Pos2::new(x as f32, row.y));
        let i = &p.a.doc.data().instances[0];
        let now = (i.lock, i.skip, i.hide);
        if now == (false, false, false) {
            continue;
        }
        seen.insert(now);
        assert_eq!(p.a.doc.selection().is_empty(), i.hide, "{now:?}");
        // the same switch again takes it back
        let at = p.at("Group");
        p.click(Pos2::new(x as f32, at.y));
        assert_eq!(p.a.doc.data().instances, first.instances, "{now:?}");
    }
    let each = [
        (false, false, true),
        (false, true, false),
        (true, false, false),
    ];
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), each);
}

/// The tips of the switches say when they are for every linked copy, and so does what is said of the operations.
#[test]
fn a_switch_in_a_linked_group_says_that_it_is_for_every_copy() {
    for linked in [false, true] {
        let mut p = Panel::new(app());
        let group = p.group(&[0, 1]);
        if linked {
            let sel = [group].into();
            commands::groups::duplicate_linked(&mut p.a.doc, &sel, [0.0, 40.0]).unwrap();
        }
        let top = p.at("Group");
        p.toggle(top);
        let row = p.rows()[1].1;
        let mut tips = |y: f32| -> Vec<String> {
            let mut out = vec![];
            for x in (180..356).step_by(8) {
                p.frame(vec![egui::Event::PointerMoved(Pos2::new(x as f32, y))]);
                p.t += 2.0;
                p.frame(vec![]);
                out.extend(p.text().into_iter().map(|t| t.0));
            }
            out.retain(|t| t.starts_with("Lock this") || t.starts_with("Hide this"));
            out.sort();
            out.dedup();
            out
        };
        let (own, inside) = (tips(top.y), tips(row.y));
        let every = |t: &String| t.contains("in every linked copy");
        assert_eq!((own.len(), inside.len()), (2, 2), "{own:?} {inside:?}");
        assert!(!own.iter().any(every), "one placed group alone: {own:?}");
        assert_eq!(
            inside.iter().filter(|t| every(t)).count(),
            if linked { 2 } else { 0 }
        );
        // a shape of the group picked in Operations
        let d = p.a.doc.data();
        let sel = [d.parts[0].loops[0].id].into();
        let mut said = vec![];
        let ctx = egui::Context::default();
        let out = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
            crate::usedby::row(ui, d, &sel);
        });
        said.extend(out.shapes.into_iter().filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        }));
        assert_eq!(
            said.iter().any(|t| t.contains("every linked copy")),
            linked,
            "{said:?}"
        );
    }
}
