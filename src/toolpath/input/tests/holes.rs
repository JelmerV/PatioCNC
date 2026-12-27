//! CV3a: Drill and Bore take a native circle as drawn, and do not take round-looking cubics for one.
use super::*;
use crate::model::Operation;
use crate::opkind::OpKind;
use crate::toolpath::note::NoteCode;

/// A native circle of three arcs (centre `c`, radius `r`), turning `ccw` or clockwise.
fn arcs(c: [f64; 2], r: f64, ccw: bool) -> Curve0 {
    let at = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
    let (b, s) = if ccw { (1.0, 1.0) } else { (-1.0, -1.0) };
    let third = std::f64::consts::TAU / 3.0;
    // bulge of a third of a turn: tan(120° / 4)
    let k = (third / 4.0).tan() * b;
    Curve0::new(at(0.0))
        .arc(at(s * third), k)
        .arc(at(s * 2.0 * third), k)
        .arc(at(0.0), k)
        .close()
        .unwrap()
}

/// Four cubics that round a circle off to about 0.03 % of its radius: round to the eye, not a circle.
fn cubics(c: [f64; 2], r: f64) -> Curve0 {
    let k = 0.552_284_75 * r;
    let p = |x: f64, y: f64| [c[0] + x, c[1] + y];
    Curve0::new(p(r, 0.0))
        .cubic(p(r, k), p(k, r), p(0.0, r))
        .cubic(p(-k, r), p(-r, k), p(-r, 0.0))
        .cubic(p(-r, -k), p(-k, -r), p(0.0, -r))
        .cubic(p(k, -r), p(r, -k), p(r, 0.0))
        .close()
        .unwrap()
}

fn native(c: Curve0) -> LoopData {
    let mut l = crate::shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None).unwrap();
    l.set_native(c, None).unwrap();
    l
}

/// One `kind` operation with the flat end mill, 4 mm deep, cutting `l`.
fn one(kind: OpKind, mut l: LoopData) -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
    let flat = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .unwrap()
        .id
        .clone();
    let mut p = crate::shapes::default_op_params(&flat);
    p.kind = kind;
    p.depth = 4.0;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 1;
    l.set_operation(OperationId::from_wire(1));
    d.loops.push(l);
    crate::ids::normalize(&mut d);
    d
}

fn codes(d: &ProjectData) -> (Vec<NoteCode>, String) {
    let o = crate::toolpath::generate(d, Units::Metric).unwrap();
    (o.notes.iter().map(|n| n.code).collect(), o.gcode())
}

/// The two programs move the same way, every coordinate within `tol` mm.
fn same_moves(a: &str, b: &str, tol: f64) {
    let (la, lb): (Vec<_>, Vec<_>) = (a.lines().collect(), b.lines().collect());
    assert_eq!(la.len(), lb.len());
    for (x, y) in la.iter().zip(&lb) {
        let (wx, wy): (Vec<_>, Vec<_>) = (x.split(' ').collect(), y.split(' ').collect());
        assert_eq!(wx.len(), wy.len(), "{x} | {y}");
        for (u, v) in wx.iter().zip(&wy) {
            match (
                u.get(1..).and_then(|n| n.parse::<f64>().ok()),
                v.get(1..).and_then(|n| n.parse::<f64>().ok()),
            ) {
                (Some(p), Some(q)) if u.as_bytes()[0] == v.as_bytes()[0] => {
                    assert!((p - q).abs() <= tol, "{x} | {y}")
                }
                _ => assert_eq!(u, v, "{x} | {y}"),
            }
        }
    }
}

#[test]
fn a_closed_run_of_arcs_on_one_circle_is_that_circle() {
    for ccw in [true, false] {
        let (c, r) = arcs([20.25, -3.5], 6.0, ccw).circle().unwrap();
        assert!(
            (c[0] - 20.25).abs() < 1e-9 && (c[1] + 3.5).abs() < 1e-9 && (r - 6.0).abs() < 1e-9,
            "{c:?} {r}"
        );
    }
    // two half circles, as a DXF CIRCLE or a drawn circle made native
    let two = Curve0::new([1.0, 0.0])
        .arc([-1.0, 0.0], 1.0)
        .arc([1.0, 0.0], 1.0)
        .close()
        .unwrap();
    assert_eq!(two.circle(), Some(([0.0, 0.0], 1.0)));
    // not circles: cubics, a slot, arcs on two circles, an open run, a run that turns back
    assert_eq!(cubics([0.0, 0.0], 5.0).circle(), None);
    assert_eq!(slot(0.0, None).native().unwrap().contour().circle(), None);
    let two_circles = Curve0::new([1.0, 0.0])
        .arc([-1.0, 0.0], 1.0)
        .arc([1.0, 0.0], 0.5)
        .close()
        .unwrap();
    assert_eq!(two_circles.circle(), None);
    let open = Curve0::new([1.0, 0.0])
        .arc([-1.0, 0.0], 1.0)
        .arc([1.0, 0.0], 1.0);
    assert_eq!(open.circle(), None);
    // four quarter arcs with bulges rounded as files write them (tan 22.5° = 0.41421356…) are still the circle
    for (r, b) in [(10.0, 0.414214), (1.0, 0.4142136), (250.0, 0.414214)] {
        let q = Curve0::new([r, 0.0])
            .arc([0.0, r], b)
            .arc([-r, 0.0], b)
            .arc([0.0, -r], b)
            .arc([r, 0.0], b)
            .close()
            .unwrap();
        let (c, rr) = q.circle().unwrap();
        assert!(
            c[0].abs() < 1e-3 && c[1].abs() < 1e-3 && (rr - r).abs() < 1e-3,
            "{r}: {c:?} {rr}"
        );
    }
    // the limit for six-decimal quarter arcs is about 470 mm: opposite arcs' centres move apart by twice the rounding
    let quarters = |r: f64| {
        let b = 0.414214;
        Curve0::new([r, 0.0])
            .arc([0.0, r], b)
            .arc([-r, 0.0], b)
            .arc([0.0, -r], b)
            .arc([r, 0.0], b)
            .close()
            .unwrap()
    };
    assert!(quarters(460.0).circle().is_some());
    assert!(quarters(500.0).circle().is_none());
    // but arcs whose centres are a hundredth apart are not one circle
    let off = Curve0::new([1.0, 0.0])
        .arc([-1.0, 0.0], 1.0)
        .arc([1.0, 0.0], 1.02)
        .close()
        .unwrap();
    assert_eq!(off.circle(), None);
    let back = Curve0::new([1.0, 0.0])
        .arc([-1.0, 0.0], 1.0)
        .arc([1.0, 0.0], -1.0)
        .close();
    assert!(back.map_or(true, |b| b.circle().is_none()));
}

#[test]
fn bore_cuts_a_native_circle_as_the_drawn_circle_it_is() {
    let drawn = one(
        OpKind::Bore,
        crate::shapes::new_circle([20.0, 20.0], 6.0, None),
    );
    let (dc, dg) = codes(&drawn);
    assert!(!dc.contains(&NoteCode::BoreNonCircle), "{dc:?}");
    for ccw in [true, false] {
        let d = one(OpKind::Bore, native(arcs([20.0, 20.0], 6.0, ccw)));
        assert!(d.loops[0].is_native() && d.loops[0].cr.is_none());
        let (c, g) = codes(&d);
        assert!(!c.contains(&NoteCode::BoreNonCircle), "{c:?}");
        // native circle chords honor the motion share (0.005 mm at default 0.02 mm), finer than legacy ARC_CHORD_TOL (0.01 mm)
        assert!(g.lines().count() > dg.lines().count());
        // at 0.1 mm job accuracy, motion share (0.025 mm) caps at ARC_CHORD_TOL (0.01 mm), matching the drawn circle's chords
        let mut coarse = d.clone();
        coarse.job.acc = Some(0.1);
        same_moves(&codes(&coarse).1, &dg, 0.0015);
        // at 0.005 mm job accuracy, chords tighten further to the 0.00125 mm motion share
        let mut fine = d.clone();
        fine.job.acc = Some(0.005);
        assert!(codes(&fine).1.lines().count() > g.lines().count());
    }
}

#[test]
fn drill_drills_a_native_circle_without_calling_it_odd() {
    let (_, dg) = codes(&one(
        OpKind::Drill,
        crate::shapes::new_circle([20.0, 20.0], 1.5, None),
    ));
    let (c, g) = codes(&one(OpKind::Drill, native(arcs([20.0, 20.0], 1.5, true))));
    assert!(!c.contains(&NoteCode::DrillNonCircle), "{c:?}");
    same_moves(&g, &dg, 0.0015);
}

#[test]
fn round_looking_cubics_are_not_taken_for_a_hole() {
    // Bore skips the shape, and with nothing else to cut there is no program
    let e = crate::toolpath::generate(
        &one(OpKind::Bore, native(cubics([20.0, 20.0], 6.0))),
        Units::Metric,
    )
    .unwrap_err();
    assert!(e.contains("is not a circle"), "{e}");
    let (c, _) = codes(&one(OpKind::Drill, native(cubics([20.0, 20.0], 1.5))));
    assert!(c.contains(&NoteCode::DrillNonCircle), "{c:?}");
}
