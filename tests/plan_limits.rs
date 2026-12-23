//! Limits of the cut planning: too many rings or passes refuse the operation, never leave a part uncut or cut deeper per pass than
//! asked; and ramps and helical entries go down no faster than the plunge feed.
use patiocnc_core::opkind::{OpKind, Setting};
use patiocnc_core::toolpath::{generate_cached, Cache, Cancel, NoteCode};
use patiocnc_core::{generate, shapes, ProjectData, Units};

/// A `size` mm square cut by an operation of `kind` with a flat end mill of `dia` mm, 1 mm deep in one pass.
fn square(kind: OpKind, size: f64, dia: f64) -> ProjectData {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    (d.stock.w, d.stock.h, d.stock.t) = (size + 40.0, size + 40.0, 20.0);
    d.loops.push(shapes::new_rect(
        [20.0, 20.0],
        [20.0 + size, 20.0 + size],
        0.0,
        None,
    ));
    patiocnc_core::ids::normalize(d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    // (an inlay comes with its plug, after it; a new profile starts as an outside one)
    let _ = shapes::add_operation(d, &sel, kind);
    let op = &mut d.ops[0];
    if kind.is_profile() {
        op.p.kind = kind;
    }
    assert_eq!(op.p.kind, kind);
    (op.p.depth, op.p.d_man, op.p.pass_depth) = (1.0, true, Some(1.0));
    (op.p.ramp, op.p.tabs) = (false, false);
    let id = op.p.tool.clone();
    let t = d.tools.iter_mut().find(|t| t.id == id).unwrap();
    if t.shape == "flat" {
        t.dia = dia;
    }
    f.data
}

fn tool<'a>(d: &'a mut ProjectData, id: &str) -> &'a mut patiocnc_core::model::Tool {
    d.tools.iter_mut().find(|t| t.id == id).unwrap()
}

/// The code and setting of the refusal `d` gets, which names operation `n`.
fn refusal(d: &ProjectData, n: usize) -> (NoteCode, Option<Setting>) {
    let e =
        generate_cached(d, Units::Metric, &Cache::new(), &Cancel::never()).expect_err("refused");
    let note = e.note().expect("a refusal, not a cancel");
    assert!(
        note.text.contains(&format!("peration {n}")),
        "{}",
        note.text
    );
    (note.code, note.context().setting)
}

/// How far from the middle of the square the nearest cut stays, mm.
fn left_in_the_middle(d: &ProjectData) -> f64 {
    let c = d.stock.w / 2.0;
    generate(d, Units::Metric)
        .unwrap()
        .moves
        .iter()
        .filter(|m| m.cut)
        .map(|m| (m.to[0] - c).abs().max((m.to[1] - c).abs()))
        .fold(f64::MAX, f64::min)
}

#[test]
fn a_pocket_of_a_thousand_rings_is_cleared_to_its_middle() {
    for troch in [false, true] {
        let mut d = square(OpKind::Pocket, 100.0, 0.5);
        let id = d.ops[0].p.tool.clone();
        tool(&mut d, &id).so = 10.0;
        d.ops[0].p.troch = troch;
        let left = left_in_the_middle(&d);
        assert!(left < 0.25, "trochoidal {troch}: {left:.2} mm uncut");
    }
}

#[test]
fn a_pocket_of_too_many_rings_is_refused() {
    for troch in [false, true] {
        let mut d = square(OpKind::Pocket, 100.0, 0.5);
        let id = d.ops[0].p.tool.clone();
        tool(&mut d, &id).so = 1.0;
        d.ops[0].p.troch = troch;
        assert_eq!(
            refusal(&d, 1),
            (NoteCode::PocketTooManyRings, Some(Setting::Tool))
        );
    }
}

#[test]
fn a_second_tool_that_needs_too_many_passes_is_refused() {
    // the Corners tool of a pocket: its own pass depth
    let mut d = square(OpKind::Pocket, 40.0, 6.0);
    let mut small = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
    (small.id, small.dia, small.pd) = ("small".into(), 2.0, 0.0001);
    d.tools.push(small);
    d.ops[0].p.rest = Some("small".into());
    assert_eq!(
        refusal(&d, 1),
        (NoteCode::TooManyPasses, Some(Setting::Rest))
    );
    tool(&mut d, "small").pd = 0.5;
    generate(&d, Units::Metric).unwrap();

    // an inlay's flat end mill
    let mut d = square(OpKind::Inlay, 40.0, 3.0);
    generate(&d, Units::Metric).unwrap();
    d.ops[0].p.pass_depth = Some(0.0001);
    assert_eq!(refusal(&d, 1).0, NoteCode::TooManyPasses);
}

#[test]
fn a_finishing_pass_of_too_many_steps_is_refused() {
    let mut d = square(OpKind::Outside, 40.0, 3.0);
    d.ops[0].p.w_leave = Some(0.3);
    generate(&d, Units::Metric).unwrap();
    d.ops[0].p.f_pass = Some(0.0001);
    assert_eq!(
        refusal(&d, 1),
        (NoteCode::TooManyPasses, Some(Setting::FinishPass))
    );
}

/// A ball nose carves in offset rings (0.05 mm apart at the least) to the middle of the shape, however wide it is.
#[test]
fn a_wide_v_carve_with_a_ball_nose_is_carved_to_its_middle_or_refused() {
    let carve = |size: f64| {
        let mut d = square(OpKind::VCarve, size, 3.0);
        let id = d.ops[0].p.tool.clone();
        let t = tool(&mut d, &id);
        (t.shape, t.dia, t.so) = ("ball".into(), 3.0, 1.0);
        d
    };
    let left = left_in_the_middle(&carve(320.0));
    assert!(left < 0.1, "{left:.2} mm uncut");
    assert_eq!(
        refusal(&carve(420.0), 1).0,
        NoteCode::VcarveFloorTooManyRings
    );
}

/// Every move that goes down on its way, in each kind of entry: as the written program is read back.
#[test]
fn ramps_and_helical_entries_go_down_no_faster_than_the_plunge_feed() {
    let (feed, plunge) = (1000.0, 250.0);
    for helix in [false, true] {
        for units in [Units::Metric, Units::Imperial] {
            let mut d = square(OpKind::Inside, 4.0, 3.0);
            if helix {
                d = square(OpKind::Pocket, 12.0, 3.0);
            }
            let id = d.ops[0].p.tool.clone();
            let t = tool(&mut d, &id);
            (t.feed, t.plunge) = (feed, plunge);
            let p = &mut d.ops[0].p;
            (p.depth, p.pass_depth) = (3.0, Some(3.0));
            (p.ramp, p.helix) = (!helix, helix);
            p.helix_a = Some(45.0);
            let out = generate(&d, units).unwrap();
            let r = patiocnc_core::replay::replay(&out.lines, &d);
            let (mut slowed, mut full) = (0, 0);
            for m in r.moves.iter().filter(|m| m.cut) {
                let xy = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
                let drop = m.from[2] - m.to[2];
                if xy < 0.1 {
                    continue;
                }
                if drop > 0.01 {
                    let down = m.feed * drop / xy.hypot(drop);
                    assert!(down < plunge * 1.03, "helix {helix}: {down:.0} mm/min down");
                    slowed += usize::from(m.feed < feed * 0.9);
                } else {
                    full += usize::from((m.feed - feed).abs() < 2.0);
                }
            }
            assert!(slowed > 0 && full > 0, "helix {helix}: {slowed} {full}");
        }
    }
}
