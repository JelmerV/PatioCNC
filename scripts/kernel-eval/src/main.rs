//! Kernel evaluation of native curves CV4a: the existing kernel (`clip` on i_overlay, at the native kernel share, fed a
//! contour lowered at the motion share as CAM feeds it) against one candidate, cavalier_contours (exact lines and arcs,
//! cubics lowered to lines at the same share), on curved offsets, booleans and degenerate cases. Errors are measured by the
//! repository's independent reference (`src/toolpath/geom/tests/reference.rs`, the same code its kernel test uses).
//!
//! Prints one Markdown table per measure. Timings are medians of repeated runs on this host; memory is the peak of bytes
//! allocated during one run.
#[path = "../../../src/toolpath/geom/tests/reference.rs"]
#[allow(dead_code)]
mod reference;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use cavalier_contours::polyline::{BooleanOp, PlineSource, PlineSourceMut, Polyline};
use patiocnc_core::clip::{self, BoolKind, Path};
use patiocnc_core::curve::{Contour, LowerLimits, Seg, QUANT_ERR_MM};
use reference::{self as r, Errors, Prim, Region, P};

/// Counts the bytes allocated, and their peak since the last reset.
struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

/// Median time (µs) of `runs` calls and the peak extra memory (KiB) of one.
fn cost<T>(runs: usize, f: impl Fn() -> T) -> (f64, f64) {
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    drop(f());
    let mem = (PEAK.load(Relaxed) - base) as f64 / 1024.0;
    let mut t: Vec<f64> = (0..runs)
        .map(|_| {
            let s = Instant::now();
            let v = f();
            let e = s.elapsed().as_secs_f64() * 1e6;
            drop(v);
            e
        })
        .collect();
    t.sort_by(f64::total_cmp);
    (t[t.len() / 2], mem)
}

const SHARE: f64 = 0.005;
const STEP: f64 = 0.02;
const S: f64 = 1000.0;
const RUNS: usize = 51;

fn prims(c: &Contour) -> Vec<Prim> {
    let mut out = Vec::new();
    for (i, s) in c.segs.iter().enumerate() {
        let from = c.seg_from(i);
        match *s {
            Seg::Line { to } => out.push(Prim::Seg(from, to)),
            Seg::Arc { to, bulge } => out.push(Prim::bulge(from, to, bulge)),
            Seg::Cubic { c1, c2, to } => out.extend(r::cubic(from, c1, c2, to, 8192)),
        }
    }
    out
}

fn lowered(c: &Contour) -> Vec<Path> {
    let (pts, _) = c
        .lower(SHARE, LowerLimits::default(), &|| false)
        .and_then(|l| l.to_kernel())
        .expect("lowers");
    clip::simplify_even_odd(&[pts.chunks_exact(2).map(|q| [q[0], q[1]]).collect()])
}

fn rings(paths: &[Path]) -> Vec<Vec<Prim>> {
    let mm = |q: [i64; 2]| -> P { [q[0] as f64 / S, q[1] as f64 / S] };
    paths
        .iter()
        .map(|p| {
            (0..p.len())
                .map(|i| Prim::Seg(mm(p[i]), mm(p[(i + 1) % p.len()])))
                .collect()
        })
        .collect()
}

/// The existing kernel at the native share (`toolpath::geom::Kernel::of(Some(0.005))`) or the legacy one.
fn kernel_offset(region: &[Path], d: f64, native: bool) -> Vec<Path> {
    let (join, thin) = if native {
        let h = S * (SHARE - QUANT_ERR_MM) / 2.0;
        (h, h)
    } else {
        (S * 0.01, S * 0.02)
    };
    clip::thin(&clip::offset(region, d * S, join), thin)
}

/// The candidate's input: lines and arcs as they are, a cubic as lines within the share.
fn pline(c: &Contour) -> Polyline<f64> {
    let mut p = Polyline::new_closed();
    for (i, s) in c.segs.iter().enumerate() {
        let from = c.seg_from(i);
        match *s {
            Seg::Line { .. } => p.add(from[0], from[1], 0.0),
            Seg::Arc { bulge, .. } => p.add(from[0], from[1], bulge),
            Seg::Cubic { c1, c2, to } => {
                let l = Contour::new(from)
                    .cubic(c1, c2, to)
                    .lower(SHARE, LowerLimits::default(), &|| false)
                    .expect("lowers");
                for q in &l.pts[..l.pts.len() - 1] {
                    p.add(q[0], q[1], 0.0);
                }
            }
        }
    }
    p
}

fn pline_rings(ps: &[Polyline<f64>]) -> Vec<Vec<Prim>> {
    ps.iter()
        .map(|p| {
            let n = p.vertex_count();
            (0..n)
                .map(|i| {
                    let (v, w) = (p.at(i), p.at((i + 1) % n));
                    Prim::bulge([v.x, v.y], [w.x, w.y], v.bulge)
                })
                .collect()
        })
        .collect()
}

fn vertices(rs: &[Vec<Prim>]) -> usize {
    rs.iter().map(Vec::len).sum()
}

fn circle(c: P, r: f64) -> Contour {
    Contour::circle_of(c, r).expect("a circle")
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
fn half_disc() -> Contour {
    Contour::new([-20.0, 0.0])
        .line([20.0, 0.0])
        .arc([-20.0, 0.0], 1.0)
        .close()
        .expect("a half disc")
}
fn oval() -> Contour {
    let (a, b, k) = (20.0, 12.5, 0.552_284_75);
    Contour::new([a, 0.0])
        .cubic([a, k * b], [k * a, b], [0.0, b])
        .cubic([-k * a, b], [-a, k * b], [-a, 0.0])
        .cubic([-a, -k * b], [-k * a, -b], [0.0, -b])
        .cubic([k * a, -b], [a, -k * b], [a, 0.0])
        .close()
        .expect("an oval")
}
fn s_curve() -> Contour {
    Contour::new([10.0, 40.0])
        .cubic([40.0, 100.0], [60.0, -20.0], [90.0, 40.0])
        .line([90.0, 80.0])
        .line([10.0, 80.0])
        .line([10.0, 40.0])
        .close()
        .expect("an S curve")
}
fn dumbbell(neck: f64) -> Contour {
    let h = neck / 2.0;
    let x = (100.0 - h * h).sqrt();
    let bulge = ((2.0 * std::f64::consts::PI - 2.0 * (h / 10.0).asin()) / 4.0).tan();
    Contour::new([x, -h])
        .line([30.0 - x, -h])
        .arc([30.0 - x, h], bulge)
        .line([x, h])
        .arc([x, -h], bulge)
        .close()
        .expect("a dumbbell")
}
fn tiny_arcs() -> Contour {
    let (w, h, f) = (40.0, 20.0, 0.002);
    let q = (std::f64::consts::PI / 8.0).tan();
    Contour::new([f, 0.0])
        .line([w - f, 0.0])
        .arc([w, f], q)
        .line([w, h - f])
        .arc([w - f, h], q)
        .line([f, h])
        .arc([0.0, h - f], q)
        .line([0.0, f])
        .arc([f, 0.0], q)
        .close()
        .expect("tiny arcs")
}
fn hourglass() -> Contour {
    Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([5.0, 5.0])
        .line([10.0, 10.0])
        .line([0.0, 10.0])
        .line([5.0, 5.0])
        .line([0.0, 0.0])
        .close()
        .expect("an hourglass")
}

fn exact_area(name: &str, d: f64) -> Option<f64> {
    use std::f64::consts::PI;
    let steiner = |a: f64, p: f64| a + p * d + PI * d * d;
    Some(match name {
        "circle r25" => PI * (25.0 + d).powi(2),
        "slot 60×20" => steiner(800.0 + PI * 100.0, 80.0 + 20.0 * PI),
        "half disc r20" if d > 0.0 => steiner(PI * 200.0, 20.0 * PI + 40.0),
        "half disc r20" => {
            let (q, e) = (20.0 + d, -d);
            q * q * (e / q).acos() - e * (q * q - e * e).sqrt()
        }
        "oval of 4 cubics" => {
            let c = Region::new(vec![prims(&oval())]);
            let ring = &c.rings()[0];
            steiner(r::ring_area(ring), ring.iter().map(Prim::length).sum())
        }
        _ => return None,
    })
}

struct Row {
    case: String,
    kernel: &'static str,
    e: Errors,
    /// The kernel's own error: against the exact offset or boolean of the input it was given.
    own: f64,
    area_err: Option<f64>,
    verts: usize,
    us: f64,
    kib: f64,
}

fn fmt_row(r: &Row) -> String {
    let area = r.area_err.map_or("–".to_string(), |a| format!("{a:+.4}"));
    format!(
        "| {} | {} | {:.6} | {:.6} | {:.6} | {:.6} | {} | {} / {} | {} | {:.1} | {:.0} |",
        r.case,
        r.kernel,
        r.e.over,
        r.e.under,
        r.e.hausdorff,
        r.own,
        area,
        r.e.rings,
        r.e.holes,
        r.verts,
        r.us,
        r.kib
    )
}

fn offsets(rows: &mut Vec<Row>) {
    let cases: Vec<(&str, Contour)> = vec![
        ("circle r25", circle([0.0, 0.0], 25.0)),
        ("slot 60×20", slot()),
        ("half disc r20", half_disc()),
        ("oval of 4 cubics", oval()),
        ("S cubic (CV0 SVG)", s_curve()),
        ("arcs of r 0.002", tiny_arcs()),
    ];
    for (name, c) in &cases {
        let curve = Region::new(vec![prims(c)]);
        let region = lowered(c);
        let poly = Region::new(rings(&region));
        let pl = pline(c);
        let cand = Region::new(pline_rings(std::slice::from_ref(&pl)));
        for d in [3.0, -3.0] {
            let target = curve.offset_samples(d, STEP);
            let own_target = poly.offset_samples(d, STEP);
            let cand_target = cand.offset_samples(d, STEP);
            let f = |q: P| curve.sdist(q) - d;
            let case = format!("{name}, {}", if d > 0.0 { "out 3" } else { "in 3" });
            let area = |e: &Errors| exact_area(name, d).map(|a| e.area - a);
            for (kernel, native) in [
                ("i_overlay, native share", true),
                ("i_overlay, legacy", false),
            ] {
                let out = rings(&kernel_offset(&region, d, native));
                let e = r::measure(&out, &f, &target, STEP);
                let own = r::measure(&out, &|q| poly.sdist(q) - d, &own_target, STEP).hausdorff;
                let (us, kib) = cost(RUNS, || kernel_offset(&region, d, native));
                rows.push(Row {
                    case: case.clone(),
                    kernel,
                    own,
                    area_err: area(&e),
                    verts: vertices(&out),
                    e,
                    us,
                    kib,
                });
            }
            let out = pline_rings(&pl.parallel_offset(-d));
            let e = r::measure(&out, &f, &target, STEP);
            let own = r::measure(&out, &|q| cand.sdist(q) - d, &cand_target, STEP).hausdorff;
            let (us, kib) = cost(RUNS, || pl.parallel_offset(-d));
            rows.push(Row {
                case: case.clone(),
                kernel: "cavalier_contours",
                own,
                area_err: area(&e),
                verts: vertices(&out),
                e,
                us,
                kib,
            });
        }
    }
}

fn booleans(rows: &mut Vec<Row>) {
    use std::f64::consts::PI;
    let (ca, cb) = (circle([0.0, 0.0], 10.0), circle([12.0, 0.0], 10.0));
    let (a, b) = (lowered(&ca), lowered(&cb));
    let (xa, xb) = (Region::new(vec![prims(&ca)]), Region::new(vec![prims(&cb)]));
    let (pa, pb) = (pline(&ca), pline(&cb));
    let (ra, rb) = (Region::new(rings(&a)), Region::new(rings(&b)));
    let lens = 2.0 * 100.0 * (0.6f64).acos() - 6.0 * (400.0f64 - 144.0).sqrt();
    let comb = |k: BoolKind, s: f64, t: f64| match k {
        BoolKind::Union => s.min(t),
        BoolKind::Intersect => s.max(t),
        _ => s.max(-t),
    };
    for (kind, op, name, area) in [
        (
            BoolKind::Union,
            BooleanOp::Or,
            "two circles r10, union",
            200.0 * PI - lens,
        ),
        (
            BoolKind::Intersect,
            BooleanOp::And,
            "two circles r10, intersection",
            lens,
        ),
        (
            BoolKind::Difference,
            BooleanOp::Not,
            "two circles r10, difference",
            100.0 * PI - lens,
        ),
    ] {
        let f = |q: P| comb(kind, xa.sdist(q), xb.sdist(q));
        let on: Vec<P> = xa
            .rings()
            .iter()
            .chain(xb.rings())
            .flatten()
            .flat_map(|p| p.samples(STEP))
            .filter(|&q| f(q).abs() <= 1e-6)
            .collect();
        let out = rings(&clip::boolean(kind, &a, &b));
        let e = r::measure(&out, &f, &on, STEP);
        let g = |q: P| comb(kind, ra.sdist(q), rb.sdist(q));
        let own_on: Vec<P> = ra
            .rings()
            .iter()
            .chain(rb.rings())
            .flatten()
            .flat_map(|p| p.samples(STEP))
            .filter(|&q| g(q).abs() <= 1e-6)
            .collect();
        let own = r::measure(&out, &g, &own_on, STEP).hausdorff;
        let (us, kib) = cost(RUNS, || clip::boolean(kind, &a, &b));
        rows.push(Row {
            case: name.into(),
            kernel: "i_overlay",
            own,
            area_err: Some(e.area - area),
            verts: vertices(&out),
            e,
            us,
            kib,
        });
        let res = pa.boolean(&pb, op);
        // the candidate returns its polylines in either direction: outer rings counter-clockwise, holes (its
        // negative polylines) clockwise, as `clip` gives them
        let turn = |ps: &[cavalier_contours::polyline::BooleanResultPline<Polyline<f64>>],
                    ccw: bool| {
            ps.iter()
                .map(|p| {
                    let mut q = p.pline.clone();
                    if (q.area() > 0.0) != ccw {
                        q.invert_direction_mut();
                    }
                    q
                })
                .collect::<Vec<_>>()
        };
        let mut out = pline_rings(&turn(&res.pos_plines, true));
        out.extend(pline_rings(&turn(&res.neg_plines, false)));
        let e = r::measure(&out, &f, &on, STEP);
        let (us, kib) = cost(RUNS, || pa.boolean(&pb, op));
        rows.push(Row {
            case: name.into(),
            kernel: "cavalier_contours",
            own: e.hausdorff,
            area_err: Some(e.area - area),
            verts: vertices(&out),
            e,
            us,
            kib,
        });
    }
}

/// Topology on degenerate input: rings (and holes) from each kernel.
fn degenerate() -> Vec<String> {
    let mut lines = Vec::new();
    let count = |paths: &[Path]| {
        let holes = paths.iter().filter(|p| clip::area(p) < 0.0).count();
        format!("{} / {}", paths.len(), holes)
    };
    let pcount = |ps: &[Polyline<f64>]| {
        let holes = ps.iter().filter(|p| p.area() < 0.0).count();
        format!("{} / {}", ps.len(), holes)
    };
    let mut row = |case: &str, exact: &str, ours: String, cand: String| {
        lines.push(format!("| {case} | {exact} | {ours} | {cand} |"));
    };
    for (neck, d, exact) in [
        (6.0, -2.9, "1 / 0"),
        (6.0, -3.0, "2 / 0 (touching)"),
        (6.0, -3.1, "2 / 0"),
    ] {
        let c = dumbbell(neck);
        row(
            &format!("dumbbell, neck {neck} mm, in {}", -d),
            exact,
            count(&kernel_offset(&lowered(&c), d, true)),
            pcount(&pline(&c).parallel_offset(-d)),
        );
    }
    let (a, pa) = (
        lowered(&circle([0.0, 0.0], 10.0)),
        pline(&circle([0.0, 0.0], 10.0)),
    );
    row(
        "circle ∪ the same circle",
        "1 / 0",
        count(&clip::boolean(BoolKind::Union, &a, &a)),
        {
            let r = pa.boolean(&pa, BooleanOp::Or);
            format!("{} / {}", r.pos_plines.len(), r.neg_plines.len())
        },
    );
    let rect = |x0: f64| {
        Contour::new([x0, 0.0])
            .line([x0 + 10.0, 0.0])
            .line([x0 + 10.0, 5.0])
            .line([x0, 5.0])
            .line([x0, 0.0])
            .close()
            .expect("a rectangle")
    };
    row(
        "rectangles sharing an edge, union",
        "1 / 0",
        count(&clip::boolean(
            BoolKind::Union,
            &lowered(&rect(0.0)),
            &lowered(&rect(10.0)),
        )),
        {
            let r = pline(&rect(0.0)).boolean(&pline(&rect(10.0)), BooleanOp::Or);
            format!("{} / {}", r.pos_plines.len(), r.neg_plines.len())
        },
    );
    let (t0, t1) = (circle([0.0, 0.0], 10.0), circle([20.0, 0.0], 10.0));
    row(
        "tangent circles, union",
        "1 / 0 (touching at a point)",
        count(&clip::boolean(
            BoolKind::Union,
            &lowered(&t0),
            &lowered(&t1),
        )),
        {
            let r = pline(&t0).boolean(&pline(&t1), BooleanOp::Or);
            format!("{} / {}", r.pos_plines.len(), r.neg_plines.len())
        },
    );
    let h = hourglass();
    for (d, exact) in [(1.0, "1 / 0"), (-1.0, "2 / 0")] {
        row(
            &format!(
                "hourglass touching itself, {} 1",
                if d > 0.0 { "out" } else { "in" }
            ),
            exact,
            count(&kernel_offset(&lowered(&h), d, true)),
            pcount(&pline(&h).parallel_offset(-d)),
        );
    }
    let t = tiny_arcs();
    row(
        "arcs of r 0.002, in 3",
        "1 / 0",
        count(&kernel_offset(&lowered(&t), -3.0, true)),
        pcount(&pline(&t).parallel_offset(3.0)),
    );
    lines
}

/// A larger job for timing: 100 native shapes (a slot and an oval each), offset out and in.
fn bulk() -> Vec<String> {
    let mut cs = Vec::new();
    for i in 0..10 {
        for j in 0..10 {
            let m = patiocnc_core::curve::Affine {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                e: 120.0 * i as f64,
                f: 80.0 * j as f64,
            };
            let mv = |c: Contour| c.transformed(&m, 1e-6).expect("moves").0.contour;
            cs.push(mv(slot()));
            cs.push(mv(oval()));
        }
    }
    let regions: Vec<Vec<Path>> = cs.iter().map(lowered).collect();
    let plines: Vec<Polyline<f64>> = cs.iter().map(pline).collect();
    let all: Vec<Path> = regions.iter().flatten().cloned().collect();
    let mut out = Vec::new();
    for d in [3.0, -3.0] {
        let (us, kib) = cost(11, || kernel_offset(&all, d, true));
        out.push(format!(
            "| 200 shapes, {} 3 | i_overlay, native share | {:.0} | {:.0} |",
            if d > 0.0 { "out" } else { "in" },
            us,
            kib
        ));
        let (us, kib) = cost(11, || {
            plines
                .iter()
                .map(|p| p.parallel_offset(-d))
                .collect::<Vec<_>>()
        });
        out.push(format!(
            "| 200 shapes, {} 3 | cavalier_contours | {:.0} | {:.0} |",
            if d > 0.0 { "out" } else { "in" },
            us,
            kib
        ));
    }
    out
}

fn main() {
    let mut rows = Vec::new();
    offsets(&mut rows);
    booleans(&mut rows);
    println!("| Case | Kernel | Over (mm) | Under (mm) | Hausdorff (mm) | Own (mm) | Area error (mm²) | Rings / holes | Vertices | Median µs | Peak KiB |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for r in &rows {
        println!("{}", fmt_row(r));
    }
    println!();
    println!("| Degenerate case | Exact rings / holes | i_overlay | cavalier_contours |");
    println!("|---|---|---|---|");
    for l in degenerate() {
        println!("{l}");
    }
    println!();
    println!("| Bulk | Kernel | Median µs | Peak KiB |");
    println!("|---|---|---|---|");
    for l in bulk() {
        println!("{l}");
    }
}
