use crate::imports::{decode, drawing, FORMATS};
use crate::svg::Imported;

// Generate a tiny document in memory, including an independently transformed form.
fn document(page_options: &str, content: &str, form: &str, pages: usize) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!("<< /Type /Pages /Count {pages} /Kids [{}] >>", "3 0 R ".repeat(pages)),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 144 72] {page_options} /Resources << /XObject << /Tile 5 0 R >> >> /Contents 4 0 R >>"),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        format!("<< /Type /XObject /Subtype /Form /BBox [0 0 36 36] /Matrix [1 0 0 1 18 0] /Length {} >>\nstream\n{form}\nendstream", form.len()),
    ];
    let mut pdf = "%PDF-1.6\n".to_owned();
    let mut xref = "xref\n0 6\n0000000000 65535 f \n".to_owned();
    for (i, object) in objects.iter().enumerate() {
        xref.push_str(&format!("{:010} 00000 n \n", pdf.len()));
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let offset = pdf.len();
    pdf.push_str(&format!(
        "{xref}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF\n"
    ));
    pdf.into_bytes()
}

fn read(options: &str, content: &str, form: &str) -> Imported {
    drawing(decode(FORMATS, "art.PDF", document(options, content, form, 1)).unwrap()).unwrap()
}

#[test]
fn white_compound_fill_closes_each_contour_and_skips_clip_border() {
    let d = read(
        "",
        "0 0 144 72 re W n 1 g q 1 0 0 1 36 18 cm
        0 0 m 0 36 72 36 72 0 c 18 9 m 36 18 l 54 9 l f* Q
        0 0 m 72 0 l S",
        "",
    );
    assert_eq!(d.loops.len(), 3);
    assert_eq!(d.loops[0].c, 1);
    assert!(d.loops[0].pts.len() > 20);
    assert_eq!(&d.loops[0].pts[..2], &[12700, 6350]);
    assert_eq!(d.loops[1].c, 1);
    assert_eq!(d.loops[2].c, 0);
    assert_eq!(d.loops[2].pts, [0, 0, 25400, 0]);
    assert_eq!(d.warnings.len(), 1);
}

#[test]
fn page_rotation_crop_and_user_units_preserve_physical_size() {
    let d = read(
        "/CropBox [18 0 126 72] /Rotate 90 /UserUnit 2",
        "18 0 m 54 36 l S",
        "",
    );
    assert!((d.width_mm - 50.8).abs() < 0.001);
    assert!((d.height_mm - 76.2).abs() < 0.001);
    assert_eq!(d.loops[0].pts, [0, 76200, 25400, 50800]);
}

#[test]
fn form_matrix_is_local_and_combined_paint_emits_one_outline() {
    let d = read("", "q 2 0 0 2 0 0 cm /Tile Do Q /Tile Do", "0 0 18 18 re B");
    assert_eq!(d.loops.len(), 2);
    assert_eq!(
        d.loops[0].pts,
        [12700, 0, 25400, 0, 25400, 12700, 12700, 12700]
    );
    assert_eq!(d.loops[1].pts, [6350, 0, 12700, 0, 12700, 6350, 6350, 6350]);
}

#[test]
fn text_and_unpainted_paths_produce_warnings_without_shapes() {
    let d = read("", "BT (Hello) Tj ET 0 0 36 36 re n", "");
    assert!(d.loops.is_empty());
    assert_eq!(d.warnings.len(), 2);
}

#[test]
fn recursive_forms_are_refused() {
    assert!(super::import(document("", "/Tile Do", "/Tile Do", 1)).is_err());
}

#[test]
fn repeated_pages_are_not_superimposed() {
    let d = super::import(document("", "0 0 18 18 re f", "", 2)).unwrap();
    assert_eq!(d.loops.len(), 1);
    assert_eq!(d.warnings.len(), 1);
}
