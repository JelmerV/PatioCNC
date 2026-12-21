use super::*;

/// The header laid out in a window `w` wide in the current language, in `step`, with the toolpaths out of date in
/// `Operations` (so it has its Generate button).
fn layout(w: f32, step: Step, scale: f32) -> HeaderLayout {
    let ctx = crate::fields::number::tests::styled(scale * crate::theme::DEFAULT_FONT_SIZE);
    let mut app = App::new(None);
    app.doc.replace(
        patiocnc_core::load_project(include_str!(
            "../../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap(),
        String::new(),
    );
    app.doc
        .set_path("A sign with a rather long project name.patio".into());
    app.ui.step = step;
    for n in 0..3 {
        if step == Step::Operations {
            app.tp.state.gen_pending = true;
        }
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 800.0))),
            time: Some(n as f64 * 0.1),
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&ctx, input, |ui| app.ui_frame(ui));
    }
    ctx.data(|d| d.get_temp::<HeaderLayout>(egui::Id::unique("header_layout")))
        .expect("the header was drawn")
}

fn check_language(code: &str) {
    patiocnc_core::i18n::set_language(code);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for w in [1440.0, 1354.0, 960.0, 760.0, 680.0] {
            for step in STEPS {
                let l = layout(w, step, scale);
                let what = format!("{w} px, {step:?}, {scale}× [{code}]");
                // left to right, without overlapping: menus (or ☰), Undo/Redo, name | steps | palette button, Generate, Checks, Export | toggles
                let left_end = [l.menus, l.burger, l.undo, l.name]
                    .into_iter()
                    .flatten()
                    .map(|r| r.max.x)
                    .fold(0.0, f32::max);
                assert!(
                    left_end <= l.steps.min.x,
                    "the left of the header runs into the step tabs at {what}: {l:?}"
                );
                let mut x = l.steps.max.x;
                for r in [l.command_center, l.generate, Some(l.checks), Some(l.export)]
                    .into_iter()
                    .flatten()
                {
                    assert!(r.min.x >= x, "overlap right of the steps at {what}: {l:?}");
                    x = r.max.x;
                }
                assert!(
                    x <= l.controls.min.x && l.controls.max.x <= w + 0.5,
                    "the right of the header runs into the window buttons at {what}: {l:?}"
                );
                assert!(
                    l.menus.is_some() != l.burger.is_some(),
                    "the menus are either in a row or under ☰ at {what}"
                );
                assert_eq!(
                    (l.left.is_some(), l.right.is_some()),
                    patiocnc_core::workflow::panels(step)
                );
                assert!(l.checks.is_positive() && l.export.is_positive());
                if l.menus.is_some() {
                    assert!(
                        l.undo.is_some() && l.name.is_some() && l.command_center.is_some(),
                        "menus should fold first at {what}: {l:?}"
                    );
                }
                if w >= 1440. && code == "en" && scale == 1.0 {
                    assert!(
                        l.menus.is_some()
                            && l.undo.is_some()
                            && l.name.is_some()
                            && l.command_center.is_some(),
                        "a wide window folds nothing at {what}: {l:?}"
                    );
                }
                if w >= 1354. && code == "en" && scale == 1.0 {
                    // the menus may fold here, but never the actions: Generate and a labelled Export stay
                    assert_eq!(
                        l.generate.is_some(),
                        step == Step::Operations,
                        "Generate shows while Operations is stale at {what}: {l:?}"
                    );
                    assert!(
                        l.export.width() > crate::theme::button::LARGE + 1.0,
                        "Export is a labelled button, not the icon, at {what}: {l:?}"
                    );
                }
                if w >= 1440. && code == "en" && scale == 1.0 {
                    // at 1440 the menus and name already push the tabs right; a full-HD window centres them
                    let wide = layout(1920.0, step, 1.0);
                    assert!(
                        (wide.steps.center().x - 960.0).abs() < 1.0,
                        "the step tabs stay centred while there is room ({step:?}): {wide:?}"
                    );
                }
            }
        }
    }
}

/// The child process of `the_header_fits_every_width_and_language`.
#[test]
fn header_in_one_language() {
    if let Ok(code) = std::env::var("PATIOCNC_HEADER_LANG") {
        check_language(&code);
    }
}

#[test]
fn the_header_fits_every_width_and_language() {
    let exe = std::env::current_exe().unwrap();
    for code in ["en", "it", "pseudo"] {
        let out = std::process::Command::new(&exe)
            .args([
                "--exact",
                "csd::tests::header_in_one_language",
                "--nocapture",
            ])
            .env("PATIOCNC_HEADER_LANG", code)
            .env(
                "PATIOCNC_CONFIG_DIR",
                std::env::temp_dir().join(format!("patio-header-test-{code}")),
            )
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{code}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// A focused text field gets a ring in the focus colour: egui alone outlines it in the light text-on-accent colour.
#[test]
fn a_focused_field_gets_the_focus_ring() {
    let t = crate::theme::for_mode(
        "light",
        crate::theme::Colours::Brand,
        &crate::theme::Desktop::default(),
    );
    let k = t.tokens();
    let ctx = egui::Context::default();
    crate::theme::apply_style(&ctx, &t);
    let id = egui::Id::unique("field");
    let mut text = String::from("12");
    let mut run = || {
        crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                crate::theme::components::field(ui, egui::TextEdit::singleline(&mut text).id(id));
            });
            ctx.memory_mut(|m| m.request_focus(id));
            focus_ring(&ctx);
        })
    };
    run();
    let out = run();
    let ring = out.shapes.iter().any(|c| match &c.shape {
        egui::Shape::Rect(r) => {
            r.stroke.color == k.focus && r.stroke.width == crate::theme::stroke::FOCUS
        }
        _ => false,
    });
    assert!(ring, "no focus ring painted");
}
