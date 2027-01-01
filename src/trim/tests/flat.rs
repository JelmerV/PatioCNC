//! Trim against a search of its own (`curve::flat_tests`): a flat arc, a rounded plate, a circle or a line, with small circles,
//! flat arcs, lines and rounded plates across it, near the origin and far from it. The cuts beside the click are the nearest
//! crossings that search finds, to less than a micrometre.
use super::super::*;
use crate::curve::flat_tests::{inside, on, reference, One, Rng};
use crate::curve::{dist, Contour, Pt, Seg};

fn curve(c: Contour) -> LoopData {
    let mut l = LoopData::default();
    l.set_native(c, None).unwrap();
    l
}

fn segs(c: &Contour) -> Vec<One> {
    (0..c.segs.len())
        .map(|i| (c.seg_from(i), c.segs[i]))
        .collect()
}

/// A plate of `w` by `h` with round corners, turned by `dir`, its middle at `p`.
fn plate(p: Pt, dir: f64, w: f64, h: f64, r: f64) -> Contour {
    let at = |x: f64, y: f64| {
        let (s, c) = dir.sin_cos();
        [p[0] + x * c - y * s, p[1] + x * s + y * c]
    };
    let (x, y, b) = (w / 2.0, h / 2.0, 2f64.sqrt() - 1.0);
    Contour::new(at(r - x, -y))
        .line(at(x - r, -y))
        .arc(at(x, r - y), b)
        .line(at(x, y - r))
        .arc(at(x - r, y), b)
        .line(at(r - x, y))
        .arc(at(-x, y - r), b)
        .line(at(-x, r - y))
        .arc(at(r - x, -y), b)
        .close()
        .unwrap()
}

/// An arc through `p` in the direction `dir`, `length` long with the radius `r`, `p` at the part `at` of it.
fn arch(p: Pt, dir: f64, r: f64, length: f64, at: f64, turn: f64) -> Contour {
    let c = [p[0] - turn * r * dir.sin(), p[1] + turn * r * dir.cos()];
    let a = (p[1] - c[1]).atan2(p[0] - c[0]);
    let end = |k: f64| {
        [
            c[0] + r * (a + turn * k / r).cos(),
            c[1] + r * (a + turn * k / r).sin(),
        ]
    };
    Contour::new(end(-at * length)).arc(end((1.0 - at) * length), turn * (length / r / 4.0).tan())
}

fn random(g: &mut Rng, p: Pt, small: bool) -> Contour {
    let (dir, turn) = (g.of(-3.1, 3.1), g.sign());
    let size = if small {
        g.size(1.0, 60.0)
    } else {
        g.size(200.0, 4000.0)
    };
    match (g.next() * 4.0) as usize {
        0 => Contour::circle_of([p[0] + size * dir.cos(), p[1] + size * dir.sin()], size).unwrap(),
        1 => {
            let (w, h) = (size, size * g.of(0.2, 1.0));
            let r = h * g.of(0.02, 0.49);
            // (p on one of its sides, or at a corner)
            let y = g.of(-0.5, 0.5) * h;
            let (s, c) = dir.sin_cos();
            plate(
                [p[0] - w / 2.0 * c + y * s, p[1] - w / 2.0 * s - y * c],
                dir,
                w,
                h,
                r,
            )
        }
        2 => arch(p, dir, g.size(size, 2e5), size, g.of(0.1, 0.9), turn),
        _ => {
            let at = |k: f64| [p[0] + k * dir.cos(), p[1] + k * dir.sin()];
            Contour::new(at(-size * g.of(0.1, 0.9))).line(at(size * g.of(0.1, 0.9)))
        }
    }
}

/// Where `c` is crossed by `o`, by the reference.
fn met(c: &Contour, o: &Contour) -> Vec<Pt> {
    let mut out = vec![];
    for a in segs(c) {
        for b in segs(o) {
            let long = |s: &One| match s.1 {
                // (an arc that goes far round has its ends near each other)
                Seg::Arc { to, bulge } => dist(s.0, to) * (1.0 + bulge.abs()),
                _ => dist(s.0, s.1.to()),
            };
            let (x, y) = if long(&a) <= long(&b) { (a, b) } else { (b, a) };
            let all = reference(&x, &y, 300).into_iter().map(|t| on(&x, t));
            out.extend(all.filter(|q| inside(&y, *q) > -1e-9));
        }
    }
    out
}

/// How far along `c` the point `p` on it is.
fn along(c: &Contour, p: Pt) -> f64 {
    let n = c.nearest(p).unwrap();
    let part = |i: usize, t: f64| match c.segs[i] {
        Seg::Arc { to, bulge } => {
            t * dist(c.seg_from(i), to) * (1.0 + bulge * bulge) * bulge.atan() / bulge
        }
        s => t * dist(c.seg_from(i), s.to()),
    };
    (0..n.seg).map(|i| part(i, 1.0)).sum::<f64>() + part(n.seg, n.t)
}

/// Trims one random shape: what is wrong, or whether it was looked at.
fn trim(g: &mut Rng) -> Result<bool, String> {
    let far = if g.chance(3) { 1e4 } else { 0.0 };
    let p = [g.of(-far, far), g.of(-far, far)];
    let small = g.chance(4);
    let c = random(g, p, small);
    let total = c.length(1e-9).unwrap();
    let mut others = vec![];
    for _ in 0..1 + (g.next() * 4.0) as usize {
        let n = c.segs.len() as f64;
        let (i, t) = ((g.next() * n) as usize, g.next());
        let small = !g.chance(3);
        others.push(random(g, on(&segs(&c)[i], t), small));
    }
    let mut cuts: Vec<(f64, Pt)> = others
        .iter()
        .flat_map(|o| met(&c, o))
        .map(|q| (along(&c, q), q))
        .collect();
    if !c.closed {
        cuts.extend([(0.0, c.start), (total, c.end())]);
    }
    // (what is nearer together than this, or an end that is near another shape, has rules of its own)
    let ends = |c: &Contour| {
        if c.closed {
            vec![]
        } else {
            vec![c.start, c.end()]
        }
    };
    let near = |p: Pt, c: &Contour| c.nearest(p).unwrap().dist < 0.2;
    let close = others
        .iter()
        .any(|o| ends(o).iter().any(|p| near(*p, &c)) || ends(&c).iter().any(|p| near(*p, o)));
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    cuts.dedup_by(|a, b| dist(a.1, b.1) < 1e-7);
    if c.closed && cuts.len() > 1 && dist(cuts[0].1, cuts[cuts.len() - 1].1) < 1e-7 {
        cuts.pop();
    }
    let n = cuts.len();
    let tight = (0..n).any(|k| dist(cuts[k].1, cuts[(k + 1) % n].1) < 0.2 && n > 1);
    let (i, t) = ((g.next() * c.segs.len() as f64) as usize, g.next());
    let click = on(&segs(&c)[i], t);
    let at = along(&c, click);
    if close || tight || n < 2 || cuts.iter().any(|x| dist(x.1, click) < 0.05) {
        return Ok(false);
    }
    let after = cuts.partition_point(|x| x.0 < at);
    let (from, to) = (cuts[(after + n - 1) % n], cuts[after % n]);
    let want = (to.0 - from.0).rem_euclid(total);
    let mut loops = vec![curve(c.clone())];
    loops.extend(others.into_iter().map(curve));
    let plan = match plan_trim(&loops[0], &loops, 0, click) {
        Ok(plan) => plan,
        Err(_) if n == 2 && !c.closed => return Ok(false),
        Err(e) => return Err(format!("{e:?}, not {from:?} to {to:?}")),
    };
    let red = [plan.remove[0], plan.remove[plan.remove.len() - 1]];
    let gone: f64 = plan.remove.windows(2).map(|w| dist(w[0], w[1])).sum();
    let off = dist(red[0], from.1).max(dist(red[1], to.1));
    // (the points are rounded to 0.1 µm and the chords of an arc a little short)
    if off > 1e-4 || (gone - want).abs() > 1e-3 * want + 0.01 {
        return Err(format!(
            "red from {red:?}, {gone} long, not {from:?} to {to:?}, {want}"
        ));
    }
    // what stays is an exact part: its ends are at the cuts
    for (piece, cut) in plan.pieces.iter().zip(&plan.cut) {
        let p = piece.native().unwrap().contour();
        for (q, cut) in [p.start, p.end()].into_iter().zip(cut) {
            let off = dist(q, from.1).min(dist(q, to.1));
            if *cut && off > 1e-6 {
                return Err(format!("a piece ends {off} from a cut"));
            }
        }
    }
    Ok(true)
}

fn soak(seed: u64, n: usize) -> (usize, usize) {
    let (mut g, mut bad, mut done) = (Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1), 0, 0);
    for k in 0..n {
        match trim(&mut g) {
            Ok(looked) => done += usize::from(looked),
            Err(e) => {
                bad += 1;
                if bad <= 8 {
                    println!("{k}: {e}");
                }
            }
        }
    }
    (bad, done)
}

#[test]
fn a_trim_ends_at_the_nearest_crossings_of_flat_and_small_shapes() {
    let (bad, done) = soak(1, 600);
    assert!(bad == 0 && done > 200, "{bad} wrong, {done} right");
}

/// `FLAT_SEED` and `FLAT_CASES`: more of them.
#[test]
#[ignore = "minutes: run by hand with FLAT_CASES"]
fn soak_of_trims_of_flat_and_small_shapes() {
    let of = |name: &str, or: u64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(or)
    };
    let (bad, done) = soak(of("FLAT_SEED", 2), of("FLAT_CASES", 20_000) as usize);
    println!("{bad} wrong, {done} right");
    assert_eq!(bad, 0);
}

/// Every place of the review's table: a flat arch trimmed inside a small circle on it, and that circle trimmed above the arch.
#[test]
fn a_flat_arch_and_a_small_circle_on_it_cut_each_other() {
    let sizes = [
        (2400.0, 50.0, 10.0),
        (1000.0, 10.0, 5.0),
        (1000.0, 20.0, 3.0),
        (600.0, 3.0, 5.0),
        (900.0, 30.0, 3.0),
        (600.0, 10.0, 0.5),
    ];
    for (w, rise, hole) in sizes {
        let r: f64 = (w * w / 4.0 + rise * rise) / (2.0 * rise);
        let c = [w / 2.0, 100.0 + rise - r];
        let arch = curve(Contour::new([0.0, 100.0]).arc([w, 100.0], -2.0 * rise / w));
        for k in 1..40 {
            let x = w * f64::from(k) / 40.0;
            let p = [x, c[1] + (r * r - (x - c[0]).powi(2)).sqrt()];
            let circle = curve(Contour::circle_of(p, hole).unwrap());
            for loops in [[arch.clone(), circle.clone()], [circle, arch.clone()]] {
                for (own, l) in loops.iter().enumerate() {
                    let at = if l.closed() { [p[0], p[1] + hole] } else { p };
                    let red = plan_trim(l, &loops, own, at).unwrap().remove;
                    let size = format!("{w} {rise} {hole} at {k}, closed {}", l.closed());
                    for e in [red[0], red[red.len() - 1]] {
                        assert!((dist(e, p) - hole).abs() < 1e-6, "{size}: {e:?}");
                        assert!((dist(e, c) - r).abs() < 1e-6, "{size}: {e:?}");
                    }
                    assert!(red.iter().all(|q| dist(*q, p) < hole + 1e-6), "{size}");
                }
            }
        }
    }
}
