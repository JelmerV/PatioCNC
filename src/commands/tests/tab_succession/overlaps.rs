//! Corners on a whole outline that runs back over itself: a slit, or an island on a bridge of no width.
use super::*;

#[test]
fn corners_leave_the_tabs_of_an_outline_that_lies_on_itself() {
    let slit = "100,100 150,100 150,150 150,100 200,100 200,200 100,200";
    let at_a_corner =
        "100,100 140,100 140,130 140,160 170,160 170,130 140,130 140,100 200,100 200,200 100,200";
    let at_a_side = "100,100 150,100 150,130 130,130 130,160 170,160 170,130 150,130 150,100 200,100 200,200 100,200";
    let outer = "100,150 150,200 200,150 175,100";
    let points = |s: &str| -> Vec<Pt> {
        let one = |p: &str| p.split_once(',').map(|(x, y)| [x, y].map(|v| v.parse()));
        let all = s.split(' ').filter_map(one);
        all.map(|p| p.map(|v| v.expect("a number"))).collect()
    };
    let cases = [
        (slit, outer.to_string()),
        (at_a_corner, format!("{outer} 155,160 140,115")),
        (at_a_side, format!("{outer} 150,160 130,145 150,115")),
    ];
    for (outline, tabs) in cases {
        let (outline, tabs) = (points(outline), points(&tabs));
        for (kind, size) in [
            (corners::FILLET, corners::RADIUS),
            (corners::CHAMFER, corners::DISTANCE),
        ] {
            for (mm, curve) in [(2.0, false), (5.0, false), (2.0, true), (5.0, true)] {
                let mut d = doc();
                let l = shapes::new_poly(&outline, true, None).expect("an outline");
                let id = add_shapes(&mut d, None, vec![l]).expect("adds").value[0];
                let one = Selection::from([id]);
                edit_shapes(&mut d, None, &one, false, |l| {
                    l.ops = vec![op1()];
                    if curve {
                        l.lift_native().expect("a curve");
                    }
                })
                .expect("cut");
                put_tabs(&mut d, 0, id, &tabs);
                d.set_selection(one);
                d.take_follow_note();
                let set = [
                    (corners::CORNER, FieldValue::Choice(kind)),
                    (size, FieldValue::Length(mm)),
                ];
                run_tool(&mut d, &corners::CORNERS_TOOL, &set).expect("runs");
                let after = tab_places(&d, 0, id);
                let still = after.iter().zip(&tabs).all(|(a, b)| apart(*a, *b) < 0.01);
                let what = format!("{kind} {mm} curve {curve}: {after:?}");
                assert!(still && after.len() == tabs.len(), "{what}");
                assert_eq!(d.take_follow_note(), None, "{what}");
            }
        }
    }
}

/// Simplify takes a node out of a bridge that is a node of the way back too: the one that is left there is still the other one.
#[test]
fn clean_up_leaves_the_tabs_of_an_island_on_a_bridge() {
    let v = [
        [500.0, 100.0],
        [500.0, 150.0],
        [450.0, 150.0],
        [450.0, 100.0],
        [480.0, 100.0],
        [480.0, 110.0],
        [480.0, 135.0],
        [490.0, 135.0],
        [490.0, 110.0],
        [480.0, 110.0],
        [480.0, 100.0],
    ];
    let tabs = [[455.0, 150.0], [490.0, 130.0], [495.0, 100.0]];
    let mut less = 0;
    for (first, back) in (0..v.len()).flat_map(|k| [(k, false), (k, true)]) {
        for curve in [false, true] {
            let mut v = v;
            v.rotate_left(first);
            if back {
                v.reverse();
            }
            let mut d = doc();
            let l = shapes::new_poly(&v, true, None).expect("an outline");
            let id = add_shapes(&mut d, None, vec![l]).expect("adds").value[0];
            let one = Selection::from([id]);
            edit_shapes(&mut d, None, &one, false, |l| {
                l.ops = vec![op1()];
                if curve {
                    l.lift_native().expect("a curve");
                }
            })
            .expect("cut");
            put_tabs(&mut d, 0, id, &tabs);
            d.set_selection(one);
            run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
            let nodes = shape(&d, id).nodes().len();
            let after = tab_places(&d, 0, id);
            let still = after.iter().zip(&tabs).all(|(a, b)| apart(*a, *b) < 0.01);
            let what = format!("from {first}, back {back}, curve {curve}, {nodes}: {after:?}");
            assert!(still && after.len() == 3, "{what}");
            less += usize::from(nodes < v.len());
        }
    }
    // (the node an outline begins at stays)
    assert!(less > 30, "only {less} had a node to take out");
}
