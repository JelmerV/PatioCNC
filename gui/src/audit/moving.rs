//! Every window can be put somewhere else by its header.
use super::*;

/// A window's header shows the open hand, so a drag of it moves the window: every one of them, by as far as the pointer went.
/// (Up and down only for a window with room for it: a tall one is kept on the screen.)
#[test]
fn every_dialog_moves_with_its_header() {
    let mut problems = vec![];
    let unlisted: [(&str, Setup); 5] = [
        ("tile fill", |a| a.open_tool_window(ToolWin::TileFill)),
        ("linked offset", |a| {
            let id = a.doc.data().loops[0].id;
            a.doc.set_selection([id].into_iter().collect());
            let feature = patiocnc_core::shapes::linked::Feature::Offset {
                offset: patiocnc_core::shapes::LinkedOffset {
                    source: id,
                    distance_mm: 2.0,
                    side: patiocnc_core::shapes::OffsetSide::Outside,
                },
            };
            a.open_tool_window(ToolWin::TileFill);
            a.tools.tile_fill.open_geometry(None, feature);
        }),
        ("history", |a| a.ui.win.history = true),
        ("compare", |a| {
            a.doc.capture_saved_data();
            a.ui.win.compare = true;
        }),
        ("delete", |a| {
            let id = a.doc.data().loops[0].id;
            a.doc.set_selection([id].into_iter().collect());
            a.ui.delete_ask = Some([id].into_iter().collect());
        }),
    ];
    for (name, setup) in dialogs().into_iter().chain(unlisted) {
        let mut a = project();
        setup(&mut a);
        let ctx = egui::Context::default();
        let mut t = 0.0;
        let mut frame = |a: &mut App, events: Vec<egui::Event>| {
            t += 0.1;
            take_notes(&ctx);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1500.0, 1000.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
            let n = take_notes(&ctx).pop();
            n.and_then(|n| Some((ctx.memory(|m| m.area_rect(n.layer))?, n)))
        };
        let mut shown = None;
        // until it has its size: a long list takes some frames to get there, and the toolpath warnings grow when the checks are in
        for _ in 0..40 {
            a.finish_checks();
            shown = frame(&mut a, vec![]);
        }
        let Some((before, note)) = shown else {
            problems.push(format!("{name}: no dialog was drawn"));
            continue;
        };
        if !note.has_header {
            continue;
        }
        // towards the middle of the screen, where there is room; pressed beside the title, away from the round buttons
        let step = Pos2::new(750.0, 500.0) - before.center();
        let step = egui::vec2(10.0_f32.copysign(step.x), 10.0_f32.copysign(step.y));
        let from = Pos2::new(note.header.min.x + 50.0, note.header.center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut a, vec![egui::Event::PointerMoved(from)]);
        frame(&mut a, vec![button(from, true)]);
        for i in 1..=2 {
            frame(
                &mut a,
                vec![egui::Event::PointerMoved(from + step * i as f32)],
            );
        }
        frame(&mut a, vec![button(from + step * 2.0, false)]);
        let after = frame(&mut a, vec![]).map(|(r, _)| r.min - before.min);
        let roomy = before.height() < 700.0;
        let follows = |d: egui::Vec2| {
            let off = d - step * 2.0;
            off.x.abs() < 1.0 && (off.y.abs() < 1.0 || !roomy)
        };
        if !after.is_some_and(follows) {
            problems.push(format!(
                "{name} ({}): {before:?} dragged by {:?}, moved by {after:?}",
                note.title,
                step * 2.0
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
