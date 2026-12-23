//! The robin feeder (`examples/robin_feeder/`): the published projects are the ones the example writes, they cut without findings,
//! and the parts fit. The fit is measured in the simulated panel, not taken from the drawing: every place a wing, a pane or a foot
//! passes through has to be cut deep enough.
use patiocnc_core::model::ProjectFile;
use patiocnc_core::sim::{GridLimits, Sim};
use patiocnc_core::toolpath::NoteLevel;
use patiocnc_core::{checks, persistence, pieces, replay, Units};

#[path = "../examples/robin_feeder/main.rs"]
#[allow(dead_code)]
mod feeder;
use feeder::design::{self, *};

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/website/gallery/robin-feeder/example"
);

fn sheet(name: &str) -> ProjectFile {
    let mut all = feeder::sheets().into_iter();
    all.find(|s| s.0 == name).expect("a sheet").1
}

#[test]
fn the_published_projects_are_current() {
    for (name, f) in feeder::sheets() {
        let file = std::fs::read_to_string(format!("{DIR}/{name}.patio")).unwrap();
        assert!(
            file == persistence::to_wire(&f, name).unwrap(),
            "{name}: run cargo run --example robin_feeder"
        );
    }
}

/// No machine is named, so the checks use the default one: every sheet has to fit 300 x 200 mm.
#[test]
fn every_sheet_cuts_without_findings() {
    for (name, f) in feeder::sheets() {
        let text = persistence::to_wire(&f, name).unwrap();
        let (f, notes) = persistence::load_project_with_report(&text).unwrap();
        assert!(notes.is_empty(), "{name}: import notes: {notes:?}");
        let parts = pieces::generate_parts(&f.data, Units::Metric).unwrap();
        // only the front has a second piece, the breast
        assert_eq!(
            parts.len(),
            if name == "2-front-robin" { 2 } else { 1 },
            "{name}"
        );
        let main = pieces::split(&f.data).0;
        for part in &parts {
            let notes = part.out.notes.iter();
            let bad: Vec<_> = notes.filter(|n| n.level != NoteLevel::Info).collect();
            assert!(bad.is_empty(), "{name}: {bad:?}");
            let data = part.piece.as_ref().map_or(&main, |p| &p.data);
            let found = checks::run(data, &part.out).into_iter();
            let found: Vec<_> = found.map(|f| f.msg).collect();
            assert!(found.is_empty(), "{name}: {found:?}");
        }
    }
}

/// How deep the panel is cut at a point of the feeder's front view.
struct Cut(Sim);
impl Cut {
    fn panel() -> &'static Self {
        static PANEL: std::sync::OnceLock<Cut> = std::sync::OnceLock::new();
        PANEL.get_or_init(Self::simulate)
    }
    fn simulate() -> Self {
        let d = sheet("1-panel-inside").data;
        let out = patiocnc_core::generate(&d, Units::Metric).unwrap();
        let played = replay::replay(&out.lines, &d);
        assert!(played.unknown.is_empty());
        let limits = GridLimits {
            // about 0.07 mm: the play to be seen is 0.15 mm on each side
            cells: 11_000_000,
            side: usize::MAX,
            finest: 0.05,
            work: f64::INFINITY,
        };
        let mut sim = Sim::for_moves(&d, &played.moves, &[], limits);
        sim.advance(&played.moves, played.moves.len());
        Cut(sim)
    }
    /// `None` beside the board. The inside lies up, with the robin's foot 14 mm from the end and its middle on the centre line.
    fn depth(&self, p: Pt) -> Option<f64> {
        let s = &self.0;
        let (x, y) = (14.0 + p[1], 100.0 + p[0]);
        if !(0.0..300.0).contains(&x) || !(0.0..200.0).contains(&y) {
            return None;
        }
        let (i, j) = ((x - s.ox) / s.cell, (y - s.oy) / s.cell);
        // the nearest grid point: the grid holds heights at points, not over cells
        Some(-f64::from(
            s.z[j.round() as usize * s.nx + i.round() as usize],
        ))
    }
}

/// Whether a point of the front view is wood of the panel.
fn on_robin(p: Pt) -> bool {
    let mut l = patiocnc_core::model::LoopData::default();
    l.set_native(design::robin(), None).unwrap();
    patiocnc_core::shapes::point_in_loop(&l, p)
}

fn steps(a: f64, b: f64) -> impl Iterator<Item = f64> {
    let n = ((b - a) / 0.8).ceil() as usize;
    (0..=n).map(move |i| a + (b - a) * i as f64 / n as f64)
}

/// The ends of the wings and the panes go all the way from the shoulders to their seats, and stop there.
#[test]
fn wings_and_panes_slide_into_the_simulated_panel() {
    let cut = Cut::panel();
    for side in [1.0, -1.0] {
        let wing = Wing { side };
        for across in steps(inner(), inner() + T) {
            // from just above its seat, which it touches, up past its own upper edge, to where the panel ends
            for along in steps(REST + 0.15, wing.top().max(230.0)) {
                let p = on_wing(side, across, along);
                if on_robin(p) {
                    let d = cut.depth(p).unwrap();
                    assert!(d >= TONGUE, "wing {side}: {d:.2} mm deep at {p:?}");
                }
            }
        }
        // the seat is there: beside the drain the panel is whole just below the wing
        let p = on_wing(side, inner() + 1.5, REST - 1.5);
        assert!(cut.depth(p).unwrap() < 0.01, "wing {side} has no seat");

        let l = PANE_LEAN.hypot(1.0);
        for across in steps(0.0, PANE) {
            for up in steps(0.0, 200.0) {
                // the pane's lower outer corner is PANE_FOOT; its foot rests a corner radius above the end of the groove
                let (s, q) = (up + 1.0, across - PANE);
                let p = [
                    side * (PANE_FOOT[0] + (s * PANE_LEAN + q) / l),
                    PANE_FOOT[1] + (s - q * PANE_LEAN) / l,
                ];
                if on_robin(p) {
                    let d = cut.depth(p).unwrap();
                    assert!(d >= TONGUE, "pane {side}: {d:.2} mm deep at {p:?}");
                }
            }
        }
    }
}

/// The square corners of the feet go through the mortises, and the pole through its hole.
#[test]
fn feet_and_pole_go_through_the_simulated_panel() {
    let cut = Cut::panel();
    for side in [1.0, -1.0] {
        for x in steps(-FOOT / 2.0, FOOT / 2.0) {
            for z in steps(TRAY_TOP - T, TRAY_TOP) {
                let p = [side * FOOT_AT + x, z];
                assert!(cut.depth(p).unwrap() >= T - 0.01, "foot {side} at {p:?}");
            }
        }
    }
    for k in 0..48 {
        let a = f64::from(k) * std::f64::consts::TAU / 48.0;
        let p = [BEAK[0] + 5.9 * a.cos(), BEAK[1] + 5.9 * a.sin()];
        assert!(cut.depth(p).unwrap() >= T - 0.01, "pole at {p:?}");
    }
}

/// Together, seen from the front: the left wing stops short of the right one, and neither touches the pole or the panes.
#[test]
fn the_roof_clears_what_is_under_it() {
    let (right, left) = (Wing { side: 1.0 }, Wing { side: -1.0 });
    assert!(
        (0.05..0.6).contains(&(inner() - left.top())),
        "the gap at the ridge"
    );
    assert!(
        right.top() > inner() + T + 2.0,
        "the right wing covers the edge of the left"
    );
    let under = |x: f64, z: f64| inner() - (x.abs() + z) / std::f64::consts::SQRT_2;
    assert!(under(BEAK[0], BEAK[1]) - POLE / 2.0 > 2.0, "the pole");
    let l = PANE_LEAN.hypot(1.0);
    let top = [
        PANE_FOOT[0] + (PANE_LONG + 1.0) * PANE_LEAN / l,
        PANE_FOOT[1] + (PANE_LONG + 1.0) / l,
    ];
    assert!(under(top[0], top[1]) > 3.0, "the panes");
    // rain drips from the eaves outside the tray
    let drip = on_wing(1.0, inner(), EAVE);
    assert!(
        drip[0] > TRAY_HALF + 15.0 && drip[1] > TRAY_TOP + 40.0,
        "{drip:?}"
    );
}

/// The feathers never go through a wing, and the edge the other wing covers stays flat.
#[test]
fn the_feathers_leave_enough_wood() {
    for side in [1.0, -1.0] {
        let w = Wing { side };
        for u in steps(TONGUE + 0.5, WING_LONG - TONGUE - 0.5) {
            for v in steps(0.0, w.width()) {
                let d = w.depth(u, v);
                assert!((0.0..=CARVED).contains(&d), "{d} at {u}, {v}");
                assert!(v <= w.carved_to() || d == 0.0);
            }
        }
    }
}
