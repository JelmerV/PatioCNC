//! SVG import. Parsing, style/units/transform resolution and text-to-outline conversion are done
//! by `usvg`; this module flattens the resulting paths into polylines (loops) in millimetres. The curve-keeping import
//! (the app's default since CV4b, through `imports::Options`) also gives each path its native contour: see [`native`].
//!
//! The result uses the SVG page as the coordinate frame with the origin at its lower-left corner
//! (Y up, like the editor); the caller decides where to place it.
use crate::i18n::{tr, tr_f, tr_nf};
use crate::ids::LayerId;
use crate::model::native::MAX_LOAD_POINTS;
use crate::model::{LoopData, Points};
use usvg::tiny_skia_path::{PathSegment, Point};

mod native;

const PX_MM: f64 = 25.4 / 96.0; // usvg resolves every unit to CSS pixels (96 dpi)
const S: f64 = 1000.0;

/// A layer found in an imported file. The shapes of the file point to it with `lay`, counting from 1 (the first layer of
/// this list is 1); the caller turns that into the project's own layer numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpLayer {
    pub name: String,
    pub color: Option<[u8; 3]>,
    pub hidden: bool,
    pub locked: bool,
}

pub struct Imported {
    pub loops: Vec<LoopData>,
    pub layers: Vec<ImpLayer>,
    pub width_mm: f64,
    pub height_mm: f64,
    pub warnings: Vec<String>,
}

/// The SVG import as before the curve-keeping import: every path becomes polylines. The app's import goes through
/// [`crate::imports`], whose options keep curves by default.
pub fn import(data: &[u8]) -> Result<Imported, String> {
    import_with(data, false)
}

/// [`import`], keeping each path's curves as a native contour when `keep_curves` (cubics and lines as drawn, arcs that
/// usvg turned into cubics back as arcs where that is sure) and naming what stayed a polyline.
pub fn import_with(data: &[u8], keep_curves: bool) -> Result<Imported, String> {
    import_limited(data, keep_curves, MAX_LOAD_POINTS)
}

/// A bound below this (mm) is not reported: the f32 rounding of the file's numbers.
const REPORT_MM: f64 = 0.0001;

/// [`import_with`] refusing a drawing whose kept curves need more than `max_points` derived points.
fn import_limited(data: &[u8], keep_curves: bool, max_points: usize) -> Result<Imported, String> {
    let mut opt = usvg::Options::default();
    // Reading every installed font takes a while (seconds on a machine with thousands of them), and only text needs
    // them: load them when the file has text, and once per run.
    if data.windows(5).any(|w| w == b"<text") {
        static FONTS: std::sync::OnceLock<std::sync::Arc<usvg::fontdb::Database>> =
            std::sync::OnceLock::new();
        opt.fontdb = FONTS
            .get_or_init(|| {
                let mut db = usvg::fontdb::Database::new();
                db.load_system_fonts();
                std::sync::Arc::new(db)
            })
            .clone();
    }
    let tree = usvg::Tree::from_data(data, &opt)
        .map_err(|e| tr_f("Could not read SVG: {e}", &[("e", &e)]))?;
    let xml = std::str::from_utf8(data).ok().and_then(|text| {
        usvg::roxmltree::Document::parse_with_options(
            text,
            usvg::roxmltree::ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        )
        .ok()
    });
    let h_px = tree.size().height() as f64;
    let mut ctx = Ctx {
        h_px,
        loops: vec![],
        images: 0,
        named: xml.as_ref().map(inkscape_layers).unwrap_or_default(),
        layers: vec![],
        cur: None,
        keep: keep_curves.then(|| Keep {
            src: native::Sources::scan_doc(xml.as_ref()),
            max_points,
            ..Keep::default()
        }),
    };
    walk(tree.root(), &mut ctx);
    let mut warnings = vec![];
    if let Some(k) = &ctx.keep {
        if k.refused {
            return Err(crate::dxf::too_many());
        }
        if k.lost > 0 {
            warnings.push(tr_nf(
                k.lost as u64,
                "{n} shape was imported as a polyline, since its curves cannot be kept: {why}.",
                "{n} shapes were imported as polylines, since their curves cannot be kept: {why}.",
                &[(
                    "why",
                    &tr("out of range, degenerate or needing too many points"),
                )],
            ));
        }
        if k.approx > 0 {
            let tol = format!("{:.4}", k.worst);
            warnings.push(tr_nf(
                k.approx as u64,
                "{n} shape keeps its curves within {tol} mm of the drawing: the SVG reader turns arcs, circles and ellipses into cubic curves, and not every one could be turned back exactly.",
                "{n} shapes keep their curves within {tol} mm of the drawing: the SVG reader turns arcs, circles and ellipses into cubic curves, and not every one could be turned back exactly.",
                &[("tol", &tol)],
            ));
        }
    }
    if ctx.images > 0 {
        warnings.push(format!(
            "{} embedded image(s) were ignored (only vector shapes can be cut).",
            ctx.images
        ));
    }
    if ctx.loops.is_empty() {
        warnings.push("The SVG contains no vector outlines.".into());
    }
    Ok(Imported {
        loops: ctx.loops,
        layers: ctx.layers,
        width_mm: tree.size().width() as f64 * PX_MM,
        height_mm: h_px * PX_MM,
        warnings,
    })
}

struct Ctx {
    h_px: f64,
    loops: Vec<LoopData>,
    images: usize,
    /// Inkscape layers of the file: the id of the group and the name of the layer.
    named: Vec<(String, String)>,
    layers: Vec<ImpLayer>,
    /// The layer the shapes being read belong to (a number of `layers`, from 1).
    cur: Option<LayerId>,
    /// The curve-keeping import's state, when it is on.
    keep: Option<Keep>,
}

/// What the curve-keeping import has kept so far.
#[derive(Default)]
struct Keep {
    src: native::Sources,
    max_points: usize,
    /// Derived points of every kept contour.
    total: usize,
    /// Over `max_points`: the import is refused, and nothing more is derived.
    refused: bool,
    /// Shapes that stayed polylines.
    lost: usize,
    /// Shapes kept within a bound worth reporting, and the largest such bound.
    approx: usize,
    worst: f64,
}

/// The layers an Inkscape file names: groups with `inkscape:groupmode="layer"`, by id and label (the id when there is no label).
fn inkscape_layers(doc: &usvg::roxmltree::Document<'_>) -> Vec<(String, String)> {
    const NS: &str = "http://www.inkscape.org/namespaces/inkscape";
    doc.descendants()
        .filter(|n| n.is_element() && n.attribute((NS, "groupmode")) == Some("layer"))
        .filter_map(|n| {
            let id = n.attribute("id")?.to_string();
            let name = n
                .attribute((NS, "label"))
                .filter(|l| !l.trim().is_empty())
                .unwrap_or(&id)
                .trim()
                .to_string();
            Some((id, name))
        })
        .collect()
}

fn walk(g: &usvg::Group, ctx: &mut Ctx) {
    for n in g.children() {
        match n {
            usvg::Node::Group(g) => {
                // a layer of the file: its shapes (and those of the layers inside it, which take their own) are on it
                let outer = ctx.cur;
                if let Some((_, name)) = ctx
                    .named
                    .iter()
                    .find(|(id, _)| !id.is_empty() && id == g.id())
                {
                    let name = name.clone();
                    let i = ctx
                        .layers
                        .iter()
                        .position(|l| l.name == name)
                        .unwrap_or_else(|| {
                            ctx.layers.push(ImpLayer {
                                name,
                                color: None,
                                hidden: false,
                                locked: false,
                            });
                            ctx.layers.len() - 1
                        });
                    ctx.cur = Some(LayerId::from_wire(i as i64 + 1));
                }
                walk(g, ctx);
                ctx.cur = outer;
            }
            usvg::Node::Path(p) => {
                if !p.is_visible() {
                    continue;
                }
                let Some(path) = p.data().clone().transform(p.abs_transform()) else {
                    continue;
                };
                let start = ctx.loops.len();
                let flushes = add_path(&path, ctx.h_px, PX_MM, false, &mut ctx.loops);
                keep_curves(p, &flushes, ctx);
                let cur = ctx.cur;
                for l in &mut ctx.loops[start..] {
                    l.lay = cur;
                }
            }
            usvg::Node::Text(t) => walk(t.flattened(), ctx),
            usvg::Node::Image(_) => ctx.images += 1,
        }
    }
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn steps(len_mm: f64) -> usize {
    ((len_mm / 0.25).ceil() as usize).clamp(2, 400)
}

/// Add the polylines of `path`, flattening a top-left-origin path at the source format's physical scale. For each subpath
/// (each flush of points read), the index of the loop it became, if any, in order: the curve-keeping import matches them
/// with the native subpaths.
pub(crate) fn add_path(
    path: &usvg::tiny_skia_path::Path,
    h: f64,
    mm_per_unit: f64,
    close_subpaths: bool,
    loops: &mut Vec<LoopData>,
) -> Vec<Option<usize>> {
    let to_mm = |p: Point| [p.x as f64 * mm_per_unit, (h - p.y as f64) * mm_per_unit];
    let mut cur: Vec<[f64; 2]> = vec![];
    let mut flushes = vec![];
    let mut flush = |cur: &mut Vec<[f64; 2]>, closed: bool, loops: &mut Vec<LoopData>| {
        if cur.is_empty() {
            return;
        }
        flushes.push(Some(loops.len()));
        let mut pts: Vec<[f64; 2]> = vec![];
        for p in cur.drain(..) {
            if pts.last().is_none_or(|q| dist(*q, p) > 1e-4) {
                pts.push(p);
            }
        }
        let mut closed = closed;
        // an open path that ends where it starts is a closed shape
        if pts.len() > 2 && dist(pts[0], pts[pts.len() - 1]) < 1e-3 {
            pts.pop();
            closed = true;
        }
        if closed && pts.len() > 1 && dist(pts[0], pts[pts.len() - 1]) < 1e-4 {
            pts.pop();
        }
        if pts.len() < 2 || (closed && pts.len() < 3) {
            if let Some(f) = flushes.last_mut() {
                *f = None;
            }
            return;
        }
        // a circle arrives as Bézier curves: it becomes a circle of the app, which Bore and Drill know as one
        if let Some((c, r)) = closed.then(|| crate::shapes::drawn_circle(&pts)).flatten() {
            loops.push(crate::shapes::new_circle(c, r, None));
            return;
        }
        loops.push(LoopData {
            c: closed as u8,
            ops: vec![],
            rc: None,
            cr: None,
            el: None,
            pt: None,
            grp: None,
            lay: None,
            fj: None,
            pts: Points::new(
                pts.iter()
                    .flat_map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
                    .collect(),
            ),
            ..Default::default()
        });
    };
    let mut last = [0.0, 0.0];
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                flush(&mut cur, close_subpaths, loops);
                last = to_mm(p);
                cur.push(last);
            }
            PathSegment::LineTo(p) => {
                last = to_mm(p);
                cur.push(last);
            }
            PathSegment::QuadTo(c, p) => {
                let (c, p) = (to_mm(c), to_mm(p));
                let n = steps(dist(last, c) + dist(c, p));
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    let u = 1.0 - t;
                    cur.push([
                        u * u * last[0] + 2.0 * u * t * c[0] + t * t * p[0],
                        u * u * last[1] + 2.0 * u * t * c[1] + t * t * p[1],
                    ]);
                }
                last = p;
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let (c1, c2, p) = (to_mm(c1), to_mm(c2), to_mm(p));
                let n = steps(dist(last, c1) + dist(c1, c2) + dist(c2, p));
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    cur.push([
                        a * last[0] + b * c1[0] + c * c2[0] + d * p[0],
                        a * last[1] + b * c1[1] + c * c2[1] + d * p[1],
                    ]);
                }
                last = p;
            }
            PathSegment::Close => {
                flush(&mut cur, true, loops);
            }
        }
    }
    flush(&mut cur, close_subpaths, loops);
    flushes
}

/// Give the loops `path` became their native contours, when the curve-keeping import is on. A circle that became a
/// circle of the app becomes the exact circle when usvg's cubics are its arcs again, and stays the app's circle otherwise.
fn keep_curves(path: &usvg::Path, flushes: &[Option<usize>], ctx: &mut Ctx) {
    let Some(k) = ctx.keep.as_mut() else {
        return;
    };
    if k.refused {
        return;
    }
    let to = native::ToMm::new(path.abs_transform(), ctx.h_px);
    let subs = native::subpaths(path.data(), &to, k.src.of(path.id()));
    let made = flushes.iter().flatten().count();
    if subs.len() != flushes.len() {
        // the two readings disagree on the subpaths: keep the polylines
        k.lost += made;
        return;
    }
    for ((s, _), f) in subs.into_iter().zip(flushes) {
        let Some(l) = f.and_then(|i| ctx.loops.get_mut(i)) else {
            continue;
        };
        let closed = l.closed();
        let read = native::finish(s, closed);
        // a round outline the polyline walk made a circle of the app becomes the exact circle when its arcs are one
        // (native curves CV4b), as the Circle tool draws it; otherwise it stays that circle, which Bore and Drill know
        let read = match (l.cr.is_some(), read) {
            (false, r) => r,
            (true, Ok((c, ce, approx))) => match native::as_circle(&c) {
                Some((k, off)) => Ok((k, ce + off, approx + off)),
                None => continue,
            },
            (true, Err(_)) => continue,
        };
        let kept = read.map_err(|_| ()).and_then(|(c, ce, approx)| {
            l.set_native(c, (ce > 0.0).then_some(ce)).map_err(|_| ())?;
            Ok(approx)
        });
        match kept {
            Ok(approx) => {
                k.total += l.native().map_or(0, |n| n.cost());
                if k.total > k.max_points {
                    k.refused = true;
                    return;
                }
                if approx >= REPORT_MM {
                    k.approx += 1;
                    k.worst = k.worst.max(approx);
                }
            }
            Err(_) => k.lost += 1,
        }
    }
}

#[cfg(test)]
mod tests;
