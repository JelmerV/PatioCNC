//! SVG import. Parsing, style/units/transform resolution and text-to-outline conversion are done
//! by `usvg`; this module flattens the resulting paths into polylines (loops) in millimetres.
//!
//! The result uses the SVG page as the coordinate frame with the origin at its lower-left corner
//! (Y up, like the editor); the caller decides where to place it.
use crate::i18n::tr_f;
use crate::ids::LayerId;
use crate::model::LoopData;
use usvg::tiny_skia_path::{PathSegment, Point};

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

pub fn import(data: &[u8]) -> Result<Imported, String> {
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
    let h_px = tree.size().height() as f64;
    let mut ctx = Ctx {
        h_px,
        loops: vec![],
        images: 0,
        named: inkscape_layers(data),
        layers: vec![],
        cur: None,
    };
    walk(tree.root(), &mut ctx);
    let mut warnings = vec![];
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
}

/// The layers an Inkscape file names: groups with `inkscape:groupmode="layer"`, by id and label (the id when there is no label).
fn inkscape_layers(data: &[u8]) -> Vec<(String, String)> {
    const NS: &str = "http://www.inkscape.org/namespaces/inkscape";
    let Ok(text) = std::str::from_utf8(data) else {
        return vec![];
    };
    let Ok(doc) = usvg::roxmltree::Document::parse_with_options(
        text,
        usvg::roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    ) else {
        return vec![];
    };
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
                add_path(&path, ctx.h_px, PX_MM, false, &mut ctx.loops);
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

/// Flatten a top-left-origin path using the source format's physical scale.
pub(crate) fn add_path(
    path: &usvg::tiny_skia_path::Path,
    h: f64,
    mm_per_unit: f64,
    close_subpaths: bool,
    loops: &mut Vec<LoopData>,
) {
    let to_mm = |p: Point| [p.x as f64 * mm_per_unit, (h - p.y as f64) * mm_per_unit];
    let mut cur: Vec<[f64; 2]> = vec![];
    let flush = |cur: &mut Vec<[f64; 2]>, closed: bool, loops: &mut Vec<LoopData>| {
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
            ug: None,
            lay: None,
            fj: None,
            pts: pts
                .iter()
                .flat_map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
                .collect(),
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::bbox;

    fn bb(l: &LoopData) -> [f64; 4] {
        bbox(l).unwrap()
    }

    #[test]
    fn rect_in_mm_with_y_flip() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <rect x="10" y="5" width="30" height="20"/></svg>"#;
        let r = import(svg.as_bytes()).unwrap();
        assert!((r.width_mm - 100.0).abs() < 0.01 && (r.height_mm - 60.0).abs() < 0.01);
        assert_eq!(r.loops.len(), 1);
        assert!(r.loops[0].closed());
        let b = bb(&r.loops[0]);
        // SVG y=5..25 from the top of a 60 mm page -> 35..55 from the bottom
        for (a, e) in b.iter().zip([10.0, 35.0, 40.0, 55.0]) {
            assert!((a - e).abs() < 0.01, "{b:?}");
        }
    }

    #[test]
    fn only_a_round_outline_becomes_a_circle() {
        // an ellipse, a rounded square, a square and a 12-sided polygon stay outlines
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="50mm" viewBox="0 0 200 50">
            <ellipse cx="20" cy="20" rx="10" ry="9.9"/>
            <rect x="40" y="10" width="20" height="20" rx="8"/>
            <rect x="70" y="10" width="20" height="20"/>
            <polygon points="130,20 128.66,25 125,28.66 120,30 115,28.66 111.34,25 110,20 111.34,15 115,11.34 120,10 125,11.34 128.66,15"/>
            <circle cx="160" cy="20" r="0.5"/></svg>"#;
        let r = import(svg.as_bytes()).unwrap();
        let round: Vec<bool> = r.loops.iter().map(crate::shapes::is_circle).collect();
        assert_eq!(round, [false, false, false, false, true]);
    }

    #[test]
    fn circle_and_transform() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="50mm" viewBox="0 0 50 50">
            <g transform="translate(10,10) scale(2)"><circle cx="5" cy="5" r="5"/></g></svg>"#;
        let r = import(svg.as_bytes()).unwrap();
        let b = bb(&r.loops[0]);
        assert!(
            (b[2] - b[0] - 20.0).abs() < 0.05 && (b[3] - b[1] - 20.0).abs() < 0.05,
            "{b:?}"
        );
        assert!(r.loops[0].pts.len() / 2 > 40);
        // it is a circle of the app (Bore cuts it), exactly round
        assert!(crate::shapes::is_circle(&r.loops[0]));
        let (c, rad) = crate::shapes::fit_circle(&r.loops[0].pts, 0.002).unwrap();
        assert!(
            (rad - 10.0).abs() < 0.005 && (c[0] - 20.0).abs() < 0.005,
            "{c:?} {rad}"
        );
    }

    #[test]
    fn curves_open_paths_and_subpaths() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
            <path d="M10 10 C 30 0, 50 0, 70 10 S 90 40, 70 60 Z M20 20 L 40 20 L 40 40"/>
            <path d="M0 90 L 50 90" stroke="black" fill="none"/></svg>"#;
        let r = import(svg.as_bytes()).unwrap();
        assert_eq!(r.loops.len(), 3);
        assert_eq!(r.loops.iter().filter(|l| l.closed()).count(), 1);
        assert!(r.loops.iter().any(|l| !l.closed() && l.pts.len() == 6));
    }

    #[test]
    fn pixel_units_use_96_dpi() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><rect width="96" height="96"/></svg>"#;
        let r = import(svg.as_bytes()).unwrap();
        assert!((r.width_mm - 25.4).abs() < 0.01);
        let b = bb(&r.loops[0]);
        assert!((b[2] - b[0] - 25.4).abs() < 0.01);
    }

    #[test]
    fn bad_input_is_an_error() {
        assert!(import(b"not an svg").is_err());
    }

    #[test]
    fn imported_shapes_can_be_cut() {
        use crate::{generate, shapes, Units};
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
            <rect x="5" y="5" width="50" height="30" rx="6"/><circle cx="30" cy="20" r="6"/></svg>"#;
        let r = import(svg.as_bytes()).unwrap();
        let mut p = shapes::blank_project();
        p.data.ops.push(crate::model::Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p: shapes::default_op_params(&p.data.tools[1].id.clone()),
        });
        p.data.act = crate::ids::OperationId::from_wire(1);
        p.data.oid = 1;
        for mut l in r.loops {
            l.set_operation(crate::ids::OperationId::from_wire(1));
            p.data.loops.push(l);
        }
        crate::ids::normalize(&mut p.data);
        let out = generate(&p.data, Units::Metric).unwrap();
        assert!(out.cut_len_mm > 100.0);
    }

    #[test]
    fn inkscape_layers_are_named_and_the_rest_has_none() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="100mm" height="60mm" viewBox="0 0 100 60">
            <rect x="0" y="0" width="5" height="5"/>
            <g id="layer1" inkscape:groupmode="layer" inkscape:label="Frame"><rect x="10" y="5" width="30" height="20"/><circle cx="50" cy="30" r="4"/></g>
            <g id="layer2" inkscape:groupmode="layer" inkscape:label="Holes"><circle cx="20" cy="40" r="3"/></g>
            <g id="plain"><rect x="60" y="5" width="10" height="10"/></g></svg>"#;
        let r = import(svg.as_bytes()).unwrap();
        assert_eq!(
            r.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["Frame", "Holes"]
        );
        assert_eq!(r.loops.len(), 5);
        assert_eq!(
            r.loops
                .iter()
                .filter(|l| l.lay == Some(LayerId::from_wire(1)))
                .count(),
            2
        );
        assert_eq!(
            r.loops
                .iter()
                .filter(|l| l.lay == Some(LayerId::from_wire(2)))
                .count(),
            1
        );
        assert_eq!(
            r.loops.iter().filter(|l| l.lay.is_none()).count(),
            2,
            "outside any layer, and in a group that is not a layer"
        );
    }

    #[test]
    fn an_svg_without_layers_has_no_layers() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm"><g id="a"><rect width="5" height="5"/></g></svg>"#;
        let r = import(svg.as_bytes()).unwrap();
        assert!(r.layers.is_empty() && r.loops.iter().all(|l| l.lay.is_none()));
    }
}
