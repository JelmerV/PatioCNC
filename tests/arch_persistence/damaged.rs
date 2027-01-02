//! Project files that are damaged or were changed by another program: a part of the text that a rule for PutiaCNC files cannot read
//! refuses the file. Read past, it was an air cut that became a cut, or a group or tab lost without a word.
use super::{from_putia, root, value};
use patiocnc_core::load_project_with_report;
use patiocnc_core::persistence::{Note, CURRENT_VERSION};
use serde_json::{json, Value};

/// A PutiaCNC project whose cuts are air cuts.
fn air_cut() -> Value {
    let mut v = value(
        &std::fs::read_to_string(root().join("tests/data/outside_holes.project.json")).unwrap(),
    );
    from_putia(&mut v);
    v["data"]["job"]["air"] = json!(true);
    v
}

fn patio() -> Value {
    let mut v = air_cut();
    (v["app"], v["v"]) = (json!("patio-cnc"), json!(CURRENT_VERSION));
    v["data"]["job"].as_object_mut().unwrap().remove("air");
    v
}

fn with(mut v: Value, edit: impl FnOnce(&mut Value)) -> String {
    edit(&mut v["data"]);
    v.to_string()
}

/// `v` with the text `once` in it twice.
fn twice(v: &Value, once: &str, second: &str) -> String {
    let text = v.to_string();
    assert_eq!(text.matches(once).count(), 1, "{once}");
    text.replace(once, &format!("{once},{second}"))
}

fn refused(text: &str) -> String {
    load_project_with_report(text).expect_err(text)
}

fn cannot_be_read(text: &str, part: &str) {
    let e = refused(text);
    assert!(
        e.starts_with("Part of this project cannot be read: ") && e.contains(part),
        "{part}: {e}"
    );
    assert!(e.ends_with("The file is damaged or was changed by another program."));
}

/// Every operation of the project `text` is an air cut; its groups and notes.
fn opens(text: &str) -> (usize, Vec<Note>) {
    let (f, notes) = load_project_with_report(text).unwrap();
    assert!(f.data.ops.iter().all(|o| o.p.air), "{text}");
    (f.data.parts.len(), notes)
}

#[test]
fn a_group_number_that_cannot_be_read_refuses_the_file() {
    let bad = [
        json!(1.0),
        json!(1.5),
        json!("1"),
        json!(1u64 << 63),
        json!(true),
        json!([1]),
    ];
    for ug in bad {
        for (v, place) in [(air_cut(), "PutiaCNC"), (patio(), "PatioCNC")] {
            let text = with(v, |d| d["loops"][0]["ug"] = ug.clone());
            let e = refused(&text);
            assert!(e.contains("loops.ug: "), "{place} {ug}: {e}");
            cannot_be_read(&text, "loops.ug: ");
        }
        // also in a Part
        let text = with(air_cut(), |d| {
            let mut l = d["loops"][0].clone();
            l["ug"] = ug.clone();
            l["id"] = json!(901);
            d["parts"] = json!([{"id": 900, "name": "P", "loops": [l]}]);
            d["instances"] = json!([{"id": 902, "part": 900, "x": 0.0, "y": 0.0}]);
        });
        cannot_be_read(&text, "loops.ug: ");
    }
    let mut v = air_cut();
    v["data"]["loops"][0]["ug"] = json!(1);
    cannot_be_read(&twice(&v, r#""ug":1"#, r#""ug":1"#), "duplicate field `ug`");
}

#[test]
fn a_group_number_that_can_be_read_does_not_touch_the_air_cut() {
    for (ug, groups) in [(json!(1), 1), (json!(-1), 1), (Value::Null, 0)] {
        let text = with(air_cut(), |d| {
            for l in d["loops"].as_array_mut().unwrap() {
                l["ug"] = ug.clone();
            }
        });
        assert_eq!(opens(&text), (groups, vec![]), "{ug}");
    }
}

#[test]
fn an_air_cut_that_is_not_a_flag_refuses_the_file() {
    for air in [
        json!(1),
        json!(0),
        json!("true"),
        Value::Null,
        json!([true]),
    ] {
        cannot_be_read(&with(air_cut(), |d| d["job"]["air"] = air), "job.air: ");
    }
    let once = r#""air":true"#;
    for second in [once, r#""air":false"#] {
        let text = twice(&air_cut(), once, second);
        cannot_be_read(&text, "job.air: duplicate field `air`");
    }
    assert_eq!(opens(&air_cut().to_string()), (0, vec![]));
}

/// Tabs held by a shape's place in the list are named in a note; a file whose tabs cannot be read for that is refused.
#[test]
fn tabs_that_hold_on_to_no_shape_are_noticed() {
    let tabs = |v: Value, t: Value| with(v, |d| d["ops"][0]["p"]["tabPts"] = json!([t]));
    for old in [
        json!({"l": 0, "u": 0.5, "v": 0.0}),
        json!({"l": 0, "s": 0, "u": 0.5, "v": 0.0}),
    ] {
        let (_, notes) = opens(&tabs(air_cut(), old.clone()));
        assert!(matches!(&notes[..], [Note::OldTabs(n)] if n.len() == 1));
        assert!(refused(&tabs(patio(), old)).contains("(tabPts.l)"));
    }
    // a tab written as a list is none
    let list = tabs(air_cut(), json!([1, 0.5, 0.0]));
    if let Err(e) = load_project_with_report(&list) {
        assert!(e.contains("expected struct TabPt"), "{e}");
    } else {
        panic!("a tab written as a list was read past");
    }
}

/// What the data itself cannot be read from is refused before the rules look at the text.
#[test]
fn lists_and_keys_given_twice_refuse_the_file() {
    let v = air_cut();
    let texts = [
        with(v.clone(), |d| d["job"] = json!([5, true])),
        with(v.clone(), |d| d["parts"] = Value::Null),
        with(v.clone(), |d| {
            let list = json!([9, 1, 1, null, null, null, null, null, null, null, null, null]);
            d["loops"].as_array_mut().unwrap().push(list);
        }),
        // `op` has another name in PutiaCNC's files; both at once is the same key twice
        with(v.clone(), |d| {
            d["loops"][0]["op"] = json!(1);
            d["loops"][0]["ops"] = json!([1]);
        }),
        v.to_string()
            .replace(r#""job":{"#, r#""job":{"safe":5},"job":{"#),
        twice(&v, r#""app":"putia-cnc""#, r#""app":"patio-cnc""#),
        v.to_string().replacen('{', r#"{"v":2,"#, 1),
    ];
    for text in texts {
        let e = refused(&text);
        assert!(e.starts_with("Not a valid project file: "), "{e}");
    }
    // without the name of a program it is nobody's
    let mut none = v.clone();
    none.as_object_mut().unwrap().remove("app");
    assert!(refused(&none.to_string()).contains("missing field `app`"));
    let mut other = v;
    other["app"] = json!("PutiaCNC");
    assert_eq!(
        refused(&other.to_string()),
        "This is not a PatioCNC project file."
    );
}
