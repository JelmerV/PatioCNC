//! Unit tests of the Flute settings: the curves, the waves, the sampled points and the stored form.
use super::*;

fn flute(profile: Profile) -> Flute {
    Flute {
        profile,
        ..Flute::default()
    }
}

#[test]
fn curves_start_at_zero_and_end_at_one() {
    for c in Curve::ALL {
        assert!(c.at(0.0).abs() < 1e-12, "{c:?}");
        assert!((c.at(1.0) - 1.0).abs() < 1e-12, "{c:?}");
        assert!(c.at(0.5) > 0.0 && c.at(0.5) < 1.0);
    }
    // a round end is steep at the surface: halfway along it is already well past halfway down
    assert!(Curve::Round.at(0.5) > 0.8);
    assert!((Curve::Smooth.at(0.5) - 0.5).abs() < 1e-12);
}

#[test]
fn waves_start_where_they_say() {
    for s in Shape::ALL {
        for i in 0..200 {
            let x = i as f64 / 37.0;
            let (w, l) = (s.swing(x), s.lift(x));
            assert!((-1.0..=1.0).contains(&w), "{s:?} swing {w} at {x}");
            assert!((0.0..=1.0).contains(&l), "{s:?} lift {l} at {x}");
        }
        assert!(s.lift(0.0).abs() < 1e-12, "{s:?} starts at the bottom");
    }
    assert!(
        Shape::Sine.swing(0.0).abs() < 1e-12
            && Shape::Triangle.swing(0.0).abs() < 1e-12
            && Shape::Saw.swing(0.0).abs() < 1e-12
    );
    assert!(
        (Shape::Triangle.swing(0.25) - 1.0).abs() < 1e-12
            && (Shape::Triangle.swing(0.75) + 1.0).abs() < 1e-12
    );
    assert!(
        (Shape::Sine.lift(0.5) - 1.0).abs() < 1e-12
            && (Shape::Triangle.lift(0.5) - 1.0).abs() < 1e-12
    );
}

#[test]
fn a_constant_profile_keeps_the_depth() {
    let f = flute(Profile::Constant);
    for s in [0.0, 10.0, 50.0, 100.0] {
        assert_eq!(at(&f, s, 100.0, 3.0, 1.0, false), (3.0, 0.0));
    }
}

#[test]
fn a_ramp_goes_from_its_start_to_the_depth() {
    let f = flute(Profile::Ramp {
        start: 1.0,
        curve: Curve::Linear,
    });
    assert!((at(&f, 0.0, 100.0, 5.0, 1.0, false).0 - 1.0).abs() < 1e-12);
    assert!((at(&f, 50.0, 100.0, 5.0, 1.0, false).0 - 3.0).abs() < 1e-12);
    assert!((at(&f, 100.0, 100.0, 5.0, 1.0, false).0 - 5.0).abs() < 1e-12);
    // a ramp upwards: the start is the deepest point
    let up = flute(Profile::Ramp {
        start: 6.0,
        curve: Curve::Linear,
    });
    assert!((at(&up, 100.0, 100.0, 2.0, 1.0, false).0 - 2.0).abs() < 1e-12);
    assert_eq!(max_depth(&up, 2.0), 6.0);
}

#[test]
fn a_taper_comes_in_and_goes_out() {
    let f = flute(Profile::Taper {
        inl: 20.0,
        out: 10.0,
        curve: Curve::Linear,
    });
    let d = |s| at(&f, s, 100.0, 4.0, 1.0, false).0;
    assert!(d(0.0).abs() < 1e-12);
    assert!((d(10.0) - 2.0).abs() < 1e-12);
    assert!((d(20.0) - 4.0).abs() < 1e-12);
    assert!((d(60.0) - 4.0).abs() < 1e-12);
    assert!((d(95.0) - 2.0).abs() < 1e-12);
    assert!(d(100.0).abs() < 1e-12);
    // too short for both: they shrink in proportion and meet in the middle (2:1)
    let short = |s| at(&f, s, 15.0, 4.0, 1.0, false).0;
    assert!((short(10.0) - 4.0).abs() < 1e-9);
    assert!(short(0.0).abs() < 1e-12 && short(15.0).abs() < 1e-12);
}

#[test]
fn a_rise_lifts_from_the_profile_and_a_side_wave_swings_both_ways() {
    let f = Flute {
        profile: Profile::Constant,
        rise: Some(Wave {
            shape: Shape::Sine,
            amp: 1.0,
            len: 10.0,
            phase: 0.0,
        }),
        side: Some(Wave {
            shape: Shape::Triangle,
            amp: 2.0,
            len: 20.0,
            phase: 0.0,
        }),
        fit: false,
        ..Flute::default()
    };
    let (d0, o0) = at(&f, 0.0, 100.0, 3.0, 1.0, false);
    assert!((d0 - 3.0).abs() < 1e-12 && o0.abs() < 1e-12);
    let (d5, o5) = at(&f, 5.0, 100.0, 3.0, 1.0, false);
    assert!(
        (d5 - 2.0).abs() < 1e-12,
        "lifted by the full rise halfway through the wave: {d5}"
    );
    assert!(
        (o5 - 2.0).abs() < 1e-12,
        "a quarter of the zigzag: full left: {o5}"
    );
    assert!(
        (at(&f, 15.0, 100.0, 3.0, 1.0, false).1 + 2.0).abs() < 1e-12,
        "full right three quarters along"
    );
}

#[test]
fn fading_grows_the_waves_from_the_ends() {
    let f = Flute {
        profile: Profile::Constant,
        side: Some(Wave {
            shape: Shape::Square,
            amp: 2.0,
            len: 10.0,
            phase: 0.0,
        }),
        fade: Some(20.0),
        fit: false,
        ..Flute::default()
    };
    assert!(at(&f, 1.0, 100.0, 3.0, 1.0, false).1.abs() < 0.1);
    assert!((at(&f, 50.0 + 1.0, 100.0, 3.0, 1.0, false).1 - 2.0).abs() < 1e-12);
    assert!(at(&f, 99.0, 100.0, 3.0, 1.0, false).1.abs() < 0.1);
}

#[test]
fn fitting_makes_a_whole_number_of_the_longest_wave() {
    let f = Flute {
        side: Some(Wave {
            shape: Shape::Sine,
            amp: 1.0,
            len: 30.0,
            phase: 0.0,
        }),
        rise: Some(Wave {
            shape: Shape::Sine,
            amp: 1.0,
            len: 15.0,
            phase: 0.0,
        }),
        ..Flute::default()
    };
    let k = fit_scale(&f, 100.0);
    assert!(
        (100.0 / (30.0 * k) - 3.0).abs() < 1e-12,
        "three waves of 33.3 mm"
    );
    assert!(
        (100.0 / (15.0 * k) - 6.0).abs() < 1e-12,
        "the rise keeps its ratio"
    );
    assert_eq!(
        fit_scale(
            &Flute {
                fit: false,
                ..f.clone()
            },
            100.0
        ),
        1.0
    );
    assert_eq!(
        fit_scale(&Flute::default(), 100.0),
        1.0,
        "no wave: nothing to fit"
    );
    // shorter than one wave: one whole wave, squeezed
    assert!((fit_scale(&f, 10.0) * 30.0 - 10.0).abs() < 1e-12);
}

#[test]
fn a_straight_constant_line_stays_two_points() {
    let pts = sample(
        &[[0.0, 0.0], [100.0, 0.0]],
        false,
        &flute(Profile::Constant),
        false,
        2.0,
        0.5,
    )
    .unwrap();
    assert_eq!(pts, vec![[0.0, 0.0, 2.0], [100.0, 0.0, 2.0]]);
    // a linear taper only needs its corners
    let t = sample(
        &[[0.0, 0.0], [100.0, 0.0]],
        false,
        &flute(Profile::Taper {
            inl: 20.0,
            out: 30.0,
            curve: Curve::Linear,
        }),
        false,
        2.0,
        0.5,
    )
    .unwrap();
    assert_eq!(
        t,
        vec![
            [0.0, 0.0, 0.0],
            [20.0, 0.0, 2.0],
            [70.0, 0.0, 2.0],
            [100.0, 0.0, 0.0]
        ]
    );
}

#[test]
fn a_smooth_taper_is_sampled_at_the_step_and_keeps_the_corners() {
    let f = flute(Profile::Taper {
        inl: 10.0,
        out: 10.0,
        curve: Curve::Smooth,
    });
    let pts = sample(
        &[[0.0, 0.0], [50.0, 0.0], [50.0, 50.0]],
        false,
        &f,
        false,
        3.0,
        0.5,
    )
    .unwrap();
    assert!(
        pts.iter().any(|p| p[0] == 50.0 && p[1] == 0.0),
        "the corner is a point"
    );
    for w in pts.windows(2) {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        assert!(l <= 0.5 + 1e-9, "{l}");
    }
    assert!((pts.last().unwrap()[2]).abs() < 1e-12 && pts[0][2].abs() < 1e-12);
}

#[test]
fn a_zigzag_moves_left_of_the_direction_of_travel_first() {
    let f = Flute {
        profile: Profile::Constant,
        side: Some(Wave {
            shape: Shape::Triangle,
            amp: 1.0,
            len: 10.0,
            phase: 0.0,
        }),
        fit: true,
        ..Flute::default()
    };
    let pts = sample(&[[0.0, 0.0], [40.0, 0.0]], false, &f, false, 1.0, 0.5).unwrap();
    let at_x = |x: f64| pts.iter().find(|p| (p[0] - x).abs() < 1e-6).unwrap()[1];
    assert!((at_x(2.5) - 1.0).abs() < 1e-9, "left of +X is +Y");
    assert!((at_x(7.5) + 1.0).abs() < 1e-9);
    assert!(at_x(40.0).abs() < 1e-9, "fitted: ends back on the line");
}

#[test]
fn a_square_wave_jumps_on_a_point_of_its_own() {
    let f = Flute {
        profile: Profile::Constant,
        rise: Some(Wave {
            shape: Shape::Square,
            amp: 3.0,
            len: 10.0,
            phase: 0.0,
        }),
        ..Flute::default()
    };
    let pts = sample(&[[0.0, 0.0], [20.0, 0.0]], false, &f, false, 2.0, 0.5).unwrap();
    // up at 2.5 mm: two points there, at depth then lifted out of the stock
    let at25: Vec<f64> = pts
        .iter()
        .filter(|p| (p[0] - 2.5).abs() < 1e-6)
        .map(|p| p[2])
        .collect();
    assert_eq!(at25.len(), 2, "{at25:?}");
    assert!(
        (at25[0] - 2.0).abs() < 1e-9 && (at25[1] + 1.0).abs() < 1e-9,
        "{at25:?}"
    );
}

#[test]
fn a_closed_path_ends_where_it_starts() {
    let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let f = Flute {
        profile: Profile::Constant,
        side: Some(Wave {
            shape: Shape::Sine,
            amp: 1.0,
            len: 7.0,
            phase: 0.0,
        }),
        ..Flute::default()
    };
    let pts = sample(&sq, true, &f, false, 1.0, 0.5).unwrap();
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9 && (a[2] - b[2]).abs() < 1e-9);
}

#[test]
fn too_many_points_is_refused() {
    let f = Flute {
        profile: Profile::Constant,
        side: Some(Wave {
            shape: Shape::Sine,
            amp: 1.0,
            len: 0.001,
            phase: 0.0,
        }),
        fit: false,
        ..Flute::default()
    };
    assert!(matches!(
        sample(&[[0.0, 0.0], [1000.0, 0.0]], false, &f, false, 1.0, 0.5),
        Err(SampleError::TooMany(_))
    ));
}

#[test]
fn patterns_are_recognised_until_changed() {
    for p in Pattern::ALL {
        let (rise, side) = p.waves(3.0, 6.0);
        let mut f = Flute {
            rise,
            side,
            ..Flute::default()
        };
        assert_eq!(Pattern::of(&f, 3.0, 6.0), Some(p));
        if let Some(w) = f.side.as_mut().or(f.rise.as_mut()) {
            w.amp += 0.5;
            assert_eq!(
                Pattern::of(&f, 3.0, 6.0),
                None,
                "{p:?} changed by hand is custom"
            );
        }
    }
    // the stitch is lifted out of the stock where it crosses the line and at full depth at its far points
    let (rise, side) = Pattern::Stitch.waves(3.0, 6.0);
    let f = Flute {
        profile: Profile::Constant,
        rise,
        side,
        fit: false,
        ..Flute::default()
    };
    let (d0, o0) = at(&f, 0.0, 1000.0, 3.0, 1.0, false);
    assert!(d0 < 0.0 && o0.abs() < 1e-9, "{d0} {o0}");
    let q = side.unwrap().len / 4.0;
    let (dq, oq) = at(&f, q, 1000.0, 3.0, 1.0, false);
    assert!(
        (dq - 3.0).abs() < 1e-9 && (oq - side.unwrap().amp).abs() < 1e-9,
        "{dq} {oq}"
    );
}

#[test]
fn the_preview_length_is_the_longest_path_of_the_operation() {
    let mut d = crate::shapes::blank_project().data;
    assert_eq!(
        longest_path(&d, OperationId::from_wire(1).unwrap()),
        100.0,
        "no shapes: 100 mm"
    );
    let line = |x1: i64, ops: Vec<OperationId>, c: u8| crate::model::LoopData {
        pts: crate::model::Points::new(vec![0, 0, x1, 0]),
        ops,
        c,
        ..serde_json::from_str("{\"pts\":[]}").unwrap()
    };
    d.loops
        .push(line(30_000, vec![OperationId::from_wire(1).unwrap()], 0));
    d.loops
        .push(line(80_000, vec![OperationId::from_wire(2).unwrap()], 0));
    assert!((longest_path(&d, OperationId::from_wire(1).unwrap()) - 30.0).abs() < 1e-9);
    let mut sq = line(10_000, vec![OperationId::from_wire(1).unwrap()], 1);
    sq.pts = crate::model::Points::new(vec![0, 0, 40_000, 0, 40_000, 40_000, 0, 40_000]);
    d.loops.push(sq);
    assert!(
        (longest_path(&d, OperationId::from_wire(1).unwrap()) - 160.0).abs() < 1e-9,
        "a closed path counts its closing edge"
    );
}

#[test]
fn settings_round_trip_with_short_keys() {
    let f = Flute {
        profile: Profile::Taper {
            inl: 15.0,
            out: 25.0,
            curve: Curve::Round,
        },
        rise: Some(Wave {
            shape: Shape::Square,
            amp: 2.0,
            len: 8.0,
            phase: 90.0,
        }),
        side: None,
        fit: false,
        center: false,
        fade: Some(5.0),
        alt: true,
        flip: vec![ObjectId::from_wire(4)],
        turned: vec![],
    };
    let json = serde_json::to_string(&f).unwrap();
    assert!(
        json.contains("\"mode\":\"taper\"")
            && json.contains("\"in\":15.0")
            && json.contains("\"curve\":\"round\""),
        "{json}"
    );
    assert_eq!(serde_json::from_str::<Flute>(&json).unwrap(), f);
    // everything left out is the default
    assert_eq!(
        serde_json::from_str::<Flute>("{}").unwrap(),
        Flute::default()
    );
    assert!(
        serde_json::from_str::<Flute>(r#"{"profile":{"mode":"spiral"}}"#).is_err(),
        "an unknown mode is refused"
    );
}

#[test]
fn a_flipped_path_reads_its_depth_from_the_other_end_and_keeps_its_pattern() {
    for profile in [
        Profile::Taper {
            inl: 10.0,
            out: 40.0,
            curve: Curve::Round,
        },
        Profile::Taper {
            inl: 80.0,
            out: 120.0,
            curve: Curve::Linear,
        },
        Profile::Ramp {
            start: 0.5,
            curve: Curve::Smooth,
        },
    ] {
        let mut f = flute(profile);
        f.side = Some(Wave {
            shape: Shape::Saw,
            amp: 2.0,
            len: 17.0,
            phase: 30.0,
        });
        let len = 100.0;
        for i in 0..=50 {
            let s = len * f64::from(i) / 50.0;
            let (here, turned) = (
                at(&f, s, len, 3.0, 1.0, false),
                at(&f, s, len, 3.0, 1.0, true),
            );
            let far = at(&f, len - s, len, 3.0, 1.0, false);
            assert!((turned.0 - far.0).abs() < 1e-9, "the depth at {s}");
            assert_eq!(turned.1, here.1, "the side offset at {s}");
        }
    }
    // the points where the tapers end move with them
    let f = flute(Profile::Taper {
        inl: 20.0,
        out: 30.0,
        curve: Curve::Linear,
    });
    let pts = sample(&[[0.0, 0.0], [100.0, 0.0]], false, &f, true, 2.0, 0.5).unwrap();
    assert_eq!(
        pts,
        vec![
            [0.0, 0.0, 0.0],
            [30.0, 0.0, 2.0],
            [80.0, 0.0, 2.0],
            [100.0, 0.0, 0.0]
        ]
    );
}

#[test]
fn flips_are_written_only_when_there_are_any() {
    let mut f = Flute::default();
    let plain = serde_json::to_string(&f).unwrap();
    assert!(
        !plain.contains("flip") && !plain.contains("turned"),
        "{plain}"
    );
    let ids = [4, 9].map(ObjectId::from_wire);
    f.toggle_flip(&ids);
    f.turned = vec![0];
    let json = serde_json::to_string(&f).unwrap();
    assert!(
        json.contains("\"flip\":[4,9]") && !json.contains("turned"),
        "{json}"
    );
    f.toggle_flip(&ids[..1]);
    assert_eq!(f.flip, ids[1..]);
    f.toggle_flip(&ids[1..]);
    f.turned.clear();
    assert_eq!(serde_json::to_string(&f).unwrap(), plain);
}
