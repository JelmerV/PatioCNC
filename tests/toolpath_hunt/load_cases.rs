//! Final text only. No planner, post, simulator, or generated expectations.
use super::{
    jobs::plain,
    judge::{judge_on, Verdict, What},
};
use patiocnc_core::{model::ProjectData, opkind::OpKind as K};
use What::{Engagement, LoadDown, LoadLong, LoadShort, LoadTip};

fn job(tool: &str) -> ProjectData {
    let mut d = plain(K::Online, tool, 18., vec![]);
    d.stock.t = 18.;
    d.stock.zr = "ll".into();
    d
}

fn replay(d: &ProjectData, text: &str) -> Verdict {
    let lines: Vec<_> = text.lines().map(String::from).collect();
    let v = judge_on(d, &lines, 5000);
    assert!(
        !v.has(What::Fault) && !v.has(What::WrongTool) && v.lowest < 0.,
        "{:?}",
        v.events
    );
    v
}

fn cut(d: &ProjectData, body: &str) -> Verdict {
    let name = &d
        .tools
        .iter()
        .find(|t| t.id == d.ops[0].p.tool)
        .unwrap()
        .name;
    replay(
        d,
        &format!(
            "G21 G90
(Tool: {name})
(Operation 1)
M3 S18000
G0 Z5
G0 X10 Y20
G1 F200 Z0
{body}
G0 Z5
M5
M30"
        ),
    )
}

fn clean(v: &Verdict) {
    assert!(v.unjudged.is_empty());
    for w in [LoadLong, LoadShort, LoadDown, LoadTip, Engagement] {
        assert!(!v.has(w), "{:?}", v.events);
    }
}

#[test]
fn slot_chords_and_grid_phase() {
    for shift in [0., 0.2 / 3.] {
        for n in [1, 200] {
            let mut path = format!("G0 X{} Y{}\nG1 Z-12", 10. + shift, 20. + shift);
            for k in 1..=n {
                path += &format!("\nG1 X{}", 10. + shift + 20. * k as f64 / n as f64);
            }
            let v = cut(&job("f6"), &path);
            assert!(v.has(LoadLong) && v.has(LoadShort));
            assert!((v.worst(LoadLong).unwrap().amount - 4.).abs() < 0.2);
            clean(&cut(&job("f6"), &path.replace("Z-12", "Z-3")));
        }
    }
    clean(&cut(&job("f2"), "G1 Z-1\nG1 X60 Y38"));
}

#[test]
fn plunges_ramps_and_tabs() {
    let d = job("f6");
    clean(&cut(&d, "G1 Z-3\nG0 Z5\nG1 Z-6"));
    assert!(cut(&d, "G1 Z-2\nG1 Z-4").has(LoadDown));
    // The first pass leaves a ramp. Return at full depth, lifting over a tab.
    let v = cut(
        &d,
        "G1 X40 Z-3
G1 Z-6
G1 X30
G1 Z-3
G1 X26
G1 Z-6
G1 X10",
    );
    assert!(v.has(LoadLong));
    assert!(cut(&d, "G1 X20 Z-12").has(LoadLong));
}

#[test]
fn ball_and_cone_passes() {
    // A very shallow first lap leaves much of the grid beside the tip untouched.
    clean(&cut(
        &job("e30"),
        "G1 X50 Z-0.1\nG0 Z5\nG0 X10\nG1 Z-0.5\nG1 X50 Z-0.6",
    ));
    clean(&cut(&job("b3"), "G1 Z-1\nG1 X50"));
    let d = job("v60");
    clean(&cut(&d, "G1 Z-2\nG1 X50\nG0 Z5\nG1 Z-4\nG1 X10"));
    assert!(cut(&d, "G1 Z-4").has(LoadTip));
    assert!(cut(&d, "G1 Z-1\nG1 Z-2\nG1 Z-3").has(LoadTip));
    assert!(cut(&d, "G1 X50 Z-5").has(LoadTip));
}

#[test]
fn finish_into_a_corner() {
    // Rough an L in six passes. A final lap meets the second wall head on.
    for leave in [0.2, 1.] {
        let mut path = format!("G0 Y{}", 20. + leave);
        for i in 1..=6 {
            path += &format!(
                "\nG1 Z-{}\nG1 X{}\nG1 Y45\nG1 Y{}\nG1 X10",
                3 * i,
                50. - leave,
                20. + leave
            );
        }
        path += "\n(Operation 1 finishing pass)\nG1 Y20\nG1 X50\nG1 Y45";
        let v = cut(&job("f6"), &path);
        if leave == 0.2 {
            clean(&v);
        } else {
            assert!(v.has(LoadShort), "{:?}", v.events);
        }
    }
}

#[test]
fn raised_clearing_requires_sustained_engagement() {
    let mut d = job("f6");
    d.ops[0].p.kind = K::Pocket;
    d.ops[0].p.pass_depth = Some(6.);
    let slot = "G1 Z-6\nG1 X30";
    clean(&cut(&d, slot));
    for adaptive in [true, false] {
        d.ops[0].p.adaptive = adaptive;
        d.ops[0].p.troch = !adaptive;
        clean(&cut(&d, "G1 Z-6\nG1 X16"));
        clean(&cut(&d, "G1 Z-3\nG1 X30"));
        assert!(cut(&d, slot).has(Engagement));
    }
}

#[test]
fn no_pass_is_reported_separately() {
    for kind in [K::Inlay, K::Plug, K::Photo, K::Drill] {
        let mut d = job("v60");
        d.ops[0].p.kind = kind;
        let v = cut(&d, "G1 Z-10");
        assert!(v.unjudged.contains(&(0, "v60 vbit".into())));
        assert!(!v.has(LoadTip));
    }
}

#[test]
fn one_millimetre_after_a_long_recut() {
    // Clear to X40 in passes. Only the last millimetre of a 31 mm
    // finishing move sees new stock. A whole-line mean would miss it.
    let v = cut(
        &job("f6"),
        "G1 Z-3
G1 X40
G1 Z-6
G1 X10
G1 Z-9
G1 X40
G1 Z-12
G1 X10
G1 X41",
    );
    assert!(v.has(LoadShort));
    assert!(!v.has(LoadLong) && !v.has(LoadDown));
}

// Captured once from 98f874f0, the first parent of #316. The examples come
// from t3-hunt and t8-hunt in 2a76567:prototypes/stock-ledger/mk.py.
#[test]
fn before_316() {
    let mut d = job("f6");
    d.stock.h = 70.;
    d.stock.w = 120.;
    d.ops[0].p.kind = K::Inside;
    d.ops[0].p.w_leave = Some(0.2);
    let slot = replay(&d, include_str!("before_316/t3.nc"));
    assert!(slot.has(LoadDown) && slot.has(LoadShort));
    assert!(slot.worst(LoadLong).unwrap().amount > 5.5);

    d.stock.w = 100.;
    d.stock.t = 6.;
    let p = &mut d.ops[0].p;
    p.kind = K::Outside;
    p.depth = 6.;
    p.w_leave = None;
    p.ramp = true;
    p.tabs = true;
    let ramp = replay(&d, include_str!("before_316/t8.nc"));
    assert!(ramp.worst(LoadLong).unwrap().amount > 1.7);
    assert!(!ramp.has(LoadShort));
}

#[test]
fn repeated_positions_preserve_a_plunge() {
    for (tool, what) in [("f6", LoadDown), ("v60", LoadTip)] {
        for repeat in ["G1 Z-2", "G1 X10", "G0 X10"] {
            let v = cut(&job(tool), &format!("G1 Z-2\n{repeat}\nG1 Z-4"));
            assert!(v.has(what), "{tool} {repeat}");
        }
    }
}

#[test]
fn a_cone_ramp_is_one_bite_across_chords() {
    for n in [1, 2, 10, 100] {
        let mut path = String::new();
        for i in 1..=n {
            let t = i as f64 / n as f64;
            path += &format!("G1 X{:.4} Z{:.4}\n", 10. + t * 0.1, -4. * t);
        }
        let v = cut(&job("v60"), &path);
        assert!(v.has(LoadTip), "{n} chords");
        assert!((v.worst(LoadTip).unwrap().amount - 4.).abs() < 0.01);
    }
}

#[test]
fn cone_return_respects_the_previous_flank() {
    // At 0.4 mm off centre the previous groove is 2 - 0.4 * cot(30°)
    // deep. The return takes 1.69 mm, whether or not the cutter lifted.
    for turn in ["G1 Y20.4", "G0 Z5\nG0 Y20.4"] {
        let path = format!("G1 Z-2\nG1 X50\n{turn}\nG1 Z-3\nG1 X10");
        clean(&cut(&job("v60"), &path));
        assert!(cut(&job("v60"), &path.replace("Z-3", "Z-4")).has(LoadTip));
    }
}

#[test]
fn a_new_plunge_can_start_at_the_end_of_a_groove() {
    // Alternating engraving passes like seeds 31 and 33. At the end
    // of each line the tip has already reached the previous pass depth.
    let path = "G1 Z-0.5\nG1 X50 Y30\nG1 Z-1\nG1 X10 Y20\nG1 Z-1.5";
    clean(&cut(&job("e30"), path));
    assert!(cut(&job("e30"), &path.replace("Z-1.5", "Z-1.9")).has(LoadTip));
}

#[test]
fn translating_a_slot_near_the_limit_preserves_the_verdict() {
    for y in [20.1, 20.1 + 0.2 / 3., 20.] {
        // Enter from outside the stock so the plunge contributes nothing.
        for depth in [4.45, 4.5, 4.55] {
            let v = cut(&job("f6"), &format!("G0 X-5 Y{y}\nG1 Z-{depth}\nG1 X50"));
            assert_eq!(v.has(LoadLong), depth > 4.5, "Y{y} depth {depth}");
        }
    }
}
