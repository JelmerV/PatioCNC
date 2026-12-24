//! Whether a part is still held when the program is done, judged by the wood the moves leave and not by the number of tabs.
use patiocnc_core::checks::{self, Kind};
use patiocnc_core::ids::{normalize, OperationId};
use patiocnc_core::model::{Operation, ProjectData, TabPt, Tool};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{generate, shapes, Units};

type Rect = [f64; 4];

fn mill() -> Tool {
    let mut d = shapes::blank_project().data;
    let i = (d.tools.iter())
        .position(|t| t.shape == "flat" && (t.dia - 6.0).abs() < 1e-6)
        .unwrap();
    let mut t = d.tools.swap_remove(i);
    (t.id, t.pd, t.flute) = ("6mm".into(), 3.0, 25.0);
    t
}

/// A 6 mm board of 150 by 120 mm; each operation goes through it with 5 mm wide, 2 mm high tabs.
fn board(ops: &[(OpKind, &[Rect])]) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (150.0, 120.0, 6.0);
    d.tools = vec![mill()];
    for (k, (kind, rects)) in ops.iter().enumerate() {
        let id = OperationId::from_wire(k as i64 + 1);
        let mut p = shapes::default_op_params("6mm");
        (p.kind, p.depth, p.tabs) = (*kind, 6.0, true);
        (p.tab_w, p.tab_h, p.ramp) = (Some(5.0), Some(2.0), false);
        d.ops.push(Operation {
            name: String::new(),
            id: id.unwrap(),
            p,
        });
        for r in *rects {
            d.loops
                .push(shapes::new_rect([r[0], r[1]], [r[2], r[3]], 0.0, id));
        }
    }
    d.oid = ops.len() as i64;
    d.act = OperationId::from_wire(1);
    normalize(&mut d);
    d
}

/// Tabs placed by hand for operation `k`: the shape in the list, and where.
fn tabs(d: &mut ProjectData, k: usize, at: &[(usize, [f64; 2])]) {
    let tab = |(l, q): &(usize, [f64; 2])| -> TabPt {
        shapes::tab_anchor(&d.loops, d.loops[*l].id, *q).unwrap()
    };
    let pts: Vec<TabPt> = at.iter().map(tab).collect();
    d.ops[k].p.tab_pts = Some(pts);
}

/// How many findings say that a part comes loose, or that its tab is cut away.
fn loose(d: &ProjectData) -> usize {
    let out = generate(d, Units::Metric).unwrap();
    let mut found = checks::run(d, &out);
    found.retain(|f| matches!(f.kind, Kind::CutLoose | Kind::TabCut));
    found.len()
}

#[test]
fn a_part_in_a_hole_needs_wood_all_the_way_out() {
    let rects = [
        [10.0, 10.0, 130.0, 110.0],
        [30.0, 30.0, 110.0, 90.0],
        [50.0, 45.0, 90.0, 75.0],
    ];
    let mut d = board(&[(OpKind::Outside, &rects)]);
    // the insert's tab only joins it to the ring of waste round it, and nothing holds that
    let mut at = vec![(2, [50.0, 60.0]), (0, [10.0, 60.0])];
    tabs(&mut d, 0, &at);
    assert_eq!(loose(&d), 1);
    at.push((1, [30.0, 70.0]));
    tabs(&mut d, 0, &at);
    assert_eq!(loose(&d), 0);
    // 4 mm from the frame the insert is not cut free of it there, but both are cut free of the board
    let rects = [rects[0], rects[1], [34.0, 50.0, 80.0, 70.0]];
    let mut d = board(&[(OpKind::Outside, &rects)]);
    tabs(&mut d, 0, &[(2, [80.0, 60.0])]);
    assert!(loose(&d) > 0);
}

#[test]
fn a_tab_that_a_neighbour_cuts_away_or_that_stands_on_waste_holds_nothing() {
    for gap in [6.2, 7.0, 9.0] {
        let right = 50.0 + gap;
        let rects = [[20.0, 30.0, 50.0, 80.0], [right, 30.0, right + 40.0, 80.0]];
        let mut d = board(&[(OpKind::Outside, &rects)]);
        tabs(&mut d, 0, &[(0, [50.0, 55.0]), (1, [right + 40.0, 55.0])]);
        assert!(loose(&d) > 0, "gap {gap}");
        tabs(&mut d, 0, &[(0, [20.0, 55.0]), (1, [right + 40.0, 55.0])]);
        assert_eq!(loose(&d), 0, "gap {gap}");
        // each part in its own operation
        let mut d = board(&[
            (OpKind::Outside, &rects[..1]),
            (OpKind::Outside, &rects[1..]),
        ]);
        tabs(&mut d, 0, &[(0, [50.0, 40.0])]);
        assert!(loose(&d) > 0, "two operations, gap {gap}");
    }
    // the generator leaves a tab out in a slot the tool does not fit in
    let mut d = board(&[(OpKind::Outside, &[])]);
    let slotted = [
        [20.0, 20.0],
        [80.0, 20.0],
        [80.0, 60.0],
        [52.0, 60.0],
        [52.0, 40.0],
        [48.0, 40.0],
        [48.0, 60.0],
        [20.0, 60.0],
    ];
    (d.loops).push(shapes::new_poly(&slotted, true, OperationId::from_wire(1)).unwrap());
    normalize(&mut d);
    tabs(&mut d, 0, &[(0, [50.0, 40.0])]);
    assert!(loose(&d) > 0);
    tabs(&mut d, 0, &[(0, [50.0, 20.0])]);
    assert_eq!(loose(&d), 0);
}

#[test]
fn a_tab_counts_by_the_wood_it_leaves() {
    let part = [[30.0, 30.0, 90.0, 80.0]];
    let mut d = board(&[(OpKind::Outside, &part)]);
    // tabs 2 mm high in a cut that goes 2 mm below the board stand in the table
    d.ops[0].p.depth = 8.0;
    assert!(loose(&d) > 0);
    d.ops[0].p.depth = 7.0;
    assert_eq!(loose(&d), 0);
    // two operations on one outline cut each other's tabs
    let mut d = board(&[(OpKind::Outside, &part), (OpKind::Outside, &part)]);
    tabs(&mut d, 0, &[(0, [30.0, 55.0])]);
    tabs(&mut d, 1, &[(1, [90.0, 55.0])]);
    assert!(loose(&d) > 0);
    // the same outline twice in one operation
    let mut d = board(&[(OpKind::Outside, &[part[0], part[0]])]);
    d.ops[0].p.tabs = false;
    assert!(loose(&d) > 0);
}

/// The tabs of a profile can hold one part and not the other: only cuts in the loose one come too late.
#[test]
fn a_cut_in_a_part_that_is_held_is_not_too_late() {
    let parts = [[20.0, 20.0, 60.0, 60.0], [90.0, 20.0, 130.0, 60.0]];
    let pocket = |x: f64| [[x, 30.0, x + 20.0, 50.0]];
    for (x, late) in [(30.0, false), (100.0, true)] {
        let mut d = board(&[(OpKind::Outside, &parts), (OpKind::Pocket, &pocket(x))]);
        d.ops[1].p.depth = 2.0;
        tabs(&mut d, 0, &[(0, [20.0, 40.0])]);
        let out = generate(&d, Units::Metric).unwrap();
        let found = checks::run(&d, &out);
        let kinds: Vec<Kind> = found.iter().map(|f| f.kind).collect();
        assert!(kinds.contains(&Kind::CutLoose), "{kinds:?}");
        assert_eq!(kinds.contains(&Kind::LooseOrder), late, "pocket at {x}");
    }
    // parts the tool does not fit between stay together, so the tab of one holds the other
    let parts = [
        [20.0, 20.0, 50.0, 60.0],
        [54.0, 20.0, 84.0, 60.0],
        [110.0, 20.0, 140.0, 60.0],
    ];
    let mut d = board(&[(OpKind::Outside, &parts), (OpKind::Pocket, &pocket(60.0))]);
    d.ops[1].p.depth = 2.0;
    tabs(&mut d, 0, &[(0, [20.0, 40.0])]);
    let out = generate(&d, Units::Metric).unwrap();
    let found = checks::run(&d, &out);
    assert!(found.iter().any(|f| f.kind == Kind::CutLoose), "{found:?}");
    assert!(
        !found.iter().any(|f| f.kind == Kind::LooseOrder),
        "{found:?}"
    );
    // two round ones a little closer than the tool is wide: the cuts meet in the neck and part them
    let mut d = board(&[(OpKind::Outside, &[]), (OpKind::Pocket, &pocket(80.0))]);
    let round = |x| shapes::new_circle([x, 40.0], 20.0, OperationId::from_wire(1));
    d.loops.splice(0..0, [round(40.0), round(85.75)]);
    normalize(&mut d);
    d.ops[1].p.depth = 2.0;
    tabs(&mut d, 0, &[(0, [20.0, 40.0])]);
    let out = generate(&d, Units::Metric).unwrap();
    let found = checks::run(&d, &out);
    let kinds: Vec<Kind> = found.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [Kind::CutLoose, Kind::LooseOrder], "{found:?}");
}

/// The scraps between parts and what still reaches the edge of the board are nobody's part.
#[test]
fn waste_and_what_reaches_the_edge_are_no_loose_parts() {
    let row: Vec<Rect> = (0..4)
        .map(|k| {
            let x = 8.0 + 36.0 * f64::from(k);
            [x, 20.0, x + 20.0, 90.0]
        })
        .collect();
    assert_eq!(loose(&board(&[(OpKind::Outside, &row)])), 0);
}

#[test]
fn what_stands_in_a_pocket_that_goes_through_is_loose() {
    let mut d = board(&[(
        OpKind::Pocket,
        &[[20.0, 20.0, 100.0, 90.0], [50.0, 45.0, 70.0, 65.0]],
    )]);
    d.ops[0].p.tabs = false;
    assert_eq!(loose(&d), 1);
    d.ops[0].p.depth = 5.0;
    assert_eq!(loose(&d), 0);
}

/// A small job on a whole sheet, where the replay of all moves has cells of several millimetres.
#[test]
fn a_big_sheet_is_looked_at_as_closely() {
    let part = [
        [1100.0, 500.0, 1160.0, 550.0],
        [1200.0, 500.0, 1260.0, 550.0],
    ];
    let mut d = board(&[(OpKind::Outside, &part)]);
    (d.stock.w, d.stock.h) = (2500.0, 1250.0);
    assert_eq!(loose(&d), 0);
    // the tabs stand 0.05 mm above the table
    (d.ops[0].p.depth, d.ops[0].p.tab_h) = (8.0, Some(2.05));
    assert_eq!(loose(&d), 1);
}
