//! The floor's budget, ring and raster candidates, and what they leave.
use super::*;
use crate::model::Tool;

fn sharp_vbit(angle: f64, dia: f64) -> (Tool, ToolGeo) {
    let t = Tool {
        id: "v".into(),
        name: format!("{angle} deg V-bit"),
        sys: "mm".into(),
        shape: "vbit".into(),
        angle,
        flutes: 2,
        dia,
        rpm: 16000.0,
        feed: 1200.0,
        plunge: 400.0,
        so: 40.0,
        pd: 2.0,
        notes: String::new(),
        tip: 0.0,
        arc: 0.0,
        concave: false,
        flute: 0.0,
        shank: 0.0,
        stick: 0.0,
        color: None,
        number: None,
        length_offset: None,
    };
    let g = ToolGeo::new(&t);
    (t, g)
}

#[test]
fn stepover_derived_from_cutter_geometry_and_rejects_infeasible_strict_cusp() {
    // 90 deg (tn = 1.0): default full = 0.24 mm, residual = 0.13 mm.
    let (t90, g90) = sharp_vbit(90.0, 16.0);
    let s_full_90 = derive_floor_step(&g90, &t90, 2.0, false, None, 0).unwrap();
    let s_res_90 = derive_floor_step(&g90, &t90, 2.0, true, None, 0).unwrap();
    assert!((s_full_90 - 0.24).abs() < 1e-6);
    assert!((s_res_90 - 0.13).abs() < 1e-6);

    // 120 deg (tn = sqrt(3) = 1.732): default full = 2 * 0.12 * 1.732 = 0.4157 mm (not throttled to 0.30!).
    let (t120, g120) = sharp_vbit(120.0, 24.0);
    let s_full_120 = derive_floor_step(&g120, &t120, 2.0, false, None, 0).unwrap();
    assert!(
        s_full_120 > 0.41 && s_full_120 < 0.42,
        "120 deg full stepover: {s_full_120}"
    );

    // 10 deg (tn = 0.0875): default full = 0.021 mm; strict requested cusp 0.02 mm needs 0.00297 mm -> MUST refuse!
    let (t10, g10) = sharp_vbit(10.0, 6.0);
    let s_full_10 = derive_floor_step(&g10, &t10, 2.0, false, None, 0).unwrap();
    assert!((s_full_10 - 2.0 * 0.12 * g10.tn).abs() < 1e-6);
    let err = derive_floor_step(&g10, &t10, 2.0, false, Some(0.02), 0).unwrap_err();
    let GenError::Failed(msg) = err else {
        panic!("expected actionable GenError::Failed")
    };
    assert!(
        msg.contains("stepover") && msg.contains("flat clearing tool"),
        "{msg}"
    );
}

#[test]
fn connected_contours_and_raster_handle_island_safely() {
    let s = S as i64;
    // 40x24 outer with 10x8 central island.
    let outer: Path = vec![[0, 0], [40 * s, 0], [40 * s, 24 * s], [0, 24 * s]];
    let island: Path = vec![
        [15 * s, 8 * s],
        [15 * s, 16 * s],
        [25 * s, 16 * s],
        [25 * s, 8 * s],
    ];
    let region = vec![outer, island];
    let (tool, geo) = sharp_vbit(90.0, 16.0);
    let zmax = 1.5;
    let boundary = Boundary::new(&region);
    let floor = off_raw(&region, -geo.r_at(zmax) * S);
    let cancel = Cancel::never();
    // the floor's perimeter, as `prepare` cuts it
    let walls: Vec<VPath> = floor
        .iter()
        .filter_map(|p| {
            let cp = boundary
                .floor_path(&path_f(p, false, true), &geo, zmax, &cancel)
                .unwrap()?;
            Some(VPath::with_role(cp, PathRole::WallPerimeter, false))
        })
        .collect();
    let strats = prepare_floor_strategies(
        &floor,
        &[],
        &walls,
        false,
        None,
        &boundary,
        &geo,
        &tool,
        zmax,
        false,
        0,
        &cancel,
    )
    .unwrap();
    assert!(
        strats.candidates.len() >= 2,
        "must produce both connected contour and raster candidates"
    );
    for cand in &strats.candidates {
        for vp in cand {
            for w in vp.points.windows(2) {
                assert!(
                    boundary.permits_flat([w[0][0], w[0][1]], [w[1][0], w[1][1]], geo.r_at(zmax)),
                    "floor candidate segment must never violate island boundary"
                );
            }
        }
    }
}

/// Every candidate holds the floor by its own paths, the raster too: beside any of them at most the specks of the
/// passes' own thinning are left.
#[test]
fn every_candidate_leaves_no_sliver_of_its_own() {
    // three lobes: rings pinch off in them, and a raster's lines end along their curved sides
    let region: Vec<Path> = vec![(0..240)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 240.0;
            let r = 20.0 * (1.0 + 0.3 * (3.0 * a).cos()) * S;
            [(r * a.cos()) as i64, (r * a.sin()) as i64]
        })
        .collect()];
    let (tool, geo) = sharp_vbit(90.0, 16.0);
    let zmax = 3.0;
    let boundary = Boundary::new(&region);
    let floor = off_raw(&region, -geo.r_at(zmax) * S);
    let cancel = Cancel::never();
    let walls: Vec<VPath> = floor
        .iter()
        .filter_map(|p| {
            let cp = boundary
                .floor_path(&path_f(p, false, true), &geo, zmax, &cancel)
                .unwrap()?;
            Some(VPath::with_role(cp, PathRole::WallPerimeter, false))
        })
        .collect();
    let strats = prepare_floor_strategies(
        &floor,
        &[],
        &walls,
        false,
        None,
        &boundary,
        &geo,
        &tool,
        zmax,
        false,
        0,
        &cancel,
    )
    .unwrap();
    assert!(strats.candidates.len() >= 2);
    let step = derive_floor_budget(&geo, &tool, zmax, false, None, 0)
        .unwrap()
        .step_mm;
    let sl = sliver::Ctx {
        reach: step / 2.0,
        boundary: &boundary,
        geo: &geo,
        zmax,
        rev: false,
        cancel: &cancel,
    };
    for (i, cand) in strats.candidates.iter().enumerate() {
        let cut = walls.iter().chain(cand).map(|p| &p.points);
        let left = sliver::passes(&floor, cut, &sl).unwrap();
        let worst = left.iter().map(sliver::Pass::len).fold(0.0, f64::max);
        assert!(worst < 0.005, "candidate {i}: a sliver of {worst} mm");
    }
}
