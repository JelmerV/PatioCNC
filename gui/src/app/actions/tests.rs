//! The action list's contract: its order, its keys, its labels, steps and the keyboard.
use super::*;

#[test]
fn the_list_is_in_the_order_of_its_ids() {
    for (i, a) in ACTIONS.iter().enumerate() {
        assert_eq!(a.id as usize, i, "{:?} is out of place", a.id);
    }
    assert_eq!(ACTIONS.last().map(|a| a.id), Some(ActionId::About));
}

#[test]
fn no_two_actions_share_a_key() {
    let mut seen: std::collections::BTreeMap<String, ActionId> = Default::default();
    for a in ACTIONS {
        for k in a.shortcuts() {
            if let Some(other) = seen.insert(k.text(), a.id) {
                panic!("{} is the key of both {other:?} and {:?}", k.text(), a.id);
            }
        }
    }
    // the steps are on Ctrl+1/2/3
    assert_eq!(key_text(action(ActionId::StepDesign)), "Ctrl+1");
    assert_eq!(key_text(action(ActionId::StepExport)), "Ctrl+3");
    for (key, id) in [
        ("Ctrl+D", ActionId::Duplicate),
        ("Ctrl+Shift+D", ActionId::DuplicateLinked),
        ("Ctrl+G", ActionId::Group),
        ("Ctrl+Shift+G", ActionId::Ungroup),
        ("Ctrl+Shift+U", ActionId::Unlink),
    ] {
        assert_eq!(seen.get(key), Some(&id), "{key}");
    }
}

#[test]
fn every_label_and_tip_is_a_translation_key() {
    // an overlay's toggle takes its label from the overlay's switch, marked there
    let keys: std::collections::BTreeSet<String> = [
        (include_str!("../actions.rs"), "actions.rs"),
        (
            include_str!("../../canvas/overlays/mod.rs"),
            "canvas/overlays/mod.rs",
        ),
    ]
    .into_iter()
    .flat_map(|(src, file)| patiocnc_core::i18n_tools::scan_source(src, file))
    .map(|f| f.key)
    .collect();
    // a registered tool's label is marked where its descriptor is (`patiocnc_core::tools`), checked by the core's i18n test
    for a in ACTIONS.iter().filter(|a| a.tool.is_none()) {
        for t in [Some(a.label), a.short, a.tip].into_iter().flatten() {
            assert!(
                keys.contains(t),
                "{t:?} of {:?} is not marked with n_()",
                a.id
            );
        }
    }
}

#[test]
fn an_action_of_another_step_switches_there_and_a_disabled_one_does_nothing() {
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.ui.step = Step::Operations;
    a.run_action(&ctx, ActionId::ToolRect);
    assert_eq!((a.ui.step, a.canvas.mode), (Step::Design, Mode::Rect));
    a.ui.step = Step::Export;
    a.run_action(&ctx, ActionId::MirrorX); // nothing selected
    assert_eq!(
        a.ui.step,
        Step::Export,
        "a disabled action does not switch step"
    );
    a.run_action(&ctx, ActionId::Fit);
    assert_eq!(a.ui.step, Step::Export, "Any does not switch");
    a.run_action(&ctx, ActionId::StepOperations);
    assert_eq!(a.ui.step, Step::Operations);
}

#[test]
fn keys_run_their_action_and_letters_wait_while_tabs_are_placed() {
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let press = |a: &mut App, key: Key, mods: Modifiers| {
        let input = egui::RawInput {
            events: vec![
                egui::Event::ModifiersChanged(mods),
                egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                },
            ],
            ..Default::default()
        };
        let _ = crate::headless::run_pass(&ctx, input, |ctx| a.action_keyboard(ctx));
    };
    press(&mut a, Key::Num3, Modifiers::COMMAND);
    assert_eq!(a.ui.step, Step::Export);
    press(&mut a, Key::R, Modifiers::NONE);
    assert_eq!((a.ui.step, a.canvas.mode), (Step::Design, Mode::Rect));
    a.canvas.tab_edit = Some(patiocnc_core::ids::OperationId::from_wire(1).unwrap());
    press(&mut a, Key::E, Modifiers::NONE);
    assert_eq!(
        a.canvas.mode,
        Mode::Rect,
        "letters are off while tabs are placed"
    );
    press(&mut a, Key::Num2, Modifiers::COMMAND);
    assert_eq!(a.ui.step, Step::Operations, "Ctrl keys still work");
    a.canvas.tab_edit = None;
    press(&mut a, Key::K, Modifiers::COMMAND);
    assert!(a.ui.commands.open);
}

/// Ctrl+S was ignored without a word while a field had the keyboard. The field gives up what was typed first, then the project is saved.
#[test]
fn saving_works_from_a_field_and_takes_what_was_typed() {
    let dir = std::env::temp_dir().join(format!("patiocnc-field-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("job.patio");
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.doc.set_path(path.display().to_string());
    let mut width = a.doc.data().stock.w;
    let field = egui::Id::unique("a field");
    let mut text = String::new();
    let mut frame = |a: &mut App, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&ctx, input, |ui| {
            a.action_keyboard(ui.ctx());
            let r = ui.add(egui::TextEdit::singleline(&mut text).id(field));
            if r.lost_focus() {
                width = text.parse().unwrap();
                a.edit(None, |d| d.stock.w = width);
            }
        });
    };
    frame(&mut a, vec![]);
    ctx.memory_mut(|m| m.request_focus(field));
    frame(&mut a, vec![]);
    frame(&mut a, vec![egui::Event::Text("321".into())]);
    let save = egui::Event::Key {
        key: Key::S,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    frame(&mut a, vec![save]);
    frame(&mut a, vec![]);
    let saved = std::fs::read_to_string(&path).expect("the project is saved");
    let saved = patiocnc_core::load_project(&saved).unwrap().data;
    assert_eq!(saved.stock.w, 321.0);
    // the field has the keyboard again: what is typed on goes there, not to the drawing
    assert!(ctx.text_edit_focused());
    frame(&mut a, vec![egui::Event::Text("5".into())]);
    assert_eq!(text, "3215");
    let _ = std::fs::remove_dir_all(&dir);
}
