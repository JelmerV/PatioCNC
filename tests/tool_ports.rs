//! Ext 4a: Combine, Fillet and chamfer (with dogbones and picked points), Clean up and Align as registered tools (E2). Each
//! plan commits the same project, selection and undo label as the command the GUI ran before the registry, which these tests
//! keep as the reference; the preview equals the commit, and the contract's new parts (conditional fields, notes, keeping the
//! selection, moves) hold.
use std::collections::BTreeSet;

use patiocnc_core::commands::tools::{commit, commit_at, CommitError};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::joints::{Cut, Relief};
use patiocnc_core::model::{LoopData, ProjectFile, ShapeGroup, TextSpec};
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::{self, BoolOp, CornerKind};
use patiocnc_core::tools::{
    align, clean, combine, corners, find, AfterSelect, PlanEdit, Points, ShapeTool, ToolContext,
    ToolId, ToolPlan, Unavailable,
};

fn op1() -> Option<OperationId> {
    OperationId::from_wire(1)
}

fn with_id(mut l: LoopData, id: u64) -> LoopData {
    l.id = ObjectId::from_wire(id);
    l
}

/// 1, 2: overlapping rectangles (1 in operation 1, with a manual tab); 3: a circle; 4, 5: two pieces of an open outline whose
/// ends meet; 6: a copy of rectangle 2; 7: a triangle that is a letter of a placed text; 8: an L-shaped outline with an inside
/// corner.
fn file() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 200.0;
    d.stock.h = 100.0;
    let tool = d.tools[0].id.clone();
    let mut p = shapes::default_op_params(&tool);
    p.tab_pts = Some(vec![patiocnc_core::model::TabPt {
        s: ObjectId::from_wire(1),
        place: patiocnc_core::model::Place::new(1, 0.5),
    }]);
    d.ops.push(patiocnc_core::model::Operation {
        id: OperationId::from_wire(1).expect("non-zero"),
        name: String::new(),
        p,
    });
    d.oid = 1;
    let poly =
        |pts: &[[f64; 2]], closed: bool| shapes::new_poly(pts, closed, None).expect("a shape");
    let mut letter = poly(&[[150.0, 10.0], [160.0, 10.0], [155.0, 20.0]], true);
    letter.grp = Some(1);
    d.loops = vec![
        with_id(shapes::new_rect([10.0, 10.0], [40.0, 30.0], 0.0, op1()), 1),
        with_id(shapes::new_rect([30.0, 20.0], [60.0, 50.0], 0.0, None), 2),
        with_id(shapes::new_circle([80.0, 40.0], 5.0, None), 3),
        with_id(poly(&[[0.0, 70.0], [20.0, 70.0], [20.0, 90.0]], false), 4),
        with_id(poly(&[[20.0, 90.0], [0.0, 90.0], [0.0, 70.01]], false), 5),
        with_id(shapes::new_rect([30.0, 20.0], [60.0, 50.0], 0.0, None), 6),
        with_id(letter, 7),
        with_id(
            poly(
                &[
                    [100.0, 60.0],
                    [130.0, 60.0],
                    [130.0, 70.0],
                    [110.0, 70.0],
                    [110.0, 90.0],
                    [100.0, 90.0],
                ],
                true,
            ),
            8,
        ),
    ];
    d.groups.push(ShapeGroup {
        id: 1,
        name: "Text: A".into(),
        locked: false,
        linked: None,
        generated: None,
        text: Some(TextSpec {
            content: "A".into(),
            font: "Hack".into(),
            size: 10.0,
            spacing: 0.0,
            word_spacing: 0.0,
            kerning: false,
            align: patiocnc_core::text::Align::Left,
            flow: patiocnc_core::text::Flow::Straight,
            radius: 0.0,
            arc_deg: 90.0,
            arc_in: false,
            fit_width: 0.0,
            shadow: [0.0, 0.0],
            path: vec![],
            outside: false,
            path_src: None,
        }),
    });
    patiocnc_core::ids::normalize(d);
    f
}

fn doc(sel: &[u64]) -> Document {
    static FILE: std::sync::OnceLock<ProjectFile> = std::sync::OnceLock::new();
    let mut doc = Document::new(FILE.get_or_init(file).clone(), String::new());
    doc.set_selection(sel.iter().map(|&i| ObjectId::from_wire(i)).collect());
    doc
}

fn sel(ids: &[u64]) -> Selection {
    ids.iter().map(|&i| ObjectId::from_wire(i)).collect()
}

/// The values of tool `t` with `set` changed.
fn values(t: &dyn ShapeTool, set: &[(&str, FieldValue)]) -> Values {
    let mut v = Values::defaults(t.descriptor().fields);
    for (k, x) in set {
        v.set(k, x.clone(), &FieldContext::default()).unwrap();
    }
    v
}

fn choice(k: &'static str) -> FieldValue {
    FieldValue::Choice(k)
}

/// Plans `t` on `d`, checks that the preview is what the commit writes, commits, and returns the plan.
fn run(d: &mut Document, t: &dyn ShapeTool, v: &Values) -> ToolPlan {
    let p = t.plan(&ToolContext::of(d), v).unwrap();
    let (after, after_sel) = p.preview(d.data());
    commit(d, &p).unwrap();
    assert_eq!(d.data(), &after, "the preview is what Apply writes");
    assert_eq!(d.selection(), &after_sel);
    p
}

/// The commands the GUI ran before the registry, kept word for word as the reference the ported tools are compared with
/// (they left `patiocnc_core::commands` when their last caller did).
mod reference {
    use std::collections::{HashMap, HashSet};

    use patiocnc_core::commands::scripted::run;
    use patiocnc_core::document::Document;
    use patiocnc_core::i18n::tr;
    use patiocnc_core::ids::{self, ObjectId};
    use patiocnc_core::model::{LoopData, ProjectData};
    use patiocnc_core::selection::Selection;
    use patiocnc_core::shapes;

    fn text_groups(d: &ProjectData, ids: impl Iterator<Item = Option<i64>>) -> Vec<i64> {
        let mut texts: Vec<i64> = ids
            .flatten()
            .filter(|g| d.groups.iter().any(|x| x.id == *g && x.text.is_some()))
            .collect();
        texts.sort_unstable();
        texts.dedup();
        texts
    }

    fn unmake_texts(d: &mut ProjectData, texts: &[i64]) {
        for g in texts {
            for l in d.loops.iter_mut().filter(|l| l.grp == Some(*g)) {
                l.grp = None;
            }
            d.groups.retain(|x| x.id != *g);
        }
    }

    pub fn combine(doc: &mut Document, ids_in: &[ObjectId], result: Vec<LoopData>, keep: bool) {
        let o = run(doc, Some(tr("Combine shapes")), |d| {
            if !keep {
                let idx_set: HashSet<ObjectId> = ids_in.iter().copied().collect();
                d.loops.retain(|l| !idx_set.contains(&l.id));
                shapes::tabs_drop(&mut d.ops, ids_in);
            }
            let start = d.loops.len();
            d.loops.extend(result);
            ids::normalize(d);
            d.loops[start..].iter().map(|l| l.id).collect::<Selection>()
        })
        .unwrap();
        doc.set_selection(o.value);
    }

    pub fn replace_corners(doc: &mut Document, changes: Vec<(ObjectId, LoopData)>) {
        run(doc, Some(tr("Fillet and chamfer")), |d| {
            let mut by_id: HashMap<ObjectId, LoopData> = changes.into_iter().collect();
            let texts = text_groups(
                d,
                d.loops
                    .iter()
                    .filter(|l| by_id.contains_key(&l.id))
                    .map(|l| l.grp),
            );
            for l in &mut d.loops {
                if let Some(r) = by_id.remove(&l.id) {
                    *l = r;
                }
            }
            unmake_texts(d, &texts);
        })
        .unwrap();
    }

    pub fn dogbones(doc: &mut Document, idx: &[usize], result: Vec<LoopData>) {
        let o = run(doc, Some(tr("Dog-bone corners")), |d| {
            let texts = text_groups(d, idx.iter().filter_map(|&i| d.loops.get(i)).map(|l| l.grp));
            let gone: Vec<ObjectId> = idx
                .iter()
                .filter_map(|&i| d.loops.get(i))
                .map(|l| l.id)
                .collect();
            for &i in idx.iter().rev() {
                d.loops.remove(i);
            }
            shapes::tabs_drop(&mut d.ops, &gone);
            unmake_texts(d, &texts);
            let start = d.loops.len();
            d.loops.extend(result);
            ids::normalize(d);
            d.loops[start..].iter().map(|l| l.id).collect::<Selection>()
        })
        .unwrap();
        doc.set_selection(o.value);
    }

    pub fn clean_up(doc: &mut Document, gone: &[ObjectId], res: Vec<LoopData>) {
        run(doc, Some(tr("Clean up drawing")), |d| {
            shapes::tabs_drop(&mut d.ops, gone);
            d.loops = res;
        })
        .unwrap();
    }
}

/// The project, selection and last undo label of two documents agree.
fn same(a: &Document, b: &Document) {
    assert_eq!(a.data(), b.data());
    assert_eq!(a.selection(), b.selection());
    assert_eq!(a.history().undo_len(), b.history().undo_len());
    if a.history().undo_len() > 0 {
        assert_eq!(a.history().undo_label(0), b.history().undo_label(0));
    }
}

// --------------------------------------------------------------------------------------------------------- Combine

/// Combine as the GUI ran it before the registry (`App::combine_selection`).
fn old_combine(d: &mut Document, op: BoolOp, keep: bool, swap: bool) -> Option<String> {
    let pos: Vec<usize> = patiocnc_core::ids::positions(d.data(), d.selection())
        .into_iter()
        .filter(|&i| d.data().loops[i].closed())
        .collect();
    let open = d.selection().len().saturating_sub(pos.len());
    if pos.len() < 2 {
        return Some(tr("Select at least two closed shapes.").into());
    }
    let ids: Vec<ObjectId> = pos.iter().map(|&i| d.data().loops[i].id).collect();
    let result = {
        let refs: Vec<&LoopData> = pos.iter().map(|&i| &d.data().loops[i]).collect();
        shapes::combine(&refs, op, swap)
    };
    if result.is_empty() {
        return Some(tr("Nothing is left: the shapes do not overlap that way.").into());
    }
    reference::combine(d, &ids, result, keep);
    (open > 0).then(|| {
        patiocnc_core::i18n::tr_n(
            open as u64,
            "{n} open shape was left out.",
            "{n} open shapes were left out.",
        )
    })
}

#[test]
fn combine_equals_the_command_before_the_registry() {
    for (op, key) in [
        (BoolOp::Union, combine::UNION),
        (BoolOp::Subtract, combine::SUBTRACT),
        (BoolOp::Intersect, combine::INTERSECT),
        (BoolOp::Exclude, combine::EXCLUDE),
    ] {
        for keep in [false, true] {
            for swap in [false, true] {
                let v = values(
                    &combine::COMBINE,
                    &[
                        (combine::OP, choice(key)),
                        (combine::KEEP, FieldValue::Bool(keep)),
                        (combine::SWAP, FieldValue::Bool(swap)),
                    ],
                );
                let mut new = doc(&[1, 2, 4]);
                let p = run(&mut new, &combine::COMBINE, &v);
                let mut old = doc(&[1, 2, 4]);
                // the base shape only matters to Subtract, where the window offers the choice
                let msg = old_combine(&mut old, op, keep, swap && op == BoolOp::Subtract);
                same(&new, &old);
                assert_eq!(p.message(), msg, "{key} keep {keep} swap {swap}");
            }
        }
    }
}

#[test]
fn combine_needs_two_closed_outlines_and_says_when_nothing_is_left() {
    let d = doc(&[1, 4]);
    assert!(matches!(
        combine::COMBINE.available(&ToolContext::of(&d)),
        Err(Unavailable::Needs(_))
    ));
    // two shapes that do not overlap have no intersection
    let mut d = doc(&[1, 3]);
    let v = values(
        &combine::COMBINE,
        &[(combine::OP, choice(combine::INTERSECT))],
    );
    let before = d.data().clone();
    let p = run(&mut d, &combine::COMBINE, &v);
    assert_eq!(p.note_ids(), [combine::NOTHING_LEFT]);
    assert_eq!(d.data(), &before);
    assert_eq!(d.history().undo_len(), 0);
    // Subtract shows the choice of base; the other operations hide it
    let v = values(
        &combine::COMBINE,
        &[(combine::OP, choice(combine::SUBTRACT))],
    );
    assert!(v.shown(combine::SWAP));
    assert!(!values(&combine::COMBINE, &[]).shown(combine::SWAP));
}

// ----------------------------------------------------------------------------------------------- Fillet and chamfer

/// Fillet and chamfer as the GUI ran it before the registry (`App::corner_selection`).
fn old_corners(d: &mut Document, kind: CornerKind, size: f64) {
    let mut changes = vec![];
    for idx in patiocnc_core::ids::positions(d.data(), d.selection()) {
        let l = &d.data().loops[idx];
        if kind == CornerKind::Fillet && l.rc.is_some_and(|r| r < 1e-9) {
            let mut r = l.clone();
            shapes::set_corner_radius(&mut r, size);
            changes.push((l.id, r));
        } else if let Some((r, _, _)) = shapes::round_corners(l, kind, size) {
            changes.push((l.id, r));
        }
    }
    if !changes.is_empty() {
        reference::replace_corners(d, changes);
    }
}

#[test]
fn fillet_and_chamfer_equal_the_command_before_the_registry() {
    for (kind, key, field) in [
        (CornerKind::Fillet, corners::FILLET, corners::RADIUS),
        (CornerKind::Chamfer, corners::CHAMFER, corners::DISTANCE),
    ] {
        for size in [1.0, 2.5, 40.0] {
            let v = values(
                &corners::CORNERS_TOOL,
                &[
                    (corners::CORNER, choice(key)),
                    (field, FieldValue::Length(size)),
                ],
            );
            let mut new = doc(&[1, 3, 7, 8]);
            let p = run(&mut new, &corners::CORNERS_TOOL, &v);
            let mut old = doc(&[1, 3, 7, 8]);
            old_corners(&mut old, kind, size);
            same(&new, &old);
            assert_eq!(p.select, AfterSelect::Keep);
            // the letter became plain outlines
            assert!(
                p.note_ids().contains(&corners::TEXT_OUTLINES),
                "{:?}",
                p.notes
            );
            assert!(new.data().groups.is_empty());
        }
    }
    // 40 mm does not fit: the corners got the largest that fits
    let v = values(
        &corners::CORNERS_TOOL,
        &[(corners::RADIUS, FieldValue::Length(40.0))],
    );
    let p = corners::CORNERS_TOOL
        .plan(&ToolContext::of(&doc(&[1])), &v)
        .unwrap();
    assert_eq!(p.note_ids(), [corners::LIMITED]);
    assert!(p.notes[0].text.starts_with("4 corners"), "{:?}", p.notes);
}

#[test]
fn a_circle_alone_has_no_corners() {
    let d = doc(&[3]);
    assert_eq!(
        corners::CORNERS_TOOL.available(&ToolContext::of(&d)),
        Err(Unavailable::Needs(corners::DESCRIPTOR.needs))
    );
}

/// Dogbones as the GUI ran them before the registry (`App::dogbone_selection_with`).
fn old_dogbones(d: &mut Document, dia: f64, cut: Cut, relief: Relief, undercut: f64) {
    let idx: Vec<usize> = patiocnc_core::ids::positions(d.data(), d.selection())
        .into_iter()
        .filter(|&i| d.data().loops[i].closed())
        .collect();
    let op = d.data().loops[idx[0]].first_operation();
    let refs: Vec<&LoopData> = idx.iter().map(|&i| &d.data().loops[i]).collect();
    let Some((result, _)) =
        patiocnc_core::joints::reliefs_with_undercut(&refs, dia, cut, op, relief, undercut)
    else {
        return;
    };
    reference::dogbones(d, &idx, result);
}

#[test]
fn dogbones_equal_the_command_before_the_registry() {
    for (cut, ck) in [
        (Cut::Inside, corners::INSIDE),
        (Cut::Outside, corners::AROUND),
    ] {
        for (relief, rk) in [
            (Relief::Dogbone, corners::DIAGONAL),
            (Relief::TBone, corners::TBONE),
        ] {
            for undercut in [0.0, 0.2] {
                let v = values(
                    &corners::CORNERS_TOOL,
                    &[
                        (corners::CORNER, choice(corners::DOGBONE)),
                        (corners::CUTTER, choice(corners::FROM_SIZE)),
                        (corners::DIAMETER, FieldValue::Length(6.0)),
                        (corners::CUT, choice(ck)),
                        (corners::RELIEF, choice(rk)),
                        (corners::UNDERCUT, FieldValue::Length(undercut)),
                    ],
                );
                let mut new = doc(&[1, 4, 8]);
                let p = run(&mut new, &corners::CORNERS_TOOL, &v);
                let mut old = doc(&[1, 4, 8]);
                old_dogbones(&mut old, 6.0, cut, relief, undercut);
                same(&new, &old);
                assert_eq!(p.notes[0].id, corners::MADE);
                let word = if relief == Relief::TBone {
                    "T-bone"
                } else {
                    "dogbone"
                };
                assert!(p.notes[0].text.contains(word), "{:?}", p.notes);
                assert_eq!(new.history().undo_label(0), "Dog-bone corners");
            }
        }
    }
}

#[test]
fn the_dogbone_cutter_follows_the_operation_or_a_tool() {
    let d = doc(&[1]);
    let tool = d.data().tools[0].clone();
    let dog = |cutter: &'static str| {
        values(
            &corners::CORNERS_TOOL,
            &[
                (corners::CORNER, choice(corners::DOGBONE)),
                (corners::CUTTER, choice(cutter)),
                (corners::DIAMETER, FieldValue::Length(1.0)),
            ],
        )
    };
    // rectangle 1 is in operation 1: its tool's diameter, the same as choosing that tool
    let by_op = corners::CORNERS_TOOL
        .plan(&ToolContext::of(&d), &dog(corners::FROM_OPERATION))
        .unwrap();
    let mut v = dog(corners::FROM_TOOL);
    v.set(
        corners::TOOL,
        FieldValue::Tool(Some(tool.id.clone())),
        &FieldContext {
            tools: &d.data().tools,
        },
    )
    .unwrap();
    let by_tool = corners::CORNERS_TOOL
        .plan(&ToolContext::of(&d), &v)
        .unwrap();
    assert_eq!(by_op.edits, by_tool.edits);
    let mut ref_doc = doc(&[1]);
    old_dogbones(&mut ref_doc, tool.dia, Cut::Inside, Relief::Dogbone, 0.0);
    let mut new = doc(&[1]);
    commit(&mut new, &by_op).unwrap();
    same(&new, &ref_doc);
    // the L outline is in no operation: the typed size stands in, and the window says so
    let d = doc(&[8]);
    let p = corners::CORNERS_TOOL
        .plan(&ToolContext::of(&d), &dog(corners::FROM_OPERATION))
        .unwrap();
    assert!(p.note_ids().contains(&corners::NO_CUTTER));
    assert!(p.message().unwrap_or_default().contains("using 1 mm"));
    // the warning is what the window shows before Apply; "1 dogbone added." is for after
    let before = p.warning().unwrap_or_default();
    assert!(
        before.contains("using 1 mm") && !before.contains("added"),
        "{before}"
    );
    // Tool with no tool chosen says that, not that the shapes are in no operation
    let p = corners::CORNERS_TOOL
        .plan(&ToolContext::of(&d), &dog(corners::FROM_TOOL))
        .unwrap();
    assert!(p.note_ids().contains(&corners::NO_TOOL));
    assert!(!p.note_ids().contains(&corners::NO_CUTTER));
    assert!(p
        .message()
        .unwrap_or_default()
        .contains("No cutter is chosen: using 1 mm"));
    // an undercut beyond what the cutter allows does no more than the most it allows, and the plan says so
    let under = |u: f64| {
        let mut v = dog(corners::FROM_SIZE);
        v.set(
            corners::DIAMETER,
            FieldValue::Length(6.0),
            &FieldContext::default(),
        )
        .unwrap();
        v.set(
            corners::UNDERCUT,
            FieldValue::Length(u),
            &FieldContext::default(),
        )
        .unwrap();
        corners::CORNERS_TOOL
            .plan(&ToolContext::of(&d), &v)
            .unwrap()
    };
    let most = patiocnc_core::joints::max_undercut(6.0);
    assert!(!under(most - 0.01)
        .note_ids()
        .contains(&corners::UNDERCUT_LIMITED));
    let over = under(4.0);
    assert!(over.note_ids().contains(&corners::UNDERCUT_LIMITED));
    assert_eq!(over.edits, under(most).edits);
    // the dogbone fields show only for dogbones; the typed size shows for every source, which all fall back on it
    for from in [
        corners::FROM_SIZE,
        corners::FROM_OPERATION,
        corners::FROM_TOOL,
    ] {
        assert!(dog(from).shown(corners::DIAMETER), "{from}");
    }
    assert!(dog(corners::FROM_TOOL).shown(corners::TOOL));
    assert!(!values(&corners::CORNERS_TOOL, &[]).shown(corners::UNDERCUT));
    // back on Fillet the cutter rows go too, though the cutter choice still holds Tool
    let mut fillet = dog(corners::FROM_TOOL);
    fillet
        .set(
            corners::CORNER,
            choice(corners::FILLET),
            &FieldContext::default(),
        )
        .unwrap();
    assert!(!fillet.shown(corners::TOOL) && !fillet.shown(corners::DIAMETER));
}

#[test]
fn picked_points_round_only_those_corners() {
    let picked: BTreeSet<usize> = [2].into_iter().collect();
    let pts = Some(Points {
        shape: ObjectId::from_wire(8),
        picked: &picked,
    });
    let mut new = doc(&[8]);
    let v = values(
        &corners::CORNERS_TOOL,
        &[(corners::RADIUS, FieldValue::Length(3.0))],
    );
    let p = corners::CORNERS_TOOL
        .plan(&ToolContext::of(&new).with_points(pts), &v)
        .unwrap();
    assert_eq!(p.note_ids(), [corners::POINTS_DONE]);
    assert_eq!(p.message().as_deref(), Some("Rounded 1 corner."));
    // a plan of other points is stale
    let none = BTreeSet::new();
    let elsewhere = Some(Points {
        shape: ObjectId::from_wire(8),
        picked: &none,
    });
    assert_eq!(commit_at(&mut new, &p, elsewhere), Err(CommitError::Stale));
    commit_at(&mut new, &p, pts).unwrap();
    // as the Edit points window rounded them before (`App::corner_points`)
    let mut old = doc(&[8]);
    let l = old
        .data()
        .loops
        .iter()
        .find(|l| l.id == ObjectId::from_wire(8))
        .unwrap();
    let (r, _, _) = shapes::round_corners_at(l, CornerKind::Fillet, 3.0, Some(&picked)).unwrap();
    patiocnc_core::commands::drawing::replace_shape(&mut old, r).unwrap();
    assert_eq!(new.data(), old.data());
    assert_eq!(new.selection(), old.selection());
    // the key follows the picked points, and dogbones refuse them
    let other: BTreeSet<usize> = [0].into_iter().collect();
    let d = doc(&[8]);
    let ctx = ToolContext::of(&d);
    let k1 = ctx.with_points(pts).key(corners::ID, &v);
    let k2 = ctx
        .with_points(Some(Points {
            shape: ObjectId::from_wire(8),
            picked: &other,
        }))
        .key(corners::ID, &v);
    assert_ne!(k1, k2);
    let dog = values(
        &corners::CORNERS_TOOL,
        &[(corners::CORNER, choice(corners::DOGBONE))],
    );
    let p = corners::CORNERS_TOOL
        .plan(&ctx.with_points(pts), &dog)
        .unwrap();
    assert_eq!(p.note_ids(), [corners::DOGBONE_POINTS]);
    assert!(p.edits.is_empty());
}

// --------------------------------------------------------------------------------------------------------- Clean up

/// Clean up as the GUI ran it before the registry (`App::clean_drawing`, defaults plus `simplify`).
fn old_clean(d: &mut Document, simplify: Option<f64>) {
    let data = d.data().clone();
    let pick: Vec<usize> = if d.selection().is_empty() {
        (0..data.loops.len()).collect()
    } else {
        patiocnc_core::ids::positions(&data, d.selection())
    };
    let scope: BTreeSet<usize> = pick
        .into_iter()
        .filter(|&i| {
            !d.loop_locked_ref(&data.loops[i])
                && !data.shape_hidden(&data.loops[i])
                && patiocnc_core::why::reshape(&data, &data.loops[i]).is_none()
        })
        .collect();
    let simp: BTreeSet<usize> = scope
        .iter()
        .copied()
        .filter(|&i| data.loops[i].grp.is_none())
        .collect();
    let mut base = data.loops.clone();
    if let Some(t) = simplify {
        patiocnc_core::cleanup::simplify(&mut base, &simp, t);
    }
    let o = patiocnc_core::cleanup::Options {
        join: true,
        duplicates: true,
        tiny: true,
        tol: 0.05,
    };
    let (res, removed, _) = patiocnc_core::cleanup::clean(&base, Some(&scope), o);
    let gone: Vec<ObjectId> = removed.iter().map(|&i| data.loops[i].id).collect();
    for id in &gone {
        d.sel_mut().remove(id);
    }
    reference::clean_up(d, &gone, res);
}

#[test]
fn clean_up_equals_the_command_before_the_registry() {
    for selected in [&[][..], &[2, 4, 5, 6][..], &[4][..]] {
        for simplify in [None, Some(0.02)] {
            let mut set = vec![];
            if let Some(t) = simplify {
                set.push((clean::SIMPLIFY, FieldValue::Bool(true)));
                set.push((clean::SIMPLIFY_TOLERANCE, FieldValue::Length(t)));
            }
            let v = values(&clean::CLEAN, &set);
            let mut new = doc(selected);
            let ctx = ToolContext::of(&new);
            let p = clean::CLEAN.plan(&ctx, &v).unwrap();
            let changes = !p.edits.is_empty();
            run(&mut new, &clean::CLEAN, &v);
            let mut old = doc(selected);
            old_clean(&mut old, simplify);
            same(&new, &old);
            if selected.is_empty() {
                assert!(changes);
                // the pieces joined into one closed outline and the copy of rectangle 2 went
                assert_eq!(p.note_ids(), [clean::CLEANED]);
                assert_eq!(
                    p.notes[0].text,
                    "Joined 1 piece, closed 1 outline, removed 1 duplicate."
                );
                assert!(!p.warns(), "it only says what it does");
                assert_eq!(p.warning(), None, "so the window says nothing before Apply");
            }
        }
    }
    // nothing selected works on the whole drawing; an empty drawing needs shapes
    let mut f = shapes::blank_project();
    f.data.loops.clear();
    let empty = Document::new(f, String::new());
    assert!(matches!(
        clean::CLEAN.available(&ToolContext::of(&empty)),
        Err(Unavailable::Needs(_))
    ));
    let p = clean::CLEAN
        .plan(&ToolContext::of(&doc(&[1])), &values(&clean::CLEAN, &[]))
        .unwrap();
    assert_eq!(p.note_ids(), [clean::NOTHING_TO_CLEAN]);
}

// ------------------------------------------------------------------------------------------------------------ Align

/// Align as the GUI ran it before the registry (`align::align_selection`); `k` as it numbered the buttons.
fn old_align(d: &mut Document, each: bool, k: u8) {
    let data = d.data().clone();
    let units = align::units(&data, d.selection());
    let ubox =
        |u: &[ObjectId]| patiocnc_core::parts::selection_bbox(&data, &u.iter().copied().collect());
    let b = patiocnc_core::parts::selection_bbox(&data, d.selection()).unwrap();
    let (sw, sh) = (data.stock.w, data.stock.h);
    let mut moves: Vec<(Selection, f64, f64)> = vec![];
    if !each {
        let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        let dx = match k {
            0 => -b[0],
            1 | 6 => sw / 2.0 - cx,
            2 => sw - b[2],
            _ => 0.0,
        };
        let dy = match k {
            3 => sh - b[3],
            4 | 6 => sh / 2.0 - cy,
            5 => -b[1],
            _ => 0.0,
        };
        for u in &units {
            moves.push((u.iter().copied().collect(), dx, dy));
        }
    } else if k < 6 {
        for u in &units {
            let lb = ubox(u).unwrap();
            let dx = match k {
                0 => b[0] - lb[0],
                1 => (b[0] + b[2]) / 2.0 - (lb[0] + lb[2]) / 2.0,
                2 => b[2] - lb[2],
                _ => 0.0,
            };
            let dy = match k {
                3 => b[3] - lb[3],
                4 => (b[1] + b[3]) / 2.0 - (lb[1] + lb[3]) / 2.0,
                5 => b[1] - lb[1],
                _ => 0.0,
            };
            moves.push((u.iter().copied().collect(), dx, dy));
        }
    } else {
        let horiz = k == 6;
        let ax = |bb: [f64; 4]| {
            if horiz {
                (bb[0], bb[2])
            } else {
                (bb[1], bb[3])
            }
        };
        let mut items: Vec<(usize, f64, f64)> = units
            .iter()
            .enumerate()
            .map(|(n, u)| {
                let (lo, hi) = ax(ubox(u).unwrap());
                (n, lo, hi)
            })
            .collect();
        items.sort_by(|p, q| (p.1 + p.2).total_cmp(&(q.1 + q.2)));
        let (lo, hi) = ax(b);
        let total: f64 = items.iter().map(|t| t.2 - t.1).sum();
        let gap = (hi - lo - total) / (items.len() - 1) as f64;
        let mut pos = lo;
        for (n, l0, l1) in items {
            let delta = pos - l0;
            let set = units[n].iter().copied().collect();
            moves.push(if horiz {
                (set, delta, 0.0)
            } else {
                (set, 0.0, delta)
            });
            pos += (l1 - l0) + gap;
        }
    }
    patiocnc_core::commands::translate_each(d, Some(tr("Align")), &moves).unwrap();
}

#[test]
fn align_equals_the_command_before_the_registry() {
    let hows = [
        align::LEFT,
        align::CENTER_X,
        align::RIGHT,
        align::TOP,
        align::CENTER_Y,
        align::BOTTOM,
        align::CENTER,
    ];
    let selected = [1, 3, 7, 8];
    for (k, how) in hows.iter().enumerate() {
        let v = values(&align::ALIGN, &[(align::HOW, choice(how))]);
        let mut new = doc(&selected);
        run(&mut new, &align::ALIGN, &v);
        let mut old = doc(&selected);
        old_align(&mut old, false, k as u8);
        same(&new, &old);
        if k < 6 {
            let v = values(
                &align::ALIGN,
                &[
                    (align::TO, choice(align::EACH_OTHER)),
                    (align::HOW, choice(how)),
                ],
            );
            let mut new = doc(&selected);
            run(&mut new, &align::ALIGN, &v);
            let mut old = doc(&selected);
            old_align(&mut old, true, k as u8);
            same(&new, &old);
        }
    }
    for (k, how) in [(6, align::SPREAD_X), (7, align::SPREAD_Y)] {
        let v = values(&align::ALIGN, &[(align::HOW, choice(how))]);
        let mut new = doc(&selected);
        run(&mut new, &align::ALIGN, &v);
        let mut old = doc(&selected);
        old_align(&mut old, true, k);
        same(&new, &old);
    }
}

#[test]
fn align_keeps_the_selection_and_says_when_too_few_objects() {
    let mut d = doc(&[1, 3]);
    let v = values(&align::ALIGN, &[(align::HOW, choice(align::LEFT))]);
    let p = run(&mut d, &align::ALIGN, &v);
    assert!(p.edits.iter().all(|e| matches!(e, PlanEdit::Move { .. })));
    assert_eq!(d.selection(), &sel(&[1, 3]));
    let v = values(&align::ALIGN, &[(align::HOW, choice(align::SPREAD_X))]);
    let p = align::ALIGN
        .plan(&ToolContext::of(&doc(&[1, 3])), &v)
        .unwrap();
    assert_eq!(p.note_ids(), [align::NEEDS_THREE]);
    let v = values(&align::ALIGN, &[(align::TO, choice(align::EACH_OTHER))]);
    let p = align::ALIGN.plan(&ToolContext::of(&doc(&[1])), &v).unwrap();
    assert_eq!(p.note_ids(), [align::NEEDS_TWO]);
    // one undo step puts everything back
    let mut d = doc(&[1, 3]);
    let before = d.data().clone();
    run(
        &mut d,
        &align::ALIGN,
        &values(&align::ALIGN, &[(align::HOW, choice(align::RIGHT))]),
    );
    assert_eq!(d.history().undo_label(0), "Align");
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data().loops, before.loops);
}

#[test]
fn every_ported_tool_is_registered() {
    for id in [combine::ID, align::ID, corners::ID, clean::ID] {
        assert!(find(id).is_some(), "{id:?}");
    }
    assert!(find(ToolId("nope")).is_none());
}

#[test]
fn a_cutter_from_another_project_is_refused_not_used() {
    let d = doc(&[1]);
    let tools = d.data().tools.clone();
    let mut v = values(
        &corners::CORNERS_TOOL,
        &[
            (corners::CORNER, choice(corners::DOGBONE)),
            (corners::CUTTER, choice(corners::FROM_TOOL)),
        ],
    );
    v.set(
        corners::TOOL,
        FieldValue::Tool(Some(tools[0].id.clone())),
        &FieldContext { tools: &tools },
    )
    .unwrap();
    // the same values in a project without that tool
    let mut f = d.file().clone();
    f.data.tools.retain(|t| t.id != tools[0].id);
    let mut other = Document::new(f, String::new());
    other.set_selection(sel(&[1]));
    assert!(matches!(
        corners::CORNERS_TOOL.plan(&ToolContext::of(&other), &v),
        Err(patiocnc_core::tools::ToolError::Field(
            patiocnc_core::settings::FieldError::UnknownTool { .. }
        ))
    ));
    // a fillet does not read the cutter: the hidden field's stale id does not stand in its way
    v.set(
        corners::CORNER,
        choice(corners::FILLET),
        &FieldContext::default(),
    )
    .unwrap();
    let p = corners::CORNERS_TOOL
        .plan(&ToolContext::of(&other), &v)
        .unwrap();
    assert!(!p.edits.is_empty());
}
