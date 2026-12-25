//! Importing a drawing as one group (`groups::import`).
use super::*;
use patiocnc_core::ids::LayerId;
use patiocnc_core::imports::{decode_with, drawing, Options, FORMATS};
use patiocnc_core::svg::{ImpLayer, Imported};
use patiocnc_core::{expand, objects, pick};

const SVG: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
<path fill="none" stroke="#000" d="M10 10 C 20 0 40 0 50 10 L50 30 L10 30 Z"/>
<circle fill="none" stroke="#000" cx="70.3" cy="20.7" r="8.1"/>
<rect fill="none" stroke="#000" x="10" y="40" width="30" height="10"/></svg>"##;

fn dxf() -> Vec<u8> {
    let circle = |layer: &str, x: f64| format!("0\nCIRCLE\n8\n{layer}\n10\n{x}\n20\n10\n40\n3\n");
    let layers = "0\nLAYER\n2\nCut\n70\n0\n62\n1\n0\nLAYER\n2\nGuide\n70\n4\n62\n5\n";
    let shapes = [
        circle("Cut", 10.0),
        circle("Guide", 30.0),
        circle("Cut", 50.0),
    ]
    .concat();
    format!("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n{layers}0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{shapes}0\nENDSEC\n0\nEOF\n").into_bytes()
}

fn pdf() -> Vec<u8> {
    let draw = "0 0 36 36 re S 72 0 m 100 36 l S";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 144 72] /Resources << >> /Contents 4 0 R >>"
            .to_owned(),
        format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()),
    ];
    let mut pdf = "%PDF-1.6\n".to_owned();
    let mut xref = "xref\n0 5\n0000000000 65535 f \n".to_owned();
    for (i, object) in objects.iter().enumerate() {
        xref.push_str(&format!("{:010} 00000 n \n", pdf.len()));
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let at = pdf.len();
    pdf.push_str(&format!(
        "{xref}trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{at}\n%%EOF\n"
    ));
    pdf.into_bytes()
}

/// The shapes of a drawing added as loose ones, on the project's layers with the names the file has.
fn place_loose(doc: &mut Document, imp: Imported, by: [f64; 2]) {
    scripted::run(doc, None, |d| {
        let layers: Vec<LayerId> = (imp.layers.iter())
            .map(|il| {
                let there = d.all_layers().into_iter().find(|l| l.name == il.name);
                there.map(|l| l.id).unwrap_or_else(|| {
                    let id = d.add_layer(&il.name);
                    let l = d.layer_mut(id).unwrap();
                    (l.hidden, l.locked) = (il.hidden, il.locked);
                    if let Some(c) = il.color {
                        l.color = hex_rgb(c);
                    }
                    id
                })
            })
            .collect();
        for mut l in imp.loops {
            shapes::translate(&mut l, by[0], by[1]);
            l.set_operation(None);
            l.lay = l.lay.map(|n| layers[n.get() as usize - 1]);
            l.id = ObjectId::default();
            d.loops.push(l);
            patiocnc_core::ids::normalize(d);
        }
    })
    .unwrap();
    let new = (doc.data().loops.iter().rev()).take_while(|l| l.ops.is_empty());
    let new: Selection = new.map(|l| l.id).collect();
    doc.set_selection(new);
}

fn read(path: &str, bytes: Vec<u8>) -> Imported {
    let options = Options { keep_curves: true };
    drawing(decode_with(FORMATS, path, bytes, &options).unwrap()).unwrap()
}

fn files() -> [(&'static str, Vec<u8>, usize); 3] {
    [
        ("a.svg", SVG.to_vec(), 3),
        ("a.dxf", dxf(), 3),
        ("a.pdf", pdf(), 2),
    ]
}

const AT: [f64; 2] = [20.1234, 7.77];

#[test]
fn a_drawing_becomes_one_named_group_in_one_step() {
    for (path, bytes, n) in files() {
        let mut doc = document(grid(OpKind::Online));
        let start = doc.data().clone();
        let from = read(path, bytes.clone());
        let curves = from.loops.iter().filter(|l| l.native().is_some()).count();
        assert!(curves > 0 || path == "a.pdf", "{path}");
        let made = done(groups::import(
            &mut doc,
            read(path, bytes),
            "Side panel",
            AT,
        ));
        assert_eq!(made.notices, [""; 0], "{path}");
        let d = doc.data();
        assert_eq!(
            d.instances.iter().map(|i| i.id).collect::<Selection>(),
            made.selection
        );
        assert_eq!((d.loops.len(), d.parts.len(), d.groups.len()), (9, 1, 0));
        let part = &d.parts[0];
        assert_eq!(
            (part.name.as_str(), part.loops.len(), part.whole),
            ("Side panel", n, false)
        );
        assert_eq!(
            part.loops.iter().filter(|l| l.native().is_some()).count(),
            curves
        );
        assert!(part
            .loops
            .iter()
            .all(|l| l.grp.is_none() && l.ops.is_empty()));
        // in Operations a click takes one outline
        let l = &patiocnc_core::parts::placed_shapes(d, |_| true)[0].1;
        let p = [l.pts[0] as f64 / 1000.0, l.pts[1] as f64 / 1000.0];
        let hit = pick::edge(d, p, 0.01, true, &Selection::new()).unwrap();
        assert_eq!(
            (hit.instance, pick::whole_group(d, &hit)),
            (made.selection.first().copied(), None)
        );
        let text = save_project(&project_for_save(doc.file(), "x")).unwrap();
        let saved = load_project(&text).unwrap().data;
        assert_eq!((&saved.loops, &saved.parts), (&d.loops, &d.parts), "{path}");
        assert_eq!(
            (&saved.instances, &saved.layers),
            (&d.instances, &d.layers),
            "{path}"
        );
        assert_eq!(doc.history().undo_len(), 1);
        assert_eq!(doc.history().undo_label(0), "Import Side panel");
        doc.undo(Scope::All).unwrap();
        assert!(same(doc.data(), &start));
        doc.redo(Scope::All).unwrap();
        assert_eq!(doc.data().parts.len(), 1);
    }
}

/// Layers go by name, keep what the project made of them, and new ones come as the file has them.
#[test]
fn the_layers_of_the_file_are_kept() {
    let mut doc = document(grid(OpKind::Online));
    let cut = scripted::run(&mut doc, None, |d| d.add_layer("Cut"))
        .unwrap()
        .value;
    let g = one(&done(groups::import(
        &mut doc,
        read("a.dxf", dxf()),
        "a",
        AT,
    )));
    let d = doc.data();
    let guide = d.layers.iter().find(|l| l.name == "Guide").unwrap();
    assert!(guide.locked, "locked in the file");
    let on: Vec<LayerId> = d.parts[0].loops.iter().map(|l| d.layer_of(l)).collect();
    assert_eq!(on, [cut, guide.id, cut]);
    assert!(!d.instances[0].lock, "the layer holds it, not the group");
    assert_eq!(d.layers.iter().filter(|l| l.name == "Cut").count(), 1);
    let cuts: Selection = [d.parts[0].loops[0].id, d.parts[0].loops[2].id].into();
    assert_eq!(objects::select_layer(d, cut), cuts);
    // again: the same layers, a group of its own
    let again = one(&done(groups::import(
        &mut doc,
        read("a.dxf", dxf()),
        "a",
        [0.0; 2],
    )));
    assert!(again != g && doc.data().parts.len() == 2);
    assert_eq!(doc.data().layers.len(), d_layers(&doc));
}

fn d_layers(doc: &Document) -> usize {
    let names: std::collections::BTreeSet<_> = doc.data().layers.iter().map(|l| &l.name).collect();
    names.len()
}

/// The program is the one the same file gives when it comes in as before, for an operation on its layer that is there already, for one
/// added to all of it, and with a shape drawn or grouped before it.
#[test]
fn the_program_is_that_of_loose_shapes() {
    for kind in [
        OpKind::Online,
        OpKind::Outside,
        OpKind::Pocket,
        OpKind::Draw,
    ] {
        for (path, bytes, _) in files() {
            let mut d = grid(kind);
            (d.stock.w, d.stock.h) = (400.0, 300.0);
            // the file's shapes on no layer go on the first, and the operation cuts it
            d.ops[0].p.layers = vec![LayerId::FIRST];
            let mut old = document(d);
            done(groups::group(&mut old, &ids(&[2, 6])));
            let mut new = document(old.data().clone());
            let far = [200.5004, 60.25];
            let base = programs(old.data());
            place_loose(&mut old, read(path, bytes.clone()), far);
            done(groups::import(&mut new, read(path, bytes), "a", far));
            assert_eq!(shapes_cut(new.data()), shapes_cut(old.data()), "{path}");
            let program = programs(old.data());
            assert!(
                program == programs(new.data()),
                "{kind:?} {path}: other program"
            );
            let text = |all: &[Result<(String, Vec<_>), String>]| -> Vec<_> {
                all.iter().map(|p| p.clone().map(|p| p.0)).collect()
            };
            // the layers of the DXF file are its own, and that operation does not cut them
            let as_before = text(&program) == text(&base);
            assert_eq!(as_before, path == "a.dxf", "{kind:?} {path}");
            for doc in [&mut old, &mut new] {
                let sel = doc.selection().clone();
                patiocnc_core::commands::add_operation(doc, &sel, OpKind::Online).unwrap();
            }
            let after = programs(old.data());
            assert!(after != program || after.iter().any(Result::is_err));
            assert!(
                after == programs(new.data()),
                "{kind:?} {path}: other program"
            );
        }
    }
}

#[test]
fn a_drawing_of_one_shape_is_that_shape() {
    let mut doc = document(grid(OpKind::Online));
    let one_shape = || {
        let mut from = read("a.svg", SVG.to_vec());
        from.loops.truncate(1);
        from
    };
    let id = one(&done(groups::import(&mut doc, one_shape(), "Panel", AT)));
    let d = doc.data();
    assert!(d.parts.is_empty() && d.groups.is_empty() && d.loops.len() == 10);
    let l = d.loops.iter().find(|l| l.id == id).unwrap();
    assert!(l.name == "Panel" && l.native().is_some() && l.grp.is_none());
    doc.undo(Scope::All).unwrap();
    // without a name it has none, and a group gets the next free one
    let id = one(&done(groups::import(&mut doc, one_shape(), " ", AT)));
    assert!(doc
        .data()
        .loops
        .iter()
        .any(|l| l.id == id && l.name.is_empty()));
    done(groups::import(
        &mut doc,
        read("a.svg", SVG.to_vec()),
        "",
        AT,
    ));
    assert_eq!(doc.data().parts[0].name, "Group 1");
}

#[test]
fn nothing_to_import_changes_nothing() {
    let mut doc = document(grid(OpKind::Online));
    let empty = Imported {
        loops: vec![],
        layers: vec![ImpLayer {
            name: "Lines".into(),
            color: None,
            hidden: false,
            locked: false,
        }],
        width_mm: 0.0,
        height_mm: 0.0,
        warnings: vec!["Nothing in this file can be drawn.".into()],
    };
    let why = refused(&mut doc, |doc| groups::import(doc, empty, "a", AT));
    assert_eq!(why, "Nothing in this file can be drawn.");
}

/// A project that can place no more groups takes the shapes loose, and says so.
#[test]
fn a_drawing_that_cannot_be_a_group_comes_in_loose() {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let b = one(&done(groups::group(
        &mut doc,
        &[a, ObjectId::from_wire(3)].into(),
    )));
    // 20 groups in each of the 10,000 cells: as many as may be placed
    let cells = GridArray {
        cols: 100,
        rows: 100,
        sx: 200.0,
        sy: 200.0,
        ..GridArray::default()
    };
    scripted::run(&mut doc, None, |d| {
        d.ops.clear();
        d.parts.iter_mut().for_each(|p| p.loops.truncate(1));
        for _ in 1..19 {
            let id = patiocnc_core::ids::fresh(d);
            let outer = d.parts.iter_mut().find(|p| !p.children.is_empty()).unwrap();
            let copy = PartInstance {
                id,
                ..outer.children[0].clone()
            };
            outer.children.push(copy);
        }
        patiocnc_core::arrays::create_for(d, &[b].into(), cells.clone());
    })
    .unwrap();
    assert_eq!(expand::cutting(doc.data()).loops.len(), 6 + 200_000);
    let made = done(groups::import(
        &mut doc,
        read("a.svg", SVG.to_vec()),
        "a",
        AT,
    ));
    assert_eq!((made.selection.len(), made.notices.len()), (3, 1));
    assert!(
        made.notices[0].contains("loose") && made.notices[0].contains("more shapes than"),
        "{:?}",
        made.notices
    );
    assert_eq!((doc.data().loops.len(), doc.data().parts.len()), (9, 2));
}
