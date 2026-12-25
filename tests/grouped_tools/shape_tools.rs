//! The other tools and commands on the shapes of groups: Combine, Clean up, Finger joints, Fit joints, Trim and Extend, the curve
//! commands, a text along a shape, Linked Inlay and Relief from shapes.
use super::*;
use patiocnc_core::commands::{curves, fit_joints, generate, regen, trim};
use patiocnc_core::generators::SetScope;
use patiocnc_core::shapes::point_in_loop;
use patiocnc_core::tools::{fingers, fit_joints as fj};

pub(super) fn line(a: [f64; 2], b: [f64; 2], id: u64) -> LoopData {
    let mut l = shapes::new_poly(&[a, b], false, None).unwrap();
    l.id = n(id);
    l
}

pub(super) fn drawing(loops: Vec<LoopData>) -> ProjectData {
    let mut d = grid(OpKind::Online);
    let op = d.ops[0].id;
    d.loops = loops;
    d.loops.iter_mut().for_each(|l| l.ops = vec![op]);
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    d
}

/// The first shape that is another one, if any.
pub(super) fn differs(
    a: &[LoopData],
    b: &[LoopData],
) -> Option<(Option<LoopData>, Option<LoopData>)> {
    let k = (0..a.len().max(b.len())).find(|&k| a.get(k) != b.get(k))?;
    Some((a.get(k).cloned(), b.get(k).cloned()))
}

/// Every shape with its place, whatever group it is in.
pub(super) fn all(d: &ProjectData) -> Vec<LoopData> {
    let mut v = sequence(d);
    v.sort_by(|a, b| a.pts.cmp(&b.pts));
    v
}

/// Puts a linked copy of group `id` beside it.
pub(super) fn link(doc: &mut Document, id: ObjectId) -> ObjectId {
    one(&done(groups::duplicate_linked(
        doc,
        &[id].into(),
        [200.0, 0.0],
    )))
}

#[test]
fn clean_up_joins_ends_across_groups_in_the_group_around_them() {
    let ends = [
        line([0.0, 0.0], [40.0, 0.0], 1),
        line([40.0, 0.0], [40.0, 30.0], 2),
        line([40.0, 30.0], [0.0, 0.0], 3),
        line([90.0, 0.0], [99.0, 9.0], 4),
    ];
    let d = drawing(ends.to_vec());
    let mut loose = document(d.clone());
    apply(&mut loose, &cleaned(false));
    let mut doc = document(d);
    let a = group(&mut doc, &[n(1), n(4)]);
    let b = group(&mut doc, &[n(2), n(3)]);
    let outer = group(&mut doc, &[a, b]);
    // nothing selected: the whole drawing, in groups as it is
    doc.sel_mut().clear();
    apply(&mut doc, &cleaned(false));
    assert!(doc.selection().is_empty());
    let d = doc.data();
    assert_eq!(differs(&all(d), &all(loose.data())), None);
    assert_eq!(part(d, outer).loops.len(), 1, "one contour of both groups");
    assert!(part(d, outer).loops[0].closed());
    assert_eq!(part(d, a).loops.len(), 1);
    assert!(d.loops.is_empty());
    assert_eq!(part(d, outer).children.len(), 1, "the empty group is gone");
}

#[test]
fn clean_up_of_the_whole_drawing_leaves_linked_groups_and_says_so() {
    let twice = |k: u64, x: f64| {
        let r = |id| LoopData {
            id: n(id),
            ..shapes::new_rect([x, 0.0], [x + 9.0, 9.0], 0.0, None)
        };
        [r(k), r(k + 1)]
    };
    let loops = [twice(1, 0.0), twice(3, 20.0), twice(5, 40.0)].concat();
    let mut doc = document(drawing(loops));
    let alone = group(&mut doc, &[n(3), n(4)]);
    let linked = group(&mut doc, &[n(5), n(6)]);
    link(&mut doc, linked);
    let before = doc.data().clone();
    doc.sel_mut().clear();
    let notes = apply(&mut doc, &cleaned(false));
    let d = doc.data();
    assert_eq!((d.loops.len(), part(d, alone).loops.len()), (1, 1));
    assert_eq!(part(d, linked), part(&before, linked));
    let said = notes.iter().find(|t| t.contains("linked copies")).unwrap();
    assert!(said.contains('2'), "{said}");
    // chosen itself, it is refused
    select(&mut doc, &[linked]);
    assert!(refusal(&doc, &cleaned(false)).contains("linked copies"));
}

#[test]
fn combine_puts_one_shape_in_the_group_around_its_sources() {
    let mut d = squares();
    let at = d.loops[1].pts.clone();
    d.loops[1].pts = (at.chunks(2).flat_map(|p| [p[0] - 40_000, p[1] + 5_000])).collect();
    for how in [
        combine::UNION,
        combine::SUBTRACT,
        combine::INTERSECT,
        combine::EXCLUDE,
    ] {
        let mut loose = document(d.clone());
        select(&mut loose, &[n(1), n(2)]);
        apply(&mut loose, &combined(how, false));
        let mut doc = document(d.clone());
        let a = group(&mut doc, &[n(1), n(7)]);
        let b = group(&mut doc, &[n(2), n(8)]);
        let outer = group(&mut doc, &[a, b, n(3)]);
        let was = part(doc.data(), outer).loops.clone();
        select(&mut doc, &[n(1), n(2)]);
        apply(&mut doc, &combined(how, false));
        assert_eq!(differs(&all(doc.data()), &all(loose.data())), None, "{how}");
        // beside what was in that group already
        let now = &part(doc.data(), outer).loops;
        assert!(now.len() > 1 && now[..1] == was[..], "{how}");
        assert_eq!(part(doc.data(), a).loops.len(), 1, "{how}");
    }
}

#[test]
fn finger_joints_stay_in_the_group_and_have_their_own_number() {
    let t: (&'static dyn ShapeTool, Values) = (&fingers::FINGERS, values(&fingers::FINGERS, &[]));
    let plate = |k: u64| LoopData {
        id: n(k),
        ..shapes::new_rect(
            [k as f64 * 90.0, 0.0],
            [k as f64 * 90.0 + 80.0, 60.0],
            0.0,
            None,
        )
    };
    let d = drawing(vec![plate(1), plate(2), plate(3)]);
    let mut loose = document(d.clone());
    select(&mut loose, &[n(1), n(2)]);
    apply(&mut loose, &t);
    let mut doc = document(d);
    let g = group(&mut doc, &[n(1), n(2)]);
    select(&mut doc, &[g]);
    apply(&mut doc, &t);
    assert_eq!(all(doc.data()).len(), all(loose.data()).len());
    for (a, b) in all(doc.data()).iter().zip(&all(loose.data())) {
        assert_eq!(a.pts, b.pts);
    }
    assert!(part(doc.data(), g).loops.iter().all(|l| l.fj.is_some()));
    // one more beside the group gets another number, also after Ungroup
    select(&mut doc, &[n(3)]);
    apply(&mut doc, &t);
    done(groups::ungroup(&mut doc, &[g].into()));
    let ids: Vec<i64> = doc
        .data()
        .loops
        .iter()
        .filter_map(|l| Some(l.fj.as_ref()?.id))
        .collect();
    let other: std::collections::BTreeSet<i64> = ids.iter().copied().collect();
    assert_eq!(other.len(), 3, "{ids:?}");
}

fn fit() -> (&'static dyn ShapeTool, Values) {
    (&fj::FIT_JOINTS, values(&fj::FIT_JOINTS, &[]))
}

/// A box design as an import makes it one group, for stock 4 mm thick, and the same as loose shapes.
fn box_design() -> (Document, ObjectId, Document) {
    let mut d = drawing(super::super::fit_joints::imported("box-3mm.svg"));
    d.stock.t = 4.0;
    (d.stock.w, d.stock.h) = (1200.0, 1200.0);
    let loose = document(d.clone());
    let mut doc = document(d);
    let every: Vec<ObjectId> = doc.data().loops.iter().map(|l| l.id).collect();
    let g = group(&mut doc, &every);
    (doc, g, loose)
}

fn near(a: &ProjectData, b: &ProjectData, tol: i64, at: &str) {
    let (a, b) = (sequence(a), sequence(b));
    assert_eq!(a.len(), b.len(), "{at}");
    for (x, y) in a.iter().zip(&b) {
        let off = x.pts.iter().zip(&y.pts).map(|(p, q)| (p - q).abs()).max();
        assert!(
            x.pts.len() == y.pts.len() && off <= Some(tol),
            "{at}: {off:?}"
        );
    }
}

#[test]
fn an_imported_design_is_fitted_edited_and_refitted_in_its_group() {
    for to in [
        None,
        Some(([400.0, 300.0], 90.0, true)),
        Some(([500.0, 500.0], 33.0, false)),
    ] {
        let at = format!("{to:?}");
        let (mut doc, g, _) = box_design();
        if let Some(to) = to {
            place(&mut doc, g, to);
        }
        // the same shapes loose, where the group has them
        let mut flat = doc.data().clone();
        flat.loops = sequence(doc.data());
        for (k, l) in flat.loops.iter_mut().enumerate() {
            l.id = n(5000 + k as u64);
        }
        flat.parts.clear();
        flat.instances.clear();
        let mut loose = document(flat);
        let every: Vec<ObjectId> = loose.data().loops.iter().map(|l| l.id).collect();
        select(&mut loose, &every);
        apply(&mut loose, &fit());
        select(&mut doc, &[g]);
        let drawn = doc.data().clone();
        apply(&mut doc, &fit());
        assert!(doc.data().groups.is_empty());
        near(doc.data(), loose.data(), 1, &at);
        // the group is the set that Edit joints opens, with its settings
        let (set, mut v) = fit_joints::selected_fit_values_at(&ToolContext::of(&doc)).unwrap();
        assert_eq!(set.scope, SetScope::Part(nested(doc.data(), g).part));
        let marks = fj::found_at(&ToolContext::of(&doc), None).unwrap();
        assert!(marks.lost.is_none() && !marks.marks.is_empty(), "{at}");
        let on = marks.marks.iter().flat_map(|m| &m.lines).flatten();
        let world = sequence(doc.data());
        for p in on {
            let d = world
                .iter()
                .map(|l| shapes::dist_to_loop(l, *p))
                .fold(9.0, f64::min);
            assert!(d < 0.002, "{at}: a mark {d} mm from the shapes");
        }
        // Edit joints: another clearance
        let fitted = doc.data().clone();
        let now = v.choice(fj::FIT).unwrap();
        let other = fj::FITS.iter().find(|c| c.key != now).unwrap();
        let f = FieldValue::Choice(other.key);
        v.set(fj::FIT, f, &FieldContext::default()).unwrap();
        let key = fit_joints::selected_fit_set(loose.data(), &loose.selection().clone())
            .unwrap()
            .0;
        assert_eq!(
            fit_joints::edit_fit_set(&mut loose, key, &v).unwrap().value,
            None
        );
        assert_eq!(
            fit_joints::edit_fit_set(&mut doc, set, &v).unwrap().value,
            None
        );
        assert_ne!(doc.data().parts, fitted.parts, "{at}");
        near(doc.data(), loose.data(), 2, &at);
        doc.undo(Scope::All).unwrap();
        assert!(same(doc.data(), &fitted), "{at}");
        // another stock fits it again, from the design as drawn
        loose.undo(Scope::All).unwrap();
        for d in [&mut doc, &mut loose] {
            let mut stock = d.data().stock.clone();
            stock.t = 6.0;
            commands::project::set_stock(d, stock, false).unwrap();
        }
        near(doc.data(), loose.data(), 2, &at);
        while !same(doc.data(), &drawn) {
            doc.undo(Scope::All).expect("back to the drawing");
        }
    }
}

#[test]
fn a_changed_set_in_a_group_is_fitted_afresh_there() {
    let (mut doc, g, _) = box_design();
    place(&mut doc, g, ([400.0, 300.0], 33.0, true));
    select(&mut doc, &[g]);
    apply(&mut doc, &fit());
    let (set, v) = fit_joints::selected_fit_values_at(&ToolContext::of(&doc)).unwrap();
    let part_id = nested(doc.data(), g).part;
    scripted::run(&mut doc, None, |d| {
        let p = d.parts.iter_mut().find(|p| p.id == part_id).unwrap();
        // a corner moved by hand
        p.loops[0].pts[0] += 3_000;
    })
    .unwrap();
    let marks = fj::found_at(&ToolContext::of(&doc), None);
    if marks.as_ref().is_some_and(|m| m.lost.is_some()) {
        let name = part(doc.data(), g).groups[0].name.clone();
        fit_joints::afresh_fit_set(&mut doc, set, &v).unwrap();
        let p = part(doc.data(), g);
        assert_eq!((p.groups.len(), &p.groups[0].name), (1, &name));
        assert!(p.loops.iter().all(|l| l.grp == Some(p.groups[0].id)));
        let marks = fj::found_at(&ToolContext::of(&doc), None).unwrap();
        assert!(marks.lost.is_none());
    } else {
        // detached at the edit: a set of its own no more
        assert!(part(doc.data(), g)
            .groups
            .iter()
            .all(|g| g.generated.is_none()));
    }
}

/// A click of Trim (or Extend) at `at` on shape `id`, as the canvas does it.
fn click(doc: &mut Document, id: ObjectId, at: [f64; 2], extend: bool) {
    let view = trim::in_view(doc).to_vec();
    let t = view.iter().position(|l| l.id == id).unwrap();
    let l = match trim::from_group(doc, id) {
        Some(l) => l.unwrap(),
        None => view[t].clone(),
    };
    if extend {
        let plan = patiocnc_core::trim::plan_extend(&view, t, at).unwrap();
        trim::extend(doc, id, patiocnc_core::trim::extended_shape(&l, &plan)).unwrap();
    } else {
        let plan = patiocnc_core::trim::plan_trim(&view, t, at).unwrap();
        trim::trim(doc, id, patiocnc_core::trim::trimmed_shapes(&l, &plan)).unwrap();
    }
}

#[test]
fn trim_and_extend_change_only_the_clicked_shape_up_to_shapes_of_other_groups() {
    let d = drawing(vec![
        line([0.0, 50.0], [100.0, 50.0], 1),
        line([30.0, 0.0], [30.0, 100.0], 2),
        line([60.0, 0.0], [60.0, 100.0], 3),
        line([0.0, 80.0], [20.0, 80.0], 4),
    ]);
    let mut loose = document(d.clone());
    let mut doc = document(d);
    let g = group(&mut doc, &[n(1), n(4)]);
    let other = group(&mut doc, &[n(2), n(3)]);
    let was = doc.data().clone();
    for d in [&mut loose, &mut doc] {
        // the middle goes: two pieces stay
        let steps = d.history().undo_len();
        click(d, n(1), [45.0, 50.0], false);
        assert_eq!(d.history().undo_len(), steps + 1);
        click(d, n(4), [19.0, 80.0], true);
    }
    assert_eq!(differs(&all(doc.data()), &all(loose.data())), None);
    let d = doc.data();
    assert_eq!(part(d, g).loops.len(), 3);
    assert_eq!(part(d, other), part(&was, other));
    assert!(d.loops.is_empty());
    let mut ids: Vec<_> = part(d, g).loops.iter().map(|l| l.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 3);
    // kept while nothing changes, and made again after an edit
    let kept = |doc: &Document| match trim::in_view(doc) {
        trim::InView::Placed(all) => all,
        trim::InView::Loose(_) => panic!("there are groups"),
    };
    let first = kept(&doc);
    assert!(std::sync::Arc::ptr_eq(&first, &kept(&doc)));
    // in a group with a linked copy it is refused, and the copy cuts others where it is
    link(&mut doc, g);
    let why = trim::from_group(&doc, n(1)).unwrap().unwrap_err();
    assert!(why.contains("linked copies"));
    let before = doc.data().clone();
    trim::trim(&mut doc, n(1), vec![]).unwrap();
    assert!(same(&before, doc.data()));
    assert_eq!(trim::in_view(&doc).len(), 8);
    assert!(!std::sync::Arc::ptr_eq(&first, &kept(&doc)));
}

#[test]
fn curves_are_reversed_and_made_polylines_in_their_group() {
    let circle = |x: f64, id| {
        let c = patiocnc_core::curve::Contour::circle_of([x, 20.0], 8.0).unwrap();
        let mut l = LoopData {
            id: n(id),
            ..Default::default()
        };
        l.set_native(c, None).unwrap();
        l
    };
    let d = drawing(vec![circle(20.0, 1), circle(50.0, 2), circle(80.0, 3)]);
    let mut loose = document(d.clone());
    let mut doc = document(d);
    let g = group(&mut doc, &[n(1), n(2)]);
    let was = doc.data().clone();
    let sel: Selection = [g, n(3)].into();
    let ways = |v: &ProjectData| all(v).iter().map(|l| l.pts.clone()).collect::<Vec<_>>();
    assert_eq!(curves::reverse_curves(&mut doc, &sel).unwrap().value, 3);
    curves::reverse_curves(&mut loose, &ids(&[1, 2, 3])).unwrap();
    assert_eq!(ways(doc.data()), ways(loose.data()));
    assert_ne!(ways(doc.data()), ways(&was));
    assert!(part(doc.data(), g).loops.iter().all(|l| l.is_native()));
    assert_eq!(
        curves::convert_to_polylines(&mut doc, &sel).unwrap().value,
        3
    );
    assert!(all(doc.data()).iter().all(|l| !l.is_native()));
    doc.undo(Scope::All).unwrap();
    doc.undo(Scope::All).unwrap();
    assert!(same(doc.data(), &was));
}

#[test]
fn a_linked_inlay_of_shapes_in_a_group_keeps_its_plug_there() {
    let mut loose = document(squares());
    commands::linked::add_inlay(&mut loose, &ids(&[1, 2]), None)
        .unwrap()
        .value
        .unwrap();
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2)]);
    commands::linked::add_inlay(&mut doc, &[g].into(), None)
        .unwrap()
        .value
        .unwrap();
    let p = part(doc.data(), g);
    assert_eq!((p.loops.len(), p.groups.len()), (4, 1));
    assert_eq!(doc.data().loops.len(), 7);
    let outlines = |d: &ProjectData| {
        all(d)
            .into_iter()
            .map(|l| (l.pts, l.ops))
            .collect::<Vec<_>>()
    };
    assert_eq!(outlines(doc.data()), outlines(loose.data()));
    let text = |d: &ProjectData| -> Vec<_> {
        let units = [Units::Metric, Units::Imperial];
        let sheets = units.map(|u| patiocnc_core::sheets::generate(d, u).unwrap());
        sheets.into_iter().flatten().map(|s| s.out.lines).collect()
    };
    let (a, b) = (text(doc.data()), text(loose.data()));
    assert_eq!(a.len(), b.len());
    // with a linked copy: refused, and nothing changes
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2)]);
    link(&mut doc, g);
    let before = doc.data().clone();
    let r = commands::linked::add_inlay(&mut doc, &[g].into(), None).unwrap();
    assert!(r.value.unwrap_err().contains("linked copies"));
    assert!(same(&before, doc.data()));
}

#[test]
fn a_relief_follows_shapes_in_groups() {
    let p = patiocnc_core::reliefshapes::Params::default();
    let mut loose = document(squares());
    regen::build_relief(&mut loose, &ids(&[1, 2]), &p)
        .unwrap()
        .value
        .unwrap();
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2)]);
    regen::build_relief(&mut doc, &[g].into(), &p)
        .unwrap()
        .value
        .unwrap();
    assert_eq!(doc.data().relief, loose.data().relief);
    let stale = |doc: &Document| {
        regen::shapes_relief(doc.data())
            .expect("its recipe")
            .2
            .is_some()
    };
    assert!(!stale(&doc));
    // opened again it still has its recipe
    let file = |doc: &Document| ProjectFile {
        data: doc.data().clone(),
        ..shapes::blank_project()
    };
    let text = patiocnc_core::save_project(&file(&doc)).unwrap();
    let back = patiocnc_core::load_project(&text).unwrap();
    assert!(regen::shapes_relief(&back.data).is_some());
    // grouping and ungrouping change nothing, and moving the group makes it out of date, until it is rebuilt there
    done(groups::ungroup(&mut doc, &[g].into()));
    assert!(!stale(&doc));
    let g = group(&mut doc, &[n(1), n(2), n(3)]);
    assert!(!stale(&doc));
    commands::translate_selection(&mut doc, &[g].into(), 50.0, 20.0).unwrap();
    commands::translate_selection(&mut loose, &ids(&[1, 2, 3]), 50.0, 20.0).unwrap();
    assert!(stale(&doc) && stale(&loose));
    for d in [&mut doc, &mut loose] {
        assert_eq!(regen::rebuild_relief(d, None).unwrap().value, None);
        assert!(!stale(d));
    }
    assert_eq!(doc.data().relief, loose.data().relief);
    // Keep as built after another move
    commands::translate_selection(&mut doc, &[g].into(), 5.0, 0.0).unwrap();
    assert!(stale(&doc));
    regen::keep_relief_as_built(&mut doc).unwrap();
    assert!(!stale(&doc));
    // with the shapes deleted the recipe goes, as with loose ones
    commands::delete_selection(&mut doc, &[g].into()).unwrap();
    assert!(regen::shapes_relief(doc.data()).is_none());
    doc.undo(Scope::All).unwrap();
    assert!(regen::shapes_relief(doc.data()).is_some());
}

#[test]
fn a_text_along_a_shape_of_a_group_goes_in_and_follows_it() {
    use patiocnc_core::text::Flow;
    let mut doc = document(squares());
    let g = group(&mut doc, &[n(1), n(2)]);
    place(&mut doc, g, ([100.0, 90.0], 90.0, false));
    let shape = trim::from_group(&doc, n(1)).unwrap().unwrap();
    let path = shapes::points(&shape);
    let letter = shapes::new_rect(
        [path[0][0], path[0][1]],
        [path[0][0] + 3.0, path[0][1] + 3.0],
        0.0,
        None,
    );
    let spec = TextSpec {
        content: "A".into(),
        flow: Flow::Shape,
        path: path.clone(),
        path_src: Some(n(1)),
        font: "Hack".into(),
        size: 3.0,
        spacing: 0.0,
        word_spacing: 0.0,
        kerning: false,
        align: patiocnc_core::text::Align::Left,
        radius: 0.0,
        arc_deg: 90.0,
        arc_in: false,
        fit_width: 0.0,
        shadow: [0.0; 2],
        outside: true,
    };
    let steps = doc.history().undo_len();
    let before = doc.data().clone();
    generate::place_text(
        &mut doc,
        vec![letter.clone()],
        spec,
        "Text: A".into(),
        None,
        None,
    )
    .unwrap();
    assert_eq!(doc.history().undo_len(), steps + 1);
    assert!(doc.data().loops.len() == 7 && doc.data().groups.is_empty());
    let p = part(doc.data(), g);
    assert_eq!(p.loops.len(), 3);
    assert_eq!(p.groups[0].text.as_ref().unwrap().path_src, Some(n(1)));
    let world = sequence(doc.data());
    let here = world
        .iter()
        .find(|l| shapes::bbox(l) == shapes::bbox(&letter));
    assert!(here.is_some(), "where it was shown");
    assert!(point_in_loop(&letter, [path[0][0] + 1.0, path[0][1] + 1.0]));
    doc.undo(Scope::All).unwrap();
    assert!(same(&before, doc.data()));
}

/// The drawing of the next tests: two halves of a curve that meet, a circle and a line between and behind them.
const CURVES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
<path fill="none" stroke="#000" d="M10 40 C 20 20 40 35 50 10"/>
<circle fill="none" stroke="#000" cx="20" cy="50" r="5"/>
<path fill="none" stroke="#000" d="M90 40 C 80 20 60 35 50 10"/>
<path fill="none" stroke="#000" d="M70 50 L 95 55"/></svg>"##;

#[test]
fn join_paths_joins_the_curves_of_a_fresh_import_in_its_group() {
    use patiocnc_core::commands::join::join_paths;
    use patiocnc_core::imports::{decode_with, drawing, Options, FORMATS};
    let bytes = CURVES.as_bytes().to_vec();
    let imp = decode_with(FORMATS, "a.svg", bytes, &Options { keep_curves: true });
    let imp = drawing(imp.unwrap()).unwrap();
    let mut doc = document(grid(OpKind::Online));
    let g = one(&done(groups::import(
        &mut doc,
        imp,
        "Curves",
        [20.0, 200.0],
    )));
    let op = doc.data().ops[0].id;
    scripted::run(&mut doc, None, |d| {
        let shapes = d.parts.iter_mut().flat_map(|p| &mut p.loops);
        shapes.for_each(|l| l.ops = vec![op]);
    })
    .unwrap();
    let start = doc.data().clone();
    let was = part(&start, g).loops.clone();
    assert_eq!(was.len(), 4);
    assert!(was[0].is_native() && was[2].is_native());
    assert!(was.iter().all(|l| l.ops == [op]), "{was:?}");
    // the same shapes loose
    let mut loose = document(start.clone());
    done(groups::ungroup(&mut loose, &[g].into()));

    select(&mut doc, &[g]);
    let steps = doc.history().undo_len();
    let said = join_paths(&mut doc).unwrap().value;
    assert_eq!(said.as_deref(), Some("Joined 1 piece."));
    assert_eq!(doc.history().undo_len(), steps + 1);
    assert_eq!(*doc.selection(), [g].into());
    let now = &part(doc.data(), g).loops;
    assert_eq!(now.len(), 3);
    assert_eq!(
        (now[0].id, now[0].native().unwrap().contour().segs.len()),
        (was[0].id, 2)
    );
    // within the grid of the file as read; the loose ones below give the same curve
    assert!(now[0].native().unwrap().error_bound() < Some(0.001) && now[0].ops == [op]);
    assert_eq!(now[1..], [was[1].clone(), was[3].clone()]);
    assert_eq!(doc.data().loops, start.loops);
    assert!(
        doc.take_follow_note().is_none(),
        "nothing became a polyline"
    );
    let every: Vec<ObjectId> = was.iter().map(|l| l.id).collect();
    select(&mut loose, &every);
    join_paths(&mut loose).unwrap();
    assert_eq!(
        differs(&sequence(doc.data()), &sequence(loose.data())),
        None
    );
    assert!(programs(doc.data()) == programs(loose.data()));
    doc.undo(Scope::All).unwrap();
    assert!(same(doc.data(), &start));

    // one of the two selected: nothing to join it to
    select(&mut doc, &[was[0].id]);
    assert!(join_paths(&mut doc).is_err());
    // with a linked copy it is refused with the reason
    link(&mut doc, g);
    select(&mut doc, &[g]);
    let before = doc.data().clone();
    let why = patiocnc_core::why::join_in(&ToolContext::of(&doc), 0.05).unwrap();
    assert!(why.contains("linked copies"), "{why}");
    assert!(join_paths(&mut doc).is_err() && same(doc.data(), &before));
}

#[test]
fn join_paths_across_groups_goes_into_the_group_around_them() {
    use patiocnc_core::commands::join::join_paths;
    let d = drawing(vec![
        line([0.0, 0.0], [40.0, 0.0], 1),
        line([40.0, 0.0], [40.0, 30.0], 2),
        line([90.0, 0.0], [99.0, 9.0], 3),
        line([90.0, 20.0], [99.0, 29.0], 4),
        line([90.0, 40.0], [99.0, 49.0], 5),
    ]);
    let mut doc = document(d);
    let a = group(&mut doc, &[n(1), n(3)]);
    let b = group(&mut doc, &[n(2), n(4)]);
    let outer = group(&mut doc, &[a, b, n(5)]);
    select(&mut doc, &[n(1), n(2)]);
    join_paths(&mut doc).unwrap().value.unwrap();
    let d = doc.data();
    assert_eq!(part(d, outer).loops.len(), 2);
    assert_eq!((part(d, a).loops.len(), part(d, b).loops.len()), (1, 1));
    // a group that is not cut around one of them: said, and nothing changes
    doc.undo(Scope::All).unwrap();
    scripted::run(&mut doc, None, |d| {
        let all = d.parts.iter_mut().flat_map(|p| &mut p.children);
        all.filter(|i| i.id == a).for_each(|i| i.skip = true);
    })
    .unwrap();
    select(&mut doc, &[n(1), n(2)]);
    let before = doc.data().clone();
    let o = join_paths(&mut doc).unwrap();
    assert!(!o.changed.any() && same(doc.data(), &before));
    assert!(o.value.unwrap().contains("not to be cut"));
}

/// Six squares, or two lines and four squares, with 2 and 3 in a group and 4 and 5 in another.
fn two_groups_of_six(lines: bool) -> (Document, Document, ObjectId) {
    let mut d = squares();
    d.loops.truncate(6);
    if lines {
        d.ops[0].p.kind = OpKind::Online;
        d.loops[1] = line([60.0, 200.0], [90.0, 220.0], 2);
        d.loops[2] = line([90.0, 220.0], [120.0, 200.0], 3);
        let op = d.ops[0].id;
        d.loops[1..3].iter_mut().for_each(|l| l.ops = vec![op]);
    }
    let (loose, mut doc) = (document(d.clone()), document(d));
    let g = group(&mut doc, &[n(2), n(3)]);
    group(&mut doc, &[n(4), n(5)]);
    assert_eq!(cut(doc.data()), [1, 2, 3, 4, 5, 6]);
    (loose, doc, g)
}

/// The shapes 1 to 6 as they are cut.
fn cut(d: &ProjectData) -> Vec<u64> {
    let e = expand::for_cutting(d);
    let all = e.provenance.iter().map(|r| r.shape);
    all.filter(|id| (1..=6).any(|k| *id == n(k)))
        .map(|id| id.get())
        .collect()
}

#[test]
fn a_tool_on_one_group_leaves_the_order_of_what_is_not_selected() {
    let same_order = |loose: &mut Document, doc: &mut Document, at: &str| {
        assert_eq!(cut(doc.data()), cut(loose.data()), "{at}");
        assert_eq!(doc.take_follow_note(), None, "{at}");
        let count = |d: &ProjectData| expand::for_cutting(d).data.loops.len();
        assert_eq!(count(doc.data()), count(loose.data()), "{at}");
    };
    for (at, t) in [
        ("offset", grow(1.0, true, false)),
        ("offset, keep", grow(1.0, true, true)),
        ("dogbone", dogbone()),
        ("combine", combined(combine::UNION, false)),
        ("combine, keep", combined(combine::UNION, true)),
    ] {
        let (mut loose, mut doc, g) = two_groups_of_six(false);
        select(&mut loose, &[n(2), n(3)]);
        select(&mut doc, &[g]);
        apply(&mut loose, &t);
        apply(&mut doc, &t);
        same_order(&mut loose, &mut doc, at);
    }
    let (mut loose, mut doc, g) = two_groups_of_six(false);
    commands::modify::offset(&mut loose, &[n(2), n(3)].into(), 1.0, false).unwrap();
    commands::modify::offset(&mut doc, &[g].into(), 1.0, false).unwrap();
    same_order(&mut loose, &mut doc, "the offset command");
    let (mut loose, mut doc, g) = two_groups_of_six(true);
    select(&mut loose, &[n(2), n(3)]);
    select(&mut doc, &[g]);
    patiocnc_core::commands::join::join_paths(&mut loose).unwrap();
    patiocnc_core::commands::join::join_paths(&mut doc).unwrap();
    same_order(&mut loose, &mut doc, "join paths");
    // Trim takes away a shape that nothing crosses
    let (mut loose, mut doc, _) = two_groups_of_six(true);
    trim::trim(&mut loose, n(3), vec![]).unwrap();
    trim::trim(&mut doc, n(3), vec![]).unwrap();
    assert_eq!(cut(loose.data()), [1, 2, 4, 5, 6]);
    same_order(&mut loose, &mut doc, "trim");
}

/// A live array of a loose shape is cut before two groups that came after it, and no order is stored. The shapes of a group are cut
/// before the array while they are loose for a tool: what the tool leaves is cut where it was after it, and no note says otherwise.
#[test]
fn a_tool_on_groups_that_are_cut_after_a_live_array_leaves_them_there() {
    let tools = [
        ("offset", grow(1.0, true, true)),
        ("fillet", fillet(2.0)),
        ("clean up", cleaned(true)),
    ];
    for (name, t) in &tools {
        for pick in 0..4 {
            let mut d = squares();
            (d.stock.w, d.stock.h) = (1500.0, 1500.0);
            d.loops.truncate(3);
            let op = d.ops[0].id;
            let mut doc = document(d);
            let row = GridArray {
                cols: 3,
                rows: 1,
                sx: 250.0,
                sy: 0.0,
                ..GridArray::default()
            };
            done(groups::array(&mut doc, &[n(1)].into(), row));
            let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60"><path fill="none" stroke="black" d="M10 10 L 90 10 L 90 50 L 10 50 Z"/><path fill="none" stroke="black" d="M20 20 L 40 20 L 40 40 L 20 40 Z"/></svg>"#;
            let made = [300.0, 400.0].map(|y| {
                let drawing = patiocnc_core::svg::import(svg).unwrap();
                one(&done(groups::import(&mut doc, drawing, "i", [100.0, y])))
            });
            scripted::run(&mut doc, None, |d| {
                let all = d.parts.iter_mut().flat_map(|p| &mut p.loops);
                all.for_each(|l| l.ops = vec![op]);
                d.cut_order.clear();
            })
            .unwrap();
            doc.take_follow_note();
            let sel = match pick {
                0 => vec![made[0]],
                1 => vec![made[1]],
                2 => made.to_vec(),
                _ => vec![n(2), made[1]],
            };
            select(&mut doc, &sel);
            let order = |d: &ProjectData| -> Vec<(ObjectId, String)> {
                let cut = expand::for_cutting(d).provenance;
                let of = |r: &expand::ShapeRef| (r.shape, format!("{:?}", r.cell));
                cut.iter().map(of).collect()
            };
            let before = order(doc.data());
            let shapes: Vec<u64> = before.iter().map(|k| k.0.get()).collect();
            assert_eq!(shapes[..5], [1, 2, 3, 1, 1], "the array comes first");
            apply(&mut doc, t);
            let mut after = order(doc.data());
            after.retain(|k| before.contains(k));
            assert_eq!(after, before, "{name} {pick}");
            assert_eq!(doc.take_follow_note(), None, "{name} {pick}");
        }
    }
}
