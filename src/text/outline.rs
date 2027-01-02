//! Glyph outlines: a text set in a font (kerning, lines, the arc flows, the shadow), and a font's name as a small picture.
use super::letters::{self, Letter};
use super::{bend, Align, Flow, TextStyle};
use crate::i18n::tr;
use crate::ids::OperationId;
use crate::model::{LoopData, Points};
use crate::shapes::S;
use ttf_parser::{Face, OutlineBuilder};

struct Builder {
    scale: f64,
    ox: f64,
    oy: f64,
    cur: Vec<[f64; 2]>,
    contours: Vec<Vec<[f64; 2]>>,
}

impl Builder {
    fn p(&self, x: f32, y: f32) -> [f64; 2] {
        [
            self.ox + x as f64 * self.scale,
            self.oy + y as f64 * self.scale,
        ]
    }
    fn finish(&mut self) {
        let mut c = std::mem::take(&mut self.cur);
        c.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
        if c.len() > 1
            && (c[0][0] - c[c.len() - 1][0]).abs() < 1e-6
            && (c[0][1] - c[c.len() - 1][1]).abs() < 1e-6
        {
            c.pop();
        }
        if c.len() >= 3 {
            self.contours.push(c);
        }
    }
    fn steps(&self, len_units: f64) -> usize {
        ((len_units * self.scale / 0.12).ceil() as usize).clamp(3, 40)
    }
}

impl OutlineBuilder for Builder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        let p = self.p(x, y);
        self.cur.push(p);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.cur.push(p);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let Some(&a) = self.cur.last() else { return };
        let (c, b) = (self.p(x1, y1), self.p(x, y));
        let n = self.steps(
            ((c[0] - a[0]).hypot(c[1] - a[1]) + (b[0] - c[0]).hypot(b[1] - c[1])) / self.scale,
        );
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            self.cur.push([
                u * u * a[0] + 2.0 * u * t * c[0] + t * t * b[0],
                u * u * a[1] + 2.0 * u * t * c[1] + t * t * b[1],
            ]);
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let Some(&a) = self.cur.last() else { return };
        let (c1, c2, b) = (self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        let n = self.steps(
            ((c1[0] - a[0]).hypot(c1[1] - a[1])
                + (c2[0] - c1[0]).hypot(c2[1] - c1[1])
                + (b[0] - c2[0]).hypot(b[1] - c2[1]))
                / self.scale,
        );
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            self.cur.push([
                u * u * u * a[0]
                    + 3.0 * u * u * t * c1[0]
                    + 3.0 * u * t * t * c2[0]
                    + t * t * t * b[0],
                u * u * u * a[1]
                    + 3.0 * u * u * t * c1[1]
                    + 3.0 * u * t * t * c2[1]
                    + t * t * t * b[1],
            ]);
        }
    }
    fn close(&mut self) {
        self.finish();
    }
}

/// How far the font moves `right` towards (negative) or away from (positive) `left`, in font units: the pair adjustments of the
/// `kern` feature of the GPOS table when there are any, else the old `kern` table.
pub fn pair_kerning(face: &Face, left: ttf_parser::GlyphId, right: ttf_parser::GlyphId) -> f64 {
    use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
    let tables = face.tables();
    if let Some(gpos) = tables.gpos {
        let mut lookups: Vec<u16> = Vec::new();
        for i in 0..gpos.features.len() {
            let Some(feat) = gpos.features.get(i) else {
                continue;
            };
            if feat.tag != ttf_parser::Tag::from_bytes(b"kern") {
                continue;
            }
            for l in feat.lookup_indices {
                if !lookups.contains(&l) {
                    lookups.push(l);
                }
            }
        }
        if !lookups.is_empty() {
            let mut total = 0.0;
            for li in lookups {
                let Some(lookup) = gpos.lookups.get(li) else {
                    continue;
                };
                // the first subtable of a lookup that knows the pair decides
                for st in lookup.subtables.into_iter::<PositioningSubtable>() {
                    let PositioningSubtable::Pair(pa) = st else {
                        continue;
                    };
                    let value = match pa {
                        PairAdjustment::Format1 { coverage, sets } => coverage
                            .get(left)
                            .and_then(|i| sets.get(i))
                            .and_then(|set| set.get(right)),
                        PairAdjustment::Format2 {
                            coverage,
                            classes,
                            matrix,
                        } => {
                            if coverage.contains(left) {
                                matrix.get((classes.0.get(left), classes.1.get(right)))
                            } else {
                                None
                            }
                        }
                    };
                    if let Some((v1, _)) = value {
                        total += v1.x_advance as f64;
                        break;
                    }
                }
            }
            return total;
        }
    }
    let mut total = 0.0;
    if let Some(kern) = tables.kern {
        for st in kern.subtables {
            if st.horizontal && !st.variable {
                if let Some(k) = st.glyphs_kerning(left, right) {
                    total += k as f64;
                }
            }
        }
    }
    total
}

/// Joins contours that overlap. Many fonts (variable fonts, scripts, letters that touch their neighbours)
/// draw a glyph from overlapping parts; with the even-odd rule used for holes the overlap would show up
/// as a hole. Outer outlines and holes run in opposite directions in a font, so filling by the non-zero
/// rule gives the true shape. The result is ordered left to right.
/// Each contour comes with the number of its letter, and each outline of the result with which one it is.
pub(super) fn merge_overlaps(
    glyphs: Vec<(u32, crate::clip::Path)>,
) -> Vec<(crate::clip::Path, Option<Letter>)> {
    if glyphs.is_empty() {
        return Vec::new();
    }
    let contours: Vec<crate::clip::Path> = glyphs.iter().map(|g| g.1.clone()).collect();
    let mut out = crate::clip::boolean(crate::clip::BoolKind::Union, &contours, &[]);
    out.retain(|p| p.len() >= 3);
    out.sort_by_key(|p| p.iter().map(|q| q[0]).min().unwrap_or(0));
    let letters = letters::of_outlines(&out, &glyphs);
    out.into_iter().zip(letters).collect()
}

/// Outlines of `text` set in the font, with the first line's baseline starting at `origin` (mm, y up) and
/// further lines below it. Every contour becomes a closed shape of operation `op`.
pub fn text_loops(
    font: &[u8],
    face_index: u32,
    text: &str,
    style: TextStyle,
    origin: [f64; 2],
    op: Option<OperationId>,
) -> Result<Vec<LoopData>, String> {
    let face = Face::parse(font, face_index)
        .map_err(|_| tr(tr("This font cannot be read.")).to_string())?;
    let upm = face.units_per_em() as f64;
    // measure the real height of a capital H: the cap-height field in fonts is often a little off
    let cap = face
        .glyph_index('H')
        .and_then(|g| face.glyph_bounding_box(g))
        .map(|b| b.y_max as f64)
        .or_else(|| face.capital_height().map(|h| h as f64))
        .filter(|&h| h > 0.0)
        .unwrap_or(upm * 0.7);
    let scale = style.size_mm / cap;
    let line_h =
        (face.ascender() as f64 - face.descender() as f64 + face.line_gap() as f64) * scale;
    let advance = |ch: char| -> f64 {
        let g = face.glyph_index(ch);
        g.and_then(|g| face.glyph_hor_advance(g))
            .map(|a| a as f64)
            .unwrap_or(upm * 0.5)
            * scale
            + style.spacing_mm
            + if ch == ' ' {
                style.word_spacing_mm
            } else {
                0.0
            }
    };
    // the font's adjustment for a pair of letters, mm (0 when kerning is off or the font has none)
    let kern = |a: char, b: char| -> f64 {
        if !style.kerning {
            return 0.0;
        }
        match (face.glyph_index(a), face.glyph_index(b)) {
            (Some(ga), Some(gb)) => pair_kerning(&face, ga, gb) * scale,
            _ => 0.0,
        }
    };
    let mk = |c: &[[i64; 2]], letter: Option<Letter>| LoopData {
        letter,
        c: 1,
        ops: op.into_iter().collect(),
        rc: None,
        cr: None,
        el: None,
        pt: None,
        grp: None,
        lay: None,
        fj: None,
        pts: Points::new(c.iter().flat_map(|p| [p[0], p[1]]).collect()),
        ..Default::default()
    };
    let lines = letters::lines(text);
    let glyph =
        |(ch, k): (char, u32), x: f64, y: f64, contours: &mut Vec<(u32, crate::clip::Path)>| {
            if let Some(g) = face.glyph_index(ch) {
                let mut b = Builder {
                    scale,
                    ox: x,
                    oy: y,
                    cur: vec![],
                    contours: vec![],
                };
                if face.outline_glyph(g, &mut b).is_some() {
                    b.finish();
                }
                for c in b.contours {
                    let path = c.iter();
                    let path = path.map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64]);
                    contours.push((k, path.collect()));
                }
            }
        };
    let mut out: Vec<LoopData> = Vec::new();
    if style.flow == Flow::Vertical {
        // one column per line of text, the letters centred on the column and stacked downwards
        let step = style.size_mm * 1.25 + style.spacing_mm;
        let col_w = text
            .lines()
            .flat_map(|l| l.chars())
            .map(|c| advance(c) - style.spacing_mm)
            .fold(0.0_f64, f64::max)
            + style.size_mm * 0.4;
        for (ci, line) in lines.iter().enumerate() {
            let mut contours = Vec::new();
            let cx = origin[0] + ci as f64 * col_w;
            for (k, &(ch, letter)) in line.iter().enumerate() {
                if ch == ' ' {
                    continue;
                }
                glyph(
                    (ch, letter),
                    cx - (advance(ch) - style.spacing_mm) / 2.0,
                    origin[1] - k as f64 * step,
                    &mut contours,
                );
            }
            out.extend(merge_overlaps(contours).iter().map(|(c, l)| mk(c, *l)));
        }
    } else {
        for (li, line) in lines.iter().enumerate() {
            let mut contours = Vec::new();
            // where each letter starts along the baseline, with the font's pair adjustments
            let chars: Vec<char> = line.iter().map(|c| c.0).collect();
            let mut xs: Vec<f64> = Vec::with_capacity(chars.len());
            let mut run = 0.0;
            for (i, &ch) in chars.iter().enumerate() {
                xs.push(run);
                run += advance(ch);
                if let Some(&next) = chars.get(i + 1) {
                    run += kern(ch, next);
                }
            }
            let width: f64 = run
                - if chars.is_empty() {
                    0.0
                } else {
                    style.spacing_mm
                };
            let x0 = origin[0]
                - match style.align {
                    Align::Left => 0.0,
                    Align::Center => width / 2.0,
                    Align::Right => width,
                };
            let y = origin[1] - li as f64 * line_h;
            for (i, &ch) in line.iter().enumerate() {
                glyph(ch, x0 + xs[i], y, &mut contours);
            }
            let merged = merge_overlaps(contours);
            if matches!(style.flow, Flow::ArcTop | Flow::ArcBottom | Flow::Arc) {
                let r = style.radius_mm.max(style.size_mm);
                let (deg, inside) = match style.flow {
                    Flow::ArcTop => (90.0, false),
                    Flow::ArcBottom => (270.0, true),
                    _ => (style.arc_deg, style.arc_in),
                };
                out.extend(
                    merged
                        .iter()
                        .map(|(c, l)| mk(&bend(c, origin, r, deg.to_radians(), inside, true), *l)),
                );
            } else {
                out.extend(merged.iter().map(|(c, l)| mk(c, *l)));
            }
        }
    }
    Ok(with_shadow(out, style.shadow))
}

/// `out` with a shadow: a copy moved by `shadow` (mm, x and y) goes before the letters, so it is cut first. Unchanged when the
/// shadow is (0, 0). Every way of setting text (outline and single-line fonts, straight, on an arc or along a shape) adds it here.
pub fn with_shadow(out: Vec<LoopData>, shadow: [f64; 2]) -> Vec<LoopData> {
    if shadow == [0.0, 0.0] {
        return out;
    }
    let (dx, dy) = (
        (shadow[0] * S).round() as i64,
        (shadow[1] * S).round() as i64,
    );
    let mut sh: Vec<LoopData> = out
        .iter()
        .map(|l| LoopData {
            letter: l.letter.map(|x| Letter { shadow: true, ..x }),
            pts: Points::new(
                l.pts
                    .chunks(2)
                    .flat_map(|p| [p[0] + dx, p[1] + dy])
                    .collect(),
            ),
            ..l.clone()
        })
        .collect();
    sh.extend(out);
    sh
}

/// A small grey-scale picture of `text` set in the font, for showing a font's name in its own letters. Returns (width, height,
/// coverage 0..255 per pixel, row by row from the top), or None when the font cannot draw most of the letters. The letters are
/// `px` pixels per em unless the font's line is so tall that it would not fit in `max_h` pixels, or the name so long that it would not
/// fit in `max_w`: then they are smaller, down to `min_px`, below which None is returned (nothing is cut off).
pub fn name_bitmap(
    font: &[u8],
    face_index: u32,
    text: &str,
    px: f64,
    min_px: f64,
    max_w: usize,
    max_h: usize,
) -> Option<(usize, usize, Vec<u8>)> {
    let face = Face::parse(font, face_index).ok()?;
    let upm = face.units_per_em() as f64;
    let (asc, desc) = (face.ascender() as f64, face.descender() as f64);
    let line = (asc - desc).max(upm * 0.5);
    let mut scale = (px / upm).min((max_h as f64 - 2.0) / line);
    let total: f64 = text
        .chars()
        .map(|ch| {
            face.glyph_index(ch)
                .and_then(|g| face.glyph_hor_advance(g))
                .map(|a| a as f64)
                .unwrap_or(upm * 0.5)
        })
        .sum();
    if total * scale > max_w as f64 - 2.0 {
        scale = (max_w as f64 - 2.0) / total;
    }
    if scale * upm < min_px {
        return None;
    }
    let h = ((line * scale).ceil() as usize + 2).min(max_h);
    let base = h as f64 - 1.0 + desc * scale; // baseline, from the top of the picture
    let mut x = 1.0;
    let mut contours: Vec<Vec<[f64; 2]>> = Vec::new();
    let (mut drawn, mut missing) = (0, 0);
    for ch in text.chars() {
        let g = face.glyph_index(ch);
        if ch != ' ' {
            if g.is_some() {
                drawn += 1
            } else {
                missing += 1
            }
        }
        if let Some(g) = g {
            let mut b = Builder {
                scale,
                ox: x,
                oy: 0.0,
                cur: vec![],
                contours: vec![],
            };
            if face.outline_glyph(g, &mut b).is_some() {
                b.finish();
            }
            // outlines are y up from the baseline; the picture is y down
            contours.extend(b.contours.into_iter().map(|c| {
                c.into_iter()
                    .map(|p| [p[0], base - p[1]])
                    .collect::<Vec<_>>()
            }));
        }
        x += g
            .and_then(|g| face.glyph_hor_advance(g))
            .map(|a| a as f64)
            .unwrap_or(upm * 0.5)
            * scale;
    }
    if drawn == 0 || missing > drawn {
        return None;
    }
    let w = ((x + 1.0).ceil() as usize).min(max_w).max(2);
    const SS: usize = 4;
    let mut acc = vec![0u16; w * h];
    for sy in 0..h * SS {
        let y = (sy as f64 + 0.5) / SS as f64;
        let mut cross: Vec<(f64, i32)> = Vec::new();
        for c in &contours {
            for i in 0..c.len() {
                let (p, q) = (c[i], c[(i + 1) % c.len()]);
                if (p[1] <= y) == (q[1] <= y) {
                    continue;
                }
                cross.push((
                    p[0] + (y - p[1]) / (q[1] - p[1]) * (q[0] - p[0]),
                    if q[1] > p[1] { 1 } else { -1 },
                ));
            }
        }
        cross.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut wind = 0;
        for k in 0..cross.len().saturating_sub(1) {
            wind += cross[k].1;
            if wind == 0 {
                continue;
            }
            let from = ((cross[k].0 * SS as f64 - 0.5).ceil().max(0.0)) as usize;
            let to = ((cross[k + 1].0 * SS as f64 - 0.5).ceil().max(0.0) as usize).min(w * SS);
            for sx in from..to {
                acc[(sy / SS) * w + sx / SS] += 1;
            }
        }
    }
    Some((
        w,
        h,
        acc.into_iter()
            .map(|a| ((a as u32 * 255 / (SS * SS) as u32).min(255)) as u8)
            .collect(),
    ))
}
