//! A picture of the seated pair, cut straight down through the place where it touches first: the pocket's wood below, the plug's
//! above, and what is between them.
use super::seat::{Fit, Pair};
use super::surface::{seg_dist, P2};

/// The nearest point of the drawn lines to `p`.
fn nearest(outline: &[Vec<P2>], p: P2) -> P2 {
    let mut best = (f64::INFINITY, p);
    for l in outline {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            let d = seg_dist(p, a, b);
            if d < best.0 {
                let (x, y) = (b[0] - a[0], b[1] - a[1]);
                let l2 = x * x + y * y;
                let t = if l2 > 0.0 {
                    (((p[0] - a[0]) * x + (p[1] - a[1]) * y) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                best = (d, [a[0] + t * x, a[1] + t * y]);
            }
        }
    }
    best.1
}

/// The line the picture is cut along: through the first touch and square to the nearest wall, `half` mm to each side of it.
pub fn cut_line(pair: &Pair, fit: &Fit, half: f64) -> (P2, P2) {
    let t = [fit.touch[0], fit.touch[1]];
    let n = nearest(pair.outline, t);
    let (mut x, mut y) = (n[0] - t[0], n[1] - t[1]);
    let len = x.hypot(y);
    if len < 1e-6 {
        (x, y) = (1.0, 0.0);
    } else {
        (x, y) = (x / len, y / len);
    }
    (
        [t[0] - half * x, t[1] - half * y],
        [t[0] + half * x, t[1] + half * y],
    )
}

/// The section from `a` to `b` as an SVG, `scale` pixels to the millimetre.
pub fn svg(pair: &Pair, fit: &Fit, a: P2, b: P2, title: &str, scale: f64) -> String {
    let sec = pair.section(fit, a, b, 1600);
    let len = sec.last().map_or(1.0, |s| s.0);
    let depth = sec.iter().map(|s| s.1).fold(0.0, f64::min).min(-1.0);
    // the drawing shows from 1.2 mm under the deepest cut to 2.4 mm over the surface
    let (lo, hi) = (depth - 1.2, 2.4_f64.max(fit.level.max(0.0) + 1.6));
    let (w, h) = (len * scale, (hi - lo) * scale);
    let px = |s: f64, z: f64| format!("{:.1},{:.1}", s * scale, (hi - z) * scale);
    let mut wood = format!("{} {} ", px(0.0, lo), px(0.0, sec[0].1));
    for s in &sec {
        wood += &px(s.0, s.1);
        wood.push(' ');
    }
    wood += &px(len, lo);
    // the plug in runs of wood
    let mut plugs = String::new();
    let mut run: Vec<(f64, f64)> = vec![];
    let mut flush = |run: &mut Vec<(f64, f64)>| {
        if run.len() > 1 {
            let mut pts = format!("{} ", px(run[0].0, hi));
            for (s, z) in run.iter() {
                pts += &px(*s, z.min(hi));
                pts.push(' ');
            }
            pts += &px(run[run.len() - 1].0, hi);
            plugs += &format!("<polygon points=\"{pts}\" fill=\"#7a4a2b\" stroke=\"#3d2515\" stroke-width=\"1\"/>\n");
        }
        run.clear();
    };
    for s in &sec {
        match s.2 {
            Some(z) => run.push((s.0, z)),
            None => flush(&mut run),
        }
    }
    flush(&mut run);
    let surface = (hi - 0.0) * scale;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.0}\" height=\"{:.0}\" viewBox=\"0 -34 {w:.0} {:.0}\" font-family=\"sans-serif\" font-size=\"15\">\n\
         <rect x=\"0\" y=\"-34\" width=\"{w:.0}\" height=\"{:.0}\" fill=\"#ffffff\"/>\n\
         <polygon points=\"{wood}\" fill=\"#e7cfa3\" stroke=\"#8a6d3b\" stroke-width=\"1\"/>\n\
         {plugs}\
         <line x1=\"0\" y1=\"{surface:.1}\" x2=\"{w:.0}\" y2=\"{surface:.1}\" stroke=\"#c0392b\" stroke-width=\"1\" stroke-dasharray=\"6 4\"/>\n\
         <text x=\"8\" y=\"-14\" font-size=\"17\" font-weight=\"bold\">{title}</text>\n\
         <text x=\"8\" y=\"{:.0}\">proud {:.2} mm · gap at the surface {:.2} mm · room under the plug {:.2} mm · 1 mm = {scale:.0} px</text>\n\
         </svg>\n",
        h + 64.0,
        h + 64.0,
        h + 64.0,
        h + 22.0,
        fit.proud,
        fit.gap,
        fit.hollow,
    )
}
