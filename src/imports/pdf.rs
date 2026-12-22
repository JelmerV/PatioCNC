//! Import painted PDF paths as drawing geometry. Keep stroke centrelines and
//! close filled subpaths. A clipping path by itself is never a cut.
use crate::{
    i18n::tr,
    svg::{add_path, Imported},
};
use hayro_syntax::{
    content::{ops::TypedInstruction as Op, TypedIter},
    object::{Array, Name, Number},
    page::Resources,
    Pdf,
};
use usvg::tiny_skia_path::{PathBuilder, Transform};

fn invalid() -> String {
    tr("Could not read the PDF drawing.").into()
}

pub(super) fn import(bytes: Vec<u8>) -> Result<Imported, String> {
    let pdf = Pdf::new(bytes).map_err(|_| invalid())?;
    let pages = pdf.pages();
    let page = pages.first().ok_or_else(invalid)?;
    let (width, height) = page.render_dimensions();
    let unit = page
        .raw()
        .get::<Number>(b"UserUnit")
        .unwrap_or(Number::ONE)
        .as_f64();
    if !(unit > 0.0 && unit <= 75000.0) {
        return Err(invalid());
    }
    let mm = unit * 25.4 / 72.0;
    let mut reader = Reader {
        drawing: Imported {
            loops: vec![],
            layers: vec![],
            width_mm: width as f64 * mm,
            height_mm: height as f64 * mm,
            warnings: vec![],
        },
        height: height as f64,
        mm,
        remaining: super::MAX_BYTES,
        skipped: false,
        clips: false,
    };
    let [a, b, c, d, e, f] = page.initial_transform(true).as_coeffs().map(|n| n as f32);
    reader.read(
        page.page_stream().ok_or_else(invalid)?,
        page.resources(),
        Transform::from_row(a, b, c, d, e, f),
        0,
    )?;
    let drawing = &mut reader.drawing;
    if pages.len() > 1 {
        drawing
            .warnings
            .push(tr("Only the first PDF page was imported.").into());
    }
    if reader.skipped {
        drawing.warnings.push(tr("PDF images, live text or shading were skipped. Convert text to outlines before importing.").into());
    }
    if reader.clips {
        drawing.warnings.push(
            tr("PDF clipping masks were ignored. Check for outlines outside the visible design.")
                .into(),
        );
    }
    if drawing.loops.is_empty() {
        drawing
            .warnings
            .push(tr("No vector outlines found on the first PDF page.").into());
    }
    Ok(reader.drawing)
}

struct Reader {
    drawing: Imported,
    height: f64,
    mm: f64,
    remaining: usize,
    skipped: bool,
    clips: bool,
}

impl Reader {
    fn read(
        &mut self,
        data: &[u8],
        resources: &Resources<'_>,
        mut transform: Transform,
        depth: usize,
    ) -> Result<(), String> {
        // Count each use of a form, including repeated references and cycles.
        if depth > 32 {
            return Err(invalid());
        }
        self.remaining = self
            .remaining
            .checked_sub(data.len())
            .ok_or_else(super::too_large)?;
        let mut stack = Vec::new();
        let mut path = PathBuilder::new();
        let mut ops = TypedIter::new(data);
        while let Some(op) = ops.next() {
            match op {
                Op::SaveState(_) => stack.push(transform),
                Op::RestoreState(_) => transform = stack.pop().ok_or_else(invalid)?,
                Op::Transform(m) => {
                    transform = transform.pre_concat(Transform::from_row(
                        m.0.as_f32(),
                        m.1.as_f32(),
                        m.2.as_f32(),
                        m.3.as_f32(),
                        m.4.as_f32(),
                        m.5.as_f32(),
                    ));
                }
                Op::MoveTo(p) => path.move_to(p.0.as_f32(), p.1.as_f32()),
                Op::LineTo(p) => path.line_to(p.0.as_f32(), p.1.as_f32()),
                Op::CubicTo(p) => path.cubic_to(
                    p.0.as_f32(),
                    p.1.as_f32(),
                    p.2.as_f32(),
                    p.3.as_f32(),
                    p.4.as_f32(),
                    p.5.as_f32(),
                ),
                Op::CubicStartTo(p) => {
                    let start = path.last_point().ok_or_else(invalid)?;
                    path.cubic_to(
                        start.x,
                        start.y,
                        p.0.as_f32(),
                        p.1.as_f32(),
                        p.2.as_f32(),
                        p.3.as_f32(),
                    );
                }
                Op::CubicEndTo(p) => {
                    let (x, y) = (p.2.as_f32(), p.3.as_f32());
                    path.cubic_to(p.0.as_f32(), p.1.as_f32(), x, y, x, y);
                }
                Op::RectPath(r) => {
                    let (x, y) = (r.0.as_f32(), r.1.as_f32());
                    let (right, top) = (x + r.2.as_f32(), y + r.3.as_f32());
                    path.move_to(x, y);
                    path.line_to(right, y);
                    path.line_to(right, top);
                    path.line_to(x, top);
                    path.close();
                }
                Op::ClosePath(_) => path.close(),
                Op::ClipNonZero(_) | Op::ClipEvenOdd(_) => self.clips = true,
                Op::EndPath(_) => path.clear(),
                Op::StrokePath(_)
                | Op::CloseAndStrokePath(_)
                | Op::FillPathEvenOdd(_)
                | Op::FillPathNonZero(_)
                | Op::FillPathNonZeroCompatibility(_)
                | Op::FillAndStrokeEvenOdd(_)
                | Op::FillAndStrokeNonZero(_)
                | Op::CloseFillAndStrokeEvenOdd(_)
                | Op::CloseFillAndStrokeNonZero(_) => {
                    let filled = !matches!(op, Op::StrokePath(_) | Op::CloseAndStrokePath(_));
                    if matches!(op, Op::CloseAndStrokePath(_)) {
                        path.close();
                    }
                    if let Some(p) = std::mem::take(&mut path).finish() {
                        let p = p.transform(transform).ok_or_else(invalid)?;
                        add_path(&p, self.height, self.mm, filled, &mut self.drawing.loops);
                    }
                }
                Op::XObject(name) => {
                    let object = resources.get_x_object(name.0).ok_or_else(invalid)?;
                    let dict = object.dict();
                    if dict
                        .get::<Name>(b"Subtype")
                        .is_none_or(|n| n.as_str() != "Form")
                    {
                        self.skipped = true;
                        continue;
                    }
                    let mut local = transform;
                    if let Some(matrix) = dict.get::<Array>(b"Matrix") {
                        let mut values = matrix.iter::<Number>().map(|n| n.as_f32());
                        let mut next = || values.next().ok_or_else(invalid);
                        local = local.pre_concat(Transform::from_row(
                            next()?,
                            next()?,
                            next()?,
                            next()?,
                            next()?,
                            next()?,
                        ));
                    }
                    let nested = dict
                        .get(b"Resources")
                        .map(|r| Resources::from_parent(r, resources.clone()));
                    self.read(
                        &object.decoded().map_err(|_| invalid())?,
                        nested.as_ref().unwrap_or(resources),
                        local,
                        depth + 1,
                    )?;
                }
                Op::InlineImage(_) | Op::BeginText(_) | Op::Shading(_) => self.skipped = true,
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
