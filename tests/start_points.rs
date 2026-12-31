//! A start point placed on a shape: the profile of that shape begins cutting beside it, in either cut direction, and a project without
//! start points cuts exactly as before.
use patiocnc_core::{generate, load_project, shapes, Units};

fn project() -> patiocnc_core::ProjectFile {
    let mut p = load_project(include_str!("data/outside_holes.project.json")).unwrap();
    p.data.ops[0].p.ramp = false;
    p.data.ops[0].p.depth = 2.0;
    p
}

/// Where the first cutting move of the outline's ring starts (the ring nearest to `near`).
fn entry_near(out: &patiocnc_core::Output, near: [f64; 2], reach: f64) -> [f64; 2] {
    let mut best = ([f64::NAN; 2], f64::INFINITY);
    for m in &out.moves {
        // a plunge: straight down into the work, cutting
        let plunge = m.cut
            && m.to[2] < -1e-6
            && m.from[2] > m.to[2] + 1e-6
            && (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) < 1e-6;
        if !plunge {
            continue;
        }
        let d = (m.to[0] - near[0]).hypot(m.to[1] - near[1]);
        if d < best.1 {
            best = ([m.to[0], m.to[1]], d);
        }
    }
    assert!(
        best.1 <= reach,
        "no entry within {reach} mm of {near:?}: nearest {best:?}"
    );
    best.0
}

#[test]
fn a_profile_starts_beside_its_start_point_in_both_directions() {
    let plain = generate(&project().data, Units::Metric).unwrap();
    let outline = project()
        .data
        .loops
        .iter()
        .position(|l| l.rc.is_some())
        .expect("the rectangle");
    for dir in ["climb", "conv"] {
        let mut p = project();
        p.data.ops[0].p.dir = dir.into();
        let l = &mut p.data.loops[outline];
        // a third of the way round the rectangle
        l.start = shapes::places::round(l, 0.3);
        let want = shapes::places::point_round(l, 0.3).unwrap();
        let tool = p
            .data
            .tools
            .iter()
            .find(|t| t.id == p.data.ops[0].p.tool)
            .unwrap()
            .dia;
        let out = generate(&p.data, Units::Metric).unwrap();
        let got = entry_near(&out, want, tool);
        // the ring is the outline offset by the tool radius: the entry is that far from the start point, no farther
        let d = (got[0] - want[0]).hypot(got[1] - want[1]);
        assert!(
            d <= tool / 2.0 + 0.01,
            "{dir}: entry {got:?} is {d} mm from the start point {want:?}"
        );
        assert_ne!(out.gcode(), plain.gcode(), "{dir}: the program changed");
        // the independent reader of the G-code finds nothing wrong, and the same cutting as the generator says
        let t = patiocnc_core::verify::trace(&out.lines);
        assert!(t.hazards.is_empty(), "{dir}: {:?}", t.hazards);
        assert!(
            (t.cut_len_mm - out.cut_len_mm).abs() < 0.5,
            "{dir}: read back {} mm, generated {} mm",
            t.cut_len_mm,
            out.cut_len_mm
        );
        // the same cutting length: only where the ring begins moved
        let cut = |o: &patiocnc_core::Output| {
            o.moves
                .iter()
                .filter(|m| m.cut)
                .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
                .sum::<f64>()
        };
        assert!(
            (cut(&out)
                - cut(&generate(
                    &{
                        let mut q = project();
                        q.data.ops[0].p.dir = dir.into();
                        q
                    }
                    .data,
                    Units::Metric
                )
                .unwrap()))
            .abs()
                < 0.5
        );
    }
}

#[test]
fn start_points_are_saved_only_when_set() {
    let p = project();
    let json = patiocnc_core::save_project(&p).unwrap();
    assert!(!json.contains("\"start\""));
    let mut q = project();
    q.data.loops[0].start = shapes::places::round(&q.data.loops[0], 0.25);
    let back = load_project(&patiocnc_core::save_project(&q).unwrap()).unwrap();
    assert!(back.data.loops[0].start.is_some());
    assert_eq!(back.data.loops[0].start, q.data.loops[0].start);
}
