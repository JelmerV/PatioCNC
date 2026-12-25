//! Feeds and speeds by material: what the Suggest button does, end to end.
use patiocnc_core::feeds::{self, Rigidity};
use patiocnc_core::model::{CustomFeeds, ProjectFile};
use patiocnc_core::{generate, load_project, Units};

fn project() -> ProjectFile {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/outside_holes.project.json");
    load_project(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn a_suggestion_put_into_an_operation_is_what_the_gcode_runs() {
    let mut f = project();
    f.data.stock.cut = "hardwood".into();
    let tool = f
        .data
        .tools
        .iter()
        .find(|t| t.id == f.data.ops[0].p.tool)
        .unwrap()
        .clone();
    let s = feeds::suggest(&f.data.stock.cut, &tool, Rigidity::Light, None).unwrap();
    f.data.ops[0].p.custom = Some(CustomFeeds {
        rpm: Some(s.rpm),
        feed: Some(s.feed),
        plunge: Some(s.plunge),
        so: Some(s.so),
    });
    f.data.ops[0].p.pass_depth = Some(s.pass);
    let out = generate(&f.data, Units::Metric).unwrap();
    let text = out.lines.join("\n");
    assert!(
        text.contains(&format!("S{}", s.rpm)),
        "spindle {}: {}",
        s.rpm,
        text.lines().find(|l| l.contains("M3")).unwrap_or("")
    );
    assert!(text.contains(&format!("F{}", s.feed)), "feed {}", s.feed);
    assert!(
        text.contains(&format!("F{}", s.plunge)),
        "plunge {}",
        s.plunge
    );
    // hardwood takes lighter cuts than the tool's own values for soft wood
    let own = generate(&project().data, Units::Metric)
        .unwrap()
        .lines
        .join("\n");
    assert_ne!(text, own);
}

/// A V-carve takes the suggested pass of its V-bit: in aluminium it goes down in steps no deeper than that, to the same depth.
#[test]
fn a_v_carve_goes_down_in_the_suggested_passes() {
    use patiocnc_core::opkind::OpKind as K;
    assert!([K::Drill, K::Inlay, K::Plug, K::Photo]
        .iter()
        .all(|k| !k.suggestion_sets_pass()));
    assert!(K::VCarve.suggestion_sets_pass());
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/vcarve_circle.project.json");
    let mut d = load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data;
    let tool = d
        .tools
        .iter()
        .find(|t| t.id == d.ops[0].p.tool)
        .unwrap()
        .clone();
    // the depths of the program's cuts, deepest last
    let depths = |d: &patiocnc_core::model::ProjectData| {
        let out = generate(d, Units::Metric).unwrap();
        let mut z: Vec<i64> = out
            .moves
            .iter()
            .filter(|m| m.cut && m.to[2] < 0.0)
            .map(|m| (-m.to[2] * 1000.0).round() as i64)
            .collect();
        z.sort_unstable();
        z.dedup();
        z
    };
    let before = depths(&d);
    let s = feeds::suggest("aluminium", &tool, Rigidity::Light, None).unwrap();
    assert!(s.pass < tool.pd, "{s:?}");
    d.ops[0].p.pass_depth = Some(s.pass);
    let after = depths(&d);
    assert_eq!(before.last(), after.last(), "the carve is as deep as drawn");
    let first = (s.pass * 1000.0).round() as i64;
    assert!(
        after.contains(&first) && !before.contains(&first),
        "{after:?}"
    );
}

/// The end mill that clears a V-carve's floor gets its own suggested pass, not that of the V-bit; a photo has no pass to fill in.
#[test]
fn each_tool_of_a_v_carve_gets_its_own_pass() {
    use patiocnc_core::opkind::OpKind as K;
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/vcarve_circle.project.json");
    let mut d = load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data;
    let v = d.tools.iter().find(|t| t.id == d.ops[0].p.tool).unwrap();
    let v = v.clone();
    let mut mill = v.clone();
    (mill.id, mill.shape) = ("mill".into(), "flat".into());
    (mill.dia, mill.pd, mill.tip) = (6.0, 3.0, 0.0);
    d.tools.push(mill.clone());
    let suggested = |p: &mut patiocnc_core::model::OpParams, second| {
        feeds::apply(p, "softwood", (Some(&v), second), Rigidity::Light, None)
    };
    // without a floor to clear there is only the V-bit's
    let mut p = d.ops[0].p.clone();
    assert!(suggested(&mut p, None));
    let of_v = feeds::suggest("softwood", &v, Rigidity::Light, None).unwrap();
    assert_eq!((p.pass_depth, p.flat_pass), (Some(of_v.pass), None));
    assert!(p.custom.is_some() && p.custom2.is_none());
    // with one, the mill clears in its own 3 mm steps, also with a V-bit that takes much less
    (p.tool2, p.flat) = (Some("mill".into()), Some(2.0));
    assert!(suggested(&mut p, Some(&mill)));
    assert!(of_v.pass < 3.0, "{of_v:?}");
    assert_eq!((p.pass_depth, p.flat_pass), (Some(of_v.pass), Some(3.0)));
    assert_eq!(p.vcarve_clear_pass(&mill), 3.0);
    // never past the mill's own Max pass, which is what the generator holds it to
    let mut fine = mill.clone();
    fine.pd = 1.0;
    assert!(suggested(&mut p, Some(&fine)));
    assert_eq!(p.flat_pass, Some(1.0));
    let mut photo = d.ops[0].p.clone();
    photo.kind = K::Photo;
    assert!(suggested(&mut photo, None));
    assert_eq!(photo.pass_depth, d.ops[0].p.pass_depth);
}

#[test]
fn material_and_rigidity_are_saved_and_old_projects_have_none() {
    let mut f = project();
    assert!(
        f.data.stock.cut.is_empty(),
        "an old project has no material"
    );
    let before = serde_json::to_string(&f).unwrap();
    assert!(
        !before.contains("\"cut\":\"") && !before.contains("rigid"),
        "nothing saved while unset"
    );
    f.data.stock.cut = "plywood".into();
    if let Some(m) = f.data.machine.as_mut() {
        m.rigid = "medium".into();
    }
    let back = load_project(&serde_json::to_string(&f).unwrap()).unwrap();
    assert_eq!(back.data.stock.cut, "plywood");
    if f.data.machine.is_some() {
        assert_eq!(back.data.machine.as_ref().unwrap().rigid, "medium");
    }
    assert_eq!(
        Rigidity::parse(&back.data.machine.map(|m| m.rigid).unwrap_or_default()),
        if f.data.machine.is_some() {
            Rigidity::Medium
        } else {
            Rigidity::Light
        }
    );
    // the material does not change what a project makes until Suggest is used
    let mut g = project();
    g.data.stock.cut = "aluminium".into();
    assert_eq!(
        generate(&g.data, Units::Metric).unwrap().lines,
        generate(&project().data, Units::Metric).unwrap().lines
    );
}

#[test]
fn every_bundled_cutter_gets_a_suggestion_in_every_material() {
    let mut libs = patiocnc_core::toollib::ToolLibs::default();
    for (_, json) in patiocnc_core::toollib::BUNDLED.iter() {
        let _ = libs.import(json);
    }
    let mut n = 0;
    for l in &libs.libs {
        for t in l.tools.iter().filter(|t| t.shape != "pen") {
            for m in feeds::MATERIALS.iter() {
                for r in [Rigidity::Light, Rigidity::Heavy] {
                    let s = feeds::suggest(m.id, t, r, None)
                        .unwrap_or_else(|| panic!("{} in {}", t.name, m.id));
                    assert!(
                        s.feed.is_finite() && s.feed > 0.0 && s.rpm > 0.0 && s.plunge > 0.0,
                        "{} in {}: {s:?}",
                        t.name,
                        m.id
                    );
                    // a cutter digs no deeper than a 1/2" one would, and a wide one no deeper than its own Max pass
                    assert!(s.pass > 0.0 && s.pass <= 12.7, "{}: {s:?}", t.name);
                    assert!(t.dia <= 12.7 || s.pass <= t.pd, "{}: {s:?}", t.name);
                    // a tapered bit or V-bit is thin at its tip: never past its own Max pass; a big cutter never past its own speed
                    let thin = matches!(t.shape.as_str(), "taper" | "vbit" | "engrave" | "arc");
                    assert!(!thin || s.pass <= t.pd, "{}: {s:?}", t.name);
                    assert!(t.dia <= 12.0 || s.rpm <= t.rpm, "{}: {s:?}", t.name);
                    let fast = s.feed / t.feed;
                    assert!(
                        t.shape != "taper" || r != Rigidity::Light || fast < 3.0,
                        "{} in {}: {fast} x its own feed",
                        t.name,
                        m.id
                    );
                    n += 1;
                }
            }
        }
    }
    assert!(n > 500, "{n} suggestions checked");
}

/// What Suggest made for one cutter never reaches another: a 1 mm ball nose took over a V-bit's 6 mm pass, 5 mm deep at once.
#[test]
fn another_tool_does_not_take_over_a_suggested_pass_or_feed() {
    use patiocnc_core::opkind::{edit::pick_tool, OpKind as K, Setting};
    use patiocnc_core::shapes::new_op_params;
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/vcarve_circle.project.json");
    let mut d = load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data;
    let mut v = d
        .tools
        .iter()
        .find(|t| t.id == d.ops[0].p.tool)
        .unwrap()
        .clone();
    v.pd = 6.0;
    let small = |id: &str, shape: &str| {
        let mut t = v.clone();
        (t.id, t.shape) = (id.into(), shape.into());
        (t.dia, t.pd, t.tip) = (1.0, 0.3, 0.0);
        t
    };
    d.tools = vec![v.clone(), small("ball", "ball"), small("flat", "flat")];
    let p = &mut d.ops[0].p;
    assert!(feeds::apply(
        p,
        "softwood",
        (Some(&v), None),
        Rigidity::Light,
        None
    ));
    assert_eq!(p.pass_depth, Some(6.0));
    // a new operation with a tool of its own starts with that tool's values; one that keeps the V-bit keeps them
    for (kind, tool) in [(K::Flute, "ball"), (K::Bore, "flat")] {
        let n = new_op_params(&d, &Default::default(), kind);
        assert_eq!((n.tool.as_str(), n.pass_depth), (tool, None), "{kind:?}");
        assert!(n.custom.is_none() && n.flat_pass.is_none());
    }
    let mut pocket = new_op_params(&d, &Default::default(), K::Pocket);
    assert_eq!((pocket.tool == v.id, pocket.pass_depth), (true, Some(6.0)));
    // picking the same tool changes nothing, another one ends what was made for it
    let same = pocket.clone();
    pick_tool(&mut pocket, Setting::Tool, Some(v.id.clone()), &d.tools);
    assert_eq!(pocket, same);
    pick_tool(&mut pocket, Setting::Tool, Some("flat".into()), &d.tools);
    assert_eq!((pocket.tool.as_str(), pocket.pass_depth), ("flat", None));
    assert_eq!(pocket.custom, Some(CustomFeeds::default()));
    // a pass the new tool can take stays, and so does a drill's peck
    pocket.pass_depth = Some(0.2);
    pick_tool(&mut pocket, Setting::Tool, Some("ball".into()), &d.tools);
    assert_eq!(pocket.pass_depth, Some(0.2));
    (pocket.kind, pocket.pass_depth) = (K::Drill, Some(5.0));
    pick_tool(&mut pocket, Setting::Tool, Some("flat".into()), &d.tools);
    assert_eq!(pocket.pass_depth, Some(5.0));
    // an inlay's pass is that of its end mill
    (pocket.kind, pocket.tool2) = (K::Inlay, Some(v.id.clone()));
    pick_tool(&mut pocket, Setting::Tool, Some("ball".into()), &d.tools);
    assert_eq!(pocket.pass_depth, Some(5.0));
    pick_tool(&mut pocket, Setting::Tool2, Some("flat".into()), &d.tools);
    assert_eq!(pocket.pass_depth, None);
}

/// The same for the ways a tool changes without being picked: the last operation's second tool, a drill, a deleted tool.
#[test]
fn a_pass_does_not_reach_another_tool_by_a_detour() {
    use patiocnc_core::opkind::OpKind as K;
    use patiocnc_core::shapes::new_op_params;
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/vcarve_circle.project.json");
    let mut d = load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data;
    let v = d.tools.iter().find(|t| t.id == d.ops[0].p.tool).unwrap();
    let v = v.clone();
    let tool = |id: &str, shape: &str, dia: f64, pd: f64| {
        let mut t = v.clone();
        (t.id, t.shape) = (id.into(), shape.into());
        (t.dia, t.pd, t.tip) = (dia, pd, 0.0);
        t
    };
    let (ball, mill) = (
        tool("ball", "ball", 1.0, 0.3),
        tool("mill", "flat", 6.0, 3.0),
    );
    let first = tool("first", "vbit", 6.0, 2.0);
    d.tools = vec![first.clone(), v.clone(), ball.clone(), mill.clone()];
    // a relief roughs with its second tool: that pass is not one for its ball nose
    let carve = d.ops[0].p.clone();
    let p = &mut d.ops[0].p;
    (p.kind, p.tool, p.tool2) = (K::Relief, "ball".into(), Some("mill".into()));
    p.pass_depth = Some(2.0);
    p.custom2 = Some(CustomFeeds::default());
    for kind in [K::Pocket, K::Flute, K::Outside] {
        let n = new_op_params(&d, &Default::default(), kind);
        assert_eq!((n.tool.as_str(), n.pass_depth), ("ball", None), "{kind:?}");
    }
    // a new relief that picks another roughing mill does not take over the feeds of the last one
    d.ops[0].p.tool2 = Some("first".into());
    let n = new_op_params(&d, &Default::default(), K::Relief);
    assert_eq!((n.tool2.as_deref(), n.custom2), (Some("mill"), None));
    // a V-carve with a clearing mill
    d.ops[0].p = carve;
    let p = &mut d.ops[0].p;
    (p.tool2, p.flat) = (Some("mill".into()), Some(2.0));
    let suggest = |p: &mut patiocnc_core::model::OpParams, mat: &str| {
        feeds::apply(p, mat, (Some(&v), Some(&mill)), Rigidity::Light, None)
    };
    assert!(suggest(p, "aluminium"));
    let of_mill = (p.custom2.clone(), p.flat_pass);
    assert!(of_mill.0.is_some() && of_mill.1.is_some());
    // the next one keeps what belongs to the same mill, although its V-bit is another
    let n = new_op_params(&d, &Default::default(), K::VCarve);
    assert_eq!((n.tool.as_str(), n.custom.is_none()), ("first", true));
    assert_eq!(
        (n.custom2, n.flat_pass, n.pass_depth),
        (of_mill.0, of_mill.1, None)
    );
    // a pass is no peck
    assert_eq!(
        new_op_params(&d, &Default::default(), K::Drill).pass_depth,
        None
    );
    // without a floor the mill is idle, and keeps nothing of the last material for later
    let mut idle = d.ops[0].p.clone();
    idle.flat = None;
    assert!(suggest(&mut idle, "softwood"));
    assert_eq!((idle.custom2, idle.flat_pass), (None, None));
    // a deleted tool leaves nothing to the first one of the list
    let mut ops = d.ops.clone();
    ops[0].p.pass_depth = Some(6.0);
    let n = patiocnc_core::toollib::reassign_missing(&mut ops, &[ball, mill.clone()]);
    let p = &ops[0].p;
    assert_eq!((n, p.tool.as_str(), p.pass_depth), (1, "ball", None));
    assert_eq!(p.custom, Some(CustomFeeds::default()));
}
