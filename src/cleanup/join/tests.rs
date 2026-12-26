//! Join on curve shapes (native curves CV4b): curves joined to curves stay curves, exactly; a curve joined to a polyline
//! becomes part of the polyline and is listed for the edit's note.
use super::super::{clean, Options, Report};
use crate::curve::{Contour, Seg};
use crate::model::LoopData;
use crate::shapes::new_poly;

fn curve(c: Contour, ce: Option<f64>) -> LoopData {
    let mut l = LoopData::default();
    l.set_native(c, ce).expect("a curve shape");
    l
}

fn join(tol: f64) -> Options {
    Options {
        join: true,
        duplicates: true,
        tiny: true,
        tol,
    }
}

fn contour(l: &LoopData) -> &Contour {
    l.native().expect("a curve").contour()
}

/// The slot's four pieces: a line, a half circle, a line, a half circle, each its own open curve.
fn slot_pieces() -> Vec<Contour> {
    vec![
        Contour::new([0.0, 0.0]).line([40.0, 0.0]),
        Contour::new([40.0, 0.0]).arc([40.0, 20.0], 1.0),
        Contour::new([40.0, 20.0]).line([0.0, 20.0]),
        Contour::new([0.0, 20.0]).arc([0.0, 0.0], 1.0),
    ]
}

fn slot() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("a slot")
}

#[test]
fn curves_whose_ends_meet_close_into_one_exact_curve() {
    let l: Vec<LoopData> = slot_pieces().into_iter().map(|c| curve(c, None)).collect();
    let (r, removed, rep) = clean(&l, None, join(0.05));
    assert_eq!(r.len(), 1, "{rep:?}");
    assert_eq!(removed, vec![1, 2, 3]);
    assert_eq!(
        (rep.joined, rep.closed, rep.open_left, rep.to_polyline.len()),
        (3, 1, 0, 0)
    );
    assert_eq!(contour(&r[0]), &slot());
    assert_eq!(r[0].native().and_then(|n| n.error_bound()), None, "exact");
    assert!(r[0].closed());
}

#[test]
fn pieces_drawn_the_other_way_and_in_any_order_are_turned_round_exactly() {
    let mut p = slot_pieces();
    // the second line drawn backwards, the second arc backwards (its bulge turns sign), in a jumble
    p[2] = p[2].reversed().0;
    p[3] = p[3].reversed().0;
    let order = [3usize, 0, 2, 1];
    let l: Vec<LoopData> = order.iter().map(|&i| curve(p[i].clone(), None)).collect();
    let (r, _, rep) = clean(&l, None, join(0.05));
    assert_eq!((r.len(), rep.closed), (1, 1), "{rep:?}");
    let c = contour(&r[0]);
    assert!(c.closed);
    // the same slot, read from wherever the chain started and whichever way it runs
    let area = c.signed_area().abs();
    assert!((area - slot().signed_area().abs()).abs() < 1e-9, "{area}");
    assert_eq!(c.segs.len(), 4);
    let arcs: Vec<f64> = c
        .segs
        .iter()
        .filter_map(|s| match s {
            Seg::Arc { bulge, .. } => Some(bulge.abs()),
            _ => None,
        })
        .collect();
    assert_eq!(arcs, vec![1.0, 1.0], "{c:?}");
    // every node is one of the slot's four corners, exactly
    let corners = [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]];
    assert!((0..4).all(|n| c.node(n).is_some_and(|p| corners.contains(&p))));
}

#[test]
fn a_gap_within_the_tolerance_is_bridged_by_a_line_and_nothing_moves() {
    let mut p = slot_pieces();
    // the second arc starts 0.03 mm above the line's end
    p[3] = Contour::new([0.0, 20.03]).arc([0.0, 0.0], 1.0);
    let l: Vec<LoopData> = p.iter().map(|c| curve(c.clone(), None)).collect();
    let (r, _, rep) = clean(&l, None, join(0.05));
    assert_eq!((r.len(), rep.closed), (1, 1), "{rep:?}");
    let c = contour(&r[0]);
    assert_eq!(c.segs.len(), 5);
    assert_eq!(c.segs[3], Seg::Line { to: [0.0, 20.03] });
    assert_eq!(
        c.segs[4],
        Seg::Arc {
            to: [0.0, 0.0],
            bulge: 1.0
        }
    );
    assert_eq!(r[0].native().and_then(|n| n.error_bound()), None);
    // wider than the tolerance: one open curve, from the second arc's start round to the line's end
    let (r, _, rep) = clean(&l, None, join(0.02));
    assert_eq!((r.len(), rep.closed, rep.open_left), (1, 0, 1), "{rep:?}");
    let c = contour(&r[0]);
    assert!(!c.closed && c.segs.len() == 4, "{c:?}");
    let ends = [c.start, c.end()];
    assert!(
        ends.contains(&[0.0, 20.03]) && ends.contains(&[0.0, 20.0]),
        "{ends:?}"
    );
}

#[test]
fn a_joined_curve_keeps_the_largest_bound_of_its_pieces() {
    let p = slot_pieces();
    let l: Vec<LoopData> = p
        .iter()
        .enumerate()
        .map(|(i, c)| curve(c.clone(), (i == 1).then_some(0.003)))
        .collect();
    let (r, _, _) = clean(&l, None, join(0.05));
    assert_eq!(r[0].native().and_then(|n| n.error_bound()), Some(0.003));
}

#[test]
fn an_open_chain_of_curves_stays_an_open_curve() {
    let p = slot_pieces();
    let l: Vec<LoopData> = p[..3].iter().map(|c| curve(c.clone(), None)).collect();
    let (r, _, rep) = clean(&l, None, join(0.05));
    assert_eq!(
        (r.len(), rep.joined, rep.closed, rep.open_left),
        (1, 2, 0, 1)
    );
    let c = contour(&r[0]);
    assert!(!c.closed);
    // the chain grew at its start too, and still runs the way the first piece was drawn
    assert_eq!(
        (c.start, c.end(), c.segs.len()),
        ([0.0, 0.0], [0.0, 20.0], 3)
    );
}

/// The joined path runs the way the shape that is kept ran, whichever way the others were drawn and at whichever end they join.
#[test]
fn an_open_path_runs_the_way_its_first_shape_did() {
    let kept = [[20.0, 0.0], [60.0, 0.0]];
    let after = [[60.0, 0.0], [90.0, 10.0]];
    let before = [[0.0, 10.0], [20.0, 0.0]];
    let turned = |v: [[f64; 2]; 2]| [v[1], v[0]];
    for (others, start, end) in [
        (vec![after], kept[0], after[1]),
        (vec![turned(after)], kept[0], after[1]),
        (vec![before], before[0], kept[1]),
        (vec![turned(before)], before[0], kept[1]),
        (vec![after, before], before[0], after[1]),
        (vec![turned(before), after], before[0], after[1]),
    ] {
        for curves in [false, true] {
            let shape = |v: [[f64; 2]; 2]| {
                if curves {
                    curve(Contour::new(v[0]).line(v[1]), None)
                } else {
                    new_poly(&v, false, None).unwrap()
                }
            };
            let l: Vec<LoopData> = [kept].iter().chain(&others).copied().map(shape).collect();
            let (r, _, _) = clean(&l, None, join(0.05));
            assert_eq!(r.len(), 1);
            let p = super::pts(&r[0]);
            assert_eq!((p[0], p[p.len() - 1]), (start, end), "{others:?} {curves}");
        }
    }
}

#[test]
fn a_curve_meeting_a_polyline_becomes_part_of_a_polyline_and_is_listed() {
    let p = slot_pieces();
    // a polyline first: the curves it takes in are removed, and listed
    let mut l = vec![new_poly(&[[0.0, 0.0], [40.0, 0.0]], false, None).expect("a line")];
    l.extend(p[1..].iter().map(|c| curve(c.clone(), None)));
    let (r, removed, rep): (Vec<LoopData>, Vec<usize>, Report) = clean(&l, None, join(0.05));
    assert_eq!((r.len(), rep.closed), (1, 1));
    assert!(!r[0].is_native() && r[0].cv.is_none() && r[0].closed());
    assert_eq!(removed, vec![1, 2, 3]);
    assert_eq!(rep.to_polyline, vec![1, 2, 3]);
    // its points are the slot's: on the line or the arcs' circles
    for q in r[0].pts.chunks_exact(2) {
        let q = [q[0] as f64 / 1000.0, q[1] as f64 / 1000.0];
        let d = if q[0] < 0.0 {
            ((q[0]).hypot(q[1] - 10.0) - 10.0).abs()
        } else if q[0] > 40.0 {
            ((q[0] - 40.0).hypot(q[1] - 10.0) - 10.0).abs()
        } else {
            q[1].abs().min((q[1] - 20.0).abs())
        };
        assert!(d <= 0.0057, "{q:?} {d}");
    }
    // a curve first: it is replaced by the polyline (the edit names it as replaced), and only the removed are listed
    let mut l: Vec<LoopData> = p[..3].iter().map(|c| curve(c.clone(), None)).collect();
    l.push(new_poly(&[[0.0, 20.0], [-10.0, 10.0], [0.0, 0.0]], false, None).expect("a polyline"));
    let (r, _, rep) = clean(&l, None, join(0.05));
    assert_eq!(r.len(), 1);
    assert!(!r[0].is_native() && r[0].cv.is_none() && r[0].closed());
    assert_eq!(rep.to_polyline, vec![1, 2]);
}

#[test]
fn simplify_still_leaves_curves_alone() {
    let mut l = vec![curve(slot(), None)];
    let n = super::super::simplify(&mut l, &[0].into_iter().collect(), 1.0);
    assert_eq!(n, 0);
    assert_eq!(contour(&l[0]), &slot());
}

/// A joint whose ends miss by less than a nanometre (`MIN_LEN_MM`) (#268 review): the next start moves onto the last end, and that move
/// stays in the joined curve's bound instead of being overwritten by the pieces' (here none).
#[test]
fn a_sub_nanometre_joint_move_stays_in_the_bound() {
    let pieces = vec![
        Contour::new([0.0, 0.0]).arc([20.0, 0.0], 1.0),
        Contour::new([20.0, 0.0000008]).arc([0.0, 0.0], 1.0),
    ];
    let l: Vec<LoopData> = pieces.into_iter().map(|c| curve(c, None)).collect();
    let (r, _, rep) = clean(&l, None, join(0.05));
    assert_eq!(r.len(), 1, "{rep:?}");
    let ce = r[0].native().and_then(|n| n.error_bound());
    assert!(matches!(ce, Some(e) if e > 0.0 && e < 1e-5), "{ce:?}");
}

#[test]
fn an_open_mixed_chain_reports_the_removed_curve_in_to_polyline() {
    let l = vec![
        new_poly(&[[0.0, 0.0], [10.0, 0.0]], false, None).expect("a line"),
        curve(Contour::new([10.0, 0.0]).arc([20.0, 0.0], 0.5), None),
    ];
    let (r, removed, rep): (Vec<LoopData>, Vec<usize>, Report) = clean(&l, None, join(0.05));
    assert_eq!(r.len(), 1);
    assert!(!r[0].is_native() && !r[0].closed());
    assert_eq!(removed, vec![1]);
    assert_eq!(rep.to_polyline, vec![1]);
}

#[test]
fn closing_needs_three_points_after_dropping_the_shared_end() {
    use crate::cleanup::{meeting, Meeting};
    let d = crate::shapes::blank_project().data;
    let line = new_poly(&[[10., 10.], [50., 50.], [10.02, 10.]], false, None).unwrap();
    assert_eq!(meeting(&d, &[&line], 0.05), Meeting::Apart);
    assert!(
        crate::cleanup::loose_ends(std::slice::from_ref(&line), 0.05)
            .iter()
            .all(|e| !e.3)
    );
    let (result, _, report) = clean(std::slice::from_ref(&line), None, join(0.05));
    assert_eq!(report.closed, 0);
    assert_eq!(result, [line]);
    let pieces = [
        new_poly(&[[0., 0.], [10., 10.]], false, None).unwrap(),
        new_poly(&[[10., 10.], [0.02, 0.]], false, None).unwrap(),
    ];
    let (result, _, report) = clean(&pieces, None, join(0.05));
    assert_eq!((report.joined, report.closed), (1, 0));
    assert!(!result[0].closed());
}
