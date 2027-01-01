//! Annotations added after the post renders must obey its comment style, numbering and line ending too.
use patiocnc_core::{
    generate, load_project,
    model::PostPackage,
    post::{Dialect, PropValue},
    sheets,
    split::{generate_files, Split},
    Units,
};
use std::fs;
use std::path::Path;

fn project(style: &str, numbered: bool) -> patiocnc_core::ProjectData {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut d = load_project(
        &fs::read_to_string(root.join("tests/data/hardware_m0_aircut.project.json")).unwrap(),
    )
    .unwrap()
    .data;
    let src = Dialect::Grbl
        .source()
        .replace("comments = \"paren\"", &format!("comments = \"{style}\""))
        .replace("line_ending = \"lf\"", "line_ending = \"crlf\"")
        .replace("?stop: M0 ; {message}", "?stop: M0")
        .replace("?optional_stop: M1 ; {message}", "?optional_stop: M1");
    let m = d.machine.get_or_insert_with(Default::default);
    m.post = Some("local".into());
    m.post_package = Some(PostPackage::new(
        "machines/comments",
        [("post.toml".to_string(), src)].into(),
    ));
    m.post_props.clear();
    m.post_props
        .insert("line_numbers".into(), PropValue::Bool(numbered));
    d
}

fn check(out: &patiocnc_core::Output, style: &str, numbered: bool) {
    let text = out.program_text();
    assert!(
        text.ends_with("\r\n") && !text.replace("\r\n", "").contains(['\r', '\n']),
        "uniform CRLF"
    );
    let lines: Vec<_> = out
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if numbered {
                let prefix = format!("N{} ", (i + 1) * 10);
                l.strip_prefix(&prefix).expect("continuous numbering")
            } else {
                l.as_str()
            }
        })
        .collect();
    assert!(
        lines
            .iter()
            .all(|l| !l.split(';').next().unwrap().contains(['(', ')'])),
        "no parenthesized annotations outside semicolon comments"
    );
    if style == "none" {
        assert!(lines.iter().all(|l| !l.contains(';')), "no comments at all");
    } else {
        assert_eq!(lines[0], "; Summary, written by PatioCNC");
    }
}

#[test]
fn whole_and_split_exports_obey_the_posts_annotation_style() {
    for style in ["none", "semicolon"] {
        for numbered in [false, true] {
            let d = project(style, numbered);
            let raw = generate(&d, Units::Metric).unwrap();
            let whole = sheets::generate(&d, Units::Metric).unwrap();
            check(&whole[0].out, style, numbered);
            // Added comments never change the moves the final text describes.
            let before = patiocnc_core::verify::trace(&raw.lines);
            let after = patiocnc_core::verify::trace(&whole[0].out.lines);
            assert_eq!(
                (before.cut_moves, before.cut_len_mm),
                (after.cut_moves, after.cut_len_mm)
            );
            for mode in [Split::PerOperation, Split::PerTool] {
                let files = generate_files(&d, Units::Metric, mode).unwrap();
                assert!(files.len() > 1);
                for f in &files {
                    check(&f.out, style, numbered);
                }
                if style == "semicolon" {
                    assert!(files[0].out.lines.iter().any(|l| l.contains("; File 1 of")));
                    if mode == Split::PerOperation {
                        assert!(files[0]
                            .out
                            .lines
                            .iter()
                            .any(|l| l.contains("; After this file:")));
                    }
                    assert!(files[1]
                        .out
                        .lines
                        .iter()
                        .any(|l| l.contains("; Before you start:")));
                }
            }
            // A plug on a sheet of its own gets the same annotation rules as the first sheet.
            let mut inlay = patiocnc_core::shapes::blank_project().data;
            inlay.machine = d.machine.clone();
            inlay.loops.push(patiocnc_core::shapes::new_rect(
                [30.0, 40.0],
                [50.0, 50.0],
                0.0,
                None,
            ));
            patiocnc_core::ids::normalize(&mut inlay);
            let inlay_sel: patiocnc_core::selection::Selection =
                [inlay.loops[0].id].into_iter().collect();
            patiocnc_core::shapes::add_operation(
                &mut inlay,
                &inlay_sel,
                patiocnc_core::opkind::OpKind::Inlay,
            );
            let (pocket, plug) = (inlay.ops[0].id, inlay.ops[1].id);
            let board = patiocnc_core::sheets::plug_stock(&inlay.stock);
            patiocnc_core::shapes::put_plug_on_sheet(
                &mut inlay,
                pocket,
                plug,
                &patiocnc_core::sheets::PlugPlace::New(board),
            )
            .unwrap();
            let parts = sheets::generate(&inlay, Units::Metric).unwrap();
            assert_eq!(parts.len(), 2);
            for p in &parts {
                check(&p.out, style, numbered);
            }
        }
    }
}
