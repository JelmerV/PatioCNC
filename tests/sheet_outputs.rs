//! What the outputs say about a project with several sheets ([plan](../docs/plans/sheets.md), MS3): split files, out-of-date
//! operations, the drawing's findings, the setup sheet and `patio-gcode --sheet`, each per sheet.
use std::collections::BTreeSet;
use std::process::Command;

use patiocnc_core::checks::{self, Kind};
use patiocnc_core::commands::sheets as cmd;
use patiocnc_core::document::Document;
use patiocnc_core::ids::{self, ObjectId, OperationId};
use patiocnc_core::model::{Machine, Operation, ProjectData, Sheet, Stock};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::opstate::{self, Made, OpState, Toolpath};
use patiocnc_core::split::{self, Split};
use patiocnc_core::toolpath::NoteCode;
use patiocnc_core::{save_project, setupsheet, shapes, sheets, stale, Units};

/// Where a sheet starts in the drawing: they stand 250 mm apart.
const APART: f64 = 250.0;

/// Three operations, two on one tool and the last on another, that cut nothing yet from a 200 × 100 mm stock.
fn blank() -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.ops.clear();
    (d.stock.w, d.stock.h, d.stock.t) = (200.0, 100.0, 12.0);
    d.machine = Some(Machine::default());
    for (k, kind) in [OpKind::Pocket, OpKind::Outside, OpKind::Online]
        .into_iter()
        .enumerate()
    {
        let mut p = shapes::default_op_params(&d.tools[k / 2].id);
        p.kind = kind;
        p.depth = 2.0;
        d.ops.push(Operation {
            id: OperationId::from_wire(k as i64 + 1).unwrap(),
            name: String::new(),
            p,
        });
    }
    d.oid = 3;
    d
}

/// A rectangle of operation `op` (its place in the list), from the corner of sheet `k`.
fn rect(d: &mut ProjectData, k: usize, op: usize, [x, y, w, h]: [f64; 4]) -> ObjectId {
    let x = x + k as f64 * APART;
    let id = d.ops[op].id;
    d.loops
        .push(shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(id)));
    ids::normalize(d);
    d.loops.last().unwrap().id
}

fn board(name: &str, t: f64, like: &Stock) -> Stock {
    Stock {
        name: name.into(),
        t,
        ..like.clone()
    }
}

/// A sheet for each name: the project's own and others of 6 mm.
fn with_sheets<const N: usize>(names: [&str; N]) -> ProjectData {
    let mut d = blank();
    d.stock.name = names[0].into();
    for (k, name) in names.into_iter().enumerate().skip(1) {
        let stock = board(name, 6.0, &d.stock);
        d.sheets.push(Sheet {
            id: ObjectId::NONE,
            x: k as f64 * APART,
            y: 0.0,
            stock,
            clamps: None,
        });
    }
    ids::normalize(&mut d);
    d
}

type Content<'a> = &'a [(usize, [f64; 4])];

const POCKET: [f64; 4] = [20.0, 20.0, 40.0, 40.0];
const PART: [f64; 4] = [90.0, 20.0, 50.0, 40.0];
const LINE: [f64; 4] = [150.0, 20.0, 30.0, 30.0];

/// The files of each sheet are those of a one-sheet project with what lies on it: the same operations in each, the same names after the
/// sheet's, and the same G-code apart from the line that says which sheet it is for.
#[test]
fn split_files_of_a_sheet_are_those_of_its_one_sheet_project() {
    let content: [Content; 2] = [
        &[(0, POCKET), (1, PART), (2, LINE)],
        &[(1, POCKET), (2, PART)],
    ];
    // two sheets with one name still have names of their own for their files
    let mut d = with_sheets(["Shelves", "Shelves"]);
    d.ops[1].p.pause = Some("Turn the vacuum on".into());
    for (k, shapes) in content.iter().enumerate() {
        for (op, r) in *shapes {
            rect(&mut d, k, *op, *r);
        }
    }
    assert!(split::can_split(&d));
    for mode in [Split::One, Split::PerTool, Split::PerOperation] {
        let files = split::generate_files(&d, Units::Metric, mode).unwrap();
        let plan = split::plan(&d, mode);
        assert_eq!(
            files
                .iter()
                .map(|f| (f.sheet, f.ops.clone(), f.suffix.clone()))
                .collect::<Vec<_>>(),
            plan.into_iter()
                .map(|p| (p.sheet, p.ops, p.suffix))
                .collect::<Vec<_>>(),
            "the list shown before is the files written"
        );
        let names: BTreeSet<&str> = files.iter().map(|f| f.suffix.as_str()).collect();
        assert_eq!(names.len(), files.len(), "{names:?}");
        for (k, shapes) in content.iter().enumerate() {
            let mut one = blank();
            one.ops[1].p.pause = d.ops[1].p.pause.clone();
            one.stock.t = [12.0, 6.0][k];
            for (op, r) in *shapes {
                rect(&mut one, 0, *op, *r);
            }
            let want = split::generate_files(&one, Units::Metric, mode).unwrap();
            let got: Vec<_> = files.iter().filter(|f| f.sheet == k).collect();
            assert_eq!(got.len(), want.len());
            let number = k + 1;
            for (got, want) in got.iter().zip(&want) {
                assert_eq!(got.ops, want.ops);
                assert_eq!(got.label, want.label);
                assert_eq!(
                    got.suffix,
                    format!("-sheet-{number}-shelves{}", want.suffix)
                );
                let named = format!("Sheet {number} Shelves: ");
                let plain: Vec<String> = (got.out.lines.iter())
                    .map(|l| {
                        l.replace(&named, "Stock ")
                            .replace("of the sheet", "of stock")
                    })
                    .collect();
                assert_eq!(plain, want.out.lines, "{mode:?} {}", got.suffix);
                let said = got.out.lines.iter().any(|l| l.contains(&named));
                assert!(said, "{} does not say its sheet", got.suffix);
            }
        }
    }
}

/// When nothing is cut from the first sheet its number is not given to the next one's file.
#[test]
fn a_file_has_its_own_sheets_name_when_the_first_sheet_is_empty() {
    let mut d = with_sheets(["", "Plug"]);
    rect(&mut d, 1, 0, POCKET);
    rect(&mut d, 1, 2, PART);
    let made = sheets::generate(&d, Units::Metric).unwrap();
    assert_eq!(made.len(), 1);
    assert_eq!(sheets::file_suffix(&d, made[0].index), "-sheet-2-plug");
    let files = split::generate_files(&d, Units::Metric, Split::PerOperation).unwrap();
    let names: Vec<_> = files.iter().map(|f| f.suffix.as_str()).collect();
    assert_eq!(names, ["-sheet-2-plug-1-pocket", "-sheet-2-plug-3-online"]);
}

fn on(s: &stale::Stale, n: usize) -> Vec<Vec<usize>> {
    (0..n).map(|k| s.on(k).into_iter().collect()).collect()
}

/// Three sheets: operation 1 cuts from all of them, 2 from the first, 3 from the last.
fn three() -> (ProjectData, ObjectId) {
    let mut d = with_sheets(["", "", ""]);
    let part = rect(&mut d, 0, 0, POCKET);
    rect(&mut d, 0, 1, PART);
    rect(&mut d, 1, 0, POCKET);
    rect(&mut d, 2, 0, POCKET);
    rect(&mut d, 2, 2, PART);
    (d, part)
}

#[test]
fn an_edit_makes_operations_out_of_date_only_on_the_sheets_it_touches() {
    let (d, part) = three();
    let of = |now: &ProjectData| on(&stale::by_sheet(&d, now), 3);
    let none = vec![vec![], vec![], vec![0; 0]];
    assert_eq!(of(&d), none);

    // a part moved from the first sheet to the second
    let mut now = d.clone();
    let l = now.loops.iter_mut().find(|l| l.id == part).unwrap();
    shapes::translate(l, APART + 70.0, 0.0);
    assert_eq!(of(&now), vec![vec![0], vec![0], vec![]]);
    assert_eq!(stale::stale_ops(&d, &now), [0].into());

    // and beside the sheets, where it is no longer cut
    let mut now = d.clone();
    let l = now.loops.iter_mut().find(|l| l.id == part).unwrap();
    shapes::translate(l, 0.0, 500.0);
    assert_eq!(of(&now), vec![vec![0], vec![], vec![]]);

    // a sheet's own thickness, zero or clamps are its own; a setting of an operation counts where the operation cuts
    let mut now = d.clone();
    now.sheets[1].stock.t = 9.0;
    assert_eq!(of(&now), vec![vec![], vec![], vec![0, 2]]);
    let mut now = d.clone();
    now.ops[1].p.depth = 3.0;
    assert_eq!(of(&now), vec![vec![1], vec![], vec![]]);
    let mut now = d.clone();
    now.job.safe += 1.0;
    assert_eq!(of(&now), vec![vec![0, 1], vec![0], vec![0, 2]]);
    // a removed operation moves the ones after it up
    let mut now = d.clone();
    let gone = now.ops.remove(1).id;
    now.loops.retain(|l| !l.uses_operation(gone));
    assert_eq!(of(&now), vec![vec![1], vec![], vec![2]]);

    // a name, and a sheet that is moved in the drawing with everything on it, change no toolpath
    let mut now = d.clone();
    now.sheets[0].stock.name = "Sides".into();
    now.sheets[1].x += 40.0;
    now.sheets[1].y += 300.0;
    for l in now.loops.iter_mut().skip(3) {
        shapes::translate(l, 40.0, 300.0);
    }
    assert_eq!(of(&now), none);
    let made = |d| -> Vec<Vec<String>> {
        let made = sheets::generate(d, Units::Metric).unwrap();
        (made.iter())
            .map(|p| {
                p.out
                    .lines
                    .iter()
                    .filter(|l| !l.starts_with('('))
                    .cloned()
                    .collect()
            })
            .collect()
    };
    assert_eq!(made(&d), made(&now));

    // the second sheet is removed: the third keeps its toolpath
    let mut doc = Document::new(
        {
            let mut f = shapes::blank_project();
            f.data = d.clone();
            f
        },
        String::new(),
    );
    let second = d.sheets[0].id;
    cmd::remove(&mut doc, second).unwrap();
    assert_eq!(of(doc.data()), vec![vec![], vec![0], vec![]]);
}

/// The states of the operations on one sheet: those of its own out-of-date operations and findings.
#[test]
fn each_sheet_has_its_own_states() {
    let (d, part) = three();
    let mut now = d.clone();
    let l = now.loops.iter_mut().find(|l| l.id == part).unwrap();
    shapes::translate(l, APART + 70.0, 0.0);
    let stale = stale::by_sheet(&d, &now);
    let states = |k: usize| {
        let stale = stale.on(k);
        let made = Made {
            data: &d,
            stale: &stale,
            findings: &[],
        };
        opstate::states(&now, &[], Toolpath::Made(made))[0]
    };
    assert_eq!(states(0), OpState::Updating);
    assert_eq!(states(1), OpState::Updating);
    assert_eq!(states(2), OpState::UpToDate);
}

/// The second sheet changes nothing for what is cut from the first, copies of a live array included. What lay beside the stock is no
/// longer cut, and that is out of date.
#[test]
fn a_second_sheet_makes_only_what_it_takes_out_of_date() {
    let mut d = blank();
    rect(&mut d, 0, 0, [10.0, 10.0, 20.0, 20.0]);
    rect(&mut d, 0, 1, PART);
    let grid = patiocnc_core::model::GridArray {
        cols: 2,
        rows: 1,
        sx: 30.0,
        sy: 30.0,
        ..Default::default()
    };
    patiocnc_core::arrays::create(&mut d, &[0], grid);
    let mut beside = d.clone();
    rect(&mut beside, 0, 2, [300.0, 300.0, 20.0, 20.0]);
    for (d, want) in [(d, vec![0; 0]), (beside, vec![2])] {
        let mut f = shapes::blank_project();
        f.data = d.clone();
        let mut doc = Document::new(f, String::new());
        cmd::add(&mut doc, ObjectId::NONE).unwrap();
        assert_eq!(on(&stale::by_sheet(&d, doc.data()), 1), vec![want]);
    }
}

#[test]
fn the_drawings_findings_say_which_sheet() {
    let mut d = with_sheets(["", "Shelves", ""]);
    rect(&mut d, 0, 0, POCKET);
    // half over the edge of the second and of the third sheet, and one from the first sheet to the second
    let over = [-10.0, 20.0, 20.0, 20.0];
    rect(&mut d, 1, 0, over);
    rect(&mut d, 1, 0, [-10.0, 60.0, 20.0, 20.0]);
    rect(&mut d, 2, 0, over);
    let both = rect(&mut d, 0, 1, [190.0, 45.0, 100.0, 10.0]);
    rect(&mut d, 0, 0, [20.0, 400.0, 20.0, 20.0]);
    d.sheets[1].stock.w = 5000.0;
    let found = checks::drawing(&d);
    let of = |kind| -> Vec<_> {
        let of_kind = found.iter().filter(|f| f.kind == kind);
        of_kind.map(|f| (f.sheet, f.count, f.told(&d))).collect()
    };
    assert_eq!(
        of(Kind::OutsideStock),
        [
            (
                Some(1),
                3,
                "Shelves: 3 shapes reach beyond the stock. Move them, or use a larger stock."
                    .into()
            ),
            (
                Some(2),
                1,
                "Sheet 3: 1 shape reaches beyond the stock. Move it, or use a larger stock.".into()
            ),
        ]
    );
    let [(None, 1, said)] = &of(Kind::OnTwoSheets)[..] else {
        panic!("{found:?}")
    };
    assert!(said.contains("two sheets"), "{said}");
    assert_eq!(checks::shapes_on_two_sheets(&d).len(), 1);
    assert_eq!(d.loops[checks::shapes_on_two_sheets(&d)[0]].id, both);
    assert_eq!(of(Kind::BesideSheets).len(), 1);
    let [(Some(2), 1, said)] = &of(Kind::StockExceedsMachine)[..] else {
        panic!("{found:?}")
    };
    assert!(said.starts_with("Sheet 3: "), "{said}");

    // one sheet: as it always was
    d.sheets.clear();
    let found = checks::drawing(&d);
    assert!(found.iter().all(|f| f.sheet.is_none()));
    assert!(found.iter().any(|f| f.msg.starts_with("5 shapes reach")));
}

fn setup_sheet(d: &ProjectData) -> String {
    let parts = sheets::generate(d, Units::Metric).unwrap();
    let info = setupsheet::SheetInfo {
        version: "test".into(),
    };
    setupsheet::html(d, &parts, Units::Metric, &info, "Cabinet")
}

/// A first page for the job, then a page per sheet with what the person needs for that one only.
#[test]
fn the_setup_sheet_has_a_page_for_each_sheet() {
    let (mut d, _) = three();
    d.sheets[0].stock.name = "Shelves <2>".into();
    d.sheets[1].stock.zr = "c".into();
    rect(&mut d, 0, 2, [20.0, 400.0, 20.0, 20.0]);
    d.notes = "Oak".into();
    let html = setup_sheet(&d);
    let pages: Vec<&str> = html.split("page-break-before:always").collect();
    assert_eq!(pages.len(), 4);
    let titles = [
        "<h1>Cabinet",
        "<h1>Sheet 1<",
        "<h1>Sheet 2: Shelves &lt;2&gt;<",
        "<h1>Sheet 3<",
    ];
    for (page, title) in pages.iter().zip(titles) {
        assert!(page.contains(title), "{title}");
    }
    let row = |page: &str, op: &str| page.contains(&format!("</span>{op}</td>"));
    for (page, ops) in pages.iter().zip(["123", "12", "1", "13"]) {
        for op in ["1", "2", "3"] {
            assert_eq!(row(page, op), ops.contains(op), "operation {op}: {page}");
        }
    }
    assert!(
        pages[0].contains("<td>1, 2, 3</td><td>3</td>"),
        "all three pockets"
    );
    let zero = "X0 Y0 is set at the center of the stock";
    let zeros: Vec<bool> = pages.iter().map(|p| p.contains(zero)).collect();
    assert_eq!(zeros, [false, false, false, true]);
    let thick: Vec<bool> = pages
        .iter()
        .map(|p| p.contains("\u{d7} 6 mm</dd>"))
        .collect();
    assert_eq!(thick, [false, false, true, true]);
    // what is on no sheet is said once, on the page that is about the whole job
    let said: Vec<bool> = pages
        .iter()
        .map(|p| p.contains("beside the sheets"))
        .collect();
    assert_eq!(said, [true, false, false, false]);
    assert_eq!(html.matches("Oak").count(), 1);

    let parts = sheets::generate(&d, Units::Metric).unwrap();
    let total: f64 = parts.iter().map(|p| p.out.time_min).sum();
    let total = patiocnc_core::summary::duration(total);
    assert!(pages[0].contains(&format!("<dt>Estimated time</dt><dd>{total}</dd>")));
}

fn cli(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .args(args)
        .output()
        .unwrap();
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.code().unwrap(), text(&o.stdout), text(&o.stderr))
}

/// Only one of several sheets is cut: its page says which one, how deep it is cut there, and only what is cut from it.
#[test]
fn a_setup_sheet_for_the_only_sheet_that_is_cut_says_which_one() {
    let mut d = with_sheets(["", "Shelves"]);
    d.ops[1].p.through = true;
    rect(&mut d, 1, 1, PART);
    rect(&mut d, 0, 0, [20.0, 400.0, 20.0, 20.0]);
    let html = setup_sheet(&d);
    assert!(html.contains("<h1>Sheet 2: Shelves</h1>"));
    assert!(
        html.contains(">6 mm</td>") && !html.contains("12 mm"),
        "{html}"
    );
    let row = |op: usize| html.contains(&format!("</span>{op}</td>"));
    assert_eq!([row(1), row(2), row(3)], [false, true, false]);
    assert!(html.contains("beside the sheets"), "no other page says it");
    assert!(!html.contains("page-break-before"));
}

/// A pause after the last operation of a sheet's program is not lost: as M0 in a file that is the sheet's whole program, as a comment in
/// one of several.
#[test]
fn a_pause_at_the_end_of_a_sheet_stays_in_its_last_file() {
    let mut d = with_sheets(["", ""]);
    d.ops[0].p.pause = Some("Vacuum off".into());
    d.ops[2].p.pause = Some("Turn the part".into());
    rect(&mut d, 0, 0, POCKET);
    rect(&mut d, 1, 0, POCKET);
    rect(&mut d, 1, 2, PART);
    for mode in [Split::PerTool, Split::PerOperation] {
        let files = split::generate_files(&d, Units::Metric, mode).unwrap();
        let has = |k: usize, what: &str| files[k].out.lines.iter().any(|l| l.contains(what));
        assert_eq!(files.len(), 3);
        let whole = sheets::generate(&d, Units::Metric).unwrap();
        assert_eq!(
            files[0].out.lines, whole[0].out.lines,
            "a sheet with one file"
        );
        assert!(has(0, "M0") && has(0, "Vacuum off"));
        assert!(!has(1, "M0") && has(1, "After this file: Vacuum off"));
        assert!(!has(2, "M0") && has(2, "After this file: Turn the part"));
    }
}

/// An operation without shapes is said with every sheet that is made alone, and once with all of them.
#[test]
fn a_sheet_made_alone_says_which_operations_cut_nothing() {
    let mut d = with_sheets(["", ""]);
    rect(&mut d, 0, 0, POCKET);
    rect(&mut d, 1, 1, PART);
    let idle = |p: &sheets::SheetOutput| -> Vec<Option<usize>> {
        let none = p.out.notes.iter().filter(|n| n.code == NoteCode::NoShapes);
        none.map(|n| n.op).collect()
    };
    let all = sheets::generate(&d, Units::Metric).unwrap();
    assert_eq!([idle(&all[0]), idle(&all[1])], [vec![Some(2)], vec![]]);
    let alone = sheets::generate_sheet(&d, 1, Units::Metric)
        .unwrap()
        .unwrap();
    assert_eq!(idle(&alone), [Some(2)]);
}

/// Two sheets with one name are told apart in what is said about them.
#[test]
fn sheets_with_the_same_name_are_named_with_their_number() {
    let mut d = with_sheets(["Shelves", "Shelves", "Back"]);
    assert_eq!(
        [0, 1, 2].map(|k| sheets::label(&d, k)),
        ["Sheet 1: Shelves", "Sheet 2: Shelves", "Back"]
    );
    d.sheets[0].stock.name.clear();
    assert_eq!([0, 1].map(|k| sheets::label(&d, k)), ["Shelves", "Sheet 2"]);
}

/// A surfacing pass runs over the edge of its sheet on purpose, onto the next one when that is close.
#[test]
fn surfacing_beyond_its_sheet_does_not_lie_on_two() {
    let mut d = with_sheets(["", ""]);
    rect(&mut d, 0, 0, [-16.0, -16.0, 282.0, 132.0]);
    assert_eq!(checks::shapes_on_two_sheets(&d), [0]);
    d.ops[0].p.surf = true;
    assert!(checks::shapes_on_two_sheets(&d).is_empty());
}

#[test]
fn the_command_line_makes_one_sheets_program() {
    let mut d = with_sheets(["", "Shelves", ""]);
    rect(&mut d, 0, 0, POCKET);
    rect(&mut d, 1, 1, PART);
    rect(&mut d, 1, 1, [20.0, 400.0, 20.0, 20.0]);
    rect(&mut d, 1, 2, [-5.0, 60.0, 20.0, 20.0]);
    let mut f = shapes::blank_project();
    f.data = d.clone();
    let dir = std::env::temp_dir().join(format!("patio-sheet-outputs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("job.patio");
    std::fs::write(&project, save_project(&f).unwrap()).unwrap();
    let project = project.to_str().unwrap();
    let out = dir.join("out.nc");
    let out = out.to_str().unwrap();
    let files = || {
        let mut v: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".nc"))
            .collect();
        v.sort();
        v
    };

    let (code, _, err) = cli(&[project]);
    assert!(code == 2 && err.contains("--sheet"), "{code} {err}");
    let (code, second, err) = cli(&[project, "--sheet", "2"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("beside the sheets"), "{err}");
    assert!(err.contains("Sheet 2: Shelves:"), "{err}");
    let (code, _, err) = cli(&[project, "--sheet", "2", "-o", out]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(files(), ["out-sheet-2-shelves.nc"]);
    let alone = std::fs::read(dir.join("out-sheet-2-shelves.nc")).unwrap();
    assert_eq!(cli(&[project, "-o", out]).0, 0);
    assert_eq!(files(), ["out-sheet-1.nc", "out-sheet-2-shelves.nc"]);
    let of_all = std::fs::read(dir.join("out-sheet-2-shelves.nc")).unwrap();
    assert_eq!(alone, of_all, "the same program either way");
    assert_eq!(
        String::from_utf8(of_all).unwrap().trim_end(),
        second.trim_end()
    );

    for (sheet, status, says) in [
        ("3", 1, "nothing is cut from sheet 3"),
        ("4", 2, "there is no sheet 4"),
        ("0", 2, "a number from 1"),
        ("x", 2, "a number from 1"),
    ] {
        let (code, stdout, err) = cli(&[project, "--sheet", sheet]);
        assert_eq!((code, stdout.as_str()), (status, ""), "{sheet}: {err}");
        assert!(err.contains(says), "{err}");
    }

    // the report: the findings of a sheet are measured from its corner
    let (_, json, _) = cli(&["inspect", project]);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let codes: Vec<&str> = (v["problems"].as_array().unwrap().iter())
        .map(|p| p["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"check.beside-sheets"), "{codes:?}");
    let outside = &v["problems"][codes
        .iter()
        .position(|c| *c == "check.outside-stock")
        .unwrap()];
    assert_eq!(outside["sheet"], 2);
    assert_eq!(
        (&outside["at"][0], &outside["at"][1]),
        (&(-5.0).into(), &60.0.into())
    );
    let _ = std::fs::remove_dir_all(&dir);

    let made = sheets::generate_sheet(&d, 1, Units::Metric)
        .unwrap()
        .unwrap();
    let said = |n: &&patiocnc_core::toolpath::Note| n.code == NoteCode::BesideSheets;
    assert_eq!(made.out.notes.iter().filter(said).count(), 1);
}

/// A relief, or a picture for a photo carve, that lies beside the sheets is not carved. Everything that speaks of the job says so, and
/// nothing says that its operation has no shapes.
#[test]
fn a_relief_beside_the_sheets_is_said_everywhere() {
    for (kind, why) in [
        (
            OpKind::Relief,
            "The relief lies on no sheet, so it is not carved.",
        ),
        (
            OpKind::Photo,
            "The picture lies on no sheet, so it is not carved.",
        ),
    ] {
        let mut d = blank();
        rect(&mut d, 0, 0, [20.0, 20.0, 50.0, 50.0]);
        d.ops[2].p.kind = kind;
        let stock = board("Lid", 12.0, &d.stock);
        d.sheets.push(Sheet {
            id: ObjectId::NONE,
            x: APART,
            y: 0.0,
            stock,
            clamps: None,
        });
        ids::normalize(&mut d);
        d.relief = Some(patiocnc_core::model::Relief {
            name: "Hill".into(),
            nx: 30,
            ny: 20,
            res: 1.0,
            zmax: 5.0,
            hm: "".into(),
            x: 40.0,
            y: 400.0,
            scale: 1.0,
            edge: false,
        });
        let said = |d: &ProjectData| -> Vec<(usize, [f64; 3], String)> {
            let of = checks::drawing(d).into_iter();
            let of = of.filter(|f| f.kind == Kind::BesideSheets);
            of.map(|f| (f.count, f.at, f.msg)).collect()
        };
        assert_eq!(said(&d), [(1, [40.0, 400.0, 0.0], why.to_owned())]);
        assert_eq!(sheets::relief_beside(&d), Some([40.0, 400.0, 70.0, 420.0]));

        let notes = |out: &patiocnc_core::toolpath::Output| -> Vec<(NoteCode, String)> {
            let of = out.notes.iter();
            let of = of.filter(|n| n.op != Some(1) && n.code != NoteCode::StockExceedsMachine);
            of.map(|n| (n.code, n.sentence())).collect()
        };
        let one = [(NoteCode::BesideSheets, why.to_owned())];
        let made = sheets::generate(&d, Units::Metric).unwrap();
        assert_eq!(made.len(), 1);
        assert_eq!(notes(&made[0].out), one, "{kind:?}");
        for mode in [Split::PerTool, Split::PerOperation] {
            let files = split::generate_files(&d, Units::Metric, mode).unwrap();
            assert_eq!(notes(&files[0].out), one, "{kind:?} {mode:?}");
        }
        assert!(setup_sheet(&d).contains(why), "{kind:?}");

        // with nothing else to cut there is no program, and the reason names it
        let mut alone = d.clone();
        alone.loops.clear();
        let refused = sheets::generate(&alone, Units::Metric).unwrap_err();
        assert!(refused.ends_with(why), "{refused}");
        assert_eq!(sheets::relief_not_carved(&d), why);

        // shapes there too: one line says both
        rect(&mut d, 0, 0, [0.0, 600.0, 20.0, 20.0]);
        let [(2, _, both)] = &said(&d)[..] else {
            panic!("{:?}", said(&d))
        };
        assert!(
            both.starts_with("1 shape ") && both.ends_with(why),
            "{both}"
        );
        // on a sheet, and with nothing to carve it, there is nothing to say of it
        let mut on = d.clone();
        on.relief.as_mut().unwrap().y = 20.0;
        let mut idle = d.clone();
        idle.ops[2].p.kind = OpKind::Online;
        for d in [on, idle] {
            assert!(said(&d)
                .iter()
                .all(|(n, _, msg)| *n == 1 && !msg.contains(why)));
            assert_eq!(sheets::relief_beside(&d), None);
        }
    }
}

/// A split export refuses what a whole one refuses, with the same words.
#[test]
fn a_split_export_refuses_what_a_whole_one_does() {
    let mut idle = with_sheets(["", "Lid"]);
    rect(&mut idle, 0, 0, [0.0, 600.0, 20.0, 20.0]);
    // the pocket of an inlay with a copy
    let mut twice = with_sheets(["", "Lid"]);
    rect(&mut twice, 0, 0, POCKET);
    rect(&mut twice, 0, 2, LINE);
    twice.ops[0].p.kind = OpKind::Inlay;
    twice.loops[0].arr = Some(1);
    twice.arrays.push(patiocnc_core::model::GridArray {
        id: 1,
        cols: 2,
        ..Default::default()
    });
    for d in [idle, twice] {
        let whole = sheets::generate(&d, Units::Metric).err();
        assert!(whole.is_some());
        for mode in [Split::PerTool, Split::PerOperation] {
            assert_eq!(split::generate_files(&d, Units::Metric, mode).err(), whole);
        }
    }
}
