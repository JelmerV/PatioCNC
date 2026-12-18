//! The 3D preview plays the G-code text. These tests hold the replay of the text to what the generator says it wrote.
use crate::common;
use patiocnc_core::model::ProjectData;
use patiocnc_core::replay::{replay, Kind};
use patiocnc_core::role::ToolRole;
use patiocnc_core::{generate, load_project, shapes, Units};

fn sample(name: &str) -> ProjectData {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/data/{name}.project.json"));
    load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data
}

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
    let mut d = base.clone();
    d.ops[0].p.pause = Some("Flip the stock".into());
    v.push(("pause".into(), d));
    v
}

#[test]
fn the_replay_agrees_with_the_generator_on_every_sample_and_variant() {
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
            for units in [Units::Metric, Units::Imperial] {
                let o = generate(&d, units).unwrap();
                let bad = common::replay_problems(&d, &o, units);
                assert!(bad.is_empty(), "{name}/{v} ({units:?}): {bad:?}");
            }
        }
    }
}

#[test]
fn an_inlay_with_its_second_tool_and_a_relief_replay_too() {
    let mut f = shapes::blank_project();
    f.data
        .loops
        .push(shapes::new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(&mut f.data);
    let sel: patiocnc_core::selection::Selection = [f.data.loops[0].id].into_iter().collect();
    shapes::add_operation(&mut f.data, &sel, patiocnc_core::opkind::OpKind::Inlay);
    let o = generate(&f.data, Units::Metric).unwrap();
    assert!(
        o.moves.iter().any(|m| m.role == ToolRole::Second),
        "the inlay uses its flat end mill"
    );
    let bad = common::replay_problems(&f.data, &o, Units::Metric);
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn stops_waits_and_tools_are_steps_with_their_line() {
    let mut d = sample("two_ops_toolchange");
    d.ops[0].p.pause = Some("Flip the stock".into());
    let o = generate(&d, Units::Metric).unwrap();
    let r = replay(&o.lines, &d);
    let stops: Vec<(usize, &str)> = r
        .info
        .iter()
        .filter_map(|i| match &i.kind {
            Kind::Stop(m) => Some((i.line, m.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(stops.len(), 2, "the pause and the tool change: {stops:?}");
    assert_eq!(stops[0].1, "Flip the stock");
    assert!(stops[1].1.starts_with("Change tool to"));
    for (line, _) in &stops {
        assert!(o.lines[*line].starts_with("M0 "), "{}", o.lines[*line]);
    }
    assert!(r
        .info
        .iter()
        .any(|i| matches!(&i.kind, Kind::Tool(t) if t.contains("flat end mill"))));
    assert!(r.info.iter().any(|i| i.kind == Kind::Spindle(false)));
    // every step knows its line, and a line finds its step again
    for (n, i) in r.info.iter().enumerate() {
        assert!(r.step_of_line(i.line) <= n);
    }
}

/// A pen's rest after it goes down is `G4 P` in the controller's unit: seconds on GRBL, milliseconds on Marlin (`G4 P250`). The
/// replay reads it the way the machine does, so the 3D preview waits 0.25 s on both, not 250 s on Marlin.
#[test]
fn a_pens_rest_is_read_in_the_unit_of_the_controller() {
    let mut d = sample("hardware_pen_test");
    d.ops[1].p.dwell = Some(0.25);
    for (post, word) in [
        (patiocnc_core::post::Dialect::Grbl, "G4 P0.25"),
        (patiocnc_core::post::Dialect::Mach, "G4 P0.25"),
        (patiocnc_core::post::Dialect::Marlin, "G4 P250"),
    ] {
        let mut d = d.clone();
        d.machine.get_or_insert_with(Default::default).post = Some(post.post_ref());
        let o = generate(&d, Units::Metric).unwrap();
        let rests = o.lines.iter().filter(|l| l.starts_with("G4 ")).count(); // "G4 ": Mach3's G40 G49 G80 is no rest
        assert!(
            rests > 1 && o.lines.iter().filter(|l| l.as_str() == word).count() == rests,
            "{post:?}: every rest is {word}"
        );
        let waits: Vec<f64> = replay(&o.lines, &d)
            .info
            .iter()
            .filter_map(|i| match i.kind {
                Kind::Wait(s) => Some(s),
                _ => None,
            })
            .collect();
        assert_eq!(waits.len(), rests, "{post:?}");
        assert!(
            waits.iter().all(|s| (s - 0.25).abs() < 1e-9),
            "{post:?}: {waits:?}"
        );
    }
}

/// The replay works out where the job's zero is from the stock on its own (it shares no code with the generator), so the two are held
/// to each other here: for every corner and the centre, the cuts the text makes are where the generator cut them.
#[test]
fn every_work_zero_replays_where_the_generator_cuts() {
    let base = sample("two_ops_toolchange");
    assert!(
        base.stock.w != base.stock.h,
        "a stock that is not square tells the corners apart"
    );
    let bounds = |ms: &mut dyn Iterator<Item = [f64; 3]>| {
        ms.fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            },
        )
    };
    for zr in ["ll", "lr", "ul", "ur", "c"] {
        let mut d = base.clone();
        d.stock.zr = zr.into();
        for units in [Units::Metric, Units::Imperial] {
            let o = generate(&d, units).unwrap();
            let bad = common::replay_problems(&d, &o, units);
            assert!(bad.is_empty(), "{zr} ({units:?}): {bad:?}");
            let r = replay(&o.lines, &d);
            let rb = bounds(&mut r.moves.iter().filter(|m| m.cut).map(|m| m.to));
            let gb = bounds(&mut o.moves.iter().filter(|m| m.cut).map(|m| m.to));
            assert!(
                rb.iter().zip(&gb).all(|(a, b)| (a - b).abs() < 0.01),
                "{zr} ({units:?}): the replay cuts within {rb:?}, the generator within {gb:?}"
            );
        }
    }
}

#[test]
fn lines_that_cannot_be_placed_are_listed_not_guessed() {
    let d = sample("outside_holes");
    let mut o = generate(&d, Units::Metric).unwrap();
    let at = o.lines.len() - 3;
    o.lines.insert(at, "G53 G0 X0 Y200".into());
    o.lines.insert(at, "G91".into());
    let r = replay(&o.lines, &d);
    assert_eq!(r.unknown, vec![at, at + 1]);
}

#[test]
fn a_3d_relief_replays_with_its_roughing_tool() {
    let d = common::pyramid();
    for (v, d) in variants(&d) {
        let o = generate(&d, Units::Metric).unwrap();
        assert!(
            o.moves.iter().any(|m| m.role == ToolRole::Second),
            "the flat end mill roughs"
        );
        let bad = common::replay_problems(&d, &o, Units::Metric);
        assert!(bad.is_empty(), "relief/{v}: {bad:?}");
    }
}

#[test]
fn every_step_ends_at_its_own_time_so_a_stop_can_be_told_from_the_step_after_it() {
    let mut d = sample("two_ops_toolchange");
    d.ops[0].p.pause = Some("Flip the stock".into());
    let o = generate(&d, Units::Metric).unwrap();
    let r = replay(&o.lines, &d);
    let mut t = 0.0;
    let mut stops = 0;
    for (m, i) in r.moves.iter().zip(&r.info) {
        assert!(m.dt > 0.0, "a step takes no time: {:?}", i.kind);
        t += m.dt;
        if matches!(i.kind, Kind::Stop(_)) {
            stops += 1;
        }
    }
    assert!(
        t > 0.0 && stops >= 2,
        "expected the pause and the tool change to be stops, got {stops}"
    );
}

#[test]
fn the_summary_at_the_top_is_comments_only_and_changes_nothing_else() {
    let d = sample("two_ops_toolchange");
    for numbered in [false, true] {
        let mut d = d.clone();
        patiocnc_core::machines::set_prop(
            d.machine.get_or_insert_with(Default::default),
            "line_numbers",
            patiocnc_core::post::PropValue::Bool(numbered),
        );
        let parts = patiocnc_core::pieces::generate_parts(&d, Units::Metric).unwrap();
        let l = &parts[0].out.lines;
        let body = |x: &String| {
            x.split_once(' ')
                .filter(|_| numbered)
                .map_or(x.as_str(), |p| p.1)
                .to_string()
        };
        assert!(body(&l[0]).starts_with("(Summary"), "{:?}", l[0]);
        let n = l
            .iter()
            .take_while(|x| body(x).starts_with('(') && !body(x).starts_with("(PatioCNC"))
            .count();
        assert!(
            n >= 4 && l[..n].iter().all(|x| !body(x).contains(';')),
            "header: {:?}",
            &l[..n]
        );
        if numbered {
            assert!(l[0].starts_with("N10 ") && l[1].starts_with("N20 "));
        }
        assert!(common::replay_problems(&d, &parts[0].out, Units::Metric).is_empty());
    }
}
