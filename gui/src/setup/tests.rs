use super::*;

/// What an interrupted first start leaves on disk is still the app's own; one change by the person makes it theirs.
#[test]
fn only_untouched_defaults_may_be_replaced() {
    let mut a = App::new(None);
    assert!(only_defaults(&a.libs));
    a.save_machines();
    a.save_tool_libs();
    assert!(only_defaults(&App::new(None).libs));

    a.libs.tool_libs.current_mut().tools[3].feed += 1.0;
    a.save_tool_libs();
    assert!(!only_defaults(&App::new(None).libs));

    a.libs.tool_libs = Default::default();
    a.save_tool_libs();
    assert!(only_defaults(&App::new(None).libs));
    a.libs.machines.list[0].x += 1.0;
    a.save_machines();
    assert!(!only_defaults(&App::new(None).libs));
}

#[test]
fn existing_configuration_survives_setup_and_restart() {
    let mut a = App::new(None);
    a.apply_setup(wiz(true, false));
    a.save_machines();
    a.save_tool_libs();
    let id = a.libs.machines.def.clone();
    let old = a.libs.tool_libs.current().tools.len();
    let mut b = App::new(None);
    let replace = only_defaults(&b.libs);
    assert!(!replace);
    b.apply_setup(wiz(replace, true));
    b.save_machines();
    b.save_tool_libs();
    let c = App::new(None);
    assert!(c.libs.machines.get(&id).is_some());
    assert_ne!(c.libs.machines.def, id);
    assert_eq!(c.libs.tool_libs.libs.len(), 2);
    assert_eq!(c.libs.tool_libs.libs[0].tools.len(), old);
}

fn wiz(first: bool, inches: bool) -> Wizard {
    let mut w = Wizard::default();
    w.start(first);
    w.inches = inches;
    w.machine.name = "Shop router".into();
    w.machine.x = 800.0;
    w.tools.ball = true;
    w
}

/// The brand panel paints its texts straight on a panel of fixed width, which cuts off what is longer.
#[test]
fn the_brand_panel_holds_its_texts_in_every_language() {
    let ctx = egui::Context::default();
    crate::theme::apply_fonts(&ctx, false);
    let _ = crate::headless::run_pass(&ctx, Default::default(), |_| {});
    let font = egui::FontId::proportional(crate::theme::DEFAULT_FONT_SIZE);
    for (code, _, json) in patiocnc_core::i18n::LANGUAGES {
        let loc: std::collections::HashMap<String, String> =
            serde_json::from_str(json).unwrap_or_default();
        for (left, text) in [
            (
                28.0,
                "Design and CAM software\nfor CNC routers.\nFrom design to machining.",
            ),
            (56.0, "Draw or import shapes"),
            (56.0, "See the toolpath in 3D"),
            (56.0, "Catch mistakes early"),
        ] {
            let shown = loc.get(text).map_or(text, String::as_str).to_string();
            let p = ctx.debug_painter();
            let w = p
                .layout_no_wrap(shown.clone(), font.clone(), Color32::WHITE)
                .size()
                .x;
            assert!(
                left + w <= BRAND_W - 6.0,
                "{code}: {shown:?} is {w:.0} wide"
            );
        }
    }
}

#[test]
fn first_run_replaces_the_defaults_and_leaves_the_project_unmodified() {
    let mut a = App::new(None);
    a.doc.clear_dirty();
    a.apply_setup(wiz(true, false));
    assert_eq!(a.libs.machines.list.len(), 1);
    assert_eq!(
        a.libs.machines.resolve(&a.libs.machines.def).name,
        "Shop router"
    );
    assert_eq!(a.doc.data().machine.as_ref().map(|m| m.x), Some(800.0));
    assert!(!a.libs.tool_libs.current().tools.is_empty());
    assert_eq!(
        a.doc.data().tools.len(),
        a.libs.tool_libs.current().tools.len()
    );
    assert!(!a.doc.dirty() && !a.ui.imperial);
}

#[test]
fn a_catalogue_machine_ends_up_on_the_project() {
    let mut a = App::new(None);
    let mut w = wiz(true, false);
    let i = patiocnc_core::setup::catalog()
        .iter()
        .position(|c| c.maker == "NymoLabs" && c.model == "NBS-6050 PRO")
        .unwrap();
    w.pick_machine(i);
    a.apply_setup(w);
    let m = a.doc.data().machine.as_ref().unwrap();
    assert_eq!(m.name, "NymoLabs NBS-6050 PRO");
    assert_eq!(
        (m.x, m.y, m.z, m.rapid, m.rpm_max),
        (615.0, 504.0, 117.0, 6221.0, Some(30000.0))
    );
    assert!(m.notes.contains("nymolabs.com"));
}

#[test]
fn the_tx35_is_found_and_brings_its_own_post_to_the_project() {
    let i = matches("tx35")[0];
    assert_eq!(matches("TX-35 atc"), [i]);
    let mut w = wiz(true, true);
    w.pick_machine(i);
    assert_eq!(post_name(&w.machine), "TX-35 ATC");
    // what the last step says is what the machine gets
    assert!(w.inches && !w.in_inches());
    let mut other = wiz(true, true);
    other.pick_machine(i);
    other.machine.post = "builtin:mach".into();
    assert!(other.in_inches(), "a built-in post writes both");
    let mut a = App::new(None);
    a.apply_setup(w);
    let m = a.doc.data().machine.as_ref().unwrap();
    assert_eq!(
        (m.name.as_str(), m.post.as_deref()),
        ("TX-35 ATC", Some("local"))
    );
    assert!(m.post_package.is_some());
    assert_eq!(a.doc.data().post_name(), "TX-35 ATC");
    assert!(!a.ui.imperial, "its post writes millimetres only");
    // changing to a machine that is not listed leaves its post behind
    let mut w = wiz(true, false);
    w.pick_machine(i);
    w.pick_other();
    assert_eq!(w.machine.post, "builtin:grbl");
    assert!(w.machine.base.is_none());
}

#[test]
fn going_back_to_other_restores_a_size_class() {
    let mut w = wiz(true, false);
    w.pick_machine(0);
    assert!(w.pick.is_some() && !w.maker.is_empty());
    w.pick_other();
    assert!(w.pick.is_none() && w.maker.is_empty() && w.machine.notes.is_empty());
    assert_eq!(w.machine.x, PRESETS[w.preset].x);
}

#[test]
fn the_machine_search_takes_words_of_maker_and_model() {
    let all = matches("").len();
    assert_eq!(all, setup::catalog().len());
    let c = &setup::catalog()[0];
    let hits = matches(&format!("{} {}", c.maker.to_uppercase(), c.model));
    assert!(hits.contains(&0));
    assert!(hits.len() < all);
    assert!(matches("zzzz-no-such-machine").is_empty());
    // words in any order
    assert!(matches(&format!("{} {}", c.model, c.maker)).contains(&0));
}

#[test]
fn the_controller_step_offers_the_built_ins_and_the_machine_gets_builtin_name() {
    let c = controller_choices();
    assert_eq!(
        c.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
        [
            "builtin:grbl",
            "builtin:grblhal",
            "builtin:fluidnc",
            "builtin:mach",
            "builtin:marlin"
        ]
    );
    assert_eq!(c[3].1, "Mach3 / LinuxCNC");
    // a fresh assistant starts on GRBL; a catalogue machine brings its own
    assert_eq!(wiz(true, false).machine.post, "builtin:grbl");
    let mut w = wiz(true, false);
    w.pick_machine(0);
    assert!(
        Dialect::from_ref(&w.machine.post).is_some(),
        "{}",
        w.machine.post
    );
    // picking an entry of the combo (what `selectable_value` does with the choice) and finishing
    for (post, name) in c {
        let mut a = App::new(None);
        let mut w = wiz(true, false);
        w.machine.post = post.clone();
        assert_eq!(post_name(&w.machine), name);
        // going back to a size class keeps the controller
        w.pick_other();
        assert_eq!(w.machine.post, post);
        a.apply_setup(w);
        assert_eq!(
            a.libs
                .machines
                .resolve(&a.libs.machines.def)
                .post
                .as_deref(),
            Some(post.as_str())
        );
        assert_eq!(
            a.doc
                .data()
                .machine
                .as_ref()
                .and_then(|m| m.post.as_deref()),
            Some(post.as_str())
        );
        assert_eq!(a.doc.data().post_name(), name);
    }
}

#[test]
fn running_it_again_only_adds() {
    let mut a = App::new(None);
    let (m0, l0) = (a.libs.machines.list.len(), a.libs.tool_libs.libs.len());
    let old_tools = a.libs.tool_libs.current().tools.len();
    a.apply_setup(wiz(false, true));
    assert_eq!(a.libs.machines.list.len(), m0 + 1);
    assert_eq!(a.libs.tool_libs.libs.len(), l0 + 1);
    assert_eq!(
        a.libs.tool_libs.libs[0].tools.len(),
        old_tools,
        "the old library is untouched"
    );
    assert!(
        a.ui.imperial
            && a.libs
                .tool_libs
                .current()
                .tools
                .iter()
                .any(|t| t.name.contains('″'))
    );
    assert!(a.doc.dirty());
}

#[test]
fn failed_library_save_does_not_mark_setup_complete() {
    let mut app = App::new(None);
    let path = crate::toolmgr::config_dir()
        .unwrap()
        .join("tool-libraries.json");
    std::fs::create_dir_all(path).unwrap();
    app.ui.setup.start(true);
    assert!(!app.finish_setup());
    assert_ne!(crate::prefs::load().setup_done, Some(true));
}

#[test]
fn applying_setup_persists_both_choices_and_completion() {
    let mut app = App::new(None);
    app.ui.setup = wiz(true, true);
    assert!(app.finish_setup());
    assert_eq!(crate::prefs::load().setup_done, Some(true));
    let restarted = App::new(None);
    assert_eq!(restarted.libs.machines.list[0].name, "Shop router");
    assert_eq!(
        app.libs.tool_libs.current().tools.len(),
        restarted.libs.tool_libs.current().tools.len()
    );
}
