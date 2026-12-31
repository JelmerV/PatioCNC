//! CV3a: native shapes as a cut reads them, at the job accuracy, and the keys that follow.
use super::*;
use crate::curve::Contour as Curve0;
use crate::ids::OperationId;
use crate::model::LoopData;
use crate::toolpath::accuracy::Budget;
use crate::toolpath::cache::{op_keys, Cache, OpKey};
use crate::toolpath::{generate_cached, oppath::Cancel, oppath::GenError};

mod holes;

/// A slot: two lines and two half circles of radius 10, as a native shape (with `ce` spent on it).
fn slot(x: f64, ce: Option<f64>) -> LoopData {
    let c = Curve0::new([x, 0.0])
        .line([x + 40.0, 0.0])
        .arc([x + 40.0, 20.0], 1.0)
        .line([x, 20.0])
        .arc([x, 0.0], 1.0)
        .close()
        .unwrap();
    let mut l = crate::shapes::new_poly(&[[x, 0.0], [x + 1.0, 0.0], [x, 1.0]], true, None).unwrap();
    l.set_native(c, ce).unwrap();
    l
}

/// A blank project with one outside profile cutting `loops`, and a second one cutting a legacy square.
fn project(loops: Vec<LoopData>) -> ProjectData {
    let mut p = crate::shapes::blank_project().data;
    for id in [1, 2] {
        p.ops.push(crate::model::Operation {
            name: String::new(),
            id: OperationId::from_wire(id).unwrap(),
            p: crate::shapes::default_op_params(&p.tools[1].id.clone()),
        });
    }
    p.oid = 2;
    for mut l in loops {
        l.set_operation(OperationId::from_wire(1));
        p.loops.push(l);
    }
    let mut sq = crate::shapes::new_poly(
        &[[100.0, 0.0], [120.0, 0.0], [120.0, 20.0], [100.0, 20.0]],
        true,
        None,
    )
    .unwrap();
    sq.set_operation(OperationId::from_wire(2));
    p.loops.push(sq);
    crate::ids::normalize(&mut p);
    p
}

fn inputs(d: &ProjectData, b: Budget) -> Vec<OpInput<'_>> {
    let m = machine_of(d);
    resolve_all(
        d,
        OpEnv::of(d, &m),
        &PlanEnv::of(d, &m),
        Units::Metric,
        &Reading::at(b),
    )
}

fn keys(d: &ProjectData) -> Vec<OpKey> {
    op_keys(d, &machine_of(d), Units::Metric)
}

#[test]
fn at_the_default_accuracy_a_native_shape_is_read_as_its_derived_points() {
    let d = project(vec![slot(0.0, None)]);
    let ins = inputs(&d, Budget::default());
    let c = &ins[0].shapes[0];
    assert_eq!(c.pts(), &d.loops[0].pts[..]);
    let cv = c.curve().unwrap();
    assert_eq!((cv.tol, cv.ce), (0.005, 0.0));
    assert_eq!(cv.contour, d.loops[0].native().unwrap().contour());
    // a legacy shape has no curve, and its serialization is the five fields it always was
    let sq = &ins[1].shapes[0];
    assert!(sq.curve().is_none());
    let json = serde_json::to_value(sq).unwrap();
    let mut fields: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
    fields.sort();
    assert_eq!(fields, ["c", "cr", "pt", "pts", "start"]);
    let json = serde_json::to_value(c).unwrap();
    assert!(
        json.get("cv").is_some() && json["tol"] == 0.005 && json["ce"] == 0.0,
        "{json}"
    );
}

#[test]
fn another_accuracy_lowers_the_curve_again_within_its_share() {
    let d = {
        let mut d = project(vec![slot(0.0, None)]);
        d.job.acc = Some(0.08);
        d
    };
    let b = Budget::of(&d).unwrap();
    let ins = inputs(&d, b);
    let c = &ins[0].shapes[0];
    assert_eq!(c.curve().unwrap().tol, 0.02);
    // fewer points than at 0.005 mm, every one within 0.02 mm (and the µm rounding) of the slot
    assert!(
        c.pts().len() < d.loops[0].pts.len(),
        "{} {}",
        c.pts().len(),
        d.loops[0].pts.len()
    );
    for p in c.pts().chunks_exact(2) {
        let (x, y) = (p[0] as f64 / 1000.0, p[1] as f64 / 1000.0);
        let off = if x < 0.0 {
            (x.hypot(y - 10.0) - 10.0).abs()
        } else if x > 40.0 {
            ((x - 40.0).hypot(y - 10.0) - 10.0).abs()
        } else {
            y.abs().min((y - 20.0).abs())
        };
        assert!(off <= 0.02 + 0.0008, "({x}, {y}) is {off} off");
    }
    assert!(c.closed() && c.bbox().is_some());
    // the shape itself is not changed
    assert!(d.loops[0].is_native());
}

#[test]
fn a_handle_moved_with_its_ends_kept_changes_the_key_and_nothing_else_does() {
    let base = project(vec![slot(0.0, None)]);
    let k0 = keys(&base);
    // the same ends, one arc bulging further: the curve's key changes, the other operation's does not
    let mut moved = base.clone();
    let c = moved.loops[0].native().unwrap().contour().clone();
    let mut c2 = c.clone();
    if let crate::curve::Seg::Arc { bulge, .. } = &mut c2.segs[1] {
        *bulge = 1.2;
    }
    let ce = moved.loops[0].native().unwrap().error_bound();
    moved.loops[0].set_native(c2, ce).unwrap();
    let k1 = keys(&moved);
    assert_ne!(k0[0], k1[0]);
    assert_eq!(k0[1], k1[1]);
    // the bound spent on the source is read, so it is keyed
    let mut bound = base.clone();
    bound.loops[0].set_native(c.clone(), Some(0.001)).unwrap();
    assert_ne!(keys(&bound)[0], k0[0]);
    // a cubic whose handles move but whose lowering may not: the contour itself is in the key
    let cub = |h: f64| {
        let mut d = base.clone();
        let c = Curve0::new([0.0, 0.0])
            .cubic([10.0, h], [30.0, h], [40.0, 0.0])
            .line([20.0, -10.0])
            .line([0.0, 0.0])
            .close()
            .unwrap();
        d.loops[0].set_native(c, None).unwrap();
        d
    };
    assert_ne!(keys(&cub(10.0))[0], keys(&cub(10.000001))[0]);
    // an unrelated edit (the project's notes) changes no key
    let mut noted = base.clone();
    noted.notes = "clamp left".into();
    assert_eq!(keys(&noted), k0);
}

#[test]
fn the_job_accuracy_keys_curves_only() {
    let base = project(vec![slot(0.0, None)]);
    let mut finer = base.clone();
    finer.job.acc = Some(0.01);
    let (a, b) = (keys(&base), keys(&finer));
    assert_ne!(a[0], b[0], "the curve is read at another tolerance");
    assert_eq!(a[1], b[1], "a job without curves cuts as it always has");
    // setting the default explicitly is the default
    let mut same = base.clone();
    same.job.acc = Some(0.02);
    assert_eq!(keys(&same), a);
}

#[test]
fn a_legacy_project_saves_and_cuts_as_before() {
    let mut p = project(vec![]);
    p.loops.retain(|l| !l.is_native());
    let json = serde_json::to_string(&p.job).unwrap();
    assert!(!json.contains("acc"), "{json}");
    let a = generate_cached(&p, Units::Metric, &Cache::disabled(), &Cancel::never()).unwrap();
    // any accuracy: the same program
    p.job.acc = Some(0.1);
    let b = generate_cached(&p, Units::Metric, &Cache::disabled(), &Cancel::never()).unwrap();
    assert_eq!(a.lines, b.lines);
}

#[test]
fn cold_warm_and_uncached_generation_agree() {
    let mut d = project(vec![slot(0.0, None), slot(60.0, Some(0.001))]);
    d.job.acc = Some(0.04);
    let run = |c: &Cache| {
        generate_cached(&d, Units::Metric, c, &Cancel::never())
            .unwrap()
            .lines
    };
    let cache = Cache::new();
    let (cold, warm, none) = (run(&cache), run(&cache), run(&Cache::disabled()));
    assert_eq!(cold, warm);
    assert_eq!(cold, none);
    assert!(cache.stats().prepare_hits > 0);
}

#[test]
fn an_accuracy_out_of_range_is_refused() {
    let mut d = project(vec![slot(0.0, None)]);
    for v in [0.001, 0.5, f64::NAN] {
        d.job.acc = Some(v);
        match generate_cached(&d, Units::Metric, &Cache::disabled(), &Cancel::never()) {
            Err(GenError::Failed(n)) => {
                assert_eq!(n.code, crate::toolpath::note::NoteCode::JobAccuracy, "{v}")
            }
            other => panic!("{v}: {:?}", other.map(|o| o.lines.len())),
        }
    }
}

#[test]
fn a_source_known_less_well_than_its_share_is_warned_about() {
    use crate::toolpath::note::NoteCode;
    let warned = |d: &ProjectData| {
        let out = generate_cached(d, Units::Metric, &Cache::disabled(), &Cancel::never()).unwrap();
        out.notes
            .into_iter()
            .filter(|n| n.code == NoteCode::CurveAccuracy)
            .collect::<Vec<_>>()
    };
    let mut d = project(vec![slot(0.0, Some(0.008)), slot(60.0, Some(0.001))]);
    let w = warned(&d);
    assert_eq!(w.len(), 1);
    assert!(
        w[0].text
            .starts_with("⚠ 1 curved shape can be off by 0.008 mm")
            && w[0].text.contains("(0.005 mm)"),
        "{}",
        w[0].text
    );
    // a coarser job leaves the source 0.01 mm: no warning
    d.job.acc = Some(0.04);
    assert!(warned(&d).is_empty());
}

#[test]
fn a_curve_needing_too_many_points_at_the_accuracy_refuses_its_operation() {
    // a spiral of half circles of about 200 m: within the points a shape may derive at 0.005 mm, not at 0.00125 mm
    let mut c = Curve0::new([-200_000.0, 0.0]);
    let (mut x0, mut r) = (-200_000.0f64, 200_000.0f64);
    for i in 0..20 {
        let to = x0 + 2.0 * r * if i % 2 == 0 { 1.0 } else { -1.0 };
        c = c.arc([to, 0.0], if i % 2 == 0 { -1.0 } else { 1.0 });
        x0 = to;
        r -= 100.0;
    }
    let mut l = crate::shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0]], false, None).unwrap();
    l.set_native(c, None).unwrap();
    let mut d = project(vec![l]);
    d.job.acc = Some(0.005);
    let ins = inputs(&d, Budget::of(&d).unwrap());
    let e = ins[0].resolved().err().unwrap();
    let GenError::Failed(n) = e else { panic!() };
    assert_eq!(n.code, crate::toolpath::note::NoteCode::CurveAccuracy);
    assert!(n.text.contains("choose a coarser accuracy"), "{}", n.text);
    // the other operation is not affected
    assert!(ins[1].resolved().is_ok());
}

/// A slot of two lines and two half circles of radius `r`: at r = 200 it lowers to more than 256 points at any non-default
/// accuracy, so the lowering polls for cancellation (`Writer::push` polls every 256 points).
fn wide_slot(x: f64, r: f64) -> LoopData {
    let c = Curve0::new([x, 0.0])
        .line([x + 40.0, 0.0])
        .arc([x + 40.0, 2.0 * r], 1.0)
        .line([x, 2.0 * r])
        .arc([x, 0.0], 1.0)
        .close()
        .unwrap();
    let mut l = crate::shapes::new_poly(&[[x, 0.0], [x + 1.0, 0.0], [x, 1.0]], true, None).unwrap();
    l.set_native(c, None).unwrap();
    l
}

#[test]
fn the_reading_polls_for_cancellation_and_stops_at_any_poll() {
    let l = wide_slot(0.0, 200.0);
    let b = Budget::new(0.01).unwrap();
    let polls = std::cell::Cell::new(0usize);
    let read = Contour::read(&l, b, &|| {
        polls.set(polls.get() + 1);
        false
    })
    .unwrap();
    let n = polls.get();
    assert!(
        n >= 2 && read.pts().len() / 2 > 512,
        "{n} polls, {} points",
        read.pts().len() / 2
    );
    for k in 1..=n {
        let seen = std::cell::Cell::new(0usize);
        let r = Contour::read(&l, b, &|| {
            seen.set(seen.get() + 1);
            seen.get() >= k
        });
        assert!(matches!(r, Err(Diag::CurveTooFine)), "stopped at poll {k}");
        assert_eq!(seen.get(), k, "the reading stops at the poll that says so");
    }
}

#[test]
fn a_reading_cancelled_at_any_point_publishes_nothing_partial() {
    // cancelled after n checks, inside the lowering for some n (the wide slot polls there): either the whole program or
    // cancelled, and a later run on the same cache gives the whole program
    let mut d = project(vec![slot(0.0, None), wide_slot(60.0, 200.0)]);
    d.job.acc = Some(0.01);
    let full = generate_cached(&d, Units::Metric, &Cache::disabled(), &Cancel::never())
        .unwrap()
        .lines;
    let mut cancelled = 0;
    for n in 1..200 {
        let cache = Cache::new();
        match generate_cached(&d, Units::Metric, &cache, &Cancel::after_checks(n)) {
            Ok(o) => assert_eq!(o.lines, full, "{n}"),
            Err(GenError::Cancelled) => cancelled += 1,
            Err(GenError::Failed(e)) => panic!("{n}: {}", e.text),
        }
        let again = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
        assert_eq!(again.lines, full, "{n}");
    }
    assert!(cancelled > 0);
}

#[test]
fn the_key_holds_the_curve_itself() {
    let d = project(vec![slot(0.0, Some(0.001))]);
    let ins = inputs(&d, Budget::default());
    let json = serde_json::to_value(&ins[0].shapes[0]).unwrap();
    let wire = serde_json::to_value(crate::model::native::wire(
        d.loops[0].native().unwrap().contour(),
    ))
    .unwrap();
    assert_eq!(json["cv"], wire);
    assert_eq!(json["ce"], 0.001);
}

#[test]
fn a_part_keeps_its_curves_and_cuts_the_same_after_saving() {
    // a slot made into a Part, placed twice: both copies are read as curves, at the job accuracy
    let mut d = project(vec![slot(0.0, None)]);
    let sel: crate::selection::Selection = d
        .loops
        .iter()
        .filter(|l| l.is_native())
        .map(|l| l.id)
        .collect();
    let inst = crate::parts::make_part(&mut d, &sel, "slot").unwrap();
    assert!(d.parts[0].loops[0].is_native());
    crate::parts::duplicate_instance(&mut d, inst, 0.0, 70.0).unwrap();
    d.job.acc = Some(0.08);
    let x = crate::expand::cutting(&d);
    let ins = inputs(&x, Budget::of(&x).unwrap());
    let curves: Vec<_> = ins[0]
        .shapes
        .iter()
        .map(|c| c.curve().map(|c| c.tol))
        .collect();
    assert_eq!(curves, [Some(0.02), Some(0.02)]);
    // the copy 70 mm up has the same points, 70 mm up
    let (a, b) = (ins[0].shapes[0].pts(), ins[0].shapes[1].pts());
    assert_eq!(a.len(), b.len());
    assert!(a
        .chunks_exact(2)
        .zip(b.chunks_exact(2))
        .all(|(p, q)| (q[0] - p[0]).abs() <= 1 && (q[1] - p[1] - 70_000).abs() <= 1));
    // and the program is the same before and after saving and loading
    let gen = |d: &ProjectData| {
        generate_cached(d, Units::Metric, &Cache::disabled(), &Cancel::never())
            .unwrap()
            .lines
    };
    let mut file = crate::shapes::blank_project();
    file.data = d.clone();
    let back = crate::load_project(&crate::save_project(&file).unwrap()).unwrap();
    assert_eq!(gen(&d), gen(&back.data));
}

#[test]
fn a_part_with_a_start_point_and_a_tab_cuts_as_the_shape_did() {
    // the slot off the grid, with a start point and a manual tab: made into a Part, it cuts the same at any accuracy
    let mut d = project(vec![slot(3.3337, None)]);
    d.loops[0].start = crate::shapes::places::round(&d.loops[0], 0.37);
    let id = d.loops[0].id;
    let tab = crate::shapes::tab_anchor(&d.loops, id, [23.3337, 0.0]).unwrap();
    d.ops[0].p.tabs = true;
    d.ops[0].p.tab_pts = Some(vec![tab]);
    let gen = |d: &ProjectData| {
        generate_cached(d, Units::Metric, &Cache::disabled(), &Cancel::never())
            .unwrap()
            .lines
    };
    let sel: crate::selection::Selection = [id].into_iter().collect();
    for acc in [None, Some(0.08), Some(0.005)] {
        let mut shape = d.clone();
        shape.job.acc = acc;
        let mut part = shape.clone();
        crate::parts::make_part(&mut part, &sel, "slot").unwrap();
        assert_eq!(part.parts[0].tabs.len(), 1, "the tab went with the shape");
        let (a, b) = (gen(&shape), gen(&part));
        assert!(a.iter().any(|l| l.contains("Z")), "{a:?}");
        assert_eq!(a, b, "at {acc:?}");
        let mut no_tab = shape.clone();
        no_tab.ops[0].p.tabs = false;
        assert_ne!(gen(&no_tab), a, "the tab is cut");
    }
}
