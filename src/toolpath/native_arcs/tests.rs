//! CV3b: runs of cuts along a native arc become that arc, and nothing else does.
use super::*;
use crate::curve::Contour as Curve0;
use crate::model::{LoopData, ProjectData, Units};
use crate::opkind::OpKind;
use crate::program::Event;
use crate::toolpath::oppath::{arc_points_within, Seg, ARC_CHORD_TOL};

mod walls;

fn cut(x: f64, y: f64, feed: f64) -> Item {
    Item::Move(Seg::new(
        false,
        [Some(x), Some(y), Some(-1.0)],
        feed,
        MoveKind::Cut,
        1,
        false,
    ))
}

/// [`super::restore`] that is never cancelled.
fn restore(items: &mut Vec<Item>, from: [f64; 3], circles: &[Circle], tol: f64) -> usize {
    super::restore(items, from, circles, tol, tol, &Cancel::new()).expect("not cancelled")
}

fn circle(c: [f64; 2], r: f64, a0: f64, sweep: f64) -> Circle {
    Circle {
        c,
        r,
        spans: vec![(a0, sweep)],
    }
}

/// Points on a circle every `step` radians from `a0` (rounded to the µm grid, as derived points are).
fn on_circle(c: [f64; 2], r: f64, a0: f64, step: f64, n: usize) -> Vec<[f64; 2]> {
    (0..=n)
        .map(|k| {
            let a = a0 + step * k as f64;
            [
                ((c[0] + r * a.cos()) * 1000.0).round() / 1000.0,
                ((c[1] + r * a.sin()) * 1000.0).round() / 1000.0,
            ]
        })
        .collect()
}

fn arcs_of(items: &[Item]) -> Vec<ArcSeg> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Arc(a) => Some(**a),
            _ => None,
        })
        .collect()
}

#[test]
fn a_run_of_chords_on_a_drawn_arc_becomes_that_arc() {
    let c = circle([10.0, 5.0], 15.0, 0.0, TAU / 2.0);
    for (ccw, step) in [(true, 0.05), (false, -0.05)] {
        let a0 = if ccw { 0.0 } else { TAU / 2.0 };
        let p = on_circle(c.c, c.r, a0, step, 60);
        let mut items: Vec<Item> = p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
        let made = restore(
            &mut items,
            [p[0][0], p[0][1], -1.0],
            std::slice::from_ref(&c),
            0.005,
        );
        assert_eq!(made, 1);
        assert_eq!(items.len(), 1);
        let a = arcs_of(&items)[0];
        assert_eq!(
            (a.center, a.to, a.ccw, a.tol, a.feed),
            (c.c, p[60], ccw, 0.005, 1000.0)
        );
    }
}

#[test]
fn a_full_lap_ends_on_its_arc_and_a_lone_chord_stays_straight() {
    // a run stops short of a whole turn: the lap's last chord goes on along the arc just made, so it becomes an arc too
    let c = circle([10.0, 5.0], 15.0, 0.0, TAU);
    let p = on_circle(c.c, c.r, 0.0, TAU / 256.0, 256);
    let mut items: Vec<Item> = p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
    let made = restore(
        &mut items,
        [p[0][0], p[0][1], -1.0],
        std::slice::from_ref(&c),
        0.005,
    );
    assert_eq!(made, 2);
    assert!(items.iter().all(|i| matches!(i, Item::Arc(_))), "{items:?}");
    assert_eq!(arcs_of(&items)[1].to, p[256]);
    // a chord back the other way after the lap does not go on along it: it stays straight
    let mut back: Vec<Item> = p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
    back.push(cut(p[255][0], p[255][1], 1000.0));
    restore(
        &mut back,
        [p[0][0], p[0][1], -1.0],
        std::slice::from_ref(&c),
        0.005,
    );
    assert!(matches!(back.last(), Some(Item::Move(_))), "{back:?}");
    // the same chord on its own, with no arc before it, is not taken for the circle
    let mut lone = vec![cut(p[256][0], p[256][1], 1000.0)];
    assert_eq!(
        restore(
            &mut lone,
            [p[255][0], p[255][1], -1.0],
            std::slice::from_ref(&c),
            0.005
        ),
        0
    );
    assert!(matches!(lone[0], Item::Move(_)));
}

#[test]
fn lines_polygons_and_points_off_the_drawn_arc_stay_straight() {
    let c = circle([0.0, 0.0], 10.0, 0.0, TAU / 4.0);
    let one = |pts: &[[f64; 2]], c: &Circle| {
        let mut items: Vec<Item> = pts[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
        let before = format!("{items:?}");
        let made = restore(
            &mut items,
            [pts[0][0], pts[0][1], -1.0],
            std::slice::from_ref(c),
            0.005,
        );
        assert_eq!(made, 0, "{pts:?}");
        assert_eq!(format!("{items:?}"), before);
    };
    // a hexagon's corners lie on the circle, but its sides stand far inside it
    one(
        &on_circle(c.c, c.r, 0.0, TAU / 6.0, 3),
        &circle([0.0, 0.0], 10.0, 0.0, TAU - 1e-3),
    );
    // the circle beyond the drawn quarter: not part of the drawing
    one(&on_circle(c.c, c.r, TAU / 2.0, 0.05, 20), &c);
    // a straight line through two points of the circle
    one(&[[10.0, 0.0], [5.0, 5.0], [0.0, 10.0]], &c);
    // a single chord is not a run
    one(&on_circle(c.c, c.r, 0.0, 0.05, 1), &c);
}

#[test]
fn a_feed_change_ends_the_run_and_the_rest_stays() {
    let c = circle([0.0, 0.0], 10.0, 0.0, TAU / 2.0);
    let p = on_circle(c.c, c.r, 0.0, 0.05, 20);
    let mut items: Vec<Item> = p[1..]
        .iter()
        .enumerate()
        .map(|(i, q)| cut(q[0], q[1], if i < 10 { 1000.0 } else { 500.0 }))
        .collect();
    let made = restore(
        &mut items,
        [p[0][0], p[0][1], -1.0],
        std::slice::from_ref(&c),
        0.005,
    );
    assert_eq!(made, 2);
    let a = arcs_of(&items);
    assert_eq!(
        (a[0].to, a[0].feed, a[1].to, a[1].feed),
        (p[10], 1000.0, p[20], 500.0)
    );
}

#[test]
fn written_as_chords_an_arc_keeps_to_its_own_tolerance() {
    for tol in [0.00125, 0.005, ARC_CHORD_TOL] {
        let (c, r) = ([0.0, 0.0], 15.0);
        let from = [r, 0.0, -1.0];
        let pts = arc_points_within(from, c, TAU / 2.0, [-r, 0.0, -1.0], tol);
        let mut prev = from;
        for q in &pts {
            let mid = [(prev[0] + q[0]) / 2.0, (prev[1] + q[1]) / 2.0];
            let sag = r - mid[0].hypot(mid[1]);
            assert!(sag <= tol + 1e-12, "{tol}: {sag}");
            prev = *q;
        }
    }
}

/// A slot of two lines and two half circles (radius 15, centres 30,50 and 70,50), native or as points only, cut by `kind`.
fn slot_job(kind: OpKind, native: bool, arcs: bool) -> ProjectData {
    let c = Curve0::new([30.0, 35.0])
        .line([70.0, 35.0])
        .arc([70.0, 65.0], 1.0)
        .line([30.0, 65.0])
        .arc([30.0, 35.0], 1.0)
        .close()
        .unwrap();
    let mut l: LoopData =
        crate::shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None).unwrap();
    l.set_native(c, None).unwrap();
    if !native {
        let pts: Vec<[f64; 2]> = l
            .pts
            .chunks(2)
            .map(|q| [q[0] as f64 / 1000.0, q[1] as f64 / 1000.0])
            .collect();
        l = crate::shapes::new_poly(&pts, true, None).unwrap();
    }
    let mut d = crate::shapes::blank_project().data;
    d.loops.push(l);
    crate::ids::normalize(&mut d);
    let sel: crate::selection::Selection = [d.loops[0].id].into_iter().collect();
    crate::shapes::add_operation(&mut d, &sel, kind);
    d.ops[0].p.kind = kind;
    d.ops[0].p.depth = 3.0;
    d.ops[0].p.tabs = false;
    crate::machines::set_prop(
        d.machine.get_or_insert_with(Default::default),
        "arcs",
        crate::post::PropValue::Bool(arcs),
    );
    d
}

/// The planned arcs of the program, their centres in stock coordinates.
fn arc_centres(d: &ProjectData, units: Units) -> Vec<[f64; 2]> {
    let o = crate::toolpath::generate(d, units).unwrap();
    let (ox, oy) = crate::toolpath::emit::zero_offsets(&d.stock);
    o.program
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Arc(a) => Some([a.center[0] + ox, a.center[1] + oy]),
            _ => None,
        })
        .collect()
}

#[test]
fn on_line_profile_cuts_a_native_slot_with_its_exact_arcs() {
    for units in [Units::Metric, Units::Imperial] {
        let c = arc_centres(&slot_job(OpKind::Online, true, true), units);
        assert!(c.len() >= 2, "{units:?}");
        for p in &c {
            let near = |q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-9;
            assert!(near([70.0, 50.0]) || near([30.0, 50.0]), "{p:?}");
        }
    }
    // a shape of points only gets no planned arcs (the post's fitter still may), and arcs off writes none
    assert!(arc_centres(&slot_job(OpKind::Online, false, true), Units::Metric).is_empty());
    assert!(arc_centres(&slot_job(OpKind::Online, true, false), Units::Metric).is_empty());
    // compensated walls: `tests/walls.rs`
}

#[test]
fn draw_draws_a_native_slot_with_its_exact_arcs() {
    let mut d = slot_job(OpKind::Draw, true, true);
    let mut pen = d.tools[0].clone();
    pen.shape = "pen".into();
    pen.id = "pen-1".into();
    d.ops[0].p.tool = pen.id.clone();
    d.tools.push(pen);
    assert!(!arc_centres(&d, Units::Metric).is_empty());
}

#[test]
fn a_post_too_coarse_for_the_job_accuracy_is_refused() {
    let mut d = slot_job(OpKind::Online, true, true);
    // the built-in post writes 4 decimals in inches: 0.0018 mm in X and Y, inside 0.005 mm but not 0.00125 mm
    assert!(crate::toolpath::generate(&d, Units::Imperial).is_ok());
    d.job.acc = Some(0.005);
    let e = crate::toolpath::generate(&d, Units::Imperial).unwrap_err();
    assert!(e.contains("rounds X and Y"), "{e}");
    assert!(crate::toolpath::generate(&d, Units::Metric).is_ok());
    // a job of points only at the default accuracy is not asked for it, whatever the post
    let legacy = slot_job(OpKind::Online, false, true);
    assert!(crate::toolpath::generate(&legacy, Units::Imperial).is_ok());
}

#[test]
fn a_native_circle_or_a_start_on_an_arc_exports_with_arcs_on() {
    // found in review: the still cut after the plunge stood between the plunge and the first arc, a line the cross-check could
    // not pair. Each of these failed to export.
    let circle = Curve0::new([60.0, 50.0])
        .arc([40.0, 50.0], 1.0)
        .arc([60.0, 50.0], 1.0)
        .close()
        .unwrap();
    let mut jobs = Vec::new();
    let mut d = slot_job(OpKind::Online, true, true);
    d.loops[0].set_native(circle, None).unwrap();
    d.ops[0].p.ramp = false;
    jobs.push(d);
    for passes in [None, Some(1.0)] {
        let mut d = slot_job(OpKind::Online, true, true);
        d.loops[0].start = crate::shapes::places::round(&d.loops[0], 0.2296);
        d.ops[0].p.pass_depth = passes;
        jobs.push(d);
    }
    let mut d = slot_job(OpKind::Online, true, true);
    let m = crate::curve::Affine {
        a: -1.0,
        d: 1.0,
        e: 150.0,
        ..crate::curve::Affine::IDENTITY
    };
    assert!(d.loops[0].transform_native(&m, true));
    d.ops[0].p.pass_depth = Some(1.0);
    jobs.push(d);
    for (i, d) in jobs.iter().enumerate() {
        for units in [Units::Metric, Units::Imperial] {
            let o = crate::toolpath::generate(d, units)
                .unwrap_or_else(|e| panic!("job {i} {units:?}: {e}"));
            assert!(
                o.program.events.iter().any(|e| matches!(e, Event::Arc(_))),
                "job {i} {units:?}"
            );
        }
    }
}

#[test]
fn a_fine_polygon_on_a_drawn_circle_is_not_moved_past_the_share() {
    // a 90-gon of radius 10 stands 0.0061 mm inside its circle: more than the 0.005 mm share and the rounding, so it stays
    let c = circle([0.0, 0.0], 10.0, 0.0, TAU - 1e-3);
    let p = on_circle(c.c, c.r, 0.0, TAU / 90.0, 20);
    let mut items: Vec<Item> = p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
    assert_eq!(
        restore(
            &mut items,
            [p[0][0], p[0][1], -1.0],
            std::slice::from_ref(&c),
            0.005
        ),
        0
    );
    // a 128-gon (0.0030 mm) is within the share: it may stand for the arc
    let p = on_circle(c.c, c.r, 0.0, TAU / 128.0, 20);
    let mut items: Vec<Item> = p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
    assert_eq!(
        restore(
            &mut items,
            [p[0][0], p[0][1], -1.0],
            std::slice::from_ref(&c),
            0.005
        ),
        1
    );
}

#[test]
fn a_job_of_points_only_is_never_asked_for_its_accuracy() {
    let legacy = slot_job(OpKind::Online, false, true);
    assert!(!crate::toolpath::accuracy::opted_in(&legacy));
    assert!(crate::toolpath::accuracy::opted_in(&slot_job(
        OpKind::Online,
        true,
        true
    )));
    let mut set = legacy.clone();
    set.job.acc = Some(0.02);
    assert!(crate::toolpath::accuracy::opted_in(&set));
}

/// CV3c: a drawing of thousands of holes. The grid finds the one circle a run lies on (the same arc as with that circle alone),
/// a circle filed as too big for the grid is still tried, and a cancelled restore stops.
#[test]
fn many_circles_match_through_the_grid_and_cancel_stops() {
    let mut many: Vec<Circle> = (0..6400)
        .map(|i| {
            circle(
                [(i % 80) as f64 * 12.0, (i / 80) as f64 * 12.0],
                5.0,
                0.0,
                TAU - 1e-3,
            )
        })
        .collect();
    // one circle around them all, filed among the big ones
    many.push(circle([480.0, 480.0], 700.0, 0.0, TAU - 1e-3));
    for c in [many[4321].clone(), many[6400].clone()] {
        let p = on_circle(c.c, c.r, 0.0, TAU / 4096.0, 300);
        // first a zig-zag over the holes that lies on no circle (every move of it tries the circles near it), then the run
        let mut items: Vec<Item> = (0..20_000)
            .map(|k| cut(k as f64 * 0.048, if k % 2 == 0 { 0.5 } else { 1.5 }, 1000.0))
            .collect();
        items.push(cut(p[0][0], p[0][1], 500.0));
        items.extend(p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)));
        let (mut alone, mut all) = (items.clone(), items);
        let from = [0.0, 1.5, -1.0];
        assert_eq!(
            restore(&mut alone, from, std::slice::from_ref(&c), 0.005),
            1
        );
        assert_eq!(restore(&mut all, from, &many, 0.005), 1);
        assert_eq!(arcs_of(&all), arcs_of(&alone));
    }
    let c = &many[10];
    let p = on_circle(c.c, c.r, 0.0, TAU / 64.0, 20);
    let mut items: Vec<Item> = p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(matches!(
        super::restore(
            &mut items,
            [p[0][0], p[0][1], -1.0],
            &many,
            0.005,
            0.005,
            &cancel
        ),
        Err(GenError::Cancelled)
    ));
}

#[test]
fn sub_nanometre_chord_after_arc_never_becomes_full_circle() {
    let c = circle([0.0, 0.0], 10.0, 0.0, TAU / 2.0);
    // 40 chords along the first quadrant (sagitta ~0.0019 mm < 0.005 mm), followed by a 5e-10 mm tiny chord along the same circle.
    let mut p = on_circle(c.c, c.r, 0.0, std::f64::consts::FRAC_PI_2 / 40.0, 40);
    let a_end = std::f64::consts::FRAC_PI_2 + 5e-11; // ~5e-10 mm chord on r=10
    let tiny = [10.0 * a_end.cos(), 10.0 * a_end.sin()];
    p.push(tiny);
    let mut items: Vec<Item> = p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
    let from = [p[0][0], p[0][1], -1.0];
    let made = restore(&mut items, from, &[c], 0.005);
    assert_eq!(made, 1, "only the real arc run should be restored");
    let arcs = arcs_of(&items);
    assert_eq!(arcs.len(), 1);
    // The tiny trailing chord must remain a straight move, never an ArcSeg with dist < 1e-9.
    assert!(matches!(items.last(), Some(Item::Move(_))));
}
