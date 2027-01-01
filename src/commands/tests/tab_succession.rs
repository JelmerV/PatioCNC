//! Curves everywhere, contract 6: an edit says what each shape became, and a manual tab goes there and nowhere else. The drawings
//! here have shapes that touch, overlap and lie on each other, where the nearest outline is often another shape's.
use super::curve_nodes::{contour, op, put_tabs, shape, tab_places};
use super::*;
use crate::commands::{curves, drawing, fit_joints, groups, join, trim};
use crate::curve::{Contour, JoinEnds, Pt};
use crate::ids::LayerId;
use crate::model::Layer;
use crate::settings::{FieldContext, FieldValue, Values};
use crate::tools::{
    clean, corners, fingers, offset, PlanEdit, Removed, ShapeTool, ToolContext, ToolPlan, REGISTRY,
};
use crate::trim::{plan_trim, trimmed_shapes};
use std::collections::BTreeSet;

fn apart(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn rect(a: Pt, b: Pt) -> Contour {
    let c = Contour::new(a).line([b[0], a[1]]).line(b);
    let c = c.line([a[0], b[1]]).line(a);
    c.close().expect("closes")
}

/// Adds `c` as a shape cut by operation 1.
fn cut(d: &mut Document, c: Contour) -> ObjectId {
    let id = curves::add_contour(d, c).expect("adds").value;
    let one = Selection::from([id]);
    edit_shapes(d, None, &one, false, |l| l.ops = vec![op1()]).expect("cut");
    id
}

/// How far (mm) a place, which is on the outline as it is drawn, may be from its curve.
const DRAWN: f64 = 0.006;

/// The place on the outline of `l` nearest to `p`.
fn on(l: &LoopData, p: Pt) -> Pt {
    match l.native() {
        Some(n) => n.contour().nearest(p).expect("an outline").point,
        None => shapes::nearest_on_loop(l, p).expect("an outline").0,
    }
}

/// Runs `tool` with the settings `set` on what is selected; its plan, unless it cannot run on that.
fn run_tool(
    d: &mut Document,
    tool: &dyn ShapeTool,
    set: &[(&'static str, FieldValue)],
) -> Option<ToolPlan> {
    let mut v = Values::defaults(tool.descriptor().fields);
    let tools = d.data().tools.clone();
    for (key, value) in set {
        let ctx = FieldContext { tools: &tools };
        v.set(key, value.clone(), &ctx).expect("a setting");
    }
    let plan = tool.plan(&ToolContext::of(d), &v).ok()?;
    if !plan.edits.is_empty() {
        crate::commands::tools::commit(d, &plan).expect("applies");
    }
    Some(plan)
}

fn clean_all() -> Vec<(&'static str, FieldValue)> {
    let on = |key| (key, FieldValue::Bool(true));
    let mut set: Vec<_> = [clean::JOIN, clean::DUPLICATES, clean::TINY, clean::SIMPLIFY]
        .map(on)
        .into();
    set.push((clean::SIMPLIFY_TOLERANCE, FieldValue::Length(0.5)));
    set
}

#[test]
fn a_tab_on_a_panel_that_touches_another_stays_on_its_own() {
    // the low panel's corner is halfway up the side of the high one; rounded, its outline leaves that side
    for polylines in [false, true] {
        for simplify in [false, true] {
            let mut d = doc();
            // a bend of 0.3 mm beside the shared side, which Simplify takes out of the low panel only
            let low = Contour::new([200.0, 0.0])
                .line([300.0, 0.0])
                .line([300.3, 56.0])
                .line([300.0, 60.0])
                .line([200.0, 60.0])
                .line([200.0, 0.0]);
            let low = match simplify {
                true => low.close().expect("closes"),
                false => rect([200.0, 0.0], [300.0, 60.0]),
            };
            let tab = if simplify {
                [300.3, 56.0]
            } else {
                [300.0, 56.0]
            };
            let a = cut(&mut d, low);
            let b = cut(&mut d, rect([tab[0], 0.0], [400.0, 120.0]));
            let both = Selection::from([a, b]);
            if polylines || simplify {
                curves::convert_to_polylines(&mut d, &both).expect("converts");
            }
            put_tabs(&mut d, 0, a, &[tab]);
            d.set_selection(both);
            if simplify {
                run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
            } else {
                let radius = (corners::RADIUS, FieldValue::Length(10.0));
                run_tool(&mut d, &corners::CORNERS_TOOL, &[radius]).expect("runs");
            }
            let after = tab_places(&d, 0, a);
            assert_eq!(after.len(), 1, "polylines {polylines}, simplify {simplify}");
            let moved = apart(after[0], tab);
            assert!(moved > 0.1 && moved < 2.0, "{after:?}");
            assert!(apart(on(shape(&d, a), after[0]), after[0]) < DRAWN);
            assert_eq!(tab_places(&d, 0, b), Vec::<Pt>::new());
        }
    }
}

#[test]
fn a_shape_drawn_twice_leaves_one_with_the_tabs_of_both_each_once() {
    let mut d = doc();
    let c = rect([200.0, 0.0], [250.0, 50.0]);
    let (a, b) = (cut(&mut d, c.clone()), cut(&mut d, c));
    put_tabs(&mut d, 0, a, &[[250.0, 25.0]]);
    put_tabs(&mut d, 0, b, &[[250.0, 25.0], [210.0, 50.0]]);
    let start = |l: &mut LoopData| l.start = shapes::places::round(l, 0.125);
    edit_shapes(&mut d, None, &Selection::from([b]), false, start).expect("a start");
    d.set_selection(Selection::from([a, b]));
    let plan = run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
    let to = Removed::Into(a);
    assert_eq!(plan.edits, vec![PlanEdit::Remove { id: b, to }]);
    let after = tab_places(&d, 0, a);
    assert_eq!(after.len(), 2, "{after:?}");
    assert!(apart(after[0], [250.0, 25.0]) < 1e-9 && apart(after[1], [210.0, 50.0]) < 1e-9);
    let start = shapes::places::start_point(shape(&d, a)).expect("the start of the one that went");
    assert!(apart(start, [225.0, 0.0]) < 1e-9, "{start:?}");
    let one = "Tabs that came to the same place became one.";
    assert_eq!(d.take_follow_note().as_deref(), Some(one));
    assert_eq!(
        tab_places(&d, 0, ObjectId::from_wire(1)).len(),
        1,
        "the tab elsewhere"
    );
}

#[test]
fn a_duplicate_that_goes_writes_nothing_on_the_shape_that_stays() {
    // locked itself, on a locked layer or only not selected; operation 2 cuts it by its layer and the copy by a link
    for how in ["locked", "on a locked layer", "not selected"] {
        let mut d = doc();
        let c = rect([200.0, 0.0], [250.0, 50.0]);
        let (a, b) = (cut(&mut d, c.clone()), cut(&mut d, c));
        crate::commands::run(&mut d, None, |d| {
            let mut five = layer(5);
            five.locked = how == "on a locked layer";
            d.layers.push(five);
            let mut o = d.ops[0].clone();
            (o.id, o.p.tab_pts) = (op(2), None);
            o.p.layers = vec![LayerId::from_wire(5)];
            d.ops.push(o);
            d.oid = 2;
            for l in &mut d.loops {
                if l.id == a {
                    (l.lay, l.lock) = (Some(LayerId::from_wire(5)), how == "locked");
                }
                if l.id == b {
                    l.ops = vec![op1(), op(2)];
                    l.start = shapes::places::round(l, 0.125);
                }
            }
        })
        .expect("sets up");
        put_tabs(&mut d, 0, b, &[[250.0, 25.0]]);
        put_tabs(&mut d, 1, b, &[[210.0, 50.0]]);
        d.set_selection(Selection::from([b]));
        let text = |d: &Document| serde_json::to_string(shape(d, a)).expect("saves");
        let (was, before) = (shape(&d, a).clone(), text(&d));
        assert_eq!(d.data().cut_by(&was), vec![op1(), op(2)]);
        run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
        assert!(d.data().loops.iter().all(|l| l.id != b), "{how}");
        assert!(*shape(&d, a) == was && text(&d) == before, "{how}");
        let after = tab_places(&d, 0, a);
        assert!(after.len() == 1 && apart(after[0], [250.0, 25.0]) < 1e-9);
        assert_eq!(tab_places(&d, 1, a), Vec::<Pt>::new(), "{how}: no link");
        let said = d.take_follow_note().expect("says what went");
        assert_eq!(said, "1 holding tab went with the part of the outline it was on. The chosen start of a duplicate went with it.");
    }
}

#[test]
fn touching_panels_in_a_group_keep_their_own_tabs_too() {
    let mut d = doc();
    let a = cut(&mut d, rect([200.0, 0.0], [300.0, 60.0]));
    let b = cut(&mut d, rect([300.0, 0.0], [400.0, 120.0]));
    put_tabs(&mut d, 0, a, &[[300.0, 56.0]]);
    let both = Selection::from([a, b]);
    let made = groups::group(&mut d, &both).expect("groups");
    assert!(made.changed.any());
    let radius = (corners::RADIUS, FieldValue::Length(10.0));
    run_tool(&mut d, &corners::CORNERS_TOOL, &[radius]).expect("runs");
    let mut parts = d.data().parts.iter();
    let part = parts.find(|p| p.loops.iter().any(|l| l.id == a));
    let part = part.expect("the group");
    assert_eq!(part.tabs.len(), 1);
    assert_eq!(part.tabs[0].s, a, "not the panel beside it");
    let l = part.loops.iter().find(|l| l.id == a).expect("there");
    let at = shapes::places::point_at(l, &part.tabs[0].place)
        .expect("a place")
        .0;
    assert!(apart(on(l, at), at) < DRAWN, "{at:?} is on its outline");
}

fn layer(n: i64) -> Layer {
    serde_json::from_value(serde_json::json!({"id": n, "name": "Signs"})).expect("a layer")
}

#[test]
fn a_path_cut_by_its_layer_takes_the_tab_of_one_joined_to_it() {
    for nodes in [false, true] {
        let mut d = doc();
        let a = cut(&mut d, Contour::new([200.0, 0.0]).line([220.0, 0.0]));
        let c = Contour::new([220.0, 0.0])
            .line([220.0, 20.0])
            .line([200.0, 0.0]);
        let b = cut(&mut d, c);
        crate::commands::run(&mut d, None, |d| {
            d.layers.push(layer(5));
            d.ops[0].p.layers = vec![LayerId::from_wire(5)];
            let l = d.loops.iter_mut().find(|l| l.id == a).expect("there");
            (l.lay, l.ops) = (Some(LayerId::from_wire(5)), vec![]);
        })
        .expect("sets up");
        put_tabs(&mut d, 0, b, &[[220.0, 7.0]]);
        d.set_selection(Selection::from([a, b]));
        if nodes {
            curves::join_nodes(&mut d, (a, 1), (b, 0), JoinEnds::Line).expect("joins");
        } else {
            join::join_paths(&mut d).expect("joins");
        }
        assert!(d.data().loops.iter().all(|l| l.id != b));
        let after = tab_places(&d, 0, a);
        assert!(after.len() == 1 && apart(after[0], [220.0, 7.0]) < 1e-9);
        assert_eq!(d.data().cut_by(shape(&d, a)), vec![op1()]);
    }
}

#[test]
fn shapes_changed_in_turn_in_one_drag_each_count_from_its_beginning() {
    // the corner goes down past the bottom edge and back, so that two edges lie on each other on the way
    let mut d = doc();
    let at = [
        rect([200.0, 0.0], [240.0, 20.0]),
        rect([300.0, 0.0], [340.0, 20.0]),
    ];
    let ids = at.clone().map(|c| cut(&mut d, c));
    for (id, x) in ids.iter().zip([240.0, 340.0]) {
        put_tabs(&mut d, 0, *id, &[[x, 10.0]]);
    }
    let corner = BTreeSet::from([2]);
    let mut frames = 0;
    for (x, y) in [
        (0.0, -15.0),
        (0.0, -20.0),
        (-30.0, -21.0),
        (-30.0, -20.0),
        (0.0, 10.0),
    ] {
        for (id, c) in ids.iter().zip(&at) {
            if let Ok(c) = c.with_nodes_moved(&corner, [x, y]) {
                curves::set_contour(&mut d, *id, c, true).expect("a frame");
                frames += 1;
            }
        }
    }
    d.end_continuous();
    assert!(frames >= 8, "{frames} frames");
    for (id, x) in ids.iter().zip([240.0, 340.0]) {
        let after = tab_places(&d, 0, *id);
        // the middle of the side, which is 30 mm long now
        assert!(
            after.len() == 1 && apart(after[0], [x, 15.0]) < 1e-9,
            "{after:?}"
        );
    }
}

#[test]
fn the_points_of_a_polyline_leave_its_tabs_on_their_edges() {
    let mut d = doc();
    let id = cut(&mut d, rect([200.0, 0.0], [240.0, 20.0]));
    curves::convert_to_polylines(&mut d, &Selection::from([id])).expect("converts");
    put_tabs(&mut d, 0, id, &[[210.0, 0.0], [240.0, 5.0]]);
    let corner = BTreeSet::from([2]);
    for _ in 0..20 {
        let step = |l: &mut LoopData| shapes::move_points(l, &corner, 2.0, 1.0);
        drawing::edit_points(&mut d, id, true, step).expect("a frame");
    }
    d.end_continuous();
    let same = |d: &Document| {
        let after = tab_places(d, 0, id);
        // a quarter of the side from (240, 0) to (280, 40)
        after.len() == 2
            && apart(after[0], [210.0, 0.0]) < 1e-9
            && apart(after[1], [250.0, 10.0]) < 1e-9
    };
    assert!(same(&d), "{:?}", tab_places(&d, 0, id));
    let add = |l: &mut LoopData| {
        shapes::insert_point(l, [260.0, 20.0], 0.5).expect("adds");
    };
    drawing::edit_points(&mut d, id, false, add).expect("adds");
    assert_eq!(shape(&d, id).pts.len(), 10);
    assert!(same(&d), "{:?}", tab_places(&d, 0, id));
    // without the top left corner the box is the same, without the far one it is not
    let gone = |l: &mut LoopData| assert!(shapes::delete_points(l, &BTreeSet::from([3])));
    drawing::edit_points(&mut d, id, false, gone).expect("deletes");
    assert_eq!(shapes::bbox(shape(&d, id)).expect("a box")[2], 260.0);
    assert!(same(&d), "{:?}", tab_places(&d, 0, id));
}

#[test]
fn joints_fitted_afresh_leave_the_tabs_at_their_places() {
    let drawn = crate::svg::import(include_bytes!(
        "../../../tests/fixtures/fit_joints/box-3mm.svg"
    ));
    let tidy = crate::cleanup::Options {
        join: true,
        duplicates: true,
        tiny: true,
        tol: 0.05,
    };
    let mut loops = crate::cleanup::clean(&drawn.expect("a drawing").loops, None, tidy).0;
    loops.retain(|l| l.closed());
    let mut d = doc();
    let ids: Vec<ObjectId> = crate::commands::run(&mut d, None, |d| {
        let own = loops.into_iter().map(|mut l| {
            (l.id, l.ops) = (crate::ids::fresh(d), vec![op1()]);
            d.loops.push(l);
            d.loops[d.loops.len() - 1].id
        });
        own.collect()
    })
    .expect("adds")
    .value;
    let sel: Selection = ids.iter().copied().collect();
    let p = |mm| {
        let target = fit_joints::Target::Fixed(mm);
        let group = fit_joints::SetGroup {
            target,
            ..Default::default()
        };
        fit_joints::FitParams {
            groups: vec![group],
            ..Default::default()
        }
    };
    let o = fit_joints::fit_selection(&mut d, &sel, &p(3.0)).expect("runs");
    let key = o.value.expect("fits").key;
    const AT: [f64; 6] = [0.03, 0.1, 0.22, 0.35, 0.6, 0.8];
    for id in &ids {
        let l = shape(&d, *id);
        let at = AT.map(|f| shapes::places::point_round(l, f).expect("closed"));
        put_tabs(&mut d, 0, *id, &at);
    }
    let before = d.data().clone();
    let o = fit_joints::fit_afresh(&mut d, key, &p(4.0)).expect("runs");
    assert!(o.value.is_ok(), "{:?}", o.value);
    let mut moved = 0;
    for id in &ids {
        let old = before.loops.iter().find(|l| l.id == *id).expect("there");
        let new = shape(&d, *id);
        for (k, p) in tab_places(&d, 0, *id).iter().enumerate() {
            let was = shapes::places::point_round(old, AT[k]).expect("closed");
            assert!(apart(on(new, *p), *p) < 1e-6, "{p:?} is off");
            // the joints became 1 mm deeper, and a tab at the end of one goes with it
            assert!(apart(was, *p) < 1.5, "{was:?} {p:?}");
            moved += usize::from(apart(was, *p) > 0.1);
        }
        assert_eq!(tab_places(&d, 0, *id).len(), AT.len());
    }
    assert!(moved > 0, "no tab was on a joint");
}

mod duplicates;
mod overlaps;
mod random;
