//! What the maintainer decided after the toolpath hunt: warnings that were missing, and cuts that are gentler or left out.
use crate::safe_cuts::{add, job, mill};
use patiocnc_core::checks::{self, Finding, Kind};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Machine, Tool};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::toolpath::{Note, NoteCode, NoteLevel};
use patiocnc_core::{generate, shapes, Output, ProjectData, Units};

fn cut(d: &ProjectData) -> Output {
    generate(d, Units::Metric).unwrap()
}

fn found(d: &ProjectData, kind: Kind) -> Vec<Finding> {
    let all = checks::run(d, &cut(d));
    all.into_iter().filter(|f| f.kind == kind).collect()
}

fn note(o: &Output, code: NoteCode) -> Option<&Note> {
    o.notes.iter().find(|n| n.code == code)
}

fn end_mill() -> Tool {
    mill("flat", 6.0, 3.0, 22.0)
}

/// Two parts beside each other, `gap` mm apart, cut free with tabs.
fn pair(gap: f64) -> ProjectData {
    let second = [55.0 + gap, 18.0, 85.0 + gap, 52.0];
    let mut d = job(
        OpKind::Outside,
        [150.0, 80.0, 12.0],
        end_mill(),
        12.0,
        &[[15.0, 15.0, 55.0, 65.0], second],
    );
    d.ops[0].p.tabs = true;
    d
}

#[test]
fn a_cut_through_the_tab_of_the_next_part_is_warned_about() {
    for gap in [6.1, 8.0, 10.0] {
        let f = found(&pair(gap), Kind::TabCut);
        assert_eq!(f.len(), 1, "gap {gap}");
        assert!(f[0].msg.contains("its own cut round the next part"));
        assert!(f[0].msg.contains("at least 12.0 mm"), "{}", f[0].msg);
        assert!((52.0..=59.0 + gap).contains(&f[0].at[0]), "{:?}", f[0].at);
    }
    assert!(found(&pair(12.5), Kind::TabCut).is_empty());
    // with a skin at the bottom the tabs hold nothing, and nothing is loose
    let mut d = pair(6.1);
    d.ops[0].p.depth = 11.0;
    assert!(found(&d, Kind::TabCut).is_empty());
}

/// The cause a tab fails for is the real one: there may be no other part.
#[test]
fn tabs_below_the_stock_and_on_a_tight_curve_are_told_apart_from_neighbours() {
    let mut d = pair(40.0);
    (d.ops[0].p.depth, d.ops[0].p.tab_h) = (15.0, Some(2.0));
    let f = found(&d, Kind::TabCut);
    assert!(
        f[0].msg.contains("are below the stock and hold nothing"),
        "{}",
        f[0].msg
    );
    assert!(f[0].msg.contains("it cuts 3.0 mm through"), "{}", f[0].msg);
    d.ops[0].p.tab_h = Some(7.0);
    assert!(found(&d, Kind::TabCut).is_empty());
    // exactly as high as the cut goes below the stock
    (d.ops[0].p.depth, d.ops[0].p.tab_h) = (12.3, Some(0.3));
    assert_eq!(found(&d, Kind::TabCut).len(), 1);
    let mut d = job(OpKind::Inside, [80.0, 80.0, 12.0], end_mill(), 12.0, &[]);
    let op = OperationId::from_wire(1);
    d.loops.push(shapes::new_circle([40.0, 40.0], 7.2, op));
    d.ops[0].p.tabs = true;
    // the ramps beside a tab of 2 mm leave it a foot wide enough to hold; those of a low one do not
    assert!(found(&d, Kind::TabCut).is_empty());
    d.ops[0].p.tab_h = Some(0.5);
    let f = found(&d, Kind::TabCut);
    assert!(f[0].msg.contains("by its own cut"), "{}", f[0].msg);
}

/// What is left in the middle of a small hole can be too small to need a tab, also when the cut goes over the tabs.
#[test]
fn a_tab_on_a_core_too_small_to_be_thrown_is_no_warning() {
    let op = OperationId::from_wire(1);
    for (kind, r, warned) in [
        (OpKind::Inside, 6.4, false),
        (OpKind::Inside, 7.2, true),
        (OpKind::Online, 3.95, false),
        (OpKind::Online, 4.2, true),
    ] {
        let mut d = job(kind, [80.0, 80.0, 12.0], end_mill(), 12.0, &[]);
        d.loops.push(shapes::new_circle([40.0, 40.0], r, op));
        (d.ops[0].p.tabs, d.ops[0].p.tab_h) = (true, Some(0.3));
        let f = found(&d, Kind::TabCut);
        assert_eq!(!f.is_empty(), warned, "{kind:?}, radius {r}: {f:?}");
    }
    // a long thin shape that parts the stock: its tabs hold the two halves together, until a groove cuts them
    for kind in [OpKind::Online, OpKind::Inside] {
        let mut d = job(kind, [80.0, 80.0, 12.0], end_mill(), 12.0, &[]);
        patiocnc_core::ids::normalize(&mut d);
        let thin = shapes::new_rect([-10.0, 36.0], [90.0, 43.5], 0.0, op);
        d.loops.push(thin);
        d.ops[0].p.tabs = true;
        d.ops[0].p.tab_pts = Some(
            [20.0, 60.0]
                .map(|x| shapes::tab_anchor(&d.loops, d.loops[0].id, [x, 36.0]).unwrap())
                .into(),
        );
        add(&mut d, 2, OpKind::Pocket, end_mill(), 12.0);
        let groove = shapes::new_rect([5.0, 30.0], [75.0, 38.5], 0.0, OperationId::from_wire(2));
        d.loops.push(groove);
        assert_eq!(found(&d, Kind::TabCut).len(), 1, "{kind:?}");
    }
    // a short one that parts a narrow batten
    let mut d = job(OpKind::Online, [100.0, 9.0, 12.0], end_mill(), 12.0, &[]);
    d.loops
        .push(shapes::new_rect([50.0, -0.5], [53.0, 9.5], 0.0, op));
    d.ops[0].p.tabs = true;
    assert_eq!(found(&d, Kind::TabCut).len(), 1);
    // a wide cutter further away parts the strip that the tab holds
    let mut d = job(OpKind::Online, [120.0, 110.0, 12.0], end_mill(), 12.0, &[]);
    d.loops
        .push(shapes::new_rect([56.0, 50.0], [59.0, 59.0], 0.0, op));
    d.ops[0].p.tabs = true;
    d.ops[0].p.tab_w = Some(3.0);
    add(
        &mut d,
        2,
        OpKind::Online,
        mill("flat", 20.0, 6.0, 30.0),
        12.0,
    );
    for y in [41.5, 67.5] {
        let slot = shapes::new_poly(&[[-15.0, y], [90.0, y]], false, OperationId::from_wire(2));
        d.loops.push(slot.unwrap());
    }
    assert!(!found(&d, Kind::TabCut).is_empty());
}

#[test]
fn another_operation_that_cuts_a_tab_is_named() {
    let mut d = job(
        OpKind::Outside,
        [100.0, 80.0, 12.0],
        end_mill(),
        12.0,
        &[[20.0, 20.0, 60.0, 60.0]],
    );
    patiocnc_core::ids::normalize(&mut d);
    d.ops[0].p.tabs = true;
    d.ops[0].p.tab_pts = Some(vec![shapes::tab_anchor(
        &d.loops,
        d.loops[0].id,
        [60.0, 40.0],
    )
    .unwrap()]);
    assert!(found(&d, Kind::TabCut).is_empty());
    // a groove along the edge the tab holds on to
    add(&mut d, 2, OpKind::Pocket, end_mill(), 11.5);
    let op = OperationId::from_wire(2);
    d.loops
        .push(shapes::new_rect([61.0, 25.0], [75.0, 55.0], 0.0, op));
    let f = found(&d, Kind::TabCut);
    assert_eq!((f.len(), f[0].count), (1, 1));
    assert!(f[0].msg.contains("Operation 2"), "{}", f[0].msg);
    // shallower than the tab's top it leaves the tab alone
    d.ops[1].p.depth = 9.0;
    assert!(found(&d, Kind::TabCut).is_empty());
}

/// How far (mm) the flat feed moves of `o` go with more than 62 % of the cutter's front in wood (a slot as wide as the tool is 100 %).
fn slotted(d: &ProjectData, o: &Output) -> f64 {
    let (cell, r) = (0.2, d.tools[0].dia / 2.0);
    let nx = (d.stock.w / cell) as usize + 1;
    let ny = (d.stock.h / cell) as usize + 1;
    let mut top = vec![0.0f64; nx * ny];
    let mut slot = 0.0f64;
    for m in &o.moves {
        let v = [0, 1, 2].map(|a| m.to[a] - m.from[a]);
        let flat = v[0].hypot(v[1]);
        let n = (flat / 0.2).ceil().max(1.0);
        for i in 0..=n as usize {
            let p = [0, 1, 2].map(|a| m.from[a] + v[a] * i as f64 / n);
            if m.cut && flat > 0.5 * v[2].abs().max(1e-9) && v[2].abs() < 1e-9 {
                let ahead = v[1].atan2(v[0]);
                let ring = (0..36).filter(|k| {
                    let a = ahead + (f64::from(*k) - 17.5) * 5f64.to_radians();
                    let q = [p[0] + (r + 0.1) * a.cos(), p[1] + (r + 0.1) * a.sin()];
                    let at = [
                        (q[0] / cell).round() as usize,
                        (q[1] / cell).round() as usize,
                    ];
                    at[0] < nx && at[1] < ny && top[at[1] * nx + at[0]] > p[2] + 0.1
                });
                if ring.count() as f64 / 36.0 > 0.62 {
                    slot += flat / n;
                }
            }
            if p[2] >= 0.0 {
                continue;
            }
            let span = |c: f64, n: usize| {
                let lo = ((c - r) / cell).ceil().max(0.0) as usize;
                lo..=(((c + r) / cell).floor().max(0.0) as usize).min(n - 1)
            };
            for y in span(p[1], ny) {
                for x in span(p[0], nx) {
                    if (x as f64 * cell - p[0]).hypot(y as f64 * cell - p[1]) <= r {
                        let h = &mut top[y * nx + x];
                        *h = h.min(p[2]);
                    }
                }
            }
        }
    }
    slot
}

#[test]
fn adaptive_clearing_never_cuts_a_slot_as_wide_as_the_tool() {
    // two areas with a passage, an island, and the plain rings to compare with
    let rects = [
        [10.0, 10.0, 50.0, 50.0],
        [49.0, 22.0, 71.0, 38.0],
        [70.0, 10.0, 110.0, 50.0],
        [22.0, 22.0, 32.0, 32.0],
    ];
    let mut d = job(
        OpKind::Pocket,
        [120.0, 60.0, 18.0],
        end_mill(),
        6.0,
        &rects[..1],
    );
    let op = OperationId::from_wire(1);
    let ring = |p: &[[f64; 2]]| shapes::new_poly(p, true, op).unwrap();
    d.loops = vec![
        ring(&[
            [10.0, 10.0],
            [50.0, 10.0],
            [50.0, 22.0],
            [70.0, 22.0],
            [70.0, 10.0],
            [110.0, 10.0],
            [110.0, 50.0],
            [70.0, 50.0],
            [70.0, 38.0],
            [50.0, 38.0],
            [50.0, 50.0],
            [10.0, 50.0],
        ]),
        shapes::new_rect([22.0, 22.0], [32.0, 32.0], 0.0, op),
    ];
    d.ops[0].p.ramp = true;
    let plain = slotted(&d, &cut(&d));
    assert!(
        plain > 200.0,
        "the rings open every wall with a slot: {plain} mm"
    );
    d.ops[0].p.adaptive = true;
    let o = cut(&d);
    // the start of the first circle, before there is any room, in every pass
    let slot = slotted(&d, &o);
    assert!(slot < 10.0, "{slot} mm");
    assert!(note(&o, NoteCode::AdaptiveNarrow).is_none());
}

/// The ring where the rings from the wall and from an island meet waits for both; cut after one of them it is a slot through solid wood.
#[test]
fn adaptive_rings_meet_round_an_island_without_a_slot() {
    let mut d = job(
        OpKind::Pocket,
        [100.0, 100.0, 12.0],
        end_mill(),
        3.0,
        &[[5.0, 5.0, 83.0, 89.5], [40.1, 29.6, 49.7, 45.9]],
    );
    (d.ops[0].p.ramp, d.ops[0].p.adaptive) = (true, true);
    // a large stepover is for the rings: the circles that open the walls keep to a light one
    for (dir, so) in [
        ("climb", None),
        ("conv", None),
        ("climb", Some(25.0)),
        ("conv", Some(40.0)),
    ] {
        (d.ops[0].p.dir, d.ops[0].p.adaptive_so) = (dir.into(), so);
        let slot = slotted(&d, &cut(&d));
        assert!(slot < 10.0, "{dir}, {so:?}: {slot} mm");
    }
}

/// In both directions the loops step on along the side away from the wall, so they do not cut off the corners of an island.
#[test]
fn the_opening_circles_leave_the_corners_of_an_island() {
    for (dir, adaptive) in [("climb", true), ("conv", true), ("conv", false)] {
        let mut d = job(
            OpKind::Pocket,
            [100.0, 100.0, 12.0],
            mill("flat", 12.0, 3.0, 22.0),
            3.0,
            &[[10.0, 10.0, 90.0, 90.0], [40.0, 40.0, 60.0, 60.0]],
        );
        let p = &mut d.ops[0].p;
        (p.ramp, p.dir) = (true, dir.into());
        if adaptive {
            (p.adaptive, p.adaptive_so) = (true, Some(40.0));
        } else {
            (p.troch, p.troch_so) = (true, Some(40.0));
        }
        let o = cut(&d);
        let away = |v: f64| (v - 50.0).abs() - 10.0;
        let mut near = f64::MAX;
        for m in o.moves.iter().filter(|m| m.cut && m.to[2] < 0.0) {
            for i in 0..=20 {
                let f = f64::from(i) / 20.0;
                let q = [0, 1].map(|a| m.from[a] + (m.to[a] - m.from[a]) * f);
                let (x, y) = (away(q[0]), away(q[1]));
                near = near.min(x.max(0.0).hypot(y.max(0.0)));
            }
        }
        assert!(near > 6.0 - 0.03, "{dir}: {near} mm from the island");
        // the circles go round one way
        let [cw, ccw] = ["G2 ", "G3 "].map(|g| o.lines.iter().filter(|l| l.starts_with(g)).count());
        let (circles, few) = if dir == "conv" { (cw, ccw) } else { (ccw, cw) };
        assert!(circles > 100 && few < 10, "{dir}: {cw} G2, {ccw} G3");
        let wrong = checks::run(&d, &o);
        assert!(!wrong.iter().any(|f| f.kind == Kind::Overcut));
        // with a helical entry and no ramp the tool spirals down as well, round the first circle and never straight down
        (d.ops[0].p.ramp, d.ops[0].p.helix) = (false, true);
        let o = cut(&d);
        let first = o.moves.iter().find(|m| m.cut && m.to[2] < -0.5).unwrap();
        let (dx, dy) = (first.to[0] - first.from[0], first.to[1] - first.from[1]);
        let down = first.from[2] - first.to[2];
        assert!(
            down < 0.1 * dx.hypot(dy),
            "{dir}: {down} mm down over {dx}, {dy}"
        );
    }
}

#[test]
fn a_place_too_narrow_for_the_adaptive_opening_is_named() {
    let mut d = job(
        OpKind::Pocket,
        [100.0, 60.0, 18.0],
        end_mill(),
        6.0,
        &[[10.0, 10.0, 90.0, 17.0]],
    );
    d.ops[0].p.adaptive = true;
    let o = cut(&d);
    let n = note(&o, NoteCode::AdaptiveNarrow).expect("7 mm is too narrow for a 6 mm tool");
    assert_eq!(n.level, NoteLevel::Warning);
    assert!(n.text.contains("narrower than 8.4 mm"), "{}", n.text);
    let op = OperationId::from_wire(1);
    d.loops[0] = shapes::new_rect([10.0, 10.0], [90.0, 19.0], 0.0, op);
    assert!(note(&cut(&d), NoteCode::AdaptiveNarrow).is_none());
    // a place with no circles at all counts however small it is, the tip of a sharp corner does not
    d.loops[0] = shapes::new_rect([10.0, 10.0], [22.0, 17.0], 0.0, op);
    assert!(note(&cut(&d), NoteCode::AdaptiveNarrow).is_some());
    let tip = [[10.0, 10.0], [80.0, 12.0], [40.0, 55.0]];
    d.loops[0] = shapes::new_poly(&tip, true, op).unwrap();
    assert!(note(&cut(&d), NoteCode::AdaptiveNarrow).is_none());
}

#[test]
fn parts_the_tool_does_not_fit_between_are_warned_about() {
    // exactly as far apart as the tool is wide gives one line round both, with nothing cut between them
    for gap in [5.0, 6.0] {
        let d = pair(gap);
        let f = found(&d, Kind::TooClose);
        assert_eq!((f.len(), f[0].count), (1, 2));
        let x = f[0].at[0];
        assert!((55.0..=55.0 + gap).contains(&x), "{:?}", f[0].at);
        let between = |p: [f64; 3]| (50.0..66.0).contains(&p[0]) && (25.0..45.0).contains(&p[1]);
        assert!(!cut(&d).moves.iter().any(|m| m.cut && between(m.to)));
    }
    assert!(found(&pair(6.1), Kind::TooClose).is_empty());
    // nothing to separate in a shallow cut, and a smaller tool that follows does separate them
    let mut d = pair(4.0);
    d.ops[0].p.depth = 2.0;
    assert!(found(&d, Kind::TooClose).is_empty());
    d.ops[0].p.depth = 11.7; // all but a skin
    assert_eq!(found(&d, Kind::TooClose).len(), 1);
    d.ops[0].p.depth = 12.0;
    assert_eq!(found(&d, Kind::TooClose).len(), 1);
    add(
        &mut d,
        2,
        OpKind::Outside,
        mill("flat", 3.0, 3.0, 22.0),
        12.0,
    );
    for l in &mut d.loops {
        l.add_operation(OperationId::from_wire(2).unwrap());
    }
    assert!(found(&d, Kind::TooClose).is_empty());
    // a part in the hole of another: cut apart only when the tool fits round it
    let ring = |r: f64| {
        let mut d = job(
            OpKind::Outside,
            [100.0, 100.0, 12.0],
            end_mill(),
            12.0,
            &[[10.0, 10.0, 90.0, 90.0], [20.0, 20.0, 80.0, 80.0]],
        );
        let op = OperationId::from_wire(1);
        d.loops.push(shapes::new_circle([50.0, 50.0], r, op));
        found(&d, Kind::TooClose).len()
    };
    assert_eq!((ring(20.0), ring(26.0)), (0, 1));
}

#[test]
fn an_outline_drawn_twice_is_cut_once_and_said() {
    let one = job(
        OpKind::Outside,
        [80.0, 60.0, 12.0],
        end_mill(),
        6.0,
        &[[15.0, 15.0, 55.0, 45.0]],
    );
    let with = |p: &[[f64; 2]]| {
        let mut d = one.clone();
        d.loops
            .push(shapes::new_poly(p, true, OperationId::from_wire(1)).unwrap());
        d
    };
    // the same rectangle from another corner, the other way round
    let twice = with(&[[55.0, 45.0], [55.0, 15.0], [15.0, 15.0], [15.0, 45.0]]);
    let (a, b) = (cut(&one), cut(&twice));
    assert_eq!(a.moves.len(), b.moves.len());
    assert!(a.moves.iter().zip(&b.moves).all(|(a, b)| a.to == b.to));
    assert!(note(&a, NoteCode::DoubleOutline).is_none());
    // and the checks still see the part
    let mut through = twice.clone();
    through.ops[0].p.depth = 12.0;
    assert_eq!(found(&through, Kind::CutLoose).len(), 1);
    assert_eq!(
        note(&b, NoteCode::DoubleOutline).unwrap().level,
        NoteLevel::Info
    );
    // a hair off
    let near = with(&[[55.04, 45.0], [55.0, 15.0], [15.0, 15.03], [15.0, 45.0]]);
    let o = cut(&near);
    let n = note(&o, NoteCode::NearDoubleOutline).unwrap();
    assert_eq!(n.level, NoteLevel::Warning);
    assert!(note(&a, NoteCode::NearDoubleOutline).is_none());
    // On the line cuts both; a pocket has nothing left to cut, and says why
    let mut line = near.clone();
    line.ops[0].p.kind = OpKind::Online;
    let o = cut(&line);
    let n = note(&o, NoteCode::NearDoubleOutline).unwrap();
    assert!(n.text.contains("both are cut"), "{}", n.text);
    let mut pocket = near.clone();
    pocket.ops[0].p.kind = OpKind::Pocket;
    let e = generate(&pocket, Units::Metric).unwrap_err().to_string();
    assert!(e.contains("almost on top of another one"), "{e}");
}

#[test]
fn the_holder_is_checked_against_the_stock() {
    let mut t = end_mill();
    t.stick = 15.0;
    let mut d = job(
        OpKind::Pocket,
        [100.0, 80.0, 30.0],
        t,
        20.0,
        &[[25.0, 20.0, 75.0, 60.0]],
    );
    let mut m = Machine::default();
    (m.holder_on, m.holder) = (true, Some(20.0));
    d.machine = Some(m);
    let f = found(&d, Kind::HolderStock);
    assert_eq!(f.len(), 1);
    assert!(f[0].at[2] < -15.0, "{:?}", f[0].at);
    let need = "cuts 20.0 mm deep but sticks out only 15.0 mm";
    assert!(f[0].msg.contains(need), "{}", f[0].msg);
    d.tools[0].stick = 20.5;
    assert!(found(&d, Kind::HolderStock).is_empty());
    // deeper than it sticks out, with room for the holder all round: a step along the edge of the stock, cleared first
    d.tools[0].stick = 15.0;
    d.machine.as_mut().unwrap().holder = Some(6.0);
    assert!(found(&d, Kind::HolderStock).is_empty());
    // the wide holder has that room only where a first pocket is wide enough
    d.machine.as_mut().unwrap().holder = Some(20.0);
    d.ops.clear();
    d.loops.clear();
    let t = d.tools[0].clone();
    add(&mut d, 1, OpKind::Pocket, t.clone(), 10.0);
    add(&mut d, 2, OpKind::Pocket, t, 20.0);
    let op = OperationId::from_wire;
    d.loops = vec![
        shapes::new_rect([10.0, 10.0], [90.0, 70.0], 0.0, op(1)),
        shapes::new_rect([25.0, 25.0], [75.0, 55.0], 0.0, op(2)),
    ];
    assert!(found(&d, Kind::HolderStock).is_empty());
    d.loops[1] = shapes::new_rect([14.0, 25.0], [75.0, 55.0], 0.0, op(2));
    assert_eq!(found(&d, Kind::HolderStock).len(), 1);
}

#[test]
fn a_tool_change_names_the_tool() {
    let mut d = job(
        OpKind::Pocket,
        [100.0, 60.0, 12.0],
        end_mill(),
        3.0,
        &[[10.0, 10.0, 40.0, 40.0]],
    );
    let mut t = mill("flat", 3.0, 1.5, 12.0);
    t.name = "Downcut (2 flutes), long".into();
    add(&mut d, 2, OpKind::Pocket, t, 3.0);
    let op = OperationId::from_wire(2);
    d.loops
        .push(shapes::new_rect([50.0, 10.0], [80.0, 40.0], 0.0, op));
    let o = cut(&d);
    let want = "Change tool to 3 mm: Downcut -2 flutes-, long, then touch off Z0 and resume";
    assert!(o.lines.iter().any(|l| l.contains(want)));
    let stops = patiocnc_core::summary::inspect_text(&o.lines, &o.program, "G54").stop_tool_changes;
    assert_eq!(stops, ["3 mm: Downcut -2 flutes-, long"]);
}

#[test]
fn a_bit_with_a_tip_says_how_much_wider_a_flat_point_cuts() {
    let mut t = mill("vbit", 12.7, 3.0, 0.0);
    (t.angle, t.tip) = (90.0, 0.5);
    let mut d = job(
        OpKind::VCarve,
        [80.0, 60.0, 12.0],
        t,
        6.0,
        &[[20.0, 20.0, 60.0, 28.0]],
    );
    let o = cut(&d);
    let n = note(&o, NoteCode::FlatPointWider).unwrap();
    // 0.5 (1 + tan 45 - 1/cos 45)
    assert!(n.text.contains("0.29 mm wider on each side"), "{}", n.text);
    assert_eq!(n.level, NoteLevel::Info);
    d.tools[0].tip = 0.0;
    assert!(note(&cut(&d), NoteCode::FlatPointWider).is_none());
}

#[test]
fn a_piece_that_comes_loose_inside_a_shape_is_warned_about() {
    for (kind, side) in [(OpKind::Inside, 30.0), (OpKind::Online, 30.0)] {
        let mut d = job(
            kind,
            [80.0, 80.0, 12.0],
            end_mill(),
            12.0,
            &[[20.0, 20.0, 20.0 + side, 20.0 + side]],
        );
        let loose = |d: &ProjectData| found(d, Kind::CutLoose).len();
        assert_eq!(loose(&d), 1, "{kind:?}");
        // held by tabs, by a skin, or not there at all
        d.ops[0].p.tabs = true;
        assert_eq!(loose(&d), 0, "{kind:?} with tabs");
        d.ops[0].p.tabs = false;
        d.ops[0].p.depth = 11.5;
        assert_eq!(loose(&d), 0, "{kind:?} with a skin");
        d.ops[0].p.depth = 12.0;
        let op = OperationId::from_wire(1);
        d.loops[0] = shapes::new_rect([20.0, 20.0], [33.0, 33.0], 0.0, op);
        assert_eq!(loose(&d), usize::from(kind == OpKind::Online), "{kind:?}");
    }
    // a disc cut out of a plate, both on the line: a tab on the plate does not hold the disc, and a double is one piece
    let mut d = job(
        OpKind::Online,
        [160.0, 140.0, 12.0],
        end_mill(),
        12.0,
        &[[20.0, 20.0, 120.0, 110.0]],
    );
    let op = OperationId::from_wire(1);
    d.loops.push(shapes::new_circle([70.0, 65.0], 20.0, op));
    d.loops.push(d.loops[0].clone());
    patiocnc_core::ids::normalize(&mut d);
    let count = |d: &ProjectData| found(d, Kind::CutLoose).first().map(|f| f.count);
    assert_eq!(count(&d), Some(2));
    d.ops[0].p.tabs = true;
    let tab = |i: usize, at| shapes::tab_anchor(&d.loops, d.loops[i].id, at).unwrap();
    let (plate, disc) = (tab(0, [20.0, 60.0]), tab(1, [90.0, 65.0]));
    d.ops[0].p.tab_pts = Some(vec![plate]);
    let f = found(&d, Kind::CutLoose);
    assert_eq!((f.len(), f[0].count), (1, 1));
    assert!((f[0].at[0] - 70.0).hypot(f[0].at[1] - 65.0) < 1.0);
    d.ops[0].p.tab_pts = Some(vec![plate, disc]);
    assert_eq!(count(&d), None);
    // the island of an inside profile, with the ring round it narrower than two cuts and wider
    let island = |ring: f64| {
        let mut d = job(
            OpKind::Inside,
            [120.0, 120.0, 12.0],
            end_mill(),
            12.0,
            &[[0.0; 4]],
        );
        d.loops = vec![
            shapes::new_circle([60.0, 60.0], 20.0 + ring, op),
            shapes::new_circle([60.0, 60.0], 20.0, op),
        ];
        patiocnc_core::ids::normalize(&mut d);
        d
    };
    assert_eq!(count(&island(10.0)), Some(1));
    let mut d = island(30.0);
    assert_eq!(count(&d), Some(2));
    let outer = shapes::tab_anchor(&d.loops, d.loops[0].id, [110.0, 60.0]).unwrap();
    d.ops[0].p.tabs = true;
    assert_eq!(count(&d), None);
    d.ops[0].p.tab_pts = Some(vec![outer]);
    assert_eq!(count(&d), Some(1));
    // tabs that are too wide for the way round are not made
    for (kind, r) in [
        (OpKind::Online, 9.0),
        (OpKind::Inside, 12.0),
        (OpKind::Outside, 6.0),
    ] {
        let mut d = island(30.0);
        d.ops[0].p.kind = kind;
        d.loops = vec![shapes::new_circle([60.0, 60.0], r, op)];
        d.ops[0].p.tabs = true;
        d.ops[0].p.tab_w = Some(5.0);
        assert_eq!(count(&d), None, "{kind:?}");
        d.ops[0].p.tab_w = Some(20.0);
        let f = found(&d, Kind::CutLoose);
        assert_eq!(f.len(), 1, "{kind:?}");
        assert!(f[0].msg.contains("tabs narrower"), "{}", f[0].msg);
        assert!((f[0].at[0] - 60.0).hypot(f[0].at[1] - 60.0) < 0.5);
    }
    // a tab on the corner of a small square does hold it
    let small = mill("flat", 3.0, 3.0, 22.0);
    let square = [[20.0, 20.0, 30.0, 30.0]];
    let mut d = job(OpKind::Inside, [80.0, 80.0, 12.0], small, 12.0, &square);
    d.ops[0].p.tabs = true;
    assert_eq!(count(&d), None);
    // a hole that a pocket has cleared first leaves nothing loose
    let mut d = job(
        OpKind::Pocket,
        [80.0, 80.0, 12.0],
        end_mill(),
        12.0,
        &[[20.0, 20.0, 50.0, 50.0]],
    );
    add(&mut d, 2, OpKind::Inside, end_mill(), 12.0);
    d.loops[0].add_operation(OperationId::from_wire(2).unwrap());
    assert!(found(&d, Kind::CutLoose).is_empty());
}

#[test]
fn a_safe_height_of_zero_is_warned_about() {
    let mut d = job(
        OpKind::Pocket,
        [80.0, 60.0, 12.0],
        end_mill(),
        3.0,
        &[[15.0, 15.0, 55.0, 45.0]],
    );
    assert!(found(&d, Kind::SafeHeight).is_empty());
    d.job.safe = 0.0;
    let f = found(&d, Kind::SafeHeight);
    assert!(
        f.len() == 1 && f[0].msg.starts_with("The safe height is 0 mm"),
        "{f:?}"
    );
}

/// The notch of a corner relief is opened pass by pass as well, not by the finishing pass alone.
#[test]
fn a_corner_relief_is_cut_in_the_depth_passes_too() {
    for corners in ["tbone", "tbone-short", "dogbone"] {
        let mut d = job(
            OpKind::Inside,
            [80.0, 60.0, 18.0],
            end_mill(),
            18.0,
            &[[10.0, 10.0, 60.0, 50.0]],
        );
        d.ops[0].p.corners = Some(corners.into());
        d.ops[0].p.w_leave = Some(0.2);
        let o = cut(&d);
        // how deep each notch is after each move into it
        let mut lowest = std::collections::HashMap::new();
        for m in o.moves.iter().filter(|m| m.cut) {
            let [x, y, z] = m.to;
            let near = |v: f64, walls: [f64; 2]| walls.iter().any(|w| (v - w).abs() < 2.8);
            if near(x, [10.0, 60.0]) || near(y, [10.0, 50.0]) {
                let was = lowest.entry([x > 35.0, y > 30.0]).or_insert(0.0f64);
                assert!(*was - z < 3.01, "{corners}: from {was} to {z} at once");
                *was = was.min(z);
            }
        }
        assert_eq!(lowest.len(), 4, "{corners}: a notch in each corner");
        assert!(lowest.values().all(|z| *z < -17.99));
    }
}

#[test]
fn a_corner_sharper_than_45_degrees_gets_no_relief() {
    let mut d = job(
        OpKind::Inside,
        [120.0, 80.0, 12.0],
        end_mill(),
        6.0,
        &[[10.0, 10.0, 60.0, 50.0]],
    );
    let op = OperationId::from_wire(1);
    // 30 degrees at the left, 75 at the other two
    let half = 80.0 * 15f64.to_radians().tan();
    let tri = [[15.0, 40.0], [95.0, 40.0 - half], [95.0, 40.0 + half]];
    d.loops[0] = shapes::new_poly(&tri, true, op).unwrap();
    d.ops[0].p.corners = Some("dogbone".into());
    let o = cut(&d);
    let n = note(&o, NoteCode::CornerReliefTooSharp).unwrap();
    assert!(
        n.text.contains("1 corner is sharper than 45°"),
        "{}",
        n.text
    );
    d.ops[0].p.corners = None;
    let plain = cut(&d);
    let left = |o: &Output| {
        let xs = o.moves.iter().filter(|m| m.cut).map(|m| m.to[0]);
        xs.fold(f64::INFINITY, f64::min)
    };
    assert!((left(&o) - left(&plain)).abs() < 1e-9);
    assert!(
        o.moves.len() > plain.moves.len(),
        "the other two keep theirs"
    );
}
