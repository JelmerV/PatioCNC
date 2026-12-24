//! What the toolpath hunt found and was fixed: each test cuts the smallest job that went wrong, on a height map of its own.
use patiocnc_core::checks::{self, Kind};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Hatch, Machine, Operation, Relief, TabPt, Tool};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::Dialect;
use patiocnc_core::role::ToolRole;
use patiocnc_core::split::{generate_files, Split};
use patiocnc_core::toolpath::{Move, NoteCode};
use patiocnc_core::{generate, shapes, Output, ProjectData, Units};
use std::collections::HashMap;

/// A stock with one operation of `kind` on what `draw` adds, cut with the first starter tool `tool` of `dia` mm.
pub fn job(
    kind: OpKind,
    stock: [f64; 3],
    tool: Tool,
    depth: f64,
    rects: &[[f64; 4]],
) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.stock.zm = "top".into(); // the depths below are read from the program as Z
    [d.stock.w, d.stock.h, d.stock.t] = stock;
    post(&mut d, Dialect::Grbl);
    d.tools = vec![];
    d.ops.clear();
    d.loops.clear();
    for r in rects {
        d.loops.push(shapes::new_rect(
            [r[0], r[1]],
            [r[2], r[3]],
            0.0,
            OperationId::from_wire(1),
        ));
    }
    add(&mut d, 1, kind, tool, depth);
    d
}

pub fn add(d: &mut ProjectData, id: i64, kind: OpKind, tool: Tool, depth: f64) {
    let mut p = shapes::default_op_params(&tool.id);
    p.kind = kind;
    p.depth = depth;
    p.d_man = true;
    p.through = false;
    p.tabs = false;
    if d.tools.iter().all(|t| t.id != tool.id) {
        d.tools.push(tool);
    }
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(id).unwrap(),
        p,
    });
    d.oid = id;
    d.act = OperationId::from_wire(id);
}

pub fn mill(shape: &str, dia: f64, pd: f64, flute: f64) -> Tool {
    let mut t = shapes::blank_project().data.tools[0].clone();
    t.id = format!("{shape}{dia}");
    t.name = format!("{dia} {shape}");
    t.shape = shape.into();
    (t.dia, t.pd, t.flute, t.so) = (dia, pd, flute, 40.0);
    (t.feed, t.plunge, t.rpm) = (1500.0, 500.0, 18000.0);
    t
}

/// The wood: heights on a grid, 0 = the top of the stock.
struct Wood {
    cell: f64,
    nx: usize,
    top: Vec<f64>,
}

impl Wood {
    const EDGE: f64 = 10.0;
    fn new(d: &ProjectData) -> Self {
        let cell = 0.2;
        let side = |v: f64| ((v + 2.0 * Self::EDGE) / cell).ceil() as usize + 1;
        let (nx, ny) = (side(d.stock.w), side(d.stock.h));
        Wood {
            cell,
            nx,
            top: vec![0.0; nx * ny],
        }
    }
    fn at(&self, x: f64, y: f64) -> f64 {
        let c = |v: f64| ((v + Self::EDGE) / self.cell).round() as usize;
        self.top[c(y) * self.nx + c(x)]
    }
    /// Cuts every move of `o`; for each the deepest it takes away along the middle of its track (60 % of the tool's width).
    fn cut(&mut self, d: &ProjectData, o: &Output) -> Vec<f64> {
        let mut bites = vec![];
        for m in &o.moves {
            let p = &d.ops[m.op].p;
            let id = match m.role {
                ToolRole::Second => p.tool2.as_ref().unwrap_or(&p.tool),
                _ => &p.tool,
            };
            let t = d.tools.iter().find(|t| t.id == *id).unwrap();
            let r = t.dia / 2.0;
            let rise = |e: f64| {
                if t.shape == "ball" {
                    r - (r * r - e * e).max(0.0).sqrt()
                } else {
                    0.0
                }
            };
            let len = (0..3)
                .map(|k| (m.to[k] - m.from[k]).powi(2))
                .sum::<f64>()
                .sqrt();
            let n = (len / 0.2).ceil().max(1.0) as usize;
            // cell: its height before the move, and whether the middle of the tool goes over it
            let mut track: HashMap<usize, (f64, bool)> = HashMap::new();
            for i in 0..=n {
                let u = i as f64 / n as f64;
                let q = [0, 1, 2].map(|k| m.from[k] + u * (m.to[k] - m.from[k]));
                if q[2] >= 0.0 {
                    continue;
                }
                let lo = |v: f64| ((v - r + Self::EDGE) / self.cell).ceil().max(0.0) as usize;
                let hi = |v: f64| ((v + r + Self::EDGE) / self.cell).floor() as usize;
                for y in lo(q[1])..=hi(q[1]) {
                    for x in lo(q[0])..=hi(q[0]) {
                        let at = |v: usize| v as f64 * self.cell - Self::EDGE;
                        let e = (at(x) - q[0]).hypot(at(y) - q[1]);
                        let k = y * self.nx + x;
                        if e > r || k >= self.top.len() {
                            continue;
                        }
                        let was = track.entry(k).or_insert((self.top[k], false));
                        was.1 |= e <= 0.6 * r;
                        self.top[k] = self.top[k].min(q[2] + rise(e));
                    }
                }
            }
            let bite = track
                .iter()
                .filter(|(_, was)| was.1)
                .map(|(k, was)| was.0 - self.top[*k])
                .fold(0.0, f64::max);
            bites.push(bite);
        }
        bites
    }
}

/// The deepest any move of `d`'s program takes at once in front of the middle of the tool.
fn deepest(d: &ProjectData) -> f64 {
    let o = generate(d, Units::Metric).unwrap();
    Wood::new(d).cut(d, &o).into_iter().fold(0.0, f64::max)
}

pub fn post(d: &mut ProjectData, post: Dialect) {
    d.machine = Some(Machine {
        post: Some(post.post_ref()),
        safe: Some(5.0),
        ..Machine::default()
    });
    d.job.safe = 5.0;
}

/// The moves of the program after each stop, up to the first that cuts: the words of each line.
fn after_stops(o: &Output) -> Vec<Vec<String>> {
    let l = &o.lines;
    (0..l.len())
        .filter(|&i| l[i].starts_with("M0"))
        .map(|i| {
            l[i + 1..]
                .iter()
                .filter(|l| l.starts_with("G0") || l.starts_with("G1"))
                .take(3)
                .cloned()
                .collect()
        })
        .collect()
}

/// After a stop the operator may have put the tool anywhere, standing on the wood included: up first, then across on both axes.
#[test]
fn after_a_stop_the_tool_goes_up_and_then_gives_both_x_and_y() {
    // the same hole with two drills, and a pause between two cuts that begin at the same place
    let hole = [18.0, 18.0, 22.0, 22.0];
    let mut two = job(
        OpKind::Drill,
        [60.0, 60.0, 12.0],
        mill("flat", 3.0, 3.0, 0.0),
        3.0,
        &[hole],
    );
    add(&mut two, 2, OpKind::Drill, mill("flat", 4.0, 4.0, 0.0), 6.0);
    let mut paused = two.clone();
    paused.ops[1].p.tool = paused.ops[0].p.tool.clone();
    paused.ops[0].p.pause = Some("Blow the chips away".into());
    for d in [&mut two, &mut paused] {
        d.loops.push(shapes::new_rect(
            [18.0, 18.0],
            [22.0, 22.0],
            0.0,
            OperationId::from_wire(2),
        ));
        let o = generate(d, Units::Metric).unwrap();
        let stops = after_stops(&o);
        assert_eq!(stops.len(), 1, "{}", o.gcode());
        for s in stops {
            assert_eq!(s[0], "G0 Z5", "up before anything else: {s:?}");
            assert_eq!(s[1], "G0 X20 Y20", "then to the place, on both axes: {s:?}");
        }
    }
}

/// A finishing pass cuts a thin layer. In a slot only it fits in there is no such layer: the slot is cut in the depth passes.
#[test]
fn a_finishing_pass_never_enters_a_slot_the_depth_passes_left_shut() {
    // a pocket the 6 mm tool has room in, and a slot it only just fits: with 0.2 mm left on the walls nothing goes in there
    let shapes = [[10.0, 10.0, 50.0, 50.0], [60.0, 10.0, 66.35, 50.0]];
    for kind in [OpKind::Inside, OpKind::Pocket] {
        let mut d = job(
            kind,
            [80.0, 60.0, 18.0],
            mill("flat", 6.0, 3.0, 22.0),
            18.0,
            &shapes,
        );
        d.ops[0].p.w_leave = Some(0.2);
        let o = generate(&d, Units::Metric).unwrap();
        let mut wood = Wood::new(&d);
        let bites = wood.cut(&d, &o);
        let worst = bites.into_iter().fold(0.0, f64::max);
        assert!(worst < 3.01, "{kind:?}: {worst} mm at once");
        assert!(wood.at(63.2, 30.0) < -17.99, "the slot is cut");
        assert!(
            o.gcode().contains("finishing pass"),
            "the square keeps its own"
        );
        assert!(o.notes.iter().any(|n| n.code == NoteCode::WallLeaveNoRoom));
        assert!(o.notes.iter().any(|n| n.code == NoteCode::WallFinishPass));
    }
}

/// The neck of a shape that is wide elsewhere is as shut as a slot of its own.
#[test]
fn a_finishing_pass_never_enters_a_neck_the_depth_passes_left_shut() {
    let mut d = job(
        OpKind::Inside,
        [100.0, 60.0, 12.0],
        mill("flat", 6.0, 3.0, 22.0),
        12.0,
        &[],
    );
    let pts = [
        [10.0, 10.0],
        [40.0, 10.0],
        [40.0, 26.8],
        [60.0, 26.8],
        [60.0, 10.0],
        [90.0, 10.0],
        [90.0, 50.0],
        [60.0, 50.0],
        [60.0, 33.2],
        [40.0, 33.2],
        [40.0, 50.0],
        [10.0, 50.0],
    ];
    d.loops
        .push(shapes::new_poly(&pts, true, OperationId::from_wire(1)).unwrap());
    d.ops[0].p.w_leave = Some(0.3);
    let worst = deepest(&d);
    assert!(worst < 3.01, "{worst} mm at once");
}

/// A round hole hardly wider than the cutter is as shut, however little room the cutter's axis has in it.
#[test]
fn a_finishing_pass_never_opens_a_hole_that_just_fits() {
    let mut d = job(
        OpKind::Inside,
        [80.0, 60.0, 18.0],
        mill("flat", 6.0, 3.0, 22.0),
        18.0,
        &[[30.0, 10.0, 70.0, 50.0]],
    );
    let hole: Vec<[f64; 2]> = (0..90)
        .map(|k| (k as f64 * 4.0).to_radians())
        .map(|a| [15.0 + 3.025 * a.cos(), 30.0 + 3.025 * a.sin()])
        .collect();
    d.loops
        .push(shapes::new_poly(&hole, true, OperationId::from_wire(1)).unwrap());
    d.ops[0].p.w_leave = Some(0.2);
    let worst = deepest(&d);
    assert!(worst < 3.01, "{worst} mm at once");
}

/// A part with a narrow place, cut to size in the depth passes, keeps its tabs beside a part that has a finishing pass.
#[test]
fn a_part_with_a_narrow_place_keeps_its_tabs() {
    let notched = [
        [10.0, 10.0],
        [36.9, 10.0],
        [36.9, 30.0],
        [43.1, 30.0],
        [43.1, 10.0],
        [70.0, 10.0],
        [70.0, 50.0],
        [10.0, 50.0],
    ];
    for (kind, dir) in [
        (OpKind::Outside, "climb"),
        (OpKind::Outside, "conv"),
        (OpKind::Inside, "climb"),
        (OpKind::Inside, "conv"),
    ] {
        let mut d = job(
            kind,
            [170.0, 60.0, 12.0],
            mill("flat", 6.0, 3.0, 22.0),
            12.0,
            &[[90.0, 10.0, 150.0, 50.0]],
        );
        let mut first = notched.to_vec();
        if kind == OpKind::Inside {
            // two openings and a neck between them
            first = vec![
                [10.0, 10.0],
                [35.0, 10.0],
                [35.0, 26.9],
                [45.0, 26.9],
                [45.0, 10.0],
                [70.0, 10.0],
                [70.0, 50.0],
                [45.0, 50.0],
                [45.0, 33.1],
                [35.0, 33.1],
                [35.0, 50.0],
                [10.0, 50.0],
            ];
        }
        d.loops
            .push(shapes::new_poly(&first, true, OperationId::from_wire(1)).unwrap());
        let p = &mut d.ops[0].p;
        (p.tabs, p.w_leave, p.dir) = (true, Some(0.3), dir.into());
        (p.tab_n, p.tab_w, p.tab_h) = (Some(4.0), Some(5.0), Some(2.0));
        let o = generate(&d, Units::Metric).unwrap();
        assert!(o.notes.iter().any(|n| n.code == NoteCode::WallLeaveNoRoom));
        let mut wood = Wood::new(&d);
        wood.cut(&d, &o);
        let on = |left: bool| {
            (o.tab_marks.iter())
                .filter(|t| (t.mid[0] < 80.0) == left)
                .collect::<Vec<_>>()
        };
        for tabs in [on(true), on(false)] {
            assert_eq!(tabs.len(), 4, "{kind:?} {dir}");
            for t in tabs {
                let z = wood.at(t.mid[0], t.mid[1]);
                assert!(
                    z > -10.01,
                    "{kind:?} {dir}: the tab at {:?} is cut to {z}",
                    t.mid
                );
            }
        }
    }
}

/// One hole that is too narrow for stock on its walls takes no finishing pass from the outline round it.
#[test]
fn a_narrow_hole_leaves_the_finishing_pass_of_the_outline() {
    let mut d = job(
        OpKind::Outside,
        [130.0, 110.0, 12.0],
        mill("flat", 6.0, 3.0, 22.0),
        12.0,
        &[[10.0, 10.0, 120.0, 95.0], [60.0, 50.0, 66.6, 70.0]],
    );
    d.ops[0].p.w_leave = Some(0.5);
    let o = generate(&d, Units::Metric).unwrap();
    // the tool's centre runs 3.5 mm off the outline in the depth passes and 3 mm off it in the finishing pass
    let runs = |x: f64| {
        o.moves
            .iter()
            .any(|m| m.from[0] == x && m.to[0] == x && m.to[2] < 0.0)
    };
    assert!(runs(6.5) && runs(7.0));
    let worst = deepest(&d);
    assert!(worst < 3.01, "{worst} mm at once");
}

/// A hole that has a finishing pass where the outline round it has none: its way in stays in the hole.
#[test]
fn the_way_in_of_a_finishing_pass_stays_in_its_own_hole() {
    for (lead, helix) in [(Some(4.0), false), (None, true)] {
        // a plate with a slot in its edge that is too narrow for stock on its walls
        let plate = [
            [20.0, 15.0],
            [40.0, 15.0],
            [40.0, 45.0],
            [46.4, 45.0],
            [46.4, 15.0],
            [130.0, 15.0],
            [130.0, 100.0],
            [20.0, 100.0],
        ];
        let round: Vec<[f64; 2]> = (0..90)
            .map(|k| (k as f64 * 4.0).to_radians())
            .map(|a| [95.0 + 12.0 * a.cos(), 50.0 + 12.0 * a.sin()])
            .collect();
        let mut d = job(
            OpKind::Outside,
            [150.0, 115.0, 12.0],
            mill("flat", 6.0, 2.0, 0.0),
            12.0,
            &[],
        );
        for shape in [&plate[..], &round] {
            d.loops
                .push(shapes::new_poly(shape, true, OperationId::from_wire(1)).unwrap());
        }
        let p = &mut d.ops[0].p;
        (p.ramp, p.w_leave, p.lead, p.helix) = (true, Some(0.5), lead, helix);
        let o = generate(&d, Units::Metric).unwrap();
        assert!(o.notes.iter().any(|n| n.code == NoteCode::WallFinishPass));
        let mut wood = Wood::new(&d);
        wood.cut(&d, &o);
        for x in 80..=110 {
            for y in 35..=65 {
                let (x, y) = (x as f64, y as f64);
                assert!(
                    (x - 95.0).hypot(y - 50.0) < 12.3 || wood.at(x, y) == 0.0,
                    "lead {lead:?}, helix {helix}: cut into the plate at {x}, {y}"
                );
            }
        }
    }
}

/// Where the cut that comes back beside it would take the tab away, it stays in the corner.
#[test]
fn a_tab_never_moves_into_a_slot_or_a_shared_gap() {
    // one tab for a part with a slot too narrow for a tab in it; two for parts with less than two cutters between them
    let slot = vec![
        [20.0, 20.0],
        [70.0, 20.0],
        [70.0, 60.0],
        [51.0, 60.0],
        [51.0, 35.0],
        [40.0, 35.0],
        [40.0, 60.0],
        [20.0, 60.0],
    ];
    let rect =
        |x: f64, y: f64, w: f64, h: f64| vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let pair = vec![
        rect(20.0, 20.0, 27.587, 26.43),
        rect(53.287, 20.0, 35.461, 47.415),
    ];
    for (dia, tabs, wide, parts) in [(6.0, 1.0, 3.0, vec![slot]), (3.0, 2.0, 8.0, pair)] {
        let mut d = job(
            OpKind::Outside,
            [110.0, 90.0, 6.0],
            mill("flat", dia, 3.0, 0.0),
            6.0,
            &[],
        );
        for p in &parts {
            d.loops
                .push(shapes::new_poly(p, true, OperationId::from_wire(1)).unwrap());
        }
        let p = &mut d.ops[0].p;
        (p.ramp, p.tabs) = (true, true);
        (p.tab_n, p.tab_w, p.tab_h) = (Some(tabs), Some(wide), Some(2.0));
        let o = generate(&d, Units::Metric).unwrap();
        let mut wood = Wood::new(&d);
        wood.cut(&d, &o);
        assert_eq!(o.tab_marks.len(), parts.len() * tabs as usize);
        for t in &o.tab_marks {
            // a bridge from the part through the tab to solid wood behind the cut, in some direction
            let bridge = (0..36).any(|k| {
                let (y, x) = (k as f64 * 10.0).to_radians().sin_cos();
                (-9..=12).all(|i| {
                    let out = 0.05 * i as f64 * dia;
                    wood.at(t.mid[0] + out * x, t.mid[1] + out * y) > -4.01
                })
            });
            assert!(bridge, "{dia} mm: the tab at {:?} holds nothing", t.mid);
        }
    }
}

/// A pass that ramped down leaves its floor sloping; the pass under it, which lifts over the tabs, would cut both at once.
#[test]
fn the_first_pass_with_tabs_after_a_ramp_takes_no_more_than_the_pass_depth() {
    let mut d = job(
        OpKind::Outside,
        [80.0, 60.0, 6.0],
        mill("flat", 6.0, 3.0, 0.0),
        6.0,
        &[[10.0, 10.0, 70.0, 50.0]],
    );
    let p = &mut d.ops[0].p;
    (p.ramp, p.tabs) = (true, true);
    let worst = deepest(&d);
    assert!(worst < 3.01, "{worst} mm at once");
}

/// Tabs asked for in the corners of an opening go beside them, where their whole width stands.
#[test]
fn a_tab_that_would_fall_in_a_corner_moves_beside_it() {
    let mut d = job(
        OpKind::Inside,
        [100.0, 100.0, 6.0],
        mill("flat", 6.0, 3.0, 0.0),
        6.0,
        &[[10.0, 10.0, 90.0, 90.0]],
    );
    let p = &mut d.ops[0].p;
    (p.tabs, p.tab_n, p.tab_w, p.tab_h) = (true, Some(2.0), Some(5.0), Some(2.0));
    let o = generate(&d, Units::Metric).unwrap();
    // what stands between the cutter's last place before a tab and its first after it
    let mut widths = vec![];
    let mut up = None;
    for m in &o.moves {
        let low = |p: [f64; 3]| p[2] < -5.9;
        if m.cut && low(m.from) && !low(m.to) {
            up = Some(m.from);
        } else if let (true, Some(a)) = (low(m.to), up) {
            widths.push((m.to[0] - a[0]).hypot(m.to[1] - a[1]) - 6.0);
            up = None;
        }
    }
    assert_eq!(widths.len(), 2, "{widths:?}");
    assert!(widths.iter().all(|w| *w > 4.5), "{widths:?}");
}

/// It does not move to where the cut round the next part runs, which would take it away.
#[test]
fn a_tab_never_moves_into_the_cut_round_the_next_part() {
    let slats = [[12.0, 12.0, 13.2, 46.0], [20.2, 12.0, 21.4, 46.0]];
    let mut d = job(
        OpKind::Outside,
        [70.0, 60.0, 12.0],
        mill("flat", 6.0, 3.0, 0.0),
        12.0,
        &slats,
    );
    let p = &mut d.ops[0].p;
    (p.tabs, p.tab_n, p.tab_w, p.tab_h) = (true, Some(1.0), Some(5.0), Some(2.0));
    let o = generate(&d, Units::Metric).unwrap();
    let mut wood = Wood::new(&d);
    wood.cut(&d, &o);
    assert_eq!(o.tab_marks.len(), 2);
    for t in &o.tab_marks {
        let z = wood.at(t.mid[0], t.mid[1]);
        assert!(z > -10.01, "the tab at {:?} is cut to {z}", t.mid);
    }
}

/// Trochoidal loops are for a slot as wide as the tool: the way down may not be a ramp along it.
#[test]
fn trochoidal_clearing_goes_down_round_its_first_loop() {
    let slot = [10.0, 10.0, 60.0, 15.0];
    let mut d = job(
        OpKind::Pocket,
        [80.0, 30.0, 12.0],
        mill("flat", 3.0, 3.0, 0.0),
        9.0,
        &[slot],
    );
    d.tools[0].flute = 12.0;
    let p = &mut d.ops[0].p;
    (p.troch, p.ramp, p.pass_depth) = (true, true, Some(9.0));
    let o = generate(&d, Units::Metric).unwrap();
    // of every move sideways: how much of the width in front of the tool stands higher than a third of the depth
    let mut wood = Wood::new(&d);
    let mut far = 0.0f64;
    for m in &o.moves {
        let one = Output {
            moves: vec![m.clone()],
            ..o.clone()
        };
        let ahead = m.to[0] - m.from[0];
        let bite = wood.cut(&d, &one)[0];
        if m.cut && ahead.abs() > 4.0 {
            far = far.max(bite);
        }
    }
    assert!(far < 3.0, "{far} mm deep along the slot at once");
    assert!(wood.at(35.0, 12.4) < -8.99, "the slot is cleared");
}

/// With a stepover of more than half the tool the rings of a pocket do not meet everywhere: in the middle, where no further ring fits,
/// and in the corners.
#[test]
fn a_wide_stepover_leaves_nothing_standing_between_the_rings() {
    // the pocket's height, the stepover, loops or not, and what the depth passes leave on the walls
    for (high, stepover, troch, leave) in [
        (41.0, 60.0, false, None),
        (41.0, 80.0, false, None),
        (41.0, 95.0, false, None),
        (41.0, 60.0, true, None),
        (41.0, 95.0, true, None),
        (39.0, 80.0, false, Some(1.0)),
        (41.0, 80.0, false, Some(2.0)),
        (37.0, 80.0, false, Some(0.5)),
    ] {
        let mut d = job(
            OpKind::Pocket,
            [90.0, 61.0, 12.0],
            mill("flat", 10.0, 3.0, 0.0),
            2.0,
            &[[10.0, 10.0, 80.0, 10.0 + high]],
        );
        d.tools[0].so = stepover;
        d.ops[0].p.troch = troch;
        d.ops[0].p.w_leave = leave;
        let o = generate(&d, Units::Metric).unwrap();
        let mut wood = Wood::new(&d);
        wood.cut(&d, &o);
        // away from the corners, which are as round as the tool
        for x in (0..=700).map(|k| 10.2 + k as f64 * 0.0994) {
            for y in (0..=400).map(|k| 10.2 + k as f64 * (high - 0.4) / 400.0) {
                let (cx, cy) = (x.clamp(15.0, 75.0), y.clamp(15.0, 5.0 + high));
                assert!(
                    (x - cx).hypot(y - cy) > 4.8 || wood.at(x, y) < -1.99,
                    "{stepover} %, {leave:?} on the walls: {x:.1}, {y:.1} stands"
                );
            }
        }
    }
}

/// The fill of a shape stays when a neighbour shares one of its edges, which is drawn once.
#[test]
fn shapes_that_share_an_edge_are_filled_all_the_same() {
    let boxes = [[10.0, 10.0, 20.0, 20.0], [20.0, 10.0, 30.0, 20.0]];
    let fill = |rects: &[[f64; 4]]| {
        let mut d = job(
            OpKind::Draw,
            [60.0, 40.0, 3.0],
            mill("pen", 0.5, 1.0, 0.0),
            0.2,
            rects,
        );
        d.ops[0].p.hatch = Some(Hatch {
            angle: 45.0,
            gap: Some(1.0),
            cross: false,
            outline: true,
        });
        let o = generate(&d, Units::Metric).unwrap();
        o.moves
            .iter()
            .filter(|m| m.cut)
            .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
            .sum::<f64>()
    };
    let (one, both) = (fill(&boxes[..1]), fill(&boxes));
    assert!(both > 1.7 * one, "{one} mm for one box, {both} mm for two");
}

/// With one file per operation, a pocket that ends with its *Corners* tool leaves that one in the spindle.
#[test]
fn the_next_file_asks_for_the_tool_that_is_not_in_the_spindle() {
    let main = mill("flat", 6.0, 3.0, 0.0);
    let mut d = job(
        OpKind::Pocket,
        [100.0, 60.0, 12.0],
        main.clone(),
        3.0,
        &[[10.0, 10.0, 40.0, 40.0]],
    );
    let small = mill("flat", 2.0, 1.0, 0.0);
    d.ops[0].p.rest = Some(small.id.clone());
    d.tools.push(small);
    add(&mut d, 2, OpKind::Outside, main, 3.0);
    d.loops.push(shapes::new_rect(
        [60.0, 10.0],
        [80.0, 40.0],
        0.0,
        OperationId::from_wire(2),
    ));
    let files = generate_files(&d, Units::Metric, Split::PerOperation).unwrap();
    let before = files[1]
        .out
        .lines
        .iter()
        .find(|l| l.contains("Before you start"))
        .unwrap();
    assert!(before.contains("change to 6"), "{before}");
}

/// Where the operator runs the spindle, a change from a cutter to a pen asks them to stop it.
#[test]
fn a_change_to_a_pen_asks_to_stop_a_spindle_run_by_hand() {
    let mut d = job(
        OpKind::Pocket,
        [60.0, 60.0, 12.0],
        mill("flat", 6.0, 3.0, 0.0),
        3.0,
        &[[10.0, 10.0, 30.0, 30.0]],
    );
    post(&mut d, Dialect::Marlin);
    add(&mut d, 2, OpKind::Draw, mill("pen", 0.5, 1.0, 0.0), 0.1);
    d.loops.push(shapes::new_rect(
        [35.0, 35.0],
        [50.0, 50.0],
        0.0,
        OperationId::from_wire(2),
    ));
    let o = generate(&d, Units::Metric).unwrap();
    let change = o.lines.iter().find(|l| l.contains("to the pen")).unwrap();
    assert!(change.contains("Stop the spindle"), "{change}");
    // and the summary at the top counts it as the tool change it is
    let rows = patiocnc_core::summary::describe(&d, &o, Units::Metric, false);
    assert!(
        rows.iter()
            .any(|r| r.text.contains("pauses 1 time for you to change the tool")),
        "{:?}",
        rows.iter().map(|r| &r.text).collect::<Vec<_>>()
    );
}

fn cut_loose(d: &ProjectData) -> bool {
    let o = generate(d, Units::Metric).unwrap();
    checks::run(d, &o).iter().any(|c| c.kind == Kind::CutLoose)
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (0..3).fold(0u32, |n, k| n << 8 | u32::from(*c.get(k).unwrap_or(&0)));
        for k in 0..4 {
            out.push(if k > c.len() {
                '='
            } else {
                char::from(A[(n >> (18 - 6 * k) & 63) as usize])
            });
        }
    }
    out
}

/// The finishing lines of a relief run past the roughing's outermost lines, and into channels its cutter does not fit.
#[test]
fn a_relief_is_finished_in_steps_where_the_roughing_did_not_go() {
    let mut d = shapes::blank_project().data;
    d.stock.zm = "top".into(); // the depths below are read from the program as Z
    (d.stock.w, d.stock.h, d.stock.t) = (70.0, 70.0, 18.0);
    // a block with a channel 5 mm wide across it, on 0.5 mm cells
    let n = 80usize;
    let low = |j: usize| !(6..74).contains(&j) || (35..45).contains(&j);
    let hm: Vec<u8> = (0..n * n)
        .flat_map(|k| if low(k / n) { [0, 0] } else { [255, 255] })
        .collect();
    d.relief = Some(Relief {
        name: "channel".into(),
        nx: n,
        ny: n,
        res: 0.5,
        zmax: 8.0,
        x: 15.0,
        y: 15.0,
        scale: 1.0,
        edge: false,
        hm: base64(&hm).into(),
    });
    d.ops.clear();
    d.tools.clear();
    d.tools.push(mill("flat", 6.0, 2.0, 0.0));
    add(&mut d, 1, OpKind::Relief, mill("ball", 3.0, 1.0, 0.0), 8.0);
    let flat = d.tools[0].id.clone();
    let p = &mut d.ops[0].p;
    (p.tool2, p.d_man) = (Some(flat), false);
    // a layer of the roughing and what it leaves is the most a line may meet
    let worst = deepest(&d);
    assert!(worst < 2.0 + 0.3 + 0.3, "{worst} mm at once");
    // where the roughing has not been it is the pass depth of the ball, however thick the layers are
    d.tools[0].pd = 8.0;
    let o = generate(&d, Units::Metric).unwrap();
    let bites = Wood::new(&d).cut(&d, &o);
    let deep: f64 = (o.moves.iter().zip(bites))
        .filter(|(m, b)| m.role == ToolRole::Main && *b > 1.0 + 0.3)
        .map(|(m, _)| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
        .sum();
    // here and there the edge of the middle lies on the edge of what the roughing cut
    assert!(deep < 60.0, "{deep} mm of finishing takes too much at once");
    // steps without end are refused, not left out
    d.tools[1].pd = 0.001;
    let e = generate(&d, Units::Metric).unwrap_err().to_string();
    assert!(e.contains("8000 passes"), "{e}");
}

/// The side of a slope that the ball has already cut gives no steps to the lines beside it.
#[test]
fn a_relief_with_steep_sides_is_not_stepped_through_air() {
    let mut d = shapes::blank_project().data;
    d.stock.zm = "top".into(); // the depths below are read from the program as Z
    (d.stock.w, d.stock.h, d.stock.t) = (70.0, 70.0, 18.0);
    // a block with sides of 75 degrees, on 0.2 mm cells
    let n = 200usize;
    let top = |i: usize, j: usize| {
        let edge = [i, j, n - 1 - i, n - 1 - j].into_iter().min().unwrap();
        (edge as f64 * 0.2 * 75f64.to_radians().tan() / 12.0).min(1.0)
    };
    let hm: Vec<u8> = (0..n * n)
        .flat_map(|k| ((top(k % n, k / n) * 65535.0) as u16).to_le_bytes())
        .collect();
    d.relief = Some(Relief {
        name: "block".into(),
        nx: n,
        ny: n,
        res: 0.2,
        zmax: 12.0,
        x: 15.0,
        y: 15.0,
        scale: 1.0,
        edge: false,
        hm: base64(&hm).into(),
    });
    d.ops.clear();
    d.tools.clear();
    d.tools.push(mill("flat", 6.0, 1.0, 0.0));
    let mut ball = mill("ball", 3.0, 1.0, 0.0);
    ball.so = 15.0;
    add(&mut d, 1, OpKind::Relief, ball, 12.0);
    let flat = d.tools[0].id.clone();
    let p = &mut d.ops[0].p;
    (p.tool2, p.d_man) = (Some(flat), false);
    let worst = deepest(&d);
    assert!(worst < 1.0 + 0.3 + 0.3, "{worst} mm at once");
    let o = generate(&d, Units::Metric).unwrap();
    let fine = |m: &&Move| m.role == ToolRole::Main;
    let lifts = o
        .moves
        .iter()
        .filter(fine)
        .filter(|m| !m.cut && m.to[2] > m.from[2]);
    let (lifts, lines) = (lifts.count(), (40.0 / (3.0 * 0.15)) as usize);
    assert!(lifts < 3 * lines, "{lifts} lifts for some {lines} lines");
}

/// Tabs placed by hand hold only the part they are on, and what the cutter does not fit between.
#[test]
fn tabs_by_hand_on_one_part_do_not_hold_the_other() {
    for (gap, apart) in [(30.0, true), (3.0, false)] {
        let right = 40.0 + gap;
        let mut d = job(
            OpKind::Outside,
            [120.0, 60.0, 6.0],
            mill("flat", 6.0, 3.0, 0.0),
            6.0,
            &[[10.0, 10.0, 40.0, 50.0], [right, 10.0, 100.0, 50.0]],
        );
        patiocnc_core::ids::normalize(&mut d);
        let tab = |d: &ProjectData, k: usize, at: [f64; 2]| -> TabPt {
            shapes::tab_anchor(&d.loops, d.loops[k].id, at).unwrap()
        };
        let (a, b) = (tab(&d, 0, [10.0, 30.0]), tab(&d, 1, [100.0, 30.0]));
        d.ops[0].p.tabs = true;
        for (tabs, warns) in [(vec![a], apart), (vec![a, b], false)] {
            d.ops[0].p.tab_pts = Some(tabs);
            assert_eq!(cut_loose(&d), warns, "{gap} mm apart");
        }
    }
}

/// A tab placed by hand on the outline stays there, also beside a hole too narrow for stock on its walls with a rim thinner than that.
#[test]
fn a_tab_by_hand_stays_on_the_outline_beside_a_narrow_hole() {
    let mut d = job(
        OpKind::Outside,
        [120.0, 100.0, 6.0],
        mill("flat", 6.0, 2.0, 0.0),
        6.0,
        &[[20.0, 20.0, 100.0, 80.0]],
    );
    let hole: Vec<[f64; 2]> = (0..90)
        .map(|k| (k as f64 * 4.0).to_radians())
        .map(|a| [60.0 + 4.0 * a.cos(), 25.5 + 4.0 * a.sin()])
        .collect();
    d.loops
        .push(shapes::new_poly(&hole, true, OperationId::from_wire(1)).unwrap());
    patiocnc_core::ids::normalize(&mut d);
    let tab = shapes::tab_anchor(&d.loops, d.loops[0].id, [60.0, 20.0]).unwrap();
    let p = &mut d.ops[0].p;
    (p.w_leave, p.tabs, p.tab_pts) = (Some(2.0), true, Some(vec![tab]));
    (p.tab_w, p.tab_h) = (Some(5.0), Some(2.0));
    let o = generate(&d, Units::Metric).unwrap();
    let mut wood = Wood::new(&d);
    wood.cut(&d, &o);
    // straight out from the outline, over the cut
    for y in (0..=70).map(|k| 20.0 - 0.1 * k as f64) {
        assert!(wood.at(60.0, y) > -4.01, "the tab is cut at y {y:.1}");
    }
}

/// Marlin reads `P2` or `S2` after `M0`, a space between them or not, as how long to wait, and goes on by itself.
#[test]
fn a_pause_text_never_gives_marlin_a_time_to_wait() {
    let mut d = job(
        OpKind::Pocket,
        [60.0, 60.0, 12.0],
        mill("flat", 3.0, 3.0, 0.0),
        3.0,
        &[[10.0, 10.0, 30.0, 30.0]],
    );
    post(&mut d, Dialect::Marlin);
    d.ops[0].p.pause = Some("STEP 2: turn the part, clamps 4".into());
    let o = generate(&d, Units::Metric).unwrap();
    let stop = o
        .lines
        .iter()
        .find(|l| l.contains("turn the part"))
        .unwrap();
    let read: String = stop.chars().filter(|c| *c != ' ').collect();
    let letters = read.as_bytes().windows(2);
    assert!(
        !letters
            .clone()
            .any(|w| matches!(w[0], b'P' | b'S') && (w[1].is_ascii_digit() || w[1] == b'.')),
        "{stop}"
    );
}

/// With length offsets nothing may move the tool to a height of the work before the first tool change has set its length: neither may a
/// pause of an operation that draws nothing, before any tool is loaded.
#[test]
fn a_pause_before_the_first_tool_moves_nothing() {
    let text = std::fs::read_to_string(format!(
        "{}/tests/data/tx35_two_tools.project.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut d = patiocnc_core::load_project(&text).unwrap().data;
    let mut pen = mill("pen", 1.0, 1.0, 0.0);
    pen.rpm = 0.0;
    add(&mut d, 9, OpKind::Draw, pen, 0.0);
    let first = d.ops.pop().unwrap();
    d.ops.insert(0, first);
    let p = &mut d.ops[0].p;
    p.pause = Some("Load the board".into());
    p.hatch = Some(Hatch {
        angle: 45.0,
        gap: Some(5.0),
        cross: false,
        outline: false,
    });
    // smaller than the space between two lines of the fill
    d.loops.push(shapes::new_rect(
        [21.0, 21.0],
        [21.2, 21.2],
        0.0,
        OperationId::from_wire(9),
    ));
    patiocnc_core::ids::normalize(&mut d);
    // an air cut has its own, higher safe height, which it must not go to either
    for air in [false, true] {
        d.ops[0].p.air = air;
        let o = generate(&d, Units::Metric).unwrap();
        // this machine's post writes no text after a stop
        let at = |what: &str| o.lines.iter().position(|l| l.starts_with(what));
        let (stop, offset) = (at("M0"), at("G43"));
        assert!(stop.is_some() && stop < offset, "{:#?}", &o.lines[..30]);
        let early: Vec<_> = o.lines[..offset.unwrap()]
            .iter()
            .filter(|l| l.contains('Z') && !l.contains("G53") && !l.starts_with('('))
            .collect();
        assert!(early.is_empty(), "air {air}: {early:?}");
        // on its own in a file, as in a split export, it moves nothing at all, also not to park
        let files = patiocnc_core::split::generate_files(
            &d,
            Units::Metric,
            patiocnc_core::split::Split::PerOperation,
        );
        let files = files.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(files.len(), d.ops.len());
        assert!(files[0].out.moves.is_empty());
        let words = |l: &&String| !l.starts_with('(') && l.contains(['X', 'Y', 'Z']);
        let moves: Vec<_> = files[0].out.lines.iter().filter(words).collect();
        assert!(moves.iter().all(|l| l.contains("G53")), "{moves:?}");
    }
}

/// A frame is not held by a tab on the part that lies in its hole.
#[test]
fn a_tab_on_a_part_in_a_hole_does_not_hold_the_frame() {
    let mut d = job(
        OpKind::Outside,
        [140.0, 120.0, 6.0],
        mill("flat", 6.0, 3.0, 0.0),
        6.0,
        &[
            [10.0, 10.0, 130.0, 110.0],
            [30.0, 30.0, 110.0, 90.0],
            [50.0, 45.0, 90.0, 75.0],
        ],
    );
    patiocnc_core::ids::normalize(&mut d);
    let tab = |d: &ProjectData, k: usize, at| shapes::tab_anchor(&d.loops, d.loops[k].id, at);
    let on_insert = tab(&d, 2, [50.0, 60.0]).unwrap();
    let on_frame = tab(&d, 0, [10.0, 60.0]).unwrap();
    let in_frame = tab(&d, 1, [30.0, 60.0]).unwrap();
    d.ops[0].p.tabs = true;
    for (tabs, warns) in [
        (vec![on_insert], true),
        (vec![on_frame], true),
        // a tab on the hole's edge holds the frame to what is in the hole, and both only together with a tab outside
        (vec![on_insert, in_frame], true),
        (vec![on_insert, in_frame, on_frame], false),
    ] {
        d.ops[0].p.tab_pts = Some(tabs);
        assert_eq!(cut_loose(&d), warns, "{:?}", d.ops[0].p.tab_pts);
    }
}
