//! A picture as a height map: its tones, its background and the blur.
use super::b64_encode;
use crate::i18n::tr;
use crate::model::Relief;

impl Relief {
    /// A picture (PNG, JPEG or BMP) read as a height map, light = high: the shading of a portrait becomes the depth of the carving. The grid is as
    /// fine as the picture allows but never finer than 0.2 mm or more than `max_cells` on a side. See [`PicParams`].
    pub fn from_picture(
        bytes: &[u8],
        name: &str,
        p: &PicParams,
        max_cells: usize,
    ) -> Result<Relief, String> {
        let img = image::load_from_memory(bytes)
            .map_err(|e| crate::i18n::tr_f("Could not read the picture: {e}", &[("e", &e)]))?;
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w < 2 || h < 2 {
            return Err(tr("The picture is too small.").into());
        }
        if !(p.width_mm > 0.0 && p.zmax > 0.0) {
            return Err(tr("The width and the height of the relief must be above zero.").into());
        }
        let mut rgba = img.into_rgba8();
        crate::bitmap::lay_on_white(&mut rgba);
        let gray = |px: &image::Rgba<u8>| -> f32 {
            (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0
        };
        let aspect = h as f64 / w as f64;
        // as fine as the picture and 0.2 mm allow, then both sides scaled down together when the longer one is over the limit
        let nx0 = w.min((p.width_mm / 0.2).ceil() as usize).max(2);
        let ny0 = ((nx0 as f64 * aspect).round() as usize).max(2);
        let k = (max_cells.max(2) as f64 / nx0.max(ny0) as f64).min(1.0);
        let nx = ((nx0 as f64 * k).round() as usize).max(2);
        let ny = ((ny0 as f64 * k).round() as usize).max(2);
        let small = image::imageops::resize(
            &rgba,
            nx as u32,
            ny as u32,
            image::imageops::FilterType::Triangle,
        );
        let res = p.width_mm / nx as f64;
        // rows from the bottom: the picture's first row is its top
        let mut g = vec![0f32; nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                g[(ny - 1 - j) * nx + i] = gray(small.get_pixel(i as u32, j as u32));
            }
        }
        if p.smooth_mm > 0.0 {
            gauss(&mut g, nx, ny, p.smooth_mm / res);
        }
        // the background is found on the picture as it is, before the tones are changed
        let bg = if p.lighten_bg > 0.0 {
            Some(background(&g, nx, ny, res))
        } else {
            None
        };
        // levels: the darkest and the lightest 1% are cut off so one speck does not decide the range, then the range is stretched to 0..1
        if p.levels {
            let mut v = g.clone();
            v.sort_by(|a, b| a.total_cmp(b));
            let (lo, hi) = (v[v.len() / 100], v[v.len() - 1 - v.len() / 100]);
            if hi - lo > 1e-4 {
                for x in g.iter_mut() {
                    *x = ((*x - lo) / (hi - lo)).clamp(0.0, 1.0);
                }
            }
        }
        if p.gamma > 0.0 && (p.gamma - 1.0).abs() > 1e-9 {
            for x in g.iter_mut() {
                *x = x.powf(p.gamma as f32);
            }
        }
        if (p.contrast - 1.0).abs() > 1e-9 || p.brightness.abs() > 1e-9 {
            for x in g.iter_mut() {
                *x = ((*x - 0.5) * p.contrast as f32 + 0.5 + p.brightness as f32).clamp(0.0, 1.0);
            }
        }
        if p.invert {
            for x in g.iter_mut() {
                *x = 1.0 - *x;
            }
        }
        // the background is lightened towards white (the top), all the way at 100 %: nothing is cut there
        if let Some(m) = bg {
            let a = p.lighten_bg.clamp(0.0, 1.0) as f32;
            for (x, m) in g.iter_mut().zip(m) {
                *x += (1.0 - *x) * m * a;
            }
        }
        let top = g.iter().cloned().fold(0.0f32, f32::max).max(1e-6);
        let bytes: Vec<u8> = g
            .iter()
            .flat_map(|&z| {
                (((z / top) as f64 * 65535.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes()
            })
            .collect();
        Ok(Relief {
            name: name.into(),
            nx,
            ny,
            res,
            zmax: p.zmax,
            hm: b64_encode(&bytes).into(),
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            edge: true,
        })
    }
}

/// The part of a picture that is its background, as a mask (0 no .. 1 yes, soft at the edge): what can be reached from the top edge and the upper third of
/// the sides without a sharp step in tone and without drifting far from the tone it started at, a plain or softly shaded backdrop behind a subject.
/// It starts only from edge pixels that look like the top edge: the lower part of a picture is where the subject is cut off (a bust at the bottom, an
/// arm at the side), and its shadows can be as dark as the backdrop. Thin bridges into the subject are cut.
fn background(g: &[f32], nx: usize, ny: usize, res: f64) -> Vec<f32> {
    let mut s = g.to_vec();
    gauss(&mut s, nx, ny, 1.0 / res);
    let step = 0.0043;
    let tol = 0.0523;
    let mut origin = vec![f32::NAN; nx * ny];
    let mut stack: Vec<usize> = Vec::new();
    let mut top: Vec<f32> = (0..nx).map(|i| s[(ny - 1) * nx + i]).collect();
    top.sort_by(|a, b| a.total_cmp(b));
    let reference = top[nx / 2];
    let seed = |k: usize, origin: &mut Vec<f32>, stack: &mut Vec<usize>| {
        if origin[k].is_nan() && (s[k] - reference).abs() <= 0.12 {
            origin[k] = s[k];
            stack.push(k);
        }
    };
    let sides = ny * 2 / 3;
    for i in 0..nx {
        seed((ny - 1) * nx + i, &mut origin, &mut stack);
    }
    for j in sides..ny {
        for i in [0, nx - 1] {
            seed(j * nx + i, &mut origin, &mut stack);
        }
    }
    while let Some(k) = stack.pop() {
        let (i, j) = (k % nx, k / nx);
        let mut go = |q: usize| {
            if origin[q].is_nan() && (s[q] - s[k]).abs() <= step && (s[q] - origin[k]).abs() <= tol
            {
                origin[q] = origin[k];
                stack.push(q);
            }
        };
        if i > 0 {
            go(k - 1);
        }
        if i + 1 < nx {
            go(k + 1);
        }
        if j > 0 {
            go(k - nx);
        }
        if j + 1 < ny {
            go(k + nx);
        }
    }
    let found: Vec<bool> = origin.iter().map(|o| !o.is_nan()).collect();
    // thin bridges are cut: what stays joined to the edges after the region is shrunk by 1.5 mm is the backdrop, grown back by as much
    let r = ((1.5 / res).round() as usize).clamp(1, 12);
    let core = morph(&found, nx, ny, r, false);
    let mut keep = vec![false; nx * ny];
    let mut st: Vec<usize> = Vec::new();
    for i in 0..nx {
        let k = (ny - 1) * nx + i;
        if core[k] && !keep[k] {
            keep[k] = true;
            st.push(k);
        }
    }
    for j in sides..ny {
        for i in [0, nx - 1] {
            let k = j * nx + i;
            if core[k] && !keep[k] {
                keep[k] = true;
                st.push(k);
            }
        }
    }
    while let Some(k) = st.pop() {
        let (i, j) = (k % nx, k / nx);
        let mut go = |q: usize| {
            if core[q] && !keep[q] {
                keep[q] = true;
                st.push(q);
            }
        };
        if i > 0 {
            go(k - 1);
        }
        if i + 1 < nx {
            go(k + 1);
        }
        if j > 0 {
            go(k - nx);
        }
        if j + 1 < ny {
            go(k + nx);
        }
    }
    let grown = morph(&keep, nx, ny, r, true);
    let mut m: Vec<f32> = grown
        .iter()
        .zip(&found)
        .map(|(g, f)| if *g && *f { 1.0 } else { 0.0 })
        .collect();
    gauss(&mut m, nx, ny, 0.4 / res);
    m
}

/// A square erosion (`grow` false) or dilation (`grow` true) of a mask by `r` cells, as two passes along the rows and the columns. Outside the picture
/// counts as inside the mask for an erosion, so the backdrop stays up to the picture's edge.
fn morph(m: &[bool], nx: usize, ny: usize, r: usize, grow: bool) -> Vec<bool> {
    let pass = |src: &[bool], horizontal: bool| -> Vec<bool> {
        let mut out = vec![false; nx * ny];
        let (len, lines) = if horizontal { (nx, ny) } else { (ny, nx) };
        for l in 0..lines {
            let at = |u: usize| if horizontal { l * nx + u } else { u * nx + l };
            for u in 0..len {
                let (lo, hi) = (u.saturating_sub(r), (u + r).min(len - 1));
                let v = if grow {
                    (lo..=hi).any(|q| src[at(q)])
                } else {
                    (lo..=hi).all(|q| src[at(q)])
                };
                out[at(u)] = v;
            }
        }
        out
    };
    let a = pass(m, true);
    pass(&a, false)
}

/// How a picture is turned into a relief (see [`Relief::from_picture`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PicParams {
    /// Width of the relief on the stock; the length follows the picture.
    pub width_mm: f64,
    /// Height of the relief (the depth of the carving from the top to the darkest place, light being the top).
    pub zmax: f64,
    /// Dark is high instead of light (a lithophane is thick where it is dark).
    pub invert: bool,
    /// Stretch the tones to use the whole height (the darkest and lightest 1% are ignored).
    pub levels: bool,
    /// Tone curve: below 1 lifts the shadows, above 1 deepens them.
    pub gamma: f64,
    /// Blur the picture by this much (mm) before carving: it hides the grain and the noise a cutter would only follow.
    pub smooth_mm: f64,
    /// Contrast around the middle grey: 1 leaves the tones as they are, above 1 pulls them apart, below 1 together.
    pub contrast: f64,
    /// Brightness: added to every tone (-1 .. 1; 0.1 is a tenth lighter).
    pub brightness: f64,
    /// Lighten the background (0 off .. 1 white): the plain backdrop that joins the top of the picture without a sharp step is made lighter, and at 1 white.
    pub lighten_bg: f64,
}

impl Default for PicParams {
    fn default() -> Self {
        PicParams {
            width_mm: 60.0,
            zmax: 3.0,
            invert: false,
            levels: true,
            gamma: 1.0,
            smooth_mm: 0.3,
            contrast: 1.0,
            brightness: 0.0,
            lighten_bg: 0.0,
        }
    }
}

/// A picture reduced to at most `max_side` pixels on the long side and kept as a PNG, so a dialog that makes the relief again at every change of a
/// setting does not decode a large photograph each time. A picture that is small enough is returned as it is.
pub fn shrink_picture(bytes: &[u8], max_side: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let img = image::load_from_memory(bytes)
        .map_err(|e| crate::i18n::tr_f("Could not read the picture: {e}", &[("e", &e)]))?;
    if img.width().max(img.height()) <= max_side {
        return Ok(bytes.to_vec());
    }
    let mut rgba = img.into_rgba8();
    crate::bitmap::lay_on_white(&mut rgba);
    let small = image::DynamicImage::from(rgba)
        .thumbnail(max_side, max_side)
        .into_rgba8();
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            small.as_raw(),
            small.width(),
            small.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// A gaussian blur with a standard deviation of `sigma` cells, on a grid of `nx` x `ny` (edges repeat).
fn gauss(g: &mut [f32], nx: usize, ny: usize, sigma: f64) {
    if sigma < 0.3 {
        return;
    }
    let r = (sigma * 3.0).ceil() as i64;
    let k: Vec<f32> = {
        let w: Vec<f64> = (-r..=r)
            .map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp())
            .collect();
        let t: f64 = w.iter().sum();
        w.iter().map(|x| (x / t) as f32).collect()
    };
    let mut tmp = vec![0f32; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            let mut a = 0.0;
            for (d, w) in k.iter().enumerate() {
                let x = (i as i64 + d as i64 - r).clamp(0, nx as i64 - 1) as usize;
                a += w * g[j * nx + x];
            }
            tmp[j * nx + i] = a;
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let mut a = 0.0;
            for (d, w) in k.iter().enumerate() {
                let y = (j as i64 + d as i64 - r).clamp(0, ny as i64 - 1) as usize;
                a += w * tmp[y * nx + i];
            }
            g[j * nx + i] = a;
        }
    }
}
