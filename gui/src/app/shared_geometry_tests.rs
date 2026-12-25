use super::*;
use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
use patiocnc_core::ids::OperationId;
struct Rig {
    app: App,
    ctx: egui::Context,
    t: f64,
    text: Vec<(String, Pos2)>,
}
impl Rig {
    fn new() -> Self {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        app.edit(None, |d| d.loops.truncate(1));
        let first = app.doc.data().loops[0].id;
        app.doc.set_selection([first].into_iter().collect());
        app.ui.show_left = true;
        app.ui.show_right = true;
        app.ui.step = Step::Operations;
        app.doc.set_active_op(OperationId::from_wire(2));
        app.regenerate();
        let mut r = Self {
            app,
            ctx: egui::Context::default(),
            t: 0.0,
            text: vec![],
        };
        r.settle();
        r
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.t += 0.1;
        self.text.clear();
        let out = crate::headless::run_ui(
            &self.ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
                time: Some(self.t),
                events,
                ..Default::default()
            },
            |ui| self.app.ui_frame(ui),
        );
        for s in out.shapes {
            if let egui::Shape::Text(t) = s.shape {
                self.text
                    .push((t.galley.text().to_string(), t.pos + t.galley.size() / 2.0));
            }
        }
    }
    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }
    fn click(&mut self, text: &str) {
        let p = self
            .text
            .iter()
            .find(|(s, _)| s == text)
            .unwrap_or_else(|| {
                panic!(
                    "missing UI text {text}: {:?}",
                    self.text.iter().map(|(s, _)| s).collect::<Vec<_>>()
                )
            })
            .1;
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        self.frame(vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        self.settle();
    }
}
#[test]
fn edit_shapes_menu_reuses_one_outline_and_undo_redo_restore_its_links() {
    let mut r = Rig::new();
    r.click("Edit shapes…");
    r.click("Add selected shapes");
    assert_eq!(r.app.doc.data().loops.len(), 1);
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap())
    );
    assert!(
        r.text.iter().any(|(s, _)| s == "1,2"),
        "the badge shows both operations"
    );
    assert!(r.text.iter().any(|(s, _)| s.contains("shared shape")));
    r.app.do_undo();
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1].map(|n| OperationId::from_wire(n).unwrap())
    );
    r.app.do_redo();
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap())
    );
    r.settle();
    r.click("Edit shapes…");
    r.click("Remove selected shapes");
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1].map(|n| OperationId::from_wire(n).unwrap())
    );
    r.app.do_undo();
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap())
    );
    r.app.regenerate();
    assert!(r
        .app
        .tp
        .state
        .output
        .as_ref()
        .unwrap()
        .moves
        .iter()
        .any(|m| m.cut && m.op == 1));
}
#[test]
fn duplicate_delete_and_drawing_undo_preserve_shared_references() {
    let mut r = Rig::new();
    r.app.edit(None, |d| {
        d.loops[0].add_operation(OperationId::from_wire(2).unwrap())
    });
    r.app.duplicate_selection();
    assert_eq!(r.app.doc.data().loops.len(), 2);
    assert!(r
        .app
        .doc
        .data()
        .loops
        .iter()
        .all(|l| l.ops == [1, 2].map(|n| OperationId::from_wire(n).unwrap())));
    r.app.do_undo();
    assert_eq!(r.app.doc.data().loops.len(), 1);
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap())
    );
    let first = r.app.doc.data().loops[0].id;
    r.app.doc.set_selection([first].into_iter().collect());
    r.app.delete_selection();
    assert!(r.app.doc.data().loops.is_empty());
    assert_eq!(r.app.doc.data().ops.len(), 2);
    r.app.do_undo();
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap())
    );
    r.app.edit(None, |d| {
        shapes::remove_operation(d, OperationId::from_wire(1).unwrap())
    });
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [2].map(|n| OperationId::from_wire(n).unwrap())
    );
    r.app.do_undo();
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap())
    );
}

#[test]
fn creating_a_third_operation_reuses_the_outline_before_new_timings_are_ready() {
    let mut r = Rig::new();
    r.app.edit(None, |d| {
        d.loops[0].add_operation(OperationId::from_wire(2).unwrap())
    });
    r.app.regenerate();
    r.settle();
    r.click("+ Add operation");
    r.click("Profile");
    assert_eq!(r.app.doc.data().ops.len(), 3);
    assert_eq!(r.app.doc.data().loops.len(), 1);
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1, 2, 3].map(|n| OperationId::from_wire(n).unwrap())
    );
    r.app.do_undo();
    assert_eq!(r.app.doc.data().ops.len(), 2);
    assert_eq!(
        r.app.doc.data().loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap())
    );
}

/// A placed group in the selection stands for every shape in it, in the menu as in the operation.
#[test]
fn edit_shapes_menu_adds_and_removes_a_whole_group() {
    let mut r = Rig::new();
    let shape = r.app.doc.data().loops[0].id;
    let inst = (r.app)
        .edit(None, |d| {
            patiocnc_core::parts::make_part(d, &[shape].into_iter().collect(), "Group")
        })
        .expect("a group");
    r.app.doc.set_selection([inst].into_iter().collect());
    r.settle();
    let ops = |r: &Rig| r.app.doc.data().parts[0].loops[0].ops.len();
    r.click("Edit shapes…");
    r.click("Add selected shapes");
    assert_eq!(ops(&r), 2);
    r.click("Edit shapes…");
    r.click("Remove selected shapes");
    assert_eq!(ops(&r), 1);
}
