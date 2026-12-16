use super::*;
use patiocnc_core::selection::Selection;
struct Rig {
    app: App,
    ctx: egui::Context,
    t: f64,
}
impl Rig {
    fn new() -> Self {
        let mut app = App::new(None);
        app.edit(None, |d| d.loops.clear());
        app.canvas.snap.snap_on = false;
        app.canvas.snap.osnap_on = false;
        app.canvas.fit_pending = false;
        app.canvas.view_touched = true;
        app.canvas.scale = 2.0;
        app.canvas.offset = Vec2::new(0.0, 700.0);
        Self {
            app,
            ctx: egui::Context::default(),
            t: 0.0,
        }
    }
    fn frame(&mut self, events: Vec<egui::Event>, modifiers: Modifiers) {
        self.t += 0.1;
        let _ = crate::headless::run_ui(
            &self.ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                time: Some(self.t),
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                    .chain(events)
                    .collect(),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| canvas(ui, &mut self.app));
            },
        );
    }
    fn app_frame(&mut self, events: Vec<egui::Event>, modifiers: Modifiers) -> Rect {
        self.t += 0.1;
        let mut canvas_rect = Rect::NOTHING;
        let _ = crate::headless::run_ui(
            &self.ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1500.0, 900.0))),
                time: Some(self.t),
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                    .chain(events)
                    .collect(),
                ..Default::default()
            },
            |ui| {
                self.app.ui_frame(ui);
                canvas_rect = central_rect(ui.ctx());
            },
        );
        canvas_rect
    }
    fn app_drag(&mut self, points: &[Pos2], modifiers: Modifiers) {
        let start = points[0];
        let end = points[points.len() - 1];
        self.app_frame(vec![], modifiers);
        self.app_frame(vec![egui::Event::PointerMoved(start)], modifiers);
        self.app_frame(
            vec![egui::Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers,
            }],
            modifiers,
        );
        for &pt in &points[1..] {
            self.app_frame(vec![egui::Event::PointerMoved(pt)], modifiers);
        }
        self.app_frame(
            vec![egui::Event::PointerButton {
                pos: end,
                button: PointerButton::Primary,
                pressed: false,
                modifiers,
            }],
            Modifiers::NONE,
        );
    }
    fn drag(&mut self, start: Pos2, end: Pos2, modifiers: Modifiers) {
        self.frame(vec![], modifiers);
        self.frame(vec![egui::Event::PointerMoved(start)], modifiers);
        self.frame(
            vec![egui::Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers,
            }],
            modifiers,
        );
        self.frame(
            vec![egui::Event::PointerMoved(start + (end - start) * 0.5)],
            modifiers,
        );
        self.frame(vec![egui::Event::PointerMoved(end)], modifiers);
        self.frame(
            vec![egui::Event::PointerButton {
                pos: end,
                button: PointerButton::Primary,
                pressed: false,
                modifiers,
            }],
            Modifiers::NONE,
        );
    }
}
#[test]
fn operations_picks_without_moving_until_arrange_is_on() {
    let mut r = Rig::new();
    r.app.edit(None, |d| {
        d.loops = vec![shapes::new_rect([150.0, 150.0], [250.0, 250.0], 0.0, None)]
    });
    let id = r.app.doc.data().loops[0].id;
    let bb = |r: &Rig| shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
    let before = bb(&r);
    // the left edge (world x 150, y 200) is at screen (308, 308)
    let (a, b) = (Pos2::new(308.0, 308.0), Pos2::new(368.0, 308.0));
    r.app.ui.step = crate::app::Step::Operations;
    r.app.canvas.mode = Mode::Rect;
    r.drag(a, b, Modifiers::NONE);
    assert_eq!(
        r.app.canvas.mode,
        Mode::Select,
        "no drawing tool in Operations"
    );
    assert_eq!(r.app.doc.data().loops.len(), 1, "nothing drawn");
    assert!(
        r.app.doc.selection().contains(&id),
        "the press selected the shape"
    );
    assert_eq!(bb(&r), before, "and moved nothing");
    // a handle of the selection does not resize it either
    r.drag(
        Pos2::new(308.0, 208.0),
        Pos2::new(280.0, 180.0),
        Modifiers::NONE,
    );
    assert_eq!(bb(&r), before, "no handles in Operations");
    r.app.ui.arrange = true;
    r.drag(a, b, Modifiers::NONE);
    assert!(
        (bb(&r)[0] - before[0] - 30.0).abs() < 0.01,
        "Arrange moves it: {:?}",
        bb(&r)
    );
    r.app.ui.step = crate::app::Step::Design;
    r.app.ui.arrange = false;
    r.drag(b, a, Modifiers::NONE);
    assert!(
        (bb(&r)[0] - before[0]).abs() < 0.01,
        "Design moves it: {:?}",
        bb(&r)
    );
}

#[test]
fn canvas_picks_part_sources_and_save_keeps_only_project_ids() {
    use patiocnc_core::{expand, ids, model::GridArray, parts};
    use std::collections::BTreeSet;

    let mut r = Rig::new();
    let (shape, instance) = r.app.edit(None, |d| {
        let mut l = shapes::new_rect([150.0, 150.0], [190.0, 190.0], 0.0, None);
        l.id = ids::fresh(d);
        let shape = l.id;
        d.loops.push(l);
        let instance = parts::make_part(d, &Selection::from([shape]), "Test Part").unwrap();
        d.arrays.push(GridArray {
            id: 1,
            cols: 2,
            sx: 20.0,
            ..GridArray::default()
        });
        d.instances[0].arr = Some(1);
        (shape, instance)
    });
    let project = r.app.doc.data().clone();
    let shown = expand::for_display(&project);
    assert_eq!(shown.shapes.len(), 2);
    assert!(shown.shapes.iter().any(|s| s.source.cell.is_some()));

    // The original and the array copy have left edges at x=150 and x=210.
    for (step, x, expected) in [
        (crate::app::Step::Design, 150.0, instance),
        (crate::app::Step::Operations, 210.0, shape),
    ] {
        r.app.ui.step = step;
        let p = Pos2::new(8.0 + 2.0 * x, 708.0 - 2.0 * 170.0);
        r.drag(p, p, Modifiers::NONE);
        assert_eq!(r.app.doc.selection(), &BTreeSet::from([expected]));
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("patio-canvas-pick-{unique}.patio"));
    r.app.doc.set_path(path.display().to_string());
    r.app.save();
    let json = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    // Decode the wire data directly so import's reserved-ID repair cannot hide a save regression.
    let saved: patiocnc_core::model::ProjectFile = serde_json::from_str(&json).unwrap();
    assert!(saved.data.loops.is_empty());
    assert_eq!(saved.data.parts, project.parts);
    assert_eq!(saved.data.instances, project.instances);
    assert_eq!(saved.data.arrays, project.arrays);
    assert_eq!(saved.data.sid, project.sid);
}

#[test]
fn shift_drags_in_a_straight_line_and_alt_or_ctrl_drags_off_the_grid() {
    let mut r = Rig::new();
    r.app.canvas.snap.snap_on = true;
    r.app.canvas.snap.snap_mm = 1.0;
    r.app.edit(None, |d| {
        d.loops = vec![shapes::new_rect([150.0, 150.0], [250.0, 250.0], 0.0, None)]
    });
    let bb = |r: &Rig| shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
    // 2 px per mm: world (x, y) is at screen (2x + 8, 708 - 2y). The left edge is grabbed at y 180, clear of its middle handle.
    let at = |x: f64, y: f64| Pos2::new((2.0 * x + 8.0) as f32, (708.0 - 2.0 * y) as f32);
    r.drag(at(150.0, 180.0), at(180.0, 169.0), Modifiers::SHIFT);
    let b = bb(&r);
    assert!(
        (b[0] - 180.0).abs() < 1e-6
            && (b[1] - 150.0).abs() < 1e-6
            && (b[2] - b[0] - 100.0).abs() < 1e-6,
        "Shift keeps it level: {b:?}"
    );
    // without a key the same drag moves it down as well
    r.drag(at(180.0, 180.0), at(210.0, 169.0), Modifiers::NONE);
    let b = bb(&r);
    assert!(
        (b[0] - 210.0).abs() < 1e-6 && (b[1] - 139.0).abs() < 1e-6,
        "{b:?}"
    );
    // 10.4 mm: the grid rounds the 0.4 mm away, Alt and Ctrl keep it
    for (m, from, want) in [
        (Modifiers::NONE, 210.0, 220.0),
        (Modifiers::ALT, 220.0, 230.4),
        (Modifiers::COMMAND, 230.4, 240.8),
    ] {
        r.drag(at(from, 170.0), at(from + 10.4, 170.0), m);
        assert!((bb(&r)[0] - want).abs() < 1e-3, "{m:?}: {:?}", bb(&r));
    }
}
#[test]
fn the_hint_line_names_the_drag_keys_while_the_selection_moves() {
    let mut r = Rig::new();
    r.app.edit(None, |d| {
        d.loops = vec![shapes::new_rect([150.0, 150.0], [250.0, 250.0], 0.0, None)]
    });
    let hint = "Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping";
    let shown = |r: &mut Rig| {
        r.t += 0.1;
        let out = crate::headless::run_ui(
            &r.ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                time: Some(r.t),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| canvas(ui, &mut r.app));
            },
        );
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == hint))
    };
    r.app.ui.show_hints = false;
    assert!(!shown(&mut r));
    // mid-drag (pressed and moved, not released), even with the navigation hints turned off
    let (a, b) = (Pos2::new(308.0, 348.0), Pos2::new(368.0, 348.0));
    r.frame(vec![egui::Event::PointerMoved(a)], Modifiers::NONE);
    r.frame(
        vec![egui::Event::PointerButton {
            pos: a,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    r.frame(vec![egui::Event::PointerMoved(b)], Modifiers::NONE);
    assert!(matches!(r.app.canvas.drag, Drag::Move { .. }));
    assert!(shown(&mut r));
}
#[test]
fn esc_during_a_move_drag_puts_the_shape_back_with_no_step() {
    // M2: Esc cancels the open gesture: content and selection as before it, no history entry
    let mut r = Rig::new();
    r.app.edit(None, |d| {
        d.loops = vec![shapes::new_rect([150.0, 150.0], [250.0, 250.0], 0.0, None)]
    });
    let before = r.app.doc.data().clone();
    let steps = r.app.doc.history().undo_len();
    let (a, b) = (Pos2::new(308.0, 348.0), Pos2::new(368.0, 348.0));
    r.frame(vec![egui::Event::PointerMoved(a)], Modifiers::NONE);
    r.frame(
        vec![egui::Event::PointerButton {
            pos: a,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    r.frame(vec![egui::Event::PointerMoved(b)], Modifiers::NONE);
    assert!(matches!(r.app.canvas.drag, Drag::Move { .. }));
    assert_ne!(
        r.app.doc.data().loops,
        before.loops,
        "the drag moved the shape"
    );
    r.t += 0.1;
    let _ = crate::headless::run_pass(
        &r.ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
            time: Some(r.t),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: Some(Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| handle_keys(ctx, &mut r.app),
    );
    assert!(matches!(r.app.canvas.drag, Drag::None));
    assert_eq!(r.app.doc.data().loops, before.loops);
    r.app.doc.end_continuous();
    assert_eq!(r.app.doc.history().undo_len(), steps, "no step");
}
#[test]
fn drawing_with_alt_and_shift_commits_a_centred_circle_even_if_keys_are_released_at_mouse_up() {
    let mut r = Rig::new();
    r.app.canvas.mode = Mode::Ellipse;
    r.app.canvas.shapes.circle_mode = false;
    r.drag(
        Pos2::new(400.0, 400.0),
        Pos2::new(460.0, 440.0),
        Modifiers::ALT | Modifiers::SHIFT,
    );
    assert_eq!(r.app.doc.data().loops.len(), 1);
    let b = shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
    assert!((b[2] - b[0] - (b[3] - b[1])).abs() < 0.01);
    assert!(((b[0] + b[2]) / 2.0 - 196.0).abs() < 0.01, "{b:?}");
    assert!(((b[1] + b[3]) / 2.0 - 154.0).abs() < 0.01, "{b:?}");
}
#[test]
fn modified_clicks_cycle_overlaps_even_when_they_are_double_clicks() {
    for modifier in [Modifiers::ALT, Modifiers::CTRL] {
        let mut r = Rig::new();
        let shape = shapes::new_rect([150.0, 150.0], [250.0, 250.0], 0.0, None);
        r.app.edit(None, |d| d.loops = vec![shape.clone(), shape]);
        let (id0, id1) = (r.app.doc.data().loops[0].id, r.app.doc.data().loops[1].id);
        let p = Pos2::new(308.0, 408.0);
        r.frame(vec![], modifier);
        for expected in [id1, id0, id1] {
            r.frame(vec![egui::Event::PointerMoved(p)], modifier);
            r.frame(
                vec![egui::Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: modifier,
                }],
                modifier,
            );
            r.frame(
                vec![egui::Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: modifier,
                }],
                Modifiers::NONE,
            );
            assert_eq!(
                *r.app.doc.selection(),
                [expected].into_iter().collect::<Selection>()
            );
            assert!(
                r.app.canvas.node_edit.is_none(),
                "Modified double-click must keep selecting instead of editing nodes"
            );
        }
    }
}
#[test]
fn box_direction_changes_selection_and_a_duplicate_can_be_dragged() {
    let mut r = Rig::new();
    r.app.edit(None, |d| {
        d.loops = vec![shapes::new_rect([150.0, 150.0], [250.0, 250.0], 0.0, None)]
    });
    let id0 = r.app.doc.data().loops[0].id;
    r.drag(
        Pos2::new(250.0, 380.0),
        Pos2::new(380.0, 480.0),
        Modifiers::NONE,
    );
    assert!(r.app.doc.selection().is_empty());
    r.drag(
        Pos2::new(380.0, 480.0),
        Pos2::new(250.0, 380.0),
        Modifiers::NONE,
    );
    assert_eq!(
        *r.app.doc.selection(),
        [id0].into_iter().collect::<Selection>()
    );
    r.app.duplicate_selection();
    let id1 = r.app.doc.data().loops[1].id;
    assert_ne!(id0, id1);
    r.drag(
        Pos2::new(308.0, 308.0),
        Pos2::new(328.0, 328.0),
        Modifiers::NONE,
    );
    assert_eq!(
        *r.app.doc.selection(),
        [id1].into_iter().collect::<Selection>()
    );
    assert_eq!(
        shapes::bbox(&r.app.doc.data().loops[0]).unwrap(),
        [150.0, 150.0, 250.0, 250.0]
    );
    assert_ne!(r.app.doc.data().loops[0].pts, r.app.doc.data().loops[1].pts);
}

#[test]
fn multi_frame_drag_move_is_one_undo_step_and_marks_toolpath_stale() {
    let mut r = Rig::new();
    r.app.open(&format!(
        "{}/../tests/data/two_ops_toolchange.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    r.app.finish_generation();
    assert!(
        r.app.tp.state.output.is_some(),
        "test fixture must produce a generated toolpath before dragging"
    );
    assert!(
        !r.app.gen_stale(),
        "toolpath must be current (not stale) before the drag begins"
    );

    r.app.ui.step = crate::app::Step::Design;
    r.app.canvas.snap.snap_on = false;
    r.app.canvas.snap.osnap_on = false;
    r.app.canvas.fit_pending = false;
    r.app.canvas.view_touched = true;
    r.app.canvas.scale = 2.0;
    r.app.canvas.offset = Vec2::new(80.0, 500.0);

    let rect = r.app_frame(vec![], Modifiers::NONE);
    let view = View {
        scale: r.app.canvas.scale,
        offset: r.app.canvas.offset,
        origin: rect.min,
    };
    let at = |x: f64, y: f64| view.w2s([x, y]);
    assert!(
        !r.app.gen_stale(),
        "idle warmup frame must not invalidate the generated toolpath"
    );

    let b0 = shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
    let ver0 = r.app.doc.edit_ver();
    let undo0 = r.app.doc.history().undo_len();
    let mid_y = (b0[1] + b0[3]) / 2.0;

    // First multi-frame drag (+20 mm in X across 4 pointer updates), finalized by production ui_frame.
    let drag1 = [
        at(b0[0], mid_y),
        at(b0[0] + 5.0, mid_y),
        at(b0[0] + 10.0, mid_y),
        at(b0[0] + 15.0, mid_y),
        at(b0[0] + 20.0, mid_y),
    ];
    r.app_drag(&drag1, Modifiers::NONE);

    let b1 = shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
    assert!(
        (b1[0] - (b0[0] + 20.0)).abs() < 1e-2 && (b1[1] - b0[1]).abs() < 1e-2,
        "expected +20mm X move from {b0:?}, got {b1:?}"
    );
    assert!(
        r.app.doc.edit_ver() > ver0,
        "edit version must advance after drag"
    );
    assert!(
        r.app.gen_stale(),
        "toolpath must transition from current to stale via production invalidation"
    );
    assert_eq!(
        r.app.doc.history().undo_len(),
        undo0 + 1,
        "first multi-frame drag must finalize into exactly one undo entry without manual end_continuous()"
    );

    // Second independent multi-frame drag (+15 mm in Y across 3 pointer updates),
    // grabbing inside the now-selected shape (clear of the 8 selection resize handles).
    let grab_x = (b1[0] + b1[2]) / 2.0;
    let grab_y = (b1[1] + b1[3]) / 2.0;
    let drag2 = [
        at(grab_x, grab_y),
        at(grab_x, grab_y + 5.0),
        at(grab_x, grab_y + 10.0),
        at(grab_x, grab_y + 15.0),
    ];
    r.app_drag(&drag2, Modifiers::NONE);

    let b2 = shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
    assert!(
        (b2[0] - b1[0]).abs() < 1e-2 && (b2[1] - (b1[1] + 15.0)).abs() < 1e-2,
        "expected +15mm Y move from {b1:?}, got {b2:?}"
    );
    assert_eq!(
        r.app.doc.history().undo_len(),
        undo0 + 2,
        "two consecutive independent drags must produce one undo entry each"
    );

    // Exact undo restoration across both steps, followed by exact redo.
    r.app.do_undo();
    assert_eq!(
        shapes::bbox(&r.app.doc.data().loops[0]).unwrap(),
        b1,
        "first undo must restore exact post-drag-1 bbox"
    );
    assert_eq!(r.app.doc.history().undo_len(), undo0 + 1);

    r.app.do_undo();
    assert_eq!(
        shapes::bbox(&r.app.doc.data().loops[0]).unwrap(),
        b0,
        "second undo must restore exact initial bbox"
    );
    assert_eq!(r.app.doc.history().undo_len(), undo0);

    r.app.do_redo();
    assert_eq!(
        shapes::bbox(&r.app.doc.data().loops[0]).unwrap(),
        b1,
        "first redo must restore exact post-drag-1 bbox"
    );
    r.app.do_redo();
    assert_eq!(
        shapes::bbox(&r.app.doc.data().loops[0]).unwrap(),
        b2,
        "second redo must restore exact post-drag-2 bbox"
    );
    assert_eq!(r.app.doc.history().undo_len(), undo0 + 2);
}

#[test]
fn escape_cancels_draw_drag_without_adding_shape_or_undo_step() {
    let mut r = Rig::new();
    r.app.ui.step = crate::app::Step::Design;
    r.app.canvas.mode = Mode::Rect;
    let rect = r.app_frame(vec![], Modifiers::NONE);
    let undo_before = r.app.doc.history().undo_len();
    let loops_before = r.app.doc.data().loops.len();
    let start = rect.center();
    let mid = start + Vec2::new(80.0, -60.0);

    r.app_frame(vec![egui::Event::PointerMoved(start)], Modifiers::NONE);
    r.app_frame(
        vec![egui::Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    r.app_frame(vec![egui::Event::PointerMoved(mid)], Modifiers::NONE);
    assert!(
        matches!(r.app.canvas.drag, Drag::Draw { .. }),
        "draw drag should be active"
    );

    // Escape goes through the production App::ui_frame keyboard lifecycle (no direct handle_keys call).
    r.app_frame(
        vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    assert!(
        matches!(r.app.canvas.drag, Drag::None),
        "Escape must cancel active drag via production keyboard handling"
    );
    r.app_frame(
        vec![egui::Event::PointerButton {
            pos: mid,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    assert_eq!(
        r.app.doc.data().loops.len(),
        loops_before,
        "cancelled draw must add no shape"
    );
    assert_eq!(
        r.app.doc.history().undo_len(),
        undo_before,
        "cancelled draw must add no undo entry"
    );
}
