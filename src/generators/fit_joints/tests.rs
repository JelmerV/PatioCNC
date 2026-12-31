//! Fit joints J4, inside the crate: the record keeps the settings it was given, the frame is found for a move, a turn and a
//! mirror and not for a stretched set, the set reads the stock only while a group follows it, undo and redo never fit again,
//! idle follows run nothing, and a set the fit cannot recognise, or whose features are refused, says so.
use std::sync::atomic::AtomicBool;

use super::*;
use crate::commands::fit_joints::fit_selection;
use crate::commands::project::set_stock;
use crate::document::Document;
use crate::generators::{follow, Limits, Touched, REGISTRY};
use crate::history::Scope;
use crate::selection::Selection;
use crate::settings::{FieldContext, FieldValue};
use crate::tools::{boxes, ShapeTool, ToolContext};

fn runs() -> usize {
    RUNS.with(std::cell::Cell::get)
}

/// A box 160 × 120 × 100 from the Box tool for 6 mm stock, fingers 12 mm wide, and a loose square.
fn box_doc() -> Document {
    let mut f = crate::shapes::blank_project();
    f.data.loops.clear();
    f.data.stock.t = 6.0;
    f.data.stock.w = 1200.0;
    f.data.stock.h = 1200.0;
    let mut doc = Document::new(f, String::new());
    let mut v = Values::defaults(boxes::BOX.descriptor().fields);
    let ctx = FieldContext::default();
    for (k, x) in [
        (boxes::WIDTH, 160.0),
        (boxes::DEPTH, 120.0),
        (boxes::HEIGHT, 100.0),
        (boxes::FINGER, 12.0),
    ] {
        v.set(k, FieldValue::Length(x), &ctx).unwrap();
    }
    let plan = boxes::BOX.plan(&ToolContext::of(&doc), &v).unwrap();
    crate::commands::tools::commit(&mut doc, &plan).unwrap();
    crate::commands::modify::add_shape(
        &mut doc,
        crate::shapes::new_rect([-50.0, -50.0], [-40.0, -40.0], 0.0, None),
    )
    .unwrap();
    doc
}

/// The box fitted with `p`; its group.
fn fitted(doc: &mut Document, p: &FitParams) -> i64 {
    let d = doc.data();
    let sel: Selection = d.loops[..d.loops.len() - 1].iter().map(|l| l.id).collect();
    let r = fit_selection(doc, &sel, p).unwrap().value.unwrap();
    r.key
}

fn record(d: &ProjectData, key: i64) -> Option<&FitRecord> {
    match &d.groups.iter().find(|g| g.id == key)?.generated {
        Some(Generated::FitJoints(r)) => Some(r),
        _ => None,
    }
}

fn thickness(doc: &mut Document, t: f64) -> Option<String> {
    let mut s = doc.data().stock.clone();
    s.t = t;
    set_stock(doc, s, false).unwrap().value
}

#[test]
fn a_record_keeps_the_settings_it_was_given() {
    let mut overrides = BTreeMap::new();
    overrides.insert(
        u64::MAX - 5,
        Override {
            off: true,
            ..Override::default()
        },
    );
    overrides.insert(
        7,
        Override {
            off: false,
            on: true,
            fit: Some(Fit::Custom(0.05)),
            width_anchor: Some(WidthAnchor::Left),
            depth_anchor: Some(DepthAnchor::KeepInside),
        },
    );
    let p = FitParams {
        design_mm: Some(3.0),
        groups: vec![
            SetGroup::default(),
            SetGroup {
                target: Target::Fixed(4.5),
                fit: Fit::Loose,
                width_anchor: WidthAnchor::Right,
                depth_anchor: DepthAnchor::KeepInside,
                depth_offset_mm: 0.2,
            },
        ],
        overrides,
    };
    let rec = with_params(
        &FitRecord {
            v: 1,
            design: Vec::new(),
            design_mm: None,
            groups: Vec::new(),
            overrides: Vec::new(),
            t: 6.0,
            last: Vec::new(),
        },
        &p,
    );
    assert_eq!(params_of(&rec), p);
    assert!(p.follows_stock());
    let json = serde_json::to_value(Generated::FitJoints(rec.clone())).unwrap();
    assert_eq!(json["kind"], "fit_joints");
    assert_eq!(
        json["groups"][0],
        serde_json::json!({"fit": "snug", "width": "centre", "depth": "keep_outside"})
    );
    assert_eq!(json["groups"][1]["target_mm"], 4.5);
    assert_eq!(json["groups"][1]["fit"], "loose");
    assert_eq!(
        json["overrides"][0]["fit"],
        serde_json::json!({"custom": 0.05})
    );
    // the largest keys and fingerprints come back exactly
    let text = serde_json::to_string(&json).unwrap();
    let back: Generated = serde_json::from_str(&text).unwrap();
    assert_eq!(back, Generated::FitJoints(rec));
}

#[test]
fn the_frame_is_found_for_a_move_a_turn_and_a_mirror_and_not_for_a_stretch() {
    let doc = box_doc();
    let last: Vec<LoopData> = doc.data().loops.clone();
    let check = |f: &dyn Fn(&mut LoopData), found: bool| {
        let now: Vec<LoopData> = last
            .iter()
            .map(|l| {
                let mut l = l.clone();
                f(&mut l);
                l
            })
            .collect();
        let refs: Vec<&LoopData> = now.iter().collect();
        let frame = locate(&last, &refs).map(|f| f.0);
        assert_eq!(frame.is_some(), found);
        if let Some(fr) = frame {
            for (a, b) in last.iter().zip(&now) {
                let off = fr
                    .put(a)
                    .iter()
                    .zip(&b.pts)
                    .map(|(p, q)| (p - q).abs())
                    .max();
                assert!(off.is_some_and(|o| o <= 1), "{off:?}");
            }
        }
    };
    check(&|_| {}, true);
    check(&|l| crate::shapes::translate(l, 13.25, -7.0), true);
    check(&|l| crate::shapes::rotate_about(l, 5.0, 5.0, 90.0), true);
    check(&|l| crate::shapes::rotate_about(l, 5.0, 5.0, 123.4), true);
    check(&|l| crate::shapes::mirror_x(l, 30.0), true);
    check(
        &|l| {
            crate::shapes::mirror_y(l, 30.0);
            crate::shapes::rotate_about(l, 0.0, 0.0, 17.0);
        },
        true,
    );
    check(
        &|l| crate::shapes::scale_about(l, 0.0, 0.0, 1.01, 1.0),
        false,
    );
    // the identity is exact
    let refs: Vec<&LoopData> = last.iter().collect();
    let f = locate(&last, &refs).unwrap().0;
    assert_eq!((f.c, f.s, f.mirror, f.reversed), (1.0, 0.0, false, false));
}

#[test]
fn a_set_reads_the_stock_only_while_a_group_follows_it() {
    let mut doc = box_doc();
    let key = fitted(&mut doc, &FitParams::default());
    let d = doc.data();
    let inst = FIT_JOINTS.instances(d, SetScope::Drawing);
    assert_eq!(inst.len(), 1);
    assert_eq!(inst[0].key, key);
    assert_eq!(inst[0].dependencies, [Dependency::StockThickness]);
    assert_eq!(inst[0].group, Some(key));
    assert_eq!(
        inst[0].members.len(),
        d.loops.len() - 1,
        "every plate, not the square"
    );
    assert!(
        d.groups
            .iter()
            .all(|g| !matches!(g.generated, Some(Generated::Box(_)))),
        "the box's plates left it: its group went"
    );
    assert!(d.loops.iter().all(|l| l.fj.is_none()));
    let mut doc = box_doc();
    let fixed = FitParams {
        groups: vec![SetGroup {
            target: Target::Fixed(9.0),
            ..SetGroup::default()
        }],
        ..FitParams::default()
    };
    fitted(&mut doc, &fixed);
    let inst = FIT_JOINTS.instances(doc.data(), SetScope::Drawing);
    assert!(inst[0].dependencies.is_empty());
}

#[test]
fn undo_and_redo_never_fit_again_and_an_idle_follow_runs_nothing() {
    let mut doc = box_doc();
    fitted(&mut doc, &FitParams::default());
    let before = doc.data().clone();
    let n = runs();
    assert_eq!(thickness(&mut doc, 9.0), None);
    assert_eq!(runs(), n + 1, "one set, one run");
    let after = doc.data().clone();
    for _ in 0..3 {
        assert!(doc.undo(Scope::All).is_some_and(|c| c.any()));
        assert_eq!(*doc.data(), before);
        assert!(doc.redo(Scope::All).is_some_and(|c| c.any()));
        assert_eq!(*doc.data(), after);
    }
    assert_eq!(runs(), n + 1, "undo and redo replay the recorded step");
    // nothing touched: nothing runs, nothing changes
    let mut w = after.clone();
    let never = AtomicBool::new(false);
    let done = follow(
        REGISTRY,
        &mut w,
        &Touched::default(),
        &[],
        &never,
        Limits::default(),
    )
    .unwrap();
    assert!(done.ran.is_empty());
    assert_eq!(w, after);
    // asked to follow the thickness it has: it runs and changes nothing
    let done = follow(
        REGISTRY,
        &mut w,
        &Touched::of([Dependency::StockThickness]),
        &[],
        &never,
        Limits::default(),
    )
    .unwrap();
    assert!(done.changed.is_empty() && done.findings.is_empty());
    assert_eq!(w, after);
    // an edit that moves a loose shape stages nothing for the set
    let square = after.loops.last().map(|l| l.id).unwrap();
    let n = runs();
    crate::commands::translate_selection(&mut doc, &Selection::from([square]), 3.0, 0.0).unwrap();
    assert_eq!(runs(), n);
}

#[test]
fn a_set_is_found_by_its_kept_last_shapes_whatever_the_fit_makes_of_the_design_now() {
    // as if another version of the fit had made the set: its members and the record's last shapes agree with each other,
    // but not with what this build makes of the design at that thickness
    let mut doc = box_doc();
    let key = fitted(&mut doc, &FitParams::default());
    let d = doc.data().clone();
    let g = d.groups.iter().find(|g| g.id == key).unwrap().clone();
    let mut rec = record(&d, key).unwrap().clone();
    let mut loops = d.loops.clone();
    let i = loops.iter().position(|l| l.id == rec.last[0].id).unwrap();
    loops[i].pts.moving()[0] += 40;
    rec.last[0].pts[0] += 40;
    let on = points_of_drawn(&loops, &g, &rec).unwrap();
    assert!(on
        .values()
        .all(|on| (0..).zip(on).all(|(k, j)| *j == Some(k))));
    let plan = refit(&loops, &g, &rec, 9.0, None).unwrap();
    assert_eq!(plan.members.len(), rec.design.len(), "fitted again");
    // from the design, as a set made by this build: the other version's shapes leave no trace
    let own = refit(&d.loops, &g, record(&d, key).unwrap(), 9.0, None).unwrap();
    assert_eq!(plan, own);
    // moved as a whole it is still found; one member moved alone is a change
    for l in &mut loops {
        crate::shapes::translate(l, 12.5, -3.0);
    }
    assert!(points_of_drawn(&loops, &g, &rec).is_ok());
    crate::shapes::translate(&mut loops[i], 1.0, 0.0);
    assert_eq!(points_of_drawn(&loops, &g, &rec), Err(Lost::Changed));
    let plan = refit(&loops, &g, &rec, 9.0, None).unwrap();
    assert!(plan.members.is_empty());
    assert_eq!(plan.group.map(|g| g.generated), Some(None), "detached");
}

#[test]
fn refused_features_keep_their_shape_and_the_note_counts_them() {
    // the box's fingers are 12 mm wide: 13 mm deep notches leave webs too short for the moves at the corners
    let mut doc = box_doc();
    let key = fitted(&mut doc, &FitParams::default());
    let note = thickness(&mut doc, 40.0);
    let d = doc.data();
    let rec = record(d, key).unwrap();
    let (_, out) = fit(&design_of(rec), &params_of(rec), 40.0);
    let refused = out
        .outcomes
        .iter()
        .filter(|o| matches!(o, Outcome::Refused { .. }))
        .count();
    assert!(refused > 0, "{:?}", out.outcomes);
    assert_eq!(rec.t, 40.0, "the rest is fitted");
    let note = note.unwrap_or_default();
    assert!(
        note.contains(&format!("{refused} joint features could not be fitted")),
        "{note}"
    );
}

#[test]
fn a_thickness_drag_fits_once_a_frame_and_gives_what_fits_without_the_memo_give() {
    let frames = [6.5, 7.0, 7.5, 8.0, 7.5];
    let adjusts = || memo::ADJUSTS.with(std::cell::Cell::get);
    let detections = || memo::DETECTIONS.with(std::cell::Cell::get);
    let mut doc = box_doc();
    fitted(&mut doc, &FitParams::default());
    memo::clear();
    let (a, d) = (adjusts(), detections());
    let mut kept = Vec::new();
    for t in frames {
        assert_eq!(thickness(&mut doc, t), None);
        kept.push(doc.data().clone());
    }
    // at most one more: finding the set the first time
    assert!(adjusts() - a <= frames.len() + 1, "{}", adjusts() - a);
    assert!(detections() - d <= 1, "the design is detected once");
    // the same shapes and records as when nothing is kept between the frames
    let mut doc = box_doc();
    let key = fitted(&mut doc, &FitParams::default());
    for (t, want) in frames.iter().zip(&kept) {
        memo::clear();
        assert_eq!(thickness(&mut doc, *t), None);
        assert_eq!(doc.data().loops, want.loops, "{t}");
        assert_eq!(doc.data().groups, want.groups, "{t}");
    }
    // a change to a member between two frames is still noticed
    let one = doc.data().loops[1].id;
    crate::commands::edit_shapes(&mut doc, None, &Selection::from([one]), false, |l| {
        l.pts.moving()[1] += 700
    })
    .unwrap();
    let note = thickness(&mut doc, 8.0);
    assert!(note.is_some_and(|n| n.contains("changed since")));
    assert_eq!(record(doc.data(), key), None);
}

#[test]
fn a_record_with_a_design_that_cannot_be_read_is_never_fitted_and_nothing_panics() {
    let mut doc = box_doc();
    let key = fitted(&mut doc, &FitParams::default());
    let d = doc.data().clone();
    let g = d.groups.iter().find(|g| g.id == key).unwrap().clone();
    let rec = record(&d, key).unwrap().clone();
    let sel: Selection = d.loops.iter().map(|l| l.id).collect();
    type Damage = fn(&mut FitRecord);
    let unreadable: [(&str, Damage); 7] = [
        ("odd-length points", |r| {
            r.design[0].pts.pop();
        }),
        ("no points", |r| r.design[1].pts.clear()),
        ("two points", |r| r.design[0].pts.truncate(4)),
        ("no shapes", |r| r.design.clear()),
        ("every shape empty", |r| {
            r.design.iter_mut().for_each(|s| s.pts.clear())
        }),
        ("no last shapes", |r| r.last.clear()),
        ("last shapes for other ids", |r| r.last.reverse()),
    ];
    for (name, damage) in unreadable {
        let mut r = rec.clone();
        damage(&mut r);
        assert!(!sound(&r), "{name}");
        let e = refit(&d.loops, &g, &r, 9.0, None);
        assert!(matches!(e, Err(RegenError::Unfit(_))), "{name}: {e:?}");
        assert_eq!(
            points_of_drawn(&d.loops, &g, &r),
            Err(Lost::Unreadable),
            "{name}"
        );
        // what the window and the overlay ask, and a new set made of these shapes
        let mut w = d.clone();
        let i = w.groups.iter().position(|x| x.id == key).unwrap();
        w.groups[i].generated = Some(Generated::FitJoints(r));
        assert!(
            crate::tools::fit_joints::found(&w, &sel, None).is_none(),
            "{name}"
        );
        let shapes: Vec<&LoopData> = w.loops.iter().collect();
        let s = seed(&w.loops, &w.groups, &shapes);
        assert_eq!(s.changed, rec.design.len(), "{name}: taken as they are");
    }
    // readable but degenerate or disagreeing data: no panic; fitted, detached or refused, never half done
    let odd: [(&str, Damage); 3] = [
        ("a shape of one point three times", |r| {
            r.design[0].pts = vec![5, 5, 5, 5, 5, 5];
        }),
        ("a shape on one line", |r| {
            r.design[0].pts = vec![0, 0, 1000, 0, 2000, 0, 3000, 0];
        }),
        ("last shapes of odd length", |r| {
            r.last[0].pts.pop();
        }),
    ];
    for (name, damage) in odd {
        let mut r = rec.clone();
        damage(&mut r);
        match refit(&d.loops, &g, &r, 9.0, None) {
            Ok(plan) => assert!(
                plan.members.len() == rec.design.len()
                    || (plan.members.is_empty() && plan.group.is_some()),
                "{name}: {plan:?}"
            ),
            Err(e) => assert!(matches!(e, RegenError::Unfit(_)), "{name}: {e:?}"),
        }
        let _ = points_of_drawn(&d.loops, &g, &r);
    }
}

/// A fitted set of curve shapes (curves everywhere AC2a) is what the same set of polylines is, and its shapes stay curves.
#[test]
fn a_set_of_curves_is_fitted_as_the_same_polylines_are() {
    let mut docs = [box_doc(), box_doc()];
    for doc in &mut docs {
        // plates with a mortise, one of them with round corners, among the plates of the box
        for (x, r) in [(300.0, 0.0), (500.0, 7.0)] {
            for (a, b, r) in [
                ([x, 0.0], [x + 100.0, 60.0], r),
                ([x + 30.0, 30.0], [x + 50.0, 36.0], 0.0),
            ] {
                let l = crate::shapes::new_rect(a, b, r, None);
                crate::commands::modify::add_shape(doc, l).unwrap();
            }
        }
        let n = doc.data().loops.len();
        crate::commands::run(doc, None, |d| d.loops.swap(12 % n, n - 1)).unwrap();
    }
    let all: Selection = docs[1].data().loops.iter().map(|l| l.id).collect();
    crate::commands::run(&mut docs[1], None, |d| {
        d.groups.clear();
        for l in &mut d.loops {
            l.grp = None;
            l.lift_native().unwrap();
        }
    })
    .unwrap();
    let p = FitParams::default();
    let keys = docs
        .each_mut()
        .map(|doc| fit_selection(doc, &all, &p).unwrap().value.unwrap());
    assert_eq!(keys[0].features, keys[1].features);
    let round = |l: &LoopData| crate::shapes::corner_radius(l).is_some_and(|r| r > 0.0);
    let same = |docs: &[Document; 2], what: &str| {
        let [old, new] = docs.each_ref().map(|d| &d.data().loops);
        for (o, n) in old.iter().zip(new) {
            assert!(n.is_native(), "{what}: {} is a polyline", n.id);
            assert_eq!(
                crate::shapes::drawn_as(o),
                crate::shapes::drawn_as(n),
                "{what}"
            );
            if !round(o) {
                assert_eq!(o.pts, n.pts, "{what}: shape {}", o.id);
            }
        }
    };
    same(&docs, "fitted");
    for doc in &mut docs {
        assert_eq!(thickness(doc, 9.0), None);
    }
    same(&docs, "thicker");
    for doc in &mut docs {
        crate::commands::scripted::run(doc, None, |d| {
            crate::shapes::mirror_selection(&mut d.loops, &mut d.ops, &all, true);
        })
        .unwrap();
        assert_eq!(thickness(doc, 6.0), None);
    }
    // the mirrored ones run the same way, a curve from its first node and a polyline from its last point
    let sorted = |l: &LoopData| {
        let mut v: Vec<_> = l.pts.chunks_exact(2).map(<[i64]>::to_vec).collect();
        v.sort_unstable();
        v
    };
    let [old, new] = docs.each_ref().map(|d| &d.data().loops);
    for (o, n) in old.iter().zip(new) {
        assert!(n.is_native());
        if !round(o) {
            assert_eq!(sorted(o), sorted(n), "mirrored: shape {}", o.id);
        }
    }
    let kept = docs[1].data().groups.iter().any(|g| g.generated.is_some());
    assert!(kept, "the set is still one");
}
