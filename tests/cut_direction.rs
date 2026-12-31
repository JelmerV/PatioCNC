//! Climb climbs: with the spindle turning clockwise (M3), the material a climb cut takes is on the right of the tool as it goes along,
//! and a conventional cut has it on the left. Every kind of operation that has a direction is cut here in a stock of its own from the
//! final G-code, and judged by the wood that goes and the wall that stays, not by which way round a contour is drawn.
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{Machine, OpParams, Operation, Points, Tool};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::Dialect;
use patiocnc_core::replay::replay;
use patiocnc_core::role::ToolRole;
use patiocnc_core::toolpath::Move;
use patiocnc_core::{generate, shapes, ProjectData, Units};

const STOCK: [f64; 3] = [70.0, 60.0, 12.0];
/// The shape, and an island in it for the kinds that clear an area.
const SHAPE: [f64; 4] = [15.0, 12.0, 55.0, 48.0];
const ISLAND: [f64; 4] = [30.0, 25.0, 40.0, 35.0];

fn within(b: [f64; 4], [x, y]: [f64; 2]) -> bool {
    x > b[0] && x < b[2] && y > b[1] && y < b[3]
}

fn mill(shape: &str, dia: f64) -> Tool {
    let mut t = shapes::blank_project().data.tools[0].clone();
    t.id = format!("{shape}{dia}");
    t.name = format!("{dia} {shape}");
    t.shape = shape.into();
    (t.dia, t.pd, t.flute, t.so) = (dia, 3.0, 0.0, 40.0);
    if shape == "vbit" {
        t.angle = 90.0;
    }
    (t.feed, t.plunge, t.rpm) = (1500.0, 500.0, 18000.0);
    t
}

/// One operation of `kind` on the shape (with the island for the kinds that clear an area), as `set` changes it.
fn project(kind: OpKind, tool: &Tool, dir: &str, set: &dyn Fn(&mut OpParams)) -> ProjectData {
    let mut d = shapes::blank_project().data;
    [d.stock.w, d.stock.h, d.stock.t] = STOCK;
    d.machine = Some(Machine {
        post: Some(Dialect::Grbl.post_ref()),
        ..Machine::default()
    });
    d.tools = vec![mill("flat", 6.0), mill("flat", 3.0), mill("vbit", 12.0)];
    d.ops.clear();
    d.loops.clear();
    let op = OperationId::from_wire(1);
    let mut p = shapes::default_op_params(&tool.id);
    p.kind = kind;
    (p.depth, p.d_man, p.through, p.tabs, p.ramp) = (4.0, true, false, false, false);
    p.dir = dir.into();
    set(&mut p);
    let small = p.rest.is_some();
    // round corners the main tool reaches into, or sharp ones that leave the smaller tool something
    let round = if small { 0.0 } else { 4.0 };
    let mut rects = vec![SHAPE];
    if island(kind) {
        rects.push(ISLAND);
    }
    for (i, r) in rects.into_iter().enumerate() {
        let mut l = shapes::new_rect([r[0], r[1]], [r[2], r[3]], round, op);
        l.id = ObjectId::from_wire(i as u64 + 1);
        d.loops.push(l);
    }
    d.ops.push(Operation {
        name: String::new(),
        id: op.unwrap(),
        p,
    });
    (d.sid, d.oid, d.act) = (2, 1, op);
    d
}

fn island(kind: OpKind) -> bool {
    matches!(kind, OpKind::Pocket | OpKind::VCarve | OpKind::Inlay)
}

/// Whether a point is in what has to stay: the part for a cut round the outside, everything round it (and the island) otherwise.
fn stays(kind: OpKind, inside: bool, q: [f64; 2]) -> bool {
    match kind {
        OpKind::Outside | OpKind::Online | OpKind::Plug => within(SHAPE, q),
        OpKind::Chamfer => within(SHAPE, q) != inside,
        k => !within(SHAPE, q) || (island(k) && within(ISLAND, q)),
    }
}

/// What a program did on each side of the tool: `[right, left]`.
#[derive(Debug, Default, Clone, Copy)]
struct Sides {
    /// Wood taken (mm³) where the tool cut mostly on one side of itself.
    wood: [f64; 2],
    /// Wood taken where it cut on both, as in a full slot.
    slot: f64,
    /// How far (mm) it ran along a wall that stays.
    wall: [f64; 2],
}

/// Cuts the moves in a height map of its own and measures the wood that goes on each side of the tool.
fn sides(d: &ProjectData, moves: &[Move], inside: bool, role: Option<ToolRole>) -> Sides {
    const CELL: f64 = 0.25;
    let kind = d.ops[0].p.kind;
    let (nx, ny) = ((STOCK[0] / CELL) as usize, (STOCK[1] / CELL) as usize);
    let mut top = vec![0.0f64; nx * ny];
    let mut out = Sides::default();
    // the wood of a stretch of about a millimetre is judged at once: right, left, length
    let mut part = [0.0f64; 3];
    let flush = |part: &mut [f64; 3], out: &mut Sides| {
        let [r, l, _] = std::mem::take(part);
        if r > 3.0 * l {
            out.wood[0] += r;
        } else if l > 3.0 * r {
            out.wood[1] += l;
        } else {
            out.slot += r + l;
        }
    };
    for m in moves {
        let p = &d.ops[m.op].p;
        let id = match m.role {
            ToolRole::Second if p.kind == OpKind::Pocket => p.rest.as_ref().unwrap(),
            ToolRole::Second => p.tool2.as_ref().unwrap(),
            _ => &p.tool,
        };
        let t = d.tools.iter().find(|t| t.id == *id).unwrap();
        let (r, cone) = (t.dia / 2.0, t.shape == "vbit");
        let counts = role.is_none_or(|r| r == m.role);
        let by = [m.to[0] - m.from[0], m.to[1] - m.from[1]];
        let len = by[0].hypot(by[1]);
        let n = (len.max((m.to[2] - m.from[2]).abs()) / 0.2).ceil().max(1.0) as usize;
        for i in 1..=n {
            let u = i as f64 / n as f64;
            let q = [0, 1, 2].map(|k| m.from[k] + u * (m.to[k] - m.from[k]));
            if q[2] >= 0.0 {
                continue;
            }
            // how wide the tool is at the top of the stock
            let wide = if cone { r.min(-q[2]) } else { r };
            if len > 1e-9 && m.cut && counts {
                let t = [by[0] / len, by[1] / len];
                let at = |s: f64| {
                    let e = s * (wide + 0.1);
                    stays(kind, inside, [q[0] + e * t[1], q[1] - e * t[0]])
                };
                match (at(1.0), at(-1.0)) {
                    (true, false) => out.wall[0] += len / n as f64,
                    (false, true) => out.wall[1] += len / n as f64,
                    _ => {}
                }
            }
            let cells = |v: f64, n: usize| {
                let lo = ((v - wide) / CELL).ceil().max(0.0) as usize;
                lo..=(((v + wide) / CELL).floor().max(0.0) as usize).min(n - 1)
            };
            for y in cells(q[1], ny) {
                for x in cells(q[0], nx) {
                    let e = [x as f64 * CELL - q[0], y as f64 * CELL - q[1]];
                    let off = e[0].hypot(e[1]);
                    let z = q[2] + if cone { off } else { 0.0 };
                    let h = &mut top[y * nx + x];
                    if off > wide || z >= *h {
                        continue;
                    }
                    let gone = (*h - z) * CELL * CELL;
                    *h = z;
                    let left = by[0] * e[1] - by[1] * e[0];
                    if len > 1e-9 && counts {
                        part[usize::from(left > 0.0)] += gone;
                    }
                }
            }
            part[2] += len / n as f64;
            if part[2] > 1.0 {
                flush(&mut part, &mut out);
            }
        }
    }
    flush(&mut part, &mut out);
    out
}

fn measure(
    kind: OpKind,
    tool: &Tool,
    dir: &str,
    set: &dyn Fn(&mut OpParams),
    role: Option<ToolRole>,
) -> Sides {
    let d = project(kind, tool, dir, set);
    let o = generate(&d, Units::Metric).unwrap();
    assert!(o.lines.iter().any(|l| l.contains("M3")), "clockwise");
    let r = replay(&o.lines, &d);
    assert!(r.unknown.is_empty(), "{:?}", r.unknown);
    sides(&d, &r.moves, d.ops[0].p.side.is_some(), role)
}

type Set = Box<dyn Fn(&mut OpParams)>;

#[test]
fn climb_has_the_material_on_the_right_and_conventional_on_the_left() {
    let (flat, vbit) = (mill("flat", 6.0), mill("vbit", 12.0));
    let small = || mill("flat", 3.0).id;
    let set = |f: fn(&mut OpParams)| -> Set { Box::new(f) };
    let mut cases: Vec<(&str, OpKind, &Tool, Option<ToolRole>, Set)> = vec![];
    for (name, kind) in [
        ("outside", OpKind::Outside),
        ("inside", OpKind::Inside),
        ("on the line", OpKind::Online),
        ("pocket", OpKind::Pocket),
    ] {
        cases.push((name, kind, &flat, None, set(|_| {})));
        cases.push((name, kind, &flat, None, set(|p| p.ramp = true)));
        cases.push((name, kind, &flat, None, set(|p| p.w_leave = Some(0.5))));
        cases.push((name, kind, &flat, None, set(|p| p.helix = true)));
    }
    for (name, tool) in [
        ("outside cone", OpKind::Outside),
        ("inside cone", OpKind::Inside),
        ("pocket cone", OpKind::Pocket),
    ] {
        cases.push((name, tool, &vbit, None, set(|_| {})));
    }
    cases.push((
        "tabs and lead",
        OpKind::Outside,
        &flat,
        None,
        set(|p| (p.tabs, p.lead) = (true, Some(2.0))),
    ));
    cases.push((
        "adaptive",
        OpKind::Pocket,
        &flat,
        None,
        set(|p| p.adaptive = true),
    ));
    cases.push((
        "trochoidal",
        OpKind::Pocket,
        &flat,
        None,
        set(|p| p.troch = true),
    ));
    cases.push((
        "trochoidal, ramp",
        OpKind::Pocket,
        &flat,
        None,
        set(|p| (p.troch, p.ramp) = (true, true)),
    ));
    cases.push((
        "rest",
        OpKind::Pocket,
        &flat,
        Some(ToolRole::Second),
        Box::new(move |p| p.rest = Some(small())),
    ));
    cases.push((
        "chamfer outside",
        OpKind::Chamfer,
        &vbit,
        None,
        set(|p| p.depth = 2.0),
    ));
    cases.push((
        "chamfer inside",
        OpKind::Chamfer,
        &vbit,
        None,
        set(|p| (p.depth, p.side) = (2.0, Some("inside".into()))),
    ));
    cases.push((
        "v-carve",
        OpKind::VCarve,
        &vbit,
        None,
        set(|p| p.flat = Some(2.0)),
    ));
    for role in [ToolRole::Second, ToolRole::Main] {
        for (name, kind) in [
            ("v-carve, two tools", OpKind::VCarve),
            ("inlay", OpKind::Inlay),
            ("plug", OpKind::Plug),
        ] {
            cases.push((
                name,
                kind,
                &vbit,
                Some(role),
                Box::new(move |p| {
                    p.depth = 2.0;
                    p.tool2 = Some(small());
                    p.flat = Some(2.0);
                }),
            ));
        }
    }
    let mut wrong = vec![];
    for (i, (name, kind, tool, role, set)) in cases.iter().enumerate() {
        for (dir, right) in [("climb", 0), ("conv", 1)] {
            let s = measure(*kind, tool, dir, set, *role);
            let good = |v: [f64; 2]| v[right] >= 2.0 * v[1 - right];
            // hardly any wood on one side alone (a slot, a groove) says nothing, and a V-bit alone clears the floor to and fro where
            // that is faster; the V-bit of an inlay goes down along the wall
            // in rings, and rubs it with the side that no longer cuts
            let [r, l] = s.wood;
            let wood = r + l < 0.03 * s.slot || *name == "v-carve" || good(s.wood);
            let inlay = matches!(kind, OpKind::Inlay | OpKind::Plug);
            let wall = (inlay && *role == Some(ToolRole::Main)) || good(s.wall);
            if s.slot + r + l < 5.0 || !wood || !wall {
                wrong.push(format!("{i} {name} {role:?} {dir}: {s:.0?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Which way round an outline was drawn says nothing about how it is cut.
#[test]
fn the_direction_does_not_depend_on_how_an_outline_was_drawn() {
    let flat = mill("flat", 6.0);
    for kind in [
        OpKind::Outside,
        OpKind::Inside,
        OpKind::Online,
        OpKind::Pocket,
    ] {
        for dir in ["climb", "conv"] {
            let mut d = project(kind, &flat, dir, &|_| {});
            let area = |d: &ProjectData| {
                let moves = generate(d, Units::Metric).unwrap().moves;
                let cuts = moves.iter().filter(|m| m.cut && m.to[2] < -3.9);
                cuts.map(|m| m.from[0] * m.to[1] - m.from[1] * m.to[0])
                    .sum::<f64>()
                    / 2.0
            };
            let before = area(&d);
            for l in &mut d.loops {
                let turned: Vec<_> = l.pts.chunks(2).rev().flatten().copied().collect();
                l.pts = Points::new(turned);
            }
            let after = area(&d);
            assert!(
                (before - after).abs() < 1.0,
                "{kind:?} {dir}: {before} and {after} mm²"
            );
        }
    }
}

/// An outline on the line that touches the one round it from inside is still a hole, wherever it starts.
#[test]
fn an_outline_that_touches_the_one_round_it_is_still_a_hole() {
    let corners = [[60.0, 30.0], [70.0, 30.0], [70.0, 40.0], [60.0, 40.0]];
    for (shift, first) in [(0.0, 0), (0.0, 1), (0.0, 2), (-30.0, 0), (-30.0, 3)] {
        let mut d = shapes::blank_project().data;
        [d.stock.w, d.stock.h, d.stock.t] = [100.0, 90.0, 12.0];
        d.tools = vec![mill("flat", 6.0)];
        d.loops.clear();
        let op = OperationId::from_wire(1);
        let mut p = shapes::default_op_params(&d.tools[0].id);
        p.kind = OpKind::Online;
        (p.depth, p.tabs, p.ramp, p.dir) = (3.0, false, false, "climb".into());
        d.ops = vec![Operation {
            name: String::new(),
            id: op.unwrap(),
            p,
        }];
        let mut inner = corners.map(|[x, y]| [x + shift, y]);
        inner.rotate_left(first);
        d.loops
            .push(shapes::new_rect([30.0, 20.0], [70.0, 60.0], 0.0, op));
        d.loops.push(shapes::new_poly(&inner, true, op).unwrap());
        patiocnc_core::ids::normalize(&mut d);
        let moves = generate(&d, Units::Metric).unwrap().moves;
        let cuts = moves.iter().filter(|m| m.cut && m.to[2] < -2.9);
        let turned = cuts
            .map(|m| m.from[0] * m.to[1] - m.from[1] * m.to[0])
            .sum::<f64>()
            / 2.0;
        // clockwise round the outer one, counter-clockwise round the hole
        assert!(
            (turned + 1500.0).abs() < 1.0,
            "{shift} {first}: {turned} mm²"
        );
    }
}
