//! Corner relief (dogbone and T-bone) on Profile and Pocket operations: material removal in `Sim`,
//! interactions with finishing pass, holding tabs, ramp, lead-in, corner slowdown and trochoidal
//! clearing, plus `verify` checks.
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Operation, ProjectData, TabPt};
use patiocnc_core::{generate, shapes, sim::Sim, verify, Units};

fn blank_6mm(w: f64, h: f64, t: f64) -> (ProjectData, String) {
    let mut d = shapes::blank_project().data;
    for (i, tool) in d.tools.iter_mut().enumerate() {
        tool.id = format!("t{:02}", i + 1);
    }
    d.stock.w = w;
    d.stock.h = h;
    d.stock.t = t;
    let t6 = d
        .tools
        .iter()
        .find(|t| (t.dia - 6.0).abs() < 0.01 && t.shape == "flat")
        .expect("6 mm flat end mill")
        .id
        .clone();
    (d, t6)
}

fn pocket_40x20(corners: Option<&str>, ramp: bool) -> ProjectData {
    let (mut d, t6) = blank_6mm(60.0, 40.0, 10.0);
    let mut p = shapes::default_op_params(&t6);
    p.kind = patiocnc_core::opkind::OpKind::Pocket;
    p.depth = 4.0;
    p.pass_depth = Some(2.0);
    p.ramp = ramp;
    p.corners = corners.map(str::to_string);
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 1;
    d.act = OperationId::from_wire(1);
    d.loops.push(shapes::new_rect(
        [10.0, 10.0],
        [50.0, 30.0],
        0.0,
        OperationId::from_wire(1),
    ));
    d
}

fn sim_z(sim: &Sim, x: f64, y: f64) -> f32 {
    let ix = ((x / sim.cell).round() as usize).min(sim.nx - 1);
    let iy = ((y / sim.cell).round() as usize).min(sim.ny - 1);
    sim.at(ix, iy)
}

fn run_sim(d: &ProjectData) -> (patiocnc_core::Output, Sim) {
    let out = generate(d, Units::Metric).expect("generate");
    let hazards = verify::hazards(&out.lines);
    assert!(hazards.is_empty(), "verify hazards: {hazards:?}");
    let mut sim = Sim::new(d, 1_000_000);
    sim.advance(&out.moves, out.moves.len());
    (out, sim)
}

/// The four probe points 0.1 mm inside each corner of the `[10, 10]..[50, 30]` pocket along its bisector.
fn corner_probes_40x20() -> [([f64; 2], &'static str); 4] {
    let d = 0.1 / std::f64::consts::SQRT_2;
    [
        ([10.0 + d, 10.0 + d], "BL"),
        ([50.0 - d, 10.0 + d], "BR"),
        ([50.0 - d, 30.0 - d], "TR"),
        ([10.0 + d, 30.0 - d], "TL"),
    ]
}

#[test]
fn pocket_40x20_dogbone_and_tbone_cut_all_four_corners_while_round_leaves_them_uncut() {
    for ramp in [false, true] {
        // Control: Round leaves the cell 0.1 mm inside each corner uncut
        let (_, sim_round) = run_sim(&pocket_40x20(None, ramp));
        for (pt, tag) in corner_probes_40x20() {
            let z = sim_z(&sim_round, pt[0], pt[1]);
            assert!(
                z > -0.1,
                "ramp={ramp} Round {tag}: expected uncut corner, got z={z}"
            );
        }

        // Dogbone cuts full depth 0.1 mm inside each corner along its bisector
        let (_, sim_dog) = run_sim(&pocket_40x20(Some("dogbone"), ramp));
        for (pt, tag) in corner_probes_40x20() {
            let z = sim_z(&sim_dog, pt[0], pt[1]);
            assert!(
                z <= -3.95,
                "ramp={ramp} Dogbone {tag}: expected full depth (-4.0), got z={z}"
            );
        }

        // T-bone cuts full depth at each corner, notches into the longer 40 mm walls (y < 10, y > 30)
        // and leaves the shorter 20 mm walls (x < 10, x > 50) untouched
        let (_, sim_tb) = run_sim(&pocket_40x20(Some("tbone"), ramp));
        for (pt, tag) in corner_probes_40x20() {
            let z = sim_z(&sim_tb, pt[0], pt[1]);
            assert!(
                z <= -3.95,
                "ramp={ramp} TBone {tag}: expected full depth (-4.0), got z={z}"
            );
        }
        // Check notch entered the longer wall (y = 8.5, x = 13.0 is directly under the BL notch)
        assert!(
            sim_z(&sim_tb, 13.0, 8.5) <= -3.95,
            "ramp={ramp} TBone should notch into the longer 40 mm wall"
        );
        // Check shorter 20 mm wall stayed intact outside x = 10 (at x = 9.2, y = 13.0)
        assert!(
            sim_z(&sim_tb, 9.2, 13.0) > -0.1,
            "ramp={ramp} TBone must leave the shorter 20 mm wall untouched"
        );

        // and the other way round
        let (_, sim_ts) = run_sim(&pocket_40x20(Some("tbone-short"), ramp));
        for (pt, tag) in corner_probes_40x20() {
            assert!(
                sim_z(&sim_ts, pt[0], pt[1]) <= -3.95,
                "ramp={ramp} short {tag}"
            );
        }
        assert!(sim_z(&sim_ts, 8.5, 13.0) <= -3.95, "ramp={ramp}");
        assert!(sim_z(&sim_ts, 13.0, 9.2) > -0.1, "ramp={ramp}");
    }
}

#[test]
fn pocket_with_finishing_pass_opens_the_reliefs_in_the_depth_passes() {
    for style in ["dogbone", "tbone", "tbone-short"] {
        let mut d = pocket_40x20(Some(style), false);
        d.ops[0].p.w_leave = Some(0.2);
        let (out, sim) = run_sim(&d);
        for (pt, tag) in corner_probes_40x20() {
            let z = sim_z(&sim, pt[0], pt[1]);
            assert!(
                z <= -3.95,
                "{style} finishing pass {tag}: expected -4.0, got z={z}"
            );
        }
        // the first depth pass (Z-2) keeps the 0.2 mm off the walls everywhere, but opens the four reliefs, so the finishing pass meets no
        // corner standing there in full; a T-bone goes a whole radius into the long wall
        let pass = |m: &&patiocnc_core::toolpath::Move| m.cut && (m.to[2] + 2.0).abs() < 1e-6;
        let inside = |v: f64, lo: f64, hi: f64| (lo + 3.15..=hi - 3.15).contains(&v);
        let mut opened = [false; 4];
        for m in out.moves.iter().filter(pass) {
            let [x, y, _] = m.to;
            if inside(x, 10.0, 50.0) && inside(y, 10.0, 30.0) {
                continue;
            }
            let corner = [[13.0, 13.0], [47.0, 13.0], [47.0, 27.0], [13.0, 27.0]]
                .iter()
                .position(|c| (x - c[0]).hypot(y - c[1]) < 3.05);
            let k =
                corner.unwrap_or_else(|| panic!("{style}: {x}, {y} is in the wall's allowance"));
            opened[k] = true;
        }
        assert_eq!(opened, [true; 4], "{style}");
    }
}

/// A board with a tenon, 12 mm long and `wide` mm wide, cut round the outside with a 6 mm end mill.
fn tenon(wide: f64, long: f64, style: &str) -> ProjectData {
    let mut d = pocket_40x20(Some(style), false);
    d.ops[0].p.kind = patiocnc_core::opkind::OpKind::Outside;
    let (x0, x1) = (30.0 - wide / 2.0, 30.0 + wide / 2.0);
    let part = [
        [8.0, 8.0],
        [52.0, 8.0],
        [52.0, 18.0],
        [x1, 18.0],
        [x1, 18.0 + long],
        [x0, 18.0 + long],
        [x0, 18.0],
        [8.0, 18.0],
    ];
    d.loops[0] = shapes::new_poly(&part, true, OperationId::from_wire(1)).unwrap();
    d
}

/// Beside a tenon the notch goes into the tenon, where the other part hides it, and the shoulder stays whole: it is what shows.
#[test]
fn a_tbone_in_the_short_wall_hides_in_the_joint() {
    for leave in [None, Some(0.3)] {
        let mut d = tenon(14.0, 12.0, "tbone-short");
        d.ops[0].p.w_leave = leave;
        let (out, sim) = run_sim(&d);
        for side in [-1.0, 1.0] {
            let at = |u: f64, v: f64| sim_z(&sim, 30.0 + side * (7.0 + u), 18.0 + v);
            assert!(at(0.15, 0.15) <= -3.95, "the corner is clear");
            for u in 1..=14 {
                assert!(
                    at(f64::from(u), -0.2) > -0.1,
                    "the shoulder, {u} mm from the tenon"
                );
            }
            assert!(at(-2.7, 3.0) <= -3.95, "the notch");
            assert!(at(-0.2, 6.3) > -0.1, "the tenon beyond it");
        }
        let found = patiocnc_core::checks::run(&d, &out);
        assert!(
            !found
                .iter()
                .any(|f| f.kind == patiocnc_core::checks::Kind::Overcut),
            "{found:?}"
        );
        // the other T-bone goes into the shoulder
        let (_, sim) = run_sim(&tenon(14.0, 12.0, "tbone"));
        assert!(sim_z(&sim, 40.0, 16.0) <= -3.95);
    }
}

/// Two notches would cut a narrow tenon off or leave it thin, and one longer than its wall takes the end of it. Those corners stay round,
/// and a note says so.
#[test]
fn a_tenon_too_small_for_the_notches_keeps_its_wood() {
    use patiocnc_core::toolpath::NoteCode;
    for (wide, long, fits) in [
        (12.0, 12.0, true),
        (11.9, 12.0, false),
        (6.0, 9.0, false),
        (14.0, 6.0, true),
        (14.0, 5.0, false),
    ] {
        let d = tenon(wide, long, "tbone-short");
        let (out, sim) = run_sim(&d);
        let note = (out.notes.iter()).find(|n| n.code == NoteCode::CornerReliefNoRoom);
        assert_eq!(note.is_none(), fits, "{wide} x {long}: {note:?}");
        let corner = sim_z(&sim, 30.0 + wide / 2.0 + 0.15, 18.15);
        assert_eq!(corner <= -3.95, fits, "{wide} x {long}: {corner}");
        if let Some(n) = note {
            assert!(n.text.contains("2 corners stay round"), "{}", n.text);
        }
    }
}

/// The room is measured over the whole notch: beside a step or a shoulder higher up, the line through its middle runs through solid wood.
#[test]
fn a_notch_leaves_wood_beside_a_shoulder_at_another_height() {
    use patiocnc_core::toolpath::NoteCode;
    // a tenon 6 mm wide between shoulders 3.6 mm apart: a notch from the right would leave 3 mm of it
    for step in [3.6, 5.0] {
        let mut d = tenon(6.0, 16.0, "tbone-short");
        let part = [
            [8.0, 8.0],
            [52.0, 8.0],
            [52.0, 18.0],
            [33.0, 18.0],
            [33.0, 34.0],
            [27.0, 34.0],
            [27.0, 18.0 + step],
            [8.0, 18.0 + step],
        ];
        d.loops[0] = shapes::new_poly(&part, true, OperationId::from_wire(1)).unwrap();
        let (out, sim) = run_sim(&d);
        for y in 0..28 {
            let y = 18.5 + f64::from(y) * 0.5;
            assert!(sim_z(&sim, 32.8, y) > -0.1, "step {step}, y {y}");
        }
        let n = (out.notes.iter()).find(|n| n.code == NoteCode::CornerReliefNoRoom);
        assert!(n.unwrap().text.contains("2 corners stay round"));
    }
}

/// The depth passes open every notch of the finishing pass and make none larger, at any angle, and the checks see nothing wrong.
#[test]
fn stock_to_leave_does_not_change_the_reliefs() {
    use patiocnc_core::opkind::OpKind::{Inside, Outside, Pocket};
    let slanted = vec![[10.0, 10.0], [40.0, 10.0], [50.0, 27.3], [20.0, 27.3]];
    // beside a wall shorter than the cutter's radius the finishing pass starts its relief elsewhere, or cuts none
    let step = |high: f64| {
        let (y, y1) = (30.0 - high, 30.0);
        vec![
            [10.0, 10.0],
            [50.0, 10.0],
            [50.0, y],
            [30.0, y],
            [30.0, y1],
            [10.0, y1],
        ]
    };
    let mut jobs = vec![(Pocket, None, 0.5), (Pocket, Some(slanted), 1.0)];
    for (high, leave) in [(1.0, 0.2), (1.6, 0.2), (2.0, 0.5), (2.5, 1.0), (2.9, 0.2)] {
        jobs.extend([Pocket, Inside, Outside].map(|kind| (kind, Some(step(high)), leave)));
    }
    // a wall that is short for the depth passes only
    for (high, leave) in [(1.5, 0.5), (2.3, 2.0)] {
        jobs.extend([Pocket, Inside, Outside].map(|kind| (kind, Some(step(high)), leave)));
    }
    // two corners so close together that the paths go round both at one vertex
    for (wide, leave) in [(4.4, 0.2), (4.4, 1.0), (5.0, 1.0), (5.0, 2.0)] {
        let quad = vec![
            [15.0, 3.0],
            [15.0 + wide, 3.0],
            [37.426, 33.001],
            [11.342, 37.808],
        ];
        jobs.push((Inside, Some(quad), leave));
    }
    for style in ["dogbone", "tbone", "tbone-short"] {
        for (kind, shape, leave) in &jobs {
            let leave = *leave;
            let with = |leave: Option<f64>| {
                let mut d = pocket_40x20(Some(style), false);
                (d.ops[0].p.kind, d.ops[0].p.w_leave) = (*kind, leave);
                if let Some(p) = shape {
                    d.loops[0] = shapes::new_poly(p, true, OperationId::from_wire(1)).unwrap();
                }
                let (out, sim) = run_sim(&d);
                (d, out, sim)
            };
            let (plain_d, plain_out, plain) = with(None);
            let (d, out, sim) = with(Some(leave));
            let stands = |s: &Sim, x: f64, y: f64| sim_z(s, x, y) > -0.1;
            for i in 0..600 {
                for k in 0..400 {
                    let (x, y) = (f64::from(i) * 0.1, f64::from(k) * 0.1);
                    let around = [[0.0, 0.0], [0.1, 0.0], [-0.1, 0.0], [0.0, 0.1], [0.0, -0.1]];
                    // the waste side is the other passes' business
                    let in_shape = shapes::point_in_loop(&d.loops[0], [x, y]);
                    if in_shape == (*kind == Outside)
                        && around.iter().all(|a| stands(&plain, x + a[0], y + a[1]))
                    {
                        assert!(
                            stands(&sim, x, y),
                            "{style}, {kind:?}, {leave} mm: cut at {x}, {y}"
                        );
                    }
                }
            }
            // and they open every relief of the finishing pass, up to the stock they leave
            let pass = |o: &patiocnc_core::Output| -> Vec<_> {
                let level = (o.moves.iter()).filter(|m| m.cut && (m.to[2] + 2.0).abs() < 1e-6);
                level.map(|m| [m.from, m.to]).collect()
            };
            let (whole, first) = (pass(&plain_out), pass(&out));
            let far = |moves: &[[[f64; 3]; 2]], q: [f64; 2]| {
                let to = |[a, b]: &[[f64; 3]; 2]| {
                    let v = [b[0] - a[0], b[1] - a[1]];
                    let l2 = v[0] * v[0] + v[1] * v[1];
                    let t = ((q[0] - a[0]) * v[0] + (q[1] - a[1]) * v[1]) / l2.max(1e-12);
                    let t = t.clamp(0.0, 1.0);
                    (q[0] - a[0] - v[0] * t).hypot(q[1] - a[1] - v[1] * t)
                };
                moves.iter().map(to).fold(f64::MAX, f64::min)
            };
            for i in 0..600 {
                for k in 0..400 {
                    let q = [f64::from(i) * 0.1, f64::from(k) * 0.1];
                    let in_wall = shapes::point_in_loop(&d.loops[0], q) == (*kind == Outside);
                    if in_wall && far(&whole, q) < 2.9 {
                        let left = far(&first, q) - 3.0;
                        assert!(
                            left < if style == "dogbone" { leave } else { 0.0 },
                            "{style}, {kind:?}, {leave} mm: {left} mm stands at {q:?}: {shape:?}"
                        );
                    }
                }
            }
            let overcut = |d: &ProjectData, out| {
                let found = patiocnc_core::checks::run(d, out);
                (found.iter()).any(|f| f.kind == patiocnc_core::checks::Kind::Overcut)
            };
            assert_eq!(
                overcut(&d, &out),
                overcut(&plain_d, &plain_out),
                "{style}, {kind:?}, {leave} mm: {shape:?}"
            );
        }
    }
}

/// More stock to leave than the relief is long: the depth passes stay clear of the part beside the corner.
#[test]
fn a_relief_with_much_stock_to_leave_stays_out_of_the_part_next_to_it() {
    let (mut d, _) = blank_6mm(70.0, 75.0, 12.0);
    let small = (d.tools.iter().position(|t| t.shape == "flat")).unwrap();
    d.tools[small].dia = 3.0;
    let mut p = shapes::default_op_params(&d.tools[small].id);
    p.kind = patiocnc_core::opkind::OpKind::Outside;
    (p.depth, p.pass_depth, p.ramp) = (6.0, Some(3.0), false);
    (p.corners, p.w_leave) = (Some("dogbone".into()), Some(2.0));
    let op = OperationId::from_wire(1);
    d.ops.push(Operation {
        name: String::new(),
        id: op.unwrap(),
        p,
    });
    (d.oid, d.act) = (1, op);
    let notched = [
        [15.0, 30.0],
        [44.11, 30.0],
        [44.11, 30.22],
        [45.0, 30.22],
        [45.0, 65.0],
        [15.0, 65.0],
    ];
    d.loops.push(shapes::new_poly(&notched, true, op).unwrap());
    d.loops
        .push(shapes::new_rect([46.57, 4.22], [55.4, 27.39], 0.0, op));
    let out = generate(&d, Units::Metric).unwrap();
    for m in out.moves.iter().filter(|m| m.cut && m.to[2] < 0.0) {
        for i in 0..=20 {
            let q = [0, 1].map(|a| m.from[a] + (m.to[a] - m.from[a]) * f64::from(i) / 20.0);
            let near = |v: f64, lo: f64, hi: f64| (lo - v).max(v - hi).max(0.0);
            let far = near(q[0], 46.57, 55.4).hypot(near(q[1], 4.22, 27.39));
            assert!(far > 1.47, "{far} mm from the part at {q:?}");
        }
    }
}

/// An island near a corner has paths of its own there: the relief is opened from one of them only.
#[test]
fn a_relief_is_opened_once_in_each_pass() {
    let mut d = pocket_40x20(Some("tbone"), false);
    d.ops[0].p.kind = patiocnc_core::opkind::OpKind::Inside;
    d.ops[0].p.w_leave = Some(1.5);
    let op = OperationId::from_wire(1);
    d.loops
        .push(shapes::new_rect([19.2, 19.2], [40.0, 20.8], 0.0, op));
    let out = generate(&d, Units::Metric).unwrap();
    // where the T-bones end that go into the long walls
    for end in [[13.0, 10.0], [47.0, 10.0], [47.0, 30.0], [13.0, 30.0]] {
        let there = out.moves.iter().filter(|m| {
            m.cut
                && (m.to[2] + 2.0).abs() < 1e-6
                && (m.to[0] - end[0]).hypot(m.to[1] - end[1]) < 0.02
        });
        // by the depth pass, and by the finishing pass at the same height
        assert_eq!(there.count(), 2, "at {end:?}");
    }
}

#[test]
fn inside_profile_with_tabs_cuts_clear_corners_full_depth_and_tabbed_corner_at_tab_height() {
    for style in ["dogbone", "tbone", "tbone-short"] {
        let (mut d, t6) = blank_6mm(60.0, 40.0, 10.0);
        let mut p = shapes::default_op_params(&t6);
        p.kind = patiocnc_core::opkind::OpKind::Inside;
        p.depth = 4.0;
        p.pass_depth = Some(2.0);
        p.ramp = false;
        p.tabs = true;
        p.tab_h = Some(2.0); // ztab = -2.0
        p.tab_w = Some(5.0);
        p.corners = Some(style.into());
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [50.0, 30.0],
            0.0,
            OperationId::from_wire(1),
        ));
        // Place one manual tab right on the BL corner (10, 10) -> offset vertex (13, 13)
        d.ops[0].p.tab_pts = Some(vec![TabPt {
            s: d.loops[0].id,
            place: patiocnc_core::model::Place::new(1, 0.0),
        }]);

        let (_, sim) = run_sim(&d);
        let probes = corner_probes_40x20();
        // BL corner falls inside the tab: relief is cut at tab height (-2.0), NOT full depth (-4.0)
        let z_bl = sim_z(&sim, probes[0].0[0], probes[0].0[1]);
        assert!(
            (-2.15..=-1.95).contains(&z_bl),
            "{style} tabbed BL corner should be cut at tab height (~-2.0), got z={z_bl}"
        );
        // Other three corners are away from the tab and cut to full depth (-4.0)
        for (pt, tag) in &probes[1..] {
            let z = sim_z(&sim, pt[0], pt[1]);
            assert!(
                z <= -3.95,
                "{style} clear corner {tag} with tabs: expected -4.0, got z={z}"
            );
        }
    }
}

#[test]
fn outside_profile_relieves_concave_notch_corners_only() {
    for style in ["dogbone", "tbone", "tbone-short"] {
        let (mut d, t6) = blank_6mm(80.0, 60.0, 10.0);
        let mut p = shapes::default_op_params(&t6);
        p.kind = patiocnc_core::opkind::OpKind::Outside;
        p.depth = 3.0;
        p.pass_depth = Some(3.0);
        p.ramp = false;
        p.corners = Some(style.into());
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        // Rectangle [10, 10]..[70, 50] with a 20x15 concave notch cut into the top edge: (30, 35) and (50, 35)
        let part = shapes::new_poly(
            &[
                [10.0, 10.0],
                [70.0, 10.0],
                [70.0, 50.0],
                [50.0, 50.0],
                [50.0, 35.0],
                [30.0, 35.0],
                [30.0, 50.0],
                [10.0, 50.0],
            ],
            true,
            OperationId::from_wire(1),
        )
        .unwrap();
        d.loops.push(part);

        let (_, sim) = run_sim(&d);
        let eps = 0.1 / std::f64::consts::SQRT_2;
        // Both notch corners are relieved so the cell 0.1 mm inside the notch (cutter side) is cut to full depth
        assert!(
            sim_z(&sim, 30.0 + eps, 35.0 + eps) <= -2.95,
            "{style}: left notch corner not relieved"
        );
        assert!(
            sim_z(&sim, 50.0 - eps, 35.0 + eps) <= -2.95,
            "{style}: right notch corner not relieved"
        );
        // Convex outer corner (10, 10) must NOT be cut into the part interior
        assert!(
            sim_z(&sim, 10.5, 10.5) > -0.1,
            "{style}: convex outer corner should stay intact"
        );
    }
}

#[test]
fn lead_in_corner_slow_and_trochoidal_interact_cleanly_with_corner_relief() {
    // 1. Inside profile with lead-in + dogbone
    {
        let (mut d, t6) = blank_6mm(60.0, 40.0, 10.0);
        let mut p = shapes::default_op_params(&t6);
        p.kind = patiocnc_core::opkind::OpKind::Inside;
        p.depth = 3.0;
        p.pass_depth = Some(3.0);
        p.ramp = false;
        p.lead = Some(2.0);
        p.corners = Some("dogbone".into());
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [50.0, 30.0],
            0.0,
            OperationId::from_wire(1),
        ));
        let (_, sim) = run_sim(&d);
        for (pt, tag) in corner_probes_40x20() {
            assert!(
                sim_z(&sim, pt[0], pt[1]) <= -2.95,
                "lead+dogbone {tag} not relieved"
            );
        }
    }

    // 2. Pocket with corner slowdown + dogbone: relief moves are slowed to cslow%
    {
        let mut d = pocket_40x20(Some("dogbone"), false);
        d.ops[0].p.cslow = Some(50.0);
        let (out, sim) = run_sim(&d);
        for (pt, tag) in corner_probes_40x20() {
            assert!(
                sim_z(&sim, pt[0], pt[1]) <= -3.95,
                "cslow+dogbone {tag} not relieved"
            );
        }
        let tool = d.tools.iter().find(|t| t.id == d.ops[0].p.tool).unwrap();
        let slow_f = (tool.feed * 0.5).round() as i64;
        // A dogbone target for BL (10,10) is at (13 - 3*(sqrt(2)-1)/sqrt(2), ...) = (12.121, 12.121)
        let relief_line = out
            .lines
            .iter()
            .find(|l| l.contains("X12.121") && l.contains("Y12.121"))
            .expect("expected dogbone relief line at (12.121, 12.121)");
        // Walk backwards or check current feed on the relief line
        let idx = out.lines.iter().position(|l| l == relief_line).unwrap();
        let last_f = out.lines[..=idx]
            .iter()
            .rev()
            .find_map(|l| {
                l.split_whitespace()
                    .find(|w| w.starts_with('F'))
                    .and_then(|w| w[1..].parse::<f64>().ok())
            })
            .expect("feed before relief");
        assert!(
            (last_f - slow_f as f64).abs() < 1.0,
            "expected slowed feed {slow_f} on relief move, got {last_f}"
        );
    }

    // 3. Trochoidal pocket + dogbone: skin ring relieves all four corners
    {
        let mut d = pocket_40x20(Some("dogbone"), false);
        d.ops[0].p.troch = true;
        let (_, sim) = run_sim(&d);
        for (pt, tag) in corner_probes_40x20() {
            assert!(
                sim_z(&sim, pt[0], pt[1]) <= -3.95,
                "troch+dogbone {tag} not relieved"
            );
        }
    }
}

#[test]
fn non_applicable_operations_ignore_corners_setting() {
    for kind in [
        patiocnc_core::opkind::OpKind::Online,
        patiocnc_core::opkind::OpKind::Drill,
        patiocnc_core::opkind::OpKind::VCarve,
    ] {
        let mut d = shapes::blank_project().data;
        d.stock.w = 80.0;
        d.stock.h = 60.0;
        d.stock.t = 12.0;
        d.loops
            .push(if kind == patiocnc_core::opkind::OpKind::Drill {
                shapes::new_point([35.0, 30.0], None)
            } else {
                shapes::new_rect([15.0, 15.0], [55.0, 45.0], 0.0, None)
            });
        patiocnc_core::ids::normalize(&mut d);
        let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
        shapes::add_operation(&mut d, &sel, kind);
        d.ops[0].p.corners = None;
        let base = generate(&d, Units::Metric).unwrap().gcode();
        d.ops[0].p.corners = Some("dogbone".into());
        let with_dog = generate(&d, Units::Metric).unwrap().gcode();
        assert_eq!(base, with_dog, "{kind} must ignore OpParams.corners");
    }
}
