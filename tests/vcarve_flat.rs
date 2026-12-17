//! V-carve with a flat depth: the V-bit carves the sloped band along the edges, a flat end mill clears the floor inside, no ridge between them.
use patiocnc_core::ids::OperationId;
use patiocnc_core::role::ToolRole;
use patiocnc_core::{generate, shapes, sim::Sim, Units};

fn project(flat: Option<f64>, clear: bool) -> patiocnc_core::ProjectData {
    let mut d = shapes::blank_project().data;
    d.stock.w = 100.0;
    d.stock.h = 80.0;
    d.stock.t = 12.0;
    let mut v = d
        .tools
        .iter()
        .find(|t| t.shape == "vbit")
        .expect("a V-bit")
        .clone();
    v.id = "v90".into();
    v.angle = 90.0;
    v.dia = 12.0;
    v.name = "90 deg V-bit".into();
    d.tools.push(v);
    let flat_id = d
        .tools
        .iter()
        .find(|t| t.shape == "flat" && t.dia < 3.5)
        .expect("a small flat end mill")
        .id
        .clone();
    let mut p = shapes::default_op_params("v90");
    p.kind = patiocnc_core::opkind::OpKind::VCarve;
    p.depth = 5.0;
    p.flat = flat;
    if clear {
        p.tool2 = Some(flat_id);
    }
    d.ops.push(patiocnc_core::model::Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 2;
    d.act = OperationId::from_wire(1);
    d.loops.push(shapes::new_rect(
        [20.0, 20.0],
        [80.0, 60.0],
        0.0,
        OperationId::from_wire(1),
    ));
    d
}

fn floor_of(d: &patiocnc_core::ProjectData) -> (Vec<f64>, f64, f64) {
    let out = generate(d, Units::Metric).unwrap();
    let mut s = Sim::new(d, 400_000);
    s.advance(&out.moves, out.moves.len());
    let h =
        |x: f64, y: f64| s.at((x / s.cell).round() as usize, (y / s.cell).round() as usize) as f64;
    // every point of the interior, 3 mm or more from the edge
    let mut v = Vec::new();
    let mut y = 23.0;
    while y <= 57.0 {
        let mut x = 23.0;
        while x <= 77.0 {
            v.push(h(x, y));
            x += 1.7;
        }
        y += 1.7;
    }
    (v, h(21.0, 40.0), h(22.0, 40.0))
}

#[test]
fn the_flat_floor_is_level_and_the_walls_slope() {
    let d = project(Some(2.0), true);
    let out = generate(&d, Units::Metric).unwrap();
    assert!(
        out.moves.iter().any(|m| m.role == ToolRole::Second),
        "the flat end mill takes part"
    );
    assert!(
        out.moves
            .iter()
            .filter(|m| m.role != ToolRole::Second && m.cut)
            .all(|m| m.to[2] >= -2.0 - 1e-6),
        "the V-bit stops at the flat depth"
    );
    let (floor, near_edge, two_in) = floor_of(&d);
    let (lo, hi) = floor
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!(
        lo > -2.06 && hi < -1.94,
        "the floor must be level at -2: {lo:.3} .. {hi:.3}"
    );
    // a 90 degree V-bit: the wall is one mm deeper for every mm in
    assert!(
        (near_edge + 1.0).abs() < 0.12,
        "1 mm from the edge: {near_edge}"
    );
    assert!((two_in + 2.0).abs() < 0.12, "2 mm from the edge: {two_in}");
}

#[test]
fn without_a_flat_end_mill_the_v_bit_carves_the_floor_itself_to_the_same_depth() {
    let d = project(Some(2.0), false);
    let out = generate(&d, Units::Metric).unwrap();
    assert!(!out.moves.iter().any(|m| m.role == ToolRole::Second));
    let (floor, ..) = floor_of(&d);
    let (lo, hi) = floor
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    // the V-bit leaves small ridges between its rings (that is what the flat end mill is for), but never above the flat depth
    assert!(lo > -2.06 && hi < -1.8, "{lo:.3} .. {hi:.3}");
}

#[test]
fn a_shape_too_narrow_for_the_flat_floor_is_carved_by_the_v_bit_alone() {
    let mut d = project(Some(5.0), true);
    d.loops[0] = shapes::new_rect([20.0, 20.0], [80.0, 22.0], 0.0, OperationId::from_wire(1)); // Too narrow for the mill at any depth.
    let out = generate(&d, Units::Metric).unwrap();
    assert!(
        !out.moves.iter().any(|m| m.role == ToolRole::Second),
        "nothing for the flat end mill"
    );
    // A 90° cone just fits the 2 mm channel at a depth of 1 mm.
    let replay = patiocnc_core::replay::replay(&out.lines, &d);
    assert!(replay.unknown.is_empty());
    let mut deepest = 0.0_f64;
    for m in replay.moves.iter().filter(|m| m.cut) {
        assert_eq!(m.role, ToolRole::Main);
        for [x, y, z] in [m.from, m.to] {
            if z < 0.0 {
                // distance to the nearest wall, the ends at x = 20 and 80 included: concave inside the rectangle, so
                // the ends of each straight move bound the whole move
                let wall = (x - 20.).min(80. - x).min(y - 20.).min(22. - y);
                assert!(-z <= wall + 0.002, "{m:?}");
                deepest = deepest.max(-z);
            }
        }
    }
    assert!((deepest - 1.).abs() < 0.02, "depth {deepest}");
    assert!(
        out.notes.iter().any(|n| n.contains("no room")),
        "{:?}",
        out.notes
    );
}

#[test]
fn the_middle_of_a_thin_arm_that_dies_out_between_two_rings_is_carved_to_its_bottom() {
    // a T: its bar is 10 mm wide, so its middle is 5 mm deep for a 90 degree bit, but the bar's ring vanishes between two 0.3 mm steps
    let mut d = project(None, false);
    d.ops[0].p.depth = 10.0;
    let t = [
        [20.0, 50.0],
        [70.0, 50.0],
        [70.0, 60.0],
        [50.0, 60.0],
        [50.0, 80.0],
        [40.0, 80.0],
        [40.0, 60.0],
        [20.0, 60.0],
    ];
    d.loops[0] = shapes::new_poly(&t, true, OperationId::from_wire(1)).unwrap();
    let out = generate(&d, Units::Metric).unwrap();
    let mut s = Sim::new(&d, 1_000_000);
    s.advance(&out.moves, out.moves.len());
    let h =
        |x: f64, y: f64| s.at((x / s.cell).round() as usize, (y / s.cell).round() as usize) as f64;
    // along the middle of the bar, away from the stem: 5 mm (it used to stop 0.3 mm short)
    let worst = [27.0, 29.5, 32.0, 34.5, 55.5, 58.0, 60.5, 63.0]
        .iter()
        .map(|&x| h(x, 55.0))
        .fold(f64::MIN, f64::max);
    assert!(
        worst < -4.9,
        "the middle of the bar is only {worst:.2} deep"
    );
}

#[test]
fn the_flat_end_mill_is_listed_as_a_tool_of_the_operation() {
    use patiocnc_core::{setupsheet, split, summary};
    let mut d = project(Some(2.0), true);
    d.machine = Some(patiocnc_core::model::Machine::default());
    let flat_name = d
        .tools
        .iter()
        .find(|t| Some(&t.id) == d.ops[0].p.tool2.as_ref())
        .unwrap()
        .name
        .clone();
    // the setup sheet lists both tools, in the order they are used
    let parts = patiocnc_core::pieces::generate_parts(&d, Units::Metric).unwrap();
    let html = setupsheet::html(
        &d,
        &parts,
        Units::Metric,
        &setupsheet::SheetInfo {
            version: "0".into(),
        },
        "t",
    );
    assert!(
        html.contains("90 deg V-bit") && html.contains(&flat_name),
        "the sheet names both tools"
    );
    let first = html.find("90 deg V-bit").unwrap();
    assert!(html.find(&flat_name).unwrap() < first, "the end mill first");
    // so does the summary at the top of the G-code
    let out = generate(&d, Units::Metric).unwrap();
    let tools = summary::describe(&d, &out, Units::Metric, false)
        .into_iter()
        .find(|r| r.label == "Tools")
        .unwrap()
        .text;
    assert!(
        tools.contains("90 deg V-bit")
            && tools.contains(&flat_name)
            && tools.contains("pauses 1 time"),
        "{tools}"
    );
    // and a file per tool does not cut the operation in two
    d.ops.push(patiocnc_core::model::Operation {
        name: String::new(),
        id: OperationId::from_wire(2).unwrap(),
        p: d.ops[0].p.clone(),
    });
    d.loops.push(shapes::new_rect(
        [20.0, 20.0],
        [80.0, 60.0],
        0.0,
        OperationId::from_wire(2),
    ));
    assert_eq!(
        split::groups(&d, split::Split::PerTool).len(),
        2,
        "each flat-floor V-carve is a file of its own"
    );
    // without "Clear with" nothing changes: one tool
    let plain = project(Some(2.0), false);
    assert_eq!(split::groups(&plain, split::Split::PerTool).len(), 1);
}

#[test]
fn custom_feeds_go_to_the_tool_they_were_set_for() {
    use patiocnc_core::model::CustomFeeds;
    let mut d = project(Some(2.0), true);
    let base = generate(&d, Units::Metric).unwrap();
    let feeds = |o: &patiocnc_core::Output, alt: bool| -> Vec<f64> {
        let mut v: Vec<f64> = o
            .moves
            .iter()
            .filter(|m| m.cut && (m.role == ToolRole::Second) == alt && m.to[2] == m.from[2])
            .map(|m| (m.feed * 10.0).round() / 10.0)
            .collect();
        v.sort_by(|a, b| a.total_cmp(b));
        v.dedup();
        v
    };
    let (v0, f0) = (feeds(&base, false), feeds(&base, true));
    // the flat end mill's own feed: the V-bit's moves stay as they were
    d.ops[0].p.custom2 = Some(CustomFeeds {
        feed: Some(123.0),
        ..Default::default()
    });
    let o = generate(&d, Units::Metric).unwrap();
    assert_eq!(
        feeds(&o, false),
        v0,
        "the V-bit is not changed by the flat end mill's values"
    );
    assert_ne!(feeds(&o, true), f0);
    assert!(
        feeds(&o, true).iter().all(|&f| (f - 123.0).abs() < 0.2),
        "{:?}",
        feeds(&o, true)
    );
    // the V-bit's own feed: the flat end mill's moves stay as they were
    d.ops[0].p.custom2 = None;
    d.ops[0].p.custom = Some(CustomFeeds {
        feed: Some(321.0),
        ..Default::default()
    });
    let o = generate(&d, Units::Metric).unwrap();
    assert_eq!(
        feeds(&o, true),
        f0,
        "the flat end mill is not changed by the V-bit's values"
    );
    assert!(
        feeds(&o, false).iter().all(|&f| (f - 321.0).abs() < 0.2),
        "{:?}",
        feeds(&o, false)
    );
}

fn decorative_project() -> patiocnc_core::ProjectData {
    let mut d = project(Some(5.25), true);
    d.stock.w = 150.0;
    d.stock.h = 110.0;
    d.ops[0].p.depth = 10.5;
    let flat = d
        .tools
        .iter_mut()
        .find(|t| Some(&t.id) == d.ops[0].p.tool2.as_ref())
        .unwrap();
    flat.dia = 8.0;
    // A broad compartment, an island, a thin arm, and two disconnected ornaments.
    let panel = [
        [10., 10.],
        [95., 10.],
        [95., 29.],
        [133., 29.],
        [136., 32.],
        [133., 35.],
        [95., 35.],
        [95., 66.],
        [10., 66.],
    ];
    d.loops[0] = shapes::new_poly(&panel, true, OperationId::from_wire(1)).unwrap();
    d.loops.push(shapes::new_rect(
        [44., 29.],
        [61., 47.],
        0.,
        OperationId::from_wire(1),
    ));
    for cx in [32., 103.] {
        let points: Vec<_> = (0..24)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / 24.;
                let r = if i % 2 == 0 { 14. } else { 6. };
                [cx + r * a.cos(), 89. + r * a.sin()]
            })
            .collect();
        d.loops
            .push(shapes::new_poly(&points, true, OperationId::from_wire(1)).unwrap());
    }
    d
}

fn report_metrics(out: &patiocnc_core::Output) {
    let distance = |m: &patiocnc_core::moves::Move| {
        (m.to[0] - m.from[0])
            .hypot(m.to[1] - m.from[1])
            .hypot(m.to[2] - m.from[2])
    };
    let rapid: f64 = out.moves.iter().filter(|m| !m.cut).map(distance).sum();
    let plunges = out
        .moves
        .iter()
        .filter(|m| m.cut && m.from[..2] == m.to[..2] && m.from[2] > m.to[2])
        .count();
    let paths = out
        .moves
        .iter()
        .enumerate()
        .filter(|(i, m)| {
            m.cut
                && (*i == 0
                    || !out.moves[*i - 1].cut
                    || out.moves[*i - 1].pass != m.pass
                    || out.moves[*i - 1].role != m.role)
        })
        .count();
    eprintln!(
        "paths={paths} cut={:.2}mm rapid={rapid:.2}mm plunges={plunges} time={:.3}min",
        out.cut_len_mm, out.time_min
    );
}

#[test]
fn mixed_width_decoration_with_an_island_and_flat_floor() {
    let d = decorative_project();
    let out = generate(&d, Units::Metric).unwrap();
    report_metrics(&out);
    assert!(
        out.moves
            .iter()
            .any(|m| m.role == ToolRole::Second && m.cut),
        "{:?}",
        out.notes
    );
    let gcode = out.lines.join("\n");
    assert!(gcode.contains("V-carve, flat floor, tool 8 mm"));
    let tool_changes: Vec<_> = out
        .program
        .events
        .iter()
        .filter_map(|event| {
            if let patiocnc_core::program::Event::ToolChange { tool } = event {
                Some(tool.id.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(tool_changes, [d.ops[0].p.tool2.as_deref().unwrap(), "v90"]);
    let replay = patiocnc_core::replay::replay(&out.lines, &d);
    assert!(replay
        .moves
        .iter()
        .any(|m| m.role == ToolRole::Second && m.cut));
    assert!(replay.moves.iter().any(|m| m.role != ToolRole::Second
        && m.cut
        && m.from[..2] != m.to[..2]
        && (m.from[2] - m.to[2]).abs() > 0.02));
    assert!(out.time_min < 12.0 && out.cut_len_mm < 11_500.0);
    assert!(
        out.moves
            .iter()
            .filter(|m| m.cut && m.from[..2] == m.to[..2] && m.from[2] > m.to[2])
            .count()
            < 195
    );
    let mut sim = Sim::new(&d, 650_000);
    assert_eq!(sim.tool_radius(1), 4.0);
    sim.advance(&out.moves, out.moves.len());
    let h = |x: f64, y: f64| {
        sim.at(
            (x / sim.cell).round() as usize,
            (y / sim.cell).round() as usize,
        )
    };
    assert!(h(28., 37.) < -5.15);
    assert!(h(52., 38.) > -0.02);
    assert!((h(118., 32.) + 3.).abs() < 0.18);
    assert!(out
        .moves
        .iter()
        .filter(|m| m.cut)
        .all(|m| m.to[2] >= -5.25001));

    // Sample the replayed program over the whole design, including the
    // island, outside edges, sharp ornaments, narrow arm and flat floor.
    sim.reset();
    sim.advance(&replay.moves, replay.moves.len());
    let edges: Vec<_> = d
        .loops
        .iter()
        .flat_map(|shape| {
            let path = shape.path();
            path.iter()
                .copied()
                .zip(path.iter().copied().cycle().skip(1))
                .map(|(a, b)| (a.map(|v| v as f64 / 1000.), b.map(|v| v as f64 / 1000.)))
                .collect::<Vec<_>>()
        })
        .collect();
    let clearance_at = |x: f64, y: f64| {
        let mut inside = false;
        let mut clearance = f64::INFINITY;
        for &([ax, ay], [bx, by]) in &edges {
            let (dx, dy) = (bx - ax, by - ay);
            if (ay > y) != (by > y) && x < ax + dx * (y - ay) / dy {
                inside = !inside;
            }
            let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
            clearance = clearance.min((x - ax - t * dx).hypot(y - ay - t * dy));
        }
        if inside {
            clearance
        } else {
            -clearance
        }
    };
    for iy in (0..sim.ny).step_by(5) {
        for ix in (0..sim.nx).step_by(5) {
            let (x, y) = (ix as f64 * sim.cell, iy as f64 * sim.cell);
            let target = -clearance_at(x, y).clamp(0., 5.25);
            let actual = f64::from(sim.at(ix, iy));
            assert!(
                (actual - target).abs() < 0.18,
                "({x:.2}, {y:.2}): {actual:.3} vs {target:.3}"
            );
        }
    }

    // Check the emitted cutter envelope independently of the height-field grid.
    for m in replay.moves.iter().filter(|m| m.cut) {
        let steps = ((m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) / 0.2)
            .ceil()
            .max(1.) as usize;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let [x, y, z] =
                std::array::from_fn(|axis| m.from[axis] + t * (m.to[axis] - m.from[axis]));
            if z >= 0. {
                continue;
            }
            let required = if m.role == ToolRole::Second {
                4. - z
            } else {
                -z
            };
            let clearance = clearance_at(x, y);
            assert!(
                clearance + 0.002 >= required,
                "({x:.3}, {y:.3}, {z:.3}): {clearance:.3} < {required:.3}"
            );
        }
    }
}

#[test]
fn the_v_bit_respects_both_pass_depth_limits() {
    let mut d = project(Some(2.0), true);
    d.tools.iter_mut().find(|t| t.id == "v90").unwrap().pd = 0.8;
    for limit in [0.6_f64, 1.5] {
        d.ops[0].p.pass_depth = Some(limit);
        let out = generate(&d, Units::Metric).unwrap();
        let plunges: Vec<_> = out
            .moves
            .iter()
            .filter(|m| {
                m.cut
                    && m.role != ToolRole::Second
                    && m.from[..2] == m.to[..2]
                    && m.from[2] > m.to[2]
            })
            .collect();
        assert!(!plunges.is_empty());
        for m in plunges {
            assert!(
                m.from[2].min(0.) - m.to[2] <= limit.min(0.8) + 0.001,
                "{m:?}"
            );
        }
    }
}

#[test]
fn the_v_bit_finishes_a_floor_too_narrow_for_the_end_mill() {
    let mut d = decorative_project();
    d.loops.push(shapes::new_rect(
        [111., 48.],
        [143., 61.],
        0.,
        OperationId::from_wire(1),
    ));
    let out = generate(&d, Units::Metric).unwrap();
    assert!(out
        .moves
        .iter()
        .any(|m| m.cut && m.role == ToolRole::Second));
    let roughing: Vec<_> = out
        .moves
        .iter()
        .filter(|m| m.cut && m.role == ToolRole::Second && m.to[0] > 111. && m.to[1] > 48.)
        .collect();
    assert!(
        !roughing.is_empty(),
        "the end mill fits in this pocket at a shallow depth"
    );
    assert!(roughing.iter().all(|m| m.to[2] > -5.25));
    let mut sim = Sim::new(&d, 500_000);
    sim.advance(&out.moves, out.moves.len());
    for x in [118., 123., 130., 136.] {
        let z = sim.at(
            (x / sim.cell).round() as usize,
            (54.5 / sim.cell).round() as usize,
        );
        assert!((z + 5.25).abs() < 0.10, "rest floor at x={x}: {z}");
    }
}

#[test]
fn the_diamond_is_roughed_shallow_and_engraved_in_one_medial_traverse() {
    let mut d = project(Some(5.25), true);
    d.ops[0].p.depth = 10.5;
    d.ops[0].p.flat_pass = Some(5.);
    d.tools.iter_mut().find(|t| t.id == "v90").unwrap().pd = 6.;
    let mill = d
        .tools
        .iter_mut()
        .find(|t| Some(&t.id) == d.ops[0].p.tool2.as_ref())
        .unwrap();
    mill.dia = 8.;
    mill.pd = 5.;
    d.loops[0] = shapes::new_poly(
        &[[20., 40.], [45., 32.], [70., 40.], [45., 48.]],
        true,
        OperationId::from_wire(1),
    )
    .unwrap();

    let out = generate(&d, Units::Metric).unwrap();
    let moves = patiocnc_core::replay::replay(&out.lines, &d).moves;
    let first_finish = moves
        .iter()
        .position(|m| m.cut && m.role != ToolRole::Second)
        .unwrap();
    assert!(moves[..first_finish]
        .iter()
        .any(|m| m.cut && m.role == ToolRole::Second && (m.to[2] + 2.625).abs() < 0.001));
    assert!(moves[first_finish..]
        .iter()
        .all(|m| !m.cut || m.role != ToolRole::Second));

    // The full-depth cut climbs to both original tips along the same route.
    // Separate floor cleanup paths cannot satisfy this check.
    let medial = moves[first_finish..].split(|m| !m.cut).any(|run| {
        let on_spine = |m: &&patiocnc_core::moves::Move| (m.to[1] - 40.).abs() < 0.002;
        let points: Vec<_> = run.iter().filter(on_spine).map(|m| m.to).collect();
        points.iter().any(|p| p[0] < 20.01 && p[2].abs() < 0.02)
            && points.iter().any(|p| p[0] > 69.99 && p[2].abs() < 0.02)
            && points.iter().any(|p| (p[2] + 5.25).abs() < 0.02)
    });
    assert!(
        medial,
        "the V-bit must follow the spine through the capped center"
    );
}

#[test]
fn clearing_eligibility_survives_the_old_v_offset_iteration_limit() {
    let mut d = project(Some(160.0), true);
    d.stock.w = 400.0;
    d.stock.h = 400.0;
    d.stock.t = 190.0;
    d.ops[0].p.depth = 175.0;
    d.loops[0] = shapes::new_rect([20., 20.], [380., 380.], 0., OperationId::from_wire(1));
    let v = d.tools.iter_mut().find(|t| t.id == "v90").unwrap();
    v.dia = 350.;
    v.so = 0.01;
    v.pd = 45.;
    let clear = d
        .tools
        .iter_mut()
        .find(|t| Some(&t.id) == d.ops[0].p.tool2.as_ref())
        .unwrap();
    clear.dia = 8.;
    clear.pd = 30.;
    // The old 0.05 mm V-offset step hit the 3000-iteration ceiling
    // short of the floor, even though its 40 mm square accepts the mill.
    let out = generate(&d, Units::Metric).unwrap();
    assert!(out
        .moves
        .iter()
        .any(|m| m.role == ToolRole::Second && m.cut && (m.to[2] + 160.).abs() < 1e-6));
}

#[test]
fn a_ball_profile_still_carves_with_the_offset_fallback() {
    let mut d = project(Some(1.0), true);
    d.tools.iter_mut().find(|t| t.id == "v90").unwrap().shape = "ball".into();
    let out = generate(&d, Units::Metric).unwrap();
    assert!(out
        .notes
        .iter()
        .any(|n| n.contains("profile uses offset paths")));
    assert!(out
        .moves
        .iter()
        .any(|m| m.cut && m.role == ToolRole::Second));
    let mut sim = Sim::new(&d, 180_000);
    sim.advance(&out.moves, out.moves.len());
    let h = |x: f64, y: f64| {
        sim.at(
            (x / sim.cell).round() as usize,
            (y / sim.cell).round() as usize,
        )
    };
    assert!((h(45., 40.) + 1.).abs() < 0.05);
    assert!(h(19., 40.).abs() < 0.02);
}

#[test]
fn the_clearing_stepdown_is_independent_and_capped_by_the_end_mill() {
    let mut d = project(Some(2.0), true);
    let id = d.ops[0].p.tool2.clone().unwrap();
    d.tools.iter_mut().find(|t| t.id == id).unwrap().pd = 0.8;
    d.ops[0].p.pass_depth = Some(0.25);

    for (setting, expected_passes) in [(None, 8), (Some(0.55), 4), (Some(5.0), 3)] {
        d.ops[0].p.flat_pass = setting;
        let out = generate(&d, Units::Metric).unwrap();
        let mut depths: Vec<_> = out
            .moves
            .iter()
            .filter(|m| {
                m.cut
                    && m.role == ToolRole::Second
                    && m.to[2] < 0.0
                    && m.from[2] == m.to[2]
                    && m.from[..2] != m.to[..2]
            })
            .map(|m| m.to[2])
            .collect();
        depths.sort_by(|a, b| b.total_cmp(a));
        depths.dedup();
        assert_eq!(depths.len(), expected_passes, "{setting:?}: {depths:?}");
        let limit = setting.unwrap_or(0.25_f64).min(0.8);
        let mut previous = 0.0;
        for depth in depths {
            assert!(previous - depth <= limit + 1e-9);
            previous = depth;
        }
        assert!((previous + 2.0).abs() < 1e-9);
    }
}

#[test]
fn wall_stock_is_left_by_the_end_mill_and_finished_by_the_v_bit() {
    use patiocnc_core::{pieces, replay::replay, setupsheet, summary};

    let mut d = project(Some(2.0), true);
    d.ops[0].p.flat_stock = Some(1.0);
    d.ops[0].p.flat_pass = Some(0.6);
    let id = d.ops[0].p.tool2.as_deref().unwrap();
    let mill = d.tools.iter().find(|t| t.id == id).unwrap();
    let parts = pieces::generate_parts(&d, Units::Metric).unwrap();
    let out = &parts[0].out;
    let changes: Vec<_> = out
        .program
        .events
        .iter()
        .filter_map(|event| match event {
            patiocnc_core::program::Event::ToolChange { tool } => Some(tool.id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(changes, [id, "v90"]);

    let sheet = setupsheet::html(
        &d,
        &parts,
        Units::Metric,
        &setupsheet::SheetInfo {
            version: "0".into(),
        },
        "Wall stock",
    );
    assert!(sheet.find(&mill.name).unwrap() < sheet.find("90 deg V-bit").unwrap());
    let tools = summary::describe(&d, out, Units::Metric, false)
        .into_iter()
        .find(|r| r.label == "Tools")
        .unwrap()
        .text;
    assert!(tools.find(&mill.name).unwrap() < tools.find("90 deg V-bit").unwrap());

    let moves = replay(&out.lines, &d).moves;
    let finish = moves
        .iter()
        .position(|m| m.cut && m.role != ToolRole::Second)
        .unwrap();
    assert!(moves[..finish]
        .iter()
        .any(|m| m.cut && m.role == ToolRole::Second));
    assert!(!moves[finish..]
        .iter()
        .any(|m| m.cut && m.role == ToolRole::Second));
    assert!(moves
        .iter()
        .filter(|m| m.cut && m.role == ToolRole::Second)
        .all(|m| m.to[0] >= 21.0 + mill.dia / 2.0 - m.to[2] - 0.001));

    let mut sim = Sim::new(&d, 500_000);
    let sample = |s: &Sim, x: f64| {
        s.at(
            (x / s.cell).round() as usize,
            (40.0 / s.cell).round() as usize,
        )
    };
    sim.advance(&moves, finish);
    assert!(sample(&sim, 22.4) > -1.5);
    assert!((sample(&sim, 32.0) + 2.0).abs() < 0.05);
    sim.advance(&moves, moves.len());
    assert!((sample(&sim, 22.4) + 2.0).abs() < 0.10);

    let json = serde_json::to_string(&d).unwrap();
    let saved: patiocnc_core::ProjectData = serde_json::from_str(&json).unwrap();
    assert_eq!(saved.ops[0].p.flat_pass, Some(0.6));
    assert_eq!(saved.ops[0].p.flat_stock, Some(1.0));

    d.ops[0].p.flat_stock = Some(100.0);
    let fallback = generate(&d, Units::Metric).unwrap();
    assert!(!fallback
        .moves
        .iter()
        .any(|m| m.role == ToolRole::Second && m.cut));
    assert!(fallback
        .notes
        .iter()
        .any(|note| note.contains("has no room")));
}

#[test]
fn split_setup_uses_the_first_emitted_tool_including_clearing_fallback() {
    use patiocnc_core::{model::Operation, program::Event, split};

    let mut d = project(Some(2.0), true);
    let mill = d
        .tools
        .iter_mut()
        .find(|t| Some(&t.id) == d.ops[0].p.tool2.as_ref())
        .unwrap();
    mill.name = "Clearing end mill".into();
    let mill = mill.clone();
    let mut before = shapes::default_op_params(&mill.id);
    before.kind = patiocnc_core::opkind::OpKind::Online;
    before.depth = 1.0;
    d.ops.insert(
        0,
        Operation {
            name: String::new(),
            id: OperationId::from_wire(2).unwrap(),
            p: before,
        },
    );
    d.loops.push(shapes::new_rect(
        [1.0, 1.0],
        [5.0, 5.0],
        0.0,
        OperationId::from_wire(2),
    ));

    for stock in [0.0, 1.0, 100.0] {
        d.ops[1].p.flat_stock = Some(stock);
        let expected = if stock < 100.0 {
            mill.id.as_str()
        } else {
            "v90"
        };
        let expected_name = if stock < 100.0 {
            mill.name.as_str()
        } else {
            "90 deg V-bit"
        };
        for mode in [split::Split::PerOperation, split::Split::PerTool] {
            let plan = split::plan(&d, mode);
            let files = split::generate_files(&d, Units::Metric, mode).unwrap();
            let file = &files[1];
            let first = file
                .out
                .program
                .events
                .iter()
                .find_map(|event| match event {
                    Event::ToolChange { tool } => Some(tool.id.as_str()),
                    _ => None,
                })
                .unwrap();
            assert_eq!(first, expected);
            let instruction =
                format!("(Before you start: change to {expected_name} and touch off Z0 again.)");
            assert!(
                file.out.lines.contains(&instruction),
                "{:?}",
                file.out
                    .lines
                    .iter()
                    .filter(|l| l.contains("Before you start"))
                    .collect::<Vec<_>>()
            );
            if mode == split::Split::PerTool {
                assert!(file.label.starts_with(expected_name));
            }
            assert_eq!(
                file.suffix, plan[1].1,
                "preview and saved filename agree even on fallback"
            );
        }
    }
}

#[test]
fn an_end_mill_too_wide_for_the_floor_clears_as_deep_as_it_fits_and_says_what_would_fit() {
    // 8 mm wide: the floor at 3 mm is 2 mm wide, too narrow for the 3.175 mm end mill.
    let mut d = project(Some(3.0), true);
    d.ops[0].p.flat_pass = Some(1.5);
    d.loops[0] = shapes::new_rect([20.0, 36.0], [80.0, 44.0], 0.0, OperationId::from_wire(1));
    let out = generate(&d, Units::Metric).unwrap();
    let deepest = out
        .moves
        .iter()
        .filter(|m| m.cut && m.role == ToolRole::Second)
        .map(|m| -m.to[2])
        .fold(0.0, f64::max);
    // It fits down to (8 - 3.175 - 2 * 0.04) / 2 = 2.37 mm, not only to the 1.5 mm pass split.
    assert!(deepest > 2.2 && deepest < 2.4, "{deepest}");
    let notes: Vec<_> = out.notes.iter().map(|n| n.text.as_str()).collect();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("does not fit on the floor at the flat depth")),
        "{notes:?}"
    );
    assert!(
        notes
            .iter()
            .any(|n| n.contains("An end mill of 1.8 mm or less")),
        "{notes:?}"
    );
    // The 1.9 mm offset leaves a sliver that does not survive path cleanup.
    let id = d.ops[0].p.tool2.clone().unwrap();
    for (dia, reaches) in [(1.9, false), (1.8, true)] {
        d.tools.iter_mut().find(|t| t.id == id).unwrap().dia = dia;
        let retry = generate(&d, Units::Metric).unwrap();
        assert_eq!(
            retry
                .moves
                .iter()
                .any(|m| m.cut && m.role == ToolRole::Second && (m.to[2] + 3.0).abs() < 1e-6),
            reaches,
            "diameter {dia}"
        );
    }
    // The V-bit still finishes the whole floor to the flat depth.
    assert!(out
        .moves
        .iter()
        .any(|m| m.cut && m.role != ToolRole::Second && (m.to[2] + 3.0).abs() < 1e-6));
}

/// The reported layout: a 12 mm 90° V-bit (4 mm stepdown) and an 8 mm end mill, 5.25 mm flat
/// depth: in a 17.5 mm wide rectangle the end mill fits down to about 4.7 mm, not on the floor.
fn narrow_floor_project(rects: &[[f64; 4]]) -> patiocnc_core::ProjectData {
    let mut d = project(Some(5.25), true);
    d.stock.w = 200.0;
    d.stock.h = 150.0;
    d.ops[0].p.depth = 10.5;
    let id = d.ops[0].p.tool2.clone().unwrap();
    let flat = d.tools.iter_mut().find(|t| t.id == id).unwrap();
    flat.dia = 8.0;
    flat.pd = 5.0;
    let v = d.tools.iter_mut().find(|t| t.id == "v90").unwrap();
    v.pd = 4.0;
    d.loops.clear();
    for &[x0, y0, x1, y1] in rects {
        d.loops.push(shapes::new_rect(
            [x0, y0],
            [x1, y1],
            0.0,
            OperationId::from_wire(1),
        ));
    }
    d
}

/// V-bit cutting length (mm) at constant `z` inside `[x0, y0, x1, y1]`.
fn v_len_at(out: &patiocnc_core::Output, z: f64, [x0, y0, x1, y1]: [f64; 4]) -> f64 {
    out.moves
        .iter()
        .filter(|m| {
            m.cut
                && m.role != ToolRole::Second
                && (m.from[2] - z).abs() < 1e-3
                && (m.to[2] - z).abs() < 1e-3
                && [m.from, m.to]
                    .iter()
                    .all(|p| (x0..=x1).contains(&p[0]) && (y0..=y1).contains(&p[1]))
        })
        .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
        .sum()
}

#[test]
fn a_floor_the_end_mill_never_reaches_gets_the_full_floor_stepover() {
    let narrow = [20.0, 20.0, 37.5, 80.0];
    let wide = [60.0, 20.0, 120.0, 80.0];
    // The end mill clears the wide floor; the narrow one is the V-bit's alone.
    let both = generate(&narrow_floor_project(&[narrow, wide]), Units::Metric).unwrap();
    assert!(both.moves.iter().any(|m| m.cut
        && m.role == ToolRole::Second
        && m.to[0] > 60.0
        && (m.to[2] + 5.25).abs() < 1e-3));
    let mut alone = narrow_floor_project(&[narrow]);
    alone.ops[0].p.tool2 = None;
    let alone = generate(&alone, Units::Metric).unwrap();
    // The finer stepover for leftover patches beside an end-mill floor would nearly double it.
    let (with_mill, without) = (
        v_len_at(&both, -5.25, narrow),
        v_len_at(&alone, -5.25, narrow),
    );
    assert!(
        with_mill < without * 1.15,
        "{with_mill:.0} mm of V-bit floor with the end mill, {without:.0} mm without"
    );
}

#[test]
fn the_v_bit_skips_its_upper_floor_pass_where_the_end_mill_cleared() {
    let narrow = [20.0, 20.0, 37.5, 80.0];
    let out = generate(&narrow_floor_project(&[narrow]), Units::Metric).unwrap();
    let mill_depth = out
        .moves
        .iter()
        .filter(|m| m.cut && m.role == ToolRole::Second)
        .map(|m| -m.to[2])
        .fold(0.0, f64::max);
    assert!(mill_depth > 4.5 && mill_depth < 5.0, "{mill_depth}");
    // The V-bit's 4 mm stepdown splits the 5.25 mm floor into passes at 2.625 and 5.25 mm. The
    // end mill already cleared the floor's width at 2.625 mm, so only edge pieces remain there.
    let (upper, floor) = (
        v_len_at(&out, -2.625, narrow),
        v_len_at(&out, -5.25, narrow),
    );
    assert!(floor > 1000.0, "{floor}");
    assert!(
        upper < floor * 0.15,
        "{upper:.0} mm at 2.625 mm, {floor:.0} mm at the floor"
    );
}

#[test]
fn recommended_mill_actually_clears_a_borderline_floor() {
    // At 5.25 mm depth this leaves 1.56 mm. A 1.5 mm mill passes the
    // approximate disk test but needs 1.58 mm including path padding.
    let mut d = narrow_floor_project(&[[20.0, 20.0, 32.06, 80.0]]);
    let out = generate(&d, Units::Metric).unwrap();
    let note = out
        .notes
        .iter()
        .find_map(|n| n.text.split_once("An end mill of "))
        .unwrap()
        .1;
    let dia: f64 = note.split_whitespace().next().unwrap().parse().unwrap();
    let id = d.ops[0].p.tool2.clone().unwrap();
    d.tools.iter_mut().find(|t| t.id == id).unwrap().dia = dia;
    let retry = generate(&d, Units::Metric).unwrap();
    assert!(
        retry
            .moves
            .iter()
            .any(|m| m.cut && m.role == ToolRole::Second && (m.to[2] + 5.25).abs() < 1e-6),
        "{note}"
    );
}

#[test]
fn zero_wall_stock_replays_both_cutters_in_the_lifted_work_frame() {
    // A sharp 90° bit needs one mm of wall for every mm of depth.
    // The clearing mill needs that same inset plus its own radius.
    let mut d = project(Some(2.0), true);
    d.stock.zr = "c".into();
    d.stock.zm = "h".into();
    d.stock.zh = 3.25;
    d.ops[0].p.flat_stock = Some(0.0); // the default wall stock, written out (the same as None)
    d.ops[0].p.flat_pass = Some(0.6);
    d.ops[0].p.ramp = false; // Make each plunge expose the full layer increment.
    let id = d.ops[0].p.tool2.as_deref().unwrap();
    let radius = d.tools.iter().find(|t| t.id == id).unwrap().dia / 2.0;
    for (air, units) in [(false, Units::Metric), (true, Units::Imperial)] {
        d.ops[0].p.air = air;
        let lift = if air { 10.0 } else { 0.0 };
        let out = generate(&d, units).unwrap();
        let r = patiocnc_core::replay::replay(&out.lines, &d);
        assert!(r.unknown.is_empty());
        let mut mill_depth = 0.0_f64;
        let mut v_depth = 0.0_f64;
        let mut min_margin = f64::INFINITY;
        // Allow for rounding of X/Y and Z in the inch program.
        let tol = 0.004;
        for m in r.moves.iter().filter(|m| m.cut) {
            for [x, y, z] in [m.from, m.to] {
                let depth = lift - z;
                if depth <= 0.0 {
                    continue;
                }
                assert!(depth <= 2.0 + tol, "{m:?}");
                let wall = (x - 20.).min(80. - x).min(y - 20.).min(60. - y);
                assert!(wall >= depth - tol, "{m:?}");
                if m.role == ToolRole::Second {
                    assert_eq!(v_depth, 0.0, "mill returned after finishing started");
                    assert!(depth <= mill_depth + 0.6 + tol, "{m:?}");
                    mill_depth = mill_depth.max(depth);
                    min_margin = min_margin.min(wall - depth - radius);
                } else {
                    assert_eq!(m.role, ToolRole::Main);
                    assert!((mill_depth - 2.).abs() <= tol, "missing clearing");
                    v_depth = v_depth.max(depth);
                }
            }
        }
        assert!((v_depth - 2.).abs() <= tol, "finish depth {v_depth}");
        // Clearing pads its paths by 0.04 mm even with zero requested stock.
        assert!((min_margin - 0.04).abs() <= tol, "margin {min_margin}");
    }
}
