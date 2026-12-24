//! Fit joints J1, J2 and J3: the design thickness and the features of slotfit's two samples as slotfit finds them, the
//! measures, clusters and features of boxes the Box tool makes, mates, segment and feature keys that survive a move, a
//! turn and a copy, and the samples and boxes refitted to other thicknesses. J4's fitted sets, through the commands, are in
//! `sets`; J5's tool in `tool`; tabs, notches and tab rows refitted in `refits`.
use patiocnc_core::cleanup;
use patiocnc_core::document::Document;
use patiocnc_core::fit_joints::{
    self, parts, Analysis, DepthAnchor, Detection, Feature, FeatureKind, Fit, Fitted, Fitting,
    MateKind, MeasureKind, Outcome, Part, SegmentId, Settings, Skip, Status,
};
use patiocnc_core::model::LoopData;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes;
use patiocnc_core::tools::{boxes, ShapeTool, ToolContext};

mod refits;
mod sets;
mod tool;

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
pub(crate) fn imported(name: &str) -> Vec<LoopData> {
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

/// The feature counts of a sample's expectation file (the `features:` block, `kind: count` per line).
fn expected_features(name: &str) -> Vec<(String, usize)> {
    let text = String::from_utf8(fixture(&format!("{name}.expect.yaml"))).unwrap();
    let mut v: Vec<(String, usize)> = text
        .lines()
        .skip_while(|l| !l.starts_with("features:"))
        .skip(1)
        .take_while(|l| l.starts_with(' '))
        .filter_map(|l| l.trim().split_once(':'))
        .map(|(k, n)| (k.trim().to_string(), n.trim().parse().unwrap()))
        .collect();
    v.sort();
    v
}

/// (kind, count) of the features, sorted by kind name.
fn feature_counts(d: &Detection) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = vec![];
    let mut names: Vec<&str> = d.features.iter().map(|f| f.kind.as_str()).collect();
    names.sort();
    for n in names {
        match v.last_mut() {
            Some(last) if last.0 == n => last.1 += 1,
            _ => v.push((n.to_string(), 1)),
        }
    }
    v
}

/// Mates go both ways, join features of one group on different parts whose kinds can meet (two finger edges, two slots,
/// a tab and its mortise or its notch), and every one is listed in a joint of the detection.
fn check_mates(d: &Detection) {
    for (i, f) in d.features.iter().enumerate() {
        for &m in &f.mates {
            let g = &d.features[m];
            assert!(g.mates.contains(&i), "{i} ↔ {m}");
            let meet = matches!(
                (f.kind.min(g.kind), f.kind.max(g.kind)),
                (FeatureKind::FingerEdge, FeatureKind::FingerEdge)
                    | (FeatureKind::Slot, FeatureKind::Slot)
                    | (FeatureKind::Tab, FeatureKind::Notch)
                    | (FeatureKind::Tab, FeatureKind::Mortise)
            );
            assert!(
                g.part != f.part && g.group == f.group && meet,
                "{f:?} {g:?}"
            );
            assert!(d.mates.iter().any(|j| {
                (j.sides[0].contains(&i) && j.sides[1].contains(&m))
                    || (j.sides[1].contains(&i) && j.sides[0].contains(&m))
            }));
        }
    }
}

/// The steps of a finger edge from the middle of its edge, along the edge, and whether each piece is a finger.
fn finger_steps(d: &Detection, f: &Feature) -> (Vec<f64>, Vec<bool>) {
    let c = &d.analysis.parts[f.part].contours[f.contour];
    let seg = |id: &SegmentId| c.segs.iter().find(|s| s.id == *id).unwrap();
    let dir = seg(&f.roles.outer[0]).dir();
    let at = |p: [f64; 2]| p[0] * dir[0] + p[1] * dir[1];
    let mut pieces: Vec<(f64, bool, f64, f64)> = f
        .roles
        .outer
        .iter()
        .map(|id| (id, true))
        .chain(f.roles.inner.iter().map(|id| (id, false)))
        .map(|(id, out)| {
            let s = seg(id);
            let (a, b) = (at(s.a), at(s.b));
            ((a + b) / 2.0, out, a.min(b), a.max(b))
        })
        .collect();
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let lo = pieces.iter().map(|p| p.2).fold(f64::INFINITY, f64::min);
    let hi = pieces.iter().map(|p| p.3).fold(f64::NEG_INFINITY, f64::max);
    let steps = pieces
        .windows(2)
        .map(|w| w[0].3 - (lo + hi) / 2.0)
        .collect();
    (steps, pieces.iter().map(|p| p.1).collect())
}

/// Each finger edge is mated only with edges whose steps stand where its own do (read either way) with a notch for each
/// of its fingers.
fn check_finger_mates(d: &Detection) {
    for f in d
        .features
        .iter()
        .filter(|f| f.kind == FeatureKind::FingerEdge)
    {
        assert!(!f.mates.is_empty(), "{f:?}");
        let (sa, pa) = finger_steps(d, f);
        for &m in &f.mates {
            let (sb, pb) = finger_steps(d, &d.features[m]);
            let same = sa.iter().zip(&sb).all(|(x, y)| (x - y).abs() < 0.2)
                && pa.iter().zip(&pb).all(|(x, y)| x != y);
            let rev = sa
                .iter()
                .zip(sb.iter().rev())
                .all(|(x, y)| (x + y).abs() < 0.2)
                && pa.iter().zip(pb.iter().rev()).all(|(x, y)| x != y);
            assert!(
                sa.len() == sb.len() && (same || rev),
                "{sa:?} {pa:?} / {sb:?} {pb:?}"
            );
        }
    }
}

#[test]
fn the_samples_have_slotfits_features_all_enabled_and_mated() {
    // slotfit finds the same features, all enabled, but mates none of them: every feature has several candidates there
    // (copies of the plates). Here each copy is mated with every copy it can join.
    for name in ["box-3mm.svg", "egg-crate-3mm.dxf"] {
        let d = fit_joints::detect(&imported(name), &Settings::default());
        assert_eq!(feature_counts(&d), expected_features(name), "{name}");
        assert!(
            d.features
                .iter()
                .all(|f| f.enabled && f.status == Status::Ok),
            "{name}"
        );
        assert!(d.features.iter().all(|f| !f.mates.is_empty()), "{name}");
        check_mates(&d);
    }
    // box: the top and bottom, the front and back and the two sides are pairs of copies; each edge of the bottom and top
    // closes with an edge of the front, back or sides, the front and back with the sides at the corners
    let d = fit_joints::detect(&imported("box-3mm.svg"), &Settings::default());
    assert_eq!(d.mates.len(), 3);
    assert!(d
        .mates
        .iter()
        .all(|m| m.kind == MateKind::Fingers && m.sides[0].len() == 4 && m.sides[1].len() == 4));
    check_finger_mates(&d);
    // egg-crate: each slot of the three long strips is mated with the slots of the four cross strips, never with the
    // slots of another long strip
    let d = fit_joints::detect(&imported("egg-crate-3mm.dxf"), &Settings::default());
    let width = |f: &Feature| {
        let b = d.analysis.parts[f.part].bbox();
        b[2] - b[0]
    };
    assert_eq!(d.mates.len(), 1);
    assert_eq!(d.mates[0].kind, MateKind::CrossLap);
    for f in &d.features {
        assert_eq!(f.mates.len(), 12);
        assert!(f.mates.iter().all(|&m| width(&d.features[m]) != width(f)));
    }
}

#[test]
fn a_box_from_the_box_tool_has_its_finger_edges_mated() {
    // fingers 2t wide: at 6 mm every edge is a finger edge (16, as slotfit); at 12 and 18 mm the wall edges hold too few
    // fingers and become tabs and notches (slotfit: 8 finger edges, 4 notches, 4 tabs; 8 notches, 8 tabs)
    let d = fit_joints::detect(&box_loops(6.0, 12.0), &Settings::default());
    assert_eq!(feature_counts(&d), vec![("finger_edge".to_string(), 16)]);
    assert!(d
        .features
        .iter()
        .all(|f| f.enabled && f.status == Status::Ok));
    check_mates(&d);
    check_finger_mates(&d);
    for (t, want) in [
        (12.0, vec![("finger_edge", 8), ("notch", 4), ("tab", 4)]),
        (18.0, vec![("notch", 8), ("tab", 8)]),
    ] {
        let d = fit_joints::detect(&box_loops(t, 2.0 * t), &Settings::default());
        let want: Vec<(String, usize)> =
            want.into_iter().map(|(k, n)| (k.to_string(), n)).collect();
        assert_eq!(feature_counts(&d), want, "{t} mm");
        // each tab stands in a notch of another wall or of the bottom: every feature is in a joint, so all are on
        assert!(
            d.features.iter().all(|f| f.enabled && !f.mates.is_empty()),
            "{t} mm"
        );
        let tab_notch = d
            .mates
            .iter()
            .filter(|m| m.kind == MateKind::TabNotch)
            .count();
        assert_eq!(tab_notch, if t == 12.0 { 1 } else { 3 }, "{t} mm");
        check_mates(&d);
        check_finger_mates(&d);
    }
}

/// The keys of the features of a part, sorted.
fn feature_keys(d: &Detection, part: usize) -> Vec<(FeatureKind, u64)> {
    let mut v: Vec<(FeatureKind, u64)> = d
        .features
        .iter()
        .filter(|f| f.part == part)
        .map(|f| (f.kind, f.key))
        .collect();
    v.sort();
    v
}

#[test]
fn feature_keys_are_shared_by_copies_and_survive_a_move_and_a_turn() {
    // the samples: the copies of each plate have the same feature keys
    for name in ["box-3mm.svg", "egg-crate-3mm.dxf"] {
        let d = fit_joints::detect(&imported(name), &Settings::default());
        let parts = &d.analysis.parts;
        for p in 0..parts.len() {
            for q in p + 1..parts.len() {
                if parts::part_key(&parts[p]) == parts::part_key(&parts[q]) {
                    assert_eq!(feature_keys(&d, p), feature_keys(&d, q), "{name}: {p} {q}");
                }
            }
        }
    }
    // a wall of a box, moved, turned and copied
    let loops = box_loops(6.0, 12.0);
    let s = Settings {
        design_mm: Some(6.0),
        ..Settings::default()
    };
    let base = fit_joints::detect(&loops, &s);
    let (wall, p) = base
        .analysis
        .parts
        .iter()
        .enumerate()
        .find(|(_, p)| p.bbox()[2] - p.bbox()[0] == 120_000)
        .map(|(i, p)| (i, p.outline().source))
        .unwrap();
    let want = feature_keys(&base, wall);
    assert_eq!(
        want.len(),
        3,
        "a side wall: fingers on both sides and the bottom, its top plain"
    );
    for (turn, dx, dy) in [
        (0.0, 250.0, 33.333),
        (90.0, 0.0, 0.0),
        (180.0, -12.5, 7.0),
        (270.0, 400.0, 0.0),
    ] {
        let mut moved = loops[p].clone();
        shapes::rotate_about(&mut moved, 123.457, 45.679, turn);
        shapes::translate(&mut moved, dx, dy);
        let mut copy = moved.clone();
        shapes::translate(&mut copy, 0.0, 500.0);
        let d = fit_joints::detect(&[moved, copy], &s);
        assert_eq!(d.analysis.parts.len(), 2);
        for part in 0..2 {
            assert_eq!(feature_keys(&d, part), want, "{turn}°");
        }
    }
}

/// The shapes fitted to `target_mm` with the fit and depth anchor, every other setting slotfit's default.
fn refit(loops: &[LoopData], target_mm: f64, fit: Fit, depth: DepthAnchor) -> (Detection, Fitted) {
    let s = Settings::default();
    let d = fit_joints::detect(loops, &s);
    let mut f = Fitting::to(target_mm, d.analysis.thickness.groups.len());
    for g in &mut f.groups {
        g.fit = fit;
        g.depth_anchor = depth;
    }
    let out = fit_joints::adjust(loops, &d, &f, &s);
    (d, out)
}

/// Outline sizes of the parts (µm).
fn sizes(a: &Analysis) -> Vec<[i64; 2]> {
    a.parts
        .iter()
        .map(|p| {
            let b = p.bbox();
            [b[2] - b[0], b[3] - b[1]]
        })
        .collect()
}

#[test]
fn the_box_sample_refitted_to_4_mm_has_fingers_4_mm_deep() {
    let loops = imported("box-3mm.svg");
    let before = fit_joints::analyse(&loops, &Settings::default());
    for (depth, grow) in [
        (DepthAnchor::KeepOutside, 0),
        (DepthAnchor::KeepInside, 2000),
    ] {
        let (d, out) = refit(&loops, 4.0, Fit::Snug, depth);
        assert!(out
            .outcomes
            .iter()
            .all(|o| *o == Outcome::Adjusted { measure_mm: 4.0 }));
        assert_eq!(out.changed, (0..loops.len()).collect::<Vec<_>>());
        // every step is 4 mm; the one step Clean up left at 2.98 mm (see above) moved with its edge's 3 mm median
        let after = fit_joints::analyse(&out.loops, &Settings::default());
        assert_eq!(
            tally(&after),
            vec![(MeasureKind::Step, 3980, 1), (MeasureKind::Step, 4000, 79)],
            "{depth:?}"
        );
        assert!((after.thickness.groups[0].design - 4.0).abs() < 0.01);
        // keep outside: the parts keep their size; keep inside: they grow by a millimetre at each finger edge
        for (a, b) in sizes(&before).iter().zip(sizes(&after)) {
            assert!(
                (b[0] - a[0] == grow || b[0] == a[0]) && (b[1] - a[1] == grow || b[1] == a[1]),
                "{depth:?}: {a:?} {b:?}"
            );
        }
        let again = fit_joints::detect(&out.loops, &Settings::default());
        assert_eq!(feature_counts(&again), feature_counts(&d));
        check_mates(&again);
        check_finger_mates(&again);
    }
}

#[test]
fn the_egg_crate_refitted_to_4_mm_has_slots_4_mm_plus_the_clearance() {
    let loops = imported("egg-crate-3mm.dxf");
    for (fit, um) in [
        (Fit::Press, 4000),
        (Fit::Snug, 4100),
        (Fit::Slip, 4200),
        (Fit::Loose, 4400),
        (Fit::Custom(0.05), 4050),
    ] {
        let (d, out) = refit(&loops, 4.0, fit, DepthAnchor::KeepOutside);
        let w = um as f64 / 1000.0;
        assert!(out.outcomes.iter().all(
            |o| matches!(o, Outcome::Adjusted { measure_mm } if (measure_mm - w).abs() < 1e-9)
        ));
        let after = fit_joints::analyse(&out.loops, &Settings::default());
        assert_eq!(tally(&after), vec![(MeasureKind::Gap, um, 24)], "{fit:?}");
        let again = fit_joints::detect(&out.loops, &Settings::default());
        assert_eq!(feature_counts(&again), feature_counts(&d));
        assert_eq!(again.mates.len(), 1);
        // the strips keep their size and their slots their depth
        assert_eq!(sizes(&after), sizes(&d.analysis));
        for (f, g) in d.features.iter().zip(&again.features) {
            assert!((f.length_mm - g.length_mm).abs() < 0.002, "{f:?} {g:?}");
        }
    }
}

#[test]
fn a_turned_design_is_refitted_with_square_walls() {
    // the egg-crate turned by 30°: its walls are no longer exactly parallel in integer points; the moved walls are squared
    let mut loops = imported("egg-crate-3mm.dxf");
    for l in &mut loops {
        shapes::rotate_about(l, 0.0, 0.0, 30.0);
    }
    let (_, out) = refit(&loops, 4.0, Fit::Snug, DepthAnchor::KeepOutside);
    let after = fit_joints::analyse(&out.loops, &Settings::default());
    assert_eq!(after.measures.len(), 24);
    assert!(
        after
            .measures
            .iter()
            .all(|m| (m.value_mm - 4.1).abs() < 0.0015),
        "{:?}",
        tally(&after)
    );
}

#[test]
fn refitting_to_the_design_thickness_with_press_fit_gives_the_drawing_back() {
    let mut designs = vec![(imported("box-3mm.svg"), 3.0)];
    for t in [6.0, 12.0, 18.0] {
        designs.push((box_loops(t, 2.0 * t), t));
    }
    for (loops, t) in designs {
        let (_, out) = refit(&loops, t, Fit::Press, DepthAnchor::KeepOutside);
        assert_eq!(out.loops, loops, "{t} mm");
        assert!(out.changed.is_empty());
        assert!(out
            .outcomes
            .iter()
            .all(|o| *o == Outcome::Unchanged(Skip::Fits)));
    }
    // the egg-crate's slot that Clean up left 3.02 mm wide becomes 3 mm (slotfit makes every slot the width asked); the
    // others stay as drawn
    let loops = imported("egg-crate-3mm.dxf");
    let (_, out) = refit(&loops, 3.0, Fit::Press, DepthAnchor::KeepOutside);
    assert_eq!(out.changed.len(), 1);
    let fits = out
        .outcomes
        .iter()
        .filter(|o| **o == Outcome::Unchanged(Skip::Fits))
        .count();
    assert_eq!(fits, 23);
}

#[test]
fn the_same_design_and_settings_give_the_same_points() {
    for name in ["box-3mm.svg", "egg-crate-3mm.dxf"] {
        let loops = imported(name);
        let (_, a) = refit(&loops, 4.37, Fit::Slip, DepthAnchor::KeepInside);
        let (_, b) = refit(&loops, 4.37, Fit::Slip, DepthAnchor::KeepInside);
        assert_eq!(a, b, "{name}");
        assert_ne!(a.loops, loops);
    }
}

#[test]
fn a_box_from_the_box_tool_refitted_from_6_to_9_mm_is_a_9_mm_design() {
    // slotfit refits the same shapes to the same points (within 0.005 mm), either way round
    let loops = box_loops(6.0, 12.0);
    for depth in [DepthAnchor::KeepOutside, DepthAnchor::KeepInside] {
        let (d, out) = refit(&loops, 9.0, Fit::Snug, depth);
        assert!(out
            .outcomes
            .iter()
            .all(|o| *o == Outcome::Adjusted { measure_mm: 9.0 }));
        let again = fit_joints::detect(&out.loops, &Settings::default());
        let g = &again.analysis.thickness.groups;
        assert_eq!(g.len(), 1, "{depth:?}: {g:?}");
        assert!((g[0].design - 9.0).abs() < 0.01, "{depth:?}: {g:?}");
        assert_eq!(feature_counts(&again), feature_counts(&d));
        check_mates(&again);
        check_finger_mates(&again);
        // and back to 6 mm gives the box tool's shapes again
        let (_, back) = refit(&out.loops, 6.0, Fit::Snug, depth);
        assert_eq!(back.loops, loops, "{depth:?}");
    }
}
