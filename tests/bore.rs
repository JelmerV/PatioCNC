//! Bore: a circle cut to size with a smaller cutter, a helix down and rings out to the wall.
//!
//! What the cut is, is judged on the final G-code text alone: the text is replayed (`replay`, which shares no code with the
//! generator or the posts) and the tool's path is held against the hole the test itself drew. The cutter is a flat cylinder, so a
//! point of the stock is cut down to the height of the lowest move that passes within the cutter's radius of it.
use crate::common::replay_problems;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Operation, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::{Dialect, Package, PropValue};
use patiocnc_core::replay::replay;
use patiocnc_core::toolpath::{generate_cached, generate_with, Cache, Cancel, Move};
use patiocnc_core::{generate, shapes, Output, Units};
use std::collections::BTreeMap;

/// A hole as the test draws it: centre and diameter.
type Hole = ([f64; 2], f64);

fn tool_id(d: &ProjectData, name: &str) -> String {
    d.tools
        .iter()
        .find(|t| t.name == name)
        .map(|t| t.id.clone())
        .unwrap_or_else(|| panic!("no {name}"))
}

/// One Bore operation with the bundled `tool` on circles, on a 120 x 80 x 10 mm stock, GRBL.
fn project(tool: &str, holes: &[Hole], depth: f64, pass: f64, arcs: bool) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.stock.w = 120.0;
    d.stock.h = 80.0;
    d.stock.t = 10.0;
    let mut p = shapes::default_op_params(&tool_id(&d, tool));
    p.kind = OpKind::Bore;
    p.depth = depth;
    p.pass_depth = Some(pass);
    p.ramp = false;
    let id = OperationId::from_wire(1);
    d.ops.push(Operation {
        name: String::new(),
        id: id.unwrap(),
        p,
    });
    for (c, dia) in holes {
        d.loops.push(shapes::new_circle(*c, dia / 2.0, id));
    }
    d.oid = 1;
    d.act = id;
    let mut m = patiocnc_core::model::Machine {
        post: Some(Dialect::Grbl.post_ref()),
        ..Default::default()
    };
    if arcs {
        m.post_props.insert("arcs".into(), PropValue::Bool(true));
    }
    d.machine = Some(m);
    d
}

/// The GRBL built-in with other arc capabilities: `arcs` (`none`, `xy`, `helical`) and the largest sweep; a helical post writes Z
/// on its arcs.
fn post(arcs: &str, sweep: u32) -> Package {
    let src = Dialect::Grbl
        .source()
        .replace("arcs = \"xy\" ", &format!("arcs = \"{arcs}\" "))
        .replace("max_arc_sweep = 180", &format!("max_arc_sweep = {sweep}"))
        .replace(
            "on_circular = \"{G} {X} {Y} {I} {J} {F}\"",
            if arcs == "none" {
                "on_circular = \"\""
            } else {
                "on_circular = \"{G} {X} {Y} {Z} {I} {J} {F}\""
            },
        );
    assert!(
        src.contains(&format!("arcs = \"{arcs}\"")) && src.contains("{Z} {I}") != (arcs == "none")
    );
    Package::load("test:bore/post.toml", &src).unwrap()
}

fn arcs_on() -> BTreeMap<String, PropValue> {
    [("arcs".to_string(), PropValue::Bool(true))].into()
}

/// The cutting moves of the text, read back.
fn cuts(d: &ProjectData, out: &Output) -> Vec<Move> {
    let r = replay(&out.lines, d);
    assert!(r.unknown.is_empty(), "lines the replay cannot place");
    r.moves.into_iter().filter(|m| m.cut).collect()
}

/// The distance from `p` to the move's path, seen from above.
fn dist(p: [f64; 2], m: &Move) -> f64 {
    let (a, b) = ([m.from[0], m.from[1]], [m.to[0], m.to[1]]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// Holds the replayed cut against the hole `(c, dia)` bored `depth` deep with a cutter of radius `r`: never outside the wall or
/// below the depth, the wall to size (within 0.05 mm on the diameter) at the top and at the bottom all the way round, the floor flat
/// at the full depth everywhere, and at no time a cut deeper than the centre has been cut (no core left standing).
fn hole_problems(cuts: &[Move], (c, dia): Hole, depth: f64, r: f64) -> Vec<String> {
    let mut bad = Vec::new();
    let big = dia / 2.0;
    let mine: Vec<&Move> = cuts
        .iter()
        .filter(|m| dist(c, m) < big && m.from[2].min(m.to[2]) < -1e-6)
        .collect();
    if mine.is_empty() {
        return vec![format!("hole at {c:?}: nothing cut")];
    }
    let low = |m: &Move| m.from[2].min(m.to[2]);
    // never outside the wall (a move is farthest from the centre at one of its ends), never below the depth
    let reach = mine
        .iter()
        .flat_map(|m| [m.from, m.to])
        .map(|q| (q[0] - c[0]).hypot(q[1] - c[1]) + r)
        .fold(0.0, f64::max);
    if reach > big + 0.025 {
        bad.push(format!("cut out to a diameter of {:.4}", 2.0 * reach));
    }
    let deepest = mine.iter().map(|m| low(m)).fold(0.0, f64::min);
    if (deepest + depth).abs() > 0.0011 {
        bad.push(format!("deepest cut {deepest:.4}, depth {depth}"));
    }
    // the wall, 0.025 mm inside it: cut at the top (by any move below the surface) and at the full depth, every degree round
    let at_depth: Vec<&&Move> = mine
        .iter()
        .filter(|m| m.from[2].max(m.to[2]) <= -depth + 0.0011)
        .collect();
    for deg in 0..360 {
        let a = (deg as f64).to_radians();
        let p = [
            c[0] + (big - 0.025) * a.cos(),
            c[1] + (big - 0.025) * a.sin(),
        ];
        if !mine.iter().any(|m| dist(p, m) <= r) {
            bad.push(format!(
                "the wall is not to size at the top, at {deg} degrees"
            ));
            break;
        }
        if !at_depth.iter().any(|m| dist(p, m) <= r) {
            bad.push(format!(
                "the wall is not to size at the bottom, at {deg} degrees"
            ));
            break;
        }
    }
    // the floor: every point of a 0.2 mm grid inside the wall is cut at the full depth by a level move
    let n = (big / 0.2).ceil() as i64;
    'floor: for ix in -n..=n {
        for iy in -n..=n {
            let p = [c[0] + ix as f64 * 0.2, c[1] + iy as f64 * 0.2];
            if (p[0] - c[0]).hypot(p[1] - c[1]) > big - 0.03 {
                continue;
            }
            if !at_depth.iter().any(|m| dist(p, m) <= r) {
                bad.push(format!("the floor is not at the full depth at {p:?}"));
                break 'floor;
            }
        }
    }
    // no core: in the order cut, nothing goes deeper than the centre has been cut, so what is left always hangs on the wall
    let mut centre = 0.0f64;
    for m in &mine {
        if dist(c, m) < r - 1e-6 {
            centre = centre.min(low(m));
        }
        if low(m) < centre - 0.0011 {
            bad.push(format!(
                "a cut at {:.3} around a core standing to {centre:.3}",
                low(m)
            ));
            break;
        }
    }
    bad.into_iter()
        .map(|s| format!("hole {dia} mm at {c:?}: {s}"))
        .collect()
}

/// The motion lines of the text: (code, the line).
fn motion(out: &Output) -> Vec<(&str, &str)> {
    out.lines
        .iter()
        .filter_map(|l| {
            let code = l.split_whitespace().next()?;
            matches!(code, "G0" | "G1" | "G2" | "G3").then_some((code, l.as_str()))
        })
        .collect()
}

fn count(out: &Output, code: &str) -> usize {
    motion(out).iter().filter(|(c, _)| *c == code).count()
}

/// A small hole (the cutter covers the centre) and a large one (rings), blind.
const HOLES: [Hole; 2] = [([20.0, 20.0], 10.0), ([70.0, 40.0], 30.0)];

#[test]
fn a_bored_hole_comes_out_to_size_with_a_flat_floor_and_no_core() {
    for arcs in [false, true] {
        let d = project("6 mm flat end mill", &HOLES, 6.0, 2.0, arcs);
        let out = generate(&d, Units::Metric).unwrap();
        let cut = cuts(&d, &out);
        let bad: Vec<String> = HOLES
            .iter()
            .flat_map(|h| hole_problems(&cut, *h, 6.0, 3.0))
            .collect();
        assert!(bad.is_empty(), "arcs {arcs}: {bad:#?}");
        // the text read back is the program the generator made, and it has no hazards
        assert_eq!(
            replay_problems(&d, &out, Units::Metric),
            Vec::<String>::new()
        );
        assert!(
            patiocnc_core::verify::hazards(&out.lines).is_empty(),
            "arcs {arcs}: {:?}",
            patiocnc_core::verify::hazards(&out.lines)
        );
        assert!(
            !out.notes.iter().any(|n| n.contains("Op 1")),
            "{:?}",
            out.notes
        );
    }
}

#[test]
fn a_through_hole_and_an_inch_program_come_out_to_size_too() {
    // through the 10 mm stock with a 3 mm cutter: a hole barely wider than the cutter, a small and a large one
    let holes = [
        ([15.0, 15.0], 3.2),
        ([40.0, 20.0], 5.0),
        ([85.0, 45.0], 22.0),
    ];
    for (units, arcs) in [
        (Units::Metric, false),
        (Units::Metric, true),
        (Units::Imperial, false),
        (Units::Imperial, true),
    ] {
        let d = project("3 mm flat end mill", &holes, 10.0, 2.5, arcs);
        let out = generate(&d, units).unwrap();
        let cut = cuts(&d, &out);
        let bad: Vec<String> = holes
            .iter()
            .flat_map(|h| hole_problems(&cut, *h, 10.0, 1.5))
            .collect();
        assert!(bad.is_empty(), "{units:?} arcs {arcs}: {bad:#?}");
        assert_eq!(replay_problems(&d, &out, units), Vec::<String>::new());
    }
}

#[test]
fn arcs_are_written_only_when_the_post_may_write_them() {
    let d = project("6 mm flat end mill", &HOLES, 6.0, 2.0, false);
    // the `arcs` property off (the built-ins' default): short lines, like the rest of the program
    let off = generate(&d, Units::Metric).unwrap();
    assert_eq!(count(&off, "G2") + count(&off, "G3"), 0);
    assert!(!off.notes.iter().any(|n| n.contains("G2/G3")));

    // on, on a post with XY arcs: every flat turn is two half circles; the helix stays short lines that go down
    let xy = generate_with(
        &d,
        Units::Metric,
        patiocnc_core::post::builtin(Dialect::Grbl),
        &arcs_on(),
    )
    .unwrap();
    // the small hole: one flat turn; the large one: three passes, each a flat turn and four rings (2.7 mm out to 12 mm, 2.4 mm apart)
    let turns = 1 + 3 * (1 + 4);
    assert_eq!(
        count(&xy, "G3"),
        2 * turns,
        "climb goes round counter-clockwise"
    );
    assert_eq!(count(&xy, "G2"), 0);
    assert!(motion(&xy)
        .iter()
        .all(|(c, l)| *c != "G3" || (!l.contains('Z') && l.contains('I') && l.contains('J'))));
    assert!(
        motion(&xy)
            .iter()
            .filter(|(c, l)| *c == "G1" && l.contains('Z') && l.contains('X'))
            .count()
            > 100,
        "the helix is short lines"
    );
    assert!(xy.lines.len() < off.lines.len() / 2);
    assert!(
        xy.notes
            .iter()
            .any(|n| n.contains(&format!("{} arcs written as G2/G3", 2 * turns))),
        "{:?}",
        xy.notes
    );

    // a post whose arcs may move Z: the helix is arcs too, each with its Z
    let hel = generate_with(&d, Units::Metric, &post("helical", 180), &arcs_on()).unwrap();
    let with_z = motion(&hel)
        .iter()
        .filter(|(c, l)| *c == "G3" && l.contains('Z'))
        .count();
    assert!(with_z >= 2 * 4, "{with_z} helical arcs");
    assert_eq!(count(&hel, "G3") - with_z, 2 * turns);
    assert!(
        !motion(&hel)
            .iter()
            .any(|(c, l)| *c == "G1" && l.contains('Z') && l.contains('X')),
        "no helix left as lines"
    );

    // a largest sweep of 90 degrees: four arcs a turn
    let quarter = generate_with(&d, Units::Metric, &post("xy", 90), &arcs_on()).unwrap();
    assert_eq!(count(&quarter, "G3"), 4 * turns);

    // a post without arcs: none, whatever the property says
    let none = generate_with(&d, Units::Metric, &post("none", 180), &arcs_on()).unwrap();
    assert_eq!(count(&none, "G2") + count(&none, "G3"), 0);

    // whatever the post writes, the cut is the same hole
    for (name, out) in [
        ("xy", &xy),
        ("helical", &hel),
        ("quarter", &quarter),
        ("none", &none),
    ] {
        let cut = cuts(&d, out);
        let bad: Vec<String> = HOLES
            .iter()
            .flat_map(|h| hole_problems(&cut, *h, 6.0, 3.0))
            .collect();
        assert!(bad.is_empty(), "{name}: {bad:#?}");
        assert!(
            (out.cut_len_mm - off.cut_len_mm).abs() < 0.05,
            "{name}: {} mm against {} mm",
            out.cut_len_mm,
            off.cut_len_mm
        );
        assert!((out.time_min - off.time_min).abs() < 1e-3 * off.time_min);
    }
}

#[test]
fn conventional_milling_goes_round_the_other_way() {
    let mut d = project("6 mm flat end mill", &HOLES, 6.0, 2.0, true);
    d.ops[0].p.dir = "conv".into();
    let out = generate(&d, Units::Metric).unwrap();
    assert!(count(&out, "G2") > 0);
    assert_eq!(count(&out, "G3"), 0);
    let cut = cuts(&d, &out);
    let bad: Vec<String> = HOLES
        .iter()
        .flat_map(|h| hole_problems(&cut, *h, 6.0, 3.0))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_helix_is_no_steeper_than_its_angle_or_the_pass_depth() {
    for (angle, pass) in [(None, 2.0), (Some(1.0), 2.0), (Some(30.0), 0.5)] {
        let mut d = project("6 mm flat end mill", &HOLES, 6.0, pass, false);
        d.ops[0].p.helix_a = angle;
        let out = generate(&d, Units::Metric).unwrap();
        let tan = angle.unwrap_or(3.0f64).to_radians().tan();
        for (c, dia) in HOLES {
            // the tool centre's circle while it goes down: the hole's own for the small one, 0.45 d for the large one
            let rad = ((dia - 6.0) / 2.0).min(0.45 * 6.0);
            let turn = std::f64::consts::TAU * rad;
            let (mut down, mut along) = (0.0, 0.0);
            for m in out.moves.iter().filter(|m| {
                m.cut
                    && (m.from[0] - c[0]).hypot(m.from[1] - c[1]) < dia / 2.0
                    && m.to[2] < m.from[2]
            }) {
                let xy = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
                assert!(xy > 1e-6, "a straight plunge at {:?}", m.from);
                assert!(
                    (m.from[2] - m.to[2]) / xy <= tan * 1.001 + 1e-9,
                    "angle {angle:?}: a move at {:?} goes down at {}",
                    m.from,
                    (m.from[2] - m.to[2]) / xy
                );
                down += m.from[2] - m.to[2];
                along += xy;
            }
            // 0.5 mm above the stock down to the depth, at no more than the pass depth a turn
            assert!((down - 6.5).abs() < 1e-6, "went down {down}");
            // (the chords are a little shorter than the circle they follow)
            assert!(
                down / (along / turn) <= pass * 1.005,
                "{} a turn",
                down / (along / turn)
            );
        }
    }
}

#[test]
fn a_steep_helix_goes_down_no_faster_than_the_plunge_rate() {
    // a hole barely wider than the cutter at the steepest angle: nearly a plunge, so the helix slows to the plunge rate
    let mut d = project(
        "6 mm flat end mill",
        &[([30.0, 30.0], 6.5)],
        6.0,
        2.0,
        false,
    );
    d.ops[0].p.helix_a = Some(45.0);
    let (feed, plunge) = (1000.0, 300.0);
    for t in &mut d.tools {
        t.feed = feed;
        t.plunge = plunge;
    }
    let out = generate(&d, Units::Metric).unwrap();
    let (mut down, mut slowed) = (0, 0);
    for m in out
        .moves
        .iter()
        .filter(|m| m.cut && m.to[2] < m.from[2] - 1e-9)
    {
        let xy = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
        let dz = m.from[2] - m.to[2];
        let rate = m.feed * dz / xy.hypot(dz);
        // (a chord is a little shorter than the arc it stands for)
        assert!(rate <= plunge * 1.01, "{m:?} goes down at {rate} mm/min");
        down += 1;
        slowed += usize::from(m.feed < feed - 1.0);
    }
    assert!(
        down > 0 && slowed == down,
        "{slowed} of {down} moves down slowed"
    );
    // the flat turn at the bottom is back at the cutting feed
    assert!(out
        .moves
        .iter()
        .any(|m| m.cut && (m.feed - feed).abs() < 1e-6));

    // the default 3 degrees on a wide hole stays at the cutting feed
    let mut d = project(
        "6 mm flat end mill",
        &[([30.0, 30.0], 20.0)],
        6.0,
        2.0,
        false,
    );
    for t in &mut d.tools {
        t.feed = feed;
        t.plunge = plunge;
    }
    let out = generate(&d, Units::Metric).unwrap();
    assert!(out
        .moves
        .iter()
        .filter(|m| m.cut)
        .all(|m| (m.feed - feed).abs() < 1e-6));
}

#[test]
fn a_stepover_of_next_to_nothing_is_refused() {
    let mut d = project(
        "6 mm flat end mill",
        &[([40.0, 40.0], 60.0)],
        3.0,
        1.5,
        false,
    );
    for t in &mut d.tools {
        t.so = 0.001;
    }
    let e = generate(&d, Units::Metric).unwrap_err();
    assert!(e.contains("rings at every depth"), "{e}");
}

#[test]
fn shapes_bore_cannot_cut_are_left_out_with_a_note() {
    let mut d = project(
        "6 mm flat end mill",
        &[
            ([20.0, 20.0], 10.0),
            ([50.0, 20.0], 6.1),
            ([80.0, 20.0], 4.0),
        ],
        3.0,
        1.5,
        false,
    );
    let id = OperationId::from_wire(1);
    d.loops
        .push(shapes::new_rect([20.0, 50.0], [40.0, 70.0], 0.0, id));
    d.loops
        .push(shapes::new_ellipse([60.0, 50.0], [90.0, 70.0], id));
    // the same circle drawn twice is bored once
    d.loops.push(shapes::new_circle([20.0, 20.0], 5.0, id));
    // a hole the cutter does not fit in stops the job: Drill would make the 4 mm hole 6 mm wide
    let e = generate(&d, Units::Metric).unwrap_err();
    assert!(
        e.contains("Operation 1: 1 hole(s) are smaller than the tool. Choose a smaller tool"),
        "{e}"
    );
    d.loops
        .retain(|l| l.pts.first() != shapes::new_circle([80.0, 20.0], 2.0, None).pts.first());
    let out = generate(&d, Units::Metric).unwrap();
    let note = |s: &str| out.notes.iter().any(|n| n.contains(s));
    assert!(
        note("⚠ Op 1: 2 shapes are not circles and are left out. Cut them with a Pocket instead."),
        "{:?}",
        out.notes
    );
    assert!(
        note("⚠ Op 1: 1 hole is no wider than the 6 mm tool and is left out. Use Drill for it."),
        "{:?}",
        out.notes
    );
    let cut = cuts(&d, &out);
    assert_eq!(
        hole_problems(&cut, ([20.0, 20.0], 10.0), 3.0, 3.0),
        Vec::<String>::new()
    );
    // nothing is cut anywhere else, and the one hole is bored once
    for m in &cut {
        assert!(
            (m.to[0] - 20.0).hypot(m.to[1] - 20.0) < 2.0 + 0.001,
            "{m:?}"
        );
    }
    let once = {
        let mut one = d.clone();
        one.loops.pop();
        generate(&one, Units::Metric).unwrap()
    };
    assert_eq!(out.cut_len_mm, once.cut_len_mm);

    // only shapes it cannot cut: no toolpath, and the notes say why
    d.loops.retain(|l| !shapes::is_circle(l));
    let e = generate(&d, Units::Metric).unwrap_err();
    assert!(
        e.starts_with("No toolpath.") && e.contains("Operation 1: 2 shapes are not circles"),
        "{e}"
    );
}

#[test]
fn drill_points_a_hole_wider_than_the_tool_to_bore() {
    let mut d = project(
        "3 mm flat end mill",
        &[([20.0, 20.0], 10.0)],
        3.0,
        1.5,
        false,
    );
    d.ops[0].p.kind = OpKind::Drill;
    let out = generate(&d, Units::Metric).unwrap();
    assert!(
        out.notes.iter().any(|n| n.contains(
            "⚠ Op 1: 1 hole is wider than the 3 mm tool and comes out at the tool's size. Use Bore to cut it to size."
        )),
        "{:?}",
        out.notes
    );
}

#[test]
fn a_cutter_that_cannot_bore_to_size_is_refused() {
    let mut d = project("6 mm flat end mill", &HOLES, 3.0, 1.5, false);
    for shape in ["vbit", "ball"] {
        let t = d
            .tools
            .iter()
            .find(|t| t.shape == shape)
            .unwrap()
            .id
            .clone();
        d.ops[0].p.tool = t;
        let e = generate(&d, Units::Metric).unwrap_err();
        assert!(e.contains("Operation 1: Bore needs a flat end mill"), "{e}");
    }
    // a hole a hair wider than the cutter at a flat angle: thousands of turns are refused, not written
    let mut d = project(
        "6 mm flat end mill",
        &[([20.0, 20.0], 6.13)],
        9.0,
        3.0,
        false,
    );
    d.ops[0].p.helix_a = Some(0.5);
    let e = generate(&d, Units::Metric).unwrap_err();
    assert!(e.contains("turns. Raise the helix angle"), "{e}");
    d.ops[0].p.helix_a = Some(20.0);
    assert!(generate(&d, Units::Metric).is_ok());
}

#[test]
fn cold_warm_and_uncached_generation_write_the_same_program() {
    for arcs in [false, true] {
        let d = project("6 mm flat end mill", &HOLES, 6.0, 2.0, arcs);
        let plain = generate(&d, Units::Metric).unwrap();
        let cache = Cache::new();
        let cold = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
        let warm = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
        assert_eq!(plain.lines, cold.lines);
        assert_eq!(cold.lines, warm.lines);
        assert_eq!(cold.notes, warm.notes);
        assert_eq!(cold.time_min, warm.time_min);
        // the settings the cut reads change the program through the same cache
        for change in [
            |p: &mut patiocnc_core::model::OpParams| p.helix_a = Some(8.0),
            |p: &mut patiocnc_core::model::OpParams| p.dir = "conv".into(),
            |p: &mut patiocnc_core::model::OpParams| p.pass_depth = Some(3.0),
            |p: &mut patiocnc_core::model::OpParams| p.depth = 5.0,
        ] {
            let mut e = d.clone();
            change(&mut e.ops[0].p);
            let changed = generate_cached(&e, Units::Metric, &cache, &Cancel::never()).unwrap();
            assert_ne!(changed.lines, cold.lines);
            assert_eq!(changed.lines, generate(&e, Units::Metric).unwrap().lines);
        }
        // a cancelled run writes nothing
        let stop = Cancel::new();
        stop.cancel();
        assert!(generate_cached(&d, Units::Metric, &Cache::new(), &stop).is_err());
    }
}

#[test]
fn helical_quarters_keep_pitch_and_direction_in_the_program_text_and_replay() {
    use patiocnc_core::crosscheck::{Checker, Tol};
    use patiocnc_core::post::Post;
    use patiocnc_core::program::Event;
    use patiocnc_core::verify::{read, Fact, Motion};

    // 10 mm hole, 6 mm tool. The 0.5 mm pass limit wins over the helix angle:
    // five turns from +0.5 to -2 and one level turn, split into quarters.
    let mut d = project("6 mm flat end mill", &HOLES[..1], 2.0, 0.5, true);
    d.stock.zr = "ur".into();
    d.stock.zm = "top".into();
    let package = post("helical", 90);
    let out = generate_with(&d, Units::Metric, &package, &arcs_on()).unwrap();
    let rb = package.read_back(Units::Metric);
    let mut arcs = out
        .program
        .events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Event::Arc(a) => Some((i, a)),
            _ => None,
        });
    let mut quarters = 0;
    let trace = read(&out.lines, &rb, &mut |fact| {
        let Fact::Move(m) = fact else { return };
        if m.center.is_none() {
            return;
        }
        let (index, arc) = arcs.next().unwrap();
        assert_eq!(out.source[m.line - 1], Some(index));
        assert!(!arc.cw);
        assert_eq!(m.motion, Motion::Ccw);
        // Work coordinates have the upper right stock corner as zero.
        assert_eq!(m.center, Some([-100.0, -60.0]));
        quarters += 1;
        let z = (0.5 - 0.125 * quarters as f64).max(-2.0);
        assert_eq!(m.to[2], Some(z));
        assert_eq!(arc.to.z(), (quarters <= 20).then_some(z));
    });
    assert!(trace.hazards.is_empty(), "{:?}", trace.hazards);
    assert_eq!(quarters, 24);
    assert!(arcs.next().is_none());

    // Chord counts can differ. Integrate the signed sweep in stock coordinates
    // and check the depth at each endpoint, not just the final depth.
    let played = replay(&out.lines, &d);
    assert!(played.unknown.is_empty());
    for path in [&out.moves, &played.moves] {
        let mut turns = 0.0;
        for m in path.iter().filter(|m| m.cut) {
            let [x, y, z] = m.to;
            let (x, y) = (x - 20.0, y - 20.0);
            if x.hypot(y) < 1e-9 {
                continue; // exit to centre
            }
            let (a, b) = (m.from[0] - 20.0, m.from[1] - 20.0);
            // The fitted circle and the rounded text can differ by half a micron.
            assert!((x.hypot(y) - 2.0).abs() <= 0.0005, "{m:?}");
            let angle = (a * y - b * x).atan2(a * x + b * y);
            assert!(angle > 0.0);
            turns += angle / std::f64::consts::TAU;
            assert!((z - (0.5 - 0.5 * turns).max(-2.0)).abs() < 1e-8);
        }
        assert!((turns - 6.0).abs() < 1e-8);
    }

    // Same endpoints, centre, depth and line map, but the wrong way round.
    let check = |lines: &[String]| {
        let mut checker = Checker::new(&out.program.events, &out.source, &rb, Tol::new(&rb, 1.0));
        read(lines, &rb, &mut |fact| checker.fact(fact));
        checker.finish()
    };
    check(&out.lines).unwrap();
    let mut wrong = out.lines.clone();
    let at = wrong.iter().position(|l| l.starts_with("G3 ")).unwrap();
    wrong[at].replace_range(..2, "G2");
    // refused for the arc on the edited line, not for anything else
    let err = format!("{:?}", check(&wrong).unwrap_err());
    let line = format!("G-code line {}", at + 1);
    assert!(
        err.contains(&line) && err.contains("the arc does not match"),
        "{err}"
    );
}
