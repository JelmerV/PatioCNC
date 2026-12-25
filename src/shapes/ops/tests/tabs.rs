use super::*;

#[test]
fn auto_points_lie_on_the_outline_and_are_spread() {
    let l = new_rect([0.0, 0.0], [100.0, 50.0], 0.0, OperationId::from_wire(1));
    let pts = auto_tab_points(
        std::slice::from_ref(&l),
        OperationId::from_wire(1).unwrap(),
        4,
    );
    assert_eq!(pts.len(), 4);
    for p in &pts {
        assert!(nearest_on_loop(&l, *p).unwrap().1 < 1e-6);
    }
    assert!((pts[0][0] - pts[1][0]).abs() + (pts[0][1] - pts[1][1]).abs() > 10.0);
}

#[test]
fn nearest_point_and_tangent() {
    let l = new_rect([0.0, 0.0], [100.0, 50.0], 0.0, OperationId::from_wire(1));
    let (q, d, t) = nearest_on_loop(&l, [40.0, -3.0]).unwrap();
    assert!((q[1]).abs() < 1e-9 && (q[0] - 40.0).abs() < 1e-9 && (d - 3.0).abs() < 1e-9);
    assert!(t[1].abs() < 1e-9);
}

/// Tabs placed by hand on the shapes of the last operation were taken over as an empty list: tabs on, and none cut. The next
/// operation then cut its part loose.
#[test]
fn a_new_operation_starts_with_even_tabs_when_none_of_the_last_ones_are_on_its_shapes() {
    let mut d = blank_project().data;
    d.loops = vec![
        new_rect([0.0, 0.0], [100.0, 50.0], 0.0, None),
        new_rect([0.0, 60.0], [100.0, 90.0], 0.0, None),
    ];
    crate::ids::normalize(&mut d);
    let [a, b] = [d.loops[0].id, d.loops[1].id];
    let layer = d.add_layer("Cut");
    d.loops[1].lay = Some(layer);
    add_operation(&mut d, &[a].into(), OpKind::Outside);
    d.ops[0].p.tabs = true;
    let hand = auto_tabs(&d.loops, d.ops[0].id, 3);
    d.ops[0].p.tab_pts = Some(hand.clone());
    let tabs = |d: &ProjectData| {
        d.ops
            .last()
            .map(|o| (o.p.tabs, o.p.tab_pts.clone()))
            .unwrap()
    };
    // on the same shape they come along, on another it starts with even ones, by either way in and by its layer
    for (shape, want) in [(a, Some(hand.clone())), (b, None)] {
        let mut now = d.clone();
        add_operation(&mut now, &[shape].into(), OpKind::Outside);
        repair_refs(&mut now);
        assert_eq!(tabs(&now), (true, want.clone()));
        let (changes, _, _) =
            crate::commands::add_operation_changes(&d, &[shape].into(), OpKind::Outside).unwrap();
        let mut file = blank_project();
        file.data = d.clone();
        let mut doc = crate::document::Document::new(file, String::new());
        let _ = doc.apply(None, changes).unwrap();
        assert_eq!(tabs(doc.data()), (true, want));
    }
    assert!(crate::objects::add_layer_operation(
        &mut d,
        layer,
        OpKind::Outside
    ));
    assert_eq!(tabs(&d), (true, None));
}
