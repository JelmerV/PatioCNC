//! The independent G-code checker against what the generator really writes: no problems found in any program, and the length and depth
//! it measures from the text agree with what the generator says it wrote (so the moves every other check works on are the moves
//! the machine gets).
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Operation, ProjectData, Relief};
use patiocnc_core::verify::trace;
use patiocnc_core::{generate, load_project, shapes, Units};

fn sample(name: &str) -> ProjectData {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/data/{name}.project.json"));
    load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data
}

fn pyramid() -> ProjectData {
    let (a, b, c, d, top) = (
        [0.0f32, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 20.0, 0.0],
        [0.0, 20.0, 0.0],
        [10.0f32, 10.0, 10.0],
    );
    let tris = [
        [a, b, top],
        [b, c, top],
        [c, d, top],
        [d, a, top],
        [a, c, b],
        [a, d, c],
    ];
    let mut stl = vec![0u8; 80];
    stl.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        stl.extend([0u8; 12]);
        for v in t {
            for x in v {
                stl.extend(x.to_le_bytes());
            }
        }
        stl.extend([0u8; 2]);
    }
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 40.0;
    d.stock.h = 40.0;
    d.stock.t = 12.0;
    let mut rel = Relief::from_stl(&stl, "pyramid", 0.5).unwrap();
    rel.x = 10.0;
    rel.y = 10.0;
    d.relief = Some(rel);
    let ball = d
        .tools
        .iter()
        .find(|t| t.shape == "ball" && t.dia < 4.0)
        .unwrap()
        .id
        .clone();
    let flat = d
        .tools
        .iter()
        .find(|t| t.name.starts_with("3 mm flat"))
        .unwrap()
        .id
        .clone();
    let mut p = shapes::default_op_params(&ball);
    p.kind = patiocnc_core::opkind::OpKind::Relief;
    p.depth = 6.0;
    p.d_man = true;
    p.pass_depth = Some(1.5);
    p.tool2 = Some(flat);
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 1;
    d.act = OperationId::from_wire(1);
    f.data
}

/// An inlay: the pocket is operation 0 and its plug operation 1.
fn inlay() -> ProjectData {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.loops
        .push(shapes::new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    assert!(shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Inlay).is_none());
    f.data
}

/// Every setting that changes how the text looks or what it holds.
fn variants(base: &ProjectData) -> Vec<(String, ProjectData)> {
    let mut v = vec![("plain".to_string(), base.clone())];
    let mut d = base.clone();
    d.machine.get_or_insert_with(Default::default).post =
        Some(patiocnc_core::post::Dialect::Mach.post_ref());
    v.push(("mach".into(), d));
    let mut d = base.clone();
    patiocnc_core::machines::set_prop(
        d.machine.get_or_insert_with(Default::default),
        "line_numbers",
        patiocnc_core::post::PropValue::Bool(true),
    );
    v.push(("numbered".into(), d));
    let mut d = base.clone();
    for o in d.ops.iter_mut() {
        o.p.air = true;
    }
    v.push(("air".into(), d));
    let mut d = base.clone();
    for o in d.ops.iter_mut() {
        o.p.ramp = true;
    }
    v.push(("ramp".into(), d));
    let mut d = base.clone();
    patiocnc_core::machines::set_prop(
        d.machine.get_or_insert_with(Default::default),
        "arcs",
        patiocnc_core::post::PropValue::Bool(true),
    );
    v.push(("arcs".into(), d));
    v
}

fn check(name: &str, d: &ProjectData) {
    for units in [Units::Metric, Units::Imperial] {
        let out = generate(d, units).unwrap_or_else(|e| panic!("{name}: {e}"));
        let t = trace(&out.lines);
        assert!(t.hazards.is_empty(), "{name} ({units:?}): {:?}", t.hazards);
        // what the text cuts, against what the generator counted; arcs shorten the program a little (a curve for a chain of short lines)
        let tol = 0.05
            + out.cut_len_mm
                * if d.machine.as_ref().is_some_and(|m| {
                    m.post_props.get("arcs") == Some(&patiocnc_core::post::PropValue::Bool(true))
                }) {
                    0.01
                } else {
                    0.0005
                };
        assert!(
            (t.cut_len_mm - out.cut_len_mm).abs() <= tol,
            "{name} ({units:?}): text cuts {:.3} mm, the generator says {:.3} mm",
            t.cut_len_mm,
            out.cut_len_mm
        );
        // the lowest cut: the program's Z is the drawing's Z plus the stock offset
        let st = &d.stock;
        let zt = if st.zm == "top" { 0.0 } else { st.t - st.zh };
        let low = out
            .moves
            .iter()
            .filter(|m| m.cut)
            .map(|m| m.from[2].min(m.to[2]))
            .fold(f64::MAX, f64::min)
            + zt;
        assert!(
            (t.deepest_cut_mm.unwrap() - low).abs() < 0.01,
            "{name} ({units:?}): deepest {:?} vs {low}",
            t.deepest_cut_mm
        );
    }
}

#[test]
fn the_sample_projects_are_clean_in_every_variant() {
    for name in [
        "outside_holes",
        "pocket_island",
        "vbit_profile",
        "tabs",
        "imperial_center",
        "vcarve_circle",
        "outside_ramp",
        "two_ops_toolchange",
    ] {
        for (v, d) in variants(&sample(name)) {
            check(&format!("{name}/{v}"), &d);
        }
    }
}

#[test]
fn a_relief_and_the_inlay_operations_are_clean_too() {
    for (v, d) in variants(&pyramid()) {
        check(&format!("relief/{v}"), &d);
    }
    for (v, d) in variants(&inlay()) {
        check(&format!("inlay/{v}"), &d);
    }
}

#[test]
fn the_fluted_column_is_clean_in_every_variant() {
    let mut f = shapes::blank_project();
    patiocnc_core::sample::fill_kind(
        &mut f.data,
        false,
        patiocnc_core::sample::Kind::FlutedColumn,
    )
    .unwrap();
    for (v, d) in variants(&f.data) {
        check(&format!("fluted column/{v}"), &d);
    }
}

/// Each sheet of the box is a program of its own.
#[test]
fn the_box_on_two_sheets_is_clean_in_every_variant() {
    use patiocnc_core::sample::{fill_kind, Kind};
    let mut f = shapes::blank_project();
    fill_kind(&mut f.data, false, Kind::TwoSheets).unwrap();
    for (v, d) in variants(&f.data) {
        let jobs = patiocnc_core::sheets::jobs(&d);
        assert_eq!(jobs.len(), 2);
        for job in jobs {
            check(&format!("sheet {}/{v}", job.index + 1), &job.data);
        }
    }
}

#[test]
fn a_plug_on_another_sheet_is_clean() {
    use patiocnc_core::opkind::OpKind;
    use patiocnc_core::sheets::{plug_stock, PlugPlace};
    let mut d = inlay();
    let id = |kind| d.ops.iter().find(|o| o.p.kind == kind).unwrap().id;
    let (pocket, plug) = (id(OpKind::Inlay), id(OpKind::Plug));
    let board = PlugPlace::New(plug_stock(&d.stock));
    patiocnc_core::shapes::put_plug_on_sheet(&mut d, pocket, plug, &board).unwrap();
    for part in patiocnc_core::sheets::generate(&d, Units::Metric).unwrap() {
        let t = trace(&part.out.lines);
        assert!(t.hazards.is_empty(), "{:?}", t.hazards);
    }
}

#[test]
fn independent_readers_verify_custom_posts_dwell_units_and_text_summary() {
    use patiocnc_core::crosscheck::{Checker, Tol};
    use patiocnc_core::post::{for_machine, Post};
    use patiocnc_core::summary::inspect_text;
    use patiocnc_core::verify::{read_with, AtcCheck, AtcExpect, Comments, Dwell, English};

    // 1. Marlin dwell in milliseconds vs GRBL's read-back, which dwells in seconds
    let mut marlin = sample("outside_holes");
    marlin.machine.get_or_insert_with(Default::default).post =
        Some(patiocnc_core::post::Dialect::Marlin.post_ref());
    let marlin_out = generate(&marlin, Units::Metric).unwrap();
    let marlin_rb = for_machine(marlin.machine.as_ref().unwrap())
        .unwrap()
        .read_back(Units::Metric);
    assert_eq!(marlin_rb.comments, Comments::Semicolon);
    assert_eq!(marlin_rb.dwell, Dwell::Milliseconds);
    let mut marlin_cc = Checker::new_with(
        &marlin_out.program.events,
        &marlin_out.source,
        &marlin_rb,
        Tol::new(&marlin_rb, Units::Metric.factor()),
        &English,
    );
    let marlin_tr = read_with(
        &marlin_out.lines,
        &marlin_rb,
        &mut |f| marlin_cc.fact(f),
        &English,
    );
    assert!(marlin_tr.hazards.is_empty(), "{:?}", marlin_tr.hazards);
    assert_eq!(marlin_cc.finish(), Ok(()));

    let ms_lines: Vec<String> = [
        "G21 G90",
        "G0 Z5",
        "M3 S12000",
        "G4 P2500",
        "G0 X10 Y10",
        "G1 Z-1 F300",
        "M5",
        "M2",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let tr_ms = read_with(&ms_lines, &marlin_rb, &mut |_| {}, &English);
    assert!((tr_ms.dwell_s - 2.5).abs() < 1e-9, "got {}", tr_ms.dwell_s);
    let mut grbl = marlin.clone();
    grbl.machine.get_or_insert_with(Default::default).post =
        Some(patiocnc_core::post::Dialect::Grbl.post_ref());
    let grbl_rb = for_machine(grbl.machine.as_ref().unwrap())
        .unwrap()
        .read_back(Units::Metric);
    assert_eq!(grbl_rb.dwell, Dwell::Seconds);
    let tr_sec = read_with(&ms_lines, &grbl_rb, &mut |_| {}, &English);
    assert!(
        (tr_sec.dwell_s - 2500.0).abs() < 1e-9,
        "got {}",
        tr_sec.dwell_s
    );

    // 2. Custom ATC post (TX-35): modal G1, no comments, G43 H# length offsets, tool changes
    let tx = sample("tx35_two_tools");
    let tx_out = generate(&tx, Units::Metric).unwrap();
    let tx_post = for_machine(tx.machine.as_ref().unwrap()).unwrap();
    let tx_rb = tx_post.read_back(Units::Metric);
    assert_eq!(tx_rb.comments, Comments::None);
    assert!(!tx_rb.motion_always);
    let tools: Vec<(u16, u16)> = tx_out
        .program
        .events
        .iter()
        .filter_map(|e| match e {
            patiocnc_core::program::Event::ToolChange { tool } => {
                Some((tool.number, tool.offset()))
            }
            _ => None,
        })
        .collect();
    let mut tx_cc = Checker::new_with(
        &tx_out.program.events,
        &tx_out.source,
        &tx_rb,
        Tol::new(&tx_rb, Units::Metric.factor()),
        &English,
    );
    let mut tx_atc = AtcCheck::new_with(
        AtcExpect {
            // as the export derives it (toolpath/readback.rs): the post's own property
            stop_before_change: patiocnc_core::post::bool_prop_of(
                &*tx_post,
                &tx.machine.as_ref().unwrap().post_props,
                patiocnc_core::post::STOP_SPINDLE_BEFORE_TOOL_CHANGE,
            ),
            length_offset: tx_post.caps().length_offset,
            tools: tools.clone(),
        },
        &English,
    );
    let tx_tr = read_with(
        &tx_out.lines,
        &tx_rb,
        &mut |f| {
            tx_cc.fact(f);
            tx_atc.fact(f);
        },
        &English,
    );
    assert!(tx_tr.hazards.is_empty(), "{:?}", tx_tr.hazards);
    assert_eq!(tx_cc.finish(), Ok(()));
    assert_eq!(tx_atc.finish(), Ok(()));

    // 3. Independent read-side TextSummary matches TX-35 racked tools and lift/spindle/end facts
    let ts = inspect_text(&tx_out.lines, &tx_out.program, tx.wcs_name());
    assert_eq!(ts.racked.len(), tools.len());
    let names: Vec<&str> = tx_out
        .program
        .events
        .iter()
        .filter_map(|e| match e {
            patiocnc_core::program::Event::ToolChange { tool } => Some(tool.name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["6 mm flat end mill", "3 mm flat end mill"]);
    for ((got, (num, off)), name) in ts.racked.iter().zip(&tools).zip(&names) {
        assert_eq!(got.number, *num as i64);
        assert_eq!(got.offset, Some(*off as i64));
        assert_eq!(got.name, *name);
    }
    assert!(ts.end_spindle_stop);
    assert!(ts.deepest_cut_z.is_some());
}
