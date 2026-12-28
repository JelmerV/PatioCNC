//! The list in Preview: it moves the replay and shows the job, and changes neither the job nor what Operations has selected.
use super::*;
use patiocnc_core::shapes;

const THREE: &str = include_str!("../../../../../../tests/data/hardware_m0_aircut.project.json");

impl List {
    /// Preview with the program made.
    fn preview(file: &str) -> Self {
        let mut list = Self::new();
        let mut file = patiocnc_core::load_project(file).unwrap();
        file.data.act = None;
        list.app.doc.replace(file, String::new());
        list.app.regenerate();
        list.app.ui.step = Step::Export;
        list.settle();
        list
    }
    fn ids(&self) -> Vec<OperationId> {
        self.app.doc.data().ops.iter().map(|o| o.id).collect()
    }
    /// Changes the project; the new program stays on its way until [`List::made`].
    fn edit_not_made(&mut self, change: impl FnOnce(&mut patiocnc_core::ProjectData)) {
        self.app.edit(None, change);
        self.not_made();
    }
    fn not_made(&mut self) {
        let (tx, pending) = crate::jobs::Job::pending();
        std::mem::forget(tx);
        self.app.tp.jobs.gen_job = Some(pending);
        self.app.tp.state.gen_pending = false;
        self.settle();
        assert!(self.app.gen_stale());
    }
    fn made(&mut self) {
        self.app.regenerate();
        self.settle();
    }
    /// Where operation `id` starts in the program on hand, read from the program itself.
    fn start(&self, id: OperationId) -> f64 {
        let (tp, v3) = (&self.app.tp.state, &self.app.ui.v3);
        assert_eq!(v3.ver, tp.out_ver);
        let ops = &tp.out_from.as_ref().unwrap().ops;
        let op = ops.iter().position(|o| o.id == id).unwrap();
        let first = v3.rp.moves.iter().position(|m| m.op == op).unwrap();
        first.checked_sub(1).map_or(0., |i| v3.cum[i])
    }
    fn is_at(&self, id: OperationId) {
        let v3 = &self.app.ui.v3;
        assert_eq!((v3.t, v3.operation()), (self.start(id), Some(id)));
        assert!(!v3.playing);
    }
    fn shown(&mut self) -> Vec<String> {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        fn walk(s: &egui::Shape, out: &mut Vec<String>) {
            match s {
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut texts = vec![];
        out.shapes.iter().for_each(|c| walk(&c.shape, &mut texts));
        texts
    }
    fn menu(&mut self, index: usize) {
        let pos = self.rows().0[index].1.center();
        self.frame(vec![Event::PointerMoved(pos)], Modifiers::NONE);
        for pressed in [true, false] {
            let button = Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![button], Modifiers::NONE);
        }
        self.settle();
    }
}

#[test]
fn a_click_moves_the_replay_to_where_the_operation_starts() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    assert_eq!(ids.len(), 3);
    // at the end, as a new program is shown
    assert_eq!(list.app.ui.v3.t, list.app.ui.v3.total);
    assert_eq!(list.app.ui.v3.operation(), None);
    for at in [2, 0, 1] {
        list.app.ui.v3.playing = true;
        list.click(at, Modifiers::NONE);
        list.is_at(ids[at]);
        assert_eq!(list.app.ui.step, Step::Export);
    }
    assert!(list.start(ids[0]) < list.start(ids[1]));
    assert!(list.start(ids[1]) < list.start(ids[2]));
    // the mark follows the replay
    list.app.ui.v3.t = (list.start(ids[2]) + list.app.ui.v3.total) / 2.;
    assert_eq!(list.app.ui.v3.operation(), Some(ids[2]));
}

/// A hidden operation takes no time in the replay, which then stands where it would start; its eye says it is still cut.
#[test]
fn a_hidden_operation_is_gone_to_and_the_eye_hides_it() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    let (_, row) = list.rows().0[1];
    let eye = egui::pos2(row.right() - button_half(), row.center().y);
    list.click_at(eye, Modifiers::NONE);
    assert!(list.app.doc.data().hidden_ops.contains(&ids[1]));
    list.click(1, Modifiers::NONE);
    list.is_at(ids[1]);
    list.click(2, Modifiers::NONE);
    list.is_at(ids[2]);
    list.frame(vec![Event::PointerMoved(eye)], Modifiers::NONE);
    list.time += 2.;
    list.settle();
    let says = "Hidden in the 3D preview only: it is still exported.";
    assert!(list.shown().iter().any(|t| t.starts_with(says)));
}

fn button_half() -> f32 {
    crate::theme::button::MEDIUM / 2.
}

/// The plug of an inlay is cut from a sheet of its own, with a program of its own: a click on it shows that sheet.
#[test]
fn an_operation_of_another_sheet_shows_that_sheet() {
    let mut list = List::preview(THREE);
    list.app.edit(None, |d| {
        let ring = shapes::new_circle([60., 60.], 20., None);
        d.loops.push(ring);
        patiocnc_core::ids::normalize(d);
        let shape = d.loops.last().unwrap().id;
        shapes::add_inlay(d, &[shape].into_iter().collect());
        let n = d.ops.len();
        let (pocket, plug) = (d.ops[n - 2].id, d.ops[n - 1].id);
        let own = patiocnc_core::sheets::PlugPlace::OwnBoard;
        shapes::put_plug_on_sheet(d, pocket, plug, &own).unwrap();
    });
    list.made();
    let ids = list.ids();
    assert_eq!(list.app.tp.state.others.len(), 1);
    let plug = ids.len() - 1;
    list.click(plug, Modifiers::NONE);
    let own = list.app.tp.state.others[0].id;
    assert_eq!(list.app.active_sheet(), own);
    list.is_at(ids[plug]);
    list.click(1, Modifiers::NONE);
    assert!(list.app.active_sheet().is_none());
    list.is_at(ids[1]);
    assert_eq!(list.app.ui.step, Step::Export);
}

/// What Operations had selected is there again on the way back: a look at another operation is no choice of what to edit.
#[test]
fn a_click_and_esc_leave_what_operations_had_selected() {
    let mut list = List::preview(THREE);
    list.app.ui.step = Step::Operations;
    list.settle();
    list.click(0, Modifiers::NONE);
    list.click(1, Modifiers::CTRL);
    let state = |list: &List| {
        let d = &list.app.doc;
        let sel = d.selection().clone();
        (d.data().act, list.app.ui.op_sel.clone(), sel)
    };
    let before = state(&list);
    assert_eq!(before.1.len(), 2);
    assert!(!before.2.is_empty());
    let history = list.app.doc.history().undo_len();
    list.app.ui.step = Step::Export;
    list.settle();
    for (row, held) in [
        (2, Modifiers::NONE),
        (1, Modifiers::CTRL),
        (2, Modifiers::SHIFT),
    ] {
        list.click(row, held);
        list.key(Key::Escape, Modifiers::NONE);
        assert_eq!(list.app.ui.step, Step::Export);
        assert_eq!(state(&list), before);
    }
    list.app.ui.step = Step::Operations;
    list.settle();
    assert_eq!(state(&list), before);
    assert_eq!(list.app.doc.history().undo_len(), history);
}

#[test]
fn nothing_in_the_list_reorders_or_deletes() {
    let mut list = List::preview(THREE);
    list.app.ui.step = Step::Operations;
    list.settle();
    list.click(1, Modifiers::NONE);
    assert!(!list.app.doc.selection().is_empty());
    list.app.ui.step = Step::Export;
    list.settle();
    let before = patiocnc_core::save_project(list.app.doc.file()).unwrap();
    let (rows, _) = list.rows();
    for x in [
        rows[2].1.left() + crate::theme::button::SMALL / 2.,
        rows[2].1.center().x,
    ] {
        let from = egui::pos2(x, rows[2].1.center().y);
        let to = egui::pos2(x, rows[0].1.top() + 1.);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        list.frame(vec![Event::PointerMoved(from)], Modifiers::NONE);
        list.frame(vec![press(from, true)], Modifiers::NONE);
        for k in 1..=4 {
            let pos = from.lerp(to, k as f32 / 4.);
            list.frame(vec![Event::PointerMoved(pos)], Modifiers::NONE);
        }
        list.frame(vec![press(to, false)], Modifiers::NONE);
        list.settle();
    }
    list.click(1, Modifiers::NONE);
    for (key, held) in [
        (Key::Delete, Modifiers::NONE),
        (Key::Backspace, Modifiers::NONE),
        (Key::ArrowUp, Modifiers::ALT),
        (Key::ArrowDown, Modifiers::ALT),
    ] {
        list.key(key, held);
        assert!(list.app.ui.delete_ask.is_none(), "{key:?}");
    }
    assert_eq!(
        patiocnc_core::save_project(list.app.doc.file()).unwrap(),
        before
    );
    assert_eq!(list.app.ui.step, Step::Export);
}

#[test]
fn rows_are_reached_and_clicked_from_the_keyboard() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    let row = egui::Id::unique(("test_op_row", ids[1]));
    let row = list.ctx.data(|d| d.get_temp::<egui::Id>(row)).unwrap();
    list.key(Key::Tab, Modifiers::NONE);
    let found = (0..20).any(|_| {
        list.key(Key::Tab, Modifiers::NONE);
        list.ctx.memory(|m| m.has_focus(row))
    });
    assert!(found, "Tab reaches the second row");
    list.key(Key::Enter, Modifiers::NONE);
    list.is_at(ids[1]);
}

/// The menu has what a look needs: one operation alone, and the way to its settings, also where several were being edited and the
/// inspector is hidden.
#[test]
fn the_menu_shows_one_alone_and_leads_to_the_settings() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    list.app.ui.op_sel = ids[..2].iter().copied().collect();
    list.app.ui.show_right = false;
    list.menu(2);
    let texts = list.shown();
    let has = |what: &str| texts.iter().any(|t| t == what);
    assert!(has(
        "Solo this operation in 2D and 3D; click again to show all"
    ));
    assert!(has("Edit in Operations"));
    for no in [
        "Duplicate",
        "Delete operation",
        "Move up (runs earlier)",
        "Save as preset…",
    ] {
        assert!(!has(no), "{no}");
    }
    let history = list.app.doc.history().undo_len();
    let edit = egui::Id::unique("test_operation_edit");
    let edit = list.ctx.data(|d| d.get_temp::<egui::Id>(edit)).unwrap();
    let edit = list.ctx.read_response(edit).unwrap().rect.center();
    list.click_at(edit, Modifiers::NONE);
    assert_eq!(list.app.ui.step, Step::Operations);
    assert!(list.app.ui.panel_visible(crate::frame::Side::Right));
    assert_eq!(list.app.doc.data().act, Some(ids[2]));
    assert_eq!(list.app.ui.op_sel, [ids[2]].into_iter().collect());
    assert_eq!(list.app.doc.history().undo_len(), history);
}

/// The same commands are on the button over the list, for the operation the replay is at: a right click is not the only way.
#[test]
fn the_button_has_the_commands_of_the_operation_replayed() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    let has = |list: &mut List, what: &str| list.shown().iter().any(|t| t == what);
    assert!(!has(&mut list, "…"), "the replay is at no operation");
    list.app.edit(None, |d| d.act = Some(ids[0]));
    list.made();
    list.click(2, Modifiers::NONE);
    assert!(has(&mut list, "…"));
    let rect = |list: &List, key: &'static str| {
        let id = egui::Id::unique(key);
        let id = list.ctx.data(|d| d.get_temp::<egui::Id>(id)).unwrap();
        list.ctx.read_response(id).unwrap().rect.center()
    };
    list.click_at(rect(&list, "test_operation_menu"), Modifiers::NONE);
    let solo = "Solo this operation in 2D and 3D; click again to show all";
    assert!(has(&mut list, solo) && !has(&mut list, "Duplicate"));
    list.click_at(rect(&list, "test_operation_edit"), Modifiers::NONE);
    assert_eq!(list.app.ui.step, Step::Operations);
    assert_eq!(list.app.doc.data().act, Some(ids[2]));
}

/// The operation marked is of the program on hand, from the first frame with it on.
#[test]
fn a_new_program_has_no_mark_from_the_one_before() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    list.click(1, Modifiers::NONE);
    assert_eq!(list.app.replayed(), Some(ids[1]));
    list.app.edit(None, |d| d.ops[1].p.depth += 0.1);
    list.app.regenerate();
    assert_eq!(list.app.ui.v3.operation(), Some(ids[1]));
    assert_eq!(list.app.replayed(), None);
}

/// The start of the program was that of the first operation. In another order it is not.
#[test]
fn the_operation_gone_to_is_forgotten_with_its_program() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    list.click(0, Modifiers::NONE);
    assert_eq!((list.app.ui.v3.t, list.app.replayed()), (0., Some(ids[0])));
    list.edit_not_made(|d| d.ops.swap(0, 2));
    list.made();
    assert_eq!((list.app.ui.v3.t, list.app.replayed()), (0., None));
}

/// A line of the G-code picked just before a change is a line of the program before.
#[test]
fn a_line_picked_goes_with_its_program() {
    let mut list = List::preview(THREE);
    list.app.ui.v3.goto_line = Some(20);
    list.edit_not_made(|d| d.ops[0].p.depth += 0.1);
    list.made();
    let v3 = &list.app.ui.v3;
    assert_eq!((v3.goto_line, v3.t), (None, v3.total));
}

/// A jump that waits is given up when Preview is left: coming back later must not move the replay.
#[test]
fn leaving_preview_gives_up_a_waiting_jump() {
    let mut list = List::preview(THREE);
    list.edit_not_made(|d| d.ops[0].p.depth += 0.1);
    list.click(1, Modifiers::NONE);
    assert!(list.app.ui.v3.goto_op.is_some());
    list.app.ui.step = Step::Operations;
    list.settle();
    list.app.ui.step = Step::Export;
    list.made();
    let v3 = &list.app.ui.v3;
    assert_eq!((v3.goto_op, v3.t), (None, v3.total));
}

/// The list is of the project as it is now and the replay of the program on hand: a click waits for the program that has it.
#[test]
fn a_click_before_the_new_program_waits_for_it() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    let t = list.app.ui.v3.t;
    // another order
    list.edit_not_made(|d| d.ops.swap(0, 2));
    assert_eq!(list.ids()[0], ids[2]);
    list.click(0, Modifiers::NONE);
    assert_eq!(list.app.ui.v3.t, t, "nothing of the program before moves");
    list.made();
    list.is_at(ids[2]);
    assert_eq!(list.app.ui.v3.t, 0.);
    // one less, and the one after it moves up
    list.edit_not_made(|d| {
        shapes::remove_operation(d, ids[2]);
    });
    list.click(0, Modifiers::NONE);
    list.made();
    list.is_at(ids[1]);
    // and back
    let ctx = list.ctx.clone();
    list.app.run_action(&ctx, ActionId::Undo);
    list.not_made();
    list.click(0, Modifiers::NONE);
    list.made();
    list.is_at(ids[2]);
}

/// An operation asked for and gone before its program is there moves nothing, nor does it name the one that took its place.
#[test]
fn an_operation_gone_before_its_program_moves_nothing() {
    let mut list = List::preview(THREE);
    let ids = list.ids();
    list.click(2, Modifiers::NONE);
    let t = list.app.ui.v3.t;
    list.edit_not_made(|d| d.ops[0].p.depth += 0.1);
    list.click(1, Modifiers::NONE);
    list.edit_not_made(|d| {
        shapes::remove_operation(d, ids[1]);
    });
    list.made();
    let v3 = &list.app.ui.v3;
    assert_eq!((v3.goto_op, v3.t), (None, t.min(v3.total)));
    assert!(list.app.ui.error.is_none());
}

/// Another project has operations of its own under the same ids.
#[test]
fn another_project_takes_no_click_over() {
    let mut list = List::preview(THREE);
    list.edit_not_made(|d| d.ops[0].p.depth += 0.1);
    list.click(1, Modifiers::NONE);
    assert!(list.app.ui.v3.goto_op.is_some());
    list.app.open(&format!(
        "{}/../tests/data/two_ops_toolchange.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    list.app.ui.step = Step::Export;
    list.made();
    assert_eq!(list.app.ui.v3.t, list.app.ui.v3.total);
    assert_eq!(list.app.ui.v3.operation(), None);
}

/// A group open for editing holds a part of the job; the list and the replay stay those of the whole.
#[test]
fn a_click_with_a_group_open_goes_to_the_operation_of_the_job() {
    let mut list = List::preview(THREE);
    list.app.ui.step = Step::Design;
    let two = &list.app.doc.data().loops[..2];
    let two = two.iter().map(|l| l.id).collect();
    list.app.doc.set_selection(two);
    list.app.group_selection();
    list.made();
    let group = list.app.doc.data().instances[0].id;
    list.app.enter_part_edit(group);
    assert!(list.app.part_editing());
    let ids = list.ids();
    list.app.ui.v3.go_to_operation(ids[1]);
    list.app.ui.step = Step::Export;
    list.settle();
    assert!(!list.app.part_editing(), "Preview shows the whole job");
    assert_eq!(list.ids(), ids);
    list.made();
    list.is_at(ids[1]);
    for at in [2, 0] {
        list.click(at, Modifiers::NONE);
        list.is_at(ids[at]);
    }
}

#[test]
fn an_operation_that_cuts_nothing_says_so() {
    let mut list = List::preview(THREE);
    list.app.edit(None, |d| {
        let mut op = d.ops[1].clone();
        op.id = d.new_operation_id();
        d.ops.push(op);
    });
    list.made();
    let t = list.app.ui.v3.t;
    list.click(3, Modifiers::NONE);
    assert_eq!(list.app.ui.v3.t, t);
    assert_eq!(
        list.app.ui.error.as_deref(),
        Some(tr(
            "This operation cuts nothing, so there is nothing to replay."
        ))
    );
}

/// To look at: no way to add an operation or apply a preset, in either view, and an empty list says where they are made.
#[test]
fn preview_offers_no_way_to_add_an_operation() {
    let mut list = List::preview(THREE);
    let d = list.app.doc.data();
    let preset = patiocnc_core::op_presets::Preset::capture("Mine".into(), &d.ops[0], d);
    (list.app.ui.prefs.operation_presets).push(preset.unwrap());
    for objects in [true, false] {
        choose(&list.ctx, Step::Export, objects);
        list.settle();
        let texts = list.shown();
        for no in [
            "Add operation",
            "Apply preset",
            "Preset",
            "Profile",
            "Pocket",
        ] {
            assert!(!texts.iter().any(|t| t.trim() == no), "{no} {objects}");
        }
    }
    list.app.edit(None, |d| d.ops.clear());
    list.made();
    let says = tr("No operations yet: add them in Operations.");
    assert!(list.shown().iter().any(|t| t == says));
}

/// The empty list of Operations asks for shapes to be selected only where there is something to select: a backdrop picture is not.
#[test]
fn a_backdrop_alone_is_nothing_to_select() {
    let mut list = List::new();
    list.app.ui.step = Step::Operations;
    let shapes = list.app.doc.data().loops.clone();
    assert!(!shapes.is_empty());
    list.app.edit(None, |d| {
        d.ops.clear();
        d.loops.clear();
        d.backdrop = Some(patiocnc_core::backdrop::Backdrop {
            name: "plan".into(),
            x: 0.0,
            y: 0.0,
            w: 150.0,
            aspect: 0.7,
            opacity: 0.4,
            visible: true,
            locked: false,
            img: "".into(),
        });
    });
    let select = tr("Select the shapes, then add an operation for them.");
    let draw = tr("Nothing is drawn yet: draw or import shapes in Design.");
    let texts = list.shown();
    assert!(texts.iter().any(|t| t == draw) && !texts.iter().any(|t| t == select));
    list.app.edit(None, |d| d.loops = shapes);
    let texts = list.shown();
    assert!(texts.iter().any(|t| t == select) && !texts.iter().any(|t| t == draw));
}

/// The list is about the active sheet: what cuts nothing there says so, the times are of that sheet, and so is the total under it. An
/// edit leaves the drawing with the paths of every sheet until the new ones are there.
#[test]
fn the_rows_are_about_the_active_sheet() {
    use patiocnc_core::sample::{fill_kind, Kind};
    let mut file = patiocnc_core::shapes::blank_project();
    fill_kind(&mut file.data, false, Kind::TwoSheets).unwrap();
    let mut list = List::new();
    list.app.doc.replace(file, String::new());
    list.app.regenerate();
    let badge = tr("Not on this sheet");
    let lid = list.app.doc.data().sheets[0].id;
    for step in [Step::Operations, Step::Export] {
        list.app.ui.step = step;
        for (sheet, absent) in [(patiocnc_core::ids::ObjectId::NONE, 1), (lid, 0)] {
            list.app.set_active_sheet(sheet);
            list.settle();
            let texts = list.shown();
            let found = texts.iter().filter(|t| *t == badge).count();
            assert_eq!(found, absent, "{step:?} {sheet:?}: {texts:?}");
            let own = list.app.tp.sheet_timing(2, sheet).unwrap().total();
            let all = list.app.tp.total_timing(2).unwrap().total();
            assert!(own < all);
            let foot = format!("this sheet: {}", crate::app::fmt_time(own));
            assert!(texts.iter().any(|t| t.contains(&foot)), "{foot}: {texts:?}");
        }
    }
    assert_eq!(list.app.part_places().len(), 2);
    list.edit_not_made(|d| d.ops[0].p.tabs = false);
    assert_eq!(list.app.part_places().len(), 2);
}

/// The line under the list counts one of a thing as one, and its words are whole in every language: the time goes under them where they
/// need the width of the panel.
#[test]
fn the_totals_under_the_list_are_whole() {
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    let mut d = patiocnc_core::load_project(include_str!(
        "../../../../../../tests/data/two_ops_toolchange.project.json"
    ))
    .unwrap()
    .data;
    let line = |d: &patiocnc_core::model::ProjectData, width: f32, time: &str| {
        let mut out = None;
        let _ = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.scope(|ui| {
                    ui.set_max_width(width);
                    out = Some(rows::totals(ui, d, time));
                });
            });
        });
        let g = out.unwrap();
        assert!(g.size().x <= width && !g.elided, "{}", g.text());
        (g.text().to_owned(), g.size().x)
    };
    let (whole, width) = line(&d, 600., "8 min 32 s");
    assert_eq!(whole, "2 operations · 2 tools · 8 min 32 s");
    let (narrow, _) = line(&d, width - 4., "8 min 32 s");
    assert_eq!(narrow, "2 operations · 2 tools\n8 min 32 s");
    d.ops.truncate(1);
    assert_eq!(line(&d, 600., "…").0, "1 operation · 1 tool · …");
}

/// *+ Add operation* and *Preset* share a row where both are whole and take one each where they are not; neither is ever cut.
#[test]
fn the_two_buttons_over_the_list_are_whole() {
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    let mut app = App::new(None);
    let mut rows = std::collections::BTreeSet::new();
    for width in (150..400).step_by(5) {
        let width = width as f32;
        let out = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.scope(|ui| {
                    ui.set_max_width(width);
                    app.operation_gallery(ui);
                });
            });
        });
        let texts: Vec<_> = (out.shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 2, "{width}");
        assert!(texts.iter().all(|t| !t.galley.elided), "{width}");
        rows.insert((texts[0].pos.y - texts[1].pos.y).abs() < 1.);
    }
    assert_eq!(rows.len(), 2, "beside each other and below each other");
}

/// Each step remembers which of the two views it had.
#[test]
fn preview_remembers_its_own_view() {
    let ctx = egui::Context::default();
    assert!(!showing_objects(&ctx, Step::Export));
    choose(&ctx, Step::Export, true);
    assert!(showing_objects(&ctx, Step::Export));
    assert!(!showing_objects(&ctx, Step::Operations));
    choose(&ctx, Step::Operations, true);
    choose(&ctx, Step::Export, false);
    assert!(showing_objects(&ctx, Step::Operations) && !showing_objects(&ctx, Step::Export));
}
