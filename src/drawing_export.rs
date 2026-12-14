//! Export the editor's 2D contours in millimetres.
use crate::model::{LoopData, ProjectData};
use crate::selection::Selection;
use crate::shapes::{bbox_many, S};
use std::collections::BTreeSet;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug)]
pub enum Format {
    Svg,
    Dxf,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Dxf => "dxf",
        }
    }
}

fn includes(project: &ProjectData, selection: Option<&Selection>, shape: &LoopData) -> bool {
    let min_points = if shape.closed() { 3 } else { 2 };
    shape.pts.len() / 2 >= min_points
        && selection.map_or_else(
            || !project.shape_hidden(shape),
            |ids| ids.contains(&shape.id),
        )
}

pub fn can_export(project: &ProjectData, selection: Option<&Selection>) -> bool {
    project
        .loops
        .iter()
        .any(|shape| includes(project, selection, shape))
}

/// With no selection, export the visible drawing. A selected array original includes its copies.
/// Returns no file when the requested scope has no exportable geometry.
pub fn encode(
    project: &ProjectData,
    selection: Option<&Selection>,
    format: Format,
) -> Option<String> {
    let included = |shape: &LoopData| includes(project, selection, shape);
    let mut contours: Vec<_> = project
        .loops
        .iter()
        .filter(|shape| included(shape))
        .collect();
    if contours.is_empty() {
        return None;
    }
    let array_ids: BTreeSet<_> = contours.iter().filter_map(|shape| shape.arr).collect();
    let copies: Vec<_> = project
        .arrays
        .iter()
        .filter(|array| array_ids.contains(&array.id))
        .flat_map(|array| crate::arrays::copies_of(project, array))
        .collect();
    contours.extend(
        copies
            .iter()
            .map(|copy| &copy.shape)
            .filter(|shape| included(shape)),
    );

    match format {
        Format::Svg => svg(&contours),
        Format::Dxf => Some(dxf(&contours)),
    }
}

fn svg(contours: &[&LoopData]) -> Option<String> {
    let [left, bottom, right, top] = bbox_many(contours.iter().copied())?;
    // Pad the page so the outline stroke fits, even for a horizontal or vertical line.
    let x = left - 0.1;
    let y = -top - 0.1;
    let width = right - left + 0.2;
    let height = top - bottom + 0.2;
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.3}mm\" height=\"{height:.3}mm\" viewBox=\"{x:.3} {y:.3} {width:.3} {height:.3}\">\n"
    );
    out.push_str(
        "  <g fill=\"none\" stroke=\"black\" stroke-width=\"0.1\" stroke-linejoin=\"round\">\n",
    );
    for shape in contours {
        let tag = if shape.closed() {
            "polygon"
        } else {
            "polyline"
        };
        let _ = write!(out, "    <{tag} points=\"");
        for (i, p) in shape.pts.chunks_exact(2).enumerate() {
            if i != 0 {
                out.push(' ');
            }
            let _ = write!(out, "{:.3},{:.3}", p[0] as f64 / S, -(p[1] as f64) / S);
        }
        out.push_str("\"/>\n");
    }
    out.push_str("  </g>\n</svg>\n");
    Some(out)
}

fn dxf(contours: &[&LoopData]) -> String {
    // AutoCAD 2000 supports lightweight polylines and declares millimetres with INSUNITS=4.
    let mut out = String::from(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n9\n$MEASUREMENT\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
    );
    for shape in contours {
        let count = shape.pts.len() / 2;
        let closed = u8::from(shape.closed());
        let _ = write!(
            out,
            "0\nLWPOLYLINE\n100\nAcDbEntity\n8\n0\n100\nAcDbPolyline\n90\n{count}\n70\n{closed}\n"
        );
        for p in shape.pts.chunks_exact(2) {
            let _ = write!(
                out,
                "10\n{:.3}\n20\n{:.3}\n",
                p[0] as f64 / S,
                p[1] as f64 / S
            );
        }
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GridArray;
    use crate::shapes::{blank_project, new_poly, new_rect};

    #[test]
    fn both_formats_export_visible_contours_or_the_selected_array() {
        let mut project = blank_project().data;
        let mut rect = new_rect([-20.0, -10.0], [-10.0, 5.0], 0.0, None);
        rect.id = crate::ids::ObjectId::from_wire(1);
        rect.arr = Some(1);
        let mut line = new_poly(&[[30.0, 40.0], [31.0, 45.0]], false, None).unwrap();
        line.id = crate::ids::ObjectId::from_wire(2);
        let mut hidden = new_rect([100.0, 100.0], [110.0, 110.0], 0.0, None);
        hidden.id = crate::ids::ObjectId::from_wire(3);
        hidden.hide = true;
        project.loops = vec![rect, line, hidden];
        project.arrays = vec![GridArray {
            id: 1,
            cols: 2,
            rows: 1,
            ..Default::default()
        }];
        let selected = crate::selection::Selection::from([crate::ids::ObjectId::from_wire(1)]);

        for (format, read) in [
            (Format::Svg, crate::svg::import as fn(&[u8]) -> _),
            (Format::Dxf, crate::dxf::import),
        ] {
            let drawing = encode(&project, None, format).unwrap();
            let imported = read(drawing.as_bytes()).unwrap();
            assert_eq!(imported.loops.len(), 3);
            assert_eq!(
                imported.loops.iter().filter(|shape| shape.closed()).count(),
                2
            );

            let selection = encode(&project, Some(&selected), format).unwrap();
            let imported = read(selection.as_bytes()).unwrap();
            assert_eq!(imported.loops.len(), 2);
            let [x0, y0, x1, y1] = bbox_many(&imported.loops).unwrap();
            assert!((x1 - x0 - 25.0).abs() < 0.002);
            assert!((y1 - y0 - 15.0).abs() < 0.002);
            assert!(encode(&project, Some(&BTreeSet::new()), format).is_none());
            assert!(encode(
                &project,
                Some(&crate::selection::Selection::from([
                    crate::ids::ObjectId::from_wire(99)
                ])),
                format
            )
            .is_none());
        }

        let dxf = encode(&project, Some(&selected), Format::Dxf).unwrap();
        let imported = crate::dxf::import(dxf.as_bytes()).unwrap();
        assert_eq!(bbox_many(&imported.loops), Some([-20.0, -10.0, 5.0, 5.0]));
    }

    #[test]
    fn svg_exports_a_horizontal_line_with_a_nonzero_page_height() {
        let mut project = blank_project().data;
        project.loops = vec![new_poly(&[[2.0, 3.0], [12.0, 3.0]], false, None).unwrap()];
        let svg = encode(&project, None, Format::Svg).unwrap();
        let imported = crate::svg::import(svg.as_bytes()).unwrap();
        assert_eq!(imported.loops[0].pts, vec![100, 100, 10_100, 100]);
        assert!(!imported.loops[0].closed());
    }
}
