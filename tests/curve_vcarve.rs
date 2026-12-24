//! CV3d baseline (owed by CV0): how close a V-carve of curved strokes comes to the drawing, read from the final G-code.
//!
//! The reader is independent of the generator: it parses the final GRBL text (G0/G1/G2/G3, I/J, G20 scaled to mm), samples
//! every cutting move with its height, and takes the V-bit's cone at each sample: at the stock top (Z0) it cuts a disc of radius
//! `depth * tan(half angle)` (plus half the tip, at most half the diameter). The stroke's wall at the top surface is the edge of
//! the union of those discs. Gouge is how far a disc reaches past the drawing; excess is how far a wall point of the drawing is
//! from the nearest disc. Both in mm, sampled (lines 64 times, arcs every 0.02 mm, the wall every 0.02 mm).
//!
//! The fixtures are an SVG leaf of two cubics, imported as today (points) and with its curves kept, and a ring between two
//! circles: as today's SVG import makes it (two legacy circles) and as two native contours of half arcs. Each is V-carved and
//! cut as an inlay pocket (its sloped wall meets the drawing at the stock top as a V-carve's does; a flat end mill, where the
//! inlay uses one, is read as a disc of its radius).
//!
//! The rows are printed (`--nocapture`) for the CV3d record. Every row is within the default job accuracy (0.02 mm), and the
//! native V-carve rows meet the thresholds the maintainer approved on 19 December 2026 (25 % below today's import).
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{generate, ids, machines, post, shapes, Units};
use std::f64::consts::TAU;

pub(crate) type Pt = [f64; 2];

/// The V-bit: 90 degrees, sharp, 12 mm across (cuts up to 6 mm deep).
const ANGLE: f64 = 90.0;

/// A V-bit of the library: its angle (degrees) and its tip sphere's radius (mm, 0 for a sharp bit).
#[derive(Clone, Copy)]
pub(crate) struct Bit {
    pub(crate) angle: f64,
    pub(crate) tip: f64,
}

/// The oracle's 90° sharp V-bit.
pub(crate) const SHARP: Bit = Bit {
    angle: ANGLE,
    tip: 0.0,
};
pub(crate) const DIA: f64 = 12.0;

/// One sample of the tool tip: where, and the radius of the disc its cone cuts at the stock top.
#[derive(Clone, Copy)]
pub(crate) struct Disc {
    pub(crate) p: Pt,
    pub(crate) r: f64,
}

fn cone_r(z: f64, bit: Bit) -> f64 {
    let (d, a) = ((-z).max(0.0), bit.angle.to_radians() / 2.0);
    // a tip sphere of radius `tip` meets the cone where its surface turns to the cone's slope
    let (rho_t, z_t) = (bit.tip * a.cos(), bit.tip * (1.0 - a.sin()));
    let r = if d <= z_t {
        (2.0 * bit.tip * d - d * d).max(0.0).sqrt()
    } else {
        rho_t + (d - z_t) * a.tan()
    };
    r.min(DIA / 2.0)
}

/// The V-bit's name, which the program's tool comments carry: any other tool is the flat end mill.
pub(crate) const VBIT: &str = "V-bit 90";

/// Every cutting move below the stock top, sampled with its height. After a tool comment naming another tool than the V-bit,
/// a cut is read as the flat end mill's: a disc of `flat_r`.
fn decode(gcode: &str, flat_r: f64, bit: Bit) -> Vec<Disc> {
    decode_sampled(gcode, flat_r, bit, None)
}

/// [`decode`] with lines sampled at most `step` mm apart (at least 64 times), for long straight walls.
pub(crate) fn decode_sampled(gcode: &str, flat_r: f64, bit: Bit, step: Option<f64>) -> Vec<Disc> {
    let mut scale = 1.0;
    let (mut p, mut z) = ([0.0_f64; 2], 0.0_f64);
    let mut flat = false;
    let mut out = Vec::new();
    for l in gcode.lines() {
        if let Some(t) = l.split("(Tool:").nth(1) {
            flat = !t.contains(VBIT);
        }
        let radius = |z: f64| if flat { flat_r } else { cone_r(z, bit) };
        let l = l
            .split('(')
            .next()
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("");
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.contains(&"G20") {
            scale = 25.4;
        }
        if w.contains(&"G21") {
            scale = 1.0;
        }
        let get = |c: char| {
            w.iter()
                .find(|x| x.starts_with(c) && x.len() > 1)
                .and_then(|x| x[1..].parse::<f64>().ok())
                .map(|v| v * scale)
        };
        let Some(cmd) = w.iter().find(|x| {
            matches!(
                **x,
                "G0" | "G1" | "G2" | "G3" | "G00" | "G01" | "G02" | "G03"
            )
        }) else {
            continue;
        };
        let cmd = cmd.trim_start_matches("G0").trim_start_matches('G');
        let cmd = if cmd.is_empty() { "0" } else { cmd };
        let q = [get('X').unwrap_or(p[0]), get('Y').unwrap_or(p[1])];
        let zn = get('Z').unwrap_or(z);
        let cuts = z < 0.0 || zn < 0.0;
        match cmd {
            "1" if cuts => {
                let n = step.map_or(64, |s| {
                    ((q[0] - p[0]).hypot(q[1] - p[1]) / s).ceil().max(64.0) as usize
                });
                for k in 0..=n {
                    let f = k as f64 / n as f64;
                    out.push(Disc {
                        p: [p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f],
                        r: radius(z + (zn - z) * f),
                    });
                }
            }
            "2" | "3" if cuts => {
                let c = [
                    p[0] + get('I').unwrap_or(0.0),
                    p[1] + get('J').unwrap_or(0.0),
                ];
                let r = (p[0] - c[0]).hypot(p[1] - c[1]);
                let a0 = (p[1] - c[1]).atan2(p[0] - c[0]);
                let mut da = (q[1] - c[1]).atan2(q[0] - c[0]) - a0;
                if cmd == "3" {
                    while da <= 0.0 {
                        da += TAU;
                    }
                } else {
                    while da >= 0.0 {
                        da -= TAU;
                    }
                }
                let n = ((r * da.abs() / 0.02).ceil() as usize).max(32);
                for k in 0..=n {
                    let f = k as f64 / n as f64;
                    let a = a0 + da * f;
                    out.push(Disc {
                        p: [c[0] + r * a.cos(), c[1] + r * a.sin()],
                        r: radius(z + (zn - z) * f),
                    });
                }
            }
            _ => {}
        }
        p = q;
        z = zn;
    }
    out
}

/// The drawing: its signed distance (negative inside the stroke) and its wall points.
struct Reference {
    signed: Box<dyn Fn(Pt) -> f64>,
    wall: Vec<Pt>,
}

fn bez(p: &[Pt; 4], t: f64) -> Pt {
    let u = 1.0 - t;
    let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        a * p[0][0] + b * p[1][0] + c * p[2][0] + e * p[3][0],
        a * p[0][1] + b * p[1][1] + c * p[2][1] + e * p[3][1],
    ]
}

/// The leaf: from (20, 50) to (80, 50) along a cubic 3 mm below the middle and back along one 3 mm above it (y up).
fn leaf() -> (&'static str, Reference) {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
        <path d="M 20 50 C 40 46 60 46 80 50 C 60 54 40 54 20 50 Z"/></svg>"#;
    let flip = |p: Pt| [p[0], 100.0 - p[1]];
    let lo = [[20.0, 50.0], [40.0, 46.0], [60.0, 46.0], [80.0, 50.0]].map(flip);
    let hi = [[80.0, 50.0], [60.0, 54.0], [40.0, 54.0], [20.0, 50.0]].map(flip);
    // a dense boundary: 0.0015 mm apart, so the nearest sample is within 1e-9 mm of the nearest curve point
    let n = 40_000;
    let mut ring: Vec<Pt> = (0..n).map(|i| bez(&lo, i as f64 / n as f64)).collect();
    ring.extend((0..n).map(|i| bez(&hi, i as f64 / n as f64)));
    // the wall away from the two sharp tips, which no cone reaches exactly
    let wall: Vec<Pt> = ring
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            let t = (*i % n) as f64 / n as f64;
            (0.1..=0.9).contains(&t) && i % 13 == 0
        })
        .map(|(_, p)| *p)
        .collect();
    let grid = Grid::new(ring.clone(), 0.5);
    let poly = ring;
    let signed = move |q: Pt| {
        let d = grid.nearest(q);
        if inside(&poly, q) {
            -d
        } else {
            d
        }
    };
    (
        svg,
        Reference {
            signed: Box::new(signed),
            wall,
        },
    )
}

/// The ring: between circles of radius 12 and 9 about (50, 50), each drawn as two arcs.
fn ring() -> (&'static str, Reference) {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
        <path d="M 62 50 A 12 12 0 0 1 38 50 A 12 12 0 0 1 62 50 Z M 59 50 A 9 9 0 0 0 41 50 A 9 9 0 0 0 59 50 Z"/></svg>"#;
    let signed = |q: Pt| ((q[0] - 50.0).hypot(q[1] - 50.0) - 10.5).abs() - 1.5;
    let mut wall = Vec::new();
    for r in [12.0, 9.0] {
        let n = (TAU * r / 0.02) as usize;
        wall.extend((0..n).map(|i| {
            let a = TAU * i as f64 / n as f64;
            [50.0 + r * a.cos(), 50.0 + r * a.sin()]
        }));
    }
    (
        svg,
        Reference {
            signed: Box::new(signed),
            wall,
        },
    )
}

fn inside(poly: &[Pt], q: Pt) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > q[1]) != (b[1] > q[1])
            && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
        j = i;
    }
    c
}

/// Points bucketed by cell, for nearest-point searches.
pub(crate) struct Grid<T> {
    cell: f64,
    map: std::collections::HashMap<(i64, i64), Vec<T>>,
}

pub(crate) trait At {
    fn at(&self) -> Pt;
}
impl At for Pt {
    fn at(&self) -> Pt {
        *self
    }
}
impl At for Disc {
    fn at(&self) -> Pt {
        self.p
    }
}

impl<T: At + Copy> Grid<T> {
    pub(crate) fn new(items: Vec<T>, cell: f64) -> Self {
        let mut map: std::collections::HashMap<(i64, i64), Vec<T>> = Default::default();
        for it in items {
            let p = it.at();
            map.entry(((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64))
                .or_default()
                .push(it);
        }
        Grid { cell, map }
    }
    /// The items within `reach` cells' rings of `q`'s cell, nearest ring first, stopping once `done` is satisfied.
    pub(crate) fn around(&self, q: Pt, max_ring: i64, mut visit: impl FnMut(&T)) {
        let (cx, cy) = (
            (q[0] / self.cell).floor() as i64,
            (q[1] / self.cell).floor() as i64,
        );
        for dx in -max_ring..=max_ring {
            for dy in -max_ring..=max_ring {
                for it in self.map.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    visit(it);
                }
            }
        }
    }
}

impl Grid<Pt> {
    pub(crate) fn nearest(&self, q: Pt) -> f64 {
        // widen until something is found, then one ring more (a nearer point may sit in the next ring)
        for ring in 1..64 {
            let mut best = f64::INFINITY;
            self.around(q, ring, |p| {
                best = best.min((p[0] - q[0]).hypot(p[1] - q[1]))
            });
            if best <= (ring - 1) as f64 * self.cell {
                return best;
            }
        }
        f64::INFINITY
    }
}

struct Row {
    gouge: f64,
    excess: f64,
    lines: usize,
}

/// A V-carve (6 mm deep, no flat) or an inlay pocket (1 mm deep, the library's flat end mill clearing) of `loops`, and the
/// flat end mill's radius.
fn project(
    loops: Vec<patiocnc_core::model::LoopData>,
    arcs: bool,
    kind: OpKind,
    flat_depth: Option<f64>,
    bit: Bit,
) -> (ProjectData, f64) {
    let mut d: ProjectData = shapes::blank_project().data;
    d.stock.zm = "top".into(); // the depths below are read from the program as Z
    d.loops = loops;
    ids::normalize(&mut d);
    let flat = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .expect("a flat tool")
        .clone();
    let mut vbit = flat.clone();
    vbit.id = "vbit-90".into();
    vbit.name = VBIT.into();
    vbit.shape = "vbit".into();
    vbit.angle = bit.angle;
    vbit.dia = DIA;
    vbit.tip = bit.tip;
    vbit.pd = 10.0;
    d.tools.push(vbit);
    let sel: patiocnc_core::selection::Selection = d.loops.iter().map(|l| l.id).collect();
    shapes::add_operation(&mut d, &sel, OpKind::VCarve);
    d.ops[0].p.kind = kind;
    d.ops[0].p.tool = "vbit-90".into();
    d.ops[0].p.depth = 6.0;
    d.ops[0].p.flat = flat_depth;
    if flat_depth.is_some() {
        d.ops[0].p.tool2 = Some(flat.id.clone());
    }
    if kind == OpKind::Inlay {
        d.ops[0].p.depth = 1.0;
        d.ops[0].p.tool2 = Some(flat.id.clone());
    }
    machines::set_prop(
        d.machine.get_or_insert_with(Default::default),
        "arcs",
        post::PropValue::Bool(arcs),
    );
    (d, flat.dia / 2.0)
}

fn run(
    loops: Vec<patiocnc_core::model::LoopData>,
    r: &Reference,
    units: Units,
    arcs: bool,
    kind: OpKind,
    flat_depth: Option<f64>,
    bit: Bit,
) -> Row {
    let (d, flat_r) = project(loops, arcs, kind, flat_depth, bit);
    let g = generate(&d, units).expect("generate").gcode();
    assert_eq!(
        g,
        generate(&d, units).expect("generate").gcode(),
        "not deterministic"
    );
    let discs = decode(&g, flat_r, bit);
    assert!(!discs.is_empty(), "no cutting moves");
    let gouge = discs
        .iter()
        .map(|s| s.r + (r.signed)(s.p))
        .fold(f64::MIN, f64::max);
    let grid = Grid::new(discs, 0.5);
    let reach = (DIA / 2.0 / 0.5).ceil() as i64 + 1;
    let excess = r
        .wall
        .iter()
        .map(|&b| {
            let mut best = f64::INFINITY;
            grid.around(b, reach, |s| {
                best = best.min((s.p[0] - b[0]).hypot(s.p[1] - b[1]) - s.r)
            });
            best
        })
        .fold(f64::MIN, f64::max);
    Row {
        gouge,
        excess,
        lines: g.lines().count(),
    }
}

/// The fixture's loops as today's import makes them (points) and with their curves kept.
fn report(
    name: &str,
    kind: OpKind,
    variants: [Vec<patiocnc_core::model::LoopData>; 2],
    r: &Reference,
    // the approved most excess of the native rows, mm and inch (V-carve only)
    native_max: Option<[f64; 2]>,
) {
    for (keep, loops) in variants.into_iter().enumerate() {
        assert!(
            loops.iter().all(|l| l.is_native() == (keep == 1)),
            "{name}: native {keep}"
        );
        for units in [Units::Metric, Units::Imperial] {
            for arcs in [false, true] {
                let row = run(loops.clone(), r, units, arcs, kind, None, SHARP);
                println!(
                    "| {name}{} | {} | {} | {:.6} | {:.6} | {} |",
                    if keep == 1 { " (native)" } else { "" },
                    if units == Units::Metric { "mm" } else { "inch" },
                    if arcs { "on" } else { "off" },
                    row.gouge,
                    row.excess,
                    row.lines,
                );
                // every row within the default job accuracy
                assert!(row.gouge <= 0.02, "{name}: gouge {:.6} mm", row.gouge);
                assert!(row.excess <= 0.02, "{name}: excess {:.6} mm", row.excess);
                if let (1, Some(max)) = (keep, native_max) {
                    let max = max[usize::from(units == Units::Imperial)];
                    assert!(
                        row.excess <= max,
                        "{name} (native): excess {:.6} mm, over {max}",
                        row.excess
                    );
                }
            }
        }
    }
}

fn svg_loops(svg: &str, keep: bool) -> Vec<patiocnc_core::model::LoopData> {
    patiocnc_core::svg::import_with(svg.as_bytes(), keep)
        .expect("import")
        .loops
}

/// A circle as a native contour of two half arcs (SVG import makes a whole circle a legacy circle until CV2d).
fn native_circle(c: Pt, r: f64, ccw: bool) -> patiocnc_core::model::LoopData {
    let b = if ccw { 1.0 } else { -1.0 };
    let k = patiocnc_core::curve::Contour::new([c[0] + r, c[1]])
        .arc([c[0] - r, c[1]], b)
        .arc([c[0] + r, c[1]], b)
        .close()
        .expect("a circle");
    let mut l =
        shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None).expect("a shape");
    l.set_native(k, None).expect("native");
    l
}

fn ring_native() -> Vec<patiocnc_core::model::LoopData> {
    vec![
        native_circle([50.0, 50.0], 12.0, true),
        native_circle([50.0, 50.0], 9.0, false),
    ]
}

#[test]
fn vcarve_leaf_of_cubics() {
    let (svg, r) = leaf();
    report(
        "V-carve leaf",
        OpKind::VCarve,
        [svg_loops(svg, false), svg_loops(svg, true)],
        &r,
        Some([0.0114, 0.0127]),
    );
}

#[test]
fn vcarve_ring_of_arcs() {
    let (svg, r) = ring();
    report(
        "V-carve ring",
        OpKind::VCarve,
        [svg_loops(svg, false), ring_native()],
        &r,
        Some([0.0069, 0.0095]),
    );
}

#[test]
fn inlay_pockets_of_the_leaf_and_the_ring() {
    let (svg, r) = leaf();
    report(
        "Inlay leaf",
        OpKind::Inlay,
        [svg_loops(svg, false), svg_loops(svg, true)],
        &r,
        None,
    );
    let (svg, r) = ring();
    report(
        "Inlay ring",
        OpKind::Inlay,
        [svg_loops(svg, false), ring_native()],
        &r,
        None,
    );
}

/// The case that cannot be proven is refused, never cut: at the finest job accuracy the post's share (0.00125 mm) is less than
/// an inch post rounds X and Y by, so a native V-carve or inlay is not exported in inch; in mm it is.
#[test]
fn a_native_cut_the_post_cannot_round_within_its_share_is_refused() {
    for kind in [OpKind::VCarve, OpKind::Inlay] {
        let (mut d, _) = project(ring_native(), false, kind, None, SHARP);
        d.job.acc = Some(0.005);
        assert!(generate(&d, Units::Metric).is_ok(), "{kind:?} in mm");
        let refused = generate(&d, Units::Imperial).err().map(|e| e.to_string());
        assert!(
            refused
                .as_deref()
                .is_some_and(|e| e.contains("rounds X and Y")),
            "{kind:?} in inch: {refused:?}"
        );
    }
}

/// A V-carve of the ring with a 1 mm flat depth leaves its wall within the default job accuracy, on today's import and natively.
/// The cone at the flat depth follows the floor's perimeter, which was thinned at 0.02 mm until CV4b (0.0201 mm in inch on
/// today's import, natively 0.0190 / 0.0211 mm); it is now thinned at the kernel share (CV3d's known item, fixed in CV4b).
#[test]
fn vcarve_ring_with_a_flat_depth_stays_within_the_job_accuracy() {
    let (svg, r) = ring();
    for (name, loops) in [
        ("ring", svg_loops(svg, false)),
        ("ring (native)", ring_native()),
    ] {
        for units in [Units::Metric, Units::Imperial] {
            let row = run(
                loops.clone(),
                &r,
                units,
                false,
                OpKind::VCarve,
                Some(1.0),
                SHARP,
            );
            println!(
                "| V-carve {name}, flat 1 mm | {} | off | {:.6} | {:.6} | {} |",
                if units == Units::Metric { "mm" } else { "inch" },
                row.gouge,
                row.excess,
                row.lines,
            );
            assert!(row.gouge <= 0.02, "{name}: gouge {:.6} mm", row.gouge);
            assert!(row.excess <= 0.02, "{name}: excess {:.6} mm", row.excess);
        }
    }
}

/// A wide bit: at 150° a step of Z moves the cone's edge 3.7 times as far, so in inch the rounding margin is 0.0077 mm. The
/// native gouge stays at the text's rounding, which a margin of the reading's bound alone does not hold (0.0043 mm on the
/// leaf in inch). Every row leaves its wall within the default job accuracy: for a native region the path's simplification is
/// held to the motion share (CV4b; at 0.012 mm the native leaf in inch was 0.0204 mm away, CV3d's known item).
#[test]
fn vcarve_with_a_wide_bit() {
    const WIDE: Bit = Bit {
        angle: 150.0,
        tip: 0.0,
    };
    let (leaf_svg, leaf_r) = leaf();
    let (ring_svg, ring_r) = ring();
    let fixtures = [
        ("leaf", svg_loops(leaf_svg, false), &leaf_r, false),
        ("leaf (native)", svg_loops(leaf_svg, true), &leaf_r, true),
        ("ring", svg_loops(ring_svg, false), &ring_r, false),
        ("ring (native)", ring_native(), &ring_r, true),
    ];
    for (name, loops, r, native) in fixtures {
        for units in [Units::Metric, Units::Imperial] {
            let row = run(loops.clone(), r, units, false, OpKind::VCarve, None, WIDE);
            println!(
                "| V-carve {name}, 150° | {} | off | {:.6} | {:.6} | {} |",
                if units == Units::Metric { "mm" } else { "inch" },
                row.gouge,
                row.excess,
                row.lines,
            );
            let gouge = if native { 0.001 } else { 0.02 };
            assert!(row.gouge <= gouge, "{name}: gouge {:.6} mm", row.gouge);
            assert!(row.excess <= 0.02, "{name}: excess {:.6} mm", row.excess);
        }
    }
}

/// A V-bit with a tip sphere is cut along offset paths, whose cone meets the wall at the stock top: they leave the ring's wall
/// within the default job accuracy, on today's import and natively. Until CV4b the rings were thinned at 0.02 mm and left it
/// 0.020 to 0.022 mm away (CV3d's known item); they are now offset and thinned at the kernel share.
#[test]
fn vcarve_ring_with_a_tipped_bit_stays_within_the_job_accuracy() {
    let (svg, r) = ring();
    let bits = [
        Bit {
            angle: 90.0,
            tip: 0.25,
        },
        Bit {
            angle: 150.0,
            tip: 0.1,
        },
    ];
    for bit in bits {
        for (name, loops) in [
            ("ring", svg_loops(svg, false)),
            ("ring (native)", ring_native()),
        ] {
            for units in [Units::Metric, Units::Imperial] {
                let row = run(loops.clone(), &r, units, false, OpKind::VCarve, None, bit);
                println!(
                    "| V-carve {name}, {}° tip {} | {} | off | {:.6} | {:.6} | {} |",
                    bit.angle,
                    bit.tip,
                    if units == Units::Metric { "mm" } else { "inch" },
                    row.gouge,
                    row.excess,
                    row.lines,
                );
                assert!(row.gouge <= 0.02, "{name}: gouge {:.6} mm", row.gouge);
                assert!(row.excess <= 0.02, "{name}: excess {:.6} mm", row.excess);
            }
        }
    }
}
