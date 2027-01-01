use super::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};

mod preview;

struct List {
    app: App,
    ctx: egui::Context,
    time: f64,
    size: egui::Vec2,
}

impl List {
    fn new() -> Self {
        let mut file = patiocnc_core::load_project(include_str!(
            "../../../../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap();
        let d = &mut file.data;
        for i in 2..10 {
            let mut op = d.ops[i % 2].clone();
            op.id = d.new_operation_id();
            d.ops.push(op);
        }
        d.act = None;
        let mut app = App::new(None);
        app.doc.replace(file, String::new());
        app.ui.step = Step::Operations;
        app.ui.show_left = true;
        app.ui.show_right = true;
        let mut list = Self {
            app,
            ctx: crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE),
            time: 0.,
            size: egui::vec2(1354., 640.),
        };
        list.settle();
        list
    }
    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        self.time += 0.1;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events: std::iter::once(Event::ModifiersChanged(modifiers))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        crate::csd::tab_hook(&self.ctx, &mut input);
        let _ = crate::headless::run_ui(&self.ctx, input, |ui| {
            self.app.ui_frame(ui);
            crate::csd::focus_ring(&self.ctx);
        });
    }
    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![], Modifiers::NONE);
        }
    }
    fn rows(&self) -> (Vec<(OperationId, Rect)>, Rect) {
        self.ctx
            .data(|d| d.get_temp(egui::Id::unique("test_op_rows")))
            .unwrap()
    }
    fn click(&mut self, index: usize, modifiers: Modifiers) {
        self.click_at(self.rows().0[index].1.center(), modifiers);
    }
    fn click_at(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.frame(vec![Event::PointerMoved(pos)], modifiers);
        for pressed in [true, false] {
            self.frame(
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                }],
                modifiers,
            );
        }
        self.settle();
    }
}

#[test]
fn ten_operation_job_keeps_nine_whole_rows_visible_with_the_inspector_open() {
    let mut list = List::new();
    list.click(1, Modifiers::NONE);
    assert_eq!(list.app.doc.data().act, Some(list.app.doc.data().ops[1].id));
    assert!(list.app.ui.panel_visible(crate::frame::Side::Right));
    let (rows, clip) = list.rows();
    assert_eq!(rows.len(), 10);
    let depth = crate::fields::row::drawn_at(egui::Id::unique(
        patiocnc_core::opkind::Setting::Depth.name(),
    ));
    let (field, _) = list
        .ctx
        .data(|d| d.get_temp::<(Rect, Option<Rect>)>(depth))
        .expect("Depth field");
    assert!(
        field.left() >= list.size.x - crate::RIGHT_W && field.bottom() < clip.bottom(),
        "{field:?}"
    );
    assert!(
        rows.iter().filter(|(_, r)| clip.contains_rect(*r)).count() >= 9,
        "{clip:?} {rows:?}"
    );
    list.click(2, Modifiers::CTRL);
    assert_eq!(list.app.ui.op_sel.len(), 2);
    list.click(1, Modifiers::SHIFT);
    assert_eq!(list.app.doc.data().act, Some(list.app.doc.data().ops[2].id));
    list.click(2, Modifiers::NONE);
    assert_eq!(list.app.doc.data().act, None);
    assert!(list.app.ui.op_sel.is_empty());
}

#[test]
fn alt_arrows_wait_for_enter_when_focus_moves_to_another_operation() {
    let mut list = List::new();
    list.click(1, Modifiers::NONE);
    let ids: Vec<_> = list.app.doc.data().ops.iter().map(|o| o.id).collect();
    let row = list
        .ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::unique(("test_op_row", ids[2]))))
        .unwrap();
    list.ctx.memory_mut(|m| m.request_focus(row));
    list.settle();
    let history = list.app.doc.history().undo_len();
    for key in [Key::ArrowDown, Key::ArrowUp] {
        list.key(key, Modifiers::ALT);
        assert_eq!(list.app.doc.data().act, Some(ids[1]));
        assert_eq!(list.app.doc.history().undo_len(), history);
        list.key(Key::Tab, Modifiers::NONE); // the row's eye
    }
    list.key(Key::Tab, Modifiers::SHIFT);
    list.key(Key::Tab, Modifiers::SHIFT);
    assert_eq!(list.focus().id, row);
    list.key(Key::Enter, Modifiers::NONE);
    assert_eq!(list.app.doc.data().act, Some(ids[2]));
    list.key(Key::ArrowDown, Modifiers::ALT);
    assert_eq!(list.app.doc.data().ops[3].id, ids[2]);
}

#[test]
fn alt_up_reorders_the_active_operation_and_undo_restores_the_job_order() {
    let mut list = List::new();
    let before: Vec<_> = list.app.doc.data().ops.iter().map(|o| o.id).collect();
    list.click(1, Modifiers::NONE);
    list.frame(
        vec![Event::Key {
            key: Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        }],
        Modifiers::ALT,
    );
    list.settle();
    assert_eq!(list.app.doc.data().ops[0].id, before[1]);
    assert_eq!(list.app.doc.data().act, Some(before[1]));
    list.app.do_undo();
    assert_eq!(
        list.app
            .doc
            .data()
            .ops
            .iter()
            .map(|o| o.id)
            .collect::<Vec<_>>(),
        before
    );
}

#[test]
fn the_eye_changes_only_preview_visibility() {
    let mut list = List::new();
    let (id, rect) = list.rows().0[0];
    let pos = egui::pos2(
        rect.right() - crate::theme::button::MEDIUM / 2.,
        rect.center().y,
    );
    list.frame(vec![Event::PointerMoved(pos)], Modifiers::NONE);
    for pressed in [true, false] {
        list.frame(
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
            Modifiers::NONE,
        );
    }
    list.settle();
    assert!(list.app.doc.data().hidden_ops.contains(&id));
    assert!(list.app.doc.data().act.is_none());
    assert!(!list.app.doc.dirty());
}

#[test]
fn palette_creation_exits_multi_edit() {
    let mut list = List::new();
    list.click(0, Modifiers::NONE);
    list.click(1, Modifiers::CTRL);
    assert_eq!(list.app.ui.op_sel.len(), 2);
    list.app.run_action(&list.ctx, ActionId::AddProfile);
    list.settle();
    let d = list.app.doc.data();
    assert_eq!(d.ops.len(), 11);
    assert_eq!(d.act, Some(d.ops[10].id));
    assert!(list.app.ui.op_sel.is_empty());
}

#[test]
fn switching_rows_ends_manual_tabs() {
    let mut list = List::new();
    list.click(1, Modifiers::NONE);
    list.app.edit(None, |d| {
        d.ops[1].p.tabs = true;
        d.ops[1].p.tab_pts = Some(Vec::new());
    });
    list.app.canvas.tab_edit = list.app.doc.data().act;
    list.settle();
    assert!(list.app.canvas.tab_edit.is_some());
    list.click(2, Modifiers::NONE);
    assert_eq!(list.app.canvas.tab_edit, None);
}

fn press(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// From any place on the row: its left edge, its name, its depth and its eye.
#[test]
fn an_operation_is_dragged_by_its_whole_row_and_a_click_still_selects_it() {
    let mut list = List::new();
    for x in [0.04, 0.3, 0.7, 0.96] {
        let ids: Vec<_> = list.app.doc.data().ops.iter().map(|o| o.id).collect();
        let (steps, chosen) = (list.app.doc.history().undo_len(), list.app.doc.data().act);
        let rows = list.rows().0;
        let from = rows[1].1.lerp_inside(egui::vec2(x, 0.5));
        let to = rows[3].1.center_bottom() - egui::vec2(0., 4.);
        list.frame(vec![Event::PointerMoved(from)], Modifiers::NONE);
        list.frame(vec![press(from, true)], Modifiers::NONE);
        list.frame(vec![Event::PointerMoved(to)], Modifiers::NONE);
        assert!(crate::opdrag::active(&list.ctx), "from {x}");
        list.frame(vec![press(to, false)], Modifiers::NONE);
        list.settle();
        let now: Vec<_> = list.app.doc.data().ops.iter().map(|o| o.id).collect();
        assert_eq!(now[..4], [ids[0], ids[2], ids[3], ids[1]], "from {x}");
        assert_eq!(list.app.doc.history().undo_len(), steps + 1);
        assert_eq!(list.app.doc.data().act, chosen, "a drag selects nothing");
        assert!(list.app.doc.data().hidden_ops.is_empty());
    }
    // a hand that shakes a little still clicks
    let (id, row) = list.rows().0[1];
    let steps = list.app.doc.history().undo_len();
    list.frame(vec![Event::PointerMoved(row.center())], Modifiers::NONE);
    list.frame(vec![press(row.center(), true)], Modifiers::NONE);
    let near = row.center() + egui::vec2(2., 1.);
    list.frame(vec![Event::PointerMoved(near)], Modifiers::NONE);
    list.frame(vec![press(near, false)], Modifiers::NONE);
    list.settle();
    assert_eq!(list.app.doc.data().act, Some(id));
    assert_eq!(list.app.doc.history().undo_len(), steps);
}

#[test]
fn dropping_outside_the_list_never_changes_machine_order() {
    let mut list = List::new();
    let (rows, clip) = list.rows();
    let from = rows[1].1.left_center() + egui::vec2(crate::theme::button::SMALL / 2., 0.);
    let before = list.app.doc.data().clone();
    let steps = list.app.doc.history().undo_len();
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for to in [
        egui::pos2(from.x, 80.),
        clip.center_bottom() + egui::vec2(0., 8.),
        clip.left_center() - egui::vec2(5., 0.),
        clip.right_center() + egui::vec2(5., 0.),
    ] {
        list.frame(vec![Event::PointerMoved(from)], Modifiers::NONE);
        list.frame(vec![button(from, true)], Modifiers::NONE);
        list.frame(vec![Event::PointerMoved(to)], Modifiers::NONE);
        assert!(crate::opdrag::active(&list.ctx));
        list.frame(vec![button(to, false)], Modifiers::NONE);
        list.settle();
        assert!(!crate::opdrag::active(&list.ctx));
        assert_eq!(*list.app.doc.data(), before);
        assert_eq!(list.app.doc.history().undo_len(), steps);
        assert!(!list.app.doc.dirty());
    }
}

#[test]
fn escape_cancels_a_drag_before_release_without_changing_the_job() {
    let mut list = List::new();
    list.click(1, Modifiers::NONE);
    let before = list.app.doc.data().clone();
    let steps = list.app.doc.history().undo_len();
    let rows = list.rows().0;
    let from = rows[1].1.left_center() + egui::vec2(crate::theme::button::SMALL / 2., 0.);
    let to = rows[4].1.center();
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    list.frame(vec![Event::PointerMoved(from)], Modifiers::NONE);
    list.frame(vec![button(from, true)], Modifiers::NONE);
    list.frame(vec![Event::PointerMoved(to)], Modifiers::NONE);
    assert!(crate::opdrag::active(&list.ctx));
    list.frame(
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    assert!(!crate::opdrag::active(&list.ctx));
    list.frame(vec![button(to, false)], Modifiers::NONE);
    list.settle();
    assert_eq!(*list.app.doc.data(), before);
    assert_eq!(list.app.doc.history().undo_len(), steps);
}

#[test]
fn keyboard_menu_duplicates_and_deletes_the_operation_without_deleting_geometry() {
    let mut list = List::new();
    list.click(1, Modifiers::NONE);
    let shapes = list.app.doc.data().loops.clone();
    let enter = |list: &mut List, target: &'static str| {
        let id = list
            .ctx
            .data(|d| d.get_temp::<egui::Id>(egui::Id::unique(target)))
            .unwrap();
        list.ctx.memory_mut(|m| m.request_focus(id));
        for pressed in [true, false] {
            list.frame(
                vec![Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                Modifiers::NONE,
            );
        }
        list.settle();
    };
    enter(&mut list, "test_operation_menu");
    enter(&mut list, "test_operation_duplicate");
    assert_eq!(list.app.doc.data().ops.len(), 11);
    enter(&mut list, "test_operation_menu");
    enter(&mut list, "test_operation_delete");
    assert_eq!(list.app.doc.data().ops.len(), 10);
    assert_eq!(list.app.doc.data().loops, shapes);
}

#[test]
fn alt_up_still_reorders_after_a_button_takes_focus() {
    let mut list = List::new();
    let before: Vec<_> = list.app.doc.data().ops.iter().map(|o| o.id).collect();
    list.click(1, Modifiers::NONE);
    // a clicked section heading or the row's menu button keeps keyboard focus; only text fields should keep Alt+arrows
    let menu = list
        .ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::unique("test_operation_menu")))
        .unwrap();
    list.ctx.memory_mut(|m| m.request_focus(menu));
    list.frame(vec![], Modifiers::NONE);
    assert!(list.ctx.memory(|m| m.focused().is_some()));
    list.frame(
        vec![Event::Key {
            key: Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        }],
        Modifiers::ALT,
    );
    list.settle();
    assert_eq!(list.app.doc.data().ops[0].id, before[1]);
}

#[test]
fn deleting_another_row_keeps_the_active_member_of_a_multi_selection() {
    let mut list = List::new();
    let ids: Vec<_> = list.app.doc.data().ops.iter().map(|o| o.id).collect();
    list.app.ui.op_sel = [ids[1], ids[3]].into_iter().collect();
    list.app.doc.set_active_op(Some(ids[3]));
    let ctx = list.ctx.clone();
    list.app.operation_intent(
        &ctx,
        ids[7],
        patiocnc_core::commands::panel::Intent::RemoveOperation(ids[7]),
    );
    assert!(list.app.doc.data().ops.iter().all(|o| o.id != ids[7]));
    assert_eq!(list.app.doc.data().act, Some(ids[3]));
    // removing the active one moves it to a remaining member
    list.app.operation_intent(
        &ctx,
        ids[3],
        patiocnc_core::commands::panel::Intent::RemoveOperation(ids[3]),
    );
    assert_eq!(list.app.doc.data().act, Some(ids[1]));
}

#[test]
fn restored_and_scene_folds_reach_the_inspector_sections_and_are_saved_again() {
    let mut list = List::new();
    let id = list.app.doc.data().ops[2].id;
    // a restored workspace (or PATIOCNC_COLLAPSE) asks for the fold before anything is drawn
    list.app.ui.collapsed = [id].into_iter().collect();
    list.app.ctx = list.ctx.clone();
    list.settle();
    assert!(list.app.ui.collapsed.is_empty(), "the navigator applied it");
    assert_eq!(list.app.capture_workspace().collapsed, vec![id]);
}

impl List {
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                }],
                modifiers,
            );
        }
        self.frame(vec![], Modifiers::NONE);
    }
    fn focus(&self) -> egui::Response {
        let id = self.ctx.memory(|m| m.focused()).expect("keyboard focus");
        self.ctx.read_response(id).unwrap()
    }
}

#[test]
fn help_opens_from_a_focused_row_and_closes_before_the_navigator() {
    for width in [680., 1354.] {
        let mut list = List::new();
        list.size.x = width;
        list.settle();
        for _ in 0..7 {
            list.key(Key::Tab, Modifiers::NONE);
        }
        let row = list.focus().id;
        assert!(list
            .focus()
            .interact_rect
            .contains(list.rows().0[0].1.center()));
        list.key(Key::R, Modifiers::NONE);
        assert_eq!(list.app.ui.step, Step::Operations);
        list.key(Key::F1, Modifiers::NONE);
        assert!(list.app.ui.win.shortcuts);
        list.key(Key::Escape, Modifiers::NONE);
        assert!(!list.app.ui.win.shortcuts);
        assert!(list.app.ui.panel_visible(crate::frame::Side::Left));
        assert_eq!(list.focus().id, row);
    }
}

#[test]
fn minimum_window_keeps_keyboard_rows_visible_at_large_text() {
    let mut list = List::new();
    list.size = egui::vec2(680., 360.);
    list.ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE * 1.5);
    list.settle();
    for _ in 0..7 {
        list.key(Key::Tab, Modifiers::NONE);
    }
    for i in 0..list.app.doc.data().ops.len() {
        if i > 0 {
            list.key(Key::Tab, Modifiers::NONE); // eye
            list.key(Key::Tab, Modifiers::NONE);
        }
        list.settle();
        let (rows, clip) = list.rows();
        let r = rows[i].1;
        assert!(clip.contains_rect(r), "row {i}: {r:?}, clip {clip:?}");
        assert!(list.focus().interact_rect.contains(r.center()));
    }
    list.key(Key::Enter, Modifiers::NONE);
    assert_eq!(list.app.doc.data().act, Some(list.app.doc.data().ops[9].id));
}

#[test]
fn floating_navigator_menu_owns_tab_until_escape_or_duplicate() {
    for width in [680., 960.] {
        let mut list = List::new();
        list.click(1, Modifiers::NONE);
        list.size.x = width;
        list.settle();
        let selection = list.app.doc.selection().clone();
        let active = list.app.doc.data().act;
        let tab = |list: &mut List| list.key(Key::Tab, Modifiers::NONE);
        tab(&mut list);
        let menu = list
            .ctx
            .data(|d| d.get_temp::<egui::Id>(egui::Id::unique("test_operation_menu")))
            .unwrap();
        for _ in 0..4 {
            tab(&mut list);
        }
        assert_eq!(list.focus().id, menu);
        for finish in [Key::Escape, Key::Enter] {
            list.key(Key::Enter, Modifiers::NONE);
            for _ in 0..3 {
                tab(&mut list);
                assert_eq!(list.focus().layer_id.order, egui::Order::Foreground);
            }
            assert_eq!(
                Some(list.focus().id),
                list.ctx
                    .data(|d| d.get_temp(egui::Id::unique("test_operation_duplicate")))
            );
            list.key(finish, Modifiers::NONE);
            assert!(!crate::widgets::any_popup_open(&list.ctx));
            if finish == Key::Escape {
                assert_eq!(list.focus().id, menu);
                assert_eq!(list.app.doc.selection(), &selection);
                assert_eq!(list.app.doc.data().act, active);
            }
        }
        assert_eq!(list.app.doc.data().ops.len(), 11);
    }
}

#[test]
fn keyboard_alone_moves_from_a_row_to_the_next_and_duplicates_it_from_the_menu() {
    let mut list = List::new();
    let ids: Vec<_> = list.app.doc.data().ops.iter().map(|o| o.id).collect();
    let shapes = list.app.doc.data().loops.clone();
    let key = List::key;
    let id_of = |list: &List, name: egui::Id| {
        list.ctx
            .data(|d| d.get_temp::<egui::Id>(name))
            .expect("recorded")
    };
    let focused = |list: &List| list.ctx.memory(|m| m.focused());
    // Tab (or Shift+Tab) until `target` has focus; every press must leave the focus somewhere
    let tab_to = |list: &mut List, target: egui::Id, back: bool| {
        let modifiers = if back {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        for _ in 0..40 {
            if focused(list) == Some(target) {
                return;
            }
            key(list, Key::Tab, modifiers);
            assert!(focused(list).is_some(), "Tab dropped the focus");
        }
        panic!("Tab never reached {target:?}");
    };
    // Start on the canvas, with no keyboard focus and the navigator hidden.
    list.app.ui.show_left = false;
    list.settle();
    assert_eq!(focused(&list), None);
    key(&mut list, Key::Tab, Modifiers::NONE);
    assert!(list.app.ui.show_left);
    let row0 = id_of(&list, egui::Id::unique(("test_op_row", ids[0])));
    tab_to(&mut list, row0, false);
    let row1 = id_of(&list, egui::Id::unique(("test_op_row", ids[1])));
    tab_to(&mut list, row1, false);
    key(&mut list, Key::Enter, Modifiers::NONE);
    assert_eq!(list.app.doc.data().act, Some(ids[1]));
    // back up to the selected operation's menu above the rows (forward Tab enters the inspector card, which keeps
    // Tab inside it), open it and pick Duplicate, still by keyboard
    let menu = id_of(&list, egui::Id::unique("test_operation_menu"));
    tab_to(&mut list, menu, true);
    key(&mut list, Key::Enter, Modifiers::NONE);
    assert!(crate::widgets::any_popup_open(&list.ctx));
    let selected = list.app.doc.selection().clone();
    assert!(!selected.is_empty());
    let duplicate = id_of(&list, egui::Id::unique("test_operation_duplicate"));
    tab_to(&mut list, duplicate, false);
    key(&mut list, Key::Escape, Modifiers::NONE);
    assert_eq!(list.app.doc.selection(), &selected);
    assert_eq!(list.app.ui.op_sel, [ids[1]].into_iter().collect());
    assert!(!crate::widgets::any_popup_open(&list.ctx));
    assert_eq!(list.app.doc.data().act, Some(ids[1]));
    tab_to(&mut list, menu, false);
    key(&mut list, Key::Enter, Modifiers::NONE);
    let duplicate = id_of(&list, egui::Id::unique("test_operation_duplicate"));
    tab_to(&mut list, duplicate, false);
    key(&mut list, Key::Enter, Modifiers::NONE);
    assert_eq!(list.app.doc.data().ops.len(), 11);
    assert_eq!(list.app.doc.data().ops[1].id, ids[1]);
    let copy = list.app.doc.data().ops[2].id;
    // the copy cuts the same shapes; their geometry is untouched
    for (now, was) in list.app.doc.data().loops.iter().zip(&shapes) {
        assert_eq!(now.pts, was.pts);
        assert_eq!(now.uses_operation(copy), was.uses_operation(ids[1]));
    }
}

/// A click on a row ends the tool that is open in the inspector's place. The operation that was being edited is there again,
/// not let go by the same click; the next click lets it go, and another row is picked at once.
#[test]
fn a_click_on_a_row_ends_the_tool() {
    use patiocnc_core::tools::nest;
    let mut list = List::new();
    let nest = crate::app::ToolWin::Shape(nest::ID);
    let sample = list.app.doc.data().loops[0].id;
    let state = |l: &List| {
        let open = l.app.tools.host.is_open(nest::ID);
        (open, l.app.doc.data().act)
    };
    list.click(1, Modifiers::NONE);
    let (first, second) = (list.rows().0[1].0, list.rows().0[2].0);
    assert_eq!(state(&list), (false, Some(first)));
    for step in 0..2 {
        list.app.doc.set_selection([sample].into());
        list.app.open_tool_window(nest);
        list.settle();
        assert_eq!(state(&list), (true, Some(first)));
        list.click(1 + step, Modifiers::NONE);
        let now = [first, second][step];
        assert_eq!(state(&list), (false, Some(now)));
    }
    list.click(2, Modifiers::NONE);
    assert_eq!(state(&list), (false, None));
}

/// The click that ends the tool leaves the card of the operation on screen, whatever the inspector's place had before the tool:
/// Job setup, nothing, or the drawing under it in a narrow window.
#[test]
fn the_click_that_ends_a_tool_shows_the_card() {
    use crate::frame::Side;
    use patiocnc_core::tools::nest;
    for (width, job, shown) in [
        (1354., false, true),
        (1354., true, true),
        (1354., false, false),
        (680., false, true),
        (680., true, true),
    ] {
        let mut list = List::new();
        list.size.x = width;
        list.app.ui.reveal_panel(Side::Left);
        list.settle();
        list.click(1, Modifiers::NONE);
        let id = list.app.doc.data().ops[1].id;
        assert_eq!(list.app.doc.data().act, Some(id));
        if job {
            list.app.ui.inspector = Some((Step::Operations, crate::panels::Subject::Job));
        }
        list.app.ui.show_right = shown;
        let sample = list.app.doc.data().loops[0].id;
        list.app.doc.set_selection([sample].into());
        list.app
            .open_tool_window(crate::app::ToolWin::Shape(nest::ID));
        list.settle();
        assert!(list.app.tools.host.is_open(nest::ID));
        list.app.ui.reveal_panel(Side::Left);
        list.settle();
        list.click(1, Modifiers::NONE);
        let case = format!("{width} wide, job setup {job}, shown {shown}");
        assert!(!list.app.tools.host.is_open(nest::ID), "{case}");
        assert_eq!(list.app.doc.data().act, Some(id), "{case}");
        assert_eq!(list.app.ui.inspector, None, "{case}");
        assert!(list.app.ui.panel_visible(Side::Right), "{case}");
    }
}
