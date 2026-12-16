//! Fit joints J1: the design thickness of slotfit's two samples as slotfit finds it, the measures and clusters of boxes the
//! Box tool makes, and segment keys that survive a move, a turn and a copy.
use patiocnc_core::cleanup;
use patiocnc_core::document::Document;
use patiocnc_core::fit_joints::{self, parts, Analysis, MeasureKind, Part, Settings};
use patiocnc_core::model::LoopData;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes;
use patiocnc_core::tools::{boxes, ShapeTool, ToolContext};

fn fixture(name: &str) -> Vec<u8> {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/fit_joints")
        .join(name);
    std::fs::read(p).unwrap()
}

/// The number after `key:` in a sample's expectation file (`<name>.expect.yaml`, slotfit's corpus format).
fn expected(name: &str, key: &str) -> f64 {
    let text = String::from_utf8(fixture(&format!("{name}.expect.yaml"))).unwrap();
    text.lines()
        .find_map(|l| l.strip_prefix(&format!("{key}:")))
        .and_then(|v| v.trim().parse().ok())
        .unwrap()
}

/// The imported shapes after the Clean up tool with its defaults: drawn-twice pieces dropped and ends within 0.05 mm joined
/// (the samples leave gaps of 0.02 and 0.04 mm on purpose).
fn imported(name: &str) -> Vec<LoopData> {
    let data = fixture(name);
    let loops = if name.ends_with(".svg") {
        patiocnc_core::svg::import(&data).unwrap().loops
    } else {
        patiocnc_core::dxf::import(&data).unwrap().loops
    };
    let o = cleanup::Options {
        join: true,
        duplicates: true,
        tiny: true,
        tol: 0.05,
    };
    let (loops, _, report) = cleanup::clean(&loops, None, o);
    assert_eq!(report.open_left, 0, "{name}: {report:?}");
    loops
}

/// (kind, value in µm, count) of the measures.
fn tally(a: &Analysis) -> Vec<(MeasureKind, i64, usize)> {
    let mut out: Vec<(MeasureKind, i64, usize)> = vec![];
    let mut v: Vec<(MeasureKind, i64)> = a
        .measures
        .iter()
        .map(|m| (m.kind, (m.value_mm * 1000.0).round() as i64))
        .collect();
    v.sort();
    for (k, x) in v {
        match out.last_mut() {
            Some(last) if last.0 == k && last.1 == x => last.2 += 1,
            _ => out.push((k, x, 1)),
        }
    }
    out
}

#[test]
fn the_samples_have_the_design_thickness_and_parts_slotfit_finds() {
    // slotfit on the same files: box 6 parts of 36 segments, 80 step measures of 3 mm (score 88); egg-crate 7 parts of
    // 20 and 16 segments, 24 gap measures of 3 mm (score 26.4). One step of the box is 2.98 mm here: Clean up closes the
    // 0.02 mm gap by keeping the first piece's end, where slotfit's repair moves the corner back onto both lines; one slot of the egg-crate is 3.02 mm for the same reason.
    for (name, segs, measures, score) in [
        (
            "box-3mm.svg",
            vec![36; 6],
            vec![(MeasureKind::Step, 2980, 1), (MeasureKind::Step, 3000, 79)],
            88.0,
        ),
        (
            "egg-crate-3mm.dxf",
            vec![20, 20, 20, 16, 16, 16, 16],
            vec![(MeasureKind::Gap, 3000, 23), (MeasureKind::Gap, 3020, 1)],
            26.4,
        ),
    ] {
        let a = fit_joints::analyse(&imported(name), &Settings::default());
        assert_eq!(a.parts.len(), expected(name, "parts") as usize, "{name}");
        assert_eq!(
            a.parts
                .iter()
                .map(|p| p.outline().segs.len())
                .collect::<Vec<_>>(),
            segs,
            "{name}"
        );
        assert_eq!(tally(&a), measures, "{name}");
        let groups = &a.thickness.groups;
        assert_eq!(groups.len(), 1, "{name}");
        let design = expected(name, "design");
        assert!((groups[0].design - design).abs() < 0.01, "{name}");
        assert!((groups[0].design_gap - design).abs() < 0.01, "{name}");
        assert_eq!(a.thickness.clusters.len(), 1);
        assert!(
            (a.thickness.clusters[0].score - score).abs() < 1e-9,
            "{name}"
        );
    }
}

/// The shapes of a box 160 × 120 × 100 the Box tool makes for stock `t` mm thick, with fingers `finger` mm wide.
fn box_loops(t: f64, finger: f64) -> Vec<LoopData> {
    let mut f = shapes::blank_project();
    f.data.loops.clear();
    f.data.stock.t = t;
    f.data.stock.w = 1200.0;
    f.data.stock.h = 1200.0;
    let mut doc = Document::new(f, String::new());
    let mut v = Values::defaults(boxes::BOX.descriptor().fields);
    let ctx = FieldContext::default();
    for (k, x) in [
        (boxes::WIDTH, 160.0),
        (boxes::DEPTH, 120.0),
        (boxes::HEIGHT, 100.0),
        (boxes::FINGER, finger),
    ] {
        v.set(k, FieldValue::Length(x), &ctx).unwrap();
    }
    let plan = boxes::BOX.plan(&ToolContext::of(&doc), &v).unwrap();
    patiocnc_core::commands::tools::commit(&mut doc, &plan).unwrap();
    doc.data().loops.clone()
}

#[test]
fn a_box_from_the_box_tool_has_its_stock_thickness_as_design_thickness() {
    // fingers twice as wide as the stock is thick: every notch and finger is wider than deep, so its depth is a step
    // measure; the box's 0.05 mm clearance widens the notches, which are not measures. slotfit finds the same measures
    // and the same single cluster in these shapes.
    for (t, steps) in [(6.0, 116), (12.0, 36), (18.0, 20)] {
        let a = fit_joints::analyse(&box_loops(t, 2.0 * t), &Settings::default());
        assert_eq!(a.parts.len(), 5, "{t} mm: a bottom and four walls");
        let um = (t * 1000.0) as i64;
        let in_cluster: Vec<_> = tally(&a)
            .into_iter()
            .filter(|m| (m.1 - um).abs() <= 100)
            .collect();
        assert_eq!(
            in_cluster,
            vec![(MeasureKind::Step, um, steps)],
            "{t} mm: {:?}",
            tally(&a)
        );
        let g = &a.thickness.groups[0];
        assert!(
            (g.design - t).abs() < 0.01 && (g.design_gap - t).abs() < 0.01,
            "{t} mm: {g:?}"
        );
        let c = &a.thickness.clusters[g.cluster.unwrap()];
        assert_eq!((c.gaps.len(), c.steps.len()), (0, steps));
        assert_eq!(c.near_stock[0], t);
        assert_eq!(a.thickness.groups.len(), 1, "{t} mm: {:?}", a.thickness);
    }
}

#[test]
fn fingers_narrower_than_the_stock_read_as_slots_as_in_slotfit() {
    // slotfit's rule: a notch deeper than wide is a slot, and its width the measure. A 12 mm box with the tool's default
    // 10 mm fingers then gives the finger widths (about 10.5 to 10.9 mm), never 12: slotfit gives the same three clusters
    // for these shapes. The person types the design thickness for such a design.
    let loops = box_loops(12.0, 10.0);
    let a = fit_joints::analyse(&loops, &Settings::default());
    assert!(tally(&a)
        .iter()
        .all(|m| m.0 == MeasureKind::Gap || m.1 > 20_000));
    let designs: Vec<f64> = a.thickness.groups.iter().map(|g| g.design).collect();
    assert_eq!(designs.len(), 3);
    assert!(
        designs.iter().all(|d| (10.4..11.0).contains(d)),
        "{designs:?}"
    );
    let typed = Settings {
        design_mm: Some(12.0),
        ..Settings::default()
    };
    let a = fit_joints::analyse(&loops, &typed);
    assert_eq!(a.thickness.groups.len(), 1);
    assert_eq!(a.thickness.groups[0].design, 12.0);
}

/// Every segment key of a part with its end points, sorted by key (a ring has the same point at both ends).
fn keys(p: &Part) -> Vec<(u64, [[i64; 2]; 2])> {
    let mut v: Vec<(u64, [[i64; 2]; 2])> = p
        .contours
        .iter()
        .flat_map(|c| {
            c.segs
                .iter()
                .map(move |s| (parts::segment_key(p, c, s), c.ends(s)))
        })
        .collect();
    v.sort();
    v
}

#[test]
fn segment_keys_of_a_box_wall_survive_a_move_a_turn_and_a_copy() {
    let loops = box_loops(6.0, 12.0);
    let base = fit_joints::segments(&loops, &Settings::default());
    // the bottom: fingers on all four edges, longer one way than the other
    let bottom = base
        .iter()
        .find(|p| p.bbox()[2] - p.bbox()[0] == 160_000 && p.bbox()[3] - p.bbox()[1] == 120_000)
        .unwrap();
    let want: Vec<u64> = keys(bottom).iter().map(|k| k.0).collect();
    let shape = &loops[bottom.outline().source];
    for (turn, dx, dy) in [
        (0.0, 250.0, 33.333),
        (90.0, 0.0, 0.0),
        (180.0, -12.5, 7.0),
        (270.0, 400.0, 0.0),
    ] {
        let mut moved = shape.clone();
        shapes::rotate_about(&mut moved, 123.457, 45.679, turn);
        shapes::translate(&mut moved, dx, dy);
        let mut copy = moved.clone();
        shapes::translate(&mut copy, 0.0, 500.0);
        let parts = fit_joints::segments(&[moved, copy], &Settings::default());
        assert_eq!(parts.len(), 2);
        for p in &parts {
            assert_eq!(parts::part_key(p), parts::part_key(bottom), "{turn}°");
            let got: Vec<u64> = keys(p).iter().map(|k| k.0).collect();
            assert_eq!(got, want, "{turn}°");
        }
    }
}
