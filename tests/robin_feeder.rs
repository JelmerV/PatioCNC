//! The robin feeder (`examples/robin_feeder/`): the published project is the one the example writes, it cuts without findings, and
//! the parts fit. The fit is measured in the simulated board, not taken from the drawing.
use patiocnc_core::curve::{Contour, Seg};
use patiocnc_core::model::{Machine, ProjectData};
use patiocnc_core::sim::{GridLimits, Sim};
use patiocnc_core::toolpath::NoteLevel;
use patiocnc_core::{checks, persistence, replay, sheets, Units};
use std::sync::OnceLock;

#[path = "../examples/robin_feeder/main.rs"]
#[allow(dead_code)]
mod feeder;
use feeder::build::{on_beam, on_panel, on_tray, on_wing_piece, project};
use feeder::design::*;

const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/website/gallery/robin-feeder.patio"
);

/// It names no machine (the app would add that to the person's list), so the tests give it one that takes the board.
fn on_a_machine() -> ProjectData {
    let mut d = project().data;
    assert!(d.machine.is_none());
    d.machine = Some(Machine {
        x: BOARD[0],
        y: BOARD[1],
        ..Machine::default()
    });
    d
}

#[test]
fn the_published_project_is_current() {
    let file = std::fs::read_to_string(FILE).unwrap();
    let now = persistence::to_wire(&project(), "robin-feeder").unwrap();
    assert!(file == now, "run cargo run --example robin_feeder");
    let (_, notes) = persistence::load_project_with_report(&file).unwrap();
    assert!(notes.is_empty(), "import notes: {notes:?}");
}

/// One board from one side, and the red wood on a sheet of its own, in under an hour.
#[test]
fn the_board_cuts_without_findings() {
    let d = on_a_machine();
    let parts = sheets::generate(&d, Units::Metric).unwrap();
    assert_eq!(parts.len(), 2, "the board and the red wood");
    for part in &parts {
        let notes = part.out.notes.iter();
        let bad: Vec<_> = notes.filter(|n| n.level != NoteLevel::Info).collect();
        assert!(bad.is_empty(), "{bad:?}");
        let found = checks::run_sheet(&d, part.index, &part.data, &part.out).into_iter();
        let found: Vec<_> = found.map(|f| f.msg).collect();
        assert!(found.is_empty(), "{found:?}");
        // the program stops to change the tool, never for glue to dry
        let stops = part.out.lines.iter().filter(|l| l.starts_with("M0"));
        assert_eq!(stops.count(), if part.index == 0 { 2 } else { 1 });
    }
    let time: f64 = parts.iter().map(|p| p.out.time_min).sum();
    assert!(time < 60.0, "{time:.1} min");
}

/// What is cut from the board itself.
fn board(d: &ProjectData) -> ProjectData {
    sheets::jobs(d).swap_remove(0).data.into_owned()
}

/// The board after some of its operations, on a grid of at most 11 million cells.
fn cut(d: &ProjectData) -> Sim {
    let d = &board(d);
    let out = patiocnc_core::generate(d, Units::Metric).unwrap();
    let played = replay::replay(&out.lines, d);
    assert!(played.unknown.is_empty());
    let limits = GridLimits {
        cells: 11_000_000,
        side: usize::MAX,
        finest: 0.05,
        work: f64::INFINITY,
    };
    let mut sim = Sim::for_moves(d, &played.moves, &[], limits);
    sim.advance(&played.moves, played.moves.len());
    sim
}
/// How deep it is cut at a point: the nearest grid point, because the grid holds heights at points, not over cells.
fn at(s: &Sim, p: Pt) -> f64 {
    let (i, j) = ((p[0] - s.ox) / s.cell, (p[1] - s.oy) / s.cell);
    -f64::from(s.z[j.round() as usize * s.nx + i.round() as usize])
}
fn depth(p: Pt) -> f64 {
    static WHOLE: OnceLock<Sim> = OnceLock::new();
    at(WHOLE.get_or_init(|| cut(&on_a_machine())), p)
}
/// Only the mortises of one panel, on a piece of board just large enough: a grid fine enough to see 0.15 mm of play.
fn panel(front: bool) -> (Sim, impl Fn(Pt) -> Pt) {
    let mut d = on_a_machine();
    let low = if front { 0.0 } else { 200.0 };
    (d.stock.w, d.stock.h) = (300.0, 200.0);
    d.ops.retain(|o| o.name == "Mortises");
    d.act = Some(d.ops[0].id);
    d.groups.clear();
    d.loops.retain(|l| {
        let b = patiocnc_core::shapes::bbox(l).unwrap();
        l.name.starts_with("Mortise") && b[1] > low && b[3] < low + 200.0
    });
    assert_eq!(d.loops.len(), 5);
    for l in &mut d.loops {
        patiocnc_core::shapes::translate(l, 0.0, -low);
    }
    let on = move |p: Pt| {
        let [x, y] = on_panel(front, p);
        [x, y - low]
    };
    (cut(&d), on)
}

fn steps(a: f64, b: f64) -> impl Iterator<Item = f64> {
    let n = ((b - a) / 0.8).ceil() as usize;
    (0..=n).map(move |i| a + (b - a) * i as f64 / n as f64)
}

/// Points along a drawn outline of Bézier curves.
fn points(c: &Contour) -> Vec<Pt> {
    let (mut at, mut all) = (c.start, vec![]);
    for s in &c.segs {
        let Seg::Cubic { c1, c2, to } = *s else {
            panic!("only curves")
        };
        all.extend((0..100).map(|i| {
            let t = f64::from(i) / 100.0;
            let u = 1.0 - t;
            [0, 1].map(|k| {
                u * u * u * at[k]
                    + 3.0 * u * u * t * c1[k]
                    + 3.0 * u * t * t * c2[k]
                    + t * t * t * to[k]
            })
        }));
        at = to;
    }
    all
}

/// The square corners of every tenon go through both panels, and there is wood between the mortises and everything else.
#[test]
fn the_tenons_go_through_the_simulated_mortises() {
    for front in [true, false] {
        let (sim, on) = panel(front);
        for (name, q) in mortises(0.0) {
            for s in (0..=40).map(|i| f64::from(i) / 40.0) {
                for t in (0..=40).map(|i| f64::from(i) / 40.0) {
                    let p =
                        [0, 1].map(|k| q[0][k] + s * (q[1][k] - q[0][k]) + t * (q[3][k] - q[0][k]));
                    assert!(at(&sim, on(p)) >= T - 0.01, "{name} at {p:?}");
                }
            }
        }
    }
    let far = points(&robin());
    let near = far
        .into_iter()
        .map(to_mortise)
        .fold(f64::INFINITY, f64::min);
    assert!(near > 5.0, "{near:.1} mm between a mortise and the edge");
    let w = wreath();
    let leaves = w.leaves.iter().flatten().flat_map(|p| [*p, [-p[0], p[1]]]);
    for p in leaves.chain(points(&breast())) {
        let near = to_mortise(p);
        assert!(near > 3.0, "carved {near:.1} mm from a mortise at {p:?}");
    }
}

/// The pocket works without the red wood too: the eyes and the collar of the beak stand in it at full height.
#[test]
fn the_eyes_and_the_collar_stand_in_the_pocket() {
    let cut = |p: Pt| depth(on_panel(true, p));
    for side in [1.0, -1.0] {
        for a in (0..24).map(|i| f64::from(i) * std::f64::consts::TAU / 24.0) {
            let at = |r: f64| [side * EYE[0] + r * a.cos(), EYE[1] + r * a.sin()];
            assert!(cut(at(EYE_WIDE / 2.0 - 0.4)) < 0.01, "eye at {a}");
            assert!((cut(at(EYE_WIDE / 2.0 + 1.9)) - POCKET).abs() < 0.05);
        }
        let x = side * (T / 2.0 + PLAY / 2.0);
        let z = (BEAM[0] + BEAM[1]) / 2.0;
        assert!(cut([x + side * 0.4, z]) < 0.01 && cut([x + side * 2.6, z]) < 0.01);
        assert!((cut([x + side * 5.2, z]) - POCKET).abs() < 0.05);
        assert!((cut([side * 30.0, 120.0]) - POCKET).abs() < 0.05);
    }
}

/// The feathers stay off the tenons, and the tenons, the toes and the beam keep their full thickness.
#[test]
fn nothing_is_carved_into_a_joint() {
    let [v0, v1] = WING_TENON;
    for side in [1.0, -1.0] {
        let w = Wing { side };
        for v in steps(v0 + 3.6, v1 - 3.6) {
            for u in steps(0.4, T).chain(steps(WING_LONG - T, WING_LONG - 0.4)) {
                let d = depth(on_wing_piece(w, [u, v]));
                assert!(d < 0.01, "wing {side}: {d:.2} mm at {u}, {v}");
            }
        }
        // but there are feathers next to them
        let row = steps(20.0, 190.0).map(|u| depth(on_wing_piece(w, [u, ROW + 2.0])));
        assert!(row.fold(0.0, f64::max) > 1.5, "wing {side} is bare");
        for y in [-T / 2.0, LONG + T / 2.0] {
            for x in steps(-FOOT / 2.0 + 3.6, FOOT / 2.0 - 3.6) {
                assert!(
                    depth(on_tray([side * FOOT_AT + x, y])) < 0.01,
                    "foot at {x}"
                );
            }
        }
    }
    for x in steps(BEAK, BEAK + LONG + 2.0 * T - 0.4) {
        assert!(depth(on_beam([x, 9.0])) < 0.01, "beam at {x}");
    }
}

/// The notes and the page say how much seed the simulated trough holds, level with its rim.
#[test]
fn the_tray_holds_what_the_page_says() {
    let (step, x, y) = (0.5, TRAY_HALF - RIM, [RIM, LONG - RIM]);
    let count = |a: f64, b: f64| ((b - a) / step) as usize;
    let mut litres = 0.0;
    for i in 0..count(-x, x) {
        for j in 0..count(y[0], y[1]) {
            let p = [-x + (i as f64 + 0.5) * step, y[0] + (j as f64 + 0.5) * step];
            litres += depth(on_tray(p)) * step * step / 1e6;
        }
    }
    let says = format!("about {litres:.2} litres");
    let page = include_str!("../website/gallery/robin-feeder.html");
    assert!(page.contains(&says), "the page: {says}");
    assert!(project().data.notes.contains(&says), "the notes: {says}");
}

/// A board that is not 12 mm is still cut right through, by nothing but its thickness in the project; the trough stays as deep.
#[test]
fn the_through_cuts_follow_the_thickness_of_the_board() {
    let mut d = on_a_machine();
    d.stock.t = 12.6;
    let out = patiocnc_core::generate(&board(&d), Units::Metric).unwrap();
    let deepest = |name: &str| {
        let op = d.ops.iter().position(|o| o.name == name).unwrap();
        let moves = out.moves.iter().filter(|m| m.op == op);
        -moves.map(|m| m.to[2]).fold(0.0, f64::min)
    };
    for name in ["Holes for the cord", "Mortises", "Cut out"] {
        assert!((deepest(name) - 12.6).abs() < 1e-6, "{name}");
    }
    assert!((deepest("Trough") - TROUGH).abs() < 1e-6);
}

/// Seen from the front: the left wing stops short of the right one, which covers its edge, and the beam lies close under both.
#[test]
fn the_roof_closes_over_the_beam() {
    let (right, left) = (Wing { side: 1.0 }, Wing { side: -1.0 });
    assert!((0.1..0.5).contains(&(inner() - left.width())));
    assert!(right.width() > inner() + T + 2.0);
    let under = inner() - (T / 2.0 + BEAM[1]) / std::f64::consts::SQRT_2;
    assert!((0.0..0.5).contains(&under), "{under:.2} mm");
    // rain drips from the eaves outside the tray, and a hand fits under them
    let drip = on_wing(1.0, inner(), 0.0);
    assert!(drip[0] > TRAY_HALF + 10.0 && drip[1] > TRAY_TOP + 50.0);
}
