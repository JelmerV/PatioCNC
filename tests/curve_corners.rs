//! Curves everywhere AC3b: Fillet, Chamfer and Dogbone on curve shapes, from outside the crate. What they make is cut as arcs; another
//! radius starts from the outline again; tabs and the start stay; a linked fillet is a curve wherever it is.
use patiocnc_core::commands::{self, groups, modify, scripted, tools::commit};
use patiocnc_core::curve::{arc_geom, primitive::PrimitiveValue, Contour, Seg};
use patiocnc_core::document::Document;
use patiocnc_core::expand;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::PropValue;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, places, CornerKind};
use patiocnc_core::tools::{corners, Points, ShapeTool, ToolContext, ToolPlan};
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
/// Two plates over each other become polylines with reliefs, and what is selected with them and has no corner has no part in it.
#[test]
fn a_hole_without_corners_stays_the_circle_it_is_when_plates_are_joined() {
    let (mut d, id) = doc_of(plate());
    let hole = Contour::new([55.0, 35.0]).arc([45.0, 35.0], 1.0);
    let hole = hole.arc([55.0, 35.0], 1.0).close().expect("closed");
    let over = path(&[[80., 30.], [130., 30.], [130., 100.], [80., 100.]]);
    let all = [hole, over].map(|c| {
        let mut l = LoopData::default();
        l.set_native(c, None).expect("valid");
        l
    });
    let made = commands::add_shapes(&mut d, None, all.into()).expect("added");
    let [hole, over] = [0, 1].map(|k| made.value[k]);
    let was = shape(&d, hole).clone();
    d.set_selection([id, hole, over].into());
    let p = plan(&d, corners::DOGBONE, 6.0);
    commit(&mut d, &p).expect("applies");
    let all = &d.data().loops;
    assert!(all.iter().all(|l| l.id != id && l.id != over));
    assert!(all.iter().any(|l| !l.is_native()));
    assert_eq!(*shape(&d, hole), was);
}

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
        for share in [0.1, 0.3, 0.45, 0.48, 0.5, 0.8] {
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
            assert!(
                off < near + 0.1 * short,
                "{short} {size} {share}: {off} {near}"
            );
        }
    }
}

/// Nothing is left of any side: every place is at the nearest on the chamfers, not at its share of an outline that begins elsewhere.
#[test]
fn a_chamfer_that_takes_every_side_keeps_places_beside_where_they_were() {
    let corner = |k: usize| (k as f64 * 60.0 + 10.0).to_radians();
    let six: Vec<P> = (0..6)
        .map(|k| [30.0 + 5.0 * corner(k).cos(), 30.0 + 5.0 * corner(k).sin()])
        .collect();
    for c in [path(&six), path(&[[24., 20.], [27., 23.], [24., 26.]])] {
        for (k, t) in (0..c.segs.len()).flat_map(|k| [0.05, 0.3, 0.5, 0.9].map(|t| (k, t))) {
            let (mut d, id) = doc_of(c.clone());
            let was = c.eval(k, t).expect("a point");
            scripted::run(&mut d, None, |d| {
                d.loops[0].start = places::nearest(&d.loops[0], was);
            })
            .expect("a start");
            run(&mut d, id, corners::CHAMFER, 3.0);
            let l = shape(&d, id);
            let now = places::start_point(l).expect("still there");
            let off = apart(&[now], &[was]);
            let near = shapes::dist_to_loop(l, was);
            assert!(off < near + 0.01, "{k} {t}: {off} {near}");
        }
    }
}

/// A drawn rectangle with a corner radius is no outline whose corners were cut off: a place keeps its share of the side.
#[test]
fn a_place_on_a_drawn_rectangle_comes_back_with_its_radius() {
    for share in [0.02, 0.1, 0.3, 0.45] {
        let was = [10.0 + 60.0 * share, 10.0];
        let mut f = shapes::blank_project();
        f.data.loops = vec![shapes::new_rect([10., 10.], [70., 50.], 0.0, None)];
        let mut d = Document::new(f, String::new());
        scripted::run(&mut d, None, |d| {
            d.loops[0].start = places::nearest(&d.loops[0], was);
        })
        .expect("a start");
        let id = d.data().loops[0].id;
        for r in [20.0, 0.0] {
            let to = PrimitiveValue::Radius(r);
            commands::curves::set_primitive_value(&mut d, &[id].into(), to, false).expect("sets");
        }
        let now = places::start_point(shape(&d, id)).expect("still there");
        assert!(apart(&[now], &[was]) < 0.01, "{share}: {now:?}");
    }
}

/// Two plates with a tab on every side and a start, whose dogbones are one outline: loose, in one group that is turned and mirrored,
/// and each in its own group. What is not cut away keeps what it has, where it is on the sheet.
#[test]
fn plates_that_dogbones_join_keep_what_is_left_in_any_group() {
    for way in ["loose", "one group", "two groups"] {
        let (mut d, a) = doc_of(path(&[[10., 10.], [90., 10.], [90., 60.], [10., 60.]]));
        held(&mut d, a, OpKind::Inside);
        let b = scripted::run(&mut d, None, |d| {
            let mut l = d.loops[0].clone();
            l.id = ObjectId::NONE;
            l.set_native(
                path(&[[80., 30.], [170., 30.], [170., 90.], [80., 90.]]),
                None,
            )
            .expect("valid");
            l.start = places::nearest(&l, [130.0, 90.0]);
            let on = [[140.0, 30.0], [170.0, 70.0], [84.0, 30.0]]
                .map(|p| places::nearest(&l, p).expect("near"));
            d.loops.push(l);
            patiocnc_core::ids::normalize(d);
            let id = d.loops[1].id;
            let tabs = d.ops[0].p.tab_pts.get_or_insert_default();
            tabs.extend(on.map(|place| TabPt { s: id, place }));
            id
        });
        let b = b.expect("a second plate").value;
        let groups: &[&[ObjectId]] = match way {
            "loose" => &[],
            "one group" => &[&[a, b]],
            _ => &[&[a], &[b]],
        };
        for (k, g) in groups.iter().enumerate() {
            // (a group has two shapes at least)
            let more = scripted::run(&mut d, None, |d| {
                let x = 300.0 + 50.0 * k as f64;
                let mut l = LoopData::default();
                l.set_native(path(&[[x, 200.], [x + 9., 200.], [x, 210.]]), None)
                    .expect("valid");
                d.loops.push(l);
                patiocnc_core::ids::normalize(d);
                d.loops[d.loops.len() - 1].id
            });
            let more = more.expect("another shape").value;
            groups::group(&mut d, &g.iter().copied().chain([more]).collect()).expect("a group");
        }
        if way == "one group" {
            scripted::run(&mut d, None, |d| {
                let i = &mut d.instances[0];
                ([i.x, i.y], i.rot_deg, i.mirror) = ([300.0, 200.0], 30.0, true);
            })
            .expect("turned");
        }
        let seen = |d: &Document| {
            let d = expand::cutting(d.data());
            let at = |t: &TabPt| {
                let l = d.loops.iter().find(|l| l.id == t.s).expect("its shape");
                places::point_at(l, &t.place).expect("on it").0
            };
            let tabs: Vec<P> = d
                .ops
                .iter()
                .flat_map(|o| o.p.tab_pts.iter().flatten())
                .map(at)
                .collect();
            let starts: Vec<P> = d.loops.iter().filter_map(places::start_point).collect();
            (d.loops.to_vec(), tabs, starts)
        };
        let (_, tabs, starts) = seen(&d);
        assert_eq!((tabs.len(), starts.len()), (7, 2), "{way}");
        let was = d.data().clone();
        d.set_selection([a, b].into());
        let p = plan(&d, corners::DOGBONE, 6.0);
        commit(&mut d, &p).expect("applies");
        let (loops, now, begins) = seen(&d);
        let near = |all: &[P], p: P| all.iter().any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.05);
        let left: Vec<P> = (tabs.iter().copied())
            .filter(|p| loops.iter().any(|l| shapes::dist_to_loop(l, *p) < 0.02))
            .collect();
        assert!(
            left.len() >= 5 && left.iter().all(|p| near(&now, *p)),
            "{way}: {left:?} {now:?}"
        );
        assert!(now.iter().all(|p| near(&tabs, *p)), "{way}: {now:?}");
        assert!(
            !begins.is_empty() && begins.iter().all(|p| near(&starts, *p)),
            "{way}: {begins:?}"
        );
        d.undo(Scope::All).expect("one step back");
        let now = d.data();
        assert_eq!((&now.loops, &now.ops), (&was.loops, &was.ops), "{way}");
        assert_eq!(
            (&now.parts, &now.instances),
            (&was.parts, &was.instances),
            "{way}"
        );
    }
}

/// A plate in a group and one beside it, whose dogbones run into each other: what goes with the parts that are cut away is said, though
/// the step changes the group too.
#[test]
fn what_goes_when_a_dogbone_joins_a_plate_in_a_group_is_said() {
    for grouped in [false, true] {
        let (mut d, a) = doc_of(plate());
        held(&mut d, a, OpKind::Inside);
        let ids = scripted::run(&mut d, None, |d| {
            for to in [
                [[80., 30.], [170., 30.], [170., 90.], [80., 90.]],
                [[300., 10.], [320., 10.], [320., 30.], [300., 30.]],
            ] {
                let mut l = d.loops[0].clone();
                (l.id, l.start) = (ObjectId::NONE, None);
                l.set_native(path(&to), None).expect("valid");
                d.loops.push(l);
            }
            patiocnc_core::ids::normalize(d);
            // right at a corner that a relief takes
            let id = d.loops[0].id;
            let place = places::nearest(&d.loops[0], [90.0, 12.0]).expect("near");
            d.ops[0]
                .p
                .tab_pts
                .get_or_insert_default()
                .push(TabPt { s: id, place });
            d.loops[0].start = Some(place);
            [d.loops[1].id, d.loops[2].id]
        });
        let [b, c] = ids.expect("plates").value;
        if grouped {
            groups::group(&mut d, &[a, c].into()).expect("a group");
        }
        d.take_follow_note();
        d.set_selection([a, b].into());
        let p = plan(&d, corners::DOGBONE, 8.0);
        commit(&mut d, &p).expect("applies");
        let said = d.take_follow_note().unwrap_or_default();
        assert!(
            said.contains("1 holding tab went with") && said.contains("start is automatic again"),
            "{grouped}: {said}"
        );
    }
}

/// Turning the way a rounded outline runs moves nothing on it, wherever on it that is: on a side, an arc or right beside where it begins.
#[test]
fn nothing_moves_on_a_rounded_outline_that_is_reversed() {
    let narrow = path(&[[10., 10.], [12.5, 10.], [12.5, 19.], [10., 19.]]);
    let star = path(&[[10., 10.], [60., 50.], [10., 50.], [60., 10.], [35., 70.]]);
    // one side that is most of the way round
    let drop = Contour::new([10.0, 10.0])
        .line([16.0, 10.0])
        .arc([10.0, 10.0], 2.5);
    let drop = drop.close().expect("closed");
    for (name, c) in [
        ("drop", drop),
        ("plate", plate()),
        ("bowed", bowed()),
        ("narrow", narrow),
        ("star", star),
    ] {
        for r in [0.5, 1.25, 4.0, 30.0] {
            let (mut d, id) = doc_of(c.clone());
            run(&mut d, id, corners::FILLET, r);
            let n = contour(shape(&d, id)).segs.len();
            for k in 0..n {
                for t in [0.03, 0.3, 0.55, 0.97] {
                    let p = contour(shape(&d, id)).eval(k, t).expect("a point");
                    scripted::run(&mut d, None, |d| {
                        d.loops[0].start = places::nearest(&d.loops[0], p);
                    })
                    .expect("a start");
                    let was = places::start_point(shape(&d, id)).expect("on it");
                    for way in ["reversed", "smaller", "the same again", "back"] {
                        match way {
                            "smaller" => {
                                run(&mut d, id, corners::FILLET, 0.3);
                                continue;
                            }
                            "the same again" => run(&mut d, id, corners::FILLET, r),
                            _ => reverse(&mut d, id),
                        }
                        let now = places::start_point(shape(&d, id)).expect("still there");
                        let off = (was[0] - now[0]).hypot(was[1] - now[1]);
                        assert!(off < 0.01, "{name} {r} {k} {t} {way}: {was:?} {now:?}");
                    }
                }
            }
        }
    }
}

fn reverse(d: &mut Document, id: ObjectId) {
    let o = commands::curves::reverse_curves(d, &[id].into()).expect("reversed");
    assert_eq!(o.value, 1);
}

/// A linked fillet whose radius does not fit for a while is stretched with its source meanwhile, and made again once it fits: its start
/// goes along with its side.
#[test]
fn a_linked_fillet_that_did_not_fit_for_a_while_keeps_its_start() {
    let sides = [
        (0, 0.5),
        (2, 0.1),
        (2, 0.5),
        (2, 0.9),
        (3, 0.5),
        (5, 0.3),
        (6, 0.5),
    ];
    for (k, t) in sides {
        for to in [[140.0, 50.0], [60.0, 90.0], [100.0, 25.0]] {
            made_again_at(k, t, to);
        }
    }
}

fn made_again_at(k: usize, t: f64, [w, h]: [f64; 2]) {
    let c = path(&[[10., 10.], [70., 10.], [80., 40.], [40., 60.], [10., 50.]]);
    let (mut d, id) = doc_of(c);
    let f = Feature::Fillet {
        source: id,
        radius_mm: 6.0,
        corners: Some([2, 4].into()),
    };
    commands::linked::put(&mut d, None, f, None).expect("made");
    let own = |l: &&LoopData| l.id != id;
    let of = d.data().loops.iter().find(own).expect("the result").id;
    let side = contour(shape(&d, of)).eval(k, t).expect("a point");
    scripted::run(&mut d, None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == of).expect("there");
        l.start = places::nearest(l, side);
    })
    .expect("a start");
    let start = |d: &Document| places::start_point(shape(d, of)).expect("a start");
    assert!(apart(&[start(&d)], &[side]) < 0.01);
    let mut size = |to: [f64; 2]| {
        let orig: Vec<_> = (d.data().loops.iter()).map(|l| (l.id, l.clone())).collect();
        let old = shapes::bbox(shape(&d, id)).expect("a box");
        let new = [old[0], old[1], old[0] + to[0], old[1] + to[1]];
        let all: Selection = orig.iter().map(|l| l.0).collect();
        modify::resize_drag(&mut d, &all, &orig, old, new).expect("resized");
        d.end_continuous();
        (radii(contour(shape(&d, of))), start(&d))
    };
    let (small, _) = size([1.4, 1.0]);
    assert!(small.iter().all(|r| *r < 0.2), "still fits: {small:?}");
    let (round, at) = size([w, h]);
    assert!(round.iter().all(|r| (r - 6.0).abs() < 1e-6), "{round:?}");
    let want = [
        10.0 + w / 70.0 * (side[0] - 10.0),
        10.0 + h / 50.0 * (side[1] - 10.0),
    ];
    let off = apart(&[at], &[want]);
    // it keeps its share of the side, which is shorter by what the rounded corners take more than the stretched ones did
    assert!(off < 3.0, "{k} {t} {w} {h}: {off}");
}

/// A regular polygon of `n` sides that fits in a circle of radius `r`, turned by `turn` (radians).
fn polygon(n: usize, r: f64, turn: f64) -> Vec<P> {
    let at = |k: usize| turn + k as f64 * std::f64::consts::TAU / n as f64;
    (0..n)
        .map(|k| [200.0 + r * at(k).cos(), 150.0 + r * at(k).sin()])
        .collect()
}

/// A line that bends by `degrees` at every node, once to the left and once to the right, and back below it.
fn zigzag(degrees: f64, turn: f64) -> Vec<P> {
    let mut p = vec![[100.0, 100.0]];
    for k in 0..8 {
        let way = turn
            + if k % 2 == 0 {
                0.0
            } else {
                degrees.to_radians()
            };
        let [x, y] = p[k];
        p.push([x + 20.0 * way.cos(), y + 20.0 * way.sin()]);
    }
    let low = |q: P| [q[0] + 200.0 * turn.sin(), q[1] - 200.0 * turn.cos()];
    p.extend([low(p[8]), low(p[0])]);
    p
}

/// The angles at which a corner is one or not must not be those people draw: there the last digit decides, another way at each node.
#[test]
fn corners_of_the_same_angle_are_rounded_alike_and_keep_their_radius() {
    for (sides, r, turn) in [12, 9, 11, 13]
        .into_iter()
        .flat_map(|n| [20.0, 40.0, 55.5].map(|r| (n, r)))
        .flat_map(|(n, r)| [0.0, 15f64.to_radians(), 0.1, 0.3].map(|t| (n, r, t)))
    {
        let what = format!("{sides} {r} {turn}");
        let corners = if sides > 12 { 0 } else { sides };
        let (mut d, id) = doc_of(path(&polygon(sides, r, turn)));
        assert_eq!(shapes::corner_count(shape(&d, id)), corners, "{what}");
        if corners == 0 {
            continue;
        }
        run(&mut d, id, corners::FILLET, 2.0);
        for by in [0.0, 33.0, 90.0, -17.3] {
            modify::rotate(&mut d, &[id].into(), [200.0, 150.0], by).expect("turned");
            let l = shape(&d, id);
            assert_eq!(radii(contour(l)).len(), sides, "{what} {by}");
            assert_eq!(shapes::fillet_radius(l), Some(2.0), "{what} {by}");
        }
        let saved = save_project(d.file()).expect("saves");
        let read = load_project(&saved).expect("loads");
        assert_eq!(read.data.loops[0].fillet().map(|f| f.radius()), Some(2.0));

        // one in nine sides has corners of 140 degrees, where a relief is made or not
        let (mut d, id) = doc_of(path(&polygon(sides, r, turn)));
        d.set_selection([id].into());
        let text = plan(&d, corners::DOGBONE, 3.0).notes[0].text.clone();
        let made = text.starts_with(&format!("{sides} "));
        assert_eq!(made, sides == 9, "{what}: {text}");
    }
}

/// An outline is refused when its record does not make it, so none may be written whose corners another computer sees otherwise: no
/// angle that is drawn on purpose lies anywhere near the limits, as it is and as a polyline in 1/1000 mm.
#[test]
fn no_drawn_angle_is_at_the_limit_of_a_corner() {
    let limit = 150.123f64.to_radians();
    let far = |c: &Contour, what: &str| {
        for n in 0..c.node_count() {
            let (a, b) = (
                c.tangent((n + c.segs.len() - 1) % c.segs.len(), 1.0),
                c.tangent(n, 0.0),
            );
            let (a, b) = (a.expect("a way"), b.expect("a way"));
            let turn = (a[0] * b[1] - a[1] * b[0])
                .atan2(a[0] * b[0] + a[1] * b[1])
                .abs();
            let off = (std::f64::consts::PI - turn - limit).abs();
            assert!(off > 1e-4, "{what}: {off}");
            let corner = (0.05..limit).contains(&(std::f64::consts::PI - turn));
            assert_eq!(c.corner_angle(n).is_some(), corner, "{what}");
        }
    };
    let rounded = |p: &[P]| -> Vec<P> {
        p.iter()
            .map(|q| q.map(|v| (v * 1e3).round() / 1e3))
            .collect()
    };
    for turn in [0.0, 0.1, 15f64.to_radians(), 1.0] {
        for p in (3..200).map(|n| polygon(n, 40.0, turn)) {
            far(&path(&p), "a polygon");
        }
        for tenths in (1..900).chain(1100..1700) {
            far(&path(&zigzag(f64::from(tenths) / 10.0, turn)), "a bend");
        }
        for p in [polygon(12, 10.0, turn), zigzag(30.0, turn)] {
            far(&path(&rounded(&p)), "a polyline");
        }
    }
}

/// A corner beside a curve that turns within a hair cannot be cut, and that is said.
#[test]
fn a_corner_that_stays_sharp_is_counted() {
    let c = Contour::new([10.0, 10.0])
        .line([50.0, 10.0])
        .line([50.0, 10.00015])
        .line([90.0, 60.0])
        .line([10.0, 60.0])
        .line([10.0, 10.0]);
    let (mut d, id) = doc_of(c.close().expect("closed"));
    d.set_selection([id].into());
    assert_eq!(shapes::corner_count(shape(&d, id)), 5);
    for (corner, kind) in [
        (corners::FILLET, CornerKind::Fillet),
        (corners::CHAMFER, CornerKind::Chamfer),
    ] {
        let p = plan(&d, corner, 3.0);
        assert_eq!(p.note_ids(), [corners::STAY_SHARP]);
        assert!(p.notes[0].text.starts_with("2 "), "{:?}", p.notes);
        // in the point editor: of three, and of those two alone
        for (picked, made) in [(vec![1, 2, 3], 1), (vec![1, 2], 0)] {
            let picked = &picked.into_iter().collect();
            let of = Points { shape: id, picked };
            let p = corners::points(d.data(), of, kind, 3.0);
            assert_eq!(p.edits.len(), made);
            let last = p.notes.last().expect("a note");
            assert_eq!(last.id, corners::STAY_SHARP);
            assert!(last.text.starts_with("2 "), "{last:?}");
        }
    }
}
