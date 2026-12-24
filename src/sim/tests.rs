//! Unit tests of the material-removal simulation.
use super::*;
use crate::toolpath::ShapeKind;
use crate::{generate, shapes, Units};

fn proj() -> ProjectData {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 40.0;
    d.stock.h = 30.0;
    d.stock.t = 10.0;
    d.ops.push(crate::model::Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p: shapes::default_op_params(&d.tools[0].id),
    });
    d.ops[0].p.kind = OpKind::Pocket;
    d.ops[0].p.depth = 3.0;
    d.oid = 1;
    d.act = crate::ids::OperationId::from_wire(1);
    d.loops.push(shapes::new_rect(
        [10.0, 10.0],
        [30.0, 20.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    f.data
}

#[test]
fn pocket_is_cut_to_depth_only_inside() {
    let d = proj();
    let out = generate(&d, Units::Metric).unwrap();
    let mut s = Sim::new(&d, 40_000);
    s.advance(&out.moves, out.moves.len());
    let ix = (20.0 / s.cell) as usize;
    let iy = (15.0 / s.cell) as usize;
    assert!((s.at(ix, iy) + 3.0).abs() < 0.02, "floor {}", s.at(ix, iy));
    assert_eq!(s.at(1, 1), 0.0);
    assert_eq!(s.at(s.nx - 2, s.ny - 2), 0.0);
    assert!(!s.through(ix, iy));
}

#[test]
fn scrubbing_back_restores_material() {
    let d = proj();
    let out = generate(&d, Units::Metric).unwrap();
    let mut s = Sim::new(&d, 40_000);
    s.advance(&out.moves, out.moves.len());
    s.advance(&out.moves, 0);
    assert!(s.z.iter().all(|&v| v == 0.0));
}

#[test]
fn going_back_starts_from_a_kept_copy_and_gives_the_same_surface() {
    let d = proj();
    let out = generate(&d, Units::Metric).unwrap();
    let n = out.moves.len();
    assert!(n > 20, "{n} moves");
    let mut s = Sim::new(&d, 40_000);
    s.advance(&out.moves, n);
    assert!(s.checkpoint_count() >= 4, "{} copies", s.checkpoint_count());
    // the surface half way, made straight from the top
    let mut fresh = Sim::new(&d, 40_000);
    fresh.advance(&out.moves, n / 2);
    // going back from the end does not start from the uncut stock: it starts at the nearest copy and replays only what is left
    s.rewind(n / 2);
    assert!(s.done > 0 && s.done <= n / 2, "rewound to {}", s.done);
    s.advance(&out.moves, n / 2);
    assert_eq!(s.done, n / 2);
    assert_eq!(s.z, fresh.z, "the same surface as a replay from the top");
    // back and forth again, and within a move: still the same as replaying from the top
    s.advance(&out.moves, n);
    s.advance(&out.moves, n / 3);
    let mut third = Sim::new(&d, 40_000);
    third.advance(&out.moves, n / 3);
    assert_eq!(s.z, third.z);
    let cut = (0..n).find(|&i| out.moves[i].cut && i > n / 3).unwrap();
    s.advance(&out.moves, cut);
    s.advance_into(&out.moves, 0.8);
    s.advance_into(&out.moves, 0.3);
    let mut part = Sim::new(&d, 40_000);
    part.advance(&out.moves, cut);
    part.advance_into(&out.moves, 0.3);
    assert_eq!(
        (s.done, &s.z),
        (part.done, &part.z),
        "going back inside a move cuts it again to the new place"
    );
}

#[test]
fn the_level_sweep_equals_stamping_the_cutter_all_along_the_stretch() {
    // a 90 degree V-bit: a shallow cut only reaches a few mm from the stretch (the sweep is cut down to that), a deep one the whole cone
    let mut d = shapes::blank_project().data;
    d.stock.w = 60.0;
    d.stock.h = 40.0;
    d.stock.t = 30.0;
    let mut v = d.tools.iter().find(|t| t.shape == "vbit").unwrap().clone();
    v.id = "v".into();
    v.angle = 90.0;
    v.dia = 20.0;
    d.tools.push(v);
    let mut p = shapes::default_op_params("v");
    p.kind = OpKind::VCarve;
    p.depth = 5.0;
    d.ops.push(crate::model::Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 2;
    d.act = crate::ids::OperationId::from_wire(1);
    for z in [-0.4, -3.0, -9.5, -14.0] {
        let mut a = Sim::new(&d, 60_000);
        let mut b = Sim::new(&d, 60_000);
        let (p0, p1) = ([10.0, 12.0], [42.0, 25.0]);
        a.band().stamp_level(0, p0, p1, z);
        let n = 3000;
        for i in 0..=n {
            let f = i as f64 / n as f64;
            b.band().stamp(
                0,
                p0[0] + (p1[0] - p0[0]) * f,
                p0[1] + (p1[1] - p0[1]) * f,
                z,
            );
        }
        let worst =
            a.z.iter()
                .zip(&b.z)
                .map(|(x, y)| (x - y).abs())
                .fold(0.0_f32, f32::max);
        assert!(
            worst < 0.02,
            "z {z}: the sweep differs from stamping by {worst}"
        );
        assert!(a.z.iter().any(|&x| x < 0.0), "z {z}: something is cut");
    }
}

#[test]
fn a_wall_stands_at_the_cutter_rim_even_on_a_coarse_grid() {
    // a coarse grid (as a whole sheet gets in the 3D view): a cutter's wall used to be smeared 1.5 cells outwards, so every pass
    // looked chamfered and the cut looked wider than the cutter
    let mut d = proj();
    d.stock.w = 100.0;
    d.stock.h = 50.0;
    d.stock.t = 20.0;
    for cells in [2_000, 20_000, 200_000] {
        let mut s = Sim::new(&d, cells);
        let (r, c) = (s.tool_radius(0), s.cell);
        s.band().stamp_level(0, [10.0, 25.0], [90.0, 25.0], -6.0);
        let ix = (50.0 / c) as usize;
        // walk out from the slot's middle: the surface reaches half the depth within a quarter cell of the rim
        let ys: Vec<(f64, f64)> = (0..s.ny)
            .map(|iy| (iy as f64 * c - 25.0, s.at(ix, iy) as f64))
            .filter(|&(y, _)| y >= 0.0)
            .collect();
        let i = ys.iter().position(|&(_, h)| h > -3.0).unwrap();
        let (y0, h0) = ys[i - 1];
        let (y1, h1) = ys[i];
        let mid = y0 + (y1 - y0) * (-3.0 - h0) / (h1 - h0);
        assert!(
            (mid - r).abs() <= c * 0.3,
            "cell {c}: the wall's middle is at {mid}, the rim at {r}"
        );
        // stock more than half a cell outside the rim is untouched, more than half a cell inside it is cut to depth
        for &(y, h) in &ys {
            if y > r + c * 0.5 + 1e-9 {
                assert_eq!(h, 0.0, "cell {c}: cut at {y}, outside the rim {r}");
            } else if y < r - c * 0.5 - 1e-9 {
                assert_eq!(
                    h, -6.0,
                    "cell {c}: not cut to depth at {y}, inside the rim {r}"
                );
            }
        }
    }
}

/// A small pocket in the middle of a big sheet.
fn small_design_on_a_big_sheet() -> ProjectData {
    let mut d = proj();
    d.stock.w = 1200.0;
    d.stock.h = 600.0;
    d.loops.clear();
    d.loops.push(shapes::new_rect(
        [500.0, 300.0],
        [520.0, 312.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    d
}

#[test]
fn a_small_design_on_a_big_sheet_gets_a_fine_grid_over_only_what_is_cut() {
    let d = small_design_on_a_big_sheet();
    let out = generate(&d, Units::Metric).unwrap();
    let lim = GridLimits {
        cells: 200_000,
        side: 4096,
        finest: 0.05,
        work: f64::INFINITY,
    };
    let whole = Sim::new(&d, lim.cells);
    let mut s = Sim::for_moves(&d, &out.moves, &[], lim);
    assert!(
        s.cell < whole.cell / 10.0,
        "cells of {} mm over the design, {} over the sheet",
        s.cell,
        whole.cell
    );
    s.advance(&out.moves, out.moves.len());
    let at = |s: &Sim, x: f64, y: f64| {
        s.at(
            ((x - s.ox) / s.cell).round() as usize,
            ((y - s.oy) / s.cell).round() as usize,
        )
    };
    assert!(
        (at(&s, 510.0, 306.0) + 3.0).abs() < 0.02,
        "the pocket is cut to depth"
    );
    // the grid reaches past everything cut: its border is uncut stock
    let border = (0..s.nx)
        .flat_map(|ix| [(ix, 0), (ix, s.ny - 1)])
        .chain((0..s.ny).flat_map(|iy| [(0, iy), (s.nx - 1, iy)]));
    assert!(border.into_iter().all(|(ix, iy)| s.at(ix, iy) == 0.0));
    assert!(
        s.ox > 400.0 && s.ox + s.nx as f64 * s.cell < 600.0,
        "only the design is covered"
    );
}

#[test]
fn a_long_program_gets_coarser_cells_so_it_is_cut_in_reasonable_time() {
    let d = small_design_on_a_big_sheet();
    let out = generate(&d, Units::Metric).unwrap();
    let free = GridLimits {
        cells: 4_000_000,
        side: 4096,
        finest: 0.05,
        work: f64::INFINITY,
    };
    let fine = Sim::for_moves(&d, &out.moves, &[], free);
    assert_eq!(fine.cell, 0.05, "a small job gets the finest cells");
    let cuts: Vec<_> = out
        .moves
        .iter()
        .filter(|m| m.cut && m.from[2].min(m.to[2]) <= 0.0)
        .map(|m| {
            (
                fine.tool_radius(m.slot()),
                (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]),
                (m.to[2] - m.from[2]).abs(),
            )
        })
        .collect();
    let budget = sweep_work(&cuts, 0.05) / 10.0;
    let s = Sim::for_moves(
        &d,
        &out.moves,
        &[],
        GridLimits {
            work: budget,
            ..free
        },
    );
    assert!(s.cell > 0.1, "cells of {} mm", s.cell);
    let w = sweep_work(&cuts, s.cell);
    assert!(
        w <= budget && w > budget * 0.95,
        "{w} visits for a budget of {budget}"
    );
    // the work estimate is that of the cutting: cut with the coarser cells, the pocket is the same
    let mut s = s;
    s.advance(&out.moves, out.moves.len());
    let (ix, iy) = (
        ((510.0 - s.ox) / s.cell).round() as usize,
        ((306.0 - s.oy) / s.cell).round() as usize,
    );
    assert!((s.at(ix, iy) + 3.0).abs() < 0.02);
}

#[test]
fn a_grid_over_part_of_the_stock_cuts_the_same_as_one_over_all_of_it() {
    // the same cells (forced by `finest`): the grid points of the part are grid points of the whole, with the same heights
    let mut d = small_design_on_a_big_sheet();
    (d.stock.w, d.stock.h) = (300.0, 200.0);
    d.loops[0] = shapes::new_rect(
        [140.0, 90.0],
        [160.0, 102.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    );
    let out = generate(&d, Units::Metric).unwrap();
    let lim = GridLimits {
        cells: 2_000_000,
        side: usize::MAX,
        finest: 0.25,
        work: f64::INFINITY,
    };
    let mut part = Sim::for_moves(&d, &out.moves, &[], lim);
    let mut whole = Sim::over(&d, [0.0, 0.0, d.stock.w, d.stock.h], lim);
    assert_eq!(part.cell, whole.cell);
    part.advance(&out.moves, out.moves.len());
    whole.advance(&out.moves, out.moves.len());
    let (dx, dy) = (
        (part.ox / part.cell).round() as usize,
        (part.oy / part.cell).round() as usize,
    );
    let mut cut = 0;
    for iy in 0..whole.ny {
        for ix in 0..whole.nx {
            let inside = (dx..dx + part.nx).contains(&ix) && (dy..dy + part.ny).contains(&iy);
            let want = if inside {
                part.at(ix - dx, iy - dy)
            } else {
                0.0
            };
            assert_eq!(whole.at(ix, iy), want, "grid point {ix}, {iy}");
            cut += usize::from(want < 0.0);
        }
    }
    assert!(cut > 1000, "{cut} grid points cut");
}

#[test]
fn the_changed_grid_points_are_reported_for_a_partial_upload() {
    let d = proj();
    let out = generate(&d, Units::Metric).unwrap();
    let mut s = Sim::new(&d, 40_000);
    assert_eq!(
        s.take_dirty(),
        Some([0, 0, s.nx - 1, s.ny - 1]),
        "a new grid is sent whole"
    );
    assert_eq!(s.take_dirty(), None);
    let n = out.moves.len();
    for upto in [n / 4, n / 2, n] {
        let before = s.z.clone();
        s.advance(&out.moves, upto);
        let d = s.take_dirty().expect("something was cut");
        let mut changed = 0;
        for iy in 0..s.ny {
            for ix in 0..s.nx {
                if s.at(ix, iy) != before[iy * s.nx + ix] {
                    changed += 1;
                    assert!(
                        (d[0]..=d[2]).contains(&ix) && (d[1]..=d[3]).contains(&iy),
                        "{ix}, {iy} changed outside {d:?}"
                    );
                }
            }
        }
        assert!(changed > 0);
        let rect = s.heights_in(d);
        assert_eq!(rect.len(), (d[2] + 1 - d[0]) * (d[3] + 1 - d[1]));
        assert_eq!(rect[0], s.at(d[0], d[1]));
        assert_eq!(*rect.last().unwrap(), s.at(d[2], d[3]));
    }
    // going back sends the whole grid again
    s.advance(&out.moves, n / 3);
    assert_eq!(s.take_dirty(), Some([0, 0, s.nx - 1, s.ny - 1]));
}

#[test]
fn vbit_profile_rises_with_radius() {
    let g = ToolGeo {
        r: 3.0,
        shape: ShapeKind::VBit,
        cone: true,
        tn: 1.0,
        z_full: 3.0,
        rt: 0.0,
        arc: 0.0,
        concave: false,
    };
    assert_eq!(rise(&g, 0.0), 0.0);
    assert!((rise(&g, 2.0) - 2.0).abs() < 1e-9);
    assert!(rise(&g, 3.5).is_infinite());
}

#[test]
fn a_move_is_cut_progressively() {
    let d = proj();
    let out = generate(&d, Units::Metric).unwrap();
    // the longest cutting move
    let k = (0..out.moves.len())
        .filter(|&i| out.moves[i].cut)
        .max_by(|&a, &b| {
            let len =
                |m: &Move| ((m.to[0] - m.from[0]).powi(2) + (m.to[1] - m.from[1]).powi(2)).sqrt();
            len(&out.moves[a]).partial_cmp(&len(&out.moves[b])).unwrap()
        })
        .unwrap();
    let cut = |s: &Sim| s.z.iter().map(|&v| (-v * 100.0) as i64).sum::<i64>();
    let mut s = Sim::new(&d, 100_000);
    s.advance(&out.moves, k);
    let c0 = cut(&s);
    s.advance_into(&out.moves, 0.5);
    let c1 = cut(&s);
    s.advance_into(&out.moves, 1.0);
    let c2 = cut(&s);
    assert!(c0 < c1 && c1 < c2, "{c0} {c1} {c2}");
    // and the result matches cutting the whole move at once
    let mut t = Sim::new(&d, 100_000);
    t.advance(&out.moves, k + 1);
    assert_eq!(cut(&t), c2);
    // going back within the move stays at this move (no replay from the top) and leaves it cut as far as asked
    s.advance_into(&out.moves, 0.2);
    let mut u = Sim::new(&d, 100_000);
    u.advance(&out.moves, k);
    u.advance_into(&out.moves, 0.2);
    assert_eq!((s.done, cut(&s)), (k, cut(&u)));
}

#[test]
fn seeking_the_same_place_again_does_no_work() {
    let d = proj();
    let out = generate(&d, Units::Metric).unwrap();
    let n = out.moves.len();
    // a cutting move far from any kept copy of the surface, so going back to one would replay many moves
    let k = (n / 2..n).find(|&i| out.moves[i].cut).unwrap();
    let mut s = Sim::new(&d, 100_000);
    assert!(s.seek(&out.moves, k, 0.4, None));
    let (done, rev, replayed, z) = (s.done, s.rev, s.replayed, s.z.clone());
    // a paused view asks for the same place every frame: nothing is cut again, with or without a budget
    for _ in 0..3 {
        assert!(s.seek(&out.moves, k, 0.4, Some(std::time::Duration::ZERO)));
    }
    assert_eq!((s.done, s.rev, s.replayed), (done, rev, replayed));
    assert!(s.z == z);
    // a slow playback moves on within the same move: only the new stretch is cut
    assert!(s.seek(&out.moves, k, 0.7, Some(std::time::Duration::ZERO)));
    assert_eq!((s.done, s.replayed), (k, replayed));
    let mut t = Sim::new(&d, 100_000);
    t.advance(&out.moves, k);
    t.advance_into(&out.moves, 0.7);
    assert!(s.z == t.z);
    // going back within the move still gives the surface of that place
    assert!(s.seek(&out.moves, k, 0.2, None));
    let mut u = Sim::new(&d, 100_000);
    u.advance(&out.moves, k);
    u.advance_into(&out.moves, 0.2);
    assert_eq!(s.done, k);
    assert!(s.z == u.z);
}

#[test]
fn inlay_pocket_and_plug_have_matching_slopes() {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 80.0;
    d.stock.h = 40.0;
    d.stock.t = 12.0;
    let vbit = d
        .tools
        .iter()
        .find(|t| t.shape == "vbit" && t.angle == 60.0)
        .unwrap()
        .id
        .clone();
    let flat = d
        .tools
        .iter()
        .find(|t| t.shape == "flat" && t.dia < 3.5)
        .unwrap()
        .id
        .clone();
    for (id, kind) in [(1, "inlay"), (2, "plug")] {
        let mut p = shapes::default_op_params(&vbit);
        p.kind = crate::opkind::OpKind::parse(kind).unwrap();
        p.depth = 3.0;
        p.tool2 = Some(flat.clone());
        d.ops.push(crate::model::Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(id).unwrap(),
            p,
        });
    }
    d.oid = 2;
    d.act = crate::ids::OperationId::from_wire(1);
    d.loops.push(shapes::new_rect(
        [10.0, 10.0],
        [30.0, 30.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    d.loops.push(shapes::new_rect(
        [50.0, 10.0],
        [70.0, 30.0],
        0.0,
        crate::ids::OperationId::from_wire(2),
    ));
    let out = generate(&f.data, Units::Metric).unwrap();
    assert!(
        out.moves.iter().any(|m| m.role == ToolRole::Second),
        "the flat end mill takes part"
    );
    let mut s = Sim::new(&f.data, 200_000);
    s.advance(&out.moves, out.moves.len());
    let h =
        |x: f64, y: f64| s.at((x / s.cell).round() as usize, (y / s.cell).round() as usize) as f64;
    let tn = (30.0_f64).to_radians().tan();
    // pocket: flat floor 3 mm deep, walls sloping at the V-bit's angle
    assert!(
        (h(20.0, 20.0) + 3.0).abs() < 0.05,
        "floor {}",
        h(20.0, 20.0)
    );
    assert!(
        (h(11.0, 20.0) + 1.0 / tn).abs() < 0.2,
        "wall {} vs {}",
        h(11.0, 20.0),
        -1.0 / tn
    );
    assert!(h(5.0, 20.0).abs() < 1e-6, "outside the pocket is untouched");
    // plug: top of the boss is the original surface, walls slope the same way; with 0.3 mm of room under it the plug is
    // as large as the drawing 2.7 mm under its top
    assert!(h(60.0, 20.0).abs() < 0.05, "boss top {}", h(60.0, 20.0));
    let want = 1.0 / tn - 2.7;
    assert!(
        (h(51.0, 20.0) - want).abs() < 0.2,
        "boss wall {} vs {}",
        h(51.0, 20.0),
        want
    );
    // the plug is cut free of the stock around its base
    assert!(s.through(
        (49.0 / s.cell).round() as usize,
        (20.0 / s.cell).round() as usize
    ));
    assert!(h(40.0, 20.0).abs() < 1e-6, "between the two is untouched");
}

/// A V-carve of a slot `w` mm wide with the given tool; returns the depth reached on its centre line.
fn carve_depth(tool: crate::model::Tool, w: f64) -> f64 {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 40.0;
    d.stock.h = 30.0;
    d.stock.t = 10.0;
    let id = tool.id.clone();
    d.tools.push(tool);
    let mut p = shapes::default_op_params(&id);
    p.kind = OpKind::VCarve;
    p.depth = 5.0;
    d.ops.push(crate::model::Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 1;
    d.act = crate::ids::OperationId::from_wire(1);
    d.loops.push(shapes::new_rect(
        [5.0, 15.0 - w / 2.0],
        [35.0, 15.0 + w / 2.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    ));
    let out = generate(&f.data, Units::Metric).unwrap();
    let mut s = Sim::new(&f.data, 400_000);
    s.advance(&out.moves, out.moves.len());
    -(s.at(
        (20.0 / s.cell).round() as usize,
        (15.0 / s.cell).round() as usize,
    ) as f64)
}

fn tool(shape: &str, angle: f64, dia: f64, tip: f64) -> crate::model::Tool {
    let mut t = shapes::seed_tools().remove(0);
    t.id = "curved".into();
    t.shape = shape.into();
    t.angle = angle;
    t.dia = dia;
    t.tip = tip;
    if shape == "arc" {
        t.arc = angle;
    } // for arc bits `angle` carries the arc radius in these tests
    t
}

#[test]
fn a_tip_radius_makes_vcarve_troughs_rounder_and_shallower() {
    // slot 1 mm wide, 60 degree V-bit: sharp tip reaches 0.5 / tan(30) = 0.866 mm
    let sharp = carve_depth(tool("vbit", 60.0, 6.0, 0.0), 1.0);
    assert!((sharp - 0.866).abs() < 0.06, "sharp {sharp}");
    // with a 0.5 mm tip radius the same width is only 0.366 mm deep
    let round = carve_depth(tool("vbit", 60.0, 6.0, 0.5), 1.0);
    assert!((round - 0.366).abs() < 0.06, "rounded {round}");
    // a ball nose carves a round trough: 4 mm slot with a 6 mm ball: 3 - sqrt(9 - 4) = 0.764
    let ball = carve_depth(tool("ball", 60.0, 6.0, 0.0), 4.0);
    assert!((ball - 0.764).abs() < 0.06, "ball {ball}");
}

#[test]
fn arc_profile_bits_carve_round_and_flared_troughs() {
    // 6 mm bit, 10 mm arc, convex: a 4 mm slot is only 10 - sqrt(100 - 4) = 0.202 mm deep
    let convex = carve_depth(tool("arc", 10.0, 6.0, 0.0), 4.0);
    assert!((convex - 0.202).abs() < 0.06, "convex {convex}");
    // concave with the arc as tight as the bit allows (3 mm): at 2 mm out the edge is 3 - (3 - sqrt(9 - 1)) = 2.83 mm up
    let mut t = tool("arc", 3.0, 6.0, 0.0);
    t.concave = true;
    let concave = carve_depth(t, 4.0);
    assert!((concave - 2.828).abs() < 0.08, "concave {concave}");
}

#[test]
fn a_tight_convex_arc_leaves_a_flat_bottom_like_a_bull_nose() {
    // 12 mm bit with a 2 mm corner arc: flat bottom 8 mm across, quarter round beyond that
    let g = ToolGeo::new(&tool("arc", 2.0, 12.0, 0.0));
    assert!(
        g.rise(3.9).abs() < 1e-9
            && (g.rise(6.0) - 2.0).abs() < 1e-9
            && (g.z_full - 2.0).abs() < 1e-9
    );
    assert!((g.rise(5.0) - (2.0 - 3.0f64.sqrt())).abs() < 1e-9);
}

#[test]
fn tool_profile_and_its_inverse_agree() {
    let mut cc = tool("arc", 5.0, 6.0, 0.0);
    cc.concave = true;
    for t in [
        tool("arc", 10.0, 6.0, 0.0),
        tool("arc", 1.0, 6.0, 0.0),
        cc,
        tool("vbit", 60.0, 6.0, 0.0),
        tool("vbit", 60.0, 6.0, 0.8),
        tool("taper", 12.0, 3.0, 0.4),
        tool("ball", 60.0, 6.0, 0.0),
    ] {
        let g = ToolGeo::new(&t);
        for k in 1..20 {
            let rho = g.r * k as f64 / 20.0;
            let z = g.rise(rho);
            if z < 1e-9 {
                continue;
            } // a flat bottom has no single radius for height 0
            assert!(
                (g.r_at(z) - rho).abs() < 1e-6,
                "{} {rho}: {z} -> {}",
                t.shape,
                g.r_at(z)
            );
        }
        assert!(g.z_full > 0.0 && (g.r_at(g.z_full) - g.r).abs() < 1e-6);
    }
}

#[test]
fn diagonal_level_sweep_matches_stamping_for_flat_and_curved_tools() {
    let mut d = proj();
    d.stock.w = 80.0;
    d.stock.h = 80.0;
    d.stock.t = 20.0;
    // op 0 uses default flat end mill; add a bull-nose (tight convex arc) as op 1
    let mut bull = tool("arc", 1.5, 8.0, 0.0);
    bull.id = "bull".into();
    d.tools.push(bull);
    let mut p = shapes::default_op_params("bull");
    p.kind = OpKind::Pocket;
    p.depth = 4.0;
    d.ops.push(crate::model::Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(2).unwrap(),
        p,
    });
    for (slot, p0, p1, z) in [
        (0, [12.0, 15.0], [65.0, 62.0], -5.0),
        (0, [62.0, 14.0], [18.0, 66.0], -5.0),
        (3, [14.0, 20.0], [64.0, 58.0], -4.0),
    ] {
        let mut a = Sim::new(&d, 40_000);
        let mut b = Sim::new(&d, 40_000);
        a.band().stamp_level(slot, p0, p1, z);
        let n = 2000;
        for i in 0..=n {
            let f = i as f64 / n as f64;
            b.band().stamp(
                slot,
                p0[0] + (p1[0] - p0[0]) * f,
                p0[1] + (p1[1] - p0[1]) * f,
                z,
            );
        }
        let worst =
            a.z.iter()
                .zip(&b.z)
                .map(|(x, y)| (x - y).abs())
                .fold(0.0_f32, f32::max);
        assert!(worst < 0.02, "slot {slot}: diff {worst}");
        assert!(a.z.iter().any(|&v| v < -1.0));
    }
}

#[test]
fn coarsened_sub_grid_keeps_an_uncut_border() {
    let mut d = proj();
    d.stock.w = 100.0;
    d.stock.h = 100.0;
    d.loops[0] = shapes::new_rect(
        [45.0, 45.0],
        [55.0, 55.0],
        0.0,
        crate::ids::OperationId::from_wire(1),
    );
    let out = generate(&d, Units::Metric).unwrap();
    // force a coarse cell (~3 mm) on a small stock whose initial pad0 would only be ~1.15 mm
    let lim = GridLimits {
        cells: 4_000_000,
        side: 4096,
        finest: 0.05,
        work: 500.0,
    };
    let mut s = Sim::for_moves(&d, &out.moves, &[], lim);
    assert!(s.cell > 2.0, "expected coarse cells, got {}", s.cell);
    s.advance(&out.moves, out.moves.len());
    let border = (0..s.nx)
        .flat_map(|ix| [(ix, 0), (ix, s.ny - 1)])
        .chain((0..s.ny).flat_map(|iy| [(0, iy), (s.nx - 1, iy)]));
    assert!(
        border.into_iter().all(|(ix, iy)| s.at(ix, iy) == 0.0),
        "edge band clipped at grid border (cell {})",
        s.cell
    );
}

#[test]
fn hidden_operations_are_excluded_from_for_moves_bounds() {
    let mut d = small_design_on_a_big_sheet();
    let mut p = shapes::default_op_params(&d.tools[0].id);
    p.kind = OpKind::Pocket;
    p.depth = 3.0;
    d.ops.push(crate::model::Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(2).unwrap(),
        p,
    });
    d.oid = 2;
    // distant second operation near the opposite corner of the 1200x600 sheet
    d.loops.push(shapes::new_rect(
        [20.0, 20.0],
        [40.0, 40.0],
        0.0,
        crate::ids::OperationId::from_wire(2),
    ));
    let out = generate(&d, Units::Metric).unwrap();
    let lim = GridLimits {
        cells: 200_000,
        side: 4096,
        finest: 0.05,
        work: f64::INFINITY,
    };
    let both = Sim::for_moves(&d, &out.moves, &[false, false], lim);
    let only_first = Sim::for_moves(&d, &out.moves, &[false, true], lim);
    assert!(
        only_first.cell < both.cell / 5.0,
        "hiding distant op should refine cells: {} vs {}",
        only_first.cell,
        both.cell
    );
    assert!(only_first.ox > 400.0, "ox {}", only_first.ox);
}

#[test]
fn inside_cutter_sees_uncut_stock_outside_a_sub_grid() {
    let d = small_design_on_a_big_sheet();
    let out = generate(&d, Units::Metric).unwrap();
    let lim = GridLimits {
        cells: 200_000,
        side: 4096,
        finest: 0.05,
        work: f64::INFINITY,
    };
    let mut s = Sim::for_moves(&d, &out.moves, &[], lim);
    s.advance(&out.moves, out.moves.len());
    // (100, 100) is uncut stock well outside the simulated sub-grid (around 500, 300)
    let ex = s.inside_cutter(0, 100.0, 100.0, -3.0);
    assert!((ex - 3.0).abs() < 0.05, "expected 3 mm intrusion, got {ex}");
}

#[test]
fn grid_side_never_exceeds_limit() {
    let d = small_design_on_a_big_sheet();
    for side in [64, 512, 4096] {
        let lim = GridLimits {
            cells: 100_000_000,
            side,
            finest: 0.001,
            work: f64::INFINITY,
        };
        let s = Sim::over(&d, [13.7, 29.3, 1187.9, 571.1], lim);
        assert!(
            s.nx <= side && s.ny <= side,
            "side {side}: got {}x{}",
            s.nx,
            s.ny
        );
    }
}

/// Many moves at once are cut on several threads, one at a time on one: the surface, the changed points and the kept copies agree.
#[test]
fn cutting_on_many_threads_gives_the_same_surface_bit_for_bit() {
    let d = proj();
    let o = crate::generate(&d, crate::Units::Metric).unwrap();
    // the program over and over, a little further each time, so there is enough to share out
    let moves: Vec<Move> = (0..40)
        .flat_map(|k| {
            o.moves.iter().map(move |m| {
                let mut m = m.clone();
                for p in [&mut m.from, &mut m.to] {
                    p[0] += k as f64 * 0.3;
                    p[2] -= k as f64 * 0.02;
                }
                m
            })
        })
        .collect();
    let (mut one, mut all) = (Sim::new(&d, 90_000), Sim::new(&d, 90_000));
    let work = |m: &[Move]| m.iter().map(|m| all.work_of(m)).sum::<f64>();
    assert!(
        work(&moves) > 4.0 * PARALLEL_WORK
            && moves
                .iter()
                .all(|m| work(std::slice::from_ref(m)) < PARALLEL_WORK)
    );
    one.take_dirty();
    all.take_dirty();
    for i in 1..=moves.len() {
        one.advance(&moves, i);
    }
    all.advance(&moves, moves.len());
    assert!(all.z == one.z && all.z.iter().any(|&z| z < 0.0));
    assert_eq!(all.take_dirty(), one.take_dirty());
    assert_eq!(all.checkpoints.len(), one.checkpoints.len());
    assert!(all.checkpoints == one.checkpoints);
    assert_eq!(
        (all.rev, all.replayed, all.tip),
        (one.rev, one.replayed, one.tip)
    );
}

/// The walls of a groove follow the cutter's profile, not a staircase of table entries.
#[test]
fn a_groove_has_the_profile_of_its_cutter() {
    let any = crate::generate(&proj(), crate::Units::Metric)
        .unwrap()
        .moves[0]
        .clone();
    for (t, z) in [
        (tool("vbit", 30.0, 12.0, 0.0), -9.0),
        (tool("vbit", 90.0, 12.0, 0.0), -4.0),
        (tool("ball", 0.0, 12.0, 0.0), -5.0),
    ] {
        let g = ToolGeo::new(&t);
        let mut d = proj();
        d.stock.t = 20.0;
        d.tools[0] = Tool {
            id: d.tools[0].id.clone(),
            ..t
        };
        let mut m = any.clone();
        // off the grid points, and at an angle, so every distance from the axis occurs
        (m.cut, m.op, m.from, m.to) = (true, 0, [20.3, 20.1, z], [60.2, 33.7, z]);
        let mut sim = Sim::new(&d, 90_000);
        sim.advance(&[m.clone()], 1);
        let (ux, uy) = (m.to[0] - m.from[0], m.to[1] - m.from[1]);
        let l = ux.hypot(uy);
        let (mut worst, mut n) = (0.0_f64, 0);
        for iy in 0..sim.ny {
            for ix in 0..sim.nx {
                let q = [
                    ix as f64 * sim.cell - m.from[0],
                    iy as f64 * sim.cell - m.from[1],
                ];
                let along = (q[0] * ux + q[1] * uy) / l;
                let off = (q[0] * uy - q[1] * ux).abs() / l;
                // clear of the round ends, the rim's edge band and the stock's top
                if along < 0.0 || along > l || off > g.r * 0.8 || z + g.rise(off) > -0.3 {
                    continue;
                }
                worst = worst.max((sim.at(ix, iy) as f64 - z - g.rise(off)).abs());
                n += 1;
            }
        }
        assert!(n > 200, "{n} points");
        assert!(
            worst < 0.02 * sim.cell,
            "{} {}: {worst:.4} mm off with cells of {:.3}",
            g.shape.label(),
            g.r,
            sim.cell
        );
    }
}

/// A frame of the window gives the replay a few milliseconds: with a big cutter on a fine grid a handful of moves takes that long, so
/// the time is looked at again after that many, not after a fixed number of moves.
#[test]
fn heavy_moves_do_not_overrun_the_time_slice() {
    let any = crate::generate(&proj(), crate::Units::Metric)
        .unwrap()
        .moves[0]
        .clone();
    let mut d = proj();
    (d.stock.w, d.stock.h) = (600.0, 600.0);
    d.tools[0] = Tool {
        id: d.tools[0].id.clone(),
        ..tool("flat", 0.0, 60.0, 0.0)
    };
    // 300 passes over the whole width, one deeper than the other, so none is cheap
    let moves: Vec<Move> = (0..300)
        .map(|i| {
            let (y, z) = (30.0 + (i * 37 % 540) as f64, -0.01 * (i + 1) as f64);
            let mut m = any.clone();
            (m.cut, m.op, m.from, m.to) = (true, 0, [0.0, y, z], [600.0, y, z]);
            m
        })
        .collect();
    let mut sim = Sim::new(&d, 4_000_000);
    let slice = std::time::Duration::from_millis(1);
    assert!(!sim.advance_for(&moves, moves.len(), Some(slice)));
    assert!(sim.done < 32, "{} moves in a slice of 1 ms", sim.done);
}
