//! "Ramp in" for pockets and for the inlay's flat end mill: the operation's own checkbox decides, and the depth reached is the same.
use patiocnc_core::{generate, load_project, Units};

fn pocket() -> patiocnc_core::model::ProjectFile {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/pocket_island.project.json");
    load_project(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn lines(p: &patiocnc_core::model::ProjectFile) -> Vec<String> {
    generate(&p.data, Units::Metric).unwrap().lines
}

fn min_z(l: &[String]) -> f64 {
    l.iter()
        .filter_map(|x| {
            x.split(' ')
                .find(|t| t.starts_with('Z'))
                .and_then(|t| t[1..].parse::<f64>().ok())
        })
        .fold(f64::MAX, f64::min)
}

#[test]
fn a_ramped_pocket_reaches_the_same_depth_and_ramp_in_is_the_only_switch() {
    let mut p = pocket();
    let k = p
        .data
        .ops
        .iter()
        .position(|o| o.p.kind == patiocnc_core::opkind::OpKind::Pocket)
        .unwrap();
    p.data.ops[k].p.ramp = false;
    let plunge = lines(&p);
    p.data.ops[k].p.ramp = true;
    let ramp = lines(&p);
    assert_ne!(plunge, ramp, "Ramp in changes a pocket");
    assert!(
        (min_z(&plunge) - min_z(&ramp)).abs() < 1e-6,
        "same depth: {} vs {}",
        min_z(&plunge),
        min_z(&ramp)
    );
    p.data.ops[k].p.ramp = false;
    assert_eq!(plunge, lines(&p), "Ramp in unticked: plunges");
}

#[test]
fn the_inlay_pocket_ramps_its_flat_mill_with_ramp_in() {
    use patiocnc_core::shapes::{add_operation, blank_project, new_rect};
    let mut f = blank_project();
    let d = &mut f.data;
    d.loops
        .push(new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let sel: std::collections::BTreeSet<u64> = [d.loops[0].id.get()].into_iter().collect();
    assert!(add_operation(d, &sel, patiocnc_core::opkind::OpKind::Inlay).is_none());
    let k = d
        .ops
        .iter()
        .position(|o| o.p.kind == patiocnc_core::opkind::OpKind::Inlay)
        .unwrap();
    d.ops[k].p.ramp = false;
    let off = generate(d, Units::Metric).unwrap().lines;
    d.ops[k].p.ramp = true;
    let on = generate(d, Units::Metric).unwrap().lines;
    assert_ne!(off, on, "the clearing rings ramp");
    assert!((min_z(&off) - min_z(&on)).abs() < 1e-6, "same depth");
    d.ops[k].p.ramp = false;
    assert_eq!(
        off,
        generate(d, Units::Metric).unwrap().lines,
        "Ramp in unticked: plunges"
    );
}

/// Moves that go down while they travel sideways: the ramps.
fn ramp_moves(l: &[String]) -> usize {
    l.iter()
        .filter(|x| {
            x.starts_with("G1") && x.contains(" Z") && (x.contains(" X") || x.contains(" Y"))
        })
        .count()
}

#[test]
fn only_the_rings_next_to_the_walls_ramp_when_the_stepover_allows_it() {
    use patiocnc_core::model::CustomFeeds;
    let mut p = pocket();
    let k = p
        .data
        .ops
        .iter()
        .position(|o| o.p.kind == patiocnc_core::opkind::OpKind::Pocket)
        .unwrap();
    p.data.ops[k].p.ramp = true;
    let with_so = |p: &mut patiocnc_core::model::ProjectFile, so: f64| {
        p.data.ops[k].p.custom = Some(CustomFeeds {
            rpm: None,
            feed: None,
            plunge: None,
            so: Some(so),
        });
        lines(p)
    };
    let half = with_so(&mut p, 45.0);
    let more = with_so(&mut p, 46.0);
    assert!(
        ramp_moves(&half) < ramp_moves(&more),
        "at 45 % only the outer rings ramp: {} vs {}",
        ramp_moves(&half),
        ramp_moves(&more)
    );
    assert!((min_z(&half) - min_z(&more)).abs() < 1e-6, "same depth");
}
