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

fn drawable(shape: &LoopData) -> bool {
    let min_points = if shape.closed() { 3 } else { 2 };
    shape.pts.len() / 2 >= min_points
}

fn includes(project: &ProjectData, selection: Option<&Selection>, shape: &LoopData) -> bool {
    drawable(shape)
        && selection.map_or_else(
            || !project.shape_hidden(shape),
            |ids| ids.contains(&shape.id),
        )
}

pub fn can_export(project: &ProjectData, selection: Option<&Selection>) -> bool {
    if project
        .loops
        .iter()
        .any(|shape| includes(project, selection, shape))
    {
        return true;
    }
    let shown = crate::nesting::shown_where(project, drawable);
    project.instances.iter().any(|i| {
        !i.hide && selection.is_none_or(|ids| ids.contains(&i.id)) && shown.contains(&i.part)
    })
}

/// With no selection, export the visible drawing, the placed Parts included. A selected array original includes its copies, and a
/// selected instance of a Part is the shapes it places.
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
    let placed = match project.instances.is_empty() {
        true => vec![],
        false => crate::expand::for_display(project).shapes,
    };
    let placed: Vec<&LoopData> = placed
        .iter()
        .filter(|s| {
            s.source
                .instance
                .is_some_and(|i| selection.is_none_or(|ids| ids.contains(&i)))
        })
        .map(|s| &s.geometry)
        .filter(|shape| drawable(shape))
        .collect();
    if contours.is_empty() && placed.is_empty() {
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
    contours.extend(placed);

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
    fn drawing_export_follows_visible_placements_inside_groups() {
        use crate::ids::ObjectId;
        use crate::model::{PartDef, PartInstance};
        let mut d = blank_project().data;
        let child = PartInstance {
            id: ObjectId::from_wire(2),
            part: ObjectId::from_wire(3),
            hide: true,
            ..Default::default()
        };
        d.parts = vec![
            PartDef {
                id: ObjectId::from_wire(1),
                children: vec![child.clone()],
                ..Default::default()
            },
            PartDef {
                id: child.part,
                loops: vec![new_rect([0., 0.], [10., 10.], 0., None)],
                ..Default::default()
            },
        ];
        d.instances = vec![PartInstance {
            id: ObjectId::from_wire(4),
            part: d.parts[0].id,
            ..Default::default()
        }];
        let selection = Selection::from([d.instances[0].id]);
        for visible in [false, true] {
            if visible {
                d.parts[0].children.push(PartInstance {
                    id: ObjectId::from_wire(5),
                    hide: false,
                    ..child.clone()
                });
            }
            for sel in [None, Some(&selection)] {
                assert_eq!(can_export(&d, sel), visible);
                for format in [Format::Svg, Format::Dxf] {
                    assert_eq!(encode(&d, sel, format).is_some(), visible);
                }
            }
        }
    }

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
    fn placed_parts_are_in_the_drawing_and_a_selected_one_is_its_shapes() {
        let mut project = blank_project().data;
        project.loops = vec![
            new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None),
            new_rect([20.0, 0.0], [30.0, 10.0], 0.0, None),
        ];
        crate::ids::normalize(&mut project);
        let sel = crate::selection::Selection::from([project.loops[1].id]);
        let first = crate::parts::make_part(&mut project, &sel, "Plate").unwrap();
        let second = crate::parts::duplicate_instance(&mut project, first, 40.0, 0.0).unwrap();
        let boxes = |project: &ProjectData, sel: Option<&Selection>| {
            assert_eq!(
                can_export(project, sel),
                encode(project, sel, Format::Svg).is_some()
            );
            let dxf = encode(project, sel, Format::Dxf)?;
            let made = crate::dxf::import(dxf.as_bytes()).unwrap().loops;
            Some(
                made.iter()
                    .map(|l| crate::shapes::bbox(l).unwrap()[0])
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(boxes(&project, None), Some(vec![0.0, 20.0, 60.0]));
        let one = Selection::from([second]);
        assert_eq!(boxes(&project, Some(&one)), Some(vec![60.0]));
        // a drawing of Parts only is a drawing; what is hidden stays out, as with shapes
        project.loops.clear();
        project.instances[0].hide = true;
        assert_eq!(boxes(&project, None), Some(vec![60.0]));
        project.instances[1].hide = true;
        assert_eq!(boxes(&project, None), None);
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
