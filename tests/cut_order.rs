//! The order of the cuts, read from the moves of whole jobs: a pocket, or a part with its holes, is finished before the next one
//! starts; holes and inner parts go before the outline that lets their part come loose; a grid is cut row by row from the top.
use patiocnc_core::checks::{self, Kind};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::Operation;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{generate, shapes, Output, ProjectData, Units};

fn job(kind: &str, tool: &str, depth: f64, pass: f64) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (1200.0, 900.0, 20.0);
    d.machine = None;
    add_op(&mut d, kind, tool, depth, pass);
    d
}

fn add_op(d: &mut ProjectData, kind: &str, tool: &str, depth: f64, pass: f64) {
    let n = d.ops.len() as i64 + 1;
    let tool = d
        .tools
        .iter()
        .find(|t| t.name.starts_with(tool))
        .unwrap()
        .id
        .clone();
    let mut p = shapes::default_op_params(&tool);
    p.kind = OpKind::parse(kind).unwrap();
    p.depth = depth;
    p.d_man = true;
    p.pass_depth = Some(pass);
    p.tabs = false;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(n).unwrap(),
        p,
    });
    d.oid = n;
}

fn rect(d: &mut ProjectData, op: i64, at: [f64; 2], w: f64, h: f64) {
    d.loops.push(shapes::new_rect(
        at,
        [at[0] + w, at[1] + h],
        0.0,
        OperationId::from_wire(op),
    ));
}

fn circle(d: &mut ProjectData, op: i64, at: [f64; 2], r: f64) {
    d.loops
        .push(shapes::new_circle(at, r, OperationId::from_wire(op)));
}

/// Generates the job; no rapid may run through material on the way.
fn run(d: &ProjectData, what: &str) -> Output {
    let o = generate(d, Units::Metric).unwrap();
    let bad: Vec<String> = checks::run(d, &o)
        .into_iter()
        .filter(|f| matches!(f.kind, Kind::RapidCut | Kind::Overcut))
        .map(|f| f.msg)
        .collect();
    assert!(bad.is_empty(), "{what}: {bad:?}");
    o
}

/// Where the tool cuts below the surface, as a list of places without repeats: `place` names the place of a point.
fn visits<T: PartialEq>(o: &Output, place: impl Fn([f64; 3]) -> T) -> Vec<T> {
    let mut v: Vec<T> = Vec::new();
    for m in o.moves.iter().filter(|m| m.cut && m.to[2] < -0.01) {
        let p = place(m.to);
        if v.last() != Some(&p) {
            v.push(p);
        }
    }
    v
}

const SIDE: fn([f64; 3]) -> bool = |p| p[0] > 90.0;

/// Two deep pockets in one operation: they were cut in turns, one depth pass at a time.
#[test]
fn a_deep_pocket_is_finished_before_the_next_one_starts() {
    for ramp in [false, true] {
        for leave in [None, Some(0.3)] {
            for helix in [false, true] {
                for clear in ["rings", "adaptive", "troch"] {
                    let what = format!("ramp {ramp}, leave {leave:?}, helix {helix}, {clear}");
                    let mut d = job("pocket", "6 mm flat", 16.0, 2.0);
                    let p = &mut d.ops[0].p;
                    (p.ramp, p.w_leave, p.helix) = (ramp, leave, helix);
                    p.adaptive = clear == "adaptive";
                    p.troch = clear == "troch";
                    rect(&mut d, 1, [10.0, 10.0], 60.0, 40.0);
                    rect(&mut d, 1, [110.0, 10.0], 60.0, 40.0);
                    circle(&mut d, 1, [140.0, 30.0], 7.0);
                    let o = run(&d, &what);
                    assert_eq!(visits(&o, SIDE).len(), 2, "{what}");
                    // each reaches its bottom
                    for side in [false, true] {
                        let low = o
                            .moves
                            .iter()
                            .filter(|m| m.cut && SIDE(m.to) == side)
                            .map(|m| m.to[2])
                            .fold(0.0, f64::min);
                        assert!((low + 16.0).abs() < 1e-6, "{what}: {low}");
                    }
                }
            }
        }
    }
}

/// The same for the kinds whose contours change with the depth, and for the tools of an inlay.
#[test]
fn the_other_kinds_finish_a_shape_too() {
    for (kind, tool, flat, most) in [
        ("pocket", "60", false, 2),
        ("outside", "60", false, 2),
        ("inside", "60", false, 2),
        ("outside", "3 mm flat", false, 2),
        ("inside", "3 mm flat", false, 2),
        ("online", "3 mm flat", false, 2),
        // two tools, each over both shapes
        ("inlay", "60", true, 4),
        ("plug", "60", true, 4),
    ] {
        let mut d = job(kind, tool, 4.0, 1.0);
        if flat {
            let t = d
                .tools
                .iter()
                .find(|t| t.name.starts_with("3 mm flat"))
                .unwrap()
                .id
                .clone();
            d.ops[0].p.tool2 = Some(t);
        }
        rect(&mut d, 1, [10.0, 10.0], 60.0, 40.0);
        rect(&mut d, 1, [110.0, 10.0], 60.0, 40.0);
        let what = format!("{kind} {tool}");
        let v = visits(&run(&d, &what), SIDE);
        assert!(v.len() <= most, "{what}: {} visits", v.len());
    }
}

/// A pocket with a neck the tool cannot pass is two places to cut: each is finished on its own.
#[test]
fn a_pocket_the_tool_cannot_cross_is_cut_as_two() {
    let mut d = job("pocket", "6 mm flat", 8.0, 2.0);
    let mut l = shapes::new_rect([10.0, 10.0], [60.0, 50.0], 0.0, OperationId::from_wire(1));
    let xy = [
        [10, 10],
        [80, 10],
        [80, 28],
        [100, 28],
        [100, 10],
        [170, 10],
        [170, 50],
        [100, 50],
        [100, 32],
        [80, 32],
        [80, 50],
        [10, 50],
    ];
    l.pts = patiocnc_core::model::Points::new(xy.iter().flatten().map(|v| v * 1000).collect());
    l.rc = None;
    d.loops.push(l);
    assert_eq!(visits(&run(&d, "neck"), SIDE).len(), 2);
}

/// Where the tool was before (one pass up in the same pocket) it goes down fast, to just above that floor.
#[test]
fn a_deeper_pass_does_not_feed_down_through_air() {
    let mut d = job("pocket", "6 mm flat", 16.0, 2.0);
    rect(&mut d, 1, [10.0, 10.0], 60.0, 40.0);
    let o = run(&d, "one pocket");
    let mut floor = 0.0_f64;
    for m in o.moves.iter().filter(|m| m.cut) {
        if m.from[2] > m.to[2] + 1e-9 {
            assert!(
                m.from[2] <= floor + 0.5 + 1e-9,
                "from {} over {floor}",
                m.from[2]
            );
        }
        if m.from[2] == m.to[2] {
            floor = floor.min(m.to[2]);
        }
    }
}

const PITCH: f64 = 55.0;

/// A grid of parts with two holes each, drawn in an order that says nothing; the outline of each before its holes.
fn grid(kind: &str, nx: usize, ny: usize) -> ProjectData {
    let mut d = job(kind, "3 mm flat", 20.0, 10.0);
    for i in 0..nx * ny {
        let i = (i * 7919) % (nx * ny);
        let (x, y) = (
            (i % nx) as f64 * PITCH + 10.0,
            (i / nx) as f64 * PITCH + 10.0,
        );
        rect(&mut d, 1, [x, y], 40.0, 40.0);
        circle(&mut d, 1, [x + 12.0, y + 20.0], 4.0);
        circle(&mut d, 1, [x + 28.0, y + 20.0], 4.0);
    }
    d
}

#[test]
fn a_grid_of_parts_is_cut_part_by_part_from_the_top() {
    // the last has more than 600 contours, which were cut by size, all over the sheet
    for (kind, nx, ny, leave) in [
        ("outside", 4, 4, None),
        ("outside", 6, 5, Some(0.3)),
        ("online", 5, 4, None),
        ("outside", 18, 14, None),
    ] {
        let what = format!("{kind} {nx}x{ny} {leave:?}");
        let mut d = grid(kind, nx, ny);
        d.ops[0].p.w_leave = leave;
        let o = run(&d, &what);
        let cell = |p: [f64; 3]| {
            (
                ((p[0] - 2.0) / PITCH) as usize,
                ((p[1] - 2.0) / PITCH) as usize,
            )
        };
        let v = visits(&o, cell);
        assert_eq!(v.len(), nx * ny, "{what}: each part once");
        assert!(
            v.windows(2).all(|w| w[1].1 <= w[0].1),
            "{what}: from the top {v:?}"
        );
        assert!(
            v.windows(2)
                .all(|w| w[0].0.abs_diff(w[1].0) + w[0].1.abs_diff(w[1].1) == 1),
            "{what}: to a neighbour {v:?}"
        );
        // in each part nothing is cut in a hole once the outline has been started
        let in_hole = |p: [f64; 3]| {
            let (c, r) = cell(p);
            let (x, y) = (
                p[0] - c as f64 * PITCH - 10.0,
                p[1] - r as f64 * PITCH - 10.0,
            );
            (x - 12.0).hypot(y - 20.0) < 5.0 || (x - 28.0).hypot(y - 20.0) < 5.0
        };
        let steps = visits(&o, |p| (cell(p), in_hole(p)));
        assert_eq!(steps.len(), 2 * nx * ny, "{what}: holes, then the outline");
        assert!(steps.chunks(2).all(|s| s[0].1 && !s[1].1), "{what}");
    }
}

/// A hole too narrow for the stock the depth passes leave has only its finishing pass: that too goes before the outline that lets
/// the part come loose. An inner part whose slot opens into a wider one goes after the passes that open it, with the same piece.
#[test]
fn a_hole_with_only_a_finishing_pass_is_cut_before_its_part_comes_loose() {
    let mut d = job("outside", "3 mm flat", 20.0, 10.0);
    d.ops[0].p.w_leave = Some(0.3);
    for x in [10.0, 80.0] {
        rect(&mut d, 1, [x, 10.0], 40.0, 40.0);
        circle(&mut d, 1, [x + 12.0, 30.0], 1.7); // 2.8 mm between the walls less the stock to leave: no depth passes
        circle(&mut d, 1, [x + 28.0, 30.0], 5.0);
    }
    let o = run(&d, "narrow holes");
    let v = visits(&o, |p| {
        let (side, x) = (p[0] > 65.0, (p[0] - 10.0) % 70.0);
        let hole = |cx: f64, r: f64| (x - cx).hypot(p[1] - 30.0) < r;
        (side, hole(12.0, 2.0) || hole(28.0, 5.0))
    });
    assert_eq!(v.len(), 4, "each part once, its holes first: {v:?}");
    assert!(v[0].1 && !v[1].1 && v[2].1 && !v[3].1, "{v:?}");
}

#[test]
fn a_slot_round_an_inner_part_is_opened_pass_by_pass() {
    let mut d = job("outside", "3 mm flat", 20.0, 10.0);
    d.ops[0].p.w_leave = Some(0.3);
    rect(&mut d, 1, [10.0, 10.0], 120.0, 80.0); // the frame
    rect(&mut d, 1, [30.0, 30.0], 80.0, 40.0); // its opening
    rect(&mut d, 1, [33.3, 33.3], 50.0, 33.4); // a part in it: 3.3 mm from the opening on three sides, wide open on the fourth
    let o = run(&d, "inner part");
    let frame = |p: [f64; 3]| p[0] < 10.0 || p[0] > 130.0 || p[1] < 10.0 || p[1] > 90.0;
    assert_eq!(visits(&o, frame), [false, true], "the frame's outline last");
    // the slot on the long left side is too narrow to leave stock on its walls: it is opened pass by pass, never in one go
    let pass = 10.0;
    let mut depth = 0.0;
    for m in &o.moves {
        let mid = |k: usize| (m.from[k] + m.to[k]) / 2.0;
        if m.cut && (30.0..33.3).contains(&mid(0)) && (45.0..55.0).contains(&mid(1)) {
            assert!(m.to[2] >= depth - pass - 1e-6, "{:?} under {depth}", m.to);
            depth = m.to[2].min(depth);
        }
    }
    assert!(depth < -19.99, "the slot is cut through: {depth}");
}

/// Lines side by side are cut to and fro, not each from the end it was drawn from.
#[test]
fn open_lines_are_cut_to_and_fro() {
    let mut d = job("online", "3 mm flat", 2.0, 2.0);
    for i in 0..10 {
        let mut l = shapes::new_rect([0.0, 0.0], [1.0, 1.0], 0.0, OperationId::from_wire(1));
        let y = 10_000 + i * 10_000;
        l.pts = patiocnc_core::model::Points::new(vec![10_000, y, 110_000, y]);
        l.c = 0;
        l.rc = None;
        d.loops.push(l);
    }
    let o = run(&d, "lines");
    let travel: f64 = o
        .moves
        .iter()
        .filter(|m| !m.cut)
        .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
        .sum();
    assert!(travel < 250.0, "{travel:.0} mm of travel between ten lines");
}

/// Across operations the order is the user's: a later one that cuts in a part already cut loose is pointed out.
#[test]
fn cutting_in_a_part_that_is_already_loose_is_pointed_out() {
    let project = |outline_first: bool, tabs: bool| {
        let kinds = if outline_first {
            ["outside", "inside"]
        } else {
            ["inside", "outside"]
        };
        let mut d = job(kinds[0], "3 mm flat", 20.0, 10.0);
        add_op(&mut d, kinds[1], "3 mm flat", 20.0, 10.0);
        let (out, ins) = if outline_first { (1, 2) } else { (2, 1) };
        rect(&mut d, out, [10.0, 10.0], 60.0, 40.0);
        circle(&mut d, ins, [40.0, 30.0], 8.0);
        d.ops[out as usize - 1].p.tabs = tabs;
        let o = generate(&d, Units::Metric).unwrap();
        checks::run(&d, &o)
            .into_iter()
            .filter(|f| f.kind == Kind::LooseOrder)
            .map(|f| f.op)
            .collect::<Vec<_>>()
    };
    assert_eq!(project(true, false), vec![Some(1)]);
    assert_eq!(project(true, true), vec![]);
    assert_eq!(project(false, false), vec![]);
}
