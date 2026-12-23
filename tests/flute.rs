//! Flute operations, read back from the G-code text: the depth follows the profile along the path, passes go down one pass depth at
//! a time, and a pattern lifts and swings the tool as it says. The text is read here on its own (no generator code).
use patiocnc_core::model::ProjectFile;
use patiocnc_core::{generate, load_project, verify, Units};

fn project() -> ProjectFile {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/flute_column.project.json");
    load_project(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn word(l: &str, c: char) -> Option<f64> {
    l.split_whitespace()
        .find(|w| w.starts_with(c))
        .and_then(|w| w[1..].parse().ok())
}

/// Where the tool is after each line of the program (modal X, Y, Z), read from the start of the program.
fn positions(lines: &[String]) -> Vec<[f64; 3]> {
    let mut at = [0.0, 0.0, 0.0];
    lines
        .iter()
        .map(|l| {
            if !l.starts_with('(') && (l.starts_with("G0") || l.starts_with("G1")) {
                for (i, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                    if let Some(v) = word(l, c) {
                        at[i] = v;
                    }
                }
            }
            at
        })
        .collect()
}

/// The lines between the comment that starts with `from` and the next comment that starts with `until` (or the end), as a range.
fn section(lines: &[String], from: &str, until: &str) -> std::ops::Range<usize> {
    let a = lines
        .iter()
        .position(|l| l.starts_with(from))
        .unwrap_or_else(|| panic!("no {from}"));
    let b = lines[a + 1..]
        .iter()
        .position(|l| l.starts_with(until))
        .map_or(lines.len(), |i| a + 1 + i);
    a..b
}

/// Within `r`, the same kind of range found in it.
fn sub(
    lines: &[String],
    r: &std::ops::Range<usize>,
    from: &str,
    until: &str,
) -> std::ops::Range<usize> {
    let s = section(&lines[r.clone()], from, until);
    r.start + s.start..r.start + s.end
}

/// The feed moves in `r`: where each ends and its line.
fn feeds(lines: &[String], r: std::ops::Range<usize>) -> Vec<([f64; 3], String)> {
    let pos = positions(lines);
    r.filter(|&i| lines[i].starts_with("G1"))
        .map(|i| (pos[i], lines[i].clone()))
        .collect()
}

fn zs(lines: &[String], r: std::ops::Range<usize>) -> Vec<f64> {
    feeds(lines, r).into_iter().map(|(p, _)| p[2]).collect()
}

#[test]
fn the_program_passes_the_export_checks() {
    let out = generate(&project().data, Units::Metric).unwrap();
    assert!(
        verify::hazards(&out.lines).is_empty(),
        "{:?}",
        verify::hazards(&out.lines)
    );
    assert!(
        out.notes.iter().any(|n| n.contains("groove is 6 mm wide")),
        "{:?}",
        out.notes
    );
}

#[test]
fn a_tapered_flute_comes_in_from_the_surface_and_goes_to_the_depth_in_capped_passes() {
    let l = generate(&project().data, Units::Metric).unwrap().lines;
    let op1 = section(&l, "(Operation 1", "(Operation 2");
    let low = zs(&l, op1.clone()).into_iter().fold(f64::MAX, f64::min);
    assert!((low + 4.0).abs() < 1e-9, "the depth: {low}");
    // 4 mm with passes of at most 2.5 mm: two passes of 2 mm, the first never below -2
    let p1 = sub(&l, &op1, "(Pass 1)", "(Pass 2)");
    assert!((zs(&l, p1.clone()).into_iter().fold(f64::MAX, f64::min) + 2.0).abs() < 1e-9);
    // the round taper starts at the surface, at the start of the line
    let pts: Vec<[f64; 3]> = feeds(&l, p1).into_iter().map(|(p, _)| p).collect();
    assert!(
        pts[0][2].abs() < 1e-9 && (pts[0][0] - 20.0).abs() < 1e-9,
        "{:?}",
        pts[0]
    );
    let p2 = sub(&l, &op1, "(Pass 2)", "(Pass 3)");
    let deep: Vec<[f64; 3]> = feeds(&l, p2.clone()).into_iter().map(|(p, _)| p).collect();
    let near = |x: f64| {
        deep.iter()
            .filter(|p| (p[0] - x).abs() < 0.13)
            .map(|p| p[2])
            .fold(f64::MAX, f64::min)
    };
    // round: sqrt(1 - (1 - 5/25)^2) = 0.6 of the depth
    assert!(
        near(25.0) < -2.35 && near(25.0) > -2.5,
        "a round end, 5 mm into a 25 mm taper of 4 mm: {}",
        near(25.0)
    );
    // alternate passes: the second pass starts where the first ended (no travel back), at the far end of the line, at the surface
    let start = positions(&l)[p2.start];
    assert!(
        (start[0] - 180.0).abs() < 1e-9 && start[2].abs() < 1e-9,
        "{start:?}"
    );
    assert!(
        (deep[0][0] - 179.75).abs() < 1e-9,
        "and goes back along the line: {:?}",
        deep[0]
    );
    assert!(
        !l[p2].iter().any(|x| x.starts_with("G0 X")),
        "no rapid along the line between the passes"
    );
}

#[test]
fn a_move_down_keeps_to_the_plunge_feed_along_z() {
    let l = generate(&project().data, Units::Metric).unwrap().lines;
    let mut prev: Option<[f64; 3]> = None;
    for (p, line) in feeds(&l, 0..l.len()) {
        if let (Some(a), Some(f)) = (prev, word(&line, 'F')) {
            let dz = p[2] - a[2];
            let len = ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2) + dz * dz).sqrt();
            // 1 % for the coordinates and feeds being rounded as they are written
            if dz < -1e-6 && len > 1e-6 {
                assert!(
                    f * -dz / len <= 300.0 * 1.01,
                    "Z falls faster than the plunge feed: {line}"
                );
            }
        }
        prev = Some(p);
    }
}

#[test]
fn a_stitch_crosses_the_line_lifted_and_cuts_at_its_far_points() {
    let l = generate(&project().data, Units::Metric).unwrap().lines;
    let op2 = section(&l, "(Operation 2", "(Operation 3");
    let pts: Vec<[f64; 3]> = feeds(&l, op2).into_iter().map(|(p, _)| p).collect();
    // along the bottom edge of the rectangle (y = 10), the tool weaves 3 mm to either side
    let bottom: Vec<&[f64; 3]> = pts
        .iter()
        .filter(|p| p[0] > 45.0 && p[0] < 155.0 && p[1] < 20.0)
        .collect();
    let (lo, hi) = bottom
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    assert!(
        (lo - 7.0).abs() < 1e-3 && (hi - 13.0).abs() < 1e-3,
        "y from {lo} to {hi}"
    );
    for p in &bottom {
        let off = (p[1] - 10.0).abs();
        if off < 0.05 {
            assert!(
                p[2] > 0.0,
                "lifted out of the stock where it crosses the line: {p:?}"
            );
        }
        if off > 2.95 {
            assert!(
                (p[2] + 1.5).abs() < 0.01,
                "full depth at the far points: {p:?}"
            );
        }
    }
}

#[test]
fn a_constant_flute_on_a_straight_line_is_one_move_per_pass() {
    let mut f = project();
    f.data.ops.truncate(1);
    f.data.loops.retain(|l| {
        l.ops
            .contains(&patiocnc_core::ids::OperationId::from_wire(1).unwrap())
    });
    f.data.loops.truncate(1);
    f.data.ops[0].p.flute = Some(patiocnc_core::flute::Flute {
        profile: patiocnc_core::flute::Profile::Constant,
        ..Default::default()
    });
    let l = generate(&f.data, Units::Metric).unwrap().lines;
    let cuts = l
        .iter()
        .filter(|x| x.starts_with("G1 X") || x.starts_with("G1 Y"))
        .count();
    assert_eq!(cuts, 2, "two passes, one move each:\n{}", l.join("\n"));
}

#[test]
fn a_rise_taller_than_the_groove_lifts_the_tool_out_of_the_stock() {
    let mut f = project();
    f.data.ops.truncate(1);
    f.data.ops[0].p.flute = Some(patiocnc_core::flute::Flute {
        profile: patiocnc_core::flute::Profile::Constant,
        rise: Some(patiocnc_core::flute::Wave {
            shape: patiocnc_core::flute::Shape::Square,
            amp: 10.0,
            len: 5.0,
            phase: 0.0,
        }),
        ..Default::default()
    });
    // a square rise of 10 mm on a 4 mm groove: lifted half the time, cutting the other half
    let out = generate(&f.data, Units::Metric).unwrap();
    let z = zs(&out.lines, 0..out.lines.len());
    assert!(z.iter().any(|z| *z > 0.0) && z.iter().any(|z| (*z + 4.0).abs() < 1e-9));
    f.data.ops[0].p.depth = 0.01;
    f.data.ops[0].p.flute = Some(patiocnc_core::flute::Flute {
        profile: patiocnc_core::flute::Profile::Ramp {
            start: 0.0,
            curve: patiocnc_core::flute::Curve::Linear,
        },
        ..Default::default()
    });
    let out = generate(&f.data, Units::Metric).unwrap();
    assert!(zs(&out.lines, 0..out.lines.len())
        .iter()
        .all(|z| *z >= -0.01 - 1e-9));
}

#[test]
fn centered_strokes_keep_the_period_and_move_square_jumps_with_the_preview() {
    use patiocnc_core::flute::{preview, sample, Flute, Profile, Shape, Wave};
    let mut f = Flute {
        profile: Profile::Constant,
        rise: Some(Wave {
            shape: Shape::Square,
            amp: 1.0,
            len: 10.0,
            phase: 0.0,
        }),
        fit: false,
        ..Flute::default()
    };
    assert_eq!(preview(&f, 24.0, 2.0, 25)[3][1], 1.0);
    f.center = true;
    let json = serde_json::to_string(&f).unwrap();
    assert_eq!(serde_json::from_str::<Flute>(&json).unwrap(), f);
    let view = preview(&f, 24.0, 2.0, 25);
    assert_eq!(view[3][1], 2.0);
    assert_eq!(view[5][1], 1.0);
    let path = sample(&[[0., 0.], [24., 0.]], false, &f, false, 2.0, 0.4).unwrap();
    for x in [4.5, 14.5] {
        let depths: Vec<_> = path
            .iter()
            .filter(|p| (p[0] - x).abs() < 1e-6)
            .map(|p| p[2])
            .collect();
        assert_eq!(depths, [2.0, 1.0]);
    }
}
