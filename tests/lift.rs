//! The program lifts the tool to safe Z before anything moves sideways, whatever the tool's height was after zeroing.
use patiocnc_core::{generate, load_project, Units};

fn first_moves(lines: &[String]) -> (Option<usize>, Option<usize>) {
    let lift = lines.iter().position(|l| l.starts_with("G0 Z"));
    let sideways = lines.iter().position(|l| {
        (l.starts_with("G0 ") || l.starts_with("G1 ")) && (l.contains(" X") || l.contains(" Y"))
    });
    (lift, sideways)
}

fn project(name: &str) -> patiocnc_core::ProjectFile {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/data/{name}.project.json"));
    load_project(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn every_program_lifts_before_its_first_sideways_move() {
    for name in [
        "outside_holes",
        "pocket_island",
        "vbit_profile",
        "tabs",
        "imperial_center",
        "vcarve_circle",
    ] {
        for units in [Units::Metric, Units::Imperial] {
            let f = project(name);
            let out = generate(&f.data, units).unwrap();
            let (lift, side) = first_moves(&out.lines);
            assert!(
                lift.is_some() && lift < side,
                "{name}: lift {lift:?} before the first sideways move {side:?}"
            );
            // safe Z above the stock top, in the program's units
            let st = &f.data.stock;
            let zt = if st.zm == "top" { 0.0 } else { st.t - st.zh };
            let z: f64 = out.lines[lift.unwrap()][4..].parse().unwrap();
            assert!(
                (z - (f.data.job.safe + zt) / units.factor()).abs() < 1e-3,
                "{name}: safe Z {z}"
            );
        }
    }
}

#[test]
fn the_lift_comes_before_the_spindle_starts_and_follows_the_mach_header() {
    let mut f = project("outside_holes");
    f.data.machine.get_or_insert_with(Default::default).post =
        Some(patiocnc_core::post::Dialect::Mach.post_ref());
    let l = generate(&f.data, Units::Metric).unwrap().lines;
    let (lift, spindle) = (
        l.iter().position(|x| x.starts_with("G0 Z")).unwrap(),
        l.iter().position(|x| x.contains("M3 S")).unwrap(),
    );
    assert!(lift < spindle);
    assert!(
        l[..lift].iter().any(|x| x.starts_with("G40 G49 G80")),
        "after the Mach3 / LinuxCNC header"
    );
}

#[test]
fn an_air_cut_lifts_to_the_safe_height_of_the_air_cut() {
    let mut f = project("outside_holes");
    for o in f.data.ops.iter_mut() {
        o.p.air = true;
    }
    let l = generate(&f.data, Units::Metric).unwrap().lines;
    // the program starts at the job's safe height, then the first operation rises to its air-cut height
    let z: Vec<&String> = l.iter().filter(|x| x.starts_with("G0 Z")).collect();
    assert_eq!(z[0], "G0 Z5", "{z:?}");
    assert!(z.iter().any(|x| *x == "G0 Z15"), "{z:?}");
}

/// An air cut never reaches the stock: a Plug's cut-out goes through the stock, deeper than its V depth, so its lift is
/// measured from the stock's thickness (18 mm stock, 3 mm V depth: the lowest move stays 2 mm above the stock, not at Z-8).
#[test]
fn an_air_cut_plug_stays_above_the_stock_through_its_cut_out() {
    use patiocnc_core::{opkind::OpKind, shapes};
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.t = 18.0;
    d.loops
        .push(shapes::new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    assert!(shapes::add_operation(d, &sel, OpKind::Inlay).is_none());
    let k = d.ops.iter().position(|o| o.p.kind == OpKind::Plug).unwrap();
    assert!(
        d.ops[k].p.roles().second.id().is_some(),
        "the plug has a cut-out end mill"
    );
    for o in &mut d.ops {
        o.p.depth = 3.0;
        o.p.air = true;
    }
    let out = generate(d, Units::Metric).unwrap();
    let replay = patiocnc_core::replay::replay(&out.lines, d);
    let low = replay
        .moves
        .iter()
        .filter(|m| m.cut)
        .map(|m| m.to[2])
        .fold(f64::INFINITY, f64::min);
    assert!(low >= 2.0 - 1e-6, "lowest cutting move at Z{low}");
}
