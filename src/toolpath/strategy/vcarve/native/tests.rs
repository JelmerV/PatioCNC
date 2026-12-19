//! CV3d: the region a V-carve or an inlay reads from native shapes, and the margin that goes with it.
use super::*;
use crate::curve::{Contour as Curve0, QUANT_ERR_MM};
use crate::model::LoopData;
use crate::toolpath::accuracy::Budget;

fn native_circle(c: [f64; 2], r: f64) -> LoopData {
    let k = Curve0::new([c[0] + r, c[1]])
        .arc([c[0] - r, c[1]], 1.0)
        .arc([c[0] + r, c[1]], 1.0)
        .close()
        .expect("a circle");
    let mut l = crate::shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None)
        .expect("a shape");
    l.set_native(k, None).expect("native");
    l
}

fn read(loops: &[LoopData]) -> Vec<Contour<'_>> {
    loops
        .iter()
        .map(|l| Contour::read(l, Budget::default(), &|| false).expect("read"))
        .collect()
}

#[test]
fn native_shapes_are_read_finer_and_keep_only_that_bound() {
    let loops = [native_circle([50.0, 50.0], 12.0)];
    let shapes = read(&loops);
    let (region, margin) = region(&shapes, &Cancel::never())
        .expect("not cancelled")
        .expect("native");
    // the bound of a reading at READ_MM, rounded to the grid: well under the fixed margin legacy points keep
    assert!(margin <= READ_MM + QUANT_ERR_MM + 1e-9, "{margin}");
    assert!(margin < super::super::medial::MARGIN);
    // every corner of the region lies on the drawn circle within that bound, and there are more of them than the shape holds
    let ring = &region[0];
    assert!(ring.len() > shapes[0].pts().len() / 2);
    for p in ring {
        let d = (p[0] as f64 / 1000.0 - 50.0).hypot(p[1] as f64 / 1000.0 - 50.0);
        assert!((d - 12.0).abs() <= margin, "{d}");
    }
}

#[test]
fn a_legacy_or_mixed_region_keeps_its_points_and_the_fixed_margin() {
    let legacy = crate::shapes::new_poly(
        &[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
        true,
        None,
    )
    .expect("a square");
    let loops = [legacy.clone()];
    assert!(region(&read(&loops), &Cancel::never())
        .expect("ok")
        .is_none());
    let loops = [native_circle([10.0, 10.0], 5.0), legacy];
    assert!(region(&read(&loops), &Cancel::never())
        .expect("ok")
        .is_none());
}

#[test]
fn a_cancelled_reading_is_reported_as_cancelled() {
    let loops = [native_circle([50.0, 50.0], 400.0)];
    let shapes = read(&loops);
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(matches!(region(&shapes, &cancel), Err(GenError::Cancelled)));
}
