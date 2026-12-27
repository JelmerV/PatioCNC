//! The list says one problem once, and two problems beside each other both.
use super::several::*;
use super::*;
use crate::flute::{Flute, Profile};
use crate::model::{Clamp, LoopData, TabPt};

const THROUGH: f64 = T + 0.2;

fn found_in(d: &ProjectData) -> Vec<Finding> {
    let all = warnings(d, &made(d)).into_iter();
    all.map(|(_, f)| f).collect()
}

/// What is said of the parts that come loose and of the tabs that should hold them.
fn holding(d: &ProjectData) -> Vec<Finding> {
    let mut all = found_in(d);
    all.retain(|f| matches!(f.kind, Kind::CutLoose | Kind::TabCut | Kind::TabsLeftOut));
    all
}

fn kinds(found: &[Finding]) -> Vec<(Kind, Option<usize>)> {
    found.iter().map(|f| (f.kind, f.op)).collect()
}

/// A tab on the outline of shape `i`, near `at`.
fn tab(d: &ProjectData, i: usize, at: [f64; 2]) -> TabPt {
    shapes::tab_anchor(&d.loops, d.loops[i].id, at).unwrap()
}

/// Turns on the tabs of operation `k`, `h` high and `w` wide, at these places on the shapes.
fn hold(d: &mut ProjectData, k: usize, [h, w]: [f64; 2], on: Option<&[(usize, [f64; 2])]>) {
    let pts = on.map(|on| on.iter().map(|(i, at)| tab(d, *i, *at)).collect());
    let p = &mut d.ops[k].p;
    (p.tabs, p.tab_h, p.tab_w, p.tab_pts) = (true, Some(h), Some(w), pts);
}

/// An open shape beside a point that a Drill drills: the drawing says that it is left out, and the program does not say it again.
#[test]
fn an_open_shape_that_is_all_there_is_to_cut_is_told_once() {
    let mut d = job_of(&[(OpKind::Pocket, 3.), (OpKind::Drill, 3.)]);
    let mut point = shapes::new_point([200., 60.], None);
    point.ops = [op(0).unwrap(), op(1).unwrap()].into_iter().collect();
    d = with(d, vec![point, line_at(20., 0)]);
    let got = all(&d);
    let open: Vec<_> = got.iter().filter(|m| m.contains("open shape")).collect();
    assert_eq!(open.len(), 1, "{got:#?}");
}

/// The same words are one line, which keeps the place and the more serious kind. Of two places, two programs, two operations or other
/// clamps they are two.
#[test]
fn the_same_words_of_one_operation_come_once() {
    let at = |kind, mv: Option<usize>| {
        let mut f = finding(kind, Some(0), "it".into());
        (f.mv, f.at) = (mv, [mv.map_or(0., |i| i as f64); 3]);
        f
    };
    let once = |list: Vec<(usize, Finding)>, drawing: &[Finding]| {
        let mut found = list;
        once_each(&mut found, drawing);
        found
    };
    let (bare, first, second) = (
        at(Kind::NotCut, None),
        at(Kind::CutLoose, Some(3)),
        at(Kind::NotCut, Some(4)),
    );
    for pair in [[&bare, &first], [&first, &bare]] {
        let got = once(pair.map(|f| (0, f.clone())).to_vec(), &[]);
        let [(0, f)] = &got[..] else {
            panic!("{got:#?}")
        };
        assert_eq!((f.kind, f.mv), (Kind::CutLoose, Some(3)));
    }
    let both = |a: &Finding, b: &Finding, part: usize| {
        once(vec![(0, a.clone()), (part, b.clone())], &[]).len()
    };
    assert_eq!(both(&first, &second, 0), 2);
    assert_eq!(both(&first, &first, 1), 2);
    let mut other = first.clone();
    other.op = Some(1);
    assert_eq!(both(&first, &other, 0), 2);
    other = first.clone();
    other.clamps = vec![2];
    assert_eq!(both(&first, &other, 0), 2);
    // the drawing's own finding is in the list already, unless it is only information
    let drawn = |kind| [finding(kind, Some(0), "it".into())];
    assert_eq!(
        once(vec![(0, bare.clone())], &drawn(Kind::OpenContour)).len(),
        0
    );
    assert_eq!(once(vec![(0, bare)], &drawn(Kind::EmptyOperation)).len(), 1);
    assert_eq!(once(vec![(0, first)], &drawn(Kind::OpenContour)).len(), 1);
}

/// Tabs that the generator leaves out are not cut through, and the part they were on is told once: also when one stands on a corner.
#[test]
fn tabs_that_are_left_out_are_only_the_reason_that_the_part_is_loose() {
    let d = with(
        job_of(&[(OpKind::Outside, THROUGH)]),
        vec![square(20., 50., 0)],
    );
    for size in [[0., 5.], [2., 0.], [THROUGH, 5.], [T + 1., 5.]] {
        for on in [
            None,
            Some(&[(0, [20., 100.])][..]),
            Some(&[(0, [45., 100.])]),
        ] {
            let mut d = d.clone();
            hold(&mut d, 0, size, on);
            let got = holding(&d);
            assert_eq!(
                kinds(&got),
                [(Kind::CutLoose, Some(0))],
                "{size:?} {on:?} {got:#?}"
            );
        }
    }
    // a tab that stands and that the next cut takes away is told
    let mut d = with(d, vec![square(15.5, 59., 1)]);
    d.ops.push(d.ops[0].clone());
    (d.ops[1].id, d.ops[1].p.kind) = (op(1).unwrap(), OpKind::Online);
    hold(&mut d, 0, [3., 5.], None);
    let got = holding(&d);
    assert!(kinds(&got).contains(&(Kind::TabCut, Some(0))), "{got:#?}");
}

/// Tabs that end below the stock: one line about all of them, also for the tab between two parts that no cut reaches. A part with no
/// tab at all has its own.
#[test]
fn tabs_below_the_stock_are_told_once() {
    let mut d = job_of(&[(OpKind::Outside, T + 0.5)]);
    d = with(
        d,
        vec![
            square(20., 30., 0),
            square(53., 30., 0),
            square(150., 30., 0),
        ],
    );
    let on = [(0, [50., 130.]), (1, [53., 100.]), (1, [83., 115.])];
    hold(&mut d, 0, [0.3, 8.], Some(&on));
    let got = holding(&d);
    assert_eq!(
        kinds(&got),
        [(Kind::CutLoose, Some(0)), (Kind::TabCut, Some(0))],
        "{got:#?}"
    );
    assert!(
        got[0].msg.contains(" a part loose near 165.0, 115.0 mm"),
        "{}",
        got[0].msg
    );
    assert!(got[1].msg.contains("are below the stock and hold nothing"));
}

/// Tabs that stand so little above the stock that they hold nothing, on a part with a hole in it: the part is told, of the operation that
/// cuts it out, whatever is said of what lies in the hole and whichever comes last.
#[test]
fn a_part_with_a_hole_in_it_is_told_of_the_cut_round_it() {
    for (outer, inner) in [(0, 1), (1, 0)] {
        for held in [false, true] {
            let mut kinds_of = [(OpKind::Inside, THROUGH); 2];
            kinds_of[outer].0 = OpKind::Outside;
            let hole = shapes::new_rect([75., 125.], [105., 155.], 0., op(inner));
            let mut d = with(job_of(&kinds_of), vec![square(50., 80., outer), hole]);
            hold(&mut d, outer, [0.25, 5.], None);
            if held {
                hold(&mut d, inner, [3., 5.], None);
            }
            let got = holding(&d);
            let of = |k: usize| got.iter().filter(|f| f.op == Some(k)).collect::<Vec<_>>();
            assert_eq!(of(outer).len(), 1, "{outer} {held}: {got:#?}");
            assert!(of(outer)[0].msg.contains("leaves nothing to hold the part"));
            assert_eq!(of(inner).len(), usize::from(!held), "{got:#?}");
        }
    }
}

/// A held plate with a hole in it, and what a second operation cuts out of it: the second one is named, whatever it is and however its
/// shapes are drawn, also when a third one passes along the part.
#[test]
fn a_loose_part_is_put_down_to_the_operation_that_frees_it() {
    let at = [100., 100.];
    let circles = |radii: &[f64], k: usize| -> Vec<LoopData> {
        let of = |r: &f64| shapes::new_circle(at, *r, op(k));
        radii.iter().map(of).collect()
    };
    let line = |a, b, k| shapes::new_poly(&[a, b], false, op(k)).unwrap();
    let corners = [[70., 70.], [130., 70.], [130., 130.], [70., 130.]];
    let lines: Vec<LoopData> = (0..4)
        .map(|i| line(corners[i], corners[(i + 1) % 4], 1))
        .collect();
    let mut passed = lines.clone();
    passed.push(line([130., 40.], [130., 160.], 2));
    let washer = || circles(&[50., 30.], 1);
    let frame = vec![shapes::new_rect(corners[0], corners[2], 0., op(1))];
    let mut wrong = vec![];
    for (case, kind, depth, tabs, cuts) in [
        ("nested", OpKind::Online, THROUGH, None, washer()),
        ("nested", OpKind::Inside, THROUGH, None, washer()),
        ("nested", OpKind::Outside, THROUGH, None, washer()),
        ("no height", OpKind::Online, THROUGH, Some(0.), washer()),
        (
            "below the stock",
            OpKind::Online,
            T + 1.,
            Some(0.5),
            washer(),
        ),
        ("open lines", OpKind::Online, THROUGH, None, lines),
        ("passed by", OpKind::Online, THROUGH, None, passed),
        ("strokes", OpKind::Flute, THROUGH, None, frame),
        (
            "a skin",
            OpKind::Pocket,
            T - 0.05,
            None,
            circles(&[40., 20.], 1),
        ),
    ] {
        let last = (OpKind::Online, THROUGH);
        let mut d = job_of(&[(OpKind::Outside, THROUGH), (kind, depth), last]);
        if cuts.iter().all(|l| !l.uses_operation(d.ops[2].id)) {
            d.ops.pop();
        }
        if kind == OpKind::Flute {
            let own = mill(&d, 6.);
            let mut ball = d.tools.iter().find(|t| t.id == own).unwrap().clone();
            (ball.id, ball.shape) = ("ball".into(), "ball".into());
            d.ops[1].p.tool = ball.id.clone();
            d.tools.push(ball);
            d.ops[1].p.flute = Some(Flute {
                profile: Profile::Constant,
                ..Flute::default()
            });
        }
        d = with(d, circles(&[80., 10.], 0));
        d = with(d, cuts);
        hold(&mut d, 0, [3., 5.], None);
        if let Some(h) = tabs {
            hold(&mut d, 1, [h, 5.], None);
        }
        let got = holding(&d);
        if got.is_empty() || got.iter().any(|f| f.op != Some(1)) {
            wrong.push(format!("{case}, {kind:?}: {:?}", kinds(&got)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Holding tabs that are left out are a warning only where a part comes loose: not in the air, and not when an earlier operation has
/// cleared the piece away, in whichever file. A later one has not.
#[test]
fn tabs_are_not_missed_where_nothing_is_left_to_hold() {
    let shape = |ops: &[usize]| {
        let mut l = square(30., 50., 0);
        l.ops = ops.iter().map(|k| op(*k).unwrap()).collect();
        l
    };
    let (pocket, inside) = ((OpKind::Pocket, THROUGH), (OpKind::Inside, THROUGH));
    let notes = |d: &ProjectData| -> Vec<Note> {
        let mut outs: Vec<Output> = made(d).into_iter().map(|p| p.out).collect();
        let by = crate::split::Split::PerOperation;
        let files = crate::split::generate_files(d, Units::Metric, by).unwrap();
        outs.extend(files.into_iter().map(|f| f.out));
        let notes = outs.into_iter().flat_map(|o| o.notes);
        notes.filter(|n| n.code == NoteCode::TabsSkipped).collect()
    };
    for (kinds_of, k, air, warned) in [
        (vec![pocket, inside], 1, false, false),
        (vec![inside, pocket], 0, false, true),
        (vec![inside], 0, false, true),
        (vec![inside], 0, true, false),
        (vec![(OpKind::Outside, THROUGH)], 0, true, false),
        (vec![(OpKind::Pocket, 3.), inside], 1, false, true),
    ] {
        let all: Vec<usize> = (0..kinds_of.len()).collect();
        let mut d = with(job_of(&kinds_of), vec![shape(&all)]);
        for h in [0., T + 1.] {
            hold(&mut d, k, [h, 5.], None);
            d.ops[k].p.air = air;
            let got = notes(&d);
            assert!(got.len() >= 2, "{kinds_of:?}: {got:#?}");
            for n in &got {
                assert_eq!(warns(n), warned, "{kinds_of:?} {h}: {}", n.text);
                let nothing = n.text.ends_with("nothing that needs them comes loose.");
                assert_eq!(nothing, !warned, "{}", n.text);
            }
            let said = holding(&d).len();
            assert_eq!(said, usize::from(warned), "{kinds_of:?} {h}");
        }
    }
}

/// A shape is as wide as what lies between its outline and those in it: a ring that no tool fits in is told, whichever tool runs.
#[test]
fn a_ring_that_is_too_narrow_for_the_tool_is_told() {
    let ring = |x: f64, wide: f64, k: usize| {
        let inner = shapes::new_rect(
            [x + wide, 100. + wide],
            [x + 60. - wide, 160. - wide],
            0.,
            op(k),
        );
        vec![square(x, 60., k), inner]
    };
    let narrow = |d: &ProjectData| -> Vec<Finding> {
        let mut all = found_in(d);
        all.retain(|f| f.kind == Kind::TooSmall);
        all
    };
    for kind in [OpKind::Pocket, OpKind::Inside] {
        for (wide, n) in [(4., 1), (2., 1), (8., 0)] {
            let mut d = with(job_of(&[(kind, 3.)]), ring(20., wide, 0));
            d = with(d, vec![square(150., 40., 0)]);
            let got = narrow(&d);
            assert_eq!(got.len(), n, "{kind:?} {wide}: {got:#?}");
            assert!(got
                .iter()
                .all(|f| f.count == 1 && f.msg.contains("the 6.00 mm")));
            // the same outline twice is one shape
            let twice = with(d.clone(), vec![square(150., 40., 0), square(20., 60., 0)]);
            assert_eq!(narrow(&twice).len(), n, "{kind:?} {wide}");
        }
    }
    // with a Corners tool: a ring that it fits in, one that it does not
    for (wide, n) in [(4., 0), (2., 1)] {
        let mut d = job_of(&[(OpKind::Pocket, 3.)]);
        d.ops[0].p.rest = Some(mill(&d, 3.));
        let slot = shapes::new_rect([150., 20.], [154., 70.], 0., op(0));
        let mut own: Vec<LoopData> = ring(20., wide, 0);
        own.push(slot);
        let got = narrow(&with(d, own));
        assert_eq!(got.len(), n, "{wide}: {got:#?}");
        assert!(got.iter().all(|f| f.msg.contains("the 3.00 mm")));
    }
}

/// The sentence of a list without titles names each clamp by its number, once.
#[test]
fn a_clamp_is_named_once() {
    let mut d = with(job_of(&[(OpKind::Pocket, 3.)]), vec![square(20., 40., 0)]);
    let clamp = |x: f64| Clamp {
        x,
        y: 100.,
        w: 10.,
        h: 10.,
        height: 20.,
    };
    d.clamps = vec![clamp(250.), clamp(20.)];
    let hits = |d: &ProjectData| -> Vec<String> {
        let all = all(d).into_iter();
        all.filter(|m| m.contains("(Pocket) runs into")).collect()
    };
    let name = "Operation 1 (Pocket) runs into";
    assert_eq!(
        hits(&d),
        [format!("{name} clamp 2. Move the clamp or the shapes.")]
    );
    d.clamps.push(clamp(50.));
    assert_eq!(
        hits(&d),
        [format!(
            "{name} clamps 2 and 3. Move the clamps or the shapes."
        )]
    );
}
