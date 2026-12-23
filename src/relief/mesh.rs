//! STL and OBJ models: read as triangles, turned, and reduced to a height map seen from above.
use super::b64_encode;
use crate::i18n::tr;
use crate::model::Relief;

type Tri = [[f32; 3]; 3];

fn parse_stl(b: &[u8]) -> Result<Vec<Tri>, String> {
    if b.len() >= 84 {
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
        if 84 + n * 50 == b.len() {
            let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
            return Ok((0..n)
                .map(|i| {
                    let o = 84 + i * 50 + 12;
                    let v = |k: usize| [f(o + k * 12), f(o + k * 12 + 4), f(o + k * 12 + 8)];
                    [v(0), v(1), v(2)]
                })
                .collect());
        }
    }
    let text = String::from_utf8_lossy(b);
    if !text.trim_start().starts_with("solid") {
        return Err(tr("Not an STL file.").into());
    }
    let mut vs: Vec<[f32; 3]> = Vec::new();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        if w.next() == Some("vertex") {
            let n: Vec<f32> = w.filter_map(|x| x.parse().ok()).collect();
            if n.len() == 3 {
                vs.push([n[0], n[1], n[2]]);
            }
        }
    }
    if vs.len() < 3 {
        return Err(tr("The STL file has no triangles.").into());
    }
    Ok(vs.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
}

/// Wavefront OBJ: `v x y z` vertices and `f` faces (any number of corners, 1-based or negative indices).
/// Units are taken as millimetres and Z as up, like an STL.
fn parse_obj(b: &[u8]) -> Result<Vec<Tri>, String> {
    let text = String::from_utf8_lossy(b);
    let mut vs: Vec<[f32; 3]> = Vec::new();
    let mut tris: Vec<Tri> = Vec::new();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let n: Vec<f32> = w.take(3).filter_map(|x| x.parse().ok()).collect();
                if n.len() == 3 {
                    vs.push([n[0], n[1], n[2]]);
                } else {
                    return Err(tr("The OBJ file has a vertex with missing coordinates.").into());
                }
            }
            Some("f") => {
                let mut idx: Vec<usize> = Vec::new();
                for t in w {
                    let k: i64 = t
                        .split('/')
                        .next()
                        .and_then(|s| s.parse().ok())
                        .ok_or(tr("The OBJ file has an unreadable face."))?;
                    let i = if k < 0 { vs.len() as i64 + k } else { k - 1 };
                    if i < 0 || i as usize >= vs.len() {
                        return Err(
                            tr("The OBJ file has a face that points at a missing vertex.").into(),
                        );
                    }
                    idx.push(i as usize);
                }
                for k in 1..idx.len().saturating_sub(1) {
                    tris.push([vs[idx[0]], vs[idx[k]], vs[idx[k + 1]]]);
                }
            }
            _ => {}
        }
    }
    if tris.is_empty() {
        return Err(tr("The OBJ file has no faces.").into());
    }
    Ok(tris)
}

/// True when the bytes look like a Wavefront OBJ rather than an STL.
fn looks_like_obj(b: &[u8]) -> bool {
    if b.len() >= 84
        && 84 + u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize * 50 == b.len()
    {
        return false;
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(4000)]);
    !head.trim_start().starts_with("solid")
        && head
            .lines()
            .any(|l| l.starts_with("v ") || l.starts_with("f "))
}

/// Triangles of an STL or OBJ model.
fn parse_mesh(b: &[u8]) -> Result<Vec<Tri>, String> {
    if looks_like_obj(b) {
        parse_obj(b)
    } else {
        parse_stl(b)
    }
}

/// Which of the model's axes points up (towards the cutter).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum Up {
    #[default]
    Z,
    Y,
    X,
}

/// How a model is turned before it is reduced to a height map seen from above.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Orient {
    pub up: Up,
    /// Upside down: the model's top becomes the bottom (a mould of it, or a model built from below).
    pub flip: bool,
}

/// A model read from an STL or OBJ file: triangles, in the file's own axes.
pub struct Mesh {
    tris: Vec<Tri>,
}

impl Mesh {
    pub fn parse(bytes: &[u8]) -> Result<Mesh, String> {
        let tris = parse_mesh(bytes)?;
        if tris.is_empty() {
            return Err(tr("The model has no triangles.").into());
        }
        Ok(Mesh { tris })
    }

    /// The triangles turned so that `o.up` is Z (a proper rotation, so the model is not mirrored).
    fn turned(&self, o: Orient) -> Vec<Tri> {
        let f = |v: [f32; 3]| -> [f32; 3] {
            // each case is a rotation: Y up = a quarter turn about X, X up = a quarter turn about Y
            let r = match o.up {
                Up::Z => v,
                Up::Y => [v[0], -v[2], v[1]],
                Up::X => [v[1], v[2], v[0]],
            };
            if o.flip {
                [r[0], -r[1], -r[2]]
            } else {
                r
            }
        };
        self.tris
            .iter()
            .map(|t| [f(t[0]), f(t[1]), f(t[2])])
            .collect()
    }

    /// Size in mm along the final X, Y and Z (up).
    pub fn size(&self, o: Orient) -> [f64; 3] {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for t in self.turned(o) {
            for v in t {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
        }
        [
            (hi[0] - lo[0]) as f64,
            (hi[1] - lo[1]) as f64,
            (hi[2] - lo[2]) as f64,
        ]
    }

    /// A height map of about `max_cells` cells (never finer than 0.25 mm per cell).
    pub fn relief(&self, name: &str, max_cells: usize, o: Orient) -> Result<Relief, String> {
        let tris = self.turned(o);
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for t in &tris {
            for v in t {
                for k in 0..2 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
        }
        let area = ((hi[0] - lo[0]) as f64 * (hi[1] - lo[1]) as f64).max(1e-6);
        let res = (area / max_cells.max(1000) as f64).sqrt().max(0.25);
        Relief::from_tris(&tris, name, (res * 100.0).round() / 100.0)
    }
}

impl Relief {
    /// Reduce an STL model (binary or ASCII) to a height map seen from above, `res` mm per cell.
    /// The lowest point of the model is height 0.
    pub fn from_stl(bytes: &[u8], name: &str, res: f64) -> Result<Relief, String> {
        Relief::from_tris(&parse_mesh(bytes)?, name, res)
    }

    fn from_tris(tris: &[Tri], name: &str, res: f64) -> Result<Relief, String> {
        if tris.is_empty() {
            return Err(tr("The STL file has no triangles.").into());
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for t in tris {
            for v in t {
                for k in 0..3 {
                    if !v[k].is_finite() {
                        return Err(tr("The STL file contains invalid numbers.").into());
                    }
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
        }
        let (w, h, zmax) = (
            (hi[0] - lo[0]) as f64,
            (hi[1] - lo[1]) as f64,
            (hi[2] - lo[2]) as f64,
        );
        if w < 1e-3 || h < 1e-3 || zmax < 1e-3 {
            return Err(tr(
                "The model is flat in one direction; it needs width, depth and height.",
            )
            .into());
        }
        let res = res.max(0.05);
        let (nx, ny) = (
            ((w / res).ceil() as usize).max(2),
            ((h / res).ceil() as usize).max(2),
        );
        if nx * ny > 6_000_000 {
            return Err(tr("The height map would be too large; use a coarser resolution.").into());
        }
        let mut g = vec![0f32; nx * ny];
        let (rx, ry) = (res as f32, res as f32);
        for t in tris {
            let p: Vec<[f32; 3]> = t
                .iter()
                .map(|v| [(v[0] - lo[0]) / rx, (v[1] - lo[1]) / ry, v[2] - lo[2]])
                .collect();
            let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
            if area.abs() < 1e-12 {
                continue;
            }
            let (x0, x1) = (
                p.iter().map(|v| v[0]).fold(f32::MAX, f32::min),
                p.iter().map(|v| v[0]).fold(f32::MIN, f32::max),
            );
            let (y0, y1) = (
                p.iter().map(|v| v[1]).fold(f32::MAX, f32::min),
                p.iter().map(|v| v[1]).fold(f32::MIN, f32::max),
            );
            let (i0, i1) = (
                (x0 - 0.5).floor().max(0.0) as usize,
                ((x1 - 0.5).ceil().max(0.0) as usize).min(nx - 1),
            );
            let (j0, j1) = (
                (y0 - 0.5).floor().max(0.0) as usize,
                ((y1 - 0.5).ceil().max(0.0) as usize).min(ny - 1),
            );
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let (cx, cy) = (i as f32 + 0.5, j as f32 + 0.5);
                    let w0 =
                        ((p[1][0] - cx) * (p[2][1] - cy) - (p[2][0] - cx) * (p[1][1] - cy)) / area;
                    let w1 =
                        ((p[2][0] - cx) * (p[0][1] - cy) - (p[0][0] - cx) * (p[2][1] - cy)) / area;
                    let w2 = 1.0 - w0 - w1;
                    let e = -1e-4;
                    if w0 >= e && w1 >= e && w2 >= e {
                        let z = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
                        let c = &mut g[j * nx + i];
                        if z > *c {
                            *c = z;
                        }
                    }
                }
            }
        }
        let bytes: Vec<u8> = g
            .iter()
            .flat_map(|&z| {
                ((z as f64 / zmax * 65535.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes()
            })
            .collect();
        Ok(Relief {
            name: name.into(),
            nx,
            ny,
            res,
            zmax,
            hm: b64_encode(&bytes).into(),
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            edge: false,
        })
    }
}
