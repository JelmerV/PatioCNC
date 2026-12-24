//! The way down after a tool change and the way up at the end, on every built-in post and the TX-35's: across at the changer's height,
//! down at rapid to the safe height, and the machine's parking height without raising the moves between cuts.
use patiocnc_core::model::{Machine, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{generate, load_project, machines, verify, Output, Units};

const POSTS: [&str; 6] = ["grbl", "grblhal", "fluidnc", "mach", "marlin", "tx35"];

/// The two-tool project on `post`, with the second operation an engraving: the kind whose first move down is a plunge.
fn project(post: &str) -> ProjectData {
    let read = |p: &str| {
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(p)).unwrap()
    };
    let mut d = if post == "tx35" {
        load_project(&read("tests/data/tx35_two_tools.project.json"))
    } else {
        load_project(&read("tests/data/two_ops_toolchange.project.json"))
    }
    .unwrap()
    .data;
    if post == "tx35" {
        d.job.safe = 5.0;
    } else {
        d.machine = Some(Machine {
            post: Some(format!("builtin:{post}")),
            ..Machine::default()
        });
    }
    let id = d.ops[1].p.tool.clone();
    let t = d.tools.iter_mut().find(|t| t.id == id).unwrap();
    t.shape = "vbit".into();
    t.angle = 90.0;
    d.ops[1].p.kind = OpKind::VCarve;
    d
}

fn run(d: &ProjectData, units: Units) -> Output {
    let o = generate(d, units).unwrap();
    let h = verify::hazards(&o.lines);
    assert!(
        !h.iter().any(|h| h.contains("rapid") || h.contains("lift")),
        "{h:?}"
    );
    o
}

/// The value of a line's word `c`.
fn word(l: &str, c: char) -> Option<f64> {
    let l = l.split(['(', ';']).next().unwrap_or("");
    let s = &l[l.find(c)? + 1..];
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || ".-".contains(c)))
        .unwrap_or(s.len());
    s[..end].parse().ok()
}

#[test]
fn after_every_tool_change_the_first_way_down_is_a_rapid_to_the_safe_height() {
    for post in POSTS {
        for units in [Units::Metric, Units::Imperial] {
            if post == "tx35" && units == Units::Imperial {
                continue; // a user post writes millimetres only
            }
            let d = project(post);
            let o = run(&d, units);
            let safe = 5.0 / units.factor();
            // the changer's M6, or the stop at which the operator changes the tool
            let changes: Vec<usize> = (0..o.lines.len())
                .filter(|&i| {
                    let l = &o.lines[i];
                    l.contains("M06T") || l.contains(" M6 ") || l.contains("hange tool to")
                })
                .collect();
            let atc = matches!(post, "mach" | "tx35");
            assert_eq!(changes.len(), if atc { 2 } else { 1 }, "{post}");
            for i in changes {
                let down = o.lines[i + 1..]
                    .iter()
                    .position(|l| l.starts_with('G') && word(l, 'Z').is_some())
                    .map(|k| i + 1 + k)
                    .unwrap();
                let l = &o.lines[down];
                assert!(l.starts_with("G0"), "{post}: {l}");
                assert!((word(l, 'Z').unwrap() - safe).abs() < 1e-3, "{post}: {l}");
                assert!(
                    word(l, 'X').is_none() && word(l, 'Y').is_none(),
                    "{post}: {l}"
                );
                if atc {
                    let across = &o.lines[down - 1];
                    assert!(
                        across.starts_with("G0")
                            && word(across, 'X').is_some()
                            && word(across, 'Y').is_some(),
                        "{post}: {across}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_parking_height_raises_the_end_of_the_program_and_nothing_else() {
    for post in POSTS {
        for units in [Units::Metric, Units::Imperial] {
            // the work zero on the bed, or on the stock's top: the parking height is above the stock either way
            for zm in ["top", "h"] {
                if post == "tx35" && units == Units::Imperial {
                    continue;
                }
                let mut d = project(post);
                d.stock.zm = zm.into();
                d.stock.zh = 0.0;
                let top = d.stock.top_z();
                assert_eq!(top > 0.0, zm == "h");
                let plain = run(&d, units);
                d.machine.as_mut().unwrap().park = Some(50.0);
                let parked = run(&d, units);
                let want = (50.0 + top) / units.factor();
                let across = parked
                    .lines
                    .iter()
                    .rposition(|l| l.starts_with("G0") && word(l, 'X') == Some(0.0))
                    .unwrap();
                let up = &parked.lines[across - 1];
                assert!(
                    up.starts_with("G0") && (word(up, 'Z').unwrap() - want).abs() < 1e-3,
                    "{post} {zm}: {up}"
                );
                assert!(word(up, 'X').is_none(), "{post}: {up}");
                // without that line (the TX-35 has its own park height there) it is the program without a parking height
                let mut rest = parked.lines.clone();
                rest.remove(across - 1);
                let mut was = plain.lines.clone();
                if post == "tx35" {
                    was.remove(across - 1);
                }
                assert_eq!(rest, was, "{post} {zm}");
                assert_eq!(parked.time_min, plain.time_min, "{post}");
            }
        }
    }
}

#[test]
fn a_parking_height_below_the_safe_height_parks_at_the_last_lift_and_says_so() {
    for post in ["mach", "tx35"] {
        let mut d = project(post);
        d.machine.as_mut().unwrap().park = Some(2.0);
        let o = run(&d, Units::Metric);
        assert!(
            o.notes
                .iter()
                .any(|n| n.contains("parking height (Z 2 mm)")),
            "{:?}",
            o.notes
        );
        let last_z = o.lines.iter().rev().find_map(|l| word(l, 'Z'));
        assert_eq!(last_z, Some(5.0), "{post}");
    }
}

#[test]
fn a_parking_height_is_kept_with_the_machine_and_held_to_its_travel() {
    let mut m = Machine {
        z: 200.0,
        park: Some(120.0),
        ..Machine::default()
    };
    let back: Machine = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back.park, Some(120.0));
    for (set, want) in [
        (Some(500.0), Some(200.0)),
        (Some(0.0), None),
        (Some(-4.0), None),
        (Some(f64::NAN), None),
        (None, None),
    ] {
        m.park = set;
        machines::normalize(&mut m);
        assert_eq!(m.park, want, "{set:?}");
    }
}

/// The TX-35's end code comes after the park (spindle stopped, tool up), and is empty until the machine's codes are known.
#[test]
fn the_tx35_end_code_runs_after_the_park() {
    let mut d = project("tx35");
    let plain = run(&d, Units::Metric);
    assert_eq!(plain.lines.last().unwrap(), "M30");
    d.machine.as_mut().unwrap().post_props.insert(
        "end_code".into(),
        patiocnc_core::post::PropValue::Text("M900\nM901".into()),
    );
    let o = run(&d, Units::Metric);
    let n = o.lines.len();
    assert_eq!(o.lines[n - 4..], ["G0X0.000Y0.000", "M900", "M901", "M30"]);
}
