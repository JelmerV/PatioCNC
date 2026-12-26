use super::*;
use crate::model::OpParams;

#[test]
fn dia_format() {
    assert_eq!(fmt_dia(3.175, "in", true), "1/8\"");
    assert_eq!(fmt_dia(6.35, "in", true), "1/4\"");
    assert_eq!(fmt_dia(31.75, "in", true), "1 1/4\"");
    assert_eq!(fmt_dia(25.4, "in", true), "1\"");
    assert_eq!(fmt_dia(6.0, "mm", true), "6 mm");
    assert_eq!(fmt_dia(3.2, "mm", true), "3.2 mm");
}

#[test]
fn the_brand_library_files_import() {
    let files: Vec<(&str, &str, usize)> = BUNDLED.iter().map(|(n, j)| (*j, *n, 1usize)).collect();
    assert!(BUNDLED.len() >= 7);
    let mut l = ToolLibs::default();
    for (json, expect_name, min) in files {
        let before = l.libs.len();
        let (name, n) = l.import(json).unwrap();
        assert_eq!(name, expect_name);
        assert!(n >= min, "{} has only {} tools", name, n);
        assert_eq!(l.libs.len(), before + 1);
        let lib = l.libs.last().unwrap();
        let names: std::collections::HashSet<_> =
            lib.tools.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names.len(), n, "tool names in {} must be unique", name);
        assert!(lib.tools.iter().all(|t| (t.dia >= 1.0 || t.shape == "pen")
            && t.dia < 101.0
            && t.feed > 0.0
            && t.rpm <= 12000.0));
        assert!(
            lib.tools.iter().all(|t| t.shape != "pen"
                || (t.dia >= 0.05 && t.dia <= 5.0 && t.rpm == 0.0 && t.plunge > 0.0)),
            "{name}: a pen has a line width and no spindle"
        );
    }
    assert!(l.libs.iter().any(|lib| lib
        .tools
        .iter()
        .any(|t| t.shape == "vbit" && (t.angle - 135.0).abs() < 0.01)));
}

fn op(id: i64, tool: &str) -> Operation {
    Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(id).unwrap(),
        p: OpParams {
            kind: crate::opkind::OpKind::Outside,
            dir: "climb".into(),
            depth: 1.0,
            ramp: true,
            tool: tool.into(),
            tabs: false,
            air: false,
            surf: false,
            rest: None,
            corners: None,
            tab_n: None,
            tab_w: None,
            tab_h: None,
            tab_pts: None,
            pass_depth: None,
            lead: None,
            cslow: None,
            tool2: None,
            flat: None,
            flat_pass: None,
            flat_stock: None,
            flat_cusp: None,
            v_pass: None,
            fit: None,
            piece: None,
            d_man: false,
            r_off: false,
            f_off: false,
            r_leave: None,
            r_so: None,
            f_so: None,
            d_so: None,
            f_dir: None,
            w_leave: None,
            f_pass: None,
            helix: false,
            helix_d: None,
            helix_a: None,
            adaptive: false,
            adaptive_so: None,
            troch: false,
            troch_so: None,
            pause: None,
            custom: None,
            custom2: None,
            lift: None,
            hatch: None,
            join: None,
            repeat: None,
            dwell: None,
            preset: None,
            layers: vec![],
            flute: None,
            side: None,
            overrun: None,
            through: false,
            through_offset: None,
        },
    }
}

#[test]
fn seed_ids_are_unique_across_calls() {
    let a = seed_tools();
    let b = seed_tools();
    let mut ids: Vec<&str> = a.iter().chain(b.iter()).map(|t| t.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 2 * a.len());
}

#[test]
fn normalisation_clamps_like_the_web_app() {
    let mut t = new_tool_from(None, false, "mm");
    t.name = "x".repeat(100);
    t.flutes = 99;
    t.angle = 3.0;
    t.dia = -1.0;
    t.so = 500.0;
    t.feed = 0.0;
    t.pd = 0.0;
    t.shape = "weird".into();
    t.sys = "".into();
    normalize_tool(&mut t);
    assert_eq!(
        (
            t.name.len(),
            t.flutes,
            t.angle,
            t.so,
            t.shape.as_str(),
            t.sys.as_str()
        ),
        (60, 12, 10.0, 100.0, "flat", "mm")
    );
    assert!(t.dia >= 0.01 && t.feed >= 1.0 && t.pd >= 0.01);
}

#[test]
fn system_is_inferred_from_diameter() {
    assert_eq!(infer_sys(6.0), "mm");
    assert_eq!(infer_sys(3.175), "in");
    assert_eq!(infer_sys(6.35), "in");
    assert_eq!(infer_sys(2.4), "mm");
}

#[test]
fn library_management() {
    let mut l = ToolLibs::default();
    assert_eq!(l.current().name, "My tools");
    l.new_library();
    assert_eq!(l.current().name, "Hobby CNC");
    l.new_library();
    assert_eq!(l.current().name, "Hobby CNC (2)");
    l.rename_current("My tools"); // clashes with the first one
    assert_eq!(l.current().name, "My tools (2)");
    l.duplicate();
    assert_eq!(l.current().name, "My tools (2) copy");
    assert_eq!(l.libs.len(), 4);
    assert_eq!(l.delete_current().unwrap(), "My tools (2) copy");
    assert_eq!(l.libs.len(), 3);
    let mut one = ToolLibs::default();
    assert!(one.delete_current().is_err());
}

#[test]
fn export_import_round_trip() {
    let mut l = ToolLibs::default();
    l.current_mut().tools[0].name = "Custom".into();
    let json = l.export_current();
    assert!(json.contains("patio-cnc-tools"));
    let (name, n) = l.import(&json).unwrap();
    assert_eq!((name.as_str(), n), ("My tools (2)", seed_tools().len()));
    assert_eq!(l.current().tools[0].name, "Custom");
    assert!(l.import("{\"app\":\"other\",\"tools\":[]}").is_err());
    assert!(l.import("nonsense").is_err());
}

#[test]
fn store_round_trip_and_repair() {
    let l = ToolLibs::default();
    let back = ToolLibs::from_json(&l.to_json()).unwrap();
    assert_eq!(back.libs.len(), 1);
    let broken = r#"{"app":"patio-cnc-toollibs","v":1,"cur":"nope","libs":[{"id":"a","name":"A","tools":[]}]}"#;
    let fixed = ToolLibs::from_json(broken).unwrap();
    assert_eq!(fixed.cur, "a");
    assert_eq!(fixed.libs[0].tools.len(), seed_tools().len()); // empty library gets the starter tools
}

#[test]
fn project_merge_and_reassign() {
    let mut l = ToolLibs::default();
    let mut extra = seed_tools().remove(1);
    extra.id = "from-project".into();
    let known = l.current().tools[0].clone();
    merge_project_tools(l.current_mut(), &[extra.clone(), known]);
    assert_eq!(l.current().tools.len(), seed_tools().len() + 1); // only the unknown one was added
    let mut ops = vec![op(1, "from-project"), op(2, "gone")];
    let n = reassign_missing(&mut ops, &l.current().tools);
    assert_eq!(n, 1);
    assert_eq!(ops[0].p.tool, "from-project");
    assert_eq!(ops[1].p.tool, l.current().tools[0].id);
}

#[test]
fn hobby_set_is_sound() {
    let t = seed_tools();
    // the original starter tools come first, in their old order
    let first: Vec<&str> = t.iter().take(5).map(|x| x.name.as_str()).collect();
    assert_eq!(
        first,
        [
            "1/8″ flat end mill",
            "6 mm flat end mill",
            "1/4″ flat end mill",
            "60° V-bit (1/4″)",
            "90° V-bit (6 mm)"
        ]
    );
    let mut names: Vec<&str> = t.iter().map(|x| x.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), t.len(), "names are unique");
    for x in &t {
        let mut y = x.clone();
        normalize_tool(&mut y);
        assert_eq!(
            (y.dia, y.feed, y.plunge, y.pd, y.so, y.angle),
            (x.dia, x.feed, x.plunge, x.pd, x.so, x.angle),
            "{} is within the limits",
            x.name
        );
        assert_eq!(
            infer_sys(x.dia) == "in",
            x.sys == "in",
            "{}: the unit matches the size",
            x.name
        );
        assert!(x.plunge <= x.feed && !x.notes.is_empty(), "{}", x.name);
    }
}

#[test]
fn chip_load_estimates() {
    let mut t = seed_tools().remove(0); // 1/8" flat, 18000 rpm, 1800 mm/min, 2 flutes
    assert!((chip_load(&t).unwrap() - 1800.0 / 36000.0).abs() < 1e-12);
    assert_eq!(load_level(&t), Some(Load::Good));
    t.feed = 100.0;
    assert_eq!(load_level(&t), Some(Load::Light));
    t.feed = 4000.0;
    assert_eq!(load_level(&t), Some(Load::Heavy));
    t.rpm = 0.0;
    assert!(chip_load(&t).is_none() && load_level(&t).is_none());
    // 3.175 mm wide, 40 % stepover, 1.5 mm deep, 1800 mm/min
    let t = seed_tools().remove(0);
    assert!((removal_rate(&t) - 1800.0 * 3.175 * 0.4 * 1.5).abs() < 1e-9);
    // every tool of the default library is in a sensible range
    for t in seed_tools() {
        assert_eq!(load_level(&t), Some(Load::Good), "{}", t.name);
    }
}

#[test]
fn every_shape_has_a_group() {
    for (k, _) in SHAPES {
        assert!(category(k).0 <= 5, "{k}");
    }
    assert_ne!(category("vbit").1, category("flat").1);
}
