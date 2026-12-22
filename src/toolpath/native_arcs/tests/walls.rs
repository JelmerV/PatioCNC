//! CV3c: compensated walls of native arcs become the concentric arcs, and a ramp along one becomes a helix.
use super::*;

fn ramp(x: f64, y: f64, z: f64) -> Item {
    Item::Move(Seg::new(
        false,
        [Some(x), Some(y), Some(z)],
        1000.0,
        MoveKind::Ramp,
        1,
        false,
    ))
}

#[test]
fn concentric_circles_at_each_distance_outside_and_inside() {
    let drawn = [
        circle([0.0, 0.0], 10.0, 0.0, 1.0),
        circle([5.0, 5.0], 2.0, 1.0, -0.5),
    ];
    // duplicates and nonsense distances are dropped; an inside radius at or below ON_ARC is left out
    let c = concentric(&drawn, &[3.0, 3.0, 0.0, -1.0, f64::NAN, 2.0]);
    let radii: Vec<(f64, f64)> = c.iter().map(|c| (c.c[0], c.r)).collect();
    assert_eq!(
        radii,
        vec![
            (0.0, 12.0),
            (0.0, 8.0),
            (0.0, 13.0),
            (0.0, 7.0),
            (5.0, 4.0),
            (5.0, 5.0)
        ]
    );
    for k in &c {
        let src = if k.c[0] == 0.0 { &drawn[0] } else { &drawn[1] };
        assert_eq!(k.spans, src.spans, "same angles as the drawn arc");
    }
}

#[test]
fn a_ramp_along_a_drawn_arc_becomes_one_helix() {
    let c = circle([0.0, 0.0], 20.0, 0.0, TAU - 1e-3);
    let p = on_circle(c.c, c.r, 0.0, TAU / 400.0, 100);
    // descends 0.01 mm per chord: evenly with the angle
    let mut items: Vec<Item> = p[1..]
        .iter()
        .enumerate()
        .map(|(k, q)| ramp(q[0], q[1], -0.01 * (k + 1) as f64))
        .collect();
    assert_eq!(
        restore(
            &mut items,
            [p[0][0], p[0][1], 0.0],
            std::slice::from_ref(&c),
            0.005
        ),
        1
    );
    assert_eq!(items.len(), 1);
    let a = arcs_of(&items)[0];
    assert_eq!(a.z, Some(-1.0));
    assert_eq!(a.kind, MoveKind::Ramp);
    assert_eq!(a.center, c.c);
    // a drop of 0.1 mm halfway is no helix: the run ends before it
    let mut items: Vec<Item> = p[1..]
        .iter()
        .enumerate()
        .map(|(k, q)| {
            ramp(
                q[0],
                q[1],
                -0.01 * (k + 1) as f64 - if k >= 50 { 0.1 } else { 0.0 },
            )
        })
        .collect();
    restore(
        &mut items,
        [p[0][0], p[0][1], 0.0],
        std::slice::from_ref(&c),
        0.005,
    );
    let a = arcs_of(&items);
    assert!(
        a[0].to == p[50],
        "the first helix ends where the step is: {:?}",
        a[0].to
    );
}

#[test]
fn a_wall_chord_may_stand_in_by_the_motion_and_kernel_shares() {
    // a 70-gon of radius 10 stands 0.0101 mm inside its circle: past the motion share, within motion and kernel shares
    let c = circle([0.0, 0.0], 10.0, 0.0, TAU - 1e-3);
    let p = on_circle(c.c, c.r, 0.0, TAU / 70.0, 20);
    let items: Vec<Item> = p[1..].iter().map(|q| cut(q[0], q[1], 1000.0)).collect();
    let from = [p[0][0], p[0][1], -1.0];
    let mut on_line = items.clone();
    assert_eq!(
        restore(&mut on_line, from, std::slice::from_ref(&c), 0.005),
        0
    );
    let mut wall = items;
    super::super::restore(
        &mut wall,
        from,
        std::slice::from_ref(&c),
        0.005,
        0.0101,
        &Cancel::new(),
    )
    .expect("not cancelled");
    assert_eq!(arcs_of(&wall).len(), 1);
}

/// The planned arcs of a native slot's compensated operations are about the drawn centres, in mm and inch.
#[test]
fn compensated_native_slot_walls_are_cut_with_the_drawn_centres() {
    for kind in [OpKind::Outside, OpKind::Inside, OpKind::Pocket] {
        for units in [Units::Metric, Units::Imperial] {
            let c = arc_centres(&slot_job(kind, true, true), units);
            assert!(c.len() >= 2, "{kind:?} {units:?}");
            for p in &c {
                let near = |q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-9;
                assert!(near([70.0, 50.0]) || near([30.0, 50.0]), "{kind:?}: {p:?}");
            }
        }
        // a slot of points only gets no planned arcs
        assert!(
            arc_centres(&slot_job(kind, false, true), Units::Metric).is_empty(),
            "{kind:?}"
        );
    }
}
