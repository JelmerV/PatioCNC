//! Orthographic views of the piece, including hidden geometry that still cuts.
//! The simulation uses the independent replay of the post's text.
use super::Result;
use image::{Rgb, RgbImage};
use patiocnc_core::{moves::Move, persist, replay, sha256, shapes, sim::Sim, Output, ProjectData};
use serde_json::{json, Value};
use std::{fmt::Write, io::Cursor, path::Path};

fn svg(d: &ProjectData, moves: Option<&[Move]>) -> Result<String> {
    let (w, h) = (d.stock.w, d.stock.h);
    let mut s = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}mm" height="{h}mm">
<rect width="100%" height="100%" fill="#f3f6f5"/>
<g transform="translate(0 {h}) scale(1 -1)" fill="none" stroke-width="0.32" stroke-linejoin="round">"##
    );
    for l in &d.loops {
        let color = if d.cut_by(l).is_empty() || moves.is_some() {
            "#8faaa9"
        } else {
            "#103f46"
        };
        write!(s, r#"<path stroke="{color}" d="M"#).map_err(|e| e.to_string())?;
        for [x, y] in shapes::iter_points(l) {
            write!(s, "{x} {y} ").map_err(|e| e.to_string())?;
        }
        if l.closed() {
            s.push('Z')
        }
        s.push_str("\"/>\n");
    }
    if let Some(path) = moves {
        for (cut, color) in [(true, "#087e71"), (false, "#cc542e")] {
            write!(s, r#"<path stroke="{color}" stroke-width="0.18" d=""#)
                .map_err(|e| e.to_string())?;
            for m in path.iter().filter(|m| m.cut == cut) {
                let ([x, y, _], [u, v, _]) = (m.from, m.to);
                if (x, y) != (u, v) {
                    write!(s, "M{x:.3} {y:.3}L{u:.3} {v:.3}").map_err(|e| e.to_string())?;
                }
            }
            s.push_str("\"/>\n");
        }
    }
    s.push_str("</g></svg>");
    Ok(s)
}

// Paint back to front. Exposed front and side faces extend to the next lower sample.
// Positive Y goes up and right. One horizontal pixel is one simulation cell.
fn oblique(sim: &Sim) -> Result<RgbImage> {
    let rise = 0.76;
    let height = 0.64;
    let z_scale = rise / sim.cell;
    let width = sim.nx as f64 + 0.32 * sim.ny as f64 + 32.;
    let rows = sim.ny as f64 * height + sim.t * z_scale + 32.;
    if !(width <= 4096. && rows <= 4096.) {
        return Err("preview exceeds 4096 pixels".into());
    }
    let mut img = RgbImage::from_pixel(
        width.ceil() as u32,
        rows.ceil() as u32,
        Rgb([242, 246, 245]),
    );
    for y in (0..sim.ny).rev() {
        let base = 16. + (sim.ny - 1 - y) as f64 * height;
        let shift = 16 + (y as f64 * 0.32).round() as u32;
        let step = shift - 16 - (y.saturating_sub(1) as f64 * 0.32).round() as u32;
        for x in 0..sim.nx {
            if sim.through(x, y) {
                continue;
            }
            let depth = -f64::from(sim.at(x, y));
            let top = (base + depth * z_scale).round() as u32;
            // Sample the next row on this screen column, accounting for shear.
            let nx = x + step as usize;
            let near = if y == 0 || nx >= sim.nx {
                sim.t
            } else {
                -f64::from(sim.at(nx, y - 1))
            };
            let end = (base + near * z_scale).round() as u32;
            let col = shift + x as u32;
            let shade = 1. - 0.42 * depth / sim.t;
            for row in top + 1..=end {
                img.put_pixel(col, row, Rgb([118, 74, 45]));
            }
            img.put_pixel(col, top, Rgb([210., 161., 106.].map(|v| (v * shade) as u8)));
        }
    }
    Ok(img)
}

pub fn render(dir: &Path, index: usize, d: &ProjectData, out: &Output) -> Result<Value> {
    let replay = replay::replay(&out.lines, d);
    if !replay.unknown.is_empty() {
        return Err(format!(
            "piece {index}: replay cannot place {} lines",
            replay.unknown.len()
        ));
    }
    let mut sim = Sim::new(d, 650_000);
    sim.advance(&replay.moves, replay.moves.len());
    let image = oblique(&sim)?;
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let mut views = json!({"simulation_cell_mm":sim.cell});
    for (kind, data) in [
        ("layout", svg(d, None)?.into_bytes()),
        ("paths", svg(d, Some(&replay.moves))?.into_bytes()),
        ("stock", bytes.into_inner()),
    ] {
        let name = filename(index, kind);
        persist::write_atomic(&dir.join(&name), &data).map_err(|e| e.to_string())?;
        views[kind] = json!({"file":name,"sha256":sha256::hex(&data)});
    }
    Ok(views)
}

fn filename(index: usize, kind: &str) -> String {
    let ext = if kind == "stock" { "png" } else { "svg" };
    format!("piece-{index}-{kind}.{ext}")
}

/// Reject stale or incomplete views before using them. Never open a path supplied by a report.
pub fn verify(dir: &Path, source: &str, d: &ProjectData) -> Result<Value> {
    let bytes = std::fs::read(dir.join("report.json")).map_err(|e| e.to_string())?;
    let report: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let pieces = report["pieces"].as_array().ok_or("missing piece list")?;
    let expected = std::iter::once("main".to_owned()).chain(
        d.ops
            .iter()
            .filter(|op| patiocnc_core::pieces::is_piece_op(op))
            .map(|op| format!("plug-{}", op.id.get())),
    );
    if report["sha256"] != source
        || !expected.eq(pieces
            .iter()
            .map(|p| p["piece"].as_str().unwrap_or_default()))
    {
        return Err("wrong project revision or stock pieces".into());
    }
    for (index, piece) in pieces.iter().enumerate() {
        for kind in ["layout", "paths", "stock"] {
            let item = &piece["views"][kind];
            let name = filename(index, kind);
            let path = dir.join(&name);
            if item["file"] != name || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                return Err(format!("missing or mismatched view: {name}"));
            }
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            if item["sha256"] != sha256::hex(&bytes) {
                return Err(format!("view changed: {name}"));
            }
        }
    }
    Ok(json!({"sha256":source,"matching_preview_pieces":pieces.len()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_keeps_two_floors_and_the_divider() {
        let doc = crate::tray::create(240).unwrap();
        let data = doc.data();
        let out = patiocnc_core::generate(data, patiocnc_core::Units::Metric).unwrap();
        let r = replay::replay(&out.lines, data);
        assert!(r.unknown.is_empty());
        let mut sim = Sim::new(data, 650_000);
        sim.advance(&r.moves, r.moves.len());
        let z = |x: f64| {
            sim.at(
                (x / sim.cell).round() as usize,
                (90. / sim.cell).round() as usize,
            )
        };
        assert_eq!((z(100.), z(195.), z(222.)), (-8., 0., -8.));
        let image = oblique(&sim).unwrap();
        assert!(image.width() > sim.nx as u32);
        let svg = svg(data, Some(&r.moves)).unwrap();
        assert!(svg.contains("#087e71") && svg.contains("#cc542e"));
    }
}
