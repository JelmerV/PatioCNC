//! Curves everywhere AC0 baseline: what a curve shape costs against the same shape as a polyline.
//!
//! Each fixture is one analytic drawing (a rectangle, a rounded rectangle, a hexagon, an ellipse, a word set in the bundled
//! Inter font) built three ways:
//!
//! - `polyline`: as the drawing tools and the Text tool make it today (`shapes::new_rect`, `new_polygon`, `new_ellipse`,
//!   `text::text_loops`);
//! - `lifted`: those same points as a curve shape of line segments, what "Convert to curve" will make (AD2);
//! - `curve`: the true curve shape the tools will make (AD1, AD4, AD7): lines and arcs, an ellipse of cubics from a circle
//!   under an uneven scale, the font's own quadratic outlines.
//!
//! Each is cut (a Profile outside, a Pocket, a V-carve), in mm and inch, arcs off and on, and read from the final GRBL text
//! by the independent reader of `curve_vcarve` (a disc of the cutter's radius at the stock top for every cutting move). Gouge
//! is how far a disc reaches into what must stay; excess is how far a point of the drawing's wall is from the nearest disc.
//! Both are measured against the analytic drawing, sampled here from its own formulas every 0.002 mm, never against any of
//! the three shapes or the generator's geometry.
//!
//! The rows are printed (`--nocapture`) for the record in `docs/plans/all-curves.md`; the assertions hold every row to what
//! was measured on the parent. Cold generation time is a paired measurement in the ignored test `latency`
//! (`cargo test --release --test integration all_curves_baseline::latency -- --ignored --nocapture --test-threads=1`).
use crate::curve_vcarve::{decode_sampled, Disc, Grid, Pt, DIA, SHARP, VBIT};
use patiocnc_core::curve::{Affine, Contour};
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::text::{text_loops, Align, TextStyle};
use patiocnc_core::{generate, ids, machines, post, shapes, Units};
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const TOOL_R: f64 = 3.0;
const DEPTH: f64 = 3.0;
/// The analytic boundary is sampled this far apart (mm).
const DENSE: f64 = 0.002;
const INTER: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");

/// One piece of an analytic boundary.
#[derive(Clone, Copy)]
enum Piece {
    Line(Pt, Pt),
    /// Part of the ellipse about `c` with half axes `rx` and `ry`, from angle `a0` over `sweep` (a circle when they are equal).
    Arc {
        c: Pt,
        rx: f64,
        ry: f64,
        a0: f64,
        sweep: f64,
    },
    /// A quadratic Bézier, as a TrueType outline holds.
    Quad(Pt, Pt, Pt),
}

impl Piece {
    fn at(&self, t: f64) -> Pt {
        match *self {
            Piece::Line(a, b) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
            Piece::Arc {
                c,
                rx,
                ry,
                a0,
                sweep,
            } => {
                let a = a0 + sweep * t;
                [c[0] + rx * a.cos(), c[1] + ry * a.sin()]
            }
            Piece::Quad(a, q, b) => {
                let u = 1.0 - t;
                [
                    u * u * a[0] + 2.0 * u * t * q[0] + t * t * b[0],
                    u * u * a[1] + 2.0 * u * t * q[1] + t * t * b[1],
                ]
            }
        }
    }
    /// At least the piece's length.
    fn reach(&self) -> f64 {
        let d = |a: Pt, b: Pt| (a[0] - b[0]).hypot(a[1] - b[1]);
        match *self {
            Piece::Line(a, b) => d(a, b),
            Piece::Arc { rx, ry, sweep, .. } => rx.max(ry) * sweep.abs(),
            Piece::Quad(a, q, b) => d(a, q) + d(q, b),
        }
    }
}

/// The analytic drawing: its closed boundaries, sampled densely.
struct Reference {
    /// The boundary's samples by 0.5 mm cell.
    cells: HashMap<(i64, i64), Vec<Pt>>,
    /// The rings' chords by 0.5 mm band of y, for the inside test.
    bands: HashMap<i64, Vec<(Pt, Pt)>>,
    /// Boundary points about 0.05 mm apart that a cut must reach.
    wall: Vec<Pt>,
}

impl Reference {
    /// `corners`: wall points nearer than this to a node of the outline are left out (0 keeps all). A V-bit's cone reaches
    /// a sharp corner only in the limit, so a V-carve's wall is measured away from them, as `curve_vcarve` does.
    fn new(rings: &[Vec<Piece>], corners: f64) -> Self {
        let nodes: Vec<Pt> = rings.iter().flatten().map(|p| p.at(0.0)).collect();
        let clear = |b: &&Pt| {
            corners == 0.0
                || nodes
                    .iter()
                    .all(|n| (n[0] - b[0]).hypot(n[1] - b[1]) >= corners)
        };
        let (mut cells, mut wall) = (HashMap::<(i64, i64), Vec<Pt>>::new(), Vec::new());
        let mut bands = HashMap::<i64, Vec<(Pt, Pt)>>::new();
        for ring in rings {
            let mut pts: Vec<Pt> = Vec::new();
            for p in ring {
                let n = (p.reach() / DENSE).ceil().max(1.0) as usize;
                pts.extend((0..n).map(|k| p.at(k as f64 / n as f64)));
            }
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let band = |y: f64| (y / 0.5).floor() as i64;
                for k in band(a[1].min(b[1]))..=band(a[1].max(b[1])) {
                    bands.entry(k).or_default().push((a, b));
                }
            }
            wall.extend(pts.iter().step_by(25).filter(clear));
            for p in pts {
                cells.entry(cell(p)).or_default().push(p);
            }
        }
        Reference { cells, bands, wall }
    }

    /// The distance from `q` to the boundary when it is at most `reach` mm (a larger one may be returned too).
    fn near(&self, q: Pt, reach: f64) -> Option<f64> {
        let ((cx, cy), k) = (cell(q), (reach / 0.5).ceil() as i64);
        let mut best = f64::INFINITY;
        for i in cx - k..=cx + k {
            for j in cy - k..=cy + k {
                for p in self.cells.get(&(i, j)).into_iter().flatten() {
                    best = best.min((p[0] - q[0]).hypot(p[1] - q[1]));
                }
            }
        }
        best.is_finite().then_some(best)
    }

    /// Inside the drawing, by the even-odd rule (a letter's counter is outside).
    fn inside(&self, q: Pt) -> bool {
        let Some(edges) = self.bands.get(&((q[1] / 0.5).floor() as i64)) else {
            return false;
        };
        edges
            .iter()
            .filter(|(a, b)| {
                (a[1] > q[1]) != (b[1] > q[1])
                    && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
            })
            .count()
            % 2
            == 1
    }

    /// How far a disc of radius `r` at `q` reaches into what must stay: the drawing's inside (`keep_inside`) or its outside.
    /// Negative when it stays clear, by at most 0.5 mm (farther away is not measured).
    fn reach_into_kept(&self, q: Pt, r: f64, keep_inside: bool) -> f64 {
        if self.inside(q) == keep_inside {
            // the centre itself is in what must stay
            return r + self.near(q, 2.0).unwrap_or(f64::INFINITY);
        }
        self.near(q, r + 0.5).map_or(-0.5, |d| (r - d).max(-0.5))
    }
}

fn cell(p: Pt) -> (i64, i64) {
    ((p[0] / 0.5).floor() as i64, (p[1] / 0.5).floor() as i64)
}

/// The largest distance from a stored shape's points and chord middles to the analytic boundary.
fn source_error(loops: &[LoopData], r: &Reference) -> f64 {
    let mut worst = 0.0_f64;
    for l in loops {
        let p: Vec<Pt> = l
            .pts
            .chunks(2)
            .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
            .collect();
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            for f in [0.0, 0.5] {
                let q = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                worst = worst.max(r.near(q, 1.0).expect("a shape near its drawing"));
            }
        }
    }
    worst
}

fn native(c: Contour, ce: Option<f64>, like: Option<&LoopData>) -> LoopData {
    let mut l = match like {
        Some(l) => l.clone(),
        None => {
            shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None).expect("a shape")
        }
    };
    l.set_native(c, ce).expect("a native shape");
    l
}

/// A polyline's own points as a curve shape of line segments (AD2): what `lift_native` makes of it without the hint of what it was
/// drawn as, which would give it back as that.
fn lifted(l: &LoopData) -> LoopData {
    let mut p: Vec<Pt> = l
        .pts
        .chunks(2)
        .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
        .collect();
    p.dedup();
    let mut c = Contour::new(p[0]);
    for q in &p[1..] {
        c = c.line(*q);
    }
    let c = c.line(p[0]).close().expect("a closed contour");
    let mut made = l.clone();
    (made.rc, made.cr, made.el) = (None, None, None);
    made.lift_native().expect("lifts");
    assert_eq!(made.native().map(|n| n.contour()), Some(&c));
    made
}

/// What a fixture cuts and with what.
#[derive(Clone, Copy, PartialEq)]
enum Cut {
    Outside,
    Pocket,
    VCarve,
}

/// The project: the shapes with one operation on all of them. Returns the flat cutter's radius.
fn project(loops: Vec<LoopData>, cut: Cut, arcs: bool) -> (ProjectData, f64) {
    let mut d: ProjectData = shapes::blank_project().data;
    d.stock.zm = "top".into(); // the depths below are read from the program as Z
    d.loops = loops;
    ids::normalize(&mut d);
    let sel: patiocnc_core::selection::Selection = d.loops.iter().map(|l| l.id).collect();
    let flat = d
        .tools
        .iter()
        .find(|t| (t.dia - 2.0 * TOOL_R).abs() < 0.01 && t.shape == "flat")
        .expect("a 6 mm flat tool")
        .clone();
    if cut == Cut::VCarve {
        let mut vbit = flat.clone();
        vbit.id = "vbit-90".into();
        vbit.name = VBIT.into();
        vbit.shape = "vbit".into();
        vbit.angle = SHARP.angle;
        vbit.dia = DIA;
        vbit.tip = SHARP.tip;
        vbit.pd = 10.0;
        d.tools.push(vbit);
        shapes::add_operation(&mut d, &sel, OpKind::VCarve);
        d.ops[0].p.kind = OpKind::VCarve;
        d.ops[0].p.tool = "vbit-90".into();
        d.ops[0].p.depth = 6.0;
        d.ops[0].p.flat = None;
    } else {
        let kind = if cut == Cut::Outside {
            OpKind::Outside
        } else {
            OpKind::Pocket
        };
        shapes::add_operation(&mut d, &sel, kind);
        d.ops[0].p.kind = kind;
        d.ops[0].p.depth = DEPTH;
        d.ops[0].p.pass_depth = Some(DEPTH);
        d.ops[0].p.tabs = false;
        d.ops[0].p.tool = flat.id.clone();
    }
    machines::set_prop(
        d.machine.get_or_insert_with(Default::default),
        "arcs",
        post::PropValue::Bool(arcs),
    );
    (d, flat.dia / 2.0)
}

struct Row {
    gouge: f64,
    excess: f64,
    lines: usize,
}

fn run(loops: &[LoopData], cut: Cut, units: Units, arcs: bool, r: &Reference) -> Row {
    let (d, flat_r) = project(loops.to_vec(), cut, arcs);
    let g = generate(&d, units).expect("generate").gcode();
    assert_eq!(
        g,
        generate(&d, units).expect("generate").gcode(),
        "not deterministic"
    );
    let discs: Vec<Disc> = decode_sampled(&g, flat_r, SHARP, Some(0.1));
    assert!(!discs.is_empty(), "no cutting moves");
    // what must stay: the part inside the drawing for a profile, the stock outside it otherwise
    let gouge = discs
        .iter()
        .map(|s| r.reach_into_kept(s.p, s.r, cut == Cut::Outside))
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

/// What a variant showed on the parent (main b163d2e, 23 December 2026): the most gouge and excess of its four rows, rounded
/// up to the next 0.001 mm, and its program's lines in mm with arcs off and on. A row may not exceed them (lines by more than
/// 3 %). Two gouges are 0.001 mm higher since climb and conventional were put right: the arcs are fitted the other way round.
struct Limit {
    gouge: f64,
    excess: f64,
    lines: [usize; 2],
}

fn lim(gouge: f64, excess: f64, lines: [usize; 2]) -> Limit {
    Limit {
        gouge,
        excess,
        lines,
    }
}

/// The default job accuracy (mm): what a curve shape is cut within.
const JOB_ACCURACY: f64 = 0.02;

const VARIANTS: [&str; 3] = ["polyline", "lifted", "curve"];

/// Prints the rows of one fixture and holds each to its limit. Returns the program lines in mm, arcs off and on, per variant.
fn report(
    name: &str,
    cut: Cut,
    variants: &[Vec<LoopData>; 3],
    r: &Reference,
    limits: [Limit; 3],
) -> [[usize; 2]; 3] {
    let mut lines = [[0; 2]; 3];
    let mut over: Vec<String> = Vec::new();
    for (v, loops) in variants.iter().enumerate() {
        let src = source_error(loops, r);
        let nodes: usize = loops
            .iter()
            .map(|l| {
                l.native()
                    .map_or(l.pts.len() / 2, |n| n.contour().segs.len())
            })
            .sum();
        for units in [Units::Metric, Units::Imperial] {
            for arcs in [false, true] {
                let row = run(loops, cut, units, arcs, r);
                println!(
                    "| {name} | {} | {nodes} | {} | {} | {src:.4} | {:.4} | {:.4} | {} |",
                    VARIANTS[v],
                    if units == Units::Metric { "mm" } else { "inch" },
                    if arcs { "on" } else { "off" },
                    row.gouge,
                    row.excess,
                    row.lines,
                );
                let lim = &limits[v];
                let what = format!("{name}, {}, {units:?}, arcs {arcs}", VARIANTS[v]);
                if row.gouge > lim.gouge {
                    over.push(format!("{what}: gouge {:.4} mm", row.gouge));
                }
                if row.excess > lim.excess {
                    over.push(format!("{what}: excess {:.4} mm", row.excess));
                }
                if units == Units::Metric {
                    lines[v][usize::from(arcs)] = row.lines;
                    if row.lines * 100 > lim.lines[usize::from(arcs)] * 103 {
                        over.push(format!("{what}: {} lines", row.lines));
                    }
                }
            }
        }
    }
    assert!(over.is_empty(), "over the baseline:\n{}", over.join("\n"));
    for l in &limits[1..] {
        assert!(
            l.gouge <= JOB_ACCURACY && l.excess <= JOB_ACCURACY,
            "{name}: a curve shape is cut within the job accuracy"
        );
    }
    lines
}

fn closed_lines(p: &[Pt]) -> (Vec<Piece>, Contour) {
    let mut c = Contour::new(p[0]);
    for q in &p[1..] {
        c = c.line(*q);
    }
    let ring = (0..p.len())
        .map(|i| Piece::Line(p[i], p[(i + 1) % p.len()]))
        .collect();
    (ring, c.line(p[0]).close().expect("closed"))
}

/// The rectangle from (20, 20) to (100, 70) with corners of radius `r`: its analytic boundary and its curve shape.
fn rect(r: f64) -> (Vec<Piece>, Contour) {
    let (x0, y0, x1, y1) = (20.0, 20.0, 100.0, 70.0);
    if r == 0.0 {
        return closed_lines(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
    }
    let quarter = (FRAC_PI_2 / 4.0).tan();
    let corner = |c: Pt, a0: f64| Piece::Arc {
        c,
        rx: r,
        ry: r,
        a0,
        sweep: FRAC_PI_2,
    };
    let ring = vec![
        Piece::Line([x0 + r, y0], [x1 - r, y0]),
        corner([x1 - r, y0 + r], -FRAC_PI_2),
        Piece::Line([x1, y0 + r], [x1, y1 - r]),
        corner([x1 - r, y1 - r], 0.0),
        Piece::Line([x1 - r, y1], [x0 + r, y1]),
        corner([x0 + r, y1 - r], FRAC_PI_2),
        Piece::Line([x0, y1 - r], [x0, y0 + r]),
        corner([x0 + r, y0 + r], PI),
    ];
    let c = Contour::new([x0 + r, y0])
        .line([x1 - r, y0])
        .arc([x1, y0 + r], quarter)
        .line([x1, y1 - r])
        .arc([x1 - r, y1], quarter)
        .line([x0 + r, y1])
        .arc([x0, y1 - r], quarter)
        .line([x0, y0 + r])
        .arc([x0 + r, y0], quarter)
        .close()
        .expect("closed");
    (ring, c)
}

#[test]
fn rectangle_rounded_rectangle_and_polygon() {
    println!("| fixture | shape | nodes | units | arcs | source error | gouge | excess | lines |");
    // a rectangle: the same four corners every way
    let (ring, c) = rect(0.0);
    let poly = shapes::new_rect([20.0, 20.0], [100.0, 70.0], 0.0, None);
    let v = [
        vec![poly.clone()],
        vec![lifted(&poly)],
        vec![native(c, None, None)],
    ];
    let r = Reference::new(&[ring], 0.0);
    let limits = [
        lim(0.011, 0.001, [106, 70]),
        lim(0.004, 0.001, [202, 118]),
        lim(0.004, 0.001, [202, 118]),
    ];
    let lines = report("rectangle outside", Cut::Outside, &v, &r, limits);
    // lifting changes nothing more: the same program length as the rectangle drawn as a curve
    assert_eq!(lines[1], lines[2]);

    // a rounded rectangle, radius 8: a polyline today (with its `rc` hint), four lines and four arcs as a curve
    let (ring, c) = rect(8.0);
    let r = Reference::new(&[ring], 0.0);
    let poly = shapes::new_rect([20.0, 20.0], [100.0, 70.0], 8.0, None);
    let v = [
        vec![poly.clone()],
        vec![lifted(&poly)],
        vec![native(c, None, None)],
    ];
    let limits = [
        lim(0.021, 0.001, [164, 99]),
        lim(0.004, 0.002, [514, 274]),
        lim(0.008, 0.001, [241, 137]),
    ];
    report("rounded rectangle outside", Cut::Outside, &v, &r, limits);
    let limits = [
        // the innermost rings turn sharply in chords of more than 25 degrees, which are not made into arcs
        lim(0.002, 0.021, [225, 143]),
        lim(0.002, 0.004, [405, 233]),
        lim(0.001, 0.008, [302, 208]),
    ];
    report("rounded rectangle pocket", Cut::Pocket, &v, &r, limits);

    // a hexagon of radius 30 about (60, 45)
    let corners: Vec<Pt> = (0..6)
        .map(|k| {
            let a = 0.3 + TAU * k as f64 / 6.0;
            [60.0 + 30.0 * a.cos(), 45.0 + 30.0 * a.sin()]
        })
        .collect();
    let (ring, c) = closed_lines(&corners);
    let poly = shapes::new_polygon([60.0, 45.0], 30.0, 0.3, 6, None, None).expect("a hexagon");
    let v = [
        vec![poly.clone()],
        vec![lifted(&poly)],
        vec![native(c, None, None)],
    ];
    let r = Reference::new(&[ring], 0.0);
    let limits = [
        lim(0.011, 0.003, [114, 80]),
        lim(0.004, 0.003, [211, 128]),
        lim(0.004, 0.003, [211, 128]),
    ];
    let lines = report("hexagon outside", Cut::Outside, &v, &r, limits);
    assert_eq!(lines[1], lines[2]);
}

/// The ellipse about (60, 45) with half axes 40 and 25: as AD4 makes it, the circle of two half arcs under an uneven scale.
fn ellipse() -> (Vec<Piece>, [Vec<LoopData>; 3]) {
    let (c, rx, ry) = ([60.0, 45.0], 40.0, 25.0);
    let ring = vec![Piece::Arc {
        c,
        rx,
        ry,
        a0: 0.0,
        sweep: TAU,
    }];
    let squash = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: ry / rx,
        e: 0.0,
        f: c[1] * (1.0 - ry / rx),
    };
    let (t, _) = Contour::circle_of(c, rx)
        .expect("a circle")
        .transformed(&squash, 0.001)
        .expect("an ellipse");
    assert!(t.max_err_mm <= 0.001);
    let poly = shapes::new_ellipse([c[0] - rx, c[1] - ry], [c[0] + rx, c[1] + ry], None);
    let curve = native(t.contour, Some(t.max_err_mm), None);
    (ring, [vec![poly.clone()], vec![lifted(&poly)], vec![curve]])
}

#[test]
fn ellipse_profile_and_pocket() {
    let (ring, v) = ellipse();
    let r = Reference::new(&[ring], 0.0);
    let limits = [
        lim(0.021, 0.002, [272, 170]),
        lim(0.006, 0.003, [798, 432]),
        lim(0.006, 0.002, [550, 309]),
    ];
    report("ellipse outside", Cut::Outside, &v, &r, limits);
    let limits = [
        lim(0.007, 0.021, [892, 386]),
        lim(0.006, 0.004, [1414, 647]),
        lim(0.006, 0.005, [1189, 540]),
    ];
    report("ellipse pocket", Cut::Pocket, &v, &r, limits);
}

/// A glyph's outline as the font holds it, placed and scaled to mm.
struct Outline {
    scale: f64,
    at: Pt,
    rings: Vec<Vec<Piece>>,
    start: Pt,
    cur: Pt,
}

impl Outline {
    fn p(&self, x: f32, y: f32) -> Pt {
        [
            self.at[0] + x as f64 * self.scale,
            self.at[1] + y as f64 * self.scale,
        ]
    }
    fn push(&mut self, piece: Piece, to: Pt) {
        // a piece of no length is no piece (the font may repeat a point)
        if (to[0] - self.cur[0]).hypot(to[1] - self.cur[1]) > 1e-6 {
            self.rings.last_mut().expect("a contour begun").push(piece);
            self.cur = to;
        }
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.p(x, y);
        self.cur = self.start;
        self.rings.push(Vec::new());
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.p(x, y);
        self.push(Piece::Line(self.cur, to), to);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (q, to) = (self.p(x1, y1), self.p(x, y));
        self.push(Piece::Quad(self.cur, q, to), to);
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        panic!("Inter holds quadratic outlines only");
    }
    fn close(&mut self) {
        let to = self.start;
        self.push(Piece::Line(self.cur, to), to);
    }
}

/// A ring of lines and quadratics as a contour: a quadratic is the cubic with its handles two thirds of the way to its
/// control point, exactly.
fn contour_of(ring: &[Piece]) -> Contour {
    let two_thirds = |a: Pt, q: Pt| {
        [
            a[0] + (q[0] - a[0]) * 2.0 / 3.0,
            a[1] + (q[1] - a[1]) * 2.0 / 3.0,
        ]
    };
    let mut c = Contour::new(ring[0].at(0.0));
    for p in ring {
        c = match *p {
            Piece::Line(_, b) => c.line(b),
            Piece::Quad(a, q, b) => c.cubic(two_thirds(a, q), two_thirds(b, q), b),
            Piece::Arc { .. } => unreachable!("a font outline has no arcs"),
        };
    }
    c.close().expect("a closed outline")
}

/// "Patio", capitals 20 mm high.
fn word() -> (Vec<Vec<Piece>>, [Vec<LoopData>; 3]) {
    set("Patio", 20.0)
}

/// `text` in Inter SemiBold, capitals `size` mm high, from (20, 40): the font's outlines, and the three shapes of each.
fn set(text: &str, size: f64) -> (Vec<Vec<Piece>>, [Vec<LoopData>; 3]) {
    let origin = [20.0, 40.0];
    let poly = text_loops(
        INTER,
        0,
        text,
        TextStyle::plain(size, 0.0, Align::Left),
        origin,
        None,
    )
    .expect("text");
    // the same layout from the font itself: the height of H is the size, each letter follows the last by its advance
    let face = ttf_parser::Face::parse(INTER, 0).expect("the font");
    let cap = face
        .glyph_bounding_box(face.glyph_index('H').expect("H"))
        .expect("a box")
        .y_max as f64;
    let mut o = Outline {
        scale: size / cap,
        at: origin,
        rings: Vec::new(),
        start: origin,
        cur: origin,
    };
    for ch in text.chars() {
        let g = face.glyph_index(ch).expect("a glyph");
        face.outline_glyph(g, &mut o);
        o.at[0] += face.glyph_hor_advance(g).expect("an advance") as f64 * o.scale;
    }
    let rings: Vec<Vec<Piece>> = o.rings.into_iter().filter(|r| !r.is_empty()).collect();
    assert_eq!(rings.len(), poly.len(), "one shape per contour of the font");
    let curves = rings
        .iter()
        .map(|r| native(contour_of(r), None, Some(&poly[0])))
        .collect();
    let lifted = poly.iter().map(lifted).collect();
    (rings, [poly, lifted, curves])
}

#[test]
fn text_vcarve() {
    let (rings, v) = word();
    let r = Reference::new(&rings, 0.1);
    // today's outlines follow the font: the Text tool's own flattening, measured
    let src = source_error(&v[0], &r);
    assert!(
        src <= 0.01,
        "the text is not where the font puts it: {src:.4} mm"
    );
    let limits = [
        lim(0.002, 0.018, [539, 539]),
        lim(0.002, 0.011, [999, 999]),
        lim(0.003, 0.011, [878, 878]),
    ];
    report("text V-carve", Cut::VCarve, &v, &r, limits);
}

/// Cold generation time, paired: each variant in turn, nine rounds, the median. Printed, never asserted: a shared CI host
/// cannot hold a time.
#[test]
#[ignore = "a timing record: run in release, alone"]
fn latency() {
    let (_, e) = ellipse();
    let (_, w) = word();
    // small letters hold as many curves in fewer of today's points, and a line of text many letters
    let (_, small) = set("Patio", 6.0);
    let (_, line) = set("Robin feeder since 2026", 8.0);
    let (_, rr) = rect(8.0);
    let poly = shapes::new_rect([20.0, 20.0], [100.0, 70.0], 8.0, None);
    let rounded = [
        vec![poly.clone()],
        vec![lifted(&poly)],
        vec![native(rr, None, None)],
    ];
    println!("| fixture | units | polyline ms | lifted ms | curve ms | lifted | curve |");
    for (name, cut, v) in [
        ("rounded rectangle outside", Cut::Outside, &rounded),
        ("rounded rectangle pocket", Cut::Pocket, &rounded),
        ("ellipse outside", Cut::Outside, &e),
        ("ellipse pocket", Cut::Pocket, &e),
        ("text V-carve", Cut::VCarve, &w),
        ("text V-carve, 6 mm", Cut::VCarve, &small),
        ("text V-carve, a line, 8 mm", Cut::VCarve, &line),
    ] {
        for units in [Units::Metric, Units::Imperial] {
            let projects: Vec<ProjectData> =
                v.iter().map(|l| project(l.clone(), cut, true).0).collect();
            let mut ms = [Vec::new(), Vec::new(), Vec::new()];
            for _ in 0..9 {
                for (i, d) in projects.iter().enumerate() {
                    let t = std::time::Instant::now();
                    std::hint::black_box(generate(d, units).expect("generate"));
                    ms[i].push(t.elapsed().as_secs_f64() * 1000.0);
                }
            }
            let med = ms.map(|mut m| {
                m.sort_by(f64::total_cmp);
                m[m.len() / 2]
            });
            println!(
                "| {name} | {} | {:.2} | {:.2} | {:.2} | {:+.1} % | {:+.1} % |",
                if units == Units::Metric { "mm" } else { "inch" },
                med[0],
                med[1],
                med[2],
                (med[1] / med[0] - 1.0) * 100.0,
                (med[2] / med[0] - 1.0) * 100.0,
            );
        }
    }
}
