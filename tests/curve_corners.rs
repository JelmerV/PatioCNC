//! Curves everywhere AC3b: Fillet, Chamfer and Dogbone on curve shapes, from outside the crate. What they make is cut as arcs; another
//! radius starts from the outline again; tabs and the start stay; a linked fillet is a curve wherever it is.
use patiocnc_core::commands::{self, modify, scripted, tools::commit};
use patiocnc_core::curve::{arc_geom, Contour, Seg};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::PropValue;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, places};
use patiocnc_core::tools::{corners, ShapeTool, ToolContext, ToolPlan};
use patiocnc_core::{generate, load_project, machines, save_project, Units};

type P = [f64; 2];

fn doc_of(c: Contour) -> (Document, ObjectId) {
    let mut f = shapes::blank_project();
    f.data.loops.clear();
    (f.data.stock.w, f.data.stock.h) = (600.0, 400.0);
    let mut l = LoopData::default();
    l.set_native(c, None).expect("valid");
    f.data.loops.push(l);
    let d = Document::new(f, String::new());
    let id = d.data().loops[0].id;
    (d, id)
}

fn path(p: &[P]) -> Contour {
    let c = p[1..].iter().fold(Contour::new(p[0]), |c, q| c.line(*q));
    c.line(p[0]).close().expect("closed")
}

fn plate() -> Contour {
    path(&[[10., 10.], [90., 10.], [90., 60.], [10., 60.]])
}

/// A side of every kind.
fn bowed() -> Contour {
    Contour::new([10.0, 10.0])
        .line([90.0, 10.0])
        .arc([90.0, 60.0], 0.2)
        .cubic([70.0, 75.0], [30.0, 50.0], [10.0, 60.0])
        .line([10.0, 10.0])
        .close()
        .expect("closed")
}

fn shape(d: &Document, id: ObjectId) -> &LoopData {
    let own = d.data().loops.iter().find(|l| l.id == id);
    own.expect("the shape")
}

fn contour(l: &LoopData) -> &Contour {
    l.native().expect("a curve").contour()
}

fn plan(d: &Document, corner: &'static str, size: f64) -> ToolPlan {
    let mut v = Values::defaults(corners::DESCRIPTOR.fields);
    let mut set = |k: &str, x: FieldValue| {
        v.set(k, x, &FieldContext::default()).expect("a value");
    };
    set(corners::CORNER, FieldValue::Choice(corner));
    set(corners::CUTTER, FieldValue::Choice(corners::FROM_SIZE));
    let key = match corner {
        corners::FILLET => corners::RADIUS,
        corners::CHAMFER => corners::DISTANCE,
        _ => corners::DIAMETER,
    };
    set(key, FieldValue::Length(size));
    (corners::CORNERS_TOOL.plan(&ToolContext::of(d), &v)).expect("plans")
}

fn run(d: &mut Document, id: ObjectId, corner: &'static str, size: f64) {
    d.set_selection([id].into());
    let p = plan(d, corner, size);
    commit(d, &p).expect("applies");
}

fn radii(c: &Contour) -> Vec<f64> {
    let arc = |(i, s): (usize, &Seg)| match *s {
        Seg::Arc { to, bulge } => Some(arc_geom(c.seg_from(i), to, bulge).radius),
        _ => None,
    };
    c.segs.iter().enumerate().filter_map(arc).collect()
}

/// A tab in the middle of every side and a start, in an operation of their own.
fn held(d: &mut Document, id: ObjectId, kind: OpKind) {
    commands::add_operation(d, &[id].into(), kind).expect("an operation");
    scripted::run(d, None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("the shape");
        let places: Vec<_> = (0..contour(l).segs.len())
            .map(|k| places::nearest(l, contour(l).eval(k, 0.4).expect("a point")).expect("near"))
            .collect();
        l.start = places.first().copied();
        let op = d.ops.last_mut().expect("the operation");
        op.p.tabs = true;
        op.p.tab_pts = Some(
            places
                .into_iter()
                .map(|place| TabPt { s: id, place })
                .collect(),
        );
    })
    .expect("tabs");
}

/// Where the start and the tabs are.
fn spots(d: &Document, id: ObjectId) -> Vec<P> {
    let l = shape(d, id);
    let tabs = d
        .data()
        .ops
        .iter()
        .flat_map(|o| o.p.tab_pts.iter().flatten());
    let of = l
        .start
        .into_iter()
        .chain(tabs.filter(|t| t.s == id).map(|t| t.place));
    of.map(|p| places::point_at(l, &p).expect("on it").0)
        .collect()
}

fn apart(a: &[P], b: &[P]) -> f64 {
    assert_eq!(a.len(), b.len());
    let far = |(p, q): (&P, &P)| (p[0] - q[0]).hypot(p[1] - q[1]);
    a.iter().zip(b).map(far).fold(0.0, f64::max)
}

#[test]
fn a_profile_on_the_line_writes_arcs() {
    for corner in [corners::FILLET, corners::DOGBONE] {
        let (mut d, id) = doc_of(plate());
        run(&mut d, id, corner, 6.0);
        commands::add_operation(&mut d, &[id].into(), OpKind::Inside).expect("an operation");
        let g = |d: &Document| {
            generate(d.data(), Units::Metric)
                .expect("generates")
                .gcode()
        };
        let arcs = |g: &str| {
            let words = g.split_whitespace();
            words
                .filter(|w| ["G2", "G3", "G02", "G03"].contains(w))
                .count()
        };
        scripted::run(&mut d, None, |d| {
            d.ops[0].p.kind = OpKind::Online;
            d.ops[0].p.tabs = false;
            machines::set_prop(
                d.machine.get_or_insert_with(Default::default),
                "arcs",
                PropValue::Bool(true),
            );
        })
        .expect("on the line");
        assert!(arcs(&g(&d)) >= 4, "{corner}: {}", g(&d));
    }
}

#[test]
fn another_radius_is_the_outline_rounded_anew() {
    for c in [plate(), bowed(), bowed().reversed().0] {
        let (mut d, id) = doc_of(c);
        run(&mut d, id, corners::FILLET, 3.0);
        // in steps, with a save between them
        for r in [9.0, 1.5, 14.0, 6.0] {
            run(&mut d, id, corners::FILLET, r);
            let text = save_project(d.file()).expect("saves");
            let back = load_project(&text).expect("opens");
            assert_eq!(back.data, *d.data());
            d = Document::new(back, String::new());
            assert_eq!(shapes::fillet_radius(shape(&d, id)), Some(r));
        }
        let (mut anew, other) = doc_of(shape(&d, id).fillet().expect("a fillet").source().clone());
        run(&mut anew, other, corners::FILLET, 6.0);
        let (a, b) = (contour(shape(&d, id)), contour(shape(&anew, other)));
        assert_eq!((a.start, &a.segs), (b.start, &b.segs));
    }
}

#[test]
fn tabs_and_the_start_come_back_with_the_radius() {
    for c in [plate(), bowed(), bowed().reversed().0] {
        let (mut d, id) = doc_of(c);
        held(&mut d, id, OpKind::Outside);
        let was = spots(&d, id);
        for r in [2.0, 11.0, 4.0, 2.0] {
            run(&mut d, id, corners::FILLET, r);
            assert!(apart(&spots(&d, id), &was) < 0.02, "{r}");
        }
        assert_eq!(d.take_follow_note(), None);
        for _ in 0..4 {
            d.undo(Scope::All).expect("undo");
        }
        assert!(apart(&spots(&d, id), &was) < 1e-9);
    }
}

/// The halves of a corner are the halves of its arc, whatever the radius goes through in between.
#[test]
fn a_tab_on_a_corner_goes_there_and_back() {
    let (mut d, id) = doc_of(plate());
    run(&mut d, id, corners::FILLET, 10.0);
    held(&mut d, id, OpKind::Outside);
    let was = spots(&d, id);
    assert_eq!(was.len(), 9);
    for r in [0.5, 24.0, 3.0, 10.0] {
        run(&mut d, id, corners::FILLET, r);
        assert_eq!(spots(&d, id).len(), 9, "{r}");
    }
    assert!(apart(&spots(&d, id), &was) < 0.01);
}

#[test]
fn a_dogbone_keeps_the_tabs_the_start_and_the_operations() {
    for c in [plate(), bowed(), bowed().reversed().0] {
        let (mut d, id) = doc_of(c);
        held(&mut d, id, OpKind::Inside);
        let (was, before) = (spots(&d, id), d.data().clone());
        run(&mut d, id, corners::DOGBONE, 6.0);
        assert_eq!(d.selection(), &[id].into());
        assert!(apart(&spots(&d, id), &was) < 0.02);
        assert_eq!(d.take_follow_note(), None);
        let round = radii(contour(shape(&d, id)));
        // (one corner of the bowed one is too blunt for a relief)
        assert!(round.iter().filter(|r| (*r - 3.03).abs() < 1e-9).count() >= 3);
        let back = load_project(&save_project(d.file()).expect("saves")).expect("opens");
        assert_eq!(back.data, *d.data());
        d.undo(Scope::All).expect("undo");
        assert_eq!(*d.data(), before);
        d.redo(Scope::All).expect("redo");
        assert_eq!(back.data, *d.data());
    }
}

/// A tab on a corner that a relief takes stays on the relief or beside it.
#[test]
fn a_tab_in_a_corner_goes_onto_its_relief() {
    let (mut d, id) = doc_of(plate());
    commands::add_operation(&mut d, &[id].into(), OpKind::Inside).expect("an operation");
    scripted::run(&mut d, None, |d| {
        let place = places::nearest(&d.loops[0], [11.0, 10.0]).expect("near");
        d.ops[0].p.tab_pts = Some(vec![TabPt { s: id, place }]);
    })
    .expect("a tab");
    run(&mut d, id, corners::DOGBONE, 6.0);
    let now = spots(&d, id);
    assert!(apart(&now, &[[11.0, 10.0]]) < 3.0, "{now:?}");
}

/// A linked fillet is the curve its source gives, also when both are turned (in groups: `features_in_groups`).
#[test]
fn a_linked_fillet_is_a_curve_wherever_it_is() {
    let (mut d, id) = doc_of(bowed());
    let f = Feature::Fillet {
        source: id,
        radius_mm: 4.0,
        corners: None,
    };
    let made = commands::linked::put(&mut d, None, f, None).expect("applies");
    made.value.expect("a linked fillet");
    let is_fillet = |loops: &[LoopData]| {
        let own = loops.iter().find(|l| l.id != id && l.grp.is_some());
        let round = radii(contour(own.expect("the result")));
        // (the arc of the source is one too)
        assert_eq!(round.len(), 5, "{round:?}");
        assert_eq!(round.iter().filter(|r| (*r - 4.0).abs() < 1e-7).count(), 4);
    };
    is_fillet(&d.data().loops);
    let all: Selection = d.data().loops.iter().map(|l| l.id).collect();
    modify::rotate(&mut d, &all, [50.0, 50.0], 37.0).expect("turns");
    is_fillet(&d.data().loops);
    assert_eq!(d.take_follow_note(), None);
    let back = load_project(&save_project(d.file()).expect("saves")).expect("opens");
    assert_eq!(back.data, *d.data());
}

/// A chamfer that takes a short side away on both ends leaves a tab on it as near as the new outline is, or hardly farther.
#[test]
fn a_tab_on_a_side_that_a_chamfer_takes_away_stays_beside_it() {
    for (short, size) in [(2.0, 5.0), (2.0, 1.0), (1.2, 3.0), (0.6, 2.0)] {
        for share in [0.1, 0.3, 0.5, 0.8] {
            let c = path(&[
                [10., 10.],
                [90., 10.],
                [90., 60.],
                [50. + short, 60.],
                [50., 60.],
                [10., 50.],
            ]);
            let (mut d, id) = doc_of(c);
            commands::add_operation(&mut d, &[id].into(), OpKind::Outside).expect("an operation");
            let was = [50.0 + share * short, 60.0];
            scripted::run(&mut d, None, |d| {
                let place = places::nearest(&d.loops[0], was).expect("near");
                d.ops[0].p.tab_pts = Some(vec![TabPt { s: id, place }]);
            })
            .expect("a tab");
            run(&mut d, id, corners::CHAMFER, size);
            let near = shapes::dist_to_loop(shape(&d, id), was);
            let off = apart(&spots(&d, id), &[was]);
            println!("{short} {size} {share}: {off:.3} {near:.3}");
            assert!(
                off < near + 0.1 * short,
                "{short} {size} {share}: {off} {near}"
            );
        }
    }
}
