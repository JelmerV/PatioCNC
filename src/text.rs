//! Text to outlines: the glyph contours of a font, flattened into closed polygons (one shape per contour,
//! so the holes of letters like O and A are separate shapes inside the outer one).
use crate::i18n::tr;
use crate::ids::OperationId;
use crate::model::LoopData;
use crate::shapes::S;
use ttf_parser::{Face, OutlineBuilder};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// How the letters are laid out: along a straight baseline, around a circle (outside it, reading clockwise over the top,
/// or inside the bottom, reading left to right under it), stacked top to bottom, or along the edge of a shape (`Shape`, see
/// [`along_shape`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Flow {
    #[default]
    Straight,
    ArcTop,
    ArcBottom,
    Vertical,
    Arc,
    Shape,
}

#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    /// Height of capital letters, in mm.
    pub size_mm: f64,
    /// Extra space added after every letter, in mm.
    pub spacing_mm: f64,
    /// Extra space added after every space character, in mm (on top of the letter spacing).
    pub word_spacing_mm: f64,
    /// Move pairs of letters (AV, To...) together or apart as the font says.
    pub kerning: bool,
    pub align: Align,
    pub flow: Flow,
    /// Radius of the circle the baseline follows, mm (arc flows only).
    pub radius_mm: f64,
    /// Flow::Arc: where on the circle the text sits (degrees, 90 = top, 270 = bottom), and whether the letters stand towards the centre.
    pub arc_deg: f64,
    pub arc_in: bool,
    /// A second copy of the letters, moved by this much (mm); [0, 0] means none.
    pub shadow: [f64; 2],
}

impl TextStyle {
    pub fn plain(size_mm: f64, spacing_mm: f64, align: Align) -> Self {
        TextStyle {
            size_mm,
            spacing_mm,
            word_spacing_mm: 0.0,
            kerning: false,
            align,
            flow: Flow::Straight,
            radius_mm: 0.0,
            arc_deg: 90.0,
            arc_in: false,
            shadow: [0.0, 0.0],
        }
    }
}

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
fn merge_overlaps(contours: Vec<crate::clip::Path>) -> Vec<crate::clip::Path> {
    if contours.is_empty() {
        return contours;
    }
    let mut out = crate::clip::boolean(crate::clip::BoolKind::Union, &contours, &[]);
    out.retain(|p| p.len() >= 3);
    out.sort_by_key(|p| p.iter().map(|q| q[0]).min().unwrap_or(0));
    out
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
    let mk = |c: &[[i64; 2]]| LoopData {
        c: 1,
        ops: op.into_iter().collect(),
        rc: None,
        cr: None,
        el: None,
        pt: None,
        grp: None,
        ug: None,
        lay: None,
        fj: None,
        pts: c.iter().flat_map(|p| [p[0], p[1]]).collect(),
        ..Default::default()
    };
    let glyph = |ch: char, x: f64, y: f64, contours: &mut Vec<crate::clip::Path>| {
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
                contours.push(
                    c.iter()
                        .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
                        .collect(),
                );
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
        for (ci, line) in text.lines().enumerate() {
            let mut contours: Vec<crate::clip::Path> = Vec::new();
            let cx = origin[0] + ci as f64 * col_w;
            for (k, ch) in line.chars().enumerate() {
                if ch == ' ' {
                    continue;
                }
                glyph(
                    ch,
                    cx - (advance(ch) - style.spacing_mm) / 2.0,
                    origin[1] - k as f64 * step,
                    &mut contours,
                );
            }
            out.extend(merge_overlaps(contours).iter().map(|c| mk(c)));
        }
    } else {
        for (li, line) in text.lines().enumerate() {
            let mut contours: Vec<crate::clip::Path> = Vec::new();
            // where each letter starts along the baseline, with the font's pair adjustments
            let chars: Vec<char> = line.chars().collect();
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
            for (i, &ch) in chars.iter().enumerate() {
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
                        .map(|c| mk(&bend(c, origin, r, deg.to_radians(), inside, true))),
                );
            } else {
                out.extend(merged.iter().map(|c| mk(c)));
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
            pts: l
                .pts
                .chunks(2)
                .flat_map(|p| [p[0] + dx, p[1] + dy])
                .collect(),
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

/// Wraps a straight-set outline round a circle of radius `r` mm. `origin` is where the baseline touches the circle, at
/// angle `phi` (radians, 0 = right, counter-clockwise, so pi/2 is the top). x along the baseline becomes distance along the
/// circle and height above the baseline becomes distance from it: outwards (reading clockwise) or, with `inside`, towards the
/// centre (reading counter-clockwise). Long edges are cut first so they bend too.
pub(crate) fn bend(
    c: &[[i64; 2]],
    origin: [f64; 2],
    r: f64,
    phi: f64,
    inside: bool,
    closed: bool,
) -> Vec<[i64; 2]> {
    let pts: Vec<[f64; 2]> = c
        .iter()
        .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
        .collect();
    let mut dense: Vec<[f64; 2]> = Vec::with_capacity(pts.len());
    // an open stroke has no edge from its last point back to its first
    let edges = if closed {
        pts.len()
    } else {
        pts.len().saturating_sub(1)
    };
    for i in 0..edges {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 0.3).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = k as f64 / n as f64;
            dense.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    if !closed {
        if let Some(&l) = pts.last() {
            dense.push(l);
        }
    }
    let centre = [origin[0] - r * phi.cos(), origin[1] - r * phi.sin()];
    dense
        .iter()
        .map(|p| {
            let (s, h) = (p[0] - origin[0], p[1] - origin[1]);
            let (th, rad) = if inside {
                (phi + s / r, r - h)
            } else {
                (phi - s / r, r + h)
            };
            let q = [centre[0] + rad * th.cos(), centre[1] + rad * th.sin()];
            [(q[0] * S).round() as i64, (q[1] * S).round() as i64]
        })
        .collect()
}

/// A flat map of the plane: `x' = m[0] x + m[1] y + t[0]`, `y' = m[2] x + m[3] y + t[1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub m: [f64; 4],
    pub t: [f64; 2],
}

impl Affine {
    pub const ID: Affine = Affine {
        m: [1.0, 0.0, 0.0, 1.0],
        t: [0.0, 0.0],
    };
    pub fn det(&self) -> f64 {
        self.m[0] * self.m[3] - self.m[1] * self.m[2]
    }
    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        [
            self.m[0] * p[0] + self.m[1] * p[1] + self.t[0],
            self.m[2] * p[0] + self.m[3] * p[1] + self.t[1],
        ]
    }

    /// Splits the linear part into a size factor, a turn (radians, counter-clockwise) and what is left
    /// (a stretch and maybe a flip), so that `m = s * Rot(turn) * rest`. A plain move, turn or uniform scale
    /// leaves `rest` as the identity.
    pub fn decompose(&self) -> (f64, f64, [f64; 4]) {
        let flip = self.det() < 0.0;
        let m = self.m;
        // undo a flip first (mirror the columns), so what is left can be read as a turn and a stretch
        let m1 = if flip { [m[0], -m[1], m[2], -m[3]] } else { m };
        let s = (m1[0] * m1[3] - m1[1] * m1[2]).abs().sqrt().max(1e-12);
        let turn = (m1[2] - m1[1]).atan2(m1[0] + m1[3]);
        let (sn, cs) = turn.sin_cos();
        // rest1 = Rot(-turn) * m1 / s
        let r1 = [
            (cs * m1[0] + sn * m1[2]) / s,
            (cs * m1[1] + sn * m1[3]) / s,
            (-sn * m1[0] + cs * m1[2]) / s,
            (-sn * m1[1] + cs * m1[3]) / s,
        ];
        // m = m1 * flip, so rest = rest1 * flip
        let rest = if flip {
            [r1[0], -r1[1], r1[2], -r1[3]]
        } else {
            r1
        };
        (s, turn, rest)
    }

    /// The map `Rot(turn) * rest` followed by a move to `t`.
    pub fn compose(turn: f64, rest: [f64; 4], t: [f64; 2]) -> Affine {
        let (sn, cs) = turn.sin_cos();
        Affine {
            m: [
                cs * rest[0] - sn * rest[2],
                cs * rest[1] - sn * rest[3],
                sn * rest[0] + cs * rest[2],
                sn * rest[1] + cs * rest[3],
            ],
            t,
        }
    }
}

/// Moves shapes made at the origin to where the text sits. A map that flips the drawing makes closed shapes
/// run the other way round, so they are turned back, as mirroring does.
pub fn apply_affine(ls: &mut [LoopData], a: &Affine) {
    let flip = a.det() < 0.0;
    for l in ls.iter_mut() {
        let mut v: Vec<[i64; 2]> = l
            .pts
            .chunks_exact(2)
            .map(|c| {
                let q = a.apply([c[0] as f64 / S, c[1] as f64 / S]);
                [(q[0] * S).round() as i64, (q[1] * S).round() as i64]
            })
            .collect();
        if flip && l.closed() && v.len() > 2 {
            v.reverse();
        }
        l.pts = v.into_iter().flatten().collect();
        l.rc = None;
        l.el = None;
        l.cr = None;
    }
}

fn solve3(mut a: [[f64; 4]; 3]) -> Option<[f64; 3]> {
    for c in 0..3 {
        let p = (c..3).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-9 {
            return None;
        }
        a.swap(c, p);
        for r in 0..3 {
            if r != c {
                let f = a[r][c] / a[c][c];
                for k in c..4 {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
    }
    Some([a[0][3] / a[0][0], a[1][3] / a[1][1], a[2][3] / a[2][2]])
}

/// The map that takes the shapes `src` (the text as it was set, at the origin) to the shapes `now` (where
/// they are on the drawing), with the largest distance (mm) left between a mapped point and its partner.
/// `None` when the two do not correspond: a different number of shapes or points, which means the outlines
/// were edited. Shapes that were mirrored run the other way round, which is tried too.
pub fn fit_affine(src: &[LoopData], now: &[&LoopData]) -> Option<(Affine, f64)> {
    if src.len() != now.len() || src.is_empty() {
        return None;
    }
    if src
        .iter()
        .zip(now)
        .any(|(a, b)| a.pts.len() != b.pts.len() || a.closed() != b.closed())
    {
        return None;
    }
    let mut best: Option<(Affine, f64)> = None;
    for reversed in [false, true] {
        let mut pairs: Vec<([f64; 2], [f64; 2])> = Vec::new();
        for (a, b) in src.iter().zip(now) {
            let s: Vec<[f64; 2]> = a
                .pts
                .chunks_exact(2)
                .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
                .collect();
            let mut d: Vec<[f64; 2]> = b
                .pts
                .chunks_exact(2)
                .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
                .collect();
            if reversed && a.closed() {
                d.reverse();
            }
            pairs.extend(s.into_iter().zip(d));
        }
        // least squares, x and y separately: [x y 1] * [m0 m1 t0]^T = x'
        let mut ata = [[0.0_f64; 3]; 3];
        let (mut bx, mut by) = ([0.0_f64; 3], [0.0_f64; 3]);
        for (p, q) in &pairs {
            let v = [p[0], p[1], 1.0];
            for i in 0..3 {
                for j in 0..3 {
                    ata[i][j] += v[i] * v[j];
                }
                for (b, t) in [(&mut bx, q[0]), (&mut by, q[1])] {
                    b[i] += v[i] * t;
                }
            }
        }
        let row = |b: [f64; 3]| {
            [
                [ata[0][0], ata[0][1], ata[0][2], b[0]],
                [ata[1][0], ata[1][1], ata[1][2], b[1]],
                [ata[2][0], ata[2][1], ata[2][2], b[2]],
            ]
        };
        let (Some(x), Some(y)) = (solve3(row(bx)), solve3(row(by))) else {
            continue;
        };
        let af = Affine {
            m: [x[0], x[1], y[0], y[1]],
            t: [x[2], y[2]],
        };
        let res = pairs
            .iter()
            .map(|(p, q)| {
                let r = af.apply(*p);
                (r[0] - q[0]).hypot(r[1] - q[1])
            })
            .fold(0.0_f64, f64::max);
        if best.is_none_or(|(_, r)| res < r) {
            best = Some((af, res));
        }
    }
    best
}

#[cfg(test)]
mod tests;

/// Sets text that was made straight (baseline at y = 0, centred or aligned on x = 0) along the inside of a closed shape, or round its
/// outside when `outside` is set (the outline is then moved outwards instead).
/// `path` is the outline of the shape in mm. The baseline follows the outline moved inwards by `gap` mm (the nearest the letters
/// come to the edge): letters that `face_in` stand towards the middle of the shape and read counter-clockwise (the bottom reads left to
/// right); the others stand outwards, towards the edge, and read clockwise (over the top). `deg` is where the text sits, seen from the middle of the shape
/// (0 is the right, 90 the top, 180 the left, 270 the bottom). Every point of every outline is moved: x along the baseline becomes
/// distance along the curve and the height becomes distance from it, like [`bend`] does for a circle.
pub fn along_shape(
    flat: &[LoopData],
    path: &[[f64; 2]],
    size: f64,
    gap: f64,
    deg: f64,
    face_in: bool,
    outside: bool,
) -> Result<Vec<LoopData>, String> {
    use crate::clip;
    if path.len() < 3 {
        return Err("Click a closed shape in the drawing to follow it.".into());
    }
    let ring: Vec<[i64; 2]> = path
        .iter()
        .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
        .collect();
    // the baseline is the foot of the letters: on the inside it is the nearer line to the edge for letters that stand towards the middle,
    // on the outside for letters that stand away from the shape
    let off = gap.max(0.0) + if face_in != outside { 0.0 } else { size };
    let inner = clip::offset(&[ring], if outside { off } else { -off } * S, S * 0.01);
    // the biggest piece, if the shape fell into several
    let Some(best) = inner
        .into_iter()
        .max_by(|a, b| area2(a).abs().total_cmp(&area2(b).abs()))
    else {
        return Err(
            "The shape is too small for the letters at this distance from its edge.".into(),
        );
    };
    let mut pts: Vec<[f64; 2]> = best
        .iter()
        .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
        .collect();
    // thinned a little, so that the walk along it is quick, and dense enough for a smooth curve
    pts = resample(&pts, 0.25);
    // outwards-facing letters read clockwise, inwards-facing ones counter-clockwise: orient the ring that way
    let ccw = signed_area(&pts) > 0.0;
    if ccw != face_in {
        pts.reverse();
    }
    let n = pts.len();
    let mut cum = vec![0.0_f64; n + 1];
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        cum[i + 1] = cum[i] + (b[0] - a[0]).hypot(b[1] - a[1]);
    }
    let total = cum[n];
    if total < 1e-6 {
        return Err(
            "The shape is too small for the letters at this distance from its edge.".into(),
        );
    }
    let at = |s: f64| -> ([f64; 2], [f64; 2]) {
        let s = s.rem_euclid(total);
        let k = match cum.binary_search_by(|c| c.total_cmp(&s)) {
            Ok(k) => k.min(n - 1),
            Err(k) => (k - 1).min(n - 1),
        };
        let (a, b) = (pts[k], pts[(k + 1) % n]);
        let seg = (cum[k + 1] - cum[k]).max(1e-12);
        let t = (s - cum[k]) / seg;
        (
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
            [(b[0] - a[0]) / seg, (b[1] - a[1]) / seg],
        )
    };
    // the direction of travel at a place, taken over a stretch of about a millimetre so a corner of the polygon does not turn the letter
    let tangent = |s: f64| -> [f64; 2] {
        let (p1, _) = at(s - 0.5);
        let (p2, _) = at(s + 0.5);
        let (dx, dy) = (p2[0] - p1[0], p2[1] - p1[1]);
        let l = dx.hypot(dy).max(1e-12);
        [dx / l, dy / l]
    };
    // where the text sits: the place of the baseline hit by a ray from the middle of the shape
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in path {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
    let (dx, dy) = (deg.to_radians().cos(), deg.to_radians().sin());
    let mut s0: Option<f64> = None;
    let mut best_t = f64::MAX;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let den = dx * ey - dy * ex;
        if den.abs() < 1e-12 {
            continue;
        }
        let (ax, ay) = (a[0] - mid[0], a[1] - mid[1]);
        let t = (ax * ey - ay * ex) / den; // along the ray
        let u = (ax * dy - ay * dx) / den; // along the edge
        if t > 0.0 && (0.0..=1.0).contains(&u) && t < best_t {
            best_t = t;
            s0 = Some(cum[i] + u * (cum[i + 1] - cum[i]));
        }
    }
    let Some(s0) = s0 else {
        return Err("The text cannot be put there on this shape.".into());
    };
    // text longer than the way round
    let (mut fx0, mut fx1) = (f64::MAX, f64::MIN);
    for l in flat {
        for c in l.pts.chunks_exact(2) {
            let x = c[0] as f64 / S;
            fx0 = fx0.min(x);
            fx1 = fx1.max(x);
        }
    }
    if fx1 > fx0 && fx1 - fx0 > total {
        return Err(format!(
            "The text is {:.0} mm long but the way round the shape is only {:.0} mm.",
            fx1 - fx0,
            total
        ));
    }
    let mut out = Vec::with_capacity(flat.len());
    for l in flat {
        let c: Vec<[f64; 2]> = l
            .pts
            .chunks_exact(2)
            .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
            .collect();
        // long edges are cut first so that they bend too
        let edges = if l.closed() {
            c.len()
        } else {
            c.len().saturating_sub(1)
        };
        let mut dense: Vec<[f64; 2]> = Vec::with_capacity(c.len());
        for i in 0..edges {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            let k = ((b[0] - a[0]).hypot(b[1] - a[1]) / 0.3).ceil().max(1.0) as usize;
            for j in 0..k {
                let t = j as f64 / k as f64;
                dense.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        if !l.closed() {
            if let Some(&e) = c.last() {
                dense.push(e);
            }
        }
        let mut m = l.clone();
        m.pts = dense
            .iter()
            .flat_map(|p| {
                let s = s0 + p[0] - (fx0 + fx1) / 2.0;
                let (q, _) = at(s);
                let t = tangent(s);
                // the letters stand on the left of the direction of travel
                let up = [-t[1], t[0]];
                [
                    ((q[0] + up[0] * p[1]) * S).round() as i64,
                    ((q[1] + up[1] * p[1]) * S).round() as i64,
                ]
            })
            .collect();
        out.push(m);
    }
    Ok(out)
}

fn area2(p: &[[i64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] as f64 * b[1] as f64 - b[0] as f64 * a[1] as f64
        })
        .sum()
}

fn signed_area(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

/// A closed ring with its points about `step` mm apart, so a coarse outline still gives a smooth walk.
fn resample(p: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let n = p.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let k = ((b[0] - a[0]).hypot(b[1] - a[1]) / step).ceil().max(1.0) as usize;
        for j in 0..k {
            let t = j as f64 / k as f64;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

#[cfg(test)]
mod shape_tests {
    use super::*;
    use crate::shapes;

    fn circle(cx: f64, cy: f64, r: f64) -> Vec<[f64; 2]> {
        (0..360)
            .map(|k| {
                let a = (k as f64).to_radians();
                [cx + r * a.cos(), cy + r * a.sin()]
            })
            .collect()
    }
    /// A flat "word": a bar 20 long and 5 tall, centred on x = 0, standing on the baseline.
    fn bar() -> Vec<LoopData> {
        vec![shapes::new_rect([-10.0, 0.0], [10.0, 5.0], 0.0, None)]
    }
    fn dists(ls: &[LoopData], c: [f64; 2]) -> (f64, f64, [f64; 2]) {
        let pts: Vec<[f64; 2]> = ls
            .iter()
            .flat_map(|l| {
                l.pts
                    .chunks_exact(2)
                    .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
                    .collect::<Vec<_>>()
            })
            .collect();
        let d: Vec<f64> = pts
            .iter()
            .map(|p| (p[0] - c[0]).hypot(p[1] - c[1]))
            .collect();
        let n = pts.len() as f64;
        (
            d.iter().cloned().fold(f64::MAX, f64::min),
            d.iter().cloned().fold(0.0, f64::max),
            [
                pts.iter().map(|p| p[0]).sum::<f64>() / n,
                pts.iter().map(|p| p[1]).sum::<f64>() / n,
            ],
        )
    }

    #[test]
    fn letters_facing_out_stand_between_the_edge_gap_and_the_baseline() {
        // a round shape of radius 50, the letters 5 tall, 5 mm from the edge: they fill the ring from radius 40 to 45
        let out = along_shape(
            &bar(),
            &circle(50.0, 50.0, 50.0),
            5.0,
            5.0,
            90.0,
            false,
            false,
        )
        .unwrap();
        let (lo, hi, mid) = dists(&out, [50.0, 50.0]);
        assert!(lo > 39.8 && hi < 45.2, "{lo} {hi}");
        assert!(
            mid[1] > 85.0 && (mid[0] - 50.0).abs() < 1.0,
            "at the top: {mid:?}"
        );
    }

    #[test]
    fn letters_facing_in_sit_at_the_bottom_and_stand_towards_the_middle() {
        let out = along_shape(
            &bar(),
            &circle(50.0, 50.0, 50.0),
            5.0,
            5.0,
            270.0,
            true,
            false,
        )
        .unwrap();
        let (lo, hi, mid) = dists(&out, [50.0, 50.0]);
        assert!(lo > 39.8 && hi < 45.2, "{lo} {hi}");
        assert!(
            mid[1] < 15.0 && (mid[0] - 50.0).abs() < 1.0,
            "at the bottom: {mid:?}"
        );
    }

    #[test]
    fn on_an_oval_the_letters_keep_their_distance_from_the_edge_all_along() {
        // a long oval: the middle of the text and its two ends are all about the same distance from the edge
        let oval: Vec<[f64; 2]> = (0..720)
            .map(|k| {
                let a = (k as f64 / 2.0).to_radians();
                [110.0 + 100.0 * a.cos(), 70.0 + 60.0 * a.sin()]
            })
            .collect();
        let long: Vec<LoopData> = vec![shapes::new_rect([-60.0, 0.0], [60.0, 5.0], 0.0, None)];
        let out = along_shape(&long, &oval, 5.0, 8.0, 90.0, false, false).unwrap();
        for l in &out {
            for p in l.pts.chunks_exact(2) {
                let (x, y) = (p[0] as f64 / S, p[1] as f64 / S);
                // the gap to the edge of the oval is at least 7.5 mm for every point (the top of the letters is 8 mm off)
                let e = oval
                    .iter()
                    .map(|q| (q[0] - x).hypot(q[1] - y))
                    .fold(f64::MAX, f64::min);
                assert!(e > 7.5 && e < 14.0, "{e} at {x},{y}");
            }
        }
    }

    #[test]
    fn round_the_outside_the_letters_keep_off_the_shape_and_read_left_to_right() {
        // a bar 5 mm high round a circle of radius 50, 5 mm off its edge: between 55 and 60 mm from the centre
        let whole: Vec<LoopData> = vec![shapes::new_rect([-10.0, 0.0], [10.0, 5.0], 0.0, None)];
        // two marks, one at each end of the text: the first must stay on the left
        let ends: Vec<LoopData> = vec![
            shapes::new_rect([-10.0, 0.0], [-8.0, 5.0], 0.0, None),
            shapes::new_rect([8.0, 0.0], [10.0, 5.0], 0.0, None),
        ];
        // over the top standing away from the shape, and under the bottom standing towards it: both upright, both read left to right
        for (deg, face_in) in [(90.0, false), (270.0, true)] {
            let out = along_shape(
                &whole,
                &circle(50.0, 50.0, 50.0),
                5.0,
                5.0,
                deg,
                face_in,
                true,
            )
            .unwrap();
            let (lo, hi, mid) = dists(&out, [50.0, 50.0]);
            assert!(lo > 54.8 && hi < 60.2, "{deg}: {lo} {hi}");
            assert!(
                (mid[0] - 50.0).abs() < 1.0
                    && if deg == 90.0 {
                        mid[1] > 100.0
                    } else {
                        mid[1] < 0.0
                    },
                "{deg}: {mid:?}"
            );
            let out = along_shape(
                &ends,
                &circle(50.0, 50.0, 50.0),
                5.0,
                5.0,
                deg,
                face_in,
                true,
            )
            .unwrap();
            let (l, r) = (
                dists(&out[..1], [50.0, 50.0]).2,
                dists(&out[1..], [50.0, 50.0]).2,
            );
            assert!(l[0] < 45.0 && r[0] > 55.0, "{deg}: {l:?} {r:?}");
        }
        // a shape that is too small on the inside always has room on the outside
        assert!(along_shape(
            &bar(),
            &circle(50.0, 50.0, 8.0),
            5.0,
            5.0,
            90.0,
            false,
            true
        )
        .is_ok());
    }

    #[test]
    fn text_too_long_or_a_shape_too_small_gives_a_message() {
        let long: Vec<LoopData> = vec![shapes::new_rect([-200.0, 0.0], [200.0, 5.0], 0.0, None)];
        assert!(along_shape(
            &long,
            &circle(50.0, 50.0, 50.0),
            5.0,
            5.0,
            90.0,
            false,
            false
        )
        .unwrap_err()
        .contains("long"));
        assert!(along_shape(
            &bar(),
            &circle(50.0, 50.0, 8.0),
            5.0,
            5.0,
            90.0,
            false,
            false
        )
        .is_err());
        assert!(along_shape(
            &bar(),
            &[[0.0, 0.0], [1.0, 1.0]],
            5.0,
            5.0,
            90.0,
            false,
            false
        )
        .is_err());
    }
}

/// The font [`relay_group`] sets a text in: an outline font (its file's bytes, the face in it, and the name the text records, as the Text
/// tool lists it), or one of the built-in single-line fonts by its id (see [`crate::linetext::fonts`]).
#[derive(Clone, Copy, Debug)]
pub enum RelayFont<'a> {
    Outline {
        data: &'a [u8],
        index: u32,
        label: &'a str,
    },
    Line {
        id: &'a str,
    },
}

impl RelayFont<'_> {
    /// The name the text's settings record for this font.
    fn label(&self) -> Result<String, String> {
        match self {
            RelayFont::Outline { label, .. } => Ok((*label).to_string()),
            RelayFont::Line { id } => crate::linetext::fonts()
                .into_iter()
                .find(|f| f.0 == *id)
                .map(|f| f.1.to_string())
                .ok_or_else(|| tr("This single-line font is not available.").to_string()),
        }
    }

    /// `text` set with `style` at the origin; along a shape, set straight and bent along `path` as the Text tool does.
    fn lay(
        &self,
        text: &str,
        style: TextStyle,
        path: &[[f64; 2]],
        outside: bool,
    ) -> Result<Vec<LoopData>, String> {
        let set = |style: TextStyle| match self {
            RelayFont::Outline { data, index, .. } => {
                text_loops(data, *index, text, style, [0.0, 0.0], None)
            }
            RelayFont::Line { id } => {
                crate::linetext::line_text_loops(id, text, style, [0.0, 0.0], None)
            }
        };
        if style.flow != Flow::Shape {
            return set(style);
        }
        let flat = set(TextStyle {
            flow: Flow::Straight,
            shadow: [0.0, 0.0],
            ..style
        })?;
        let out = along_shape(
            &flat,
            path,
            style.size_mm,
            style.radius_mm,
            style.arc_deg,
            style.arc_in,
            outside,
        )?;
        Ok(with_shadow(out, style.shadow))
    }
}

/// How the app gives the texts that regenerate (along a shape, `generators::text`) the fonts of the computer.
pub use crate::generators::{bundled_font, set_font_resolver, FontResolver};

/// The outline (mm) of shape `id` as a path to set text along: one closed outline that is not a point or a letter of a text.
/// `loops` and `groups` are one scope's (the drawing's, or a Part's).
pub fn shape_path(
    loops: &[LoopData],
    groups: &[crate::model::ShapeGroup],
    id: crate::ids::ObjectId,
) -> Option<Vec<[f64; 2]>> {
    let l = loops.iter().find(|l| l.id == id)?;
    if !l.closed()
        || crate::shapes::is_point(l)
        || l.grp
            .is_some_and(|g| groups.iter().any(|x| x.id == g && x.text.is_some()))
    {
        return None;
    }
    Some(
        l.pts
            .chunks_exact(2)
            .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
            .collect(),
    )
}

/// The text settings of a group as the style they lay out with.
fn spec_style(spec: &crate::model::TextSpec) -> TextStyle {
    TextStyle {
        size_mm: spec.size,
        spacing_mm: spec.spacing,
        word_spacing_mm: spec.word_spacing,
        kerning: spec.kerning,
        align: spec.align,
        flow: spec.flow,
        radius_mm: spec.radius,
        arc_deg: spec.arc_deg,
        arc_in: spec.arc_in,
        shadow: spec.shadow,
    }
}

/// Sets the text of group `gid` again, with new words in another font, keeping its size, spacing, alignment and flow: the core of the
/// Text tool's "Edit text" for a project without the program open (a generator that rewrites a demonstration project, say).
///
/// Where the new letters go:
/// - along a shape (`Flow::Shape`), along the shape the settings recorded, as the Text tool sets them;
/// - when `old_font` is given and it still draws the group's letters (they were not edited point by point since), the move, turn and
///   size they have had since they were set apply to the new letters too, as "Edit text" does;
/// - otherwise, for straight text only, the new letters' lowest point goes on the old letters' lowest point (the baseline, give or take
///   the overshoot of round letters, for words without descenders), and they keep the old left edge, middle or right edge as the
///   alignment says. Other flows need `old_font`.
///
/// The letters keep the group, the layer, the Edit > Group, the operations and the visibility of the old first letter. When there are as
/// many shapes as before they also keep their ids (and with them any tabs, as "Edit text" does); else the old ones and their tabs go and
/// the new ones get fresh ids, in the old letters' place in the drawing order. The group's name and its settings (`content`, `font`)
/// follow. Nothing changes when an error is returned.
pub fn relay_group(
    d: &mut crate::model::ProjectData,
    gid: i64,
    font: RelayFont,
    content: &str,
    old_font: Option<RelayFont>,
) -> Result<(), String> {
    let spec = d
        .groups
        .iter()
        .find(|g| g.id == gid)
        .and_then(|g| g.text.clone())
        .ok_or_else(|| format!("Group {gid} is not a text."))?;
    let old: Vec<usize> = d
        .loops
        .iter()
        .enumerate()
        .filter(|(_, l)| l.grp == Some(gid))
        .map(|(i, _)| i)
        .collect();
    let first = *old
        .first()
        .ok_or_else(|| format!("Text group {gid} has no letters."))?;
    let style = spec_style(&spec);
    let mut loops = font.lay(content, style, &spec.path, spec.outside)?;
    if loops.is_empty() {
        return Err(tr("This font has none of those letters.").to_string());
    }
    if spec.flow != Flow::Shape {
        let now: Vec<&LoopData> = old.iter().map(|&i| &d.loops[i]).collect();
        let fit = match old_font {
            Some(f) => {
                let was = f.lay(&spec.content, style, &spec.path, spec.outside)?;
                fit_affine(&was, &now).filter(|(_, res)| *res < 0.02)
            }
            None => None,
        };
        match fit {
            Some((a, _)) => apply_affine(&mut loops, &a),
            None if spec.flow == Flow::Straight => {
                let (Some(b_old), Some(b_new)) = (
                    crate::shapes::bbox_many(now.iter().copied()),
                    crate::shapes::bbox_many(loops.iter()),
                ) else {
                    return Err(format!("Text group {gid} has no letters."));
                };
                let dx = match spec.align {
                    Align::Left => b_old[0] - b_new[0],
                    Align::Center => (b_old[0] + b_old[2] - b_new[0] - b_new[2]) / 2.0,
                    Align::Right => b_old[2] - b_new[2],
                };
                // the lowest points meet: for the same words in the same font that is where they were, so doing it twice moves nothing
                let dy = b_old[1] - b_new[1];
                for l in &mut loops {
                    crate::shapes::translate(l, dx, dy);
                }
            }
            None => {
                return Err(format!(
                    "Text group {gid} is not straight: give the font it was set in, so its place can be found."
                ))
            }
        }
    }
    let label = font.label()?;
    let src = &d.loops[first];
    let (ops, lay, ug, hide, lock) = (src.ops.clone(), src.lay, src.ug, src.hide, src.lock);
    for l in &mut loops {
        l.grp = Some(gid);
        l.ops = ops.clone();
        l.lay = lay;
        l.ug = ug;
        l.hide = hide;
        l.lock = lock;
    }
    if loops.len() == old.len() {
        // as many letters: each takes the place and the id of the old one, so tabs and order stay
        for (&i, mut l) in old.iter().zip(loops) {
            l.id = d.loops[i].id;
            l.ops = d.loops[i].ops.clone();
            d.loops[i] = l;
        }
    } else {
        let gone: Vec<crate::ids::ObjectId> = old.iter().map(|&i| d.loops[i].id).collect();
        crate::shapes::tabs_drop(&mut d.ops, &gone);
        for &i in old.iter().rev() {
            d.loops.remove(i);
        }
        for l in &mut loops {
            l.id = crate::ids::ObjectId::NONE;
        }
        d.loops.splice(first..first, loops);
    }
    crate::ids::normalize(d);
    let name: String = content
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .chars()
        .take(24)
        .collect();
    if let Some(g) = d.groups.iter_mut().find(|g| g.id == gid) {
        g.name = format!("Text: {name}");
        if let Some(t) = g.text.as_mut() {
            t.content = content.to_string();
            t.font = label;
        }
    }
    Ok(())
}

#[cfg(test)]
mod relay_tests {
    use super::*;
    use crate::model::ProjectData;
    use crate::sample::{fill_kind, Kind};
    use crate::shapes;

    const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
    const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
    const SEMIBOLD: RelayFont = RelayFont::Outline {
        data: INTER_SEMIBOLD,
        index: 0,
        label: "Inter SemiBold",
    };
    const FUTURAL: RelayFont = RelayFont::Line { id: "futural" };

    fn sample(kind: Kind) -> ProjectData {
        let mut d = shapes::blank_project().data;
        fill_kind(&mut d, false, kind).expect("the sample fits the default machine");
        d
    }

    fn letters(d: &ProjectData, gid: i64) -> Vec<&LoopData> {
        d.loops.iter().filter(|l| l.grp == Some(gid)).collect()
    }

    fn bbox(d: &ProjectData, gid: i64) -> [f64; 4] {
        shapes::bbox_many(letters(d, gid)).expect("the text has letters")
    }

    fn text_group(d: &ProjectData) -> i64 {
        d.groups
            .iter()
            .find(|g| g.text.is_some())
            .map(|g| g.id)
            .expect("the sample has a text")
    }

    #[test]
    fn straight_text_is_set_again_in_the_middle_of_the_old_one_on_its_baseline() {
        let mut d = sample(Kind::NamePlate);
        let gid = text_group(&d);
        let (before, ops) = (bbox(&d, gid), letters(&d, gid)[0].ops.clone());
        let others: Vec<LoopData> = d
            .loops
            .iter()
            .filter(|l| l.grp != Some(gid))
            .cloned()
            .collect();
        relay_group(&mut d, gid, SEMIBOLD, "PatioCNC", None).unwrap();
        let after = bbox(&d, gid);
        assert!(
            ((before[0] + before[2]) - (after[0] + after[2])).abs() < 0.002,
            "{before:?} {after:?}"
        );
        assert!((after[1] - before[1]).abs() < 0.002, "{before:?} {after:?}");
        let spec = d.groups[0].text.as_ref().unwrap();
        assert_eq!(
            (spec.content.as_str(), spec.font.as_str()),
            ("PatioCNC", "Inter SemiBold")
        );
        assert_eq!(d.groups[0].name, "Text: PatioCNC");
        // the letters of an outline font are closed shapes in the old letters' operation, with fresh, unique ids
        let new = letters(&d, gid);
        assert!(new
            .iter()
            .all(|l| l.closed() && l.ops == ops && l.id != crate::ids::ObjectId::NONE));
        let ids: crate::selection::Selection = d.loops.iter().map(|l| l.id).collect();
        assert_eq!(ids.len(), d.loops.len());
        // nothing else moved
        let kept: Vec<&LoopData> = d.loops.iter().filter(|l| l.grp != Some(gid)).collect();
        assert_eq!(kept.len(), others.len());
        assert!(kept.iter().zip(&others).all(|(a, b)| a.pts == b.pts));
        // and the operation cuts the new letters
        let out = crate::generate(&d, crate::Units::Metric).unwrap();
        assert!(!out.lines.is_empty());
    }

    #[test]
    fn with_the_old_font_the_new_letters_follow_the_moves_and_turns_since() {
        let mut d = sample(Kind::NamePlate);
        let gid = text_group(&d);
        let turn = Affine::compose(90f64.to_radians(), [1.0, 0.0, 0.0, 1.0], [150.0, 20.0]);
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(gid)) {
            apply_affine(std::slice::from_mut(l), &turn);
        }
        let before = bbox(&d, gid);
        relay_group(&mut d, gid, FUTURAL, "PatioCNC", Some(FUTURAL)).unwrap();
        let after = bbox(&d, gid);
        // turned a quarter: the text runs up the drawing, round the same middle (both words are centred and as wide, nearly)
        assert!(
            after[3] - after[1] > 3.0 * (after[2] - after[0]),
            "{after:?}"
        );
        assert!(((before[1] + before[3]) - (after[1] + after[3])).abs() < 2.0);
        assert!((before[2] - after[2]).abs() < 0.5, "{before:?} {after:?}");
        let spec = d.groups[0].text.as_ref().unwrap();
        assert_eq!(spec.font, "Single line · Sans");
        // a single-line font draws open strokes
        assert!(letters(&d, gid).iter().any(|l| !l.closed()));
    }

    #[test]
    fn as_many_letters_keep_their_ids_and_text_along_a_shape_follows_the_shape() {
        let mut d = sample(Kind::Oval);
        let gid = d
            .groups
            .iter()
            .find(|g| g.text.as_ref().is_some_and(|t| t.flow == Flow::Shape))
            .map(|g| g.id)
            .unwrap();
        let before = bbox(&d, gid);
        let regular = RelayFont::Outline {
            data: INTER_REGULAR,
            index: 0,
            label: "Inter",
        };
        relay_group(&mut d, gid, regular, "design and CAM", None).unwrap();
        let after = bbox(&d, gid);
        // the same band of the oval: the top line stays at the top (another font's ascenders reach a little higher or lower), across
        // the middle
        assert!((before[3] - after[3]).abs() < 2.0, "{before:?} {after:?}");
        assert!(
            ((before[0] + before[2]) - (after[0] + after[2])).abs() < 3.0,
            "{before:?} {after:?}"
        );
        // the same words again, in the same font: as many shapes, so every one keeps its id
        let ids: Vec<u64> = letters(&d, gid).iter().map(|l| l.id.get()).collect();
        let pts: Vec<Vec<i64>> = letters(&d, gid).iter().map(|l| l.pts.clone()).collect();
        relay_group(&mut d, gid, regular, "design and CAM", None).unwrap();
        assert_eq!(
            letters(&d, gid)
                .iter()
                .map(|l| l.id.get())
                .collect::<Vec<_>>(),
            ids
        );
        assert_eq!(
            letters(&d, gid)
                .iter()
                .map(|l| l.pts.clone())
                .collect::<Vec<_>>(),
            pts
        );
    }

    #[test]
    fn a_group_that_is_no_text_or_a_turned_flow_without_its_font_changes_nothing() {
        let mut d = sample(Kind::NamePlate);
        let gid = text_group(&d);
        let was = d.clone();
        assert!(relay_group(&mut d, gid + 7, SEMIBOLD, "PatioCNC", None).is_err());
        if let Some(t) = d.groups[0].text.as_mut() {
            t.flow = Flow::Arc;
        }
        let arc = d.clone();
        assert!(relay_group(&mut d, gid, SEMIBOLD, "PatioCNC", None).is_err());
        assert_eq!(d, arc);
        d.groups[0].text = was.groups[0].text.clone();
        assert_eq!(d, was);
    }
}
