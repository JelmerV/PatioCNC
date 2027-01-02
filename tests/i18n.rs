//! The translation files match the code: the template lists every text, no translation has a text the code lacks, placeholders agree.
use patiocnc_core::i18n::{self, tr, tr_f, tr_n};
use patiocnc_core::i18n_tools::{check, scan, template_json, uses};
use std::collections::HashMap;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_template_lists_every_text_in_the_code() {
    let found = scan(&root(), &["src", "crates/patio-verify/src", "gui/src"]);
    let want = template_json(&found);
    let have = std::fs::read_to_string(root().join("locales/template.json")).unwrap();
    assert_eq!(
        have, want,
        "locales/template.json is out of date: run `cargo run --bin patio-i18n -- extract`"
    );
}

#[test]
fn translations_have_no_stale_texts_and_agree_on_placeholders() {
    let found = scan(&root(), &["src", "crates/patio-verify/src", "gui/src"]);
    for (code, _, json) in i18n::LANGUAGES.iter().skip(1) {
        let loc: HashMap<String, String> = serde_json::from_str(json).unwrap();
        let r = check(&found, &loc);
        assert!(
            r.stale.is_empty(),
            "{code}: texts no longer in the code (run `patio-i18n sync {code}`): {:?}",
            r.stale
        );
        assert!(
            r.bad_placeholders.is_empty(),
            "{code}: placeholders differ: {:?}",
            r.bad_placeholders
        );
        assert!(
            r.bad_plurals.is_empty(),
            "{code}: a count text needs two forms, one|other: {:?}",
            r.bad_plurals
        );
    }
}

/// A text with a singular and a plural goes through `tr_n` or `tr_nf` everywhere: `tr` and `tr_f` would show both forms with a bar between.
#[test]
fn a_count_text_is_never_shown_with_both_its_forms() {
    let all = uses(&root(), &["src", "crates/patio-verify/src", "gui/src"]);
    let mut wrong = Vec::new();
    for (code, _, json) in i18n::LANGUAGES.iter().skip(1) {
        let loc: HashMap<String, String> = serde_json::from_str(json).unwrap();
        let bars = |t: &str| t.matches('|').count();
        for f in all.iter().filter(|f| f.one.is_none()) {
            if loc.get(&f.key).is_some_and(|t| bars(t) != bars(&f.key)) {
                wrong.push(format!("{code} {}:{} {:?}", f.file, f.line, f.key));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A message that quotes a label ("Clear with", “Other”) must quote the words the window shows in that language, or nobody
/// finds the control it names.
#[test]
fn a_text_that_quotes_a_label_uses_the_labels_translation() {
    let quoted = |text: &str| -> Vec<String> {
        let mut parts = text.split(['"', '“', '”']).map(str::to_string);
        let mut out = Vec::new();
        while let (Some(_), Some(q)) = (parts.next(), parts.next()) {
            out.push(q);
        }
        out
    };
    let mut seen = 0;
    for (code, _, json) in i18n::LANGUAGES.iter().skip(1) {
        let loc: HashMap<String, String> = serde_json::from_str(json).unwrap();
        // the option "Other / not listed" is quoted as "Other"
        let label = |name: &str| {
            let option = format!("{name} / ");
            loc.iter()
                .find(|(k, _)| k.starts_with(&option))
                .map(|(_, v)| v.split(" / ").next().unwrap_or(v))
                .or_else(|| loc.get(name).map(String::as_str))
                .filter(|v| !v.is_empty())
        };
        for (text, done) in loc.iter().filter(|(_, v)| !v.is_empty()) {
            for name in quoted(text) {
                // a value of a file (`caps.dwell = "none"`) is no label
                if !name.starts_with(char::is_uppercase) {
                    continue;
                }
                let Some(want) = label(&name) else { continue };
                seen += 1;
                assert!(
                    done.to_lowercase().contains(&want.to_lowercase()),
                    "{code}: {name:?} is shown as {want:?}, but the text about it says {done:?}"
                );
            }
        }
    }
    assert!(seen > 40, "only {seen} quoted labels found");
}

/// The same English text used in two places shares one translation. These places need another word than the first text's: the
/// assistant's button and the finishing pass, a corner's relief and 3D relief, a joint's slot and the tool rack's, shapes
/// made to fit the stock and the view.
#[test]
fn words_with_two_meanings_have_a_text_for_each() {
    let source = |f: &str| std::fs::read_to_string(root().join(f)).unwrap();
    for (one, other, file) in [
        ("Finish", "Finishing", "src/opkind/fields.rs"),
        ("Relief", "3D relief", "gui/src/panels/project/gallery.rs"),
        ("Slot", "Rack slot", "src/setupsheet.rs"),
        ("Fit to stock", "Zoom to fit", "gui/src/zoomcard.rs"),
    ] {
        let code = source(file);
        assert!(!code.contains(&format!("(\"{one}\")")), "{file}: {one}");
        assert!(code.contains(&format!("(\"{other}\")")), "{file}: {other}");
        for (code, _, json) in i18n::LANGUAGES.iter().skip(1) {
            let loc: HashMap<String, String> = serde_json::from_str(json).unwrap();
            assert_ne!(loc[one], loc[other], "{code}: {one} and {other}");
        }
    }
}

/// What cuts is a "tool" in every text, and something is "deleted", not "removed", when its button takes it out of the project.
#[test]
fn one_word_for_one_thing() {
    let json = std::fs::read_to_string(root().join("locales/template.json")).unwrap();
    let texts: HashMap<String, String> = serde_json::from_str(&json).unwrap();
    for text in texts.keys() {
        assert!(!text.to_lowercase().contains("cutter"), "say tool: {text}");
        for thing in ["sheet", "clamp", "slot", "backdrop", "3D model", "picture"] {
            for start in ["Remove ", "Remove the ", "Remove this "] {
                let wrong = text.starts_with(&format!("{start}{thing}"));
                assert!(!wrong, "say Delete: {text}");
            }
        }
    }
}

// the only test that changes the language (the setting is global to the process)
#[test]
fn languages_switch_and_fall_back_to_english() {
    i18n::set_language("en");
    assert_eq!(tr("Copies"), "Copies");
    assert_eq!(
        tr_n(1, "{n} shape selected.", "{n} shapes selected."),
        "1 shape selected."
    );
    assert_eq!(
        tr_n(3, "{n} shape selected.", "{n} shapes selected."),
        "3 shapes selected."
    );
    for (code, copies, one, many) in [
        (
            "nl",
            "Kopieën",
            "1 vorm geselecteerd.",
            "3 vormen geselecteerd.",
        ),
        ("de", "Kopien", "1 Form ausgewählt.", "3 Formen ausgewählt."),
    ] {
        i18n::set_language(code);
        assert_eq!(i18n::language(), code);
        assert_eq!(tr("Copies"), copies);
        assert_eq!(tr_n(1, "{n} shape selected.", "{n} shapes selected."), one);
        assert_eq!(tr_n(3, "{n} shape selected.", "{n} shapes selected."), many);
    }
    i18n::set_language("it");
    assert_eq!(tr("Copies"), "Copie");
    assert_eq!(
        tr_n(1, "{n} shape selected.", "{n} shapes selected."),
        "1 forma selezionata."
    );
    assert_eq!(
        tr_n(3, "{n} shape selected.", "{n} shapes selected."),
        "3 forme selezionate."
    );
    assert_eq!(tr_f("shape {n}", &[("n", &4)]), "forma 4");
    // a text with no translation is shown in English
    assert_eq!(tr("A text nobody translated"), "A text nobody translated");
    // the independent checks word their refusals in the app's language through the core constructors, and in English through
    // patio-verify's own (which knows no locale table)
    {
        use patiocnc_core::verify::{atc_check, read, AtcCheck, AtcExpect, ReadBack};
        let text: Vec<String> = ["G21 G90", "T5 M6", "G0 Z5", "M30"]
            .into_iter()
            .map(String::from)
            .collect();
        let exp = || AtcExpect {
            stop_before_change: Some(true),
            length_offset: true,
            tools: vec![(5, 5)],
        };
        let run = |mut c: AtcCheck<'static>| {
            read(&text, &ReadBack::default(), &mut |f| c.fact(f));
            c.finish().unwrap_err().text
        };
        i18n::set_language(i18n::PSEUDO);
        let (app, english) = (run(atc_check(exp())), run(AtcCheck::new(exp())));
        assert_ne!(app, english, "atc_check follows the app's language");
        assert!(app.starts_with("[! "), "{app}");

        use patiocnc_core::crosscheck::{checker, Checker, Tol};
        use patiocnc_core::program::{Event, Xyz};
        let events = [Event::Rapid {
            to: Xyz::new(Some(10.0), None, None),
        }];
        let lines: Vec<String> = ["G21 G90", "G0 X20"]
            .into_iter()
            .map(String::from)
            .collect();
        let rb = ReadBack::default();
        let run = |mut c: Checker| {
            read(&lines, &rb, &mut |f| c.fact(f));
            c.finish().unwrap_err().text
        };
        let app = run(checker(&events, &[], &rb, Tol::new(&rb, 1.0)));
        let english = run(Checker::new(&events, &[], &rb, Tol::new(&rb, 1.0)));
        assert_ne!(app, english, "checker follows the app's language");
        assert!(app.starts_with("[! "), "{app}");
        i18n::set_language("en");
    }
    // the G-code file is the same in every language: its comments and the summary at its top stay English, while the
    // notes and the "What this will do" rows are in the language in use
    let data = |name: &str| {
        patiocnc_core::load_project(
            &std::fs::read_to_string(root().join(format!("tests/data/{name}.project.json")))
                .unwrap(),
        )
        .unwrap()
        .data
    };
    for name in ["imperial_center", "hardware_m0_aircut"] {
        let d = data(name);
        i18n::set_language("en");
        let en = patiocnc_core::sheets::generate(&d, patiocnc_core::Units::Metric).unwrap();
        let rows_en =
            patiocnc_core::summary::describe(&d, &en[0].out, patiocnc_core::Units::Metric);
        i18n::set_language("it");
        let it = patiocnc_core::sheets::generate(&d, patiocnc_core::Units::Metric).unwrap();
        let rows_it =
            patiocnc_core::summary::describe(&d, &it[0].out, patiocnc_core::Units::Metric);
        assert_eq!(en.len(), it.len());
        for (a, b) in en.iter().zip(&it) {
            assert_eq!(
                a.out.lines, b.out.lines,
                "{name}: the G-code depends on the language"
            );
        }
        assert!(
            rows_en.iter().zip(&rows_it).any(|(a, b)| a.text != b.text),
            "{name}: the summary rows are not translated"
        );
    }
    // the language is in the prepare key while cached notes are translated text: a cache warmed in English prepares and plans
    // again in Italian (its notes then in Italian, as without a cache), and serves the English entries again when English returns
    {
        use patiocnc_core::toolpath::{generate_cached, Cache, Cancel};
        let d = data("vcarve_circle");
        let never = Cancel::never();
        i18n::set_language("en");
        let cache = Cache::new();
        let en = generate_cached(&d, patiocnc_core::Units::Metric, &cache, &never).unwrap();
        i18n::set_language("it");
        cache.reset_counts();
        let it = generate_cached(&d, patiocnc_core::Units::Metric, &cache, &never).unwrap();
        let s = cache.stats();
        assert_eq!(
            (s.prepare_runs, s.plan_runs),
            (d.ops.len(), d.ops.len()),
            "a language change prepares and plans again: {s:?}"
        );
        let it_fresh =
            generate_cached(&d, patiocnc_core::Units::Metric, &Cache::disabled(), &never).unwrap();
        assert_eq!(it.notes, it_fresh.notes, "cached notes follow the language");
        assert_eq!(
            it.lines, en.lines,
            "the G-code does not depend on the language"
        );
        assert_ne!(it.notes, en.notes, "the notes are translated");
        i18n::set_language("en");
        cache.reset_counts();
        let back = generate_cached(&d, patiocnc_core::Units::Metric, &cache, &never).unwrap();
        assert_eq!(
            cache.stats().prepare_runs + cache.stats().plan_runs,
            0,
            "the English entries are still cached"
        );
        assert_eq!(back.notes, en.notes);
    }
    i18n::set_language("pseudo");
    assert!(tr("Copies").starts_with("[! ") && tr("Copies").ends_with(" !]"));
    assert_eq!(tr_f("shape {n}", &[("n", &4)]).matches('4').count(), 1);
    i18n::set_language("xx");
    assert_eq!(tr("Copies"), "Copies");
    i18n::set_language("en");
}
