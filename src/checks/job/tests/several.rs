//! What is left out of the list, and what a sentence says, is true of every shape: with several of them, with open ones among them,
//! with several operations and with a second tool.
use super::*;
use crate::ids::OperationId;
use crate::model::{Clamp, LoopData, Machine, Operation};
use crate::toolpath::note::Remedy;

pub(super) const T: f64 = 12.0;

/// Operations on a stock of 300 x 200 x 12 mm, each `depth` deep with the 6 mm flat end mill.
pub(super) fn job_of(ops: &[(OpKind, f64)]) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (300., 200., T);
    d.machine = Some(Machine::default());
    d.tools = crate::setup::starter_tools(Default::default());
    for (k, (kind, depth)) in ops.iter().enumerate() {
        let mut p = shapes::default_op_params(&mill(&d, 6.));
        (p.kind, p.depth, p.tabs) = (*kind, *depth, false);
        d.ops.push(Operation {
            name: String::new(),
            id: op(k).unwrap(),
            p,
        });
    }
    d
}

pub(super) fn op(k: usize) -> Option<OperationId> {
    OperationId::from_wire(k as i64 + 1)
}

pub(super) fn mill(d: &ProjectData, dia: f64) -> String {
    let mut flat = d.tools.iter().filter(|t| t.shape == "flat");
    flat.find(|t| t.dia == dia).unwrap().id.clone()
}

/// A slot `wide` mm wide and 50 mm long at `x`.
fn slot(x: f64, wide: f64, k: usize) -> LoopData {
    shapes::new_rect([x, 20.], [x + wide, 70.], 0., op(k))
}

pub(super) fn square(x: f64, side: f64, k: usize) -> LoopData {
    shapes::new_rect([x, 100.], [x + side, 100. + side], 0., op(k))
}

pub(super) fn line_at(x: f64, k: usize) -> LoopData {
    shapes::new_poly(&[[x, 20.], [x, 60.]], false, op(k)).unwrap()
}

pub(super) fn with(mut d: ProjectData, shapes: Vec<LoopData>) -> ProjectData {
    d.loops.extend(shapes);
    normalize(&mut d);
    d
}

/// The same with one more operation, which cuts: a program that cuts nothing at all is refused.
pub(super) fn and_a_cut(mut d: ProjectData) -> ProjectData {
    let k = d.ops.len();
    d.ops.push(d.ops[0].clone());
    d.ops[k].id = op(k).unwrap();
    (d.ops[k].p.kind, d.ops[k].p.rest) = (OpKind::Online, None);
    with(d, vec![line_at(290., k)])
}

/// Every warning, in words.
pub(super) fn all(d: &ProjectData) -> Vec<String> {
    let parts = made(d);
    let all = warnings(d, &parts).into_iter();
    all.map(|(part, f)| sentence(&parts, part, &f, Units::Metric, &[]))
        .collect()
}

/// How many shapes of the first operation the program does not cut in.
fn uncut(d: &ProjectData) -> usize {
    let parts = made(d);
    let mut own = d.loops.iter().filter(|l| l.uses_operation(d.ops[0].id));
    let inside = |l: &LoopData| {
        let b = shapes::bbox(l).unwrap();
        let cuts = parts[0].out.moves.iter().filter(|m| m.cut && m.op == 0);
        cuts.map(|m| m.to)
            .any(|p| p[0] > b[0] && p[0] < b[2] && p[1] > b[1] && p[1] < b[3])
    };
    own.by_ref().filter(|l| !inside(l)).count()
}

/// The shapes that neither tool of a pocket fits in are named with their number, whatever the Corners tool cuts of the others.
#[test]
fn the_shapes_that_the_corners_tool_leaves_out_are_counted() {
    for (widths, wide, left) in [
        (&[4., 1.5][..], 0., 1),
        (&[4., 5., 1.5, 1.], 0., 2),
        (&[4., 5.], 0., 0),
        (&[4., 1.5], 40., 1),
        (&[2., 1.5], 0., 2),
        (&[2., 1.5], 40., 2),
    ] {
        let mut d = job_of(&[(OpKind::Pocket, 3.)]);
        d.ops[0].p.rest = Some(mill(&d, 3.));
        let mut shapes: Vec<_> = (widths.iter().enumerate())
            .map(|(i, w)| slot(20. + 20. * i as f64, *w, 0))
            .collect();
        if wide > 0. {
            shapes.push(square(20., wide, 0));
        }
        let n = shapes.len();
        let d = and_a_cut(with(d, shapes));
        assert_eq!(uncut(&d), left, "{widths:?}");
        let got = run_parts(&d, &made(&d), run);
        let small: Vec<_> = (got.iter().map(|(_, f)| f))
            .filter(|f| f.kind == Kind::TooSmall)
            .collect();
        let idle: Vec<_> = got
            .iter()
            .filter(|(_, f)| f.kind == Kind::NoToolpath)
            .collect();
        if left == n {
            assert_eq!((small.len(), idle.len()), (0, 1), "{got:#?}");
            assert!(idle[0].1.msg.contains("fits in none of the 2 shapes"));
            continue;
        }
        assert!(idle.is_empty());
        let count: usize = small.iter().map(|f| f.count).sum();
        assert_eq!((small.len(), count), (left.min(1), left), "{got:#?}");
        let only = said(
            &got,
            "so only the Corners tool, the 3 mm flat end mill, cuts here.",
        );
        assert_eq!(only.len(), usize::from(wide == 0.), "{got:#?}");
        // it is the tool that ran which has to be smaller
        if let (Some(f), true) = (small.first(), widths[0] > 3.) {
            assert!(
                f.msg.contains(&format!(" leaves out {left} shape")),
                "{}",
                f.msg
            );
            assert!(
                f.msg.contains("the 3.00 mm the 3 mm flat end mill cuts"),
                "{}",
                f.msg
            );
            let role = ToolRole::Second;
            assert_eq!(f.leads_to(), Remedy::Tool { op: Some(0), role });
        }
    }
}

/// A tool that fits in no shape: the figure is of the narrowest, so that the tool it names cuts them all.
#[test]
fn the_tool_that_is_advised_cuts_every_shape() {
    let one = and_a_cut(with(
        job_of(&[(OpKind::Pocket, 3.)]),
        vec![slot(20., 4.5, 0)],
    ));
    let [only] = &all(&one)[..] else {
        panic!("{:?}", all(&one))
    };
    assert!(
        only.contains("does not fit: the shape is at most 4.5 mm wide. Use your 4 mm"),
        "{only}"
    );
    // a ring 2.5 mm wide, wider in its corners, and another one inside it
    let ring =
        |x: f64, a: f64| shapes::new_rect([x + a, 100. + a], [x + 60. - a, 160. - a], 0., op(0));
    let two = vec![
        slot(20., 4.5, 0),
        ring(100., 0.),
        ring(100., 2.5),
        ring(100., 20.),
        slot(60., 5.5, 0),
        ring(100., 24.),
    ];
    let mut d = and_a_cut(with(job_of(&[(OpKind::Pocket, 3.)]), two));
    let msg = all(&d);
    assert_eq!(msg.len(), 1, "{msg:?}");
    assert!(
        msg[0].contains(
            "fits in none of the 4 shapes: the narrowest is at most 2.93 mm wide. Use your 2 mm"
        ),
        "{msg:?}"
    );
    d.ops[0].p.tool = mill(&d, 2.);
    assert_eq!(all(&d), [""; 0]);
}

/// What an operation leaves out for one reason does not hide what it leaves out for another.
#[test]
fn every_reason_has_its_line() {
    // open and too narrow
    let d = with(
        job_of(&[(OpKind::Pocket, 3.)]),
        vec![slot(20., 4., 0), line_at(60., 0)],
    );
    let got = all(&and_a_cut(d));
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got.iter().any(|t| t.contains("does not fit")));
    assert!(got.iter().any(|t| t.contains("1 open shape is left out")));
    // two outlines that cancel each other, and an open one
    let mut twice = slot(60., 20., 0);
    let mid = [80_000, 45_000];
    twice.pts.splice(4..4, mid);
    let d = with(
        job_of(&[(OpKind::Pocket, 3.)]),
        vec![slot(60., 20., 0), twice, line_at(20., 0)],
    );
    let got = all(&and_a_cut(d));
    assert!(
        got.iter()
            .any(|t| t.contains("its closed shapes enclose no area")),
        "{got:?}"
    );
    assert!(
        got.iter().any(|t| t.contains("1 open shape is left out")),
        "{got:?}"
    );
    assert!(
        !got.iter().any(|t| t.contains("needs closed shapes")),
        "{got:?}"
    );
    // a Bore on what is no circle, on a hole as wide as the tool and on a line
    let round = shapes::new_circle([30., 30.], 3., op(0));
    let d = with(
        job_of(&[(OpKind::Bore, 3.)]),
        vec![square(20., 20., 0), round, line_at(60., 0)],
    );
    let got = all(&and_a_cut(d));
    assert_eq!(got.len(), 3, "{got:?}");
}

/// Outlines that cancel each other are the reason in every kind that cuts between them, and only the reason: what an operation refuses
/// is refused with them as well.
#[test]
fn outlines_that_cancel_each_other_are_only_a_reason() {
    use OpKind::{Chamfer, Inlay, Inside, Outside, Pocket, VCarve};
    let twice = |wide: f64| {
        let mut l = slot(60., wide, 0);
        l.pts.splice(4..4, [80_000, 45_000]);
        l
    };
    for kind in [Pocket, Inside, Outside, VCarve, Chamfer, Inlay] {
        let mut d = job_of(&[(kind, 1.)]);
        let cone = d.tools.iter().find(|t| t.shape == "vbit").unwrap();
        let (cone, flat) = (cone.id.clone(), mill(&d, 3.));
        let p = &mut d.ops[0].p;
        (p.tabs, p.tab_h) = (true, Some(20.));
        if matches!(kind, VCarve | Chamfer | Inlay) {
            p.tool = cone;
        }
        if kind == Inlay {
            p.tool2 = Some(flat);
        }
        let mut d = and_a_cut(with(d, vec![slot(60., 20., 0), twice(20.)]));
        let got = all(&d);
        let why = "Operation 1: nothing is cut, because its closed shapes enclose no area.";
        assert_eq!(got.iter().filter(|t| t.starts_with(why)).count(), 1);
        // what else there is to say is where the two lie
        let other = |t: &&String| !t.starts_with(why) && !t.contains("almost on top of another");
        assert_eq!(got.iter().find(other), None, "{kind:?}");
        d.ops[0].p.pass_depth = Some(1e-6);
        assert!(crate::generate(&d, Units::Metric).is_err(), "{kind:?}");
    }
}

/// A Drill with nothing but open shapes says so, once; with a hole among them it says what it leaves out.
#[test]
fn a_drill_of_open_shapes_has_one_line_with_the_right_reason() {
    for (hole, lines) in [(false, 1), (false, 2), (true, 2)] {
        let mut shapes: Vec<_> = (0..lines)
            .map(|i| line_at(20. + 10. * i as f64, 0))
            .collect();
        if hole {
            shapes.push(shapes::new_point([90., 90.], op(0)));
        }
        let d = and_a_cut(with(job_of(&[(OpKind::Drill, 3.)]), shapes));
        let got = run_parts(&d, &made(&d), run);
        let [(_, f)] = &got[..] else {
            panic!("{got:#?}")
        };
        assert!(
            f.msg.contains(&format!(": {lines} open shape")),
            "{}",
            f.msg
        );
        assert_eq!(f.kind, if hole { Kind::NotCut } else { Kind::NoToolpath });
    }
}

/// Points are left out only where no Drill has them: of two, the one that is drilled is not counted. The files of a split program, of
/// which one alone has the Drill, say nothing new.
#[test]
fn points_that_another_operation_drills_are_not_left_out() {
    let mut own = shapes::new_point([90., 90.], op(0));
    let mut both = shapes::new_point([110., 90.], op(0));
    both.ops.extend(op(1));
    let job = || job_of(&[(OpKind::Pocket, 3.), (OpKind::Drill, 3.)]);
    let d = with(job(), vec![square(20., 40., 0), both.clone()]);
    assert_eq!(all(&d), [""; 0]);
    let known = made(&d).swap_remove(0).out.notes;
    let files = crate::split::generate_files(&d, Units::Metric, crate::split::Split::PerOperation);
    let files: Vec<_> = files
        .unwrap()
        .into_iter()
        .map(|f| (f.suffix, f.out))
        .collect();
    assert_eq!(files.len(), 2);
    let files: Vec<_> = files.iter().map(|(n, o)| (n.clone(), o)).collect();
    assert_eq!(of_files(&files, &known), [""; 0]);
    let d = with(job(), vec![square(20., 40., 0), both, own.clone()]);
    let got = all(&d);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].contains("1 drill point is left out"));
    // points and lines are both why nothing is cut, and the tool is not
    let shapes = vec![shapes::new_point([90., 90.], op(0)), line_at(20., 0)];
    let got = all(&and_a_cut(with(job_of(&[(OpKind::Pocket, 3.)]), shapes)));
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got.iter().all(|t| t.contains(" left out")), "{got:?}");
    // nothing but points: one line says why nothing is cut
    own.ops.truncate(1);
    let d = with(
        job_of(&[(OpKind::Pocket, 3.)]),
        vec![square(20., 40., 0), own],
    );
    let mut d = d;
    d.ops.push(d.ops[0].clone());
    d.ops[1].id = op(1).unwrap();
    d.loops[1].ops = op(1).into_iter().collect();
    let got = all(&d);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with("Operation 2: 1 drill point is left out"));
}

/// The same for a plug on a piece of its own, whose program has only the plug.
#[test]
fn a_point_of_a_plug_on_its_own_piece_is_not_left_out_when_it_is_drilled() {
    let mut d = with(job_of(&[(OpKind::Drill, 3.)]), vec![square(20., 40., 0)]);
    let shape = d.loops[0].id;
    shapes::add_inlay(&mut d, &[shape].into_iter().collect());
    let [.., pocket, plug] = &d.ops[..] else {
        panic!("no inlay")
    };
    let (pocket, plug) = (pocket.id, plug.id);
    let piece = pieces::default_piece(&d.stock);
    shapes::put_plug_on_piece(&mut d, pocket, plug, Some(piece));
    let mut point = shapes::new_point([150., 90.], op(0));
    point.ops.push(plug);
    let mut d = with(d, vec![point]);
    let points = |d: &ProjectData| {
        let parts = made(d);
        assert_eq!(parts.len(), 2);
        let said = warnings(d, &parts);
        said.iter()
            .filter(|w| w.1.msg.contains("drill point"))
            .count()
    };
    assert_eq!(points(&d), 0);
    d.loops.last_mut().unwrap().ops.remove(0);
    assert_eq!(points(&d), 1);
}

/// The parts an operation cuts loose are named with their number, and why nothing holds them is true of its tabs.
#[test]
fn why_nothing_holds_the_parts_is_said_of_the_tabs_there_are() {
    let through = T + 0.2;
    let two = || vec![square(20., 40., 0), square(100., 40., 0)];
    let of = |d: &ProjectData| -> Vec<Finding> {
        let got = run_parts(d, &made(d), run).into_iter().map(|(_, f)| f);
        got.filter(|f| matches!(f.kind, Kind::CutLoose | Kind::TabsLeftOut))
            .collect()
    };
    for (kind, n) in [
        (OpKind::Outside, 2),
        (OpKind::Inside, 2),
        (OpKind::Online, 2),
    ] {
        let d = with(job_of(&[(kind, through)]), two());
        let what_to_do =
            |set: &dyn Fn(&mut crate::model::OpParams), words: &str, leads: Option<Setting>| {
                let mut d = d.clone();
                set(&mut d.ops[0].p);
                let got = of(&d);
                let [f] = &got[..] else {
                    panic!("{kind:?}: {got:#?}")
                };
                assert!(
                    f.msg.contains(&format!(" {n} p")) && f.msg.contains(" one near "),
                    "{}",
                    f.msg
                );
                assert!(f.msg.ends_with(words), "{}", f.msg);
                assert_eq!((f.kind, f.count), (Kind::CutLoose, n));
                assert_eq!(f.leads_to().setting(&d.ops[0].p), leads);
            };
        let off = if kind == OpKind::Inside {
            "or cut a Pocket instead."
        } else {
            "to leave a thin skin."
        };
        what_to_do(&|_| (), off, Some(Setting::Tabs));
        what_to_do(
            &|p| (p.tabs, p.tab_h) = (true, Some(T + 1.)),
            "make them lower.",
            Some(Setting::TabHeight),
        );
        what_to_do(
            &|p| (p.tabs, p.tab_h) = (true, Some(0.)),
            "make them larger.",
            Some(Setting::TabHeight),
        );
        what_to_do(
            &|p| (p.tabs, p.tab_pts) = (true, Some(vec![])),
            "Place a tab on each of them.",
            Some(Setting::TabLayout),
        );
        // a tab on one of them holds that one
        let mut d = d.clone();
        let on = shapes::tab_anchor(&d.loops, d.loops[0].id, [20., 120.]).unwrap();
        (d.ops[0].p.tabs, d.ops[0].p.tab_pts) = (true, Some(vec![on]));
        let got = of(&d);
        let [f] = &got[..] else {
            panic!("{kind:?}: {got:#?}")
        };
        assert!(
            f.msg.contains("near 120.0, 120.0 mm") && f.msg.ends_with("Place a tab on it."),
            "{}",
            f.msg
        );
        // and tabs of their own hold both
        (d.ops[0].p.tab_pts, d.ops[0].p.tab_h) = (None, Some(3.));
        assert!(of(&d).is_empty(), "{kind:?}");
    }
}

/// Tabs that are left out are a warning only where something comes loose without them: not on open lines, and not for the chip in a hole
/// hardly wider than the tool. A larger hole beside it does count.
#[test]
fn tabs_that_nothing_needs_are_no_warning() {
    let round = |x: f64, r: f64| shapes::new_circle([x, 40.], r, op(0));
    for (kind, shapes, warned) in [
        (OpKind::Online, vec![line_at(20., 0), line_at(40., 0)], 0),
        (OpKind::Online, vec![line_at(20., 0), round(100., 20.)], 1),
        (OpKind::Inside, vec![round(20., 3.5), round(60., 3.6)], 0),
        (OpKind::Inside, vec![round(20., 3.5), round(100., 20.)], 1),
        (OpKind::Outside, vec![round(20., 3.5), round(100., 20.)], 1),
    ] {
        for h in [0., T + 1.] {
            let mut d = with(job_of(&[(kind, T + 0.2)]), shapes.clone());
            (d.ops[0].p.tabs, d.ops[0].p.tab_h) = (true, Some(h));
            let parts = made(&d);
            let got = all(&d);
            assert_eq!(got.len(), warned, "{kind:?} {h}: {got:?}");
            let notes = &parts[0].out.notes;
            let warns = notes
                .iter()
                .filter(|n| n.code == NoteCode::TabsSkipped && warns(n));
            // also what stands when the checks cannot run
            assert_eq!(warns.count(), warned, "{kind:?} {h}: {notes:?}");
        }
    }
}

/// What the tool lifts for is what the advice is about, and following it ends the warning.
#[test]
fn the_advice_about_the_travel_brings_the_tool_within_it() {
    let words = |safe: f64, park: Option<f64>, air: &[usize], t: f64| {
        let mut d = job_of(&[(OpKind::Pocket, 3.), (OpKind::Pocket, 3.)]);
        d = with(d, vec![square(20., 40., 0), square(100., 40., 1)]);
        (d.stock.t, d.job.safe) = (t, safe);
        let m = d.machine.as_mut().unwrap();
        (m.z, m.park) = (60., park);
        air.iter().for_each(|k| d.ops[*k].p.air = true);
        let got = run_parts(&d, &made(&d), run);
        let of = got.into_iter().find(|(_, f)| f.kind == Kind::ZTravel);
        of.map_or(String::new(), |(_, f)| {
            f.msg.split(" mm). ").nth(1).unwrap().to_string()
        })
    };
    assert_eq!(words(5., None, &[], T), "");
    assert_eq!(words(50., None, &[], T), "Lower the safe height.");
    assert_eq!(words(5., Some(50.), &[], T), "Lower the parking height.");
    assert_eq!(
        words(50., Some(50.), &[], T),
        "Lower the safe height and the parking height."
    );
    assert_eq!(
        words(5., None, &[1], 48.),
        "Turn off the air cut of operation 2."
    );
    assert_eq!(
        words(5., None, &[0, 1], 48.),
        "Turn off the air cut of operations 1 and 2."
    );
    assert_eq!(
        words(5., Some(20.), &[0], 48.),
        "Lower the parking height. Turn off the air cut of operation 1."
    );
    // too high both with the safe height and without it
    assert_eq!(
        words(9., None, &[0], 52.),
        "Lower the safe height. Turn off the air cut of operation 1."
    );
    assert_eq!(words(50., None, &[0], T), "Lower the safe height.");
    assert_eq!(words(5., None, &[0], 60.), "Use a thinner stock.");
}

/// One operation in the way of several clamps, and several operations: the advice is about all of the clamps.
#[test]
fn several_clamps_are_moved_not_one() {
    let mut d = job_of(&[(OpKind::Pocket, 3.), (OpKind::Pocket, 3.)]);
    d = with(d, vec![square(20., 40., 0), square(100., 40., 1)]);
    let clamp = |x: f64| Clamp {
        x,
        y: 100.,
        w: 10.,
        h: 10.,
        height: 20.,
    };
    d.clamps = vec![clamp(20.)];
    let of = |d: &ProjectData| -> Vec<Finding> {
        let got = run_parts(d, &made(d), run).into_iter().map(|(_, f)| f);
        got.filter(|f| f.kind == Kind::Clamp).collect()
    };
    let one = of(&d);
    assert!(
        one[0]
            .msg
            .ends_with(" runs into clamp 1. Move the clamp or the shapes."),
        "{}",
        one[0].msg
    );
    d.clamps.push(clamp(50.));
    let two = of(&d);
    assert!(
        two[0]
            .msg
            .ends_with(" runs into clamps 1 and 2. Move the clamps or the shapes."),
        "{}",
        two[0].msg
    );
    let both: Vec<&Finding> = [&two[0], &two[0]].to_vec();
    assert!(line(&both).ends_with(" run into clamps 1 and 2. Move the clamps or the shapes."));
}

/// A clamp in the way of the return to the work zero is a line of its own: of no operation, and with what helps there.
#[test]
fn a_clamp_in_the_way_of_the_return_is_told_apart() {
    let mut d = job_of(&[(OpKind::Pocket, 3.), (OpKind::Pocket, 3.)]);
    d = with(d, vec![square(20., 40., 0), square(200., 40., 1)]);
    let clamp = |x: f64, y: f64| Clamp {
        x,
        y,
        w: 6.,
        h: 6.,
        height: 20.,
    };
    let hits = |d: &ProjectData| -> Vec<Finding> {
        let got = run_parts(d, &made(d), run).into_iter().map(|(_, f)| f);
        got.filter(|f| f.kind == Kind::Clamp).collect()
    };
    // beside both pockets and clear of the way from the one to the other
    d.clamps = vec![clamp(100., 50.)];
    let one = hits(&d);
    assert_eq!(one.len(), 1, "{one:#?}");
    assert_eq!((one[0].mv, one[0].op), (None, Some(1)));
    let home = " on its way back to the work zero at the end. Move the clamp";
    let advice = ", or raise the parking height.";
    assert_eq!(
        one[0].msg,
        format!("The tool runs into clamp 1{home}{advice}")
    );
    d.clamps.push(clamp(60., 30.));
    let two = hits(&d);
    assert_eq!(
        two[0].msg,
        format!("The tool runs into clamps 1 and 2{home}s{advice}")
    );
    // an operation that hits the same clamps is not joined with it
    let mut first = clamped(Kind::Clamp, 0, &[0, 1]);
    first.mv = Some(3);
    let rows = [(0, &first), (0, &two[0])];
    assert_eq!(lines(&rows), [vec![0], vec![1]]);
    d.machine.as_mut().unwrap().park = Some(21.);
    assert!(hits(&d).is_empty());
}

/// The post's own parking height counts for the Z travel, and is what the advice is about. A program without one parks at its last
/// lift, which has a cause of its own.
#[test]
fn the_advice_about_the_travel_knows_the_posts_parking_height() {
    let file = include_str!("../../../../tests/data/tx35_two_tools.project.json");
    let mut d = crate::load_project(file).unwrap().data;
    d.ops.truncate(1);
    d.loops.truncate(1);
    d.stock.zm = "top".into();
    d.machine.as_mut().unwrap().z = 35.;
    let travel = |d: &ProjectData| -> Option<String> {
        let of = run_parts(d, &made(d), run).into_iter();
        of.map(|(_, f)| f)
            .find(|f| f.kind == Kind::ZTravel)
            .map(|f| f.msg)
    };
    let said = travel(&d).unwrap();
    assert!(said.ends_with(" mm). Lower the parking height."), "{said}");
    d.machine = Some(Machine::default());
    d.ops[0].p.air = true;
    let (t, safe) = (d.stock.t, d.job.safe);
    d.machine.as_mut().unwrap().z = t + safe + 0.1;
    let said = travel(&d).unwrap();
    assert!(
        said.ends_with(" mm). Turn off the air cut of operation 1."),
        "{said}"
    );
}

/// Each tool of an operation is held against its own cutting length and stick-out, and the sentence names it.
#[test]
fn a_finding_about_a_tool_names_the_tool_it_is_about() {
    let mut d = job_of(&[(OpKind::Pocket, 9.)]);
    let (wide, narrow) = (mill(&d, 6.), mill(&d, 3.));
    d.ops[0].p.rest = Some(narrow.clone());
    d = with(d, vec![square(20., 40., 0), square(100., 40., 0)]);
    let m = d.machine.as_mut().unwrap();
    (m.holder_on, m.holder) = (true, Some(30.));
    let set = |d: &mut ProjectData, id: &str, flute: f64, stick: f64| {
        let t = d.tools.iter_mut().find(|t| t.id == id).unwrap();
        (t.flute, t.stick) = (flute, stick);
    };
    let of = |d: &ProjectData, kind| -> Vec<String> {
        let got = run_parts(d, &made(d), run).into_iter();
        got.filter(|(_, f)| f.kind == kind)
            .map(|(_, f)| f.msg)
            .collect()
    };
    for (short, others) in [(&[&wide][..], 1), (&[&narrow], 1), (&[&wide, &narrow], 2)] {
        set(&mut d, &wide, 20., 40.);
        set(&mut d, &narrow, 20., 40.);
        short.iter().for_each(|id| set(&mut d, id, 5., 6.));
        for kind in [Kind::TooDeep, Kind::HolderStock] {
            let got = of(&d, kind);
            assert_eq!(got.len(), others, "{kind:?}: {got:?}");
            for id in short {
                let name = &d.tools.iter().find(|t| t.id == **id).unwrap().name;
                assert!(
                    got.iter().any(|m| m.contains(&format!("the {name}"))),
                    "{got:?}"
                );
            }
        }
    }
}

/// The advice about a tool that the machine's spindle does not suit ends the warning: a lower feed alone would not.
#[test]
fn the_advice_about_the_machines_limits_ends_the_warning() {
    let mut d = with(
        job_of(&[(OpKind::Pocket, 3.), (OpKind::Pocket, 3.)]),
        vec![square(20., 40., 0), square(100., 40., 1)],
    );
    d.ops[1].p.tool = mill(&d, 3.);
    let ids = [mill(&d, 6.), mill(&d, 3.)];
    let set = |d: &mut ProjectData, rpm: f64, feed: f64| {
        for t in d.tools.iter_mut().filter(|t| ids.contains(&t.id)) {
            (t.rpm, t.feed) = (rpm, feed);
        }
    };
    for (rpm, least, most, words) in [
        (
            10000.,
            None,
            Some(8000.),
            "Each tooth now cuts more: set the spindle to 8000 rpm, with a feed to match.",
        ),
        (
            10000.,
            Some(12000.),
            None,
            "If the tool may turn that fast, set the spindle to 12000 rpm.",
        ),
    ] {
        let m = d.machine.as_mut().unwrap();
        (m.rpm_min, m.rpm_max) = (least, most);
        set(&mut d, rpm, 1000.);
        let got = all(&d);
        assert_eq!(got.len(), 2, "each tool: {got:?}");
        assert!(got.iter().all(|t| t.ends_with(words)), "{got:?}");
        set(&mut d, least.or(most).unwrap(), 1000.);
        assert_eq!(all(&d), [""; 0]);
    }
}
