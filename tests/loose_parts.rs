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

type Line = [[f64; 2]; 2];

/// Four lines round a part, each a line of its own; the two at the left stop `gap` mm short of each other.
fn around([l, b, r, t]: Rect, gap: f64) -> Vec<Line> {
    vec![
        [[l, b], [r, b]],
        [[r, b], [r, t]],
        [[r, t], [l, t]],
        [[l, t], [l, b + gap]],
    ]
}

/// The findings about what comes loose: the operation, how many parts, and the words.
fn told(d: &ProjectData) -> Vec<(Option<usize>, usize, String)> {
    let out = generate(d, Units::Metric).unwrap();
    let mut found = checks::run(d, &out);
    found.retain(|f| matches!(f.kind, Kind::CutLoose | Kind::TabCut | Kind::TabsLeftOut));
    (found.into_iter())
        .map(|f| (f.op, f.count, f.msg))
        .collect()
}

/// A board with lines, each in the operation that is given with it.
fn lined(ops: usize, lines: &[(usize, Line)]) -> ProjectData {
    let mut d = board(&vec![(OpKind::Online, &[][..]); ops]);
    for (k, line) in lines {
        let id = OperationId::from_wire(*k as i64 + 1);
        (d.loops).push(shapes::new_poly(line, false, id).unwrap());
    }
    normalize(&mut d);
    d
}

const PART: Rect = [30.0, 30.0, 90.0, 80.0];

/// A part cut out by separate lines comes loose as one inside a closed outline does. Its tabs cannot hold it: open lines get none.
#[test]
fn a_part_cut_out_by_separate_lines_is_loose() {
    let all_in = |k: [usize; 4], gap: f64| -> Vec<(usize, Line)> {
        k.into_iter().zip(around(PART, gap)).collect()
    };
    for (ops, k) in [(1, [0; 4]), (2, [0, 0, 1, 1]), (4, [0, 1, 2, 3])] {
        for with_tabs in [true, false] {
            let mut d = lined(ops, &all_in(k, 0.0));
            (d.ops.iter_mut()).for_each(|o| o.p.tabs = with_tabs);
            let got = told(&d);
            assert_eq!(got.len(), 1, "{ops} operations, {with_tabs}: {got:?}");
            assert_eq!(got[0].1, 1);
            assert!(got[0].2.contains("Open lines get no holding tabs"));
        }
    }
    // a skin under any of the lines holds it, one too thin to hold anything does not
    for (depth, n) in [(5.5, 0), (5.95, 1)] {
        let mut d = lined(1, &all_in([0; 4], 0.0));
        d.ops[0].p.depth = depth;
        assert_eq!(told(&d).len(), n, "{depth} mm deep");
    }
    let mut d = lined(2, &all_in([0, 0, 0, 1], 0.0));
    d.ops[1].p.depth = 5.0;
    assert_eq!(told(&d), []);
    // an air cut frees nothing
    d.ops[1].p.depth = 6.0;
    assert_eq!(told(&d).len(), 1);
    d.ops[1].p.air = true;
    assert_eq!(told(&d), []);
}

/// The 6 mm cutter closes a gap up to its own width; what stays standing in a wider one holds the part.
#[test]
fn lines_that_do_not_quite_close_free_a_part_when_the_cuts_meet() {
    for (gap, n) in [(0.01, 1), (1.0, 1), (5.0, 1), (8.5, 0), (20.0, 0)] {
        let lines: Vec<_> = around(PART, gap).into_iter().map(|l| (0, l)).collect();
        assert_eq!(told(&lined(1, &lines)).len(), n, "gap {gap}");
        // one line all the way round, that ends before its start
        let [l, b, r, t] = PART;
        let mut d = lined(1, &[]);
        let pts = [[l, b], [r, b], [r, t], [l, t], [l, b + gap]];
        (d.loops).push(shapes::new_poly(&pts, false, OperationId::from_wire(1)).unwrap());
        normalize(&mut d);
        assert_eq!(told(&d).len(), n, "one line, gap {gap}");
    }
}

/// Lines and closed outlines together: each piece is told once, by what frees it.
#[test]
fn lines_beside_closed_outlines_free_only_what_they_cut_out() {
    // the open side is the edge of the first part, whose own tabs hold it
    let [l, b, r, t] = [58.0, 30.0, 100.0, 80.0];
    let three = [[[l, b], [r, b]], [[r, b], [r, t]], [[r, t], [l, t]]];
    let outline = [[20.0, 20.0, 55.0, 90.0]];
    for same in [true, false] {
        let mut d = board(&[(OpKind::Online, &outline), (OpKind::Online, &[])]);
        for line in &three {
            let id = OperationId::from_wire(if same { 1 } else { 2 });
            (d.loops).push(shapes::new_poly(line, false, id).unwrap());
        }
        normalize(&mut d);
        tabs(&mut d, 0, &[(0, [20.0, 55.0])]);
        let got = told(&d);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].2.contains("Open lines get no holding tabs"));
        // without tabs the outline's own part is told too, in its own words
        d.ops[0].p.tab_pts = None;
        d.ops[0].p.tabs = false;
        let got = told(&d);
        assert_eq!(got.len(), 2, "{got:?}");
        let of_lines = (got.iter()).filter(|f| f.2.contains("Open lines get no holding tabs"));
        assert_eq!(of_lines.count(), 1, "{got:?}");
    }
    // the lines are to blame, also when the outline is cut after them
    let mut d = board(&[(OpKind::Online, &[]), (OpKind::Outside, &outline)]);
    for line in &three {
        (d.loops).push(shapes::new_poly(line, false, OperationId::from_wire(1)).unwrap());
    }
    normalize(&mut d);
    tabs(&mut d, 1, &[(0, [20.0, 55.0])]);
    let got = told(&d);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, Some(0), "{got:?}");
    assert!(got[0].2.contains("Open lines get no holding tabs"));
    // a line beside the parts, or across one that its tabs hold on both sides, frees nothing
    for line in [
        [[20.0, 100.0], [120.0, 100.0]],
        [[20.0, 55.0], [55.0, 55.0]],
    ] {
        let mut d = board(&[(OpKind::Online, &outline), (OpKind::Online, &[])]);
        (d.loops).push(shapes::new_poly(&line, false, OperationId::from_wire(2)).unwrap());
        normalize(&mut d);
        tabs(&mut d, 0, &[(0, [37.0, 20.0]), (0, [37.0, 90.0])]);
        assert_eq!(told(&d), [], "{line:?}");
    }
    // the scrap between parts stays nobody's part, also with a line in it that frees nothing
    let row = [[8.0, 20.0, 60.0, 90.0], [90.0, 20.0, 142.0, 90.0]];
    let mut d = board(&[(OpKind::Outside, &row), (OpKind::Online, &[])]);
    (d.loops).push(
        shapes::new_poly(
            &[[75.0, 40.0], [75.0, 70.0]],
            false,
            OperationId::from_wire(2),
        )
        .unwrap(),
    );
    normalize(&mut d);
    assert_eq!(told(&d), []);
}

/// Lines right across the board leave strips that reach its edge, and loose pieces in between.
#[test]
fn a_grid_of_lines_frees_the_pieces_in_the_middle() {
    let across = |y: f64| (0, [[-5.0, y], [155.0, y]]);
    let up = |x: f64| (0, [[x, -5.0], [x, 125.0]]);
    let mut lines = vec![across(40.0), across(80.0)];
    assert_eq!(told(&lined(1, &lines)), []);
    lines.extend([up(30.0), up(70.0), up(110.0)]);
    let got = told(&lined(1, &lines));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].1, 2);
}

/// Two operations: the closed outlines, with tabs by hand, and the open lines in the one that `of_lines` names (from 1).
fn beside(
    kind: OpKind,
    outlines: &[Rect],
    at: &[(usize, [f64; 2])],
    lines: &[Line],
    of_lines: i64,
) -> ProjectData {
    let mut d = board(&[(kind, outlines), (OpKind::Online, &[])]);
    for line in lines {
        (d.loops).push(shapes::new_poly(line, false, OperationId::from_wire(of_lines)).unwrap());
    }
    normalize(&mut d);
    tabs(&mut d, 0, at);
    d
}

/// A line that cuts the only tab of a part away is told as that, once: on every kind of profile, and in a part in another.
#[test]
fn a_tab_that_a_line_cuts_away_is_told_once() {
    let part = [[20.0, 20.0, 70.0, 90.0]];
    for (kind, x) in [
        (OpKind::Outside, 17.0),
        (OpKind::Online, 20.0),
        (OpKind::Inside, 23.0),
    ] {
        let line = [[[x, 40.0], [x, 70.0]]];
        for of_lines in [2, 3] {
            let mut d = beside(kind, &part, &[(0, [20.0, 55.0])], &line, 2);
            if of_lines == 3 {
                // the same line in two operations
                let mut o = d.ops[1].clone();
                o.id = OperationId::from_wire(3).unwrap();
                d.ops.push(o);
                d.loops
                    .push(shapes::new_poly(&line[0], false, OperationId::from_wire(3)).unwrap());
                d.oid = 3;
                normalize(&mut d);
            }
            let got = told(&d);
            assert_eq!(got.len(), 1, "{kind:?}: {got:?}");
            assert_eq!(got[0].0, Some(0));
            assert!(got[0].2.contains("is cut through by"), "{got:?}");
        }
    }
    let nested = [[15.0, 15.0, 135.0, 105.0], [45.0, 35.0, 105.0, 85.0]];
    let at = [(0, [15.0, 55.0]), (1, [45.0, 55.0])];
    for (kind, x) in [(OpKind::Online, 45.0), (OpKind::Outside, 48.0)] {
        assert_eq!(told(&beside(kind, &nested, &at, &[], 2)), []);
        let got = told(&beside(kind, &nested, &at, &[[[x, 45.0], [x, 70.0]]], 2));
        assert_eq!(got.len(), 1, "nested, {kind:?}: {got:?}");
        assert_eq!(got[0].0, Some(0));
    }
}

/// It stays one warning wherever the line crosses the tab, with a stub of it left on the part, and when the part keeps wood in a slot
/// that the cutter does not fit in or stays joined to the next part.
#[test]
fn a_tab_cut_beside_its_middle_is_told_once() {
    let line = |x: f64| [[[x, -5.0], [x, 125.0]]];
    let told_once = |d: &ProjectData, what: &str| {
        let got = told(d);
        assert_eq!(got.len(), 1, "{what}: {got:?}");
        assert_eq!(got[0].0, Some(0), "{what}");
        assert!(got[0].2.contains("is cut through by"), "{what}: {got:?}");
    };
    let part = [20.0, 30.0, 80.0, 80.0];
    for (kind, xs) in [
        (OpKind::Outside, [12.0, 13.0, 14.0, 17.0, 19.0]),
        (OpKind::Online, [14.5, 15.0, 17.0, 20.0, 22.0]),
    ] {
        for x in xs {
            let d = beside(kind, &[part], &[(0, [20.0, 55.0])], &line(x), 2);
            told_once(&d, &format!("{kind:?}, line at {x}"));
        }
    }
    // a slot from the top, and a second part, both less than the cutter wide from the first
    for x in [14.0, 15.0, 16.0, 17.0] {
        let u = [
            [20.0, 30.0],
            [80.0, 30.0],
            [80.0, 80.0],
            [52.0, 80.0],
            [52.0, 45.0],
            [48.0, 45.0],
            [48.0, 80.0],
            [20.0, 80.0],
        ];
        let mut d = beside(OpKind::Outside, &[], &[], &line(x), 2);
        d.loops
            .push(shapes::new_poly(&u, true, OperationId::from_wire(1)).unwrap());
        normalize(&mut d);
        let k = d.loops.len() - 1;
        tabs(&mut d, 0, &[(k, [20.0, 55.0])]);
        told_once(&d, &format!("a slot, line at {x}"));
        let two = [part, [84.0, 30.0, 120.0, 80.0]];
        let mut d = beside(OpKind::Outside, &two, &[(0, [20.0, 55.0])], &line(x), 2);
        assert!(
            told(&d)
                .iter()
                .filter(|f| f.2.contains("Open lines"))
                .count()
                == 0,
            "{x}"
        );
        d.loops.truncate(2);
        assert!(told(&d).iter().all(|f| !f.2.contains("is cut through by")));
    }
}

/// A plate that lines cut out, with closed outlines on it: these say nothing about the plate, whether they are holes with or without
/// tabs or lie in the surface, and whether they are in the operation with the lines or not.
#[test]
fn outlines_on_a_plate_do_not_speak_for_it() {
    let hole = [65.0, 38.0, 82.0, 55.0];
    let of_lines = |got: &[(Option<usize>, usize, String)]| {
        let its = (got.iter()).filter(|f| f.2.contains("Open lines get no holding tabs"));
        its.map(|f| (f.0, f.1)).collect::<Vec<_>>()
    };
    for engraved in [None, Some(OpKind::Online), Some(OpKind::Pocket)] {
        for with_tabs in [true, false] {
            for same in [true, false] {
                let logo = [[40.0, 60.0, 60.0, 72.0]];
                let logo = if engraved.is_some() { &logo[..] } else { &[] };
                let mut d = board(&[
                    (engraved.unwrap_or(OpKind::Online), logo),
                    (OpKind::Online, &[hole]),
                    (OpKind::Online, &[]),
                ]);
                (d.ops[0].p.depth, d.ops[1].p.tabs) = (1.0, with_tabs);
                let id = OperationId::from_wire(if same { 2 } else { 3 });
                for line in around([25.0, 25.0, 100.0, 85.0], 0.0) {
                    (d.loops).push(shapes::new_poly(&line, false, id).unwrap());
                }
                normalize(&mut d);
                let got = told(&d);
                let what = format!("{engraved:?}, tabs {with_tabs}, same {same}: {got:?}");
                let op = if same { 1 } else { 2 };
                assert_eq!(of_lines(&got), [(Some(op), 1)], "{what}");
                // the slug in the hole has its own warning when it has no tabs
                assert_eq!(got.len(), if with_tabs { 1 } else { 2 }, "{what}");
            }
        }
    }
}

/// The same lines in two operations: one of these is named, not the outline beside the piece.
#[test]
fn lines_cut_twice_are_to_blame_and_not_the_outline() {
    let [l, b, r, t] = [58.0, 30.0, 100.0, 80.0];
    let three = [[[l, b], [r, b]], [[r, b], [r, t]], [[r, t], [l, t]]];
    for kind in [OpKind::Online, OpKind::Outside] {
        let mut d = board(&[
            (kind, &[[20.0, 20.0, 55.0, 90.0]]),
            (OpKind::Online, &[]),
            (OpKind::Online, &[]),
        ]);
        for line in &three {
            for k in [2, 3] {
                (d.loops).push(shapes::new_poly(line, false, OperationId::from_wire(k)).unwrap());
            }
        }
        normalize(&mut d);
        tabs(&mut d, 0, &[(0, [20.0, 55.0])]);
        let got = told(&d);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].0 > Some(0), "{got:?}");
        assert!(got[0].2.contains("Open lines get no holding tabs"));
    }
}

/// An operation with open lines only is never told to move its tabs, whatever tabs stand beside the piece; an outline cut in two is, as
/// a tab on the other half holds that.
#[test]
fn the_advice_fits_what_is_cut() {
    let outline = [[20.0, 20.0, 55.0, 90.0]];
    let four = [
        [[58.0, 30.0], [100.0, 30.0]],
        [[100.0, 30.0], [100.0, 80.0]],
        [[100.0, 80.0], [58.0, 80.0]],
        [[55.0, 30.0], [55.0, 80.0]],
    ];
    let at = [(0, [55.0, 55.0]), (0, [20.0, 55.0])];
    let got = told(&beside(OpKind::Online, &outline, &at, &four, 2));
    let of_lines: Vec<_> = got.iter().filter(|f| f.0 == Some(1)).collect();
    assert_eq!(of_lines.len(), 1, "{got:?}");
    assert!(of_lines[0].2.contains("Open lines get no holding tabs"));

    let across = [[[14.0, 55.0], [61.0, 55.0]]];
    let got = told(&beside(
        OpKind::Outside,
        &outline,
        &[(0, [37.0, 20.0])],
        &across,
        2,
    ));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, Some(0), "{got:?}");
    assert!(got[0].2.contains("Its holding tabs are missing"), "{got:?}");
}

/// Long lines along the edges of a row of panels free what stands between them, however the lines are drawn and in which operation.
#[test]
fn lines_along_the_edges_of_outlines_free_what_is_between() {
    let panels = [[20.0, 30.0, 60.0, 80.0], [80.0, 30.0, 140.0, 80.0]];
    let at = [(0, [20.0, 55.0]), (1, [140.0, 55.0])];
    for (from, to) in [(20.0, 140.0), (60.0, 80.0), (30.0, 130.0), (-5.0, 155.0)] {
        for of_lines in [1, 2] {
            let lines = [30.0, 80.0].map(|y| [[from, y], [to, y]]);
            let got = told(&beside(OpKind::Online, &panels, &at, &lines, of_lines));
            assert_eq!(got.len(), 1, "{from} to {to}, {of_lines}: {got:?}");
            assert_eq!((got[0].0, got[0].1), (Some(of_lines as usize - 1), 1));
            assert!(got[0].2.contains("Open lines get no holding tabs"));
        }
    }
}
