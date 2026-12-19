//! Chamfer: the edge of a shape broken by the flank of a cone tool, the tip offset away from the material and deeper.
//!
//! What the cut is, is judged on the final G-code text: the text is replayed (`replay`, which shares no code with the generator or
//! the posts), the tool's path is held against the shape the test itself drew, and the replayed moves are cut into a fine
//! height-field stock whose surface is measured across the edge.
use crate::common::replay_problems;
use patiocnc_core::checks::{self, Kind};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Operation, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::Dialect;
use patiocnc_core::replay::replay;
use patiocnc_core::sim::Sim;
use patiocnc_core::toolpath::{generate_cached, Cache, Cancel, GenError, Move, NoteCode};
use patiocnc_core::{shapes, Output, Units};

fn tool_id(d: &ProjectData, name: &str) -> String {
    d.tools
        .iter()
        .find(|t| t.name == name)
        .map(|t| t.id.clone())
        .unwrap_or_else(|| panic!("no {name}"))
}

/// A 60 x 40 mm rectangle from (20, 20) on a 100 x 80 x `t` mm stock, GRBL.
const RECT: [f64; 4] = [20.0, 20.0, 80.0, 60.0];

/// One Chamfer with the bundled `tool`, `width` wide, on the rectangle (`inside`: on a circle of radius 10 at (50, 40) instead).
fn project(tool: &str, width: f64, inside: bool, overrun: Option<f64>, t: f64) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.stock.w = 100.0;
    d.stock.h = 80.0;
    d.stock.t = t;
    let mut p = shapes::default_op_params(&tool_id(&d, tool));
    p.kind = OpKind::Chamfer;
    p.depth = width;
    p.pass_depth = Some(5.0);
    p.ramp = false;
    p.tabs = false;
    p.side = inside.then(|| "inside".to_string());
    p.overrun = overrun;
    let id = OperationId::from_wire(1);
    d.ops.push(Operation {
        name: String::new(),
        id: id.unwrap(),
        p,
    });
    if inside {
        d.loops.push(shapes::new_circle([50.0, 40.0], 10.0, id));
    } else {
        d.loops.push(shapes::new_rect(
            [RECT[0], RECT[1]],
            [RECT[2], RECT[3]],
            0.0,
            id,
        ));
    }
    d.oid = 1;
    d.act = id;
    d.machine = Some(patiocnc_core::model::Machine {
        post: Some(Dialect::Grbl.post_ref()),
        ..Default::default()
    });
    d
}

fn gen(d: &ProjectData) -> Result<Output, GenError> {
    generate_cached(d, Units::Metric, &Cache::new(), &Cancel::never())
}

fn moves(d: &ProjectData, out: &Output) -> Vec<Move> {
    let r = replay(&out.lines, d);
    assert!(r.unknown.is_empty(), "lines the replay cannot place");
    r.moves
}

/// How far `p` is outside the rectangle (negative inside).
fn outside_rect(p: [f64; 2]) -> f64 {
    let dx = (RECT[0] - p[0]).max(p[0] - RECT[2]);
    let dy = (RECT[1] - p[1]).max(p[1] - RECT[3]);
    if dx > 0.0 && dy > 0.0 {
        dx.hypot(dy)
    } else {
        dx.max(dy)
    }
}

fn codes(out: &Output) -> Vec<NoteCode> {
    out.notes.iter().map(|n| n.code).collect()
}

/// The replayed cut in a stock of cells 0.05 mm wide.
fn cut_stock(d: &ProjectData, mv: &[Move]) -> Sim {
    let mut sim = Sim::new(d, 4_000_000);
    sim.advance(mv, mv.len());
    sim
}

fn height(sim: &Sim, x: f64, y: f64) -> f64 {
    let (ix, iy) = (
        (x / sim.cell).round() as usize,
        (y / sim.cell).round() as usize,
    );
    sim.at(ix, iy) as f64
}

/// A sharp 90° V-bit, 1 mm wide, automatic overrun: the tip runs 1 mm outside the edge, 2 mm deep, all the way round; the stock
/// has the chamfer's upper edge 1 mm in from the edge, its lower edge 1 mm down at the edge, and the text passes the checker.
#[test]
fn an_outside_chamfer_runs_offset_and_deeper_and_cuts_the_set_width() {
    let d = project("90° V-bit (6 mm)", 1.0, false, None, 10.0);
    let out = gen(&d).unwrap();
    assert!(
        replay_problems(&d, &out, Units::Metric).is_empty(),
        "{:?}",
        replay_problems(&d, &out, Units::Metric)
    );
    assert!(codes(&out).contains(&NoteCode::ChamferReach));
    assert!(!codes(&out).contains(&NoteCode::ChamferOverrunReduced));
    let mv = moves(&d, &out);
    let low: Vec<&Move> = mv
        .iter()
        .filter(|m| m.cut && m.from[2].min(m.to[2]) < -1.99)
        .collect();
    assert!(!low.is_empty());
    let deepest = mv.iter().map(|m| m.to[2]).fold(0.0, f64::min);
    assert!((deepest + 2.0).abs() < 1e-3, "deepest {deepest}");
    for m in &low {
        for p in [m.from, m.to] {
            let o = outside_rect([p[0], p[1]]);
            assert!((o - 1.0).abs() < 0.02, "tip {p:?} is {o} mm from the edge");
        }
    }
    // across the middle of the lower edge (y = 20) and of the left one (x = 20)
    let sim = cut_stock(&d, &mv);
    for (start, dir, label) in [
        ([50.0, 20.0], [0.0, 1.0], "lower"),
        ([20.0, 40.0], [1.0, 0.0], "left"),
    ] {
        let h = |s: f64| height(&sim, start[0] + dir[0] * s, start[1] + dir[1] * s);
        assert!(
            h(1.3).abs() < 0.05,
            "{label}: untouched past the width: {}",
            h(1.3)
        );
        assert!((h(0.5) + 0.5).abs() < 0.1, "{label}: halfway: {}", h(0.5));
        assert!(
            (h(0.0) + 1.0).abs() < 0.1,
            "{label}: at the edge: {}",
            h(0.0)
        );
        assert!(
            (h(-1.0) + 2.0).abs() < 0.1,
            "{label}: at the tip: {}",
            h(-1.0)
        );
    }
}

/// The inside of a hole: the tip runs inside it, 1 mm from the wall, and the rim is broken 1 mm wide.
#[test]
fn an_inside_chamfer_runs_inside_the_hole() {
    let d = project("90° V-bit (6 mm)", 1.0, true, None, 10.0);
    let out = gen(&d).unwrap();
    assert!(replay_problems(&d, &out, Units::Metric).is_empty());
    let mv = moves(&d, &out);
    for m in mv.iter().filter(|m| m.cut && m.to[2] < -1.99) {
        let r = (m.to[0] - 50.0).hypot(m.to[1] - 40.0);
        assert!((r - 9.0).abs() < 0.03, "tip at radius {r}");
    }
    let sim = cut_stock(&d, &mv);
    let h = |r: f64| height(&sim, 50.0 + r, 40.0);
    assert!(h(11.3).abs() < 0.05, "outside the rim: {}", h(11.3));
    assert!((h(10.5) + 0.5).abs() < 0.1, "halfway: {}", h(10.5));
    assert!((h(9.0) + 2.0).abs() < 0.1, "at the tip: {}", h(9.0));
}

/// A 60° bit cuts a steeper chamfer: `w / tan 30°` high, the tip `tan 30°` from the edge per mm of overrun.
#[test]
fn a_sixty_degree_bit_goes_deeper_for_the_same_width() {
    let d = project("60° V-bit (1/4″)", 1.0, false, Some(0.5), 10.0);
    let out = gen(&d).unwrap();
    let mv = moves(&d, &out);
    let t = 30f64.to_radians().tan();
    let deepest = mv.iter().map(|m| m.to[2]).fold(0.0, f64::min);
    assert!(
        (deepest + (1.0 / t + 0.5)).abs() < 1e-3,
        "deepest {deepest}"
    );
    let m = mv
        .iter()
        .find(|m| m.cut && m.to[2] <= deepest + 1e-6)
        .unwrap();
    assert!((outside_rect([m.to[0], m.to[1]]) - 0.5 * t).abs() < 0.02);
}

/// Each cause that lowers the automatic overrun says so; no overrun at all says the tip forms the edge.
#[test]
fn a_lowered_or_missing_overrun_is_explained() {
    // a 1.5 mm stock: the tip stays inside it
    let out = gen(&project("90° V-bit (6 mm)", 1.0, false, None, 1.5)).unwrap();
    assert!(codes(&out).contains(&NoteCode::ChamferOverrunReduced));
    let deepest = out.moves.iter().map(|m| m.to[2]).fold(0.0, f64::min);
    assert!((-1.5 - 1e-9..-1.4).contains(&deepest), "{deepest}");
    // asked for none
    let d = project("90° V-bit (6 mm)", 1.0, false, Some(0.0), 10.0);
    let out = gen(&d).unwrap();
    assert!(codes(&out).contains(&NoteCode::ChamferTipEdge));
    let deepest = out.moves.iter().map(|m| m.to[2]).fold(0.0, f64::min);
    assert!((deepest + 1.0).abs() < 1e-3, "{deepest}");
}

/// A tool that is not a cone, and a chamfer wider than the cone, are refused with their codes.
#[test]
fn a_flat_tool_and_a_too_wide_chamfer_are_refused() {
    let refused = |d: &ProjectData| match gen(d) {
        Err(GenError::Failed(n)) => n.code,
        other => panic!("expected a refusal: {:?}", other.map(|_| ())),
    };
    assert_eq!(
        refused(&project("6 mm flat end mill", 1.0, false, None, 10.0)),
        NoteCode::ChamferNeedsCone
    );
    // a 6 mm 90° V-bit's cone is 3 mm wide
    assert_eq!(
        refused(&project("90° V-bit (6 mm)", 3.5, false, None, 10.0)),
        NoteCode::ChamferTooWide
    );
}

/// Warm and cold generation write the same text, and the overrun reaches the cut.
#[test]
fn warm_and_cold_agree_and_the_overrun_is_keyed() {
    let d = project("90° V-bit (6 mm)", 1.0, false, None, 10.0);
    let cache = Cache::new();
    let cold = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
    let warm = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
    assert_eq!(cold.lines, warm.lines);
    let mut e = d.clone();
    e.ops[0].p.overrun = Some(0.25);
    let other = generate_cached(&e, Units::Metric, &cache, &Cancel::never()).unwrap();
    assert_ne!(other.lines, cold.lines);
    assert_eq!(other.lines, gen(&e).unwrap().lines);
}

// ------------------------------------------------------------------------------------------------------------- order and reach

/// An operation on the rectangle (or on the circle, `hole`) of `d`, cut with the bundled `tool`, inserted at `at`.
fn add_op(
    d: &mut ProjectData,
    at: usize,
    kind: OpKind,
    tool: &str,
    depth: f64,
    tabs: bool,
    hole: bool,
) {
    let mut p = shapes::default_op_params(&tool_id(d, tool));
    p.kind = kind;
    p.depth = depth;
    p.tabs = tabs;
    let id = OperationId::from_wire(d.oid + 1).unwrap();
    d.oid += 1;
    d.ops.insert(
        at,
        Operation {
            name: String::new(),
            id,
            p,
        },
    );
    let circle = |l: &patiocnc_core::model::LoopData| l.pts.len() > 20;
    for l in d.loops.iter_mut().filter(|l| circle(l) == hole) {
        l.ops.push(id);
    }
}

/// The kinds of the sequence findings (cut loose, chamfer order and reach), with the operation each is about.
fn sequence(d: &ProjectData) -> Vec<(Kind, usize)> {
    let out = gen(d).unwrap();
    checks::run(d, &out)
        .into_iter()
        .filter(|f| {
            matches!(
                f.kind,
                Kind::CutLoose | Kind::ChamferOrder | Kind::ChamferReach
            )
        })
        .map(|f| (f.kind, f.op.unwrap()))
        .collect()
}

const VBIT: &str = "90° V-bit (6 mm)";
const MILL: &str = "6 mm flat end mill";

/// C2 as the maintainer answered it: the cut that clears the side first, then the Chamfer, while tabs hold the part; a profile
/// that cuts the part loose warns, and a Chamfer after it warns too; before it, it is the order it needs.
#[test]
fn a_chamfer_runs_after_the_clearing_cut_and_before_the_part_comes_loose() {
    let chamfer = || project(VBIT, 1.0, false, None, 10.0);
    // clear (held by tabs), then chamfer: nothing to say
    let mut d = chamfer();
    add_op(&mut d, 0, OpKind::Outside, MILL, 10.2, true, false);
    assert_eq!(sequence(&d), []);
    // the profile cuts the part loose before the chamfer
    let mut d = chamfer();
    add_op(&mut d, 0, OpKind::Outside, MILL, 10.2, false, false);
    assert_eq!(sequence(&d), [(Kind::CutLoose, 0), (Kind::ChamferOrder, 1)]);
    // the chamfer first, then the profile that cuts it loose: only the cut-loose warning
    let mut d = chamfer();
    add_op(&mut d, 1, OpKind::Outside, MILL, 10.2, false, false);
    assert_eq!(sequence(&d), [(Kind::CutLoose, 1)]);
    // the chamfer before a profile that holds the part: it should come after
    let mut d = chamfer();
    add_op(&mut d, 1, OpKind::Outside, MILL, 10.2, true, false);
    assert_eq!(sequence(&d), [(Kind::ChamferOrder, 0)]);
    // a thin skin left at the bottom holds the part too
    let mut d = chamfer();
    add_op(&mut d, 0, OpKind::Outside, MILL, 9.8, false, false);
    assert_eq!(sequence(&d), []);
    // tabs turned on but placed by hand with none on the shape hold nothing
    let mut d = chamfer();
    add_op(&mut d, 0, OpKind::Outside, MILL, 10.2, true, false);
    d.ops[0].p.tab_pts = Some(vec![]);
    assert_eq!(sequence(&d), [(Kind::CutLoose, 0), (Kind::ChamferOrder, 1)]);
}

/// C1: the tool's reach beyond the edge must land where an earlier cut has cleared at least as deep as the tip goes.
#[test]
fn a_chamfer_reaching_into_uncleared_material_warns() {
    // nothing clears that side
    let d = project(VBIT, 1.0, false, None, 10.0);
    assert_eq!(sequence(&d), [(Kind::ChamferReach, 0)]);
    // a profile shallower than the tip
    let mut d = project(VBIT, 1.0, false, None, 10.0);
    add_op(&mut d, 0, OpKind::Outside, MILL, 1.0, false, false);
    assert_eq!(sequence(&d), [(Kind::ChamferReach, 1)]);
    // a profile whose kerf (3 mm) is narrower than the reach (2 mm wide, 1 mm overrun: 4 mm)
    let mut d = project(VBIT, 2.0, false, None, 10.0);
    add_op(
        &mut d,
        0,
        OpKind::Outside,
        "3 mm flat end mill",
        10.2,
        true,
        false,
    );
    assert_eq!(sequence(&d), [(Kind::ChamferReach, 1)]);
    // the same with a 6 mm cutter clears it
    let mut d = project(VBIT, 2.0, false, None, 10.0);
    add_op(&mut d, 0, OpKind::Outside, MILL, 10.2, true, false);
    assert_eq!(sequence(&d), []);
    // the edge of the stock itself (a board cut to size): the tool reaches into air there, nothing to clear
    let mut d = project(VBIT, 1.0, false, None, 10.0);
    let id = d.ops[0].id;
    d.loops = vec![shapes::new_rect([0.0, 0.0], [100.0, 80.0], 0.0, Some(id))];
    assert_eq!(sequence(&d), []);
    // a part whose edge lies partly on the stock's edge: only the side inside the stock needs clearing
    let mut d = project(VBIT, 1.0, false, None, 10.0);
    d.loops = vec![shapes::new_rect([0.0, 20.0], [60.0, 60.0], 0.0, Some(id))];
    assert_eq!(sequence(&d), [(Kind::ChamferReach, 0)]);
    // the inside of a hole: a pocket deep enough, then one too shallow for the tip
    for (depth, want) in [(5.0, vec![]), (1.0, vec![(Kind::ChamferReach, 1)])] {
        let mut d = project(VBIT, 1.0, true, None, 10.0);
        add_op(&mut d, 0, OpKind::Pocket, MILL, depth, false, true);
        assert_eq!(sequence(&d), want, "pocket {depth} mm deep");
    }
}
