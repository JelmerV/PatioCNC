//! Every warning is in the one list, once, with the operation, the piece and the place it is about.
use super::*;
use crate::ids::normalize;
use crate::opkind::{OpKind, Setting};
use crate::role::ToolRole;
use crate::shapes;
use crate::Units;

/// A square to cut out, and an inlay whose plug is cut from a piece of its own.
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
    let piece = pieces::default_piece(&d.stock);
    shapes::put_plug_on_piece(&mut d, pocket, plug, Some(piece));
    d
}

fn made(d: &ProjectData) -> Vec<PartOutput> {
    pieces::generate_parts(d, Units::Metric).unwrap()
}

/// The findings about the programs of `parts`, with `notes` said by each.
fn found(d: &ProjectData, mut parts: Vec<PartOutput>, notes: &[(usize, Note)]) -> Found {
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
    parts: &[PartOutput],
    run: fn(&ProjectData, &Output, &[Piece<'_>]) -> Found,
) -> Found {
    let rest: Vec<Piece<'_>> = (parts[1..].iter())
        .map(|p| (p.piece.as_ref().unwrap(), &p.out))
        .collect();
    run(d, &parts[0].out, &rest)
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
    // the same words about two programs are two problems
    let lines = said(&got, "line 9");
    assert_eq!(lines.iter().map(|x| x.0).collect::<Vec<_>>(), [0, 1]);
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
    assert_eq!(said(&got, "held to 900").len(), 1);
    let post = Note::warning("⚠ no pauses here").code(NoteCode::PostNote);
    assert_eq!(
        said(&found(&d, made(&d), &both(post)), "no pauses").len(),
        1
    );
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

/// "Deeper than the stock" is left out for the finding that says the same with the figure, not for the one about the cutter.
#[test]
fn only_a_warning_that_says_the_same_is_left_out() {
    let mut d = job();
    let t = d.stock.t;
    d.ops[0].p.depth = t + 0.2;
    let tool = d.ops[0].p.tool.clone();
    for x in d.tools.iter_mut().filter(|x| x.id == tool) {
        x.flute = 1.;
    }
    let parts = made(&d);
    let depth = |f: &Found| said(f, "depth exceeds stock").len();
    let got = run_parts(&d, &parts, run);
    let of = |k| got.iter().any(|(_, f)| f.kind == k && f.op == Some(0));
    assert!(of(Kind::TooDeep) && !of(Kind::Spoilboard));
    assert_eq!(depth(&got), 1);
    d.ops[0].p.depth = t + 2.;
    let got = run_parts(&d, &made(&d), run);
    assert!(got.iter().any(|(_, f)| f.kind == Kind::Spoilboard));
    assert_eq!(depth(&got), 0);
}

#[test]
fn what_the_drawing_says_is_not_said_again_of_the_program() {
    let mut d = job();
    d.loops[0]
        .pts
        .iter_mut()
        .step_by(2)
        .for_each(|x| *x += 5_000_000);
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
        why.starts_with("Operation 2: ") && why.contains("does not fit inside"),
        "{why}"
    );
    // without a word from the generator it is still said
    let got = found(&d, parts, &[]);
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
fn the_warnings_of_a_job_are_the_most_serious_first_and_name_their_piece() {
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
    let (part, f) = &all[all
        .iter()
        .position(|(_, f)| f.msg.contains("of the plug"))
        .unwrap()];
    let n = plug + 1;
    assert_eq!(
        sentence(&parts, *part, f, Units::Metric, &[]),
        format!("Plug piece (operation {n}): Operation {n}: of the plug")
    );
    assert_eq!(sentence(&parts, 0, f, Units::Metric, &[]), f.msg);
}

/// What is written for a job in inches says its lengths in inches.
#[test]
fn a_warning_is_said_in_the_units_of_the_job() {
    let mut d = job();
    d.ops[0].p.depth = d.stock.t + 2.54;
    let parts = made(&d);
    let all = warnings(&d, &parts);
    let (part, deep) = all
        .iter()
        .find(|(_, f)| f.kind == Kind::Spoilboard)
        .unwrap();
    let said = |units| sentence(&parts, *part, deep, units, &[]);
    assert!(
        said(Units::Metric).contains(" 2.5 mm "),
        "{}",
        said(Units::Metric)
    );
    let inches = said(Units::Imperial);
    assert!(
        inches.contains(" 0.098 in ") && !inches.contains("mm"),
        "{inches}"
    );
}

/// Checks that stop with an error end as "Checks did not run" among what is known without them, on paper too: once, with the findings
/// of the other checks and what the generator said.
#[test]
fn a_fault_in_the_checks_is_said_and_stops_nothing() {
    let mut d = job();
    d.ops[0].p.depth = d.stock.t + 2.;
    shapes::translate(&mut d.loops[0], -150.0, 0.0);
    let mut parts = made(&d);
    parts[1].out.notes = vec![Note::warning("⚠ of the plug").op(d.ops.len() - 1)];
    let info = crate::setupsheet::SheetInfo {
        version: "1".into(),
    };
    for of in [None, Some(Of::Drawing), Some(Of::Programs)] {
        FAULT.set(of);
        let all = warnings(&d, &parts);
        let sheet = crate::setupsheet::html(&d, &parts, Units::Metric, &info, "job");
        FAULT.set(None);
        let kind = |k: Kind| all.iter().filter(|(_, f)| f.kind == k).count();
        assert_eq!(kind(Kind::Unchecked), usize::from(of.is_some()), "{of:?}");
        assert_eq!(
            kind(Kind::OutsideStock) > 0,
            of != Some(Of::Drawing),
            "{of:?}"
        );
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

#[test]
fn only_a_new_warning_of_a_split_program_is_said() {
    let line = |n: usize, code| Note::warning(format!("⚠ G-code line {n}: x")).code(code);
    let one = [
        line(4, NoteCode::ReadbackNoFeed),
        Note::warning("⚠ a").code(NoteCode::PostNote),
    ];
    let known: Vec<&Note> = one.iter().collect();
    let files = [
        line(9, NoteCode::ReadbackNoFeed),
        line(9, NoteCode::ReadbackSpindleOff),
        line(12, NoteCode::ReadbackSpindleOff),
        Note::warning("⚠ a").code(NoteCode::PostNote),
        Note::warning("⚠ b").code(NoteCode::PostNote),
        Note::info("c").code(NoteCode::PostNote),
    ];
    let new = only_in(files.iter(), &known);
    assert_eq!(new, [&files[1], &files[4]]);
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
    for (part, f) in warnings(&d, &parts) {
        all += &sentence(&parts, part, &f, Units::Imperial, &names);
        all.push('\n');
    }
    let has = |t: &str| assert!(all.contains(t), "{t}\n{all}");
    has("cuts 0.197 in deep, but the 6 mm flat end mill has a cutting length of 0.039 in");
    has("the 6 mm flat end mill is 0.236 in wide, but the shape is only about 0.117 in wide");
    assert_eq!(
        all.matches("mm").count(),
        all.matches("mm flat end mill").count(),
        "{all}"
    );
}
