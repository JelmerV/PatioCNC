//! Native curves CV0 baseline: how far today's paths put the cutter from analytic curves.
//!
//! Each fixture is an analytic shape (a circle, a DXF circle in mm and inch units, an SVG cubic) taken
//! through today's path: drawing or import, operation, `generate`, and the post. The test reads the final
//! G-code text with its own reader (G0/G1/G2/G3, I/J centres, G20 scaled to mm), samples every cutting
//! move at the final depth and compares the tool centre with a dense analytic reference, never with the
//! implementation's own flattening. It prints one row per fixture; the recorded numbers and the
//! thresholds proposed from them live in the archived log, `git show 01a5ea8:docs/devlog/sprint-native-curves/cv0.md`.
//!
//! The assertions are deliberately loose: they catch a gross regression and check determinism, not the
//! accuracy targets, which the native curve packages must meet later against these rows.
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{generate, ids, machines, post, shapes, Units};
use std::f64::consts::TAU;

const TOOL_R: f64 = 3.0;
const DEPTH: f64 = 3.0;

type Pt = [f64; 2];

/// The analytic boundary of a fixture: exact signed distance, never the implementation's flattening.
enum Shape {
    Circle {
        c: Pt,
        r: f64,
    },
    /// All points within `r` of the segment `a`-`b`.
    Slot {
        a: Pt,
        b: Pt,
        r: f64,
    },
    /// The region above the cubic `p` (a graph in x, from `p[0]` to `p[3]`) and below the line `y = top`.
    UnderCubic {
        p: [Pt; 4],
        top: f64,
    },
}

struct Reference {
    shape: Shape,
    /// Boundary points, at most 0.05 mm apart, that a pocket and an on-line cut must reach. An acute corner
    /// no round cutter reaches is left out.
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

/// Distance to a cubic: the nearest of 512 samples, refined by golden-section search on its neighbourhood
/// (for each of the three nearest samples, so a near tie between branches cannot pick the wrong one).
fn bez_dist(p: &[Pt; 4], q: Pt) -> f64 {
    let d = |t: f64| {
        let b = bez(p, t);
        (b[0] - q[0]).hypot(b[1] - q[1])
    };
    let n = 512;
    let mut near: Vec<(f64, usize)> = (0..=n).map(|i| (d(i as f64 / n as f64), i)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let g = (5.0_f64.sqrt() - 1.0) / 2.0;
    near.iter()
        .take(3)
        .map(|&(_, i)| {
            let (mut lo, mut hi) = (
                (i as f64 - 1.0).max(0.0) / n as f64,
                (i as f64 + 1.0).min(n as f64) / n as f64,
            );
            for _ in 0..60 {
                let (m1, m2) = (hi - g * (hi - lo), lo + g * (hi - lo));
                if d(m1) < d(m2) {
                    hi = m2;
                } else {
                    lo = m1;
                }
            }
            d((lo + hi) / 2.0)
        })
        .fold(f64::MAX, f64::min)
}

impl Reference {
    fn circle(c: Pt, r: f64) -> Self {
        let n = (TAU * r / 0.05).ceil() as usize;
        Self {
            shape: Shape::Circle { c, r },
            wall: (0..n)
                .map(|i| {
                    let t = TAU * i as f64 / n as f64;
                    [c[0] + r * t.cos(), c[1] + r * t.sin()]
                })
                .collect(),
        }
    }

    /// Distance to the boundary, positive outside the region and negative inside.
    fn signed(&self, q: Pt) -> f64 {
        match &self.shape {
            Shape::Circle { c, r } => (q[0] - c[0]).hypot(q[1] - c[1]) - r,
            Shape::Slot { a, b, r } => seg_dist(q, *a, *b) - r,
            Shape::UnderCubic { p, top } => {
                let (x0, x1) = (p[0][0], p[3][0]);
                let edges = [
                    [p[3], [x1, *top]],
                    [[x1, *top], [x0, *top]],
                    [[x0, *top], p[0]],
                ];
                let dist = edges
                    .iter()
                    .map(|e| seg_dist(q, e[0], e[1]))
                    .fold(bez_dist(p, q), f64::min);
                let inside = q[0] > x0 && q[0] < x1 && q[1] < *top && {
                    // x(t) rises with t: bisect for the curve's height at q's x.
                    let (mut lo, mut hi) = (0.0, 1.0);
                    for _ in 0..80 {
                        let m = (lo + hi) / 2.0;
                        if bez(p, m)[0] < q[0] {
                            lo = m;
                        } else {
                            hi = m;
                        }
                    }
                    q[1] > bez(p, (lo + hi) / 2.0)[1]
                };
                if inside {
                    -dist
                } else {
                    dist
                }
            }
        }
    }
}

/// The cutting path's segments, bucketed in 1 mm cells for nearest-distance queries.
struct Grid {
    cells: std::collections::HashMap<(i64, i64), Vec<(Pt, Pt)>>,
}

impl Grid {
    const H: f64 = 1.0;

    fn new(moves: &[Vec<Pt>]) -> Self {
        let mut cells: std::collections::HashMap<(i64, i64), Vec<(Pt, Pt)>> = Default::default();
        for w in moves.iter().flat_map(|m| m.windows(2)) {
            let c = |v: f64| (v / Self::H).floor() as i64;
            for i in c(w[0][0].min(w[1][0]))..=c(w[0][0].max(w[1][0])) {
                for j in c(w[0][1].min(w[1][1]))..=c(w[0][1].max(w[1][1])) {
                    cells.entry((i, j)).or_default().push((w[0], w[1]));
                }
            }
        }
        Self { cells }
    }

    /// Distance from `q` to the nearest path segment: rings of cells outwards until no farther ring can hold
    /// a nearer one.
    fn nearest(&self, q: Pt) -> f64 {
        let (ci, cj) = (
            (q[0] / Self::H).floor() as i64,
            (q[1] / Self::H).floor() as i64,
        );
        let mut best = f64::MAX;
        for k in 0_i64..200 {
            for i in ci - k..=ci + k {
                for j in cj - k..=cj + k {
                    if (i - ci).abs() != k && (j - cj).abs() != k {
                        continue;
                    }
                    for &(a, b) in self.cells.get(&(i, j)).into_iter().flatten() {
                        best = best.min(seg_dist(q, a, b));
                    }
                }
            }
            if best <= k as f64 * Self::H {
                break;
            }
        }
        best
    }
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-18))
        .clamp(0.0, 1.0);
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// Every cutting move of the final G-code at the final depth, in millimetres, as one polyline per move: a
/// line sampled 64 times, an arc every 0.02 mm or finer (its chords then stray below 0.1 um from it).
///
/// Written for the GRBL post, which repeats the motion word on every move (`always = [G0..G3]` in its
/// manifest): a line without one is skipped, so a dialect with modal motion needs this reader extended
/// first. An arc keeps its start radius throughout, as GRBL's arc interpolation does, so a rounded
/// `I`/`J` (up to 0.0001 in) shows in the numbers.
fn decode(gcode: &str) -> Vec<Vec<[f64; 2]>> {
    let mut scale = 1.0;
    let (mut p, mut z) = ([0.0_f64; 2], 0.0_f64);
    let mut out = Vec::new();
    for l in gcode.lines() {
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
        let at_depth = z < -DEPTH + 0.01 && zn < -DEPTH + 0.01;
        match cmd {
            "1" if at_depth => out.push(
                (0..=64)
                    .map(|k| {
                        let f = k as f64 / 64.0;
                        [p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f]
                    })
                    .collect(),
            ),
            "2" | "3" if at_depth => {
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
                out.push(
                    (0..=n)
                        .map(|k| {
                            let a = a0 + da * k as f64 / n as f64;
                            [c[0] + r * a.cos(), c[1] + r * a.sin()]
                        })
                        .collect(),
                );
            }
            _ => {}
        }
        p = q;
        z = zn;
    }
    out
}

/// One row: the worst gouge (cutter edge past the boundary into the part) and the worst excess (cutter edge
/// short of it), in mm. For a pocket, which also clears the inside, excess is measured from the boundary:
/// the largest distance from a boundary point to the nearest cutter edge. See [`Side::Online`].
struct Row {
    gouge: f64,
    excess: f64,
    lines: usize,
    hash: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Outside,
    Inside,
    Pocket,
    /// On the line: the tool centre follows the boundary. Gouge is its largest distance from the boundary;
    /// excess, the largest distance from a boundary point to the path.
    Online,
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

fn run(mut d: ProjectData, side: Side, units: Units, arcs: bool, r: &Reference) -> Row {
    ids::normalize(&mut d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    let kind = match side {
        Side::Outside => OpKind::Outside,
        Side::Inside => OpKind::Inside,
        Side::Pocket => OpKind::Pocket,
        Side::Online => OpKind::Online,
    };
    shapes::add_operation(&mut d, &sel, kind);
    // A new profile takes its side from the last operation (Outside by default): set it.
    d.ops[0].p.kind = kind;
    d.ops[0].p.depth = DEPTH;
    d.ops[0].p.pass_depth = Some(DEPTH);
    d.ops[0].p.tabs = false;
    d.ops[0].p.tool = d
        .tools
        .iter()
        .find(|t| (t.dia - 2.0 * TOOL_R).abs() < 0.01)
        .expect("a 6 mm tool")
        .id
        .clone();
    machines::set_prop(
        d.machine.get_or_insert_with(Default::default),
        "arcs",
        post::PropValue::Bool(arcs),
    );
    let g = generate(&d, units).expect("generate").gcode();
    assert_eq!(
        g,
        generate(&d, units).expect("generate").gcode(),
        "not deterministic"
    );
    let moves = decode(&g);
    assert!(!moves.is_empty(), "no cutting moves at the final depth");
    let samples: Vec<Pt> = moves.iter().flatten().copied().collect();
    let grid = Grid::new(&moves);
    // Signed distance of the cutter edge past the boundary into the part.
    let into_part = |p: [f64; 2]| match side {
        Side::Outside => TOOL_R - r.signed(p),
        Side::Inside | Side::Pocket => TOOL_R + r.signed(p),
        Side::Online => r.signed(p).abs(),
    };
    let gouge = samples
        .iter()
        .map(|&p| into_part(p))
        .fold(f64::MIN, f64::max);
    // Every wall point must be reached: the largest distance from one to the path, less the cutter radius.
    let coverage = r
        .wall
        .iter()
        .map(|&b| grid.nearest(b) - if side == Side::Online { 0.0 } else { TOOL_R })
        .fold(f64::MIN, f64::max);
    let excess = match side {
        Side::Pocket | Side::Online => coverage,
        // A profile: the path's own shortfall, and no stretch of wall that the path never visits.
        Side::Outside | Side::Inside => samples
            .iter()
            .map(|&p| -into_part(p))
            .fold(coverage, f64::max),
    };
    Row {
        gouge,
        excess,
        lines: g.lines().count(),
        hash: fnv(&g),
    }
}

/// The largest distance between a stored loop and the analytic boundary: vertices and chord midpoints.
fn source_error(d: &ProjectData, r: &Reference) -> f64 {
    let p: Vec<[f64; 2]> = d.loops[0]
        .pts
        .chunks(2)
        .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
        .collect();
    let mut worst = 0.0_f64;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        for f in [0.0, 0.25, 0.5, 0.75] {
            let q = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
            worst = worst.max(r.signed(q).abs());
        }
    }
    worst
}

fn report(name: &str, src: f64, d: &ProjectData, side: Side, r: &Reference) {
    for units in [Units::Metric, Units::Imperial] {
        for arcs in [false, true] {
            let row = run(d.clone(), side, units, arcs, r);
            println!(
                "| {name} | {} | {} | {src:.6} | {:.6} | {:.6} | {} | {:016x} |",
                if units == Units::Metric { "mm" } else { "inch" },
                if arcs { "on" } else { "off" },
                row.gouge,
                row.excess,
                row.lines,
                row.hash,
            );
            // Loose: a gross regression, not the target.
            assert!(row.gouge < 0.05, "{name}: gouge {:.4} mm", row.gouge);
            assert!(row.excess < 0.25, "{name}: excess {:.4} mm", row.excess);
            // CV3: a native shape is cut within the default job accuracy (0.02 mm), in every row (CVD3).
            if name.contains("native") {
                assert!(row.gouge <= 0.02, "{name}: gouge {:.4} mm", row.gouge);
                assert!(row.excess <= 0.02, "{name}: excess {:.4} mm", row.excess);
            }
            // CV3c: a slot of lines and native arcs is cut with its exact arcs in every operation (mm, arcs on)
            if name.starts_with("DXF slot (native)") && arcs && units == Units::Metric {
                assert!(row.gouge <= 0.001, "{name}: gouge {:.6} mm", row.gouge);
                assert!(row.excess <= 0.001, "{name}: excess {:.6} mm", row.excess);
            }
            // Maintainer, 19 December 2026: a native circle with arcs on is cut within the motion share (0.005 mm at the default
            // accuracy), mm and inch, in every operation
            if name.starts_with("native circle") && arcs {
                assert!(row.gouge <= 0.005, "{name}: gouge {:.6} mm", row.gouge);
                assert!(row.excess <= 0.005, "{name}: excess {:.6} mm", row.excess);
            }
        }
    }
}

fn dxf(units: i32, body: &str) -> Vec<u8> {
    format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{units}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n").into_bytes()
}

fn with_loops(loops: Vec<patiocnc_core::model::LoopData>) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.stock.zm = "top".into(); // the depths below are read from the program as Z
    d.loops = loops;
    d
}

#[test]
fn drawn_circle_profiles_and_pocket() {
    let r = Reference::circle([50.0, 50.0], 25.0);
    let d = with_loops(vec![shapes::new_circle([50.0, 50.0], 25.0, None)]);
    let src = source_error(&d, &r);
    report("drawn circle r25 outside", src, &d, Side::Outside, &r);
    report("drawn circle r25 inside", src, &d, Side::Inside, &r);
    report("drawn circle r25 pocket", src, &d, Side::Pocket, &r);
    report("drawn circle r25 on line", src, &d, Side::Online, &r);
    // CV3: the same circle as a native contour of two half arcs, stored directly (CV0 allows it until drawing makes them)
    let c = patiocnc_core::curve::Contour::new([75.0, 50.0])
        .arc([25.0, 50.0], 1.0)
        .arc([75.0, 50.0], 1.0)
        .close()
        .expect("a circle");
    let mut l =
        shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None).expect("a shape");
    l.set_native(c, None).expect("native");
    let d = with_loops(vec![l]);
    let src = source_error(&d, &r);
    report("native circle r25 outside", src, &d, Side::Outside, &r);
    report("native circle r25 inside", src, &d, Side::Inside, &r);
    report("native circle r25 pocket", src, &d, Side::Pocket, &r);
    report("native circle r25 on line", src, &d, Side::Online, &r);
}

#[test]
fn dxf_circle_in_mm_and_inch_units() {
    // $INSUNITS 4 = mm, 1 = inch; the same 25.4 mm radius both ways.
    for (units, c, rad) in [(4, 50.0, 25.4), (1, 2.0, 1.0)] {
        let imp = patiocnc_core::dxf::import(&dxf(
            units,
            &format!("0\nCIRCLE\n8\n0\n10\n{c}\n20\n{c}\n40\n{rad}\n"),
        ))
        .expect("import");
        assert_eq!(imp.loops.len(), 1);
        let d = with_loops(imp.loops);
        let r = Reference::circle(
            [50.8, 50.8].map(|v| if units == 4 { 50.0 } else { v }),
            25.4,
        );
        let src = source_error(&d, &r);
        let name = if units == 4 {
            "DXF circle mm"
        } else {
            "DXF circle inch"
        };
        report(name, src, &d, Side::Outside, &r);
    }
}

/// CV4b: a DXF `CIRCLE` (mm and inch units) and an SVG `circle` imported with curves kept, the app's default, are native
/// circles, and reach the drawn circle's threshold (outside ≤ 0.0084 mm, approved 18 December) where the legacy circle the
/// import made before stays at 0.0108–0.0121 mm. Every other native circle rule of `report` holds too.
#[test]
fn imported_circles_are_native_with_curves_kept() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><circle cx="50" cy="50" r="25.4"/></svg>"#;
    let files: [(&str, Vec<u8>, Pt); 3] = [
        (
            "native circle (DXF mm)",
            dxf(4, "0\nCIRCLE\n8\n0\n10\n50\n20\n50\n40\n25.4\n"),
            [50.0, 50.0],
        ),
        (
            "native circle (DXF inch)",
            dxf(1, "0\nCIRCLE\n8\n0\n10\n2\n20\n2\n40\n1\n"),
            [50.8, 50.8],
        ),
        ("native circle (SVG)", svg.as_bytes().to_vec(), [50.0, 50.0]),
    ];
    for (name, bytes, c) in files {
        let file = if name.contains("SVG") {
            "c.svg"
        } else {
            "c.dxf"
        };
        let imp = patiocnc_core::imports::decode(patiocnc_core::imports::FORMATS, file, bytes)
            .and_then(patiocnc_core::imports::drawing)
            .expect("import");
        assert_eq!(imp.loops.len(), 1);
        assert!(
            imp.loops[0].is_native() && shapes::is_circle(&imp.loops[0]),
            "{name}"
        );
        let d = with_loops(imp.loops);
        let r = Reference::circle(c, 25.4);
        let src = source_error(&d, &r);
        report(&format!("{name} outside"), src, &d, Side::Outside, &r);
        for units in [Units::Metric, Units::Imperial] {
            let row = run(d.clone(), Side::Outside, units, false, &r);
            assert!(
                row.gouge <= 0.0084,
                "{name} {units:?}: gouge {:.6} mm",
                row.gouge
            );
        }
    }
}

#[test]
fn dxf_arcs_and_lines_slot() {
    // A slot from two LINEs and two ARCs (centres 30,50 and 70,50, radius 15), in mm.
    let body = [
        "0\nLINE\n8\n0\n10\n30\n20\n35\n11\n70\n21\n35\n",
        "0\nARC\n8\n0\n10\n70\n20\n50\n40\n15\n50\n-90\n51\n90\n",
        "0\nLINE\n8\n0\n10\n70\n20\n65\n11\n30\n21\n65\n",
        "0\nARC\n8\n0\n10\n30\n20\n50\n40\n15\n50\n90\n51\n270\n",
    ]
    .concat();
    let mut wall = Vec::new();
    for (c, a0) in [([70.0, 50.0], -TAU / 4.0), ([30.0, 50.0], TAU / 4.0)] {
        let n = (TAU / 2.0 * 15.0 / 0.05).ceil() as usize;
        wall.extend((0..n).map(|i| {
            let a = a0 + TAU / 2.0 * i as f64 / n as f64;
            [c[0] + 15.0 * a.cos(), c[1] + 15.0 * a.sin()]
        }));
    }
    for (y, x0, dx) in [(35.0, 30.0, 1.0), (65.0, 70.0, -1.0)] {
        wall.extend((0..800).map(|i| [x0 + dx * i as f64 * 0.05, y]));
    }
    let r = Reference {
        shape: Shape::Slot {
            a: [30.0, 50.0],
            b: [70.0, 50.0],
            r: 15.0,
        },
        wall,
    };
    // today's import, and (CV3) the same file imported with its curves kept
    for keep in [false, true] {
        let imp = patiocnc_core::dxf::import_with(&dxf(4, &body), keep).expect("import");
        assert_eq!(imp.loops.len(), 1, "the slot joins into one loop");
        assert_eq!(imp.loops[0].is_native(), keep);
        let d = with_loops(imp.loops);
        let n = if keep {
            "DXF slot (native)"
        } else {
            "DXF slot"
        };
        let src = source_error(&d, &r);
        report(&format!("{n} outside"), src, &d, Side::Outside, &r);
        report(&format!("{n} pocket"), src, &d, Side::Pocket, &r);
        report(&format!("{n} on line"), src, &d, Side::Online, &r);
    }
}

#[test]
fn svg_cubic_s_curve() {
    // SVG y runs down from the top of a 100 mm page; the importer flips it (y = 100 - y_svg).
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
        <path d="M 10 60 C 40 0 60 120 90 60 L 90 20 L 10 20 Z"/></svg>"#;
    let flip = |p: [f64; 2]| [p[0], 100.0 - p[1]];
    let (p0, p1, p2, p3) = (
        flip([10.0, 60.0]),
        flip([40.0, 0.0]),
        flip([60.0, 120.0]),
        flip([90.0, 60.0]),
    );
    let p = [p0, p1, p2, p3];
    // The curve meets the left edge at an acute corner (about 27 degrees) that a 6 mm cutter cannot reach:
    // the pocket's wall is measured along the middle of the curve only.
    let wall = (1500..=8500)
        .map(|i| bez(&p, i as f64 / 10_000.0))
        .collect();
    let r = Reference {
        shape: Shape::UnderCubic { p, top: 80.0 },
        wall,
    };
    for keep in [false, true] {
        let imp = patiocnc_core::svg::import_with(svg.as_bytes(), keep).expect("import");
        assert_eq!(imp.loops.len(), 1);
        assert_eq!(imp.loops[0].is_native(), keep);
        let d = with_loops(imp.loops);
        let n = if keep {
            "SVG cubic (native)"
        } else {
            "SVG cubic"
        };
        let src = source_error(&d, &r);
        report(&format!("{n} outside"), src, &d, Side::Outside, &r);
        report(&format!("{n} pocket"), src, &d, Side::Pocket, &r);
        report(&format!("{n} on line"), src, &d, Side::Online, &r);
    }
}

/// A Pocket of `loops` with the 6 mm tool at one depth, its settings changed by `set`: the cutting moves at the final depth.
fn pocket_moves(
    loops: Vec<patiocnc_core::model::LoopData>,
    set: impl Fn(&mut ProjectData),
) -> Vec<Vec<Pt>> {
    let mut d = with_loops(loops);
    ids::normalize(&mut d);
    let sel: patiocnc_core::selection::Selection = d.loops.iter().map(|l| l.id).collect();
    shapes::add_operation(&mut d, &sel, OpKind::Pocket);
    d.ops[0].p.kind = OpKind::Pocket;
    d.ops[0].p.depth = DEPTH;
    d.ops[0].p.pass_depth = Some(DEPTH);
    d.ops[0].p.tool = d
        .tools
        .iter()
        .find(|t| (t.dia - 2.0 * TOOL_R).abs() < 0.01)
        .expect("a 6 mm tool")
        .id
        .clone();
    set(&mut d);
    decode(&generate(&d, Units::Metric).expect("generate").gcode())
}

/// CV3c review: the loops of a trochoidal Pocket reach the wall, so they too are offset within the kernel share: around a
/// native island they stay well within the job accuracy (0.0212 mm into it with the legacy 0.02 mm thinning; 0.0074 at most
/// with the kernel).
#[test]
fn trochoidal_pocket_keeps_off_a_native_island() {
    for r in [7.3, 21.1, 30.0] {
        let island = patiocnc_core::curve::Contour::new([50.0 + r, 50.0])
            .arc([50.0 - r, 50.0], 1.0)
            .arc([50.0 + r, 50.0], 1.0)
            .close()
            .expect("a circle");
        let mut l =
            shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None).expect("a shape");
        l.set_native(island, None).expect("native");
        let square = shapes::new_poly(
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            true,
            None,
        )
        .expect("a square");
        for dir in ["climb", "conv"] {
            let moves = pocket_moves(vec![square.clone(), l.clone()], |d| {
                d.ops[0].p.troch = true;
                d.ops[0].p.dir = dir.into();
            });
            let nearest = moves
                .iter()
                .flatten()
                .map(|p| (p[0] - 50.0).hypot(p[1] - 50.0))
                .fold(f64::INFINITY, f64::min);
            let gouge = r + TOOL_R - nearest;
            assert!(gouge <= 0.01, "island r {r} {dir}: gouge {gouge:.6} mm");
        }
    }
}

/// CV3c review: where the leftover meets the wall, the rest tool's ring is the wall: a native fillet is reached within the job
/// accuracy (0.0231 mm short with the legacy 0.02 mm thinning).
#[test]
fn rest_machining_reaches_a_native_fillet() {
    // a 60 x 50 mm rectangle with 2 mm corner radii: the 6 mm tool leaves the corners to a 2 mm rest tool
    let (x0, y0, x1, y1, f) = (20.0, 20.0, 80.0, 70.0, 2.0);
    let b = (TAU / 16.0).tan(); // a quarter turn
    let c = patiocnc_core::curve::Contour::new([x0 + f, y0])
        .line([x1 - f, y0])
        .arc([x1, y0 + f], b)
        .line([x1, y1 - f])
        .arc([x1 - f, y1], b)
        .line([x0 + f, y1])
        .arc([x0, y1 - f], b)
        .line([x0, y0 + f])
        .arc([x0 + f, y0], b)
        .close()
        .expect("a rounded rectangle");
    let mut l =
        shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None).expect("a shape");
    l.set_native(c, None).expect("native");
    let moves = pocket_moves(vec![l], |d| {
        let mut small = d
            .tools
            .iter()
            .find(|t| (t.dia - 2.0 * TOOL_R).abs() < 0.01)
            .expect("a 6 mm tool")
            .clone();
        small.id = "rest-2mm".into();
        small.dia = 2.0;
        d.tools.push(small);
        d.ops[0].p.rest = Some("rest-2mm".into());
    });
    let grid = Grid::new(&moves);
    // the fillets' wall points, which only the 2 mm tool (radius 1) reaches
    let centres = [
        [x1 - f, y0 + f],
        [x1 - f, y1 - f],
        [x0 + f, y1 - f],
        [x0 + f, y0 + f],
    ];
    let mut short = 0.0_f64;
    for (i, c) in centres.iter().enumerate() {
        for k in 1..40 {
            let a = TAU / 4.0 * (i as f64 - 1.0 + k as f64 / 40.0);
            let w = [c[0] + f * a.cos(), c[1] + f * a.sin()];
            short = short.max(grid.nearest(w) - 1.0);
        }
    }
    assert!(short <= 0.02, "the fillets are left {short:.6} mm short");
}
