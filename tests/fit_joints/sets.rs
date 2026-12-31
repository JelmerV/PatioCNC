//! Fit joints J4: fitted sets through the public commands. A thickness change fits a set again from its drawn design in
//! one undo step, ids kept; a round trip gives the drawing back; a whole-set move, turn or mirror keeps the set, a hand edit
//! detaches it; a set fitted to a fixed thickness ignores the stock; idle follows and unrelated edits fit nothing; the record
//! survives a save and a load; a copy of the set is loose shapes.
use patiocnc_core::commands::fit_joints::{
    fit_selection, refit_set, selected_fit_set, FitParams, SetGroup, Target,
};
use patiocnc_core::commands::project::set_stock;
use patiocnc_core::commands::{edit_shapes, modify, parts, translate_selection};
use patiocnc_core::document::Document;
use patiocnc_core::fit_joints::{Fit, Settings};
use patiocnc_core::generators::fit_joints::design_of;
use patiocnc_core::generators::SetScope;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{FitRecord, Generated, LoopData, ProjectData};
use patiocnc_core::selection::Selection;
use patiocnc_core::{fit_joints, load_project, save_project, shapes};

use super::{box_loops, imported};

/// A project with `loops` (and a loose square beside them) on stock `t` mm thick.
fn doc_of(loops: Vec<LoopData>, t: f64) -> Document {
    let mut f = shapes::blank_project();
    f.data.loops = loops;
    f.data.loops.push(shapes::new_rect(
        [-100.0, -100.0],
        [-90.0, -90.0],
        0.0,
        None,
    ));
    f.data.stock.t = t;
    f.data.stock.w = 1200.0;
    f.data.stock.h = 1200.0;
    patiocnc_core::ids::normalize(&mut f.data);
    Document::new(f, String::new())
}

/// Every shape but the loose square (the last one).
fn design_sel(d: &ProjectData) -> Selection {
    d.loops[..d.loops.len() - 1].iter().map(|l| l.id).collect()
}

fn params(fit: Fit, target: Target) -> FitParams {
    FitParams {
        groups: vec![SetGroup {
            target,
            fit,
            ..SetGroup::default()
        }],
        ..FitParams::default()
    }
}

/// The design fitted for the stock with `fit`; the set's group.
fn fitted(doc: &mut Document, fit: Fit, target: Target) -> i64 {
    let sel = design_sel(doc.data());
    let o = fit_selection(doc, &sel, &params(fit, target)).unwrap();
    let report = o.value.unwrap();
    assert!(report.features > 0 && report.refused == 0, "{report:?}");
    report.key
}

fn record(d: &ProjectData, key: i64) -> Option<&FitRecord> {
    match &d.groups.iter().find(|g| g.id == key)?.generated {
        Some(Generated::FitJoints(r)) => Some(r),
        _ => None,
    }
}

fn members(d: &ProjectData, key: i64) -> Vec<&LoopData> {
    d.loops.iter().filter(|l| l.grp == Some(key)).collect()
}

fn pts(d: &ProjectData, key: i64) -> Vec<Vec<i64>> {
    members(d, key).iter().map(|l| l.pts.to_vec()).collect()
}

fn ids(d: &ProjectData) -> Vec<ObjectId> {
    d.loops.iter().map(|l| l.id).collect()
}

fn thickness(doc: &mut Document, t: f64) -> Option<String> {
    let mut s = doc.data().stock.clone();
    s.t = t;
    set_stock(doc, s, false).unwrap().value
}

/// The document of `doc` with the members of set `key` given what a refit must keep: each a name, a start point and the
/// first operation; the first one locked, the second hidden, and a tab on the first.
fn decorated(doc: &Document, key: i64) -> Document {
    let mut f = doc.file().clone();
    let op = patiocnc_core::ids::OperationId::from_wire(1).unwrap();
    let tool = f.data.tools[0].id.clone();
    f.data.ops.push(patiocnc_core::model::Operation {
        id: op,
        name: String::new(),
        p: shapes::default_op_params(&tool),
    });
    let mut first = None;
    for (k, l) in f
        .data
        .loops
        .iter_mut()
        .filter(|l| l.grp == Some(key))
        .enumerate()
    {
        l.name = format!("Part {k}");
        l.start = shapes::places::round(l, 0.25 + k as f64 / 100.0);
        l.ops = vec![op];
        l.lock = k == 0;
        l.hide = k == 1;
        first.get_or_insert(l.id);
    }
    f.data.ops[0].p.tab_pts = Some(vec![patiocnc_core::model::TabPt {
        s: first.unwrap(),
        place: patiocnc_core::model::Place::new(1, 0.5),
    }]);
    let doc = Document::new(f, String::new());
    let kept = kept_of(doc.data(), key);
    assert!(kept
        .0
        .iter()
        .all(|m| !m.0.is_empty() && m.3.is_some() && !m.4.is_empty()));
    assert!(kept.0[0].1 && kept.0[1].2 && kept.1.is_some(), "{kept:?}");
    doc
}

type Kept = (
    String,
    bool,
    bool,
    Option<patiocnc_core::model::Place>,
    Vec<patiocnc_core::ids::OperationId>,
    Option<i64>,
);

/// What a refit must leave alone: each member's name, lock, hidden flag, start, operations and array, and the tabs.
fn kept_of(d: &ProjectData, key: i64) -> (Vec<Kept>, Option<Vec<patiocnc_core::model::TabPt>>) {
    (
        members(d, key)
            .iter()
            .map(|l| {
                (
                    l.name.clone(),
                    l.lock,
                    l.hide,
                    l.start,
                    l.ops.clone(),
                    l.arr,
                )
            })
            .collect(),
        d.ops[0].p.tab_pts.clone(),
    )
}

/// The design thickness detection finds in the set's shapes.
fn design_mm(d: &ProjectData, key: i64) -> f64 {
    let loops: Vec<LoopData> = members(d, key).into_iter().cloned().collect();
    let a = fit_joints::analyse(&loops, &Settings::default());
    a.thickness.groups[0].design
}

#[test]
fn a_thickness_change_refits_from_the_drawing_in_one_step_and_back_gives_the_drawing() {
    for (name, loops, t) in [
        ("box-3mm.svg", imported("box-3mm.svg"), 3.0),
        ("egg-crate-3mm.dxf", imported("egg-crate-3mm.dxf"), 3.0),
        ("Box tool, 6 mm", box_loops(6.0, 12.0), 6.0),
    ] {
        let mut doc = doc_of(loops, t);
        let drawing: Vec<Vec<i64>> = doc.data().loops.iter().map(|l| l.pts.to_vec()).collect();
        let key = fitted(&mut doc, Fit::Press, Target::Stock);
        // what the person gave the members since: a name, a lock, hidden, a start point, operations and a tab
        let mut doc = decorated(&doc, key);
        let made = doc.data().clone();
        let rec = record(&made, key).unwrap();
        assert_eq!(
            rec.design.iter().map(|s| s.pts.clone()).collect::<Vec<_>>(),
            drawing[..drawing.len() - 1],
            "{name}: the record keeps the drawing"
        );
        let steps = doc.history().undo_len();
        let t2 = t + 1.0;
        assert_eq!(thickness(&mut doc, t2), None, "{name}");
        let d = doc.data().clone();
        assert_eq!(doc.history().undo_len(), steps + 1, "{name}: one step");
        assert_eq!(ids(&d), ids(&made), "{name}: same shapes, same ids");
        assert_ne!(pts(&d, key), pts(&made, key), "{name}");
        assert_eq!(kept_of(&d, key), kept_of(&made, key), "{name}");
        assert!((design_mm(&d, key) - t2).abs() < 0.03, "{name}");
        assert_eq!(record(&d, key).map(|r| r.t), Some(t2));
        // back: the shapes made for the first thickness, exactly; for the samples drawn at it, the drawing
        assert_eq!(thickness(&mut doc, t), None, "{name}");
        assert_eq!(*doc.data(), made, "{name}");
        if name != "egg-crate-3mm.dxf" {
            let back: Vec<Vec<i64>> = doc.data().loops.iter().map(|l| l.pts.to_vec()).collect();
            assert_eq!(back, drawing, "{name}: the drawing again");
        }
        // undo and redo restore each state as recorded
        doc.undo(Scope::All);
        assert_eq!(*doc.data(), d, "{name}");
        doc.undo(Scope::All);
        assert_eq!(*doc.data(), made, "{name}");
        doc.redo(Scope::All);
        assert_eq!(*doc.data(), d, "{name}");
    }
}

#[test]
fn the_egg_crate_record_keeps_the_slot_clean_up_left_wider() {
    // fitting at the design thickness makes the one 3.02 mm slot 3 mm; the record still has it as drawn
    let loops = imported("egg-crate-3mm.dxf");
    let mut doc = doc_of(loops.clone(), 3.0);
    let key = fitted(&mut doc, Fit::Press, Target::Stock);
    let d = doc.data();
    let rec = record(d, key).unwrap();
    let design: Vec<Vec<i64>> = design_of(rec).into_iter().map(|l| l.pts.to_vec()).collect();
    let drawn: Vec<Vec<i64>> = loops.into_iter().map(|l| l.pts.to_vec()).collect();
    assert_eq!(design, drawn);
    let changed = pts(d, key)
        .iter()
        .zip(&drawn)
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(changed, 1);
}

#[test]
fn a_set_moved_turned_or_mirrored_as_a_whole_refits_where_it_stands() {
    type Move = fn(&mut Document, &Selection);
    let cases: [(&str, Move); 5] = [
        ("moved", |doc, sel| {
            translate_selection(doc, sel, 250.0, -40.0).unwrap();
        }),
        ("quarter turn", |doc, sel| {
            modify::rotate(doc, sel, [10.0, 20.0], 90.0).unwrap();
        }),
        ("turned 37°", |doc, sel| {
            modify::rotate(doc, sel, [10.0, 20.0], 37.0).unwrap();
        }),
        ("mirrored", |doc, sel| {
            modify::mirror(doc, sel, true).unwrap();
        }),
        ("mirrored twice and turned", |doc, sel| {
            modify::mirror(doc, sel, true).unwrap();
            modify::mirror(doc, sel, false).unwrap();
            modify::rotate(doc, sel, [0.0, 0.0], 200.0).unwrap();
        }),
    ];
    for (name, apply) in cases {
        let mut doc = doc_of(imported("box-3mm.svg"), 3.0);
        let key = fitted(&mut doc, Fit::Snug, Target::Stock);
        let sel = design_sel(doc.data());
        apply(&mut doc, &sel);
        let placed = doc.data().clone();
        assert_eq!(thickness(&mut doc, 4.0), None, "{name}");
        let d = doc.data().clone();
        assert!(record(&d, key).is_some(), "{name}: still a fitted set");
        assert_eq!(ids(&d), ids(&placed), "{name}");
        assert!((design_mm(&d, key) - 4.0).abs() < 0.03, "{name}");
        // where it stands: the same shapes as the set fitted first and then moved the same way (keep outside keeps the
        // outer size, so a mirror about the set's centre is about the same centre), within the rounding of the turn
        let mut other = doc_of(imported("box-3mm.svg"), 3.0);
        fitted(&mut other, Fit::Snug, Target::Stock);
        thickness(&mut other, 4.0);
        apply(&mut other, &sel);
        assert!(off_by(&d, other.data(), key) <= 2, "{name}");
        // and back: where it was, as it was (within a µm for a turn by an angle that is not square)
        thickness(&mut doc, 3.0);
        assert!(off_by(doc.data(), &placed, key) <= 1, "{name}");
    }
}

/// A curve in the set that no joint is on is not made again from its points: the exact curve moves with the set.
#[test]
fn a_curve_without_a_joint_stays_that_curve_when_its_moved_set_is_fitted_again() {
    let mut loops = imported("box-3mm.svg");
    let b = shapes::bbox(&loops[0]).unwrap();
    let centre = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let circle = shapes::Drawing::Circle {
        centre,
        radius: 4.0,
    };
    loops.push(circle.shape().unwrap());
    let mut doc = doc_of(loops, 3.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let sel = design_sel(doc.data());
    translate_selection(&mut doc, &sel, 250.0, -40.0).unwrap();
    let drawn = |doc: &Document| members(doc.data(), key).last().copied().unwrap().clone();
    let was = drawn(&doc);
    assert!(was.primitive().is_some());
    assert_eq!(thickness(&mut doc, 4.0), None);
    assert!(record(doc.data(), key).is_some());
    let now = drawn(&doc);
    assert_eq!((&now.cv, &now.pts), (&was.cv, &was.pts));
    assert_eq!(now.primitive(), was.primitive());
}

/// The largest difference (µm) between the members of set `key` in `a` and in `b`, point by point; `i64::MAX` when their
/// points do not pair up.
fn off_by(a: &ProjectData, b: &ProjectData, key: i64) -> i64 {
    let (a, b) = (members(a, key), members(b, key));
    if a.len() != b.len() || a.iter().zip(&b).any(|(x, y)| x.pts.len() != y.pts.len()) {
        return i64::MAX;
    }
    a.iter()
        .zip(&b)
        .flat_map(|(x, y)| x.pts.iter().zip(&y.pts).map(|(p, q)| (p - q).abs()))
        .max()
        .unwrap_or(0)
}

#[test]
fn a_hand_edit_of_one_member_detaches_the_set_with_a_note() {
    let mut doc = doc_of(imported("box-3mm.svg"), 3.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let one = members(doc.data(), key)[2].id;
    edit_shapes(&mut doc, None, &Selection::from([one]), false, |l| {
        l.pts.moving()[0] += 2000
    })
    .unwrap();
    let edited = doc.data().clone();
    let note = thickness(&mut doc, 4.0);
    assert_eq!(
        note.as_deref(),
        Some("A fitted set of 6 shapes was changed since it was fitted: its joints were not fitted again.")
    );
    let d = doc.data();
    assert_eq!(record(d, key), None, "detached");
    assert_eq!(d.loops, edited.loops, "the shapes stay as they are");
    // for good: the next change leaves them alone
    assert_eq!(thickness(&mut doc, 6.0), None);
    assert_eq!(doc.data().loops, edited.loops);
    // one member moved alone is a hand edit too: only the whole set may move
    let mut doc = doc_of(imported("box-3mm.svg"), 3.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let one = members(doc.data(), key)[0].id;
    translate_selection(&mut doc, &Selection::from([one]), 20.0, 0.0).unwrap();
    assert!(thickness(&mut doc, 4.0).is_some());
    assert_eq!(record(doc.data(), key), None);
}

#[test]
fn a_set_fitted_to_a_fixed_thickness_ignores_the_stock() {
    let mut doc = doc_of(imported("egg-crate-3mm.dxf"), 3.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Fixed(4.0));
    let made = doc.data().clone();
    assert!((design_mm(&made, key) - 4.1).abs() < 0.03);
    let steps = doc.history().undo_len();
    assert_eq!(thickness(&mut doc, 6.0), None);
    assert_eq!(doc.data().loops, made.loops, "the stock does not reach it");
    assert_eq!(record(doc.data(), key), record(&made, key));
    assert_eq!(doc.history().undo_len(), steps + 1, "the stock alone");
}

#[test]
fn no_edit_or_an_unrelated_one_fits_nothing() {
    let mut doc = doc_of(imported("box-3mm.svg"), 3.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let made = doc.data().clone();
    let steps = doc.history().undo_len();
    // the same thickness again: nothing
    assert_eq!(thickness(&mut doc, 3.0), None);
    assert_eq!(doc.history().undo_len(), steps);
    // the loose square moved: the set stays as it is
    let square = made.loops.last().map(|l| l.id).unwrap();
    translate_selection(&mut doc, &Selection::from([square]), 5.0, 5.0).unwrap();
    assert_eq!(pts(doc.data(), key), pts(&made, key));
    assert_eq!(record(doc.data(), key), record(&made, key));
}

#[test]
fn new_settings_refit_the_set_in_one_step_and_are_kept() {
    let mut doc = doc_of(imported("egg-crate-3mm.dxf"), 4.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let sel: Selection = members(doc.data(), key).iter().map(|l| l.id).collect();
    let (k, p) = selected_fit_set(doc.data(), &sel).unwrap();
    assert_eq!(k, key);
    assert_eq!(p.groups.len(), 1);
    assert_eq!(p.groups[0].fit, Fit::Snug);
    let before = doc.data().clone();
    let steps = doc.history().undo_len();
    let loose = params(Fit::Loose, Target::Stock);
    assert_eq!(
        refit_set(&mut doc, SetScope::Drawing, key, &loose)
            .unwrap()
            .value,
        None
    );
    assert_eq!(doc.history().undo_len(), steps + 1);
    let d = doc.data();
    assert!((design_mm(d, key) - 4.4).abs() < 0.03);
    assert_eq!(ids(d), ids(&before));
    assert_eq!(selected_fit_set(d, &sel).map(|(_, p)| p), Some(loose));
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before);
    // a loose shape, or shapes of two sets, are not a fitted set
    let square = before.loops.last().map(|l| l.id).unwrap();
    assert_eq!(selected_fit_set(&before, &Selection::from([square])), None);
}

#[test]
fn the_record_survives_a_save_and_a_load_and_a_project_without_one_saves_as_before() {
    let mut doc = doc_of(imported("box-3mm.svg"), 3.0);
    let plain = save_project(doc.file()).unwrap();
    assert!(!plain.contains("fit_joints"));
    let key = fitted(&mut doc, Fit::Slip, Target::Stock);
    thickness(&mut doc, 4.0);
    let s = save_project(doc.file()).unwrap();
    assert!(
        s.contains("\"kind\": \"fit_joints\"") || s.contains("\"kind\":\"fit_joints\""),
        "{}",
        &s[..200]
    );
    let back = load_project(&s).unwrap();
    assert_eq!(record(&back.data, key), record(doc.data(), key));
    assert_eq!(save_project(&back).unwrap(), s, "byte-identical");
    // and it follows after the load
    let mut doc = Document::new(back, String::new());
    assert_eq!(thickness(&mut doc, 3.0), None);
    assert!((design_mm(doc.data(), key) - 3.0).abs() < 0.03);
    assert_eq!(record(doc.data(), key).map(|r| r.t), Some(3.0));
}

#[test]
fn a_copy_of_the_set_is_loose_and_a_part_of_the_whole_set_keeps_the_record() {
    let mut doc = doc_of(imported("box-3mm.svg"), 3.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let sel: Selection = members(doc.data(), key).iter().map(|l| l.id).collect();
    let copies = modify::duplicate(&mut doc, &sel).unwrap().value;
    let d = doc.data();
    assert!(copies
        .iter()
        .all(|id| d.loops.iter().any(|l| l.id == *id && l.grp.is_none())));
    assert!(record(d, key).is_some(), "the original keeps its record");
    // the copies stay as they are at the next thickness; the set follows
    let copy_pts: Vec<Vec<i64>> = d
        .loops
        .iter()
        .filter(|l| copies.contains(&l.id))
        .map(|l| l.pts.to_vec())
        .collect();
    thickness(&mut doc, 4.0);
    let d = doc.data();
    let now: Vec<Vec<i64>> = d
        .loops
        .iter()
        .filter(|l| copies.contains(&l.id))
        .map(|l| l.pts.to_vec())
        .collect();
    assert_eq!(now, copy_pts);
    assert!((design_mm(d, key) - 4.0).abs() < 0.03);
    // a Part made from the whole set keeps it, and follows in the Part
    let mut doc = doc_of(imported("box-3mm.svg"), 3.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let sel: Selection = members(doc.data(), key).iter().map(|l| l.id).collect();
    parts::make_part(&mut doc, &sel).unwrap();
    let part = doc.data().parts[0].clone();
    assert!(part
        .groups
        .iter()
        .any(|g| matches!(g.generated, Some(Generated::FitJoints(_)))));
    thickness(&mut doc, 4.0);
    let now = &doc.data().parts[0];
    assert_ne!(now.loops, part.loops, "fitted again in the Part");
    let a = fit_joints::analyse(&now.loops, &Settings::default());
    assert!((a.thickness.groups[0].design - 4.0).abs() < 0.03);
}

#[test]
fn fitting_a_fitted_set_again_starts_from_its_drawing_and_nothing_is_refused_silently() {
    let drawn: Vec<Vec<i64>> = imported("egg-crate-3mm.dxf")
        .into_iter()
        .map(|l| l.pts.to_vec())
        .collect();
    let mut doc = doc_of(imported("egg-crate-3mm.dxf"), 4.0);
    let first = fitted(&mut doc, Fit::Snug, Target::Stock);
    assert_ne!(pts(doc.data(), first), drawn, "fitted to 4 mm");
    let second = fitted(&mut doc, Fit::Loose, Target::Stock);
    let d = doc.data();
    assert_eq!(first, second, "the set's group stays");
    let design: Vec<Vec<i64>> = record(d, second)
        .unwrap()
        .design
        .iter()
        .map(|s| s.pts.clone())
        .collect();
    assert_eq!(design, drawn, "the design is still the drawing");
    assert!((design_mm(d, second) - 4.4).abs() < 0.03);
    // nothing to fit: a loose square, or nothing, makes no set and says why
    let steps = doc.history().undo_len();
    let square = d.loops.last().map(|l| l.id).unwrap();
    for sel in [Selection::from([square]), Selection::new()] {
        let o = fit_selection(&mut doc, &sel, &FitParams::default()).unwrap();
        assert!(o.value.is_err(), "{:?}", o.value);
    }
    assert_eq!(doc.history().undo_len(), steps);
}

#[test]
fn the_command_refuses_what_the_tool_refuses() {
    use patiocnc_core::tools::fit_joints::FIT_JOINTS;
    use patiocnc_core::tools::{ShapeTool, ToolContext, Unavailable};
    // a locked layer, and a locked drawing (an import's group)
    let lock_layer = |d: &mut ProjectData| {
        d.layers = vec![patiocnc_core::model::Layer {
            id: patiocnc_core::ids::LayerId::FIRST,
            name: "Layer 1".into(),
            color: String::new(),
            hidden: false,
            locked: true,
        }];
    };
    let lock_drawing = |d: &mut ProjectData| {
        d.groups.push(patiocnc_core::model::ShapeGroup {
            id: 7,
            name: "box.svg".into(),
            locked: true,
            text: None,
            linked: None,
            generated: None,
        });
        let n = d.loops.len();
        for l in &mut d.loops[..n - 1] {
            l.grp = Some(7);
        }
    };
    type Lock<'a> = &'a dyn Fn(&mut ProjectData);
    let cases: [(&str, Lock); 2] = [("layer", &lock_layer), ("drawing", &lock_drawing)];
    for (name, lock) in cases {
        let mut f = doc_of(imported("box-3mm.svg"), 3.0).file().clone();
        lock(&mut f.data);
        let mut doc = Document::new(f, String::new());
        let sel = design_sel(doc.data());
        doc.set_selection(sel.clone());
        let tool = FIT_JOINTS.available(&ToolContext::of(&doc));
        let Err(why @ Unavailable::Refused(_)) = tool else {
            panic!("{name}: {tool:?}");
        };
        let before = doc.data().clone();
        let o = fit_selection(&mut doc, &sel, &FitParams::default()).unwrap();
        assert_eq!(o.value, Err(why.message().to_string()), "{name}");
        assert_eq!(*doc.data(), before, "{name}");
        assert_eq!(doc.history().undo_len(), 0, "{name}");
    }
}

/// The design's shapes (all but the loose square) put in a group named `name`; the first `n` of them when given.
fn grouped(doc: &Document, name: &str, n: Option<usize>) -> Document {
    let mut f = doc.file().clone();
    f.data.groups.push(patiocnc_core::model::ShapeGroup {
        id: 7,
        name: name.into(),
        locked: false,
        text: None,
        linked: None,
        generated: None,
    });
    let all = f.data.loops.len() - 1;
    for l in &mut f.data.loops[..n.unwrap_or(all)] {
        l.grp = Some(7);
    }
    Document::new(f, String::new())
}

#[test]
fn a_whole_imported_drawing_stays_its_group_and_a_part_of_one_is_named_after_it() {
    let plain = doc_of(imported("box-3mm.svg"), 4.0);
    // the whole drawing: the group stays, with its id and name, and takes the record
    let mut doc = grouped(&plain, "box-3mm.svg", None);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let d = doc.data();
    assert_eq!(key, 7);
    assert_eq!(d.groups.len(), 1);
    assert_eq!(d.groups[0].name, "box-3mm.svg");
    assert!(record(d, key).is_some());
    assert_eq!(members(d, key).len(), d.loops.len() - 1);
    doc.undo(Scope::All);
    assert_eq!(
        doc.data().groups,
        grouped(&plain, "box-3mm.svg", None).data().groups
    );
    // fitted again as a whole, it is still that group
    doc.redo(Scope::All);
    assert_eq!(fitted(&mut doc, Fit::Loose, Target::Stock), 7);
    assert_eq!(doc.data().groups.len(), 1);
    assert_eq!(doc.data().groups[0].name, "box-3mm.svg");
    // every shape of the design, but the drawing has more (the square too): a new group named after it; the drawing stays
    let mut f = grouped(&plain, "box-3mm.svg", None).file().clone();
    f.data.loops.last_mut().unwrap().grp = Some(7);
    let mut doc = Document::new(f, String::new());
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let d = doc.data();
    assert_ne!(key, 7);
    let names: Vec<&str> = d.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["box-3mm.svg", "box-3mm.svg (fitted)"]);
    assert_eq!(members(d, 7).len(), 1, "the square stays in the drawing");
    assert!(record(d, 7).is_none() && record(d, key).is_some());
    // shapes of the drawing and loose ones together, or loose ones only: "Fit joints"
    for n in [Some(2), Some(0)] {
        let mut doc = grouped(&plain, "box-3mm.svg", n);
        let key = fitted(&mut doc, Fit::Snug, Target::Stock);
        let d = doc.data();
        let g = d.groups.iter().find(|g| g.id == key).unwrap();
        assert_eq!(g.name, "Fit joints", "{n:?}");
        assert!(d
            .groups
            .iter()
            .all(|g| g.id == key || g.id != 7 || n == Some(0)));
    }
}

/// Part of a design selected: the slots still meet slots of the other strips, so they are joints and start on, though
/// one side of the joint has more slots than the other.
#[test]
fn six_of_the_seven_strips_of_an_egg_crate_still_have_their_joints_on() {
    let loops = imported("egg-crate-3mm.dxf");
    let n = loops.len();
    let found = fit_joints::detect(&loops[..n - 1], &Settings::default());
    assert_eq!(found.features.len(), 21);
    assert!(found
        .features
        .iter()
        .all(|f| f.enabled && !f.mates.is_empty()));
    // a strip on its own meets nothing: nothing is on
    let alone = fit_joints::detect(&loops[..1], &Settings::default());
    assert!(!alone.features.is_empty());
    assert!(alone.features.iter().all(|f| !f.enabled));
}

/// One strip on its own: its slots meet nothing, so nothing is fitted until the person switches a slot on; the choice
/// is kept in the record and refits with the stock.
#[test]
fn a_lone_feature_is_fitted_once_switched_on_and_the_choice_is_kept() {
    let loops: Vec<_> = imported("egg-crate-3mm.dxf").into_iter().take(1).collect();
    let found = fit_joints::detect(&loops, &Settings::default());
    let key = found.features[0].key;
    let copies = found.features.iter().filter(|f| f.key == key).count();
    let mut doc = doc_of(loops.clone(), 4.0);
    let sel = design_sel(doc.data());
    let plain = fit_selection(&mut doc, &sel, &params(Fit::Snug, Target::Stock))
        .unwrap()
        .value;
    assert!(
        plain.as_ref().map_or(true, |r| r.adjusted == 0),
        "{plain:?}"
    );
    let mut doc = doc_of(loops, 4.0);
    let mut p = params(Fit::Snug, Target::Stock);
    p.overrides.insert(
        key,
        fit_joints::Override {
            on: true,
            ..Default::default()
        },
    );
    let done = fit_selection(&mut doc, &sel, &p).unwrap().value.unwrap();
    assert_eq!(done.adjusted, copies, "{done:?}");
    let rec = record(doc.data(), done.key).unwrap();
    assert!(rec.overrides.iter().any(|o| o.key == key && o.on && !o.off));
    let json = serde_json::to_string(rec).unwrap();
    assert!(json.contains("\"on\":true"), "{json}");
    // the set follows the stock with the slot still on
    let before = pts(doc.data(), done.key);
    assert_eq!(thickness(&mut doc, 5.0), None);
    assert_ne!(pts(doc.data(), done.key), before);
}

#[test]
fn a_shape_added_to_a_fitted_set_keeps_the_drawing_of_the_others() {
    let loops = imported("egg-crate-3mm.dxf");
    let n = loops.len();
    let drawn: Vec<Vec<i64>> = loops.iter().map(|l| l.pts.to_vec()).collect();
    let key_off = fit_joints::detect(&loops[..n - 1], &Settings::default()).features[0].key;
    let mut doc = doc_of(loops.clone(), 4.0);
    let all = design_sel(doc.data());
    let some: Selection = doc.data().loops[..n - 1].iter().map(|l| l.id).collect();
    // all parts but one, fitted for 4 mm with one feature given a fit of its own (switching a slot off would leave
    // the whole crate as drawn: every slot of it is one joint with that slot, and a joint is fitted or left as one)
    let mut p = params(Fit::Snug, Target::Stock);
    p.overrides.insert(
        key_off,
        fit_joints::Override {
            fit: Some(Fit::Loose),
            ..Default::default()
        },
    );
    let first = fit_selection(&mut doc, &some, &p).unwrap().value.unwrap();
    assert!(first.adjusted > 0, "{first:?}");
    let fitted_pts = pts(doc.data(), first.key);
    assert_ne!(fitted_pts[..], drawn[..n - 1], "slots made wider");
    // what the window starts with for the larger selection: the choices of the set
    let carried = patiocnc_core::commands::fit_joints::carried_overrides(doc.data(), &all);
    assert_eq!(carried, p.overrides);
    // the last part added: the new set's design is the drawing of every part, not the fitted shapes of the first ones
    let both = fit_selection(&mut doc, &all, &p).unwrap().value.unwrap();
    let d = doc.data();
    let rec = record(d, both.key).unwrap();
    let design: Vec<Vec<i64>> = rec.design.iter().map(|s| s.pts.clone()).collect();
    assert_eq!(design, drawn);
    assert_eq!(d.groups.len(), 1, "one set");
    // so a refit to the design thickness with a press fit gives what the drawing fitted so gives
    assert_eq!(thickness(&mut doc, 3.0), None);
    let press = params(Fit::Press, Target::Stock);
    refit_set(&mut doc, SetScope::Drawing, both.key, &press).unwrap();
    let mut fresh = doc_of(loops.clone(), 3.0);
    let want = fitted(&mut fresh, Fit::Press, Target::Stock);
    assert_eq!(pts(doc.data(), both.key), pts(fresh.data(), want));
    // a set moved as a whole is found too: its drawing moves with it
    let mut doc = doc_of(loops.clone(), 4.0);
    let first = fit_selection(&mut doc, &some, &p).unwrap().value.unwrap();
    translate_selection(&mut doc, &all, 25.0, -10.0).unwrap();
    let both = fit_selection(&mut doc, &all, &p).unwrap().value.unwrap();
    let rec = record(doc.data(), both.key).unwrap();
    let moved: Vec<Vec<i64>> = drawn
        .iter()
        .map(|p| {
            p.chunks(2)
                .flat_map(|c| [c[0] + 25_000, c[1] - 10_000])
                .collect()
        })
        .collect();
    let design: Vec<Vec<i64>> = rec.design.iter().map(|s| s.pts.clone()).collect();
    assert_eq!(design, moved);
    // a set changed since it was fitted cannot give its drawing back: its shapes are taken as they are
    let mut doc = doc_of(loops, 4.0);
    let first2 = fit_selection(&mut doc, &some, &p).unwrap().value.unwrap();
    assert_eq!(first2.key, first.key);
    let one = members(doc.data(), first2.key)[0].id;
    edit_shapes(&mut doc, None, &Selection::from([one]), false, |l| {
        l.pts.moving()[0] += 2000
    })
    .unwrap();
    let as_they_are: Vec<Vec<i64>> = doc.data().loops[..n]
        .iter()
        .map(|l| l.pts.to_vec())
        .collect();
    let both = fit_selection(&mut doc, &all, &p).unwrap().value.unwrap();
    let rec = record(doc.data(), both.key).unwrap();
    let design: Vec<Vec<i64>> = rec.design.iter().map(|s| s.pts.clone()).collect();
    assert_eq!(design, as_they_are);
    assert!(
        patiocnc_core::commands::fit_joints::carried_overrides(doc.data(), &Selection::new())
            .is_empty()
    );
}

#[test]
fn a_set_turned_thirty_times_by_odd_angles_still_refits() {
    // each turn rounds every point to a whole µm: the set must still be found where it stands, and not taken for changed
    let mut doc = doc_of(imported("box-3mm.svg"), 3.0);
    let key = fitted(&mut doc, Fit::Snug, Target::Stock);
    let sel = design_sel(doc.data());
    let mut lost_at = None;
    for k in 0..30 {
        let deg = 7.3 + 11.17 * k as f64;
        modify::rotate(&mut doc, &sel, [13.0 + k as f64, -5.5], deg).unwrap();
        let members: Selection = members(doc.data(), key).iter().map(|l| l.id).collect();
        let f = patiocnc_core::tools::fit_joints::found(doc.data(), &members, None).unwrap();
        if f.lost.is_some() && lost_at.is_none() {
            lost_at = Some(k + 1);
        }
    }
    assert_eq!(lost_at, None, "lost after this many turns");
    let turned = doc.data().clone();
    assert_eq!(thickness(&mut doc, 4.0), None);
    assert!(record(doc.data(), key).is_some(), "still a fitted set");
    assert!((design_mm(doc.data(), key) - 4.0).abs() < 0.03);
    // and back: where it stood, within the rounding the turns left in it
    assert_eq!(thickness(&mut doc, 3.0), None);
    assert!(off_by(doc.data(), &turned, key) <= 12);
    // a real change is still one: a point moved by a twentieth of a millimetre
    let one = members(doc.data(), key)[0].id;
    edit_shapes(&mut doc, None, &Selection::from([one]), false, |l| {
        l.pts.moving()[0] += 50
    })
    .unwrap();
    assert!(thickness(&mut doc, 4.0).is_some());
    assert_eq!(record(doc.data(), key), None);
}
