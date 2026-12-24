use super::*;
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
