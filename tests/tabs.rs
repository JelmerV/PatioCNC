use patiocnc_core::model::TabPt;
use patiocnc_core::shapes;
use patiocnc_core::{generate, load_project, Units};

fn sample() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/outside_holes.project.json"
    ))
    .unwrap()
}

/// Anchors a tab at `p` on the shape nearest to it.
fn anchor(p: &patiocnc_core::ProjectFile, pt: [f64; 2]) -> TabPt {
    let li = (0..p.data.loops.len())
        .min_by(|&a, &b| {
            shapes::dist_to_loop(&p.data.loops[a], pt)
                .partial_cmp(&shapes::dist_to_loop(&p.data.loops[b], pt))
                .unwrap()
        })
        .unwrap();
    shapes::tab_anchor(&p.data.loops, p.data.loops[li].id, pt).unwrap()
}

#[test]
fn manual_tabs_leave_material_only_where_placed() {
    let mut p = load_project(&sample()).unwrap();
    {
        let op = &mut p.data.ops[0].p;
        op.depth = 3.0;
        op.tabs = true;
        op.tab_w = Some(6.0);
        op.tab_h = Some(2.0);
    }
    let tabs = vec![anchor(&p, [70.0, 30.0]), anchor(&p, [110.0, 55.0])];
    p.data.ops[0].p.tab_pts = Some(tabs.clone());
    let id = p.data.ops[0].id;
    let centres: Vec<[f64; 2]> = tabs
        .iter()
        .map(|t| shapes::tab_resolve(&p.data.loops, id, t).unwrap().0)
        .collect();
    let o = generate(&p.data, Units::Metric).unwrap();
    // moves that run along the outline at tab height (z = -(3 - 2) = -1)
    let on_tab: Vec<_> = o
        .moves
        .iter()
        .filter(|m| {
            m.cut
                && m.pass >= 2
                && (m.from[2] + 1.0).abs() < 1e-9
                && (m.to[2] + 1.0).abs() < 1e-9
                && (m.from[0] != m.to[0] || m.from[1] != m.to[1])
        })
        .collect();
    assert!(!on_tab.is_empty(), "no tab moves found");
    let reach = (6.0 + 3.175) / 2.0 + 1.7 + 0.6;
    for m in &on_tab {
        let near = centres
            .iter()
            .any(|c| (m.to[0] - c[0]).hypot(m.to[1] - c[1]) < reach + 2.0);
        assert!(near, "tab move away from any placed tab: {:?}", m.to);
    }
    // no tabs at all in manual mode with an empty list
    p.data.ops[0].p.tab_pts = Some(vec![]);
    let o2 = generate(&p.data, Units::Metric).unwrap();
    assert!(!o2.moves.iter().any(|m| m.cut
        && m.pass >= 2
        && (m.to[2] + 1.0).abs() < 1e-9
        && (m.from[2] + 1.0).abs() < 1e-9));
}

#[test]
fn tabs_on_missing_or_foreign_shapes_are_ignored() {
    let mut p = load_project(&sample()).unwrap();
    let id = p.data.ops[0].id;
    p.data.ops[0].p.tabs = true;
    p.data.ops[0].p.tab_pts = Some(vec![TabPt {
        s: patiocnc_core::ids::ObjectId::from_wire(99),
        place: patiocnc_core::model::Place::new(1, 0.5),
    }]);
    assert!(shapes::tab_resolve(
        &p.data.loops,
        id,
        &TabPt {
            s: patiocnc_core::ids::ObjectId::from_wire(99),
            place: patiocnc_core::model::Place::new(1, 0.5),
        }
    )
    .is_none());
    assert!(generate(&p.data, Units::Metric).is_ok());
    // a shape that belongs to no operation does not resolve either
    let sid = p.data.loops[0].id;
    p.data.loops[0].set_operation(None);
    assert!(shapes::tab_resolve(
        &p.data.loops,
        id,
        &TabPt {
            s: sid,
            place: patiocnc_core::model::Place::new(1, 0.5),
        }
    )
    .is_none());
}

#[test]
fn tabs_follow_a_moved_or_resized_shape() {
    let mut p = load_project(&sample()).unwrap();
    let id = p.data.ops[0].id;
    let t = shapes::tab_anchor(&p.data.loops, p.data.loops[0].id, [50.0, 20.0]).unwrap(); // bottom edge of the rectangle
    let (before, _) = shapes::tab_resolve(&p.data.loops, id, &t).unwrap();
    shapes::translate(&mut p.data.loops[0], 12.0, -7.0);
    let (moved, _) = shapes::tab_resolve(&p.data.loops, id, &t).unwrap();
    assert!(
        (moved[0] - before[0] - 12.0).abs() < 0.01 && (moved[1] - before[1] + 7.0).abs() < 0.01,
        "{before:?} -> {moved:?}"
    );
    // stretch to twice the width about the left edge: the tab stays at the same relative spot on the bottom edge
    let b = shapes::bbox(&p.data.loops[0]).unwrap();
    shapes::scale_about(&mut p.data.loops[0], b[0], b[1], 2.0, 1.0);
    let (wide, _) = shapes::tab_resolve(&p.data.loops, id, &t).unwrap();
    assert!(
        (wide[0] - (b[0] + (moved[0] - b[0]) * 2.0)).abs() < 0.05,
        "{moved:?} -> {wide:?}"
    );
    assert!((wide[1] - moved[1]).abs() < 0.05);
}

#[test]
fn deleting_and_duplicating_shapes_keeps_tab_anchors_right() {
    let mut p = load_project(&sample()).unwrap();
    let (a, b, c) = (p.data.loops[0].id, p.data.loops[1].id, p.data.loops[2].id);
    p.data.ops[0].p.tab_pts = Some(vec![
        TabPt {
            s: a,
            place: patiocnc_core::model::Place::new(1, 0.5),
        },
        TabPt {
            s: b,
            place: patiocnc_core::model::Place::new(4, 0.5),
        },
        TabPt {
            s: c,
            place: patiocnc_core::model::Place::new(2, 0.5),
        },
    ]);
    shapes::tabs_drop(&mut p.data.ops, &[b]);
    let v = p.data.ops[0].p.tab_pts.clone().unwrap();
    assert_eq!(
        v.iter().map(|t| t.s).collect::<Vec<_>>(),
        vec![a, c],
        "the tab of the deleted shape goes, the others stay put"
    );
    let mut copy = p.data.loops[0].clone();
    copy.id = patiocnc_core::ids::ObjectId::from_wire(5);
    shapes::tabs_to_copy(&mut p.data.ops, &p.data.loops[0], &copy);
    let v = p.data.ops[0].p.tab_pts.clone().unwrap();
    assert_eq!(v.len(), 3);
    assert_eq!(
        v[2],
        TabPt {
            s: patiocnc_core::ids::ObjectId::from_wire(5),
            place: patiocnc_core::model::Place::new(1, 0.5),
        }
    );
}

#[test]
fn project_file_round_trips_tab_points() {
    let mut p = load_project(&sample()).unwrap();
    p.data.ops[0].p.tab_pts = Some(vec![TabPt {
        s: patiocnc_core::ids::ObjectId::from_wire(1),
        place: patiocnc_core::model::Place::new(3, 0.75),
    }]);
    let s = patiocnc_core::save_project(&p).unwrap();
    assert!(s.contains("tabPts"));
    let q = load_project(&s).unwrap();
    assert_eq!(
        q.data.ops[0].p.tab_pts,
        Some(vec![TabPt {
            s: patiocnc_core::ids::ObjectId::from_wire(1),
            place: patiocnc_core::model::Place::new(3, 0.75),
        }])
    );
}

#[test]
fn pass_depth_override_roundtrips() {
    let j = r#"{"type":"outside","depth":3,"passD":0.5}"#;
    let p: patiocnc_core::model::OpParams = serde_json::from_str(j).unwrap();
    assert_eq!(p.pass_depth, Some(0.5));
    assert!(serde_json::to_string(&p).unwrap().contains("passD"));
}

#[test]
fn automatic_tab_marks_match_the_uncut_parts_of_the_toolpath() {
    let mut p = load_project(&sample()).unwrap();
    {
        let op = &mut p.data.ops[0].p;
        op.depth = 3.0;
        op.tabs = true;
        op.tab_n = Some(4.0);
        op.tab_w = Some(6.0);
        op.tab_h = Some(2.0);
        op.tab_pts = None;
    }
    let o = generate(&p.data, Units::Metric).unwrap();
    assert!(!o.tab_marks.is_empty());
    assert!(o.tab_marks.iter().all(|m| m.op == 0));
    // every cut move at tab height (z = -1) lies near one of the marks, and every mark has such moves near it
    let on_tab: Vec<_> = o
        .moves
        .iter()
        .filter(|m| {
            m.cut
                && m.pass >= 2
                && (m.from[2] + 1.0).abs() < 1e-9
                && (m.to[2] + 1.0).abs() < 1e-9
                && (m.from[0] != m.to[0] || m.from[1] != m.to[1])
        })
        .collect();
    assert!(!on_tab.is_empty());
    let reach = (6.0 + 3.175) / 2.0 + 0.5;
    for m in &on_tab {
        assert!(
            o.tab_marks
                .iter()
                .any(|k| (m.to[0] - k.mid[0]).hypot(m.to[1] - k.mid[1]) < reach),
            "tab move away from every mark: {:?}",
            m.to
        );
    }
    for k in &o.tab_marks {
        assert!(
            on_tab
                .iter()
                .any(|m| (m.to[0] - k.mid[0]).hypot(m.to[1] - k.mid[1]) < reach),
            "mark without tab moves: {:?}",
            k.mid
        );
    }
}

#[test]
fn on_line_cuts_get_tabs_on_closed_shapes_too() {
    let mut p = load_project(&sample()).unwrap();
    {
        let op = &mut p.data.ops[0].p;
        op.kind = patiocnc_core::opkind::OpKind::Online;
        op.depth = 3.0;
        op.tabs = true;
        op.tab_n = Some(4.0);
        op.tab_w = Some(6.0);
        op.tab_h = Some(2.0);
        op.tab_pts = None;
    }
    let o = generate(&p.data, Units::Metric).unwrap();
    assert!(!o.tab_marks.is_empty(), "no tab marks on an On line cut");
    // the cut moves along the outline at tab height exist, so material is left there
    assert!(o.moves.iter().any(|m| m.cut
        && m.pass >= 2
        && (m.from[2] + 1.0).abs() < 1e-9
        && (m.to[2] + 1.0).abs() < 1e-9
        && (m.from[0] != m.to[0] || m.from[1] != m.to[1])));
    // without the setting there are none
    p.data.ops[0].p.tabs = false;
    assert!(generate(&p.data, Units::Metric)
        .unwrap()
        .tab_marks
        .is_empty());
}

/// One closed shape with a tabbed profile of `kind`: 6 mm deep in 2 mm passes, four 4 mm tabs 2 mm high, a flat end mill of `dia`,
/// a helical entry when `helix`, and `leave` mm left on the walls for a finishing pass at full depth.
fn tabbed(
    shape: patiocnc_core::model::LoopData,
    kind: patiocnc_core::opkind::OpKind,
    dia: f64,
    helix: bool,
    leave: Option<f64>,
) -> patiocnc_core::ProjectData {
    let mut f = shapes::blank_project();
    f.data.loops.push(shape);
    patiocnc_core::ids::normalize(&mut f.data);
    let sel: patiocnc_core::selection::Selection = [f.data.loops[0].id].into_iter().collect();
    shapes::add_operation(&mut f.data, &sel, kind);
    let tool = f
        .data
        .tools
        .iter()
        .find(|t| t.shape == "flat" && (t.dia - dia).abs() < 0.01)
        .unwrap()
        .id
        .clone();
    let p = &mut f.data.ops[0].p;
    p.kind = kind;
    p.tool = tool;
    p.depth = 6.0;
    p.pass_depth = Some(2.0);
    (p.ramp, p.helix) = (false, helix);
    p.tabs = true;
    p.tab_n = Some(4.0);
    p.tab_h = Some(2.0);
    p.tab_w = Some(4.0);
    p.w_leave = leave;
    p.f_pass = leave.map(|_| 0.0);
    f.data
}

/// The stock left at `xy` once the whole program has run (`Sim` replays the moves on a height field), in mm from the top.
fn stock_after(
    d: &patiocnc_core::ProjectData,
    o: &patiocnc_core::Output,
    xy: &[[f64; 2]],
) -> Vec<f32> {
    let hazards = patiocnc_core::verify::hazards(&o.lines);
    assert!(hazards.is_empty(), "{hazards:?}");
    let mut sim = patiocnc_core::sim::Sim::new(d, 4_000_000);
    sim.advance(&o.moves, o.moves.len());
    xy.iter()
        .map(|p| {
            let ix = ((p[0] / sim.cell).round() as usize).min(sim.nx - 1);
            let iy = ((p[1] / sim.cell).round() as usize).min(sim.ny - 1);
            sim.at(ix, iy)
        })
        .collect()
}

fn hexagon() -> patiocnc_core::model::LoopData {
    let pts: Vec<[f64; 2]> = (0..6)
        .map(|i| {
            let a = i as f64 * std::f64::consts::PI / 3.0;
            [60.0 + 25.0 * a.cos(), 60.0 + 25.0 * a.sin()]
        })
        .collect();
    shapes::new_poly(&pts, true, None).unwrap()
}

/// The finishing pass cuts the walls to size at full depth, so its tabs must be where the depth passes left theirs. Spaced along its own
/// path from its own start they were not: the helix moved the depth passes' start to the middle of an edge (the hexagon), the path one
/// tool radius plus the stock to leave out was long enough for one tab more (the ellipse), and where the pass started inside a tab it
/// plunged to full depth there first (the rounded rectangle). Each case lost every tab, or one, so the part came loose. A depth-pass path
/// too short for a tab, inside a to-size path that holds one, left none while the preview showed the finishing pass's (the short slot).
#[test]
fn a_finishing_pass_keeps_the_tabs_of_the_depth_passes() {
    use patiocnc_core::opkind::OpKind;
    for (name, shape, kind, dia, helix) in [
        ("hexagon, helix", hexagon(), OpKind::Inside, 3.0, true),
        (
            "ellipse",
            shapes::new_ellipse([40.0, 40.0], [70.0, 52.0], None),
            OpKind::Outside,
            6.0,
            false,
        ),
        (
            "rounded rectangle, helix",
            shapes::new_rect([40.0, 40.0], [63.0, 49.0], 2.0, None),
            OpKind::Inside,
            3.0,
            true,
        ),
        // the to-size path (6 x 2.4 mm) holds one tab, the depth passes' (5.4 x 1.8 mm) none
        (
            "short slot",
            shapes::new_rect([40.0, 40.0], [49.0, 45.4], 0.0, None),
            OpKind::Inside,
            3.0,
            false,
        ),
    ] {
        for leave in [None, Some(0.3)] {
            let d = tabbed(shape.clone(), kind, dia, helix, leave);
            let o = generate(&d, Units::Metric).unwrap();
            assert!(!o.tab_marks.is_empty(), "{name}: no tabs");
            // the middle of each tab, where the depth passes lift over it, is at the tab's top (z = -(6 - 2)) at the end
            let mids: Vec<[f64; 2]> = o.tab_marks.iter().map(|t| t.mid).collect();
            for (m, z) in mids.iter().zip(stock_after(&d, &o, &mids)) {
                assert!(
                    z >= -4.05,
                    "{name}, leave {leave:?}: the tab at ({:.2}, {:.2}) is cut down to z = {z} ({} tabs)",
                    m[0],
                    m[1],
                    mids.len()
                );
            }
        }
    }
}

/// Manual tabs are lengths along the path from its first point; the helix may move the start to the middle of the longest edge, and the
/// tabs moved with it, off the places they were put (both hexagon tabs were cut through).
#[test]
fn manual_tabs_stay_where_they_are_put_when_the_helix_moves_the_start() {
    use patiocnc_core::opkind::OpKind;
    for helix in [false, true] {
        for leave in [None, Some(0.3)] {
            let mut d = tabbed(hexagon(), OpKind::Inside, 3.0, helix, leave);
            let id = d.loops[0].id;
            // on the middles of two edges, at 30 and 210 degrees (21.65 mm from the centre); the tool centre runs 1.5 mm inside
            let at = |r: f64, deg: f64| {
                let a = deg.to_radians();
                [60.0 + r * a.cos(), 60.0 + r * a.sin()]
            };
            let tabs: Vec<TabPt> = [30.0, 210.0]
                .iter()
                .map(|&deg| shapes::tab_anchor(&d.loops, id, at(21.65, deg)).unwrap())
                .collect();
            d.ops[0].p.tab_pts = Some(tabs);
            let o = generate(&d, Units::Metric).unwrap();
            let centres = [at(20.15, 30.0), at(20.15, 210.0)];
            for (c, z) in centres.iter().zip(stock_after(&d, &o, &centres)) {
                assert!(
                    z >= -4.05,
                    "helix {helix}, leave {leave:?}: the manual tab at ({:.2}, {:.2}) is cut down to z = {z}",
                    c[0],
                    c[1]
                );
            }
        }
    }
}

/// The tool stood still at both ends of every tab while it went straight up or down at the plunge feed, and burnt the wood (seen on a real
/// cut). It now keeps moving along the path: up at the cutting feed, down no faster than the plunge feed.
#[test]
fn the_tool_never_stands_still_beside_a_tab() {
    use patiocnc_core::opkind::OpKind;
    for (shape, kind) in [
        (
            shapes::new_rect([30.0, 30.0], [90.0, 80.0], 0.0, None),
            OpKind::Outside,
        ),
        (
            shapes::new_circle([60.0, 60.0], 25.0, None),
            OpKind::Outside,
        ),
        (hexagon(), OpKind::Inside),
    ] {
        for leave in [None, Some(0.3)] {
            let d = tabbed(shape.clone(), kind, 3.0, false, leave);
            let out = generate(&d, Units::Metric).unwrap();
            let r = patiocnc_core::replay::replay(&out.lines, &d);
            let tool = d.tools.iter().find(|t| t.id == d.ops[0].p.tool).unwrap();
            // the cut is 6 mm deep and the tabs are 2 mm high
            let (top, bottom) = (-4.0, -6.0);
            let (mut up, mut down) = (0, 0);
            for m in r.moves.iter().filter(|m| m.cut) {
                let along = (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
                let rise = m.to[2] - m.from[2];
                if rise.abs() < 1e-6 || m.from[2].max(m.to[2]) > top + 1e-6 {
                    continue;
                }
                assert!(m.to[2] > bottom - 1e-6);
                if rise > 0.0 {
                    up += 1;
                    assert!(along > 1e-6, "{kind:?}: straight up at {:?}", m.from);
                    assert!((m.feed - tool.feed).abs() < 0.1, "up at {}", m.feed);
                } else if along > 1e-6 {
                    down += 1;
                    let z = m.feed * -rise / along.hypot(rise);
                    assert!(z < tool.plunge * 1.02, "{kind:?}: {z} mm/min down");
                }
                // no steeper than 1 in 3 with room enough (short moves: the text is rounded to 0.001 mm)
                assert!(
                    along < 0.1 || rise.abs() / along < 0.35,
                    "{:?} {:?}",
                    m.from,
                    m.to
                );
            }
            assert!(up > 0 && down > 0, "{kind:?}: {up} up, {down} down");
            // straight down only where a pass starts, never at each tab
            let straight = |m: &&patiocnc_core::toolpath::Move| {
                m.cut && m.from[..2] == m.to[..2] && m.from[2] <= top + 1e-6 && m.to[2] < m.from[2]
            };
            let plunges = r.moves.iter().filter(straight).count();
            assert!(
                plunges <= 2,
                "{kind:?}: {plunges} plunges below the tabs' top"
            );
        }
    }
}
