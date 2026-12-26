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

/// A tool is known by its name in the text, also when the comment leaves characters out at the ends of the name.
#[test]
fn the_second_tool_is_told_apart_whatever_its_name_loses_in_a_comment() {
    for (before, after) in [("", " !"), ("! ", ""), ("~ ", " ~"), ("", " é"), (" ", " ")] {
        let mut d = common::pyramid();
        for t in d.tools.iter_mut() {
            t.name = format!("{before}{}{after}", t.name);
        }
        let o = generate(&d, Units::Metric).unwrap();
        let second = |m: &[patiocnc_core::toolpath::Move]| {
            m.iter().filter(|m| m.role == ToolRole::Second).count()
        };
        assert!(second(&o.moves) > 0);
        assert_eq!(
            second(&replay(&o.lines, &d).moves),
            second(&o.moves),
            "{before:?} {after:?}"
        );
    }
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
        // one pair of brackets a line (GRBL ends a comment at the first `)`), and never its feed hold character
        for x in &l[..n] {
            let b = body(x);
            assert!(
                b.ends_with(')')
                    && b.matches('(').count() == 1
                    && b.matches(')').count() == 1
                    && !b.contains('!'),
                "{x}"
            );
        }
        assert!(
            l[..n]
                .iter()
                .any(|x| body(x).starts_with("(AT A TOOL CHANGE:")),
            "a warning stands out: {:?}",
            &l[..n]
        );
        if numbered {
            assert!(l[0].starts_with("N10 ") && l[1].starts_with("N20 "));
        }
        assert!(common::replay_problems(&d, &parts[0].out, Units::Metric).is_empty());
    }
}

/// The adapter from a project to the neutral replay input, field by field against the project itself (not through the adapter),
/// so a crossed or dropped field fails here.
#[test]
fn context_from_project_maps_every_field() {
    use patiocnc_core::opkind::OpKind;
    use patiocnc_core::post::Dialect;
    use patiocnc_core::replay::{context_from_project, OpTools, StockFrame, XyZero, ZZero};
    use patiocnc_core::verify::Dwell;

    let mut d = sample("two_ops_toolchange");
    d.stock.w = 210.0;
    d.stock.h = 160.0;
    d.stock.t = 13.0;
    d.stock.zr = "ur".into();
    d.stock.zm = "table".into();
    d.stock.zh = 31.0;
    // a relief with a roughing tool and a detail tool: the three roles of an operation
    d.ops[0].p.kind = OpKind::Relief;
    d.ops[0].p.tool2 = Some("tmve317ucjjb".into());
    d.ops[0].p.rest = Some("tmve317ucph7".into());
    let m = d.machine.get_or_insert_with(Default::default);
    m.accel = Some(250.0);
    m.rate = Some(3000.0);
    let ctx = context_from_project(&d);
    assert_eq!(
        ctx.stock,
        StockFrame {
            width_mm: 210.0,
            height_mm: 160.0,
            thickness_mm: 13.0,
            xy_zero: XyZero::UpperRight,
            z_zero: ZZero::Height,
            z_height_mm: 31.0,
        }
    );
    assert_eq!(
        ctx.op_tools,
        [
            OpTools {
                main: "1/8″ flat end mill".into(),
                second: Some("6 mm flat end mill".into()),
                detail: Some("1/8″ flat end mill".into()),
            },
            OpTools {
                main: "6 mm flat end mill".into(),
                second: None,
                detail: None,
            },
        ]
    );
    assert_eq!((ctx.rapid_mm_min, ctx.tsc), (2000.0, 1.2));
    assert_eq!(ctx.rates, [3000.0; 3]);
    let motion = ctx.motion.expect("an acceleration gives motion limits");
    assert_eq!(motion.accel, [250.0; 3]);
    assert_eq!(ctx.dwell, Dwell::Seconds, "GRBL dwells in seconds");

    let mut marlin = sample("outside_holes");
    marlin.machine.get_or_insert_with(Default::default).post = Some(Dialect::Marlin.post_ref());
    assert_eq!(context_from_project(&marlin).dwell, Dwell::Milliseconds);
    // the TX-35 post cannot dwell: that is said, not rounded to seconds
    assert_eq!(
        context_from_project(&sample("tx35_two_tools")).dwell,
        Dwell::None
    );
    // no machine: the defaults, and no motion limits
    let mut bare = sample("outside_holes");
    bare.machine = None;
    let ctx = context_from_project(&bare);
    assert!(ctx.motion.is_none());
    assert_eq!(ctx.rates, [f64::INFINITY; 3]);
}

/// Every XY and Z zero the project can name reaches the replay as its own place; unknown values keep the project's own fallback
/// (lower-left, a height above the bottom).
#[test]
fn the_adapter_gives_every_stock_zero_its_place() {
    use patiocnc_core::replay::{context_from_project, XyZero, ZZero};
    let mut d = sample("outside_holes");
    for (zr, want) in [
        ("ll", XyZero::LowerLeft),
        ("lr", XyZero::LowerRight),
        ("ul", XyZero::UpperLeft),
        ("ur", XyZero::UpperRight),
        ("c", XyZero::Center),
        ("xx", XyZero::LowerLeft),
    ] {
        d.stock.zr = zr.into();
        assert_eq!(context_from_project(&d).stock.xy_zero, want, "{zr}");
    }
    for (zm, want) in [
        ("top", ZZero::Top),
        ("h", ZZero::Height),
        ("table", ZZero::Height),
    ] {
        d.stock.zm = zm.into();
        assert_eq!(context_from_project(&d).stock.z_zero, want, "{zm}");
    }
}

/// A context typed out by hand, with no project in sight, replays the generator's text exactly as the project's replay does.
#[test]
fn a_hand_built_context_replays_like_the_project() {
    use patiocnc_core::replay::{
        replay_with_context, OpTools, ReplayContext, StockFrame, XyZero, ZZero,
    };
    use patiocnc_core::verify::Dwell;

    let d = sample("two_ops_toolchange");
    let out = generate(&d, Units::Metric).unwrap();
    let ctx = ReplayContext {
        stock: StockFrame {
            width_mm: 200.0,
            height_mm: 150.0,
            thickness_mm: 12.0,
            xy_zero: XyZero::LowerLeft,
            z_zero: ZZero::Top,
            z_height_mm: 0.0,
        },
        rapid_mm_min: 2000.0,
        tsc: 1.2,
        rates: [f64::INFINITY; 3],
        motion: None,
        dwell: Dwell::Seconds,
        op_tools: vec![
            OpTools {
                main: "1/8″ flat end mill".into(),
                ..Default::default()
            },
            OpTools {
                main: "6 mm flat end mill".into(),
                ..Default::default()
            },
        ],
    };
    let by_hand = replay_with_context(&out.lines, &ctx);
    let project = replay(&out.lines, &d);
    assert!(!by_hand.moves.is_empty());
    assert_eq!(by_hand.moves.len(), project.moves.len());
    for (i, (a, b)) in by_hand.moves.iter().zip(&project.moves).enumerate() {
        assert_eq!(
            (a.from, a.to, a.cut, a.stop, a.pass, a.op, a.role, a.lap),
            (b.from, b.to, b.cut, b.stop, b.pass, b.op, b.role, b.lap),
            "move {i}"
        );
        assert_eq!(a.dt.to_bits(), b.dt.to_bits(), "move {i} dt");
        assert_eq!(a.feed.to_bits(), b.feed.to_bits(), "move {i} feed");
    }
    assert_eq!(by_hand.info, project.info);
    assert_eq!(by_hand.unknown, project.unknown);
}

#[test]
fn independent_replay_respects_dwell_units_stock_frames_and_tool_roles() {
    use patiocnc_core::replay::{
        replay_with_context, OpTools, ReplayContext, StockFrame, XyZero, ZZero,
    };
    use patiocnc_core::verify::Dwell;

    let lines: Vec<String> = [
        "(Operation 1: relief)",
        "(Tool: 3 mm ball)",
        "G21 G90 G0 Z5",
        "M3 S12000",
        "G4 P2000",
        "G0 X10 Y20",
        "G1 Z-2 F400",
        "(Tool 2: 6 mm flat)",
        "G1 X20 Y20 F800",
        "(Tool: 1 mm detail)",
        "G1 X25 Y20 F500",
        "M5",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let base_ctx = ReplayContext {
        stock: StockFrame {
            width_mm: 200.0,
            height_mm: 100.0,
            thickness_mm: 18.0,
            xy_zero: XyZero::Center,
            z_zero: ZZero::Height,
            z_height_mm: 0.0,
        },
        dwell: Dwell::Milliseconds,
        op_tools: vec![OpTools {
            main: "3 mm ball".into(),
            second: Some("6 mm flat".into()),
            detail: Some("1 mm detail".into()),
        }],
        ..ReplayContext::default()
    };

    let ms = replay_with_context(&lines, &base_ctx);
    let wait_ms = ms
        .info
        .iter()
        .find_map(|i| match i.kind {
            Kind::Wait(s) => Some(s),
            _ => None,
        })
        .expect("ms dwell recorded");
    assert!(
        (wait_ms - 2.0).abs() < 1e-9,
        "expected 2.0 s, got {wait_ms}"
    );

    let sec = replay_with_context(
        &lines,
        &ReplayContext {
            dwell: Dwell::Seconds,
            ..base_ctx.clone()
        },
    );
    let wait_sec = sec
        .info
        .iter()
        .find_map(|i| match i.kind {
            Kind::Wait(s) => Some(s),
            _ => None,
        })
        .expect("sec dwell recorded");
    assert!(
        (wait_sec - 2000.0).abs() < 1e-9,
        "expected 2000.0 s, got {wait_sec}"
    );

    // Center XY zero shifts X by +100 and Y by +50; bottom Z zero subtracts thickness 18 from Z.
    let cuts: Vec<_> = ms.moves.iter().filter(|m| m.cut).collect();
    assert_eq!(cuts.len(), 3);
    assert!((cuts[0].to[0] - 110.0).abs() < 1e-6 && (cuts[0].to[1] - 70.0).abs() < 1e-6);
    assert!((cuts[0].to[2] - (-20.0)).abs() < 1e-6);
    assert_eq!(cuts[0].role, ToolRole::Main);
    assert_eq!(cuts[1].role, ToolRole::Second);
    assert_eq!(cuts[2].role, ToolRole::Detail);
}
