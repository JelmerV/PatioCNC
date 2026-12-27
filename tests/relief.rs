use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Operation, Relief};
use patiocnc_core::relief::Field;
use patiocnc_core::role::ToolRole;
use patiocnc_core::sim::Sim;
use patiocnc_core::{generate, shapes, Units};

fn pyramid_stl() -> Vec<u8> {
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
    let mut out = vec![0u8; 80];
    out.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        out.extend([0u8; 12]);
        for v in t {
            for x in v {
                out.extend(x.to_le_bytes());
            }
        }
        out.extend([0u8; 2]);
    }
    out
}

fn project(rough: bool) -> patiocnc_core::ProjectData {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 40.0;
    d.stock.h = 40.0;
    d.stock.t = 12.0;
    let mut rel = Relief::from_stl(&pyramid_stl(), "pyramid", 0.5).unwrap();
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
    if rough {
        p.tool2 = Some(flat);
    }
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 1;
    d.act = OperationId::from_wire(1);
    f.data
}

#[test]
fn relief_is_carved_to_the_surface_without_gouging() {
    for rough in [false, true] {
        let d = project(rough);
        let out = generate(&d, Units::Metric).unwrap();
        assert!(out.moves.iter().any(|m| m.cut));
        assert_eq!(out.moves.iter().any(|m| m.role == ToolRole::Second), rough);
        let mut s = Sim::new(&d, 160_000);
        s.advance(&out.moves, out.moves.len());
        let rel = d.relief.as_ref().unwrap();
        let f = Field::new(rel, 6.0, 2.0);
        let (mut worst_gouge, mut sum, mut n) = (0.0f32, 0.0f64, 0);
        for iy in 0..s.ny {
            for ix in 0..s.nx {
                let (x, y) = ((ix as f64 + 0.5) * s.cell, (iy as f64 + 0.5) * s.cell);
                if !(12.0..=28.0).contains(&x) || !(12.0..=28.0).contains(&y) {
                    continue;
                }
                let (i, j) = (
                    ((x - f.ox) / f.g).round() as i64,
                    ((y - f.oy) / f.g).round() as i64,
                );
                let target = f.at(i, j);
                let err = s.at(ix, iy) - target;
                worst_gouge = worst_gouge.min(err);
                sum += err as f64;
                n += 1;
            }
        }
        // never deeper than the model by more than the grid's rounding, and on average close to it
        assert!(worst_gouge > -0.25, "rough={rough}: gouged {worst_gouge}");
        assert!(
            sum / n as f64 > -0.05 && sum / (n as f64) < 0.25,
            "rough={rough}: mean error {}",
            sum / n as f64
        );
    }
}

#[test]
fn relief_needs_a_model() {
    let mut d = project(true);
    d.relief = None;
    assert!(generate(&d, Units::Metric)
        .unwrap_err()
        .contains("3D model"));
}

#[test]
fn relief_steps_can_be_switched_off_and_tuned() {
    let full = generate(&project(true), Units::Metric).unwrap();
    // finishing only: nothing from the second tool
    let mut d = project(true);
    d.ops[0].p.r_off = true;
    let o = generate(&d, Units::Metric).unwrap();
    assert!(!o.moves.iter().any(|m| m.role == ToolRole::Second) && o.moves.iter().any(|m| m.cut));
    assert!(!o.gcode().contains("roughing"));
    // roughing only: no finishing lines, and the finishing tool is not even needed
    let mut d = project(true);
    d.ops[0].p.f_off = true;
    d.ops[0].p.tool = String::new();
    let o = generate(&d, Units::Metric).unwrap();
    assert!(
        o.moves.iter().all(|m| !m.cut || m.role == ToolRole::Second)
            && o.moves.iter().any(|m| m.role == ToolRole::Second)
    );
    assert!(!o.gcode().contains("finishing"));
    // both off is an error
    let mut d = project(true);
    d.ops[0].p.r_off = true;
    d.ops[0].p.f_off = true;
    assert!(generate(&d, Units::Metric)
        .unwrap_err()
        .contains("nothing to cut"));
    // a wider finishing stepover means fewer lines; a bigger leave shows in the comment
    let mut d = project(true);
    d.ops[0].p.f_so = Some(40.0);
    let wide = generate(&d, Units::Metric).unwrap();
    let lines = |o: &patiocnc_core::Output| {
        let g = o.gcode();
        let pass = g.lines().filter_map(|l| l.strip_prefix("(Pass "));
        pass.filter_map(|n| n.trim_end_matches(')').parse::<u32>().ok())
            .max()
    };
    assert!(lines(&wide) < lines(&full));
    let mut d = project(true);
    d.ops[0].p.r_leave = Some(0.8);
    assert!(generate(&d, Units::Metric)
        .unwrap()
        .gcode()
        .contains("leaving 0.8 mm"));
}

#[test]
fn relief_depth_follows_the_model_until_typed_in() {
    let mut d = project(true);
    d.ops[0].p.d_man = false;
    d.ops[0].p.depth = 1.0; // ignored while not typed in
    let h = d.relief.as_ref().map(|r| r.zmax * r.scale).unwrap();
    assert!((patiocnc_core::toolpath::relief_depth(&d, &d.ops[0].p) - h).abs() < 1e-9);
    // resizing the model changes the depth
    d.relief.as_mut().unwrap().scale = 0.5;
    assert!((patiocnc_core::toolpath::relief_depth(&d, &d.ops[0].p) - h / 2.0).abs() < 1e-9);
    // a taller model than the stock is cut to the stock thickness
    d.relief.as_mut().unwrap().scale = 5.0;
    d.stock.t = 12.0;
    assert_eq!(patiocnc_core::toolpath::relief_depth(&d, &d.ops[0].p), 12.0);
    // a typed depth wins
    d.ops[0].p.d_man = true;
    d.ops[0].p.depth = 3.0;
    assert_eq!(patiocnc_core::toolpath::relief_depth(&d, &d.ops[0].p), 3.0);
}

/// Timing and size on a real model: PATIO_STL=/path/model.stl cargo test --release -- --ignored real_model
#[test]
#[ignore]
fn real_model() {
    let Ok(path) = std::env::var("PATIO_STL") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let t0 = std::time::Instant::now();
    let mut d = project(true);
    let mut rel = Relief::from_stl(&bytes, "model", 0.5).unwrap();
    println!(
        "import {:?}, {}x{} cells, hm {} KB",
        t0.elapsed(),
        rel.nx,
        rel.ny,
        rel.hm.len() / 1024
    );
    let (w, h) = rel.size();
    d.stock.w = w + 10.0;
    d.stock.h = h + 10.0;
    d.stock.t = rel.zmax + 5.0;
    rel.x = 5.0;
    rel.y = 5.0;
    let depth = rel.zmax;
    d.relief = Some(rel);
    d.ops[0].p.depth = depth;
    d.ops[0].p.pass_depth = Some(3.0);
    d.tools.iter_mut().for_each(|t| {
        if t.name.starts_with("3 mm flat") {
            t.dia = 6.0;
        }
    });
    let t1 = std::time::Instant::now();
    let out = generate(&d, Units::Metric).unwrap();
    println!(
        "generate {:?}: {} lines, {} moves, est. {:.0} min",
        t1.elapsed(),
        out.lines.len(),
        out.moves.len(),
        out.time_min
    );
    for n in &out.notes {
        println!("note: {n}");
    }
    let t2 = std::time::Instant::now();
    let mut s = Sim::new(&d, 400_000);
    s.advance(&out.moves, out.moves.len());
    println!("simulate {:?}", t2.elapsed());
}

#[test]
fn relief_roughing_and_finishing_take_their_own_custom_feeds_and_speeds() {
    use patiocnc_core::model::CustomFeeds;
    let plain = generate(&project(true), Units::Metric).unwrap().gcode();
    let mut d = project(true);
    // finishing is `custom`, roughing is `custom2`; a stepover given there is left to the relief's own fields
    d.ops[0].p.custom = Some(CustomFeeds {
        rpm: Some(11111.0),
        feed: Some(777.0),
        plunge: Some(222.0),
        so: None,
    });
    d.ops[0].p.custom2 = Some(CustomFeeds {
        rpm: Some(9999.0),
        feed: Some(1333.0),
        plunge: Some(444.0),
        so: None,
    });
    let g = generate(&d, Units::Metric).unwrap().gcode();
    assert_ne!(plain, g);
    // the spindle speed is set before the comment of its step, so split where the finishing tool starts
    let at = g.find("S11111").expect("finishing spindle start");
    let (rough, fin) = g.split_at(at);
    assert!(
        rough.contains("F1333") && rough.contains("F444") && rough.contains("S9999"),
        "roughing values"
    );
    assert!(
        !rough.contains("F777") && !rough.contains("S11111"),
        "not the finishing ones"
    );
    assert!(
        fin.contains("F777") && fin.contains("F222") && fin.contains("S11111"),
        "finishing values"
    );
    assert!(
        !fin.contains("F1333") && !fin.contains("S9999"),
        "not the roughing ones"
    );
    // roughing switched off: its block does nothing, the finishing one still applies
    d.ops[0].p.r_off = true;
    let g = generate(&d, Units::Metric).unwrap().gcode();
    assert!(g.contains("F777") && !g.contains("F1333") && !g.contains("S9999"));
    // finishing switched off: the roughing tool keeps its own values and the finishing block is not applied to it
    let mut d = project(true);
    d.ops[0].p.f_off = true;
    d.ops[0].p.custom = Some(CustomFeeds {
        rpm: None,
        feed: Some(777.0),
        plunge: None,
        so: None,
    });
    assert_eq!(generate(&d, Units::Metric).unwrap().gcode(), {
        d.ops[0].p.custom = None;
        generate(&d, Units::Metric).unwrap().gcode()
    });
    // an old project (no custom values) is unchanged
    assert_eq!(
        plain,
        generate(&project(true), Units::Metric).unwrap().gcode()
    );
}

fn with_detail(big: f64, small: f64) -> patiocnc_core::ProjectData {
    let mut d = project(false);
    let mut t = d.tools.iter().find(|t| t.shape == "ball").unwrap().clone();
    t.id = "big_ball".into();
    t.name = "Big ball".into();
    t.dia = big;
    let mut s = t.clone();
    s.id = "small_ball".into();
    s.name = "Small ball".into();
    s.dia = small;
    d.tools.push(t);
    d.tools.push(s);
    d.ops[0].p.tool = "big_ball".into();
    d.ops[0].p.rest = Some("small_ball".into());
    d
}

#[test]
fn a_detail_ball_finishes_only_what_the_big_one_missed() {
    let d = with_detail(6.0, 1.5);
    let out = generate(&d, Units::Metric).unwrap();
    let det: Vec<_> = out
        .moves
        .iter()
        .filter(|m| m.role == ToolRole::Detail && m.cut)
        .collect();
    assert!(
        !det.is_empty(),
        "the foot of the pyramid is out of the big ball's reach"
    );
    // a ball reaches the convex slopes and the peak, but not the inside corner where the slopes meet the floor: the detail ball
    // works along the foot of the pyramid (9 to 10 mm from the middle) and nowhere else
    let cheb =
        |m: &&patiocnc_core::toolpath::Move| (m.to[0] - 20.0).abs().max((m.to[1] - 20.0).abs());
    assert!(
        det.iter().all(|m| cheb(m) > 7.5),
        "detail cuts on the open slopes"
    );
    let all = out.moves.iter().filter(|m| m.cut).count();
    assert!(det.len() * 2 < all, "{} of {}", det.len(), all);
    assert!(
        out.gcode().contains("detail") && out.notes.iter().any(|n| n.contains("could not reach"))
    );
    // sim, checker and the surface: not gouged, and the apex is carved deeper than with the big ball alone
    let mut s = Sim::new(&d, 160_000);
    s.advance(&out.moves, out.moves.len());
    let mut plain = d.clone();
    plain.ops[0].p.rest = None;
    let o2 = generate(&plain, Units::Metric).unwrap();
    let mut s2 = Sim::new(&plain, 160_000);
    s2.advance(&o2.moves, o2.moves.len());
    let (cx, cy) = ((20.0 / s.cell) as usize, (20.0 / s.cell) as usize);
    assert!(s.at(cx, cy) <= s2.at(cx, cy) + 1e-6);
    // the replay of the written program knows the third tool as well
    let r = patiocnc_core::replay::replay(&out.lines, &d);
    assert!(r.moves.iter().any(|m| m.role == ToolRole::Detail && m.cut));
}

/// The ball follows the slopes at the cutting feed, but where it goes down its speed along Z stays within the tool's plunge feed: the
/// finishing lines in every direction, the moves from one line to the next, and the detail lines.
#[test]
fn finishing_and_detail_lines_go_down_no_faster_than_the_plunge_feed() {
    for (dir, units) in [
        (None, Units::Metric),
        (Some("y"), Units::Metric),
        (Some("xy"), Units::Imperial),
    ] {
        let mut d = with_detail(6.0, 1.5);
        d.ops[0].p.f_dir = dir.map(|s| s.to_string());
        for (id, feed, plunge) in [("big_ball", 1800.0, 400.0), ("small_ball", 1000.0, 200.0)] {
            let t = d.tools.iter_mut().find(|t| t.id == id).unwrap();
            (t.feed, t.plunge) = (feed, plunge);
        }
        let out = generate(&d, units).unwrap();
        // as the written program is read back, its rounding included
        let r = patiocnc_core::replay::replay(&out.lines, &d);
        for (role, feed, plunge) in [
            (ToolRole::Main, 1800.0, 400.0),
            (ToolRole::Detail, 1000.0, 200.0),
        ] {
            let (mut slowed, mut full) = (0, 0);
            for m in r.moves.iter().filter(|m| m.cut && m.role == role) {
                let xy = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
                let drop = m.from[2] - m.to[2];
                // (short moves lose their slope to the rounding of the text)
                if xy < 0.2 {
                    continue;
                }
                if drop > 0.01 {
                    // the drop as written may be off by one step of the last decimal
                    let last = if units == Units::Imperial {
                        0.00254
                    } else {
                        0.001
                    };
                    let down = m.feed * (drop - last) / xy.hypot(drop);
                    assert!(
                        down < plunge * 1.02,
                        "{dir:?}, {role:?}: {down:.0} mm/min down from {:?} to {:?}",
                        m.from,
                        m.to
                    );
                    slowed += usize::from(m.feed < feed * 0.9);
                } else {
                    // level and up: the cutting feed (to the rounding of an inch program)
                    assert!(
                        (m.feed - feed).abs() < 2.0,
                        "{dir:?}, {role:?}: F{}",
                        m.feed
                    );
                    full += 1;
                }
            }
            assert!(slowed > 0 && full > 0, "{dir:?}, {role:?}: {slowed} {full}");
        }
    }
}

/// Thousands of roughing layers would be a program of millions of lines.
#[test]
fn a_roughing_of_too_many_layers_is_refused() {
    let mut d = project(true);
    d.ops[0].p.pass_depth = Some(0.0005);
    let e = generate(&d, Units::Metric).unwrap_err();
    assert!(e.contains("raise the pass depth"), "{e}");
}

/// All three roles in one operation (relief roughing, finishing and detail): the generator marks each cut with its role, the replay
/// of the text reads the same roles back with its own mapping, and the role names the tool the operation set for it.
#[test]
fn every_tool_role_is_marked_read_back_and_names_its_tool() {
    use patiocnc_core::checks::tool_of;

    let mut d = with_detail(6.0, 1.5);
    let flat = d
        .tools
        .iter()
        .find(|t| t.name.starts_with("3 mm flat"))
        .map(|t| t.id.clone());
    d.ops[0].p.tool2 = flat.clone();
    let out = generate(&d, Units::Metric).unwrap();
    let r = patiocnc_core::replay::replay(&out.lines, &d);
    let sim = Sim::new(&d, 10_000);
    let ids = [Some("big_ball"), flat.as_deref(), Some("small_ball")];
    for role in ToolRole::ALL {
        let cuts = |moves: &[patiocnc_core::toolpath::Move]| {
            moves.iter().filter(|m| m.cut && m.role == role).count()
        };
        assert!(cuts(&out.moves) > 0, "{role:?} cuts: {:?}", out.notes);
        assert_eq!(cuts(&out.moves), cuts(&r.moves), "{role:?} read back");
        assert_eq!(
            tool_of(&d, 0, role).map(|t| t.id.as_str()),
            ids[role.index()]
        );
        // the simulation cuts the move with the tool its role names: its slot holds that tool's radius
        let m = out.moves.iter().find(|m| m.role == role).unwrap();
        let t = tool_of(&d, m.op, role).unwrap();
        assert_eq!(sim.tool_radius(m.slot()), t.dia / 2.0, "{role:?} slot");
    }
}

#[test]
fn the_setup_sheet_and_the_rack_note_include_the_relief_detail_tool() {
    use patiocnc_core::{pieces, post::describe::export_info, setupsheet};

    let mut d = with_detail(6.0, 1.5);
    let rough = d
        .tools
        .iter()
        .find(|t| t.name.starts_with("3 mm flat"))
        .unwrap()
        .id
        .clone();
    d.ops[0].p.tool2 = Some(rough.clone());
    let machine = d.machine.get_or_insert_with(Default::default);
    machine.post = Some("builtin:mach".into());
    for (id, number) in [(rough.as_str(), 12), ("big_ball", 9), ("small_ball", 10)] {
        d.tools.iter_mut().find(|t| t.id == id).unwrap().number = Some(number);
    }
    let mut profile = shapes::default_op_params("small_ball");
    profile.kind = patiocnc_core::opkind::OpKind::Online;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(2).unwrap(),
        p: profile,
    });
    d.loops.push(shapes::new_rect(
        [4.0, 4.0],
        [8.0, 8.0],
        0.0,
        OperationId::from_wire(2),
    ));
    let unused = d.tools.iter_mut().find(|t| t.number.is_none()).unwrap();
    unused.name = "Unused cutter".into();
    unused.number = Some(15);
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(3).unwrap(),
        p: shapes::default_op_params(&unused.id),
    });
    let parts = pieces::generate_parts(&d, Units::Metric).unwrap();
    let out = &parts[0].out;
    assert!(out
        .moves
        .iter()
        .any(|m| m.cut && m.role == ToolRole::Detail));
    let loads: Vec<_> = out
        .lines
        .iter()
        .filter_map(|line| line.split_once(" M6").map(|(t, _)| t))
        .collect();
    assert_eq!(loads, ["T12", "T9", "T10"]);
    let page = setupsheet::html(
        &d,
        &parts,
        Units::Metric,
        &setupsheet::SheetInfo {
            version: "0".into(),
        },
        "Pyramid",
    );
    let table = page
        .split_once("Tools, in the order they are used")
        .unwrap()
        .1
        .split_once("</table>")
        .unwrap()
        .0;
    let detail = table
        .split("</tr>")
        .find(|row| row.contains("Small ball"))
        .expect("the detail cutter has a tool row");
    assert!(
        detail.contains(">T10</td>") && detail.ends_with("<td>1, 2</td>"),
        "{detail}"
    );
    assert!(page.contains("Unused cutter") && !table.contains("Unused cutter"));
    let order = [12, 9, 10].map(|n| table.find(&format!(">T{n}</td>")).unwrap());
    assert!(order[0] < order[1] && order[1] < order[2]);
    assert!(export_info(&d, &[out], false)
        .unwrap()
        .notes
        .iter()
        .any(|w| w.ends_with("(T9, T10, T12).")));
}

#[test]
fn a_detail_tool_as_big_as_the_main_one_is_refused_with_a_note() {
    let d = with_detail(3.0, 3.0);
    let out = generate(&d, Units::Metric).unwrap();
    assert!(!out.moves.iter().any(|m| m.role == ToolRole::Detail));
    assert!(out.notes.iter().any(|n| n.contains("not smaller")));
}

#[test]
fn the_finishing_lines_can_run_along_y_or_both_ways() {
    let mut worst = Vec::new();
    for dir in [None, Some("y"), Some("xy")] {
        let mut d = project(true);
        d.ops[0].p.f_dir = dir.map(|s| s.to_string());
        let out = generate(&d, Units::Metric).unwrap();
        // the finishing lines are the cuts with the ball (not the second tool): their long moves run along x, along y, or both
        let fin: Vec<_> = out
            .moves
            .iter()
            .filter(|m| {
                m.cut
                    && m.role != ToolRole::Second
                    && (m.from[0] != m.to[0] || m.from[1] != m.to[1])
            })
            .collect();
        let along_x = fin.iter().filter(|m| m.from[1] == m.to[1]).count();
        let along_y = fin.iter().filter(|m| m.from[0] == m.to[0]).count();
        match dir {
            None => assert!(along_x > 3 * along_y),
            Some("y") => assert!(along_y > 3 * along_x),
            _ => assert!(along_x > 20 && along_y > 20),
        }
        assert_eq!(out.gcode().contains("second direction"), dir == Some("xy"));
        // all of them leave the surface right: not gouged, and close to the model
        let mut s = Sim::new(&d, 160_000);
        s.advance(&out.moves, out.moves.len());
        let f = Field::new(d.relief.as_ref().unwrap(), 6.0, 2.0);
        let (mut gouge, mut sum, mut n) = (0.0f32, 0.0f64, 0);
        for iy in 0..s.ny {
            for ix in 0..s.nx {
                let (x, y) = ((ix as f64 + 0.5) * s.cell, (iy as f64 + 0.5) * s.cell);
                if !(12.0..=28.0).contains(&x) || !(12.0..=28.0).contains(&y) {
                    continue;
                }
                let err = s.at(ix, iy)
                    - f.at(
                        ((x - f.ox) / f.g).round() as i64,
                        ((y - f.oy) / f.g).round() as i64,
                    );
                gouge = gouge.min(err);
                sum += err as f64;
                n += 1;
            }
        }
        assert!(gouge > -0.25, "{dir:?}: gouged {gouge}");
        assert!(
            sum / (n as f64) > -0.1 && sum / (n as f64) < 0.25,
            "{dir:?}: mean {}",
            sum / n as f64
        );
        worst.push(gouge);
    }
    assert_eq!(worst.len(), 3);
}

#[test]
fn the_finishing_lines_clean_the_floor_as_far_out_as_the_roughing_cut() {
    // a flat roughing cutter reaches further out than a small ball's lines unless they are extended: without it a ledge (the roughing's
    // leave, 0.3 mm above the finished floor) stays as a flat strip around the model
    let d = project(true);
    let out = generate(&d, Units::Metric).unwrap();
    let mut s = Sim::new(&d, 160_000);
    s.advance(&out.moves, out.moves.len());
    let at = |x: f64, y: f64| s.at((x / s.cell) as usize, (y / s.cell) as usize);
    let leave_level = -6.0 + 0.3;
    // along the four lines through the middle of the model, from outside in: the longest flat run at the leave level
    for (label, line) in [
        (
            "left",
            (0..200)
                .map(|k| at(k as f64 * 0.1, 20.0))
                .collect::<Vec<_>>(),
        ),
        (
            "right",
            (0..200).map(|k| at(40.0 - k as f64 * 0.1, 20.0)).collect(),
        ),
        (
            "front",
            (0..200).map(|k| at(20.0, k as f64 * 0.1)).collect(),
        ),
        (
            "back",
            (0..200).map(|k| at(20.0, 40.0 - k as f64 * 0.1)).collect(),
        ),
    ] {
        let (mut run, mut longest) = (0, 0);
        for z in &line {
            if (z - leave_level).abs() < 0.02 {
                run += 1;
                longest = longest.max(run);
            } else {
                run = 0;
            }
        }
        assert!(
            longest <= 3,
            "{label}: a strip of {longest} cells at the roughing's leave level"
        );
        assert!(
            line.iter().any(|&z| z < -5.9),
            "{label}: the pocket reaches the base"
        );
    }
}

#[test]
fn the_air_cut_lifts_above_the_effective_model_depth() {
    // The resized pyramid is 12 mm tall. Its stored depth is ignored for cutting, but
    // must not cause a 10 mm lift (Z-2), or lose a previously higher retract.
    for rough in [false, true] {
        for (entered, lift) in [(1.0, 14.0), (15.0, 17.0)] {
            let mut d = project(rough);
            d.ops[0].p.d_man = false;
            d.ops[0].p.depth = entered;
            d.ops[0].p.air = true;
            d.relief.as_mut().unwrap().scale = 1.2;
            let out = generate(&d, Units::Metric).unwrap();
            let replay = patiocnc_core::replay::replay(&out.lines, &d);
            let low = replay
                .moves
                .iter()
                .filter(|m| m.cut)
                .map(|m| m.to[2])
                .reduce(f64::min)
                .unwrap();
            assert_eq!(low, lift - 12.0, "rough={rough}, entered={entered}");
            let high = replay
                .moves
                .iter()
                .map(|m| m.to[2])
                .reduce(f64::max)
                .unwrap();
            assert_eq!(high, lift + d.job.safe, "rough={rough}, entered={entered}");
        }
    }
}

/// The lift follows the model's own height, not the stock's: a model shorter than the stock lifts less than one as tall as
/// the stock, and a taller model is cut only to the stock's thickness.
#[test]
fn the_air_cut_lift_follows_the_model_height_capped_by_the_stock() {
    // pyramid 10 mm: scale 1.1 gives 11 mm (lift 13), scale 1.5 gives 15 mm, cut to the 12 mm stock (lift 14)
    for (scale, cut, lift) in [(1.1, 11.0, 13.0), (1.5, 12.0, 14.0)] {
        let mut d = project(false);
        d.ops[0].p.d_man = false;
        d.ops[0].p.depth = 1.0;
        d.ops[0].p.air = true;
        d.relief.as_mut().unwrap().scale = scale;
        let out = generate(&d, Units::Metric).unwrap();
        let replay = patiocnc_core::replay::replay(&out.lines, &d);
        let low = replay
            .moves
            .iter()
            .filter(|m| m.cut)
            .map(|m| m.to[2])
            .reduce(f64::min)
            .unwrap();
        assert!(
            (low - (lift - cut)).abs() < 1e-6,
            "scale={scale}: lowest {low}"
        );
    }
}

/// A picture carved with a ball nose, without roughing: light, with a dark spot in the middle when `spot`.
fn picture_project(spot: bool) -> patiocnc_core::ProjectData {
    use image::ImageEncoder;
    let px: Vec<u8> = (0..40 * 40)
        .map(|k| (k % 40, k / 40))
        .map(|(x, y)| (12..28).contains(&x) && (12..28).contains(&y))
        .map(|dark| if spot && dark { 0 } else { 255 })
        .collect();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&px, 40, 40, image::ExtendedColorType::L8)
        .unwrap();
    let pp = patiocnc_core::relief::PicParams {
        width_mm: 20.0,
        zmax: 3.0,
        smooth_mm: 0.0,
        levels: false,
        ..Default::default()
    };
    let mut d = project(false);
    let mut rel = Relief::from_picture(&png, "spot", &pp, 600).unwrap();
    (rel.x, rel.y) = (10.0, 10.0);
    d.relief = Some(rel);
    d.ops[0].p.depth = 3.0;
    d
}

/// The light parts of a picture are the top of the stock: the ball lifts over them instead of running along the surface.
#[test]
fn finishing_leaves_the_light_parts_of_a_picture_alone() {
    for dir in [None, Some("y"), Some("xy")] {
        let mut d = picture_project(true);
        // the whole spot in one pass: a smaller pass depth goes down to it in steps first
        d.tools.iter_mut().for_each(|t| t.pd = 3.0);
        d.ops[0].p.f_dir = dir.map(|s| s.to_string());
        let out = generate(&d, Units::Metric).unwrap();
        let cuts: Vec<_> = out.moves.iter().filter(|m| m.cut).collect();
        assert!(cuts.iter().any(|m| m.to[2] < -2.9), "the spot is carved");
        for m in &cuts {
            // the spot is at 16 to 24 mm, and a ball nose of 3 mm reaches a little past it
            for p in [m.from, m.to] {
                assert!(
                    (13.0..=27.0).contains(&p[0]) && (13.0..=27.0).contains(&p[1]),
                    "{dir:?}: cut at {p:?}"
                );
            }
        }
        // one lift for each direction: from line to line it goes straight across, not out to the end of the line and back
        let down = |m: &&patiocnc_core::toolpath::Move| m.from[2] > 0.5 && m.to[2] < 0.5;
        let sets = if dir == Some("xy") { 2 } else { 1 };
        assert_eq!(cuts.iter().copied().filter(down).count(), sets, "{dir:?}");
        // no rapid move at or below the top of the stock
        for m in out.moves.iter().filter(|m| !m.cut) {
            assert!(m.to[2] > 0.5, "{dir:?}: a rapid move to {:?}", m.to);
        }
        let mut s = Sim::new(&d, 160_000);
        s.advance(&out.moves, out.moves.len());
        let at = |x: f64, y: f64| s.at((x / s.cell) as usize, (y / s.cell) as usize);
        assert!(at(20.0, 20.0) < -2.9, "{dir:?}: {}", at(20.0, 20.0));
        assert_eq!(at(12.0, 12.0), 0.0, "{dir:?}: the light part is untouched");
    }
}

#[test]
fn a_relief_at_the_top_everywhere_is_not_cut_and_says_so() {
    let d = picture_project(false);
    let e = generate(&d, Units::Metric).unwrap_err();
    assert!(e.contains("the finishing tool cuts nothing"), "{e}");
}

/// The colour stored under fully transparent pixels is not part of the picture: it must not lower the relief beside them when the
/// picture is made smaller. Most programs store black there.
#[test]
fn hidden_colours_of_a_transparent_picture_do_not_change_its_relief() {
    use patiocnc_core::relief::{shrink_picture, PicParams};
    let png = |hidden: u8| {
        let img = image::RgbaImage::from_fn(200, 200, |x, _| {
            if x < 99 {
                image::Rgba([hidden, hidden, hidden, 0])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::from(img)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    };
    let p = PicParams {
        width_mm: 12.0,
        smooth_mm: 0.0,
        levels: false,
        ..Default::default()
    };
    for hidden in [0, 255] {
        for bytes in [
            png(hidden),
            shrink_picture(&png(hidden), 60).expect("smaller"),
        ] {
            let r = Relief::from_picture(&bytes, "white", &p, 600).unwrap();
            let low = r.heights().into_iter().fold(f32::MAX, f32::min);
            // of the full height: white is the top
            assert!((low - 1.0).abs() < 0.001, "hidden {hidden}: {low}");
        }
    }
}
