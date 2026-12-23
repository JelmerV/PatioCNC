use super::*;

#[test]
fn point_variables_take_exactly_their_finite_numbers() {
    assert_eq!(
        finite_numbers::<4>("1,2,3.5,-4"),
        Some([1.0, 2.0, 3.5, -4.0])
    );
    assert_eq!(finite_numbers::<2>(" 10 , 20 "), Some([10.0, 20.0]));
    for bad in [
        "1,x,2,3,4",
        "1,2,3",
        "1,2,3,4,5",
        "1,2,3,",
        "nan,1,2,3",
        "1,inf,2,3",
        "",
        "1;2;3;4",
    ] {
        assert_eq!(finite_numbers::<4>(bad), None, "{bad:?}");
    }
}
use std::collections::BTreeSet;
use std::path::PathBuf;

fn extract_patiocnc_vars(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while let Some(pos) = text[i..].find("PATIOCNC_") {
        let start = i + pos;
        let mut end = start + "PATIOCNC_".len();
        while end < bytes.len()
            && (bytes[end].is_ascii_uppercase()
                || bytes[end].is_ascii_digit()
                || bytes[end] == b'_')
        {
            end += 1;
        }
        let name = &text[start..end];
        if name != "PATIOCNC_" && name != "PATIOCNC_SHOW_" {
            out.insert(name.to_string());
        }
        i = end;
    }
    out
}

#[test]
fn default_scenes_is_inert_and_with_applies_fields() {
    let plain = App::new(None);
    assert!(!plain.ui.win.about);
    assert!(!plain.ui.win.shortcuts);

    let scenes = Scenes {
        show_about: true,
        show_shortcuts: true,
        ..Default::default()
    };
    let with = App::with(None, &scenes);
    assert!(with.ui.win.about);
    assert!(with.ui.win.shortcuts);
}

#[test]
fn every_scene_switch_is_documented() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let scenes_src = std::fs::read_to_string(manifest.join("src/scenes.rs")).unwrap();
    // Only inspect non-test code of scenes.rs (before #[cfg(test)]).
    let prod_scenes = scenes_src
        .split("#[cfg(test)]")
        .next()
        .unwrap_or(&scenes_src);
    let in_scenes = extract_patiocnc_vars(prod_scenes);

    let docs_src = ["testing", "screenshots"]
        .map(|f| std::fs::read_to_string(manifest.join(format!("../docs/{f}.md"))).unwrap())
        .concat();
    let mut in_docs = extract_patiocnc_vars(&docs_src);
    // Expand the compact `PATIOCNC_SHOW_*` (`ABOUT`, `ALIGN`, ...) table row in the docs.
    if let Some(line) = docs_src.lines().find(|l| l.contains("`PATIOCNC_SHOW_*`")) {
        if let Some(a) = line.find('(') {
            if let Some(rel_b) = line[a + 1..].find(')') {
                let b = a + 1 + rel_b;
                for tok in line[a + 1..b].split('`').skip(1).step_by(2) {
                    let key = tok.split('=').next().unwrap_or(tok);
                    if !key.is_empty()
                        && key
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                    {
                        in_docs.insert(format!("PATIOCNC_SHOW_{key}"));
                    }
                }
            }
        }
    }

    // Variables read directly by focused non-startup modules rather than `Scenes`.
    let non_startup: BTreeSet<String> = [
        "PATIOCNC_COLOURS",
        "PATIOCNC_COMPONENT_GALLERY",
        "PATIOCNC_CONFIG_DIR",
        "PATIOCNC_DROPUP",
        "PATIOCNC_EDIT_SIZE",
        "PATIOCNC_FONTS",
        "PATIOCNC_FONT_LIST",
        "PATIOCNC_FONT_SIZE",
        "PATIOCNC_HISTORY_HOVER",
        "PATIOCNC_POINTER_MM",
        "PATIOCNC_SHOWCASE",
        "PATIOCNC_SHOWCASE_OUT",
        "PATIOCNC_THEME",
        "PATIOCNC_UPDATE_URL",
        "PATIOCNC_ZOOM",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let undocumented: Vec<_> = in_scenes.difference(&in_docs).cloned().collect();
    let mut expected_in_docs = in_scenes.clone();
    expected_in_docs.extend(non_startup);
    let unknown_in_docs: Vec<_> = in_docs.difference(&expected_in_docs).cloned().collect();

    assert!(
        undocumented.is_empty(),
        "PATIOCNC_* vars in gui/src/scenes.rs missing from the docs:\n{}",
        undocumented.join("\n")
    );
    assert!(
        unknown_in_docs.is_empty(),
        "PATIOCNC_* vars in the docs not accounted for by Scenes or non-startup modules:\n{}",
        unknown_in_docs.join("\n")
    );
}

#[test]
fn hidden_toolpaths_stay_hidden_in_the_step_the_scene_opens() {
    let scenes = |hide: Option<&str>| Scenes {
        step: Some("export".into()),
        hide: hide.map(String::from),
        ..Default::default()
    };
    let shown = |s: &Scenes| {
        let mut a = App::with(None, s);
        // what every frame does first
        a.canvas.enter_step(a.ui.step);
        a.canvas.overlays.toolpath
    };
    assert!(shown(&scenes(None)));
    assert!(!shown(&scenes(Some("machine,toolpaths"))));
}
