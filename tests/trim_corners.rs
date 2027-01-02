//! Trim and the corner tools on one outline (curves everywhere AC3a and AC3b): a filleted or dogboned shape that is trimmed, a piece that
//! is rounded, and a piece that goes on with a rounded neighbour keep their arcs, tabs and start, and one message says what went.
use patiocnc_core::commands::{self, curves, groups, scripted, tools::commit, trim};
use patiocnc_core::curve::{arc_geom, Contour, Pt, Seg};
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, Place};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::{self, places};
use patiocnc_core::tools::{corners, ShapeTool, ToolContext};
use patiocnc_core::trim::plan_trim;
use patiocnc_core::{load_project, save_project};

/// How far (mm) a tab is at most from the curve: it is shown on the points of it.
const DERIVED: f64 = 0.01;

fn far(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn path(p: &[Pt]) -> Contour {
    p[1..].iter().fold(Contour::new(p[0]), |c, q| c.line(*q))
}

fn plate() -> Contour {
    let p = [[20., 20.], [120., 20.], [120., 90.], [20., 90.], [20., 20.]];
    path(&p).close().expect("closed")
}

/// `all` as curves, cut by one operation with manual tabs, in a group or not.
fn document(all: &[Contour], grouped: bool) -> (Document, Vec<ObjectId>) {
    let mut file = shapes::blank_project();
    (file.data.stock.w, file.data.stock.h) = (400.0, 300.0);
    file.data.loops.clear();
    file.data.ops.clear();
    let mut doc = Document::new(file, String::new());
    let add = |c: &Contour| {
        curves::add_contour(&mut doc, c.clone())
            .expect("added")
            .value
    };
    let ids: Vec<ObjectId> = all.iter().map(add).collect();
    let sel: Selection = ids.iter().copied().collect();
    commands::add_operation(&mut doc, &sel, OpKind::Online).expect("an operation");
    scripted::run(&mut doc, None, |d| {
        (d.ops[0].p.tabs, d.ops[0].p.tab_pts) = (true, Some(vec![]));
    })
    .expect("tabs");
    if grouped {
        groups::group(&mut doc, &sel).expect("a group");
    }
    doc.take_follow_note();
    (doc, ids)
}

/// Puts a tab at each of these places of the loose shape `id`, and its start at the last one.
fn mark(doc: &mut Document, id: ObjectId, at: &[Pt]) {
    scripted::run(doc, None, |d| {
        let tabs: Vec<_> = (at.iter())
            .map(|p| shapes::tab_anchor(&d.loops, id, *p).expect("a tab"))
            .collect();
        d.ops[0].p.tab_pts.get_or_insert_default().extend(tabs);
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
        l.start = at.last().and_then(|p| places::nearest(l, *p));
    })
    .expect("marked");
}

fn corner(doc: &mut Document, id: ObjectId, how: &'static str, size: f64) {
    doc.set_selection([id].into());
    let mut v = Values::defaults(corners::DESCRIPTOR.fields);
    let key = match how {
        corners::FILLET => corners::RADIUS,
        corners::CHAMFER => corners::DISTANCE,
        _ => corners::DIAMETER,
    };
    for (k, x) in [
        (corners::CORNER, FieldValue::Choice(how)),
        (corners::CUTTER, FieldValue::Choice(corners::FROM_SIZE)),
        (key, FieldValue::Length(size)),
    ] {
        v.set(k, x, &FieldContext::default()).expect("a value");
    }
    let p = corners::CORNERS_TOOL.plan(&ToolContext::of(doc), &v);
    commit(doc, &p.expect("plans")).expect("applies");
}

/// A click of Trim at `at` on shape `id`, as on the canvas, and what was said after it.
fn click(doc: &mut Document, id: ObjectId, at: Pt) -> Option<String> {
    doc.take_follow_note();
    let view = trim::in_view(doc).to_vec();
    let t = view.iter().position(|l| l.id == id).expect("in view");
    let l = match trim::from_group(doc, id) {
        Some(l) => l.expect("can be changed"),
        None => view[t].clone(),
    };
    let plan = plan_trim(&l, &view, t, at).expect("a part goes");
    trim::trim(doc, id, plan).expect("trims");
    doc.take_follow_note()
}

/// Every shape where it lies, with its tabs and its start; those on an open one wait.
type Seen = (LoopData, Vec<Pt>, Option<Pt>);
fn seen(doc: &Document) -> Vec<Seen> {
    let x = patiocnc_core::expand::cutting(doc.data());
    let at = |l: &LoopData, p: &Place| places::point_at(l, p).expect("on it").0;
    let one = |l: &LoopData| {
        let tabs = x.ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten());
        let tabs = tabs.filter(|t| t.s == l.id).map(|t| at(l, &t.place));
        (
            l.clone(),
            tabs.collect(),
            l.start.as_ref().map(|p| at(l, p)),
        )
    };
    x.loops.iter().map(one).collect()
}

fn same(a: &[Pt], b: &[Pt], what: &str) {
    let there = |p: &Pt| b.iter().any(|q| far(*p, *q) < DERIVED);
    assert!(
        a.len() == b.len() && a.iter().all(there),
        "{what}: {a:?} {b:?}"
    );
}

fn contour(l: &LoopData) -> &Contour {
    l.native().expect("a curve").contour()
}

fn radii(c: &Contour) -> Vec<f64> {
    let arc = |(i, s): (usize, &Seg)| match *s {
        Seg::Arc { to, bulge } => Some(arc_geom(c.seg_from(i), to, bulge).radius),
        _ => None,
    };
    c.segs.iter().enumerate().filter_map(arc).collect()
}

/// Each step is in the file as it is on the screen.
fn reopens(doc: &Document) {
    let file = load_project(&save_project(doc.file()).expect("saves")).expect("loads");
    assert_eq!(file.data.loops, doc.data().loops);
}

/// How often `said` says each of the two things: tabs went, and the start is automatic again.
fn told(said: &Option<String>) -> [usize; 2] {
    let text = said.as_deref().unwrap_or_default();
    ["holding tab", "start is automatic again"].map(|w| text.matches(w).count())
}

#[test]
fn a_rounded_or_dogboned_shape_that_is_trimmed_keeps_its_arcs_and_what_is_on_them() {
    for (how, size, grouped) in [
        (corners::FILLET, 8.0, false),
        (corners::FILLET, 8.0, true),
        (corners::DOGBONE, 6.0, false),
        (corners::DOGBONE, 6.0, true),
        (corners::CHAMFER, 8.0, false),
    ] {
        // the cut takes the two corners on the right, the second click one on the left
        let what = format!("{how} {grouped}");
        let walls = [
            path(&[[70., 0.], [70., 110.]]),
            path(&[[0., 55.], [60., 55.]]),
        ];
        let (mut doc, ids) = document(&[plate(), walls[0].clone(), walls[1].clone()], false);
        let (left, gone) = (
            [[30., 20.], [20., 40.], [20., 70.], [45., 90.]],
            [120., 50.],
        );
        let marks = [left[0], left[1], left[2], left[3], gone];
        mark(&mut doc, ids[0], &marks);
        corner(&mut doc, ids[0], how, size);
        assert!(doc.take_follow_note().is_none(), "{what}");
        if grouped {
            groups::group(&mut doc, &ids.iter().copied().collect()).expect("a group");
        }
        let old = seen(&doc)[0].clone();
        same(&old.1, &marks, &what);

        let said = click(&mut doc, ids[0], [119.9, 60.]);
        assert_eq!(told(&said), [1, 1], "{what}: {said:?}");
        reopens(&doc);
        let now = seen(&doc);
        let (l, tabs, start) = &now[0];
        assert!(
            !l.closed() && l.fillet().is_none() && start.is_none(),
            "{what}"
        );
        same(tabs, &left, &what);
        let (was, is) = (radii(contour(&old.0)), radii(contour(l)));
        assert_eq!(is.len() * 2, was.len(), "{what}");
        let off = |r: &f64| was.iter().map(|w| (w - r).abs()).fold(f64::MAX, f64::min);
        assert!(
            is.iter().all(|r| off(r) < 1e-9),
            "{what}: {is:?} of {was:?}"
        );

        // an open one has no start to lose, and its tabs go with their part
        let said = click(&mut doc, ids[0], [30., 20.1]);
        assert_eq!(told(&said), [1, 0], "{what}: {said:?}");
        reopens(&doc);
        same(&seen(&doc)[0].1, &left[2..], &what);
    }
}

#[test]
fn a_piece_of_a_trim_is_rounded_like_any_outline() {
    for (how, size) in [(corners::FILLET, 8.0), (corners::CHAMFER, 8.0)] {
        let wall = path(&[[70., 0.], [70., 110.]]);
        let (mut doc, ids) = document(&[plate(), wall], false);
        let left = [[45., 20.], [20., 55.], [45., 90.]];
        mark(&mut doc, ids[0], &left);
        // the start is on the part that stays, and waits for nothing: an open path has none
        let said = click(&mut doc, ids[0], [119.9, 60.]);
        assert_eq!(told(&said), [0, 1], "{how}: {said:?}");
        for by in [size, size / 2.0] {
            corner(&mut doc, ids[0], how, by);
            assert!(doc.take_follow_note().is_none(), "{how}");
            reopens(&doc);
            let now = seen(&doc);
            same(&now[0].1, &left, how);
            if how == corners::FILLET {
                let r = radii(contour(&now[0].0));
                assert!(r.len() == 2 && r.iter().all(|r| (r - by).abs() < 1e-9));
                assert_eq!(now[0].0.fillet().map(|f| f.radius()), Some(by));
            }
        }
    }
}

/// Two rounded plates that overlap, trimmed to the outline round both; and a rounded open path that ends where the plate is cut.
#[test]
fn a_piece_goes_on_with_a_rounded_neighbour() {
    for grouped in [false, true] {
        let other = [[90., 40.], [180., 40.], [180., 70.], [90., 70.], [90., 40.]];
        let other = path(&other).close().expect("closed");
        let (mut doc, ids) = document(&[plate(), other], false);
        let (kept, inner) = ([[60., 20.], [20., 50.]], [120., 55.]);
        let (right, hid) = ([[180., 55.], [150., 40.]], [90., 55.]);
        mark(&mut doc, ids[0], &[kept[0], inner, kept[1]]);
        mark(&mut doc, ids[1], &[right[0], hid, right[1]]);
        corner(&mut doc, ids[0], corners::FILLET, 8.0);
        corner(&mut doc, ids[1], corners::FILLET, 5.0);
        if grouped {
            groups::group(&mut doc, &ids.iter().copied().collect()).expect("a group");
        }
        let said = click(&mut doc, ids[0], inner);
        assert_eq!(told(&said), [1, 1], "{said:?}");
        let said = click(&mut doc, ids[1], hid);
        assert_eq!(told(&said), [1, 0], "{said:?}");
        reopens(&doc);
        let now = seen(&doc);
        let [(l, tabs, start)] = &now[..] else {
            panic!("one outline")
        };
        assert!(l.closed() && l.fillet().is_none());
        same(tabs, &[kept, right].concat(), "round both");
        same(start.as_slice(), &right[1..], "the start");
        let mut r = radii(contour(l));
        r.sort_by(f64::total_cmp);
        let want = [5., 5., 8., 8., 8., 8.];
        assert!(r.len() == 6 && r.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9));
        // and that is an outline like any other
        if !grouped {
            corner(&mut doc, l.id, corners::FILLET, 2.0);
            assert!(doc.take_follow_note().is_none());
            let (l, tabs, start) = &seen(&doc)[0];
            assert_eq!(radii(contour(l)).len(), 8);
            same(tabs, &[kept, right].concat(), "rounded again");
            same(start.as_slice(), &right[1..], "the start");
        }
    }

    let open = path(&[[70., 20.], [70., -30.], [150., -30.]]);
    let (mut doc, ids) = document(&[plate(), open], false);
    corner(&mut doc, ids[1], corners::FILLET, 8.0);
    mark(&mut doc, ids[0], &[[20., 50.], [40., 20.]]);
    let wall = curves::add_contour(&mut doc, path(&[[110., 50.], [130., 50.]]));
    wall.expect("added");
    let said = click(&mut doc, ids[0], [100., 20.]);
    assert_eq!(told(&said), [0, 1], "{said:?}");
    reopens(&doc);
    let now = seen(&doc);
    let (l, tabs, _) = now.iter().find(|s| s.0.id == ids[0]).expect("the path");
    assert!(now.iter().all(|s| s.0.id != ids[1]) && l.fillet().is_none());
    same(tabs, &[[20., 50.], [40., 20.]], "on the path");
    assert!(radii(contour(l)).iter().all(|r| (r - 8.0).abs() < 1e-9));
    assert_eq!(radii(contour(l)).len(), 1);
}
