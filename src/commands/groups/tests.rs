use super::structure::together;
use super::*;
use crate::ids::ObjectId;
use crate::opkind::OpKind;
use crate::shapes;

/// A square cut on its line, with the start point at fraction `start` of the outline.
fn square(start: f64) -> ProjectData {
    let mut d = shapes::blank_project().data;
    let mut l = shapes::new_rect([10.0, 10.0], [50.003, 47.001], 0.0, None);
    l.id = crate::ids::fresh(&mut d);
    l.start = Some(start);
    let all = [l.id].into();
    d.loops = vec![l];
    d.ops.clear();
    shapes::add_operation(&mut d, &all, OpKind::Online).unwrap();
    d
}

/// A start point that is a rounding error away is accepted when the program says nothing of it, and refused when a digit changes.
#[test]
fn a_rounding_error_that_reaches_the_program_is_refused() {
    let program = |d: &ProjectData| crate::generate(d, Units::Metric).unwrap().lines.to_vec();
    let (mut a, mut b) = (0.1, 0.10001);
    let first = program(&square(a));
    assert!(first != program(&square(b)));
    // to where the digit changes
    while b - a > 1e-13 {
        let m = (a + b) / 2.0;
        *(if program(&square(m)) == first {
            &mut a
        } else {
            &mut b
        }) = m;
    }
    let try_it = |a: f64, b: f64| {
        let (before, mut now) = (square(a), square(b));
        assert_eq!(
            same_cut(&before, &now).unwrap().len(),
            1,
            "not a rounding error"
        );
        only_regrouped(&before, &mut now, &Was::new(), &Memo::default())
    };
    assert!(matches!(try_it(a, b), Err(Miss::Cut(Differs::Shape))));
    try_it(a - 1e-13, a).unwrap();
}

/// Linked copies that one operation cuts come apart with one comparison, on the drawing and in a group, in the order they have when
/// they do so one after another.
#[test]
fn linked_copies_come_apart_together() {
    for nested in [false, true] {
        let mut d = square(0.0);
        for x in [60.0, 110.0] {
            let mut l = d.loops[0].clone();
            l.id = crate::ids::fresh(&mut d);
            shapes::translate(&mut l, x, 0.0);
            d.loops.push(l);
        }
        let file = crate::model::ProjectFile {
            data: d,
            ..shapes::blank_project()
        };
        let mut doc = Document::new(file, String::new());
        let ids: Vec<ObjectId> = doc.data().loops.iter().map(|l| l.id).collect();
        let first = |a: Answer| *a.unwrap().value.selection.first().unwrap();
        let g = first(group(&mut doc, &ids[..2].iter().copied().collect()));
        let mut all = vec![g];
        for k in 1..6 {
            let by = [0.0, 60.0 * f64::from(k)];
            all.push(first(duplicate_linked(&mut doc, &[g].into(), by)));
        }
        let mut scope = None;
        if nested {
            let mut held: Selection = all.iter().copied().collect();
            held.insert(ids[2]);
            let outer = first(group(&mut doc, &held));
            scope = doc
                .data()
                .instances
                .iter()
                .find(|i| i.id == outer)
                .map(|i| i.part);
        }
        let plan = together(doc.data(), scope, &all, &Memo::default()).unwrap();
        for id in &all {
            ungroup(&mut doc, &[*id].into()).unwrap();
        }
        assert_eq!(plan.data.loops, doc.data().loops, "{nested}");
        assert_eq!(plan.data.parts, doc.data().parts, "{nested}");
        assert_eq!(plan.data.cut_order, doc.data().cut_order, "{nested}");
    }
}
