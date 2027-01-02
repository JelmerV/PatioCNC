//! Sharp and bevelled corners on curve shapes (native curves CV4a, as merged with main's Offset modes in #266): the exact
//! chord beside arcs, every corner of a self-crossing curve, caps that other parts of the shape reach, and curve shapes of
//! lines against the kernel's own offset of the same polygons. Split from curve_tools.rs for size.
use patiocnc_core::commands::curves;
use patiocnc_core::curve::{Contour, QUANT_ERR_MM};
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::LoopData;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::{self, CURVE_EDIT_TOL_MM};

type P = [f64; 2];

/// What a curved shape's derived points may be off its curve: the lowering at the source share and the µm grid.
const DERIVED: f64 = 0.005 + QUANT_ERR_MM;

/// A document holding `contours` as curved shapes, their ids in order, nothing selected and no note pending.
fn doc_with(contours: Vec<Contour>) -> (Document, Vec<ObjectId>) {
    let mut d = Document::new(shapes::blank_project(), String::new());
    let ids = contours
        .into_iter()
        .map(|c| curves::add_contour(&mut d, c).expect("adds").value)
        .collect();
    d.set_selection(Selection::new());
    assert!(d.take_follow_note().is_none());
    (d, ids)
}

fn shape(d: &Document, id: ObjectId) -> &LoopData {
    d.data().loops.iter().find(|l| l.id == id).expect("there")
}

fn pts(l: &LoopData) -> Vec<P> {
    l.pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
        .collect()
}

fn seg_dist(a: P, b: P, q: P) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (q[0] - a[0] - dx * t).hypot(q[1] - a[1] - dy * t)
}

/// Distance from `q` to the edges of a closed polyline.
fn to_outline(l: &LoopData, q: P) -> f64 {
    let p = pts(l);
    (0..p.len())
        .map(|i| seg_dist(p[i], p[(i + 1) % p.len()], q))
        .fold(f64::INFINITY, f64::min)
}

fn ring_area(l: &LoopData) -> f64 {
    let p = pts(l);
    let n = p.len();
    (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            p[i][0] * p[j][1] - p[j][0] * p[i][1]
        })
        .sum::<f64>()
        / 2.0
}

/// Corners beside an arc and on a curve that crosses itself (#266 review). Where a line meets an arc, every join gives one
/// shape and the bevel lies on the chord between the corner's exact offset points (the kernel's bevel of the derived
/// points missed it and left a sliver shape); a bow tie's lobes wind opposite ways, yet all four corners get their join;
/// a cap reaching over another part keeps that part's offset; a near-reversal off the grid still reads as convex.
#[test]
fn offset_corners_beside_an_arc_and_on_a_crossing_curve() {
    use patiocnc_core::clip::OffsetJoin;
    let bound = DERIVED + 2.0 * CURVE_EDIT_TOL_MM + QUANT_ERR_MM;
    let (s, c) = 10f64.to_radians().sin_cos();
    let tip = [50.0 * c, 50.0 * s];
    let needle = Contour::new([0.0, 0.0])
        .line(tip)
        .arc([50.0, 0.0], 0.1)
        .line([0.0, 0.0])
        .close()
        .expect("a needle");
    let (d, ids) = doc_with(vec![needle.clone()]);
    let l = shape(&d, ids[0]).clone();
    let (u_in, u_out) = (
        needle.tangent(0, 1.0).expect("a tangent"),
        needle.tangent(1, 0.0).expect("a tangent"),
    );
    // outward: to the right of a counter-clockwise curve
    let o = needle.signed_area().signum();
    let normal = |u: [f64; 2]| [o * u[1], -o * u[0]];
    let (n_in, n_out) = (normal(u_in), normal(u_out));
    for dist in [0.5, 1.0, 2.0, 4.0] {
        for join in [OffsetJoin::Round, OffsetJoin::Miter, OffsetJoin::Bevel] {
            let out = shapes::offset_loop_with_join(&l, dist, join);
            assert_eq!(out.len(), 1, "{join:?} at {dist} mm");
        }
        let out = shapes::offset_loop_with_join(&l, dist, OffsetJoin::Bevel);
        let a = [tip[0] + n_in[0] * dist, tip[1] + n_in[1] * dist];
        let b = [tip[0] + n_out[0] * dist, tip[1] + n_out[1] * dist];
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let off = to_outline(&out[0], q);
            assert!(off <= bound, "bevel at {dist} mm, {t}: {off}");
        }
    }

    // a bow tie: each corner turns 135°; outward by 1 mm a mitre adds tan(67.5°) − 67.5° rad, a bevel takes away
    // (135° rad − sin 135°) / 2 against the round join, at every one of the four corners (to 0.1 mm²: the round join's
    // chords; two corners joined would be 2.5 and 1.6 mm² short)
    let bow = Contour::new([0.0, 0.0])
        .line([20.0, 20.0])
        .line([20.0, 0.0])
        .line([0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .expect("a bow tie");
    let (d, ids) = doc_with(vec![bow]);
    let l = shape(&d, ids[0]).clone();
    let area = |join| {
        shapes::offset_loop_with_join(&l, 1.0, join)
            .iter()
            .map(|r| ring_area(r).abs())
            .sum::<f64>()
    };
    let (round, miter, bevel) = (
        area(OffsetJoin::Round),
        area(OffsetJoin::Miter),
        area(OffsetJoin::Bevel),
    );
    let phi = 135f64.to_radians();
    let gain = (phi / 2.0).tan() - phi / 2.0;
    let loss = (phi - phi.sin()) / 2.0;
    assert!((miter - round - 4.0 * gain).abs() <= 0.1, "{miter} {round}");
    assert!((round - bevel - 4.0 * loss).abs() <= 0.1, "{round} {bevel}");

    // a 0.2 mm slot in a U, offset 2 mm with bevels: each mouth corner's cap reaches over the other side, whose top edge's
    // strip still covers it (the first fix took the shape near every corner out and left a hollow there)
    let u = Contour::new([-10.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0])
        .line([0.1, 10.0])
        .line([0.1, 2.0])
        .line([-0.1, 2.0])
        .line([-0.1, 10.0])
        .line([-10.0, 10.0])
        .line([-10.0, 0.0])
        .close()
        .expect("a U");
    let (d, ids) = doc_with(vec![u]);
    let out = shapes::offset_loop_with_join(shape(&d, ids[0]), 2.0, OffsetJoin::Bevel);
    assert_eq!(out.len(), 1);
    for q in [[0.4, 11.9], [-0.4, 11.9], [0.3, 11.95]] {
        assert!(inside(&out[0], q), "{q:?} lost");
    }
    // over the slot itself: each mouth corner's bevel triangle reaches into the other one's cap
    for q in [[0.09, 11.95], [-0.09, 11.95], [0.05, 11.9]] {
        assert!(inside(&out[0], q), "{q:?} lost");
    }

    // a comb offset 4 mm: the triangle of one tooth's corner lies in the cap of the next one's
    let comb = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 5.0])
        .line([9.8, 5.0])
        .line([9.8, 1.0])
        .line([5.2, 1.0])
        .line([5.2, 5.0])
        .line([5.0, 5.0])
        .line([5.0, 1.0])
        .line([0.0, 1.0])
        .line([0.0, 0.0])
        .close()
        .expect("a comb");
    let (d, ids) = doc_with(vec![comb]);
    let out = shapes::offset_loop_with_join(shape(&d, ids[0]), 4.0, OffsetJoin::Bevel);
    for q in [[6.513, 6.249], [8.487, 6.249]] {
        assert!(out.iter().any(|r| inside(r, q)), "{q:?} lost");
    }

    // two blocks joined by a 0.2 mm neck, shrunk 2 mm: the neck's corner triangles stay cut away
    let neck = Contour::new([0.0, -10.0])
        .line([10.0, -10.0])
        .line([10.0, -0.1])
        .line([20.0, -0.1])
        .line([20.0, -10.0])
        .line([30.0, -10.0])
        .line([30.0, 10.0])
        .line([20.0, 10.0])
        .line([20.0, 0.1])
        .line([10.0, 0.1])
        .line([10.0, 10.0])
        .line([0.0, 10.0])
        .line([0.0, -10.0])
        .close()
        .expect("a neck");
    let (d, ids) = doc_with(vec![neck]);
    let out = shapes::offset_loop_with_join(shape(&d, ids[0]), -2.0, OffsetJoin::Bevel);
    assert!(
        out.iter().all(|r| !inside(r, [8.1, 0.05])),
        "a spike in the neck"
    );

    // a spike turning about 173° at an apex off the µm grid: read as convex, so the mitre (cut at four times the
    // distance) reaches past the apex
    let spike = Contour::new([0.0004, 0.0004])
        .line([50.0, 0.0004])
        .line([50.0, 6.0])
        .line([0.0004, 0.0004])
        .close()
        .expect("a spike");
    let (d, ids) = doc_with(vec![spike]);
    let out = shapes::offset_loop_with_join(shape(&d, ids[0]), 1.0, OffsetJoin::Miter);
    assert_eq!(out.len(), 1);
    assert!(inside(&out[0], [-2.0, 0.0]), "the mitre at the apex");
}

/// Whether `q` lies inside the outline of `l` (even-odd).
fn inside(l: &LoopData, q: P) -> bool {
    let p = pts(l);
    let n = p.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1])
            && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            c = !c;
        }
    }
    c
}

/// On shapes of straight lines the kernel's own bevel and mitre are exact, so a curve shape of lines must offset like the
/// same polygon does (#266 review): random stars and combs with narrow gaps, in and out, every point of a grid farther than 0.03 mm from both
/// outlines on the same side of both.
#[test]
fn straight_curve_shapes_offset_as_their_polygons_do() {
    use patiocnc_core::clip::{self, OffsetJoin};
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let to_pts = |r: &[[i64; 2]]| -> Vec<P> {
        r.iter()
            .map(|p| [p[0] as f64 / 1000.0, p[1] as f64 / 1000.0])
            .collect()
    };
    let near = |rings: &[Vec<P>], q: P| {
        rings
            .iter()
            .any(|r| (0..r.len()).any(|i| seg_dist(r[i], r[(i + 1) % r.len()], q) <= 0.03))
    };
    let odd = |rings: &[Vec<P>], q: P| {
        let mut c = false;
        for r in rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if (a[1] > q[1]) != (b[1] > q[1])
                    && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    c = !c;
                }
            }
        }
        c
    };
    for star in 0..24 {
        let tips: Vec<P> = if star % 2 == 0 {
            let n = 5 + star % 6;
            (0..n)
                .map(|i| {
                    let a = std::f64::consts::TAU * (i as f64 + 0.3 * rnd()) / n as f64;
                    let r = 2.0 + 10.0 * rnd();
                    [r * a.cos(), r * a.sin()]
                })
                .collect()
        } else {
            // a comb: teeth up from a bar, the gaps between them 0.1 to 0.8 mm, their tops slanted
            let mut v = vec![[-12.0, -4.0], [12.0, -4.0]];
            let mut x = 12.0;
            while x > -10.0 {
                let w = 0.5 + 3.0 * rnd();
                let (h0, h1) = (2.0 + 8.0 * rnd(), 2.0 + 8.0 * rnd());
                v.push([x, h0]);
                v.push([(x - w).max(-12.0), h1]);
                x -= w;
                if x <= -10.0 {
                    break;
                }
                v.push([x, -2.0]);
                x -= 0.1 + 0.7 * rnd();
                v.push([x, -2.0]);
            }
            v.push([-12.0, 3.0]);
            v
        };
        let mut c = Contour::new(tips[0]);
        for p in &tips[1..] {
            c = c.line(*p);
        }
        let c = c.line(tips[0]).close().expect("a star");
        let (d, ids) = doc_with(vec![c]);
        let l = shape(&d, ids[0]).clone();
        let path: Vec<[i64; 2]> = l.pts.chunks(2).map(|q| [q[0], q[1]]).collect();
        let region = clip::simplify_even_odd(&[path]);
        for dist in [0.5, 2.0, 5.0, -0.5, -1.5] {
            for join in [OffsetJoin::Bevel, OffsetJoin::Miter] {
                let ours: Vec<Vec<P>> = shapes::offset_loop_with_join(&l, dist, join)
                    .iter()
                    .map(pts)
                    .collect();
                let theirs: Vec<Vec<P>> = clip::offset_with_join(&region, dist * 1000.0, 2.0, join)
                    .iter()
                    .map(|r| to_pts(r))
                    .collect();
                for gx in 0..90 {
                    for gy in 0..90 {
                        let q = [-18.0 + 0.4 * gx as f64, -18.0 + 0.4 * gy as f64];
                        if near(&ours, q) || near(&theirs, q) {
                            continue;
                        }
                        assert_eq!(
                            odd(&ours, q),
                            odd(&theirs, q),
                            "star {star}, {join:?} {dist}: {q:?}"
                        );
                    }
                }
            }
        }
    }
}

/// Where an arc is tighter than the offset distance on the side the offset grows to, its strip's normals cross (#266
/// review 3): the band is two triangles, and no hole (outward) or island (inward) is left where a twisted quadrilateral
/// would have cancelled the other strips and joins.
#[test]
fn arcs_tighter_than_the_distance_leave_no_holes() {
    use patiocnc_core::clip::OffsetJoin;
    // a box with a 1 mm semicircular notch in its right side, offset 1.2 to 1.8 mm
    let notch = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 3.0])
        .arc([10.0, 5.0], -1.0)
        .line([10.0, 12.0])
        .line([0.0, 12.0])
        .line([0.0, 0.0])
        .close()
        .expect("a notch");
    let (d, ids) = doc_with(vec![notch]);
    for dist in [1.2, 1.5, 1.8] {
        for join in [OffsetJoin::Bevel, OffsetJoin::Miter] {
            let out = shapes::offset_loop_with_join(shape(&d, ids[0]), dist, join);
            assert_eq!(out.len(), 1, "{join:?} {dist}");
            assert!(inside(&out[0], [10.37, 3.52]), "{join:?} {dist}");
        }
    }
    // a 1 mm bump up into a box's top, shrunk 1.5 mm: nothing is kept within the distance of it
    let bump = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0])
        .line([5.0, 10.0])
        .arc([3.0, 10.0], 1.0)
        .line([0.0, 10.0])
        .line([0.0, 0.0])
        .close()
        .expect("a bump");
    let (d, ids) = doc_with(vec![bump]);
    for join in [OffsetJoin::Bevel, OffsetJoin::Miter] {
        let out = shapes::offset_loop_with_join(shape(&d, ids[0]), -1.5, join);
        assert!(out.iter().all(|r| !inside(r, [4.27, 9.64])), "{join:?}");
        assert_eq!(out.len(), 1, "{join:?}");
    }
}

/// What the offsets of curves are by hand: a slot's a slot, and a cubic's within its bound of the exact one, both ways.
#[test]
fn offsets_are_the_exact_curves() {
    use patiocnc_core::clip::OffsetJoin;
    use patiocnc_core::curve::Seg;
    let slot = |r: f64| {
        Contour::new([0.0, -r])
            .line([40.0, -r])
            .arc([40.0, r], 1.0)
            .line([0.0, r])
            .arc([0.0, -r], 1.0)
            .close()
            .expect("a slot")
    };
    let (d, ids) = doc_with(vec![slot(10.0)]);
    for by in [3.0, -3.0, -9.9] {
        for join in [OffsetJoin::Round, OffsetJoin::Miter, OffsetJoin::Bevel] {
            let out = shapes::offset_loop_with_join(shape(&d, ids[0]), by, join);
            assert_eq!(out.len(), 1);
            let n = out[0].native().expect("a curve");
            assert_eq!(n.error_bound(), None);
            let want = slot(10.0 + by);
            for k in 0..4 {
                let (p, q) = (n.contour().node(k).unwrap(), want.node(k).unwrap());
                assert!((p[0] - q[0]).hypot(p[1] - q[1]) < 1e-9, "{by} {join:?}");
            }
            let is = n
                .contour()
                .segs
                .iter()
                .map(|s| matches!(s, Seg::Arc { .. }));
            assert!(is.eq([false, true, false, true]));
        }
    }
    // past its width nothing is left, as the kernel says
    assert!(shapes::offset_loop(shape(&d, ids[0]), -10.5).is_empty());

    let leaf = Contour::new([0.0, 0.0])
        .cubic([10.0, -18.0], [40.0, -18.0], [60.0, 0.0])
        .cubic([40.0, 25.0], [10.0, 25.0], [0.0, 0.0])
        .close()
        .expect("a leaf");
    let (d, ids) = doc_with(vec![leaf.clone()]);
    for by in [4.0, -4.0] {
        let out = shapes::offset_loop(shape(&d, ids[0]), by);
        assert_eq!(out.len(), 1);
        let n = out[0].native().expect("a curve");
        let bound = n.error_bound().expect("fitted");
        assert!(bound <= 0.0011, "{bound}");
        // the exact offset of the source at many of its points, but for the ends that are cut off at the tips
        let c = n.contour();
        for seg in 0..2 {
            for i in 15..85 {
                let u = f64::from(i) / 100.0;
                let (p, t) = (leaf.eval(seg, u).unwrap(), leaf.tangent(seg, u).unwrap());
                let q = [p[0] + by * t[1], p[1] - by * t[0]];
                let off = c.nearest(q).expect("near").dist;
                assert!(off <= bound + 1e-6, "{by} {seg} {u}: {off}");
            }
        }
    }
}
