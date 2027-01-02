//! Offsets of known outlines against what they are by hand, and of many random ones against an independent measure.
use super::super::beside::beside_of;
use super::*;
use crate::clip::{self, OffsetJoin};

/// How far the kernel's ring can lie from the exact curve here: 0.005 for the lowering, 0.002 for its arcs, and the rounding.
const TOL: f64 = 0.01;

fn ring_of(c: &Contour, right: f64, join: OffsetJoin) -> Vec<Path> {
    let (pts, _) = c
        .lower(0.005, LowerLimits::default(), &|| false)
        .unwrap()
        .to_kernel()
        .unwrap();
    let path: Path = pts.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
    let region = clip::simplify_even_odd(&[path]);
    clip::offset_with_join(&region, right * 1000.0, 2.0, join)
}

/// The offset of a simple contour by `by` outward.
fn offset(c: &Contour, by: f64) -> Result<Vec<Recovered>, Why> {
    let back = c.signed_area() < 0.0;
    let all = beside_of(0, c, by, OffsetJoin::Round, back).ok_or(Why::Source)?;
    let rings = ring_of(c, by, OffsetJoin::Round);
    rings.iter().map(|r| all.recover(r, TOL)).collect()
}

fn slot(a: f64, r: f64) -> Contour {
    Contour::new([0.0, -r])
        .line([a, -r])
        .arc([a, r], 1.0)
        .line([0.0, r])
        .arc([0.0, -r], 1.0)
        .close()
        .unwrap()
}

#[test]
fn a_slot_gives_a_slot() {
    for by in [2.0, -2.0] {
        let out = offset(&slot(30.0, 5.0), by).unwrap();
        assert_eq!(out.len(), 1);
        let want = slot(30.0, 5.0 + by);
        let c = &out[0].contour;
        assert_eq!(c.segs.len(), 4, "{c:?}");
        assert!(dist(c.start, want.start) < 1e-9);
        for (s, w) in c.segs.iter().zip(&want.segs) {
            assert!(dist(s.to(), w.to()) < 1e-9, "{c:?}");
            assert_eq!(std::mem::discriminant(s), std::mem::discriminant(w));
        }
        assert!(out[0].off < 1e-9);
    }
    assert!(offset(&slot(30.0, 5.0), -5.5).unwrap().is_empty());
}

#[test]
fn a_rectangle_gets_round_corners_outside_and_none_inside() {
    let r = Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 20.0])
        .line([0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    for r in [r.clone(), r.reversed().0] {
        let out = offset(&r, 3.0).unwrap().remove(0);
        assert_eq!(out.contour.segs.len(), 8);
        let area = 40.0 * 20.0 + 2.0 * 60.0 * 3.0 + std::f64::consts::PI * 9.0;
        assert!((out.contour.signed_area() - area).abs() < 1e-9);
        let inside = offset(&r, -3.0).unwrap().remove(0);
        assert_eq!(inside.contour.segs.len(), 4);
        assert!((inside.contour.signed_area() - 34.0 * 14.0).abs() < 1e-9);
    }
}

/// A wild but simple outline: points on a circle with their radius moved, joined by lines, arcs and cubics.
fn wild(r: &mut impl FnMut() -> f64, smooth: bool) -> Contour {
    let n = 3 + (r() * 9.0) as usize;
    let size = 5.0 + r() * 60.0;
    let at: Vec<Pt> = (0..n)
        .map(|k| {
            let a = (k as f64 + r() * 0.7) / n as f64 * std::f64::consts::TAU;
            let d = size * (0.45 + 0.55 * r());
            [d * a.cos() + 100.0, d * a.sin() - 50.0]
        })
        .collect();
    let mut c = Contour::new(at[0]);
    for k in 0..n {
        let (a, b) = (at[k], at[(k + 1) % n]);
        let d = sub(b, a);
        let along = |t: f64, off: f64| [a[0] + d[0] * t - d[1] * off, a[1] + d[1] * t + d[0] * off];
        c = match (r() * 3.0) as usize {
            0 => c.line(b),
            1 => c.arc(
                b,
                if r() < 0.5 {
                    0.05 + 0.5 * r()
                } else {
                    -0.05 - 0.3 * r()
                },
            ),
            _ if smooth => {
                let (p, q) = (at[(k + n - 1) % n], at[(k + 2) % n]);
                let h = 0.15;
                let (u, w) = (sub(b, p), sub(q, a));
                c.cubic(
                    [a[0] + u[0] * h, a[1] + u[1] * h],
                    [b[0] - w[0] * h, b[1] - w[1] * h],
                    b,
                )
            }
            _ => c.cubic(
                along(0.3 * r() + 0.1, r() * 0.6 - 0.3),
                along(0.6 + 0.3 * r(), r() * 0.6 - 0.3),
                b,
            ),
        };
    }
    c.close().unwrap()
}

/// Numbers from 0 to 1 that look random, the same each time.
fn numbers(mut state: u64) -> impl FnMut() -> f64 {
    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Every point of a round offset lies at the distance from the source, as far off as the offset says of itself. That is what an offset is,
/// and nothing in how it was made knows it. Nearly every one is a curve: with `RECOVER_SHOW=1` the others are printed.
#[test]
fn a_round_offset_lies_at_the_distance_all_along() {
    let rounds = std::env::var("RECOVER_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(150);
    let show = std::env::var("RECOVER_SHOW").is_ok();
    let mut r = numbers(12345);
    let (mut made, mut asked) = ([0; 3], [0; 3]);
    for round in 0..rounds {
        let smooth = r() < 0.5;
        let c = wild(&mut r, smooth);
        let by = (r() * 2.0 - 1.0) * if r() < 0.5 { 3.0 } else { 15.0 };
        let kind = (r() * 3.0) as usize;
        let join = [OffsetJoin::Round, OffsetJoin::Miter, OffsetJoin::Bevel][kind];
        let mut l = crate::model::LoopData::default();
        l.set_native(c.clone(), None).unwrap();
        let out = crate::shapes::offset_beside(&l, by, join);
        asked[kind] += 1;
        if let Some(why) = out.why {
            if show {
                eprintln!("{round}: {why:?} by {by} {join:?} {c:?}");
            }
            continue;
        }
        made[kind] += 1;
        for s in out.shapes.iter().filter(|_| kind == 0) {
            let (n, off) = (
                s.native().unwrap(),
                s.native().unwrap().error_bound().unwrap_or(0.0),
            );
            assert!(off <= 0.004, "{round}: {off}");
            for i in 0..n.contour().segs.len() {
                for k in 0..9 {
                    let p = n.contour().eval(i, k as f64 / 8.0).unwrap();
                    let d = c.nearest(p).unwrap().dist;
                    let wrong = (d - by.abs()).abs();
                    assert!(
                        wrong <= off + 1e-6,
                        "{round}: {wrong} at {p:?}, said {off}, by {by}: {c:?}"
                    );
                }
            }
        }
    }
    if show {
        eprintln!("{made:?} of {asked:?}");
    }
    // the kernel's own bevels have notches beside bends tighter than the distance, which no exact curve has
    for (made, asked, most) in [
        (made[0], asked[0], 0.02),
        (made[1], asked[1], 0.03),
        (made[2], asked[2], 0.25),
    ] {
        assert!(
            f64::from(asked - made) <= most * f64::from(asked),
            "{made} of {asked}"
        );
    }
}
