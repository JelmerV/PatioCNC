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
    assert_eq!(notes, [1, 0]);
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
        let cut = |op| shapes::bbox_many(d.loops.iter().filter(|l| l.uses_operation(op))).unwrap();
        let (a, b, on) = (cut(pairs[0].1), cut(plug), sheets::all(d)[1].rect());
        for p in [a, b] {
            assert!(p[0] >= on[0] && p[1] >= on[1] && p[2] <= on[2] && p[3] <= on[3]);
        }
        let gap = (a[0] - b[2])
            .max(b[0] - a[2])
            .max(a[1] - b[3])
            .max(b[1] - a[3]);
        assert!(gap > 9.9, "{linked}: {a:?} {b:?}");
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
