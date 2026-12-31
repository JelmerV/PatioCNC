//! What an ordinary one-sheet job does when an inlay gives it a second sheet ([plan](../docs/plans/sheets.md)), read from its G-code:
//! what is no longer cut is said, no sheet comes over another one, and plugs keep off each other.
use patiocnc_core::commands::{self, generate as gen, project, sheets as cmd};
use patiocnc_core::document::Document;
use patiocnc_core::ids::{self, ObjectId, OperationId};
use patiocnc_core::model::{Machine, ProjectData, Stock};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::sheets::{self, PlugPlace, SheetOutput};
use patiocnc_core::split::{generate_files, Split};
use patiocnc_core::surface::SurfaceSpec;
use patiocnc_core::toolpath::{NoteCode, Output};
use patiocnc_core::tools::{boxes as tool, ShapeTool, ToolContext};
use patiocnc_core::{parts, setupsheet, shapes, Units};

fn doc(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

fn rect(d: &mut ProjectData, x: f64, y: f64, w: f64, h: f64) -> ObjectId {
    let mut l = shapes::new_rect([x, y], [x + w, y + h], 0.0, None);
    l.id = ids::fresh(d);
    let id = l.id;
    d.loops.push(l);
    id
}

/// A 200 × 150 sheet with an outline cut on it, one cut 60 mm to the right of it, and a shape for an inlay.
fn job() -> (ProjectData, ObjectId, ObjectId) {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.ops.clear();
    (d.stock.w, d.stock.h, d.stock.t) = (200.0, 150.0, 12.0);
    let on = rect(&mut d, 100.0, 60.0, 40.0, 40.0);
    let beside = rect(&mut d, 260.0, 60.0, 40.0, 40.0);
    shapes::add_operation(&mut d, &[on, beside].into(), OpKind::Outside);
    let inlay = rect(&mut d, 30.0, 40.0, 20.0, 10.0);
    (d, beside, inlay)
}

fn programs(d: &ProjectData) -> Vec<SheetOutput> {
    sheets::generate(d, Units::Metric).unwrap()
}

fn motion(out: &Output) -> Vec<String> {
    let moves = |l: &&String| ["G0", "G1", "G2", "G3"].iter().any(|g| l.starts_with(g));
    out.lines.iter().filter(moves).cloned().collect()
}

/// The farthest X of a program.
fn far(out: &Output) -> f64 {
    let xs = motion(out);
    let xs = xs.iter().flat_map(|l| l.split_whitespace());
    xs.filter_map(|w| w.strip_prefix('X')?.parse().ok())
        .fold(f64::MIN, f64::max)
}

fn beside_notes(out: &Output) -> Vec<String> {
    let notes = out.notes.iter();
    notes
        .filter(|n| n.code == NoteCode::BesideSheets)
        .map(|n| n.plain().to_string())
        .collect()
}

fn pairs(d: &ProjectData) -> Vec<(OperationId, OperationId)> {
    let of = |kind| d.ops.iter().filter(move |o| o.p.kind == kind).map(|o| o.id);
    of(OpKind::Inlay).zip(of(OpKind::Plug)).collect()
}

fn apart(d: &ProjectData) -> bool {
    let all: Vec<[f64; 4]> = sheets::all(d).iter().map(|s| s.rect()).collect();
    let meet =
        |a: &[f64; 4], b: &[f64; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    (all.iter().enumerate()).all(|(k, a)| all[k + 1..].iter().all(|b| !meet(a, b)))
}

/// A shape beside the stock is cut while there is one sheet. An inlay adds a second one, and then it is not: every output says so, and
/// what lies on the stock is cut as it would be without that shape.
#[test]
fn a_shape_beside_the_stock_is_said_once_an_inlay_adds_a_sheet() {
    let (d, beside, inlay) = job();
    let before = programs(&d);
    assert_eq!(before.len(), 1);
    assert!(far(&before[0].out) > 300.0);
    assert!(beside_notes(&before[0].out).is_empty());

    let mut doc = doc(d);
    commands::linked::add_inlay(&mut doc, &[inlay].into(), None).unwrap();
    let d = doc.data();
    let after = programs(d);
    assert_eq!(after.len(), 2);
    assert!(far(&after[0].out) < 200.0);
    let said = "1 shape with an operation lies beside the sheets, so it is not cut.";
    assert_eq!(beside_notes(&after[0].out), [said]);
    assert!(beside_notes(&after[1].out).is_empty(), "said once");

    let mut without = d.clone();
    without.loops.retain(|l| l.id != beside);
    for (a, b) in after.iter().zip(programs(&without)) {
        assert_eq!(motion(&a.out), motion(&b.out));
        assert!(beside_notes(&b.out).is_empty());
    }

    let files = generate_files(d, Units::Metric, Split::PerOperation).unwrap();
    let notes: Vec<usize> = files.iter().map(|f| beside_notes(&f.out).len()).collect();
    assert_eq!(notes, [1, 0, 0], "said once, with the first file");
    let info = setupsheet::SheetInfo {
        version: "test".into(),
    };
    let html = setupsheet::html(d, &after, Units::Metric, &info, "Job");
    assert!(html.contains(said));
}

/// The stock grows past where the plug's sheet lies, typed or to the machine's whole area for surfacing: that sheet makes room with its
/// plug, whose program stays as it was.
#[test]
fn a_larger_stock_never_comes_over_the_plugs_sheet() {
    let (d, _, inlay) = job();
    let mut doc = doc(d);
    commands::linked::add_inlay(&mut doc, &[inlay].into(), None).unwrap();
    let (was, x) = (programs(doc.data()), doc.data().sheets[0].x);

    let wide = Stock {
        w: x + 50.0,
        ..doc.data().stock.clone()
    };
    project::set_stock(&mut doc, wide, false).unwrap();
    let d = doc.data();
    assert!(d.stock.w > x && d.sheets[0].x > d.stock.w && apart(d));
    assert_eq!(motion(&programs(d)[1].out), motion(&was[1].out));

    let mut d = d.clone();
    d.machine = Some(Machine {
        x: 900.0,
        y: 700.0,
        ..Machine::default()
    });
    let mut doc = self::doc(d);
    let spec = SurfaceSpec {
        tool: doc.data().tools[0].id.clone(),
        depth: 0.5,
        pass: 0.5,
        stepover: 60.0,
        first: true,
        air: false,
        sheet: ObjectId::NONE,
    };
    gen::add_surfacing(&mut doc, &spec, true)
        .unwrap()
        .value
        .unwrap();
    let d = doc.data();
    assert_eq!((d.stock.w, d.stock.h), (900.0, 700.0));
    assert!(d.sheets[0].x > 900.0 && apart(d));
    let now = programs(d);
    assert_eq!(now.len(), 2);
    assert_eq!(motion(&now[1].out), motion(&was[1].out));
}

/// Two plugs put on one sheet lie apart there, linked or not, and a new sheet for the second has its own name.
#[test]
fn two_plugs_on_one_sheet_keep_off_each_other() {
    for linked in [true, false] {
        let (mut d, _, first) = job();
        let second = rect(&mut d, 30.0, 80.0, 20.0, 10.0);
        let mut doc = doc(d);
        for id in [first, second] {
            let sel = Selection::from([id]);
            if linked {
                commands::linked::add_inlay(&mut doc, &sel, None).unwrap();
            } else {
                project::add_inlay(&mut doc, &sel).unwrap();
            }
        }
        let pairs = pairs(doc.data());
        for (pocket, plug) in &pairs {
            if !linked {
                project::put_plug_on_sheet(&mut doc, *pocket, *plug, &PlugPlace::OwnBoard).unwrap();
            }
        }
        let names: Vec<&str> = (doc.data().sheets.iter())
            .map(|s| s.stock.name.as_str())
            .collect();
        assert_eq!(names, ["Plug", "Plug 2"]);

        let board = doc.data().sheets[0].id;
        let (pocket, plug) = pairs[1];
        project::put_plug_on_sheet(&mut doc, pocket, plug, &PlugPlace::Sheet(board)).unwrap();
        let d = doc.data();
        assert_eq!(d.sheets.len(), 1, "the second board goes: nothing is on it");
        let (a, b, on) = (
            cut_box(d, pairs[0].1),
            cut_box(d, plug),
            sheets::all(d)[1].rect(),
        );
        for p in [a, b] {
            assert!(p[0] >= on[0] && p[1] >= on[1] && p[2] <= on[2] && p[3] <= on[3]);
        }
        assert!(gap(a, b) > 9.99, "{linked}: {a:?} {b:?}");
        assert_eq!(programs(d).len(), 2);
    }
}

/// A new sheet for a plug is as large and thick as the sheet its pocket is on.
#[test]
fn a_new_board_is_like_the_pockets_own_sheet() {
    let (d, ..) = job();
    let mut doc = doc(d);
    let second = cmd::add(&mut doc, ObjectId::NONE).unwrap().value.id;
    let thin = Stock {
        w: 120.0,
        h: 90.0,
        t: 5.0,
        name: "Lid".into(),
        ..doc.data().stock.clone()
    };
    cmd::set_stock(&mut doc, second, thin).unwrap();
    let mut d = doc.data().clone();
    let (x, y) = (d.sheets[0].x, d.sheets[0].y);
    let pocket = rect(&mut d, x + 20.0, y + 20.0, 20.0, 10.0);
    let mut doc = self::doc(d);
    project::add_inlay(&mut doc, &[pocket].into()).unwrap();
    let (pocket, plug) = pairs(doc.data())[0];
    project::put_plug_on_sheet(&mut doc, pocket, plug, &PlugPlace::OwnBoard).unwrap();
    let made = &doc.data().sheets[1].stock;
    assert_eq!((made.w, made.h, made.t), (120.0, 90.0, 5.0));
}

/// A box outside the edited group is made again with more holes when the thickness changes in the Part editor. Those take ids no shape or
/// sheet made in the editor has, so the plug made there keeps its sheet.
#[test]
fn a_plug_from_the_part_editor_keeps_its_sheet_when_a_box_is_made_again() {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.ops.clear();
    (d.stock.w, d.stock.h, d.stock.t) = (2000.0, 2000.0, 12.0);
    let mut doc = doc(d);
    let ctx = FieldContext::default();
    let mut v = Values::defaults(tool::BOX.descriptor().fields);
    for (k, x) in [
        (tool::WIDTH, FieldValue::Length(300.0)),
        (tool::DEPTH, FieldValue::Length(200.0)),
        (tool::HEIGHT, FieldValue::Length(100.0)),
        (tool::DIV_W, FieldValue::Count(2)),
        (tool::DIV_D, FieldValue::Count(1)),
    ] {
        v.set(k, x, &ctx).unwrap();
    }
    let plan = tool::BOX.plan(&ToolContext::of(&doc), &v).unwrap();
    commands::tools::commit(&mut doc, &plan).unwrap();
    let mut d = doc.data().clone();
    let first = rect(&mut d, 10.0, 1500.0, 30.0, 20.0);
    parts::make_part(&mut d, &[first].into(), "G").unwrap();
    let inst = d.instances.last().unwrap().id;

    let mut sub = parts::edit_session(&d, inst).unwrap();
    let pocket = rect(&mut sub, 100.0, 1500.0, 40.0, 30.0);
    let mut session = self::doc(sub);
    commands::linked::add_inlay(&mut session, &[pocket].into(), None).unwrap();
    let thin = Stock {
        t: 3.0,
        ..session.data().stock.clone()
    };
    cmd::set_stock(&mut session, ObjectId::NONE, thin).unwrap();
    let holes = d.loops.len();
    let mut done = self::doc(d);
    let sub = session.data().clone();
    commands::parts::commit_session(&mut done, inst, "G", &sub).unwrap();

    let d = done.data();
    assert!(d.loops.len() > holes, "the box has more holes");
    let (_, plug) = pairs(d)[0];
    let on = (d.ops.iter()).find(|o| o.id == plug).unwrap().p.sheet;
    assert_eq!(on, Some(d.sheets[0].id));
    assert_eq!(programs(d).len(), 2);
}

/// A 200 × 150 sheet with an inlay of `size` at `at`, linked or not, and the two operations.
fn with_inlay(linked: bool, at: [f64; 2], size: [f64; 2]) -> (Document, OperationId, OperationId) {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.ops.clear();
    (d.stock.w, d.stock.h, d.stock.t) = (200.0, 150.0, 12.0);
    let sel = Selection::from([rect(&mut d, at[0], at[1], size[0], size[1])]);
    let mut doc = doc(d);
    if linked {
        commands::linked::add_inlay(&mut doc, &sel, None).unwrap();
    } else {
        project::add_inlay(&mut doc, &sel).unwrap();
    }
    let (pocket, plug) = pairs(doc.data())[0];
    (doc, pocket, plug)
}

fn cut_box(d: &ProjectData, op: OperationId) -> [f64; 4] {
    shapes::bbox_many(d.loops.iter().filter(|l| l.uses_operation(op))).unwrap()
}

/// How far two boxes are apart in x or in y, whichever is more; below zero when they are over each other.
fn gap(a: [f64; 4], b: [f64; 4]) -> f64 {
    (a[0] - b[2])
        .max(b[0] - a[2])
        .max(a[1] - b[3])
        .max(b[1] - a[3])
}

/// The plug's cutter goes round the plug, so the plug stays 10 mm from its pocket: a nearer place that is only free of it will not do.
#[test]
fn a_plug_is_put_where_its_cutter_has_room() {
    for linked in [true, false] {
        let (mut doc, pocket, plug) = with_inlay(linked, [80.3, 50.0], [80.0, 40.0]);
        let to = PlugPlace::Sheet(ObjectId::NONE);
        project::put_plug_on_sheet(&mut doc, pocket, plug, &to).unwrap();
        let d = doc.data();
        let (a, b) = (cut_box(d, pocket), cut_box(d, plug));
        assert!(gap(a, b) > 9.99, "{linked}: {a:?} {b:?}");
        assert!(b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= 200.0 && b[3] <= 150.0);
        programs(d);
    }
}

/// A linked plug that reaches both edges of its sheet is on it, whatever its width in the computer's arithmetic.
#[test]
fn a_linked_plug_fits_on_a_sheet_of_its_own_width() {
    for tenths in 101..400 {
        let w = f64::from(tenths) / 10.0;
        let (mut doc, pocket, plug) = with_inlay(true, [20.0, 20.0], [w, 20.0]);
        let narrow = Stock {
            w,
            h: 60.0,
            ..doc.data().stock.clone()
        };
        let made = cmd::add(&mut doc, ObjectId::NONE).unwrap().value.id;
        cmd::set_stock(&mut doc, made, narrow).unwrap();
        project::put_plug_on_sheet(&mut doc, pocket, plug, &PlugPlace::Sheet(made)).unwrap();
        shapes::linked::check_cutting(doc.data()).unwrap_or_else(|e| panic!("{w} mm wide: {e}"));
    }
}

/// Many small shapes along the edges leave the middle of a sheet free, and surfacing takes no place, also of a sheet made larger since.
#[test]
fn a_sheet_with_room_is_not_refused() {
    let (doc, pocket, plug) = with_inlay(false, [80.0, 60.0], [40.0, 30.0]);
    let made = 60;
    let mut d = doc.data().clone();
    d.stock.w = 300.0;
    let dots: Selection = (0..made)
        .map(|k| {
            let y = if k % 2 == 0 { 1.0 } else { 146.0 };
            rect(&mut d, 2.0 + 5.0 * f64::from(k / 2), y, 3.0, 3.0)
        })
        .collect();
    shapes::add_operation(&mut d, &dots, OpKind::Pocket);
    let mut doc = self::doc(d);
    let spec = SurfaceSpec {
        tool: doc.data().tools[0].id.clone(),
        depth: 0.5,
        pass: 0.5,
        stepover: 60.0,
        first: true,
        air: false,
        sheet: ObjectId::NONE,
    };
    gen::add_surfacing(&mut doc, &spec, false)
        .unwrap()
        .value
        .unwrap();
    let wide = Stock {
        w: 330.0,
        ..doc.data().stock.clone()
    };
    project::set_stock(&mut doc, wide, false).unwrap();
    let to = PlugPlace::Sheet(ObjectId::NONE);
    project::put_plug_on_sheet(&mut doc, pocket, plug, &to).unwrap();
    assert_eq!(cut_box(doc.data(), plug), [130.0, 60.0, 170.0, 90.0]);
}
