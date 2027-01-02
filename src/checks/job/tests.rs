//! Every warning is in the one list, once, with the operation, the sheet and the place it is about.
use super::*;
use crate::ids::normalize;
use crate::opkind::{OpKind, Setting};
use crate::role::ToolRole;
use crate::shapes;
use crate::toolpath::note::Remedy;
use crate::Units;

/// A square to cut out, and an inlay whose plug is cut from a sheet of its own.
pub(crate) fn job() -> ProjectData {
    let load = |text| crate::load_project(text).unwrap().data;
    let mut d = load(include_str!(
        "../../../tests/data/two_ops_toolchange.project.json"
    ));
    // for its V-bit
    let other = load(include_str!(
        "../../../tests/data/hardware_m0_aircut.project.json"
    ));
    for t in other.tools {
        if !d.tools.iter().any(|x| x.id == t.id) {
            d.tools.push(t);
        }
    }
    d.loops.push(shapes::new_circle([60., 60.], 20., None));
    normalize(&mut d);
    let shape = d.loops.last().unwrap().id;
    shapes::add_inlay(&mut d, &[shape].into_iter().collect());
    let n = d.ops.len();
    let (pocket, plug) = (d.ops[n - 2].id, d.ops[n - 1].id);
    let own = sheets::PlugPlace::OwnBoard;
    shapes::put_plug_on_sheet(&mut d, pocket, plug, &own).unwrap();
    d
}

fn made(d: &ProjectData) -> Vec<SheetOutput> {
    sheets::generate(d, Units::Metric).unwrap()
}

/// The findings about the programs of `parts`, with `notes` said by each.
fn found(d: &ProjectData, mut parts: Vec<SheetOutput>, notes: &[(usize, Note)]) -> Found {
    for p in &mut parts {
        p.out.notes.clear();
    }
    for (part, n) in notes {
        parts[*part].out.notes.push(n.clone());
    }
    run_parts(d, &parts, run)
}

fn run_parts(
    d: &ProjectData,
    parts: &[SheetOutput],
    run: fn(&ProjectData, &[Program<'_>]) -> Found,
) -> Found {
    let programs: Vec<Program<'_>> = parts.iter().map(Program::from).collect();
    run(d, &programs)
}

fn said(found: &Found, words: &str) -> Vec<(usize, Finding)> {
    let of = found.iter().filter(|(_, f)| f.msg.contains(words));
    of.cloned().collect()
}

#[test]
fn a_warning_of_each_program_is_a_finding_of_it() {
    let d = job();
    let plug = d.ops.len() - 1;
    let warn = |k: usize, text: &str| {
        Note::warning(format!("⚠ Op {}: {text}", k + 1))
            .op(k)
            .code(NoteCode::CustomFeedsHeld)
            .setting(Setting::Tool)
            .tool(ToolRole::Main, None)
    };
    let notes = [
        (0, warn(0, "the first")),
        (1, warn(plug, "the plug")),
        (1, Note::info("only news").op(plug)),
        (
            0,
            Note::warning("⚠ G-code line 9: stopped").code(NoteCode::ReadbackSpindleOff),
        ),
        (
            1,
            Note::warning("⚠ G-code line 9: stopped").code(NoteCode::ReadbackSpindleOff),
        ),
    ];
    let got = found(&d, made(&d), &notes);
    let first = &said(&got, "the first")[..];
    let [(0, f)] = first else { panic!("{first:?}") };
    assert_eq!((f.op, f.msg.as_str()), (Some(0), "Operation 1: the first"));
    assert_eq!(f.leads_to(), notes[0].1.remedy());
    let of_plug = &said(&got, "the plug")[..];
    let [(1, f)] = of_plug else {
        panic!("{of_plug:?}")
    };
    assert_eq!(f.op, Some(plug));
    assert_eq!(f.msg, format!("Operation {}: the plug", plug + 1));
    assert!(said(&got, "only news").is_empty());
    // the same words about two programs are two problems, each with its sheet
    let lines = said(&got, "line 9");
    assert_eq!(lines.iter().map(|x| x.0).collect::<Vec<_>>(), [0, 1]);
    let of: Vec<_> = lines.iter().map(|(_, f)| f.sheet).collect();
    assert_eq!(of, [Some(0), Some(1)]);
    assert!(lines.iter().all(|(_, f)| f.kind == Kind::Program));
}

/// What is said of the machine or the job is true of every program of it.
#[test]
fn a_line_about_the_whole_job_is_said_once() {
    let d = job();
    let plug = d.ops.len() - 1;
    let both = |n: Note| [(0, n.clone()), (1, n)];
    let held = Note::warning("⚠ feed held to 900").code(NoteCode::MachineLimits);
    let got = found(&d, made(&d), &both(held));
    let once = said(&got, "held to 900");
    assert_eq!((once.len(), once[0].1.sheet), (1, None));
    let post = Note::warning("⚠ no pauses here").code(NoteCode::PostNote);
    assert_eq!(
        said(&found(&d, made(&d), &both(post)), "no pauses").len(),
        1
    );
    // a sheet that does not have it is not one it is said of
    let mut three = d.clone();
    let mut last = d.sheets[0].clone();
    (last.id, last.x) = (crate::ids::ObjectId::NONE, last.x + last.stock.w + 500.);
    let mut cut = d.loops[0].clone();
    crate::shapes::translate(&mut cut, last.x, 0.);
    three.sheets.push(last);
    three.loops.push(cut);
    normalize(&mut three);
    let parts = made(&three);
    assert_eq!(parts.len(), 3);
    let op = three
        .ops
        .iter()
        .position(|o| three.loops[0].uses_operation(o.id));
    let of = |notes: &[usize], op: Option<usize>| {
        let note = |k: &usize| {
            let n = Note::warning("⚠ held").code(NoteCode::CustomFeedsHeld);
            (*k, op.map_or(n.clone(), |op| n.op(op)))
        };
        let notes: Vec<_> = notes.iter().map(note).collect();
        let said = said(&found(&three, parts.clone(), &notes), "held");
        said.iter().map(|(_, f)| f.sheet).collect::<Vec<_>>()
    };
    // the first operation cuts on the first and the last sheet
    assert_eq!(of(&[0, 2], op), [None]);
    assert_eq!(of(&[2], op), [Some(2)]);
    let machine = Note::warning("⚠ limits").code(NoteCode::MachineLimits);
    let on = |parts_: &[usize]| {
        let notes: Vec<_> = parts_.iter().map(|k| (*k, machine.clone())).collect();
        let said = said(&found(&three, parts.clone(), &notes), "limits");
        said.iter().map(|(_, f)| f.sheet).collect::<Vec<_>>()
    };
    assert_eq!(on(&[0, 1, 2]), [None]);
    assert_eq!(on(&[0, 2]), [Some(0), Some(2)]);
    // of an operation, it goes with the program that cuts it
    let feeds = Note::warning("⚠ held")
        .code(NoteCode::CustomFeedsHeld)
        .op(plug);
    let got = said(&found(&d, made(&d), &both(feeds)), "held");
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, 1);
    // a height the tool never lifts above is of the machine too
    let mut low = d.clone();
    low.job.safe = 0.;
    let parts = made(&low);
    assert_eq!(said(&found(&low, parts, &[]), "safe height").len(), 1);
}

/// The one limit of a cut that goes through: what is advised for it is no warning, a little more is one. The generator's note and the
/// check of the moves agree on both sides, and the operation is told once.
#[test]
fn a_through_cut_may_go_as_deep_as_advised_and_no_deeper() {
    let mut d = job();
    let tool = d.ops[0].p.tool.clone();
    for x in d.tools.iter_mut().filter(|x| x.id == tool) {
        x.flute = 1.;
    }
    for (under, warned) in [
        (0., false),
        (0.1, false),
        (0.3, false),
        // 0.012 in
        (0.3048, false),
        (0.31, true),
        (0.4, true),
        (0.5, true),
        (0.51, true),
        (2., true),
    ] {
        for through in [true, false] {
            let p = &mut d.ops[0].p;
            (p.through, p.through_offset) = (through, through.then_some(under));
            p.depth = if through { 1. } else { d.stock.t + under };
            assert_eq!(
                super::super::into_table(d.stock.t + under, d.stock.t),
                warned
            );
            let parts = made(&d);
            let noted = |n: &&Note| n.code == NoteCode::DepthExceedsStock && n.op == Some(0);
            assert_eq!(
                parts[0].out.notes.iter().any(|n| noted(&n)),
                warned,
                "{under}"
            );
            let got = run_parts(&d, &parts, run);
            let of = |k| {
                got.iter()
                    .filter(move |(_, f)| f.kind == k && f.op == Some(0))
            };
            assert_eq!(of(Kind::Spoilboard).count(), usize::from(warned), "{under}");
            assert_eq!(of(Kind::DeeperThanStock).count(), 0, "{under}: {got:#?}");
            // what the depth does to the cutter is another matter
            assert_eq!(of(Kind::TooDeep).count(), 1);
        }
    }
    let said = run_parts(&d, &made(&d), run);
    let f = said.iter().find(|(_, f)| f.kind == Kind::Spoilboard);
    let msg = &f.unwrap().1.msg;
    assert!(msg.contains("cuts 2 mm into the table"), "{msg}");
}

/// The check says it of every operation with its own figure, and the generator does not say it again.
#[test]
fn every_operation_that_is_too_deep_is_told_once() {
    let mut d = job();
    d.ops[0].p.depth = d.stock.t + 2.;
    d.ops[1].p.depth = d.stock.t + 1.;
    let got = run_parts(&d, &made(&d), run);
    let of = |k| -> Vec<_> {
        let mine = got.iter().filter(|(_, f)| f.kind == k);
        mine.map(|(_, f)| f.op).collect()
    };
    assert_eq!(of(Kind::Spoilboard), [Some(0), Some(1)]);
    assert_eq!(of(Kind::DeeperThanStock), []);
    assert_eq!(said(&got, "cuts 2 mm into the table").len(), 1);
    assert_eq!(said(&got, "cuts 1 mm into the table").len(), 1);
}

/// Tabs as high as the cut is deep are left out. Where the cut goes through, nothing holds the part: one line, that says to make them
/// lower instead of to turn them on. Where wood stays below, it is no warning.
#[test]
fn tabs_that_are_too_high_are_told_once_and_only_when_they_are_missed() {
    let mut d = job();
    d.ops[0].p.kind = OpKind::Outside;
    (d.ops[0].p.tabs, d.ops[0].p.tab_h) = (true, Some(d.stock.t + 1.));
    for (depth, warned) in [(d.stock.t + 0.2, true), (d.stock.t - 1., false)] {
        d.ops[0].p.depth = depth;
        let parts = made(&d);
        let skipped = |n: &&Note| n.code == NoteCode::TabsSkipped && n.op == Some(0);
        assert!(parts[0].out.notes.iter().any(|n| skipped(&n)));
        let got = run_parts(&d, &parts, run);
        let of: Vec<_> = (got.iter().map(|(_, f)| f))
            .filter(|f| f.op == Some(0) && matches!(f.kind, Kind::CutLoose | Kind::TabsLeftOut))
            .collect();
        assert_eq!(of.len(), usize::from(warned), "{depth}: {of:#?}");
        for f in of {
            assert_eq!(f.kind, Kind::CutLoose);
            assert!(f.msg.ends_with("or higher: make them lower."), "{}", f.msg);
            let leads = f.leads_to().setting(&d.ops[0].p);
            assert_eq!(leads, Some(Setting::TabHeight));
        }
    }
}

/// A plug taller than its blank: one line, in the words that say what to do, and the place of the cut.
#[test]
fn a_plug_that_is_taller_than_its_blank_is_told_once() {
    let mut d = job();
    let plug = d.ops.len() - 1;
    let need = |d: &ProjectData| {
        let parts = made(d);
        let low = parts[1].out.moves.iter().map(|m| m.to[2]);
        -low.fold(0., f64::min)
    };
    d.sheets[0].stock.t = 1.;
    let deep = need(&d);
    for (t, warned) in [(1., true), (deep - 0.4, true), (deep - 0.2, false)] {
        d.sheets[0].stock.t = t;
        let parts = made(&d);
        let got = run_parts(&d, &parts, run);
        let of: Vec<_> = (got.iter())
            .filter(|(_, f)| matches!(f.kind, Kind::Spoilboard | Kind::DeeperThanStock))
            .collect();
        assert_eq!(of.len(), usize::from(warned), "{t} of {deep}: {of:#?}");
        for (part, f) in of {
            assert_eq!((*part, f.op, f.kind), (1, Some(plug), Kind::Spoilboard));
            assert!(f.msg.contains("in a blank of") && f.mv.is_some(), "{f:?}");
        }
    }
}

#[test]
fn what_the_drawing_says_is_not_said_again_of_the_program() {
    let mut d = job();
    d.loops[0]
        .pts
        .moving()
        .iter_mut()
        .step_by(2)
        .for_each(|x| *x -= 40_000);
    let parts = made(&d);
    assert!(parts[0]
        .out
        .notes
        .iter()
        .any(|n| n.code == NoteCode::OutsideStock));
    let all = warnings(&d, &parts);
    let beyond: Vec<_> = all
        .iter()
        .filter(|(_, f)| f.msg.contains("beyond the stock"))
        .collect();
    assert_eq!(beyond.len(), 1, "{beyond:?}");
    assert_eq!(beyond[0].1.kind, Kind::OutsideStock);
}

/// The place of a note is one the preview can go to: a move of the same operation.
#[test]
fn a_place_is_kept_and_leads_to_a_move() {
    let d = job();
    let parts = made(&d);
    let moves = &parts[0].out.moves;
    let (i, m) = moves
        .iter()
        .enumerate()
        .rfind(|(_, m)| m.op == 1 && m.cut)
        .unwrap();
    let near = [m.to[0] + 0.01, m.to[1], m.to[2]];
    let (i, op) = (i, Some(m.op));
    let note = Note::warning("⚠ here").op(1).at(near);
    let got = said(&found(&d, parts.clone(), &[(0, note)]), "here");
    assert_eq!(got[0].1.at, near);
    let at = got[0].1.mv.unwrap();
    assert_eq!(Some(parts[0].out.moves[at].op), op);
    assert_eq!(parts[0].out.moves[at].to, parts[0].out.moves[i].to);
}

/// An operation with something to cut that cuts nothing is a warning, in the generator's words where it has some.
#[test]
fn an_operation_that_cuts_nothing_is_found() {
    let mut d = job();
    d.ops[1].p.kind = OpKind::Pocket;
    let tool = d.ops[1].p.tool.clone();
    d.tools.iter_mut().find(|t| t.id == tool).unwrap().dia = 90.;
    let parts = made(&d);
    let k = 1;
    assert!(!parts[0].out.moves.iter().any(|m| m.op == k && m.cut));
    let got = run_parts(&d, &parts, run);
    let of: Vec<_> = (got.iter())
        .filter(|(_, f)| f.kind == Kind::NoToolpath)
        .collect();
    assert_eq!(of.len(), 1, "{of:?}");
    assert_eq!((of[0].0, of[0].1.op), (0, Some(k)));
    let why = &of[0].1.msg;
    assert!(
        why.starts_with("Operation 2: ") && why.contains("does not fit: the shape is"),
        "{why}"
    );
    // without a word from the generator the check says why, and without the checks it is still said
    let got = found(&d, parts.clone(), &[]);
    let why = said(&got, "Operation 2 (Pocket) leaves out ");
    assert_eq!(why.len(), 1);
    assert_eq!(why[0].1.kind, Kind::NoToolpath);
    assert!(!got.iter().any(|(_, f)| f.kind == Kind::TooSmall));
    let mut silent = parts;
    silent.iter_mut().for_each(|p| p.out.notes.clear());
    let got = run_parts(&d, &silent, unchecked);
    assert_eq!(said(&got, "Operation 2 cuts nothing.").len(), 1);
    // only open shapes where closed ones are needed: the drawing says so
    for l in &mut d.loops {
        if l.uses_operation(d.ops[1].id) {
            l.c = 0;
        }
    }
    let all = warnings(&d, &made(&d));
    assert!(all.iter().any(|(_, f)| f.kind == Kind::OpenContour));
    assert!(
        !all.iter().any(|(_, f)| f.kind == Kind::NoToolpath),
        "{all:?}"
    );
}

/// Checks that stop lose none of the generator's warnings, and that nobody looked is a warning too.
#[test]
fn unchecked_keeps_what_the_generator_said() {
    let d = job();
    let mut parts = made(&d);
    parts[1].out.notes = vec![Note::warning("⚠ of the plug").op(d.ops.len() - 1)];
    let got = run_parts(&d, &parts, unchecked);
    let of = said(&got, "of the plug");
    assert_eq!((of.len(), of[0].0), (1, 1));
    let none = got.iter().filter(|(_, f)| f.kind == Kind::Unchecked);
    assert_eq!(none.count(), 1);
    let checks = |f: &Finding| f.kind == Kind::TooDeep;
    assert!(!got.iter().any(|(_, f)| checks(f)));
}

#[test]
fn the_warnings_of_a_job_are_the_most_serious_first_and_name_their_sheet() {
    let mut d = job();
    let plug = d.ops.len() - 1;
    d.ops[0].p.depth = d.stock.t + 2.;
    d.clamps.push(crate::model::Clamp {
        x: 0.,
        y: 0.,
        w: 60.,
        h: 60.,
        height: 40.,
    });
    let mut parts = made(&d);
    parts[1]
        .out
        .notes
        .push(Note::warning("⚠ of the plug").op(plug));
    let all = warnings(&d, &parts);
    let ranks: Vec<u8> = all.iter().map(|(_, f)| f.kind.rank()).collect();
    assert!(ranks.is_sorted() && ranks[0] == 0 && ranks.contains(&1));
    let of = all.iter().find(|(_, f)| f.msg.contains("of the plug"));
    let mut f = of.unwrap().1.clone();
    let n = plug + 1;
    let told = format!("{}: Operation {n}: of the plug", sheets::label(&d, 1));
    assert_eq!(sentence(&d, &f, Units::Metric, &[]), told);
    assert_eq!(f.told(&d), told);
    f.sheet = None;
    assert_eq!(sentence(&d, &f, Units::Metric, &[]), f.msg);
}

/// What is written for a job in inches says its lengths in inches.
#[test]
fn a_warning_is_said_in_the_units_of_the_job() {
    let mut d = job();
    d.ops[0].p.depth = d.stock.t + 2.54;
    let parts = made(&d);
    let all = warnings(&d, &parts);
    let (_, deep) = all
        .iter()
        .find(|(_, f)| f.kind == Kind::Spoilboard)
        .unwrap();
    let said = |units| sentence(&d, deep, units, &[]);
    assert!(
        said(Units::Metric).contains(" 2.54 mm "),
        "{}",
        said(Units::Metric)
    );
    let inches = said(Units::Imperial);
    assert!(
        inches.contains(" 0.1 in ") && !inches.contains("mm"),
        "{inches}"
    );
}

/// Checks that stop with an error end as "Checks did not run" among what is known without them, on paper too: once, with the findings
/// of the other checks and what the generator said.
#[test]
fn a_fault_in_the_checks_is_said_and_stops_nothing() {
    let mut d = job();
    d.ops[0].p.depth = d.stock.t + 2.;
    shapes::translate(&mut d.loops[0], -40.0, 0.0);
    let mut parts = made(&d);
    parts[1].out.notes = vec![Note::warning("⚠ of the plug").op(d.ops.len() - 1)];
    let info = crate::setupsheet::SheetInfo {
        version: "1".into(),
    };
    let drawn = super::super::drawing(&d);
    let drawn = drawn.iter().find(|f| f.kind == Kind::OutsideStock).unwrap();
    for of in [None, Some(Of::Drawing), Some(Of::Programs)] {
        FAULT.set(of);
        let all = warnings(&d, &parts);
        let sheet = crate::setupsheet::html(&d, &parts, Units::Metric, &info, "job");
        FAULT.set(None);
        let kind = |k: Kind| all.iter().filter(|(_, f)| f.kind == k).count();
        assert_eq!(kind(Kind::Unchecked), usize::from(of.is_some()), "{of:?}");
        let by_drawing = said(&all, &drawn.msg).len();
        assert_eq!(by_drawing, usize::from(of != Some(Of::Drawing)), "{of:?}");
        // without the drawing's word for it, the generator's stays
        assert!(kind(Kind::OutsideStock) > 0, "{of:?}");
        assert_eq!(
            kind(Kind::Spoilboard) > 0,
            of != Some(Of::Programs),
            "{of:?}"
        );
        assert_eq!(said(&all, "of the plug").len(), 1, "{of:?}");
        let none = "<li class=\"warn\">Checks did not run</li>";
        assert_eq!(sheet.matches(none).count(), kind(Kind::Unchecked), "{of:?}");
        assert!(sheet.trim_end().ends_with("</html>"));
    }
}

/// The files of a split program: what the one program said is not said again, and what all of them say is said once.
#[test]
fn a_new_warning_of_split_files_is_said_once() {
    let line = |n: usize, code| Note::warning(format!("⚠ G-code line {n}: x")).code(code);
    let post = |text: &str| Note::warning(format!("⚠ {text}")).code(NoteCode::PostNote);
    let known = [line(4, NoteCode::ReadbackNoFeed), post("known")];
    let mut out = made(&job()).swap_remove(0).out;
    let mut file = |name: &str, notes: Vec<Note>| {
        out.notes = notes;
        (name.to_string(), out.clone())
    };
    let made = [
        file(
            "a.nc",
            vec![
                line(9, NoteCode::ReadbackNoFeed),
                post("known"),
                post("of all"),
            ],
        ),
        file("b.nc", vec![post("of all"), post("of two"), post("of two")]),
        file(
            "c.nc",
            vec![
                post("of two"),
                line(7, NoteCode::ReadbackSpindleOff),
                post("of all"),
                Note::info("only news").code(NoteCode::PostNote),
            ],
        ),
    ];
    let files: Vec<_> = (made.iter())
        .map(|(n, o)| (n.clone(), o, &known[..]))
        .collect();
    assert_eq!(
        of_files(&files),
        ["of all", "b.nc, c.nc: of two", "c.nc: G-code line 7: x"]
    );
    // of one file, it is named
    assert_eq!(of_files(&files[2..])[0], "c.nc: of two");
}

fn clamped(kind: Kind, op: usize, clamps: &[usize]) -> Finding {
    let mut f = finding(kind, Some(op), format!("of {op}"));
    (f.mv, f.clamps) = (Some(0), clamps.to_vec());
    f
}

/// Several operations that hit the same clamps are one line of a short list, and every finding is in exactly one line.
#[test]
fn the_same_clamps_are_one_line() {
    let found = [
        (0, clamped(Kind::Clamp, 0, &[0, 1])),
        (0, clamped(Kind::Clamp, 1, &[1, 0])),
        (0, clamped(Kind::Clamp, 2, &[0])),
        (1, clamped(Kind::Clamp, 3, &[0, 1])),
        (0, clamped(Kind::Holder, 0, &[0, 1])),
        (0, clamped(Kind::Holder, 4, &[0, 1])),
        (0, clamped(Kind::Setting, 0, &[])),
        (0, clamped(Kind::Setting, 1, &[])),
        (0, clamped(Kind::Clamp, 5, &[0, 1])),
    ];
    let rows: Vec<_> = found.iter().map(|(p, f)| (*p, f)).collect();
    let got = lines(&rows);
    assert_eq!(
        got,
        [
            vec![0, 1, 8],
            vec![2],
            vec![3],
            vec![4, 5],
            vec![6],
            vec![7]
        ]
    );
    let said = |i: usize| line(&got[i].iter().map(|k| rows[*k].1).collect::<Vec<_>>());
    assert!(said(0).starts_with("Operations 1, 2 and 6 run into clamps 1 and 2. Move the clamps "));
    assert_eq!(said(1), "of 2");
    assert!(said(3).starts_with("The tool holder of operations 1 and 5 runs into clamps 1 and 2."));
}

/// Every sheet that the machine cannot hold has a line of its own, with its name.
#[test]
fn each_sheet_that_is_too_large_is_named_once() {
    let mut d = job();
    let machine = d.machine.clone().unwrap_or_default();
    let large = |d: &ProjectData| -> Vec<_> {
        let all = warnings(d, &made(d));
        let of = all.into_iter().map(|(_, f)| f);
        let of = of.filter(|f| f.kind == Kind::StockExceedsMachine);
        of.map(|f| (f.sheet, f.leads_to(), f.told(d))).collect()
    };
    assert!(large(&d).is_empty());
    d.sheets[0].stock.w = machine.x + 1.;
    let got = large(&d);
    let [(Some(1), Remedy::Stock, told)] = &got[..] else {
        panic!("{got:#?}")
    };
    let name = sheets::label(&d, 1);
    assert!(told.starts_with(&format!("{name}: The stock (")), "{told}");
    d.stock.w = machine.x + 2.;
    let of: Vec<_> = large(&d).into_iter().map(|x| x.0).collect();
    assert_eq!(of, [Some(0), Some(1)]);
}

/// An operation that cuts on two sheets is told of each of them, and of the one it is wrong on only.
#[test]
fn an_operation_of_two_sheets_is_told_of_the_sheet_it_is_wrong_on() {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (300., 200., 12.);
    d.tools = crate::setup::starter_tools(Default::default());
    d.loops = vec![shapes::new_circle([60., 60.], 20., None)];
    normalize(&mut d);
    let sel = [d.loops[0].id].into_iter().collect();
    shapes::add_operation(&mut d, &sel, OpKind::Pocket);
    d.ops[0].p.depth = 6.;
    let mut second = d.stock.clone();
    second.t = 5.;
    d.sheets.push(crate::model::Sheet {
        id: Default::default(),
        x: 320.,
        y: 0.,
        stock: second,
        clamps: None,
    });
    let mut copy = d.loops[0].clone();
    shapes::translate(&mut copy, 320., 0.);
    copy.id = Default::default();
    d.loops.push(copy);
    normalize(&mut d);
    let deep = |d: &ProjectData| -> Vec<Option<usize>> {
        let of = warnings(d, &made(d)).into_iter().map(|(_, f)| f);
        let of = of.filter(|f| matches!(f.kind, Kind::Spoilboard | Kind::DeeperThanStock));
        of.map(|f| f.sheet).collect()
    };
    assert_eq!(deep(&d), [Some(1)]);
    d.stock.t = 5.;
    assert_eq!(deep(&d), [Some(0), Some(1)]);
}

/// The programs of a tool changer that give one number to two tools: whoever runs them one after the other gets the wrong cutter.
#[test]
fn a_tool_number_that_means_another_tool_in_the_next_file_is_a_warning() {
    let mut d = job();
    let clash = |d: &ProjectData| -> Vec<String> {
        let all = run_parts(d, &made(d), run);
        let of = all.into_iter().filter(|(_, f)| f.kind == Kind::ToolNumbers);
        of.map(|(_, f)| f.msg).collect()
    };
    assert_eq!(clash(&d), [""; 0], "tools are changed by hand");
    let machine = d.machine.get_or_insert_with(Default::default);
    machine.post = Some("builtin:mach".into());
    let got = clash(&d);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].contains(" in one file and "), "{got:?}");
    // with a slot each, a number is one tool everywhere
    let ids: Vec<_> = d.tools.iter().map(|t| t.id.clone()).collect();
    for (i, t) in d.tools.iter_mut().enumerate() {
        t.number = Some(i as u16 + 1);
    }
    assert_eq!(clash(&d), [""; 0], "{ids:?}");
}

/// An operation is told once that open shapes are left out, by the drawing, also where the generator says it of the program.
#[test]
fn open_shapes_are_told_once() {
    let mut d = job();
    d.ops[1].p.kind = OpKind::Pocket;
    let id = d.ops[1].id;
    let line = shapes::new_poly(&[[5., 5.], [15., 9.]], false, Some(id)).unwrap();
    d.loops.push(line);
    normalize(&mut d);
    let parts = made(&d);
    let noted = |n: &&Note| n.code == NoteCode::OpenPathsSkipped && n.op == Some(1);
    assert!(parts[0].out.notes.iter().any(|n| noted(&n)));
    let all = warnings(&d, &parts);
    let open = said(&all, "open shape");
    assert_eq!(open.len(), 1, "{open:#?}");
    assert_eq!(open[0].1.kind, Kind::OpenContour);
    let outs = parts.iter().map(|p| &p.out);
    let news = news(outs, all.iter().map(|(_, f)| f));
    assert!(!news.iter().any(|n| n.text.contains("open")), "{news:?}");
}

/// Shapes the main tool is too wide for: told as shapes that are left out, or as an operation that cuts nothing, never as both, and
/// not at all when another tool of the operation cuts them.
#[test]
fn a_shape_too_narrow_for_the_tool_is_told_once() {
    let small = |d: &mut ProjectData| {
        let p = &mut d.ops[1].p;
        p.kind = OpKind::Pocket;
        let id = d.ops[1].id;
        d.loops.push(shapes::new_circle([10., 10.], 1., Some(id)));
        normalize(d);
    };
    let of = |d: &ProjectData| -> Vec<Kind> {
        let all = run_parts(d, &made(d), run);
        let all = all.into_iter().map(|(_, f)| f);
        all.filter(|f| f.op == Some(1))
            .map(|f| f.kind)
            .filter(|k| matches!(k, Kind::TooSmall | Kind::NoToolpath | Kind::ToolNotUsed))
            .collect()
    };
    let mut d = job();
    small(&mut d);
    assert_eq!(of(&d), [Kind::TooSmall]);
    let own = d.ops[1].id;
    let little = d.loops.last().unwrap().id;
    for l in d.loops.iter_mut().filter(|l| l.id != little) {
        l.ops.retain(|o| *o != own);
    }
    assert_eq!(of(&d), [Kind::NoToolpath]);
    let mut thin = d.tools[0].clone();
    (thin.id, thin.dia, thin.shape) = ("thin".into(), 0.5, "flat".into());
    d.tools.push(thin);
    d.ops[1].p.rest = Some("thin".into());
    assert_eq!(of(&d), [Kind::ToolNotUsed]);
}

/// The name of a cutter stays as the tool table says it in a warning said in inches, also in the sentences that are not translated.
#[test]
fn a_cutters_name_is_not_a_length() {
    let mut d = job();
    let name = "6 mm flat end mill";
    let id = d.ops[0].p.tool.clone();
    let t = d.tools.iter_mut().find(|t| t.id == id).unwrap();
    (t.name, t.flute, t.dia) = (name.into(), 1.0, 6.0);
    d.ops[0].p.kind = OpKind::Pocket;
    d.ops[0].p.depth = 5.0;
    let mut narrow = d.ops[0].clone();
    narrow.id = d.new_operation_id();
    d.ops = vec![d.ops[0].clone(), narrow];
    d.loops = vec![];
    for (k, r) in [(0, 20.0), (1, 1.5)] {
        let mut l = shapes::new_circle([60. + 60. * k as f64, 60.], r, None);
        l.ops = vec![d.ops[k].id];
        d.loops.push(l);
    }
    normalize(&mut d);
    let parts = made(&d);
    let names = crate::unit_text::tool_names(&d.tools);
    let mut all = String::new();
    for (_, f) in warnings(&d, &parts) {
        all += &sentence(&d, &f, Units::Imperial, &names);
        all.push('\n');
    }
    let has = |t: &str| assert!(all.contains(t), "{t}\n{all}");
    has("cuts 0.197 in deep, but the 6 mm flat end mill has only 0.039 in of cutting length");
    has("the 6 mm flat end mill does not fit: the shape is at most 0.117 in wide");
    assert_eq!(
        all.matches("mm").count(),
        all.matches("mm flat end mill").count(),
        "{all}"
    );
}

mod once;
mod several;
