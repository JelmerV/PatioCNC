//! DXF import (ASCII DXF, any AutoCAD version). Reads the 2D geometry of LINE, ARC, CIRCLE, ELLIPSE,
//! LWPOLYLINE, POLYLINE, SPLINE and INSERT (block references) entities, converts it to millimetres
//! using the drawing's `$INSUNITS`, and joins loose lines and arcs that touch end to end into
//! closed or open shapes. Text, dimensions, hatches and images are skipped and reported.
//!
//! Like the SVG import the result keeps the drawing's own frame (Y up); the caller places it.
use crate::i18n::{tr, tr_f, tr_n, tr_nf};
use crate::ids::LayerId;
use crate::model::native::{NativeError, MAX_LOAD_POINTS};
use crate::shapes;
use crate::svg::{ImpLayer, Imported};
use std::collections::BTreeMap;
use std::f64::consts::TAU;

mod join;
mod native;
use join::join;

/// Curves are flattened to within this distance, in mm.
const TOL: f64 = 0.02;
/// End points closer than this (mm) count as the same point when joining.
const JOIN: f64 = 0.01;

type P = [f64; 2];
/// Affine transform: x' = a x + c y + e, y' = b x + d y + f.
#[derive(Clone, Copy)]
struct M([f64; 6]);
impl M {
    fn ap(&self, p: P) -> P {
        let m = self.0;
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    }
    /// self applied after `o`
    fn after(&self, o: &M) -> M {
        let (a, b) = (self.0, o.0);
        M([
            a[0] * b[0] + a[2] * b[1],
            a[1] * b[0] + a[3] * b[1],
            a[0] * b[2] + a[2] * b[3],
            a[1] * b[2] + a[3] * b[3],
            a[0] * b[4] + a[2] * b[5] + a[4],
            a[1] * b[4] + a[3] * b[5] + a[5],
        ])
    }
}

struct Ent {
    kind: String,
    g: Vec<(i32, String)>,
}
impl Ent {
    // numbers that are not finite or absurdly large (a damaged file) are treated as missing
    fn f(&self, code: i32) -> Option<f64> {
        self.g
            .iter()
            .find(|(c, _)| *c == code)
            .and_then(|(_, v)| v.parse::<f64>().ok())
            .filter(|v| v.abs() < 1e9)
    }
    fn s(&self, code: i32) -> Option<&str> {
        self.g
            .iter()
            .find(|(c, _)| *c == code)
            .map(|(_, v)| v.as_str())
    }
    fn all(&self, code: i32) -> Vec<f64> {
        self.g
            .iter()
            .filter(|(c, _)| *c == code)
            .filter_map(|(_, v)| v.parse::<f64>().ok())
            .filter(|v| v.abs() < 1e9)
            .collect()
    }
    fn flag(&self) -> i32 {
        self.f(70).unwrap_or(0.0) as i32
    }
}

struct Path {
    pts: Vec<P>,
    closed: bool,
    /// The path as a native contour, in the curve-keeping import only (CV2b).
    native: Option<native::Native>,
}

#[derive(Default)]
struct Doc {
    units_mm: f64,
    /// Keep curves as native contours (the opt-in curve-keeping import, CV2b).
    keep_curves: bool,
    blocks: BTreeMap<String, (P, Vec<Ent>)>,
    ents: Vec<Ent>,
    /// What the file says about its layers (TABLES section): colour, switched off or frozen, locked.
    layers: BTreeMap<String, LayerStyle>,
}

#[derive(Default, Clone, Copy)]
struct LayerStyle {
    color: Option<[u8; 3]>,
    hidden: bool,
    locked: bool,
}

/// The colour of an AutoCAD colour index, for the nine basic ones; the others (and 7, which is white or black as the
/// background asks) get none, so the usual colours are used.
fn aci_rgb(i: i32) -> Option<[u8; 3]> {
    match i.abs() {
        1 => Some([255, 0, 0]),
        2 => Some([255, 200, 0]),
        3 => Some([0, 170, 0]),
        4 => Some([0, 190, 220]),
        5 => Some([0, 0, 255]),
        6 => Some([200, 0, 200]),
        8 => Some([128, 128, 128]),
        9 => Some([192, 192, 192]),
        _ => None,
    }
}

fn parse(text: &str) -> Result<Doc, String> {
    let mut lines = text.lines();
    let mut pairs: Vec<(i32, String)> = Vec::new();
    while let (Some(c), Some(v)) = (lines.next(), lines.next()) {
        let Ok(code) = c.trim().parse::<i32>() else {
            return Err(tr("This does not look like an ASCII DXF file.").into());
        };
        pairs.push((code, v.trim().to_string()));
    }
    let mut doc = Doc {
        units_mm: 1.0,
        ..Default::default()
    };
    let mut i = 0;
    let mut section = String::new();
    let mut cur_block: Option<(String, P)> = None;
    let mut cur: Vec<Ent> = Vec::new();
    let mut insunits = 0;
    let mut measurement = 1;
    while i < pairs.len() {
        let (c, v) = (&pairs[i].0, &pairs[i].1);
        if *c == 0 && v == "SECTION" {
            section = pairs.get(i + 1).map(|p| p.1.clone()).unwrap_or_default();
            i += 2;
            continue;
        }
        if *c == 0 && v == "ENDSEC" {
            if section == "BLOCKS" {
                cur.clear();
            }
            section.clear();
            i += 1;
            continue;
        }
        if section == "HEADER" {
            if *c == 9 && v == "$INSUNITS" {
                if let Some(p) = pairs.get(i + 1) {
                    insunits = p.1.parse().unwrap_or(0);
                }
            }
            if *c == 9 && v == "$MEASUREMENT" {
                if let Some(p) = pairs.get(i + 1) {
                    measurement = p.1.parse().unwrap_or(1);
                }
            }
            i += 1;
            continue;
        }
        if section == "TABLES" && *c == 0 && v == "LAYER" {
            let mut j = i + 1;
            while j < pairs.len() && pairs[j].0 != 0 {
                j += 1;
            }
            let e = Ent {
                kind: v.clone(),
                g: pairs[i + 1..j].to_vec(),
            };
            if let Some(name) = e.s(2) {
                let aci = e.f(62).unwrap_or(7.0) as i32;
                let true_color = e
                    .f(420)
                    .map(|v| v as u32)
                    .filter(|v| v >> 24 == 0x02 || *v <= 0xff_ffff)
                    .map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8]);
                doc.layers.insert(
                    name.to_string(),
                    LayerStyle {
                        color: true_color.or_else(|| aci_rgb(aci)),
                        hidden: aci < 0 || e.flag() & 1 != 0,
                        locked: e.flag() & 4 != 0,
                    },
                );
            }
            i = j;
            continue;
        }
        if (section == "ENTITIES" || section == "BLOCKS") && *c == 0 {
            // one entity: this record up to the next code 0
            let mut j = i + 1;
            while j < pairs.len() && pairs[j].0 != 0 {
                j += 1;
            }
            let e = Ent {
                kind: v.clone(),
                g: pairs[i + 1..j].to_vec(),
            };
            if section == "BLOCKS" && e.kind == "BLOCK" {
                let name = e.s(2).unwrap_or("").to_string();
                cur_block = Some((name, [e.f(10).unwrap_or(0.0), e.f(20).unwrap_or(0.0)]));
                cur.clear();
            } else if section == "BLOCKS" && e.kind == "ENDBLK" {
                if let Some((n, base)) = cur_block.take() {
                    doc.blocks.insert(n, (base, std::mem::take(&mut cur)));
                }
            } else if section == "BLOCKS" {
                cur.push(e);
            } else {
                doc.ents.push(e);
            }
            i = j;
            continue;
        }
        i += 1;
    }
    doc.units_mm = match insunits {
        1 => 25.4,
        2 => 304.8,
        3 => 1609344.0,
        5 => 10.0,
        6 => 1000.0,
        7 => 1e6,
        8 => 25.4e-6,
        9 => 0.0254,
        10 => 914.4,
        13 => 1e-3,
        14 => 100.0,
        15 => 1e4,
        0 if measurement == 0 => 25.4, // unitless: the header's imperial/metric flag is the best hint
        _ => 1.0,
    };
    if doc.ents.is_empty() && doc.blocks.is_empty() {
        return Err(tr("The file has no drawing entities.").into());
    }
    Ok(doc)
}

fn arc_pts(c: P, r: f64, a0: f64, a1: f64, out: &mut Vec<P>) {
    // a1 > a0, counter-clockwise; includes both ends
    let step = if r > TOL {
        (2.0 * (1.0 - TOL / r).acos()).clamp(0.02, 0.5)
    } else {
        0.5
    };
    let n = (((a1 - a0) / step).ceil() as usize).clamp(1, 4000);
    for k in 0..=n {
        let a = a0 + (a1 - a0) * k as f64 / n as f64;
        out.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
    }
}

/// Polyline vertices with bulges to points. A positive bulge is a counter-clockwise arc;
/// bulge = tan(sweep / 4).
fn bulged(v: &[(P, f64)], closed: bool) -> Vec<P> {
    let mut out = Vec::new();
    let n = v.len();
    let segs = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        let (p0, b) = v[i];
        let p1 = v[(i + 1) % n].0;
        out.push(p0);
        let d = ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2)).sqrt();
        if b.abs() > 1e-9 && d > 1e-12 {
            let th = 4.0 * b.atan();
            let r = (d / (2.0 * (th / 2.0).sin())).abs();
            let mid = [(p0[0] + p1[0]) / 2.0, (p0[1] + p1[1]) / 2.0];
            let k = d / 2.0 / (th / 2.0).tan();
            let c = [
                mid[0] - (p1[1] - p0[1]) / d * k,
                mid[1] + (p1[0] - p0[0]) / d * k,
            ];
            let a0 = (p0[1] - c[1]).atan2(p0[0] - c[0]);
            let step = if r > TOL {
                (2.0 * (1.0 - TOL / r).acos()).clamp(0.02, 0.5)
            } else {
                0.5
            };
            let m = ((th.abs() / step).ceil() as usize).clamp(1, 4000);
            for j in 1..m {
                let a = a0 + th * j as f64 / m as f64;
                out.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
            }
        }
    }
    if !closed {
        if let Some(l) = v.last() {
            out.push(l.0);
        }
    }
    out
}

/// Uniform-parameter B-spline through its control points (non-rational), flattened.
fn spline_pts(degree: usize, knots: &[f64], ctrl: &[P]) -> Vec<P> {
    let n = ctrl.len();
    if n < 2 {
        return ctrl.to_vec();
    }
    let p = degree.clamp(1, n - 1);
    let knots: Vec<f64> = if knots.len() == n + p + 1 {
        knots.to_vec()
    } else {
        // clamped uniform
        (0..n + p + 1)
            .map(|i| {
                if i <= p {
                    0.0
                } else if i >= n {
                    (n - p) as f64
                } else {
                    (i - p) as f64
                }
            })
            .collect()
    };
    let (t0, t1) = (knots[p], knots[n]);
    if t1 <= t0 {
        return ctrl.to_vec();
    }
    let len: f64 = ctrl
        .windows(2)
        .map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt())
        .sum();
    // at least four steps per control point, even past 3000 (a fixed upper bound below that would panic)
    let steps = ((len / (TOL * 20.0)) as usize).clamp(n * 4, 3000.max(n * 4));
    let mut out = Vec::with_capacity(steps + 1);
    let mut k = p;
    for s in 0..=steps {
        let t = if s == steps {
            t1
        } else {
            t0 + (t1 - t0) * s as f64 / steps as f64
        };
        // find the knot span: t only grows, so the search goes on from the last span (a restart from the first made
        // a spline of many control points take quadratic time)
        while k + 1 < n && t >= knots[k + 1] {
            k += 1;
        }
        let mut d: Vec<P> = (0..=p).map(|j| ctrl[k - p + j]).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let (lo, hi) = (knots[k - p + j], knots[k + 1 + j - r]);
                let a = if hi > lo { (t - lo) / (hi - lo) } else { 0.0 };
                d[j] = [
                    (1.0 - a) * d[j - 1][0] + a * d[j][0],
                    (1.0 - a) * d[j - 1][1] + a * d[j][1],
                ];
            }
        }
        out.push(d[p]);
    }
    out
}

enum Item {
    Path(Path),
    Circle(P, f64),
}

fn flip(e: &Ent) -> bool {
    e.f(230).is_some_and(|z| z < 0.0)
}

/// `lays` holds the layer of every item of `out`; an entity on layer "0" takes the layer of the block reference that holds it.
// Recursive DXF block walker: carries the transform, recursion depth, inherited layer, and three output collectors.
#[allow(clippy::too_many_arguments)]
fn entities(
    ents: &[Ent],
    doc: &Doc,
    m: &M,
    depth: usize,
    out: &mut Vec<Item>,
    lays: &mut Vec<String>,
    inherit: &str,
    skipped: &mut BTreeMap<String, usize>,
) {
    let mut i = 0;
    while i < ents.len() {
        let (e, first, before) = (&ents[i], i, out.len());
        i += 1;
        let lay = match e.s(8) {
            Some(n) if n != "0" && !n.is_empty() => n.to_string(),
            _ => inherit.to_string(),
        };
        // mirrored extrusion (negative Z) flips X
        let mm =
            if flip(e) && matches!(e.kind.as_str(), "ARC" | "CIRCLE" | "LWPOLYLINE" | "ELLIPSE") {
                m.after(&M([-1.0, 0.0, 0.0, 1.0, 0.0, 0.0]))
            } else {
                *m
            };
        let pt = |x: &str, y: &str| -> Option<P> {
            Some([e.f(x.parse().ok()?)?, e.f(y.parse().ok()?)?])
        };
        match e.kind.as_str() {
            "LINE" => {
                if let (Some(a), Some(b)) = (pt("10", "20"), pt("11", "21")) {
                    out.push(Item::Path(Path {
                        pts: vec![m.ap(a), m.ap(b)],
                        closed: false,

                        native: None,
                    }));
                }
            }
            "CIRCLE" => {
                if let (Some(c), Some(r)) = (pt("10", "20"), e.f(40)) {
                    let c2 = mm.ap(c);
                    // a similarity (equal, perpendicular columns) keeps it a circle; anything else, a nested
                    // insert's shear included, becomes a polygon
                    let sx = (mm.0[0].powi(2) + mm.0[1].powi(2)).sqrt();
                    let sy = (mm.0[2].powi(2) + mm.0[3].powi(2)).sqrt();
                    let skew = (mm.0[0] * mm.0[2] + mm.0[1] * mm.0[3]).abs();
                    if (sx - sy).abs() < 1e-9 * sx.max(1e-12) && skew < 1e-9 * (sx * sy).max(1e-12)
                    {
                        out.push(Item::Circle(c2, r * sx));
                    } else {
                        let mut v = Vec::new();
                        arc_pts(c, r, 0.0, TAU, &mut v);
                        v.pop();
                        out.push(Item::Path(Path {
                            pts: v.into_iter().map(|p| mm.ap(p)).collect(),
                            closed: true,

                            native: None,
                        }));
                    }
                }
            }
            "ARC" => {
                if let (Some(c), Some(r), Some(a0), Some(a1)) =
                    (pt("10", "20"), e.f(40), e.f(50), e.f(51))
                {
                    // angles taken round to one turn first: adding turns to a huge angle would never get past it
                    let (a0, mut a1) = (
                        a0.to_radians().rem_euclid(TAU),
                        a1.to_radians().rem_euclid(TAU),
                    );
                    if a1 <= a0 {
                        a1 += TAU;
                    }
                    let mut v = Vec::new();
                    arc_pts(c, r, a0, a1, &mut v);
                    out.push(Item::Path(Path {
                        pts: v.into_iter().map(|p| mm.ap(p)).collect(),
                        closed: false,

                        native: None,
                    }));
                }
            }
            "ELLIPSE" => {
                if let (Some(c), Some(ax), Some(ratio)) = (pt("10", "20"), pt("11", "21"), e.f(40))
                {
                    let (t0, t1) = (e.f(41).unwrap_or(0.0), e.f(42).unwrap_or(TAU));
                    // a whole turn stays a whole turn; otherwise both ends are taken round to one turn
                    let (t0, mut t1) = if (t1 - t0 - TAU).abs() < 1e-9 {
                        (t0.rem_euclid(TAU), t0.rem_euclid(TAU) + TAU)
                    } else {
                        (t0.rem_euclid(TAU), t1.rem_euclid(TAU))
                    };
                    if t1 <= t0 {
                        t1 += TAU;
                    }
                    let full = (t1 - t0 - TAU).abs() < 1e-6;
                    let a = (ax[0] * ax[0] + ax[1] * ax[1]).sqrt();
                    let n = (((a * (t1 - t0)) / (TOL * 10.0)) as usize).clamp(24, 4000);
                    let mut v: Vec<P> = (0..=n)
                        .map(|k| {
                            let t = t0 + (t1 - t0) * k as f64 / n as f64;
                            let (x, y) = (t.cos(), ratio * t.sin());
                            // major axis (ax) and minor axis (ratio * perpendicular)
                            mm.ap([c[0] + ax[0] * x - ax[1] * y, c[1] + ax[1] * x + ax[0] * y])
                        })
                        .collect();
                    if full {
                        v.pop();
                    }
                    out.push(Item::Path(Path {
                        pts: v,
                        closed: full,

                        native: None,
                    }));
                }
            }
            "LWPOLYLINE" => {
                let v = native::lw_vertices(e);
                let closed = e.flag() & 1 != 0;
                if v.len() >= 2 {
                    out.push(Item::Path(Path {
                        pts: bulged(&v, closed).into_iter().map(|p| mm.ap(p)).collect(),
                        closed,

                        native: None,
                    }));
                }
            }
            "POLYLINE" => {
                let mut v: Vec<(P, f64)> = Vec::new();
                while i < ents.len() && ents[i].kind != "SEQEND" {
                    let vt = &ents[i];
                    i += 1;
                    if vt.kind == "VERTEX" && vt.flag() & (16 | 64 | 128) == 0 {
                        if let (Some(x), Some(y)) = (vt.f(10), vt.f(20)) {
                            v.push(([x, y], vt.f(42).unwrap_or(0.0)));
                        }
                    }
                }
                i += 1; // SEQEND
                let fl = e.flag();
                if fl & (16 | 64) != 0 {
                    *skipped.entry("3D mesh".into()).or_default() += 1;
                } else if v.len() >= 2 {
                    let closed = fl & 1 != 0;
                    out.push(Item::Path(Path {
                        pts: bulged(&v, closed).into_iter().map(|p| mm.ap(p)).collect(),
                        closed,

                        native: None,
                    }));
                }
            }
            "SPLINE" => {
                let fl = e.flag();
                let xs: Vec<f64> = e.all(10);
                let ys: Vec<f64> = e.all(20);
                let ctrl: Vec<P> = xs.iter().zip(&ys).map(|(a, b)| [*a, *b]).collect();
                let fx = e.all(11);
                let fy = e.all(21);
                let fit: Vec<P> = fx.iter().zip(&fy).map(|(a, b)| [*a, *b]).collect();
                let pts = if ctrl.len() >= 2 {
                    spline_pts(e.f(71).unwrap_or(3.0) as usize, &e.all(40), &ctrl)
                } else {
                    fit
                };
                let closed = fl & 1 != 0;
                if pts.len() >= 2 {
                    out.push(Item::Path(Path {
                        pts: pts.into_iter().map(|p| m.ap(p)).collect(),
                        closed,

                        native: None,
                    }));
                }
            }
            "INSERT" => {
                let Some((base, ents2)) = e.s(2).and_then(|n| doc.blocks.get(n)) else {
                    continue;
                };
                if depth >= 8 {
                    continue;
                }
                let (sx, sy) = (e.f(41).unwrap_or(1.0), e.f(42).unwrap_or(1.0));
                let rot = e.f(50).unwrap_or(0.0).to_radians();
                let (ix, iy) = (e.f(10).unwrap_or(0.0), e.f(20).unwrap_or(0.0));
                let (cs, sn) = (rot.cos(), rot.sin());
                // translate(-base), scale, rotate, translate(insert point)
                let t_base = M([1.0, 0.0, 0.0, 1.0, -base[0], -base[1]]);
                let sc = M([sx, 0.0, 0.0, sy, 0.0, 0.0]);
                let ro = M([cs, sn, -sn, cs, 0.0, 0.0]);
                let tr = M([1.0, 0.0, 0.0, 1.0, ix, iy]);
                let local = tr.after(&ro).after(&sc).after(&t_base);
                entities(
                    ents2,
                    doc,
                    &m.after(&local),
                    depth + 1,
                    out,
                    lays,
                    if lay == "0" { inherit } else { &lay },
                    skipped,
                );
            }
            "SEQEND" | "VERTEX" | "ATTRIB" | "ENDBLK" => {}
            other => {
                *skipped.entry(other.to_string()).or_default() += 1;
            }
        }
        // the curve-keeping import gives the path just made its native form, from the same entity and transform
        if doc.keep_curves && e.kind != "INSERT" && out.len() == before + 1 {
            if let Some(Item::Path(p)) = out.last_mut() {
                p.native = native::piece(&ents[first..i.min(ents.len())], &mm);
            }
        }
        while lays.len() < out.len() {
            lays.push(lay.clone());
        }
    }
}

/// The DXF import as before the curve-keeping import: every curve becomes a polyline. The app's import goes through
/// [`crate::imports`], whose options keep curves by default.
pub fn import(data: &[u8]) -> Result<Imported, String> {
    import_with(data, false)
}

/// The DXF import; with `keep_curves`, lines, arcs, bulges, ellipses and supported splines are kept as native contours
/// (CV2b; the app's default since CV4b). What cannot be kept exactly stays a polyline and is named in the warnings.
pub fn import_with(data: &[u8], keep_curves: bool) -> Result<Imported, String> {
    import_limited(data, keep_curves, MAX_LOAD_POINTS)
}

/// The refusal of a drawing whose kept curves need more points than a project can hold (the maintainer's point budget
/// rule of 19 December): refused whole, so which curves are kept never depends on their order in the file.
pub(crate) fn too_many() -> String {
    tr("The drawing's curves need more points than a project can hold. Import it without keeping curves.").into()
}

/// The smallest approximation bound (mm) the import reports: the warning shows four decimals.
const REPORT_MM: f64 = 0.0001;

/// [`import_with`] refusing a drawing whose kept curves need more than `max_points` derived points.
fn import_limited(data: &[u8], keep_curves: bool, max_points: usize) -> Result<Imported, String> {
    if data.starts_with(b"AutoCAD Binary DXF") {
        return Err(
            tr("Binary DXF files are not supported; save the drawing as ASCII DXF.").into(),
        );
    }
    let text = String::from_utf8_lossy(data);
    let mut doc = parse(&text).map_err(|e| tr_f("Could not read DXF: {e}", &[("e", &e)]))?;
    doc.keep_curves = keep_curves;
    let k = doc.units_mm;
    let mut items = Vec::new();
    let mut lays: Vec<String> = Vec::new();
    let mut skipped = BTreeMap::new();
    entities(
        &doc.ents,
        &doc,
        &M([k, 0.0, 0.0, k, 0.0, 0.0]),
        0,
        &mut items,
        &mut lays,
        "0",
        &mut skipped,
    );

    // the layers in use, in the order they first appear; layer "0" is the project's first layer (nothing to name)
    let mut names: Vec<String> = Vec::new();
    let mut lay_of = |name: &str| -> Option<LayerId> {
        if name == "0" {
            return None;
        }
        let i = names.iter().position(|n| n == name).unwrap_or_else(|| {
            names.push(name.to_string());
            names.len() - 1
        });
        Some(LayerId::from_wire(i as i64 + 1))
    };
    for l in &lays {
        lay_of(l);
    } // numbered in the order the file uses them
    let mut by_layer: BTreeMap<String, Vec<Path>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut loops = Vec::new();
    // the curve-keeping import: what stayed a polyline and why, and the largest approximation bound kept
    let mut lost: BTreeMap<native::Lost, usize> = BTreeMap::new();
    let (mut approx, mut worst, mut total) = (0usize, 0.0f64, 0usize);
    for (it, lay) in items.into_iter().zip(lays) {
        match it {
            Item::Circle(c, r) => {
                if r > 1e-6 {
                    let mut l = shapes::new_circle(c, r, None);
                    l.lay = lay_of(&lay);
                    // with curves kept, the exact circle, two half arcs as the Circle tool draws it (native curves CV4b):
                    // Bore and Drill know it as they know the legacy circle, which it stays otherwise
                    if doc.keep_curves {
                        let kept = crate::curve::Contour::circle_of(c, r)
                            .map_err(|_| NativeError::Geometry(String::new()))
                            .and_then(|k| l.set_native(k, None));
                        match kept {
                            Ok(()) => {
                                total += l.native().map_or(0, |n| n.cost());
                                if total > max_points {
                                    return Err(too_many());
                                }
                            }
                            Err(NativeError::TooManyPoints) => {
                                *lost.entry(native::Lost::TooManyPoints).or_default() += 1
                            }
                            Err(_) => *lost.entry(native::Lost::Geometry).or_default() += 1,
                        }
                    }
                    loops.push(l);
                }
            }
            Item::Path(p) => {
                if !by_layer.contains_key(&lay) {
                    order.push(lay.clone());
                }
                by_layer.entry(lay).or_default().push(p);
            }
        }
    }
    // lines and arcs are joined into outlines within their layer only
    let mut twice = 0;
    {
        for lay in order {
            let id = lay_of(&lay);
            let (paths, n) = join(by_layer.remove(&lay).unwrap_or_default());
            twice += n;
            for p in paths {
                let Some(mut l) = shapes::new_poly(&p.pts, p.closed, None) else {
                    continue;
                };
                l.lay = id;
                let why = match p.native {
                    Some(native::Native::Kept { c, ce }) => {
                        match l.set_native(c, (ce > 0.0).then_some(ce)) {
                            Ok(()) => {
                                total += l.native().map_or(0, |n| n.cost());
                                // refused as soon as it is known, so a small file cannot make the import derive and
                                // hold far more points than the refusal allows (each shape is capped on its own)
                                if total > max_points {
                                    return Err(too_many());
                                }
                                // a bound below what the warning can show is rounding of the file's numbers
                                if ce >= REPORT_MM {
                                    approx += 1;
                                    worst = worst.max(ce);
                                }
                                None
                            }
                            Err(NativeError::TooManyPoints) => Some(native::Lost::TooManyPoints),
                            Err(_) => Some(native::Lost::Geometry),
                        }
                    }
                    Some(native::Native::Lost(why)) => Some(why),
                    Some(native::Native::Empty) => Some(native::Lost::Geometry),
                    None => None,
                };
                if let Some(why) = why {
                    *lost.entry(why).or_default() += 1;
                }
                loops.push(l);
            }
        }
    }
    let layers: Vec<ImpLayer> = names
        .iter()
        .map(|n| {
            let st = doc.layers.get(n).copied().unwrap_or_default();
            ImpLayer {
                name: n.clone(),
                color: st.color,
                hidden: st.hidden,
                locked: st.locked,
            }
        })
        .collect();
    let mut warnings = Vec::new();
    if !skipped.is_empty() {
        let list: Vec<String> = skipped.iter().map(|(k, n)| format!("{n} {k}")).collect();
        warnings.push(format!(
            "Skipped entities that cannot be cut: {}.",
            list.join(", ")
        ));
    }
    if twice > 0 {
        warnings.push(tr_n(
            twice as u64,
            "{n} line or curve was drawn twice in the file: it was imported once.",
            "{n} lines or curves were drawn twice in the file: each was imported once.",
        ));
    }
    if !lost.is_empty() {
        let list: Vec<String> = lost
            .iter()
            .map(|(why, n)| format!("{} ({n})", why.label()))
            .collect();
        warnings.push(tr_f(
            "Imported as polylines, since their curves cannot be kept exactly: {list}.",
            &[("list", &list.join(", "))],
        ));
    }
    if approx > 0 {
        let tol = format!("{worst:.4}");
        warnings.push(tr_nf(
            approx as u64,
            "{n} shape keeps its curves within {tol} mm of the drawing: ellipses and arcs under an uneven scale became cubic curves, and ends that nearly met were joined.",
            "{n} shapes keep their curves within {tol} mm of the drawing: ellipses and arcs under an uneven scale became cubic curves, and ends that nearly met were joined.",
            &[("tol", &tol)],
        ));
    }
    if loops.is_empty() {
        warnings.push("The DXF contains no 2D outlines.".into());
    }
    let (w, h) = match shapes::bbox_many(loops.iter()) {
        Some(b) => (b[2] - b[0], b[3] - b[1]),
        None => (0.0, 0.0),
    };
    Ok(Imported {
        loops,
        width_mm: w,
        height_mm: h,
        warnings,
        layers,
    })
}

#[cfg(test)]
mod tests;
