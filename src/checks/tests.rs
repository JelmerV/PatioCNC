use super::*;

/// The checks of the drawing alone (`drawing`).
mod drawing;
use crate::{generate, shapes, Units};

#[test]
fn clamp_hits_groups_by_clamp_and_skips_non_clamp_findings() {
    let mk = |kind: Kind, op: Option<usize>, clamps: Vec<usize>| {
        (
            0usize,
            Finding {
                sheet: None,
                remedy: None,
                kind,
                op,
                mv: Some(0),
                at: [0.0; 3],
                count: 1,
                msg: String::new(),
                clamps,
            },
        )
    };
    let findings = vec![
        mk(Kind::TooDeep, Some(0), vec![0]),
        mk(Kind::Clamp, Some(0), vec![1, 2]),
        mk(Kind::Holder, Some(1), vec![1]),
        mk(Kind::Clamp, None, vec![3]),
    ];
    assert_eq!(
        clamp_hits(&findings),
        vec![(1, vec![0, 1]), (2, vec![0]), (3, vec![])]
    );
}

fn proj(kind: &str, depth: f64) -> ProjectData {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 60.0;
    d.stock.h = 40.0;
    d.stock.t = 12.0;
    d.ops.push(crate::model::Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p: shapes::default_op_params(&d.tools[0].id),
    });
    d.ops[0].p.kind = crate::opkind::OpKind::parse(kind).unwrap();
    d.ops[0].p.depth = depth;
    d.oid = 1;
    d.act = crate::ids::OperationId::from_wire(1);
    d.loops.push(shapes::new_rect(
        [15.0, 10.0],
        [45.0, 30.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    f.data
}

fn kinds(d: &ProjectData) -> Vec<Kind> {
    let o = generate(d, Units::Metric).unwrap();
    run(d, &o).iter().map(|f| f.kind).collect()
}

#[test]
fn ordinary_jobs_raise_nothing() {
    for (k, depth) in [
        ("pocket", 3.0),
        ("outside", 12.2),
        ("inside", 5.0),
        ("online", 2.0),
    ] {
        let mut d = proj(k, depth);
        d.machine = None;
        // a tool whose cutting length is known and reaches (with none set, a through cut past three diameters is asked about)
        d.tools[0].flute = 15.0;
        // an outline cut through holds the part with tabs: without them it is cut loose, which is always asked about
        d.ops[0].p.tabs = true;
        assert_eq!(kinds(&d), vec![], "{k}");
        d.ops[0].p.tabs = false;
        let loose = if k == "outside" {
            vec![Kind::CutLoose]
        } else {
            vec![]
        };
        assert_eq!(kinds(&d), loose, "{k} without tabs");
    }
}

/// Cut through takes its depth from the stock: the checks say what they say of the same depth typed in, whatever number the
/// operation still holds from before.
#[test]
fn a_cut_through_operation_is_checked_at_the_depth_it_cuts() {
    let t = 12.0;
    let through = |d: &mut ProjectData, stored: f64, offset: f64| {
        d.ops[0].p.depth = stored;
        d.ops[0].p.through = true;
        d.ops[0].p.through_offset = Some(offset);
    };
    let base = |kind: &str, depth: f64| {
        let mut d = proj(kind, depth);
        d.machine = None;
        d.tools[0].flute = 15.0;
        d
    };
    for (what, offset, tab_h, want) in [
        ("no tabs", 0.0, None, vec![Kind::CutLoose]),
        ("a skin is left", -0.5, None, vec![]),
        ("tabs higher than the stored number", 0.0, Some(4.0), vec![]),
        (
            "tabs as high as the cut",
            0.0,
            Some(12.0),
            vec![Kind::CutLoose],
        ),
    ] {
        let tabs = |d: &mut ProjectData| {
            d.ops[0].p.tabs = tab_h.is_some();
            d.ops[0].p.tab_h = tab_h;
        };
        let mut typed = base("outside", t + offset);
        tabs(&mut typed);
        assert_eq!(kinds(&typed), want, "{what}, typed");
        for stored in [3.0, 12.2] {
            let mut d = base("outside", stored);
            through(&mut d, stored, offset);
            tabs(&mut d);
            assert_eq!(kinds(&d), want, "{what}, {stored} mm stored");
        }
    }
    // a ball nose is as wide as its cut is deep: it does not fit a 5 mm hole on its way through, nor does the check say it does
    let small = |d: &mut ProjectData| {
        d.tools[0].shape = "ball".into();
        d.tools[0].dia = 6.0;
        d.loops[0] = shapes::new_rect([20.0, 15.0], [25.0, 20.0], 0.0, d.act);
    };
    let mut typed = base("inside", t);
    small(&mut typed);
    let o = generate(&proj("pocket", 3.0), Units::Metric).unwrap();
    let found = |d: &ProjectData| run(d, &o).iter().any(|f| f.kind == Kind::TooSmall);
    assert!(found(&typed), "typed");
    let mut d = base("inside", 0.2);
    small(&mut d);
    assert!(!found(&d), "0.2 mm deep the ball is narrow enough");
    through(&mut d, 0.2, 0.0);
    assert!(found(&d), "cut through");
}

#[test]
fn a_tool_that_is_too_short_for_the_depth_is_found() {
    let mut d = proj("pocket", 8.0);
    d.tools[0].flute = 5.0;
    assert!(kinds(&d).contains(&Kind::TooDeep));
    d.tools[0].flute = 12.0;
    assert!(!kinds(&d).contains(&Kind::TooDeep));
}

/// An end mill whose cutting length is not set raises the too-deep finding only past three diameters (it raised nothing at
/// any depth); a V-bit with no length set does not.
#[test]
fn an_end_mill_with_no_cutting_length_is_asked_about_past_three_diameters() {
    for (dia, depth, shape, want) in [
        (2.0, 6.5, "flat", true),
        (2.0, 5.5, "flat", false),
        (2.0, 6.5, "ball", true),
        (2.0, 6.5, "vbit", false),
    ] {
        let mut d = proj("pocket", depth);
        d.tools[0].flute = 0.0;
        d.tools[0].dia = dia;
        d.tools[0].shape = shape.into();
        let o = generate(&d, Units::Metric).unwrap();
        let deep: Vec<Finding> = run(&d, &o)
            .into_iter()
            .filter(|f| f.kind == Kind::TooDeep)
            .collect();
        assert_eq!(
            !deep.is_empty(),
            want,
            "{shape} Ø{dia} at {depth}: {deep:?}"
        );
        if want {
            assert!(
                deep[0].msg.contains("cutting length is not set"),
                "{}",
                deep[0].msg
            );
        }
    }
}

#[test]
fn cutting_far_below_the_stock_is_found() {
    let d = proj("outside", 14.0);
    assert!(kinds(&d).contains(&Kind::Spoilboard));
}

#[test]
fn the_first_touch_of_a_clamp_is_where_the_move_reaches_it() {
    let c = crate::model::Clamp {
        x: 10.0,
        y: 10.0,
        w: 10.0,
        h: 10.0,
        height: 20.0,
    };
    let p = clamp_first_contact(&c, [-50.0, 15.0, 5.0], [100.0, 15.0, 5.0], 3.0, None);
    assert!(
        (p[0] - 7.0).abs() < 1e-3 && (p[1] - 15.0).abs() < 1e-9,
        "{p:?}"
    );
    // already touching at the start of the move
    assert_eq!(
        clamp_first_contact(&c, [12.0, 15.0, 5.0], [100.0, 15.0, 5.0], 3.0, None),
        [12.0, 15.0, 5.0]
    );
}

#[test]
fn work_outside_the_machine_area_is_found() {
    let mut d = proj("pocket", 3.0);
    let mut m = d
        .machine
        .clone()
        .unwrap_or_else(|| crate::machines::Machines::default().list[0].clone());
    m.x = 40.0;
    m.y = 100.0;
    d.machine = Some(m);
    assert!(kinds(&d).contains(&Kind::OutOfArea));
}

/// Two operations that both leave the work area each get their own finding (it named only the first), at their own first move out,
/// and the counts add up to every move out; one that stays inside gets none.
#[test]
fn every_operation_outside_the_machine_area_is_named() {
    let mut d = proj("pocket", 3.0);
    let mut m = d
        .machine
        .clone()
        .unwrap_or_else(|| crate::machines::Machines::default().list[0].clone());
    m.x = 40.0;
    m.y = 100.0;
    d.machine = Some(m);
    // the first operation's square is inside the 40 mm wide area, the other two reach past x 40
    let keep = d.loops[0].id;
    d.loops[0] = shapes::new_rect([5.0, 5.0], [13.0, 13.0], 0.0, Some(d.ops[0].id));
    d.loops[0].id = keep;
    for (wire, y0) in [(2, 5.0), (3, 20.0)] {
        let id = crate::ids::OperationId::from_wire(wire);
        let mut op = d.ops[0].clone();
        op.id = id.unwrap();
        d.ops.push(op);
        d.oid = wire;
        d.loops
            .push(shapes::new_rect([36.0, y0], [44.0, y0 + 8.0], 0.0, id));
    }
    let o = generate(&d, Units::Metric).unwrap();
    let out: Vec<Finding> = run(&d, &o)
        .into_iter()
        .filter(|f| f.kind == Kind::OutOfArea)
        .collect();
    assert_eq!(
        out.iter().map(|f| f.op).collect::<Vec<_>>(),
        vec![Some(1), Some(2)],
        "{out:?}"
    );
    for f in &out {
        let mv = &o.moves[f.mv.unwrap()];
        assert_eq!(Some(mv.op), f.op);
        assert!(f.msg.contains(&op_name(&d, mv.op)), "{}", f.msg);
    }
    let total = o
        .moves
        .iter()
        .filter(|m| {
            [m.from, m.to]
                .iter()
                .any(|p| p[0] > 40.01 || p[0] < -0.01 || p[1] < -0.01 || p[1] > 100.01)
        })
        .count();
    assert_eq!(out.iter().map(|f| f.count).sum::<usize>(), total);
}

#[test]
fn a_clamp_in_the_way_is_found_and_one_far_away_is_not() {
    let mut d = proj("pocket", 3.0);
    d.clamps.push(crate::model::Clamp {
        x: 40.0,
        y: 5.0,
        w: 10.0,
        h: 10.0,
        height: 20.0,
    });
    assert!(kinds(&d).contains(&Kind::Clamp));
    let hit = run(&d, &generate(&d, Units::Metric).unwrap());
    assert_eq!(
        hit.iter()
            .find(|f| f.kind == Kind::Clamp)
            .map(|f| f.clamps.clone()),
        Some(vec![0]),
        "the finding names the clamp"
    );
    d.clamps[0].x = 200.0;
    assert!(!kinds(&d).contains(&Kind::Clamp));
    // a clamp lower than the tool's path is passed over
    d.clamps[0].x = 40.0;
    d.clamps[0].height = -50.0;
    assert!(!kinds(&d).contains(&Kind::Clamp));
}

fn with_holder(d: &mut ProjectData, dia: f64, stick: f64) {
    let mut m = crate::machines::Machines::default().list[0].clone();
    m.holder = Some(dia);
    m.holder_on = true;
    d.machine = Some(m);
    d.tools[0].stick = stick;
}

#[test]
fn the_holder_hits_a_tall_clamp_that_the_cutter_passes() {
    // the pocket is 15..45 mm wide; the clamp stands 7 mm beyond it, 20 mm high
    let mut d = proj("pocket", 3.0);
    d.clamps.push(crate::model::Clamp {
        x: 52.0,
        y: 15.0,
        w: 6.0,
        h: 10.0,
        height: 20.0,
    });
    assert!(
        !kinds(&d).contains(&Kind::Holder) && !kinds(&d).contains(&Kind::Clamp),
        "the cutter alone is nowhere near"
    );
    // a holder 40 mm across (20 mm out from the tool) with 10 mm of tool below it: its underside is at 15 mm when the tool travels at 5
    with_holder(&mut d, 40.0, 10.0);
    let o = generate(&d, Units::Metric).unwrap();
    let f = run(&d, &o);
    let h = f
        .iter()
        .find(|f| f.kind == Kind::Holder)
        .expect("the holder runs into the clamp");
    assert_eq!(h.clamps, vec![0]);
    assert!(
        !f.iter().any(|f| f.kind == Kind::Clamp),
        "the cutter still misses it"
    );
    assert!(h.msg.contains("holder"), "{}", h.msg);
    // a narrower holder does not reach it
    with_holder(&mut d, 10.0, 10.0);
    assert!(!kinds(&d).contains(&Kind::Holder));
    // a tool that sticks out far enough keeps the holder above the clamp
    with_holder(&mut d, 40.0, 40.0);
    assert!(!kinds(&d).contains(&Kind::Holder));
    // nothing known about the stick-out: not checked
    with_holder(&mut d, 40.0, 0.0);
    assert!(!kinds(&d).contains(&Kind::Holder));
    // the switch is off: nothing is checked, however big the holder, and the diameter is kept
    with_holder(&mut d, 40.0, 10.0);
    d.machine.as_mut().unwrap().holder_on = false;
    assert!(!kinds(&d).contains(&Kind::Holder));
    assert_eq!(d.machine.as_ref().unwrap().holder, Some(40.0));
    assert!(holder_of(&d, 0, ToolRole::Main).is_none());
}

#[test]
fn a_wide_holder_hits_a_clamp_on_moves_where_the_cutter_does_not() {
    let mut d = proj("pocket", 3.0);
    d.clamps.push(crate::model::Clamp {
        x: 40.0,
        y: 5.0,
        w: 10.0,
        h: 10.0,
        height: 20.0,
    });
    with_holder(&mut d, 40.0, 10.0);
    let o = generate(&d, Units::Metric).unwrap();
    let f = run(&d, &o);
    // each move is reported once, for the first part that touches: the cutter where it does, the holder on the other moves
    let (c, h) = (
        f.iter().find(|f| f.kind == Kind::Clamp).unwrap(),
        f.iter().find(|f| f.kind == Kind::Holder).unwrap(),
    );
    assert!(c.mv != h.mv, "{:?} {:?}", c.mv, h.mv);
}

#[test]
fn the_contact_of_one_position_follows_the_same_rule() {
    let c = crate::model::Clamp {
        x: 10.0,
        y: 10.0,
        w: 10.0,
        h: 10.0,
        height: 20.0,
    };
    let h = Some(Holder {
        r: 15.0,
        stick: 12.0,
    });
    // beside the clamp, tip low: the cutter (r 2) touches only when it is within 2 mm
    assert_eq!(
        clamp_contact(&c, [8.5, 15.0, 0.0], 2.0, h),
        Some(Part::Cutter)
    );
    assert_eq!(
        clamp_contact(&c, [7.0, 15.0, 0.0], 2.0, h),
        Some(Part::Holder),
        "the holder is 15 mm out, its underside at 12"
    );
    // the tip above the clamp's top by more than the stick-out: nothing
    assert_eq!(clamp_contact(&c, [7.0, 15.0, 9.0], 2.0, h), None);
    assert_eq!(
        clamp_contact(&c, [7.0, 15.0, 8.0], 2.0, h),
        Some(Part::Holder),
        "underside exactly at the clamp's top counts"
    );
    // without a holder only the cutter counts
    assert_eq!(clamp_contact(&c, [7.0, 15.0, 0.0], 2.0, None), None);
    // a move that passes the clamp is judged along its length
    assert_eq!(
        clamp_contact_seg(&c, [0.0, 15.0, 30.0], [30.0, 15.0, 30.0], 2.0, h),
        None
    );
    assert_eq!(
        clamp_contact_seg(&c, [0.0, 15.0, 5.0], [30.0, 15.0, 5.0], 2.0, h),
        Some(Part::Cutter)
    );
}

#[test]
fn a_vcarve_over_a_clamp_is_found() {
    let mut d = proj("vcarve", 3.0);
    let v = d
        .tools
        .iter()
        .position(|t| {
            t.shape == "v"
                || t.shape == "vbit"
                || t.name.to_lowercase().contains("v-bit")
                || t.name.contains("V")
        })
        .expect("a V-bit in the default tools");
    let id = d.tools[v].id.clone();
    d.ops[0].p.tool = id;
    d.clamps.push(crate::model::Clamp {
        x: 10.0,
        y: 5.0,
        w: 10.0,
        h: 10.0,
        height: 20.0,
    });
    // the V-carve proves every move between its cuts, the full retract included: with the clamp taller than
    // safe Z over its entry there is no legal move, so the clamp is reported as the operation's error
    let e = generate(&d, Units::Metric).map(|_| ()).unwrap_err();
    assert!(
        e.contains("clamp 1"),
        "a V-carve through a clamp is reported: {e}"
    );
    d.clamps.push(crate::model::Clamp {
        x: 80.0,
        y: 80.0,
        w: -1.0,
        h: 5.0,
        height: 5.0,
    });
    let e = generate(&d, Units::Metric).map(|_| ()).unwrap_err();
    assert!(e.contains("clamp 2") && e.contains("invalid"), "{e}");
}

#[test]
fn a_rapid_through_the_stock_is_found() {
    let d = proj("pocket", 3.0);
    let mut o = generate(&d, Units::Metric).unwrap();
    // make a sideways rapid at 2 mm depth across the uncut stock
    let i = o.moves.iter().position(|m| m.cut).unwrap();
    let mut bad = o.moves[i].clone();
    bad.cut = false;
    bad.from = [2.0, 2.0, -2.0];
    bad.to = [8.0, 2.0, -2.0];
    o.moves.insert(0, bad);
    let f = run(&d, &o);
    assert!(f.iter().any(|f| f.kind == Kind::RapidCut), "{f:?}");
}

#[test]
fn a_narrow_neck_rubbing_the_walls_is_found() {
    let mut d = proj("pocket", 8.0);
    // a 3 mm cutter with a 12 mm shank, 4 mm of cutting length, in a pocket 8 mm deep
    d.tools[0].dia = 3.0;
    d.tools[0].flute = 4.0;
    d.tools[0].shank = 12.0;
    assert!(kinds(&d).contains(&Kind::Shank));
    d.tools[0].shank = 0.0;
    assert!(!kinds(&d).contains(&Kind::Shank));
}

#[test]
fn parts_too_close_for_a_second_operation_are_a_gouge() {
    let mut d = proj("outside", 3.0);
    d.machine = None;
    // a second part 1 mm from the first, cut by its own operation with the same 3 mm tool
    d.ops.push(crate::model::Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(2).unwrap(),
        p: d.ops[0].p.clone(),
    });
    d.oid = 2;
    d.loops.push(shapes::new_rect(
        [46.0, 10.0],
        [56.0, 30.0],
        0.0,
        crate::ids::OperationId::from_wire(2),
    ));
    assert!(kinds(&d).contains(&Kind::Overcut));
    // a clear gap is fine
    d.loops.pop();
    d.loops.push(shapes::new_rect(
        [55.0, 10.0],
        [58.0, 30.0],
        0.0,
        crate::ids::OperationId::from_wire(2),
    ));
    assert!(!kinds(&d).contains(&Kind::Overcut));
}

/// A plate with a notch in its right side, 20 mm deep and 10 mm high: two sharp inside corners at x = 25 for a cut outside it.
fn notched(corners: Option<&str>) -> ProjectData {
    let mut d = proj("outside", 3.0);
    d.machine = None;
    d.ops[0].p.corners = corners.map(str::to_string);
    let plate = [
        [15.0, 10.0],
        [45.0, 10.0],
        [45.0, 15.0],
        [25.0, 15.0],
        [25.0, 25.0],
        [45.0, 25.0],
        [45.0, 30.0],
        [15.0, 30.0],
    ];
    d.loops[0] = shapes::new_poly(&plate, true, crate::ids::OperationId::from_wire(1)).unwrap();
    d
}

/// The corner relief an operation asks for leaves its shape on purpose. It was reported as cutting past the design at every corner.
#[test]
fn a_corner_relief_that_was_asked_for_is_no_overcut() {
    for corners in ["dogbone", "tbone", "tbone-short"] {
        for kind in ["pocket", "inside"] {
            let mut d = proj(kind, 3.0);
            d.machine = None;
            let plain = generate(&d, Units::Metric).unwrap().moves.len();
            d.ops[0].p.corners = Some(corners.into());
            assert!(generate(&d, Units::Metric).unwrap().moves.len() > plain);
            assert_eq!(kinds(&d), vec![], "{kind}, {corners}");
        }
        assert_eq!(kinds(&notched(Some(corners))), vec![], "outside, {corners}");
    }
    // the same moves without the setting are a finding, and so is a move past the end of a relief
    let mut d = proj("pocket", 3.0);
    d.machine = None;
    d.ops[0].p.corners = Some("dogbone".into());
    let mut out = generate(&d, Units::Metric).unwrap();
    let mut other = d.clone();
    other.ops[0].p.corners = None;
    assert!(run(&other, &out).iter().any(|f| f.kind == Kind::Overcut));
    let r = d.tools[0].dia / 2.0;
    let end = 15.0 + r / std::f64::consts::SQRT_2;
    let m = (out.moves.iter_mut())
        .find(|m| m.cut && (m.to[0] - end).abs() < 0.01 && (m.to[1] - (end - 5.0)).abs() < 0.01)
        .expect("the relief of the lower left corner");
    (m.to[0], m.to[1]) = (m.to[0] - 0.5, m.to[1] - 0.5);
    assert!(run(&d, &out).iter().any(|f| f.kind == Kind::Overcut));
}

/// A relief that reaches another part cuts into it: that stays a finding.
#[test]
fn a_corner_relief_that_reaches_another_part_is_an_overcut() {
    let lines = |d: &ProjectData| {
        let regions: Vec<_> = (0..d.ops.len()).map(|op| region_of(d, op)).collect();
        corners::asked(d, 0, &regions).len()
    };
    let mut d = notched(Some("dogbone"));
    assert_eq!(lines(&d), 2);
    // a part inside the notch, at its lower corner
    d.loops.push(shapes::new_rect(
        [26.0, 16.0],
        [28.0, 18.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    assert_eq!(lines(&d), 1);
}

#[test]
fn a_shape_narrower_than_the_tool_is_reported() {
    let mut d = proj("pocket", 2.0);
    d.machine = None;
    d.loops.push(shapes::new_rect(
        [5.0, 5.0],
        [7.0, 7.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    let o = generate(&d, Units::Metric).unwrap();
    let f = run(&d, &o);
    let small = f
        .iter()
        .find(|f| f.kind == Kind::TooSmall)
        .expect("reported");
    assert_eq!(small.count, 1);
    // islands inside a pocket are not "too small"
    d.loops.pop();
    d.loops.push(shapes::new_rect(
        [25.0, 15.0],
        [27.0, 17.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    assert!(!kinds(&d).contains(&Kind::TooSmall));
}

fn with_tool(d: &mut ProjectData, shape: &str, dia: f64) {
    d.tools[0].shape = shape.into();
    d.tools[0].dia = dia;
    if shape == "vbit" {
        d.tools[0].angle = 60.0;
    }
}

#[test]
fn ball_and_v_bits_are_checked_against_the_drawing_too() {
    for (shape, dia) in [("ball", 3.0), ("vbit", 6.0)] {
        // two parts closer together than the cutter reaches at depth
        let mut d = proj("outside", 3.0);
        d.machine = None;
        with_tool(&mut d, shape, dia);
        d.ops.push(crate::model::Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(2).unwrap(),
            p: d.ops[0].p.clone(),
        });
        d.oid = 2;
        d.loops.push(shapes::new_rect(
            [46.0, 10.0],
            [56.0, 30.0],
            0.0,
            crate::ids::OperationId::from_wire(2),
        ));
        assert!(kinds(&d).contains(&Kind::Overcut), "{shape} close");
        d.loops.pop();
        d.loops.push(shapes::new_rect(
            [55.0, 10.0],
            [58.0, 30.0],
            0.0,
            crate::ids::OperationId::from_wire(2),
        ));
        assert!(!kinds(&d).contains(&Kind::Overcut), "{shape} apart");
    }
    // a ball nose too wide for a narrow pocket at that depth
    let mut d = proj("pocket", 2.5);
    d.machine = None;
    with_tool(&mut d, "ball", 6.0);
    d.loops.push(shapes::new_rect(
        [5.0, 5.0],
        [7.0, 7.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    assert!(kinds(&d).contains(&Kind::TooSmall));
    // ordinary jobs with these tools stay quiet
    for (shape, dia, k) in [
        ("ball", 3.0, "pocket"),
        ("vbit", 6.0, "pocket"),
        ("ball", 3.0, "outside"),
        ("vbit", 6.0, "inside"),
    ] {
        let mut d = proj(k, 2.0);
        d.machine = None;
        with_tool(&mut d, shape, dia);
        assert_eq!(kinds(&d), vec![], "{shape} {k}");
    }
}

/// A zone answers as the even-odd rule over all its paths does: a ring (a square with a square hole), a separate square and a
/// 64-sided polygon across zero (many bands of edges), sampled on a grid that crosses every edge.
#[test]
fn a_zone_answers_as_the_even_odd_rule_over_all_its_paths() {
    let sq = |x0: f64, y0: f64, w: f64| -> Path {
        [[x0, y0], [x0 + w, y0], [x0 + w, y0 + w], [x0, y0 + w]]
            .iter()
            .map(|p| [(p[0] * S) as i64, (p[1] * S) as i64])
            .collect()
    };
    let round: Path = (0..64)
        .map(|k| {
            let a = k as f64 / 64.0 * std::f64::consts::TAU;
            [
                ((-5.0 + 6.0 * a.cos()) * S) as i64,
                ((12.0 + 6.0 * a.sin()) * S) as i64,
            ]
        })
        .collect();
    let paths = vec![
        sq(0.0, 0.0, 10.0),
        sq(3.0, 3.0, 4.0),
        sq(20.0, 0.0, 5.0),
        round,
    ];
    let zone = Zone::new(paths.clone());
    for i in -48..120 {
        for j in -8..80 {
            let (x, y) = (i as f64 * 0.25 + 0.01, j as f64 * 0.25 + 0.01);
            assert_eq!(zone.contains(x, y), inside_eo(&paths, x, y), "at {x}, {y}");
        }
    }
    assert!(zone.contains(1.0, 1.0) && !zone.contains(5.0, 5.0) && zone.contains(22.0, 2.0));
}

#[test]
fn check_ids_and_stages_are_stable() {
    let stages: Vec<_> = CHECKS
        .iter()
        .map(|c| (c.id, matches!(c.stage, Stage::Cam(_))))
        .collect();
    assert_eq!(
        stages,
        [
            ("drawing", false),
            ("limits", true),
            ("contacts", true),
            ("sequence", true),
            ("separation", true),
            ("zeros", false),
            ("inlay", true),
            ("inlay-sheets", false)
        ]
    );
}

fn key(f: &[Finding]) -> Vec<String> {
    f.iter().map(|x| format!("{x:?}")).collect()
}

/// `run` reports the limits before the contacts, both on the expanded cutting view, and no drawing-stage finding;
/// `drawing` reports the drawing stage alone.
#[test]
fn run_reports_limits_before_contacts_and_drawing_runs_alone() {
    let mut d = proj("pocket", 14.0);
    d.clamps.push(crate::model::Clamp {
        x: 40.0,
        y: 5.0,
        w: 10.0,
        h: 10.0,
        height: 20.0,
    });
    // a second rectangle off the stock: a drawing-stage finding that `run` must not repeat
    d.loops
        .push(shapes::new_rect([70.0, 10.0], [80.0, 20.0], 0.0, None));
    let o = generate(&d, Units::Metric).unwrap();
    let found = run(&d, &o);
    let k: Vec<Kind> = found.iter().map(|f| f.kind).collect();
    let lim = k.iter().position(|x| *x == Kind::Spoilboard);
    let con = k.iter().position(|x| *x == Kind::Clamp);
    assert!(lim.is_some() && con.is_some() && lim < con, "{k:?}");
    let e = crate::expand::cutting(&d);
    let mut want = limits(e.as_ref(), &o);
    want.extend(contacts(e.as_ref(), &o));
    assert_eq!(key(&found), key(&want));
    let drawn = drawing(&d);
    assert!(!drawn.is_empty());
    assert_eq!(key(&drawn), key(&super::drawing::inspect(&d)));
    for f in &drawn {
        assert!(!k.contains(&f.kind), "{:?} also in run: {k:?}", f.kind);
    }
}

/// The Z travel check counts how high the program really lifts: an air cut runs its whole operation at least 10 mm higher,
/// so a machine with room for the stock plus the safe height can still run out of travel.
#[test]
fn z_travel_counts_an_air_cuts_lift() {
    let mut d = proj("pocket", 3.0);
    let mut m = d
        .machine
        .clone()
        .unwrap_or_else(|| crate::machines::Machines::default().list[0].clone());
    m.z = d.stock.t + d.job.safe + 1.0;
    d.machine = Some(m);
    assert!(!kinds(&d).contains(&Kind::ZTravel));
    d.ops[0].p.air = true;
    let o = generate(&d, Units::Metric).unwrap();
    let found = run(&d, &o);
    let z = found
        .iter()
        .find(|f| f.kind == Kind::ZTravel)
        .expect("air lift exceeds the travel");
    let lift = d.job.safe + crate::opsettings::air_lift(3.0);
    assert!(z.msg.contains(&format!("{lift:.1}")), "{}", z.msg);
}

/// In an opened group the operations of the rest of the drawing have no shapes, which is nothing to warn about.
#[test]
fn an_opened_group_does_not_report_the_operations_of_the_rest() {
    let mut d = crate::shapes::blank_project().data;
    d.ops.clear();
    d.loops = (0..2)
        .map(|k| {
            let x = 40.0 * f64::from(k);
            crate::shapes::new_rect([x, 0.0], [x + 20.0, 20.0], 0.0, None)
        })
        .collect();
    crate::ids::normalize(&mut d);
    for k in 0..2 {
        let one = [d.loops[k].id].into();
        crate::shapes::add_operation(&mut d, &one, OpKind::Pocket);
    }
    let sel = [d.loops[0].id].into();
    let at = crate::parts::make_part(&mut d, &sel, "G").unwrap();
    let empty = |d: &ProjectData| {
        drawing(d)
            .iter()
            .filter(|f| matches!(f.kind, Kind::EmptyOperation))
            .count()
    };
    assert_eq!(empty(&d), 0);
    let mut opened = crate::parts::edit_session(&d, at).unwrap();
    assert_eq!(empty(&opened), 0);
    opened.opened = None;
    assert_eq!(empty(&opened), 1);
}

/// The parking height is within the machine's travel, but the stock is under it: the last lift would run into the end of the axis.
#[test]
fn z_travel_counts_the_parking_height() {
    let mut d = proj("pocket", 3.0);
    let mut m = d
        .machine
        .clone()
        .unwrap_or_else(|| crate::machines::Machines::default().list[0].clone());
    m.z = d.stock.t + d.job.safe + 20.0;
    m.park = Some(d.job.safe + 20.0);
    d.machine = Some(m);
    assert!(!kinds(&d).contains(&Kind::ZTravel));
    d.machine.as_mut().unwrap().park = Some(d.job.safe + 21.0);
    assert!(kinds(&d).contains(&Kind::ZTravel));
}

#[test]
fn post_park_is_work_z_and_a_machine_override_takes_precedence() {
    let mut d = crate::load_project(include_str!("../../tests/data/tx35_two_tools.project.json"))
        .unwrap()
        .data;
    // Keep only one tool so a tool-change lift cannot mask the final park.
    d.ops.truncate(1);
    d.loops.truncate(1);
    d.machine.as_mut().unwrap().z = 35.0;
    d.stock.zm = "top".into();
    assert!(kinds(&d).contains(&Kind::ZTravel)); // 12 + 29.52
    d.stock.zm = "h".into();
    d.stock.zh = 0.0;
    assert!(!kinds(&d).contains(&Kind::ZTravel)); // 29.52 above bed
    d.stock.zm = "top".into();
    d.machine.as_mut().unwrap().park = Some(20.0);
    assert!(!kinds(&d).contains(&Kind::ZTravel)); // 12 + 20
}

#[test]
fn holder_on_the_return_to_a_right_hand_zero() {
    let mut d = proj("online", 3.0);
    d.stock.zr = "lr".into();
    d.job.safe = 5.0;
    d.tools[0].pd = 1.0;
    d.tools[0].dia = 3.0;
    d.ops[0].p.ramp = false;
    d.loops[0] = crate::model::LoopData {
        ops: vec![d.ops[0].id],
        pts: crate::model::Points::new(vec![50000, 10000, 20000, 10000, 20000, 30000]),
        ..Default::default()
    };
    with_holder(&mut d, 12.0, 10.0);
    // The return from (20,30) to (60,0) passes near the clamp, clear of the cutter.
    d.clamps.push(crate::model::Clamp {
        x: 31.0,
        y: 17.0,
        w: 1.0,
        h: 1.0,
        height: 18.0,
    });
    for units in [Units::Metric, Units::Imperial] {
        let out = generate(&d, units).unwrap();
        let hits = run(&d, &out);
        let hit = hits.iter().find(|f| f.kind == Kind::Holder).unwrap();
        assert_eq!(hit.mv, None);
        assert_eq!(hit.clamps, vec![0]);
        assert!(!hits.iter().any(|f| f.kind == Kind::Clamp));
    }
    d.machine.as_mut().unwrap().park = Some(10.0);
    assert!(!kinds(&d).contains(&Kind::Holder));
}

#[test]
fn depth_is_checked_against_the_cutter_that_reaches_it() {
    let mut d = proj("pocket", 3.0);
    d.tools[0].dia = 6.0;
    d.tools[0].flute = 12.0;
    let mut small = d.tools[0].clone();
    small.id = "corners".into();
    small.dia = 2.0;
    small.flute = 1.0;
    d.ops[0].p.rest = Some(small.id.clone());
    d.ops[0].p.corners = Some("dogbone".into());
    d.tools.push(small);
    let mut out = generate(&d, Units::Metric).unwrap();
    let deep = |out: &Output| {
        limits(&d, out)
            .into_iter()
            .filter(|f| f.kind == Kind::TooDeep)
            .map(|f| out.moves[f.mv.unwrap()].role)
            .collect::<Vec<_>>()
    };
    assert_eq!(deep(&out), [ToolRole::Second]);
    // The main cutter still goes to full depth. A shallow cleanup must not inherit it.
    for m in out.moves.iter_mut().filter(|m| m.role == ToolRole::Second) {
        m.from[2] = m.from[2].max(-1.);
        m.to[2] = m.to[2].max(-1.);
    }
    assert!(deep(&out).is_empty());
}
